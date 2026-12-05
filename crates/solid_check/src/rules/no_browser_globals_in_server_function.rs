//! `solid/no-browser-globals-in-server-function`: a read of the browser's `document` that runs
//! every time a server function's body runs (eslint-plugin-solid's rule of the same name, MIT,
//! narrowed to what the facts prove).
//!
//! **What it reports.** An identifier `document` that no binding declares, read in the body of
//! a function the server-function pass extracts ([`CheckCx::server_functions`]: the pass's own
//! sites under the host's directive), where that read is the body's first evaluation not
//! proven to complete normally (the effects oracle, [`CheckCx::effects`]: everything evaluated
//! before it, from the body's start, provably completes, so nothing before it can stop the
//! body), and the mode facts say it runs in the server build (`CheckCx::reach`, `Run::Runs`:
//! the place the function is created, and every condition on the way, folds in its favour). On
//! the server the function's body is registered and called by the runtime; evaluating an
//! unresolvable reference throws `ReferenceError: document is not defined`. Only the first such
//! read of a body can run: it throws.
//!
//! **What the host must attest** (silent otherwise):
//! - that the server-function pass runs on the module (`RenderConfig::server_directive` known
//!   and set: a project's `serverDirective`, the Vite plugin's `serverFunctions` per module); a
//!   project that does not say is not assumed to run one;
//! - that nothing installs DOM globals on the server (`RenderConfig::server_installs_dom` known
//!   `false`: the project's manifests read, no DOM implementation among its packages, no
//!   preload; `solid_project::installs`).
//!
//! **Why only `document`.** The rule claims the read throws, so the name must be absent from
//! every server runtime Solid 2.0.4 publishes a condition for: Node, Bun, Deno (1 and 2) and
//! workerd define no `document`. `window` is defined by Deno 1; `localStorage`, `location`,
//! `alert`, `caches` and `navigator` by some runtime or under a runtime flag (sol-pr21 P1): a
//! read of those may succeed, so none is reported. The runtime a host names
//! (`RenderConfig::server_runtime`) is a build target (Vite's `ssr.target`), not the
//! deployment's, so it proves no other name absent.
//!
//! **What it leaves out** (silence, never a guess):
//! - a read after anything not proven to complete: a call (`await Promise.reject(1)`, a helper
//!   that always throws, `await new Promise(() => {})`), a member read, `await` of anything but
//!   a primitive literal, a loop, `try` or `switch` (past its first test), a branch the mode
//!   facts do not decide, an earlier `document` read, a read of a top-level `var` or function
//!   (or of a function declared in a top-level block, outside it, Annex B) in a file that may
//!   be a classic script (the global object's property), any read in a file with a `with`; and a
//!   read the mode facts do not prove runs in the server build (any `Unknown`, whatever its
//!   reason);
//! - a read inside a nested function or class (whether and when it runs is the callee's), in
//!   the function's parameters (a default runs only without an argument), in JSX (the
//!   renderer's), `typeof document` (no lookup throws). One callback is followed (#88, fact
//!   C4): where the body's first evaluation not proven to complete is the method read of
//!   `[…].m(fn)`, an array literal written in place with at least one element and no spread
//!   or hole, `m` one of `forEach`, `map`, `some`, `every`, `find`, `findIndex`, `findLast`,
//!   `findLastIndex` or `flatMap` (each calls its callback for an element of a non-empty dense
//!   array before anything else can stop it), given exactly `fn`, a function literal the call
//!   facts say runs now (`Calls::when`: `When::Now` with no site, an array method's callback on
//!   an array the realm made) whose parameters are plain names: the read is reported when it is
//!   `fn`'s body's first evaluation not proven to complete. This rests on the call facts' core
//!   premise, the realm's array methods intact (not the effects oracle's, which judges every
//!   member read); `filter` is left out, a built-in the constants already refuse to fold through
//!   (`Why::Builtins`, sol-pr76 §3), and so are `reduce`, `reduceRight`, `sort` and `toSorted`,
//!   which call nothing for a one-element array;
//! - a module-level directive (its exports are the server functions; not followed), a
//!   generator (its body runs when iterated);
//! - a module that may install the global itself: one that references `global`, `globalThis`
//!   or `require` (unresolved, any form), has a side-effect-only import (`import "x"`), imports
//!   a known DOM installer (`solid_semantic::host::DOM_INSTALLERS`) or calls `import()`;
//! - a test runner's module (`Host::test_module`, `Unbuilt::TestRunner`): the runner's
//!   environment (Vitest's `jsdom`) may define `document`;
//! - a module that names `@solidjs/web` where a redirect of Solid's packages may apply
//!   (`CheckCx::solid_host`): the mode facts' `isServer` fold is by specifier, and an import of
//!   Solid is proven initialized only for Solid's own packages;
//! - a module above the depth gate.
//!
//! **Not TypeScript's.** Without the DOM library TypeScript already rejects `document`
//! (TS2304/TS2584, "Cannot find name"), and with it a call or `new` of `document` (TS2349,
//! TS2351): the rule reports only through the gate (`report_where_accepted_anywhere`,
//! `Ask::Rejected` on those codes at the token), so only where TypeScript is known to accept the
//! token, or does not check the file at all. With no type layer and a file it may check, nothing.

use oxc_ast::ast::{
    ArrayExpressionElement, ArrowFunctionBody, ArrowFunctionExpression, BindingPattern,
    CallExpression, Class, Expression, Function, FunctionBody, ImportExpression,
};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use solid_kernel::Span;
use solid_semantic::Needs;
use solid_semantic::calls::{Calls, When};
use solid_semantic::effects::{Ask, Builds, Effect, Kind, Runs};
use solid_semantic::host::{Known, Unbuilt, dom_installer};
use solid_semantic::imports::Declarations;
use solid_semantic::modes::Run;

use crate::{Check, CheckCx};

pub struct NoBrowserGlobalsInServerFunction;

pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoBrowserGlobalsInServerFunction, crate::Presets::v2(2, 2));

/// The one global the rule reports: absent from every server runtime (module documentation).
const GLOBAL: &str = "document";

/// TypeScript's own diagnostics at the token: Cannot find name (TS2304, TS2552, TS2584), not
/// callable (TS2349), not constructable (TS2351).
const TYPESCRIPT: [u32; 5] = [2304, 2349, 2351, 2552, 2584];

const MESSAGE: &str = "`document` does not exist on the server: this server function runs there, nothing before this read can stop its body, and the read throws `ReferenceError: document is not defined` every time the body runs. Read what you need on the client and pass it in as an argument";

impl Check for NoBrowserGlobalsInServerFunction {
    fn rule(&self) -> &'static str {
        "solid/no-browser-globals-in-server-function"
    }

    fn description(&self) -> &'static str {
        "A read of `document` that runs every time a server function's body runs: no server runtime defines it, so it throws (only where the host attests the server-function pass and no DOM shim, and TypeScript accepts the token)"
    }

    /// The type layer only for the gate (`Ask::Rejected`).
    fn needs(&self) -> Needs {
        Needs::TYPES | Needs::COVERAGE
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // Cheap first: the name's text, the host's attestations, the directive's text, the
        // depth gate.
        if !cx.source().contains(GLOBAL) {
            return;
        }
        // A test runner's module: the runner's environment may define `document`.
        if matches!(cx.module_build(), Err(Unbuilt::TestRunner)) {
            return;
        }
        let render = cx.render_config();
        // The host attests that the pass runs on the module, and that nothing installs a DOM
        // on the server.
        let Some(Some(directive)) = render.server_directive.known() else {
            return;
        };
        if render.server_installs_dom != Known::Known(false) {
            return;
        }
        // A module that may install the global itself (`Object.assign(global, …)`, a shim's
        // `require`, `import "global-jsdom/register"`): silent. `import()` is read by the walk.
        let unresolved = cx.facts.scoping.root_unresolved_references();
        if ["global", "globalThis", "require"]
            .iter()
            .any(|name| unresolved.contains_key(*name))
            || installs(cx.import_declarations())
        {
            return;
        }
        if !cx.source().contains(directive.as_str()) || cx.depth().is_err() {
            return;
        }
        // The mode facts fold `isServer` by its specifier: where a redirect may apply
        // (`CheckCx::solid_host`), a guard on it proves nothing. (The effects oracle proves an
        // import of Solid's own packages initialized only where no redirect may apply.)
        if cx.source().contains("@solidjs/web") && cx.solid_host().unproven.is_some() {
            return;
        }
        let reads = {
            let sites = cx.server_functions(directive);
            if sites.is_empty() {
                return;
            }
            let mut find = Find {
                sites,
                effects: cx.effects(),
                calls: cx.calls(),
                reads: Vec::new(),
                dynamic_import: false,
            };
            find.visit_program(&cx.module.program);
            if find.dynamic_import {
                return;
            }
            find.reads
        };
        for span in reads {
            // The place the function is created, and every condition on the way.
            if cx.reach(span).server != Run::Runs {
                continue;
            }
            let diagnostic = cx.diagnostic(span, MESSAGE, Vec::new());
            cx.report_where_accepted_anywhere(&TYPESCRIPT, span, diagnostic);
        }
    }
}

/// Whether a value import may install a global: a side-effect-only import (`import "x"`), or
/// any import of a known DOM installer (one pass over the declarations).
fn installs(declarations: &Declarations) -> bool {
    declarations.iter().any(|declaration| {
        !declaration.type_only
            && (declaration.specifiers == 0 || dom_installer(&declaration.source))
    })
}

/// The question asked of each extracted body: its own evaluation in the server build, where an
/// `await` that resumes does not stop it.
const ASK: Ask = Ask {
    builds: Builds::Server,
    suspends: false,
};

/// One walk of the module: each extracted function's body asked for its first evaluation not
/// proven to complete normally ([`CheckCx::effects`]), kept when it is a `document` read (or
/// the method read of an array callback that runs now, whose body's first is: [`callback`]).
struct Find<'p, 'r, 'c, 'a> {
    /// The pass's sites, sorted.
    sites: &'p [NodeId],
    effects: crate::Effects<'r, 'c, 'a>,
    calls: &'p Calls,
    reads: Vec<Span>,
    /// The module calls `import()` (it may load a shim).
    dynamic_import: bool,
}

impl Find<'_, '_, '_, '_> {
    fn site<'a>(&mut self, node: NodeId, body: Option<&'a FunctionBody<'a>>) {
        if self.sites.binary_search(&node).is_err() {
            return;
        }
        let Some(body) = body else {
            return;
        };
        match self.effects.body(ASK, body) {
            Effect::Runs(Runs {
                span,
                kind: Kind::Global(name),
            }) if name == GLOBAL => self.reads.push(span),
            Effect::Runs(Runs {
                span,
                kind: Kind::Getter,
            }) => {
                let mut search = MethodCall {
                    getter: span,
                    calls: self.calls,
                    effects: &self.effects,
                    done: false,
                    read: None,
                };
                search.visit_function_body(body);
                self.reads.extend(search.read);
            }
            _ => {}
        }
    }
}

/// The array methods that call their callback for some element of a non-empty dense array
/// before anything else they do can stop them (see the module documentation).
const CALLING: [&str; 9] = [
    "every",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flatMap",
    "forEach",
    "map",
    "some",
];

/// A callback's body: a block, or an arrow's expression.
enum Body<'b, 'a> {
    Block(&'b FunctionBody<'a>),
    Expression(&'b Expression<'a>),
}

/// The callback of `[…].m(fn)` when that call surely runs it (see the module documentation):
/// a function literal [`Calls::when`] says runs now, with no site, whose parameters bind plain
/// names; its body.
fn callback<'b, 'a>(call: &'b CallExpression<'a>, calls: &Calls) -> Option<Body<'b, 'a>> {
    let Expression::StaticMemberExpression(member) = &call.callee else {
        return None;
    };
    let Expression::ArrayExpression(array) = member.object.without_parentheses() else {
        return None;
    };
    let dense = !array.elements.is_empty()
        && array.elements.iter().all(|element| {
            !matches!(
                element,
                ArrayExpressionElement::SpreadElement(_) | ArrayExpressionElement::Elision(_)
            )
        });
    if call.optional
        || member.optional
        || !dense
        || !CALLING.contains(&member.property.name.as_str())
    {
        return None;
    }
    let [argument] = call.arguments.as_slice() else {
        return None;
    };
    let (node, parameters, body) = match argument.as_expression()?.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) => (
            arrow.node_id(),
            &arrow.params,
            match &arrow.body {
                ArrowFunctionBody::FunctionBody(body) => Body::Block(body),
                body => Body::Expression(body.as_expression()?),
            },
        ),
        Expression::FunctionExpression(function) => (
            function.node_id(),
            &function.params,
            Body::Block(function.body.as_deref()?),
        ),
        _ => return None,
    };
    let function = calls.function(node)?;
    let plain = parameters.rest.is_none()
        && parameters.items.iter().all(|item| {
            item.initializer.is_none()
                && matches!(item.pattern, BindingPattern::BindingIdentifier(_))
        });
    (plain && calls.when(function) == When::Now && calls.sites(function).is_empty()).then_some(body)
}

/// The call whose callee is the member read at `getter`, in a body's own code (nested
/// functions and classes are not entered: the body's first evaluation is its own), and the
/// `document` read its callback's body evaluates first ([`callback`]).
struct MethodCall<'p, 'r, 'c, 'a> {
    getter: Span,
    calls: &'p Calls,
    effects: &'p crate::Effects<'r, 'c, 'a>,
    done: bool,
    read: Option<Span>,
}

impl<'a> Visit<'a> for MethodCall<'_, '_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if self.done {
            return;
        }
        if let Expression::StaticMemberExpression(member) = &call.callee
            && member.span == self.getter
        {
            self.done = true;
            if let Some(body) = callback(call, self.calls)
                && let Effect::Runs(Runs {
                    span,
                    kind: Kind::Global(name),
                }) = match body {
                    Body::Block(body) => self.effects.body(ASK, body),
                    Body::Expression(expression) => self.effects.expression(ASK, expression),
                }
                && name == GLOBAL
            {
                self.read = Some(span);
            }
            return;
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}
}

impl<'a> Visit<'a> for Find<'_, '_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        // A generator's body runs when it is iterated, not when it is called.
        if !function.generator {
            self.site(function.node_id(), function.body.as_deref());
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.site(arrow.node_id(), arrow.get_function_body());
        walk::walk_arrow_function_expression(self, arrow);
    }

    fn visit_import_expression(&mut self, import: &ImportExpression<'a>) {
        self.dynamic_import = true;
        walk::walk_import_expression(self, import);
    }
}
