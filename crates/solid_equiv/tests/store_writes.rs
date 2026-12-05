//! `solid/no-store-mutation-outside-setter` against Solid 2.0.4: every shape the rule reports,
//! and the important ones it leaves alone, compiled for the DOM by this compiler and run in
//! jsdom against Solid's browser entries, in development and production
//! (`runner/store_writes.cjs`).
//!
//! Each probe exports `App` (a native element with `data-probe`, which the runner clicks from
//! its own stack, as a browser's dispatch starts) and `result()`, the probed value read at the
//! end of the run, after the clicks, the timers and a flush. The probe declares that value when
//! its write is ignored and when it lands; the runtime must give the declared one in both
//! builds. The rule runs on each probe (unchecked JavaScript, a project's client build): a report must
//! be a write the runtime ignored, with development's `STORE_WRITE_OUTSIDE_SETTER` warning, and
//! every probe's report must be the declared one.
//!
//! Fact C4's shapes (#83) too: an array method's callback a timer's own code runs on an array
//! the realm made, and a `const` timer callback passed by name, against a setter that runs the
//! same callback, an array callback inside a setter, and an `Array` subclass whose `forEach`
//! opens a setter. The rule is a client build's only (a server's store is a plain object), so
//! no server or hydration run applies.
//!
//! Handlers are never reported: a handler dispatched synchronously inside a setter's callback
//! (`setState(() => button.click())`, `form.requestSubmit()`) runs inside it, and its write
//! lands there. Nor is a `markRaw` root, or a timer the module may replace.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::Redirected;
use solid_semantic::host::{AskRedirects, Build, Host, RenderConfig, TypeScope};

const RULE: &str = "solid/no-store-mutation-outside-setter";

/// (name, source, whether the rule reports it, `result()` when the write is ignored and when it
/// lands: the probe must give `ignored` when reported).
struct Probe {
    name: &'static str,
    source: &'static str,
    reported: bool,
    /// The value `result()` gives in both builds.
    value: &'static str,
    /// Whether that value is the write having landed.
    landed: bool,
}

const PROBES: &[Probe] = &[
    // Reported: a client timer's own code.
    Probe {
        name: "timer update",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
setTimeout(() => { state.count++; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "timer assignment",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
setTimeout(() => { state.count = 5; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "timer compound and logical",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 1, name: "" });
setTimeout(() => { state.count += 2; state.name ||= "x"; });
export const App = () => <p />;
export const result = () => [state.count, state.name];"#,
        reported: true,
        value: "[1,\"\"]",
        landed: false,
    },
    Probe {
        name: "timer delete",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ flag: true });
setTimeout(() => { delete state.flag; });
export const App = () => <p />;
export const result = () => "flag" in state;"#,
        reported: true,
        value: "true",
        landed: false,
    },
    Probe {
        name: "timer computed key",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
const key = "count";
setTimeout(() => { state[key] = 3; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "accessor key",
        source: r#"import { createStore } from "solid-js";
let seen = 0;
const [state] = createStore({ get count() { return seen; }, set count(v) { seen = v; } });
setTimeout(() => { state.count = 6; });
export const App = () => <p />;
export const result = () => seen;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "after the setter returned",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
setTimeout(() => { setState((s) => { s.count = 1; }); state.count = 9; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "1",
        landed: false,
    },
    Probe {
        name: "optimistic store",
        source: r#"import { createOptimisticStore } from "solid-js";
const [state] = createOptimisticStore({ count: 0 });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "derived store",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore((draft) => { draft.seen = true; }, { count: 0 });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "projection",
        source: r#"import { createProjection } from "solid-js";
const state = createProjection((draft) => { draft.seen = true; }, { count: 0 });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "shallow store's root",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 }, { shallow: true });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "@solidjs/signals store",
        source: r#"import { createStore } from "@solidjs/signals";
const [state] = createStore({ count: 0 });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "timers",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ a: 0, b: 0, c: 0 });
setTimeout(() => { state.a = 1; }, 1);
queueMicrotask(() => { state.b = 1; });
requestAnimationFrame(() => { state.c = 1; });
export const App = () => <p />;
export const result = () => [state.a, state.b, state.c];"#,
        reported: true,
        value: "[0,0,0]",
        landed: false,
    },
    Probe {
        name: "handler written in place",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
export const App = () => <button data-probe onClick={() => state.count++} />;
export const result = () => state.count;"#,
        // Ignored on the browser's dispatch, but a synchronous dispatch inside a setter would
        // land (the next probes): handlers are not reported.
        reported: false,
        value: "0",
        landed: false,
    },
    Probe {
        name: "a handler dispatched inside the setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0, inside: 0 });
let button;
export const App = () => <>
  <button ref={button} onClick={() => { state.count++; }} />
  <i data-probe onClick={() => setState((s) => { button.click(); s.inside = state.count; })} />
</>;
export const result = () => [state.count, state.inside];"#,
        reported: false,
        // Dispatched inside the setter's callback, the handler's write lands (`inside` reads
        // 1): a handler is never reported.
        value: "[1,1]",
        landed: true,
    },
    Probe {
        name: "a click submitting a form inside the setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ n: 0 });
export const App = () => {
  let form;
  return <>
    <form ref={el => { form = el; }} onSubmit={e => { e.preventDefault(); state.n++; }} />
    <button data-probe type="button" onClick={() => setState(() => { form.requestSubmit(); })} />
  </>;
};
export const result = () => state.n;"#,
        reported: false,
        value: "1",
        landed: true,
    },
    Probe {
        name: "a markRaw root",
        source: r#"import { createStore, markRaw } from "solid-js";
const [state] = createStore(markRaw({ n: 0 }));
setTimeout(() => { state.n++; });
export const App = () => <p />;
export const result = () => state.n;"#,
        reported: false,
        value: "1",
        landed: true,
    },
    Probe {
        name: "a timer global replaced inside the setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ n: 0 });
setState(() => {
  const original = globalThis.setTimeout;
  try {
    globalThis.setTimeout = fn => fn();
    setTimeout(() => { state.n++; }, 0);
  } finally {
    globalThis.setTimeout = original;
  }
});
export const App = () => <p />;
export const result = () => state.n;"#,
        reported: false,
        value: "1",
        landed: true,
    },
    // Fact C4 (#83): an array method's callback a timer runs, and a timer's callback passed
    // by name.
    Probe {
        name: "a timer's array callback",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
setTimeout(() => { [1, 2].forEach((n) => { state.count += n; }); });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "a timer's nested array callbacks on a const array",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
setTimeout(() => { const rows = [[1], [2]]; rows.forEach(() => [3, 4].map((n) => { state.count = n; })); });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "a timer's array callback over a store's keys",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
setTimeout(() => Object.keys(state).forEach(() => { state.count = 6; }));
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "a timer's callback by name",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
const tick = () => { state.count = 5; };
setTimeout(tick);
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "a click's timer callback by name",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
export const App = () => <button data-probe onClick={() => { const tick = () => { state.count = 7; }; setTimeout(tick); }} />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    // Silent: an array callback inside the setter, a by-name callback the setter also runs.
    Probe {
        name: "an array callback inside the setter inside a timer",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
setTimeout(() => setState(() => { [1, 2].forEach((n) => { state.count += n; }); }));
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: false,
        value: "3",
        landed: true,
    },
    Probe {
        name: "a by-name callback the setter also runs",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
const tick = () => { state.count = 8; };
setTimeout(tick);
export const App = () => <button data-probe onClick={() => setState(tick)} />;
export const result = () => state.count;"#,
        reported: false,
        value: "8",
        landed: true,
    },
    Probe {
        name: "a subclass whose forEach runs inside the setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
class Rows extends Array { forEach(f) { setState(() => { f(1); }); } }
setTimeout(() => { new Rows(1).forEach((n) => { state.count = 9; }); });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: false,
        value: "9",
        landed: true,
    },
    // Silent: the write lands.
    Probe {
        name: "draft in the setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
export const App = () => <button data-probe onClick={() => setState((s) => { s.count = 1; })} />;
export const result = () => state.count;"#,
        reported: false,
        value: "1",
        landed: true,
    },
    Probe {
        name: "store binding in the setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
export const App = () => <button data-probe onClick={() => setState(() => { state.count = 2; })} />;
export const result = () => state.count;"#,
        reported: false,
        value: "2",
        landed: true,
    },
    Probe {
        name: "helper a setter calls",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
function bump() { state.count = 3; }
export const App = () => <button data-probe onClick={() => setState(() => bump())} />;
export const result = () => state.count;"#,
        reported: false,
        value: "3",
        landed: true,
    },
    Probe {
        name: "a function the handler calls, also a setter's",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
const bump = () => { state.count = 4; };
export const App = () => <button data-probe onClick={() => setState(bump)} />;
export const result = () => state.count;"#,
        reported: false,
        value: "4",
        landed: true,
    },
    Probe {
        name: "shallow store's raw value",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ a: { b: 1 } }, { shallow: true });
export const App = () => <button data-probe onClick={() => { state.a.b = 2; }} />;
export const result = () => state.a.b;"#,
        reported: false,
        value: "2",
        landed: true,
    },
    Probe {
        name: "markRaw value",
        source: r#"import { createStore, markRaw } from "solid-js";
const [state] = createStore({ a: markRaw({ b: 1 }) });
export const App = () => <button data-probe onClick={() => { state.a.b = 2; }} />;
export const result = () => state.a.b;"#,
        reported: false,
        value: "2",
        landed: true,
    },
    Probe {
        name: "a projection's function",
        source: r#"import { createProjection } from "solid-js";
const state = createProjection((draft) => { draft.count = 7; }, { count: 0 });
export const App = () => <p>{state.count}</p>;
export const result = () => state.count;"#,
        reported: false,
        value: "7",
        landed: true,
    },
];

/// The rule's report texts on `source`, as unchecked JavaScript in the client build.
fn reported(source: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx())
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let render = RenderConfig {
        build: Ok(Build::Client),
        ..RenderConfig::UNKNOWN
    };
    let redirects = || Redirected::NONE;
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unchecked,
            render: &render,
            ask_redirects: Some(AskRedirects(&redirects)),
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("the rule");
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
    .iter()
    .map(|diagnostic| {
        source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
    })
    .collect()
}

#[derive(Debug)]
struct Ran {
    value: Option<String>,
    warnings: Vec<String>,
    errors: Vec<String>,
}

/// Runs every probe in one build (`runner/store_writes.cjs`).
fn run(dev: bool) -> Vec<Ran> {
    let backend = Backend::parse(if dev { "ours+dev=true" } else { "ours" }).unwrap();
    let input: Vec<serde_json::Value> = PROBES
        .iter()
        .map(|probe| {
            let compiled = backend
                .compile(probe.name, "probe.jsx", probe.source, Mode::Dom)
                .unwrap_or_else(|error| panic!("{}: {error}", probe.name));
            serde_json::json!({ "key": probe.name, "probe": compiled, "dev": dev })
        })
        .collect();
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("store_writes.cjs"))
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
            value: result["value"].as_str().map(str::to_owned),
            warnings: strings(result, "warnings"),
            errors: strings(result, "errors"),
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_writes_are_ignored_in_both_builds() {
    let mut failures = Vec::new();
    for dev in [false, true] {
        let build = if dev { "development" } else { "production" };
        for (probe, ran) in PROBES.iter().zip(run(dev)) {
            let name = probe.name;
            if !ran.errors.is_empty() {
                failures.push(format!("{name} ({build}): errors {:?}", ran.errors));
            }
            if ran.value.as_deref() != Some(probe.value) {
                failures.push(format!(
                    "{name} ({build}): result {:?}, declared {}",
                    ran.value, probe.value
                ));
            }
            let reports = reported(probe.source);
            if reports.is_empty() == probe.reported {
                failures.push(format!(
                    "{name}: reports {reports:?}, declared {}",
                    probe.reported
                ));
            }
            // A report is a write the runtime ignored, and development says so.
            if probe.reported && !probe.landed && dev && ran.warnings.is_empty() {
                failures.push(format!("{name}: no STORE_WRITE_OUTSIDE_SETTER warning"));
            }
            if probe.reported && probe.landed {
                failures.push(format!("{name}: reported, and the write landed"));
            }
            if !probe.reported && !probe.landed {
                eprintln!("{name}: ignored and silent (a missed report, allowed)");
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
