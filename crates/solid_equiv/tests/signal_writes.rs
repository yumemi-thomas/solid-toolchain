//! Whether a plain signal nothing writes is answered so (`solid_semantic::Calls::never`,
//! `Never::Inert`: its setter has uses, none of which can run and write another value) against
//! Solid 2.0.4, through
//! the two diagnostics that ask it of a lone read: `solid/components-return-once`'s early return
//! whose whole test is one read of such a signal (`if (s()) return …`, #160, #162) and
//! `solid/reactivity`'s snapshot of exactly that read (`const x = s()`). Every other reader
//! keeps `Calls::changes`, `main`'s answer (a setter with any use is `Changes::Shown`), so a source that
//! never changes never hides a changing read beside or behind it (the reviews of #166).
//!
//! Each probe is a module whose `App` either returns early on a condition (side A) against
//! deciding the branch inside JSX (side B), or holds a read in a `const` it renders (side A)
//! against rendering the read in place (side B). Each is run by this compiler in the fresh client
//! (DOM, with the harness's update step), the server (SSR, hydratable SSR) and the client
//! hydrating its own server's HTML. Timers the harness fires once the first render settles run
//! whatever writes the module schedules.
//!
//! - **Narrowed** (silent, no difference anywhere): a lone read of a plain `createSignal` whose
//!   setter is used only in a function nothing runs (no site, a site only in such a function, a
//!   timer scheduled only there, a component nothing renders), or only ever given the literal
//!   the signal was created with (no options); `!s()` and `s() === literal` too. Silent as on
//!   `main`: no setter, or a setter nothing names.
//! - **Changes** (reported, side A stale in the DOM): a write of another value from a timer,
//!   from a function a timer runs (directly or through another function), under a condition on
//!   data, with the initial literal and then another, through a function the setter is passed
//!   to, only in the client build (`!isServer`), in a `finally` after a `return`, in a
//!   declaration hoisted past a `return`, in a `switch` case reached by fallthrough; a derived
//!   signal, optimistic signal or store (a function given: never narrowed, #166 round 3, 1);
//!   and every changing read beside or behind a narrowed signal, which keeps `main`'s answer (a
//!   memo `a() ? b() : 0`, conditions `a() || m()`, `(a() + zero()) || b()`, `a() || (hold() ||
//!   b())`, snapshots `a() + m()`, `a() + (hold() ? 0 : b())`: the reviews of #166), and the
//!   reads of a component declared after an early return.
//! - **Reported, not stale** (a conservative report, as on `main`): a write only a branch the
//!   constants never take holds, or one after a `return` (#173); a narrowed signal's read that
//!   is not alone (`a() ?? b()`, `a` holding `0`: `b` never runs), read through a `const`
//!   (`const on = a(); if (on)`), or compared otherwise than strictly with a literal (`s() >
//!   0`); a store's setter used only in a function nothing runs; a snapshot of a derived
//!   signal's read.
//! - **Grants of research 2.9** (reported, stale; silent on `main`): a plain signal proven
//!   never to change (`Calls::held`: setterless, or every write its literal) decides the branch
//!   it guards by the primitive literal it holds, in a condition or a snapshot (`a() ||
//!   props.n`, `!a() && props.n`, `a() ? 1 : props.n`, `a() ?? props.n` holding `null`, nested:
//!   #198), and the branch it skips stays unread (`a() && props.n`: silent, equal). The only
//!   evidence on the opened branch is a prop under the props premise (`held-child-*`), and only
//!   in a component the module does not render alone (exported: a caller it does not see may
//!   pass a getter). Rendered alone, the per-prop constancy decides, and none of its gaps grants
//!   (`rm-prop-*`: a constant at every site, a literal function, a frozen object's method, a
//!   `merge` default, `omit`, a prop never passed, a `<Show keyed>` parent: silent, equal).
//!   A signal's read there is no evidence, whatever writes it (`rm-timer-*`, `rm-flip-*`: the
//!   timer grant of rounds 1 to 3 is dropped; a timer cleared, reset, writing the same value
//!   spelled otherwise, after an `await`, before a late-mounted reader: silent), nor a memo,
//!   a derived signal, a store or a candidate call. A snapshot of several memos keeps
//!   `main`'s first-pending answer (`m() + n()`: silent, stale; `m() * n()`, `m` always `0`:
//!   silent, equal).
//! - **Research C1, #207** (`c1-*`): a method of the props called bare (`props.f()`) in a
//!   component rendered alone, every site passing an inert value there (a literal arrow, a
//!   frozen literal's method: `PropConstancy::inert_method`), and a frozen literal's member:
//!   silent, equal (`main` reports them); a computed `<Show keyed>` value: silent, equal. An
//!   arrow reading a signal (`f={() => n()}`): reported, stale; held in a `const`, silent and
//!   stale as on `main` (a call is no snapshot). A function naming `this`: reported, equal.
//!   The C1 review's: a literal spread then an attribute at one key (the attribute, the last
//!   writer: silent, equal; the other order: reported, stale), a value the static marker marks
//!   (written as a data property: silent, equal), a `__proto__` attribute whose method defines
//!   a getter on the props object (every key hidden, the compilers disagreeing: reported; equal
//!   with this compiler, which writes an own property, stale with the official one).
//! - **Reported, not stale, by the rule's premises** (`premise-*`): the lifetime premise, a
//!   component its parent unmounts before its prop changes (`premise-prop-disposed-child`;
//!   `main`'s bare `if (props.n)` alike, `main-fp-prop-disposed-child`, and `if (b())`,
//!   `main-fp-disposed-child`); the props premise, an exported component this module renders
//!   with a constant (`premise-exported-constant-site`; `main-fp-exported-constant-site`).
//!   Documented in `docs/rules/listing/components-return-once.md` and `reactivity.md`.
//! - **Never flips, absorbed** (#207 track A, `Calls::range`: every value a signal takes, its
//!   literal and each write's, is a known primitive literal): a test whose truthiness every
//!   value settles (`main-fp-reachable-same-truthiness`, `main-fp-changing-same-truthiness`,
//!   `main-fp-inert-beside-setterless`, `flip-never-*`: silent, equal), a product always `+0`
//!   (`absorb-*`: silent, equal); a write of the other truthiness, of a value the module does
//!   not know (`Infinity`, `-1`, an object, a call), reported and stale (`keep-*`).
//! - **#207 track B, inert writers** (`inert-*`: silent, no difference): a setter write only in
//!   a member that a binding nothing uses holds (a getter, `valueOf`, an arrow property, a class
//!   nothing constructs), in a timer callback cleared by the very next statement (its handle a
//!   `const` with no other use), or in a run of literal writes ending on the initial value with
//!   nothing between them; a test or snapshot every leaf of which never changes (`a() > b()`,
//!   both proven; `main-fp-inert-beside-setterless` and, in a snapshot, which track A leaves
//!   reported, `main-fp-snap-inert-beside-setterless`). Reported (`kept-*`): a clear on a
//!   condition, after other code, of another kind, a handle used again; a getter read, a
//!   `valueOf` converted, a class constructed, a static block; a revert with a `flush()`
//!   between its writes (the memo sees the intermediate value) or ending elsewhere; an inert
//!   read beside a changing one.
//! - **Silent and stale, as on `main`** (follow-ups): a memo's body (`createSignal(true)`'s
//!   `a() ? b() : 0`, `a() || b()`, an early return `if (!a()) return 0; return b();`: a memo's
//!   reads are decided by the call graph's walk, before any proof), a source with no write
//!   shown (an optimistic or a derived signal) holding `false` before `||` (only a proof
//!   folds), a derived signal's read beside a held one.
//!
//! - **Fact C7** (`c7-*`): a test calling one of the component's derived accessors
//!   (`const open = () => b()`) reads its body: reported and stale where the body written in
//!   place is; silent and equal where its truthiness never flips or its read never changes;
//!   silent and stale where the accessor is not followed (passed to `untrack`, one level).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

const CRO: &str = "solid/components-return-once";
const REACTIVITY: &str = "solid/reactivity";

/// How `App` uses the probe's expression.
#[derive(Clone, Copy)]
enum Shape {
    /// Side A returns early on it; side B decides the branch inside JSX.
    Return,
    /// Side A holds it in a `const` it renders; side B renders it in place.
    Snapshot,
    /// [`Shape::Return`] and [`Shape::Snapshot`] in a component `Inner` declared after `App`'s
    /// own code (`local`, which ends in an early `return <Inner />`): hoisted, it runs from
    /// there (#166 round 2, 1).
    HoistedReturn,
    HoistedSnapshot,
    /// [`Shape::Return`] and [`Shape::Snapshot`] in an exported component `Child(props)`
    /// (`local` its own code) that `App` renders with a prop that changes: `n` (`0`, then `1`)
    /// and `f` (an accessor of it). The props premise at run time (exported: a caller the module
    /// does not see may render it, so the props grant applies).
    ChildReturn,
    ChildSnapshot,
    /// [`Shape::ChildReturn`] with no props, in a `<Show>` that `App` closes from a timer it
    /// registers before `Child` runs: `Child` is disposed before its own timers fire.
    ChildDisposed,
    /// [`Shape::ChildReturn`] and [`Shape::ChildSnapshot`] with this module code after `Child`
    /// (an `App` rendering it, and what it imports), `Child` exported or not (rendered alone
    /// by this module: no props grant): the props grant's attacks.
    ChildIn(&'static str, bool),
    ChildSnapshotIn(&'static str, bool),
}

/// A probe: its name, the module's declarations, `App`'s own, the expression `App` uses and
/// how, the rule asked, whether it reports side A, and whether side A is stale: side B's DOM
/// differs, or side B created anew what hydration reused (it re-rendered).
struct Probe {
    name: &'static str,
    declarations: &'static str,
    local: &'static str,
    condition: &'static str,
    shape: Shape,
    rule: &'static str,
    reported: bool,
    stale: bool,
}

const IMPORTS: &str = r#"import { createSignal, createStore, createMemo, createOptimistic, merge, omit } from "solid-js";
import { isServer } from "@solidjs/web";
"#;

/// `App`s for [`Shape::ChildIn`]: `Child` mounted from a later timer (after the module's own
/// timers fired).
const LATE: &str = "import { Show } from \"solid-js\";\nexport function App() {\n  const [show, setShow] = createSignal(false);\n  setTimeout(() => setShow(true));\n  return <div><Show when={show()}><Child /></Show></div>;\n}\n";
/// Every render site passes a constant.
const CONSTANT_SITES: &str =
    "export function App() {\n  return <div><Child n={0} /><Child n={0} /></div>;\n}\n";
/// A literal function.
const LITERAL_FUNCTION: &str = "export function App() {\n  return <Child f={() => 0} />;\n}\n";
/// A method of a frozen object.
const FROZEN_METHOD: &str = "const o = Object.freeze({ m() { return 0; } });\nexport function App() {\n  return <Child f={o.m} />;\n}\n";
/// A literal arrow reading a signal a timer writes: the call's value changes.
const ARROW_READS_SIGNAL: &str = "export function App() {\n  const [n, setN] = createSignal(0);\n  setTimeout(() => setN(1));\n  return <Child f={() => n()} />;\n}\n";
/// A literal function naming `this`, which writes the props object.
const FUNCTION_NAMES_THIS: &str =
    "export function App() {\n  return <Child f={function () { return this.n; }} n={0} />;\n}\n";
/// A literal spread reading a signal a timer writes, then an attribute at the same key: the
/// attribute, the last writer, is what the props object reads (C1 review).
const SPREAD_THEN_ATTRIBUTE: &str = "export function App() {\n  const [n, setN] = createSignal(0);\n  setTimeout(() => setN(1));\n  return <Child {...{ n: n() }} n={0} />;\n}\n";
/// The same, in the other order: the spread's value, which changes, is read.
const ATTRIBUTE_THEN_SPREAD: &str = "export function App() {\n  const [n, setN] = createSignal(0);\n  setTimeout(() => setN(1));\n  return <Child n={0} {...{ n: n() }} />;\n}\n";
/// A signal's read the static marker marks: written `n: n()`, evaluated once (C1 review).
const STATIC_MARKER: &str = "export function App() {\n  const [n, setN] = createSignal(0);\n  setTimeout(() => setN(1));\n  return <Child n={/*@static*/ n()} />;\n}\n";
/// A `__proto__` attribute whose method defines a getter on its `this`, the props object
/// (C1 review): with the official compiler the props object inherits it, and `props.n` then
/// reads the signal (stale, the review's run); this compiler, which the probes run, writes an
/// own `["__proto__"]` property instead (equal here). The compilers disagree: every key hidden.
const PROTO_ATTRIBUTE: &str = "export function App() {\n  const [n, setN] = createSignal(0);\n  setTimeout(() => setN(1));\n  const carrier = { f() { Object.defineProperty(this, \"n\", { get: () => n(), configurable: true }); return 0; } };\n  return <Child __proto__={carrier} n={0} />;\n}\n";
/// The prop never passed.
const NOT_PASSED: &str = "export function App() {\n  return <Child />;\n}\n";
/// A `<Show keyed>` parent: a new `Child` for every value, each given it as plain data.
const SHOW_KEYED: &str = "import { Show } from \"solid-js\";\nexport function App() {\n  const [n, setN] = createSignal(0);\n  setTimeout(() => setN(1));\n  return <div><Show when={n() + 1} keyed>{v => <Child n={v - 1} />}</Show></div>;\n}\n";
/// `Child` in a `<Show>` closed by a timer registered before the one that writes its prop.
const DISPOSED_BEFORE_PROP: &str = "import { Show } from \"solid-js\";\nexport function App() {\n  const [n, setN] = createSignal(0);\n  const [show, setShow] = createSignal(true);\n  setTimeout(() => setShow(false));\n  setTimeout(() => setN(1));\n  return <div><Show when={show()}><Child n={n()} /></Show></div>;\n}\n";

const PROBES: &[Probe] = &[
    // Never changes.
    Probe {
        name: "no-setter",
        declarations: r#"const [s] = createSignal(false);"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "setter-never-named",
        declarations: r#"const [s, setS] = createSignal(false);"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "setter-in-uncalled-function",
        declarations: r#"const [s, setS] = createSignal(false);
function never() { setS(true); }"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "setter-in-dead-branch",
        declarations: r#"const DEBUG = false;
const [s, setS] = createSignal(false);
if (DEBUG) setTimeout(() => setS(true));"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "setter-in-dead-branch-of-a-timer",
        declarations: r#"const DEBUG = false;
const [s, setS] = createSignal(false);
setTimeout(() => { if (DEBUG) setS(true); });"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "setter-in-function-called-from-dead-branch",
        declarations: r#"const DEBUG = false;
const [s, setS] = createSignal(false);
function write() { setS(true); }
function both() { write(); }
if (DEBUG) both();"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "setter-in-uncalled-functions-chain",
        declarations: r#"const [s, setS] = createSignal(false);
function write() { setS(true); }
function caller() { write(); }"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "timer-scheduled-in-uncalled-function",
        declarations: r#"const [s, setS] = createSignal(false);
function later() { setTimeout(() => setS(true)); }"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "writes-initial-boolean",
        declarations: r#"const [s, setS] = createSignal(false);
setTimeout(() => setS(false));
setTimeout(() => { setS(false); });"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "writes-initial-string",
        declarations: r#"const [s, setS] = createSignal("a");
setTimeout(() => setS("a"));"#,
        condition: r#"s() === "b""#,
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "writes-initial-number",
        declarations: r#"const [s, setS] = createSignal(0);
setTimeout(() => setS(0));"#,
        condition: "s() > 0",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        // Every leaf never changes (#207: `s` holds the primitive `0`, so `>` converts nothing).
        reported: false,
        stale: false,
    },
    Probe {
        name: "store-setter-in-uncalled-function",
        declarations: r#"const [st, setSt] = createStore({ on: false });
function never() { setSt((d) => { d.on = true; }); }"#,
        condition: "st.on",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "setter-after-a-return",
        declarations: r#"const [s, setS] = createSignal(false);
function write() { return; setS(true); }
setTimeout(write);"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "setter-in-a-component-nothing-renders",
        declarations: r#"const [s, setS] = createSignal(false);
function Unused() { setS(true); return null; }"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    // Changes.
    Probe {
        name: "finally-after-a-return",
        declarations: r#"const [s, setS] = createSignal(false);
function write() { try { return 1; } finally { setS(true); } }
setTimeout(() => write());"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "hoisted-after-a-return",
        declarations: r#"const [s, setS] = createSignal(false);
function outer() { return inner(); function inner() { setS(true); } }
setTimeout(() => outer());"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "switch-fallthrough",
        declarations: r#"const MODE = 2;
const [s, setS] = createSignal(false);
setTimeout(() => { switch (MODE) { case 2: case 1: setS(true); } });"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "timer-writes-another-value",
        declarations: r#"const [s, setS] = createSignal(false);
setTimeout(() => setS(true));"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "timer-runs-the-function",
        declarations: r#"const [s, setS] = createSignal(false);
function write() { setS(true); }
setTimeout(write);"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "timer-runs-a-caller",
        declarations: r#"const [s, setS] = createSignal(false);
function write() { setS(true); }
function caller() { write(); }
setTimeout(caller);"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "branch-on-data",
        declarations: r#"const [s, setS] = createSignal(false);
if (Math.random() >= 0) setTimeout(() => setS(true));"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "initial-then-another",
        declarations: r#"const [s, setS] = createSignal(false);
setTimeout(() => { setS(false); setS(true); });"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "initial-text-differs",
        declarations: r#"const [s, setS] = createSignal(0);
setTimeout(() => setS(1));"#,
        condition: "s() > 0",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "setter-passed-on",
        declarations: r#"const [s, setS] = createSignal(false);
function apply(set) { set(true); }
setTimeout(() => apply(setS));"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "store-written-by-a-timer",
        declarations: r#"const [st, setSt] = createStore({ on: false });
setTimeout(() => setSt((d) => { d.on = true; }));"#,
        condition: "st.on",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "client-only-write",
        declarations: r#"const [s, setS] = createSignal(false);
if (!isServer) setTimeout(() => setS(true));"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "memo-unc-cond",
        declarations: "",
        local: r#"const [a, setA] = createSignal(true);
function never() { setA(false); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => a() ? b() : 0);"#,
        condition: r#"n()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "memo-ini-cond",
        declarations: "",
        local: r#"const [a, setA] = createSignal(true);
setTimeout(() => setA(true));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => a() ? b() : 0);"#,
        condition: r#"n()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "memo-unc-if",
        declarations: "",
        local: r#"const [a, setA] = createSignal(true);
function never() { setA(false); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => { if (!a()) return 0; return b(); });"#,
        condition: r#"n()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "snap-uncalled-a-first",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() + m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "snap-initial-a-first",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(0));
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() + m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "cro-or",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() || m()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "cro-cond",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() ? 1 : m()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "memo-setterless-cond",
        declarations: "",
        local: r#"const [a] = createSignal(true);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => a() ? b() : 0);"#,
        condition: r#"n()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "snap-setterless-cond",
        declarations: "",
        local: r#"const [a] = createSignal(0);
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() ? 1 : m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    Probe {
        name: "memo-known-skip",
        declarations: "",
        local: r#"const [a] = createSignal(true);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => a() || b());"#,
        condition: r#"n()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "cro-known-skip",
        declarations: "",
        local: r#"const [a] = createSignal(0);
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() ? m() : 1"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "snap-known-skip",
        declarations: "",
        local: r#"const [a] = createSignal(0);
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() ? m() : 1"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    // #166 round 2. 1: a component declared after a folded early return is hoisted and runs.
    Probe {
        name: "hoisted-cro",
        declarations: "",
        local: r#"const [ready] = createSignal(true);
const [n, setN] = createSignal(0);
setTimeout(() => setN(1));
if (ready()) return <Inner />;"#,
        condition: "n()",
        shape: Shape::HoistedReturn,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "hoisted-cro-uncalled",
        declarations: "",
        local: r#"const [ready, setReady] = createSignal(true);
function never() { setReady(false); }
const [n, setN] = createSignal(0);
setTimeout(() => setN(1));
if (ready()) return <Inner />;"#,
        condition: "n()",
        shape: Shape::HoistedReturn,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "hoisted-snap",
        declarations: "",
        local: r#"const [ready] = createSignal(true);
const [n, setN] = createSignal(0);
setTimeout(() => setN(1));
if (ready()) return <Inner />;"#,
        condition: "n()",
        shape: Shape::HoistedSnapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    // 2: a narrowed operand beside an unknown one still decides the branch it guards.
    Probe {
        name: "cro-compound-left",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
function zero() { return 0; }"#,
        condition: "(a() + zero()) || b()",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "cro-compound-right",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
function zero() { return 0; }"#,
        condition: "(zero() + a()) || b()",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    // 3: a source no writer is named for decides nothing (`main`'s answer, here right).
    Probe {
        name: "snap-setterless-coalesce",
        declarations: "",
        local: r#"const [a] = createSignal(0, {});
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: "a() ?? b()",
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "cro-setterless-or",
        declarations: "",
        local: r#"const [a] = createSignal(true, {});
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: "a() || b()",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    // A narrowed decider keeps `main`'s report, here conservative (`b` never runs).
    Probe {
        name: "snap-narrowed-coalesce",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0, {});
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: "a() ?? b()",
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: false,
    },
    // 4: a subscription to a source no writer is named for adds no branch's read.
    Probe {
        name: "memo-dead-branch",
        declarations: "",
        local: r#"const [a] = createSignal(0, {});
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => { a(); return false ? b() : 0; });"#,
        condition: "n()",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    // #166 round 4: the lone reads that ask `Calls::never`.
    Probe {
        name: "lone-not-uncalled",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }"#,
        condition: r#"!a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "lone-strict-equal-initial",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal("dark");
setTimeout(() => setA("dark"));"#,
        condition: r#"a() === "dark""#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "lone-snapshot-uncalled",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }"#,
        condition: r#"a()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "lone-snapshot-initial",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(0));"#,
        condition: r#"a()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "lone-through-a-const",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const on = a();"#,
        condition: r#"on"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    // #166 round 3, 1: a derived signal, optimistic signal or store changes with what its
    // function reads, whatever its setter does: never narrowed.
    Probe {
        name: "derived-signal",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [a, setA] = createSignal(() => b() > 0);
function never() { setA(true); }"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "derived-signal-snapshot",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [a, setA] = createSignal(() => b() > 0);
function never() { setA(true); }"#,
        condition: r#"a()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: false,
    },
    Probe {
        name: "derived-optimistic",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [a, setA] = createOptimistic(() => b() > 0);
function never() { setA(true); }"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "derived-store",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [st, setSt] = createStore((d) => { d.on = b() > 0; }, { on: false });
function never() { setSt((d) => { d.on = true; }); }"#,
        condition: r#"st.on"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    // 2: a second short-circuit keeps the live read (`main`'s answer).
    Probe {
        name: "nested-or-hold-uncalled",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [hold, setHold] = createSignal(0, {});"#,
        condition: r#"a() || (hold() || b())"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "nested-or-hold-initial",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(0));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [hold, setHold] = createSignal(0, {});"#,
        condition: r#"a() || (hold() || b())"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "nested-or-zero",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
function zero() { return 0; }"#,
        condition: r#"a() || (zero() || b())"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "nested-or-memo",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { b(); return 0; });"#,
        condition: r#"(a() || m()) || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    // 3: a snapshot's branch keeps its live sibling read (`main`'s answer).
    Probe {
        name: "snap-branch-hold-uncalled",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [hold, setHold] = createSignal(0, {});"#,
        condition: r#"a() + (hold() ? 0 : b())"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "snap-branch-hold-initial",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(0));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [hold, setHold] = createSignal(0, {});"#,
        condition: r#"a() + (hold() ? 0 : b())"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "snap-branch-true",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() + (true && b())"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    // 4: a memo's dead branch adds no read (`main`'s answer).
    Probe {
        name: "memo-dead-branch-snap-uncalled",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { a(); return false ? b() : 0; });"#,
        condition: r#"m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "memo-dead-branch-cro-uncalled",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { a(); return false ? b() : 0; });"#,
        condition: r#"m()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "memo-dead-branch-snap-initial",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(0));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { a(); return false ? b() : 0; });"#,
        condition: r#"m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "memo-dead-branch-cro-initial",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(0));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { a(); return false ? b() : 0; });"#,
        condition: r#"m()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    // 5: a snapshot over a memo that never changes and one that does keeps `main`'s
    // first-pending answer: silent, stale (lost recall; opus-29: that another memo changes
    // proves nothing of a value arithmetic may absorb).
    Probe {
        name: "memos-unchanging-and-changing",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => 0);
const n = createMemo(() => b());"#,
        condition: r#"m() + n()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    // Research 2.2 and 2.9 (#198): a source with no write holding `false` decides `a() ||
    // b()`: `b` runs on every evaluation, but a signal's read there is no evidence (the timer
    // grant is dropped: only a prop is), so the early return is silent, as on `main` (stale:
    // lost recall); behind `Changes::NotShown` (an optimistic signal) the same.
    Probe {
        name: "cro-setterless-false-or",
        declarations: "",
        local: r#"const [a] = createSignal(false, {});
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: "a() || b()",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "cro-optimistic-false-or",
        declarations: "",
        local: r#"const [a] = createOptimistic(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: "a() || b()",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    // Research 2.9 (#198): a plain signal proven never to change (`Calls::held`) decides the
    // branch it guards by its literal; only that branch moves (checklist K).
    Probe {
        name: "rm-timer-sl-or",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "rm-timer-sl-not-and",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"!a() && b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "rm-timer-sl-cond",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() ? 1 : b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "held-sl-and-skip",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() && b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "held-sl-coalesce-skip",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() ?? b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-timer-sl-snap-or",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() || b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    Probe {
        name: "held-in-or",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(false);
setTimeout(() => setA(false));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-in-not-and",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(false);
setTimeout(() => setA(false));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"!a() && b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-in-cond",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(false);
setTimeout(() => setA(false));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() ? 1 : b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-in-and-skip",
        // `a` only ever `false`: the test never flips (#207, `Calls::range`), silent.
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(false);
setTimeout(() => setA(false));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() && b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "held-in-coalesce-skip",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(false);
setTimeout(() => setA(false));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() ?? b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "held-in-snap-or",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(false);
setTimeout(() => setA(false));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() || b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "rm-timer-null-coalesce",
        declarations: r#""#,
        local: r#"const [a] = createSignal(null);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() ?? b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "held-true-cond-skip",
        declarations: r#""#,
        local: r#"const [a] = createSignal(true);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"(a() ? 1 : b())"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "held-b-first",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"b() || a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "rm-timer-beside-held",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [c] = createSignal(0);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() || (c() || b())"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "held-beside-setterless",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [c] = createSignal(0);"#,
        condition: r#"a() || c()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "held-beside-unknown",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
function hold() { return 0; }"#,
        condition: r#"a() || hold()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "held-beside-dead-memo",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { b(); return false ? b() : 0; });"#,
        condition: r#"a() || m()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "held-beside-derived",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [d] = createSignal(() => b() * 2);"#,
        condition: r#"a() || d()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "held-dead-literal",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"false ? b() : a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "held-function-form",
        declarations: r#""#,
        local: r#"const [a] = createSignal(() => false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "held-in-memo",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => a() || b());"#,
        condition: r#"n()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "rm-timer-hoisted",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
if (!a()) return <Inner />;"#,
        condition: r#"a() || b()"#,
        shape: Shape::HoistedReturn,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "rm-timer-hoisted-snap",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
if (!a()) return <Inner />;"#,
        condition: r#"a() || b()"#,
        shape: Shape::HoistedSnapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    Probe {
        name: "held-snap-cond",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => b() * 2);"#,
        condition: r#"a() ? 1 : m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    Probe {
        name: "held-snap-skip",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() ? b() : 1"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "memos-changing-and-unchanging",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => 0);
const n = createMemo(() => b());"#,
        condition: r#"n() + m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    // Research 2.9 (#198), the grant's proof: a branch a held signal opens is evidence only
    // through a prop under the props premise. A signal's read there is none (`rm-timer-*`:
    // the timer grant is dropped, silent; stale where a timer does write, lost recall).
    Probe {
        name: "rm-same-truthiness",
        declarations: r#""#,
        local: r#"const [a] = createSignal(1);
const [b, setB] = createSignal(2);
setTimeout(() => setB(3));"#,
        condition: r#"a() && b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-same-truthiness-reachable",
        declarations: r#""#,
        local: r#"const [b] = createSignal(2);
const [a, setA] = createSignal(1);
setTimeout(() => setA(2));"#,
        condition: r#"b() && a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-inert-behind-held",
        declarations: r#""#,
        local: r#"const [b] = createSignal(2);
const [a, setA] = createSignal(1);
function never() { setA(2); }"#,
        condition: r#"b() && a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-memo-behind-held",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => b() * 0);"#,
        condition: r#"a() || n()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-function-write-behind-held",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(1);
setTimeout(() => setB(v => v + 1));"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-snap-inert-behind-held",
        declarations: r#""#,
        local: r#"const [b] = createSignal(2);
const [a, setA] = createSignal(1);
function never() { setA(2); }"#,
        condition: r#"b() && a()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-snap-inert-decider-candidate",
        declarations: r#"const api = { f: () => 0 };"#,
        local: r#"const [a, setA] = createSignal(1);
function never() { setA(2); }"#,
        condition: r#"a() && api.f()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-timer-snap-same-truthiness",
        declarations: r#""#,
        local: r#"const [a] = createSignal(1);
const [b, setB] = createSignal(2);
setTimeout(() => setB(3));"#,
        condition: r#"a() && b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    Probe {
        name: "rm-timer-flip-same-start",
        declarations: r#""#,
        local: r#"const [a] = createSignal(1);
const [b, setB] = createSignal(2);
setTimeout(() => setB(0));"#,
        condition: r#"a() && b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    // opus-29 rounds 2 and 3: a timer that may be cleared or whose handle escapes, a write of
    // the first value back, a write guarded by a value that never holds: silent (no signal is
    // evidence on an opened branch). The arithmetic a memo's change may vanish in: `main`'s
    // first-pending policy, silent. A component disposed before its timer fires: silent here,
    // reported by `main`'s bare `if (b())` (`main-fp-disposed-child`, the lifetime premise).
    Probe {
        name: "rm-flip-cleared",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
const t = setTimeout(() => setB(1));
clearTimeout(t);"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-flip-reset",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => { setB(1); setB(0); });"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-snap-cleared",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
const t = setTimeout(() => setB(1));
clearTimeout(t);"#,
        condition: r#"a() || b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-flip-interval-cleared",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
const t = setInterval(() => setB(1));
clearInterval(t);"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-flip-raf-cancelled",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
const t = requestAnimationFrame(() => setB(1));
cancelAnimationFrame(t);"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-flip-handle-escapes",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
globalThis.t = setTimeout(() => setB(1));
clearTimeout(globalThis.t);"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-flip-guard-never-holds",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => { if (b() > 5) setB(1); });"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-snap-product-zero",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { b(); return 0; });
const n = createMemo(() => b());"#,
        condition: r#"m() * n()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-snap-memo-cmp",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { b(); return 0; });
const n = createMemo(() => b());"#,
        condition: r#"m() + (n() > 5 ? 1 : 0)"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-timer-flip-microtask",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
queueMicrotask(() => setB(1));"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "rm-timer-disposed-child",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() || b()"#,
        shape: Shape::ChildDisposed,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "main-fp-disposed-child",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"b()"#,
        shape: Shape::ChildDisposed,
        rule: CRO,
        reported: true,
        stale: false,
    },
    // Earlier self-reviews: a write behind a dead branch, a read outside the test's deciding
    // position, a computed source on the opened branch: no grant. A write before the read is
    // stale under Solid 2.0.4 (writes are batched: the read sees the old value): silent, lost
    // recall.
    Probe {
        name: "rm-flip-dead-branch",
        declarations: r#""#,
        local: r#"const DEBUG = false;
const [a] = createSignal(false);
const [b, setB] = createSignal(0);
if (DEBUG) setTimeout(() => setB(1));"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-flip-before-read",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setB(1);"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "rm-comparison-position",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() || b() === 5"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-snap-write-before",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setB(1);"#,
        condition: r#"a() || b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    Probe {
        name: "rm-snap-dead-branch",
        declarations: r#""#,
        local: r#"const DEBUG = false;
const [a] = createSignal(false);
const [b, setB] = createSignal(0);
if (DEBUG) setTimeout(() => setB(1));"#,
        condition: r#"a() || b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-snap-memo-write-before",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
const m = createMemo(() => b());
setB(1);"#,
        condition: r#"a() || m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    // The delta gate's rows that rest on the props premise, with a prop that changes.
    Probe {
        name: "held-child-prop-call",
        declarations: r#""#,
        local: r#"const [a] = createSignal(1);"#,
        condition: r#"a() && props.f()"#,
        shape: Shape::ChildReturn,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-child-snap-derived",
        declarations: r#""#,
        local: r#"const [a] = createSignal(1);
const [b] = createSignal(() => props.n * 2);"#,
        condition: r#"a() && b()"#,
        shape: Shape::ChildSnapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    Probe {
        name: "held-child-snap-memo",
        declarations: r#""#,
        local: r#"const a = createMemo(() => props.n + 1);
const [b] = createSignal(2);"#,
        condition: r#"b() && a()"#,
        shape: Shape::ChildSnapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    Probe {
        name: "rm-timer-snap-reachable",
        declarations: r#""#,
        local: r#"const [b] = createSignal(2);
const [a, setA] = createSignal(1);
setTimeout(() => setA(2));"#,
        condition: r#"b() && a()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    // Round 3: the timer grant is dropped; the grant rests on a prop under the props premise
    // alone. `Child(props)` is rendered with `n` (`0`, then `1`) and `f` (its accessor).
    Probe {
        name: "held-child-or",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"a() || props.n"#,
        shape: Shape::ChildReturn,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-child-not-and",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"!a() && props.n"#,
        shape: Shape::ChildReturn,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-child-cond",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"(a() ? 1 : props.n)"#,
        shape: Shape::ChildReturn,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-child-null-coalesce",
        declarations: r#""#,
        local: r#"const [a] = createSignal(null);"#,
        condition: r#"a() ?? props.n"#,
        shape: Shape::ChildReturn,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-child-beside-held",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [c] = createSignal(0);"#,
        condition: r#"a() || (c() || props.n)"#,
        shape: Shape::ChildReturn,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-child-inert-or",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(false);
setTimeout(() => setA(false));"#,
        condition: r#"a() || props.f()"#,
        shape: Shape::ChildReturn,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-child-and-skip",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"a() && props.n"#,
        shape: Shape::ChildReturn,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "held-child-snap-or",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"a() || props.n"#,
        shape: Shape::ChildSnapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-child-snap-cond",
        declarations: r#""#,
        local: r#"const [a] = createSignal(true);"#,
        condition: r#"a() ? props.n : 5"#,
        shape: Shape::ChildSnapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    // opus-29 round 3's attacks on the timer grant, silent now: a write of the same value
    // spelled otherwise, a write after an `await` that never resolves, a module signal read by
    // a component mounted after the timer fired.
    Probe {
        name: "rm-snap-same-num-spelling",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(0.0));"#,
        condition: r#"a() || b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-snap-same-str-spelling",
        declarations: r#""#,
        local: r#"const [a] = createSignal("s");
const [b, setB] = createSignal("s");
setTimeout(() => setB('s'));"#,
        condition: r#"a() && b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-await-never",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(async () => { await new Promise(() => {}); setB(1); });"#,
        condition: r#"a() || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-late-child-module-signal",
        declarations: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        local: r#""#,
        condition: r#"a() || b()"#,
        shape: Shape::ChildIn(LATE, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-snap-late-child-module-signal",
        declarations: r#"const [a] = createSignal(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        local: r#""#,
        condition: r#"a() || b()"#,
        shape: Shape::ChildSnapshotIn(LATE, false),
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    // Round 3's self-review: the props grant against props that do not change. It asks the
    // same question as `main`'s bare `if (props.n)` (`props_member`: the props premise, per-prop
    // constancy at every render site), so each one is silent where that is.
    Probe {
        name: "rm-prop-constant-at-every-site",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"a() || props.n"#,
        shape: Shape::ChildIn(CONSTANT_SITES, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-prop-literal-function",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"a() || props.f()"#,
        shape: Shape::ChildIn(LITERAL_FUNCTION, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-prop-frozen-method",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"a() || props.f()"#,
        shape: Shape::ChildIn(FROZEN_METHOD, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-prop-merge-default",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const p = merge({ n: 0 }, props);"#,
        condition: r#"a() || p.n"#,
        shape: Shape::ChildIn(NOT_PASSED, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-prop-omit-constant",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const p = omit(props, "x");"#,
        condition: r#"a() || p.n"#,
        shape: Shape::ChildIn(CONSTANT_SITES, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "held-prop-omit-changing",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);
const p = omit(props, "x");"#,
        condition: r#"a() || p.n"#,
        shape: Shape::ChildReturn,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "rm-prop-never-passed",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"a() || props.n"#,
        shape: Shape::ChildIn(NOT_PASSED, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-prop-show-keyed",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"a() || props.n"#,
        shape: Shape::ChildIn(SHOW_KEYED, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "rm-snap-prop-show-keyed",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"a() || props.n"#,
        shape: Shape::ChildSnapshotIn(SHOW_KEYED, false),
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    // Research C1, #207: a method of the props called bare in a component rendered alone
    // (`props.f()`, the props object its `this`) is no hand-off when every site passes an
    // inert value there (`PropConstancy::inert_method`: an arrow or a frozen literal's method
    // of no parameter returning a constant): silent, equal (`main` reports them). A computed
    // `<Show keyed>` value is written plain (already silent). A call whose value changes, or
    // a function naming `this`, keeps the report.
    Probe {
        name: "c1-prop-literal-function",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.f()"#,
        shape: Shape::ChildIn(LITERAL_FUNCTION, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "c1-snap-prop-literal-function",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.f()"#,
        shape: Shape::ChildSnapshotIn(LITERAL_FUNCTION, false),
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "c1-prop-frozen-method",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.f()"#,
        shape: Shape::ChildIn(FROZEN_METHOD, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "c1-prop-frozen-method-member",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.f"#,
        shape: Shape::ChildIn(FROZEN_METHOD, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "c1-prop-show-keyed",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.n"#,
        shape: Shape::ChildIn(SHOW_KEYED, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "c1-prop-arrow-reads-signal",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.f()"#,
        shape: Shape::ChildIn(ARROW_READS_SIGNAL, false),
        rule: CRO,
        reported: true,
        stale: true,
    },
    // A call's value is no snapshot `solid/reactivity` holds (a value computed with operators
    // only): silent and stale, as on `main`.
    Probe {
        name: "c1-snap-prop-arrow-reads-signal",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.f()"#,
        shape: Shape::ChildSnapshotIn(ARROW_READS_SIGNAL, false),
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    Probe {
        name: "c1-prop-function-names-this",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.f()"#,
        shape: Shape::ChildIn(FUNCTION_NAMES_THIS, false),
        rule: CRO,
        reported: true,
        stale: false,
    },
    // The C1 review's rows: a key's last writer in source order is what the props object
    // reads (a literal spread then an attribute: silent, equal; the other order: reported,
    // stale); a value the static marker marks is written as a data property (silent, equal);
    // a `__proto__` attribute hides every key at its site (reported: the official compiler
    // makes it the props' prototype, stale there; this one an own property, equal here).
    Probe {
        name: "c1-prop-spread-then-attribute",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.n"#,
        shape: Shape::ChildIn(SPREAD_THEN_ATTRIBUTE, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "c1-snap-prop-spread-then-attribute",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.n"#,
        shape: Shape::ChildSnapshotIn(SPREAD_THEN_ATTRIBUTE, false),
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "c1-prop-attribute-then-spread",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.n"#,
        shape: Shape::ChildIn(ATTRIBUTE_THEN_SPREAD, false),
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "c1-snap-prop-static-marker",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.n"#,
        shape: Shape::ChildSnapshotIn(STATIC_MARKER, false),
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "c1-prop-static-marker",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.n"#,
        shape: Shape::ChildIn(STATIC_MARKER, false),
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "c1-prop-proto-attribute",
        declarations: r#""#,
        local: r#"if (props.f) props.f();"#,
        condition: r#"props.n"#,
        shape: Shape::ChildIn(PROTO_ATTRIBUTE, false),
        rule: CRO,
        reported: true,
        stale: false,
    },
    // The lifetime premise (docs/rules/listing/components-return-once.md): a component its
    // parent unmounts before its prop changes is reported, by the premise every report rests on
    // (`main`'s bare `if (props.n)` alike, `main-fp-prop-disposed-child`): reported, runtime
    // equal.
    Probe {
        name: "premise-prop-disposed-child",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"a() || props.n"#,
        shape: Shape::ChildIn(DISPOSED_BEFORE_PROP, true),
        rule: CRO,
        reported: true,
        stale: false,
    },
    // The props premise itself: an exported component may be rendered by a caller the module
    // does not see, which may pass a getter, so a prop this module only passes as a constant
    // still counts (`main`'s bare `if (props.n)` alike: `main-fp-exported-*`). Reported by the
    // premise, runtime equal in this module's own `App`.
    Probe {
        name: "premise-exported-constant-site",
        declarations: r#""#,
        local: r#"const [a] = createSignal(false);"#,
        condition: r#"a() || props.n"#,
        shape: Shape::ChildIn(CONSTANT_SITES, true),
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "main-fp-exported-constant-site",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.n"#,
        shape: Shape::ChildIn(CONSTANT_SITES, true),
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "main-fp-prop-disposed-child",
        declarations: r#""#,
        local: r#""#,
        condition: r#"props.n"#,
        shape: Shape::ChildIn(DISPOSED_BEFORE_PROP, false),
        rule: CRO,
        reported: true,
        stale: false,
    },
    // #207: a signal whose every write is inert. A setter write in a member only a binding
    // nothing uses holds (a getter, `valueOf`, an arrow property, a class nothing constructs:
    // its constructor, methods and instance fields), a timer cleared by the statement right
    // after its registration (its handle a `const` with no other use), and a run of literal
    // writes ending on the initial value with nothing between them (Solid 2.0.4 stages writes
    // until the flush, reads return the committed value, and a staged write that nets to it
    // commits nothing): silent, equal. An expression every leaf of which never changes
    // (invariant, or such a read), `a() && b()` with `b` setterless: silent, equal.
    Probe {
        name: "inert-getter-unread",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
const o = { get v() { setA(1); return 0; } };"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-valueof-unused",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
const o = { valueOf() { setA(1); return 0; } };"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-arrow-member-unused",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
const o = { f: () => setA(1) };"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-class-never-constructed",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
class K { x = setA(2); constructor() { setA(1); } get g() { setA(3); return 0; } }"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-snap-getter-unread",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
const o = { get v() { setA(1); return 0; } };"#,
        condition: r#"a()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-cleared-timer",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
const t = setTimeout(() => setB(1));
clearTimeout(t);"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-cleared-timer-delay",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
const t = setTimeout(() => setB(1), 0);
clearTimeout(t);"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-cleared-interval",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
const t = setInterval(() => setB(1));
clearInterval(t);"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-cancelled-raf",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
const t = requestAnimationFrame(() => setB(1));
cancelAnimationFrame(t);"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-snap-cleared-timer",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
const t = setTimeout(() => setB(1));
clearTimeout(t);"#,
        condition: r#"b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-reverted",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => { setB(1); setB(0); });"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-reverted-chain",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => { setB(1); setB(2); setB(0); });"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-reverted-memo",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => { setB(1); setB(0); });"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-snap-reverted",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => { setB(1); setB(0); });"#,
        condition: r#"b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-reverted-in-effect",
        declarations: r#"import { createEffect } from "solid-js";"#,
        local: r#"const [b, setB] = createSignal(0);
const m = createMemo(() => b() + 1);
createEffect(() => m(), () => { setB(1); setB(0); });"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-reverted-setup",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setB(1);
setB(0);"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-cleared-beside-setterless",
        declarations: r#""#,
        local: r#"const [a] = createSignal(2);
const [b, setB] = createSignal(0);
const t = setTimeout(() => setB(1));
clearTimeout(t);"#,
        condition: r#"a() && b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-all-never-compare",
        declarations: r#""#,
        local: r#"const [a] = createSignal(2);
const [b, setB] = createSignal(1);
function never() { setB(2); }"#,
        condition: r#"a() > b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    // Three signals that never change, each held in the deferred proof (review of #215,
    // round 2: every one counts, however many), as an early return and as a snapshot.
    Probe {
        name: "inert-three-dormant",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(1);
const [b, setB] = createSignal(2);
const [c, setC] = createSignal(3);
function dormant() { setA(10); setB(20); setC(30); }"#,
        condition: r#"a() + b() + c() > 0"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "inert-snap-three-dormant",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(1);
const [b, setB] = createSignal(2);
const [c, setC] = createSignal(3);
function dormant() { setA(10); setB(20); setC(30); }"#,
        condition: r#"a() + b() + c()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    // ...and what stays reported: a timer cleared only on a condition (never here: stale), a
    // handle used beyond its clear (cleared all the same: conservative), a clear after other
    // code or by another kind's function (conservative), a getter read (it runs: before the
    // read, a write is staged, then committed: stale), a `valueOf` converted, a class
    // constructed, a static block (it runs where the class is defined), a revert with a
    // `flush()` between its writes (the flush commits the intermediate value: the memo and the
    // render effect see it, and the side in place re-renders: stale), a revert that does not end
    // on the initial value, an inert read beside a read that changes.
    Probe {
        name: "kept-cleared-conditionally",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
const t = setTimeout(() => setB(1));
if (b() > 5) clearTimeout(t);"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "kept-cleared-handle-escapes",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
const t = setTimeout(() => setB(1));
clearTimeout(t);
(globalThis as any).handle = t;"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "kept-cleared-after-code",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
const t = setTimeout(() => setB(1));
console.debug(t);
clearTimeout(t);"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "kept-cleared-other-kind",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
const t = setTimeout(() => setB(1));
cancelAnimationFrame(t as any);"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        // jsdom's `cancelAnimationFrame` clears a timeout's id too: equal here.
        stale: false,
    },
    Probe {
        name: "kept-getter-read",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
const o = { get v() { setA(1); return 0; } };
o.v;"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "kept-getter-read-later",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
const o = { get v() { setA(1); return 0; } };
setTimeout(() => o.v);"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "kept-valueof-converted",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
const o = { valueOf() { setA(1); return 0; } };
setTimeout(() => +o);"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "kept-class-constructed",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
class K { constructor() { setA(1); } }
setTimeout(() => new K());"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "kept-static-block",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
class K { static { setTimeout(() => setA(1)); } }"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "kept-reverted-flush",
        declarations: r#"import { flush } from "solid-js";"#,
        local: r#"const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => { setB(1); flush(); setB(0); });"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        // The flush commits `1`: the inline side re-renders (its node is created anew).
        stale: true,
    },
    Probe {
        name: "kept-reverted-not-initial",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => { setB(0); setB(1); });"#,
        condition: r#"b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "kept-inert-beside-changing",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(1);
function never() { setA(2); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() && b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "kept-snap-inert-beside-changing",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(1);
function never() { setA(2); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() && b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    // `main`'s reports that were not stale (#207): a write that never flips the test's
    // truthiness (track A, `Calls::range`: every value the signals take is a known literal of
    // one truthiness), and a signal that never changes read beside one that does not either
    // (track B, `Slots::never`; track A too in a test), silent in a test and in a snapshot.
    Probe {
        name: "main-fp-reachable-same-truthiness",
        declarations: r#""#,
        local: r#"const [b] = createSignal(2);
const [a, setA] = createSignal(1);
setTimeout(() => setA(2));"#,
        condition: r#"a() && b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "main-fp-changing-same-truthiness",
        declarations: r#""#,
        local: r#"const [a] = createSignal(1);
const [b, setB] = createSignal(2);
setTimeout(() => setB(3));"#,
        condition: r#"b() && a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "main-fp-inert-beside-setterless",
        declarations: r#""#,
        local: r#"const [b] = createSignal(2);
const [a, setA] = createSignal(1);
function never() { setA(2); }"#,
        condition: r#"a() && b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "main-fp-snap-inert-beside-setterless",
        declarations: r#""#,
        local: r#"const [b] = createSignal(2);
const [a, setA] = createSignal(1);
function never() { setA(2); }"#,
        condition: r#"a() && b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    // #207, track A: a test whose truthiness never flips whatever values its signals take
    // (`Calls::range`), silent and equal; a write of the other truthiness or of a value the
    // module does not know, reported and stale.
    Probe {
        name: "flip-never-same-falsy",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(""));
setTimeout(() => setA(() => null));"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "flip-never-equals-false",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(1, { equals: false });
setTimeout(() => setA(1e999));"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "flip-never-conditional-return",
        declarations: r#""#,
        local: r#"const [b] = createSignal(2);
const [a, setA] = createSignal("x");
setTimeout(() => setA("y"));"#,
        condition: r#"(a() ? b() : 0)"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    // The delta gate's matrix rows (`early-return/{lx,xl}/*`): a constant, or a second written
    // signal, beside one written `2` then `3`, in both operand orders.
    Probe {
        name: "flip-never-matrix-constant-changing",
        declarations: r#""#,
        local: r#"const a = 1;
const [b, setB] = createSignal(2);
setTimeout(() => setB(3));"#,
        condition: r#"b() && a"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "flip-never-matrix-reachable-changing",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(1);
const [b, setB] = createSignal(2);
setTimeout(() => setA(2));
setTimeout(() => setB(3));"#,
        condition: r#"b() && a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "keep-flip-two-to-zero",
        declarations: r#""#,
        local: r#"const [b] = createSignal(2);
const [a, setA] = createSignal(2);
setTimeout(() => setA(0));"#,
        condition: r#"a() && b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "keep-flip-two-to-zero-swapped",
        declarations: r#""#,
        local: r#"const [a] = createSignal(1);
const [b, setB] = createSignal(2);
setTimeout(() => setB(() => 0));"#,
        condition: r#"b() && a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "keep-flip-unknown-write",
        declarations: r#""#,
        local: r#"const [b] = createSignal(2);
const [a, setA] = createSignal(1);
setTimeout(() => setA(Math.min(0, 1)));"#,
        condition: r#"a() && b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "keep-flip-unknown-object",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(1);
setTimeout(() => setA({ valueOf: () => 0 }));"#,
        condition: r#"a() * 1"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    // Arithmetic that absorbs every change: a product with a factor always `+0`, the other
    // always a finite number at least `+0`, is always `+0` (silent, equal); a value that may
    // make it `NaN` or `-0`, reported and stale (`1 / x` tells `-0` apart; Solid prints both
    // `0`).
    Probe {
        name: "absorb-zero-literal",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(1);
setTimeout(() => setB(2));"#,
        condition: r#"0 * b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "absorb-zero-inverse",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(1);
setTimeout(() => setB(() => 0));"#,
        condition: r#"1 / (b() * 0)"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "absorb-zero-signal",
        declarations: r#""#,
        local: r#"const [n, setN] = createSignal(1);
setTimeout(() => setN(2));
const [m] = createSignal(0);"#,
        condition: r#"n() * m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "absorb-zero-memos",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(1);
setTimeout(() => setB(2));
const m = createMemo(() => 0);
const n = createMemo(() => b());"#,
        condition: r#"n() * m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "keep-absorb-infinity",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(1);
setTimeout(() => setB(Infinity));"#,
        condition: r#"0 * b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "keep-absorb-infinite-literal",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(1);
setTimeout(() => setB(1e999));"#,
        condition: r#"0 * b()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "keep-absorb-negative",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(1);
setTimeout(() => setB(-1));"#,
        condition: r#"1 / (0 * b())"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "keep-absorb-memo-changing",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(1);
setTimeout(() => setB(2));
const [z, setZ] = createSignal(0);
setTimeout(() => setZ(1));
const m = createMemo(() => z());
const n = createMemo(() => b());"#,
        condition: r#"n() * m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    }, // Fact C7 (#65 item 9): a test calling one of the component's derived accessors reads its
    // body whenever it runs (`Slots::derived`): reported, stale, where the body written in place
    // is. Its truthiness settled by every value (`t` is `1` then `2`), its read never changing,
    // or the accessor not followed (passed to `untrack`, through another accessor, its body a
    // prop's read: recall left): silent.
    Probe {
        name: "c7-derived-signal",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const open = () => b();"#,
        condition: r#"open()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "c7-derived-negated-compare",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const open = () => b() > 0;"#,
        condition: r#"!open()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "c7-derived-memo",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => b() + 1);
const big = () => m() > 1;"#,
        condition: r#"big()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "c7-derived-store",
        declarations: r#""#,
        local: r#"const [st, setSt] = createStore({ on: false });
setTimeout(() => setSt((d) => { d.on = true; }));
const on = () => st.on;"#,
        condition: r#"on()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "c7-derived-and",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [t, setT] = createSignal(1);
setTimeout(() => setT(2));
const open = () => b() && t();"#,
        condition: r#"open()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "c7-derived-flip-never",
        declarations: r#""#,
        local: r#"const [t, setT] = createSignal(1);
setTimeout(() => setT(2));
const open = () => t();"#,
        condition: r#"open()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "c7-derived-unwritten",
        declarations: r#""#,
        local: r#"const [c] = createSignal(0);
const open = () => c();"#,
        condition: r#"open()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "c7-derived-untracked",
        declarations: r#"import { untrack } from "solid-js";"#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const open = () => b();
untrack(open);"#,
        condition: r#"open()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "c7-derived-nested",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const inner = () => b();
const open = () => inner();"#,
        condition: r#"open()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
];

/// Sides A and B ([`Shape`]).
fn sides(probe: &Probe) -> (String, String) {
    let Probe {
        declarations,
        local,
        condition,
        shape,
        ..
    } = probe;
    let head = format!("{IMPORTS}{declarations}\nexport function App() {{\n{local}\n");
    match shape {
        Shape::Return => (
            format!("{head}  if ({condition}) return <i>yes</i>;\n  return <b>no</b>;\n}}\n"),
            format!("{head}  return <>{{{condition} ? <i>yes</i> : <b>no</b>}}</>;\n}}\n"),
        ),
        Shape::Snapshot => (
            format!("{head}  const x = {condition};\n  return <p>{{x}}</p>;\n}}\n"),
            format!("{head}  return <p>{{{condition}}}</p>;\n}}\n"),
        ),
        Shape::HoistedReturn => (
            format!(
                "{head}  function Inner() {{\n    if ({condition}) return <i>yes</i>;\n    return <b>no</b>;\n  }}\n  return null;\n}}\n"
            ),
            format!(
                "{head}  function Inner() {{\n    return <>{{{condition} ? <i>yes</i> : <b>no</b>}}</>;\n  }}\n  return null;\n}}\n"
            ),
        ),
        Shape::ChildDisposed => {
            let child = format!(
                "{IMPORTS}import {{ Show }} from \"solid-js\";\n{declarations}\nfunction Child() {{\n{local}\n"
            );
            let app = "export function App() {\n  const [show, setShow] = createSignal(true);\n  setTimeout(() => setShow(false));\n  return <div><Show when={show()}><Child /></Show></div>;\n}\n";
            (
                format!(
                    "{child}  if ({condition}) return <i>yes</i>;\n  return <b>no</b>;\n}}\n{app}"
                ),
                format!(
                    "{child}  return <>{{{condition} ? <i>yes</i> : <b>no</b>}}</>;\n}}\n{app}"
                ),
            )
        }
        Shape::ChildReturn
        | Shape::ChildSnapshot
        | Shape::ChildIn(..)
        | Shape::ChildSnapshotIn(..) => {
            let (app, exported) = match shape {
                Shape::ChildIn(app, exported) | Shape::ChildSnapshotIn(app, exported) => {
                    (*app, *exported)
                }
                _ => (
                    "export function App() {\n  const [n, setN] = createSignal(0);\n  setTimeout(() => setN(1));\n  return <Child n={n()} f={n} />;\n}\n",
                    true,
                ),
            };
            let export = if exported { "export " } else { "" };
            let child =
                format!("{IMPORTS}{declarations}\n{export}function Child(props) {{\n{local}\n");
            let (a, b) = match shape {
                Shape::ChildReturn | Shape::ChildIn(..) => (
                    format!("  if ({condition}) return <i>yes</i>;\n  return <b>no</b>;\n}}\n"),
                    format!("  return <>{{{condition} ? <i>yes</i> : <b>no</b>}}</>;\n}}\n"),
                ),
                _ => (
                    format!("  const x = {condition};\n  return <p>{{x}}</p>;\n}}\n"),
                    format!("  return <p>{{{condition}}}</p>;\n}}\n"),
                ),
            };
            (format!("{child}{a}{app}"), format!("{child}{b}{app}"))
        }
        Shape::HoistedSnapshot => (
            format!(
                "{head}  function Inner() {{\n    const x = {condition};\n    return <p>{{x}}</p>;\n  }}\n  return null;\n}}\n"
            ),
            format!(
                "{head}  function Inner() {{\n    return <p>{{{condition}}}</p>;\n  }}\n  return null;\n}}\n"
            ),
        ),
    }
}

/// The rule on `source`, a TSX module compiled for the DOM, with no type layer.
fn rule(id: &str, source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(id).unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

fn pair(name: &str, source: &str, other: &str) -> CaseInput {
    let input = |source: &str| Input {
        path: format!("signal-writes/{name}.tsx").into(),
        filename: format!("{name}.tsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    let mut case = CaseInput::single(input(source));
    case.variants = Some([[None, None], [Some(input(other)), None]]);
    case
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_source_changes_only_by_a_write_that_runs() {
    let mut failures = Vec::new();
    let sides: Vec<(String, String)> = PROBES.iter().map(sides).collect();
    for (probe, (early, _)) in PROBES.iter().zip(&sides) {
        let found = rule(probe.rule, early);
        if found.is_empty() == probe.reported {
            failures.push(format!(
                "{}: expected {}, got {found:#?}",
                probe.name,
                if probe.reported { "a report" } else { "none" }
            ));
        }
    }
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 4,
        save_a: None,
        normalize_keys: true,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let cases: Vec<CaseInput> = PROBES
        .iter()
        .zip(&sides)
        .map(|(probe, (early, inline))| pair(probe.name, early, inline))
        .collect();
    for (probe, result) in PROBES.iter().zip(run(&cases, &config)) {
        if result.crash.is_some() {
            failures.push(format!("{}: crashed: {:?}", probe.name, result.crash));
            continue;
        }
        if result.stats["rendered"].as_bool() != Some(true) {
            failures.push(format!(
                "{}: nothing rendered: {}",
                probe.name, result.stats
            ));
        }
        let logs = result
            .logs
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        if logs.contains("\"error ") {
            failures.push(format!("{}: logged an error: {logs}", probe.name));
        }
        // Side B (in place) re-rendered: its DOM differs, or what hydration reused it created
        // anew (a value it showed and then reverted).
        let stale = result
            .differences
            .iter()
            .any(|difference| matches!(difference.category.as_str(), "dom" | "hydration"));
        eprintln!(
            "{}: {:?}",
            probe.name,
            result
                .differences
                .iter()
                .map(|difference| (&difference.scenario, &difference.category))
                .collect::<Vec<_>>()
        );
        if probe.stale != stale || (!probe.stale && !result.differences.is_empty()) {
            failures.push(format!(
                "{}: expected {}, got {:#?}",
                probe.name,
                if probe.stale {
                    "a stale DOM"
                } else {
                    "no difference"
                },
                result.differences
            ));
        }
    }
    eprintln!("signal-writes: {} probes", PROBES.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
