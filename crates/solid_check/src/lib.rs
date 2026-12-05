//! Checks: read-only passes over the compiler's own analysis (ARCHITECTURE.md D6).
//!
//! A [`Check`] is the read-only sibling of `solid_passes::Pass`. It receives the tree
//! (`&Module`), the facts the JSX transform computed on it (`&Facts`), the render plans when the
//! caller has them, and the [`AnalysisOptions`] they were computed under, and reports
//! [`Diagnostic`]s, with fix suggestions where one is known to be safe. It never mutates the tree
//! and never emits code: this crate sits in the analysis layer, below every emitter and pass, so
//! it cannot name an `AstBuilder` user, an emitter or a pass, and it only ever holds `&Module`.
//!
//! Lint rules are checks; each one's diagnostic code is its rule id (`solid/no-destructure`).
//! [`RULES`] lists them all, and [`run`] runs a selection ([`RuleSetting`]: a rule and the
//! severity to report it at) on one analyzed module. A check only reads facts the JSX transform
//! computes anyway ([`NEEDS`]), so a host runs checks on the transform's own analysis at no extra
//! parse or analysis (`solid_compile` asserts the inclusion).
//!
//! # Precision
//!
//! A rule reports only what it can decide from the compiler's facts: scopes and references as
//! the compiler resolved them, which tags are built-ins the compiler imports, which JSX
//! expressions carry a static marker, which elements the DOM renderer lays out. Where a rule
//! cannot be sure, it stays silent; a fix is offered only where the edit is known to compile
//! and to remove the diagnostic.

use oxc_ast::ast::{CallExpression, JSXChild, JSXElement, JSXOpeningElement};
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeId;
use solid_kernel::{Diagnostic, Severity, Span, Suggestion};
use solid_plan::Plans;
pub use solid_semantic::Needs;
use solid_semantic::{AnalysisOptions, Facts};
use solid_syntax::Module;
use types::{ImportedToken, Pending, Question};

mod built_ins;
mod cx;
pub mod depth;
pub mod fix;
mod model;
mod rules;
pub mod types;

pub use cx::{
    Effects, Extended, Forward, Guards, InvalidTemplate, Layout, LayoutRefused, Loads, Place,
    Render, Shared, Stabbed, StyleEntry, StyleObject, StyleValue, TooDeep, Unbuilt, Unlaid,
    Unlowered, Unrendered, Unused, Unvalued,
};
pub use model::{
    ComponentFn, ComponentShapes, Import, Imports, Origins, Primitive, ServerOnly, is_solid_module,
    primitive,
};
pub use oxc_syntax::scope::ScopeId as Scope;
pub use rules::preferred_source;
pub use rules::{Components as SelfClosingComponents, Html as SelfClosingHtml, SelfClosingComp};

/// A read-only pass that reports diagnostics (see the crate documentation).
pub trait Check: Sync {
    /// The rule id, used as every diagnostic's code: `solid/<rule>`.
    fn rule(&self) -> &'static str;
    /// One sentence on what the rule reports.
    fn description(&self) -> &'static str;
    /// The options this instance runs with, as they change what it reports (empty for a rule
    /// with none): part of a [`RuleSetting`]'s identity, its equality and its `Debug` (which a
    /// persistent cache keys on), so two configurations are never taken for one.
    fn options(&self) -> String {
        String::new()
    }
    /// The facts it reads: within [`NEEDS`], plus [`Needs::PLANS`] when it reads
    /// [`CheckCx::plans`]. A host that analyzes only for checks builds the render plans only
    /// when a rule it runs declares them ([`reads_plans`]), so a rule that reads plans without
    /// declaring them finds `None` there ([`CheckCx::render`] plans the module on first use
    /// instead). [`Needs::TYPES`] when it may ask the type layer
    /// ([`CheckCx::ask`]; [`asks_types`]).
    fn needs(&self) -> Needs {
        Needs::JSX
    }
    /// Checks the whole module, in a walk of its own.
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let _ = cx;
    }
    /// What the runner's one shared walk of the module calls this check with. Checks that
    /// read components or JSX use these hooks rather than a walk of their own, so every
    /// check together costs one walk.
    fn visits(&self) -> Visits {
        Visits::default()
    }
    /// One component (a function [`ComponentShapes`] holds), with [`Visits::components`].
    fn component(&self, cx: &mut CheckCx<'_, '_>, component: ComponentFn<'_, '_>) {
        let _ = (cx, component);
    }
    /// A JSX element's opening tag, with [`Visits::jsx_elements`].
    fn jsx_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXOpeningElement<'_>) {
        let _ = (cx, element);
    }
    /// A JSX child and the scope it is written in, with [`Visits::jsx_children`].
    fn jsx_child(&self, cx: &mut CheckCx<'_, '_>, child: &JSXChild<'_>, scope: ScopeId) {
        let _ = (cx, child, scope);
    }
    // whole-element hook:begin
    /// A JSX element with its attributes and children, before either is walked, with
    /// [`Visits::jsx_whole_elements`].
    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        let _ = (cx, element);
    }
    // whole-element hook:end
    /// A call expression, before its callee and arguments are walked, with [`Visits::calls`].
    fn call(&self, cx: &mut CheckCx<'_, '_>, call: &CallExpression<'_>) {
        let _ = (cx, call);
    }
}

/// Which hooks of a [`Check`] the shared walk calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Visits {
    pub components: bool,
    pub jsx_elements: bool,
    pub jsx_children: bool,
    // whole-element hook:begin
    pub jsx_whole_elements: bool,
    // whole-element hook:end
    pub calls: bool,
}

/// What every check reads: what the JSX transform computes, no more. A host that runs checks
/// on the transform's analysis needs nothing beyond it.
pub const NEEDS: Needs = Needs::JSX.union(Needs::BUILTIN_SHADOWING);

/// Whether any of `rules` reads the render plans ([`Needs::PLANS`] in its [`Check::needs`]): a
/// host that analyzes only for checks builds them then, and only then.
pub fn reads_plans(rules: &[RuleSetting]) -> bool {
    rules
        .iter()
        .any(|setting| setting.check.needs().contains(Needs::PLANS))
}

/// Whether any of `rules` may ask the type layer ([`Needs::TYPES`] in its [`Check::needs`]): a
/// host starts a type oracle only for a run that can ask it something.
pub fn asks_types(rules: &[RuleSetting]) -> bool {
    rules
        .iter()
        .any(|setting| setting.check.needs().contains(Needs::TYPES))
}

/// The ids of `rules` that read the coverage ([`Needs::COVERAGE`]: [`CheckCx::type_scope`] and
/// the gates built on it), in their order: the rules whose reports in a file rest on whether
/// TypeScript checks it, or accepts the code, named by a host's notice when that cannot be
/// known.
pub fn reading_coverage(rules: &[RuleSetting]) -> Vec<&'static str> {
    rules
        .iter()
        .filter(|setting| setting.check.needs().contains(Needs::COVERAGE))
        .map(|setting| setting.check.rule())
        .collect()
}

/// Every rule, in id order: each rule module's [`RuleMeta`] (`src/rules/<rule>.rs`, a
/// `pub(crate) const RULE`), collected by `build.rs`. A new rule is a new file: no list here.
pub static REGISTRY: &[RuleMeta] = rules::REGISTRY;

/// Every rule's check, in [`REGISTRY`]'s order.
pub static RULES: &[&dyn Check] = rules::RULES;

/// What a rule declares besides its [`Check`]: its levels in eslint-plugin-solid's presets and
/// the options it reads. `solid_project` builds the presets and the option checks from it.
#[derive(Clone, Copy)]
pub struct RuleMeta {
    pub check: &'static dyn Check,
    pub presets: Presets,
    /// The option names it reads (a subset of the plugin's schema); the others are accepted
    /// and reported as unsupported.
    pub options: &'static [&'static str],
}

impl RuleMeta {
    /// A rule with no options.
    pub const fn new(check: &'static dyn Check, presets: Presets) -> Self {
        Self {
            check,
            presets,
            options: &[],
        }
    }

    pub const fn with_options(self, options: &'static [&'static str]) -> Self {
        Self { options, ..self }
    }
}

impl std::fmt::Debug for RuleMeta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuleMeta")
            .field("rule", &self.check.rule())
            .field("presets", &self.presets)
            .field("options", &self.options)
            .finish()
    }
}

/// A rule's level in each of eslint-plugin-solid's presets (`solid/recommended`,
/// `solid/typescript`, `solid/v2`, `solid/v2-strict`): `None` when the preset does not name
/// it, else `0` (off), `1` (warn) or `2` (error), as the plugin's `configs` write them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Presets {
    pub recommended: Option<u8>,
    pub typescript: Option<u8>,
    pub v2: Option<u8>,
    pub v2_strict: Option<u8>,
}

impl Presets {
    /// `[recommended, typescript, v2, v2-strict]`.
    pub const fn levels(levels: [Option<u8>; 4]) -> Self {
        Self {
            recommended: levels[0],
            typescript: levels[1],
            v2: levels[2],
            v2_strict: levels[3],
        }
    }

    /// In every preset at one level.
    pub const fn all(level: u8) -> Self {
        Self::levels([Some(level); 4])
    }

    /// Only in `v2` and `v2-strict`.
    pub const fn v2(v2: u8, strict: u8) -> Self {
        Self::levels([None, None, Some(v2), Some(strict)])
    }

    /// Only in `v2-strict`.
    pub const fn strict(level: u8) -> Self {
        Self::levels([None, None, None, Some(level)])
    }

    /// In `recommended` and `typescript` at one level, in `v2`/`v2-strict` at another.
    pub const fn split(v1: u8, v2: u8) -> Self {
        Self::levels([Some(v1), Some(v1), Some(v2), Some(v2)])
    }

    /// In no preset.
    pub const NONE: Self = Self::levels([None; 4]);
}

/// The registered rule with id `id`.
pub fn registered(id: &str) -> Option<&'static RuleMeta> {
    REGISTRY.iter().find(|meta| meta.check.rule() == id)
}

/// The rule with id `id` (`solid/prefer-for`).
pub fn rule(id: &str) -> Option<&'static dyn Check> {
    RULES.iter().copied().find(|check| check.rule() == id)
}

/// A rule to run and the severity its diagnostics carry.
#[derive(Clone, Copy)]
pub struct RuleSetting {
    pub check: &'static dyn Check,
    pub severity: Severity,
}

impl RuleSetting {
    pub fn new(check: &'static dyn Check, severity: Severity) -> Self {
        Self { check, severity }
    }
}

impl std::fmt::Debug for RuleSetting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuleSetting")
            .field("rule", &self.check.rule())
            .field("options", &self.check.options())
            .field("severity", &self.severity)
            .finish()
    }
}

/// The same rule, with the same options ([`Check::options`]), at the same severity.
impl PartialEq for RuleSetting {
    fn eq(&self, other: &Self) -> bool {
        self.check.rule() == other.check.rule()
            && self.severity == other.severity
            && self.check.options() == other.check.options()
    }
}

impl Eq for RuleSetting {}

/// Every rule as a warning.
pub fn recommended() -> Vec<RuleSetting> {
    RULES
        .iter()
        .map(|check| RuleSetting::new(*check, Severity::Warning))
        .collect()
}

/// What a check reads, and where it reports.
pub struct CheckCx<'c, 'a> {
    pub module: &'c Module<'a>,
    pub facts: &'c Facts,
    /// The render plans, when the caller computed them: always when a rule of the run declares
    /// [`Needs::PLANS`] ([`Check::needs`]), and on any compile's own analysis.
    pub plans: Option<&'c Plans>,
    pub options: &'c AnalysisOptions<'c>,
    shared: &'c Shared,
    rule: &'static str,
    severity: Severity,
    /// Whether the rule declared [`Needs::TYPES`].
    types: bool,
    /// Whether the rule declared [`Needs::COVERAGE`] (it reads [`CheckCx::type_scope`]).
    coverage: bool,
    out: &'c mut Checked,
}

impl<'c, 'a> CheckCx<'c, 'a> {
    pub fn source(&self) -> &'a str {
        self.module.source()
    }

    /// The source text of `node`.
    pub fn text(&self, node: &impl GetSpan) -> &'a str {
        let span = node.span();
        &self.module.source()[span.start as usize..span.end as usize]
    }

    /// Reports `message` at `span` under this rule's id and severity, with `suggestions` (each
    /// a complete alternative). Nothing is reported in server-only code ([`ServerOnly`]).
    pub fn report(&mut self, span: Span, message: impl Into<String>, suggestions: Vec<Suggestion>) {
        if self.server_code().holds(span) {
            return;
        }
        self.out.diagnostics.push(Diagnostic {
            code: self.rule,
            severity: self.severity,
            span,
            message: message.into(),
            suggestions,
        });
    }

    // no-invalid-server-capture: begin
    /// [`CheckCx::report`], in server-only code too: for what is wrong with the server code
    /// itself (a server function's captures), with no fix. (`valid-use-server`'s helper too.)
    pub(crate) fn report_in_server_code(&mut self, span: Span, message: impl Into<String>) {
        self.out.diagnostics.push(Diagnostic {
            code: self.rule,
            severity: self.severity,
            span,
            message: message.into(),
            suggestions: Vec::new(),
        });
    }
    // no-invalid-server-capture: end

    /// A diagnostic under this rule's id and severity, to hand to [`CheckCx::ask`].
    pub fn diagnostic(
        &self,
        span: Span,
        message: impl Into<String>,
        suggestions: Vec<Suggestion>,
    ) -> Diagnostic {
        Diagnostic {
            code: self.rule,
            severity: self.severity,
            span,
            message: message.into(),
            suggestions,
        }
    }

    /// Records that the question at `token` names `import` ([`ImportedToken`]): a host with the
    /// module summaries may settle it from them before asking the type layer.
    pub fn imported_token(&mut self, token: Span, import: &Import) {
        if self.server_code().holds(token) {
            return;
        }
        self.out.imported.push(ImportedToken {
            token,
            specifier: import.source.to_string(),
            imported: import.imported.clone(),
        });
    }

    /// Reports a case that depends on the type layer's answers to `questions` (ARCHITECTURE.md
    /// D12, [`types`]): `yes` when every answer proves it, `no` when one disproves it,
    /// `unknown` otherwise, which must be what the rule reports without a type layer (its
    /// fast-facts result). Only for a rule declaring [`Needs::TYPES`]; nothing in server-only
    /// code, as [`CheckCx::report`].
    pub fn ask(
        &mut self,
        questions: Vec<Question>,
        yes: Option<Diagnostic>,
        no: Option<Diagnostic>,
        unknown: Option<Diagnostic>,
    ) {
        debug_assert!(self.types, "{} asks types without Needs::TYPES", self.rule);
        debug_assert!(!questions.is_empty());
        let span = yes
            .iter()
            .chain(&unknown)
            .chain(&no)
            .next()
            .map(|diagnostic| diagnostic.span);
        if span.is_some_and(|span| self.server_code().holds(span)) {
            return;
        }
        self.ask_in_server_code(questions, yes, no, unknown);
    }

    // no-invalid-server-capture: begin
    /// [`CheckCx::ask`], in server-only code too ([`CheckCx::report_in_server_code`]'s
    /// counterpart).
    pub(crate) fn ask_in_server_code(
        &mut self,
        questions: Vec<Question>,
        yes: Option<Diagnostic>,
        no: Option<Diagnostic>,
        unknown: Option<Diagnostic>,
    ) {
        debug_assert!(self.types, "{} asks types without Needs::TYPES", self.rule);
        debug_assert!(!questions.is_empty());
        if yes.is_none() && no.is_none() && unknown.is_none() {
            return;
        }
        self.out.pending.push(Pending::new(
            questions,
            yes.into_iter().collect(),
            no.into_iter().collect(),
            unknown.into_iter().collect(),
        ));
    }
    // no-invalid-server-capture: end

    /// [`CheckCx::ask`] for several diagnostics reported only when every answer to the same
    /// `questions` proves them (nothing on no or unknown): one case, so the questions are asked
    /// once however many diagnostics hang on them. Nothing in server-only code.
    pub fn ask_shared(&mut self, questions: Vec<Question>, mut yes: Vec<Diagnostic>) {
        debug_assert!(self.types, "{} asks types without Needs::TYPES", self.rule);
        debug_assert!(!questions.is_empty());
        let server = self.server_code();
        yes.retain(|diagnostic| !server.holds(diagnostic.span));
        if yes.is_empty() {
            return;
        }
        self.out
            .pending
            .push(Pending::new(questions, yes, Vec::new(), Vec::new()));
    }
}

/// Runs `rules` on `module`, analyzed into `facts` (and `plans`) under `options`; their
/// diagnostics in source order. A lowered TSRX module is checked like any other: its spans are
/// the `.tsrx` file's, and the tools drop what lands on generated code and the fixes that do not
/// reload as TSRX (`solid_frontend`'s `admit`, ARCHITECTURE.md D11); the compile's own entries
/// (`transform` with checks, `check`) do not run the rules on TSRX.
///
/// With no type layer: the cases a rule left to the type layer ([`CheckCx::ask`]) are resolved
/// as unknown, the rules' fast-facts results ([`run_typed`] keeps them pending).
pub fn run(
    module: &Module<'_>,
    facts: &Facts,
    plans: Option<&Plans>,
    options: &AnalysisOptions<'_>,
    rules: &[RuleSetting],
) -> Vec<Diagnostic> {
    let Checked {
        mut diagnostics,
        pending,
        ..
    } = run_typed(module, facts, plans, options, rules, &Shared::default());
    types::resolve_unknown(&mut diagnostics, &pending);
    diagnostics
}

/// The rules whose outcome, in the run on `shared`, rests on Solid's identity where the host
/// can still ask its resolver for it ([`solid_semantic::host::Alias::OpaqueSolidAsk`], read as
/// kept): those that read a fact built on it ([`Shared::identity_rules`]), when the entry
/// opaque would have answered otherwise (no other reason holds the identity unproven; none
/// then). What those rules found holds only if the host's resolver keeps Solid's packages in
/// place there; otherwise the host checks again with the entry opaque (#86). A rule not listed
/// found what it finds with the entry opaque.
pub fn identity_rules(options: &AnalysisOptions<'_>, shared: &Shared) -> Vec<&'static str> {
    let Some(asked) = shared.asked_solid_host() else {
        return Vec::new();
    };
    let Some(unasked) = options.host.render.solid_unasked() else {
        return Vec::new();
    };
    let unasked =
        solid_semantic::calls::Host::of_bundler(unasked.aliases.known().map(Vec::as_slice))
            .resolved(options.host.redirects());
    if unasked == asked {
        return Vec::new();
    }
    shared.identity_rules()
}

/// What [`run_typed`] found: the diagnostics the facts decide, and the cases that depend on
/// type answers ([`types::Pending`]).
#[derive(Clone, Debug, Default)]
pub struct Checked {
    /// In source order.
    pub diagnostics: Vec<Diagnostic>,
    /// In source order of where they report.
    pub pending: Vec<Pending>,
    /// The questions' tokens that name an import, sorted, without repeats.
    pub imported: Vec<ImportedToken>,
}

/// [`run`], keeping the cases the rules left to the type layer: a host with a type oracle
/// answers their questions and resolves them ([`types::Pending::resolve`]). `shared`: the
/// module's facts slots ([`Shared`]), which a host keeping the module across runs keeps with it.
pub fn run_typed(
    module: &Module<'_>,
    facts: &Facts,
    plans: Option<&Plans>,
    options: &AnalysisOptions<'_>,
    rules: &[RuleSetting],
    shared: &Shared,
) -> Checked {
    let mut out = Checked::default();
    // A pragma TypeScript versions may read apart (`solid_semantic::pragmas::ambiguous`): whether
    // TypeScript checks the file is unknowable, so every rule whose reports rest on it
    // ([`Needs::COVERAGE`]) is silent there, neither reporting nor asking the host.
    let kept: Vec<RuleSetting>;
    let rules = if solid_semantic::pragmas::ambiguous(&module.program) {
        kept = rules
            .iter()
            .filter(|setting| !setting.check.needs().contains(Needs::COVERAGE))
            .copied()
            .collect();
        &kept[..]
    } else {
        rules
    };
    if rules.is_empty() {
        return out;
    }
    for setting in rules {
        let needs = setting.check.needs();
        debug_assert!(
            NEEDS
                .union(Needs::PLANS)
                .union(Needs::TYPES)
                .union(Needs::COVERAGE)
                .contains(needs)
        );
        debug_assert!(
            plans.is_some() || !needs.contains(Needs::PLANS),
            "{} reads the render plans",
            setting.check.rule()
        );
        let mut cx = context(module, facts, plans, options, shared, setting, &mut out);
        setting.check.run(&mut cx);
    }
    let hooked = |pick: fn(Visits) -> bool| -> Vec<&RuleSetting> {
        rules
            .iter()
            .filter(|setting| pick(setting.check.visits()))
            .collect()
    };
    let mut runner = Runner {
        module,
        facts,
        plans,
        options,
        shared,
        components: hooked(|visits| visits.components),
        elements: hooked(|visits| visits.jsx_elements),
        children: hooked(|visits| visits.jsx_children),
        whole: hooked(|visits| visits.jsx_whole_elements),
        calls: hooked(|visits| visits.calls),
        out: &mut out,
    };
    if !(runner.components.is_empty()
        && runner.elements.is_empty()
        && runner.children.is_empty()
        && runner.whole.is_empty()
        && runner.calls.is_empty())
    {
        let components = !runner.components.is_empty();
        let renderers = components && solid_semantic::components::renderers(shared.imports(module));
        model::walk_module(module, components, renderers, &mut runner);
    }
    verify_fixes(&mut out, module, options, shared, rules);
    out.diagnostics
        .sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
    out.pending.sort_by_key(|case| {
        let span = case.span();
        (span.start, span.end)
    });
    out.imported.sort();
    out.imported.dedup();
    out
}

/// Turns the suggestions the rules made [`Suggestion::verified`] into fix gates (research 2.3,
/// T1 and T4), and clears their mark: in a file TypeScript does not check
/// ([`types::TypeScope::Unchecked`]) each is offered as it is, nothing to compare; in one it may
/// check, each is gated on its [`types::Ask::Verify`] question, a diagnostic reported outright
/// becoming a case with no question of its own; where TypeScript versions may read the file's
/// pragmas apart (`solid_semantic::pragmas::ambiguous`), each is withheld (the type layer reads
/// them as one version does). A rule that does not declare [`Needs::TYPES`] cannot ask: its
/// verified suggestions are withheld in a file TypeScript may check.
fn verify_fixes(
    out: &mut Checked,
    module: &Module<'_>,
    options: &AnalysisOptions<'_>,
    shared: &Shared,
    rules: &[RuleSetting],
) {
    let marked = |diagnostic: &Diagnostic| diagnostic.suggestions.iter().any(|fix| fix.verify);
    if !out.diagnostics.iter().any(marked)
        && !out.pending.iter().any(|case| {
            case.yes
                .iter()
                .chain(&case.no)
                .chain(&case.unknown)
                .any(marked)
        })
    {
        return;
    }
    // `None`: withheld; `Some(false)`: offered; `Some(true)`: asked.
    let ask = if solid_semantic::pragmas::ambiguous(&module.program) {
        None
    } else {
        Some(shared.type_scope(&module.program, options) != types::TypeScope::Unchecked)
    };
    let asks = |code: &str| {
        let asks = rules.iter().any(|setting| {
            setting.check.rule() == code && setting.check.needs().contains(Needs::TYPES)
        });
        debug_assert!(asks, "{code} verifies a suggestion without Needs::TYPES");
        asks
    };
    // Clears the marks of `diagnostic`'s suggestions; the verified ones, by what `ask` says
    // of them.
    let settle = |diagnostic: &mut Diagnostic, asked: &mut Vec<Suggestion>| {
        let ask = ask.filter(|_| diagnostic.suggestions.iter().any(|fix| fix.verify));
        let ask = match ask {
            Some(true) if !asks(diagnostic.code) => None,
            ask => ask,
        };
        diagnostic.suggestions.retain_mut(|fix| {
            if !std::mem::take(&mut fix.verify) {
                return true;
            }
            match ask {
                None => false,
                Some(false) => true,
                Some(true) => {
                    if !asked.contains(fix) {
                        asked.push(fix.clone());
                    }
                    true
                }
            }
        });
    };
    let gate = |case: &mut Pending, asked: Vec<Suggestion>| {
        for fix in asked {
            let question = Question::verify(&fix);
            case.gate(fix, question.into_iter().collect());
        }
    };
    let mut kept = Vec::with_capacity(out.diagnostics.len());
    for mut diagnostic in std::mem::take(&mut out.diagnostics) {
        if !marked(&diagnostic) {
            kept.push(diagnostic);
            continue;
        }
        let mut asked = Vec::new();
        settle(&mut diagnostic, &mut asked);
        if asked.is_empty() {
            kept.push(diagnostic);
            continue;
        }
        // Reported whatever the answers: every outcome holds it.
        let mut case = Pending::new(
            Vec::new(),
            vec![diagnostic.clone()],
            vec![diagnostic.clone()],
            vec![diagnostic],
        );
        gate(&mut case, asked);
        out.pending.push(case);
    }
    out.diagnostics = kept;
    for case in &mut out.pending {
        if !case
            .yes
            .iter()
            .chain(&case.no)
            .chain(&case.unknown)
            .any(marked)
        {
            continue;
        }
        let mut asked = Vec::new();
        for diagnostic in case
            .yes
            .iter_mut()
            .chain(&mut case.no)
            .chain(&mut case.unknown)
        {
            settle(diagnostic, &mut asked);
        }
        gate(case, asked);
    }
}

/// The shared walk's hooks, dispatched to the checks that asked for them.
struct Runner<'r, 'c, 'a> {
    module: &'c Module<'a>,
    facts: &'c Facts,
    plans: Option<&'c Plans>,
    options: &'c AnalysisOptions<'c>,
    shared: &'c Shared,
    components: Vec<&'r RuleSetting>,
    elements: Vec<&'r RuleSetting>,
    children: Vec<&'r RuleSetting>,
    whole: Vec<&'r RuleSetting>,
    calls: Vec<&'r RuleSetting>,
    out: &'r mut Checked,
}

impl<'a> model::Hooks<'a> for Runner<'_, '_, 'a> {
    fn component(
        &mut self,
        component: ComponentFn<'_, 'a>,
        shape: solid_semantic::components::Shape,
    ) {
        // Shaped like a component, but only ever called where the compiler re-evaluates it:
        // its body runs again on every change it reads, which no component rule assumes.
        let rerendered = self.shared.rerendered(self.module, self.facts);
        if rerendered.contains(component.node_id()) {
            return;
        }
        // The checks run first, into the output. A candidate is a component; a function excluded
        // by its name only keeps what they said only when a proven Solid render site renders it
        // (`Shape::decide`), asked of the call graph only when they said something, so the call
        // graph is built for a report, not for every lowercase function with JSX.
        let marks = (
            self.out.diagnostics.len(),
            self.out.pending.len(),
            self.out.imported.len(),
        );
        for setting in &self.components {
            let mut cx = context(
                self.module,
                self.facts,
                self.plans,
                self.options,
                self.shared,
                setting,
                self.out,
            );
            setting.check.component(&mut cx, component);
        }
        if marks
            == (
                self.out.diagnostics.len(),
                self.out.pending.len(),
                self.out.imported.len(),
            )
            || shape == solid_semantic::components::Shape::Candidate
        {
            return;
        }
        let Some(setting) = self.components.first() else {
            return;
        };
        let (module, facts, plans, options, shared) = (
            self.module,
            self.facts,
            self.plans,
            self.options,
            self.shared,
        );
        let out = &mut *self.out;
        let component_shape = shape.decide(|| {
            context(module, facts, plans, options, shared, setting, out)
                .calls()
                .function_use(component.node_id())
        });
        if !component_shape {
            self.out.diagnostics.truncate(marks.0);
            self.out.pending.truncate(marks.1);
            self.out.imported.truncate(marks.2);
        }
    }

    fn jsx_element(&mut self, element: &JSXOpeningElement<'a>) {
        for setting in &self.elements {
            let mut cx = context(
                self.module,
                self.facts,
                self.plans,
                self.options,
                self.shared,
                setting,
                self.out,
            );
            setting.check.jsx_element(&mut cx, element);
        }
    }

    fn jsx_whole_element(&mut self, element: &JSXElement<'a>) {
        for setting in &self.whole {
            let mut cx = context(
                self.module,
                self.facts,
                self.plans,
                self.options,
                self.shared,
                setting,
                self.out,
            );
            setting.check.jsx_whole_element(&mut cx, element);
        }
    }

    fn jsx_child(&mut self, child: &JSXChild<'a>, scope: ScopeId) {
        for setting in &self.children {
            let mut cx = context(
                self.module,
                self.facts,
                self.plans,
                self.options,
                self.shared,
                setting,
                self.out,
            );
            setting.check.jsx_child(&mut cx, child, scope);
        }
    }

    fn call(&mut self, call: &CallExpression<'a>) {
        for setting in &self.calls {
            let mut cx = context(
                self.module,
                self.facts,
                self.plans,
                self.options,
                self.shared,
                setting,
                self.out,
            );
            setting.check.call(&mut cx, call);
        }
    }
}

fn context<'c, 'a>(
    module: &'c Module<'a>,
    facts: &'c Facts,
    plans: Option<&'c Plans>,
    options: &'c AnalysisOptions<'c>,
    shared: &'c Shared,
    setting: &RuleSetting,
    out: &'c mut Checked,
) -> CheckCx<'c, 'a> {
    CheckCx {
        module,
        facts,
        plans,
        options,
        shared,
        rule: setting.check.rule(),
        severity: setting.severity,
        types: setting.check.needs().contains(Needs::TYPES),
        coverage: setting.check.needs().contains(Needs::COVERAGE),
        out,
    }
}
