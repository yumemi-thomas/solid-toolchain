//! `solid/no-write-in-pure-computation` and the Solid component prop table
//! (`solid_semantic::calls::SolidComponent::reads`, FACTS2 S) against Solid 2.0.4's
//! development build, the oracle the merge gates of #10 used (`gate-pr10.md` …
//! `gate6-pr10.md`; production never throws): their probes, checked in.
//!
//! - **Writes.** Each probe module writes a signal as `__w("k"), setN(1), __ok("k")`; the
//!   runner (`runner/dev_writes.cjs`) renders it under `createRoot`, flushes, runs its optional
//!   `after()`, disposes and flushes, with a foreign `lib.js` (`Wrapper`, `register`, `wrap`,
//!   `box`/`drainBox`) that reads what it is given in its own cleanups. Every write the rule
//!   reports throws `REACTIVE_WRITE_IN_OWNED_SCOPE` there (a hit with no ok); a silent one may
//!   throw (a missed report is allowed) or run.
//! - **The table.** For each component and prop, a probe builds the element and never inserts
//!   it; the prop's getter logs the phase it is read in and whether a computation observes the
//!   read. Each cell's claim is held: [`ReadIn::Setup`]: read once, while the element is
//!   built, unobserved; [`ReadIn::OwnMemo`]: every read observed, and while the element is
//!   built when the probe puts the component in the state that reads the prop (not read at
//!   all otherwise); [`ReadIn::Eager`]: read while the element is built in that state (a
//!   boundary's fallback: with children that throw or are pending); [`ReadIn::Lazy`]: not read
//!   until the returned accessor is called; [`ReadIn::PassedOn`]: never read by the component.
//!   Every cell of the table has a probe.
//! - **When functions run.** One module whose functions log when they run and which of their
//!   holders are then running: [`When::Now`] ⇒ every run is while the holder runs;
//!   [`Scheduled::Timer`] ⇒ none is; and what [`Scheduled`]'s roles document (an eager memo and
//!   a render effect's halves run while the holder does, an effect's effect half at the flush,
//!   a cleanup at disposal).
//! - **When callbacks run** (fact C4, `Calls::when`). A second module: [`When::Now`] for an
//!   array method's callback on an array the realm made ⇒ every run is while the holder runs;
//!   a `const` function passed by name to a timer, `queueMicrotask` or `onCleanup` ⇒ the
//!   literal's role ([`Scheduled::Timer`] and [`Scheduled::Microtask`] never with the holder,
//!   [`Scheduled::Cleanup`] at disposal); [`Scheduled::Mapped`] ⇒ the row or branch function
//!   runs, and what its own code reads no computation observes (untracked), as
//!   [`SolidComponent::maps`] documents for `For`, `Repeat`, `Show`, `Match` and `mapArray`.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Document, Severity};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::{Calls, Host, ReadIn, Scheduled, SolidComponent, Unrun, When};
use solid_semantic::{Imports, build_scoping};

const HEADER: &str = r#"import { createRoot, createSignal, createMemo, createEffect, createRenderEffect, untrack, runWithOwner, Show, Switch, Match, For, Repeat, Errored, Loading, Reveal } from "solid-js";
import { Dynamic, Portal, NoHydration, Hydration } from "@solidjs/web";
import { Wrapper, register, wrap, box, drainBox } from "./lib.js";
const [n, setN] = createSignal(0);
const [on, setOn] = createSignal(true);
const Bye = () => {
  __w("bye"), setN(1), __ok("bye");
  return null;
};
"#;

/// What every write probe ends with: the module renders its own `App` (a tag of this module,
/// as the gates' modules did), and hands the runner its disposer.
const FOOTER: &str = r#"
let disposeRoot;
createRoot((d) => {
  disposeRoot = d;
  return <App />;
});
export const dispose = () => disposeRoot();
"#;

/// The write probes (id, the module's body after the header).
const WRITES: &[(&str, &str)] = &[
    // Controls: reported, and the development build throws.
    ("c0 div", "const App = () => <div><Bye /></div>;"),
    (
        "c1 memo",
        r#"const App = () => { createMemo(() => { __w("m"), setN(1), __ok("m"); return 1; }); return null; }"#,
    ),
    (
        "c2 effect compute",
        r#"const App = () => { createEffect(() => { __w("e"), setN(1), __ok("e"); }, () => {}); return null; }"#,
    ),
    (
        "c3 render effect compute",
        r#"const App = () => { createRenderEffect(() => { __w("re"), setN(1), __ok("re"); }, () => {}); return null; }"#,
    ),
    (
        "h2 contained Show",
        "const App = () => <div><Show when={on()}><Bye /></Show></div>;",
    ),
    (
        "h4 contained Switch",
        "const App = () => <div><Switch><Match when={on()}><Bye /></Match></Switch></div>;",
    ),
    (
        "h7 Show fallback",
        "const App = () => <div><Show when={false} fallback={<Bye />}>x</Show></div>;",
    ),
    (
        "k6 Switch fallback",
        "const App = () => <div><Switch fallback={<Bye />}><Match when={false}>x</Match></Switch></div>;",
    ),
    (
        "k9 fragment Match",
        "const App = () => <div><Switch><><Match when={on()}><Bye /></Match></></Switch></div>;",
    ),
    (
        "h15 conditional",
        "const App = () => <div>{on() ? <Bye /> : null}</div>;",
    ),
    (
        "b9 nested flow",
        "const App = () => <div><Show when={on()}><Switch><Match when={true}><p><Show when={true}><Bye /></Show></p></Match></Switch></Show></div>;",
    ),
    // B4: a site in a foreign component's props or children (silent; the write runs in its
    // cleanup).
    (
        "n8 Wrapper children",
        "const App = () => <Wrapper><Bye /></Wrapper>;",
    ),
    (
        "a3 stored then passed",
        "const App = () => { const el = <div><Show when={on()}><Bye /></Show></div>; return <Wrapper>{el}</Wrapper>; }",
    ),
    // B5: `For` reads lazily, a stray `Match` hands its props out (silent).
    (
        "b1 For fallback",
        "const App = () => { const list = <For each={[]} fallback={<Bye />}>{(x) => x}</For>; return <Wrapper>{list}</Wrapper>; }",
    ),
    (
        "b2 stray Match",
        "const App = () => { const m = <Match when={true}><Bye /></Match>; return <Wrapper>{m}</Wrapper>; }",
    ),
    (
        "b10 Match as farewell",
        "const App = () => { const m = <Match when={true} children={<Bye />} />; return <Wrapper farewell={m} />; }",
    ),
    // B6: a `Match` inside a `Switch`'s `{…}` (silent).
    (
        "n1 wrapped Match",
        "const App = () => <div><Switch>{wrap(<Match when={false}><Bye /></Match>)}</Switch></div>;",
    ),
    (
        "n3 boxed Match",
        "const App = () => { drainBox(); return <div><Switch>{(box.m = <Match when={false}><Bye /></Match>)}</Switch></div>; }",
    ),
    (
        "n27 mapped Match",
        "const App = () => <div><Switch>{[<Match when={false}><Bye /></Match>].map(wrap)}</Switch></div>;",
    ),
    // B7: a flow whose value is not held by a native element (silent).
    (
        "h11 uncontained Show",
        "const App = () => { const s = <Show when={on()}><Bye /></Show>; return <Wrapper>{s}</Wrapper>; }",
    ),
    (
        "h13 fragment memo",
        "const App = () => { const f = <>{on() ? <Bye /> : null}</>; return <Wrapper>{f}</Wrapper>; }",
    ),
    // Not pure scopes, or no write reached (silent).
    (
        "effect half",
        r#"const App = () => { createEffect(() => on(), () => { __w("eh"), setN(1), __ok("eh"); }); return null; }"#,
    ),
    (
        "runWithOwner null",
        r#"const App = () => { createMemo(() => { runWithOwner(null, () => { __w("rw"), setN(1), __ok("rw"); }); return 1; }); return null; }"#,
    ),
    (
        "handler",
        r#"const App = () => <button onClick={() => { __w("h"), setN(1), __ok("h"); }} />;"#,
    ),
    (
        "IIFE in a memo",
        r#"const App = () => { createMemo(() => { (() => { __w("i"), setN(1), __ok("i"); })(); return 1; }); return null; }"#,
    ),
    (
        "p66 parameter default",
        r#"function Def(props = (__w("d"), setN(1), __ok("d"), {})) { return null; }
const App = () => <div><Def /></div>;"#,
    ),
    // A prop a trusted component reads once in its setup (`Show`'s `keyed`): the write runs
    // where the element is created.
    (
        "s1 Show keyed",
        r#"const App = () => <div><Show when={on()} keyed={(__w("sk"), setN(1), __ok("sk"), false)}>x</Show></div>;"#,
    ),
    (
        "s2 Show keyed component",
        "const App = () => <div><Show when={on()} keyed={(<Bye />, false)}>x</Show></div>;",
    ),
    (
        "s3 For keyed",
        r#"const App = () => <div><For each={[1]} keyed={(__w("fk"), setN(1), __ok("fk"), true)}>{(x) => x}</For></div>;"#,
    ),
    (
        "b6 toggled Show",
        "const App = () => <div><Show when={on()}><Bye /></Show></div>;\nexport function after() { setOn(false); setOn(true); }",
    ),
];

/// The table's probes: (component, prop, whether the probe puts the component in the state
/// that reads the prop, declarations, the element built and never inserted, with the prop read
/// through `__r("Component.prop")`).
const TABLE: &[(&str, &str, bool, &str, &str)] = &[
    (
        "Show",
        "when",
        true,
        "",
        r#"<Show when={(__r("Show.when"), true)}>x</Show>"#,
    ),
    (
        "Show",
        "keyed",
        true,
        "",
        r#"<Show when={true} keyed={(__r("Show.keyed"), false)}>x</Show>"#,
    ),
    (
        "Show",
        "children",
        true,
        "",
        r#"<Show when={true}>{(__r("Show.children"), "x")}</Show>"#,
    ),
    (
        "Show",
        "children",
        false,
        "",
        r#"<Show when={false}>{(__r("Show.children"), "x")}</Show>"#,
    ),
    (
        "Show",
        "fallback",
        true,
        "",
        r#"<Show when={false} fallback={(__r("Show.fallback"), "f")}>x</Show>"#,
    ),
    (
        "Show",
        "fallback",
        false,
        "",
        r#"<Show when={true} fallback={(__r("Show.fallback"), "f")}>x</Show>"#,
    ),
    (
        "Switch",
        "children",
        true,
        "",
        r#"<Switch>{(__r("Switch.children"), <Match when={true}>x</Match>)}</Switch>"#,
    ),
    (
        "Switch",
        "fallback",
        true,
        "",
        r#"<Switch fallback={(__r("Switch.fallback"), "f")}><Match when={false}>x</Match></Switch>"#,
    ),
    (
        "Switch",
        "fallback",
        false,
        "",
        r#"<Switch fallback={(__r("Switch.fallback"), "f")}><Match when={true}>x</Match></Switch>"#,
    ),
    (
        "Match",
        "when",
        true,
        "",
        r#"<Match when={(__r("Match.when"), true)}>x</Match>"#,
    ),
    (
        "Match",
        "keyed",
        true,
        "",
        r#"<Match when={true} keyed={(__r("Match.keyed"), false)}>x</Match>"#,
    ),
    (
        "Match",
        "children",
        true,
        "",
        r#"<Match when={true}>{(__r("Match.children"), "x")}</Match>"#,
    ),
    (
        "For",
        "each",
        true,
        "",
        r#"<For each={(__r("For.each"), [1])}>{(x) => x}</For>"#,
    ),
    (
        "For",
        "keyed",
        true,
        "",
        r#"<For each={[1]} keyed={(__r("For.keyed"), true)}>{(x) => x}</For>"#,
    ),
    (
        "For",
        "children",
        true,
        "",
        r#"<For each={[1]}>{(__r("For.children"), (x) => x)}</For>"#,
    ),
    (
        "For",
        "fallback",
        true,
        "",
        r#"<For each={[]} fallback={(__r("For.fallback"), "f")}>{(x) => x}</For>"#,
    ),
    (
        "Repeat",
        "count",
        true,
        "",
        r#"<Repeat count={(__r("Repeat.count"), 1)}>{(i) => i}</Repeat>"#,
    ),
    (
        "Repeat",
        "from",
        true,
        "",
        r#"<Repeat count={1} from={(__r("Repeat.from"), 0)}>{(i) => i}</Repeat>"#,
    ),
    (
        "Repeat",
        "children",
        true,
        "",
        r#"<Repeat count={1}>{(__r("Repeat.children"), (i) => i)}</Repeat>"#,
    ),
    (
        "Repeat",
        "fallback",
        true,
        "",
        r#"<Repeat count={0} fallback={(__r("Repeat.fallback"), "f")}>{(i) => i}</Repeat>"#,
    ),
    (
        "Errored",
        "children",
        true,
        "",
        r#"<Errored fallback={() => "e"}>{(__r("Errored.children"), "x")}</Errored>"#,
    ),
    (
        "Errored",
        "fallback",
        false,
        "",
        r#"<Errored fallback={(__r("Errored.fallback"), () => "e")}>x</Errored>"#,
    ),
    (
        "Errored",
        "fallback",
        true,
        "const boom = () => { throw new Error(\"boom\"); };",
        r#"<Errored fallback={(__r("Errored.fallback"), () => "e")}>{boom()}</Errored>"#,
    ),
    (
        "Loading",
        "children",
        true,
        "",
        r#"<Loading fallback="l">{(__r("Loading.children"), "x")}</Loading>"#,
    ),
    (
        "Loading",
        "fallback",
        false,
        "",
        r#"<Loading fallback={(__r("Loading.fallback"), "l")}>x</Loading>"#,
    ),
    (
        "Loading",
        "fallback",
        true,
        "const pending = createMemo(() => new Promise(() => {}));",
        r#"<Loading fallback={(__r("Loading.fallback"), "l")}>{pending()}</Loading>"#,
    ),
    (
        "Loading",
        "on",
        true,
        "",
        r#"<Loading fallback="l" on={(__r("Loading.on"), 1)}>x</Loading>"#,
    ),
    (
        "Reveal",
        "children",
        true,
        "",
        r#"<Reveal>{(__r("Reveal.children"), "x")}</Reveal>"#,
    ),
    (
        "Reveal",
        "order",
        true,
        "",
        r#"<Reveal order={(__r("Reveal.order"), "sequential")}>x</Reveal>"#,
    ),
    (
        "Reveal",
        "collapsed",
        true,
        "",
        r#"<Reveal collapsed={(__r("Reveal.collapsed"), false)}>x</Reveal>"#,
    ),
    (
        "Dynamic",
        "component",
        true,
        "",
        r#"<Dynamic component={(__r("Dynamic.component"), "i")} />"#,
    ),
    (
        "Dynamic",
        "children",
        true,
        "",
        r#"<Dynamic component={() => null}>{(__r("Dynamic.children"), "x")}</Dynamic>"#,
    ),
    (
        "Portal",
        "mount",
        true,
        "",
        r#"<Portal mount={(__r("Portal.mount"), document.body)}>x</Portal>"#,
    ),
    (
        "Portal",
        "children",
        true,
        "",
        r#"<Portal>{(__r("Portal.children"), "x")}</Portal>"#,
    ),
    (
        "NoHydration",
        "children",
        true,
        "",
        r#"<NoHydration>{(__r("NoHydration.children"), "x")}</NoHydration>"#,
    ),
    (
        "Hydration",
        "children",
        true,
        "",
        r#"<Hydration>{(__r("Hydration.children"), "x")}</Hydration>"#,
    ),
];

/// The reports of the rule on `source`: the key of each reported write (the `__w("k")` the
/// write follows).
fn reported(source: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule("solid/no-write-in-pure-computation").expect("the rule");
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    diagnostics
        .iter()
        .map(|diagnostic| {
            let before = &source[..diagnostic.span.start as usize];
            let at = before.rfind("__w(\"").expect("a marked write") + 5;
            let end = source[at..].find('"').expect("a key") + at;
            source[at..end].to_owned()
        })
        .collect()
}

#[derive(Debug, Default)]
struct Ran {
    hits: Vec<String>,
    oks: Vec<String>,
    reads: Vec<String>,
    trace: Vec<String>,
    errors: Vec<String>,
}

/// Runs the compiled cases in the development build (`runner/dev_writes.cjs`).
fn run_dev(cases: &[(String, String)]) -> Vec<Ran> {
    let backend = Backend::parse("ours+dev=true").unwrap();
    let input: Vec<serde_json::Value> = cases
        .iter()
        .map(|(key, source)| {
            let probe = backend
                .compile(key, "probe.tsx", source, Mode::Dom)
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
        .map(|result| Ran {
            hits: strings(result, "hits"),
            oks: strings(result, "oks"),
            reads: strings(result, "reads"),
            trace: strings(result, "trace"),
            errors: strings(result, "errors"),
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_writes_throw_in_the_development_build() {
    let cases: Vec<(String, String)> = WRITES
        .iter()
        .map(|(id, body)| ((*id).to_owned(), format!("{HEADER}{body}\n{FOOTER}")))
        .collect();
    let ran = run_dev(&cases);
    let (mut reports, mut threw_silent, mut ran_silent) = (0usize, 0usize, 0usize);
    let mut failures = Vec::new();
    for ((id, source), ran) in cases.iter().zip(&ran) {
        if ran.errors.iter().any(|error| error.starts_with("bundle")) {
            failures.push(format!("{id}: {:?}", ran.errors));
            continue;
        }
        let reported = reported(source);
        for key in &reported {
            reports += 1;
            let threw = ran.hits.contains(key) && !ran.oks.contains(key);
            if !threw {
                failures.push(format!(
                    "{id}: reported `{key}`, but the development build ran it (hits {:?}, oks {:?}, errors {:?})",
                    ran.hits, ran.oks, ran.errors
                ));
            }
        }
        for key in ran.hits.iter().filter(|key| !reported.contains(key)) {
            if ran.oks.contains(key) {
                ran_silent += 1;
            } else {
                threw_silent += 1;
            }
        }
    }
    eprintln!(
        "pure writes: {reports} reported writes threw; silent: {ran_silent} ran, {threw_silent} threw (missed reports, allowed)"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(reports >= 10, "{reports} reports");
    assert!(ran_silent >= 8, "{ran_silent} silent writes ran");
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_prop_table_agrees_with_the_development_build() {
    let cases: Vec<(String, String)> = TABLE
        .iter()
        .map(|(component, prop, _, declarations, element)| {
            (
                format!("{component}.{prop}"),
                format!(
                    "{HEADER}{declarations}\nlet held;\nexport function App() {{ held = {element}; return null; }}\nexport const demand = () => {{ let value = held; while (typeof value === \"function\") value = value(); }};\n"
                ),
            )
        })
        .collect();
    let ran = run_dev(&cases);
    let mut failures = Vec::new();
    for ((component, prop, active, _, _), ran) in TABLE.iter().zip(&ran) {
        let key = format!("{component}.{prop}");
        if ran.errors.iter().any(|error| error.starts_with("bundle")) {
            failures.push(format!("{key}: {:?}", ran.errors));
            continue;
        }
        let cell = SolidComponent::named(component)
            .unwrap_or_else(|| panic!("{component} is in the table"))
            .reads(prop)
            .unwrap_or_else(|| panic!("{key} is in the table"));
        let reads = &ran.reads;
        let tracked = |read: &String| read.ends_with("+tracked");
        let during = |phase: &str| {
            let phase = format!("{key}@{phase}");
            reads
                .iter()
                .any(|read| read.strip_suffix("+tracked").unwrap_or(read) == phase)
        };
        let held = match cell {
            ReadIn::Setup => *reads == [format!("{key}@setup")],
            ReadIn::OwnMemo if *active => during("setup") && reads.iter().all(tracked),
            ReadIn::OwnMemo => reads.is_empty(),
            ReadIn::Eager => !*active || during("setup"),
            ReadIn::Lazy => !during("setup") && !during("flush") && (!*active || during("demand")),
            ReadIn::PassedOn => reads.is_empty(),
        };
        if !held {
            failures.push(format!(
                "{key} (state reads it: {active}): the table says {cell:?}, the development build read it as {reads:?} (errors {:?})",
                ran.errors
            ));
        }
    }
    // Every cell has a probe that puts the component in the state that reads it.
    for name in [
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
    ] {
        let component = SolidComponent::named(name).expect("a component");
        for (prop, _) in component.props() {
            if !TABLE
                .iter()
                .any(|(probed, of, active, _, _)| probed == &name && of == prop && *active)
            {
                failures.push(format!("{name}.{prop}: no probe"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The module whose functions log when they run (`__t(key)`) and which holders are running
/// (`__enter(name)` … `__leave(name)`).
const TIMING: &str = r#"import { createRoot, createSignal, createMemo, createEffect, createRenderEffect, onCleanup, runWithOwner } from "solid-js";
__enter("module");
const [n, setN] = createSignal(0);
let button;
let boundButton;
let demandLazy;
const App = () => {
  __enter("App");
  const direct = () => __t("direct");
  direct();
  const wrapped = () => __t("wrapped");
  const wrapper = () => wrapped();
  wrapper();
  const rooted = () => __t("rooted");
  createRoot(() => rooted());
  const owned = () => __t("owned");
  runWithOwner(null, () => owned());
  function again(k) { __t("again"); return k ? again(k - 1) : 0; }
  again(1);
  const cleaned = () => __t("cleaned");
  onCleanup(() => cleaned());
  const both = () => __t("both");
  both();
  onCleanup(() => both());
  const memoed = () => __t("memoed");
  createMemo(() => memoed());
  const lazy = () => __t("lazy");
  demandLazy = createMemo(() => lazy(), { lazy: true });
  const effected = () => __t("effected");
  createEffect(() => n(), () => { effected(); });
  const rendered = () => __t("rendered");
  createRenderEffect(() => n(), () => { rendered(); });
  createMemo(() => __t("memo"));
  createEffect(() => (__t("effect compute"), n()), () => { __t("effect half"); });
  createRenderEffect(() => (__t("render compute"), n()), () => { __t("render half"); });
  onCleanup(() => __t("cleanup"));
  setTimeout(() => __t("timer"));
  queueMicrotask(() => __t("microtask"));
  const timed = () => __t("timed");
  setTimeout(() => timed());
  const handled = () => __t("handled");
  button = <button onScroll={() => { __t("handler"); handled(); }} />;
  const bound = () => __t("bound");
  boundButton = <button onScroll={bound} />;
  const inserted = <p>{() => (__t("inserted"), n())}</p>;
  const Row = () => { __t("row"); return null; };
  const out = [button, <Row />, boundButton, inserted];
  __leave("App");
  return out;
};
const late = () => __t("late");
export const after = () => { late(); button.dispatchEvent(new Event("scroll")); boundButton.dispatchEvent(new Event("scroll")); setN(1); demandLazy(); };
let disposeRoot;
createRoot((d) => {
  disposeRoot = d;
  return <App />;
});
export const dispose = () => disposeRoot();
__leave("module");
"#;

/// Each function of [`TIMING`], by the key it logs: its holder, and what the fact must say
/// (`now`, a scheduled role, `caller`).
const TIMED: &[(&str, &str, &str)] = &[
    ("direct", "App", "now"),
    ("wrapped", "App", "now"),
    ("rooted", "App", "now"),
    ("owned", "App", "now"),
    ("again", "App", "now"),
    ("cleaned", "App", "caller"),
    ("both", "App", "caller"),
    ("memoed", "App", "caller"),
    ("lazy", "App", "caller"),
    ("effected", "App", "caller"),
    ("rendered", "App", "caller"),
    ("timed", "App", "caller"),
    ("handled", "App", "caller"),
    ("late", "module", "caller"),
    ("memo", "App", "Computation"),
    ("effect compute", "App", "Computation"),
    ("render compute", "App", "Computation"),
    ("effect half", "App", "Effect"),
    ("render half", "App", "RenderEffect"),
    ("cleanup", "App", "Cleanup"),
    ("timer", "App", "Timer"),
    ("microtask", "App", "Microtask"),
    ("handler", "App", "Handler"),
    ("bound", "App", "Handler"),
    ("inserted", "App", "Inserted"),
    ("row", "App", "Render"),
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn when_functions_run_agrees_with_the_development_build() {
    let ran = run_dev(&[("timing".to_owned(), TIMING.to_owned())]);
    let ran = &ran[0];
    assert!(
        !ran.errors.iter().any(|error| error.starts_with("bundle")),
        "{:?}",
        ran.errors
    );
    let allocator = Allocator::default();
    let document = Document::new(TIMING, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("the module parses");
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let mut failures = Vec::new();
    // The runs of `key`: (phase, the holders then running).
    let runs = |key: &str| -> Vec<(&str, Vec<&str>)> {
        ran.trace
            .iter()
            .filter_map(|entry| {
                let (logged, rest) = entry.split_once('@')?;
                let (phase, holders) = rest.split_once('|')?;
                (logged == key).then(|| (phase, holders.split(',').collect()))
            })
            .collect()
    };
    for (key, holder, expected) in TIMED {
        let at = TIMING
            .find(&format!("__t(\"{key}\")"))
            .unwrap_or_else(|| panic!("{key} is in the module"));
        let when = calls.runs(calls.enclosing(at as u32)).when;
        let says = match when {
            When::Now => "now".to_owned(),
            When::Scheduled(role) => format!("{role:?}"),
            When::Unknown(Unrun::Caller(_)) => "caller".to_owned(),
            When::Unknown(why) => format!("{why:?}"),
        };
        if says != *expected {
            failures.push(format!(
                "{key}: the fact says {when:?}, expected {expected}"
            ));
        }
        let runs = runs(key);
        let with_holder = |run: &(&str, Vec<&str>)| run.1.contains(holder);
        match when {
            When::Now if runs.is_empty() || !runs.iter().all(with_holder) => {
                failures.push(format!(
                    "{key}: `Now`, but it ran as {runs:?} (holder {holder})"
                ));
            }
            When::Scheduled(Scheduled::Timer | Scheduled::Microtask)
                if runs.is_empty() || runs.iter().any(|run| run.1 != [""]) =>
            {
                failures.push(format!("{key}: a timer, but it ran as {runs:?}"));
            }
            _ => {}
        }
    }
    // What the review found: these run when their caller does, after the holder returned.
    for (key, phase) in [
        ("cleaned", "dispose"),
        ("both", "dispose"),
        ("lazy", "after"),
        ("effected", "flush"),
        ("handled", "after"),
        ("late", "after"),
        ("timed", "timers"),
    ] {
        if !runs(key)
            .iter()
            .any(|(ran_in, holders)| *ran_in == phase && !holders.contains(&"App"))
        {
            failures.push(format!(
                "{key}: expected a run in `{phase}` outside its holder, got {:?}",
                runs(key)
            ));
        }
    }
    // What `Scheduled`'s roles document.
    let during = |key: &str, phase: &str, holder: bool| {
        runs(key)
            .iter()
            .any(|(ran_in, holders)| *ran_in == phase && holders.contains(&"App") == holder)
    };
    for (key, phase, holder) in [
        ("memo", "setup", true),
        ("render compute", "setup", true),
        ("render half", "setup", true),
        ("row", "setup", true),
        ("effect half", "flush", false),
        ("cleanup", "dispose", false),
        ("handler", "after", false),
        ("bound", "after", false),
        ("inserted", "setup", true),
        ("inserted", "after", false),
        ("timer", "timers", false),
    ] {
        if !during(key, phase, holder) {
            failures.push(format!(
                "{key}: documented to run in `{phase}` (holder running: {holder}), got {:?}",
                runs(key)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{}\ntrace: {:?}\nerrors: {:?}",
        failures.join("\n"),
        ran.trace,
        ran.errors
    );
}

/// Fact C4's module: array callbacks, by-name callbacks and mapped rows, each logging when it
/// runs and (`__r`) whether a computation observes its own reads.
const TIMING_C4: &str = r#"import { createRoot, createSignal, onCleanup, mapArray, For, Repeat, Show, Switch, Match } from "solid-js";
__enter("module");
const [n, setN] = createSignal(0);
const [list, setList] = createSignal([1]);
let mapped;
const App = () => {
  __enter("App");
  [1, 2].forEach(() => __t("forEach"));
  [1].map(() => __t("map"));
  Object.keys({ a: 1 }).filter(() => __t("filter"));
  Array.from([1], () => __t("from"));
  const items = [3, 1];
  items.sort((a, b) => (__t("sort"), a - b));
  [1].reduce((a) => (__t("reduce"), a), 0);
  const tick = () => __t("by-name timer");
  setTimeout(tick);
  const micro = () => __t("by-name microtask");
  queueMicrotask(micro);
  const tidy = () => __t("by-name cleanup");
  onCleanup(tidy);
  mapped = mapArray(list, (x) => (__t("mapArray row"), __r("mapArray row"), n(), x));
  const out = <div>
    <For each={list()}>{(x) => (__t("For row"), __r("For row"), n(), x)}</For>
    <Repeat count={1}>{(i) => (__t("Repeat row"), __r("Repeat row"), n(), i)}</Repeat>
    <Show when={n() + 1}>{(v) => (__t("Show branch"), __r("Show branch"), n(), v())}</Show>
    <Show when={n() + 1} keyed>{(v) => (__t("Show keyed"), __r("Show keyed"), n(), v)}</Show>
    <Switch><Match when={n() + 1}>{(v) => (__t("Match branch"), __r("Match branch"), n(), v())}</Match></Switch>
  </div>;
  __leave("App");
  return out;
};
export const after = () => { setList([1, 2]); mapped(); setN(1); };
let disposeRoot;
createRoot((d) => {
  disposeRoot = d;
  return <App />;
});
export const dispose = () => disposeRoot();
__leave("module");
"#;

/// Each function of [`TIMING_C4`], by the key it logs: what `Calls::when` must say.
const TIMED_C4: &[(&str, &str)] = &[
    ("forEach", "now"),
    ("map", "now"),
    ("filter", "now"),
    ("from", "now"),
    ("sort", "now"),
    ("reduce", "now"),
    ("by-name timer", "Timer"),
    ("by-name microtask", "Microtask"),
    ("by-name cleanup", "Cleanup"),
    ("mapArray row", "Mapped(For)"),
    ("For row", "Mapped(For)"),
    ("Repeat row", "Mapped(Repeat)"),
    ("Show branch", "Mapped(Show)"),
    ("Show keyed", "Mapped(Show)"),
    ("Match branch", "Mapped(Match)"),
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn when_callbacks_run_agrees_with_the_development_build() {
    let ran = run_dev(&[("timing c4".to_owned(), TIMING_C4.to_owned())]);
    let ran = &ran[0];
    assert!(ran.errors.is_empty(), "{:?}", ran.errors);
    let allocator = Allocator::default();
    let document = Document::new(TIMING_C4, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("the module parses");
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let mut failures = Vec::new();
    let runs = |key: &str| -> Vec<(&str, Vec<&str>)> {
        ran.trace
            .iter()
            .filter_map(|entry| {
                let (logged, rest) = entry.split_once('@')?;
                let (phase, holders) = rest.split_once('|')?;
                (logged == key).then(|| (phase, holders.split(',').collect()))
            })
            .collect()
    };
    for (key, expected) in TIMED_C4 {
        let at = TIMING_C4
            .find(&format!("__t(\"{key}\")"))
            .unwrap_or_else(|| panic!("{key} is in the module"));
        let id = calls.enclosing(at as u32);
        let when = calls.when(id);
        let says = match when {
            When::Now => "now".to_owned(),
            When::Scheduled(role) => format!("{role:?}"),
            When::Unknown(why) => format!("{why:?}"),
        };
        if says != *expected {
            failures.push(format!(
                "{key}: the fact says {when:?}, expected {expected}"
            ));
        }
        // Opt-in: `Calls::runs` keeps its answer.
        if !matches!(calls.runs(id).when, When::Unknown(Unrun::Escapes(_))) {
            failures.push(format!(
                "{key}: `runs` changed to {:?}",
                calls.runs(id).when
            ));
        }
        let runs = runs(key);
        if runs.is_empty() {
            failures.push(format!("{key}: never ran"));
        }
        let with_app = |run: &(&str, Vec<&str>)| run.1.contains(&"App");
        match when {
            When::Now if !runs.iter().all(with_app) => {
                failures.push(format!("{key}: `Now`, but it ran as {runs:?}"));
            }
            When::Scheduled(Scheduled::Timer | Scheduled::Microtask)
                if runs.iter().any(|run| run.1 != [""]) =>
            {
                failures.push(format!("{key}: never with its holder, but ran as {runs:?}"));
            }
            When::Scheduled(Scheduled::Cleanup)
                if !runs.iter().all(|run| run.0 == "dispose" && !with_app(run)) =>
            {
                failures.push(format!("{key}: a cleanup, but ran as {runs:?}"));
            }
            When::Scheduled(Scheduled::Mapped(_)) => {
                let tracked: Vec<&String> = ran
                    .reads
                    .iter()
                    .filter(|read| {
                        read.split_once('@').is_some_and(|(logged, phase)| {
                            logged == *key && phase.ends_with("+tracked")
                        })
                    })
                    .collect();
                if !tracked.is_empty() {
                    failures.push(format!(
                        "{key}: a row, but its own read was tracked: {tracked:?}"
                    ));
                }
            }
            _ => {}
        }
    }
    // A row is not re-run for what its own code reads: one `For` row per item (the second
    // item's created after `setList`), however `n` changes.
    let for_rows = runs("For row").len();
    if for_rows != 2 {
        failures.push(format!(
            "For row: ran {for_rows} times, expected one per item (2)"
        ));
    }
    // The keyed branch runs again for a new condition value; the non-keyed one does not (the
    // value stays truthy).
    if runs("Show keyed").len() != 2 || runs("Show branch").len() != 1 {
        failures.push(format!(
            "Show: keyed ran {:?}, non-keyed {:?}",
            runs("Show keyed"),
            runs("Show branch")
        ));
    }
    assert!(
        failures.is_empty(),
        "{}\ntrace: {:?}\nreads: {:?}",
        failures.join("\n"),
        ran.trace,
        ran.reads
    );
}
