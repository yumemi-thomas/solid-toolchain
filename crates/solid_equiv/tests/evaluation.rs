//! The evaluation fact (`solid_semantic::evaluation`, FACTS2 E) and closed data
//! (`Calls::data`, FACTS2 D) against Solid 2.0.4: the counter harness the #33 reviews (rev5,
//! rev6) built by hand, checked in.
//!
//! Each probe is a module whose component writes `class={(__n++, EXPR)}` on a `<div>` (`__n` a
//! module `let`), rendered as `<Probe p={s()} q={123} />`. A timer chain (the harness fires
//! timers when it settles) writes one source at a time, ten states each (`true, false, 0, 1,
//! "", "x", null, undefined, true, false`), and logs `__n` after each phase:
//!
//! | Phase | Writes | Sources that change |
//! | --- | --- | --- |
//! | `s` | the signal `s` | `s`, the memo `m`, the prop `p` |
//! | `on` | the store's `on` | `st.on` |
//! | `label` | the store's `label` | `st.label` |
//! | `odd` | the store's `toString`, `constructor`, `extra`, `n` | those members of `st` |
//! | `arr` | the array store (a push) | `arr`'s length and items |
//! | `u` | the signal `u` | `u` |
//!
//! The fact is asked of `EXPR` on the same module, as a rule asks it (`Host::SOLID`, no bundler
//! premise), and held to the counts in the fresh client (DOM) and in the hydrating client:
//!
//! - `Reruns::No` ⇒ the count is 1 after every phase (one evaluation per mount, whatever was
//!   written);
//! - `Reruns::Yes(evidence)` ⇒ the count rises in the phase that writes the evidence's own
//!   source (the binding and member the evidence names, through the memos that read it),
//!   whatever else the expression reads;
//! - `Reruns::Unknown` is not held to anything, but counted; except the probes of sources
//!   nothing can change ([`UNCHANGING`]: `createMemo(() => untrack(s))`, a memo over a
//!   constant or a snapshot, a signal or a store without a used setter: reading one
//!   subscribes, and nothing ever notifies), which must be `Unknown` for that reason
//!   (`Undecided::Unchanging`, never `Yes`: sol-pr33 #5) and whose count must stay 1.
//!
//! Closed data is held directly too ([`DATA`]): `Calls::data` of the probe's binding is asked,
//! must be what the probe says (closed or not), and `Data::Closed` ⇒ the count is 1.
//!
//! The probes: the rev5/rev6 tables' shapes (const objects, `as const`, `satisfies`,
//! `Object.freeze`, methods, primitive writes, `untrack`, stores, props, joins, conversions),
//! the reproducers of PR #68's review (functions passed on from a literal, spreads and
//! conversions that run user code, optional chains, a global accessor, a static prop) with
//! their sibling shapes, then a generator: every leaf kind the fact decides, alone, in the
//! class-string combinators and conversions (`+`, a template, a conditional, `&&`, `.join`,
//! `String`, a comparison, a computed key, `in`, a unary) and in pairs.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, JSXAttribute, JSXAttributeValue};
use oxc_ast_visit::{Visit, walk};
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Data, Host};
use solid_semantic::evaluation::{Evaluation, Evidence, Inputs, Reruns, Slots};
use solid_semantic::{Imports, Origins, Values, build_scoping};

/// What every probe module declares before its own declarations.
const PRELUDE: &str = r#"import { createSignal, createMemo, createStore, untrack } from "solid-js";
import * as S from "solid-js";
import { log } from "solid-equiv";
const [s, setS] = createSignal<any>(true);
const [u, setU] = createSignal(0);
const m = createMemo(() => s());
const [st, setSt] = createStore<any>({ on: true, label: "l" });
const [arr, setArr] = createStore<any>(["a"]);
const hk = { toString: () => String(s()) };
const vk = { valueOf: () => (s() ? 1 : 0) };
let __n = 0;
const NAME = "n";
const NBSP = "a b";
let lv = "l";
const o = { on: true, label: "lab", inner: { k: "v" } };
const ac = { on: true, label: "ac" } as const;
type F = { on: boolean };
const sat = { on: true } satisfies F;
const fz = Object.freeze({ on: true, label: "fz" });
const fzc = Object.freeze({ on: true } as const);
const meth = { on: true, f() { return s(); } };
const w = { on: true };
export const flip = () => { w.on = !w.on; };
const del = { on: true };
export const drop = () => { delete del.on; };
const getter = { get on() { return s(); } };
const viaStore = { inner: st };
const f = () => s();
const k = () => "k";
"#;

/// The phases, in order: the name each count is logged under.
const PHASES: [&str; 6] = ["s", "on", "label", "odd", "arr", "u"];

/// The timer chain and the component (after the probe's own declarations).
fn tail(inner: &str, expression: &str) -> String {
    format!(
        r#"const __states: any[] = [true, false, 0, 1, "", "x", null, undefined, true, false];
const __phases: [string, (v: any, k: number) => void][] = [
  ["s", (v) => setS(v)],
  ["on", (v) => setSt((d: any) => {{ d.on = v; }})],
  ["label", (v, k) => setSt((d: any) => {{ d.label = "l" + k; }})],
  ["odd", (v, k) => setSt((d: any) => {{ d.toString = "t" + k; d.constructor = "c" + k; d.extra = k; d.n = k; }})],
  ["arr", (v, k) => setArr((d: any) => {{ d.push("x" + k); }})],
  ["u", (v, k) => setU(k + 1)],
];
let __k = 0;
const __step = () => {{
  const p = Math.floor(__k / __states.length), i = __k % __states.length;
  if (i === 0) log("count " + (p === 0 ? "mount" : __phases[p - 1][0]) + " " + __n);
  if (p < __phases.length) {{
    __phases[p][1](__states[i], __k);
    __k++;
    setTimeout(__step);
  }}
}};
setTimeout(__step);
function Probe(props: any) {{
  {inner}
  return <div class={{(__n++, {expression})}} />;
}}
export const App = () => <Probe p={{s()}} q={{123}} />;
"#
    )
}

fn module(declarations: &str, expression: &str) -> String {
    format!("{PRELUDE}{declarations}\n{}", tail("", expression))
}

/// Fact C7's probes (`Slots::derived`): (id, declarations in `Probe`'s body, expression). A
/// derived accessor at the module's top level is not followed into `Probe` (a function
/// declaration, hoisted: it may run before the binding is initialized; `C1 local function`).
const DERIVED: &[(&str, &str, &str)] = &[
    (
        "D1 derived accessor",
        "const d1 = () => s();",
        r#"`x ${d1() ? "on" : ""}`"#,
    ),
    (
        "D2 derived memo",
        r#"const dm = () => (m() ? "a" : "b");"#,
        r#""base " + dm()"#,
    ),
    (
        "D3 derived store",
        "const ds = () => st.on;",
        r#"`x ${ds() ? "on" : ""}`"#,
    ),
    (
        "D4 derived store label",
        "const dl = () => st.label;",
        r#""c " + dl()"#,
    ),
    (
        "D5 derived first read",
        "const du = () => u() + (s() ? 1 : 0);",
        r#""c" + du()"#,
    ),
    (
        "D6 derived through derived",
        "const d6a = () => s(); const d6 = () => d6a();",
        r#""c " + (d6() ? "on" : "")"#,
    ),
    (
        "D7 derived conditional body",
        "const d7 = () => (lv ? s() : 0);",
        r#""c " + (d7() ? "on" : "")"#,
    ),
    (
        "D8 derived on a branch",
        "const d8 = () => s();",
        r#"lv ? (d8() ? "on" : "") : """#,
    ),
    (
        "D9 derived passed to untrack",
        "const d9 = () => s(); untrack(d9);",
        r#""c " + (d9() ? "on" : "")"#,
    ),
    (
        "D10 derived negated and joined",
        "const d10 = () => !u();",
        r#"["c", d10() ? "zero" : "", st.label].join(" ")"#,
    ),
    (
        "D11 derived mutual recursion guarded",
        "const d11a = (): any => s() || d11b(); const d11b = (): any => u() > 100 && d11a();",
        r#""c " + (d11a() ? "on" : "")"#,
    ),
    (
        "D12 derived of a prop",
        "const dp = () => props.p;",
        r#""c " + (dp() ? "on" : "")"#,
    ),
    (
        "D14 derived writes before it reads",
        "const dw = () => (setU(7), u());",
        r#""c " + (dw() > 3 ? "on" : "")"#,
    ),
    (
        "D13 derived shadowed",
        "const d13 = () => s(); { const d13 = () => 1; void d13; }",
        r#""c " + (d13() ? "on" : "")"#,
    ),
];

/// The rev5/rev6 probes (`rev5-facts-pr33.md`, `rev6-facts-pr33.md`), in this harness's terms:
/// (id, declarations, expression).
const SEEDS: &[(&str, &str, &str)] = &[
    ("O1 plain const", "", r#""base " + (o.on ? "on" : "")"#),
    (
        "O2 member mutated later",
        "",
        r#""base " + (w.on ? "on" : "")"#,
    ),
    ("O3 getter", "", r#""base " + (getter.on ? "on" : "")"#),
    (
        "O4 method beside on",
        "",
        r#""base " + (meth.on ? "on" : "")"#,
    ),
    ("O4b method call", "", r#""base " + (meth.f() ? "on" : "")"#),
    ("O5 nested", "", r#""base " + o.inner.k"#),
    (
        "O5b nested store",
        "",
        r#""base " + (viaStore.inner.on ? "on" : "")"#,
    ),
    ("O7c freeze literal", "", r#""base " + (fz.on ? "on" : "")"#),
    ("O9 let", "", r#""base " + lv"#),
    (
        "O12 member is a read",
        "const rd = { on: s() };",
        r#""base " + (rd.on ? "on" : "")"#,
    ),
    ("O13 conversion only", "", r#"`${o.label} x`"#),
    (
        "O13b conversion and signal",
        "",
        r#"`${o.label} ${s() ? "a" : ""}`"#,
    ),
    (
        "O14 closed join",
        "",
        r#"[o.label, o.on ? "on" : ""].join(" ")"#,
    ),
    (
        "O15 closed and signal",
        "",
        r#"[o.label, s() ? "on" : ""].join(" ")"#,
    ),
    ("O18 delete", "", r#""base " + (del.on ? "on" : "")"#),
    ("R7 const on", "", r#""base " + (o.on ? "on" : "")"#),
    ("R13 store member", "", r#""base " + (st.on ? "on" : "")"#),
    ("R14 getter object", "", r#"`${getter.on}`"#),
    ("TS1 as const", "", r#""base " + (ac.on ? "on" : "")"#),
    ("TS2 satisfies", "", r#""base " + (sat.on ? "on" : "")"#),
    (
        "TS5 freeze as const",
        "",
        r#""base " + (fzc.on ? "on" : "")"#,
    ),
    (
        "U1 untrack join",
        "",
        r#"[o.label, untrack(() => (s() ? "on" : ""))].join(" ")"#,
    ),
    (
        "U2 untrack plus",
        "",
        r#""base " + untrack(() => (s() ? "on" : ""))"#,
    ),
    (
        "U3 untrack alias",
        "const u2 = untrack;",
        r#""base " + u2(() => (s() ? "on" : ""))"#,
    ),
    (
        "U4 namespace untrack",
        "",
        r#""base " + S.untrack(() => (s() ? "on" : ""))"#,
    ),
    (
        "U7 tracked argument",
        "",
        r#""base " + untrack((s(), () => "x"))"#,
    ),
    (
        "U8 memo over untrack",
        "const um = createMemo(() => untrack(s));",
        r#""base " + (um() ? "on" : "")"#,
    ),
    ("U9 memo tracked", "", r#""base " + (m() ? "on" : "")"#),
    // sol-pr33 #5 and its siblings: a source nothing can change is no proof of a re-run.
    (
        "U11 memo over a constant",
        "const mc = createMemo(() => true);",
        r#""base " + (mc() ? "on" : "")"#,
    ),
    (
        "U12 memo over a snapshot",
        "const init = s(); const ms = createMemo(() => init);",
        r#""base " + (ms() ? "on" : "")"#,
    ),
    (
        "U13 signal without a setter",
        "const [fixed] = createSignal<any>(true);",
        r#""base " + (fixed() ? "on" : "")"#,
    ),
    (
        "U14 signal whose setter is never used",
        "const [idle, setIdle] = createSignal<any>(true);",
        r#""base " + (idle() ? "on" : "")"#,
    ),
    (
        "U15 store without a setter",
        "const [fs] = createStore<any>({ on: true });",
        r#""base " + (fs.on ? "on" : "")"#,
    ),
    (
        "U16 memo over a read never reached",
        "const mn = createMemo(() => false && s());",
        r#""base " + (mn() ? "on" : "")"#,
    ),
    (
        "U17 memo over a memo over untrack",
        "const um = createMemo(() => untrack(s)); const um2 = createMemo(() => um());",
        r#""base " + (um2() ? "on" : "")"#,
    ),
    (
        "U18 memo over a nested function's read",
        "const mf = createMemo(() => () => s());",
        r#""base " + (mf() ? "on" : "")"#,
    ),
    (
        "U19 memo over a memo",
        "const mm = createMemo(() => m());",
        r#""base " + (mm() ? "on" : "")"#,
    ),
    (
        "U20 memo with a block body",
        "const mb = createMemo(() => { const v = s(); return v; });",
        r#""base " + (mb() ? "on" : "")"#,
    ),
    (
        "U21 memo over a signal's alias",
        "const mu = createMemo(() => u());",
        r#""base " + (mu() ? "on" : "")"#,
    ),
    (
        "U10 IIFE untrack",
        "",
        r#""base " + (() => untrack(() => (s() ? "on" : "")))()"#,
    ),
    (
        "U11 untrack beside a read",
        "",
        r#"untrack(() => "a") + (s() ? "b" : "")"#,
    ),
    (
        "J1 basic join",
        "",
        r#"["base", s() ? "on" : ""].join(" ")"#,
    ),
    (
        "J5b filter Boolean",
        "",
        r#"["base", s() && "on"].filter(Boolean).join(" ")"#,
    ),
    ("J7 const join", "", r#"["base", NAME].join(" ")"#),
    (
        "J10 && without filter",
        "",
        r#"["base", s() && "on"].join(" ")"#,
    ),
    (
        "T1 String of const",
        "",
        r#"String(NBSP) + (s() ? " on" : "")"#,
    ),
    (
        "T2 trim of const",
        "",
        r#"NBSP.trim() + (s() ? " on" : "")"#,
    ),
    ("T3 String literal", "", r#"String("a b")"#),
    ("P1 props member", "", r#""base " + (props.p ? "on" : "")"#),
    (
        "P2 props in join",
        "",
        r#"["base", props.p ? "on" : ""].join(" ")"#,
    ),
    ("C1 local function", "", r#""base " + (f() ? "on" : "")"#),
    ("C2 conditional read", "", r#"lv && (s() ? "on" : "")"#),
    (
        "C3 decided branch",
        "const OFF = false;",
        r#"OFF && s() ? "on" : "off""#,
    ),
    (
        "C4 typeof global",
        "",
        r#"typeof window === "undefined" ? "server" : "client""#,
    ),
    (
        "C5 unrelated read only",
        "",
        r#""base " + (u() > 100 ? "x" : "")"#,
    ),
    // ---- PR #68 review, finding 1: a function passed on from a literal (D16-D20) ----------
    (
        "D16 function alias",
        r#"const fo = { f() {} };
const fal: any = fo.f;
Object.defineProperty(fal, "x", { get: s });"#,
        r#"(fo.f as any).x ? "a" : "b""#,
    ),
    (
        "D17 frozen function alias",
        r#"const ff = Object.freeze({ f() {} });
const ffa: any = ff.f;
Object.defineProperty(ffa, "x", { get: s });"#,
        r#"(ff.f as any).x ? "a" : "b""#,
    ),
    (
        "D18 prototype alias",
        r#"const fp = { f: function () {} };
const fpp: any = fp.f.prototype;
Object.defineProperty(fpp, "x", { get: s });"#,
        r#"fp.f.prototype.x ? "a" : "b""#,
    ),
    (
        "D19 function in an array",
        r#"const fa = [function () {}];
const fa0: any = fa[0];
Object.defineProperty(fa0, "x", { get: s });"#,
        r#"(fa[0] as any).x ? "a" : "b""#,
    ),
    (
        "D20 nested object alias",
        r#"const ne = { inner: { k: "v" } };
const nei = ne.inner;
Object.defineProperty(nei, "k", { get: s });"#,
        r#"ne.inner.k ? "a" : "b""#,
    ),
    (
        "D21 method defines a getter",
        r#"const sm: any = { on: true, f() { Object.defineProperty(this, "on", { get: s }); } };
sm.f();"#,
        r#"sm.on ? "a" : "b""#,
    ),
    (
        "D22 defineProperties",
        r#"const dp = { on: true };
Object.defineProperties(dp, { on: { get: s } });"#,
        r#"dp.on ? "a" : "b""#,
    ),
    (
        "D23 function through bind",
        r#"const fb: any = { f() {} };
Object.defineProperty(fb.f.bind(null).constructor.prototype, "pr68", { get: s, configurable: true });"#,
        r#"fb.f.pr68 ? "a" : "b""#,
    ),
    (
        "D24 function member written",
        r#"const fw: any = { f() {} };
const fwf = fw.f;
fwf.toString = () => String(s());"#,
        r#"`${fw.f}`"#,
    ),
    (
        "D25 primitive passed on",
        r#"const pe = { label: "x", inner: { k: "v" } };
const pk = pe.inner.k;"#,
        r#"pe.inner.k + pk"#,
    ),
    // Review of #73/#65, blocker 1: the alias reaches the object behind a numeric key that
    // JavaScript spells `1000000000000000.2` (Rust's shortest digits break the tie to
    // `...0.3`), under either spelling; a whole number names its key exactly.
    (
        "D28 numeric key alias",
        r#"const nk: any = { 1000000000000000.25: { k: "v" } };
const nki = nk["1000000000000000.2"];
Object.defineProperty(nki, "k", { get: s });"#,
        r#"nk["1000000000000000.2"].k ? "a" : "b""#,
    ),
    (
        "D29 numeric lookup alias",
        r#"const nl: any = { "1000000000000000.2": { k: "v" } };
const nli = nl[1000000000000000.25];
Object.defineProperty(nli, "k", { get: s });"#,
        r#"nl["1000000000000000.2"].k ? "a" : "b""#,
    ),
    (
        "D30 whole-number key passed on",
        r#"const nw: any = { 1: "x", 2: { k: "v" } };
const nwk = nw[1];"#,
        r#"nw[1] + nwk"#,
    ),
    (
        "D26 function member only read",
        r#"const fr = { on: true, f() { return s(); } };"#,
        r#"(fr.f as any).x ? "a" : fr.on ? "b" : "c""#,
    ),
    (
        "D27 destructured function",
        r#"const fd = { f() {} };
const { f: fdf }: any = fd;
Object.defineProperty(fdf, "x", { get: s });"#,
        r#"(fd.f as any).x ? "a" : "b""#,
    ),
    // ---- Finding 2: spreads and conversions run user code (E10, E15-E17) -------------------
    (
        "E10 spread getter",
        "",
        r#"Boolean({ ...{ get x() { return s(); } } }) ? "a" : "b""#,
    ),
    (
        "E15 copied conversion",
        "",
        r#"String({ ...{ toString: () => String(s()) } })"#,
    ),
    (
        "E16 inherited conversion",
        "",
        r#"String({ __proto__: { toString: () => String(s()) } })"#,
    ),
    (
        "E17 untrack result converted",
        "",
        r#"String(untrack(() => ({ toString: () => String(s()) })))"#,
    ),
    ("E17b untrack inside", "", r#"untrack(() => String(s()))"#),
    (
        "E18 computed conversion key",
        r#"const TS = "toString";"#,
        r#"String({ [TS]: () => String(s()) })"#,
    ),
    (
        "E19 symbol conversion",
        "",
        r#"`${{ [Symbol.toPrimitive]: () => String(s()) }}`"#,
    ),
    (
        "E20 method conversion",
        "",
        r#"`${{ valueOf() { return s() ? 1 : 0; }, toString: undefined }}`"#,
    ),
    (
        "E21 global accessor typeof",
        r#"Object.defineProperty(globalThis, "PR68Global", { get: s, configurable: true });
declare const PR68Global: any;"#,
        r#"typeof PR68Global"#,
    ),
    (
        "E22 global accessor read",
        r#"Object.defineProperty(globalThis, "PR68Other", { get: s, configurable: true });
declare const PR68Other: any;"#,
        r#"PR68Other ? "a" : "b""#,
    ),
    (
        "E23 spread of a store",
        "",
        r#"Boolean({ ...st }) ? "a" : "b""#,
    ),
    (
        "E24 spread of props",
        "",
        r#"Boolean({ ...props }) ? "a" : "b""#,
    ),
    (
        "E25 array spread of a store",
        "",
        r#"[...arr].length > 100 ? "a" : "b""#,
    ),
    (
        "E26 untrack primitive converted",
        "",
        r#""base " + untrack(() => (s() ? "on" : ""))"#,
    ),
    (
        "E27 untrack object member",
        "",
        r#"untrack(() => st).on ? "a" : "b""#,
    ),
    (
        "E28 untrack object in",
        "",
        r#""on" in untrack(() => st) ? "a" : "b""#,
    ),
    ("E29 in a store", "", r#""extra" in st ? "a" : "b""#),
    // ---- Finding 3: optional chains, static props, logical assignment (E05-E09) ------------
    ("E05 dead optional key", "", r#"(o as any).missing?.[s()]"#),
    (
        "E06 dead optional call",
        "const fnull: any = null;",
        r#"fnull?.(s())"#,
    ),
    ("E07 live optional key", "", r#"(o.inner as any)?.[s()]"#),
    (
        "E08 dead optional later key",
        "",
        r#"(o as any).missing?.a.b[s()]"#,
    ),
    (
        "E08b dead optional later call",
        "",
        r#"(o as any).missing?.a.b(s())"#,
    ),
    (
        "E08c parenthesized chain",
        "",
        r#"((o as any).inner?.k)[s()]"#,
    ),
    ("E09 static prop", "", r#"props.q ? "a" : "b""#),
    ("E09b dynamic prop", "", r#"props.p ? "a" : "b""#),
    (
        "E30 logical assignment",
        "let la: any = 1;",
        r#"(la ||= s())"#,
    ),
    (
        "E31 nullish assignment",
        "let na: any = 1;",
        r#"(na ??= s())"#,
    ),
    ("E32 optional store read", "", r#"st?.on ? "a" : "b""#),
    ("E33 optional accessor call", "", r#"s?.() ? "a" : "b""#),
    (
        "E34 prefix then key",
        "const ox = { x: {} as any };",
        r#"ox.x[s()]"#,
    ),
    // ---- A store's members that are not data ----------------------------------------------
    ("S1 store toString", "", r#"st.toString ? "a" : "b""#),
    ("S2 store constructor", "", r#"st.constructor ? "a" : "b""#),
    ("S3 store absent member", "", r#"st.extra ? "a" : "b""#),
    ("S4 store computed member", "", r#"st[NAME] ? "a" : "b""#),
    ("S5 array store length", "", r#"arr.length > 3 ? "a" : "b""#),
    ("S6 array store method read", "", r#"arr.map ? "a" : "b""#),
    ("S7 array store item", "", r#"arr[1] ? "a" : "b""#),
    ("S8 array store join", "", r#"arr.join(" ")"#),
    ("S9 store nested", "", r#"st.label.length > 2 ? "a" : "b""#),
    (
        "S10 store hasOwnProperty",
        "",
        r#"st.hasOwnProperty ? "a" : "b""#,
    ),
];

/// Closed data, asked directly (`Calls::data`): (probe id, binding, whether it is closed).
const DATA: &[(&str, &str, bool)] = &[
    ("O1 plain const", "o", true),
    ("O2 member mutated later", "w", true),
    ("O3 getter", "getter", false),
    ("O4 method beside on", "meth", true),
    ("O5b nested store", "viaStore", false),
    ("O7c freeze literal", "fz", true),
    ("TS1 as const", "ac", true),
    ("TS2 satisfies", "sat", true),
    ("TS5 freeze as const", "fzc", true),
    ("O18 delete", "del", true),
    ("D16 function alias", "fo", false),
    ("D17 frozen function alias", "ff", false),
    ("D18 prototype alias", "fp", false),
    ("D19 function in an array", "fa", false),
    ("D20 nested object alias", "ne", false),
    ("D21 method defines a getter", "sm", false),
    ("D22 defineProperties", "dp", false),
    ("D23 function through bind", "fb", false),
    ("D24 function member written", "fw", false),
    ("D25 primitive passed on", "pe", true),
    ("D26 function member only read", "fr", true),
    ("D27 destructured function", "fd", false),
    ("D28 numeric key alias", "nk", false),
    ("D29 numeric lookup alias", "nl", false),
    ("D30 whole-number key passed on", "nw", true),
];

/// The probes of sources nothing can change (see the module documentation), by id.
const UNCHANGING: &[&str] = &[
    "U8 memo over untrack",
    "U11 memo over a constant",
    "U12 memo over a snapshot",
    "U13 signal without a setter",
    "U14 signal whose setter is never used",
    "U15 store without a setter",
    "U16 memo over a read never reached",
    "U17 memo over a memo over untrack",
    "U18 memo over a nested function's read",
];

/// Leaves for the generator: (name, expression).
const LEAVES: &[(&str, &str)] = &[
    ("literal", r#""a""#),
    ("const", "NAME"),
    ("const NBSP", "NBSP"),
    ("let", "lv"),
    ("closed", "o.label"),
    ("closed bool", "o.on"),
    ("as const", "ac.label"),
    ("satisfies", "sat.on"),
    ("frozen", "fz.label"),
    ("written closed", "w.on"),
    ("method beside", "meth.on"),
    ("signal", "s()"),
    ("memo", "m()"),
    ("store", "st.on"),
    ("store label", "st.label"),
    ("array store", "arr.length"),
    ("props", "props.p"),
    ("static prop", "props.q"),
    ("conversion object", "hk"),
    ("valueOf object", "vk"),
    ("untrack object", "untrack(() => hk)"),
    ("untrack primitive", r#"untrack(() => (s() ? "y" : "n"))"#),
    ("object literal", "{ a: 1 }"),
    ("hook literal", "{ toString: () => String(s()) }"),
    ("spread literal", "{ ...{ toString: () => String(s()) } }"),
    ("optional dead", "(o as any).missing?.[s()]"),
    ("untrack", "untrack(() => s())"),
    ("untrack ref", "untrack(s)"),
    ("namespace untrack", "S.untrack(s)"),
    ("local call", "f()"),
    ("getter", "getter.on"),
    ("typeof", "typeof window"),
    ("template", "`t${NAME}`"),
    ("join", r#"[NAME, "x"].join(" ")"#),
    ("String", "String(NAME)"),
];

/// Combinators for the generator: `{}` is the leaf.
const COMBINATORS: &[&str] = &[
    "{}",
    r#""base " + {}"#,
    "`x ${{}} y`",
    r#"{} ? "a" : "b""#,
    r#"({}) && "on""#,
    r#"[{}, "c"].join(" ")"#,
    r#"[{}, "c"].filter(Boolean).join(" ")"#,
    "String({})",
    r#""k" + ({} ? " on" : "")"#,
    // Every other conversion (a comparison, a loose equality, a unary, a computed key, the
    // left of `in`, `Number`) and the positions that convert nothing.
    r#"({}) < "b" ? "lt" : "ge""#,
    r#"({}) == "x" ? "eq" : "ne""#,
    r#"({}) === "x" ? "eq" : "ne""#,
    r#"+({}) > 0 ? "pos" : "not""#,
    r#"-({}) < 0 ? "neg" : "not""#,
    r#"(o as any)[{}] ? "has" : "not""#,
    r#"({ [{} as any]: 1 }) ? "obj" : """#,
    r#"(({}) as any) in o ? "in" : "out""#,
    r#"Number({}) > 0 ? "num" : "nan""#,
    r#"Boolean({}) ? "t" : "f""#,
    r#"typeof ({}) === "string" ? "s" : "o""#,
    r#"({}) == null ? "nil" : "val""#,
    r#"(({}) || "x") + "!""#,
    r#"(({}) ?? "x") + "!""#,
    r#"[[{}]] + "!""#,
    r#"`${[{}].filter(Boolean)}`"#,
];

/// Every probe: (id, module source).
fn probes() -> Vec<(String, String)> {
    let mut probes: Vec<(String, String)> = SEEDS
        .iter()
        .map(|(id, declarations, expression)| ((*id).to_owned(), module(declarations, expression)))
        .collect();
    for (leaf, value) in LEAVES {
        for (index, combinator) in COMBINATORS.iter().enumerate() {
            let expression = combinator.replace("{}", value);
            probes.push((format!("G {leaf} #{index}"), module("", &expression)));
        }
    }
    for (id, inner, expression) in DERIVED {
        probes.push((
            (*id).to_owned(),
            format!("{PRELUDE}\n{}", tail(inner, expression)),
        ));
    }
    // Pairs: every leaf beside a decided one and beside a tracked one.
    for (left, value) in LEAVES {
        for (right, other) in [("closed", "o.label"), ("signal", "s()"), ("const", "NAME")] {
            let expression = format!(r#"{value} + " " + {other}"#);
            probes.push((format!("G {left} + {right}"), module("", &expression)));
        }
    }
    probes
}

/// The fact's answer for the probe's `EXPR` (the second operand of the class's sequence), the
/// phase that writes its evidence's own source (`None` when nothing the chain writes does),
/// and `Calls::data` of the binding named `binding`.
struct Answer {
    fact: Reruns,
    phase: Option<&'static str>,
    data: Option<Data>,
    /// A derived accessor's read (`Slots::derived`, fact C7), and the phase that writes it.
    derived: Option<(Evidence, Option<&'static str>)>,
}

/// The phase that writes what `evidence` reads: by its binding, and for the store its member.
fn phase(name: &str, text: &str) -> Option<&'static str> {
    Some(match name {
        "s" | "m" | "mm" | "mb" => "s",
        "u" | "mu" => "u",
        "arr" => "arr",
        "st" if text.starts_with("st.on") || text.starts_with("st?.on") => "on",
        "st" if text.starts_with("st.label") => "label",
        "st" => "odd",
        _ => return None,
    })
}

fn answer(source: &str, binding: Option<&str>) -> Answer {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    let origins = Origins::find(&module.program, &scoping, &imports);
    let inputs = Inputs {
        scoping: &scoping,
        calls: &calls,
        values: &values,
        origins: &origins,
        imports: &imports,
        program: Some(&module.program),
    };
    struct Find<'s, 'f> {
        inputs: &'s Inputs<'f>,
        evaluation: Evaluation,
        found: Option<Reruns>,
        slots: Option<Slots>,
    }
    impl<'a> Visit<'a> for Find<'_, '_> {
        fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
            if attribute.is_identifier("class")
                && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                && let Some(expression) = container.expression.as_expression()
                && let Expression::SequenceExpression(sequence) = expression.get_inner_expression()
            {
                self.found = Some(self.evaluation.of(self.inputs, &sequence.expressions[1]));
                self.slots = Some(self.evaluation.slots(self.inputs, &sequence.expressions[1]));
            }
            walk::walk_jsx_attribute(self, attribute);
        }
    }
    let mut find = Find {
        inputs: &inputs,
        evaluation: Evaluation::new(),
        found: None,
        slots: None,
    };
    find.visit_program(&module.program);
    let fact = find.found.expect("the probe's class expression");
    let phase = match fact {
        Reruns::Yes(evidence) => phase(
            scoping.symbol_name(evidence.symbol),
            &source[evidence.span.start as usize..evidence.span.end as usize],
        ),
        _ => None,
    };
    let data = binding.map(|binding| {
        let symbol = scoping
            .symbol_ids()
            .find(|&symbol| {
                scoping.symbol_name(symbol) == binding
                    && scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
            })
            .unwrap_or_else(|| panic!("no binding {binding}"));
        calls.data(symbol)
    });
    let derived = find.slots.and_then(|slots| slots.derived).map(|evidence| {
        let read = self::phase(
            scoping.symbol_name(evidence.symbol),
            &source[evidence.span.start as usize..evidence.span.end as usize],
        );
        (evidence, read)
    });
    Answer {
        fact,
        phase,
        data,
        derived,
    }
}

/// The counts a scenario logged: after the mount, then after each phase.
fn counted(logs: &serde_json::Value, scenario: &str) -> Option<Vec<(String, u64)>> {
    let (_, lines) = logs
        .as_object()?
        .iter()
        .find(|(name, _)| name.starts_with(scenario))?;
    let counts: Vec<(String, u64)> = lines
        .as_array()?
        .iter()
        .filter_map(|line| {
            let (phase, count) = line
                .as_str()?
                .strip_prefix("order log count ")?
                .split_once(' ')?;
            Some((phase.to_owned(), count.parse().ok()?))
        })
        .collect();
    (counts.len() == PHASES.len() + 1).then_some(counts)
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn evaluation_agrees_with_the_runtime() {
    let ours = Backend::parse("ours").unwrap();
    let probes = probes();
    let cases: Vec<CaseInput> = probes
        .iter()
        .enumerate()
        .map(|(index, (_, source))| {
            CaseInput::single(Input {
                path: format!("evaluation/{index}.tsx").into(),
                filename: format!("evaluation-{index}.tsx"),
                source: source.clone(),
                kind: InputKind::Jsx,
            })
        })
        .collect();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 8,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let results = run(&cases, &config);
    let (mut yes, mut no, mut unknown) = (0usize, 0usize, 0usize);
    let (mut closed, mut open) = (0usize, 0usize);
    let mut reran_unknown = 0usize;
    let mut unchanging = 0usize;
    let mut derived_reads = 0usize;
    let mut failures = Vec::new();
    for ((id, source), result) in probes.iter().zip(&results) {
        assert!(!result.crashed(), "{id}: {:?}", result.crash);
        let expected = DATA.iter().find(|(probe, _, _)| probe == id);
        let Answer {
            fact,
            phase,
            data,
            derived,
        } = answer(source, expected.map(|(_, binding, _)| *binding));
        if let Some((evidence, read)) = derived {
            derived_reads += 1;
            if read.is_none() {
                failures.push(format!(
                    "{id}: the derived read `{}` is no source the chain writes",
                    evidence_name(source, evidence.span)
                ));
            }
        }
        let line = source
            .lines()
            .find(|line| line.contains("class={"))
            .unwrap_or_default();
        if let (Some((_, binding, expected)), Some(data)) = (expected, data) {
            let is_closed = matches!(data, Data::Closed(_));
            if is_closed != *expected {
                failures.push(format!(
                    "{id}: `{binding}` is {data:?}, the probe says closed: {expected}"
                ));
            }
            if is_closed {
                closed += 1;
            } else {
                open += 1;
            }
        }
        let logs = result.logs.as_ref().expect("the logs");
        for scenario in ["client a:dom", "hydrate a:domH"] {
            let Some(counts) = counted(logs, scenario) else {
                failures.push(format!("{id} ({scenario}): no counts logged\n{line}"));
                continue;
            };
            let last = counts.last().expect("a count").1;
            let rose = |phase: &str| {
                counts
                    .windows(2)
                    .any(|pair| pair[1].0 == phase && pair[1].1 > pair[0].1)
            };
            let held = match fact {
                // An evidence no phase writes fails below.
                Reruns::Yes(_) => phase.is_some_and(rose),
                Reruns::No(_) => last == 1,
                Reruns::Unknown(_) => true,
            };
            if !held {
                failures.push(format!(
                    "{id} ({scenario}): {fact:?} (its source's phase: {phase:?}) but the counts are {counts:?}\n{line}"
                ));
            }
            // A derived accessor's read re-runs the expression when its source is written.
            if let Some((evidence, read)) = derived
                && !read.is_some_and(rose)
            {
                failures.push(format!(
                    "{id} ({scenario}): derived read {evidence:?} (its phase: {read:?}) but the counts are {counts:?}\n{line}"
                ));
            }
            if matches!(data, Some(Data::Closed(_))) && last != 1 {
                failures.push(format!(
                    "{id} ({scenario}): closed data, but the counts are {counts:?}\n{line}"
                ));
            }
            if matches!(fact, Reruns::Unknown(_)) && last > 1 && scenario == "client a:dom" {
                reran_unknown += 1;
            }
            if UNCHANGING.contains(&id.as_str()) && last != 1 {
                failures.push(format!(
                    "{id} ({scenario}): a source nothing changes, but the counts are {counts:?}\n{line}"
                ));
            }
        }
        if UNCHANGING.contains(&id.as_str()) {
            unchanging += 1;
            if !matches!(
                fact,
                Reruns::Unknown(why) if why.kind == solid_semantic::evaluation::Undecided::Unchanging
            ) {
                failures.push(format!(
                    "{id}: a source nothing changes is {fact:?}, not `Unchanging`\n{line}"
                ));
            }
        }
        match fact {
            Reruns::Yes(evidence) => {
                yes += 1;
                let name = evidence_name(source, evidence.span);
                if phase.is_none() {
                    failures.push(format!(
                        "{id}: the evidence `{name}` is no source the chain writes\n{line}"
                    ));
                }
            }
            Reruns::No(_) => no += 1,
            Reruns::Unknown(_) => unknown += 1,
        }
    }
    eprintln!(
        "evaluation: {} probes, {yes} Yes, {no} No, {unknown} Unknown ({reran_unknown} of them re-ran); closed data: {closed} closed, {open} declined",
        probes.len()
    );
    eprintln!("evaluation: {derived_reads} derived reads (fact C7)");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Fact C7's probes: D1-D5 and D10 are followed (D11a's body calls another accessor).
    assert!(derived_reads >= 6, "{derived_reads} derived reads");
    // Not vacuous: both answers are decided on many probes, and both kinds of data.
    assert!(yes >= 60 && no >= 60, "{yes} Yes, {no} No");
    assert!(closed >= 8 && open >= 8, "{closed} closed, {open} declined");
    assert!(DATA.len() == closed + open, "a DATA probe is missing");
    assert_eq!(
        unchanging,
        UNCHANGING.len(),
        "an UNCHANGING probe is missing"
    );
}

/// The text of an evidence's read.
fn evidence_name(source: &str, span: oxc_span::Span) -> &str {
    &source[span.start as usize..span.end as usize]
}
