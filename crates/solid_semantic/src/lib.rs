//! Facts about a module, computed once on the untouched tree.
//!
//! Facts own their data and refer to the tree by `NodeId` and `SymbolId`, never by reference,
//! so nothing here can observe a tree that a later pass has changed.

pub use oxc_semantic::Scoping;
use oxc_semantic::{SemanticBuilder, Stats};
use solid_syntax::Module;

pub mod bindings;
pub mod called;
pub mod calls;
pub mod components;
pub mod current;
pub mod dce;
pub mod defaults;
pub mod depth;
pub mod effects;
pub mod entities;
pub mod evaluation;
pub mod events;
pub mod host;
pub mod imports;
pub mod in_place;
pub mod jsx;
pub mod lazy;
pub mod modes;
pub mod names;
pub mod origins;
pub mod pragmas;
// no-unused-signal: begin
pub mod prop_constancy;
pub mod signal_tuples;
pub mod snapshots;
// no-unused-signal: end
pub mod refresh;
pub mod retained;
// no-unassigned-vars:begin
pub mod script;
// no-unassigned-vars:end
pub mod server;
pub mod shadowing;
pub mod show;
pub mod static_value;
pub mod values;
pub mod written;

pub use bindings::{BindingFacts, StaticValues, Visible};
pub use calls::{
    Calls, Escapes, FnId, FunctionUse, Host, PrimitiveCall, Reach, Redirected, Region, Rendered,
    Role, SolidPackage, SolidPrimitive,
};
pub use components::ComponentShapes;
pub use imports::{Import, Imports, is_solid_module};
pub use jsx::{Dynamic, Extents, JsxFacts};
pub use lazy::{LazySite, LazySites};
pub use modes::Modes;
pub use names::TakenNames;
pub use origins::{Holds, Origins, Primitive};
pub use refresh::{Component, RefreshFacts, RefreshMode, RefreshOptions, Registration, Signature};
pub use server::{ServerFacts, ServerOnly, ServerOptions};
pub mod source_names;
pub mod stamps;
pub use shadowing::{BuiltinShadowing, Shadowing};
pub use show::{Fallback, ShowChildren, ShowFacts, ShowForm, ShowLowering};
pub use source_names::{OptionsSlot, SourceName, SourceNames};
pub use stamps::Stamps;
pub use static_value::StaticValue;
pub use values::{Const, Source, Value, Values};

/// Which facts a caller needs. Analysis computes only these (and what they depend on).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Needs(u32);

impl Needs {
    pub const SCOPING: Self = Self(1);
    pub const JSX: Self = Self(2);
    pub const LAZY: Self = Self(4);
    pub const REFRESH: Self = Self(8);
    pub const SERVER: Self = Self(16);
    pub const SOURCE_NAMES: Self = Self(32);
    pub const DCE: Self = Self(64);
    /// The binding visible at each evaluable identifier of a JSX root, in the analyzed mode.
    pub const STATIC_VALUES: Self = Self(256);
    /// Every name a binding or reference spells, for generated names to avoid.
    pub const TAKEN_NAMES: Self = Self(512);
    /// Whether each JSX tag spelled like a built-in names a binding.
    pub const BUILTIN_SHADOWING: Self = Self(1024);
    /// The render plans of the JSX roots (built by `solid_plan`, after analysis).
    pub const PLANS: Self = Self(2048);
    /// The `<Show>` elements `lowerShow` rewrites (empty unless `AnalysisOptions::lower_show`).
    pub const SHOW: Self = Self(4096);
    /// Not a fact: a check that may ask the type layer a question (`solid_check::types`). The
    /// analysis computes nothing for it; a host with a type oracle answers the questions, one
    /// without resolves them as unknown (the check's fast-facts result).
    pub const TYPES: Self = Self(8192);
    /// Not a fact: a check whose reports in a file rest on whether TypeScript checks it, or
    /// accepts the code (`solid_check`'s `CheckCx::type_scope` and the gates built on it). Where
    /// the host cannot know the workspace's programs (no repository bounds them), such a check
    /// reports less, and the host's notice names it. The analysis computes nothing for it.
    pub const COVERAGE: Self = Self(16384);

    /// Both sets of flags (`|`, usable in constants).
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether every flag is one of `allowed`'s.
    fn within(self, allowed: Self) -> bool {
        self.0 & !allowed.0 == 0
    }
}

impl std::ops::BitOr for Needs {
    type Output = Self;
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Everything facts (`analyze`) and render plans (`solid_plan::build`) depend on, and nothing
/// else: the key under which a module's analysis can be shared.
///
/// Printing options (`dev`, `hydratable`, source maps, delegation, effect wrappers, names,
/// quoting) are not here, and the crates that read this type cannot name the emitters' option
/// types (`solid_emit_dom`, `solid_emit_ssr` and `solid_passes` sit above them), so analysis
/// cannot read them. What an output mode changes about meaning is spelled out as fields
/// instead: conditional memoization, the universal renderer's attribute and condition rules,
/// the dynamic mode's DOM tags. The DOM and SSR transforms of one module share a key unless
/// their `wrapConditionals`, memo helper or `lowerShow` module differ. Two compiles whose
/// `AnalysisOptions` are equal get the same facts and plans whatever their output mode
/// (`solid_compile`'s `tests/analysis.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnalysisOptions<'o> {
    /// The comment text that marks a JSX expression static, `@static` by default.
    pub static_marker: &'o str,
    pub refresh: RefreshOptions,
    pub server: ServerOptions<'o>,
    /// The built-in component names (`For`, `Show`, ...): imported from the runtime unless a
    /// binding shadows them (`builtIns`).
    pub built_ins: &'o [String],
    /// `lowerShow` rewrites `<Show>` imported from the runtime or this module (it takes effect
    /// with `wrapConditionals` and a memo wrapper): that module.
    pub lower_show: Option<&'o str>,
    /// Memoize the tests of conditional holes (`wrapConditionals`).
    pub wrap_conditionals: bool,
    /// A memo helper is configured (`memoWrapper`): with [`AnalysisOptions::universal`], what a
    /// lowered fragment's dynamic child reads as.
    pub memo_wrapper: bool,
    /// Plan what the universal emitter reads beyond the rest: every attribute as written (the
    /// removed 1.x forms and `_hk` too), and a child hole's conditions decided on the branches
    /// as they are once their JSX is lowered (the universal transform lowers it first).
    pub universal: bool,
    /// Dynamic mode (with [`AnalysisOptions::universal`]): the native tags the DOM renderer lays
    /// out, compared as written. Every other native element is the universal renderer's, and
    /// one that a component or fragment holds under a DOM element is left for it.
    pub dom_elements: Option<&'o [String]>,
    /// What the host knows of the project ([`host`]): TypeScript coverage and the render
    /// configuration. No fact or plan reads it; the rules do. Not part of the analysis's
    /// identity ([`AnalysisOptions::facts_key`]).
    pub host: host::Host<'o>,
}

impl<'o> AnalysisOptions<'o> {
    /// The options the facts and plans depend on: these without [`AnalysisOptions::host`],
    /// which only the rules read. Two analyses with equal keys are the same analysis.
    pub fn facts_key(&self) -> AnalysisOptions<'o> {
        AnalysisOptions {
            host: host::Host::default(),
            ..*self
        }
    }

    /// Whether the universal renderer lays out the native element `tag`.
    pub fn universal_tag(&self, tag: &str) -> bool {
        self.universal
            && !self
                .dom_elements
                .is_some_and(|elements| elements.iter().any(|element| element == tag))
    }
}

impl Default for AnalysisOptions<'_> {
    fn default() -> Self {
        Self {
            static_marker: "@static",
            refresh: RefreshOptions::default(),
            server: ServerOptions::default(),
            built_ins: &[],
            lower_show: None,
            wrap_conditionals: false,
            memo_wrapper: false,
            universal: false,
            dom_elements: None,
            host: host::Host::default(),
        }
    }
}

pub struct Facts {
    /// Shared by every fact; not compared by `Debug` (the facts built from it are).
    pub scoping: Scoping,
    jsx: Option<JsxFacts>,
    lazy: Option<LazySites>,
    refresh: Option<RefreshFacts>,
    source_names: Option<SourceNames>,
    server: Option<ServerFacts>,
    dce: Option<dce::DceFacts>,
    static_values: Option<StaticValues>,
    taken_names: Option<TakenNames>,
    builtin_shadowing: Option<BuiltinShadowing>,
    show: Option<ShowFacts>,
}

/// The facts computed, scoping aside (summarized by its counts); the facts that do not implement
/// `Debug` say only whether they were computed.
impl std::fmt::Debug for Facts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Facts")
            .field(
                "scoping",
                &(self.scoping.symbols_len(), self.scoping.scopes_len()),
            )
            .field("jsx", &self.jsx)
            .field("lazy", &self.lazy.is_some())
            .field("refresh", &self.refresh.is_some())
            .field("source_names", &self.source_names.is_some())
            .field("server", &self.server.is_some())
            .field("dce", &self.dce.is_some())
            .field("static_values", &self.static_values)
            .field("taken_names", &self.taken_names)
            .field("builtin_shadowing", &self.builtin_shadowing)
            .field("show", &self.show)
            .finish()
    }
}

impl Facts {
    /// The scopes these facts were computed on, for another analysis of the same tree.
    pub fn into_scoping(self) -> Scoping {
        self.scoping
    }

    pub fn show(&self) -> &ShowFacts {
        self.show
            .as_ref()
            .expect("analysis was not asked for Needs::SHOW")
    }

    /// The `<Show>` lowering facts this analysis built for a lowering compile (`lower_show` set
    /// in `options`, the options it ran under, and [`Needs::SHOW`] asked); `None` otherwise.
    pub fn lowered_show(&self, options: &AnalysisOptions<'_>) -> Option<&ShowFacts> {
        options.lower_show.and(self.show.as_ref())
    }

    pub fn jsx(&self) -> &JsxFacts {
        self.jsx
            .as_ref()
            .expect("analysis was not asked for Needs::JSX")
    }

    pub fn lazy(&self) -> &LazySites {
        self.lazy
            .as_ref()
            .expect("analysis was not asked for Needs::LAZY")
    }

    pub fn refresh(&self) -> &RefreshFacts {
        self.refresh
            .as_ref()
            .expect("analysis was not asked for Needs::REFRESH")
    }

    pub fn source_names(&self) -> &SourceNames {
        self.source_names
            .as_ref()
            .expect("analysis was not asked for Needs::SOURCE_NAMES")
    }

    pub fn server(&self) -> &ServerFacts {
        self.server
            .as_ref()
            .expect("analysis was not asked for Needs::SERVER")
    }

    /// `None` when nothing is replaced on the client, so nothing can be orphaned.
    pub fn dce(&self) -> Option<&dce::DceFacts> {
        self.dce.as_ref()
    }

    pub fn static_values(&self) -> &StaticValues {
        self.static_values
            .as_ref()
            .expect("analysis was not asked for Needs::STATIC_VALUES")
    }

    pub fn taken_names(&self) -> &TakenNames {
        self.taken_names
            .as_ref()
            .expect("analysis was not asked for Needs::TAKEN_NAMES")
    }

    pub fn builtin_shadowing(&self) -> &BuiltinShadowing {
        self.builtin_shadowing
            .as_ref()
            .expect("analysis was not asked for Needs::BUILTIN_SHADOWING")
    }
}

/// Capacities for the semantic builder, from the source length: about the 90th percentile of
/// the corpus's counts per byte (nodes 0.20, scopes 0.009, symbols 0.017, references 0.028).
/// They only size the tables, so a denser module grows them instead; counting exactly would
/// cost one more walk of the whole tree.
fn estimated_stats(source_len: usize) -> Stats {
    let per = |bytes: usize| u32::try_from(source_len / bytes + 16).unwrap_or(u32::MAX);
    Stats::new(per(5), per(110), per(60), per(36))
}

/// Whether [`analyze`] builds scopes for `needs`: always, unless the server fact is the only one
/// asked for and this file gives it nothing to read them for; node ids then stay the parser's,
/// which are just as unique.
pub fn needs_scoping(module: &Module<'_>, needs: Needs, options: &AnalysisOptions<'_>) -> bool {
    let server_only = needs.contains(Needs::SERVER) && needs.within(Needs::SERVER | Needs::DCE);
    !server_only || server::reads_scopes(module, &options.server)
}

/// The module's scopes and symbols, as every fact family reads them (it numbers the tree's
/// nodes too).
pub fn build_scoping(module: &Module<'_>) -> Scoping {
    SemanticBuilder::new()
        .with_build_nodes(false)
        .with_stats(estimated_stats(module.source().len()))
        .build(&module.program)
        .semantic
        .into_scoping()
}

/// Computes the facts `needs` asks for. Scopes are built unless [`needs_scoping`] says they are
/// not read.
pub fn analyze(module: &Module<'_>, needs: Needs, options: &AnalysisOptions<'_>) -> Facts {
    let scoping = if needs_scoping(module, needs, options) {
        build_scoping(module)
    } else {
        Scoping::default()
    };
    analyze_scoped(module, scoping, needs, options)
}

/// [`analyze`] on scopes already built for this tree ([`build_scoping`], or the empty scoping
/// when [`needs_scoping`] is false): what a caller that keeps the scoping between analyses of
/// one tree (`solid_compile::Session`) calls.
pub fn analyze_scoped(
    module: &Module<'_>,
    scoping: Scoping,
    needs: Needs,
    options: &AnalysisOptions<'_>,
) -> Facts {
    let show = needs
        .contains(Needs::SHOW)
        .then(|| match options.lower_show {
            Some(module_name) => show::analyze(
                module,
                // A TSRX tree holds `<Show>` elements the source does not spell.
                module.is_tsrx() || module.source().contains("Show"),
                &scoping,
                module_name,
                options.built_ins,
                options.static_marker,
            ),
            None => ShowFacts::default(),
        });
    let jsx = needs
        .contains(Needs::JSX)
        .then(|| jsx::analyze(module, &scoping, options, show.as_ref()));
    let lazy = needs
        .contains(Needs::LAZY)
        .then(|| lazy::analyze(&module.program, &scoping));
    let refresh = needs
        .contains(Needs::REFRESH)
        .then(|| refresh::analyze(module, &scoping, &options.refresh));
    let source_names = needs
        .contains(Needs::SOURCE_NAMES)
        .then(|| source_names::analyze(&module.program, &scoping));
    let server = needs
        .contains(Needs::SERVER)
        .then(|| server::analyze(module, &scoping, &options.server));
    let dce = server
        .as_ref()
        .filter(|server| needs.contains(Needs::DCE) && server.replaces_on_client(&options.server))
        .map(|server| dce::analyze(&module.program, &scoping, server));
    // Static values need the reassigned names of the same scan that finds the taken names.
    let (taken_names, static_values) =
        if needs.contains(Needs::TAKEN_NAMES) || needs.contains(Needs::STATIC_VALUES) {
            let (taken, reassigned) = names::scan(&module.program, show.as_ref());
            let static_values = needs
                .contains(Needs::STATIC_VALUES)
                .then(|| bindings::analyze(&module.program, &scoping, &reassigned, show.as_ref()));
            (
                needs.contains(Needs::TAKEN_NAMES).then_some(taken),
                static_values,
            )
        } else {
            (None, None)
        };
    let builtin_shadowing = needs
        .contains(Needs::BUILTIN_SHADOWING)
        .then(|| shadowing::analyze(&module.program, &scoping, options.built_ins));
    Facts {
        scoping,
        jsx,
        lazy,
        refresh,
        source_names,
        server,
        dce,
        static_values,
        taken_names,
        builtin_shadowing,
        show,
    }
}
