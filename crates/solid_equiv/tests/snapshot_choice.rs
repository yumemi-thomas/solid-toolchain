//! Research C6 (#189): `solid/components-return-once` on a narrowed `if` (its test reads a
//! plain signal proven never to change, `Calls::never`) whose taken branch returns a choice
//! made once, not written in the return directly: a `const` holding it (JSX branches
//! included, `Snapshot::rendered`), a derived function's call (`Captures::derived`), a
//! sequence ending in one. Held to Solid 2.0.4.
//!
//! Each probe is a module whose `App` (or `Child`) returns the choice as the rule sees it (side
//! A) against deciding the same choice inside JSX (side B: `<>{…}</>`), run by this compiler in
//! the fresh client (DOM, with the harness's update step), the server (SSR, hydratable SSR) and
//! the client hydrating its own server's HTML. A timer the harness fires once the first render
//! settles writes the choice's source.
//!
//! - **Reported, stale** (silent on `main`): the component returns once, and side B's DOM moves
//!   when the source is written while side A's keeps the branch chosen first.
//! - **Silent, equal**: the branch the narrowed test never takes; both branches the same (side
//!   B re-creates a node of the same markup: the `hydration` category alone, no DOM
//!   difference); a test whose truthiness never flips; a prop every site passes the same
//!   constant (fact C1).
//! - **Silent, stale** (not this consumer's: a follow-up): the choice read in a tracked JSX
//!   slot (`reactivity`'s, which does not follow a rendered snapshot yet).
//! - **`main`'s answer, reported, equal** (pre-existing, not widened): a choice returned
//!   directly in the branch the narrowed test never takes.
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

/// A narrowed signal `a` (its setter's only use never runs: `false` on every read), a signal
/// `b` a timer writes, a signal `n` written `1` then `2` (always truthy).
const HEAD: &str = r#"import { createSignal } from "solid-js";
const [a, setA] = createSignal(false);
function never() { setA(true); }
const [b, setB] = createSignal(false);
setTimeout(() => setB(true));
const [n, setN] = createSignal(1);
setTimeout(() => setN(2));
"#;

/// A probe: its name, side A's `App` body, side B's, whether the rule reports side A, and
/// whether side A is stale (side B's DOM differs).
struct Probe {
    name: &'static str,
    a: &'static str,
    b: &'static str,
    reported: bool,
    stale: bool,
}

const PROBES: &[Probe] = &[
    // Reported, stale.
    Probe {
        name: "held-jsx",
        a: "const r = b() ? <i>x</i> : <b>y</b>;\n  if (!a()) return r;\n  return <u>no</u>;",
        b: "if (!a()) return <>{b() ? <i>x</i> : <b>y</b>}</>;\n  return <u>no</u>;",
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-jsx-else",
        a: "const r = b() ? <i>x</i> : <b>y</b>;\n  if (a()) return <u>no</u>;\n  else return r;",
        b: "if (a()) return <u>no</u>;\n  else return <>{b() ? <i>x</i> : <b>y</b>}</>;",
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-jsx-block",
        a: "const r = b() ? <i>x</i> : <b>y</b>;\n  if (!a()) { void 0; return r; }\n  return <u>no</u>;",
        b: "if (!a()) { void 0; return <>{b() ? <i>x</i> : <b>y</b>}</>; }\n  return <u>no</u>;",
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-text",
        a: "const r = b() ? \"x\" : \"y\";\n  if (!a()) return r;\n  return <u>no</u>;",
        b: "if (!a()) return <>{b() ? \"x\" : \"y\"}</>;\n  return <u>no</u>;",
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-and",
        a: "const r = !b() && <i>x</i>;\n  if (!a()) return r;\n  return <u>no</u>;",
        b: "if (!a()) return <>{!b() && <i>x</i>}</>;\n  return <u>no</u>;",
        reported: true,
        stale: true,
    },
    Probe {
        name: "held-fragment",
        a: "const r = !b() ? <>x</> : null;\n  if (!a()) return r;\n  return <u>no</u>;",
        b: "if (!a()) return <>{!b() ? <>x</> : null}</>;\n  return <u>no</u>;",
        reported: true,
        stale: true,
    },
    Probe {
        name: "sequence",
        a: "if (!a()) return (void 0, b() ? <i>x</i> : <b>y</b>);\n  return <u>no</u>;",
        b: "if (!a()) return <>{(void 0, b() ? <i>x</i> : <b>y</b>)}</>;\n  return <u>no</u>;",
        reported: true,
        stale: true,
    },
    Probe {
        name: "derived-call",
        a: "const pick = () => b() ? <i>x</i> : <b>y</b>;\n  if (!a()) return pick();\n  return <u>no</u>;",
        b: "const pick = () => b() ? <i>x</i> : <b>y</b>;\n  if (!a()) return <>{pick()}</>;\n  return <u>no</u>;",
        reported: true,
        stale: true,
    },
    // Silent, equal.
    Probe {
        name: "dead-branch",
        a: "const r = b() ? <i>x</i> : <b>y</b>;\n  if (a()) return r;\n  return <u>no</u>;",
        b: "if (a()) return <>{b() ? <i>x</i> : <b>y</b>}</>;\n  return <u>no</u>;",
        reported: false,
        stale: false,
    },
    Probe {
        name: "dead-else",
        a: "const r = b() ? <i>x</i> : <b>y</b>;\n  if (!a()) return <u>no</u>;\n  else return r;",
        b: "if (!a()) return <u>no</u>;\n  else return <>{b() ? <i>x</i> : <b>y</b>}</>;",
        reported: false,
        stale: false,
    },
    Probe {
        name: "same-branches",
        a: "const r = b() ? <i>x</i> : <i>x</i>;\n  if (!a()) return r;\n  return <u>no</u>;",
        b: "if (!a()) return <>{b() ? <i>x</i> : <i>x</i>}</>;\n  return <u>no</u>;",
        reported: false,
        stale: false,
    },
    Probe {
        name: "never-flips",
        a: "const r = n() ? <i>x</i> : <b>y</b>;\n  if (!a()) return r;\n  return <u>no</u>;",
        b: "if (!a()) return <>{n() ? <i>x</i> : <b>y</b>}</>;\n  return <u>no</u>;",
        reported: false,
        stale: false,
    },
    // `??` chooses by nullishness: `b` is a boolean, the choice is always `b()`, and `false`
    // and `true` both render nothing (beside a tail, so the page renders something; returned
    // alone, `const r = b() ?? <i>x</i>; if (!a()) return r;` renders nothing either way and
    // the rule is silent: `components_return_once.rs`'s rule test).
    Probe {
        name: "coalesce-never-nullish",
        a: "const r = b() ?? <i>x</i>;\n  if (!a()) return <>{r}<u>tail</u></>;\n  return <u>no</u>;",
        b: "if (!a()) return <>{b() ?? <i>x</i>}<u>tail</u></>;\n  return <u>no</u>;",
        reported: false,
        stale: false,
    },
    // Silent, stale: `reactivity`'s (a follow-up).
    Probe {
        name: "tracked-slot",
        a: "const r = b() ? <i>x</i> : <b>y</b>;\n  if (!a()) return <p>{r}</p>;\n  return <u>no</u>;",
        b: "if (!a()) return <p>{b() ? <i>x</i> : <b>y</b>}</p>;\n  return <u>no</u>;",
        reported: false,
        stale: true,
    },
    // `main`'s answer, not widened: reported, equal (the branch never runs).
    Probe {
        name: "main-fp-direct-dead-branch",
        a: "if (a()) return b() ? <i>x</i> : <b>y</b>;\n  return <u>no</u>;",
        b: "if (a()) return <>{b() ? <i>x</i> : <b>y</b>}</>;\n  return <u>no</u>;",
        reported: true,
        stale: false,
    },
];

/// A prop under the props premise (`Child` exported, rendered with a prop a timer writes),
/// and a prop every site passes the same constant (`Child` rendered alone: fact C1).
const CHILD_PROBES: &[(&str, &str, bool, bool)] = &[
    (
        "prop-exported",
        "export function App() {\n  const [on, setOn] = createSignal(false);\n  setTimeout(() => setOn(true));\n  return <Child on={on()} />;\n}\nexport ",
        true,
        true,
    ),
    (
        "prop-constant-sites",
        "export function App() {\n  return <div><Child on={true} /><Child on={true} /></div>;\n}\n",
        false,
        false,
    ),
];

fn module(body: &str) -> String {
    format!("{HEAD}export function App() {{\n  {body}\n}}\n")
}

fn child(app: &str, returned: &str) -> String {
    format!(
        "{HEAD}{app}function Child(props) {{\n  const r = props.on ? <i>x</i> : <b>y</b>;\n  if (!a()) return {returned};\n  return <u>no</u>;\n}}\n"
    )
}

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
    let check = solid_check::rule(CRO).unwrap();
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
        path: format!("snapshot-choice/{name}.tsx").into(),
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
fn a_choice_made_once_and_returned_goes_stale() {
    let mut probes: Vec<(String, String, String, bool, bool)> = PROBES
        .iter()
        .map(|probe| {
            (
                probe.name.to_owned(),
                module(probe.a),
                module(probe.b),
                probe.reported,
                probe.stale,
            )
        })
        .collect();
    for &(name, app, reported, stale) in CHILD_PROBES {
        probes.push((
            name.to_owned(),
            child(app, "r"),
            child(app, "<>{props.on ? <i>x</i> : <b>y</b>}</>"),
            reported,
            stale,
        ));
    }
    let mut failures = Vec::new();
    for (name, a, _, reported, _) in &probes {
        let found = rule(a);
        if found.is_empty() == *reported {
            failures.push(format!(
                "{name}: expected {}, got {found:#?}",
                if *reported { "a report" } else { "none" }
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
    let cases: Vec<CaseInput> = probes
        .iter()
        .map(|(name, a, b, ..)| pair(name, a, b))
        .collect();
    for ((name, .., stale), result) in probes.iter().zip(run(&cases, &config)) {
        if result.crash.is_some() {
            failures.push(format!("{name}: crashed: {:?}", result.crash));
            continue;
        }
        if result.stats["rendered"].as_bool() != Some(true) {
            failures.push(format!("{name}: nothing rendered: {}", result.stats));
        }
        let logs = result
            .logs
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        if logs.contains("\"error ") {
            failures.push(format!("{name}: logged an error: {logs}"));
        }
        // Stale: side B's DOM differs. A node side B re-creates with the same markup (the
        // `hydration` category alone: `same-branches`) is no stale DOM.
        let found = result
            .differences
            .iter()
            .any(|difference| difference.category == "dom");
        eprintln!(
            "{name}: {:?}",
            result
                .differences
                .iter()
                .map(|difference| (&difference.scenario, &difference.category))
                .collect::<Vec<_>>()
        );
        if *stale != found {
            failures.push(format!(
                "{name}: expected {}, got {:#?}",
                if *stale {
                    "a stale DOM"
                } else {
                    "no difference"
                },
                result.differences
            ));
        }
    }
    eprintln!("snapshot-choice: {} probes", probes.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
