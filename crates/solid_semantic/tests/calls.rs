//! The call graph, primitive calls and component use sites (`solid_semantic::calls`), on the
//! reproducers of the #9, #10 and #18 reviews and on adversarial cost inputs.

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::calls::{
    Calls, Changes, Escape, FnId, Host, Never, Reach, Rendered, Role, SolidPrimitive, Unshown,
    UseKind, Writer,
};
use solid_semantic::{Imports, Scoping, build_scoping};

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

struct Facts {
    source: String,
    scoping: Scoping,
    calls: Calls,
}

/// Whether `symbol` is closed data (`Calls::data`).
fn is_closed(calls: &Calls, symbol: oxc_syntax::symbol::SymbolId) -> bool {
    matches!(calls.data(symbol), solid_semantic::calls::Data::Closed(_))
}

/// The facts of `source`, an ES module, in a Solid 2.0.4 project ([`Host::SOLID`]).
fn facts(source: &str) -> Facts {
    facts_in(source, Host::SOLID)
}

/// `source` as an ES module (an empty `export {}` appended: a snippet without imports or exports
/// would parse as a script).
fn facts_in(source: &str, host: Host) -> Facts {
    facts_at(&format!("{source}\nexport {{}};"), "test.tsx", host)
}

fn facts_at(source: &str, path: &str, host: Host) -> Facts {
    let allocator = Allocator::default();
    let document = Document::new(source, path);
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, host);
    Facts {
        source: source.to_owned(),
        scoping,
        calls,
    }
}

impl Facts {
    /// The innermost function holding the first occurrence of `marker`.
    fn at(&self, marker: &str) -> FnId {
        let offset = self
            .source
            .find(marker)
            .unwrap_or_else(|| panic!("no {marker}"));
        self.calls.enclosing(offset as u32)
    }

    fn symbol(&self, name: &str) -> oxc_syntax::symbol::SymbolId {
        self.scoping
            .symbol_ids()
            .find(|&symbol| self.scoping.symbol_name(symbol) == name)
            .unwrap_or_else(|| panic!("no binding {name}"))
    }

    /// The function the binding `name` holds.
    fn bound(&self, name: &str) -> FnId {
        self.calls
            .bound(self.symbol(name))
            .unwrap_or_else(|| panic!("{name} holds no function"))
    }

    /// The functions Solid runs in one of `roles`.
    fn callbacks(&self, roles: &[Role]) -> Vec<FnId> {
        self.calls
            .callbacks()
            .filter(|(_, role, _)| roles.contains(role))
            .map(|(function, ..)| function)
            .collect()
    }

    /// Whether the code at `marker` can run inside a callback of one of `roles`.
    fn reach(&self, roles: &[Role], marker: &str) -> Reach {
        self.calls
            .region(self.callbacks(roles))
            .get(self.at(marker))
    }

    fn primitives(&self) -> Vec<SolidPrimitive> {
        let mut found: Vec<_> = self
            .calls
            .primitive_calls()
            .map(|(_, call)| (call.span.start, call.primitive))
            .collect();
        found.sort_by_key(|(start, _)| *start);
        found.into_iter().map(|(_, primitive)| primitive).collect()
    }
}

const SETTER: &[Role] = &[Role::Setter];

// ---- Primitive calls -------------------------------------------------------------------------

#[test]
fn primitives_by_import_alias_and_namespace() {
    let f = facts(
        r#"import { createSignal as cs, createMemo, untrack } from "solid-js";
import * as S from "solid-js";
import { createStore } from "@solidjs/signals";
import { untrack as u2, createSignal as webSignal } from "@solidjs/web";
const alias = createMemo;
cs(0); S.createEffect(() => 1, () => 2); createStore({}); alias(() => 1); u2(() => 1);
webSignal(0);
untrack(() => 1);"#,
    );
    use SolidPrimitive::*;
    assert_eq!(
        f.primitives(),
        [
            CreateSignal,
            CreateEffect,
            CreateStore,
            CreateMemo,
            Untrack,
            Untrack
        ]
    );
}

#[test]
fn not_solid_primitives() {
    let f = facts(
        r#"import { createSignal } from "./solid";
import { createStore } from "solid-js/store";
import { createMemo } from "solid-js";
function local(createMemo) { createMemo(() => 1); }
createSignal(0); createStore({});
const notSolid = { createMemo }; notSolid.createMemo(() => 1);
new createMemo(() => 1);
globalThis.createEffect(() => 1);"#,
    );
    assert!(f.primitives().is_empty(), "{:?}", f.primitives());
}

#[test]
fn primitive_bindings_and_arguments() {
    let f = facts(
        r#"import { createSignal, createMemo, createStore, createEffect } from "solid-js";
const [count, setCount] = createSignal(0);
const [state] = createStore({ n: 1 });
let [mutable, setMutable] = createSignal(0); setMutable = null;
const total = createMemo(() => count() + 1);
createEffect(() => count());"#,
    );
    let mut calls: Vec<_> = f.calls.primitive_calls().map(|(_, call)| call).collect();
    calls.sort_by_key(|call| call.span.start);
    assert_eq!(calls[0].getter, Some(f.symbol("count")));
    assert_eq!(calls[0].setter, Some(f.symbol("setCount")));
    assert_eq!(calls[1].getter, Some(f.symbol("state")));
    assert_eq!(calls[1].setter, None);
    assert_eq!(
        calls[2].getter, None,
        "a `let` tuple is not the standard shape"
    );
    assert_eq!(
        calls[2].setter, None,
        "a reassigned setter is not the tuple's"
    );
    assert_eq!(calls[3].result, Some(f.symbol("total")));
    assert_eq!(calls[3].callbacks.len(), 1);
    assert_eq!(calls[4].arguments, 1, "#23: a one-argument createEffect");
    assert_eq!(calls[4].callbacks, [(0, f.at("count());"))]);
}

/// #10: whether the first argument is provably not a function (`createSignal(fn)` is derived,
/// with another setter).
#[test]
fn primitive_value_first() {
    let f = facts(
        r#"import { createSignal } from "solid-js";
const v = 0;
createSignal();
createSignal(0, { name: "a" });
createSignal(`t`);
createSignal(-1);
createSignal({ a: 1 });
createSignal(() => 1);
createSignal(v);
createSignal(...args);"#,
    );
    let mut calls: Vec<_> = f.calls.primitive_calls().map(|(_, call)| call).collect();
    calls.sort_by_key(|call| call.span.start);
    let value_first: Vec<bool> = calls.iter().map(|call| call.value_first).collect();
    assert_eq!(
        value_first,
        [true, true, true, true, true, false, false, false]
    );
}

/// #18: a tuple's halves through type assertions, which do not run (`as`, `!`, `satisfies`,
/// `<T>`), as for a single binding.
#[test]
fn primitive_bindings_through_type_assertions() {
    let f = facts(
        r#"import { createSignal } from "solid-js";
const [a, setA] = createSignal(0) as any;
const [b, setB] = (createSignal(0) satisfies unknown)!;"#,
    );
    let mut calls: Vec<_> = f.calls.primitive_calls().map(|(_, call)| call).collect();
    calls.sort_by_key(|call| call.span.start);
    assert_eq!(calls[0].getter, Some(f.symbol("a")));
    assert_eq!(calls[0].setter, Some(f.symbol("setA")));
    assert_eq!(calls[1].getter, Some(f.symbol("b")));
    assert_eq!(calls[1].setter, Some(f.symbol("setB")));
}

// ---- #9: functions reached inside a setter callback (pr9 H1/H2) -----------------------------

/// A setter's callback literal is a context of its own; what it calls directly is `Unknown`
/// (round 5: only a verified role gives `Yes`), what nothing reached calls is `No`. A setter
/// called through an alias (`up`) gives its function no role.
#[test]
fn setter_callbacks_are_contexts_and_direct_calls_are_unknown() {
    let f = facts(
        r#"import { createStore } from "solid-js";
function early() { setState(() => { inc(); "W0"; }); }
const [state, setState] = createStore({ count: 0 });
const up = setState;
const i = inc;
up(() => i());
function inc() { state.count++; "W1"; }
function never() { state.count++; "W2"; }
never();"#,
    );
    assert_eq!(f.reach(SETTER, "W0"), Reach::Yes);
    assert_eq!(f.reach(SETTER, "W1"), Reach::Unknown);
    assert_eq!(f.reach(SETTER, "W2"), Reach::No);
    assert_eq!(f.calls.sites(f.bound("inc")).len(), 2);
    assert_eq!(
        f.callbacks(SETTER),
        [f.at("W0")],
        "`up(…)` is not a setter call"
    );
}

#[test]
fn pr9_h1_indirect_calls_are_unknown() {
    let f = facts(
        r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
class Counter { inc() { state.count++; "W1"; } }
const c = new Counter(); setState(() => c.inc());
function makeInc() { return () => { state.count++; "W2"; }; }
const inc = makeInc(); setState(() => inc());
let handler; handler = () => { state.count++; "W3"; };
setState(() => handler());
const actions = { inc() { state.count++; "W4"; } };
const { inc: inc2 } = actions; setState(() => inc2());
const registry = []; registry.push(() => { state.count++; "W5"; });
setState(() => registry.forEach(f => f()));"#,
    );
    for marker in ["W1", "W2", "W3", "W4", "W5"] {
        assert_eq!(f.reach(SETTER, marker), Reach::Unknown, "{marker}");
    }
}

#[test]
fn pr9_h2_setter_escapes() {
    let f = facts(
        r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
const api = { set: setState };
setState.call(null, () => { state.count = 3; "W1"; });
function Child(props) { return <button onClick={() => props.update(() => { state.count++; "W2"; })} />; }
function App() { return <Child update={setState} />; }
function early() { helper(setState); }
function helper(set) { set(() => { state.count = 2; "W3"; }); }"#,
    );
    let setter = f.symbol("setState");
    let kinds: Vec<UseKind> = f.calls.uses(setter).iter().map(|(_, u)| u.kind).collect();
    assert!(kinds.contains(&UseKind::Other), "{kinds:?}"); // `{ set: setState }`
    assert!(kinds.contains(&UseKind::MethodCall));
    assert!(kinds.contains(&UseKind::JsxAttribute));
    assert!(!is_closed(&f.calls, setter));
    // The callbacks given through the escaped setter are not proven setter callbacks.
    for marker in ["W1", "W2", "W3"] {
        assert_eq!(f.reach(SETTER, marker), Reach::Unknown, "{marker}");
    }
}

/// Later sites run from the scheduler, which any code may drain (`flush()` through any route:
/// `flush.call`, a computed namespace member, `untrack(flush)`, a helper module, a renderer):
/// never `No` (review §2).
#[test]
fn effect_halves_are_unknown_whatever_drains_the_scheduler() {
    let source = r#"import { createStore, createEffect, onSettled, flush } from "solid-js";
const [state, setState] = createStore({ count: 0 });
createEffect(() => state.count, () => { state.count++; "W1"; });
onSettled(() => { helper(); });
function helper() { state.count++; "W2"; }
createEffect(() => { "W3"; return state.count; }, () => {});
setState(() => { "FLUSH"; });"#;
    for drain in [
        r#""FLUSH";"#,
        "flush();",
        "flush.call(null);",
        "untrack(flush);",
        "drain();",
        "render(() => null, document.body);",
    ] {
        let f = facts(&source.replace(r#""FLUSH";"#, drain));
        for marker in ["W1", "W2", "W3"] {
            assert_eq!(f.reach(SETTER, marker), Reach::Unknown, "{drain} {marker}");
        }
    }
}

/// Review §2: a render effect's apply half may run before `createRenderEffect` returns.
#[test]
fn render_effect_apply_half_is_not_later() {
    let f = facts(
        r#"import { createRenderEffect, createRoot, createEffect, onSettled, flush } from "solid-js";
import * as S from "solid-js";
function H() { "H"; }
function ctx() { createRoot(() => createRenderEffect(() => 1, H)); }
function E() { "E"; }
function ctx2() { createRoot(() => { createEffect(() => 1, E); S["flush"](); }); }
function O() { "O"; }
function ctx3() { createRoot(() => { onSettled(O); flush.call(null); }); }
function ctx4() { createRoot(() => createRenderEffect(() => 1, () => { "R"; })); }"#,
    );
    assert_eq!(
        f.calls.runs_in(f.bound("H"), f.bound("ctx")),
        Reach::Unknown
    );
    assert_eq!(
        f.calls.runs_in(f.bound("E"), f.bound("ctx2")),
        Reach::Unknown
    );
    assert_eq!(
        f.calls.runs_in(f.bound("O"), f.bound("ctx3")),
        Reach::Unknown
    );
    assert_eq!(f.callbacks(&[Role::RenderEffect]), [f.at(r#""R""#)]);
    assert_eq!(f.calls.get(f.bound("H")).escape, Some(Escape::Passed));
    assert_eq!(
        f.calls.runs_in(f.at(r#""R""#), f.bound("ctx4")),
        Reach::Unknown
    );
}

#[test]
fn sync_primitives_run_inside() {
    let f = facts(
        r#"import { createStore, untrack, createRoot, runWithOwner, getOwner } from "solid-js";
const [state, setState] = createStore({ n: 0 });
setState(() => {
  untrack(() => { "W1"; });
  createRoot(() => { "W2"; });
  runWithOwner(null, () => { "W3"; });
  queueMicrotask(() => { "W4"; });
});"#,
    );
    // `untrack` may hand its function to an external source's bridge (`enableExternalSource`,
    // registered anywhere): no role. `createRoot` may throw before running it (development
    // preflights). `runWithOwner(null, …)` reads nothing before running it.
    assert_eq!(f.reach(SETTER, "W1"), Reach::Unknown);
    assert_eq!(f.reach(SETTER, "W2"), Reach::Unknown);
    assert_eq!(f.reach(SETTER, "W3"), Reach::Yes);
    assert_eq!(f.reach(SETTER, "W4"), Reach::Unknown);
}

#[test]
fn member_calls_bind_call_apply_escape() {
    let f = facts(
        r#"function a() {} function b() {} function c() {} function d() {} function e() {}
a.call(null); b.apply(null, []); const bb = c.bind(null); d.displayName = "x"; typeof e; e();"#,
    );
    for name in ["a", "b", "c", "d"] {
        assert_eq!(
            f.calls.get(f.bound(name)).escape,
            Some(Escape::Member),
            "{name}"
        );
    }
    assert_eq!(f.calls.get(f.bound("e")).escape, None);
}

#[test]
fn each_reference_is_one_use() {
    let f = facts("const o = {}; o.m(); o.x = 1; o.y; f(o); typeof o;");
    let kinds: Vec<UseKind> = f
        .calls
        .uses(f.symbol("o"))
        .iter()
        .map(|(_, u)| u.kind)
        .collect();
    assert_eq!(kinds.len(), 5, "{kinds:?}");
    assert_eq!(kinds[0], UseKind::MethodCall);
    assert_eq!(kinds[1], UseKind::Member { write: true });
    assert_eq!(kinds[2], UseKind::Member { write: false });
    assert!(matches!(kinds[3], UseKind::Argument { index: 0, .. }));
    assert_eq!(kinds[4], UseKind::Typeof);
}

#[test]
fn eval_and_with_make_everything_escape() {
    for source in [
        "function a() {} a(); eval('a()');",
        "function a() {} a(); with (obj) { x; }",
    ] {
        let f = facts(source);
        assert_eq!(
            f.calls.get(f.bound("a")).escape,
            Some(Escape::Eval),
            "{source}"
        );
    }
    // Whatever binds `eval`, a call of it may be direct eval (review §2: a parameter holding
    // the intrinsic).
    for source in [
        "function eval() {} function a() {} a(); eval();",
        "function H() { 'H'; } function ctx() { (function (eval) { eval('H()'); })(eval); }",
    ] {
        let f = facts(source);
        assert!(f.calls.opaque(), "{source}");
    }
    let f =
        facts("function H() { 'H'; } function ctx() { (function (eval) { eval('H()'); })(eval); }");
    assert_eq!(
        f.calls.runs_in(f.bound("H"), f.bound("ctx")),
        Reach::Unknown
    );
}

#[test]
fn reassigned_bindings_and_exports_escape() {
    let f = facts(
        r#"function a() {} a = null;
let b = () => {}; b();
let c = () => { 'C'; }; c = () => {};
export function d() {}
function e() {} export { e };
const g = () => {}; export default g;
export const h = () => {};"#,
    );
    assert_eq!(
        f.calls.get(f.bound_or_at("a")).escape,
        Some(Escape::Reassigned)
    );
    assert_eq!(f.calls.get(f.bound("b")).escape, None);
    assert_eq!(f.calls.get(f.at("'C'")).escape, Some(Escape::Reassigned));
    for name in ["d", "e", "g", "h"] {
        assert_eq!(
            f.calls.get(f.bound(name)).escape,
            Some(Escape::Exported),
            "{name}"
        );
    }
}

impl Facts {
    /// The function declared as `name` (`function name`), bound or not.
    fn bound_or_at(&self, name: &str) -> FnId {
        self.at(&format!("function {name}"))
    }
}

#[test]
fn type_only_references_are_not_uses() {
    let f = facts(
        r#"function Toast(msg: string) { return <div>{msg}</div>; }
type T = ReturnType<typeof Toast>;
const x = Toast("x") as ReturnType<typeof Toast>;
export function App() { return <button onClick={() => Toast("x")}>x</button>; }"#,
    );
    let toast = f.bound("Toast");
    assert_eq!(f.calls.get(toast).escape, None);
    assert_eq!(f.calls.rendered(toast), Rendered::No);
}

#[test]
fn recursion_and_mutual_recursion() {
    let f = facts(
        r#"import { createStore } from "solid-js";
const [s, set] = createStore({});
function a(n) { if (n) b(n - 1); "A"; }
function b(n) { a(n); "B"; }
set(() => a(3));
function c() { c(); "C"; }"#,
    );
    // A direct call never proves `Yes` (round 5).
    assert_eq!(f.reach(SETTER, "\"A\""), Reach::Unknown);
    assert_eq!(f.reach(SETTER, "\"B\""), Reach::Unknown);
    assert_eq!(f.reach(SETTER, "\"C\""), Reach::No);
}

// ---- #10: compute functions and component setup (pr10 §1, cases) ----------------------------

#[test]
fn compute_region() {
    let f = facts(
        r#"import { createSignal, createMemo, createEffect } from "solid-js";
const [n, setN] = createSignal(0);
function write() { setN(1); "W2"; }
const m = createMemo(() => { setN(1); "W1"; write(); return <button onClick={() => { "W3"; }} />; });
createEffect(() => n(), () => { "W4"; });"#,
    );
    let compute = &[Role::Compute];
    assert_eq!(f.reach(compute, "W1"), Reach::Yes);
    assert_eq!(f.reach(compute, "W2"), Reach::Unknown);
    assert_eq!(f.reach(compute, "W3"), Reach::Unknown);
    // An effect half runs whenever the scheduler drains.
    assert_eq!(f.reach(compute, "W4"), Reach::Unknown);
}

#[test]
fn pr10_component_shaped_but_not_rendered() {
    // a_typeof: called only directly, a type-only reference.
    let f = facts(
        r#"import { createSignal } from "solid-js";
const [toasts, setToasts] = createSignal<string[]>([]);
function Toast(msg: string) { setToasts([...toasts(), msg]); return <div>{msg}</div>; }
type T = ReturnType<typeof Toast>;
export function App() { return <button onClick={() => Toast("x")}>x</button>; }"#,
    );
    assert_eq!(f.calls.rendered(f.bound("Toast")), Rendered::No);
    // b_objprop, f_returned, g_new, h_ternary, r: anonymous functions that escape.
    for (source, marker) in [
        (
            "const actions = { show: () => { 'M'; return <div />; } };\nexport function App() { return <button onClick={() => actions.show()} />; }",
            "'M'",
        ),
        (
            "export function useOpener() { return [o, () => { 'M'; return <div />; }] as const; }",
            "'M'",
        ),
        (
            "class Btn { constructor(public f: () => unknown) {} }\nconst b = new Btn(() => { 'M'; return <div />; });",
            "'M'",
        ),
        (
            "const handler = n() > 0 ? () => { 'M'; return <span />; } : () => null;\nhandler();",
            "'M'",
        ),
        (
            "const routes = [{ path: '/', component: () => { 'M'; return <div />; } }];",
            "'M'",
        ),
    ] {
        let f = facts(source);
        assert_eq!(
            f.calls.rendered(f.at(marker)),
            Rendered::Unknown,
            "{source}"
        );
    }
}

#[test]
fn rendered_components() {
    let f = facts(
        r#"import { Dynamic } from "@solidjs/web";
import { createComponent } from "solid-js";
function Tag() { return <i />; }
function Direct() { return <i />; }
function ViaDynamic() { return <i />; }
function ViaCreate() { return <i />; }
function Called() { return <i />; }
function Unused() { return <i />; }
export function Exported() { return <i />; }
const Alias = Tag;
function Row() { return <li />; }
const hoc = HOC(() => <div />);
export default function App() {
  return <ul><Direct /><Alias /><Dynamic component={ViaDynamic} />{createComponent(ViaCreate, {})}{Called()}{Row()}</ul>;
}"#,
    );
    // Round 5: only a tag naming the function's own binding is `Written`; a tag through an
    // alias, `<Dynamic component>` and `createComponent` pass it on (`Unknown`).
    assert_eq!(f.calls.rendered(f.bound("Direct")), Rendered::Written);
    assert_eq!(f.calls.rendered(f.bound("Tag")), Rendered::Unknown);
    assert_eq!(f.calls.rendered(f.bound("ViaDynamic")), Rendered::Unknown);
    assert_eq!(f.calls.rendered(f.bound("ViaCreate")), Rendered::Unknown);
    assert_eq!(f.calls.rendered(f.bound("Called")), Rendered::No);
    assert_eq!(f.calls.rendered(f.bound("Row")), Rendered::No);
    assert_eq!(f.calls.rendered(f.bound("Unused")), Rendered::Unused);
    assert_eq!(f.calls.rendered(f.bound("Exported")), Rendered::Unknown);
    assert_eq!(f.calls.rendered(f.bound("App")), Rendered::Unknown);
    assert_eq!(f.calls.rendered(f.at("() => <div />")), Rendered::Unknown);
    let rendered = f
        .calls
        .functions()
        .iter()
        .filter(|function| function.rendered == Rendered::Written)
        .count();
    assert_eq!(rendered, 1);
}

#[test]
fn a_dynamic_that_is_not_solids_does_not_render() {
    let f = facts(
        r#"import { Dynamic } from "./mine";
function A() { return <i />; }
<Dynamic component={A} />;"#,
    );
    assert_eq!(f.calls.rendered(f.bound("A")), Rendered::Unknown);
    assert_eq!(f.calls.get(f.bound("A")).escape, Some(Escape::Jsx));
}

// ---- #18: closed getters and stores (pr18 H1, gate-pr18 §2) ---------------------------------

/// Round 5: `closed` holds only for a binding of plain data whose every use is a member read
/// that passes nothing on; an alias is not a member read.
#[test]
fn closed_bindings_are_read_only_data() {
    let f = facts(
        r#"import { createStore } from "solid-js";
const [state] = createStore({ n: 1 });
const [, setOther] = createStore(state);
const [kept] = createStore({ n: 1, list: [1, "a", null], deep: { x: `t` } });
kept.n; if (kept.list.length === 0) {} void kept.deep.x;
const data = { n: 1, list: [1, "a", null], deep: { x: `t` } };
data.n; if (data.list.length === 0) {} void data.deep.x;
const [viewed] = createStore({ n: 1 });
const view = viewed;
view.n; viewed.n;
const plain = { a: 1 }; plain.a;
let mutable = { a: 1 }; mutable.a;
const [child] = createStore({ c: { n: 1 } });
createStore(child.c);"#,
    );
    assert!(!is_closed(&f.calls, f.symbol("state")));
    // A store is handed to `DEV.hooks.onGraph` in browser development (round 6): never closed.
    assert!(!is_closed(&f.calls, f.symbol("kept")));
    assert!(is_closed(&f.calls, f.symbol("data")));
    assert!(!is_closed(&f.calls, f.symbol("viewed")));
    assert!(!is_closed(&f.calls, f.symbol("view")));
    assert!(is_closed(&f.calls, f.symbol("plain")));
    assert!(!is_closed(&f.calls, f.symbol("mutable")));
    // `child.c` is passed on: the member's value escapes (review §5).
    assert!(!is_closed(&f.calls, f.symbol("child")));
}

// ---- Locations ---------------------------------------------------------------------------------

#[test]
fn enclosing_functions_and_classes() {
    let f = facts(
        "const a = 1; function f() { 'F'; const g = () => { 'G'; }; 'F2'; } class C { x = 'X'; m() { 'M'; } }",
    );
    assert_eq!(f.at("const a"), FnId::MODULE);
    assert_eq!(f.at("'F'"), f.bound("f"));
    assert_eq!(f.at("'G'"), f.bound("g"));
    assert_eq!(f.at("'F2'"), f.bound("f"));
    assert!(f.calls.escapes(f.at("'X'")));
    assert!(f.calls.escapes(f.at("'M'")));
    assert_ne!(f.at("'X'"), f.at("'M'"));
}

// ---- Cost --------------------------------------------------------------------------------------

/// A module of the scaling kit's catalog parsed once, for the life of the test (its allocator
/// leaked), with its scoping and imports.
struct Parsed {
    program: &'static oxc_ast::ast::Program<'static>,
    scoping: Scoping,
    imports: Imports,
}

fn parsed(source: String) -> Parsed {
    let allocator: &'static Allocator = Box::leak(Box::default());
    let source: &'static str = Box::leak(source.into_boxed_str());
    let document = Document::new(source, "test.tsx");
    let module = Box::leak(Box::new(solid_syntax::parse(allocator, &document).unwrap()));
    let scoping = build_scoping(module);
    let imports = Imports::find(&module.program);
    Parsed {
        program: &module.program,
        scoping,
        imports,
    }
}

/// The scaling kit's catalog (`solid_check/tests/support/scaling.rs`): finding the facts is
/// linear on every shape (the right-nested ones as deep as the walk recurses, on a thread with
/// room for it).
#[test]
fn the_facts_are_linear_on_every_shape() {
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(|| {
            for (name, shape) in scaling::shapes::ALL {
                scaling::assert_linear(
                    &format!("Calls::find, {name}"),
                    2_000,
                    |n| parsed(shape(n)),
                    |module| {
                        Calls::find(
                            module.program,
                            &module.scoping,
                            &module.imports,
                            Host::SOLID,
                        )
                    },
                );
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

/// A call chain 2,000 / 4,000 / 8,000 functions long: building the facts and asking how far
/// the setter's region reaches are linear. Counted work (`solid_kernel::work`), never timed.
#[test]
fn deep_call_chain_is_linear() {
    scaling::assert_linear(
        "Calls::find and a region, a long call chain",
        2_000,
        |count| {
            let mut source = String::from(
                "import { createStore } from 'solid-js';\nconst [s, set] = createStore({});\nset(() => f0());\n",
            );
            for index in 0..count {
                source.push_str(&format!("function f{index}() {{ f{}(); }}\n", index + 1));
            }
            source.push_str(&format!("function f{count}() {{ 'END'; }}\n"));
            source
        },
        |source| {
            let f = facts(source);
            assert_eq!(f.reach(SETTER, "'END'"), Reach::Unknown);
        },
    );
}

/// Many functions and a long alias chain: building the facts and an `enclosing` query per
/// function are linear. Counted work (`solid_kernel::work`), never timed.
#[test]
fn many_functions_and_aliases_are_linear() {
    scaling::assert_linear(
        "Calls::find and enclosing, many functions and aliases",
        2_000,
        |count| {
            let mut source = String::from("function a0() {}\n");
            for index in 1..count {
                source.push_str(&format!("const a{index} = a{};\n", index - 1));
            }
            source.push_str(&format!("a{}();\n", count - 1));
            for index in 0..count {
                source.push_str(&format!("const g{index} = () => g{index}();\n"));
            }
            source
        },
        |source| {
            let f = facts(source);
            assert_eq!(f.calls.sites(f.bound("a0")).len(), 1);
            let all: Vec<FnId> = (0..f.calls.functions().len())
                .map(|index| f.calls.enclosing(f.calls.functions()[index].span.start))
                .collect();
            assert_eq!(all.len(), f.calls.functions().len());
        },
    );
}

/// Functions nested 25 / 50 / 100 deep (the parser itself overflows a debug test thread near
/// 150): every level is run, synchronously and certainly, by the one above, and asking it is
/// linear in the depth. Counted work (`solid_kernel::work`), never timed.
#[test]
fn deeply_nested_functions() {
    scaling::assert_linear(
        "Calls::find and runs_in, nested functions",
        25,
        |depth| {
            let mut source = String::from("import { runWithOwner } from 'solid-js';\n");
            for _ in 0..depth {
                source.push_str("runWithOwner(null, () => {");
            }
            source.push_str("'IN';");
            for _ in 0..depth {
                source.push_str("});");
            }
            source
        },
        |source| {
            let f = facts(source);
            assert_eq!(f.calls.runs_in(f.at("'IN'"), FnId::MODULE), Reach::Yes);
        },
    );
    // An IIFE is a direct call: never `Yes` (round 5).
    let iife = facts("(() => { 'IN'; })();");
    assert_eq!(
        iife.calls.runs_in(iife.at("'IN'"), FnId::MODULE),
        Reach::Unknown
    );
}

// ---- Soundness probes --------------------------------------------------------------------------

#[test]
fn async_and_generator_bodies_are_unknown_inside() {
    let f = facts(
        r#"import { createStore } from "solid-js";
const [s, set] = createStore({});
async function load() { await 0; "A"; helper(); }
function* gen() { yield 1; "G"; }
function helper() { "H"; }
set(() => { load(); gen().next(); });
set(async () => { await 0; "CB"; });"#,
    );
    assert_eq!(f.reach(SETTER, "\"A\""), Reach::Unknown);
    assert_eq!(f.reach(SETTER, "\"G\""), Reach::Unknown);
    assert_eq!(f.reach(SETTER, "\"H\""), Reach::Unknown);
    assert_eq!(f.reach(SETTER, "\"CB\""), Reach::Unknown);
}

#[test]
fn redeclared_bindings_are_not_proven() {
    let f = facts(
        r#"var f = () => { "A"; }; var f = g; function g() { "B"; }
f();
function h(): void;
function h(a?: number) { "H"; }
h();"#,
    );
    assert_eq!(f.calls.get(f.at("\"A\"")).escape, Some(Escape::Reassigned));
    assert!(f.calls.escapes(f.at("\"B\"")));
    // An overload signature does not make the implementation's binding ambiguous.
    assert_eq!(f.calls.get(f.at("\"H\"")).escape, None);
    assert_eq!(f.calls.sites(f.at("\"H\"")).len(), 1);
}

#[test]
fn every_other_use_escapes() {
    for source in [
        "function f() { 'F'; } const o = { f };",
        "function f() { 'F'; } [f];",
        "function f() { 'F'; } g(...[f]);",
        "function f() { 'F'; } (0, f)();",
        "function f() { 'F'; } export { f as default };",
        "function f() { 'F'; } setTimeout(f);",
        "function f() { 'F'; } <div>{f}</div>;",
        "function f() { 'F'; } <div onClick={f} />;",
        "function f() { 'F'; } <div {...f} />;",
        "function f() { 'F'; } function g() { return f; }",
        "function f() { 'F'; } @f class C {}",
        "function f() { 'F'; } Object.defineProperty(o, 'x', { get: f });",
        "const o = { get x() { 'F'; return 1; } };",
        "function f() { 'F'; } f.displayName;",
        "function f() { 'F'; } export = f;",
        "function f() { 'F'; } let g; g = f; g();",
    ] {
        let f = facts(source);
        assert!(f.calls.escapes(f.at("'F'")), "{source}");
        assert_eq!(
            f.calls.runs_in(f.at("'F'"), FnId::MODULE),
            Reach::Unknown,
            "{source}"
        );
    }
}

#[test]
fn proven_uses_do_not_escape() {
    for source in [
        "function f() { 'F'; } f();",
        "function f() { 'F'; } f``;",
        "const f = () => { 'F'; }; const g = f; const h = g; h();",
        "(() => { 'F'; })();",
        "(function () { 'F'; })();",
        "g(); function g() { f(); } function f() { 'F'; }",
    ] {
        let f = facts(source);
        assert!(!f.calls.escapes(f.at("'F'")), "{source}");
        // A direct call is a known site, but never proof that the function runs (round 5).
        assert_eq!(
            f.calls.runs_in(f.at("'F'"), FnId::MODULE),
            Reach::Unknown,
            "{source}"
        );
        assert_eq!(
            f.calls.runs_in(f.at("'F'"), f.calls.enclosing(u32::MAX)),
            Reach::Unknown,
            "{source}"
        );
    }
}

/// Sites under a condition or an optional chain are proven sites, but not certain ones (`new`
/// makes its function escape: round 7).
#[test]
fn uncertain_uses_do_not_escape() {
    for source in [
        "function f() { 'F'; } f?.();",
        "function f() { 'F'; } typeof f === 'function' && f();",
    ] {
        let f = facts(source);
        assert!(!f.calls.escapes(f.at("'F'")), "{source}");
        assert_eq!(
            f.calls.runs_in(f.at("'F'"), FnId::MODULE),
            Reach::Unknown,
            "{source}"
        );
    }
}

// ---- PR #36 review round 2 ---------------------------------------------------------------------

/// Review §1: a binding redeclared by any declarator (destructuring, a plain initializer) is not
/// an alias of the primitive, nor of a function.
#[test]
fn redeclared_aliases_are_not_primitives() {
    for source in [
        r#"import { createSignal } from "solid-js";
var f = createSignal;
var { replacement: f } = { replacement: () => "local" };
f();"#,
        r#"import { createSignal } from "solid-js";
var f = createSignal;
var f = 42;
f();"#,
        r#"import { createSignal } from "solid-js";
var f = createSignal;
var [f] = [() => 1];
f();"#,
        r#"import { createSignal } from "solid-js";
function g(f) { var f = createSignal; arguments[0] = () => 1; f(); }"#,
    ] {
        let f = facts(source);
        assert!(f.primitives().is_empty(), "{source}");
    }
    let f = facts(
        r#"import { createSignal } from "solid-js";
const f = createSignal; let g = f; f(); g();"#,
    );
    assert_eq!(
        f.primitives(),
        [SolidPrimitive::CreateSignal, SolidPrimitive::CreateSignal]
    );
}

/// Review §1: the spelled specifier is a candidate identity until the host attests it; an
/// unattested primitive's callbacks are passed to an unknown function.
#[test]
fn unattested_imports_are_candidates() {
    let source = r#"import { createSignal, untrack, createStore } from "solid-js";
import { Dynamic, createComponent } from "@solidjs/web";
createSignal(3);
untrack(() => { "U"; });
const [s, set] = createStore({});
set(() => { "S"; });
function A() { return 1; }
function B() { return 1; }
<Dynamic component={A} />;
createComponent(B, {});"#;
    let f = facts_in(source, Host::UNKNOWN);
    let calls: Vec<_> = f.calls.primitive_calls().map(|(_, call)| call).collect();
    assert_eq!(calls.len(), 4);
    assert!(
        calls
            .iter()
            .all(|call| !call.proven && call.callbacks.is_empty())
    );
    assert_eq!(f.calls.callbacks().count(), 0);
    for marker in ["\"U\"", "\"S\""] {
        assert_eq!(
            f.calls.runs_in(f.at(marker), FnId::MODULE),
            Reach::Unknown,
            "{marker}"
        );
    }
    assert_eq!(f.calls.rendered(f.bound("A")), Rendered::Unknown);
    assert_eq!(f.calls.rendered(f.bound("B")), Rendered::Unknown);
    let f = facts(source);
    assert!(f.calls.primitive_calls().all(|(_, call)| call.proven));
    // Attested, but round 5 keeps no confident answer here: `untrack` may hand its function
    // to a bridge, a setter may reject the write first, `<Dynamic>` and `createComponent`
    // render what Solid's internals choose.
    assert_eq!(f.calls.runs_in(f.at("\"U\""), FnId::MODULE), Reach::Unknown);
    assert_eq!(f.calls.runs_in(f.at("\"S\""), FnId::MODULE), Reach::Unknown);
    assert_eq!(f.callbacks(SETTER), [f.at("\"S\"")]);
    assert_eq!(f.calls.rendered(f.bound("A")), Rendered::Unknown);
    assert_eq!(f.calls.rendered(f.bound("B")), Rendered::Unknown);
}

/// Review §3: a synchronous-looking edge is `Yes` only when the site certainly runs with its
/// function: not dead, not conditional, not before initialization, not a `new` of an arrow, not
/// a parameter default, not a compiler-deferred JSX expression.
#[test]
fn impossible_executions_are_not_yes() {
    for body in [
        "exit: { break exit; H(); }",
        "if (false) H();",
        "return; H();",
        "alias(); const alias = H;",
        "f?.(); var f = H;",
        "(function (a = H()) {})(1);",
        "return <Ignore value={H()} />;",
        "try { x(); } catch { H(); }",
        "for (;;) { H(); break; }",
        "switch (x) { case 1: H(); }",
        "x || H();",
        "x ? H() : 0;",
        "throw H; H();",
        "const g = () => f(); g(); const f = H;",
        "function g() { f(); } g(); const f = H;",
    ] {
        let source = format!(
            "function H() {{ 'H'; }}\nfunction Ignore() {{ return 1; }}\nfunction ctx() {{ {body} }}\nctx();"
        );
        let f = facts(&source);
        assert_ne!(
            f.calls.runs_in(f.bound("H"), f.bound("ctx")),
            Reach::Yes,
            "{body}"
        );
    }
    // `new` of an arrow throws.
    let f = facts("const H = () => { 'H'; };\nfunction ctx() { new H(); }");
    assert_ne!(f.calls.runs_in(f.at("'H'"), f.bound("ctx")), Reach::Yes);
    // A var redeclared outside the context, called through a helper.
    let f = facts(
        "function H() { 'H'; }\nvar f = H; var f = null;\nfunction helper() { f?.(); }\nfunction ctx() { helper(); }",
    );
    assert_ne!(f.calls.runs_in(f.bound("H"), f.bound("ctx")), Reach::Yes);
    // Round 5: `Yes` only through a verified role's literal (`runWithOwner(null, …)`) at a
    // site that certainly runs: no loop (whatever its test), no label, no `try` block, nothing
    // after a jump.
    let run = "runWithOwner(null, () => { 'H'; })";
    for body in [
        "exit: { RUN; }",
        "exit: { break exit; } RUN;",
        "if (false) RUN;",
        "return; RUN;",
        "while (1n) {} RUN;",
        "for (; !0;) {} RUN;",
        "do {} while (/x/); RUN;",
        "for (const a of []) {} RUN;",
        "for (const a in {}) {} RUN;",
        "while (x()) {} RUN;",
        "try { JSON.parse('!'); RUN; } catch {}",
        "try { JSON.parse('x'); } catch { RUN; }",
        "(function (a = RUN) {})(1);",
        "x || RUN;",
        "x?.(RUN);",
        "return <div a={RUN} />;",
        "switch (x) { case 1: RUN; }",
        "throw 1; RUN;",
    ] {
        let source = format!(
            "import {{ runWithOwner }} from 'solid-js';\nfunction ctx() {{ {} }}",
            body.replace("RUN", run)
        );
        let f = facts(&source);
        assert_eq!(
            f.calls.runs_in(f.at("'H'"), f.bound("ctx")),
            Reach::Unknown,
            "{body}"
        );
    }
    // Positive controls.
    for body in [
        "RUN;",
        "{ RUN; }",
        "RUN; return;",
        "x(); RUN;",
        "if (x) {} RUN;",
        "try {} finally { RUN; }",
        "return RUN;",
    ] {
        let source = format!(
            "import {{ runWithOwner }} from 'solid-js';\nfunction ctx() {{ {} }}",
            body.replace("RUN", run)
        );
        let f = facts(&source);
        assert_eq!(
            f.calls.runs_in(f.at("'H'"), f.bound("ctx")),
            Reach::Yes,
            "{body}"
        );
    }
    // Any other owner is read before the function runs (a getter, a Proxy trap, a disposed
    // owner's flags): not certain (review round 4 §1).
    for owner in ["getOwner()", "owner", "undefined", "void 0"] {
        let source = format!(
            "import {{ runWithOwner, getOwner }} from 'solid-js';\nconst owner = getOwner();\nfunction ctx() {{ runWithOwner({owner}, () => {{ 'H'; }}); }}"
        );
        let f = facts(&source);
        assert_eq!(
            f.calls.runs_in(f.at("'H'"), f.bound("ctx")),
            Reach::Unknown,
            "{owner}"
        );
    }
}

/// Review §3: `eval` and `with` make the module opaque; a sloppy function's mapped `arguments`
/// can replace a parameter redeclared as an alias.
#[test]
fn eval_with_and_mapped_arguments_invalidate_yes() {
    for source in [
        "function H() { 'H'; }\nlet f = H;\nfunction ctx() { eval('f = () => {}'); f(); }",
        "function H() { 'H'; }\nfunction ctx() { with ({ H() {} }) { H(); } }",
        "function H() { 'H'; }\nfunction ctx(x) { var x = H; arguments[0] = () => {}; x(); }",
    ] {
        let f = facts(source);
        assert_ne!(
            f.calls.runs_in(f.bound("H"), f.bound("ctx")),
            Reach::Yes,
            "{source}"
        );
    }
}

/// Review §3: after a spread argument, run-time positions are unknown.
#[test]
fn spread_arguments_shift_callbacks() {
    let f = facts(
        r#"import { runWithOwner, untrack, createSignal } from "solid-js";
function H() { "H"; }
function G() { "G"; }
function ctx() { runWithOwner(...[null, () => {}], H); untrack(...[G]); }
const [n, set] = createSignal(0);
function ctx2() { set(...[() => 1], () => { "S"; }); }"#,
    );
    assert_eq!(
        f.calls.runs_in(f.bound("H"), f.bound("ctx")),
        Reach::Unknown
    );
    assert_eq!(
        f.calls.runs_in(f.bound("G"), f.bound("ctx")),
        Reach::Unknown
    );
    assert_eq!(
        f.calls.runs_in(f.at("\"S\""), f.bound("ctx2")),
        Reach::Unknown
    );
    let mut calls: Vec<_> = f.calls.primitive_calls().map(|(_, call)| call).collect();
    calls.sort_by_key(|call| call.span.start);
    assert_eq!(calls[0].arguments, 2);
    // A spread array literal's elements count (C9), yet the positions as written still give no
    // role.
    assert_eq!(calls[0].arity, Some(3));
    assert!(calls[0].callbacks.is_empty());
    assert_eq!(calls[1].arity, Some(1));
    assert!(calls[1].callbacks.is_empty());
    assert_eq!(calls[2].arity, Some(1));
}

/// C9 (#77 item 5): a spread array literal passes its elements, counted through the literals
/// spread in it; any other spread, or a hole, leaves the arity unknown.
#[test]
fn literal_spreads_have_an_arity() {
    let f = facts(
        r#"import { createEffect } from "solid-js";
const rest = [];
const arr = [() => 1];
createEffect(...[() => 1]);
createEffect(...[() => 1, () => 2]);
createEffect(...([() => 1] as const));
createEffect(...[...[() => 1]], () => 2);
createEffect(...[], () => 1);
createEffect(...[() => 1], ...rest);
createEffect(...[, () => 1]);
createEffect(...arr);
arr.push(() => 2);
createEffect(...[...arr]);
createEffect(..."ab");
createEffect(() => 1);"#,
    );
    let mut calls: Vec<_> = f.calls.primitive_calls().map(|(_, call)| call).collect();
    calls.sort_by_key(|call| call.span.start);
    let arities: Vec<_> = calls.iter().map(|call| call.arity).collect();
    assert_eq!(
        arities,
        [
            Some(1),
            Some(2),
            Some(1),
            Some(2),
            Some(1),
            None,
            None,
            None,
            None,
            None,
            Some(1)
        ]
    );
    // The literal's elements are no callbacks: roles read the positions as written, which are
    // the run time's only without a spread (`PrimitiveCall::spread`).
    assert!(calls.iter().take(5).all(|call| call.callbacks.is_empty()));
    let spread: Vec<_> = calls.iter().map(|call| call.spread).collect();
    assert_eq!(
        spread,
        [
            true, true, true, true, true, true, true, true, true, true, false
        ]
    );
}

/// C9 (#77 item 4): a chain of `const` aliases of a proven import, each read where it holds its
/// value, identifies the primitive (`PrimitiveCall::aliased`); never `proven`, and no role.
#[test]
fn const_aliases_identify_primitives() {
    let aliased = |source: &str| -> Vec<(bool, bool)> {
        let f = facts(source);
        let mut calls: Vec<_> = f.calls.primitive_calls().map(|(_, call)| call).collect();
        calls.sort_by_key(|call| call.span.start);
        calls
            .iter()
            .map(|call| (call.proven, call.aliased))
            .collect()
    };
    for source in [
        "import { createEffect } from \"solid-js\";\nconst effect = createEffect;\neffect(() => 1);",
        "import { createEffect } from \"solid-js\";\nconst a = createEffect, b = (a), c = b as typeof a;\nc(() => 1);",
        "import { createEffect } from \"solid-js\";\nconst effect = createEffect;\nconst App = () => { effect(() => 1); };",
        "import { createEffect } from \"solid-js\";\nconst effect = createEffect;\nexport const f = function () { effect(() => 1); };",
    ] {
        assert_eq!(aliased(source), [(false, true)], "{source}");
    }
    // A direct call stays `proven`, never `aliased`.
    assert_eq!(
        aliased("import { createEffect } from \"solid-js\";\ncreateEffect(() => 1);"),
        [(true, false)]
    );
    for source in [
        // `let` and `var`, or a `let` link in the chain.
        "import { createEffect } from \"solid-js\";\nlet effect = createEffect;\neffect(() => 1);",
        "import { createEffect } from \"solid-js\";\nvar effect = createEffect;\neffect(() => 1);",
        "import { createEffect } from \"solid-js\";\nlet a = createEffect;\nconst effect = a;\neffect(() => 1);",
        // Read before its declarator ran: a hoisted function, a call before it, a function
        // expression created before it.
        "import { createEffect } from \"solid-js\";\nfunction App() { effect(() => 1); }\nconst effect = createEffect;\nexport { App };",
        "import { createEffect } from \"solid-js\";\nconst effect = createEffect;\nfunction App() { effect(() => 1); }\nexport { App };",
        "import { createEffect } from \"solid-js\";\nconst f = () => effect(() => 1);\nconst effect = createEffect;\nexport { f };",
        // A link read before it holds its value.
        "import { createEffect } from \"solid-js\";\nconst f = () => { const b = a; b(() => 1); };\nconst a = createEffect;\nexport { f };",
        // Declared in a branch: not certain where it is read.
        "import { createEffect } from \"solid-js\";\nif (globalThis.x) { const effect = createEffect; effect(() => 1); }",
        // Not an alias: a conditional, a destructuring, a member, another module's binding.
        "import { createEffect, createMemo } from \"solid-js\";\nconst effect = globalThis.x ? createEffect : createMemo;\neffect(() => 1);",
        "import * as S from \"solid-js\";\nconst { createEffect: effect } = S;\neffect(() => 1);",
        "import * as S from \"solid-js\";\nconst effect = S.createEffect;\neffect(() => 1);",
        "import { effect } from \"./aliases\";\neffect(() => 1);",
    ] {
        assert!(
            aliased(source)
                .iter()
                .all(|&(proven, aliased)| !proven && !aliased),
            "{source}"
        );
    }
    // Shadowed in an inner scope: the inner binding is another symbol.
    assert_eq!(
        aliased(
            "import { createEffect, createMemo } from \"solid-js\";\nconst effect = createEffect;\nconst g = () => { const effect = createMemo; effect(() => 1); };\neffect(() => 1, () => 2);"
        ),
        [(false, true), (false, true)]
    );
    let f = facts(
        "import { createEffect, createMemo } from \"solid-js\";\nconst effect = createEffect;\nconst g = () => { const effect = createMemo; effect(() => 1); };",
    );
    let only: Vec<_> = f
        .calls
        .primitive_calls()
        .map(|(_, call)| call.primitive)
        .collect();
    assert_eq!(only, [SolidPrimitive::CreateMemo]);
    // Nothing is proven in an opaque module, nor through an unattested specifier.
    let f = facts_at(
        "import { createEffect } from \"solid-js\";\nconst effect = createEffect;\neval(\"\");\neffect(() => 1);",
        "test.js",
        Host::SOLID,
    );
    assert!(
        f.calls
            .primitive_calls()
            .all(|(_, call)| !call.identified())
    );
    let f = facts_in(
        "import { createEffect } from \"solid-js\";\nconst effect = createEffect;\neffect(() => 1);",
        Host::SOLID.aliased(["solid-js"]),
    );
    assert!(
        f.calls
            .primitive_calls()
            .all(|(_, call)| !call.identified())
    );
    // No role for an aliased call's functions.
    let f = facts(
        "import { createEffect } from \"solid-js\";\nconst effect = createEffect;\neffect(() => { 'C'; }, () => { 'E'; });",
    );
    assert!(f.calls.callbacks().next().is_none());
}

/// C10a (#92): `@jsxImportSource @solidjs/web` names Solid's own runtime; any other `@jsx…`
/// pragma, anywhere in the module, names another.
#[test]
fn solid_import_source_is_solids_jsx() {
    let solid_jsx = |pragma: &str| facts(&format!("{pragma}\nconst x = 1;")).calls.solid_jsx();
    for pragma in [
        "/** @jsxImportSource @solidjs/web */",
        "/* @jsxImportSource @solidjs/web */",
        "// @jsxImportSource @solidjs/web",
        "/**\n * Solid.\n * @jsxImportSource @solidjs/web\n */",
        "",
    ] {
        assert!(solid_jsx(pragma), "{pragma}");
    }
    for pragma in [
        "/** @jsxImportSource react */",
        "/** @jsxImportSource solid-js */",
        "/** @jsxImportSource @solidjs/web/extra */",
        "/** @jsxImportSource @solidjs/web extra */",
        "/** @jsxImportSource */",
        "/** @jsx h */",
        "/** @jsx h @jsxImportSource @solidjs/web */",
        "/** @jsxImportSource @solidjs/web @jsxImportSource @solidjs/web */",
        "/** @jsxImportSource @solidjs/web */\n/** @jsx h */",
        "/** @jsxImportSource @solidjs/web */\n// @jsxRuntime classic",
        "/** @jsxImportSource @solidjs/web */\n/** @jsxFrag Fragment */",
    ] {
        assert!(!solid_jsx(pragma), "{pragma}");
    }
    // A pragma after the code (not leading) counts the same.
    let f = facts("const x = 1;\n/* @jsxImportSource preact */");
    assert!(!f.calls.solid_jsx());
    let f = facts("const x = 1;\n/* @jsxImportSource @solidjs/web */");
    assert!(f.calls.solid_jsx());
    // A redirected `@solidjs/web` still overrides it.
    let f = facts_in(
        "/** @jsxImportSource @solidjs/web */\nconst x = 1;",
        Host::SOLID.aliased(["@solidjs/web"]),
    );
    assert!(!f.calls.solid_jsx());
}

/// Review §3: an optimistic setter runs its updater on the client and not on the server: no
/// setter role. A store's setter has one, but it is never certain (round 5: development rejects
/// a write in an owned scope before running the updater).
#[test]
fn optimistic_setters_are_not_proven_setters() {
    for primitive in ["createOptimistic", "createOptimisticStore"] {
        let source = format!(
            "import {{ {primitive} }} from \"solid-js\";\nfunction ctx() {{ const [, set] = {primitive}(0); set(() => {{ 'H'; }}); }}"
        );
        let f = facts(&source);
        assert!(f.callbacks(SETTER).is_empty(), "{primitive}");
        assert!(f.calls.escapes(f.at("'H'")), "{primitive}");
    }
    let f = facts(
        "import { createStore } from \"solid-js\";\nfunction ctx() { const [, set] = createStore({}); set(() => { 'H'; }); }",
    );
    assert_eq!(f.callbacks(SETTER), [f.at("'H'")]);
    assert_eq!(f.calls.runs_in(f.at("'H'"), f.bound("ctx")), Reach::Unknown);
    assert_eq!(f.calls.runs_in(f.at("'H'"), FnId::MODULE), Reach::No);
}

/// Review §4: `<Dynamic>` renders its `component` only when nothing can replace it, and only
/// `@solidjs/web`'s; a tag is a render site only under Solid's JSX.
#[test]
fn rendered_needs_the_effective_component_and_solid_jsx() {
    for source in [
        r#"import { Dynamic } from "@solidjs/web";
function H() { return "h"; } function Other() { return "o"; }
<Dynamic component={H} {...{ component: Other }} />;"#,
        r#"import { Dynamic } from "@solidjs/web";
function H() { return "h"; } function Other() { return "o"; }
<Dynamic component={H} component={Other} />;"#,
        r#"import { Dynamic } from "solid-js";
function H() { return "h"; }
<Dynamic component={H} />;"#,
        r#"/** @jsxImportSource react */
function H() { return "h"; }
console.log(<H />);"#,
    ] {
        let f = facts(source);
        assert_eq!(
            f.calls.rendered(f.bound("H")),
            Rendered::Unknown,
            "{source}"
        );
    }
    let f = facts_in("function H() { return 'h'; }\n<H />;", Host::UNKNOWN);
    assert_eq!(f.calls.rendered(f.bound("H")), Rendered::Unknown);
    // `Written` is syntactic: a dead tag is written, and never `Yes` in a region.
    let f = facts("function H() { 'H'; return 'h'; }\nif (false) console.log(<H />);");
    assert_eq!(f.calls.rendered(f.bound("H")), Rendered::Written);
    assert_ne!(f.calls.runs_in(f.bound("H"), FnId::MODULE), Reach::Yes);
}

/// Review §5: `eval` reaches any binding; a member chain's value passed on is not a read.
#[test]
fn closed_fails_on_eval_and_escaping_members() {
    let f = facts(
        r#"import { createSignal, flush } from "solid-js";
const [read, set] = createSignal(0);
eval("set(1)");
flush();"#,
    );
    assert!(!is_closed(&f.calls, f.symbol("set")));
    assert!(!is_closed(&f.calls, f.symbol("read")));

    let kinds = |source: &str| -> Vec<UseKind> {
        let f = facts(source);
        f.calls
            .uses(f.symbol("s"))
            .iter()
            .map(|(_, u)| u.kind)
            .collect()
    };
    let read = UseKind::Member { write: false };
    for (source, expected) in [
        ("const s = {}; createStore(s.child);", UseKind::MemberEscape),
        ("const s = {}; s.child.push(1);", UseKind::MethodCall),
        ("const s = {}; s.a.b.c();", UseKind::MethodCall),
        ("const s = {}; s['a']();", UseKind::MethodCall),
        ("const s = {}; const c = s.child;", UseKind::MemberEscape),
        ("const s = {}; f(x ? s.b : 1);", UseKind::MemberEscape),
        (
            "const s = {}; function g() { return s.child; }",
            UseKind::MemberEscape,
        ),
        ("const s = {}; [s.child];", UseKind::MemberEscape),
        ("const s = {}; <div>{s.child}</div>;", UseKind::MemberEscape),
        ("const s = {}; <s.C />;", UseKind::MemberEscape),
        ("const s = {}; s.child.n;", read),
        ("const s = {}; if (s.a.b === 1) {}", read),
        ("const s = {}; `${s.a}`;", UseKind::MemberEscape),
        ("const s = {}; tag`${s.a}`;", UseKind::MemberEscape),
        ("const s = {}; x && !s.a;", read),
        ("const s = {}; x[s.k];", UseKind::MemberEscape),
        ("const s = {}; s.a.b = 1;", UseKind::Member { write: true }),
        (
            "const s = {}; delete s.a.b;",
            UseKind::Member { write: true },
        ),
    ] {
        let found = kinds(source);
        assert_eq!(found.len(), 1, "{source}: {found:?}");
        assert_eq!(found[0], expected, "{source}");
    }
    // A mutable alias is not followed: a rule that allows only calls rejects it.
    let f = facts(
        r#"import { createSignal } from "solid-js";
const [n, set] = createSignal(0);
var g = set; var g = () => {}; g(1);"#,
    );
    assert!(!is_closed(&f.calls, f.symbol("set")));
}

/// Review §7: an alias chain whose first canonicalization walks it whole, then a canonical
/// query for every symbol: linear. Counted work (`solid_kernel::work`), never timed.
#[test]
fn long_alias_chains_are_linear() {
    scaling::assert_linear(
        "Calls::find and canonical, a long alias chain",
        2_000,
        |count| {
            let mut source = format!("function use() {{ a{count}(); }}\nfunction a0() {{}}\n");
            for index in 1..=count {
                source.push_str(&format!("const a{index} = a{};\n", index - 1));
            }
            (source, count)
        },
        |(source, count)| {
            let f = facts(source);
            let mut found = 0;
            for symbol in f.scoping.symbol_ids() {
                if f.calls.canonical(symbol) == f.symbol("a0") {
                    found += 1;
                }
            }
            assert_eq!(found, count + 1);
            assert_eq!(f.calls.sites(f.bound("a0")).len(), 1);
        },
    );
}

/// Round 5 (review round 4 §7): a classic script, strict or not, shares its top-level bindings
/// (`const` and `let` included) with every other script of the realm: opaque.
#[test]
fn scripts_are_opaque() {
    let source = "'use strict';\nfunction H() { 'H'; }\nvar G = () => { 'G'; };\nconst K = () => { 'K'; };\nconst s = { n: 0 };\nconst ctx = () => { H(); G(); K(); s.n; };";
    let f = facts_at(source, "test.js", Host::SOLID);
    assert!(f.calls.opaque());
    let ctx = f.calls.enclosing(source.find("H(); G()").unwrap() as u32);
    for marker in ["'H'", "'G'", "'K'"] {
        assert_eq!(
            f.calls.runs_in(f.at(marker), ctx),
            Reach::Unknown,
            "{marker}"
        );
        assert_eq!(
            f.calls.runs_in(f.at(marker), FnId::MODULE),
            Reach::Unknown,
            "{marker}"
        );
    }
    assert!(!is_closed(&f.calls, f.symbol("s")));
    // The same text as a module: nothing escapes.
    let f = facts(source);
    assert!(!f.calls.opaque());
    assert!(!f.calls.escapes(f.at("'K'")));
    assert!(is_closed(&f.calls, f.symbol("s")));
}

/// A sloppy script can reach functions through `arguments.callee` and `f.caller`: opaque.
#[test]
fn sloppy_scripts_are_opaque() {
    let source = "const K = () => { 'K'; };\nconst ctx = () => { K(); };";
    let f = facts_at(source, "test.js", Host::SOLID);
    assert!(f.calls.opaque());
    assert_eq!(f.calls.runs_in(f.at("'K'"), f.at("K();")), Reach::Unknown);
    assert!(
        facts_at(&format!("'use strict';\n{source}"), "test.js", Host::SOLID)
            .calls
            .opaque()
    );
    assert!(!facts(source).calls.opaque());
}

/// The checker's premise (Solid 1.x is out of scope): `Host::SOLID` proves every specifier,
/// and an alias unrelated to Solid's specifiers leaves it so.
#[test]
fn aliases_redirect_only_what_they_match() {
    assert!(Host::SOLID.resolves("solid-js") && Host::SOLID.resolves("@solidjs/web"));
    assert!(!Host::SOLID.resolves("solid-js/web") && !Host::UNKNOWN.resolves("solid-js"));
    assert!(
        Host::SOLID
            .aliased([
                "~",
                "react",
                "@other/solid-js",
                "solidjs",
                "solid",
                "@",
                "s",
                "@solid"
            ])
            .redirected
            .is_empty()
    );
    assert!(!Host::SOLID.aliased(["~", "@solidjs"]).redirected.is_empty());
}

/// An aliased `solid-js` is not Solid's, and neither is anything else of Solid's (its packages
/// import each other): every primitive is a candidate and its callbacks unknown; `<Dynamic>`,
/// `createComponent` and the JSX transform's tags are unproven.
#[test]
fn aliased_specifiers_are_unknown() {
    let source = r#"import { createSignal, untrack } from "solid-js";
import * as S from "solid-js";
import { createMemo } from "@solidjs/signals";
import { Dynamic, createComponent } from "@solidjs/web";
createSignal(3);
untrack(() => { "U"; });
S.untrack(() => { "N"; });
createMemo(() => { "M"; });
function A() { return 1; }
function B() { return 1; }
function C() { return 1; }
<Dynamic component={A} />;
createComponent(B, {});
<C />;"#;
    let f = facts(source);
    assert!(f.calls.primitive_calls().all(|(_, call)| call.proven));
    assert_eq!(f.calls.rendered(f.bound("C")), Rendered::Written);
    for find in [
        "solid-js",
        "@solidjs/signals",
        "@solidjs/web",
        "solid-js/internal",
        "@solidjs/web/dist/web.js",
        "@solidjs",
        "",
    ] {
        let f = facts_in(source, Host::SOLID.aliased([find]));
        assert!(
            f.calls.primitive_calls().all(|(_, call)| !call.proven),
            "{find}"
        );
        for marker in ["\"U\"", "\"N\""] {
            assert_eq!(
                f.calls.runs_in(f.at(marker), FnId::MODULE),
                Reach::Unknown,
                "{find} {marker}"
            );
        }
        assert_ne!(f.calls.runs_in(f.at("\"M\""), FnId::MODULE), Reach::No);
        for name in ["A", "B", "C"] {
            assert_eq!(
                f.calls.rendered(f.bound(name)),
                Rendered::Unknown,
                "{find} {name}"
            );
        }
    }
}

// ---- Review round 4 ----------------------------------------------------------------------------

/// Round 4 §2.1: a derived signal's setter (`createSignal(fn)`) never runs its updater on the
/// server (2.0.4): a setter's callback has [`Role::Setter`] only when the first argument is
/// provably not a function. A function passed by name never has a role (round 5).
#[test]
fn derived_signal_setters_are_not_proven_setters() {
    for argument in [
        "() => 1",
        "function () { return 1; }",
        "p.init",
        "...a",
        "init",
        "x ? 1 : () => 1",
        "(0, () => 1)",
        "f()",
    ] {
        let source = format!(
            "import {{ createSignal }} from \"solid-js\";\nconst p = {{}}, a = [], init = () => 1, x = 1, f = () => 1;\nfunction ctx() {{ const [, set] = createSignal({argument}); set(() => {{ 'H'; }}); }}"
        );
        let f = facts(&source);
        assert!(f.callbacks(SETTER).is_empty(), "{argument}");
        assert_eq!(
            f.calls.runs_in(f.at("'H'"), f.bound("ctx")),
            Reach::Unknown,
            "{argument}"
        );
    }
    // Provably not a function: a setter role, still never certain.
    for argument in [
        "", "0", "'s'", "`t${1}`", "null", "true", "1n", "{}", "[]", "-1", "!x", "1 + 2", "/r/",
    ] {
        let source = format!(
            "import {{ createSignal }} from \"solid-js\";\nconst x = 1;\nfunction H() {{ 'H'; }}\nfunction ctx() {{ const [, set] = createSignal({argument}); set(() => {{ 'L'; }}); set(H); }}"
        );
        let f = facts(&source);
        assert_eq!(f.callbacks(SETTER), [f.at("'L'")], "{argument}");
        assert_eq!(
            f.calls.runs_in(f.at("'L'"), f.bound("ctx")),
            Reach::Unknown,
            "{argument}"
        );
        assert_eq!(f.calls.get(f.bound("H")).escape, Some(Escape::Passed));
    }
    // A derived store has a setter role.
    let f = facts(
        "import { createStore } from \"solid-js\";\nfunction ctx() { const [, set] = createStore(() => ({}), {}); set(() => { 'L'; }); }",
    );
    assert_eq!(f.callbacks(SETTER), [f.at("'L'")]);
}

/// Round 4 §2.2 and §2.3: a `var` alias captures its target's value when its declarator runs;
/// read before the target's initializer (or after a `try` whose earlier statement may throw),
/// it holds `undefined`.
#[test]
fn var_reads_before_initialization_are_not_yes() {
    for body in [
        "var g = f; var f = H; g();",
        "var g = f; var f = function () { 'H'; }; g();",
        "var g = f; var f = H; untrack(g);",
        "var h = g; var g = f; var f = H; h();",
        "try { JSON.parse('x'); var f = H; } catch {} f();",
        "try { JSON.parse('x'); var f = H; } finally { f(); }",
        "try { JSON.parse('x'); var f = H; } catch {} var g = f; g();",
        "try { try { JSON.parse('x'); } finally { var f = H; } } catch {} f();",
        "while (true) {} H();",
        "do {} while (true); H();",
        "for (;;) {} H();",
        "while (1) {} H();",
    ] {
        let source = format!(
            "import {{ untrack }} from \"solid-js\";\nfunction H() {{ 'H'; }}\nfunction ctx() {{ {body} }}\nctx();"
        );
        let f = facts(&source);
        assert_ne!(
            f.calls.runs_in(f.at("'H'"), f.bound("ctx")),
            Reach::Yes,
            "{body}"
        );
    }
    // Module level.
    let f = facts("function H() { 'H'; }\nvar g = f; var f = H; g();");
    assert_ne!(f.calls.runs_in(f.bound("H"), FnId::MODULE), Reach::Yes);
    // Initialized aliases are followed: the call is a site of `H` (never `Yes`: round 5).
    for body in [
        "var f = H; var g = f; g();",
        "var f = H; try { x(); } catch {} f();",
    ] {
        let source =
            format!("const x = 0;\nfunction H() {{ 'H'; }}\nfunction ctx() {{ {body} }}\nctx();");
        let f = facts(&source);
        assert!(!f.calls.escapes(f.bound("H")), "{body}");
        assert_eq!(f.calls.sites(f.bound("H")).len(), 1, "{body}");
    }
}

/// Round 4 §2.4: `instanceof` calls the right operand's `@@hasInstance` with the left operand,
/// and conversions call the value's own `valueOf`/`toString`/`@@toPrimitive`: the value is
/// passed on, not only read.
#[test]
fn conversions_and_instanceof_pass_the_value_on() {
    let kinds = |source: &str| -> Vec<UseKind> {
        let f = facts(source);
        f.calls
            .uses(f.symbol("s"))
            .iter()
            .map(|(_, u)| u.kind)
            .collect()
    };
    let read = UseKind::Member { write: false };
    for (source, expected) in [
        ("const s = {}; s.child instanceof K;", UseKind::MemberEscape),
        ("const s = {}; x instanceof s.K;", UseKind::MethodCall),
        ("const s = {}; x instanceof s;", UseKind::MethodCall),
        ("const s = {}; s.child + 1;", UseKind::MemberEscape),
        ("const s = {}; s.a.b > 1;", UseKind::MemberEscape),
        ("const s = {}; if (s.a.b > 1) {}", UseKind::MemberEscape),
        ("const s = {}; s.a == 1;", UseKind::MemberEscape),
        ("const s = {}; `${s.a}`;", UseKind::MemberEscape),
        ("const s = {}; x[s.k];", UseKind::MemberEscape),
        ("const s = {}; s.k in x;", UseKind::MemberEscape),
        ("const s = {}; -s.a;", UseKind::MemberEscape),
        ("const s = {}; +s.a;", UseKind::MemberEscape),
        ("const s = {}; ~s.a;", UseKind::MemberEscape),
        ("const s = {}; ({ [s.k]: 1 });", UseKind::MemberEscape),
        ("const s = {}; s.a === 1;", read),
        ("const s = {}; s.a !== x;", read),
        ("const s = {}; s.a == null;", read),
        ("const s = {}; !s.a;", read),
        ("const s = {}; typeof s.a;", read),
        ("const s = {}; void s.a;", read),
        ("const s = {}; if (s.a) {}", read),
        ("const s = {}; s.a ? 1 : 2;", read),
        ("const s = {}; s.child.n;", read),
    ] {
        let found = kinds(source);
        assert_eq!(found.len(), 1, "{source}: {found:?}");
        assert_eq!(found[0], expected, "{source}");
    }
}

/// Round 4 §2.5, round 5: Solid's packages import each other and their own subpaths, so an
/// alias whose `find` is related by prefix to any Solid specifier makes every Solid identity
/// unknown; so does a regex `find`.
#[test]
fn any_solid_alias_unproves_every_solid_identity() {
    for find in [
        "solid-js",
        "@solidjs/signals",
        "@solidjs/web",
        "@solidjs",
        "@solidjs/",
    ] {
        let host = Host::SOLID.aliased([find]);
        for specifier in solid_semantic::Redirected::SPECIFIERS {
            assert!(!host.resolves(specifier), "{find} {specifier}");
        }
    }
    // Round 5 (review round 4 §9): a subpath (`solid-js/internal`, which `@solidjs/web`
    // imports) or a path a specifier is under touches Solid too.
    for find in [
        "solid-js/",
        "solid-js/web",
        "solid-js/internal",
        "",
        "@solidjs/web/x",
    ] {
        let host = Host::SOLID.aliased([find]);
        for specifier in solid_semantic::Redirected::SPECIFIERS {
            assert!(!host.resolves(specifier), "{find} {specifier}");
        }
    }
    // sol-pr28-r2: Vite matches `find` or `find/…`, so a `find` that only shares characters
    // with a specifier matches none (`packages/vite-plugin/src/lint-render.test.ts` holds
    // this to Vite's own resolver).
    for find in [
        "~", "react", "@solid/x", "solid", "@", "@solid", "s", "solid-j",
    ] {
        let host = Host::SOLID.aliased([find]);
        for specifier in solid_semantic::Redirected::SPECIFIERS {
            assert!(host.resolves(specifier), "{find} {specifier}");
        }
    }
    let host = Host::SOLID.regex_aliased();
    for specifier in solid_semantic::Redirected::SPECIFIERS {
        assert!(!host.resolves(specifier), "regex {specifier}");
    }
    // `@solidjs/signals` aliased: `solid-js`'s `untrack` is the alias's, and so is the web's.
    let source = r#"import { untrack, createSignal } from "solid-js";
import { untrack as u2 } from "@solidjs/web";
function H() { "H"; }
function G() { "G"; }
function K() { "K"; }
function ctx() { untrack(H); u2(G); const [, set] = createSignal(0); set(K); }
function C() { return 1; }
<C />;"#;
    let f = facts_in(source, Host::SOLID.aliased(["@solidjs/signals"]));
    for name in ["H", "G", "K"] {
        assert_eq!(
            f.calls.runs_in(f.bound(name), f.bound("ctx")),
            Reach::Unknown,
            "{name}"
        );
    }
    assert!(f.calls.primitive_calls().all(|(_, call)| !call.proven));
    assert_eq!(f.calls.rendered(f.bound("C")), Rendered::Unknown);
}

/// Round 4 §2.6: Solid's compiler emits a tag whose first character is not an ASCII capital,
/// `_` or `$` as an element (`<π />`); other JSX transforms may still render it.
#[test]
fn non_ascii_tags_are_not_render_sites() {
    for tag in ["π", "Écran"] {
        let source =
            format!("function {tag}() {{ return 1; }}\nfunction ctx() {{ return <{tag} />; }}");
        let f = facts(&source);
        assert_eq!(f.calls.rendered(f.bound(tag)), Rendered::Unknown, "{tag}");
        assert!(f.calls.sites(f.bound(tag)).is_empty(), "{tag}");
    }
    for tag in ["_h", "$h", "Row"] {
        let source =
            format!("function {tag}() {{ return 1; }}\nfunction ctx() {{ return <{tag} />; }}");
        let f = facts(&source);
        assert_eq!(f.calls.rendered(f.bound(tag)), Rendered::Written, "{tag}");
    }
}

/// Runs `test` on a thread with a stack deep enough for a parser and visitor recursing
/// thousands of levels.
fn deep(test: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(test)
        .unwrap()
        .join()
        .unwrap();
}

/// A nest of `depth` functions, each calling an alias declared in the module (whether it is
/// initialized there is a question about the whole chain of enclosing functions).
fn deep_nest(depth: usize) -> String {
    let mut source = String::from("function H() { 'H'; }\nconst a = H;\n");
    for index in 0..depth {
        source.push_str(&format!("function f{index}() {{ a(); "));
    }
    for _ in 0..depth {
        source.push('}');
    }
    source.push_str("\nexport {};");
    source
}

/// Round 4 §3: building the facts and an `enclosing` query per function stay linear in nesting
/// depth (they were quadratic: each alias call walked the parent chain). Only [`Calls::find`]
/// and the queries are counted (`solid_kernel::work`, never timed): building the scoping is
/// itself quadratic in depth.
#[test]
fn deep_nesting_is_linear() {
    deep(|| {
        scaling::assert_linear(
            "Calls::find and enclosing, deep nesting",
            1_000,
            |depth| (parsed(deep_nest(depth)), depth),
            |(module, depth)| {
                let calls = Calls::find(
                    module.program,
                    &module.scoping,
                    &module.imports,
                    Host::SOLID,
                );
                let mut innermost = FnId::MODULE;
                for function in calls.functions() {
                    innermost = innermost.max(calls.enclosing(function.span.end - 1));
                }
                assert_eq!(innermost.index(), depth + 1);
                let h = calls.enclosing(module.program.source_text.find("'H'").unwrap() as u32);
                assert_eq!(calls.sites(h).len(), *depth);
            },
        );
    });
}

/// Review round 4, cost: a single N-link member chain (`s.a.a.…`) was Θ(N²) (every member
/// node walked its suffix to the root). The chain is classified once, at its outermost member.
/// Counted work (`solid_kernel::work`), never timed.
#[test]
fn long_member_chains_are_linear() {
    deep(|| {
        scaling::assert_linear(
            "Calls::find, a long member chain",
            2_000,
            |links| {
                parsed(format!(
                    "const s = {{}};\nvoid s{};\nexport {{}};",
                    ".a".repeat(links)
                ))
            },
            |module| {
                let calls = Calls::find(
                    module.program,
                    &module.scoping,
                    &module.imports,
                    Host::SOLID,
                );
                let s = module
                    .scoping
                    .symbol_ids()
                    .find(|&symbol| module.scoping.symbol_name(symbol) == "s")
                    .unwrap();
                let kinds: Vec<UseKind> = calls.uses(s).iter().map(|(_, used)| used.kind).collect();
                assert_eq!(kinds, [UseKind::Member { write: false }]);
            },
        );
    });
}

/// #65 item 1, cost: closed data per key. A data literal of n keys beside n nested objects, n
/// chains passed on each reading a primitive (all closed), and a literal nested n deep read
/// past the bound of followed keys: the index is built once in the literal's own pass, each
/// chain followed once, at most `MAX_KEY_PATH` keys. Counted work, never timed.
#[test]
fn closed_data_per_key_is_linear() {
    fn closed(module: &Parsed, name: &str) -> bool {
        let calls = Calls::find(
            module.program,
            &module.scoping,
            &module.imports,
            Host::SOLID,
        );
        let symbol = module
            .scoping
            .symbol_ids()
            .find(|&symbol| module.scoping.symbol_name(symbol) == name)
            .unwrap();
        is_closed(&calls, symbol)
    }
    scaling::assert_linear(
        "Calls::find, closed data per key",
        1_000,
        |n| {
            let keys: String = (0..n)
                .map(|i| format!("k{i}: 'v', o{i}: {{ on: true, f() {{}} }}, "))
                .collect();
            let reads: String = (0..n)
                .map(|i| format!("use(o.k{i}, o.o{i}.on);\n"))
                .collect();
            parsed(format!("const o = {{ {keys} }};\n{reads}export {{}};"))
        },
        |module| assert!(closed(module, "o")),
    );
    deep(|| {
        scaling::assert_linear(
            "Calls::find, a deep data literal read past the followed keys",
            1_000,
            |depth| {
                let open = "{ a: 'v', b: ".repeat(depth);
                let close = " }".repeat(depth);
                let chain = ".b".repeat(depth);
                parsed(format!(
                    "const o = {open}1{close};\nuse(o{chain});\nexport {{}};"
                ))
            },
            |module| {
                closed(module, "o");
            },
        );
    });
}

// ---- Review round 5: the confident surface ----------------------------------------------------
//
// Each reproducer of review round 4 (`rev3-pr36.md`) answers correctly or unknown.

/// §1: a setter or `createRoot` may refuse before running its function (development's owned
/// write check, a throwing options getter, a proxied owner): never `Yes`.
#[test]
fn round5_preflights_are_never_yes() {
    for body in [
        "const [, set] = createSignal(0); createRoot(() => set(H));",
        "const [, set] = createSignal(0); createRoot(() => set(() => { 'H'; }));",
        "const [, set] = createStore({}); createRoot(() => set(() => { 'H'; }));",
        "createRoot(H, { get id() { throw new Error('options'); } });",
        "createRoot(() => { 'H'; }, { get id() { throw new Error('options'); } });",
        "createRoot(() => { 'H'; });",
        "createRoot(() => { const owner = new Proxy(getOwner(), {}); runWithOwner(owner, () => { 'H'; }); });",
    ] {
        let source = format!(
            "import {{ createSignal, createStore, createRoot, getOwner, runWithOwner }} from 'solid-js';\nfunction H() {{ 'H'; }}\nfunction ctx() {{ {body} }}"
        );
        let f = facts(&source);
        // The literal in the body if there is one, else `H`.
        let target = if body.contains("'H'") {
            f.calls.enclosing(source.rfind("'H'").unwrap() as u32)
        } else {
            f.bound("H")
        };
        assert_eq!(
            f.calls.runs_in(target, f.bound("ctx")),
            Reach::Unknown,
            "{body}"
        );
    }
}

/// §2: `untrack` hands its function to an external source's bridge when one is registered
/// (anywhere): no role, the function escapes.
#[test]
fn round5_untrack_passes_its_function_on() {
    let f = facts(
        r#"import { enableExternalSource, untrack } from "solid-js";
let captured, inside = false;
function H() { "H"; }
enableExternalSource({ factory: fn => ({ track: fn, dispose() {} }), untrack(fn) { captured = fn; } });
untrack(H);
untrack(() => { "L"; });
function ctx() { inside = true; captured?.(); inside = false; }"#,
    );
    for target in [f.bound("H"), f.at(r#""L""#)] {
        assert_eq!(f.calls.get(target).escape, Some(Escape::Passed));
        assert_eq!(f.calls.runs_in(target, f.bound("ctx")), Reach::Unknown);
    }
    assert!(f.calls.callbacks().next().is_none());
}

/// §3: a primitive called through a binding that may not hold it yet (or at all) is not proven.
#[test]
fn round5_only_the_import_itself_is_proven() {
    for body in [
        "f(H); var f = untrack;",
        "if (false) { var f = untrack; } f(H);",
        "const f = untrack; f(() => { 'L'; });",
    ] {
        let source = format!(
            "import {{ untrack }} from 'solid-js';\nfunction H() {{ 'H'; }}\nfunction ctx() {{ {body} }}"
        );
        let f = facts(&source);
        let calls: Vec<_> = f.calls.primitive_calls().map(|(_, call)| call).collect();
        assert_eq!(calls.len(), 1, "{body}");
        assert!(!calls[0].proven && calls[0].callbacks.is_empty(), "{body}");
        assert!(f.calls.callbacks().next().is_none(), "{body}");
    }
    let f = facts("import { untrack } from 'solid-js';\nuntrack(() => 1);");
    assert!(f.calls.primitive_calls().all(|(_, call)| call.proven));
}

/// §4: a replaced array iterator can hand back another function as the "setter": a setter call
/// is never `Yes`, and a function passed by name escapes.
#[test]
fn round5_tuple_setters_are_never_yes() {
    let f = facts(
        r#"import { createSignal } from "solid-js";
function H() { "H"; }
function ctx() { const [, set] = createSignal(0); set(H); set(() => { "L"; }); }
Array.prototype[Symbol.iterator] = function* () { yield this[0]; yield () => {}; };
ctx();"#,
    );
    assert_eq!(
        f.calls.runs_in(f.bound("H"), f.bound("ctx")),
        Reach::Unknown
    );
    assert_eq!(
        f.calls.runs_in(f.at(r#""L""#), f.bound("ctx")),
        Reach::Unknown
    );
    // Only the standard shape declares a setter.
    for pattern in [
        "[a, set = x]",
        "[a, ...set]",
        "[, , set]",
        "[[a], set]",
        "[a, set, b]",
    ] {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';\nconst x = 1;\nconst {pattern} = createSignal(0);\nfunction ctx() {{ set(() => {{ 'L'; }}); }}"
        );
        let f = facts(&source);
        assert!(f.callbacks(SETTER).is_empty(), "{pattern}");
    }
}

/// §5: `onCleanup` returns its function: no role, it escapes, and what renders it is unknown.
#[test]
fn round5_on_cleanup_passes_its_function_on() {
    for body in [
        "const Row = onCleanup(H); createComponent(Row, {});",
        "const Row = onCleanup(H); return <Row />;",
    ] {
        let source = format!(
            "import {{ createComponent, createRoot, onCleanup }} from 'solid-js';\nfunction H() {{ return 1; }}\nfunction ctx() {{ createRoot(() => {{ {body} }}); }}"
        );
        let f = facts(&source);
        assert_eq!(f.calls.rendered(f.bound("H")), Rendered::Unknown, "{body}");
        assert!(f.calls.escapes(f.bound("H")), "{body}");
    }
    let f = facts(
        "import { onCleanup } from 'solid-js';\nconst Row = onCleanup(() => 1);\nexport const node = <Row />;",
    );
    assert_eq!(f.calls.rendered(f.at("() => 1")), Rendered::Unknown);
}

/// §6: a property read runs the value's getter (or a Proxy's `get` trap) with the store as
/// receiver: only a binding of plain data is closed.
#[test]
fn round5_reads_of_values_with_code_are_not_closed() {
    for init in [
        "{ n: 0, get child() { escaped = this; return null; } }",
        "new Proxy({ n: 0 }, { get(t, k, r) { escaped = r; return 1; } })",
        "{ n: 0, child: { get x() { return 1; } } }",
        "{ n: 0, ...other }",
        "{ n: 0, other }",
        "{ __proto__: other }",
        "{ [k]: 1 }",
        "{ n: x }",
        "{ re: /x/ }",
        "{ t: `${x}` }",
    ] {
        let source = format!(
            "import {{ createStore }} from 'solid-js';\nlet escaped; const other = {{}}, k = 'a', x = 1;\nconst [s] = createStore({init});\nvoid s.child; s.n === 1;\nconst p = {init};\nvoid p.child;"
        );
        let f = facts(&source);
        assert!(!is_closed(&f.calls, f.symbol("s")), "{init}");
        assert!(!is_closed(&f.calls, f.symbol("p")), "{init}");
    }
    // A store whose setter is referenced may be given a getter later.
    let f = facts(
        "import { createStore } from 'solid-js';\nconst [s, set] = createStore({ n: 0 });\nset(d => { Object.defineProperty(d, 'child', { get() { return this; } }); });\nvoid s.child;",
    );
    assert!(!is_closed(&f.calls, f.symbol("s")));
    // Any use but a member read: not closed.
    for use_ in [
        "typeof s;",
        "f(s);",
        "s.m();",
        "s.n + 1;",
        "`${s.n}`;",
        "s.n = 1;",
        "const t = s;",
    ] {
        let source = format!(
            "import {{ createStore }} from 'solid-js';\nconst f = () => {{}};\nconst [s] = createStore({{ n: 0 }});\n{use_}"
        );
        let f = facts(&source);
        assert!(!is_closed(&f.calls, f.symbol("s")), "{use_}");
    }
    // Data, never written, only read: a store still is not closed (`DEV.hooks.onGraph`, round
    // 6); the same plain data is.
    let f = facts(
        "import { createStore } from 'solid-js';\nconst [s, unused] = createStore({ n: 0, a: [1, , 'x'], o: { p: null } });\nif (s.n) {} void s.a[0]; !s.o.p; s.n === 2;\nconst p = { n: 0, a: [1, , 'x'], o: { p: null } };\nif (p.n) {} void p.a[0]; !p.o.p; p.n === 2;",
    );
    assert!(!is_closed(&f.calls, f.symbol("s")));
    assert!(is_closed(&f.calls, f.symbol("p")));
    // A method is a data property holding a function (FACTS2 D, rev6-facts-pr33 B2): reading
    // `p.n` never runs it, and calling it (`p.m()`, `this` = `p`) is a method call, which
    // declines.
    let f = facts(
        "const p = { n: 0, m() {} };
void p.n;",
    );
    assert!(is_closed(&f.calls, f.symbol("p")));
    let f = facts(
        "const p = { n: 0, m() {} };
void p.n; p.m();",
    );
    assert!(!is_closed(&f.calls, f.symbol("p")));
}

/// §10: `latest` and `isPending` read their function tracked, and may refuse to run it: no
/// role, the function escapes.
#[test]
fn round5_latest_and_is_pending_have_no_role() {
    for primitive in ["latest", "isPending"] {
        let source = format!(
            "import {{ {primitive}, createMemo }} from 'solid-js';\nfunction H() {{ return 1; }}\nconst m = createMemo(() => {{ {primitive}(H); {primitive}(() => {{ 'L'; }}); }});"
        );
        let f = facts(&source);
        assert!(f.calls.escapes(f.bound("H")), "{primitive}");
        assert!(f.calls.escapes(f.at("'L'")), "{primitive}");
        assert_eq!(
            f.calls.callbacks().count(),
            1,
            "{primitive}: the memo's only"
        );
    }
}

/// Only a function literal written in place gets a role: not one passed by name, through a
/// wrapper, after a spread, or at a position the runtime does not verify.
#[test]
fn round5_roles_need_the_literal_in_place() {
    for call in [
        "createMemo(H)",
        "createMemo(wrap(() => { 'L'; }))",
        "createMemo(cond ? () => { 'L'; } : H)",
        "createMemo(...[() => { 'L'; }])",
        "createEffect(...[], () => { 'L'; })",
        "runWithOwner(null, H)",
        "createTrackedEffect(() => { 'L'; })",
        "onSettled(() => { 'L'; })",
        "mapArray(list, () => { 'L'; })",
        "createProjection(() => { 'L'; }, {})",
        "flush(() => { 'L'; })",
        "action(() => { 'L'; })",
        "createComponent(() => { 'L'; }, {})",
    ] {
        let source = format!(
            "import {{ createMemo, createEffect, runWithOwner, createTrackedEffect, onSettled, mapArray, createProjection, flush, action, createComponent }} from 'solid-js';\nconst wrap = f => f, cond = 1, list = () => [];\nfunction H() {{ 'H'; }}\n{call};"
        );
        let f = facts(&source);
        assert!(f.calls.callbacks().next().is_none(), "{call}");
    }
    let f =
        facts("import { createMemo } from 'solid-js';\nconst m = createMemo((() => { 'L'; }));");
    assert_eq!(f.callbacks(&[Role::Compute]), [f.at("'L'")]);
}

/// Docs: `uses` lists a symbol's uses in walk order (an outer call's arguments before the
/// nested call's callee), not source order.
#[test]
fn round5_uses_are_in_walk_order() {
    let source = "const s = () => {}; function ctx() { s(s(), s); }";
    let f = facts(source);
    assert_eq!(f.calls.uses(f.symbol("s")).len(), 3);
}

// ---- Round 6 -----------------------------------------------------------------------------------

/// Round 6 §1: a named function expression flows out wherever it is written (returned, stored,
/// chosen by a conditional, given as a default): its own name is not its only way to run.
#[test]
fn round6_named_function_expressions_that_flow_out_escape() {
    for (body, use_) in [
        (
            "function f() { return function H() { 'A'; }; }",
            "const g = f(); g();",
        ),
        ("const slot = [function H() { 'A'; }];", "slot[0]();"),
        ("const o = { k: function H() { 'A'; } };", "o.k();"),
        ("const g = true ? function H() { 'A'; } : () => {};", "g();"),
        ("", "(true ? function H() { 'A'; } : () => {})();"),
        (
            "function f(h = function H() { 'A'; }) { return h; }",
            "f()();",
        ),
        (
            "function Comp() { return function H() { 'A'; }; }",
            "Comp()();",
        ),
    ] {
        let source = format!("{body}\nfunction ctx() {{ {use_} }}\nctx();");
        let f = facts(&source);
        let h = f.at("'A'");
        assert!(f.calls.escapes(h), "{body} {use_}");
        assert_eq!(
            f.calls.runs_in(h, f.bound("ctx")),
            Reach::Unknown,
            "{body} {use_}"
        );
        assert_eq!(f.calls.rendered(h), Rendered::Unknown, "{body} {use_}");
    }
    // A returned component, rendered by its caller.
    let f = facts(
        "import { createMemo } from 'solid-js';\nfunction make() { return function Row() { 'A'; return null; }; }\nconst Row = make();\nexport const node = <Row />;",
    );
    assert_eq!(f.calls.rendered(f.at("'A'")), Rendered::Unknown);
    // Controls: a declaration, a `const` initializer and a direct IIFE keep their sites.
    let f = facts(
        "function H() { 'A'; }\nconst G = function G2() { 'B'; };\nfunction ctx() { 'C'; }\nfunction other() { H(); G(); }\nother();\n(function I() { 'I'; })();",
    );
    for marker in ["'A'", "'B'", "'I'"] {
        assert!(!f.calls.escapes(f.at(marker)), "{marker}");
    }
    assert_eq!(f.calls.runs_in(f.at("'A'"), f.at("'C'")), Reach::No);
    assert_eq!(f.calls.runs_in(f.at("'B'"), f.at("'C'")), Reach::No);
}

/// Round 6 §2: every computed node's compute function is handed to an external source's bridge
/// (`setupComputedNode` → `wireExternalSourceHook(self)` → `factory(self._fn, …)`, once
/// `enableExternalSource` ran anywhere), and an effect's effect half sits on the owner that
/// `getOwner()` returns inside its compute (`_effectFn`, a field of the node in every build):
/// these functions keep their role, and escape.
#[test]
fn round6_computed_node_functions_are_exposed() {
    for (call, role) in [
        ("createMemo(() => { 'A'; return 'c'; })", Role::Compute),
        (
            "createEffect(() => { 'A'; return 'c'; }, () => {})",
            Role::Compute,
        ),
        (
            "createRenderEffect(() => { 'A'; return 'c'; }, () => {})",
            Role::Compute,
        ),
        (
            "createEffect(() => 1, () => { 'A'; return 'ok'; })",
            Role::Effect,
        ),
        (
            "createRenderEffect(() => 1, () => { 'A'; return 'ok'; }, { defer: true })",
            Role::RenderEffect,
        ),
    ] {
        let source = format!(
            "import {{ createRoot, enableExternalSource, createMemo, createEffect, createRenderEffect }} from 'solid-js';\nimport {{ createComponent }} from '@solidjs/web';\nlet captured;\nenableExternalSource({{ factory(fn) {{ captured = fn; return {{ track: () => 0, dispose() {{}} }}; }} }});\nfunction ctx() {{ createRoot(() => {{ {call}; if (captured) createComponent(captured, {{}}); }}); }}\nctx();"
        );
        let f = facts(&source);
        let a = f.at("'A'");
        assert!(f.callbacks(&[role]).contains(&a), "{call}");
        assert_eq!(f.calls.get(a).escape, Some(Escape::Exposed), "{call}");
        assert_eq!(f.calls.rendered(a), Rendered::Unknown, "{call}");
        assert_eq!(f.calls.runs_in(a, f.bound("ctx")), Reach::Unknown, "{call}");
    }
    // What such a function calls is unknown too, from any other context.
    let f = facts(
        "import { createMemo } from 'solid-js';\nfunction H() { 'H'; }\nfunction ctx() { 'C'; }\nconst m = createMemo(() => { H(); });",
    );
    assert_eq!(f.calls.runs_in(f.bound("H"), f.at("'C'")), Reach::Unknown);
    assert_eq!(f.calls.rendered(f.bound("H")), Rendered::No);
    // The contexts themselves stay `Yes`; sync roles keep their functions to themselves.
    let f = facts(
        "import { createMemo, createRoot, runWithOwner } from 'solid-js';\nconst m = createMemo(() => { 'M'; });\ncreateRoot(() => { 'R'; });\nrunWithOwner(null, () => { 'W'; });",
    );
    assert_eq!(f.reach(&[Role::Compute], "'M'"), Reach::Yes);
    assert!(!f.calls.escapes(f.at("'R'")));
    assert!(!f.calls.escapes(f.at("'W'")));
}

/// Round 6 §3: browser development hands every store and signal value to `DEV.hooks.onGraph`
/// (`dev-shared.js`), which any module may set: nothing a Solid primitive creates is closed.
#[test]
fn round6_solid_created_values_are_never_closed() {
    let f = facts(
        "import { createStore, DEV } from 'solid-js';\nlet leaked;\nif (DEV) DEV.hooks.onGraph = x => { leaked = x; };\nconst [state] = createStore({ n: 0 });\nvoid state.n;\nconst [other, unused] = createStore({ n: 0 });\nif (other.n) {}",
    );
    assert!(!is_closed(&f.calls, f.symbol("state")));
    assert!(!is_closed(&f.calls, f.symbol("other")));
    // Control: plain data no primitive touches.
    let f = facts("const plain = { n: 0, a: [1] };\nvoid plain.n; plain.a[0] === 1;");
    assert!(is_closed(&f.calls, f.symbol("plain")));
}

// ---- Review round 7 ----------------------------------------------------------------------------

/// §1: an instance's `constructor` (or a captured `new.target`) recovers the function `new` ran:
/// any function used with `new` escapes, inline or through an alias, and is never `No`.
#[test]
fn round7_constructed_functions_escape() {
    for source in [
        "function Hidden(x) { 'H'; }\nconst instance = new Hidden();\nfunction ctx() { instance.constructor(true); }",
        "const instance = new (function (x) { 'H'; })();\nfunction ctx() { instance.constructor(true); }",
        "function Hidden(x) { 'H'; }\nconst Alias = Hidden;\nconst instance = new Alias();\nfunction ctx() { instance.constructor(true); }",
        "let again;\nfunction Hidden() { 'H'; if (new.target) { const f = new.target; again = () => f(); } }\nnew Hidden();\nfunction ctx() { again(); }",
    ] {
        let f = facts(source);
        let hidden = f.at("'H'");
        assert_eq!(
            f.calls.get(hidden).escape,
            Some(Escape::Constructed),
            "{source}"
        );
        assert_eq!(
            f.calls.runs_in(hidden, f.bound("ctx")),
            Reach::Unknown,
            "{source}"
        );
        assert_eq!(f.calls.rendered(hidden), Rendered::Unknown, "{source}");
    }
    // Rendered through `<Dynamic component={instance.constructor}>`.
    let f = facts(
        "import { Dynamic } from '@solidjs/web';\nfunction Hidden(props) { 'H'; }\nconst instance = new Hidden();\nfunction ctx() { return <Dynamic component={instance.constructor} />; }",
    );
    assert_ne!(f.calls.rendered(f.at("'H'")), Rendered::No);
    // A tagged template is no constructor: it still has its site and does not escape.
    let f = facts("function tag() { 'T'; }\ntag`x`;");
    assert_eq!(f.calls.get(f.at("'T'")).escape, None);
}

/// §2: a generator's body runs when its iterator is resumed, anywhere; an `async` function's
/// after an `await`. Both escape: never `No`, never `Yes`, rendered unknown.
#[test]
fn round7_generators_and_async_functions_escape() {
    for body in [
        "function* work() { 'A'; yield 1; }\nconst iter = work();\nfunction ctx() { iter.next(); }",
        "const iter = (function* () { 'A'; yield 1; })();\nfunction ctx() { iter.next(); }",
        "let iter; runWithOwner(null, () => { iter = (function* () { 'A'; })(); });\nfunction ctx() { iter.next(); }",
        "const iter = createRoot(function* () { 'A'; });\nfunction ctx() { iter.next(); }",
        "const [read, set] = createSignal(0);\nset(function* () { 'A'; yield 1; });\nfunction ctx() { read().next(); }",
        "let p; async function work() { await 0; 'A'; }\nfunction ctx() { p; }\nwork();",
    ] {
        let source =
            format!("import {{ createRoot, createSignal, runWithOwner }} from 'solid-js';\n{body}");
        let f = facts(&source);
        let target = f.at("'A'");
        assert!(f.calls.get(target).escape.is_some(), "{body}");
        assert_eq!(
            f.calls.runs_in(target, f.bound("ctx")),
            Reach::Unknown,
            "{body}"
        );
        assert_eq!(
            f.calls.runs_in(target, FnId::MODULE),
            Reach::Unknown,
            "{body}"
        );
    }
    // Never `Yes`, even given to `runWithOwner(null, …)` from a context.
    let f = facts(
        "import { runWithOwner } from 'solid-js';\nrunWithOwner(null, async () => { 'A'; });\nrunWithOwner(null, function* () { 'G'; });",
    );
    assert_eq!(f.calls.runs_in(f.at("'A'"), FnId::MODULE), Reach::Unknown);
    assert_eq!(f.calls.runs_in(f.at("'G'"), FnId::MODULE), Reach::Unknown);
    // Its tag is still written (syntactic), as for any escaping function; never `No`.
    let f = facts("async function C() { 'A'; }\n<C />;\nfunction* G() { 'G'; }\nG();");
    assert_eq!(f.calls.get(f.at("'A'")).escape, Some(Escape::Deferred));
    assert_eq!(f.calls.rendered(f.at("'A'")), Rendered::Written);
    assert_eq!(f.calls.rendered(f.at("'G'")), Rendered::Unknown);
}

/// §3: a read of a `let`, `const` or class binding that may not be initialized yet throws before
/// the site: no `Yes` past it.
#[test]
fn round7_possible_tdz_reads_prevent_yes() {
    let site = "runWithOwner(null, () => { 'A'; });";
    for (before, after) in [
        ("late();", "const late = () => 42;"),
        ("late;", "let late = 1;"),
        ("Late;", "class Late {}"),
        ("late = 2;", "let late = 1;"),
        ("class K extends Late {}", "class Late {}"),
        ("class K { static x = late; }", "const late = 1;"),
        ("({ late });", "const late = 1;"),
        // Declared earlier, but in a `switch` case that may be skipped.
        (
            "switch (Math.random()) { case 0: let s = 1; break; case 1: s; }",
            "",
        ),
        // A module binding read from a hoisted function: it may run before the declarator.
        ("early;", ""),
    ] {
        let source = format!(
            "import {{ runWithOwner }} from 'solid-js';\nconst early = 1;\nfunction ctx() {{ {before} {site} {after} }}"
        );
        let f = facts(&source);
        assert_ne!(
            f.calls.runs_in(f.at("'A'"), f.bound("ctx")),
            Reach::Yes,
            "{before}"
        );
    }
    // Inside the literal: a read of the context's later binding before the next site.
    let f = facts(
        "import { runWithOwner } from 'solid-js';\nfunction ctx() { runWithOwner(null, () => { late; runWithOwner(null, () => { 'A'; }); }); const late = 1; }",
    );
    assert_ne!(f.calls.runs_in(f.at("'A'"), f.bound("ctx")), Reach::Yes);
    // A parameter default reading a later parameter.
    let f = facts(
        "import { runWithOwner } from 'solid-js';\nfunction ctx() { runWithOwner(null, (a = b, b) => { 'A'; }); }",
    );
    assert_ne!(f.calls.runs_in(f.at("'A'"), f.bound("ctx")), Reach::Yes);
    // A user import may be uninitialized (an import cycle).
    let f = facts(
        "import { runWithOwner } from 'solid-js';\nimport { value } from './cycle';\nfunction ctx() { value; runWithOwner(null, () => { 'A'; }); }",
    );
    assert_ne!(f.calls.runs_in(f.at("'A'"), f.bound("ctx")), Reach::Yes);
    // Controls: initialized bindings, `var`, functions, parameters and Solid's own imports.
    for before in [
        "const own = 1; own;",
        "var v; v; w; var w;",
        "helper;",
        "p;",
        "S.untrack;",
    ] {
        let source = format!(
            "import {{ runWithOwner }} from 'solid-js';\nimport * as S from 'solid-js';\nfunction helper() {{}}\nconst ctx = (p) => {{ {before} {site} }};"
        );
        let f = facts(&source);
        assert_eq!(
            f.calls.runs_in(f.at("'A'"), f.bound("ctx")),
            Reach::Yes,
            "{before}"
        );
    }
}

/// §4: a binding declared N times costs O(N), not O(N²), ambient declarations aside or not.
/// Counted work (`solid_kernel::work`), never timed.
#[test]
fn round7_repeated_declarations_are_linear() {
    for (prefix, repeated) in [
        ("", "var alias = root;"),
        ("", "function repeated() {}"),
        ("declare function absent(): void;\n", "var alias = root;"),
        (
            "declare function absent(): void;\n",
            "function repeated() {}",
        ),
    ] {
        scaling::assert_linear(
            &format!("Calls::find, {prefix:?} then {repeated} repeated"),
            2_000,
            |count| {
                let mut source = format!("{prefix}function outer() {{ function root() {{}}\n");
                for _ in 0..count {
                    source.push_str(repeated);
                }
                source.push('}');
                source
            },
            |source| assert!(facts(source).calls.functions().len() > 1),
        );
    }
}

/// Own-binding tags: only a declaration or a `const` proves `Written`; a computed key is not
/// plain data.
#[test]
fn round7_documented_core_shapes() {
    for source in [
        "let Row = () => { 'R'; };\n<Row />;",
        "var Row = () => { 'R'; };\n<Row />;",
    ] {
        let f = facts(source);
        assert_eq!(f.calls.rendered(f.at("'R'")), Rendered::Unknown, "{source}");
    }
    let f = facts("const Row = () => { 'R'; };\n<Row />;");
    assert_eq!(f.calls.rendered(f.at("'R'")), Rendered::Written);
    let f = facts("const state = { ['one']: 1 };\nvoid state.one;");
    assert!(!is_closed(&f.calls, f.symbol("state")));
}

// ---- Review round 8 ----------------------------------------------------------------------------

/// Whether `/*A*/` runs inside the function holding `/*ctx*/` (the source is an ES module).
fn region_reach(source: &str, host: Host) -> Reach {
    let f = facts_at(source, "test.mjs", host);
    f.calls.region([f.at("/*ctx*/")]).get(f.at("/*A*/"))
}

/// §1: Vite 7.3.8 applies string aliases to the relative imports inside Solid's own packages
/// (`@solidjs/signals/dist/prod/index.js` imports `./core/core.js`, `dist/dev.js` imports
/// `./dev-shared.js`, `store/*` imports `../core/*.js`): a relative or absolute `find` unproves
/// every Solid identity.
#[test]
fn round8_internal_relative_aliases_unprove_solid() {
    let yes = r#"import { runWithOwner } from "solid-js";
function ctx() { /*ctx*/ runWithOwner(null, () => { /*A*/ console.log("callback ran"); }); }
ctx();"#;
    let no = r#"import { runWithOwner } from "solid-js";
function ctx() { /*ctx*/ globalThis.__saved?.(); }
runWithOwner(null, () => { /*A*/ console.log("callback ran"); });
ctx();"#;
    for find in [
        "./core/core.js",
        "./core",
        ".",
        "./dev-shared.js",
        "../core/core.js",
        "..",
        "/abs/node_modules/@solidjs/signals/dist/prod/core/core.js",
        "/",
    ] {
        let host = Host::SOLID.aliased([find]);
        assert!(!host.resolves("solid-js"), "{find:?}");
        assert_ne!(
            region_reach(yes, host),
            Reach::Yes,
            "Yes under alias {find:?}"
        );
        assert_ne!(region_reach(no, host), Reach::No, "No under alias {find:?}");
    }
    assert_eq!(region_reach(yes, Host::SOLID), Reach::Yes, "control");
    assert_eq!(region_reach(no, Host::SOLID), Reach::No, "control");
    assert!(
        Host::SOLID
            .aliased(["~", "@/components", "react"])
            .resolves("solid-js")
    );
}

/// §2: `this` (or `super.x`) before `super()` in a derived constructor throws a ReferenceError on
/// an uninitialized binding: a context written inside a derived constructor is never `Yes`.
#[test]
fn round8_derived_constructor_contexts_are_not_yes() {
    for read in ["this.x;", "super.m;", "this;", ""] {
        let source = format!(
            r#"import {{ runWithOwner }} from "solid-js";
class Base {{ m() {{}} }}
class K extends Base {{
  constructor() {{
    const ctx = () => {{ /*ctx*/ {read} runWithOwner(null, () => {{ /*A*/ }}); }};
    try {{ ctx(); }} catch {{}}
    super();
  }}
}}
new K();"#
        );
        assert_ne!(region_reach(&source, Host::SOLID), Reach::Yes, "{read}");
    }
    // A base class's constructor has an initialized `this`.
    let source = r#"import { runWithOwner } from "solid-js";
class K {
  constructor() {
    const ctx = () => { /*ctx*/ this.x; runWithOwner(null, () => { /*A*/ }); };
    ctx();
  }
}
new K();"#;
    assert_eq!(region_reach(source, Host::SOLID), Reach::Yes);
}

/// §3: nested class bodies cost O(N), like every other nesting. Counted work
/// (`solid_kernel::work`), never timed.
#[test]
fn round8_nested_classes_are_linear() {
    deep(|| {
        scaling::assert_linear(
            "Calls::find and a region, nested classes",
            1_000,
            |count| {
                let mut source =
                    String::from("import { runWithOwner } from 'solid-js';\nconst C = ");
                for _ in 0..count {
                    source.push_str(
                        "class { static a = runWithOwner(null, () => 0); static u = C; static b = ",
                    );
                }
                source.push('0');
                for _ in 0..count {
                    source.push_str("; }");
                }
                source.push_str(";\nexport {};");
                parsed(source)
            },
            |module| {
                let calls = Calls::find(
                    module.program,
                    &module.scoping,
                    &module.imports,
                    Host::SOLID,
                );
                std::hint::black_box(calls.region([FnId::MODULE]));
            },
        );
    });
}

// ---- Review round 9 ----------------------------------------------------------------------------

/// Whether `/*A*/` runs inside the function holding `/*ctx*/` (the source is a TypeScript module).
fn region_reach_ts(source: &str) -> Reach {
    let f = facts_at(source, "test.ts", Host::SOLID);
    f.calls.region([f.at("/*ctx*/")]).get(f.at("/*A*/"))
}

/// rev7 §2 (P58, P63): with `experimentalDecorators` + `emitDecoratorMetadata`, tsc emits
/// `__metadata("design:type", Late)` (`design:paramtypes`, `design:returntype`) where the class is
/// defined: a value read of a type annotation that throws a TDZ ReferenceError before the site.
/// Every decorator (class, member, accessor or parameter) is a read that may throw at its position.
#[test]
fn round9_decorators_prevent_yes() {
    let wrap = |class: &str| {
        format!(
            r#"import {{ runWithOwner }} from "solid-js";
function dec(..._args: any[]) {{}}
function ctx() {{ /*ctx*/ {class} runWithOwner(null, () => {{ /*A*/ console.log("callback ran"); }}); }}
try {{ ctx(); }} catch (e) {{ console.log("threw"); }}
class Late {{}}
export {{}};"#
        )
    };
    for class in [
        // P58: `design:type`.
        "class A { @dec x!: Late; }",
        // P63: `design:paramtypes`.
        "@dec class A { constructor(_x: Late) {} }",
        "class A { constructor(@dec _x: Late) {} }",
        "class A { m(@dec _x: Late) {} }",
        "class A { @dec m(): Late { return null!; } }",
        "class A { @dec accessor x: Late | null = null; }",
        "class A { @dec static s: Late | null = null; }",
        "class A { @dec get g(): Late { return null!; } }",
        "@dec class A {}",
        "const A = @dec class {};",
        "class O { static { class A { @dec x!: Late; } } }",
        "class O { static s = class { @dec x!: Late; }; }",
        "class O { [String(class { @dec x!: Late; })]() {} }",
    ] {
        assert_ne!(region_reach_ts(&wrap(class)), Reach::Yes, "{class}");
    }
    // Without a decorator, a type annotation is erased: no read.
    assert_eq!(region_reach_ts(&wrap("class A { x!: Late; }")), Reach::Yes);
    // A decorated class inside a method that never runs is not defined before the site.
    assert_eq!(
        region_reach_ts(&wrap("class O { m() { class A { @dec x!: Late; } } }")),
        Reach::Yes
    );
    // A decorator after the site does not run before it.
    let after = r#"import { runWithOwner } from "solid-js";
function dec(..._args: any[]) {}
function ctx() { /*ctx*/ runWithOwner(null, () => { /*A*/ }); class A { @dec x!: Late; } }
ctx();
class Late {}
export {};"#;
    assert_eq!(region_reach_ts(after), Reach::Yes);
}

/// rev7's regression verbatim (`review36_r7_regressions.rs`): P58 and P63.
#[test]
fn round9_decorator_metadata_reads_prevent_yes() {
    let member = r#"import { runWithOwner } from "solid-js";
function dec(_target: any, _key: string) {}
function ctx() { /*ctx*/ class A { @dec x!: Late; } runWithOwner(null, () => { /*A*/ console.log("callback ran"); }); }
try { ctx(); } catch (e) { console.log("threw"); }
class Late {}
export {};"#;
    let parameter = r#"import { runWithOwner } from "solid-js";
function dec(_target: any) {}
function ctx() { /*ctx*/ @dec class A { constructor(_x: Late) {} } runWithOwner(null, () => { /*A*/ console.log("callback ran"); }); }
try { ctx(); } catch (e) { console.log("threw"); }
class Late {}
export {};"#;
    assert_ne!(region_reach_ts(member), Reach::Yes, "design:type metadata");
    assert_ne!(
        region_reach_ts(parameter),
        Reach::Yes,
        "design:paramtypes metadata"
    );
}

/// The `/*A*/` function's reach in the `/*classctx*/` (else `/*ctx*/`) context of a probe module.
fn probe_reach(source: &str) -> Reach {
    let f = facts_at(source, "probe.mjs", Host::SOLID);
    let ctx = source
        .find("/*classctx*/")
        .or_else(|| source.find("/*ctx*/"))
        .unwrap();
    f.calls
        .runs_in(f.at("/*A*/"), f.calls.enclosing(ctx as u32))
}

/// rev6 §§2b–2c (`review36_eval_order.rs`): reads JavaScript evaluates before a textually
/// earlier site — a destructuring's right-hand side before its pattern's computed keys, a
/// class's computed keys before its static initializers, and a later parameter read while the
/// parameters are bound — may throw a TDZ error before the site: no `Yes`.
#[test]
fn round10_reads_evaluated_before_an_earlier_site_prevent_yes() {
    for (name, source) in [
        (
            "tdz-binding-rhs",
            r#"import { runWithOwner as owner } from "solid-js";
function ctx() { /*ctx*/
const { [owner(null, () => { /*A*/ console.log("callback"); return "key"; })]: value } = late;
const late = { key: 1 };
}
try { ctx(); } catch (error) { console.log(error.name); }
"#,
        ),
        (
            "tdz-assignment-rhs",
            r#"import { runWithOwner as owner } from "solid-js";
function ctx() { /*ctx*/
let value;
({ [owner(null, () => { /*A*/ console.log("callback"); return "key"; })]: value } = late);
const late = { key: 1 };
}
try { ctx(); } catch (error) { console.log(error.name); }
"#,
        ),
        (
            "tdz-nested-binding-rhs",
            r#"import { runWithOwner as owner } from "solid-js";
function ctx() { /*ctx*/
const { outer: { [owner(null, () => { /*A*/ console.log("callback"); return "key"; })]: value } } = late;
const late = { outer: { key: 1 } };
}
try { ctx(); } catch (error) { console.log(error.name); }
"#,
        ),
        (
            "tdz-class-computed-key",
            r#"import { runWithOwner as owner } from "solid-js";
function ctx() { /*ctx*/
class C { /*classctx*/ static value = owner(null, () => { /*A*/ console.log("callback"); return "key"; }); [late]() {} }
const late = "x";
}
try { ctx(); } catch (error) { console.log(error.name); }
"#,
        ),
        (
            "tdz-parameter-later-sibling",
            r#"import { runWithOwner as owner } from "solid-js";
function start(a = (() => { /*ctx*/ void b; owner(null, () => { /*A*/ console.log("callback"); return "key"; }); })(), b = 1) {}
try { start(); } catch (error) { console.log(error.name); }
"#,
        ),
    ] {
        assert_eq!(probe_reach(source), Reach::Unknown, "{name}");
    }
    // Evaluation-order controls.
    for (name, source, expected) in [
        (
            "tdz-class-static-after",
            r#"import { runWithOwner as owner } from "solid-js";
function ctx() { /*ctx*/
class C { /*classctx*/ static value = owner(null, () => { /*A*/ console.log("callback"); return "key"; }); static later = late; }
const late = 1;
}
try { ctx(); } catch (error) { console.log(error.name); }
"#,
            Reach::Yes,
        ),
        (
            "tdz-class-extends",
            r#"import { runWithOwner as owner } from "solid-js";
function ctx() { /*ctx*/
class C extends late { /*classctx*/ static value = owner(null, () => { /*A*/ console.log("callback"); return "key"; }); }
const late = class {};
}
try { ctx(); } catch (error) { console.log(error.name); }
"#,
            Reach::Unknown,
        ),
        (
            "tdz-assignment-control",
            r#"import { runWithOwner as owner } from "solid-js";
function ctx() { /*ctx*/
let value; const late = { key: 1 };
({ [owner(null, () => { /*A*/ console.log("callback"); return "key"; })]: value } = late);
console.log(value);
}
try { ctx(); } catch (error) { console.log(error.name); }
"#,
            Reach::Yes,
        ),
        (
            "tdz-variable-control",
            r#"import { runWithOwner as owner } from "solid-js";
function ctx() { /*ctx*/
const late = { key: 1 };
const { [owner(null, () => { /*A*/ console.log("callback"); return "key"; })]: value } = late;
console.log(value);
}
try { ctx(); } catch (error) { console.log(error.name); }
"#,
            Reach::Yes,
        ),
        (
            "arbitrary-throw-before-binding",
            r#"import { runWithOwner as owner } from "solid-js";
function ctx() { /*ctx*/
const { [owner(null, () => { /*A*/ console.log("callback"); return "key"; })]: value } = JSON.parse("!");
}
try { ctx(); } catch (error) { console.log(error.name); }
"#,
            Reach::Yes,
        ),
        (
            "tdz-parameter-control",
            r#"import { runWithOwner as owner } from "solid-js";
function start(b = 1, a = (() => { /*ctx*/ void b; owner(null, () => { /*A*/ console.log("callback"); return "key"; }); })()) {}
start();
"#,
            Reach::Yes,
        ),
        (
            "tdz-catch-later-sibling",
            r#"import { runWithOwner as owner } from "solid-js";
try {
  try { throw {}; }
  catch ({ a = (() => { /*ctx*/ void b; owner(null, () => { /*A*/ console.log("callback"); return "key"; }); })(), b = 1 }) {}
} catch (error) { console.log(error.name); }
"#,
            Reach::Unknown,
        ),
    ] {
        assert_eq!(probe_reach(source), expected, "{name}");
    }
}

/// Close variants of rev6 §§2b–2c: the same reordering through nested class bodies, member
/// decorators, array assignment targets and a parameter's own pattern.
#[test]
fn round10_reordered_reads_variants() {
    let module = |body: &str| {
        format!(
            "import {{ runWithOwner as owner }} from \"solid-js\";\nfunction dec() {{}}\nfunction ctx() {{ /*ctx*/ {body} }}\nctx();\n"
        )
    };
    let site = "owner(null, () => { /*A*/ return \"k\"; })";
    for body in [
        // A class body defined in a destructuring pattern runs after its right-hand side.
        format!(
            "const {{ [class {{ /*classctx*/ static x = {site}; }}.x]: v }} = late; const late = {{}};"
        ),
        // An enclosing class's computed key runs before the nested class is defined.
        format!(
            "class A {{ static b = class {{ /*classctx*/ static x = {site}; }}; [late]() {{}} }} const late = \"k\";"
        ),
        // A member decorator is evaluated before static initializers.
        format!("class C {{ /*classctx*/ static x = {site}; @dec m() {{}} }}"),
        format!("let o = {{}}; [o[{site}]] = late; const late = [1];"),
        format!("(({{ a = (() => {{ /*classctx*/ void b; {site}; }})(), b }}) => {{}})({{}});"),
        // Conservatively, a parameter's bindings are initialized only at its end.
        format!("(({{ b, a = (() => {{ /*classctx*/ void b; {site}; }})() }}) => {{}})({{}});"),
    ] {
        assert_eq!(probe_reach(&module(&body)), Reach::Unknown, "{body}");
    }
    for body in [
        format!("const ok = \"k\"; class C {{ /*classctx*/ static x = {site}; [ok]() {{}} }}"),
        format!("let o = {{}}; const late = [1]; [o[{site}]] = late;"),
    ] {
        assert_eq!(probe_reach(&module(&body)), Reach::Yes, "{body}");
    }
}

/// PR #10 gate round 2, B4: a site written in a component element's props or children is a
/// getter the receiving component may read anywhere ([`Site::props`]); Solid's own control
/// flow reads them in its memos, and a native element's children are created in place.
#[test]
fn props_sites_of_foreign_components() {
    let props = |source: &str, name: &str| -> Vec<bool> {
        let f = facts(source);
        f.calls
            .sites(f.bound(name))
            .iter()
            .map(|site| site.props)
            .collect()
    };
    let solid = "import { Show, For, Switch, Match, createMemo } from \"solid-js\";\nimport * as S from \"@solidjs/web\";\nimport { Wrapper, UI, wrap } from \"./lib\";\nfunction Bye() { return null; }\nfunction help() { return null; }\n";
    for (body, name, expected) in [
        (
            "function App() { return <Wrapper><Bye /></Wrapper>; }",
            "Bye",
            true,
        ),
        (
            "function App() { return <Wrapper farewell={<Bye />} />; }",
            "Bye",
            true,
        ),
        (
            "function App() { return <Wrapper>{help()}</Wrapper>; }",
            "help",
            true,
        ),
        (
            "function App() { return <Wrapper><div><Bye /></div></Wrapper>; }",
            "Bye",
            true,
        ),
        (
            "function App() { return <UI.Card><Bye /></UI.Card>; }",
            "Bye",
            true,
        ),
        (
            "function App() { return <Wrapper><Show when={1}><Bye /></Show></Wrapper>; }",
            "Bye",
            true,
        ),
        (
            "function App() { return <Show when={1}><Wrapper><Bye /></Wrapper></Show>; }",
            "Bye",
            true,
        ),
        ("const x = <Wrapper><Bye /></Wrapper>;", "Bye", true),
        (
            "function App() { return <div><Bye /></div>; }",
            "Bye",
            false,
        ),
        ("function App() { return <><Bye /></>; }", "Bye", false),
        ("function App() { return <Bye />; }", "Bye", false),
        (
            "function App() { return <div><Show when={1} fallback={<Bye />}><Bye /></Show></div>; }",
            "Bye",
            false,
        ),
        // Merge gate 5, B7: not held by a native element, a `Show`'s, a `Switch`'s or a
        // fragment `{…}`'s memo may reach another module, whose cleanup pulls it mid-flush.
        (
            "function App() { return <Show when={1}><Bye /></Show>; }",
            "Bye",
            true,
        ),
        (
            "function App() { const s = <div>{wrap(<Show when={1}><Bye /></Show>)}</div>; return s; }",
            "Bye",
            true,
        ),
        ("function App() { return <>{help()}</>; }", "help", true),
        (
            "function App() { return <For each={[]}>{() => help()}</For>; }",
            "help",
            false,
        ),
        (
            "function App() { return <div><Switch><Match when={1}><Bye /></Match></Switch></div>; }",
            "Bye",
            false,
        ),
        (
            "function App() { return <For each={[]} fallback={<Bye />}>{() => null}</For>; }",
            "Bye",
            true,
        ),
        (
            "function App() { const m = <Match when={1}><Bye /></Match>; return m; }",
            "Bye",
            true,
        ),
        (
            "function App() { return <Switch><div><Match when={1}><Bye /></Match></div></Switch>; }",
            "Bye",
            true,
        ),
        (
            "function App() { return <div><S.Switch><S.Match when={1}><Bye /></S.Match></S.Switch></div>; }",
            "Bye",
            false,
        ),
        (
            "function App() { return <div><S.Show when={1}><Bye /></S.Show></div>; }",
            "Bye",
            false,
        ),
        (
            "function App() { return <div><Show when={1}>{help()}</Show></div>; }",
            "help",
            false,
        ),
        // The tag itself is the component's own site, not inside its props.
        (
            "function Wrap(p) { return null; }\nfunction App() { return <Wrap><div /></Wrap>; }",
            "Wrap",
            false,
        ),
    ] {
        let sites = props(&format!("{solid}{body}"), name);
        assert!(
            !sites.is_empty() && sites.iter().all(|&props| props == expected),
            "{body}"
        );
    }
    // A function inside the props is its own `from`: it escapes (a JSX value), and what it
    // runs is not `props` itself.
    let f = facts(&format!(
        "{solid}function App() {{ return <Wrapper>{{() => help()}}</Wrapper>; }}"
    ));
    assert!(
        f.calls
            .sites(f.bound("help"))
            .iter()
            .all(|site| !site.props)
    );
    // A compute function given in a foreign component's child.
    let f = facts(&format!(
        "{solid}function App() {{ return <Wrapper>{{createMemo(() => {{ /*M*/ return 1; }})()}}</Wrapper>; }}"
    ));
    let memo = f.at("/*M*/");
    let sites = f.calls.sites(memo);
    assert!(!sites.is_empty() && sites.iter().all(|site| site.props));
    // Solid's control flow imported from a module the host does not prove, or `@solidjs/signals`
    // (which does not export it), or under another name, is foreign.
    for import in [
        "import { Show } from \"solid-js\";",
        "import { Show } from \"@solidjs/signals\";",
        "import { Wrapper as Show } from \"./lib\";",
    ] {
        let source = format!(
            "{import}\nfunction Bye() {{ return null; }}\nfunction App() {{ return <Show when={{1}}><Bye /></Show>; }}"
        );
        let host = if import.contains("\"solid-js\"") {
            Host::UNKNOWN
        } else {
            Host::SOLID
        };
        let f = facts_in(&source, host);
        let sites = f.calls.sites(f.bound("Bye"));
        assert!(sites.iter().all(|site| site.props), "{import}");
    }
    // A plain call in a foreign component's props is never `Reach::No`: the receiver may read
    // the getter inside a context.
    let source = format!(
        "{solid}import {{ createRoot }} from \"solid-js\";\nfunction App() {{ return <Wrapper>{{help2()}}</Wrapper>; }}\nfunction help2() {{ /*H*/ return 1; }}\ncreateRoot(() => {{ /*ctx*/ }});"
    );
    let f = facts(&source);
    assert_eq!(f.reach(&[Role::Root], "/*H*/"), Reach::Unknown);
}

// ---- FACTS2 S: when a function runs, and Solid's components' prop table ---------------------

#[test]
fn when_functions_run() {
    use solid_semantic::calls::{Escape, Scheduled, Unrun, When};
    let f = facts(
        "import { createMemo, createEffect, onCleanup, createRoot } from 'solid-js';\nconst [s] = [() => 1];\nfunction helper() { return 1; }\nhelper();\n(() => 'iife')();\ncreateMemo(() => 'memo');\ncreateEffect(() => s(), () => 'effect');\nonCleanup(() => 'cleanup');\ncreateRoot(() => 'root');\nsetTimeout(() => 'timer');\nconst Row = () => <i />;\nconst e = <><Row /><button onClick={() => 'handler'} /><Row onClick={() => 'prop'} /></>;\nexport function out() { return 'out'; }\nfunction inner() { return 'inner'; }\nexport const runner = () => inner();",
    );
    let when = |marker: &str| f.calls.runs(f.at(marker)).when;
    assert_eq!(when("return 1"), When::Now);
    assert_eq!(when("'iife'"), When::Now);
    assert_eq!(when("'memo'"), When::Scheduled(Scheduled::Computation));
    assert_eq!(when("'effect'"), When::Scheduled(Scheduled::Effect));
    assert_eq!(when("'cleanup'"), When::Scheduled(Scheduled::Cleanup));
    assert_eq!(when("'root'"), When::Now);
    assert_eq!(when("'timer'"), When::Scheduled(Scheduled::Timer));
    assert_eq!(when("<i />"), When::Scheduled(Scheduled::Render));
    assert_eq!(when("'handler'"), When::Scheduled(Scheduled::Handler));
    // A component's prop: the component runs it where it likes.
    assert_eq!(when("'prop'"), When::Unknown(Unrun::Escapes(Escape::Jsx)));
    assert_eq!(
        when("'out'"),
        When::Unknown(Unrun::Escapes(Escape::Exported))
    );
    // Code outside the module may run what escapes, and what that runs.
    assert!(f.calls.runs(f.at("'out'")).outside);
    assert!(f.calls.runs(f.at("'inner'")).outside);
    assert!(!f.calls.runs(f.at("return 1")).outside);
    // A shadowed timer is no timer.
    let f = facts("const setTimeout = (f) => f();\nsetTimeout(() => 'local');");
    assert_ne!(
        f.calls.runs(f.at("'local'")).when,
        When::Scheduled(Scheduled::Timer)
    );
}

/// The roles the stale-capture rule reads (`solid_semantic::snapshots`): a microtask apart from
/// the timers, an observer's callback, a handler bound by name, a native element's function
/// child, and every function literal a primitive is given in place.
#[test]
fn when_functions_run_later_roles() {
    use solid_semantic::calls::{Scheduled, SolidPrimitive, When};
    let f = facts(
        "import { untrack } from 'solid-js';\nqueueMicrotask(() => 'micro');\nsetTimeout(() => 'timer');\nnew ResizeObserver(() => 'observed');\nnew MutationObserver(function () { 'mutated'; });\nconst onClick = () => 'bound';\nfunction onInput() { 'declared'; }\nconst both = () => 'both';\nboth();\nconst e = <><button onClick={onClick} onInput={onInput} onScroll={both} /><p>{() => 'inserted'}</p><Box>{() => 'child'}</Box><Row on={onClick} /></>;\nuntrack(() => 'untracked');",
    );
    let when = |marker: &str| f.calls.runs(f.at(marker)).when;
    assert_eq!(when("'micro'"), When::Scheduled(Scheduled::Microtask));
    assert_eq!(when("'timer'"), When::Scheduled(Scheduled::Timer));
    assert_eq!(when("'observed'"), When::Scheduled(Scheduled::Observer));
    assert_eq!(when("'mutated'"), When::Scheduled(Scheduled::Observer));
    assert_eq!(when("'declared'"), When::Scheduled(Scheduled::Handler));
    assert_eq!(when("'inserted'"), When::Scheduled(Scheduled::Inserted));
    // Also given to a component: not only a listener.
    assert!(
        matches!(when("'bound'"), When::Unknown(_)),
        "{:?}",
        when("'bound'")
    );
    // Also called: not only a listener.
    assert!(
        matches!(when("'both'"), When::Unknown(_)),
        "{:?}",
        when("'both'")
    );
    // A component's child: the component calls it where it likes.
    assert!(
        matches!(when("'child'"), When::Unknown(_)),
        "{:?}",
        when("'child'")
    );
    // `untrack`'s function escapes (an external source's bridge may receive it), and the call
    // lists it among its literals.
    let untracked = f.at("'untracked'");
    let call = f
        .calls
        .primitive_calls()
        .find(|(_, call)| call.primitive == SolidPrimitive::Untrack)
        .expect("untrack")
        .1;
    assert_eq!(call.literals, [(0, untracked)]);
    assert!(call.callbacks.is_empty());
    // Shadowed globals are not the host's.
    let f = facts(
        "const queueMicrotask = (f) => f();\nqueueMicrotask(() => 'local');\nclass ResizeObserver { constructor(f) { f(); } }\nnew ResizeObserver(() => 'own');",
    );
    assert!(!matches!(
        f.calls.runs(f.at("'local'")).when,
        When::Scheduled(_)
    ));
    assert!(!matches!(
        f.calls.runs(f.at("'own'")).when,
        When::Scheduled(_)
    ));
}

/// A synchronous site runs its function when the function holding the site runs: `Now` only
/// when that is the holder itself, or a function of the holder's that runs only so (PR #68
/// review, finding 5: `onCleanup(() => f())` runs `f` at disposal).
#[test]
fn a_call_site_has_its_callers_timing() {
    use solid_semantic::calls::{Scheduled, Unrun, When};
    let f = facts(
        "import { createMemo, createEffect, createRenderEffect, onCleanup, createRoot, runWithOwner, createSignal } from 'solid-js';
const [n, setN] = createSignal(0);
export function App() {
  const direct = () => 'direct';
  direct();
  const wrapped = () => 'wrapped';
  const wrapper = () => wrapped();
  wrapper();
  const rooted = () => 'rooted';
  createRoot(() => rooted());
  const owned = () => 'owned';
  runWithOwner(null, () => owned());
  const cleaned = () => 'cleaned';
  onCleanup(() => cleaned());
  const both = () => 'both';
  both();
  onCleanup(() => both());
  const memoed = () => 'memoed';
  createMemo(() => memoed());
  const lazy = () => 'lazy';
  createMemo(() => lazy(), undefined, { lazy: true });
  const effected = () => 'effected';
  createEffect(() => n(), () => effected());
  const rendered = () => 'rendered';
  createRenderEffect(() => n(), () => { /*apply*/ rendered(); });
  const timed = () => 'timed';
  setTimeout(() => timed());
  const handled = () => 'handled';
  const deep = () => 'deep';
  (() => (() => deep())())();
  const twice = () => 'twice';
  const one = () => twice();
  const two = () => one();
  two();
  function again(k) { return k ? again(k - 1) : 'again'; }
  again(2);
  const updated = () => 'updated';
  setN(() => updated());
  return <button onClick={() => handled()} />;
}
const late = () => 'late';
export const after = () => late();
const Row = () => 'row';
Row();
const e = <Row />;",
    );
    let when = |marker: &str| f.calls.runs(f.at(marker)).when;
    let caller = |marker: &str| matches!(when(marker), When::Unknown(Unrun::Caller(_)));
    for marker in ["'direct'", "'wrapped'", "'rooted'", "'owned'", "'again'"] {
        assert_eq!(when(marker), When::Now, "{marker}");
    }
    for marker in [
        "'cleaned'",
        "'both'",
        "'memoed'",
        "'lazy'",
        "'effected'",
        "'rendered'",
        "'timed'",
        "'handled'",
        "'late'",
    ] {
        assert!(caller(marker), "{marker}: {:?}", when(marker));
    }
    // One step only: a caller two functions away is not followed (declined, not wrong).
    assert!(caller("'deep'"), "{:?}", when("'deep'"));
    assert!(caller("'twice'"), "{:?}", when("'twice'"));
    // A setter given a function runs it now, or not at all; what that function calls is one
    // step from the holder.
    assert_eq!(when("'updated'"), When::Now);
    assert_eq!(when("/*apply*/"), When::Scheduled(Scheduled::RenderEffect));
    // A tag and a direct call: two kinds of sites.
    assert_eq!(when("'row'"), When::Unknown(Unrun::Mixed));
}

#[test]
fn the_solid_component_table() {
    use solid_semantic::calls::{ReadIn, SolidComponent};
    let trusted: Vec<&str> = [
        "Show",
        "Switch",
        "Match",
        "For",
        "Repeat",
        "Errored",
        "Loading",
        "Reveal",
        "Dynamic",
        "Portal",
        "NoHydration",
        "Hydration",
    ]
    .into_iter()
    .filter(|name| SolidComponent::named(name).unwrap().trusted(false))
    .collect();
    assert_eq!(trusted, ["Show", "Switch"]);
    assert!(SolidComponent::Match.trusted(true));
    assert!(!SolidComponent::For.trusted(true));
    assert_eq!(SolidComponent::For.reads("each"), Some(ReadIn::Lazy));
    assert_eq!(SolidComponent::For.reads("keyed"), Some(ReadIn::Setup));
    assert_eq!(SolidComponent::Show.reads("keyed"), Some(ReadIn::Setup));
    assert_eq!(SolidComponent::Show.reads("when"), Some(ReadIn::OwnMemo));
    assert_eq!(
        SolidComponent::Match.reads("children"),
        Some(ReadIn::PassedOn)
    );
    // A boundary reads its fallback when created if its children throw or are pending then.
    assert_eq!(
        SolidComponent::Loading.reads("fallback"),
        Some(ReadIn::Eager)
    );
    assert_eq!(
        SolidComponent::Errored.reads("fallback"),
        Some(ReadIn::Eager)
    );
    assert_eq!(SolidComponent::Reveal.reads("order"), Some(ReadIn::Eager));
    assert_eq!(
        SolidComponent::Dynamic.reads("component"),
        Some(ReadIn::Eager)
    );
    // A prop a component does not read by name: handed out with the rest, or never read.
    assert_eq!(
        SolidComponent::Dynamic.reads("title"),
        Some(ReadIn::PassedOn)
    );
    assert_eq!(SolidComponent::Match.reads("extra"), Some(ReadIn::PassedOn));
    assert_eq!(SolidComponent::Show.reads("title"), None);
    assert_eq!(SolidComponent::Reveal.reads("title"), None);
    // Every component's row lists `children` where it has any, and no prop twice.
    for name in [
        "Show", "Switch", "Match", "For", "Repeat", "Errored", "Loading", "Reveal",
    ] {
        let component = SolidComponent::named(name).unwrap();
        let props = component.props();
        assert!(props.iter().any(|(prop, _)| *prop == "children"), "{name}");
        for (index, (prop, read)) in props.iter().enumerate() {
            assert!(
                props[..index].iter().all(|(other, _)| other != prop),
                "{name}.{prop}"
            );
            assert_eq!(component.reads(prop), Some(*read));
        }
    }
    assert!(SolidComponent::Switch.reads_children_props());
    assert_eq!(
        SolidComponent::named("Show").map(SolidComponent::name),
        Some("Show")
    );
}

/// The Solid component each JSX element's tag renders (`Calls::component`), by the element's
/// tag text, in source order.
fn components(
    source: &str,
    host: Host,
) -> Vec<(String, Option<solid_semantic::calls::SolidComponent>)> {
    use oxc_ast_visit::{Visit, walk};
    struct Elements<'s>(&'s str, Vec<(String, oxc_syntax::node::NodeId)>);
    impl<'a> Visit<'a> for Elements<'_> {
        fn visit_jsx_element(&mut self, element: &oxc_ast::ast::JSXElement<'a>) {
            let name = oxc_span::GetSpan::span(&element.opening_element.name);
            self.1.push((
                self.0[name.start as usize..name.end as usize].to_owned(),
                element.node_id(),
            ));
            walk::walk_jsx_element(self, element);
        }
    }
    let source = format!("{source}\nexport {{}};");
    let allocator = Allocator::default();
    let document = Document::new(&source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, host);
    let mut elements = Elements(&source, Vec::new());
    elements.visit_program(&module.program);
    elements
        .1
        .into_iter()
        .map(|(tag, node)| (tag, calls.component(node)))
        .collect()
}

/// sol-pr28-r2: `solid-js` (every 2.0.4 build, client and server) exports no `Dynamic` and no
/// `Portal`: they are the renderer's (`@solidjs/web`, which exports every component).
#[test]
fn renderer_components_are_not_solid_js_exports() {
    use solid_semantic::calls::SolidComponent::*;
    let found = components(
        r#"import * as S from "solid-js";
import * as W from "@solidjs/web";
import { Portal, Dynamic as D } from "solid-js";
import { Portal as P, Dynamic, Errored } from "@solidjs/web";
export const v = [<S.Portal />, <S.Dynamic />, <Portal />, <D />, <S.For />, <S.Errored />,
  <W.Portal />, <W.Dynamic />, <P />, <Dynamic />, <Errored />, <W.Errored />];"#,
        Host::SOLID,
    );
    let found: Vec<_> = found.into_iter().map(|(_, component)| component).collect();
    assert_eq!(
        found,
        [
            None,
            None,
            None,
            None,
            Some(For),
            Some(Errored),
            Some(Portal),
            Some(Dynamic),
            Some(Portal),
            Some(Dynamic),
            Some(Errored),
            Some(Errored),
        ]
    );
}

/// sol-pr28-r2 P1 and P2 (aliases): the host of a bundler's alias list, read once.
#[test]
fn bundler_aliases_decide_the_host() {
    use solid_semantic::calls::Unproven;
    use solid_semantic::host::{Alias, Unbounded};
    let text = |find: &str| Alias::Text {
        find: find.to_owned(),
        replacement: "/elsewhere".to_owned(),
    };
    let regex = |source: &str, flags: &str| Alias::Regex {
        source: source.to_owned(),
        flags: flags.to_owned(),
    };
    // No bundler: the premise alone, and no stylesheet convention.
    assert_eq!(Host::of_bundler(None), Host::SOLID);
    // A bundler with nothing that touches Solid: Vite's own regular expressions included.
    let vite = [
        regex(r"^\/?@vite\/env", ""),
        regex(r"^\/?@vite\/client", ""),
    ];
    assert_eq!(Host::of_bundler(Some(&[])), Host::SOLID.bundled(true));
    assert_eq!(Host::of_bundler(Some(&vite)), Host::SOLID.bundled(true));
    assert_eq!(
        vite[0].prefixes().unwrap(),
        ["@vite/env".to_owned(), "/@vite/env".to_owned()]
    );
    let mut usual = vite.to_vec();
    usual.extend([
        text("~"),
        text("@"),
        regex(r"^@\/", ""),
        regex(r"^~\/(.*)$", ""),
    ]);
    assert_eq!(Host::of_bundler(Some(&usual)), Host::SOLID.bundled(true));
    // #86: a plugin's hook the host can ask its resolver about reads as keeping Solid's
    // packages in place: Solid's identity stands, but the bundler is no longer described
    // (stylesheets are not closed); the same hook opaque proves nothing.
    let mut hooked = usual.clone();
    hooked.push(Alias::OpaqueSolidAsk);
    assert_eq!(Host::of_bundler(Some(&hooked)), Host::SOLID);
    assert_eq!(Alias::OpaqueSolidAsk.prefixes(), Err(Unbounded::NoLiteral));
    hooked.push(Alias::Opaque);
    let opaque = Host::of_bundler(Some(&hooked));
    assert_eq!(opaque.unproven, Some(Unproven::OpaqueAlias));
    assert!(!opaque.resolves("solid-js"));
    // One the host can still ask about reads as kept; `solid_unasked` is what holds if the
    // host's resolver says no.
    let ask = [text("~"), Alias::OpaqueSolidAsk];
    assert_eq!(Host::of_bundler(Some(&ask)), Host::SOLID);
    let render = solid_semantic::host::RenderConfig {
        aliases: solid_semantic::host::Known::Known(ask.to_vec()),
        ..solid_semantic::host::RenderConfig::UNKNOWN
    };
    let unasked = render.solid_unasked().expect("an entry to ask about");
    assert_eq!(
        Host::of_bundler(unasked.aliases.known().map(Vec::as_slice)).unproven,
        Some(Unproven::OpaqueAlias)
    );
    assert!(unasked.solid_unasked().is_none());
    // A Solid alias before it is not lifted by it.
    let aliased = [text("solid-js"), Alias::OpaqueSolidAsk];
    assert_eq!(
        Host::of_bundler(Some(&aliased)).unproven,
        Some(Unproven::Alias)
    );
    // What a regular expression is read as.
    for (source, flags, expected) in [
        ("^abc", "", Ok(vec!["abc"])),
        (r"^a\.b\-c\/d", "", Ok(vec!["a.b-c/d"])),
        ("^ab?c", "", Ok(vec!["ac", "abc"])),
        ("^ab??c", "", Ok(vec!["ac", "abc"])),
        ("^abc*", "", Ok(vec!["ab"])),
        ("^abc+d", "", Ok(vec!["ab"])),
        ("^abc{2}", "", Ok(vec!["ab"])),
        ("^ab(c|d)", "", Err(Unbounded::Alternation)),
        ("^ab[c|d]", "", Err(Unbounded::Alternation)),
        ("^ab(?:cd)?", "", Ok(vec!["ab"])),
        ("^ab.c", "", Ok(vec!["ab"])),
        (r"^ab\d", "", Ok(vec!["ab"])),
        (r"^ab\x41", "", Ok(vec!["ab"])),
        ("^ab$", "", Ok(vec!["ab"])),
        ("abc", "", Err(Unbounded::Unanchored)),
        ("", "", Err(Unbounded::Unanchored)),
        ("^", "", Err(Unbounded::NoLiteral)),
        ("^a?", "", Err(Unbounded::NoLiteral)),
        ("^a*b", "", Err(Unbounded::NoLiteral)),
        ("^.*", "", Err(Unbounded::NoLiteral)),
        (r"^\w", "", Err(Unbounded::NoLiteral)),
        ("^(a)", "", Err(Unbounded::NoLiteral)),
        ("^abc", "i", Err(Unbounded::Flags)),
        ("^abc", "m", Err(Unbounded::Flags)),
        ("^abc", "gy", Err(Unbounded::Flags)),
        ("^a?b?c?d?e", "", Err(Unbounded::TooManySpellings)),
    ] {
        let expected: Result<Vec<String>, Unbounded> =
            expected.map(|prefixes| prefixes.into_iter().map(str::to_owned).collect());
        assert_eq!(
            regex(source, flags).prefixes(),
            expected,
            "/{source}/{flags}"
        );
    }
    // What unproves Solid, with its reason; an opaque entry also leaves stylesheets open.
    for (alias, why, bundled) in [
        (text("solid-js"), Unproven::Alias, true),
        (text("./core"), Unproven::Alias, true),
        (text("/@vite/x"), Unproven::Alias, true),
        (text("@solidjs"), Unproven::Alias, true),
        (text("solid-js/internal"), Unproven::Alias, true),
        (text(""), Unproven::Alias, true),
        (regex("^@", ""), Unproven::Alias, true),
        (regex("^solid", ""), Unproven::Alias, true),
        (regex("^solid-js$", ""), Unproven::Alias, true),
        (regex("^@solidjs", ""), Unproven::Alias, true),
        (regex("^s?olid", ""), Unproven::Alias, true),
        (regex(r"^\/?node_modules", ""), Unproven::Alias, true),
        (regex(r"^\.", ""), Unproven::Alias, true),
        (
            regex("solid", ""),
            Unproven::Regex(Unbounded::Unanchored),
            true,
        ),
        (regex("^x", "i"), Unproven::Regex(Unbounded::Flags), true),
        (
            regex("^x|solid-js", ""),
            Unproven::Regex(Unbounded::Alternation),
            true,
        ),
        (Alias::Opaque, Unproven::OpaqueAlias, false),
    ] {
        for aliases in [
            vec![alias.clone()],
            vec![vite[0].clone(), text("~"), alias.clone()],
            vec![alias.clone(), vite[1].clone(), text("~")],
        ] {
            let host = Host::of_bundler(Some(&aliases));
            assert!(
                !host.resolves("solid-js") && !host.resolves("@solidjs/web"),
                "{alias:?}"
            );
            assert_eq!(host.unproven, Some(why), "{alias:?}");
            assert_eq!(host.bundled, bundled, "{alias:?}");
        }
    }
}

#[test]
fn components_by_import_alias_and_namespace() {
    use solid_semantic::calls::SolidComponent::*;
    let found = components(
        r#"import { For, Show as When, Match } from "solid-js";
import * as S from "@solidjs/web";
import type { Switch } from "solid-js";
import { Repeat } from "@solidjs/signals";
import { Errored } from "./errored";
const List = For;
function f(For: any) { return <For />; }
export const v = [<For />, <When />, <Match />, <S.Show />, <S.Nope />, <Switch />, <Repeat />,
  <Errored />, <List />, <Loading />, f];"#,
        Host::SOLID,
    );
    assert_eq!(
        found,
        [
            ("For".to_owned(), None), // the parameter
            ("For".to_owned(), Some(For)),
            ("When".to_owned(), Some(Show)),
            ("Match".to_owned(), Some(Match)),
            ("S.Show".to_owned(), Some(Show)),
            ("S.Nope".to_owned(), None),
            ("Switch".to_owned(), None), // type-only
            ("Repeat".to_owned(), None), // `@solidjs/signals` exports no component
            ("Errored".to_owned(), None),
            ("List".to_owned(), None),    // a local alias
            ("Loading".to_owned(), None), // unbound: the configured runtime's
        ]
    );
    // A host that does not attest Solid, an alias touching it, an opaque module: nothing proven.
    let source = "import { For } from \"solid-js\";\nexport const v = <For />;";
    assert_eq!(components(source, Host::UNKNOWN)[0].1, None);
    assert_eq!(
        components(source, Host::SOLID.aliased(["solid-js"]))[0].1,
        None
    );
    assert_eq!(components(source, Host::SOLID.regex_aliased())[0].1, None);
    assert_eq!(
        components(&format!("{source}\neval(\"\");"), Host::SOLID)[0].1,
        None
    );
}

// ---- Escaped sources ---------------------------------------------------------------------------

/// The names of the sources `Calls::escaped_sources` lists for `source`, sorted.
fn escaped(source: &str) -> Vec<String> {
    let facts = facts(source);
    let mut names: Vec<String> = facts
        .calls
        .escaped_sources(&facts.scoping)
        .into_iter()
        .map(|symbol| facts.scoping.symbol_name(symbol).to_owned())
        .collect();
    names.sort();
    names
}

const ESCAPE_PRELUDE: &str = "import { createSignal, createMemo, createStore } from 'solid-js';\nimport { register } from './api';\nconst [s, setS] = createSignal(1);\nconst [t, setT] = createSignal(1);\nconst [st, setSt] = createStore({ v: 1 });\nsetS(2); setT(2); setSt('v', 2);\n";

#[test]
fn escaped_sources_leave_the_module() {
    let cases: &[(&str, &[&str])] = &[
        // Nothing handed out: calls of accessors, member reads, values passed on, a native
        // handler, an inserted child, a computation's own function.
        (
            "log(s(), 'x' + st.v, -st.v); const m = createMemo(() => s() + t() + `${st.v}`); const el = <p onClick={() => s()}>{() => t()}</p>;",
            &[],
        ),
        // A store's member passed on, not consumed by a conversion: it may be a nested proxy.
        ("register(st.list);", &["st"]),
        ("log(st.v);", &["st"]),
        ("const l = st.list;", &["st"]),
        ("tag`${st.list}`;", &["st"]),
        // Into a local component's props: the store escapes when the component passes a member
        // of its props on (not when it only consumes one), or its props escape.
        (
            "function Pass(p) { register(p.list); return <i />; } const el = <Pass list={st.list} />;",
            &["st"],
        ),
        (
            "function Pass(p) { register(p.list); return <i />; } const el = <Pass list={st} />;",
            &["st"],
        ),
        (
            "function Use(p) { return <i>{'n' + p.list.length}</i>; } const el = <Use list={st.list} />;",
            &[],
        ),
        (
            "function Pass(p) { return <Imp x={p.list} />; } const el = <Pass list={st.list} />;",
            &["p", "st"],
        ),
        (
            "function A(p) { return <B list={p.list} />; } function B(q) { register(q.list); return <i />; } const el = <A list={st.list} />;",
            &["st"],
        ),
        // A prop's member passed on stays the props' value, not the props.
        (
            "export function C(props) { fetch(props.url); return <i />; } const el = <C />;",
            &[],
        ),
        // Passed, stored, returned, exported.
        ("register(s);", &["s"]),
        ("const o = { st };", &["st"]),
        ("export const get = () => t();", &["t"]),
        ("register(() => s());", &["s"]),
        // Through a function a handed-out one calls.
        ("const read = () => t(); register(() => read());", &["t"]),
        // A getter in an object literal (a member: it escapes).
        ("register({ get v() { return s(); } });", &["s"]),
        // A component's props: an unknown receiver's getter escapes; a local receiver's only
        // when its own props escape.
        ("const el = <Child v={s()} />;", &["s"]),
        (
            "function Keep(p) { return <i>{p.v}</i>; } const el = <Keep v={s()} />;",
            &[],
        ),
        (
            "function Hand(p) { register(() => p.v); return <i />; } const el = <Hand v={s()} />;",
            &["p", "s"],
        ),
        // A component's own source, read in its own body: run again, it declares a new one.
        (
            "export function C(props) { const [u, setU] = createSignal(1); setU(2); log(u(), props.a); return <i />; } const el = <C />;",
            &[],
        ),
    ];
    for (body, expected) in cases {
        assert_eq!(
            escaped(&format!("{ESCAPE_PRELUDE}{body}")),
            *expected,
            "{body}"
        );
    }
}

/// `Use` is kept for every value use of every binding: its size is pinned so that growth is a
/// deliberate choice (opus-pr12-escaped F4).
#[test]
fn use_size_is_pinned() {
    assert_eq!(std::mem::size_of::<solid_semantic::calls::Use>(), 40);
}

// ---- How a function is used (`Calls::function_use`) -------------------------------------------

impl Facts {
    /// The use of the function whose header holds the first `marker` (`function Row`), or else
    /// of the first function literal written after it (`item:`, `Row =`).
    fn used(&self, marker: &str) -> solid_semantic::FunctionUse {
        let at = self
            .source
            .find(marker)
            .unwrap_or_else(|| panic!("no {marker}")) as u32;
        let holding = self.calls.enclosing(at + marker.len() as u32);
        let id = if holding != FnId::MODULE && self.calls.get(holding).span.start <= at {
            holding
        } else {
            self.calls
                .ids()
                .find(|&id| self.calls.get(id).span.start >= at)
                .unwrap_or_else(|| panic!("no function after {marker}"))
        };
        let node = self.calls.get(id).node.expect("a function");
        self.calls.function_use(node)
    }
}

/// Which use each position is, and the component decision it gives.
#[test]
fn function_uses() {
    let rendered = |source: &str, marker: &str| facts(source).used(marker).rendered;
    let primitive = |source: &str, marker: &str| facts(source).used(marker).primitive_calls_only();
    let solid = "import { For, Repeat, mapArray, createComponent } from 'solid-js';\nimport { Dynamic } from '@solidjs/web';\n";
    // Rendered: a tag naming its binding, a member tag of a followed object, `<Dynamic
    // component>`, `createComponent`.
    for (source, marker) in [
        (
            "const row = (p) => <i />;\nconst App = () => <Row />;\nconst Row = row;\n<row />;",
            "const row =",
        ),
        (
            "function Row(p) { return <i />; }\n<Row />;\nwrap(Row);",
            "Row",
        ),
        (
            "const rows = { item: (p) => <i /> };\n<rows.item />;",
            "item:",
        ),
        (
            "const icons = { close: (p) => <i /> };\n<Dynamic component={icons.close} />;",
            "close:",
        ),
        (
            "const close = (p) => <i />;\n<Dynamic component={close} />;",
            "close =",
        ),
        (
            "const row = (p) => <i />;\ncreateComponent(row, {});",
            "row =",
        ),
    ] {
        let source = format!("{solid}{source}");
        if marker == "const row =" {
            // An alias's tag is not the binding's own: not proven.
            assert!(!rendered(&source, marker), "{source}");
        } else {
            assert!(rendered(&source, marker), "{source}");
            assert!(!primitive(&source, marker), "{source}");
        }
    }
    // Every use a direct call with primitive arguments: what `no-destructure` reads.
    for (source, marker) in [
        (
            "function Row(p) { return <i />; }\nRow({ a: 1, b: 'x', c: null });\nRow();\nRow('s', 2, null, `t`);",
            "Row",
        ),
        (
            "const rows = { item: (p) => <i /> };\nrows.item({ a: 1 });",
            "item:",
        ),
        (
            "function Row(p) { return <i />; }\nRow({ a: 1 });\ntypeof Row;",
            "Row",
        ),
    ] {
        let source = format!("{solid}{source}");
        assert!(primitive(&source, marker), "{source}");
        assert!(!rendered(&source, marker), "{source}");
    }
    // Rows prove nothing (opus-pr116 B1): a `<For>` or `mapArray` row runs once, untracked.
    for (source, marker) in [
        (
            "function Row(p) { return <i />; }\nxs.map(Row);\nys().map(Row);",
            "Row",
        ),
        (
            "const Row = (p) => <i />;\n<For each={xs}>{Row}</For>;\n<Repeat count={2}>{Row}</Repeat>;",
            "Row =",
        ),
        ("const Row = (p) => <i />;\nmapArray(xs, Row);", "Row ="),
        (
            "const forms = { Compiled: (p) => <i />, title: 'x' };\n<For each={xs}>{forms.Compiled}</For>;\nif (forms.title) go();",
            "Compiled:",
        ),
        // Arguments that are not primitive (opus-pr116 B2): a call, a nested object, a variable,
        // a method.
        ("function Row(p) { return <i />; }\nRow({ a: x() });", "Row"),
        (
            "function Row(p) { return <i />; }\nRow({ a: { b: 1 } });",
            "Row",
        ),
        (
            "function Row(p) { return <i />; }\nRow({ p: props });",
            "Row",
        ),
        ("function Row(p) { return <i />; }\nRow({ m() {} });", "Row"),
    ] {
        let source = format!("{solid}{source}");
        assert!(!primitive(&source, marker), "{source}");
        assert!(!rendered(&source, marker), "{source}");
    }
    // Undecided: the shape rule keeps deciding.
    for (source, marker) in [
        // Unused, exported, passed on, aliased, stored, written.
        ("function Row(p) { return <i />; }", "Row"),
        ("export function Row(p) { return <i />; }\nRow({});", "Row"),
        (
            "function Row(p) { return <i />; }\nRow({});\nwrap(Row);",
            "Row",
        ),
        (
            "function Row(p) { return <i />; }\nconst Alias = Row;\nAlias({});",
            "Row",
        ),
        (
            "function Row(p) { return <i />; }\nconst o = { Row };\nRow({});",
            "Row",
        ),
        // Arguments that are not fresh: a getter, a spread, a variable, `__proto__`.
        (
            "function Row(p) { return <i />; }\nRow({ get a() { return s(); } });",
            "Row",
        ),
        (
            "function Row(p) { return <i />; }\nRow({ ...props });",
            "Row",
        ),
        ("function Row(p) { return <i />; }\nRow(props);", "Row"),
        ("function Row(p) { return <i />; }\nRow(...args);", "Row"),
        (
            "function Row(p) { return <i />; }\nRow({ __proto__: base });",
            "Row",
        ),
        ("function Row(p) { return <i />; }\nnew Row({});", "Row"),
        // A `.map` argument that is not the callback; `new`.
        ("function Row(p) { return <i />; }\nxs.map(f, Row);", "Row"),
        // `<For>` and `<Dynamic>` not proven Solid's.
        (
            "const Row = (p) => <i />;\n<Each each={xs}>{Row}</Each>;",
            "Row =",
        ),
        // Objects: passed whole, written, spread, a method, a computed key, a repeated key, an
        // export, a deeper chain, a member passed elsewhere.
        (
            "const rows = { item: (p) => <i /> };\n<rows.item />;\nuse(rows);",
            "item:",
        ),
        (
            "const rows = { item: (p) => <i /> };\n<rows.item />;\nrows.item = f;",
            "item:",
        ),
        (
            "const rows = { ...base, item: (p) => <i /> };\n<rows.item />;",
            "item:",
        ),
        (
            "const rows = { item: (p) => <i />, m() {} };\n<rows.item />;",
            "item:",
        ),
        (
            "const rows = { item: (p) => <i />, [k]: 1 };\n<rows.item />;",
            "item:",
        ),
        (
            "const rows = { item: (p) => <i />, item: (p) => <b /> };\n<rows.item />;",
            "item:",
        ),
        (
            "export const rows = { item: (p) => <i /> };\n<rows.item />;",
            "item:",
        ),
        (
            "const rows = { item: (p) => <i /> };\n<rows.item.x />;",
            "item:",
        ),
        (
            "const rows = { item: (p) => <i /> };\nwrap(rows.item);",
            "item:",
        ),
        (
            "let rows = { item: (p) => <i /> };\n<rows.item />;",
            "item:",
        ),
    ] {
        let source = format!("{solid}{source}");
        assert!(!primitive(&source, marker), "{source}");
        assert!(!rendered(&source, marker), "{source}");
    }
    // An opaque module decides nothing, not even a tag (and calls nothing primitive-only);
    // `Dynamic` from `solid-js` is `undefined`.
    assert!(!primitive(
        &format!("{solid}function Row(p) {{ return <i />; }}\nRow({{ a: 1 }});\neval('');"),
        "Row"
    ));
    assert!(!rendered(
        &format!("{solid}function Row(p) {{ return <i />; }}\n<Row />;\neval('');"),
        "Row"
    ));
    assert!(!rendered(
        "import { Dynamic } from 'solid-js';\nconst c = (p) => <i />;\n<Dynamic component={c} />;",
        "c ="
    ));
    // Under another JSX transform (a pragma), no tag is proven Solid's.
    assert!(!rendered(
        "/** @jsx h */\nconst rows = { item: (p) => <i /> };\n<rows.item />;",
        "item:"
    ));
}

/// The use classification is linear: n functions under one object's keys, each rendered and
/// called by key; one key repeated n times; one function called and mapped n times. Counted
/// work (`solid_kernel::work`), never timed.
#[test]
fn function_uses_are_linear() {
    for (name, shape) in [
        (
            "object keys",
            (|n: usize| {
                let keys: String = (0..n).map(|i| format!("k{i}: (p) => <i />, ")).collect();
                let tags: String = (0..n)
                    .map(|i| format!("<rows.k{i} />;\nrows.k{i}({{}});\n"))
                    .collect();
                format!("const rows = {{ {keys} }};\n{tags}")
            }) as fn(usize) -> String,
        ),
        ("repeated key", |n: usize| {
            let keys: String = (0..n).map(|_| "k: (p) => <i />, ").collect();
            let tags: String = (0..n).map(|_| "<rows.k />;\n").collect();
            format!("const rows = {{ {keys} }};\n{tags}")
        }),
        ("calls and rows", |n: usize| {
            let uses: String = (0..n)
                .map(|i| format!("Row({{ v: {i} }});\nxs.map(Row);\n"))
                .collect();
            format!("function Row(p) {{ return <i />; }}\n{uses}")
        }),
    ] {
        scaling::assert_linear(
            &format!("Calls::function_use, {name}"),
            2_000,
            |n| parsed(format!("{}\nexport {{}};", shape(n))),
            |module| {
                Calls::find(
                    module.program,
                    &module.scoping,
                    &module.imports,
                    Host::SOLID,
                )
            },
        );
    }
}

// ---- Plain signals nothing writes (#160, #162, #166) ---------------------------------------------

/// `Never::Inert` (`Calls::never`): a plain `createSignal` (given a value, never a function)
/// whose setter has uses, none of which can run and write another value. `Calls::changes` keeps
/// `main`'s answer for it (a setter with a use: `Shown`), so every reader but the few that ask
/// `never` of a lone read stays as on `main` (#166 round 4). Answered as `(shown, never)`.
#[test]
fn a_plain_signal_is_inert_only_when_no_write_can_run() {
    let answer = |source: &str| {
        let f = facts(&format!(
            "import {{ createSignal, createStore, createOptimistic, createOptimisticStore }} from 'solid-js';\n{source}"
        ));
        let s = f.symbol("s");
        let changes = f.calls.changes(s);
        // A setter with a use is the only write a signal or a store shows.
        if let Changes::Shown(writer) = changes {
            assert!(matches!(writer, Writer::Setter(_)), "{source}");
        }
        (matches!(changes, Changes::Shown(_)), f.calls.never(s))
    };
    for source in [
        // Used only in a function nothing runs: a declaration, an arrow in a `const`, a chain
        // of them, a timer or a handler set up only there, a function written in one.
        "const [s, set] = createSignal(false);\nfunction never() { set(true); }",
        "const [s, set] = createSignal(false);\nconst never = () => set(true);",
        "const [s, set] = createSignal(false);\nfunction a() { set(true); }\nfunction b() { a(); }",
        "const [s, set] = createSignal(false);\nfunction a() { set(true); }\nfunction b() { a(); }\nfunction c() { b(); c(); }",
        "const [s, set] = createSignal(false);\nfunction never() { setTimeout(() => set(true)); }",
        "const [s, set] = createSignal(false);\nfunction never() { function inner() { set(true); } inner(); }",
        "function A() { const [s, set] = createSignal(false); function w() { set(true); } }",
        "const [s, set] = createSignal(false, { equals: false });\nfunction never() { set(false); }",
        "const [s, set] = createSignal();\nfunction never() { set(1); }",
        // Only ever the initial literal, by a direct call.
        "const [s, set] = createSignal(false);\nset(false);\nsetTimeout(() => set(false));",
        "const [s, set] = createSignal('a');\nexport const reset = () => set('a');",
        "const [s, set] = createSignal(1);\nset(1);",
        "const [s, set] = createSignal(null);\nset(null);",
        // Both at once.
        "const [s, set] = createSignal(false);\nfunction never() { set(true); }\nset(false);",
    ] {
        assert_eq!(answer(source), (true, Some(Never::Inert)), "{source}");
    }
    // `main`'s answer, unchanged (not shown to change), now a proof: no setter, a setter
    // nothing names.
    for source in [
        "const [s] = createSignal(false);",
        "const [s, set] = createSignal(false);",
    ] {
        assert_eq!(answer(source), (false, Some(Never::Setterless)), "{source}");
    }
    for source in [
        // A write of another value that runs: at the top level, in a timer, in a function
        // a timer or a run function calls, in a handler, in a component.
        "const [s, set] = createSignal(false);\nset(true);",
        "const [s, set] = createSignal(false);\nsetTimeout(() => set(true));",
        "const [s, set] = createSignal(false);\nfunction a() { set(true); }\nfunction b() { a(); }\nsetTimeout(() => b());",
        "const [s, set] = createSignal(false);\nfunction a() { set(true); }\na();",
        "const [s, set] = createSignal(false);\nexport const B = () => <button onClick={() => set(true)} />;",
        "const [s, set] = createSignal(false);\nfunction C() { set(true); return null; }\nexport const App = () => <C />;",
        // Created in a function nothing runs: asked of a source that exists, so that function
        // ran, and what it runs may write.
        "function A() { const [s, set] = createSignal(false); return <i onClick={() => set(true)} />; }",
        "function A() { const [s, set] = createSignal(false); function w() { set(true); } w(); }",
        // A branch the constants never take is not ruled out (#173).
        "const DEBUG = false;\nconst [s, set] = createSignal(false);\nif (DEBUG) set(true);",
        // A function something may run: exported, passed on, a method, async.
        "const [s, set] = createSignal(false);\nexport function w() { set(true); }",
        "const [s, set] = createSignal(false);\nfunction w() { set(true); }\nregister(w);",
        "const [s, set] = createSignal(false);\nexport const o = { m() { set(true); } };",
        "const [s, set] = createSignal(false);\nasync function w() { set(true); }",
        // The setter itself passed on, exported, aliased, stored: not followed.
        "const [s, set] = createSignal(false);\nregister(set);",
        "const [s, set] = createSignal(false);\nexport { set };",
        "const [s, set] = createSignal(false);\nconst alias = set;",
        "const [s, set] = createSignal(false);\nexport const o = { set };",
        // Not the initial literal: another, other text, no argument, a function, a spread, a
        // second argument, `new`, a tagged template.
        "const [s, set] = createSignal(false);\nset(false);\nset(true);",
        "const [s, set] = createSignal(1);\nset(1.0);",
        "const [s, set] = createSignal(false);\nset();",
        "const [s, set] = createSignal(false);\nset(() => false);",
        "const [s, set] = createSignal(false);\nset(...[false]);",
        "const [s, set] = createSignal(false);\nset(false, 1);",
        "const [s, set] = createSignal(false);\nnew set(false);",
        "const [s, set] = createSignal(false);\nset`false`;",
        // The initial value is no lone literal (options: `equals: false` notifies on every
        // write), or the signal is not plain.
        "const [s, set] = createSignal(false, { equals: false });\nset(false);",
        "const [s, set] = createSignal(!0);\nset(true);",
        // #166 round 3, 1: a derived signal (a function given) changes with what its function
        // reads, whatever its setter does; an optimistic signal or a store is never narrowed.
        "const [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst [s, set] = createSignal(() => b() > 0);\nfunction never() { set(true); }",
        "const f = () => 0;\nconst [s, set] = createSignal(f);\nfunction never() { set(1); }",
        "const [s, set] = createOptimistic(false);\nfunction never() { set(true); }",
        "const [s, set] = createOptimistic(false);\nset(false);",
        "const [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst [s, set] = createOptimistic(() => b() > 0);\nfunction never() { set(true); }",
        "const [s, set] = createStore({ on: false });\nfunction never() { set((d) => { d.on = true; }); }",
        "const [s, set] = createStore({ on: false });\nset({ on: false });",
        "const [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst [s, set] = createStore((d) => { d.on = b() > 0; }, { on: false });\nfunction never() { set((d) => { d.on = true; }); }",
        "const [s, set] = createOptimisticStore({ on: false });\nfunction never() { set((d) => { d.on = true; }); }",
    ] {
        assert_eq!(answer(source), (true, None), "{source}");
    }
}

/// `Calls::changes`'s three answers (research 2.2): `Shown` with the write seen, `NotShown` with
/// why, `Never` with the proof. Only `Never` may grant; `NotShown` is the silent answer.
#[test]
fn changes_answers_shown_not_shown_or_never() {
    let at = |source: &str, text: &str| {
        let start = source.find(text).unwrap_or_else(|| panic!("no {text}")) as u32;
        oxc_span::Span::new(start, start + text.len() as u32)
    };
    let header = "import { createSignal, createMemo, createDeferred, createStore, createOptimistic, createProjection } from 'solid-js';\n";
    let answer = |body: &str, name: &str| {
        let source = format!("{header}{body}");
        let f = facts(&source);
        (
            source,
            f.calls.changes(f.symbol(name)),
            f.calls.never(f.symbol(name)),
        )
    };

    // Shown: a setter's first use, in the walk's order (a signal, an optimistic one, a store).
    for (body, first) in [
        (
            "const [s, set] = createSignal(0);\nfunction w() { set(1); }\nset(2);",
            "set(1)",
        ),
        (
            "const [s, set] = createOptimistic(0);\nregister(set);",
            "set);",
        ),
        (
            "const [s, set] = createStore({ a: 1 });\nexport { set };",
            "set }",
        ),
        ("const [s, set] = createSignal(() => 0);\nset(1);", "set(1)"),
    ] {
        let (source, changes, never) = answer(body, "s");
        let first = at(&source, first);
        assert_eq!(
            changes,
            Changes::Shown(Writer::Setter(oxc_span::Span::new(
                first.start,
                first.start + 3
            ))),
            "{body}"
        );
        assert_eq!(never, None, "{body}");
    }
    // Shown: a memo's certain read of a changing source, through a chain of memos.
    let body = "const [b, setB] = createSignal(0);\nsetB(1);\nconst m = createMemo(() => b() + 1);\nconst n = createMemo(() => m());";
    let (source, m, _) = answer(body, "m");
    let read = at(&source, "b() + 1");
    assert_eq!(
        m,
        Changes::Shown(Writer::Read(oxc_span::Span::new(
            read.start,
            read.start + 1
        )))
    );
    let (source, n, never) = answer(body, "n");
    let read = at(&source, "m())");
    assert_eq!(
        n,
        Changes::Shown(Writer::Read(oxc_span::Span::new(
            read.start,
            read.start + 1
        )))
    );
    assert_eq!(never, None);

    // Never: a plain signal whose setter nothing names.
    for body in [
        "const [s] = createSignal(0);",
        "const [s, set] = createSignal('a');",
        "const [s] = createSignal();",
        "const [s] = createSignal(0, { equals: false });",
        "function C() { const [s] = createSignal(0); return s(); }",
    ] {
        let (_, changes, never) = answer(body, "s");
        assert_eq!(changes, Changes::Never(Never::Setterless), "{body}");
        assert_eq!(never, Some(Never::Setterless), "{body}");
    }

    // NotShown: not proven either way, and why.
    for (body, name, why) in [
        // A derived signal, an optimistic one, a store, a projection: what their function or
        // the runtime writes is not followed.
        (
            "const [b, setB] = createSignal(0);\nsetB(1);\nconst [s] = createSignal(() => b());",
            "s",
            Unshown::Unwritten,
        ),
        (
            "const f = () => 0;\nconst [s] = createSignal(f);",
            "s",
            Unshown::Unwritten,
        ),
        ("const [s] = createOptimistic(0);", "s", Unshown::Unwritten),
        (
            "const [s, set] = createOptimistic(0);",
            "s",
            Unshown::Unwritten,
        ),
        (
            "const [s] = createStore({ a: 1 });",
            "s",
            Unshown::Unwritten,
        ),
        (
            "const s = createProjection((d) => { d.a = 1; }, { a: 0 });",
            "s",
            Unshown::Unwritten,
        ),
        // A memo no certain changing read is seen in: none, untracked, conditional, by name,
        // over a source not shown to change, a deferred value.
        ("const s = createMemo(() => true);", "s", Unshown::Unread),
        (
            "const [b, setB] = createSignal(0);\nsetB(1);\nconst s = createMemo(() => flag && b());",
            "s",
            Unshown::Unread,
        ),
        (
            "const [b, setB] = createSignal(0);\nsetB(1);\nconst f = () => b();\nconst s = createMemo(f);",
            "s",
            Unshown::Unread,
        ),
        (
            "const [b] = createSignal(0);\nconst s = createMemo(() => b());",
            "s",
            Unshown::Unread,
        ),
        (
            "const [b, setB] = createSignal(0);\nsetB(1);\nconst s = createDeferred(() => b());",
            "s",
            Unshown::Unread,
        ),
        // Not a source the module creates.
        ("import { s } from './x';", "s", Unshown::Untracked),
        ("const s = () => 0;", "s", Unshown::Untracked),
        (
            "function C(s) { return s.a; }\nexport const App = () => <C a={1} />;",
            "s",
            Unshown::Untracked,
        ),
    ] {
        let (_, changes, never) = answer(body, name);
        assert_eq!(changes, Changes::NotShown(why), "{body}");
        assert_eq!(never, None, "{body}");
    }

    // An opaque module shows and proves nothing.
    for body in [
        "const [s] = createSignal(0);\neval('');",
        "const [s, set] = createSignal(0);\nset(1);\neval('');",
    ] {
        let (_, changes, never) = answer(body, "s");
        assert_eq!(changes, Changes::NotShown(Unshown::Opaque), "{body}");
        assert_eq!(never, None, "{body}");
    }
}

/// #166 round 4: a narrowed signal changes for every reader but a lone read's: a memo that reads
/// it whenever it runs changes, as on `main` (#166 B1: `a() ? b() : 0` changes with `b`).
#[test]
fn a_narrowed_signal_still_changes_for_memos() {
    for guard in [
        "const [a, setA] = createSignal(true);\nfunction never() { setA(false); }",
        "const [a, setA] = createSignal(true);\nsetTimeout(() => setA(true));",
    ] {
        for body in [
            "() => a() ? b() : 0",
            "() => { if (!a()) return 0; return b(); }",
            "() => a() && b()",
            "() => a() || b()",
            "() => { a(); return false ? b() : 0; }",
        ] {
            let f = facts(&format!(
                "import {{ createSignal, createMemo }} from 'solid-js';\n{guard}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst n = createMemo({body});"
            ));
            assert_eq!(
                f.calls.never(f.symbol("a")),
                Some(Never::Inert),
                "{guard} {body}"
            );
            let shown = |name: &str| matches!(f.calls.changes(f.symbol(name)), Changes::Shown(_));
            assert!(shown("a"), "{guard} {body}");
            assert!(shown("n"), "{guard} {body}");
            assert_eq!(f.calls.never(f.symbol("n")), None, "{guard} {body}");
        }
    }
}

/// The narrowed signals (#166): many setters used only in functions nothing runs, and as many
/// written in functions a chain runs, are linear: `may_run` once, each setter's uses once.
/// Counted work (`solid_kernel::work`), never timed.
#[test]
fn what_is_narrowed_is_linear() {
    scaling::assert_linear(
        "Calls::never, many setters in functions run or not",
        1_000,
        |count| {
            let mut source = String::from("import { createSignal, createMemo } from 'solid-js';\n");
            for index in 0..count {
                source.push_str(&format!(
                    "const [s{index}, set{index}] = createSignal(false);\nfunction w{index}() {{ set{index}(true); }}\nconst [t{index}, put{index}] = createSignal(0);\nfunction r{index}() {{ put{index}(1); r{}(); }}\n",
                    index + 1
                ));
            }
            source.push_str(&format!("function r{count}() {{}}\nr0();\n"));
            source
        },
        |source| {
            let f = facts(source);
            assert!(matches!(f.calls.changes(f.symbol("s0")), Changes::Shown(_)));
            assert_eq!(f.calls.never(f.symbol("s0")), Some(Never::Inert));
            assert_eq!(f.calls.never(f.symbol("t0")), None);
        },
    );
}

/// The compiler's facts never ask what is narrowed: building them does not find it.
#[test]
fn what_is_narrowed_is_found_only_when_asked() {
    let source = |count: usize| {
        let mut source = String::from("import { createSignal } from 'solid-js';\n");
        for index in 0..count {
            source.push_str(&format!(
                "const [s{index}, set{index}] = createSignal(false);\nfunction w{index}() {{ set{index}(true); }}\n"
            ));
        }
        source
    };
    let f = facts(&source(200));
    // The work is done at the first question, and only then.
    // `Calls::changes` never asks it.
    let (cheap, changes) = solid_kernel::work::counted(|| f.calls.changes(f.symbol("s0")));
    assert!(matches!(changes, Changes::Shown(_)));
    assert!(cheap < 10, "{cheap}");
    let (first, s0) = solid_kernel::work::counted(|| f.calls.never(f.symbol("s0")));
    let (again, s1) = solid_kernel::work::counted(|| f.calls.never(f.symbol("s1")));
    assert_eq!((s0, s1), (Some(Never::Inert), Some(Never::Inert)));
    assert!(first > 200, "{first}");
    assert!(again < 10, "{again}");
}

// ---- Fact C4: when callbacks run (`Calls::when`) ---------------------------------------------

/// What `Calls::when` says of the function holding `marker`, beside what `Calls::runs` says
/// (C4 is opt-in: `Calls::runs` keeps its answer for every function).
fn when_and_runs(
    f: &Facts,
    marker: &str,
) -> (solid_semantic::calls::When, solid_semantic::calls::When) {
    let id = f.at(marker);
    (f.calls.when(id), f.calls.runs(id).when)
}

#[test]
fn c4_mapped_rows_and_branches() {
    use solid_semantic::calls::{Escape, Scheduled, SolidComponent, Unrun, When};
    let f = facts(
        "import { For, Repeat, Show, Switch, Match, mapArray, createSignal, createMemo } from 'solid-js';
const [list] = createSignal([1]);
export function App(props) {
  const m = mapArray(list, (x) => 'mapArray');
  createMemo(() => mapArray(list, (x) => 'inMemo'));
  mapArray(...[list, list], (x) => 'shifted');
  return <div>
    <For each={list()}>{(x) => 'for'}</For>
    <Repeat count={2}>{() => 'repeat'}</Repeat>
    <Show when={list()}>{(v) => 'show'}</Show>
    <Show when={list()} keyed>{(v) => 'keyed'}</Show>
    <Show when={list()}>{() => 'noParameter'}</Show>
    <Show when={list()}>{(v = 1) => 'defaulted'}</Show>
    <Show when={list()}>{(...v) => 'rest'}</Show>
    <Switch><Match when={list()}>{(v) => 'match'}</Match></Switch>
    <Switch><Match when={list()}>{() => 'matchNoParameter'}</Match></Switch>
    <span>{(<Match when={list()}>{(v) => 'stray'}</Match>)}</span>
    <For each={list()}> {(x) => 'spaced'}</For>
    <For each={list()} {...props}>{(x) => 'spread'}</For>
    <For each={list()} children={(x) => 'attribute'} />
    <For each={list()}>{async (x) => 'async'}</For>
    <For each={list()}>{function* (x) { 'generator'; }}</For>
    <For each={list()}>{(x) => 'two'}{(x) => 'children'}</For>
    <For each={list()}>
      {/* a comment */}
      {(x) => 'commented'}
    </For>
    <Box>{(x) => 'foreign'}</Box>
  </div>;
}",
    );
    for (marker, component) in [
        ("'mapArray'", SolidComponent::For),
        ("'inMemo'", SolidComponent::For),
        ("'for'", SolidComponent::For),
        ("'repeat'", SolidComponent::Repeat),
        ("'show'", SolidComponent::Show),
        ("'keyed'", SolidComponent::Show),
        ("'match'", SolidComponent::Match),
        ("'commented'", SolidComponent::For),
    ] {
        let (when, runs) = when_and_runs(&f, marker);
        assert_eq!(
            when,
            When::Scheduled(Scheduled::Mapped(component)),
            "{marker}"
        );
        assert!(
            matches!(runs, When::Unknown(Unrun::Escapes(_))),
            "{marker}: `runs` keeps its answer, {runs:?}"
        );
    }
    for marker in [
        "'shifted'",
        "'noParameter'",
        "'defaulted'",
        "'rest'",
        "'matchNoParameter'",
        "'stray'",
        "'spaced'",
        "'spread'",
        "'attribute'",
        "'async'",
        "'generator'",
        "'two'",
        "'children'",
        "'foreign'",
    ] {
        let (when, runs) = when_and_runs(&f, marker);
        assert_eq!(when, runs, "{marker}: not decided, `runs`' answer");
        assert!(matches!(when, When::Unknown(_)), "{marker}: {when:?}");
    }
    // A local `For`, `For` from elsewhere, an unresolved import: not Solid's.
    for source in [
        "const For = (props) => props.children;\nconst e = <For each={[1]}>{(x) => 'local'}</For>;",
        "import { For } from './for';\nconst e = <For each={[1]}>{(x) => 'local'}</For>;",
    ] {
        let f = facts(source);
        let (when, runs) = when_and_runs(&f, "'local'");
        assert_eq!(when, runs, "{source}");
    }
    let f = facts_in(
        "import { For } from 'solid-js';\nconst e = <For each={[1]}>{(x) => 'local'}</For>;",
        Host::UNKNOWN,
    );
    let (when, runs) = when_and_runs(&f, "'local'");
    assert_eq!(when, runs);
    // A row function also called by name is not only a row.
    let f = facts(
        "import { For } from 'solid-js';\nconst e = <For each={[1]}>{function row(x) { 'named'; return x ? row(0) : 1; }}</For>;",
    );
    let (when, _) = when_and_runs(&f, "'named'");
    assert!(matches!(when, When::Unknown(_)), "{when:?}");
    // The escape stays what it was.
    let f =
        facts("import { For } from 'solid-js';\nconst e = <For each={[1]}>{(x) => 'row'}</For>;");
    assert_eq!(f.calls.get(f.at("'row'")).escape, Some(Escape::Other));
}

#[test]
fn c4_array_callbacks_on_arrays_made_by_the_realm() {
    use solid_semantic::calls::{Escape, Unrun, When};
    let f = facts(
        "import { createSignal } from 'solid-js';
const [count] = createSignal(0);
export const shared = [1];
class MyArray extends Array { map(f) { setTimeout(f); return this; } }
export function App(props) {
  [1, 2].forEach(() => 'literal');
  Object.keys(props).map(() => 'keys');
  Array.from(props.items, () => 'from');
  [3, 1].sort((a, b) => (count(), 'sort'));
  [1].reduce(() => 'reduce', 0);
  [1].filter(() => true).map(() => 'chained');
  const xs = [1, 2];
  xs.map(() => 'const');
  const read = [1];
  read.length;
  read.map(() => 'withRead');
  const twice = [1, 2];
  twice.map(() => 'twice1');
  twice.filter(() => 'twice2');
  shared.map(() => 'exported');
  const passed = [1];
  register(passed);
  passed.map(() => 'passed');
  const patched = [1];
  patched.map = (f) => setTimeout(f);
  patched.map(() => 'patched');
  let reassignable = [1];
  reassignable.map(() => 'let');
  var hoisted = [1];
  hoisted.map(() => 'var');
  const sub = new MyArray();
  sub.map(() => 'subclass');
  MyArray.from([1], () => 'subFrom');
  const asserted = props.items as number[];
  asserted.map(() => 'asserted');
  (props.items as number[]).map(() => 'cast');
  const sometimes = props.on ? [1] : props.items;
  sometimes.map(() => 'paths');
  const named = () => 'named';
  [1].map(named);
  [2].map(named);
  [1].forEach(async () => 'async');
  [1]?.map(() => 'optional');
  [1].map?.(() => 'optionalCall');
  [1].map(...[() => 'spread']);
  [1].forEach(() => [2].forEach(() => 'nested'));
  [1].forEach((x) => 'first', props.self);
  const proto = [1];
  Object.setPrototypeOf(proto, MyArray.prototype);
  proto.map(() => 'prototype');
  const sorted = [2, 1];
  register(sorted.sort());
  sorted.map(() => 'returnedReceiver');
  return <ul onClick={() => [1].forEach(() => 'handler')}>{[1].map(() => 'jsx')}<Box items={[1].map(() => 'prop')} /></ul>;
}
function shadowed(Array) { Array.from([1], () => 'shadowed'); }",
    );
    for marker in [
        "'literal'",
        "'keys'",
        "'from'",
        "'sort'",
        "'reduce'",
        "'chained'",
        "'const'",
        "'withRead'",
        "'nested'",
        "'first'",
        "'handler'",
    ] {
        let (when, runs) = when_and_runs(&f, marker);
        assert_eq!(when, When::Now, "{marker}");
        assert_eq!(
            runs,
            When::Unknown(Unrun::Escapes(Escape::Passed)),
            "{marker}: `runs` keeps its answer"
        );
        assert!(f.calls.sites(f.at(marker)).is_empty(), "{marker}");
    }
    for marker in [
        "'twice1'",
        "'twice2'",
        "'exported'",
        "'passed'",
        "'patched'",
        "'let'",
        "'var'",
        "'subclass'",
        "'subFrom'",
        "'asserted'",
        "'cast'",
        "'paths'",
        "'named'",
        "'async'",
        "'optional'",
        "'optionalCall'",
        "'spread'",
        "'prototype'",
        "'returnedReceiver'",
        "'jsx'",
        "'prop'",
        "'shadowed'",
    ] {
        let (when, runs) = when_and_runs(&f, marker);
        assert_eq!(when, runs, "{marker}: not decided, `runs`' answer");
        assert_ne!(when, When::Now, "{marker}");
    }
    // An opaque module decides nothing.
    let f = facts("eval('');\n[1].forEach(() => 'opaque');");
    let (when, runs) = when_and_runs(&f, "'opaque'");
    assert_eq!(when, runs);
}

#[test]
fn c4_by_name_callbacks_used_nowhere_else() {
    use solid_semantic::calls::{Scheduled, When};
    let f = facts(
        "import { onCleanup } from 'solid-js';
export const shared = () => 'exported';
setTimeout(shared);
const outer = () => 'outer';
export function App() {
  const tick = () => 'tick';
  setTimeout(tick);
  const tidy = function () { 'tidy'; };
  onCleanup(tidy);
  const micro = () => 'micro';
  queueMicrotask(micro);
  const seen = () => 'seen';
  new ResizeObserver(seen);
  const repeated = () => 'repeated';
  setInterval(repeated, 10);
  const twice = () => 'twice';
  setTimeout(twice);
  twice();
  let later = () => 'let';
  onCleanup(later);
  let reassigned = () => 'reassigned';
  reassigned = () => 0;
  onCleanup(reassigned);
  function declared() { 'declared'; }
  setTimeout(declared);
  const aliased = () => 'aliased';
  const alias = aliased;
  setTimeout(alias);
  const second = () => 'second';
  setTimeout(() => 0, second);
  const registered = () => 'registered';
  register(registered);
  const asyncTimer = async () => 'asyncTimer';
  setTimeout(asyncTimer);
  setTimeout(outer);
  const nested = () => 'nested';
  const inner = () => setTimeout(nested);
  inner();
}
function shadow(setTimeout) { const t = () => 'shadow'; setTimeout(t); }",
    );
    for (marker, role) in [
        ("'tick'", Scheduled::Timer),
        ("'tidy'", Scheduled::Cleanup),
        ("'micro'", Scheduled::Microtask),
        ("'seen'", Scheduled::Observer),
        ("'repeated'", Scheduled::Timer),
        // As a literal written in place: the role, `async` or not.
        ("'asyncTimer'", Scheduled::Timer),
    ] {
        let (when, runs) = when_and_runs(&f, marker);
        assert_eq!(when, When::Scheduled(role), "{marker}");
        assert!(matches!(runs, When::Unknown(_)), "{marker}: {runs:?}");
    }
    for marker in [
        "'exported'",
        "'outer'",
        "'twice'",
        "'let'",
        "'reassigned'",
        "'declared'",
        "'aliased'",
        "'second'",
        "'registered'",
        "'nested'",
        "'shadow'",
    ] {
        let (when, runs) = when_and_runs(&f, marker);
        assert_eq!(when, runs, "{marker}: not decided, `runs`' answer");
    }
}

/// `Calls::when` decides every candidate on its first question: the same answers whichever
/// function is asked first.
#[test]
fn c4_answers_do_not_depend_on_the_order_of_questions() {
    let source = "import { For, onCleanup } from 'solid-js';
export function App() {
  [1].forEach(() => 'array');
  const tidy = () => 'tidy';
  onCleanup(tidy);
  return <div><For each={[1]}>{(x) => 'row'}</For></div>;
}";
    let markers = ["'array'", "'tidy'", "'row'"];
    let forward = facts(source);
    let forward: Vec<_> = markers
        .iter()
        .map(|marker| forward.calls.when(forward.at(marker)))
        .collect();
    let backward = facts(source);
    let mut reversed: Vec<_> = markers
        .iter()
        .rev()
        .map(|marker| backward.calls.when(backward.at(marker)))
        .collect();
    reversed.reverse();
    assert_eq!(forward, reversed);
}

/// The one shape that could cost more than its candidates: many array callbacks on one binding
/// with many uses (each binding's uses are read once).
#[test]
fn c4_array_receivers_are_linear() {
    scaling::assert_linear(
        "Calls::when, array callbacks on one binding",
        500,
        |n| {
            let mut source = String::from("export function App() {\n  const xs = [1];\n");
            for _ in 0..n {
                source.push_str("  xs.length;\n");
            }
            for _ in 0..n {
                source.push_str("  xs.map(() => 1);\n");
            }
            source.push_str("}\n");
            parsed(source)
        },
        |module| {
            let calls = Calls::find(
                module.program,
                &module.scoping,
                &module.imports,
                Host::SOLID,
            );
            calls
                .ids()
                .filter(|&id| calls.when(id) == solid_semantic::calls::When::Now)
                .count()
        },
    );
}

/// A method chain whose every link takes a callback: each link's receiver is judged once
/// (`Origins::dense_array_memo`), not re-walked down the chain at every call (the scaling
/// gate's `check siblings/mapped-filter-chain@show-callback`).
#[test]
fn c4_array_chains_are_linear() {
    scaling::assert_linear(
        "Calls::when, a chain of array callbacks",
        // Short chains: a debug build's parser and walks recurse once per link.
        64,
        |n| {
            let mut source = String::from("export function App() {\n  return [1]");
            for _ in 0..n {
                source.push_str(".filter(() => 1)");
            }
            source.push_str(";\n}\n");
            parsed(source)
        },
        |module| {
            let calls = Calls::find(
                module.program,
                &module.scoping,
                &module.imports,
                Host::SOLID,
            );
            calls
                .ids()
                .filter(|&id| calls.when(id) == solid_semantic::calls::When::Now)
                .count()
        },
    );
}
