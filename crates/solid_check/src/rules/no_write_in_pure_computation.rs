//! `solid/no-write-in-pure-computation`: a signal's or a store's setter called directly in a
//! pure owned scope: `createMemo`'s compute function, the compute half of `createEffect` or
//! `createRenderEffect`, or a component's setup (eslint-plugin-solid's rule of the same name).
//! Solid 2.0.4's development build throws there (`REACTIVE_WRITE_IN_OWNED_SCOPE`: `setSignal`
//! and `storeSetter` reject a write while an owner that allows children runs, outside a ref
//! callback or a disposal): a pure scope that writes what it, or what reads it, depends on is an
//! update cycle.
//!
//! Decided only from the call-graph facts' confident core (`solid_semantic::calls`,
//! `CheckCx::calls`); anything they leave unknown is silent.
//!
//! - **The scope is proven.** A function literal given in place to a proven `createMemo` (its
//!   compute function, [`Role::Compute`]), or to a proven `createEffect` or `createRenderEffect`
//!   whose effect half is a function literal too (both written in place: the one-argument
//!   `createEffect` throws before computing, and Solid 1's `createEffect(fn, initialValue)` is
//!   TypeScript's error); or a component: a function rendered by a tag naming its own binding
//!   ([`Rendered::Written`]), that does not escape and that no site runs but those tags. In
//!   development every tag's `createComponent` runs the setup under a new root, whatever runs
//!   the tag. Not `createDeferred`, `createProjection` or a derived signal or store (no verified
//!   role), not an exported, passed, stored or directly called component.
//! - **The scope is created only by this module's own code** (merge gate B1). Solid 2.0.4's
//!   guard stands down while an owner is disposed (`disposalDepth > 0`: `onCleanup` callbacks
//!   and effect-returned cleanups), so a scope created there writes freely. Every site that
//!   creates the scope (the call its compute function is given to, the tags that render it) and
//!   every function enclosing it is out of reach of every function that escapes (another
//!   module, or a cleanup: `onCleanup`'s argument is passed, an effect's cleanup returned),
//!   through any site of the module; and no site is written in the props or children of a
//!   component other than Solid's own that read every prop in their own memo (the prop table
//!   `solid_semantic::calls::SolidComponent::reads`: `Show`, `Switch`, and the `Match` elements
//!   written directly among a `Switch`'s children, not in `{…}`; `For` reads its props lazily,
//!   merge gate B5), and those only directly among a native
//!   element's JSX children (each is a memo a foreign cleanup could pull otherwise; a
//!   fragment's `{…}` outside a native element too: merge gate B7) (merge gate B4:
//!   `Site::props`; the compiler makes them getters, which the component may read in its own
//!   cleanup; a native element's children are created in place). Nothing in a module that
//!   references Solid's `onCleanup` (or `cleanup`) at all: by import, alias or namespace
//!   member, or a Solid namespace used any other way.
//! - **The setter is proven.** The second element of the standard `const [x, setX] = …` tuple
//!   ([`PrimitiveCall::setter`]) of a proven `createStore` (`storeSetter` always guards; no
//!   option turns it off), or of a proven `createSignal` over a value that is provably not a
//!   function (a derived signal's setter is another function) with no options or an object
//!   literal of plain, statically named properties that does not set `ownedWrite` (an
//!   `ownedWrite: false` literal aside). Called directly by that name: no alias, member,
//!   parameter or import. Not `createOptimistic`'s or `createOptimisticStore`'s (not verified).
//! - **The write is reached in the scope** ([`Reach::Yes`]): the call is written in the scope's
//!   own body, which runs whenever execution reaches the call (`Calls::region`; an `async`
//!   function, a generator or a function in a derived class's constructor is never `Yes`). Not
//!   in a function it holds (an IIFE, `untrack`, a helper: never `Yes`; `runWithOwner(null, fn)`
//!   is `Yes` but runs with no owner, where a write is allowed), not inside JSX the scope
//!   holds (the compiler defers it: a component's prop is a getter the child may read in a
//!   handler), and not in a component's parameter list (merge gate B3: `createComponent` always
//!   passes props, so a default never runs; a compute function's does, `prev` starting
//!   `undefined`).
//! - **The build is the client's** (#105). Solid 2.0.4 throws only in its development build
//!   in the browser: the server build (`server.js`, `server.dev.js`) and production run the
//!   write (`solid_equiv`'s `pure_writes_reach`). So the host must prove the client build loads
//!   the module (`CheckCx::loads`: a DOM compile's own build, a project with no server render
//!   on a browser platform, or, where a project's build is unknown for want of its module
//!   graph, a report gated on that graph proving it, `Ask::Loaded`); an SSR compile, a project
//!   on Node, a test runner's module (Vitest's `environment: "node"` loads the server
//!   entries), a universal renderer, conditions that pick different entries and a host that
//!   does not say are silent.
//! - **The write runs in the client build** (the mode facts, `CheckCx::reach`, with C3's reach
//!   through the call graph): `Run::Runs` there, every condition between the scope's body and
//!   the write folding in its favour (`isServer` from `@solidjs/web`, by name, through its
//!   namespace or a re-export the host proves; `window`/`document`; `import.meta.env.SSR` where
//!   the host attests Vite, `DEV`/`PROD` where it also knows `dev`; constants; abrupt
//!   completions). Anything else is silent: `Never` (under a server guard, after the
//!   client's `return`), and every `Unknown`, runtime data among them (a flag imported from
//!   another module may be the build's own: `if (isServerSide) set(…)`), an environment test
//!   the host does not attest, a fold through a built-in a program may replace, a parameter
//!   default. With `dev: false` attested, Vite's `DEV`/`PROD` fold for the production build,
//!   which never throws: nothing is reported in a module that reads `import.meta` then.
//! - **The scope is created in the client build** (`Prefix::client_runs`): some chain of sites
//!   runs it from the module's own code, each site `Run::Runs` in the client build in the
//!   function holding it (`Calls::sites_from`, once per module), a callback only where a proven
//!   primitive is given it. A scope created only under a server guard, by a helper only the
//!   server calls, or under a condition the facts do not decide (a `Show`'s children, a
//!   conditional on data, `import.meta.env.SSR` unattested) is silent.
//! - **Nothing before it may complete abruptly there** (#105 review: `Run::Runs` claims
//!   nothing of a call before the node). On that chain, nothing in a function's own code before
//!   the next site, nor in the scope before the write, is anything but what [`Prefix`] proves
//!   completes normally in the client build; neither is in a loop or a `catch` clause. A
//!   server-only assertion (`assertServer()`, `invariant(isServer, …)`), a helper that throws,
//!   a getter, a conversion, a global the browser lacks, a loop, a `return` the facts do not
//!   decide, a binding read in its temporal dead zone, a component element (its setup may
//!   throw) or an earlier write (it throws first: the later one is reported once it is fixed)
//!   hides it.
//! - **Not server-only code** (`"use server"`, `CheckCx::report`). No text of the module is
//!   read: a mention of `isServer` or `import.meta.env.SSR` silences nothing by itself.
//!
//! **Cost.** A light walk first (a necessary condition: a call by name, directly in a function
//! given in place to an import of `createMemo`, `createEffect` or `createRenderEffect` or bound
//! to a capitalized name, of a name some `[…, set] = …` pattern binds); the call-graph facts are
//! built only in a module where it finds one, and only in a module importing `createSignal` or
//! `createStore` (or a Solid module as a namespace). The walk tracks the JSX depth of each
//! function it is in, so a write inside JSX is never recorded (merge gate B2: a scan of every
//! JSX element per write was quadratic); the reach from escaping functions is one pass over the
//! sites, and whether a scope is created only here is decided once per scope. The build is
//! asked first (a field of the host), the mode facts last, of a write every other premise holds
//! for, and the client's chains once per module ([`Prefix`]: a second walk recording each
//! function's own items, then one pass over the sites, each function's items scanned once in
//! the order they end, a binary search into the mode facts per item; a called function's
//! proof memoized; a temporal dead zone answered along the chain, at most 64 steps).
//!
//! Report only: where the write belongs (the initial value, a derivation, the effect half, a
//! handler) is the author's choice.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::calls::{
    Calls, FnId, FunctionKind, PrimitiveCall, Reach, Rendered, Role, SiteKind, SolidPrimitive,
};

use solid_semantic::host::Build;
use solid_semantic::modes::Run;
use solid_semantic::values::Exported;

use crate::{Check, CheckCx, Loads};

pub struct NoWriteInPureComputation;

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoWriteInPureComputation, crate::Presets::v2(2, 2));

impl Check for NoWriteInPureComputation {
    fn rule(&self) -> &'static str {
        "solid/no-write-in-pure-computation"
    }

    fn description(&self) -> &'static str {
        "a signal or store written in `createMemo`, the compute half of `createEffect`/`createRenderEffect`, or a component's setup: pure owned scopes, where Solid 2's development build throws in the browser (only where the mode facts prove the client build runs the write)"
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        if !imports_a_setter(cx) {
            return;
        }
        // The build judged (#105): the client build's, whose development build throws. A
        // module the host does not prove that build loads (an SSR compile, a project on Node,
        // a test runner's module: Vitest's `environment: "node"` loads Solid's server
        // entries; a command line that does not say) is silent; a project's module graph may
        // prove it per module ([`Loads::Asked`]).
        let loads = cx.loads(Build::Client);
        if loads == Loads::Unproven {
            return;
        }
        // A light walk first: the call-graph facts are built only where a tuple's setter is
        // called directly in a function that may be a scope (a necessary condition of a report).
        let mut walk = Walk {
            cx,
            scopes: FxHashSet::default(),
            frames: Vec::new(),
            tuples: FxHashSet::default(),
            plain_options: FxHashSet::default(),
            writes: Vec::new(),
            members: FxHashSet::default(),
            cleanup: false,
            meta: false,
        };
        walk.visit_program(&cx.module.program);
        let Walk {
            tuples,
            plain_options,
            mut writes,
            cleanup,
            meta,
            ..
        } = walk;
        // Merge gate B1: a cleanup registered here may create any scope of the module while
        // its owner is disposed, where Solid's guard stands down.
        if cleanup {
            return;
        }
        writes.retain(|write| tuples.contains(&write.setter));
        if writes.is_empty() {
            return;
        }
        let calls = cx.calls();
        if calls.opaque() {
            return;
        }
        let mut setters: FxHashMap<SymbolId, SolidPrimitive> = FxHashMap::default();
        for (node, call) in calls.primitive_calls() {
            let Some(setter) = call.setter.filter(|_| call.proven) else {
                continue;
            };
            let proven = match call.primitive {
                SolidPrimitive::CreateStore => true,
                SolidPrimitive::CreateSignal => {
                    call.value_first
                        && !call.spread
                        && match call.arity {
                            Some(0 | 1) => true,
                            Some(2) => plain_options.contains(&node),
                            _ => false,
                        }
                }
                _ => false,
            };
            if proven {
                setters.insert(setter, call.primitive);
            }
        }
        if setters.is_empty() {
            return;
        }
        let contexts = contexts(calls);
        if contexts.is_empty() {
            return;
        }
        let region = calls.region(contexts.keys().copied());
        let mut created: FxHashMap<FnId, bool> = FxHashMap::default();
        // The ways the client build runs the module's functions to their writes, built on the
        // first write every other premise holds for.
        let mut client: Option<Prefix<'_, '_, '_>> = None;
        let mut reports = Vec::new();
        for write in writes {
            solid_kernel::work::tick();
            let Some(&primitive) = setters.get(&write.setter) else {
                continue;
            };
            let function = calls.enclosing(write.span.start);
            let Some(&scope) = contexts.get(&function) else {
                continue;
            };
            if region.get(function) != Reach::Yes {
                continue;
            }
            // Merge gate B3: `createComponent` always passes props, so a component's
            // parameter default never runs (a compute function's does: `prev` starts
            // `undefined`).
            if write.parameter && matches!(scope, Scope::Component) {
                continue;
            }
            // Once per scope: a component's tags and writes may both be many.
            if !*created
                .entry(function)
                .or_insert_with(|| created_here(calls, function))
            {
                continue;
            }
            // The build (#105): the write runs in the client build, whose development build
            // is the one that throws, wherever its scope's body runs (`Run::Runs`), and the
            // scope is created on a way the client build runs (`client_runs`). Asked last, of
            // a write every other premise holds for: a module with nothing to report never
            // builds the mode facts.
            if cx.reach(write.span).client != Run::Runs {
                continue;
            }
            // Vite's `DEV`/`PROD` folded for a production build (`dev: false`): the mode facts
            // answer for the build that does not throw, and the development build reads the
            // other way.
            if meta && cx.meta_env().dev == Some(false) {
                continue;
            }
            // The scope is created on a way the client build runs, and nothing before the write
            // may complete abruptly there (#105 review: `Run::Runs` claims nothing of a call).
            let client = client.get_or_insert_with(|| Prefix::new(cx, calls));
            if !client.runs_to(function, write.span) {
                continue;
            }
            reports.push((write.span, message(cx, write.setter, primitive, scope)));
        }
        for (span, message) in reports {
            let span = Span::new(span.start, span.end);
            if loads == Loads::Asked {
                let diagnostic = cx.diagnostic(span, message, Vec::new());
                cx.report_where_loaded(Build::Client, diagnostic, false);
            } else {
                cx.report(span, message, Vec::new());
            }
        }
    }
}

/// The module imports `createSignal` or `createStore` from Solid, or binds a Solid module as a
/// namespace.
fn imports_a_setter(cx: &CheckCx<'_, '_>) -> bool {
    cx.imports()
        .imports_solid(&["createSignal", "createStore", "*"])
}

/// A proven pure scope (see the module documentation).
#[derive(Clone, Copy)]
enum Scope {
    Compute(SolidPrimitive),
    Component,
}

/// The proven pure scopes, by function.
fn contexts(calls: &Calls) -> FxHashMap<FnId, Scope> {
    let mut contexts = FxHashMap::default();
    for (function, role, call) in calls.callbacks() {
        if role != Role::Compute {
            continue;
        }
        let Some(call) = calls.primitive(call).filter(|call| call.proven) else {
            continue;
        };
        let proven = match call.primitive {
            SolidPrimitive::CreateMemo => true,
            SolidPrimitive::CreateEffect | SolidPrimitive::CreateRenderEffect => {
                has_effect_half(call)
            }
            _ => false,
        };
        if proven {
            contexts.insert(function, Scope::Compute(call.primitive));
        }
    }
    for function in calls.functions() {
        if function.kind != FunctionKind::Function
            || function.rendered != Rendered::Written
            || function.escape.is_some()
        {
            continue;
        }
        let Some(id) = function.node.and_then(|node| calls.function(node)) else {
            continue;
        };
        if calls
            .sites(id)
            .iter()
            .all(|site| site.kind == SiteKind::Callback(Role::Render))
        {
            contexts.insert(id, Scope::Component);
        }
    }
    contexts
}

/// Merge gate B1: the scope is created only by this module's own code, never by code outside it
/// (another module's cleanup, where Solid 2.0.4's guard stands down while `disposalDepth > 0`).
/// Every site that creates it (the call its compute function is given to, the tags that render
/// it) is in a function code outside the module cannot run (`Calls::runs`' `outside`: every
/// function that escapes, a cleanup callback among them, every function a site in a foreign
/// component's props runs, merge gate B4, and everything they run), and not in the props or
/// children of a
/// component other than Solid's own control flow (merge gate B4: [`Site::props`], a getter
/// the component may read in its cleanup), and so is every function enclosing it up to the
/// module. A compute function itself escapes (`Escape::Exposed`: an external source's bridge
/// receives it), but its first run, the one that throws, is at its creation.
///
/// [`Site::props`]: solid_semantic::calls::Site::props
fn created_here(calls: &Calls, scope: FnId) -> bool {
    if calls.sites(scope).iter().any(|site| {
        solid_kernel::work::tick();
        site.props || calls.runs(site.from).outside
    }) {
        return false;
    }
    let mut parent = calls.get(scope).parent;
    while let Some(id) = parent {
        solid_kernel::work::tick();
        if calls.runs(id).outside {
            return false;
        }
        parent = calls.get(id).parent;
    }
    true
}

/// `createEffect(compute, effect)` with both function literals written in place.
fn has_effect_half(call: &PrimitiveCall) -> bool {
    call.callbacks.iter().any(|(index, _)| *index == 1)
}

fn message(cx: &CheckCx<'_, '_>, setter: SymbolId, of: SolidPrimitive, scope: Scope) -> String {
    let name = cx.facts.scoping.symbol_name(setter);
    let what = match of {
        SolidPrimitive::CreateStore => "store",
        _ => "signal",
    };
    match scope {
        Scope::Compute(SolidPrimitive::CreateMemo) => format!(
            "The {what} setter `{name}` is called inside `createMemo`'s compute function: a pure computation, where Solid 2's development build throws in the browser (REACTIVE_WRITE_IN_OWNED_SCOPE). Derive the value instead of storing it, or move the write to an effect half or an event handler"
        ),
        Scope::Compute(primitive) => format!(
            "The {what} setter `{name}` is called in the compute half of `{}`: it is tracked and must be pure, and Solid 2's development build throws there in the browser (REACTIVE_WRITE_IN_OWNED_SCOPE). Move the write into the effect half (the second argument)",
            primitive.name()
        ),
        Scope::Component => format!(
            "The {what} setter `{name}` is called during component setup: an owned scope, where Solid 2's development build throws in the browser (REACTIVE_WRITE_IN_OWNED_SCOPE). Initialize the state with the right value, or move the write into an effect half or an event handler"
        ),
    }
}

struct Walk<'w, 'c, 'a> {
    cx: &'w CheckCx<'c, 'a>,
    /// The function literals that may be scopes: a compute function given in place to an
    /// import of Solid's `createMemo`, `createEffect` or `createRenderEffect`, or a function
    /// bound to a capitalized name.
    scopes: FxHashSet<NodeId>,
    /// The functions the walk is in, innermost last.
    frames: Vec<Frame>,
    /// The second element of every `[…, set] = call(…)` pattern.
    tuples: FxHashSet<SymbolId>,
    /// The two-argument calls whose options are a plain literal that leaves `ownedWrite` off.
    plain_options: FxHashSet<NodeId>,
    /// Calls by an identifier's name directly in a function that may be a scope, outside JSX
    /// it holds (the compiler defers it: a component's prop is a getter the child may read in
    /// a handler).
    writes: Vec<Write>,
    /// The references to a Solid namespace import read as a static member that is not a
    /// cleanup registration (`S.createMemo`).
    members: FxHashSet<ReferenceId>,
    /// The module references Solid's `onCleanup` (or `cleanup`): by import, alias or namespace,
    /// or uses a Solid namespace any other way.
    cleanup: bool,
    /// The module reads `import.meta`.
    meta: bool,
}

/// A function the walk is in.
struct Frame {
    /// It may be a scope.
    scope: bool,
    /// The depth of JSX elements and fragments open in its own code.
    jsx: u32,
    /// The walk is in its parameter list.
    parameters: bool,
}

/// A call by an identifier's name (see [`Walk::writes`]).
struct Write {
    span: oxc_span::Span,
    setter: SymbolId,
    /// In the parameter list (a default).
    parameter: bool,
}

/// Solid's disposal registrations: their callbacks run while an owner is disposed.
const CLEANUPS: [&str; 2] = ["onCleanup", "cleanup"];

impl Walk<'_, '_, '_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.cx
            .facts
            .scoping
            .get_reference(identifier.reference_id())
            .symbol_id()
    }

    /// The callee names one of Solid's compute primitives (by import, or a namespace's member).
    fn computes(&self, callee: &Expression<'_>) -> bool {
        const COMPUTES: [&str; 3] = ["createMemo", "createEffect", "createRenderEffect"];
        let imports = self.cx.imports();
        match callee.get_inner_expression() {
            Expression::Identifier(identifier) => self
                .symbol(identifier)
                .is_some_and(|symbol| COMPUTES.iter().any(|name| imports.is_solid(symbol, name))),
            Expression::StaticMemberExpression(member) => {
                COMPUTES.contains(&member.property.name.as_str())
                    && matches!(&member.object, Expression::Identifier(object)
                        if self.symbol(object).is_some_and(|symbol| imports.is_solid(symbol, "*")))
            }
            _ => false,
        }
    }

    fn enter(&mut self, node: NodeId) {
        let scope = self.scopes.contains(&node);
        self.frames.push(Frame {
            scope,
            jsx: 0,
            parameters: false,
        });
    }

    fn jsx(&mut self, open: bool) {
        if let Some(frame) = self.frames.last_mut() {
            if open {
                frame.jsx += 1;
            } else {
                frame.jsx -= 1;
            }
        }
    }

    /// `symbol` is an import of a Solid namespace.
    fn namespace(&self, symbol: SymbolId) -> bool {
        self.cx.imports().is_solid(symbol, "*")
    }
}

/// A capitalized name, as Solid's compiler renders a tag as a component (an ASCII capital, `_`
/// or `$` first).
fn capitalized(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_uppercase() || first == '_' || first == '$')
}

/// The function literal `expression` is, parentheses aside.
fn literal(expression: &Expression<'_>) -> Option<NodeId> {
    match expression.without_parentheses() {
        Expression::FunctionExpression(function) => Some(function.node_id()),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
        _ => None,
    }
}

impl<'a> Visit<'a> for Walk<'_, '_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Some(frame) = self.frames.last()
            && frame.scope
            && frame.jsx == 0
            && let Expression::Identifier(callee) = call.callee.get_inner_expression()
            && let Some(symbol) = self.symbol(callee)
        {
            let parameter = frame.parameters;
            self.writes.push(Write {
                span: call.span,
                setter: symbol,
                parameter,
            });
        }
        if self.computes(&call.callee)
            && let Some(node) = call
                .arguments
                .first()
                .and_then(Argument::as_expression)
                .and_then(literal)
        {
            self.scopes.insert(node);
        }
        if call.arguments.len() == 2
            && call
                .arguments
                .get(1)
                .and_then(Argument::as_expression)
                .is_some_and(plain_options)
        {
            self.plain_options.insert(call.node_id());
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        match &declarator.id {
            BindingPattern::ArrayPattern(pattern) => {
                if let Some(Some(BindingPattern::BindingIdentifier(setter))) =
                    pattern.elements.get(1)
                    && let Some(symbol) = setter.symbol_id.get()
                {
                    self.tuples.insert(symbol);
                }
            }
            BindingPattern::BindingIdentifier(name) if capitalized(&name.name) => {
                if let Some(node) = declarator.init.as_ref().and_then(literal) {
                    self.scopes.insert(node);
                }
            }
            _ => {}
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if function.is_declaration() && function.id.as_ref().is_some_and(|id| capitalized(&id.name))
        {
            self.scopes.insert(function.node_id());
        }
        self.enter(function.node_id());
        walk::walk_function(self, function, flags);
        self.frames.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.enter(arrow.node_id());
        walk::walk_arrow_function_expression(self, arrow);
        self.frames.pop();
    }

    fn visit_formal_parameters(&mut self, parameters: &FormalParameters<'a>) {
        let outer = self.frames.last_mut().map(|frame| {
            let outer = frame.parameters;
            frame.parameters = true;
            outer
        });
        walk::walk_formal_parameters(self, parameters);
        if let (Some(frame), Some(outer)) = (self.frames.last_mut(), outer) {
            frame.parameters = outer;
        }
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        let outer = self.frames.last_mut().map(|frame| {
            let outer = frame.parameters;
            frame.parameters = false;
            outer
        });
        walk::walk_function_body(self, body);
        if let (Some(frame), Some(outer)) = (self.frames.last_mut(), outer) {
            frame.parameters = outer;
        }
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.jsx(true);
        walk::walk_jsx_element(self, element);
        self.jsx(false);
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.jsx(true);
        walk::walk_jsx_fragment(self, fragment);
        self.jsx(false);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(object) = &member.object
            && let Some(symbol) = self.symbol(object)
            && self.namespace(symbol)
        {
            if CLEANUPS.contains(&member.property.name.as_str()) {
                self.cleanup = true;
            } else {
                self.members.insert(object.reference_id());
            }
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_import_meta(&mut self, meta: &ImportMeta) {
        self.meta = true;
        walk::walk_import_meta(self, meta);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(symbol) = self.symbol(identifier) {
            let imports = self.cx.imports();
            if CLEANUPS.iter().any(|name| imports.is_solid(symbol, name))
                || (self.namespace(symbol) && !self.members.contains(&identifier.reference_id()))
            {
                self.cleanup = true;
            }
        }
    }
}

/// An object literal of plain properties with static names (no spread, getter, setter,
/// key computed from anything but a string literal, or `__proto__`) that does not set `ownedWrite`, unless to the literal `false`.
fn plain_options(options: &Expression<'_>) -> bool {
    let Expression::ObjectExpression(object) = options.get_inner_expression() else {
        return false;
    };
    object.properties.iter().all(|property| {
        let (key, value) = match property {
            ObjectPropertyKind::ObjectProperty(property) => (&property.key, Some(&property.value)),
            // A method's value is a function.
            ObjectPropertyKind::MethodProperty(method)
                if method.kind == ObjectMethodKind::Method =>
            {
                (&method.key, None)
            }
            ObjectPropertyKind::MethodProperty(_) | ObjectPropertyKind::SpreadProperty(_) => {
                return false;
            }
        };
        // A computed key other than a string literal may name anything.
        let Some(name) = super::static_key(key) else {
            return false;
        };
        match name {
            "__proto__" => false,
            "ownedWrite" => value.is_some_and(|value| {
                matches!(
                    value.get_inner_expression(),
                    Expression::BooleanLiteral(value) if !value.value
                )
            }),
            _ => true,
        }
    })
}

// ---- #105: what the client build runs before a write -------------------------------------

/// The mode facts' `Run::Runs` claims nothing the call graph or the runtime decides: that a call
/// before the node returns, that a loop before it ends (`solid_semantic::modes`). A write after
/// `assertServer()` (a helper that throws in the client build), `invariant(isServer, …)`, a
/// getter, a loop or a read in its temporal dead zone runs in no build. So the client build is
/// proven to run a write only along a chain of sites from the module's own code to the write
/// where, in each function's own code, nothing before the next site (before the write, in the
/// scope) may complete abruptly there. "May" is everything not proven to complete normally:
///
/// - **Proven to complete normally**: literals (a template only without substitutions);
///   function and arrow literals; `!`, `typeof`, `void`, `===`, `!==`, `&&`, `||`, `??`,
///   `?:`, sequences, parentheses, TypeScript's assertions; array and object literals without
///   spreads or computed keys; a read of a `var`, a function, a `catch` binding,
///   an import of Solid's or one the host proves is `isServer` re-exported (where the host
///   proves Solid's identity, `CheckCx::solid_host`: Solid's packages import nothing of the
///   module, so their bindings are initialized before it runs), `undefined`, `NaN`,
///   `Infinity`, `globalThis` (not `window` or `document`: a Web Worker lacks them); a read
///   of, or an assignment (`=`, `&&=`, `||=`, `??=`) to, a `let`, `const`, class or parameter
///   initialized before it on the chain (a parameter at the end of its own, its default
///   included: a default reads only the parameters before it, and none of the body's
///   declarations) (its declaration ends before the site that leads out of the function
///   declaring it, or before the read there; never one declared directly in a `switch` case);
///   a static member of a Solid namespace import (so proven), of `import.meta`, and `import.meta.env.*`
///   where the host attests Vite replaces it; a native element whose attributes are literals
///   or event handlers and whose children are text, literals or elements;
///   `const [a, setA] = createSignal(…)` (a proven primitive's tuple); a call of
///   - `createSignal` over a value, or `createStore` over an object or array literal (over
///     `null` or a primitive it throws in the browser; an object literal as `plain_object`
///     says), with no options or an object literal `plain_object` accepts (Solid reads absent
///     options: an inherited getter, by `__proto__`, would run);
///   - `createMemo(fn)` (or with a plain literal after it) and `createEffect(fn, effect)`
///     (function literals in place): Solid 2.0.4 catches what the compute function throws at
///     creation, with or without an `Errored` boundary, and a later write still throws
///     (`solid_equiv`'s `pure_writes_reach`, "creation");
///   - `createRenderEffect(fn, effect)` (function literals in place), which lets either half
///     throw at creation, when both are proven to complete normally;
///   - a function of the module (a plain binding's, or an IIFE) whose own code is all proven
///     to complete normally, that is neither `async` nor a generator: its `return`s are how it
///     completes; a binding it reads from an enclosing function counts as uninitialized (the
///     proof is not tied to one chain); a recursive call is not proven.
/// - **Everything else may not**: `throw`; `return`, `break` and `continue` in the chain's own
///   code (a fold the facts do not decide may leave there); loops (they may not end); `await`,
///   `yield`; other operators (`+`, `<`, `==`, unary `-`: `valueOf`), templates with
///   substitutions (`toString`), member reads (getters), `new`, tagged templates, `import()`,
///   spreads, destructuring (iterators, getters), classes, decorators, `enum`s, TypeScript
///   namespaces; every other call: a setter (a write throws in a pure scope: one before the
///   write hides it until it is fixed, and is reported itself when it is the scope's), a
///   function from another module, a method, Solid's other primitives; a component or custom
///   element; a native element with a `ref`, a directive, a spread or a dynamic attribute or
///   child; any other global (`process` throws in the browser).
///
/// What the client build never runs (`CheckCx::reach`: `Run::Never`) is left out wherever it
/// is. A write or a site inside a loop or a `catch` clause of its own function (one that may
/// run zero times) is not proven run. A site's evaluation ends with its call: a callback runs
/// once every argument of the call it is given to is evaluated, a component once its element's
/// props are.
struct Prefix<'p, 'c, 'a> {
    cx: &'p CheckCx<'c, 'a>,
    calls: &'p Calls,
    frames: Frames,
    /// The function literals given in place to a proven Solid primitive in a role.
    proven_callbacks: FxHashSet<FnId>,
    /// The functions the client build is proven to run, each with the site it was reached
    /// through: its function and its start.
    reached: Vec<bool>,
    via: Vec<Option<(FnId, u32)>>,
    /// For each reached function, the end of the first item of its own code that may complete
    /// abruptly on its chain (`u32::MAX`: none).
    first: Vec<u32>,
    /// Whether each function is proven to complete normally when called (memoized), and the
    /// ones being proven (a recursive call is not proven).
    returns: Vec<Option<bool>>,
    proving: Vec<bool>,
}

/// What may complete abruptly in a function's own code.
#[derive(Clone, Copy)]
enum Hazard {
    /// Whenever it runs (see [`Prefix`]).
    Always,
    /// `return`, `break`, `continue`: the rest of the chain's function may not run; a called
    /// function's `return` is how it completes.
    Exit,
    /// A read of, or an assignment to, a `let`, `const` or class: in its temporal dead zone
    /// unless initialized first.
    Lexical(SymbolId),
    /// A call (by its node), with the function of the module it calls by name or in place.
    Call(NodeId, Option<FnId>),
    /// `const [a, b] = call(…)`: iterates what the call returns.
    Tuple(NodeId),
}

#[derive(Clone, Copy)]
struct Item {
    span: oxc_span::Span,
    hazard: Hazard,
}

/// The second walk's record, by [`FnId`].
#[derive(Default)]
struct Frames {
    /// Each function's own items, by their end once the walk is done.
    items: Vec<Vec<Item>>,
    /// The starts of the expressions and elements written in a loop or a `catch` clause of
    /// their own function (a site's or a write's start is its call's, its literal's, its tag's).
    looped: FxHashSet<u32>,
    /// The walk recorded the function's own code.
    walked: Vec<bool>,
    /// `async` or a generator: a call returns before its body ends.
    lazy: Vec<bool>,
    /// A generator: a call runs none of its body.
    generator: Vec<bool>,
    /// Where a site's evaluation ends, by the site's start: a function literal given to a call
    /// runs after the call's arguments, a component after its element's props.
    ends: FxHashMap<u32, u32>,
    /// The two-argument calls whose second argument is an object literal `plain_object`
    /// accepts: reading any property of it runs nothing.
    inert: FxHashSet<NodeId>,
    /// The calls whose first argument is an array literal or an object literal
    /// `plain_object` accepts: `createStore` over anything else throws in the browser (`null`: `STORE_OWNER`; a primitive: a `WeakMap` key).
    objects: FxHashSet<NodeId>,
    /// The end of each `let`, `const` and class declaration, by its binding, and of each
    /// parameter (its default included: a default reads the parameters before it only).
    declared: FxHashMap<SymbolId, u32>,
    /// The parameters' bindings, read as lexical ones (initialized in order).
    params: FxHashSet<SymbolId>,
    /// The lexical bindings declared directly in a `switch` case (a jump to a later case skips
    /// their initialization).
    jumpy: FxHashSet<SymbolId>,
    /// The function each function scope is, by the scope.
    homes: FxHashMap<ScopeId, FnId>,
}

impl<'p, 'c, 'a> Prefix<'p, 'c, 'a> {
    fn new(cx: &'p CheckCx<'c, 'a>, calls: &'p Calls) -> Self {
        let count = calls.functions().len();
        let mut items = Items {
            cx,
            calls,
            frames: Frames {
                items: vec![Vec::new(); count],
                walked: vec![false; count],
                lazy: vec![false; count],
                generator: vec![false; count],
                ..Frames::default()
            },
            stack: vec![Some(FnId::MODULE)],
            depths: vec![0],
            tuple: None,
            lexical: false,
            solid_proven: cx.solid_host().unproven.is_none(),
            scopes: vec![None],
            parameters: None,
        };
        items.frames.walked[FnId::MODULE.index()] = true;
        items.visit_program(&cx.module.program);
        let mut frames = items.frames;
        for items in &mut frames.items {
            items.sort_by_key(|item| item.span.end);
        }
        let proven_callbacks = calls
            .callbacks()
            .filter(|&(_, _, call)| calls.primitive(call).is_some_and(|call| call.proven))
            .map(|(function, _, _)| function)
            .collect();
        let mut prefix = Prefix {
            cx,
            calls,
            frames,
            proven_callbacks,
            reached: vec![false; count],
            via: vec![None; count],
            first: vec![u32::MAX; count],
            returns: vec![None; count],
            proving: vec![false; count],
        };
        prefix.client_runs();
        prefix
    }

    /// The chains of sites the client build runs (see [`Prefix`]): from the module's own code,
    /// each site `Run::Runs` there (every condition on the way folds in its favour), not in a
    /// loop or a `catch`, nothing before it in its function that may complete abruptly, a
    /// callback given to a proven primitive (one given to anything else may never be called),
    /// never a generator (a call runs none of its body). One pass over the sites; each function is reached once, by the first chain found.
    fn client_runs(&mut self) {
        let calls = self.calls;
        self.reached[FnId::MODULE.index()] = true;
        let mut stack = vec![FnId::MODULE];
        while let Some(function) = stack.pop() {
            solid_kernel::work::tick();
            let first = self.first_abrupt(function);
            self.first[function.index()] = first;
            for site in calls.sites_from(function) {
                solid_kernel::work::tick();
                let to = site.to;
                if self.reached[to.index()] || self.frames.generator[to.index()] {
                    continue;
                }
                if let SiteKind::Callback(role) = site.kind
                    && role != Role::Render
                    && !self.proven_callbacks.contains(&to)
                {
                    continue;
                }
                let end = self
                    .frames
                    .ends
                    .get(&site.span.start)
                    .copied()
                    .unwrap_or(site.span.end)
                    .max(site.span.end);
                if first < end
                    || self.frames.looped.contains(&site.span.start)
                    || self.cx.reach(site.span).client != Run::Runs
                {
                    continue;
                }
                self.reached[to.index()] = true;
                self.via[to.index()] = Some((function, site.span.start));
                stack.push(to);
            }
        }
    }

    /// The client build runs `function` on a chain and its own code up to the write at `span`
    /// with nothing before it that may complete abruptly.
    fn runs_to(&self, function: FnId, span: oxc_span::Span) -> bool {
        self.reached[function.index()]
            && self.first[function.index()] >= span.end
            && !self.frames.looped.contains(&span.start)
    }

    /// The end of the first item of `function`'s own code that may complete abruptly on the
    /// chain it was reached by.
    fn first_abrupt(&mut self, function: FnId) -> u32 {
        if !self.frames.walked[function.index()] {
            return 0;
        }
        let count = self.frames.items[function.index()].len();
        for index in 0..count {
            solid_kernel::work::tick();
            let item = self.frames.items[function.index()][index];
            if self.abrupt(function, item, true) {
                return item.span.end;
            }
        }
        u32::MAX
    }

    /// `item` of `function`'s own code may complete abruptly in the client build: on the chain
    /// `function` was reached by (`chain`), or wherever it is called.
    fn abrupt(&mut self, function: FnId, item: Item, chain: bool) -> bool {
        if self.cx.reach(item.span).client == Run::Never {
            return false;
        }
        match item.hazard {
            Hazard::Always => true,
            Hazard::Exit => chain,
            Hazard::Lexical(symbol) => !self.initialized(symbol, function, item.span.start, chain),
            Hazard::Call(node, callee) => !self.call_returns(node, callee),
            Hazard::Tuple(node) => !self
                .calls
                .primitive(node)
                .is_some_and(|call| call.proven && call.setter.is_some()),
        }
    }

    /// The lexical binding `symbol` is initialized when `function` reads it at `at`: declared
    /// before in the function itself, or, on the chain, before the site that leads out of the
    /// function declaring it.
    fn initialized(&self, symbol: SymbolId, function: FnId, at: u32, chain: bool) -> bool {
        if self.frames.jumpy.contains(&symbol) {
            return false;
        }
        let Some(&end) = self.frames.declared.get(&symbol) else {
            return false;
        };
        let home = self.home(symbol);
        if home == function {
            return end <= at;
        }
        if !chain {
            return false;
        }
        let mut current = function;
        for _ in 0..64 {
            solid_kernel::work::tick();
            let Some((from, exit)) = self.via[current.index()] else {
                return false;
            };
            if from == home {
                return end <= exit;
            }
            current = from;
        }
        false
    }

    /// The function whose own scope declares `symbol` (the module's when none does).
    fn home(&self, symbol: SymbolId) -> FnId {
        let scoping = &self.cx.facts.scoping;
        let mut scope = Some(scoping.symbol_scope_id(symbol));
        while let Some(id) = scope {
            solid_kernel::work::tick();
            if let Some(&function) = self.frames.homes.get(&id) {
                return function;
            }
            scope = scoping.scope_parent_id(id);
        }
        FnId::MODULE
    }

    /// The call `node` completes normally in the client build (see [`Prefix`]).
    fn call_returns(&mut self, node: NodeId, callee: Option<FnId>) -> bool {
        if let Some(call) = self.calls.primitive(node) {
            if !call.proven {
                return false;
            }
            let literal = |index: usize| {
                call.callbacks
                    .iter()
                    .find(|(at, _)| *at == index)
                    .map(|(_, function)| *function)
            };
            return match call.primitive {
                SolidPrimitive::CreateSignal => {
                    call.value_first
                        && match call.arity {
                            Some(0 | 1) => true,
                            Some(2) => self.frames.inert.contains(&node),
                            _ => false,
                        }
                }
                SolidPrimitive::CreateStore => {
                    call.value_first
                        && self.frames.objects.contains(&node)
                        && match call.arity {
                            Some(1) => true,
                            Some(2) => self.frames.inert.contains(&node),
                            _ => false,
                        }
                }
                // Solid 2.0.4 catches what the compute function throws, with or without an
                // `Errored` boundary (`solid_equiv`'s `pure_writes_reach`, "creation").
                SolidPrimitive::CreateMemo => match call.arity {
                    Some(1) => true,
                    Some(2) => self.frames.inert.contains(&node),
                    _ => false,
                },
                SolidPrimitive::CreateEffect => {
                    call.arity == Some(2) && literal(0).is_some() && literal(1).is_some()
                }
                SolidPrimitive::CreateRenderEffect => {
                    call.arity == Some(2)
                        && literal(0).is_some_and(|f| self.returns(f, 0))
                        && literal(1).is_some_and(|f| self.returns(f, 0))
                }
                _ => false,
            };
        }
        callee.is_some_and(|function| self.returns(function, 0))
    }

    /// `function`, called, completes normally: neither `async` nor a generator, and nothing
    /// in its own code may complete abruptly but its `return`s (a binding it reads from an
    /// enclosing function counts as uninitialized). A recursive call is not proven.
    fn returns(&mut self, function: FnId, depth: u32) -> bool {
        let index = function.index();
        if let Some(known) = self.returns[index] {
            return known;
        }
        if self.proving[index]
            || depth > 16
            || !self.frames.walked[index]
            || self.frames.lazy[index]
        {
            return false;
        }
        self.proving[index] = true;
        let mut proven = true;
        for at in 0..self.frames.items[index].len() {
            solid_kernel::work::tick();
            let item = self.frames.items[index][at];
            let abrupt = match item.hazard {
                Hazard::Call(node, callee) if self.calls.primitive(node).is_none() => {
                    callee.is_none_or(|callee| !self.returns(callee, depth + 1))
                        && self.cx.reach(item.span).client != Run::Never
                }
                _ => self.abrupt(function, item, false),
            };
            if abrupt {
                proven = false;
                break;
            }
        }
        self.proving[index] = false;
        self.returns[index] = Some(proven);
        proven
    }
}

/// The second walk: each function's own items (see [`Prefix`]).
struct Items<'w, 'c, 'a> {
    cx: &'w CheckCx<'c, 'a>,
    calls: &'w Calls,
    frames: Frames,
    /// The functions the walk is in, innermost last (`None`: not one of the call graph's).
    stack: Vec<Option<FnId>>,
    /// For each of them, how many loops and `catch` clauses of its own code the walk is in.
    depths: Vec<u32>,
    /// The array pattern of `const [a, b] = call(…)` about to be walked, and the call.
    tuple: Option<(NodeId, NodeId)>,
    /// The walk is in a `let`, `const` or `using` declaration.
    lexical: bool,
    /// The host proves Solid's identity ([`CheckCx::solid_host`]): an import of Solid's own
    /// packages is initialized before the module runs (they import nothing of it).
    solid_proven: bool,
    /// The scope of each function the walk is in, innermost last.
    scopes: Vec<Option<ScopeId>>,
    /// The walk is in the parameters of the function of this scope (its body's declarations
    /// are not visible to them, or not initialized yet).
    parameters: Option<ScopeId>,
}

/// The globals a read of cannot throw in the browser: not `window` or `document`, which a Web
/// Worker lacks (the client build's entries load there too).
const GLOBALS: [&str; 4] = ["undefined", "NaN", "Infinity", "globalThis"];

impl Items<'_, '_, '_> {
    fn push(&mut self, span: oxc_span::Span, hazard: Hazard) {
        if let Some(Some(function)) = self.stack.last() {
            self.frames.items[function.index()].push(Item { span, hazard });
        }
    }

    fn always(&mut self, span: oxc_span::Span) {
        self.push(span, Hazard::Always);
    }

    /// Walks `inner` in a loop or a `catch` clause of the current function.
    fn region(&mut self, inner: impl FnOnce(&mut Self)) {
        if let Some(depth) = self.depths.last_mut() {
            *depth += 1;
        }
        inner(self);
        if let Some(depth) = self.depths.last_mut() {
            *depth -= 1;
        }
    }

    fn mark(&mut self, start: u32) {
        if self.depths.last().is_some_and(|depth| *depth > 0) {
            self.frames.looped.insert(start);
        }
    }

    fn enter(&mut self, node: NodeId, scope: Option<ScopeId>, lazy: bool, generator: bool) {
        let function = self.calls.function(node);
        if let Some(function) = function {
            self.frames.walked[function.index()] = true;
            self.frames.lazy[function.index()] = lazy || generator;
            self.frames.generator[function.index()] = generator;
            if let Some(scope) = scope {
                self.frames.homes.insert(scope, function);
            }
        }
        self.stack.push(function);
        self.depths.push(0);
        self.scopes.push(scope);
    }

    fn leave(&mut self) {
        self.stack.pop();
        self.depths.pop();
        self.scopes.pop();
    }

    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.cx
            .facts
            .scoping
            .get_reference(identifier.reference_id())
            .symbol_id()
    }

    /// A read of `identifier`.
    fn read(&mut self, identifier: &IdentifierReference<'_>) {
        let span = identifier.span;
        let Some(symbol) = self.symbol(identifier) else {
            if !GLOBALS.contains(&identifier.name.as_str()) {
                self.always(span);
            }
            return;
        };
        if self.frames.params.contains(&symbol) {
            self.push(span, Hazard::Lexical(symbol));
            return;
        }
        if self
            .parameters
            .is_some_and(|scope| self.cx.facts.scoping.symbol_scope_id(symbol) == scope)
        {
            self.always(span);
            return;
        }
        let flags = self.cx.facts.scoping.symbol_flags(symbol);
        if flags.is_ambient() {
            self.always(span);
        } else if flags.is_import() {
            let imports = self.cx.imports();
            if !(self.solid_proven
                && (imports.from_solid(symbol)
                    || self.cx.imported(symbol) == Some(Exported::IsServer)))
            {
                self.always(span);
            }
        } else if flags.intersects(
            SymbolFlags::BlockScopedVariable | SymbolFlags::ConstVariable | SymbolFlags::Class,
        ) {
            self.push(span, Hazard::Lexical(symbol));
        } else if !flags.intersects(
            SymbolFlags::Function
                | SymbolFlags::FunctionExpression
                | SymbolFlags::FunctionScopedVariable
                | SymbolFlags::CatchVariable,
        ) {
            self.always(span);
        }
    }

    /// `object.property` cannot run a getter: a Solid namespace's member, `import.meta`'s, or
    /// `import.meta.env`'s where the host attests Vite replaces it.
    fn plain_member(&self, member: &StaticMemberExpression<'_>) -> bool {
        match &member.object {
            Expression::Identifier(object) => {
                self.solid_proven
                    && self
                        .symbol(object)
                        .is_some_and(|symbol| self.cx.imports().is_solid(symbol, "*"))
            }
            Expression::ImportMeta(_) => true,
            Expression::StaticMemberExpression(inner) => {
                inner.property.name == "env"
                    && matches!(inner.object, Expression::ImportMeta(_))
                    && self.cx.meta_env().ssr
            }
            _ => false,
        }
    }

    fn call(&mut self, call: &CallExpression<'_>) {
        let callee = match call.callee.get_inner_expression() {
            Expression::Identifier(identifier) => self
                .symbol(identifier)
                .and_then(|symbol| self.calls.bound(symbol)),
            callee => literal(callee).and_then(|node| self.calls.function(node)),
        };
        self.push(call.span, Hazard::Call(call.node_id(), callee));
        let argument = |index: usize| {
            call.arguments
                .get(index)
                .and_then(Argument::as_expression)
                .map(Expression::get_inner_expression)
        };
        match argument(0) {
            Some(Expression::ObjectExpression(seed)) if plain_object(seed) => {
                self.frames.objects.insert(call.node_id());
            }
            Some(Expression::ArrayExpression(_)) => {
                self.frames.objects.insert(call.node_id());
            }
            _ => {}
        }
        if call.arguments.len() == 2
            && let Some(Expression::ObjectExpression(options)) = argument(1)
            && plain_object(options)
        {
            self.frames.inert.insert(call.node_id());
        }
        for argument in &call.arguments {
            if let Some(expression) = argument.as_expression()
                && literal(expression).is_some()
            {
                self.frames
                    .ends
                    .insert(expression.without_parentheses().span().start, call.span.end);
            }
        }
    }

    fn element(&mut self, element: &JSXElement<'_>) {
        let opening = &element.opening_element;
        let native = matches!(&opening.name, JSXElementName::Identifier(name)
            if !name.name.contains('-'));
        if !native {
            self.always(element.span);
            // The tag is read before the props (a binding in its temporal dead zone throws);
            // a member tag may run a getter.
            match &opening.name {
                JSXElementName::IdentifierReference(name) => {
                    self.frames.ends.insert(name.span.start, element.span.end);
                    self.read(name);
                }
                name => self.always(name.span()),
            }
            // A spread is read while the props are built, before the component runs.
            for attribute in &opening.attributes {
                if let JSXAttributeItem::SpreadAttribute(spread) = attribute {
                    self.always(spread.span);
                }
            }
            return;
        }
        for attribute in &opening.attributes {
            match attribute {
                JSXAttributeItem::SpreadAttribute(spread) => self.always(spread.span),
                JSXAttributeItem::Attribute(attribute) => {
                    let JSXAttributeName::Identifier(name) = &attribute.name else {
                        self.always(attribute.span);
                        continue;
                    };
                    let plain = match &attribute.value {
                        None | Some(JSXAttributeValue::StringLiteral(_)) => name.name != "ref",
                        Some(JSXAttributeValue::ExpressionContainer(container)) => {
                            name.name != "ref"
                                && (name.name.starts_with("on")
                                    || match &container.expression {
                                        JSXExpression::EmptyExpression(_) => true,
                                        expression => expression
                                            .as_expression()
                                            .is_some_and(Expression::is_literal),
                                    })
                        }
                        Some(_) => false,
                    };
                    if !plain {
                        self.always(attribute.span);
                    }
                }
            }
        }
        for child in &element.children {
            match child {
                JSXChild::ExpressionContainer(container) => {
                    let plain = match &container.expression {
                        JSXExpression::EmptyExpression(_) => true,
                        expression => expression
                            .as_expression()
                            .is_some_and(Expression::is_literal),
                    };
                    if !plain {
                        self.always(container.span);
                    }
                }
                JSXChild::Spread(spread) => self.always(spread.span),
                JSXChild::Text(_) | JSXChild::Element(_) | JSXChild::Fragment(_) => {}
            }
        }
    }

    fn assignment(&mut self, assignment: &AssignmentExpression<'_>) {
        use oxc_syntax::operator::AssignmentOperator;
        let plain = matches!(
            assignment.operator,
            AssignmentOperator::Assign
                | AssignmentOperator::LogicalAnd
                | AssignmentOperator::LogicalOr
                | AssignmentOperator::LogicalNullish
        );
        let target = match &assignment.left {
            AssignmentTarget::AssignmentTargetIdentifier(identifier) if plain => {
                self.symbol(identifier)
            }
            _ => None,
        };
        let Some(symbol) = target else {
            self.always(assignment.span);
            return;
        };
        if self.frames.params.contains(&symbol) {
            self.push(assignment.span, Hazard::Lexical(symbol));
            return;
        }
        if self
            .parameters
            .is_some_and(|scope| self.cx.facts.scoping.symbol_scope_id(symbol) == scope)
        {
            self.always(assignment.span);
            return;
        }
        let flags = self.cx.facts.scoping.symbol_flags(symbol);
        if flags.is_ambient() || flags.is_const_variable() || flags.is_import() {
            self.always(assignment.span);
        } else if flags.intersects(SymbolFlags::BlockScopedVariable) {
            self.push(assignment.span, Hazard::Lexical(symbol));
        } else if !flags
            .intersects(SymbolFlags::FunctionScopedVariable | SymbolFlags::CatchVariable)
        {
            self.always(assignment.span);
        }
    }

    /// Classifies `expression` itself (its operands are classified on their own).
    fn expression(&mut self, expression: &Expression<'_>) {
        match expression {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::ArrayExpression(_)
            | Expression::ObjectExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::ConditionalExpression(_)
            | Expression::LogicalExpression(_)
            | Expression::SequenceExpression(_)
            | Expression::ParenthesizedExpression(_)
            | Expression::ThisExpression(_)
            | Expression::ImportMeta(_)
            | Expression::NewTarget(_)
            | Expression::JSXFragment(_)
            | Expression::TSAsExpression(_)
            | Expression::TSSatisfiesExpression(_)
            | Expression::TSTypeAssertion(_)
            | Expression::TSNonNullExpression(_)
            | Expression::TSInstantiationExpression(_) => {}
            Expression::TemplateLiteral(template) => {
                if !template.expressions.is_empty() {
                    self.always(template.span);
                }
            }
            Expression::Identifier(identifier) => self.read(identifier),
            Expression::AssignmentExpression(assignment) => self.assignment(assignment),
            Expression::BinaryExpression(binary) => {
                if !matches!(
                    binary.operator,
                    BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
                ) {
                    self.always(binary.span);
                }
            }
            Expression::UnaryExpression(unary) => {
                if !matches!(
                    unary.operator,
                    UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void
                ) {
                    self.always(unary.span);
                }
            }
            Expression::CallExpression(call) => self.call(call),
            Expression::StaticMemberExpression(member) => {
                if !self.plain_member(member) {
                    self.always(member.span);
                }
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => self.call(call),
                ChainElement::StaticMemberExpression(member) => {
                    if !self.plain_member(member) {
                        self.always(member.span);
                    }
                }
                ChainElement::TSNonNullExpression(_) => {}
                other => self.always(other.span()),
            },
            // Classified where every element is visited (a child element is not an expression).
            Expression::JSXElement(_) => {}
            other => self.always(other.span()),
        }
    }
}

impl<'a> Visit<'a> for Items<'_, '_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        self.mark(expression.span().start);
        self.expression(expression);
        walk::walk_expression(self, expression);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.mark(element.span.start);
        self.mark(element.opening_element.name.span().start);
        self.element(element);
        walk::walk_jsx_element(self, element);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        // `typeof undeclared` does not throw.
        if unary.operator == UnaryOperator::Typeof
            && let Expression::Identifier(identifier) = unary.argument.without_parentheses()
            && self.symbol(identifier).is_none()
        {
            return;
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.enter(
            function.node_id(),
            function.scope_id.get(),
            function.r#async,
            function.generator,
        );
        let outer = self.parameters.take();
        walk::walk_function(self, function, flags);
        self.parameters = outer;
        self.leave();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.enter(arrow.node_id(), arrow.scope_id.get(), arrow.r#async, false);
        let outer = self.parameters.take();
        walk::walk_arrow_function_expression(self, arrow);
        self.parameters = outer;
        self.leave();
    }

    fn visit_formal_parameters(&mut self, parameters: &FormalParameters<'a>) {
        let bindings = parameters
            .items
            .iter()
            .map(|item| (item.pattern.get_binding_identifiers(), item.span.end))
            .chain(
                parameters
                    .rest
                    .iter()
                    .map(|rest| (rest.rest.argument.get_binding_identifiers(), rest.span.end)),
            );
        for (identifiers, end) in bindings {
            for identifier in identifiers {
                if let Some(symbol) = identifier.symbol_id.get() {
                    self.frames.declared.insert(symbol, end);
                    self.frames.params.insert(symbol);
                }
            }
        }
        let outer = std::mem::replace(&mut self.parameters, self.scopes.last().copied().flatten());
        walk::walk_formal_parameters(self, parameters);
        self.parameters = outer;
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        self.always(class.span);
        if let Some(id) = &class.id
            && let Some(symbol) = id.symbol_id.get()
        {
            self.frames.declared.insert(symbol, class.span.end);
        }
        walk::walk_class(self, class);
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.kind.is_using() {
            self.always(declaration.span);
        }
        let outer = std::mem::replace(&mut self.lexical, declaration.kind.is_lexical());
        walk::walk_variable_declaration(self, declaration);
        self.lexical = outer;
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if self.lexical {
            for identifier in declarator.id.get_binding_identifiers() {
                if let Some(symbol) = identifier.symbol_id.get() {
                    self.frames.declared.insert(symbol, declarator.span.end);
                }
            }
        }
        if let BindingPattern::ArrayPattern(pattern) = &declarator.id
            && let Some(Expression::CallExpression(call)) = declarator
                .init
                .as_ref()
                .map(Expression::without_parentheses)
        {
            self.tuple = Some((pattern.node_id(), call.node_id()));
        }
        walk::walk_variable_declarator(self, declarator);
        self.tuple = None;
    }

    fn visit_array_pattern(&mut self, pattern: &ArrayPattern<'a>) {
        match self.tuple.take() {
            Some((node, call)) if node == pattern.node_id() => {
                self.push(pattern.span, Hazard::Tuple(call));
            }
            _ => self.always(pattern.span),
        }
        walk::walk_array_pattern(self, pattern);
    }

    fn visit_object_pattern(&mut self, pattern: &ObjectPattern<'a>) {
        self.always(pattern.span);
        walk::walk_object_pattern(self, pattern);
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if property
            .key
            .as_expression()
            .is_some_and(|key| !key.is_literal())
        {
            self.always(property.span);
        }
        walk::walk_object_property(self, property);
    }

    fn visit_spread_element(&mut self, spread: &SpreadElement<'a>) {
        self.always(spread.span);
        walk::walk_spread_element(self, spread);
    }

    fn visit_throw_statement(&mut self, statement: &ThrowStatement<'a>) {
        self.always(statement.span);
        walk::walk_throw_statement(self, statement);
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        self.push(statement.span, Hazard::Exit);
        walk::walk_return_statement(self, statement);
    }

    fn visit_break_statement(&mut self, statement: &BreakStatement<'a>) {
        self.push(statement.span, Hazard::Exit);
    }

    fn visit_continue_statement(&mut self, statement: &ContinueStatement<'a>) {
        self.push(statement.span, Hazard::Exit);
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        self.always(statement.span);
        self.region(|walk| walk::walk_for_statement(walk, statement));
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        self.always(statement.span);
        self.region(|walk| walk::walk_for_in_statement(walk, statement));
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        self.always(statement.span);
        self.region(|walk| walk::walk_for_of_statement(walk, statement));
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.always(statement.span);
        self.region(|walk| walk::walk_while_statement(walk, statement));
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        self.always(statement.span);
        self.region(|walk| walk::walk_do_while_statement(walk, statement));
    }

    fn visit_catch_clause(&mut self, clause: &CatchClause<'a>) {
        self.region(|walk| walk::walk_catch_clause(walk, clause));
    }

    fn visit_switch_case(&mut self, case: &SwitchCase<'a>) {
        for statement in &case.consequent {
            let identifiers = match statement {
                Statement::VariableDeclaration(declaration) if declaration.kind.is_lexical() => {
                    declaration
                        .declarations
                        .iter()
                        .flat_map(|declarator| declarator.id.get_binding_identifiers())
                        .collect()
                }
                Statement::ClassDeclaration(class) => class.id.iter().collect(),
                _ => Vec::new(),
            };
            for identifier in identifiers {
                if let Some(symbol) = identifier.symbol_id.get() {
                    self.frames.jumpy.insert(symbol);
                }
            }
        }
        walk::walk_switch_case(self, case);
    }

    fn visit_decorator(&mut self, decorator: &Decorator<'a>) {
        self.always(decorator.span);
        walk::walk_decorator(self, decorator);
    }

    fn visit_ts_enum_declaration(&mut self, declaration: &TSEnumDeclaration<'a>) {
        self.always(declaration.span);
        walk::walk_ts_enum_declaration(self, declaration);
    }

    fn visit_ts_namespace_declaration(&mut self, declaration: &TSNamespaceDeclaration<'a>) {
        if !declaration.declare {
            self.always(declaration.span);
        }
        walk::walk_ts_namespace_declaration(self, declaration);
    }

    fn visit_ts_import_equals_declaration(&mut self, declaration: &TSImportEqualsDeclaration<'a>) {
        self.always(declaration.span);
        walk::walk_ts_import_equals_declaration(self, declaration);
    }

    fn visit_ts_export_assignment(&mut self, assignment: &TSExportAssignment<'a>) {
        self.always(assignment.span);
        walk::walk_ts_export_assignment(self, assignment);
    }

    // Types run nothing.
    fn visit_ts_type(&mut self, _: &TSType<'a>) {}

    fn visit_ts_type_parameter_instantiation(&mut self, _: &TSTypeParameterInstantiation<'a>) {}
}

/// An object literal Solid may read any property of without running code: every property a
/// plain `key: value` under a static key (no spread, getter, setter, method or computed key),
/// none named `__proto__` (it installs a prototype whose getters an absent option's read runs;
/// `__proto__: null` too, the same shape). Its values are items of their own.
fn plain_object(object: &ObjectExpression<'_>) -> bool {
    object.properties.iter().all(|property| match property {
        ObjectPropertyKind::ObjectProperty(property) => match &property.key {
            PropertyKey::StaticIdentifier(name) => name.name != "__proto__",
            PropertyKey::StaticStringLiteral(name) => name.value != "__proto__",
            PropertyKey::StaticNumericLiteral(_) => true,
            _ => false,
        },
        _ => false,
    })
}
