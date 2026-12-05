//! `solid/no-store-mutation-outside-setter`: a write to a Solid store's read proxy where no
//! setter can be open (eslint-plugin-solid 0.20.1's rule of the same id, in its `v2` presets),
//! narrowed to what the facts prove.
//!
//! Solid 2.0.4's store proxy (`@solidjs/signals`, which `solid-js`'s browser entry
//! re-exports) accepts a write only while the store's family is in the open setter's write
//! scopes (`storeSetter` opens them for its callback, `inDraft`) or a projection's draft
//! operation runs (`writeOverride`). Anywhere else its `set`, `deleteProperty` and
//! `defineProperty` traps return `true` and do nothing; the development build warns
//! `STORE_WRITE_OUTSIDE_SETTER` once per property. Nothing throws, nothing updates.
//!
//! Every decision is a fact, and everything they leave open is silent:
//!
//! - **The host** (`Host::ask_redirects`, `CheckCx::module_build`): a project host (the CLI,
//!   the language server), whose own resolver the facts read, in a proven client build:
//!   `solid-js`'s server entry makes a store a plain object, where the write works. A compile
//!   host is silent: it infers the build from its output, and its bundler may resolve the
//!   server entry (`resolve.conditions`) or redirect `solid-js` (a plugin's `resolveId`).
//! - **The store** (`CheckCx::calls`, built with `CheckCx::solid_host`): the binding
//!   `Calls::tracked` says holds a store's proxy (`Tracked::Store`): the first element of a
//!   proven `createStore`/`createOptimisticStore` tuple, or a proven `createProjection`'s result.
//!   A proven call is the import binding itself (or a namespace member) of Solid 2.0.4, with no
//!   bundler alias the host forwarded and no redirect of the project's own resolver; nothing in
//!   an opaque module (`eval`, `with`, a classic script). Its root must be one Solid wraps (this
//!   rule's walk): a fresh object (no `__proto__` key) or array literal, or no seed (Solid
//!   starts from `{}`). Anything else may be `markRaw`'d, ingested by a shallow store or of an
//!   unwrappable class, and Solid serves it as is.
//! - **The write** (this rule's walk): an assignment (`=`, compound and logical), an update
//!   (`++`, `--`) or a `delete` whose target is a member of that binding itself, one level deep
//!   (`state.count = 1`, `state[key]++`, `delete state.flag`): the root is always the proxy.
//!   Deeper paths are not reported: below the root a value may be raw (`{ shallow: true }`, a
//!   `Date`, a `markRaw` value), where the write works.
//! - **No setter can be open** (`Calls::when`, `Calls::sites`): the write is in the own code of
//!   a global timer's callback (`Scheduled::Timer`: `setTimeout`, `setInterval`,
//!   `requestAnimationFrame`, `requestIdleCallback`) that no site of the module calls (not even
//!   itself), in a module that writes none of those globals (nor `queueMicrotask`) and names no
//!   global object (`globalThis`, `window`, `self`, `global`, `frames`, `top`): otherwise a
//!   replaced timer may run the callback synchronously, inside a setter. The callback is
//!   written in place, or (fact C4) a `const` function used nowhere but as the timer's first
//!   argument, registered where it is declared (`const tick = () => …; setTimeout(tick)`).
//!   Or the write is in the own code of an array method's callback (fact C4: `When::Now` with
//!   no site: a literal given to `forEach`, `map`, … of an array the realm made, outside JSX),
//!   which runs only while the function whose code calls the method runs, and that function
//!   is decided the same way (#83): `setTimeout(() => items.forEach((i) => { state.n = i }))`.
//!   A setter's callback is never walked through (its site is the setter's call), so an array
//!   callback inside one stays silent.
//!   A native event handler is never one: code may dispatch synchronously
//!   (`form.requestSubmit()`, `el.click()`) inside a setter's callback, where the handler's
//!   write lands, and the call facts do not know every such call.
//!
//!   An `async` function or a generator never counts (`FnInfo::deferred`): a generator's body
//!   runs when its iterator is resumed, wherever that is. A setter's callback, a
//!   projection's function, a draft parameter and every function a setter's callback may call
//!   are never one of these, so **the draft write stays silent**.
//! - **TypeScript** (`CheckCx::report_where_accepted`): Solid 2.0.4's `Store<T>` is `T`, so
//!   TypeScript accepts a write unless the user's types reject it (`readonly`, a missing key, a
//!   required key deleted). Reported at once where the coverage fact proves the file
//!   unchecked; elsewhere only where the type layer answers that TypeScript reports none of
//!   those codes at the target; with no type layer, nothing. Nothing in server-only code.
//!
//! No fix: where the write belongs (the setter, `reconcile`, a projection) is the author's
//! choice.
//!
//! Cost: the module's imports and the host first; the timer globals' references (hash
//! lookups); then the call graph (once per module) and its stores; only a module holding one is
//! walked, once, recording each store call's root and each depth-one write to a bare
//! identifier; each candidate costs a binary search (`Calls::enclosing`) and constant-time
//! lookups.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::SymbolId;
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::Needs;
use solid_semantic::calls::{FnId, Scheduled, SolidPrimitive, TIMERS, Tracked, When};
use solid_semantic::host::Build;

use crate::{Check, CheckCx};

pub struct NoStoreMutationOutsideSetter;

pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoStoreMutationOutsideSetter, crate::Presets::v2(2, 2));

const MESSAGE: &str = "this writes a Solid store's read proxy outside its setter: Solid 2 ignores the write (development warns `STORE_WRITE_OUTSIDE_SETTER`) and nothing updates. Write through the setter's draft instead: `setStore(s => { s.key = value })`";

/// What TypeScript reports when the user's types reject the write: a `readonly` property
/// (2540) or index signature (2542), a missing key (2339, 2551), an implicit `any` index
/// (7053), a `delete` of a `readonly` (2704) or required (2790) property.
const REJECTED: [u32; 7] = [2339, 2540, 2542, 2551, 2704, 2790, 7053];

impl Check for NoStoreMutationOutsideSetter {
    fn rule(&self) -> &'static str {
        "solid/no-store-mutation-outside-setter"
    }

    fn description(&self) -> &'static str {
        "a write to a Solid store's read proxy (`state.key = value`, `delete state.key`) in a client timer's callback (or an array method's callback it runs), where no setter is open and Solid 2 ignores it (only where TypeScript accepts the write)"
    }

    fn needs(&self) -> Needs {
        // The coverage and rejection questions (`Ask::Checked`, `Ask::Rejected`).
        Needs::TYPES | Needs::COVERAGE
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        if !cx.imports().imports_solid(&[
            "createStore",
            "createOptimisticStore",
            "createProjection",
            "*",
        ]) {
            return;
        }
        // A compile host infers its build from its output and its bundler's resolver is
        // opaque (a plugin's `resolveId`, `resolve.conditions`): only a project host, whose
        // resolver the facts read, attests the client build.
        if cx.options.host.ask_redirects.is_none() || cx.module_build() != Ok(Build::Client) {
            return;
        }
        if timers_replaceable(cx) {
            return;
        }
        let calls = cx.calls();
        let stores: FxHashMap<NodeId, (SolidPrimitive, SymbolId)> = calls
            .primitive_calls()
            .filter(|(_, call)| call.proven && !call.spread)
            .filter_map(|(node, call)| {
                let symbol = call.getter.or(call.result)?;
                (calls.tracked(symbol) == Some(Tracked::Store))
                    .then_some((node, (call.primitive, symbol)))
            })
            .collect();
        if stores.is_empty() {
            return;
        }
        let symbols: FxHashSet<SymbolId> = stores.values().map(|(_, symbol)| *symbol).collect();
        let mut walk = Writes {
            cx,
            stores: &stores,
            symbols: &symbols,
            wrapped: FxHashSet::default(),
            found: Vec::new(),
        };
        walk.visit_program(&cx.module.program);
        let Writes { wrapped, found, .. } = walk;
        for (target, store) in found {
            if wrapped.contains(&store) && outside_every_setter(cx, target) {
                let diagnostic = cx.diagnostic(target, MESSAGE, Vec::new());
                cx.report_where_accepted(&REJECTED, target, diagnostic);
            }
        }
    }
}

/// Whether the module may make a timer run its callback synchronously: it writes one of the
/// timer globals, or names the global object (`globalThis.setTimeout = fn => fn()`).
fn timers_replaceable(cx: &CheckCx<'_, '_>) -> bool {
    let scoping = &cx.facts.scoping;
    let unresolved = scoping.root_unresolved_references();
    // `queueMicrotask` too: its callback is a microtask (`Scheduled::Microtask`), not one of
    // `TIMERS`, but a module that replaces it may replace the others as well.
    TIMERS.iter().chain([&"queueMicrotask"]).any(|name| {
        unresolved.get(*name).is_some_and(|references| {
            references
                .iter()
                .any(|reference| scoping.get_reference(*reference).is_write())
        })
    }) || GLOBAL_OBJECTS
        .iter()
        .any(|name| unresolved.contains_key(*name))
}

/// The names of the global object.
const GLOBAL_OBJECTS: [&str; 6] = ["globalThis", "window", "self", "global", "frames", "top"];

/// The store's root expression in the call creating it: `createStore(value)`,
/// `createStore(fn, seed)`, `createProjection(fn, seed)`, `createOptimisticStore(value)` or
/// `(fn, seed)`; `None` when the seed is missing (Solid starts from a fresh `{}`).
fn root<'b, 'a>(
    primitive: SolidPrimitive,
    call: &'b CallExpression<'a>,
) -> Option<&'b Argument<'a>> {
    let first = call.arguments.first();
    let seed = match primitive {
        SolidPrimitive::CreateProjection => true,
        _ => first.is_none_or(|first| {
            first.as_expression().is_some_and(|first| {
                matches!(
                    first.get_inner_expression(),
                    Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                )
            })
        }),
    };
    if seed { call.arguments.get(1) } else { first }
}

/// Whether Solid wraps `root` in a proxy: a fresh array literal, or a fresh object literal
/// whose prototype is `Object.prototype` (no `__proto__` key). A value from elsewhere may be
/// `markRaw`'d, ingested by a shallow store or of an unwrappable class, and stays raw.
fn fresh(root: Option<&Argument<'_>>) -> bool {
    let Some(root) = root else {
        return true;
    };
    match root.as_expression().map(Expression::get_inner_expression) {
        Some(Expression::ArrayExpression(_)) => true,
        Some(Expression::ObjectExpression(object)) => {
            object.properties.iter().all(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    super::static_key(&property.key) != Some("__proto__")
                }
                _ => true,
            })
        }
        _ => false,
    }
}

/// Whether the write at `target` runs only where no setter and no projection draft is open
/// (see the module documentation).
fn outside_every_setter(cx: &CheckCx<'_, '_>, target: Span) -> bool {
    let calls = cx.calls();
    let mut function = calls.enclosing(target.start);
    // An array method's callback (`Now` with no site) runs only while the function whose own
    // code calls the method runs: that function decides.
    while function != FnId::MODULE
        && calls.when(function) == When::Now
        && calls.sites(function).is_empty()
        && let Some(holder) = calls.get(function).parent
    {
        function = holder;
    }
    calls.sites(function).is_empty()
        && !calls.get(function).deferred
        && calls.when(function) == When::Scheduled(Scheduled::Timer)
}

/// The depth-one writes to a store binding: their targets' spans, in source order.
struct Writes<'s, 'c, 'x, 'a> {
    cx: &'x CheckCx<'c, 'a>,
    /// The proven store calls, with their binding.
    stores: &'s FxHashMap<NodeId, (SolidPrimitive, SymbolId)>,
    symbols: &'s FxHashSet<SymbolId>,
    /// The bindings whose root Solid provably wraps ([`fresh`]).
    wrapped: FxHashSet<SymbolId>,
    found: Vec<(Span, SymbolId)>,
}

impl Writes<'_, '_, '_, '_> {
    /// Records `member` when its object is a store binding itself (no TypeScript assertion, no
    /// optional chain; parentheses are not kept by the parser and change nothing).
    fn member(&mut self, member: &MemberExpression<'_>) {
        if member.optional() {
            return;
        }
        let object = match member {
            MemberExpression::StaticMemberExpression(member) => &member.object,
            MemberExpression::ComputedMemberExpression(member) => &member.object,
            MemberExpression::PrivateFieldExpression(_) => return,
        };
        let Expression::Identifier(identifier) = object else {
            return;
        };
        let symbol = identifier
            .reference_id
            .get()
            .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id());
        if let Some(symbol) = symbol
            && self.symbols.contains(&symbol)
        {
            self.found.push((member.span(), symbol));
        }
    }

    fn simple(&mut self, target: &SimpleAssignmentTarget<'_>) {
        if let Some(member) = target.as_member_expression() {
            self.member(member);
        }
    }
}

impl<'a> Visit<'a> for Writes<'_, '_, '_, '_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Some(&(primitive, symbol)) = self.stores.get(&call.node_id())
            && fresh(root(primitive, call))
        {
            self.wrapped.insert(symbol);
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if let Some(target) = assignment.left.as_simple_assignment_target() {
            self.simple(target);
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        self.simple(&update.argument);
        walk::walk_update_expression(self, update);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete
            && let Some(member) = unary.argument.as_member_expression()
        {
            self.member(member);
        }
        walk::walk_unary_expression(self, unary);
    }
}
