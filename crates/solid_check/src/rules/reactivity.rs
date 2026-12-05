//! `solid/reactivity`, a narrow and precise subset of eslint-plugin-solid's `reactivity`: a
//! value read once in a component's body, then shown in JSX where the compiler would have
//! tracked the read itself, or read by code that runs later (a stale capture).
//!
//! Every decision comes from the facts layer (`solid_semantic::snapshots`):
//!
//! - **What is read once** ([`CheckCx::captures`]): a `const` at the top level of a component's
//!   body (or a `let` no reference writes, which holds its initializer's value as a `const`
//!   would) that holds a [`Snapshot`]: a value read once from a source, at a path the module
//!   shows can change: a signal's call whose setter is used, a store's member chain at a path
//!   the module writes, a memo's call whose function re-runs on a read its result is computed
//!   from, or a prop (the props premise: a component's props, what `merge`/`omit` derive from
//!   them, and their aliases, `const p = props`, may change; not where every read the snapshot
//!   makes is a prop constant at every render site, `CheckCx::snapshot_constant`: a component
//!   only this module's tags (or member tags of a `const` object), direct calls with an object
//!   literal of constants and row callbacks over a `const` array of such literals run, each
//!   site passing a constant, a value the compiler writes as
//!   a plain data property (a keyed `<For>` item, a `<Show keyed>` parameter, a forwarded
//!   `ctx={ctx}`: #145) or nothing at the key, no spread, the props never written, `merge`'s
//!   default a literal; asked last, of a use about to be reported); with the type layer (ARCHITECTURE.md D12), a call the fact names a
//!   candidate is a source when every candidate's callee is proven one of Solid's accessor
//!   types (`Ask::Accessor`; without a type layer it is silent). Operators, templates,
//!   constants and globals may surround the reads; a read on a branch that may not run is not
//!   decided. Not a member of a value (`props.user.name`, `user().name`: the object read may
//!   stay the same while the source changes, and its members are read live), an omitted or
//!   shadowed key, a store path nothing writes, an array pattern (`Captures::unproven`).
//!   Snapshots spelled as such on purpose are not reported (`initial*`, `default*`,
//!   `static[A-Z]*`, `props.children`).
//! - **Where it is stale** ([`CheckCx::placements`], [`CheckCx::settled`],
//!   [`CheckCx::timing`]): a use as a whole value or a shorthand property (not read through:
//!   `node.kind`, `ctx.format()`; not a JSX tag), not inside a JSX expression marked
//!   `/*@static*/` (at any depth: the author said the compiler must not track it),
//!   - in a tracked position of the component's JSX (an attribute that is not an event handler
//!     or a `ref`, a child; not inside a function written there): the compiler inserts the
//!     identifier once and never again;
//!   - in the own code of a function Solid runs as a computation (`Settled::tracking`: a
//!     memo's or an effect's compute function, a derived signal's or store's function, a native
//!     element's function child) whose owner outlives the code that created it (not
//!     `Timing::detached`): it re-runs only on what it tracks, and reading the source there
//!     would have tracked it;
//!   - in a function that runs after the component's body returned (`Timing::after`, its
//!     anchor the component or a function inside it): a native element's event handler (and a
//!     helper it calls), a timer's or an observer's callback, `onCleanup`, an effect whose
//!     compute re-runs, code inside a computation that re-runs, and what those hold. It reads the
//!     value the body read, not the current one.
//!
//! **The fix** reads the source at the use (`{name}` becomes `{props.name}`, `select(id)`
//! becomes `select(props.id)`, `{ id }` becomes `{ id: props.id }`), and is offered only when it
//! is provably the same program but for that read:
//!
//! - the snapshot is one proven source's read (`Inline::Exact`): a computed value
//!   (`count() * 2`, `` `#${props.id}` ``) is reported without a fix, since inlining it would
//!   run its other leaves and its operators' conversions again (a getter, `valueOf`), and so is
//!   a candidate proven by its type only;
//! - every name the read refers to means the same binding at the use;
//! - the use is not in a function that may run where a read is not a plain read
//!   (`Timing::strict`: an effect's callback, where Solid 2.0.4's development build warns on any
//!   read of a source and throws `PENDING_ASYNC_UNTRACKED_READ` on a pending one; a helper the
//!   component's setup or an effect also calls). There the message says to read the source
//!   where it is tracked and pass the value on;
//! - the read keeps the binding's type: TypeScript's wrappers on the initializer are written
//!   with it (`const a = props.text!` fixes `a` to `(props.text!)`, `as` and `satisfies` alike:
//!   `Snapshot::typed`), and a binding with a type written on it gets no fix;
//! - nothing else depends on the value read once (#146, `withhold_unsafe_fixes`): no other
//!   reference of the binding tests it, compares it, copies it into a local, or hands it (or
//!   anything read from it) to a component whose element holds this use (`{t !== undefined &&
//!   <Child text={t} />}`, `<Show when={t}>`, `if (typeof t !== "string") return`): the test keeps the old value while the
//!   fixed use reads the current one (a `TypeError` once it is `undefined`, or a type
//!   TypeScript narrowed on the binding only); nor is this use such a test for another;
//! - the use is not written back to its own source (in the arguments of the setter bound beside
//!   the read's signal or store, at any depth: `setN(start)`): the snapshot is the point there,
//!   a reset, and `setN(n())` would do nothing. `untrack(() => n())` spells such a snapshot;
//! - in a file TypeScript may check, a use in a function gets no fix when the source was
//!   tested before the binding was declared (`if (!props.text) return null; const t =
//!   props.text;`): the binding keeps the narrowed type, a property read in a closure does not.
//!
//! **Derived functions** (eslint-plugin-solid's derived-signal area): a `const` holding a call
//! of a derived function declared above it in the component's body (`const full = () =>
//! props.first + props.last; const label = full();`) is a snapshot when `const label = <its
//! body>` would be one (`Snapshot::through`); its uses are reported where the call would have
//! been tracked or read the current value, as above. The advice is to call the function there
//! (`{label}` becomes `{full()}`), and the fix is offered only when the body is one proven
//! source's read (`Inline::Exact`): calling it again runs that read and nothing else.
//!
//! **Functions called in place** (an IIFE at the top level of the body, a `.tsrx` code block in
//! setup, `const title = @{ … }`, which lowers to one): the function runs once, with the body,
//! so its own top-level `const`s are snapshots like the body's, and so is a `const` holding
//! `(() => expression)()`, which holds `expression` read once. They are reported, and fixed, as
//! above. One written in JSX (`{@{ … }}`, `{(() => …)()}`), in a handler or any other closure,
//! on a branch, runs again when that does, and so can a named `function` expression that calls
//! itself: never followed.
//!
//! Destructuring the props object or a prop's value (`const { a } = props.inbox`) is
//! `solid/no-destructure`'s: it is about props, which that rule owns, parameter and body alike,
//! and it reports the pattern once rather than each use.
//!
//! Not reported: a `let` written anywhere (even later, or by the same read: what it holds at
//! a use depends on which writes ran; a JSX `ref={x}` the compiler assigns, `solid_plan::assigned_ref`), a `var`, a destructured property with a default, a nested
//! pattern or a rest (what the local holds is not one read), and every use whose timing the
//! facts do not decide: a callback passed to a component or another function (the callee decides
//! when it runs), `queueMicrotask` (it runs in the same task, before Solid's scheduled flush
//! commits a later write, unless that task calls `flush()` itself),
//! `promise.then`, a stored or returned function, code that runs once (an IIFE, `untrack` or
//! `onSettled` in the body, a native `ref`, an effect whose compute does not re-run), a
//! cleanup, a computation or an effect created under an owner the module does not show to
//! outlive it (a `createRoot` callback, and every helper it calls).
//! eslint-plugin-solid reports most of those as untracked reads.
//!
//! The lifetime premise: every report assumes the component may still be mounted when the
//! source changes. One its parent unmounts first (a `<Show>` closed before the write) is
//! reported too: a caller the module does not see may render it conditionally
//! (`docs/rules/listing/reactivity.md`, `signal_writes` `*-disposed-child`).
//!
//! # After `await`
//!
//! A third kind (`after_await`): a source read after an `await` in an async computation's own
//! code, which Solid 2.0.4 does not track (an `async` function returns at its first `await`;
//! the rest runs from a microtask). Only the in-place `async` compute function of a proven
//! `createMemo`, `createEffect` or `createRenderEffect`, a top-level statement after one that
//! awaits whenever it completes, a proven source that the module shows can change, and no
//! code before the `await` that may read the same source (by its name or an alias's, or by
//! running the module's code: a call, or a member read that may be a getter; or, when it runs
//! an import's or a global's code, by the source having escaped the module). No fix. See the submodule's documentation.
//!
//! # Writes
//!
//! A fourth kind (`writes`): a member of a rendered component's props object (the parameter,
//! `merge`/`omit` of it, an alias) assigned or updated, the object itself the target's object.
//! Solid 2.0.4 never sees it: a prop passed as an expression is a getter without a setter (the
//! write throws in strict code), a `merge`/`omit` result ignores it, and a write that lands
//! notifies nothing. Not a write that never runs in either build (`CheckCx::reach`). Only where
//! TypeScript accepts the write (`report_where_accepted`). No fix. See the submodule's
//! documentation.
//!
//! # Expected function
//!
//! A second message kind: a value passed where Solid takes a function. Reported when the call
//! is one of Solid 2.0.4's primitives, identified by the call graph ([`CheckCx::calls`],
//! `PrimitiveCall::identified`: the import binding itself, or a chain of `const` aliases of it
//! read where each holds its value, its specifier attested Solid's), with its arguments at run
//! time known (`PrimitiveCall::arity`: a spread array literal counts its elements), whose
//! first argument Solid 2.0.4 calls as a function in every build (client and server,
//! development and production): `createMemo`, `createDeferred`, `mapArray` (when the result is
//! read), `createEffect`/`createRenderEffect` (the compute function, with the effect function
//! given: one argument is `solid/no-single-arg-create-effect`'s), `untrack`, `createRoot`,
//! `latest`, `createProjection`; and when that argument is provably not a function
//! (`PrimitiveCall::value_first`: a literal, a template, an object or array literal, a unary or
//! binary operation, whatever its operands). Such a value is evaluated once, where the call is
//! made, and the primitive fails on it (it throws, or the effect never runs). `createProjection`
//! skips a falsy derive function (its store then holds the seed), so it is reported only for a
//! value proven truthy (an object, array or regexp literal, `true`, a non-zero number, a
//! non-empty string).
//!
//! Only where TypeScript does not check the file ([`CheckCx::report_unless_checked`]): with
//! Solid's types every one of these is TypeScript's own error. No fix: the program with a
//! function there behaves differently (that is the point), so no rewrite is provably the same.
//! Not reported: a value of unknown kind (`count()`, a prop, a member, a call: it may be a
//! function), `createTrackedEffect` and `action` (Solid 2.0.4 accepts a value there in some
//! builds without failing at once), the positions with a value form (`createSignal`,
//! `createStore`, ...), the other arguments, and a component's props (`<For>`'s children).

use oxc_ast::ast::*;
use oxc_semantic::{ReferenceId, SymbolId};
use oxc_span::GetSpan;
use oxc_str::Ident;
use oxc_syntax::scope::ScopeId;
use rustc_hash::FxHashMap;
use solid_kernel::{Edit, Span, Suggestion};
use solid_semantic::calls::{Scheduled, SolidPrimitive};
use solid_semantic::snapshots::{Inline, Read, Snapshot, Source, Typed};

use super::member_access;

#[path = "reactivity/after_await.rs"]
mod after_await;
#[path = "reactivity/writes.rs"]
mod writes;
use crate::model::{Import, is_solid_module};
use crate::types::{Ask, Question, TypeScope};
use crate::{Check, CheckCx, ComponentFn, Needs, Visits};

pub struct Reactivity;

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta = crate::RuleMeta::new(&Reactivity, crate::Presets::all(1));

impl Check for Reactivity {
    fn rule(&self) -> &'static str {
        "solid/reactivity"
    }

    fn description(&self) -> &'static str {
        "a prop, store or signal read once in a component's body, then shown in JSX or read by code that runs later: it never sees a change"
    }

    fn needs(&self) -> Needs {
        Needs::JSX | Needs::TYPES | Needs::COVERAGE
    }

    fn visits(&self) -> Visits {
        Visits {
            components: true,
            calls: true,
            ..Visits::default()
        }
    }

    fn call(&self, cx: &mut CheckCx<'_, '_>, call: &CallExpression<'_>) {
        expected_function(cx, call);
        after_await::after_await(cx, call);
    }

    fn component(&self, cx: &mut CheckCx<'_, '_>, component: ComponentFn<'_, '_>) {
        if !component.has_block() {
            return;
        }
        writes::writes(cx, component);
        for group in scan(cx, component) {
            if group.asked.is_empty() {
                for (span, message, suggestion) in group.found {
                    cx.report(span, message, suggestion.into_iter().collect());
                }
                continue;
            }
            // Read once only if every callee asked about is an accessor: one case for every
            // use that hangs on the same callees, so each is asked once (opus-pr6 F1).
            for asked in &group.asked {
                if let Some(import) = &asked.import {
                    cx.imported_token(asked.span, import);
                }
            }
            let questions = group
                .asked
                .iter()
                .map(|asked| Question::new(Ask::Accessor, asked.span))
                .collect();
            let diagnostics = group
                .found
                .into_iter()
                .map(|(span, message, suggestion)| {
                    cx.diagnostic(span, message, suggestion.into_iter().collect())
                })
                .collect();
            cx.ask_shared(questions, diagnostics);
        }
    }
}

/// The expected-function kind (see the module documentation): a primitive's first argument
/// that Solid calls, given a value provably not a function.
fn expected_function(cx: &mut CheckCx<'_, '_>, call: &CallExpression<'_>) {
    // Cheap first: a first argument written in place; a file TypeScript checks by its own
    // pragma or dialect.
    let Some(argument) = call
        .arguments
        .first()
        .and_then(|argument| argument.as_expression())
    else {
        return;
    };
    if cx.file_type_scope() == Some(TypeScope::Checked) {
        return;
    }
    let Some(primitive) = cx.calls().primitive(call.node_id()) else {
        return;
    };
    if !primitive.identified() || !primitive.value_first || primitive.arity.is_none() {
        return;
    }
    let name = match primitive.primitive {
        SolidPrimitive::CreateEffect | SolidPrimitive::CreateRenderEffect
            if primitive.arity < Some(2) =>
        {
            return;
        }
        primitive @ (SolidPrimitive::CreateMemo
        | SolidPrimitive::CreateDeferred
        | SolidPrimitive::MapArray
        | SolidPrimitive::CreateEffect
        | SolidPrimitive::CreateRenderEffect
        | SolidPrimitive::Untrack
        | SolidPrimitive::CreateRoot
        | SolidPrimitive::Latest
        | SolidPrimitive::CreateProjection) => primitive.name(),
        _ => return,
    };
    // `createProjection` skips a falsy derive function (`if (el._fn)`): the projection is then
    // a store holding its seed, which works. Only a value proven truthy is a non-function it
    // calls (opus-pr5 B1).
    if primitive.primitive == SolidPrimitive::CreateProjection && !provably_truthy(argument) {
        return;
    }
    let message = format!(
        "Solid's `{name}` takes a function as its first argument, and this is not one: it is a value, evaluated once, here, which `{name}` cannot call. Pass a function that returns it (`() => …`)"
    );
    let diagnostic = cx.diagnostic(argument.span(), message, Vec::new());
    cx.report_unless_checked(diagnostic);
}

/// Whether a value written in place is truthy whatever runs: an object, array or regexp
/// literal, `true`, a non-zero number, a non-empty string. Anything else answers no.
fn provably_truthy(expression: &Expression<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::ObjectExpression(_)
        | Expression::ArrayExpression(_)
        | Expression::RegExpLiteral(_) => true,
        Expression::BooleanLiteral(literal) => literal.value,
        Expression::NumericLiteral(literal) => literal.value != 0.0 && !literal.value.is_nan(),
        Expression::StringLiteral(literal) => !literal.value.is_empty(),
        _ => false,
    }
}

/// The stale uses whose snapshots share one list of candidates ([`Snapshot::candidates`]):
/// one snapshot's uses, or the uses of every call of one derived function
/// ([`Snapshot::through`]). The type questions are theirs together.
struct Group {
    /// What the candidates ask; empty when the snapshot needs no type answer.
    asked: Vec<Asked>,
    found: Vec<(Span, String, Option<Suggestion>)>,
}

/// A callee the type layer is asked to prove an accessor: its token, and the import it reads
/// (the callee itself, or a namespace's member) when it is one, for the project host to decide
/// from the module summaries first (D8).
#[derive(Clone)]
struct Asked {
    span: Span,
    import: Option<Import>,
}

/// Where a use of a snapshot reads it.
#[derive(Clone, Copy)]
enum Stale {
    /// A tracked position of the component's JSX.
    Jsx,
    /// The own code of a computation or a function child: a tracked position.
    Tracked(Scheduled),
    /// Code that runs after the component's body returned, in this role; `strict` when it may
    /// also run where a read of a source is not a plain read.
    Later { role: Scheduled, strict: bool },
}

/// The uses of the component's snapshots where they are stale.
fn scan(cx: &CheckCx<'_, '_>, component: ComponentFn<'_, '_>) -> Vec<Group> {
    let captures = cx.captures(component);
    // A rendered choice (`Snapshot::rendered`, research C6) is `components-return-once`'s
    // alone for now: its uses are not followed here (a follow-up).
    let wanted = |snapshot: &Snapshot| !snapshot.intended && !snapshot.rendered;
    if !captures.iter().any(|(_, snapshot)| wanted(snapshot)) {
        return Vec::new();
    }
    let scoping = &cx.facts.scoping;
    let placements = cx.placements();
    // Every use, from the module's use index: a constant amount per reference.
    let mut uses: Vec<(SymbolId, Span, bool, ScopeId, bool, ReferenceId)> = Vec::new();
    for (symbol, snapshot) in captures.iter() {
        if !wanted(snapshot) {
            continue;
        }
        for &reference in scoping.get_resolved_reference_ids(symbol) {
            solid_kernel::work::tick();
            let Some(placement) = placements.of(reference) else {
                continue;
            };
            // Marked static: the author's decision, in JSX and in every function written there.
            if placement.marked {
                continue;
            }
            let shorthand = match placement.read {
                Read::Whole => false,
                Read::Shorthand => true,
                // Read through: the value may be a store or a props object, whose members stay
                // reactive however reached. A tag: two references, and a component created
                // once.
                Read::Through | Read::Tag => continue,
            };
            let scope = scoping.get_reference(reference).scope_id();
            uses.push((
                symbol,
                placement.span,
                shorthand,
                scope,
                placement.tracked,
                reference,
            ));
        }
    }
    if uses.is_empty() {
        return Vec::new();
    }
    uses.sort_unstable_by_key(|&(_, span, ..)| span.start);
    // When code inside the component runs, and which computed sources change: needed for a use
    // inside a function, or a snapshot of a computed source.
    let needs_timing = uses.iter().any(|&(.., top, _)| !top)
        || captures
            .iter()
            .any(|(_, snapshot)| !snapshot.pending.is_empty());
    let timing = if needs_timing { cx.timing() } else { None };
    let settled = timing.map(|_| cx.settled());
    let calls = timing.map(|_| cx.calls());
    // The grant of research 2.9 (a snapshot only a held signal's branch makes,
    // `Snapshot::folded`, or the stricter walk's sources beside `main`'s, `Snapshot::granted`)
    // rests on a props member alone: only where the props premise decides, a component the
    // module does not render alone (`CheckCx::renders_alone`: a caller it does not see may pass
    // a getter). Rendered alone, the per-prop constancy decides, and what it cannot prove
    // constant (a function literal, a frozen object's member, a `<Show keyed>` value computed)
    // is no grant.
    let grants = !cx
        .calls()
        .function(component.node_id())
        .is_some_and(|id| cx.renders_alone(id));
    // Policy: the first computed source the snapshot waits on decides (`main`'s: that another
    // changes proves nothing of the value read, `m() * n()` with `m` always `0`), or the
    // stricter walk's grant.
    let holds = |snapshot: &Snapshot| {
        (grants || !snapshot.folded)
            && match (timing, settled) {
                (Some(timing), Some(settled)) => {
                    snapshot.waits_on_a_change(grants, |computed| timing.changes(settled, computed))
                }
                _ => snapshot.pending.is_empty(),
            }
    };
    let stale = |at: Span| -> Option<Stale> {
        let (timing, settled, calls) = (timing?, settled?, calls?);
        let own = calls.function(component.node_id())?;
        let id = calls.enclosing(at.start);
        if id == own || !settled.within(own, id) {
            return None;
        }
        if let Some(role) = settled.tracking(id) {
            // A computation whose owner may be disposed at once never runs again.
            return (!timing.detached(id)).then_some(Stale::Tracked(role));
        }
        let after = timing.after(id)?;
        settled.within(own, after.anchor).then_some(Stale::Later {
            role: after.role,
            strict: timing.strict(id),
        })
    };
    // The uses that ask nothing first, then a group per shared list of candidates, keyed by
    // the derived function a call reads through, or else by the snapshot.
    let mut groups = vec![Group {
        asked: Vec::new(),
        found: Vec::new(),
    }];
    let mut index: FxHashMap<SymbolId, usize> = FxHashMap::default();
    let mut constant: FxHashMap<SymbolId, bool> = FxHashMap::default();
    // Each fix offered, where it sits: its group and place, the use, and its snapshot.
    let mut fixes: Vec<(usize, usize, SymbolId, ReferenceId, bool)> = Vec::new();
    // A snapshot whose read never changes as a whole (`Snapshot::never`: every leaf of its
    // initializer is invariant or a read of a plain signal proven never to change, `const x =
    // a()`, `const x = a() && b()` with `b` setterless; #162): it holds what the read in place
    // would. An aggregate of every leaf: a snapshot that reads anything that may change
    // beside keeps the evaluation's answer (#166; research 2.9).
    // Proven last of the snapshot's own premises, where it would be reported: the proof's
    // first question runs a pass over the module (`Unchanging::holds`, #207).
    let narrowed = |snapshot: &Snapshot| {
        snapshot.member.is_none() && snapshot.never.is_some_and(|never| never.holds(cx.calls()))
    };
    for (symbol, span, shorthand, scope, top, reference) in uses {
        let snapshot = captures.snapshot(symbol).expect("wanted");
        if !holds(snapshot) {
            continue;
        }
        let kind = if top { Some(Stale::Jsx) } else { stale(span) };
        let Some(kind) = kind else {
            continue;
        };
        if narrowed(snapshot) {
            continue;
        }
        // The props premise, last: a snapshot of props that are constant at every render site
        // (`CheckCx::snapshot_constant`) never goes stale. Asked once per snapshot.
        if snapshot.source == Source::Props
            && *constant
                .entry(symbol)
                .or_insert_with(|| cx.snapshot_constant(component, &captures, snapshot))
        {
            continue;
        }
        let found = report(cx, symbol, snapshot, scope, span, shorthand, kind);
        let group = if snapshot.candidates.is_empty() {
            0
        } else {
            *index
                .entry(snapshot.through.unwrap_or(symbol))
                .or_insert_with(|| {
                    groups.push(Group {
                        asked: asked(cx, snapshot),
                        found: Vec::new(),
                    });
                    groups.len() - 1
                })
        };
        if found.2.is_some() {
            fixes.push((group, groups[group].found.len(), symbol, reference, top));
        }
        groups[group].found.push(found);
    }
    if !fixes.is_empty() {
        withhold_unsafe_fixes(cx, &captures, &mut groups, &fixes);
    }
    groups
}

/// Takes back each fix that would not be the same program but for the read (#146, the third
/// audit's FIX-2 to FIX-4), from where the module's references sit ([`CheckCx::guards`], one
/// walk of the module) and one summary per binding:
///
/// - **another reference of the binding may guard or narrow this use, or this use guards
///   another**: a reference in a test or a comparison (`{t !== undefined && <Child text={t}
///   />}`, an early `if (!t) return`, `typeof t`, an assertion function's call), one copied
///   into a local (`const ok = t !== undefined`, `const u = t`), or one in a prop or child of a
///   component whose element holds the use (`<Show when={t}><Child text={t} /></Show>`, `<Show
///   when={ctx.node(i)}>`). The test keeps
///   the value read once while the fixed use reads the current one: a `TypeError` once it is
///   `undefined`, where the original showed the old value; for TypeScript, the read written
///   there has no narrowing the binding had. A reference that only hands the value on (a native
///   element's attribute or child, a call's argument, another component's prop) guards
///   nothing here;
/// - **the use is written back to its own source** (in the arguments of the setter bound beside
///   the read's signal or store, at any depth: `setN(start)`, `setForm((f) => { f.name = saved
///   })`): there the snapshot is the point (a reset), and reading the source there makes the
///   write a no-op. The message's advice stays; `untrack(() => n())` spells such a snapshot;
/// - **TypeScript narrowed the source before the binding was declared, and the use is in a
///   function** (a file TypeScript may check, a member read: `if (!props.text) return null;
///   const t = props.text;` then `onClick={() => use(t)}`): the binding keeps the narrowed type,
///   the property read in a closure does not.
fn withhold_unsafe_fixes(
    cx: &CheckCx<'_, '_>,
    captures: &solid_semantic::snapshots::Captures,
    groups: &mut [Group],
    fixes: &[(usize, usize, SymbolId, ReferenceId, bool)],
) {
    // Past the depth gate: nothing is walked, no fix proven.
    if cx.depth().is_err() {
        for &(group, at, ..) in fixes {
            groups[group].found[at].2 = None;
        }
        return;
    }
    let scoping = &cx.facts.scoping;
    let calls = cx.calls();
    let guards = cx.guards();
    let may_be_checked = cx.type_scope().may_be_checked();
    // A function's span (the module's: everything).
    let function_span = |id: solid_semantic::calls::FnId| {
        let function = calls.get(id);
        if function.node.is_some() {
            (function.span.start, function.span.end)
        } else {
            (0, u32::MAX)
        }
    };
    // Each binding's references, summed once (`Summary`): a use then costs a few lookups.
    let mut summaries: FxHashMap<SymbolId, Summary> = FxHashMap::default();
    for &(group, at, symbol, reference, top) in fixes {
        let snapshot = captures.snapshot(symbol).expect("wanted");
        let Some(this) = guards.place(reference) else {
            groups[group].found[at].2 = None;
            continue;
        };
        let summary = summaries
            .entry(symbol)
            .or_insert_with(|| Summary::of(scoping, guards, &function_span, symbol));
        // A test reaches the code of its own function and of the functions written in it. A
        // reference at the same source span (a `.tsrx` `@switch`'s discriminant, which each case
        // reads) is rewritten by the same edit.
        let guarded = summary.unknown
            || (this.guard && {
                let (start, end) = function_span(this.function);
                summary.between(start, end) > summary.between(this.start, this.start + 1)
            })
            || summary.tests.holds(this.start, this.start)
            || summary.owners.holds(this.start, this.start);
        let roots = || snapshot.roots.iter().filter_map(|(_, root)| *root);
        let written_back = roots()
            .filter_map(|root| calls.setter(root))
            .any(|setter| guards.in_write_of(setter, this.start));
        let declared = scoping.symbol_span(symbol).start;
        let narrowed_before = || {
            matches!(snapshot.source, Source::Props | Source::Store)
                && roots().any(|root| guards.first_test(root).is_some_and(|at| at < declared))
        };
        if guarded || written_back || (!top && may_be_checked && narrowed_before()) {
            groups[group].found[at].2 = None;
        }
    }
}

/// Spans, each held by a reference (its offset), that nest or are disjoint: whether a point
/// lies in one held by a reference other than one at a given offset. By distinct start, with
/// the running two largest ends held by different references, a binary search per question
/// (`crate::cx::at_or_before`).
#[derive(Default)]
struct StabbedBy {
    starts: Vec<u32>,
    /// The largest end so far and its reference, then the largest held by another.
    best: Vec<((u32, u32), u32)>,
}

impl StabbedBy {
    fn new(mut spans: Vec<(u32, u32, u32)>) -> Self {
        spans.sort_unstable();
        let mut best = Vec::with_capacity(spans.len());
        let (mut first, mut second) = ((0u32, u32::MAX), 0u32);
        // `second`'s holder: only needed to merge a repeated holder into it.
        let mut second_by = u32::MAX;
        let mut starts: Vec<u32> = Vec::with_capacity(spans.len());
        for (start, end, by) in spans {
            solid_kernel::work::tick();
            if by == first.1 {
                first.0 = first.0.max(end);
            } else if by == second_by {
                second = second.max(end);
                if second > first.0 {
                    std::mem::swap(&mut first.0, &mut second);
                    std::mem::swap(&mut first.1, &mut second_by);
                }
            } else if end > first.0 {
                second = first.0;
                second_by = first.1;
                first = (end, by);
            } else if end > second {
                second = end;
                second_by = by;
            }
            if starts.last() == Some(&start) {
                *best.last_mut().expect("beside its start") = (first, second);
            } else {
                starts.push(start);
                best.push((first, second));
            }
        }
        Self { starts, best }
    }

    /// Whether `at` lies in a span held by a reference not at `besides`.
    fn holds(&self, at: u32, besides: u32) -> bool {
        let Some(index) = crate::cx::at_or_before(&self.starts, at) else {
            return false;
        };
        let ((end, by), second) = self.best[index];
        if by != besides { end > at } else { second > at }
    }
}

/// A binding's references, by where they may guard a use ([`withhold_unsafe_fixes`]).
#[derive(Default)]
struct Summary {
    /// A reference the walk did not see.
    unknown: bool,
    /// The references' distinct offsets, sorted, and how many lie before each.
    starts: Vec<u32>,
    before: Vec<usize>,
    /// The functions of the references in a test or copied into a local.
    tests: StabbedBy,
    /// The component elements whose prop or child holds a reference.
    owners: StabbedBy,
}

impl Summary {
    fn of(
        scoping: &oxc_semantic::Scoping,
        guards: &crate::Guards,
        function_span: &dyn Fn(solid_semantic::calls::FnId) -> (u32, u32),
        symbol: SymbolId,
    ) -> Self {
        let mut summary = Summary::default();
        let (mut tests, mut owners) = (Vec::new(), Vec::new());
        for &reference in scoping.get_resolved_reference_ids(symbol) {
            solid_kernel::work::tick();
            let Some(place) = guards.place(reference) else {
                summary.unknown = true;
                continue;
            };
            summary.starts.push(place.start);
            if place.guard || place.alias {
                let (start, end) = function_span(place.function);
                tests.push((start, end, place.start));
            }
            if let Some(owner) = place.owner {
                owners.push((owner.start, owner.end, place.start));
            }
        }
        summary.starts.sort_unstable();
        let mut distinct: Vec<u32> = Vec::with_capacity(summary.starts.len());
        for (index, &start) in summary.starts.iter().enumerate() {
            solid_kernel::work::tick();
            if distinct.last() != Some(&start) {
                distinct.push(start);
                summary.before.push(index);
            }
        }
        summary.before.push(summary.starts.len());
        summary.starts = distinct;
        summary.tests = StabbedBy::new(tests);
        summary.owners = StabbedBy::new(owners);
        summary
    }

    /// How many references lie in `start..end`.
    fn between(&self, start: u32, end: u32) -> usize {
        self.below(end) - self.below(start)
    }

    /// How many references lie before `at`.
    fn below(&self, at: u32) -> usize {
        solid_kernel::work::tick();
        let index = match self.starts.binary_search(&at) {
            Ok(index) | Err(index) => index,
        };
        self.before[index]
    }
}

/// The read a snapshot holds, as written (`props.name`, `count()`, `state.user.name`).
fn read(cx: &CheckCx<'_, '_>, snapshot: &Snapshot) -> String {
    let text =
        &cx.module.program.source_text[snapshot.read.start as usize..snapshot.read.end as usize];
    match &snapshot.member {
        None => text.to_owned(),
        Some(key) => format!("{text}{}", member_access(key)),
    }
}

/// The longest read a message quotes in full, in bytes.
const QUOTED: usize = 80;

/// The read as a message quotes it: in full up to [`QUOTED`] bytes, else its start and `…`.
/// Every use's message quotes it, so a long initializer quoted in full would make the
/// messages cost its length times its uses (opus-pr6 F1); a fix still writes it in full.
fn quoted(cx: &CheckCx<'_, '_>, snapshot: &Snapshot) -> String {
    let text =
        &cx.module.program.source_text[snapshot.read.start as usize..snapshot.read.end as usize];
    let member = snapshot.member.as_deref().map(member_access);
    let length = text.len() + member.as_ref().map_or(0, String::len);
    if length <= QUOTED {
        return format!("{text}{}", member.unwrap_or_default());
    }
    let mut end = QUOTED - 1;
    while !text.is_char_boundary(end.min(text.len())) {
        end -= 1;
    }
    format!("{}…", &text[..end.min(text.len())])
}

/// The type questions a snapshot's candidates ask.
fn asked(cx: &CheckCx<'_, '_>, snapshot: &Snapshot) -> Vec<Asked> {
    snapshot
        .candidates
        .iter()
        .map(|candidate| {
            let import =
                cx.imports()
                    .get(candidate.symbol)
                    .and_then(|import| match &candidate.property {
                        None => Some(import.clone()),
                        Some(property)
                            if import.is_namespace() && !is_solid_module(&import.source) =>
                        {
                            Some(Import {
                                source: import.source.clone(),
                                imported: property.clone(),
                                kind: import.kind,
                            })
                        }
                        Some(_) => None,
                    });
            Asked {
                span: candidate.span,
                import,
            }
        })
        .collect()
}

fn report(
    cx: &CheckCx<'_, '_>,
    symbol: SymbolId,
    snapshot: &Snapshot,
    scope: ScopeId,
    span: Span,
    shorthand: bool,
    kind: Stale,
) -> (Span, String, Option<Suggestion>) {
    let scoping = &cx.facts.scoping;
    let name = scoping.symbol_name(symbol);
    let source_text = cx.module.program.source_text;
    let read = quoted(cx, snapshot);
    let what = match snapshot.source {
        Source::Props => "the prop's value",
        Source::Store => "the store's value",
        Source::Signal => "the signal's value",
        Source::Memo => "the memo's value",
        Source::Accessor => "the accessor's value",
    };
    let holds = if snapshot.derived {
        format!("computed from {what}")
    } else {
        what.to_owned()
    };
    let strict = matches!(kind, Stale::Later { strict: true, .. });
    // What to do about it: read the source at the use, where that is the same program but for
    // the read; elsewhere, where the read belongs.
    let verb = if snapshot.through.is_some() {
        "Call"
    } else {
        "Read"
    };
    let advice = if strict {
        format!(
            "{verb} `{read}` where it is tracked (JSX, a memo, an effect's compute function) and pass the value here"
        )
    } else if snapshot.through.is_some() && matches!(kind, Stale::Jsx) {
        format!("Call `{read}` here, where the compiler tracks it")
    } else if snapshot.through.is_some() {
        format!("Call `{read}` here")
    } else if snapshot.derived {
        "Compute it here from the current value, or in a memo".to_owned()
    } else if matches!(kind, Stale::Jsx) {
        format!("Read `{read}` here, where the compiler tracks it")
    } else {
        format!("Read `{read}` here")
    };
    let why = match kind {
        Stale::Jsx => "this JSX shows it once and never updates".to_owned(),
        Stale::Tracked(role) => {
            let what = match role {
                Scheduled::Inserted => "this function child",
                _ => "this computation",
            };
            format!("{what} re-runs only on what it tracks, and this value is not tracked")
        }
        Stale::Later { role, .. } => {
            let runs = match role {
                Scheduled::Handler => "this event handler runs later",
                Scheduled::Timer => "this timer callback runs later",
                Scheduled::Observer => "this observer callback runs later",
                Scheduled::Cleanup => "this cleanup runs later",
                Scheduled::Inserted => "this function child runs again later",
                Scheduled::Effect | Scheduled::RenderEffect => "this effect runs again later",
                _ => "this computation runs again later",
            };
            format!("{runs} and reads that value, not the current one")
        }
    };
    let message = format!(
        "`{name}` holds `{read}`, {holds} when the component ran: {why}. {advice} (or name it `initial{}` if a snapshot is meant)",
        capitalized(name)
    );
    // The fix: the same program but for one read of the source (the module documentation).
    let same_root = || {
        snapshot.roots.iter().all(|(root, binding)| {
            let root = &source_text[root.start as usize..root.end as usize];
            scoping.find_binding(scope, Ident::from(root)) == *binding
        })
    };
    // The read with the initializer's TypeScript wrappers, whose type the binding has
    // (`props.text!`, `(props.text as string)`); none with a type written on the binding.
    let typed = snapshot.typed != Typed::Annotated;
    let suggestion =
        (snapshot.inline == Inline::Exact && !strict && typed && same_root()).then(|| {
            let full = match snapshot.typed {
                Typed::Wrapped(wrapped) => {
                    let text = &source_text[wrapped.start as usize..wrapped.end as usize];
                    let member = snapshot.member.as_deref().map(member_access);
                    format!("({text}){}", member.unwrap_or_default())
                }
                _ => self::read(cx, snapshot),
            };
            let replacement = if shorthand {
                format!("{name}: {full}")
            } else {
                full
            };
            Suggestion::new(
                format!("{verb} `{read}` here"),
                vec![Edit::new(span, replacement)],
            )
        });
    (span, message, suggestion)
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
