//! Per-prop constancy (`solid_semantic::prop_constancy`, facts-gaps F12/L7, #145) against Solid
//! 2.0.4: a rule that drops its props-premise report where every render site passes a constant
//! or a value the compiler writes plain, and keeps it where one site does not.
//!
//! Each probe is a module whose component reads its props once (side A: a `const` of a prop, a
//! destructured parameter, an early return on a prop), against the same module reading them
//! where they are used (side B), run by this compiler in the fresh client (DOM, with the
//! harness's update step), the server (SSR, hydratable SSR) and the client hydrating its own
//! server's HTML. A timer the harness fires once the first render settles writes the module's
//! signal (`"OLD"` becomes `"NEW"`); every module shows that signal, so the write is seen.
//!
//! - **Dropped** (the rule silent): the component is rendered only by this module's tags, each
//!   passing a literal, a module constant, text children or nothing at the key; `merge`'s
//!   default is a literal. Or (#145) each passing a value the compiler writes as a plain data
//!   property: a keyed `<For>`'s item, a `<Show keyed>` parameter, a forwarded `ctx={ctx}`, a
//!   `let` the timer reassigns. The sides do not differ anywhere: the prop never changes.
//! - **Kept** (reported): one tag passes the signal at the key, a tag spreads an object whose
//!   getter reads it, a site's value under `merge` reads it, children are an expression of it,
//!   the component writes its own prop (directly, through `Object.assign`, or a helper it hands
//!   the props object to: opus-pr151 B1). The sides differ:
//!   side A keeps `"OLD"` (or the branch taken first).
//! - #149: a `const` holding one of two values chosen from a prop (`Settled::Fixed`) decides a
//!   return as a snapshot (reported: the sides differ; no fix is offered), and never changes
//!   once passed on to a tag, behind a getter too (dropped). A `const` declared outside the
//!   component, or over closed data or a constant prop, never changes during its life
//!   (dropped).
//!
//! Where the rule offers a fix, side B is that fix (`FIX`: each suggestion, applied), never a
//! program written beside it (#149 B3).
//!
//! `solid/no-module-scope-reactive-primitive` does not ask the fact: a constant prop written
//! into module-scope state still leaks between requests (`no_module_scope_reactive_primitive.rs`,
//! its constant-prop probes).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

/// A probe: its rule, side A (read once), side B (read where used), and whether the rule
/// reports A (the sides must then differ; silent: they must not).
struct Probe {
    name: &'static str,
    rule: &'static str,
    once: &'static str,
    live: &'static str,
    reported: bool,
    /// The differences expected in the crossed hydrations (one side's server HTML, the other
    /// side's client), by scenario, category and digest: any other difference counts. Only for
    /// a function called directly (`Card({ … })`, `ROWS.map(Row)`): it has no owner of its
    /// own, so its render effects are its caller's children, and Solid 2.0.4 numbers hydration
    /// keys by the owner tree: side B's live read (`{props.title}`, an effect) shifts the
    /// caller's later keys, side A's value inserted once does not, so each side's markup
    /// hydrates only under its own client (rows lost, a handler with them). Pinned exactly, so
    /// that a new crossed difference still fails (opus-pr159 S1).
    crossed: &'static [(&'static str, &'static str, &'static str)],
}

/// A probe's side B that is the rule's own fix on side A: each suggestion it makes, applied.
const FIX: &str = "<the rule's fix>";

/// The module's signal, written once by the harness's timer, and shown by `App`.
const SIGNAL: &str = r#"import { createSignal, merge } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
const LABEL = "label";
"#;

const PROBES: &[Probe] = &[
    // facts-gaps L7.
    Probe {
        name: "l7-literals",
        rule: "solid/reactivity",
        once: r#"function Label(props) { const text = props.text; return <b>{text}</b>; }
export const App = () => <p><Label text="hello" /><Label text={LABEL} /><Label />{t()}</p>;
"#,
        live: r#"function Label(props) { return <b>{props.text}</b>; }
export const App = () => <p><Label text="hello" /><Label text={LABEL} /><Label />{t()}</p>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "l7-one-expression",
        rule: "solid/reactivity",
        once: r#"function Label(props) { const text = props.text; return <b>{text}</b>; }
export const App = () => <p><Label text="hello" /><Label text={t()} /></p>;
"#,
        live: r#"function Label(props) { return <b>{props.text}</b>; }
export const App = () => <p><Label text="hello" /><Label text={t()} /></p>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "l7-spread",
        rule: "solid/reactivity",
        once: r#"function Label(props) { const text = props.text; return <b>{text}</b>; }
const o = { get text() { return t(); } };
export const App = () => <p><Label text="hello" /><Label {...o} /></p>;
"#,
        live: r#"function Label(props) { return <b>{props.text}</b>; }
const o = { get text() { return t(); } };
export const App = () => <p><Label text="hello" /><Label {...o} /></p>;
"#,
        reported: true,
        crossed: &[],
    },
    // #145: values the compiler passes plain.
    Probe {
        name: "plain-keyed-for-item",
        rule: "solid/reactivity",
        once: r#"import { For } from "solid-js";
function Label(props) { const text = props.text; return <li>{text}</li>; }
export const App = () => <ul><For each={[t(), "x"]}>{(item) => <Label text={item} />}</For></ul>;
"#,
        live: r#"import { For } from "solid-js";
function Label(props) { return <li>{props.text}</li>; }
export const App = () => <ul><For each={[t(), "x"]}>{(item) => <Label text={item} />}</For></ul>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "plain-keyed-show",
        rule: "solid/reactivity",
        once: r#"import { Show } from "solid-js";
function Editor(props) { const id = props.id; return <b>{id}</b>; }
export const App = () => <p><Show when={t()} keyed>{(id) => <Editor id={id} />}</Show></p>;
"#,
        live: r#"import { Show } from "solid-js";
function Editor(props) { return <b>{props.id}</b>; }
export const App = () => <p><Show when={t()} keyed>{(id) => <Editor id={id} />}</Show></p>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "plain-forwarded-ctx",
        rule: "solid/reactivity",
        once: r#"import { For, Show } from "solid-js";
function Tree(props) { const ctx = props.ctx; return <i>{ctx.name(props.node)}<For each={props.node.kids}>{(kid) => <Tree ctx={ctx} node={kid} />}</For></i>; }
const root = () => ({ n: t(), kids: [{ n: "a", kids: [] }, { n: "b", kids: [] }] });
export const App = () => <p><Show when={root()} keyed>{(r) => <Tree ctx={{ name: (n) => n.n + "/" + t() }} node={r} />}</Show></p>;
"#,
        live: r#"import { For, Show } from "solid-js";
function Tree(props) { return <i>{props.ctx.name(props.node)}<For each={props.node.kids}>{(kid) => <Tree ctx={props.ctx} node={kid} />}</For></i>; }
const root = () => ({ n: t(), kids: [{ n: "a", kids: [] }, { n: "b", kids: [] }] });
export const App = () => <p><Show when={root()} keyed>{(r) => <Tree ctx={{ name: (n) => n.n + "/" + t() }} node={r} />}</Show></p>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "plain-let-reassigned",
        rule: "solid/reactivity",
        once: r#"let v = "first";
setTimeout(() => { v = "second"; });
function Label(props) { const text = props.text; return <b>{text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        live: r#"let v = "first";
setTimeout(() => { v = "second"; });
function Label(props) { return <b>{props.text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "plain-prop-written",
        rule: "solid/reactivity",
        once: r#"let v = "first";
function Label(props) { const text = props.text; props.text = "second"; return <b>{text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        live: r#"let v = "first";
function Label(props) { props.text = "second"; return <b>{props.text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        reported: true,
        crossed: &[],
    },
    // opus-pr151 B1: a write not through `props.k = …`.
    Probe {
        name: "plain-prop-object-assign",
        rule: "solid/reactivity",
        once: r#"let v = "first";
function Label(props) { const text = props.text; Object.assign(props, { text: "second" }); return <b>{text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        live: r#"let v = "first";
function Label(props) { Object.assign(props, { text: "second" }); return <b>{props.text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "plain-prop-handed-to-helper",
        rule: "solid/reactivity",
        once: r#"let v = "first";
function mut(o) { o.text = "second"; }
function Label(props) { const text = props.text; mut(props); return <b>{text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        live: r#"let v = "first";
function mut(o) { o.text = "second"; }
function Label(props) { mut(props); return <b>{props.text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        reported: true,
        crossed: &[],
    },
    // The lone spread of a component tag: the compiler passes the object itself, which the
    // child writes (here the module's constant object, spread at the parent's only tag); a
    // read after the write sees it (side B re-reads when the signal changes).
    Probe {
        name: "spread-const-forwarded-and-written",
        rule: "solid/reactivity",
        once: r#"const shared = { text: "first" };
function Kid(k) { k.text = "second"; return <i />; }
function Label(props) { const text = props.text; return <b><Kid {...props} />{t() && text}</b>; }
export const App = () => <p><Label {...shared} />{t()}</p>;
"#,
        live: r#"const shared = { text: "first" };
function Kid(k) { k.text = "second"; return <i />; }
function Label(props) { return <b><Kid {...props} />{t() && props.text}</b>; }
export const App = () => <p><Label {...shared} />{t()}</p>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "spread-const-forwarded-comment-child",
        rule: "solid/reactivity",
        once: r#"const shared = { text: "first" };
const none = undefined;
function Kid(k) { k.text = "second"; return <i />; }
function Label(props) { const text = props.text; return <b><Kid {...props}>{/* c */}</Kid>{t() && text}</b>; }
export const App = () => <p><Label {...shared} />{t()}</p>;
"#,
        live: r#"const shared = { text: "first" };
const none = undefined;
function Kid(k) { k.text = "second"; return <i />; }
function Label(props) { return <b><Kid {...props}>{/* c */}</Kid>{t() && props.text}</b>; }
export const App = () => <p><Label {...shared} />{t()}</p>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "spread-const-forwarded-newline-child",
        rule: "solid/reactivity",
        once: r#"const shared = { text: "first" };
const none = undefined;
function Kid(k) { k.text = "second"; return <i />; }
function Label(props) { const text = props.text; return <b><Kid {...props}>
</Kid>{t() && text}</b>; }
export const App = () => <p><Label {...shared} />{t()}</p>;
"#,
        live: r#"const shared = { text: "first" };
const none = undefined;
function Kid(k) { k.text = "second"; return <i />; }
function Label(props) { return <b><Kid {...props}>
</Kid>{t() && props.text}</b>; }
export const App = () => <p><Label {...shared} />{t()}</p>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "spread-const-forwarded-merge-falsy",
        rule: "solid/reactivity",
        once: r#"const shared = { text: "first" };
const none = undefined;
function Kid(k) { k.text = "second"; return <i />; }
function Label(props) { const text = props.text; return <b><Kid {...props} {...none} />{t() && text}</b>; }
export const App = () => <p><Label {...shared} />{t()}</p>;
"#,
        live: r#"const shared = { text: "first" };
const none = undefined;
function Kid(k) { k.text = "second"; return <i />; }
function Label(props) { return <b><Kid {...props} {...none} />{t() && props.text}</b>; }
export const App = () => <p><Label {...shared} />{t()}</p>;
"#,
        reported: true,
        crossed: &[],
    },
    // The same through #151's plain values: `v` passed plain, the object handed to `Kid`
    // through `merge`'s one truthy source.
    Probe {
        name: "plain-forwarded-merge-falsy",
        rule: "solid/reactivity",
        once: r#"let v = "first";
const none = undefined;
function Kid(k) { k.text = "second"; return <i />; }
function Label(props) { const text = props.text; return <b><Kid {...props} {...none} />{t() && text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        live: r#"let v = "first";
const none = undefined;
function Kid(k) { k.text = "second"; return <i />; }
function Label(props) { return <b><Kid {...props} {...none} />{t() && props.text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "plain-destructured-object-assign",
        rule: "solid/no-destructure",
        once: r#"let v = "first";
function Card(props) { const { title } = props; Object.assign(props, { title: "second" }); return <h1>{title}</h1>; }
export const App = () => <div><Card title={v} />{t()}</div>;
"#,
        live: r#"let v = "first";
function Card(props) { Object.assign(props, { title: "second" }); return <h1>{props.title}</h1>; }
export const App = () => <div><Card title={v} />{t()}</div>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "merge-defaults",
        rule: "solid/reactivity",
        once: r#"function Mod(props) { const m = merge({ size: "two" }, props); const size = m.size; return <i>{size}</i>; }
export const App = () => <p><Mod /><Mod size="three" />{t()}</p>;
"#,
        live: r#"function Mod(props) { const m = merge({ size: "two" }, props); return <i>{m.size}</i>; }
export const App = () => <p><Mod /><Mod size="three" />{t()}</p>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "merge-site-expression",
        rule: "solid/reactivity",
        once: r#"function Mod(props) { const m = merge({ size: "two" }, props); const size = m.size; return <i>{size}</i>; }
export const App = () => <p><Mod /><Mod size={t()} /></p>;
"#,
        live: r#"function Mod(props) { const m = merge({ size: "two" }, props); return <i>{m.size}</i>; }
export const App = () => <p><Mod /><Mod size={t()} /></p>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "destructured-literals",
        rule: "solid/no-destructure",
        once: r#"function Card({ title, n = 1 }) { return <h1>{title} {n}</h1>; }
export const App = () => <div><Card title="a" /><Card title="b" n={2} />{t()}</div>;
"#,
        live: r#"function Card(props) { return <h1>{props.title} {props.n ?? 1}</h1>; }
export const App = () => <div><Card title="a" /><Card title="b" n={2} />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "destructured-expression",
        rule: "solid/no-destructure",
        once: r#"function Card({ title }) { return <h1>{title}</h1>; }
export const App = () => <div><Card title="a" /><Card title={t()} /></div>;
"#,
        live: r#"function Card(props) { return <h1>{props.title}</h1>; }
export const App = () => <div><Card title="a" /><Card title={t()} /></div>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "early-return-text-children",
        rule: "solid/components-return-once",
        once: r#"function Box(props) { if (props.children === "NEW" || props.off) return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box>OLD</Box><Box>x</Box><Box off={false} />{t()}</div>;
"#,
        live: r#"function Box(props) { return <>{props.children === "NEW" || props.off ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box>OLD</Box><Box>x</Box><Box off={false} />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "early-return-expression-children",
        rule: "solid/components-return-once",
        once: r#"function Box(props) { if (props.children === "NEW") return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box>x</Box><Box>{t()}</Box>{t()}</div>;
"#,
        live: FIX,
        reported: true,
        crossed: &[],
    },
    // audit 3 FP-3: a direct call whose argument is an object literal of constants, and a row
    // callback over a `const` array of such literals.
    Probe {
        name: "direct-call-constant",
        rule: "solid/reactivity",
        once: r#"function Card(props) { const title = props.title; return <h1>{title}</h1>; }
export const App = () => { const node = Card({ title: "static", n: LABEL }); return <div>{node}{Card({ title: `x` })}{t()}</div>; };
"#,
        live: r#"function Card(props) { return <h1>{props.title}</h1>; }
export const App = () => { const node = Card({ title: "static", n: LABEL }); return <div>{node}{Card({ title: `x` })}{t()}</div>; };
"#,
        reported: false,
        crossed: &[
            ("hydrate A→B vs A/A", "dom", "ccb1ae0f"),
            ("hydrate A→B vs A/A", "hydration", "ca749326"),
            ("hydrate B→A vs A/A", "dom", "ccb1ae0f"),
            ("hydrate B→A vs A/A", "hydration", "ca749326"),
        ],
    },
    Probe {
        name: "map-rows-constant",
        rule: "solid/reactivity",
        once: r#"const ROWS = [{ label: "a" }, { label: LABEL }, "c"];
function Row(item) { const label = item.label; return <li onClick={() => console.log(label)}>{label}</li>; }
export const App = () => { const rows = ROWS.map(Row); return <ul>{rows}{t()}</ul>; };
"#,
        live: r#"const ROWS = [{ label: "a" }, { label: LABEL }, "c"];
function Row(item) { return <li onClick={() => console.log(item.label)}>{item.label}</li>; }
export const App = () => { const rows = ROWS.map(Row); return <ul>{rows}{t()}</ul>; };
"#,
        reported: false,
        crossed: &[
            ("hydrate A→B vs A/A", "console", "4cb08d8a"),
            ("hydrate A→B vs A/A", "dom", "d283842f"),
            ("hydrate A→B vs A/A", "hydration", "053e3ced"),
            ("hydrate B→A vs A/A", "console", "4cb08d8a"),
            ("hydrate B→A vs A/A", "dom", "054504e9"),
            ("hydrate B→A vs A/A", "hydration", "053e3ced"),
        ],
    },
    Probe {
        name: "map-rows-getter",
        rule: "solid/reactivity",
        once: r#"const ROWS = [{ get label() { return t(); } }];
function Row(item) { const label = item.label; return <li>{label}</li>; }
export const App = () => { const rows = ROWS.map(Row); return <ul>{rows}{t()}</ul>; };
"#,
        live: r#"const ROWS = [{ get label() { return t(); } }];
function Row(item) { return <li>{item.label}</li>; }
export const App = () => { const rows = ROWS.map(Row); return <ul>{rows}{t()}</ul>; };
"#,
        reported: true,
        crossed: &[
            ("hydrate A→B vs A/A", "dom", "e957c7e9"),
            ("hydrate A→B vs A/A", "hydration", "465dc348"),
            ("hydrate B→A vs A/A", "dom", "e957c7e9"),
            ("hydrate B→A vs A/A", "hydration", "465dc348"),
        ],
    },
    // audit 3 FP-4: a member tag of a `const` object, a spread of a `const` object of constants.
    Probe {
        name: "member-tag-constant",
        rule: "solid/reactivity",
        once: r#"const icons = { Close: (p) => { const s = p.size; return <svg width={s} />; } };
export const App = () => <div><icons.Close size={16} /><icons.Close size={LABEL} />{t()}</div>;
"#,
        live: r#"const icons = { Close: (p) => <svg width={p.size} /> };
export const App = () => <div><icons.Close size={16} /><icons.Close size={LABEL} />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "member-tag-expression",
        rule: "solid/reactivity",
        once: r#"const icons = { Close: (p) => { const s = p.size; return <svg width={s} />; } };
export const App = () => <div><icons.Close size={16} /><icons.Close size={t()} /></div>;
"#,
        live: r#"const icons = { Close: (p) => <svg width={p.size} /> };
export const App = () => <div><icons.Close size={16} /><icons.Close size={t()} /></div>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "spread-const-object",
        rule: "solid/reactivity",
        once: r#"const shared = { t: "s", u: LABEL };
function C(props) { const v = props.t; const u = props.u; return <u>{v}{u}</u>; }
export const App = () => <p><C {...shared} /><C {...shared} u="x" />{t()}</p>;
"#,
        live: r#"const shared = { t: "s", u: LABEL };
function C(props) { return <u>{props.t}{props.u}</u>; }
export const App = () => <p><C {...shared} /><C {...shared} u="x" />{t()}</p>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "spread-const-object-and-expression",
        rule: "solid/reactivity",
        once: r#"const shared = { t: "s" };
function C(props) { const v = props.t; return <u>{v}</u>; }
export const App = () => <p><C {...shared} /><C {...shared} t={t()} /></p>;
"#,
        live: r#"const shared = { t: "s" };
function C(props) { return <u>{props.t}</u>; }
export const App = () => <p><C {...shared} /><C {...shared} t={t()} /></p>;
"#,
        reported: true,
        crossed: &[],
    },
    // audit 3 FP-2: a prop constant at every render site, read after an `await` in an async
    // memo, against the same read before it. The `await` of a primitive literal: code the
    // module does not see before it (`await Promise.resolve()`) silences a prop read after it,
    // which may be computed from a source that code read.
    Probe {
        name: "after-await-constant",
        rule: "solid/reactivity",
        once: r#"import { createMemo, Loading } from "solid-js";
function User(props) { const d = createMemo(async () => { await null; return "user" + props.suffix; }); return <b>{d()}</b>; }
export const App = () => <p><Loading fallback="..."><User suffix="!" /><User suffix={LABEL} /></Loading>{t()}</p>;
"#,
        live: r#"import { createMemo, Loading } from "solid-js";
function User(props) { const d = createMemo(async () => { const s = props.suffix; await null; return "user" + s; }); return <b>{d()}</b>; }
export const App = () => <p><Loading fallback="..."><User suffix="!" /><User suffix={LABEL} /></Loading>{t()}</p>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "after-await-expression",
        rule: "solid/reactivity",
        once: r#"import { createMemo, Loading } from "solid-js";
function User(props) { const d = createMemo(async () => { await null; return "user" + props.suffix; }); return <b>{d()}</b>; }
export const App = () => <p><Loading fallback="..."><User suffix="!" /><User suffix={t()} /></Loading></p>;
"#,
        live: r#"import { createMemo, Loading } from "solid-js";
function User(props) { const d = createMemo(async () => { const s = props.suffix; await null; return "user" + s; }); return <b>{d()}</b>; }
export const App = () => <p><Loading fallback="..."><User suffix="!" /><User suffix={t()} /></Loading></p>;
"#,
        reported: true,
        crossed: &[],
    },
    // audit 3 FP-5 (L6): writes the modes fact proves never run, in a file TypeScript does
    // not check: no `TypeError`, and nothing differs from the module without them.
    Probe {
        name: "dead-writes",
        rule: "solid/reactivity",
        once: r#"// @ts-nocheck
const DEBUG = false;
function View(props) {
  if (false) props.label = "x";
  if (DEBUG) props.label = "debug";
  if (!LABEL) props.label++;
  return <p>{props.label}</p>;
  props.other = 1;
}
export const App = () => <div><View label={t()} /></div>;
"#,
        live: r#"// @ts-nocheck
function View(props) {
  return <p>{props.label}</p>;
}
export const App = () => <div><View label={t()} /></div>;
"#,
        reported: false,
        crossed: &[],
    },
    // #149: a `const` holding one of two values chosen from a prop (`Settled::Fixed`) is a
    // snapshot as a condition (reported: the rule offers no fix, #149 B3, so side B is the
    // source moved into JSX by hand), and never changes once passed on, even behind a getter
    // (dropped: each read evaluates it to the same value).
    Probe {
        name: "fixed-choice-early-return",
        rule: "solid/components-return-once",
        once: r#"function Box(props) { const on = props.v === "NEW"; if (on) return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        live: r#"function Box(props) { return <>{props.v === "NEW" ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "fixed-choice-passed-on",
        rule: "solid/components-return-once",
        once: r#"const CFG = { on: true };
function Box(props) { if (props.on) return <s>gone</s>; return <u>shown</u>; }
function Mid(p) { const on = p.v === "NEW"; return <Box on={on && CFG.on} />; }
export const App = () => <div><Mid v={t()} />{t()}</div>;
"#,
        live: r#"const CFG = { on: true };
function Box(props) { return <>{props.on ? <s>gone</s> : <u>shown</u>}</>; }
function Mid(p) { const on = p.v === "NEW"; return <Box on={on && CFG.on} />; }
export const App = () => <div><Mid v={t()} />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
    // #149 B1/B2 (review of #157): a `const` that never changes during the component's life is
    // not reported, as its inline form is not: one declared outside the component (whatever it
    // was read from), one over closed data nothing writes, one over a prop constant at every
    // render site. Side B is the condition moved into JSX by hand: the sides never differ.
    Probe {
        name: "module-choice",
        rule: "solid/components-return-once",
        once: r#"const PICK = t() === "OLD";
function Box() { if (PICK) return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box />{t()}</div>;
"#,
        live: r#"const PICK = t() === "OLD";
function Box() { return <>{PICK ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "closed-data-alias",
        rule: "solid/components-return-once",
        once: r#"const CFG = { n: 2 };
function Box() { const big = CFG.n > 1; if (big) return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box />{t()}</div>;
"#,
        live: r#"const CFG = { n: 2 };
function Box() { return <>{CFG.n > 1 ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "const-prop-alias",
        rule: "solid/components-return-once",
        once: r#"function Box(props) { const missing = !props.user; if (missing) return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box user="ann" />{t()}</div>;
"#,
        live: r#"function Box(props) { return <>{!props.user ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box user="ann" />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
    // #149 review round 2: reports the alias look-through grants (`Evidence::aliases`), each
    // stale under Solid 2.0.4, with no fix offered (side B is the source moved into JSX by hand).
    Probe {
        name: "alias-long-chain",
        rule: "solid/components-return-once",
        once: r#"function Box(props) { const c0 = props.v; const c1 = c0; const c2 = c1; const c3 = c2; const c4 = c3; const c5 = c4; const c6 = c5; const c7 = c6; const c8 = c7; const c9 = c8; const c10 = c9; const c11 = c10; const c12 = c11; const c13 = c12; const c14 = c13; const c15 = c14; const c16 = c15; const c17 = c16; const ok = c17 === "NEW"; if (ok) return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        live: r#"function Box(props) { return <>{props.v === "NEW" ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "alias-loop",
        rule: "solid/components-return-once",
        once: r#"function Box(props) { while (true) { const v = props.v; const ok = v === "NEW"; if (ok) return <s>gone</s>; break; } return <u>shown</u>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        live: r#"function Box(props) { return <>{props.v === "NEW" ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "alias-untrack",
        rule: "solid/components-return-once",
        once: r#"import { untrack } from "solid-js";
function Box(props) { const v = untrack(() => props.v); const ok = v === "NEW"; if (ok) return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        live: r#"function Box(props) { return <>{props.v === "NEW" ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "alias-narrow-c",
        rule: "solid/components-return-once",
        once: r#"function Box(props) { const u = props.user; const ok = u !== undefined; if (!ok) return null; return <b>{u.name}</b>; }
export const App = () => <div><Box user={t() === "NEW" ? undefined : { name: "a" }} />{t()}</div>;
"#,
        live: r#"function Box(props) { return <>{props.user !== undefined ? <b>{props.user.name}</b> : null}</>; }
export const App = () => <div><Box user={t() === "NEW" ? undefined : { name: "a" }} />{t()}</div>;
"#,
        reported: true,
        crossed: &[],
    },
    Probe {
        name: "alias-narrow-e",
        rule: "solid/components-return-once",
        once: r#"function Box(props) { const v = props.v; const isStr = typeof v === "string"; return isStr ? <b>{v.toUpperCase()}</b> : <i>{v.toFixed(1)}</i>; }
export const App = () => <div><Box v={t() === "NEW" ? 1.5 : "s"} />{t()}</div>;
"#,
        live: r#"function Box(props) { return <>{typeof props.v === "string" ? <b>{props.v.toUpperCase()}</b> : <i>{props.v.toFixed(1)}</i>}</>; }
export const App = () => <div><Box v={t() === "NEW" ? 1.5 : "s"} />{t()}</div>;
"#,
        reported: true,
        crossed: &[],
    },
    // #149 review round 2, R1/R2: not reported, as their inline forms are not: a truthiness the
    // constants settle through a `const`, a memo that re-runs to the same value. No difference.
    Probe {
        name: "settled-alias-force",
        rule: "solid/components-return-once",
        once: r#"const FORCE = true;
function Box(props) { const v = props.v; const ok = v || FORCE; if (ok) return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        live: r#"const FORCE = true;
function Box(props) { return <>{props.v || FORCE ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "settled-snapshot-force",
        rule: "solid/components-return-once",
        once: r#"const FORCE = true;
function Box(props) { const ok = props.v || FORCE; if (ok) return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        live: r#"const FORCE = true;
function Box(props) { return <>{props.v || FORCE ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "settled-alias-template",
        rule: "solid/components-return-once",
        once: r#"function Box(props) { const n = props.v; const label = `Hi ${n}`; if (!label) return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        live: r#"function Box(props) { return <>{!`Hi ${props.v}` ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box v={t()} />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "memo-same-inline",
        rule: "solid/components-return-once",
        once: r#"import { createMemo } from "solid-js";
function Box() { const m = createMemo(() => { t(); return "x"; }); if (m() === "x") return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box />{t()}</div>;
"#,
        live: r#"import { createMemo } from "solid-js";
function Box() { const m = createMemo(() => { t(); return "x"; }); return <>{m() === "x" ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "memo-same-block",
        rule: "solid/components-return-once",
        once: r#"import { createMemo } from "solid-js";
function Box() { const m = createMemo(() => { t(); return "x"; }); { const v = m(); if (v === "x") return <s>gone</s>; } return <u>shown</u>; }
export const App = () => <div><Box />{t()}</div>;
"#,
        live: r#"import { createMemo } from "solid-js";
function Box() { const m = createMemo(() => { t(); return "x"; }); return <>{m() === "x" ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
    Probe {
        name: "memo-same-untrack",
        rule: "solid/components-return-once",
        once: r#"import { createMemo, untrack } from "solid-js";
function Box() { const m = createMemo(() => { t(); return "x"; }); const v = untrack(() => m()); if (v === "x") return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box />{t()}</div>;
"#,
        live: r#"import { createMemo } from "solid-js";
function Box() { const m = createMemo(() => { t(); return "x"; }); return <>{m() === "x" ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box />{t()}</div>;
"#,
        reported: false,
        crossed: &[],
    },
];

/// The rule `id` on `source`, a TSX module compiled for the DOM, with no type layer.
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

/// `source` (side A) against `other` (side B), as one case.
fn pair(name: &str, source: &str, other: &str) -> CaseInput {
    let input = |source: &str| Input {
        path: format!("prop-constancy/{name}.tsx").into(),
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
fn prop_constancy_agrees_with_the_runtime() {
    let mut failures = Vec::new();
    // A pragma stays the file's first line.
    let module = |source: &'static str| match source.strip_prefix("// @ts-nocheck\n") {
        Some(rest) => format!("// @ts-nocheck\n{SIGNAL}{rest}"),
        None => format!("{SIGNAL}{source}"),
    };
    // Each pair to run: a probe's side A against its side B, or, where side B is the rule's own
    // fix (`FIX`), against each suggestion the rule makes, applied (#149 B3: a fix is held to
    // what it does, not to a program written beside it).
    struct Run {
        name: String,
        reported: bool,
        crossed: &'static [(&'static str, &'static str, &'static str)],
        once: String,
        live: String,
    }
    let mut runs: Vec<Run> = Vec::new();
    for probe in PROBES {
        let once = module(probe.once);
        let found = rule(probe.rule, &once);
        if found.is_empty() == probe.reported {
            failures.push(format!(
                "{}: expected {}, got {found:#?}",
                probe.name,
                if probe.reported { "a report" } else { "none" }
            ));
        }
        let suggestions: Vec<_> = found.iter().flat_map(|found| &found.suggestions).collect();
        if probe.live == FIX {
            if suggestions.is_empty() {
                failures.push(format!(
                    "{}: side B is the rule's fix, and it has none",
                    probe.name
                ));
            }
            for (index, suggestion) in suggestions.iter().enumerate() {
                runs.push(Run {
                    name: format!("{}#{index}", probe.name),
                    reported: probe.reported,
                    crossed: probe.crossed,
                    live: suggestion.apply(&once),
                    once: once.clone(),
                });
            }
        } else {
            // A side B written by hand is the source moved into JSX where the rule offers no
            // fix: a fix it offers must be the side B run.
            if probe.rule == "solid/components-return-once" && !suggestions.is_empty() {
                failures.push(format!(
                    "{}: the rule offers a fix: run it as side B (`FIX`)",
                    probe.name
                ));
            }
            runs.push(Run {
                name: probe.name.to_owned(),
                reported: probe.reported,
                crossed: probe.crossed,
                live: module(probe.live),
                once,
            });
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
    let cases: Vec<CaseInput> = runs
        .iter()
        .map(|probe| pair(&probe.name.replace('#', "-fix"), &probe.once, &probe.live))
        .collect();
    for (probe, result) in runs.iter().zip(run(&cases, &config)) {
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
        // The write reached the page.
        if !logs.contains("NEW") {
            failures.push(format!("{}: the write never showed: {logs}", probe.name));
        }
        if logs.contains("\"error ") {
            failures.push(format!("{}: logged an error: {logs}", probe.name));
        }
        eprintln!(
            "{}: {:?}",
            probe.name,
            result
                .differences
                .iter()
                .map(|difference| (
                    &difference.scenario,
                    &difference.category,
                    &difference.digest
                ))
                .collect::<Vec<_>>()
        );
        // A dropped report: the sides never differ. A kept one: side A goes stale.
        let differences: Vec<_> = result
            .differences
            .iter()
            .filter(|difference| {
                !probe.crossed.contains(&(
                    difference.scenario.as_str(),
                    difference.category.as_str(),
                    difference.digest.as_str(),
                ))
            })
            .collect();
        let stale = differences
            .iter()
            .any(|difference| difference.category == "dom");
        if probe.reported != stale || (!probe.reported && !differences.is_empty()) {
            failures.push(format!(
                "{}: expected {}, got {:#?}",
                probe.name,
                if probe.reported {
                    "a stale DOM"
                } else {
                    "no difference"
                },
                differences
            ));
        }
    }
    eprintln!("prop-constancy: {} probes", PROBES.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
