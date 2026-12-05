//! `solid/reactivity`'s stale captures (`solid_semantic::snapshots`) against Solid 2.0.4: every
//! kind of code the rule reports a capture in, and the important ones it leaves alone, each with
//! every source the fact proves (a prop, a prop through `merge`, a signal, a store's member, a
//! memo, a value computed from a signal), run by this compiler.
//!
//! Each probe is a component `Probe` that reads its source once (`const id = …`) and uses `id` in
//! one kind of code; `App` renders `<Probe p={s()} />`. The module writes the sources once, from
//! a timer, after the first render settles (`"OLD"` becomes `"NEW"`); every probe's later code
//! runs after that write (a click, a timer of 5 ms, the disposal, an effect or a memo that runs
//! again). What `id` holds when that code runs shows in the DOM or in `log("read " + …)`. An
//! observer's callback is not probed: the harness stubs the host's observers, which never call
//! back (`solid_check/tests/reactivity.rs` holds the rule's answer).
//!
//! - **Reported, with a fix**: the rule reports `id` at its use, of the kind the probe names, and
//!   its fix (the first suggestion) reads the source there. The capture is stale and the fix is
//!   fresh: `NEW` never shows in the original's runs, and shows in the fixed one's (the fresh
//!   client, the hydrating client); the first render is the same (the DOM at mount, the server's
//!   markup, plain and hydratable, but for the hydration keys' numbers, and what hydration
//!   reuses of it, each program's client on its own server's HTML); and the fixed program logs
//!   no error and no console output the original does not (the development build's
//!   `STRICT_READ_UNTRACKED` warnings and `PENDING_ASYNC_UNTRACKED_READ` errors included).
//! - **Reported, without a fix**: the capture is stale as above against the read written at the
//!   use by hand, and the rule offers nothing: a computed value (inlining it would evaluate more
//!   than the read), a use in an effect's callback (the development build warns on any read of
//!   a source there, and throws on a pending one).
//! - **Silent**: the rule reports nothing, and the source read at the use by hand (`R`) runs the
//!   same as the capture: no difference anywhere (the code runs before the write, or never
//!   again).
//!
//! [`EXTRAS`] are the reproducers of the review of PR #4 (`sol-pr4`) and their sibling shapes,
//! one by one: each says what the rule must answer and what the two programs (the capture, and
//! the rule's fix or the read written by hand) must show.
//!
//! Every case runs through the equivalence harness (DOM, SSR, hydratable SSR, hydration:
//! `runner/run.cjs`) twice: against the production build, and against the development build
//! (`solid_equiv::Build::Development`, this compiler's `dev` output). The development build
//! also runs through `runner/dev_writes.cjs` (the fresh client: the module's `after()` writes
//! the sources and flushes synchronously, then clicks what `Probe` rendered; the disposal and
//! the host's timers follow), with the same verdicts.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, Build, CaseInput, CaseResult, Config, Mode, run_in, runner_dir};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

/// A source the capture reads: what it declares first, and the read.
struct Source {
    name: &'static str,
    declare: &'static str,
    read: &'static str,
    /// The rule offers the read as its fix: one proven source's read. A computed value is
    /// reported and never inlined.
    fix: bool,
}

const SOURCES: &[Source] = &[
    Source {
        name: "prop",
        declare: "",
        read: "props.p",
        fix: true,
    },
    Source {
        name: "merged",
        declare: "const merged = merge({ q: 1 }, props);",
        read: "merged.p",
        fix: true,
    },
    Source {
        name: "signal",
        declare: "",
        read: "s()",
        fix: true,
    },
    Source {
        name: "store",
        declare: "",
        read: "st.v",
        fix: true,
    },
    Source {
        name: "memo",
        declare: "",
        read: "mm()",
        fix: true,
    },
    Source {
        name: "derived",
        declare: "",
        read: "`#${s()}`",
        fix: false,
    },
    // Derived functions (`Snapshot::through`): a call of one is read once like its body. The
    // fix calls it at the use, offered only when the body is one proven source's read.
    Source {
        name: "derived function of a prop",
        declare: "const fp = () => props.p;",
        read: "fp()",
        fix: true,
    },
    Source {
        name: "derived function of a store",
        declare: "const fst = () => st.v;",
        read: "fst()",
        fix: true,
    },
    Source {
        name: "derived function of a memo",
        declare: "const fm = (() => mm());",
        read: "fm()",
        fix: true,
    },
    Source {
        name: "derived function, computed",
        declare: "const fs = () => `#${s()}`;",
        read: "fs()",
        fix: false,
    },
];

/// What the rule must say about a probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expect {
    /// Reported, its message naming this kind; with its fix or without one.
    Reported(&'static str, bool),
    Silent,
}

/// A probe: the kind of code, `Probe`'s body after the capture (it reads `id`), the verdict.
struct Probe {
    name: &'static str,
    body: &'static str,
    expect: Expect,
}

const fn reported(name: &'static str, phrase: &'static str, body: &'static str) -> Probe {
    Probe {
        name,
        body,
        expect: Expect::Reported(phrase, true),
    }
}

/// Reported, and never fixed: the use is in a phase where a read is not a plain read.
const fn unfixed(name: &'static str, phrase: &'static str, body: &'static str) -> Probe {
    Probe {
        name,
        body,
        expect: Expect::Reported(phrase, false),
    }
}

const fn silent(name: &'static str, body: &'static str) -> Probe {
    Probe {
        name,
        body,
        expect: Expect::Silent,
    }
}

const PROBES: &[Probe] = &[
    reported(
        "handler",
        "this event handler runs later",
        r#"return <button onClick={() => log("read " + id)}>x</button>;"#,
    ),
    reported(
        "bound handler",
        "this event handler runs later",
        r#"const onClick = () => log("read " + id);
  return <button onClick={onClick}>x</button>;"#,
    ),
    reported(
        "handler's helper",
        "this event handler runs later",
        r#"const send = () => log("read " + id);
  return <button onClick={() => send()}>x</button>;"#,
    ),
    reported(
        "timer",
        "this timer callback runs later",
        r#"setTimeout(() => log("read " + id), 5);
  return <i />;"#,
    ),
    reported(
        "timer in onSettled",
        "this timer callback runs later",
        r#"onSettled(() => { setTimeout(() => log("read " + id), 5); });
  return <i />;"#,
    ),
    reported(
        "cleanup",
        "this cleanup runs later",
        r#"onCleanup(() => log("read " + id));
  return <i />;"#,
    ),
    unfixed(
        "effect",
        "this effect runs again later",
        r#"createEffect(() => s(), () => { log("read " + id); });
  return <i />;"#,
    ),
    reported(
        "untracked in a memo that re-runs",
        "this computation runs again later",
        r#"const m = createMemo(() => s() && untrack(() => (log("read " + id), 1)));
  return <i>{m()}</i>;"#,
    ),
    reported(
        "memo",
        "this computation re-runs only on what it tracks",
        r#"const m = createMemo(() => "m:" + id);
  return <i>{m()}</i>;"#,
    ),
    reported(
        "derived signal",
        "this computation re-runs only on what it tracks",
        r#"const [d] = createSignal(() => "d:" + id);
  return <i>{d()}</i>;"#,
    ),
    reported(
        "function child",
        "this function child re-runs only on what it tracks",
        r#"return <p>{() => "p:" + id}</p>;"#,
    ),
    reported(
        "jsx",
        "this JSX shows it once",
        r#"return <i title={id}>{id}</i>;"#,
    ),
    silent(
        "untrack in the body",
        r#"untrack(() => log("read " + id));
  return <i />;"#,
    ),
    silent(
        "iife",
        r#"(() => log("read " + id))();
  return <i />;"#,
    ),
    silent(
        "microtask",
        r#"queueMicrotask(() => log("read " + id));
  return <i />;"#,
    ),
    silent(
        "effect whose compute never re-runs",
        r#"createEffect(() => 0, () => { log("read " + id); });
  return <i />;"#,
    ),
    silent(
        "onSettled",
        r#"onSettled(() => log("read " + id));
  return <i />;"#,
    ),
    silent(
        "cleanup of a root disposed at once",
        r#"createRoot((dispose) => { onCleanup(() => log("read " + id)); dispose(); });
  return <i />;"#,
    ),
    silent("ref", r#"return <i ref={() => log("read " + id)} />;"#),
    silent(
        "untracked in a memo that never re-runs",
        r#"const m = createMemo(() => untrack(() => (log("read " + id), 1)));
  return <i>{m()}</i>;"#,
    ),
];

/// What a silent probe reads where the capture would never change: a signal nothing writes.
const UNCHANGING: Source = Source {
    name: "unchanging",
    declare: "",
    read: "k()",
    fix: true,
};

const PRELUDE: &str = r#"import { createSignal, createMemo, createEffect, createRenderEffect, createStore, createRoot, runWithOwner, onCleanup, onSettled, untrack, merge, omit } from "solid-js";
import { log } from "solid-equiv";
const [s, setS] = createSignal("OLD");
const [st, setSt] = createStore({ v: "OLD" });
const [k] = createSignal("K");
const mm = createMemo(() => s() + "!");
"#;

/// The default `App`.
const APP: &str = "<Probe p={s()} />";

/// A whole module: `declare` at the top level (with the sources' other writes in `writes`),
/// `Probe` with `body`, and `App` rendering `app`. The module writes every source once, from a
/// timer, after the first render settles.
fn whole(declare: &str, writes: &str, body: &str, app: &str) -> String {
    format!(
        "{PRELUDE}{declare}\nconst write = () => {{ setS(\"NEW\"); setSt((d) => {{ d.v = \"NEW\"; }}); {writes} }};\n{WRITE_LATER}\nfunction Probe(props) {{\n  {body}\n}}\nexport const App = () => {app};\n"
    )
}

/// The module: the probe's component with the capture, its uses written `written` (`id`, or
/// the source read at the use, as the fix writes it).
fn module(source: &Source, probe: &Probe, written: &str) -> String {
    let body = probe.body.replace("id", written);
    whole(
        "",
        "",
        &format!(
            "{}\n  const id = {};\n  {body}",
            source.declare, source.read
        ),
        APP,
    )
}

/// The production harness: one write of every source, after the first render settles.
const WRITE_LATER: &str = "setTimeout(() => write());";

/// The read inlined where the probe uses `id`, parenthesized when it is computed.
fn inlined(source: &Source) -> String {
    if source.read.starts_with('`') {
        format!("({})", source.read)
    } else {
        source.read.to_owned()
    }
}

/// What the rule must answer on one of [`EXTRAS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    /// Nothing reported.
    Silent,
    /// Every use reported with this phrase and a fix; the fixed program is side B.
    Fixed(&'static str),
    /// Every use reported with this phrase and no fix; the read written by hand is side B.
    Unfixed(&'static str),
}

/// What the two programs of one of [`EXTRAS`] must show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Runs {
    /// The same everywhere: nothing to report, and nothing a read at the use would change.
    Same,
    /// A is stale and B is fresh, with the same first render and no new error or console
    /// output: the report is right, and so is the fix when B is the rule's.
    StaleFresh,
    /// The same first render, and no error or console output in B that A does not have: the
    /// fix is safe where freshness is not observable (a source pending when the code runs).
    Clean,
    /// B's first render differs: why no fix is offered.
    FirstRender,
    /// B runs differently somewhere: no read at the use is the same program.
    Differs,
    /// A shows the write (the code that reads the capture runs again and reads the source
    /// again): not stale, nothing to report.
    Fresh,
    /// The development build logs this diagnostic for B and not for A (an error or a warning):
    /// why no fix is offered. Production says nothing of it.
    Development(&'static str),
}

/// A reproducer: `Probe`'s body with the capture, its uses written `ID`.
struct Extra {
    name: &'static str,
    /// Top-level declarations.
    declare: &'static str,
    /// Statements the module's one write also runs.
    writes: &'static str,
    /// `Probe`'s body: the capture (`const id = …`) and its uses, written `ID`.
    body: &'static str,
    /// The read written by hand at the uses, for side B when the rule offers no fix.
    read: &'static str,
    app: &'static str,
    rule: Rule,
    runs: Runs,
}

const ASYNC: &str = "const am = createMemo(async () => s(), { loadingValue: \"PENDING\" });";
const ASYNC_APP: &str = "<Probe p={am()} />";
const GETTER: &str = "let sequence = 0;\nconst data = { get next() { return ++sequence; } };";

/// The review's reproducers (blockers 1 to 6 of `sol-pr4`) and their sibling shapes.
const EXTRAS: &[Extra] = &[
    // Blocker 1: a read in an effect's callback. The development build throws on a pending
    // source and warns on any; the rule reports the capture and offers no fix there.
    Extra {
        name: "1 a pending prop read in an effect's callback",
        declare: ASYNC,
        writes: "",
        body: r#"const id = props.p;
  createEffect(() => s(), () => { log("read " + ID); });
  return <i />;"#,
        read: "props.p",
        app: ASYNC_APP,
        rule: Rule::Unfixed("this effect runs again later"),
        runs: Runs::Development("PENDING_ASYNC_UNTRACKED_READ"),
    },
    Extra {
        name: "1 a signal read in an effect's callback",
        declare: "",
        writes: "",
        body: r#"const id = s();
  createEffect(() => s(), () => { log("read " + ID); });
  return <i />;"#,
        read: "s()",
        app: APP,
        rule: Rule::Unfixed("this effect runs again later"),
        runs: Runs::Development("STRICT_READ_UNTRACKED"),
    },
    Extra {
        name: "1 a render effect's callback",
        declare: "",
        writes: "",
        body: r#"const id = props.p;
  createRenderEffect(() => s(), () => { log("read " + ID); });
  return <i />;"#,
        read: "props.p",
        app: APP,
        rule: Rule::Unfixed("this effect runs again later"),
        runs: Runs::Development("STRICT_READ_UNTRACKED"),
    },
    Extra {
        name: "1 a helper an effect and a handler both call",
        declare: "",
        writes: "",
        body: r#"const id = props.p;
  const send = () => log("read " + ID);
  createEffect(() => s(), () => { send(); });
  return <button onClick={() => send()}>x</button>;"#,
        read: "props.p",
        app: APP,
        rule: Rule::Unfixed("reads that value, not the current one"),
        runs: Runs::Development("STRICT_READ_UNTRACKED"),
    },
    Extra {
        name: "1 a helper the setup and a handler both call",
        declare: "",
        writes: "",
        body: r#"const id = props.p;
  const send = () => log("read " + ID);
  send();
  return <button onClick={() => send()}>x</button>;"#,
        read: "props.p",
        app: APP,
        rule: Rule::Unfixed("this event handler runs later"),
        runs: Runs::Development("STRICT_READ_UNTRACKED"),
    },
    Extra {
        name: "1 a pending prop under untrack in an effect's callback",
        declare: ASYNC,
        writes: "",
        body: r#"const id = props.p;
  createEffect(() => s(), () => { untrack(() => log("read " + ID)); });
  return <i />;"#,
        read: "props.p",
        app: ASYNC_APP,
        rule: Rule::Unfixed("this effect runs again later"),
        runs: Runs::Differs,
    },
    // The phases where the fix is offered, with a source that is pending when they run.
    Extra {
        name: "1 a pending prop in a handler",
        declare: ASYNC,
        writes: "",
        body: r#"const id = props.p;
  return <button onClick={() => log("read " + ID)}>x</button>;"#,
        read: "props.p",
        app: ASYNC_APP,
        rule: Rule::Fixed("this event handler runs later"),
        runs: Runs::Clean,
    },
    Extra {
        name: "1 a pending prop in a timer and a cleanup",
        declare: ASYNC,
        writes: "",
        body: r#"const id = props.p;
  setTimeout(() => log("read " + ID), 5);
  onCleanup(() => log("read " + ID));
  return <i />;"#,
        read: "props.p",
        app: ASYNC_APP,
        rule: Rule::Fixed("runs later"),
        runs: Runs::Clean,
    },
    Extra {
        name: "1 a handler after an await",
        declare: "",
        writes: "",
        body: r#"const id = props.p;
  return <button onClick={async () => { await null; log("read " + ID); }}>x</button>;"#,
        read: "props.p",
        app: APP,
        rule: Rule::Fixed("this event handler runs later"),
        runs: Runs::StaleFresh,
    },
    Extra {
        name: "1 a timer set in an effect's callback",
        declare: "",
        writes: "",
        body: r#"const id = props.p;
  createEffect(() => 0, () => { setTimeout(() => log("read " + ID), 5); });
  return <i />;"#,
        read: "props.p",
        app: APP,
        rule: Rule::Fixed("this timer callback runs later"),
        runs: Runs::StaleFresh,
    },
    // Blocker 2: a computed value is never inlined.
    Extra {
        name: "2 a getter beside the read",
        declare: GETTER,
        writes: "",
        body: r#"const id = props.p + data.next;
  return <p>{ID}:{sequence}</p>;"#,
        read: "(props.p + data.next)",
        app: APP,
        rule: Rule::Unfixed("this JSX shows it once"),
        runs: Runs::FirstRender,
    },
    Extra {
        name: "2 a getter on a branch",
        declare: GETTER,
        writes: "",
        body: r#"const id = props.p && data.next;
  return <button onClick={() => log("read " + ID + ":" + sequence)}>x</button>;"#,
        read: "(props.p && data.next)",
        app: APP,
        rule: Rule::Unfixed("this event handler runs later"),
        runs: Runs::Differs,
    },
    Extra {
        name: "2 a conversion that runs code",
        declare: "let sequence = 0;\nconst unit = { toString() { return String(++sequence); } };",
        writes: "",
        body: r#"const id = `${props.p}${unit}`;
  return <p>{ID}:{sequence}</p>;"#,
        read: "(`${props.p}${unit}`)",
        app: APP,
        rule: Rule::Unfixed("this JSX shows it once"),
        runs: Runs::FirstRender,
    },
    // Blocker 3: an array pattern iterates.
    Extra {
        name: "3 a set destructured",
        declare: "const [items, setItems] = createSignal(new Set([\"OLD\"]));",
        writes: "setItems(new Set([\"NEW\"]));",
        body: r#"const [id] = items();
  return <p>{ID}</p>;"#,
        read: "items()[0]",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Differs,
    },
    // Blocker 4: `/*@static*/` is the author's decision.
    Extra {
        name: "4 marked static in a function child",
        declare: "",
        writes: "",
        body: r#"const id = props.p;
  return <p>{() => <i>{/*@static*/ ID}</i>}</p>;"#,
        read: "props.p",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Differs,
    },
    Extra {
        name: "4 marked static in the JSX",
        declare: "",
        writes: "",
        body: r#"const id = props.p;
  return <p title={/*@static*/ ID}>{/*@static*/ ID}</p>;"#,
        read: "props.p",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    // Blocker 5: a change to a source is not a change to every value read from it.
    Extra {
        name: "5 a key omit removes",
        declare: "",
        writes: "",
        body: r#"const q = omit(props, "p");
  const id = q.p;
  return <button onClick={() => log("read " + ID)}>{ID}</button>;"#,
        read: "q.p",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Extra {
        name: "5 a key merge shadows",
        declare: "",
        writes: "",
        body: r#"const q = merge(props, { p: "FIXED" });
  const id = q.p;
  return <button onClick={() => log("read " + ID)}>{ID}</button>;"#,
        read: "q.p",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Extra {
        name: "5 a store key nothing writes",
        declare: "const [table, setTable] = createStore({ n: \"OLD\", fixed: \"FIXED\" });",
        writes: "setTable((d) => { d.n = \"NEW\"; });",
        body: r#"const id = table.fixed;
  const { fixed } = table;
  return <button onClick={() => log("read " + ID + fixed)}>{ID}</button>;"#,
        read: "table.fixed",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Extra {
        name: "5 a store's object kept while its member changes",
        declare: "const [table, setTable] = createStore({ user: { name: \"OLD\" } });\nconst show = (user) => user.name;",
        writes: "setTable((d) => { d.user.name = \"NEW\"; });",
        body: r#"const id = table.user;
  return <button onClick={() => log("read " + show(ID))}>{show(ID)}</button>;"#,
        read: "table.user",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Extra {
        name: "5 a memo that re-runs and returns the same value",
        declare: "",
        writes: "",
        body: r#"const m = createMemo(() => { s(); return "FIXED"; });
  const id = m();
  return <button onClick={() => log("read " + ID)}>{ID}</button>;"#,
        read: "m()",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Extra {
        name: "5 a stable object with live members, read from a prop",
        declare: "const routerState = { location: { get path() { return s(); } }, params: { get id() { return s(); } } };\nconst show = (value) => value.path ?? value.id;",
        writes: "",
        body: r#"const id = props.routerState.location;
  const params = props.routerState.params;
  const data = createMemo(() => s() && untrack(() => (log("read " + show(ID) + show(params)), 1)));
  return <i data-path={show(ID)}>{data()}</i>;"#,
        read: "props.routerState.location",
        app: "<Probe p={s()} routerState={routerState} />",
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    // Blocker 6: an owner the module does not show to outlive its code.
    Extra {
        name: "6 a cleanup registered by a helper in a root disposed at once",
        declare: "",
        writes: "",
        body: r#"const id = props.p;
  function register() { onCleanup(() => log("read " + ID)); }
  createRoot((dispose) => { register(); dispose(); });
  return <i />;"#,
        read: "props.p",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Extra {
        name: "6 a memo and an effect in a root disposed at once",
        declare: "",
        writes: "",
        body: r#"const id = props.p;
  createRoot((dispose) => {
    const m = createMemo(() => "m:" + ID);
    const n = createMemo(() => s() && untrack(() => "n:" + ID));
    log("read " + m() + n());
    dispose();
  });
  return <i />;"#,
        read: "props.p",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Extra {
        name: "6 a cleanup under no owner",
        declare: "",
        writes: "",
        body: r#"const id = props.p;
  runWithOwner(null, () => { onCleanup(() => log("read " + ID)); });
  return <i />;"#,
        read: "props.p",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Extra {
        name: "6 a cleanup registered by a helper under the component",
        declare: "",
        writes: "",
        body: r#"const id = props.p;
  function register() { onCleanup(() => log("read " + ID)); }
  register();
  return <i />;"#,
        read: "props.p",
        app: APP,
        rule: Rule::Fixed("this cleanup runs later"),
        runs: Runs::StaleFresh,
    },
    // Fix forms.
    Extra {
        name: "a store's member destructured, a shorthand",
        declare: "",
        writes: "",
        body: r#"const { v: id } = st;
  return <button onClick={() => log("read " + JSON.stringify({ ID }))}>x</button>;"#,
        read: "st.v",
        app: APP,
        rule: Rule::Fixed("this event handler runs later"),
        runs: Runs::StaleFresh,
    },
];

/// Functions called in place (an IIFE at the top level of `Probe`'s body; its value form): run
/// once with the body, so their `const`s are captures like the body's, reported and fixed as
/// the body's are, in JSX too. A fix there can make an element dynamic and so renumber the
/// later hydration keys, as Solid's own compiler does for the same source: each program is
/// judged against its own server (#102), as a fix check is. And the ones that run again
/// (written in JSX, in a handler, a named `function` that calls itself): silent.
const IN_PLACE: &[Extra] = &[
    in_place(
        "a block's const in its JSX",
        r#"const t = (() => { const id = props.p; return <b>{ID}</b>; })();
  return <i>{t}</i>;"#,
        "props.p",
        Rule::Fixed("this JSX shows it once"),
        Runs::StaleFresh,
    ),
    in_place(
        "a block's const in its handler",
        r#"const icon = <i />;
  const t = (() => { const id = props.p; return <button onClick={() => log("read " + ID)}>{icon}</button>; })();
  return t;"#,
        "props.p",
        Rule::Fixed("this event handler runs later"),
        Runs::StaleFresh,
    ),
    in_place(
        "a function block's const in a timer",
        r#"(function () { const id = s(); setTimeout(() => log("read " + ID), 5); })();
  return <i />;"#,
        "s()",
        Rule::Fixed("this timer callback runs later"),
        Runs::StaleFresh,
    ),
    in_place(
        "a block's const in a memo",
        r#"const t = (() => { const id = props.p; const m = createMemo(() => "m:" + ID); return <i>{m()}</i>; })();
  return <p>{t}</p>;"#,
        "props.p",
        Rule::Fixed("this computation re-runs only on what it tracks"),
        Runs::StaleFresh,
    ),
    in_place(
        "a block in a block, a store",
        r#"const t = (() => { const u = (() => { const id = st.v; return <b>{ID}</b>; })(); return <i>{u}</i>; })();
  return <p>{t}</p>;"#,
        "st.v",
        Rule::Fixed("this JSX shows it once"),
        Runs::StaleFresh,
    ),
    in_place(
        "a value called in place, a memo",
        r#"const id = (() => mm())();
  return <i title={ID}>{ID}</i>;"#,
        "mm()",
        Rule::Fixed("this JSX shows it once"),
        Runs::StaleFresh,
    ),
    in_place(
        "a value called in place, computed",
        r#"const id = (() => "c:" + s())();
  return <button onClick={() => log("read " + ID)}>x</button>;"#,
        r#"("c:" + s())"#,
        Rule::Unfixed("this event handler runs later"),
        Runs::StaleFresh,
    ),
    // #102's shapes: JSX created before the returned JSX, its later keys renumbered by the fix.
    in_place(
        "a block's const as a component's prop",
        r#"const Label = (p) => <b>{p.text}</b>;
  const t = (() => { const id = props.p; return <span><Label text={ID} /><i /></span>; })();
  return <p>{t}<i /></p>;"#,
        "props.p",
        Rule::Fixed("this JSX shows it once"),
        Runs::StaleFresh,
    ),
    in_place(
        "a body const in a value block's JSX",
        r#"const id = props.p;
  const t = (() => <b>{ID}</b>)();
  return <i>{t}<i /></i>;"#,
        "props.p",
        Rule::Fixed("this JSX shows it once"),
        Runs::StaleFresh,
    ),
    in_place(
        "a body const in a block's JSX",
        r#"const id = props.p;
  const t = (() => { const u = <b>{ID}</b>; return <span>{u}<i /></span>; })();
  return <p>{t}<i /></p>;"#,
        "props.p",
        Rule::Fixed("this JSX shows it once"),
        Runs::StaleFresh,
    ),
    // opus-pr7 B1: a named `function` that calls itself again later (a polling loop) reads the
    // source again; the capture shows the write.
    in_place(
        "a named function that calls itself",
        r#"(function tick(n) { const id = s(); setTimeout(() => { log("read " + ID); if (n < 3) tick(n + 1); }, 20); })(0);
  return <i />;"#,
        "s()",
        Rule::Silent,
        Runs::Fresh,
    ),
    in_place(
        "a block in JSX",
        r#"return <p>{(() => { const id = props.p; return <b>{ID}</b>; })()}</p>;"#,
        "props.p",
        Rule::Silent,
        Runs::Same,
    ),
    in_place(
        "a value called in place in JSX",
        r#"return <p>{(() => { const id = (() => props.p)(); return ID; })()}</p>;"#,
        "props.p",
        Rule::Silent,
        Runs::Same,
    ),
    in_place(
        "a block in a handler",
        r#"return <button onClick={() => (() => { const id = props.p; log("read " + ID); })()}>x</button>;"#,
        "props.p",
        Rule::Silent,
        Runs::Same,
    ),
];

/// `let`s no reference writes, read as `const`s, and aliases of the props object (`const q =
/// props`), whose members are the same props: stale, and fixed as #4's captures. A `let` an
/// effect keeps current is written: silent, and the read at the use runs the same.
const ALIASES_LETS: &[Extra] = &[
    in_place(
        "a let never written, in JSX",
        r#"let id = props.p;
  return <i>{ID}</i>;"#,
        "props.p",
        Rule::Fixed("this JSX shows it once"),
        Runs::StaleFresh,
    ),
    in_place(
        "a let never written, a signal in a handler",
        r#"let id = s();
  return <button onClick={() => log("read " + ID)}>x</button>;"#,
        "s()",
        Rule::Fixed("this event handler runs later"),
        Runs::StaleFresh,
    ),
    in_place(
        "a let never written, a store in a timer",
        r#"let id = st.v;
  setTimeout(() => log("read " + ID), 5);
  return <i />;"#,
        "st.v",
        Rule::Fixed("this timer callback runs later"),
        Runs::StaleFresh,
    ),
    in_place(
        "an alias of props, in JSX",
        r#"const q = props;
  const id = q.p;
  return <i title={ID}>{ID}</i>;"#,
        "q.p",
        Rule::Fixed("this JSX shows it once"),
        Runs::StaleFresh,
    ),
    in_place(
        "a let alias of merge's result, in a handler",
        r#"const m = merge({ x: 1 }, props);
  let q = m;
  const id = q.p;
  return <button onClick={() => log("read " + ID)}>x</button>;"#,
        "q.p",
        Rule::Fixed("this event handler runs later"),
        Runs::StaleFresh,
    ),
    in_place(
        "a memo over an alias's prop, in JSX",
        r#"const q = props;
  const m = createMemo(() => "m:" + q.p);
  const id = m();
  return <i>{ID}</i>;"#,
        "m()",
        Rule::Fixed("this JSX shows it once"),
        Runs::StaleFresh,
    ),
    in_place(
        "a let an effect keeps current, in a handler",
        r#"let id = props.p;
  createEffect(() => props.p, (v) => { id = v; });
  return <button onClick={() => log("read " + ID)}>x</button>;"#,
        "props.p",
        Rule::Silent,
        Runs::Same,
    ),
    // A `ref={id}` writes the `let` (the compiler's `id = <element>`, opus-pr8 B1): silent, and
    // no read at the use is the same program (A reads the element).
    in_place(
        "a let a native element's ref writes, in a handler",
        r#"let id = props.p;
  return <button ref={id} onClick={() => log("read " + ID)}>x</button>;"#,
        "props.p",
        Rule::Silent,
        Runs::Differs,
    ),
    Extra {
        name: "a let a component's ref writes, in a timer",
        declare: REF_CHILD,
        writes: "",
        body: r#"let id = props.p;
  setTimeout(() => log("read " + ID), 5);
  return <Child ref={id} />;"#,
        read: "props.p",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Differs,
    },
    Extra {
        name: "a let alias a component's ref writes, a memo over it in a timer",
        declare: REF_CHILD,
        writes: "",
        body: r#"let q = props;
  const m = createMemo(() => "m:" + q.p);
  const id = m();
  setTimeout(() => log("read " + ID), 5);
  return <Child ref={q} />;"#,
        read: "m()",
        app: APP,
        rule: Rule::Silent,
        runs: Runs::Differs,
    },
];

/// A component that forwards its `ref` to an element.
const REF_CHILD: &str = "function Child(p) { return <b ref={p.ref}>c</b>; }";

const fn in_place(
    name: &'static str,
    body: &'static str,
    read: &'static str,
    rule: Rule,
    runs: Runs,
) -> Extra {
    Extra {
        name,
        declare: "",
        writes: "",
        body,
        read,
        app: APP,
        rule,
        runs,
    }
}

/// `.tsrx` code blocks (`Probe`'s body a TSRX component body, `@{ … }`): one in setup lowers to a
/// function called in place there (stale; B is the rule's fix, the read at the use, as
/// `solid_project`'s `tests/tsrx.rs` asserts); one in JSX is re-run by its insert (silent: the
/// same).
const TSRX: &[Extra] = &[
    in_place(
        "a code block in setup",
        r#"const t = @{ const id = props.p; <b>{ID}</b> };
  <i>{t}</i>"#,
        "props.p",
        Rule::Fixed("this JSX shows it once"),
        Runs::StaleFresh,
    ),
    in_place(
        "a code block in setup, a timer",
        r#"const t = @{ const id = s(); setTimeout(() => log("read " + ID), 5); <b /> };
  <i>{t}</i>"#,
        "s()",
        Rule::Fixed("this timer callback runs later"),
        Runs::StaleFresh,
    ),
    in_place(
        "a code block in JSX",
        r#"<p>{@{ const id = props.p; <b>{ID}</b> }}</p>"#,
        "props.p",
        Rule::Silent,
        Runs::Same,
    ),
];

/// A read after an `await` in an async computation (`solid/reactivity`'s after-`await` kind):
/// `Probe`'s body as written (side A), and side B, the same with the read moved before the
/// first `await` (where it is tracked). `log` shows what the computation computed each run.
struct Moved {
    /// Top-level code before `Probe`, the same on both sides.
    declare: &'static str,
    name: &'static str,
    original: &'static str,
    moved: &'static str,
    rule: Rule,
    runs: Runs,
}

const AFTER_AWAIT_PHRASE: &str = "is read after an `await`";

const AFTER_AWAIT: &[Moved] = &[
    Moved {
        declare: "",
        name: "after await: a memo reads a prop",
        original: r#"const m = createMemo(async () => { await null; return "m:" + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const v = props.p; await null; return "m:" + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    Moved {
        declare: "",
        name: "after await: a memo reads a signal after `const r = await …`",
        original: r#"const m = createMemo(async () => { const r = await Promise.resolve("m:"); return r + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const v = s(); const r = await Promise.resolve("m:"); return r + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    Moved {
        declare: "",
        name: "after await: a memo reads a store's member",
        original: r#"const m = createMemo(async () => { await null; return "m:" + st.v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const v = st.v; await null; return "m:" + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    Moved {
        declare: "",
        name: "after await: a memo reads a memo",
        original: r#"const m = createMemo(async () => { await null; return "m:" + mm(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const v = mm(); await null; return "m:" + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    Moved {
        declare: "",
        name: "after await: an effect's compute function reads a prop",
        original: r#"createEffect(async () => { await null; return props.p; }, (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"createEffect(async () => { const v = props.p; await null; return v; }, (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    Moved {
        declare: "",
        name: "after await: a render effect's compute function reads a signal",
        original: r#"createRenderEffect(async function () { await 1; return s(); }, (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"createRenderEffect(async function () { const v = s(); await 1; return v; }, (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    // Read before the `await` as well: tracked there, so the memo runs again.
    Moved {
        declare: "",
        name: "after await: read before it too (silent)",
        original: r#"const m = createMemo(async () => { const first = props.p; await null; return first + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const first = props.p; await null; return first + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    // A signal nothing writes: nothing to miss.
    Moved {
        declare: "",
        name: "after await: an unchanging signal (silent)",
        original: r#"const m = createMemo(async () => { await null; return "m:" + k(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const v = k(); await null; return "m:" + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    // Read before the `await` under another name (opus-pr12 B1): Solid tracks the source, not
    // the name, so the memo runs again and the read after the `await` sees the new value.
    Moved {
        declare: "",
        name: "after await: a derived function reads the prop before it (silent)",
        original: r#"const url = () => "u" + props.p;
  const m = createMemo(async () => { const r = await Promise.resolve(url()); return r + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const url = () => "u" + props.p;
  const m = createMemo(async () => { const v = props.p; const r = await Promise.resolve(url()); return r + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Moved {
        declare: "",
        name: "after await: a memo over the signal before it (silent)",
        original: r#"const m = createMemo(async () => { const r = await Promise.resolve(mm()); return r + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const v = s(); const r = await Promise.resolve(mm()); return r + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Moved {
        declare: "",
        name: "after await: a store alias read before it (silent)",
        original: r#"const q = st;
  const m = createMemo(async () => { const a = q.v; await null; return a + st.v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const q = st;
  const m = createMemo(async () => { const a = q.v; const v = st.v; await null; return a + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Moved {
        declare: "",
        name: "after await: a props alias read before it (silent)",
        original: r#"const q = props;
  const m = createMemo(async () => { const a = q.p; await null; return a + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const q = props;
  const m = createMemo(async () => { const a = q.p; const v = props.p; await null; return a + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Moved {
        declare: "",
        name: "after await: an accessor alias called before it (silent)",
        original: r#"const get = s;
  const m = createMemo(async () => { const a = get(); await null; return a + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const get = s;
  const m = createMemo(async () => { const a = get(); const v = s(); await null; return a + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Moved {
        declare: "const readS = () => s();",
        name: "after await: a module helper reads the signal before it (silent)",
        original: r#"const m = createMemo(async () => { const a = readS(); await null; return a + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const a = readS(); const v = s(); await null; return a + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Moved {
        declare: "",
        name: "after await: a merged props object read before it (silent)",
        original: r#"const o = merge(props, { x: 1 });
  const m = createMemo(async () => { const a = o.p; await null; return a + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const o = merge(props, { x: 1 });
  const m = createMemo(async () => { const a = o.p; const v = props.p; await null; return a + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    Moved {
        declare: "const o = { get v() { return s(); } };",
        name: "after await: a local object's getter reads the signal before it (silent)",
        original: r#"const m = createMemo(async () => { const a = o.v; await null; return a + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const a = o.v; const v = s(); await null; return a + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    // Code the module does not see runs before the `await` (facts-gaps L5): a getter the
    // setup handed to it reads the prop there, so the memo runs again. Silent only because the
    // prop escaped; the same call with nothing handed out is still reported. Through
    // `globalThis` (a host global, real in the run): a free name would be a stub.
    Moved {
        declare: r#"globalThis.register = (f) => { globalThis.registered = f; };
globalThis.load = async () => "/api/" + globalThis.registered();"#,
        name: "after await: a foreign call runs a getter the setup handed out (silent)",
        original: r#"globalThis.register(() => props.p);
  const m = createMemo(async () => { const url = await globalThis.load(); return url + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"globalThis.register(() => props.p);
  const m = createMemo(async () => { const v = props.p; const url = await globalThis.load(); return url + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    // A foreign call before the `await`, nothing handed out: a plain signal after it is
    // reported (the memo over it in the prelude is one nothing outside the module can read). A
    // prop after it is not: code the module does not see may read a source the prop's getter
    // reads (stale here, but recall the rule gives up).
    Moved {
        declare: r#"globalThis.load = async () => "/api/";"#,
        name: "after await: a foreign call before it, nothing handed out",
        original: r#"const m = createMemo(async () => { const url = await globalThis.load(); return url + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const v = s(); const url = await globalThis.load(); return url + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    Moved {
        declare: r#"globalThis.load = async () => "/api/";"#,
        name: "after await: a foreign call before it, a prop after it (silent)",
        original: r#"const m = createMemo(async () => { const url = await globalThis.load(); return url + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const v = props.p; const url = await globalThis.load(); return url + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::StaleFresh,
    },
    // A store's nested proxy handed out (opus-pr12-escaped F1): the code the module does not
    // see reads it before the `await`, so the memo runs again on the push and reads it fresh.
    Moved {
        declare: r#"import { createStore as createListStore } from "solid-js";
const [ls, setLs] = createListStore({ list: ["a"] });
setTimeout(() => setLs((d) => { d.list.push("b"); }));
globalThis.register = (list) => { globalThis.registered = list; };
globalThis.load = async () => "n" + globalThis.registered.length;"#,
        name: "after await: a foreign call reads a store's nested proxy handed out (silent)",
        original: r#"globalThis.register(ls.list);
  const m = createMemo(async () => { const u = await globalThis.load(); return u + ":" + ls.list.length; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"globalThis.register(ls.list);
  const m = createMemo(async () => { const v = ls.list.length; const u = await globalThis.load(); return u + ":" + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Same,
    },
    // The proxy never handed out: stale, but a store's member after code the module does not
    // see is silent (a member may be a getter over a source that code read).
    Moved {
        declare: r#"import { createStore as createListStore } from "solid-js";
const [ls, setLs] = createListStore({ list: ["a"] });
setTimeout(() => setLs((d) => { d.list.push("b"); }));
globalThis.load = async () => "n";"#,
        name: "after await: a foreign call before it, the store's proxy never handed out (silent)",
        original: r#"const m = createMemo(async () => { const u = await globalThis.load(); return u + ":" + (ls.list.length > 1 ? "NEW" : "OLD"); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const v = ls.list.length > 1 ? "NEW" : "OLD"; const u = await globalThis.load(); return u + ":" + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::StaleFresh,
    },
    // Read by nothing before the `await` (the effects oracle, `CheckCx::effects`): the props
    // only named, a function created and not called, a long run of code that runs nothing
    // (past the 256 nodes the walk the oracle replaced looked at). Reported: the memo never
    // runs again, as the read moved before the `await` makes it.
    Moved {
        declare: "",
        name: "after await: the props only named before it",
        original: r#"const m = createMemo(async () => { const q = props; await null; return "m:" + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const q = props; const v = props.p; await null; return "m:" + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    Moved {
        declare: "",
        name: "after await: a function created before it, not called",
        original: r#"const m = createMemo(async () => { const later = () => s(); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const later = () => s(); const v = s(); await null; return "m:" + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    Moved {
        declare: "",
        name: "after await: a long run of code before it that runs nothing",
        original: r#"const m = createMemo(async () => { const a = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]; await null; return "m:" + s() + a.length; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const a = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]; const v = s(); await null; return "m:" + v + a.length; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    // The self-review's shapes: a getter that reads the signal between the `await` and the
    // read runs untracked too; a thenable (code the module does not see) whose `then` writes
    // the signal, once, from a microtask, while the memo is pending.
    Moved {
        declare: "const o = { get v() { return s(); } };",
        name: "after await: a getter between it and the read",
        original: r#"const m = createMemo(async () => { await null; const a = o.v; return "m:" + a + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const v = s(); await null; const a = o.v; return "m:" + a + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    Moved {
        declare: r#"let wrote = false;
globalThis.thenable = { then(resolve) { if (!wrote) { wrote = true; setS("MID"); } resolve("m:"); } };"#,
        name: "after await: a foreign thenable whose `then` writes the signal",
        original: r#"const m = createMemo(async () => { const r = await globalThis.thenable; return r + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const v = s(); const r = await globalThis.thenable; return r + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    // A function handed to `runWithOwner` before the `await` runs at once, but untracked
    // (Solid 2.0.4 sets `tracking = false`): its read subscribes nothing.
    Moved {
        declare: "",
        name: "after await: read before it only under `runWithOwner`",
        original: r#"const m = createMemo(async () => { runWithOwner(null, () => s()); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { runWithOwner(null, () => s()); const v = s(); await null; return "m:" + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Unfixed(AFTER_AWAIT_PHRASE),
        runs: Runs::StaleFresh,
    },
    // A memo created and read in place before the `await` (the review's blocker): its function
    // reads the signal, the computation reads the memo, so it tracks the signal and the read
    // after the `await` is fresh. In every spelling of that read.
    Moved {
        declare: "",
        name: "after await: a memo created and read before it (silent)",
        original: r#"const m = createMemo(async () => { createMemo(() => s())(); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { createMemo(() => s())(); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    Moved {
        declare: "",
        name: "after await: a memo created and read through `call` before it (silent)",
        original: r#"const m = createMemo(async () => { createMemo(() => s()).call(); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { createMemo(() => s()).call(); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    Moved {
        declare: "",
        name: "after await: a memo created and read through a sequence before it (silent)",
        original: r#"const m = createMemo(async () => { (0, createMemo(() => s()))(); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { (0, createMemo(() => s()))(); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    Moved {
        declare: "",
        name: "after await: an IIFE reads a memo it creates before it (silent)",
        original: r#"const m = createMemo(async () => { (() => createMemo(() => s())())(); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { (() => createMemo(() => s())())(); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    // A source read before the `await`, and after it a memo or a prop computed from it (F1,
    // F2, F4): the computation tracks the source, so it runs again when the read changes.
    Moved {
        declare: "",
        name: "after await: the signal before it, a memo over it after (silent)",
        original: r#"const m = createMemo(async () => { const a = s(); await null; return "m:" + mm(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const a = s(); await null; return "m:" + mm(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    Moved {
        declare: "",
        name: "after await: the signal before it, a prop computed from it after (silent)",
        original: r#"const m = createMemo(async () => { const a = s(); await null; return "m:" + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const a = s(); await null; return "m:" + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    Moved {
        declare: "",
        name: "after await: the signal converted in the awaited call, a memo over it after (silent)",
        original: r#"const m = createMemo(async () => { await Promise.resolve(String(s())); return "m:" + mm(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { await Promise.resolve(String(s())); return "m:" + mm(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    Moved {
        declare: "const alias = mm;",
        name: "after await: the signal before it, a memo alias after (silent)",
        original: r#"const m = createMemo(async () => { const a = s(); await null; return "m:" + alias(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const a = s(); await null; return "m:" + alias(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    Moved {
        declare: "",
        name: "after await: the signal before it, a prop of a merged props object after (silent)",
        original: r#"const m = createMemo(async () => { const q = merge(props, { x: 1 }); const a = s(); await null; return "m:" + q.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const q = merge(props, { x: 1 }); const a = s(); await null; return "m:" + q.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    // Code the module does not see reads, before the `await`, a memo over the signal (F7), a
    // memo a function handed out creates, or a source a memo after the `await` is computed
    // from: the computation tracks the signal.
    Moved {
        declare: "globalThis.peek = (f) => f();",
        name: "after await: a global reads a memo over the signal before it (silent)",
        original: r#"const m = createMemo(async () => { globalThis.peek(mm); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { globalThis.peek(mm); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    Moved {
        declare: "globalThis.peek = (f) => f();\nconst make = () => createMemo(() => s())();",
        name: "after await: a global runs a function that creates and reads a memo over the signal (silent)",
        original: r#"const m = createMemo(async () => { globalThis.peek(make); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { globalThis.peek(make); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    Moved {
        declare: "globalThis.peek = (f) => f();\nconst readS = () => s();",
        name: "after await: a global reads the signal a memo after it is computed from (silent)",
        original: r#"const m = createMemo(async () => { globalThis.peek(readS); await null; return "m:" + mm(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { globalThis.peek(readS); await null; return "m:" + mm(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    Moved {
        declare: "globalThis.peek = (f) => f();\nconst alias = mm;",
        name: "after await: a global reads a memo alias before it (silent)",
        original: r#"const m = createMemo(async () => { globalThis.peek(alias); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { globalThis.peek(alias); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    // The self-review's other shapes: the props spread before the `await` (every getter runs);
    // a store's path, or the whole store, read before it.
    Moved {
        declare: "",
        name: "after await: the props spread before it (silent)",
        original: r#"const m = createMemo(async () => { const q = { ...props }; await null; return "m:" + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const q = { ...props }; await null; return "m:" + props.p; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    Moved {
        declare: "",
        name: "after await: the store's path read before it (silent)",
        original: r#"const m = createMemo(async () => { const a = st.v; await null; return "m:" + st.v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const a = st.v; await null; return "m:" + st.v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    Moved {
        declare: "",
        name: "after await: the whole store read by a global before it (silent)",
        original: r#"const m = createMemo(async () => { const a = JSON.stringify(st); await null; return "m:" + st.v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const a = JSON.stringify(st); await null; return "m:" + st.v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::Fresh,
    },
    // Recall the rule gives up (silent, though stale): a read under `untrack` (its function is
    // handed out), a root's function (Solid runs it without handing it out), a plain store's
    // member after a signal read (a store's member may be a getter over it).
    Moved {
        declare: "",
        name: "after await: read before it only under `untrack` (silent)",
        original: r#"const m = createMemo(async () => { untrack(() => s()); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { untrack(() => s()); const v = s(); await null; return "m:" + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::StaleFresh,
    },
    // The delta gate's lost rows (conformance hydration/diagnostics.spec.tsx): a signal made
    // from a prop (not proven plain: the prop may be a function, a derived signal's) read after
    // an `await` of a foreign call's value. Stale, and silent: the code before the `await` may
    // track a source the signal is computed from.
    Moved {
        declare: "",
        name: "after await: a signal made from a prop, after a foreign call's value (silent)",
        original: r#"const [id, setId] = createSignal(props.p); setTimeout(() => setId("NEW"));
  const m = createMemo(async () => { await Promise.resolve(); return "m:" + id(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const [id, setId] = createSignal(props.p); setTimeout(() => setId("NEW"));
  const m = createMemo(async () => { const v = id(); await Promise.resolve(); return "m:" + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::StaleFresh,
    },
    Moved {
        declare: "",
        name: "after await: the signal before it, a store's member after (silent)",
        original: r#"const m = createMemo(async () => { const a = k(); await null; return "m:" + a + st.v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { const a = k(); const v = st.v; await null; return "m:" + a + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::StaleFresh,
    },
    Moved {
        declare: "",
        name: "after await: read before it only in a root's function (silent)",
        original: r#"const m = createMemo(async () => { createRoot(() => s()); await null; return "m:" + s(); });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        moved: r#"const m = createMemo(async () => { createRoot(() => s()); const v = s(); await null; return "m:" + v; });
  createEffect(() => m(), (v) => { log("read " + v); });
  return <i />;"#,
        rule: Rule::Silent,
        runs: Runs::StaleFresh,
    },
];

fn rule(source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx()).unwrap();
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
    let check = solid_check::rule("solid/reactivity").unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Error)],
    )
}

fn input(name: &str, source: &str, tsrx: bool) -> Input {
    let (extension, kind) = if tsrx {
        ("tsrx", InputKind::Tsrx)
    } else {
        ("jsx", InputKind::Jsx)
    };
    Input {
        path: format!("stale-captures/{name}.{extension}").into(),
        filename: format!("{name}.{extension}"),
        source: source.to_owned(),
        kind,
    }
}

/// `source` (side A) against `other` (side B), as one case.
fn pair(name: &str, source: &str, other: &str, tsrx: bool) -> CaseInput {
    let mut case = CaseInput::single(input(name, source, tsrx));
    case.variants = Some([[None, None], [Some(input(name, other, tsrx)), None]]);
    case
}

/// Every entry of the runs whose name starts with `run`. Of a side's hydrations, only its own:
/// its client on its own server's HTML (the first of that side's hydrations, numbered `#n` in
/// the order they ran; the worker's A→B and B→A runs come after). One program's client on the
/// other's HTML is no program anyone runs: a fix that makes an element dynamic renumbers the
/// later hydration keys, as Solid's own compiler does (#102).
fn entries<'l>(logs: &'l serde_json::Value, run: &str) -> Vec<&'l str> {
    let order = |name: &str| {
        name.rsplit_once(" #")
            .and_then(|(_, n)| n.parse::<usize>().ok())
            .unwrap_or(usize::MAX)
    };
    let runs = logs
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| name.starts_with(run));
    let own = run
        .starts_with("hydrate ")
        .then(|| runs.clone().map(|(name, _)| order(name)).min())
        .flatten();
    runs.filter(|(name, _)| own.is_none_or(|own| order(name) == own))
        .flat_map(|(_, lines)| lines.as_array().into_iter().flatten())
        .filter_map(|line| line.as_str())
        .collect()
}

/// `text` with its hydration keys' values (`_hk="…"`, `data-hk="…"`, escaped quotes included)
/// read as `#`: what renders, not how the keys are numbered.
fn keyless(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = ["_hk=", "data-hk="]
        .iter()
        .filter_map(|key| rest.find(key).map(|at| (at, key.len())))
        .min()
    {
        let (at, len) = at;
        out.push_str(&rest[..at + len]);
        rest = &rest[at + len..];
        let quote = ["\\\"", "\"", "&quot;"]
            .into_iter()
            .find(|quote| rest.starts_with(quote));
        let end = match quote {
            Some(quote) => rest[quote.len()..]
                .find(quote)
                .map_or(rest.len(), |end| quote.len() * 2 + end),
            None => rest
                .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
                .unwrap_or(rest.len()),
        };
        out.push('#');
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

#[test]
fn keyless_reads_hydration_keys_as_hash() {
    assert_eq!(
        keyless(r#"<p _hk="0-1"><b data-hk=2>x</b><i _hk=\"3\"></i><s _hk=&quot;4&quot;></s></p>"#),
        r#"<p _hk=#><b data-hk=#>x</b><i _hk=#></i><s _hk=#></s></p>"#
    );
}

/// The first entry starting with `prefix` of the runs whose name starts with `run`.
fn first<'l>(logs: &'l serde_json::Value, run: &str, prefix: &str) -> Option<&'l str> {
    entries(logs, run)
        .into_iter()
        .find_map(|line| line.strip_prefix(prefix))
}

/// One case: what the rule must say, what the runs must show, the two programs.
struct Case {
    name: String,
    /// A `.tsrx` module (`TSRX`): its rule verdict is `solid_project`'s `tests/tsrx.rs`, whose
    /// fix is side B written here.
    tsrx: bool,
    rule: Rule,
    runs: Runs,
    original: String,
    /// Side B: the read written at the use by hand (replaced by the rule's fix when it has one).
    other: String,
}

/// The matrix (each source with each probe, the unchanging source with every probe), then
/// [`EXTRAS`].
fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for probe in PROBES {
        for source in SOURCES.iter().chain([&UNCHANGING]) {
            let (rule, runs) = match probe.expect {
                // The unchanging source is never reported.
                _ if source.name == UNCHANGING.name => (Rule::Silent, Runs::Same),
                Expect::Silent => (Rule::Silent, Runs::Same),
                Expect::Reported(phrase, fix) if fix && source.fix => {
                    (Rule::Fixed(phrase), Runs::StaleFresh)
                }
                Expect::Reported(phrase, _) => (Rule::Unfixed(phrase), Runs::StaleFresh),
            };
            cases.push(Case {
                name: format!("{} / {}", probe.name, source.name),
                tsrx: false,
                rule,
                runs,
                original: module(source, probe, "id"),
                other: module(source, probe, &inlined(source)),
            });
        }
    }
    let tsrx = TSRX.iter().map(|extra| (extra, true));
    for (extra, tsrx) in EXTRAS
        .iter()
        .chain(IN_PLACE)
        .chain(ALIASES_LETS)
        .map(|extra| (extra, false))
        .chain(tsrx)
    {
        let module = |written: &str| {
            let module = whole(
                extra.declare,
                extra.writes,
                &extra.body.replace("ID", written),
                extra.app,
            );
            if tsrx {
                module.replacen("function Probe(props) {", "function Probe(props) @{", 1)
            } else {
                module
            }
        };
        cases.push(Case {
            name: extra.name.to_owned(),
            tsrx,
            rule: extra.rule,
            runs: extra.runs,
            original: module("id"),
            other: module(extra.read),
        });
    }
    for moved in AFTER_AWAIT {
        cases.push(Case {
            name: moved.name.to_owned(),
            tsrx: false,
            rule: moved.rule,
            runs: moved.runs,
            original: whole(moved.declare, "", moved.original, APP),
            other: whole(moved.declare, "", moved.moved, APP),
        });
    }
    cases
}

/// The rule's verdict on a case, and side B: the source with every fix applied, or the read
/// written by hand where the rule offers none.
fn checked(case: &Case, failures: &mut Vec<String>) -> String {
    let name = &case.name;
    if case.tsrx {
        return case.other.clone();
    }
    let found = rule(&case.original);
    let messages = || {
        found
            .iter()
            .map(|diagnostic| &diagnostic.message)
            .collect::<Vec<_>>()
    };
    match case.rule {
        Rule::Silent => {
            if !found.is_empty() {
                failures.push(format!(
                    "{name}: silent expected, reported {:?}",
                    messages()
                ));
            }
            case.other.clone()
        }
        Rule::Fixed(phrase) | Rule::Unfixed(phrase) => {
            if found.is_empty()
                || !found
                    .iter()
                    .all(|diagnostic| diagnostic.message.contains(phrase))
            {
                failures.push(format!(
                    "{name}: `{phrase}` expected, reported {:?}",
                    messages()
                ));
            }
            let fixes = found
                .iter()
                .filter(|diagnostic| !diagnostic.suggestions.is_empty())
                .count();
            if matches!(case.rule, Rule::Unfixed(_)) {
                if fixes != 0 {
                    failures.push(format!("{name}: no fix expected, {fixes} offered"));
                }
                return case.other.clone();
            }
            if fixes != found.len() {
                failures.push(format!(
                    "{name}: a fix expected on each of {} reports, {fixes} offered",
                    found.len()
                ));
            }
            found
                .iter()
                .rev()
                .fold(case.original.clone(), |code, diagnostic| {
                    diagnostic
                        .suggestions
                        .first()
                        .map_or(code.clone(), |fix| fix.apply(&code))
                })
        }
    }
}

/// The harness's runs of every case against `build` of Solid's runtime, compiled by `backend`.
fn agree(build: Build, backend: &str) {
    let ours = Backend::parse(backend).unwrap();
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
    let mut failures = Vec::new();
    let cases = cases();
    let mut inputs = Vec::new();
    for case in &cases {
        let other = checked(case, &mut failures);
        // In the matrix, the rule's fix is exactly the read at the use.
        if matches!(case.rule, Rule::Fixed(_)) && case.name.contains(" / ") && other != case.other {
            failures.push(format!(
                "{}: the fix is not the read at the use\n{other}\nexpected\n{}",
                case.name, case.other
            ));
        }
        inputs.push(pair(
            &format!("case-{}", inputs.len()),
            &case.original,
            &other,
            case.tsrx,
        ));
    }
    let results = run_in(&inputs, &config, build);
    let mut counts = [0usize; 3];
    for (case, result) in cases.iter().zip(&results) {
        verdict(case, build, result, &mut failures);
        counts[match case.rule {
            Rule::Fixed(_) => 0,
            Rule::Unfixed(_) => 1,
            Rule::Silent => 2,
        }] += 1;
    }
    eprintln!(
        "stale captures ({build:?}): {} reported with a fix, {} reported without, {} silent",
        counts[0], counts[1], counts[2]
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn stale_captures_agree_with_the_production_build() {
    agree(Build::Production, "ours");
}

/// The same cases against the development build, in every mode of the harness: the DOM, both
/// server outputs and hydration.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn stale_captures_agree_with_the_development_build_in_every_mode() {
    agree(Build::Development, "ours+dev=true");
}

/// The runs of one case against what it must show.
fn verdict(case: &Case, build: Build, result: &CaseResult, failures: &mut Vec<String>) {
    let name = &case.name;
    if result.crashed() {
        failures.push(format!("{name}: crashed: {:?}", result.crash));
        return;
    }
    let Some(logs) = result.logs.as_ref() else {
        failures.push(format!("{name}: no logs"));
        return;
    };
    let shows_new = |run: &str| entries(logs, run).iter().any(|line| line.contains("NEW"));
    // Errors and console output: what a program must not gain.
    let noise = |run: &str| {
        let mut lines: Vec<String> = entries(logs, run)
            .into_iter()
            .filter(|line| line.starts_with("error ") || line.starts_with("console "))
            .map(|line| line.replace("NEW", "*").replace("OLD", "*"))
            .collect();
        lines.sort();
        lines
    };
    let sides = [
        ("client a:", "client b:"),
        ("server a:", "server b:"),
        ("hydrate a:", "hydrate b:"),
    ];
    // B has no error and no console output A does not have (as multisets).
    let clean = |failures: &mut Vec<String>| {
        for (a, b) in sides {
            let mut left = noise(a);
            for line in noise(b) {
                match left.iter().position(|other| *other == line) {
                    Some(at) => {
                        left.swap_remove(at);
                    }
                    None => failures.push(format!("{name} ({b}): new output: {line}")),
                }
            }
        }
    };
    let same_first_render = |failures: &mut Vec<String>| {
        for (run, prefix) in [
            ("client", "dom mount: "),
            ("server", "html "),
            ("hydrate", "hydration "),
        ] {
            let a = first(logs, &format!("{run} a:"), prefix).map(keyless);
            let b = first(logs, &format!("{run} b:"), prefix).map(keyless);
            if a != b {
                failures.push(format!(
                    "{name}: the first render differs ({run}): {a:?} / {b:?}"
                ));
            }
        }
    };
    match case.runs {
        Runs::Same => {
            // The development build warns on a read written by hand in the component's setup
            // or in an effect's callback (`STRICT_READ_UNTRACKED`): one more reason the rule
            // says nothing there, and no difference in what the program does.
            let differences: Vec<_> = result
                .differences
                .iter()
                .filter(|difference| {
                    !(build == Build::Development
                        && difference.category == "console"
                        && difference.a == "(end)"
                        && difference.b.contains("STRICT_READ_UNTRACKED"))
                        // Its after-`await` twin: Solid warns on a read after an `await` even
                        // of a source nothing writes, which the rule leaves alone.
                        && !(build == Build::Development
                            && difference.category == "console"
                            && difference.b == "(end)"
                            && difference.a.contains("UNTRACKED_READ_AFTER_AWAIT"))
                })
                .collect();
            if !differences.is_empty() {
                failures.push(format!(
                    "{name}: the read at the use runs differently: {differences:?}"
                ));
            }
        }
        Runs::StaleFresh => {
            // Stale: the capture never shows the write; fresh: the read at the use does.
            for (original, fixed) in [
                ("client a:dom", "client b:dom"),
                ("hydrate a:domH", "hydrate b:domH"),
            ] {
                if shows_new(original) || !shows_new(fixed) {
                    failures.push(format!(
                        "{name}: {original} shows NEW: {}, {fixed}: {}\n{:?}\n{:?}",
                        shows_new(original),
                        shows_new(fixed),
                        entries(logs, original),
                        entries(logs, fixed)
                    ));
                }
            }
            // The rule's fix is the same program but for the read.
            if matches!(case.rule, Rule::Fixed(_)) {
                same_first_render(failures);
                clean(failures);
            }
        }
        Runs::Clean => {
            same_first_render(failures);
            clean(failures);
        }
        Runs::FirstRender => {
            let differs = [
                ("client", "dom mount: "),
                ("server", "html "),
                ("hydrate", "hydration "),
            ]
            .iter()
            .any(|(run, prefix)| {
                first(logs, &format!("{run} a:"), prefix)
                    != first(logs, &format!("{run} b:"), prefix)
            });
            if !differs {
                failures.push(format!("{name}: the first render is the same"));
            }
        }
        Runs::Differs => {
            if result.differences.is_empty() {
                failures.push(format!("{name}: the read at the use runs the same"));
            }
        }
        Runs::Fresh => {
            for run in ["client a:dom", "hydrate a:domH"] {
                if !shows_new(run) {
                    failures.push(format!(
                        "{name}: {run} never shows NEW\n{:?}",
                        entries(logs, run)
                    ));
                }
            }
        }
        Runs::Development(code) => {
            if build == Build::Development {
                let count = |side: &str| {
                    entries(logs, side)
                        .iter()
                        .filter(|line| line.contains(code))
                        .count()
                };
                if count("client b:dom") <= count("client a:dom") {
                    failures.push(format!(
                        "{name}: the development build does not log {code} for the read at the use\n{:?}\n{:?}",
                        entries(logs, "client a:dom"),
                        entries(logs, "client b:dom")
                    ));
                }
            }
        }
    }
}

/// The development build's fresh client with a synchronous flush: the same cases, the write in
/// `after()`.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn stale_captures_agree_with_the_development_build() {
    let mut failures = Vec::new();
    let cases = cases();
    let mut modules = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let other = checked(case, &mut failures);
        modules.push((format!("{index}a"), dev(&case.original), case.tsrx));
        modules.push((format!("{index}b"), dev(&other), case.tsrx));
    }
    let ran = run_dev(&modules);
    for (index, case) in cases.iter().enumerate() {
        let name = &case.name;
        let (a, b) = (&ran[2 * index], &ran[2 * index + 1]);
        let new = |ran: &DevRun| ran.trace.iter().any(|line| line.contains("NEW"));
        // B has no error and no warning A does not have.
        let clean = |failures: &mut Vec<String>| {
            let mut left: Vec<&String> = a.errors.iter().chain(&a.warnings).collect();
            for line in b.errors.iter().chain(&b.warnings) {
                match left.iter().position(|other| *other == line) {
                    Some(at) => {
                        left.swap_remove(at);
                    }
                    None => failures.push(format!("{name}: new output: {line}")),
                }
            }
        };
        if !a.errors.is_empty() {
            failures.push(format!("{name} (original): {:?}", a.errors));
        }
        // The runner flushes synchronously after `after()` (a `flush()` the module does not
        // show), in the task that rendered: a microtask queued in the body runs after that
        // write and reads it. Only a synchronous flush makes it stale (in the production
        // harness, whose write comes from a later task, the capture and the read agree), so the
        // rule is silent on it; here the difference is the expected one.
        // An async computation's code after its `await` runs from a microtask, after this
        // runner's synchronous checks: the production and development harness runs (every
        // mode) show those cases.
        if name.starts_with("after await:") {
            continue;
        }
        if name.starts_with("microtask /") && !name.ends_with("/ unchanging") {
            if !new(b) || new(a) {
                failures.push(format!(
                    "{name}: a microtask after a synchronous flush: the capture should read the old value, the read the new one\n{:?}\n{:?}",
                    a.trace, b.trace
                ));
            }
            continue;
        }
        match case.runs {
            Runs::Same => {
                if a.trace != b.trace {
                    failures.push(format!(
                        "{name}: the read at the use runs differently\n{:?}\n{:?}",
                        a.trace, b.trace
                    ));
                }
            }
            Runs::StaleFresh => {
                if new(a) || !new(b) {
                    failures.push(format!(
                        "{name}: the original shows NEW: {}, the read: {}\n{:?}\n{:?}",
                        new(a),
                        new(b),
                        a.trace,
                        b.trace
                    ));
                }
                if matches!(case.rule, Rule::Fixed(_)) {
                    clean(&mut failures);
                }
            }
            Runs::Clean => clean(&mut failures),
            // This runner runs the timers pending at the disposal once, not the ones they set:
            // a loop's later rounds are the production harness's to show.
            Runs::Fresh => {}
            // The first render and the harness's differences are the harness's to show.
            Runs::FirstRender | Runs::Differs => {}
            // With this runner's synchronous flush a pending source may have settled when
            // the code runs: the diagnostic is the named one, or the strict read's warning.
            Runs::Development(code) => {
                let count = |ran: &DevRun| {
                    ran.errors
                        .iter()
                        .chain(&ran.warnings)
                        .filter(|line| {
                            line.contains(code) || line.contains("STRICT_READ_UNTRACKED")
                        })
                        .count()
                };
                if count(b) <= count(a) {
                    failures.push(format!(
                        "{name}: the development build does not log {code} for the read at the use\n{:?} {:?}\n{:?} {:?}",
                        a.errors, a.warnings, b.errors, b.warnings
                    ));
                }
            }
        }
    }
    eprintln!("stale captures (development): {} cases", cases.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A probe module for the development runner: `log` traces (`__t`), the write in `after()`,
/// then the handler's event on what `App` rendered, and what the rendered tree shows traced
/// before and after the write. The runner renders under `createRoot`, with no container Solid
/// delegates `click` from: the handlers listen to `scroll` there (bound on the element itself),
/// as `pure_writes.rs`'s do.
fn dev(module: &str) -> String {
    let module = module
        .replace("onClick={", "onScroll={")
        .replace(
            "import { log } from \"solid-equiv\";\n",
            "const log = (text) => { __t(text); };\n",
        )
        .replace(&format!("{WRITE_LATER}\n"), "");
    let at = module.find("export const App = () => ").expect("an App");
    let (head, app) = module.split_at(at);
    let app = app
        .trim_end()
        .trim_start_matches("export const App = () => ")
        .trim_end_matches(';');
    let module = format!(
        "{head}let shown;\nexport const App = () => (shown = {app});\nconst __show = (phase) => {{ const node = shown; if (node instanceof Node) __t(phase + \" \" + node.outerHTML); }};\nexport const after = () => {{ __show(\"before\"); write(); flush(); __show(\"after\"); if (shown instanceof Node) shown.dispatchEvent(new Event(\"scroll\")); }};\n"
    );
    module.replace("import { createSignal,", "import { flush, createSignal,")
}

struct DevRun {
    trace: Vec<String>,
    errors: Vec<String>,
    warnings: Vec<String>,
}

/// The development build's runs (`runner/dev_writes.cjs`), one per module.
fn run_dev(cases: &[(String, String, bool)]) -> Vec<DevRun> {
    let backend = Backend::parse("ours+dev=true").unwrap();
    let input: Vec<serde_json::Value> = cases
        .iter()
        .map(|(key, source, tsrx)| {
            let file = if *tsrx { "probe.tsrx" } else { "probe.jsx" };
            let probe = backend
                .compile(key, file, source, Mode::Dom)
                .unwrap_or_else(|error| panic!("{key}: {error}"));
            serde_json::json!({ "key": key, "probe": probe })
        })
        .collect();
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("dev_writes.cjs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(serde_json::to_string(&input).unwrap().as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let results: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let strings = |value: &serde_json::Value, field: &str| -> Vec<String> {
        value[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item.as_str().unwrap().to_owned())
            .collect()
    };
    results
        .iter()
        .map(|result| DevRun {
            trace: strings(result, "trace"),
            errors: strings(result, "errors"),
            warnings: strings(result, "warnings"),
        })
        .collect()
}
