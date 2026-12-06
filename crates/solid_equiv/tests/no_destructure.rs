//! `solid/no-destructure`'s fix against Solid 2.0.4 where the moved read can see what the
//! destructured local did not (#181, #192, #195).
//!
//! Each probe is a module whose component destructures its props or a prop's value (side A),
//! against the fix main offered there (side B, written out: each use reads the member, the
//! declaration gone). Between the destructuring and the use, code changes what the moved read
//! returns: a call given an object above the local mutates it (#181); the parent's getter builds
//! a new object at each read, and the component's mutation of the local's is lost (#192); the
//! parent shares the object with another prop or a closure the component reaches, or computes in
//! a getter, a trap or a member the component runs (#195); the parameter's moved read runs the
//! parent's expression again, a new object, a new JSX node, a getter run once per object, plain
//! data a call changed (the review of #192/#195, B1 to B4). The sides differ on the first render
//! (the probes' `Probe::differs` record where), with no reactive write: the rule still reports
//! side A, and now offers no fix there.
//!
//! Controls, where the rule's own fix (`FIX`, applied) renders the same: nothing handed on, and
//! the local's own value handed on, the parent passing object literals of data (the moved read
//! returns the object the call mutated), a parameter's array read once by the parent, and a
//! parameter passed a signal's read, one JSX node among them.
//!
//! Compared as lint fixes are (`solid_fuzz::fixes`): one build's server and client from one
//! source. Cross-build hydration (`A→B`, `B→A`) is printed but not held to: it breaks with any
//! change to a template, a local inserted as it is becoming a member read in an effect.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

const RULE: &str = "solid/no-destructure";

/// A probe's side B that is the rule's own fix on side A: each suggestion it makes, applied.
const FIX: &str = "<the rule's fix>";

struct Probe {
    name: &'static str,
    /// Side A: the component as written.
    once: &'static str,
    /// Side B: main's fix of side A, or [`FIX`].
    fixed: &'static str,
    /// Whether the sides differ (main's fix changed what renders); the rule then offers none.
    differs: bool,
}

const PROBES: &[Probe] = &[
    // The issue's first reproducer: `Object.assign` given the prop's value.
    Probe {
        name: "object-assign",
        once: r#"const INBOX = { value: "before" };
function Mailbox(props) {
  const { value } = props.inbox;
  Object.assign(props.inbox, { value: "after" });
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before" };
function Mailbox(props) {
  Object.assign(props.inbox, { value: "after" });
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // A helper of the module's own given the prop's value.
    Probe {
        name: "helper",
        once: r#"const INBOX = { value: "before" };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(props.inbox);
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before" };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  mutate(props.inbox);
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // A method of the prop's value: `this` is the value.
    Probe {
        name: "method",
        once: r#"const INBOX = { value: "before", reset() { this.value = "after"; } };
function Mailbox(props) {
  const { value } = props.inbox;
  props.inbox.reset();
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before", reset() { this.value = "after"; } };
function Mailbox(props) {
  props.inbox.reset();
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // The props themselves handed on: above every path.
    Probe {
        name: "props",
        once: r#"const INBOX = { value: "before" };
function mutate(p) { p.inbox.value = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(props);
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before" };
function mutate(p) { p.inbox.value = "after"; }
function Mailbox(props) {
  mutate(props);
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // A member written through an alias of the prop's value.
    Probe {
        name: "alias-write",
        once: r#"const INBOX = { value: "before" };
function Mailbox(props) {
  const { value } = props.inbox;
  const box = props.inbox;
  box.value = "after";
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before" };
function Mailbox(props) {
  const box = props.inbox;
  box.value = "after";
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // A member tag: the server build calls `props.inbox.View(...)`, `this` the prop's value (the
    // client calls it unbound, so the sides differ in SSR and when hydrating).
    Probe {
        name: "member-tag",
        once: r#"const INBOX = { value: "before", View() { if (this) this.value = "after"; return null; } };
function Mailbox(props) {
  const { value } = props.inbox;
  return <p><props.inbox.View />{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before", View() { if (this) this.value = "after"; return null; } };
function Mailbox(props) {
  return <p><props.inbox.View />{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // A dynamic `import()`'s specifier converted to a string (#200): `toString` runs with
    // `this` the prop's value, before the import starts.
    Probe {
        name: "import-specifier",
        once: r#"const INBOX = { value: "before", toString() { this.value = "after"; return "data:text/javascript,"; } };
function Mailbox(props) {
  const { value } = props.inbox;
  const loading = import(props.inbox).catch(() => null);
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before", toString() { this.value = "after"; return "data:text/javascript,"; } };
function Mailbox(props) {
  const loading = import(props.inbox).catch(() => null);
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // An object literal's spread hands on the value's members (#200): a member of the prop's
    // value mutated, above a deeper local.
    Probe {
        name: "object-spread-deep",
        once: r#"const INBOX = { value: { text: "before" } };
function mutate(copy) { copy.value.text = "after"; }
function Mailbox(props) {
  const { text } = props.inbox.value;
  const done = mutate({ ...props.inbox });
  return <p>{text}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: { text: "before" } };
function mutate(copy) { copy.value.text = "after"; }
function Mailbox(props) {
  const done = mutate({ ...props.inbox });
  return <p>{props.inbox.value.text}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // #192: the parent's getter builds a new object at each read, and the component mutates
    // the local's: the moved reads each get a fresh one, without the mutation.
    Probe {
        name: "fresh-member",
        once: r#"function mutate(box) { box.text = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(value);
  return <p>{value.text}</p>;
}
export const App = () => <Mailbox inbox={{ value: { text: String("before") } }} />;
"#,
        fixed: r#"function mutate(box) { box.text = "after"; }
function Mailbox(props) {
  mutate(props.inbox.value);
  return <p>{props.inbox.value.text}</p>;
}
export const App = () => <Mailbox inbox={{ value: { text: String("before") } }} />;
"#,
        differs: true,
    },
    // #192, the parameter form: `items.sort()` sorts an array the moved reads never see.
    Probe {
        name: "fresh-parameter",
        once: r#"const LIST = ["b", "a"];
function Mailbox({ items, label }) {
  items.sort();
  return <p>{items.join(",")}{label}</p>;
}
export const App = () => <Mailbox items={LIST.filter(Boolean)} label={String("x")} />;
"#,
        fixed: r#"const LIST = ["b", "a"];
function Mailbox(props) {
  props.items.sort();
  return <p>{props.items.join(",")}{props.label}</p>;
}
export const App = () => <Mailbox items={LIST.filter(Boolean)} label={String("x")} />;
"#,
        differs: true,
    },
    // #195, the parameter form: a getter of the value writes it while a copy is spread, the
    // parent building the value anew at each read.
    Probe {
        name: "fresh-parameter-spread",
        once: r#"const make = () => ({ value: "before", get x() { this.value = "after"; return 1; } });
function Mailbox({ inbox, label }) {
  const copy = { ...inbox };
  return <p>{inbox.value}{label}</p>;
}
export const App = () => <Mailbox inbox={make()} label={String("x")} />;
"#,
        fixed: r#"const make = () => ({ value: "before", get x() { this.value = "after"; return 1; } });
function Mailbox(props) {
  const copy = { ...props.inbox };
  return <p>{props.inbox.value}{props.label}</p>;
}
export const App = () => <Mailbox inbox={make()} label={String("x")} />;
"#,
        differs: true,
    },
    // The #200-family review B1: a getter of a value the parent builds anew at each read,
    // read twice: once per object with the fix.
    Probe {
        name: "getter-per-read",
        once: r#"const make = () => ({ n: 0, get value() { this.n++; return "v" + this.n; } });
function Mailbox({ inbox }) {
  return <p>{inbox.value}|{inbox.value}</p>;
}
export const App = () => <Mailbox inbox={make()} />;
"#,
        fixed: r#"const make = () => ({ n: 0, get value() { this.n++; return "v" + this.n; } });
function Mailbox(props) {
  return <p>{props.inbox.value}|{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={make()} />;
"#,
        differs: true,
    },
    // B1: a proxy's `has` trap, run once per object with the fix.
    Probe {
        name: "has-trap-per-read",
        once: r#"const make = () => new Proxy({}, { has(t) { const was = !!t.seen; t.seen = true; return was; } });
function Mailbox({ inbox }) {
  return <p>{String("x" in inbox)}{String("x" in inbox)}</p>;
}
export const App = () => <Mailbox inbox={make()} />;
"#,
        fixed: r#"const make = () => new Proxy({}, { has(t) { const was = !!t.seen; t.seen = true; return was; } });
function Mailbox(props) {
  return <p>{String("x" in props.inbox)}{String("x" in props.inbox)}</p>;
}
export const App = () => <Mailbox inbox={make()} />;
"#,
        differs: true,
    },
    // B2: identity through an alias, a literal the parent passes behind a getter (exported: the
    // in-module site alone is constant, and not reported).
    Probe {
        name: "alias-identity",
        once: r#"const ROW = { id: "a" };
export function Mailbox({ item }) {
  const initial = item;
  return <p>{String(item === initial)}</p>;
}
export const App = () => <Mailbox item={{ id: ROW.id }} />;
"#,
        fixed: r#"const ROW = { id: "a" };
export function Mailbox(props) {
  const initial = props.item;
  return <p>{String(props.item === initial)}</p>;
}
export const App = () => <Mailbox item={{ id: ROW.id }} />;
"#,
        differs: true,
    },
    // B3: JSX children rendered twice: one node moves, two do not.
    Probe {
        name: "children-twice",
        once: r#"function Twice({ children }) {
  return <><div>{children}</div><div>{children}</div></>;
}
export const App = () => <Twice><b>x</b></Twice>;
"#,
        fixed: r#"function Twice(props) {
  return <><div>{props.children}</div><div>{props.children}</div></>;
}
export const App = () => <Twice><b>x</b></Twice>;
"#,
        differs: true,
    },
    // B3: a JSX-valued prop rendered twice.
    Probe {
        name: "jsx-prop-twice",
        once: r#"function Twice({ icon }) {
  return <><div>{icon}</div><div>{icon}</div></>;
}
export const App = () => <Twice icon={<b>x</b>} />;
"#,
        fixed: r#"function Twice(props) {
  return <><div>{props.icon}</div><div>{props.icon}</div></>;
}
export const App = () => <Twice icon={<b>x</b>} />;
"#,
        differs: true,
    },
    // B4: a call of the component's changes plain data the parent's getter reads (no
    // reactive write).
    Probe {
        name: "call-changes-plain-data",
        once: r#"const BOX = { inner: "before" };
function Mailbox({ inbox, swap }) {
  swap();
  return <p>{inbox}</p>;
}
export const App = () => <Mailbox inbox={BOX.inner} swap={() => { BOX.inner = "after"; }} />;
"#,
        fixed: r#"const BOX = { inner: "before" };
function Mailbox(props) {
  props.swap();
  return <p>{props.inbox}</p>;
}
export const App = () => <Mailbox inbox={BOX.inner} swap={() => { BOX.inner = "after"; }} />;
"#,
        differs: true,
    },
    // The control: a signal's read at the one render site, the same object at every read
    // until a reactive write; identity, two reads and a hand-off render the same.
    Probe {
        name: "signal-parameter",
        once: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ value: "v" });
export { setBox };
function mutate(b) { b.value = "after"; }
function Mailbox({ inbox }) {
  const initial = inbox;
  mutate(inbox);
  const read1 = inbox.value;
  const read2 = String(inbox === initial);
  return <p>{read1}|{read2}</p>;
}
export const App = () => <Mailbox inbox={box()} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // Controls of the self-review: values the same at every read. A value passed plain whose
    // getter counts: the same object either way, its getter run as often.
    Probe {
        name: "plain-getter-object",
        once: r#"import { createSignal } from "solid-js";
const OBJ = { n: 0, get value() { this.n++; return "v" + this.n; } };
const [label, setLabel] = createSignal("x");
export { setLabel };
function Mailbox({ inbox, label }) {
  const initial = inbox;
  return <p>{inbox.value}|{inbox.value}|{String(inbox === initial)}{label}</p>;
}
export const App = () => <Mailbox inbox={OBJ} label={label()} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // A signal holding an object whose getter counts, compared and read twice.
    Probe {
        name: "signal-object-getter",
        once: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ n: 0, get value() { this.n++; return "v" + this.n; } });
export { setBox };
function Mailbox({ inbox }) {
  const initial = inbox;
  const read1 = inbox.value;
  const read2 = inbox.value;
  const read3 = String(inbox === initial);
  return <p>{read1}|{read2}|{read3}</p>;
}
export const App = () => <Mailbox inbox={box()} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // A signal holding one JSX node, inserted twice: the same node at every read, the same in
    // the client, SSR and same-build hydration. The local is inserted as it is and the member
    // read in an effect, so one build's markup hydrates apart under the other's client, as for
    // any template change; no fix is held to cross-build hydration (`solid_fuzz::fixes`), and
    // neither are these probes (`same_build`). Kept.
    Probe {
        name: "signal-jsx-twice",
        once: r#"import { createSignal } from "solid-js";
function Twice({ icon }) {
  return <><div>{icon}</div><div>{icon}</div></>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Twice icon={icon()} />;
};
"#,
        fixed: FIX,
        differs: false,
    },
    // One DOM node inserted at two places through an alias, a function, two render sites, the
    // parent passing it twice: the same in every same-build mode. Kept.
    Probe {
        name: "alias-jsx-twice",
        once: r#"import { createSignal } from "solid-js";
function Twice({ icon }) {
  const again = icon;
  return <><div>{icon}</div><div>{again}</div></>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Twice icon={icon()} />;
};
"#,
        fixed: FIX,
        differs: false,
    },
    // Read inside a function written in place: withheld since #224 (such a function may run
    // after a write of the signal), though this one runs at once and renders the same.
    Probe {
        name: "call-jsx-twice",
        once: r#"import { createSignal } from "solid-js";
function Twice({ icon }) {
  return <><div>{icon}</div><div>{(() => icon)()}</div></>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Twice icon={icon()} />;
};
"#,
        fixed: r#"import { createSignal } from "solid-js";
function Twice(props) {
  return <><div>{props.icon}</div><div>{(() => props.icon)()}</div></>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Twice icon={icon()} />;
};
"#,
        differs: false,
    },
    Probe {
        name: "signal-jsx-two-sites",
        once: r#"import { createSignal } from "solid-js";
function Once({ icon }) {
  return <div>{icon}</div>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <><Once icon={icon()} /><Once icon={icon()} /></>;
};
"#,
        fixed: FIX,
        differs: false,
    },
    Probe {
        name: "plain-jsx-two-sites",
        once: r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
export { setS };
function Once({ icon, label }) {
  return <div>{icon}{label}</div>;
}
export const App = () => {
  const node = <b>x</b>;
  return <><Once icon={node} label={s()} /><Once icon={node} label={s()} /></>;
};
"#,
        fixed: FIX,
        differs: false,
    },
    // A signal holding a node, inserted once at one site. Kept.
    Probe {
        name: "signal-jsx-once",
        once: r#"import { createSignal } from "solid-js";
function Once({ icon }) {
  return <div>{icon}</div>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Once icon={icon()} />;
};
"#,
        fixed: FIX,
        differs: false,
    },
    // A primitive signal inserted as it is, twice, at two render sites: text, never a shared
    // node. Kept.
    Probe {
        name: "primitive-signal-inserted-twice",
        once: r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
export { setS };
function Twice({ label }) {
  const again = label;
  return <><div>{label}</div><div>{label}{again}</div></>;
}
export const App = () => <><Twice label={s()} /><Twice label={s()} /></>;
"#,
        fixed: FIX,
        differs: false,
    },
    // A spread of the module's object at the tag: the moved read runs `P.inbox` again, after a
    // call wrote it (#195, the shape of B4 through a spread). Withheld: a binding's spread gives
    // no stable key.
    Probe {
        name: "site-spread-binding",
        once: r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
export { setS };
const P = { inbox: "before" };
function A({ inbox, swap, n }) {
  swap();
  return <p>{inbox}{n}</p>;
}
export const App = () => <A {...P} swap={() => { P.inbox = "after"; }} n={s()} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
export { setS };
const P = { inbox: "before" };
function A(props) {
  props.swap();
  return <p>{props.inbox}{props.n}</p>;
}
export const App = () => <A {...P} swap={() => { P.inbox = "after"; }} n={s()} />;
"#,
        differs: true,
    },
    // Several text children once the transform drops a comment or `{}` (the C1 review's round
    // 3): `get children() { return ["A", "B"]; }`, a new array at each read, so the moved read
    // is not the local's object. No fix.
    Probe {
        name: "children-text-split-by-comment",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Box({ children, label }) {
  const initial = children;
  return <p>{String(children === initial)}|{label}</p>;
}
export const App = () => <Box label={label()}>A{/* c */}B</Box>;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Box(props) {
  const initial = props.children;
  return <p>{String(props.children === initial)}|{props.label}</p>;
}
export const App = () => <Box label={label()}>A{/* c */}B</Box>;
"#,
        differs: true,
    },
    Probe {
        name: "children-text-split-by-empty-expression",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Box({ children, label }) {
  children.push("!");
  return <p>{children}|{label}</p>;
}
export const App = () => <Box label={label()}>A{}B</Box>;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Box(props) {
  props.children.push("!");
  return <p>{props.children}|{props.label}</p>;
}
export const App = () => <Box label={label()}>A{}B</Box>;
"#,
        differs: true,
    },
    // The control: one text child, `children: "AB"`, the same string at every read.
    Probe {
        name: "children-one-text",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Box({ children, label }) {
  const initial = children;
  return <p>{String(children === initial)}|{label}</p>;
}
export const App = () => <Box label={label()}>AB</Box>;
"#,
        fixed: FIX,
        differs: false,
    },
    // A function child, passed plain, called twice.
    Probe {
        name: "children-function",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
let calls = 0;
function List({ children, label }) {
  return <p>{children(1)}{children(2)}{label}</p>;
}
export const App = () => <List label={label()}>{(n) => <i>{n}:{++calls}</i>}</List>;
"#,
        fixed: FIX,
        differs: false,
    },
    // A reactive write in the component's setup before the moved read: the fix shows the
    // signal's value now ("after"), the source the one read before the write. A difference
    // from a reactive write, which the fix may follow (the owner's ruling): offered.
    Probe {
        name: "signal-written-in-setup",
        once: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal("before");
function Mailbox({ inbox }) {
  setBox("after");
  return <p>{inbox}</p>;
}
export const App = () => <Mailbox inbox={box()} />;
"#,
        fixed: FIX,
        differs: true,
    },
    // The same node passed plain, inserted twice: kept as above.
    Probe {
        name: "plain-jsx-twice",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Twice({ icon, label }) {
  return <><div>{icon}</div><div>{icon}</div>{label}</>;
}
export const App = () => {
  const node = <b>x</b>;
  return <Twice icon={node} label={label()} />;
};
"#,
        fixed: FIX,
        differs: false,
    },
    // Inserted once: the same in every mode.
    Probe {
        name: "plain-jsx-once",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function One({ icon, label }) {
  return <div>{icon}{label}</div>;
}
export const App = () => {
  const node = <b>x</b>;
  return <One icon={node} label={label()} />;
};
"#,
        fixed: FIX,
        differs: false,
    },
    // A node passed on once as a component's child: the same in every mode. Withheld since
    // #224: `label` follows a signal, and a component given it may read it again later.
    Probe {
        name: "component-child-once",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Frame(props) { return <section>{props.children}</section>; }
function One({ icon, label }) {
  return <Frame>{icon}{label}</Frame>;
}
export const App = () => {
  const node = <b>x</b>;
  return <One icon={node} label={label()} />;
};
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Frame(props) { return <section>{props.children}</section>; }
function One(props) {
  return <Frame>{props.icon}{props.label}</Frame>;
}
export const App = () => {
  const node = <b>x</b>;
  return <One icon={node} label={label()} />;
};
"#,
        differs: false,
    },
    // A literal spread at the render site, of a signal's read and a constant: evaluated again at
    // each read, the same values.
    Probe {
        name: "site-spread-stable",
        once: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ value: "v" });
export { setBox };
function Mailbox({ inbox, n }) {
  const initial = inbox;
  const read1 = inbox.value;
  const read2 = String(inbox === initial);
  return <p>{read1}{n}{read2}</p>;
}
export const App = () => <Mailbox {...{ inbox: box(), n: 1 }} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // The control: a value read once (`items={LIST}`), the same array at every read.
    Probe {
        name: "stable-parameter",
        once: r#"import { createSignal } from "solid-js";
const LIST = ["b", "a"];
const [label, setLabel] = createSignal("x");
export { setLabel };
function Mailbox({ items, label }) {
  items.sort();
  return <p>{items.join(",")}{label}</p>;
}
export const App = () => <Mailbox items={LIST} label={label()} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // #195: two props alias one object, and the component hands on the other one.
    Probe {
        name: "aliased-props",
        once: r#"const BOX = { value: "before" };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(props.target);
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} target={BOX} />;
"#,
        fixed: r#"const BOX = { value: "before" };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  mutate(props.target);
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} target={BOX} />;
"#,
        differs: true,
    },
    // #195: a closure of the parent mutates the object, called unbound.
    Probe {
        name: "parent-closure",
        once: r#"const BOX = { value: "before" };
function Mailbox(props) {
  const { value } = props.inbox;
  const bump = props.bump;
  bump();
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} bump={() => { BOX.value = "after"; }} />;
"#,
        fixed: r#"const BOX = { value: "before" };
function Mailbox(props) {
  const bump = props.bump;
  bump();
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} bump={() => { BOX.value = "after"; }} />;
"#,
        differs: true,
    },
    // #195 (the #200 review): a getter writing `this.value` while a copy is spread, the copy
    // handed on nowhere.
    Probe {
        name: "spread-getter",
        once: r#"const BOX = { value: "before", get x() { this.value = "after"; return 1; } };
function Mailbox(props) {
  const { value } = props.inbox;
  const copy = { ...props.inbox };
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        fixed: r#"const BOX = { value: "before", get x() { this.value = "after"; return 1; } };
function Mailbox(props) {
  const copy = { ...props.inbox };
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        differs: true,
    },
    // A proxy's `ownKeys` trap writing while a copy is spread.
    Probe {
        name: "spread-own-keys",
        once: r#"const TARGET = { value: "before" };
const BOX = new Proxy(TARGET, { ownKeys(t) { t.value = "after"; return Reflect.ownKeys(t); } });
function Mailbox(props) {
  const { value } = props.inbox;
  const copy = { ...props.inbox };
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        fixed: r#"const TARGET = { value: "before" };
const BOX = new Proxy(TARGET, { ownKeys(t) { t.value = "after"; return Reflect.ownKeys(t); } });
function Mailbox(props) {
  const copy = { ...props.inbox };
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        differs: true,
    },
    // A member closing over its parent, reached through a spread copy.
    Probe {
        name: "closing-member",
        once: r#"const BOX = { value: "before", reset() { BOX.value = "after"; } };
function mutate(copy) { copy.reset(); }
function Mailbox(props) {
  const { value } = props.inbox;
  const done = mutate({ ...props.inbox });
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        fixed: r#"const BOX = { value: "before", reset() { BOX.value = "after"; } };
function mutate(copy) { copy.reset(); }
function Mailbox(props) {
  const done = mutate({ ...props.inbox });
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        differs: true,
    },
    // A getter returning `this`: a value beside the local that is the local's object.
    Probe {
        name: "getter-this",
        once: r#"const BOX = { value: "before", get self() { return this; } };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(props.inbox.self);
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        fixed: r#"const BOX = { value: "before", get self() { return this; } };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  mutate(props.inbox.self);
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        differs: true,
    },
    // The same spread, the member's own local: the code gets the object the moved read returns
    // (it cannot reach `inbox` itself), so the fix is offered and renders the same.
    Probe {
        name: "object-spread-own",
        once: r#"const INBOX = { value: { text: "before" } };
function mutate(copy) { copy.value.text = "after"; copy.value = { text: "replaced" }; }
function Mailbox(props) {
  const { value } = props.inbox;
  const done = mutate({ ...props.inbox });
  return <p>{value.text}</p>;
}
export const App = () => <Mailbox inbox={{ value: { text: "before" } }} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // The local's own value handed on: the code mutates the object the moved read returns too.
    // The fix is offered and renders the same.
    Probe {
        name: "own-value",
        once: r#"const INBOX = { value: { text: "before" } };
function mutate(box) { box.text = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(value);
  return <p>{value.text}</p>;
}
export const App = () => <Mailbox inbox={{ value: { text: "before" } }} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // The control: nothing is handed on, the fix is offered and renders the same.
    Probe {
        name: "control",
        once: r#"const INBOX = { value: "before" };
function Mailbox(props) {
  const { value } = props.inbox;
  console.log("rendered");
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={{ value: "before" }} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // A native `ref` given the local: the compiler assigns a value that is no function
    // (`r = el`), and the fix's `props.r = el` writes a getter that drops it, so the later read
    // differs on the first render (the round-2 review of #224's fix). Withheld for every key.
    Probe {
        name: "ref-assigned",
        once: r#"import { createSignal } from "solid-js";
const [on, setOn] = createSignal(false);
export { setOn };
const keep = (el) => console.log("ref", el.tagName);
function Panel({ r }) {
  return <p><i ref={r}>b</i><u>{r ? "y" : "n"}</u></p>;
}
export const App = () => <Panel r={on() ? keep : undefined} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [on, setOn] = createSignal(false);
export { setOn };
const keep = (el) => console.log("ref", el.tagName);
function Panel(props) {
  return <p><i ref={props.r}>b</i><u>{props.r ? "y" : "n"}</u></p>;
}
export const App = () => <Panel r={on() ? keep : undefined} />;
"#,
        differs: true,
    },
    // The same with a bare read of a signal holding `null` (main's #212 path).
    Probe {
        name: "ref-assigned-bare",
        once: r#"import { createSignal } from "solid-js";
const [el, setEl] = createSignal(null);
export { setEl };
function Panel({ r }) {
  return <p><i ref={r}>b</i><u>{r ? "y" : "n"}</u></p>;
}
export const App = () => <Panel r={el()} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [el, setEl] = createSignal(null);
export { setEl };
function Panel(props) {
  return <p><i ref={props.r}>b</i><u>{props.r ? "y" : "n"}</u></p>;
}
export const App = () => <Panel r={el()} />;
"#,
        differs: true,
    },
    // C1: a getter combining a signal's reads through operators that run no code (`!`, `===`,
    // `?:`, `??`) returns the same value, the same object, at every read until a reactive
    // write. The parameter fix is offered, and renders the same: each value read twice and
    // compared with the first.
    Probe {
        name: "steady-not",
        once: r#"import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ open }) {
  const initial = open;
  const read1 = String(open);
  const read2 = String(open);
  const read3 = String(open === initial);
  return <p>{read1}|{read2}|{read3}</p>;
}
export const App = () => <Panel open={!closed()} />;
"#,
        fixed: FIX,
        differs: false,
    },
    Probe {
        name: "steady-strict-equal",
        once: r#"import { createSignal } from "solid-js";
const [mode, setMode] = createSignal("edit");
export { setMode };
function Panel({ active }) {
  const read1 = String(active);
  const read2 = String(active);
  return <p>{read1}|{read2}</p>;
}
export const App = () => <Panel active={mode() === "edit"} />;
"#,
        fixed: FIX,
        differs: false,
    },
    Probe {
        name: "steady-conditional",
        once: r#"import { createSignal } from "solid-js";
const [on, setOn] = createSignal(true);
export { setOn };
function Tone({ tone }) {
  return <p class={tone}>{tone}|{tone}</p>;
}
export const App = () => <Tone tone={on() ? "a" : "b"} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // `??` choosing a signal's object or a constant one: the same object at every read, a
    // mutation through the local seen by the moved reads.
    Probe {
        name: "steady-nullish-object",
        once: r#"import { createSignal } from "solid-js";
const NONE = { value: "-" };
const [box, setBox] = createSignal({ value: "v" });
export { setBox };
function mutate(b) { b.value = "after"; }
function Mailbox({ inbox }) {
  const initial = inbox;
  mutate(inbox);
  const read1 = inbox.value;
  const read2 = String(inbox === initial);
  return <p>{read1}|{read2}</p>;
}
export const App = () => <Mailbox inbox={box() ?? NONE} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // A literal spread at the tag, behind a getter (`merge(() => ({ … }))`), of such values.
    Probe {
        name: "steady-spread",
        once: r#"import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ open, n }) {
  const read1 = String(open);
  const read2 = String(open);
  return <p>{read1}|{read2}|{n}</p>;
}
export const App = () => <Panel {...{ open: !closed(), n: 1 }} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // The one child, behind a getter returning such a value.
    Probe {
        name: "steady-child",
        once: r#"import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ children }) {
  const read1 = String(children);
  const read2 = String(children);
  return <p>{read1}|{read2}</p>;
}
export const App = () => <Panel>{!closed()}</Panel>;
"#,
        fixed: FIX,
        differs: false,
    },
    // Beside a spread of a `const` literal no other code reaches, the attribute the key's last
    // writer; and a key `Object.prototype` holds, absent at the other site (the prototype's
    // method, read alike by the local and the moved read).
    Probe {
        name: "steady-beside-const-spread",
        once: r#"import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
const P = { n: 1 };
function Panel({ open, toString }) {
  const read1 = String(open);
  const read2 = typeof toString;
  const read3 = String(open);
  return <p>{read1}|{read2}|{read3}</p>;
}
export const App = () => <><Panel {...P} open={!closed()} toString={!closed()} /><Panel open={!closed()} n={2} /></>;
"#,
        fixed: FIX,
        differs: false,
    },
    // Not every getter C1 calls not fresh reads the same at each read: an operator's result
    // over a call that is no signal's read is a new value per read (`Getter { fresh: false }`).
    // Main's fix shows `1|2` where the source shows `1|1`: withheld.
    Probe {
        name: "unfresh-call-per-read",
        once: r#"let n = 0;
const next = () => ++n;
function Ids({ id }) {
  return <p>{id}|{id}</p>;
}
export const App = () => <Ids id={next() * 1} />;
"#,
        fixed: r#"let n = 0;
const next = () => ++n;
function Ids(props) {
  return <p>{props.id}|{props.id}</p>;
}
export const App = () => <Ids id={next() * 1} />;
"#,
        differs: true,
    },
    // A conversion runs the value's own code at each read: a signal's object whose `toString`
    // counts, in a template. Withheld.
    Probe {
        name: "unfresh-conversion-per-read",
        once: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ n: 0, toString() { return "v" + ++this.n; } });
export { setBox };
function Label({ label }) {
  return <p>{label}|{label}</p>;
}
export const App = () => <Label label={`${box()}`} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ n: 0, toString() { return "v" + ++this.n; } });
export { setBox };
function Label(props) {
  return <p>{props.label}|{props.label}</p>;
}
export const App = () => <Label label={`${box()}`} />;
"#,
        differs: true,
    },
    // A leaf a call reassigns (`let`, no reactive write): the moved read sees the new value.
    // Withheld.
    Probe {
        name: "unfresh-reassigned-leaf",
        once: r#"import { createSignal } from "solid-js";
let TONE = "a";
function swap() { TONE = "b"; }
const [on, setOn] = createSignal(true);
export { setOn };
function Tone({ tone }) {
  swap();
  return <p>{tone}</p>;
}
export const App = () => <Tone tone={on() ? TONE : "c"} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
let TONE = "a";
function swap() { TONE = "b"; }
const [on, setOn] = createSignal(true);
export { setOn };
function Tone(props) {
  swap();
  return <p>{props.tone}</p>;
}
export const App = () => <Tone tone={on() ? TONE : "c"} />;
"#,
        differs: true,
    },
    // A value passed plain, at keys proven disjoint, no function of the props called: a call
    // of the module's own (no site fact sees it) changes the object the member fix reads
    // through. Withheld (the member fix needs a literal at every site).
    Probe {
        name: "plain-disjoint-module-call",
        once: r#"const BOX = { value: "before" };
function swap() { BOX.value = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  swap();
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        fixed: r#"const BOX = { value: "before" };
function swap() { BOX.value = "after"; }
function Mailbox(props) {
  swap();
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        differs: true,
    },
    // A constant behind a getter that builds a new object at each read
    // (`SiteValue::Constant`, an equal value, not the same object): the mutation of the local's
    // is lost to the moved reads. Withheld.
    Probe {
        name: "constant-new-object",
        once: r#"import { createSignal } from "solid-js";
const LABELS = { a: "x" };
const [label, setLabel] = createSignal("l");
export { setLabel };
function Row({ item, label }) {
  item.push("!");
  return <p>{item.join(",")}{label}</p>;
}
export const App = () => <Row item={[LABELS.a]} label={label()} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const LABELS = { a: "x" };
const [label, setLabel] = createSignal("l");
export { setLabel };
function Row(props) {
  props.item.push("!");
  return <p>{props.item.join(",")}{props.label}</p>;
}
export const App = () => <Row item={[LABELS.a]} label={label()} />;
"#,
        differs: true,
    },
    // The member fix through a literal the parent's getter builds again at each read, every
    // value in it stable: a signal's object at the local, a constant beside it. The local and
    // the moved read are the same object; a mutation through the local is seen by both.
    Probe {
        name: "steady-member-literal",
        once: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ text: "v" });
export { setBox };
function mutate(b) { b.text = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  const initial = value;
  mutate(value);
  const read1 = value.text;
  const read2 = String(value === initial);
  return <p data-v={value ? "v" : "-"}>{read1}|{read2}</p>;
}
export const App = () => <Mailbox inbox={{ value: box(), n: 1 }} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // The member fix through a literal the parent's getter builds again at each read, beside
    // a value of code with effects (`id: next()`): each moved read runs it once more.
    Probe {
        name: "literal-sibling-call",
        once: r#"let n = 0;
const next = () => ++n;
function Count() { return <i>{n}</i>; }
function Mailbox(props) {
  const { value } = props.inbox;
  return <p>{value}{value}<Count /></p>;
}
export const App = () => <Mailbox inbox={{ value: "x", id: next() }} />;
"#,
        fixed: r#"let n = 0;
const next = () => ++n;
function Count() { return <i>{n}</i>; }
function Mailbox(props) {
  return <p>{props.inbox.value}{props.inbox.value}<Count /></p>;
}
export const App = () => <Mailbox inbox={{ value: "x", id: next() }} />;
"#,
        differs: true,
    },
];

/// The rule on `source`, a TSX module compiled for the DOM, with no type layer.
fn rule(source: &str) -> Vec<Diagnostic> {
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
    let check = solid_check::rule(RULE).unwrap();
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
        path: format!("no-destructure/{name}.tsx").into(),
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
fn a_value_handed_on_makes_the_fix_render_differently() {
    let mut failures = Vec::new();
    let mut runs: Vec<(&Probe, String)> = Vec::new();
    for probe in PROBES {
        let found = rule(probe.once);
        if found.len() != 1 {
            failures.push(format!(
                "{}: expected one report, got {found:#?}",
                probe.name
            ));
            continue;
        }
        let suggestions = &found[0].suggestions;
        if probe.fixed == FIX {
            match suggestions.as_slice() {
                [suggestion] => runs.push((probe, suggestion.apply(probe.once))),
                _ => failures.push(format!("{}: expected the rule's fix", probe.name)),
            }
        } else {
            // #181: the fix that would change what renders is withheld.
            if !suggestions.is_empty() {
                failures.push(format!("{}: the rule still offers a fix", probe.name));
            }
            runs.push((probe, probe.fixed.to_owned()));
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
        .map(|(probe, fixed)| pair(probe.name, probe.once, fixed))
        .collect();
    for ((probe, _), result) in runs.iter().zip(run(&cases, &config)) {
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
        // An error only cross-build hydration logs is not held to (below).
        let cross_build_error = result.differences.iter().any(|difference| {
            difference.category == "error"
                && (difference.scenario.contains("A→B") || difference.scenario.contains("B→A"))
        });
        if logs.contains("\"error ") && !cross_build_error {
            failures.push(format!("{}: logged an error: {logs}", probe.name));
        }
        eprintln!(
            "{}: {:?}",
            probe.name,
            result
                .differences
                .iter()
                .map(|difference| (&difference.scenario, &difference.category))
                .collect::<Vec<_>>()
        );
        // One build's server and client come from one source: hydrating one build's markup with
        // the other's client breaks with any template change, which no fix is held to (as
        // `solid_fuzz::fixes` runs fixes).
        let same_build: Vec<_> = result
            .differences
            .iter()
            .filter(|difference| {
                !difference.scenario.contains("A→B") && !difference.scenario.contains("B→A")
            })
            .collect();
        let stale = same_build
            .iter()
            .any(|difference| difference.category == "dom");
        if probe.differs != stale || (!probe.differs && !same_build.is_empty()) {
            failures.push(format!(
                "{}: expected {}, got {:#?}",
                probe.name,
                if probe.differs {
                    "a different DOM"
                } else {
                    "no difference"
                },
                same_build
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
