//! `solid/no-store-mutation-outside-setter` on one module: the stores the call graph proves
//! (`Calls::tracked`) over a root Solid wraps, the depth-one writes, where no setter can be
//! open (`Calls::runs`: client timers, `Calls::sites`), the project host's build, and the
//! TypeScript gate (`Ask::Rejected`). The runtime's agreement (Solid 2.0.4, development and
//! production) is `solid_equiv`'s (`tests/store_writes.rs`).

mod support;

use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask, TypeScope};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::Redirected;
use solid_semantic::host::{Alias, AskRedirects, Build, Host, Known, RenderConfig};
use support::scaling::assert_linear;

const RULE: &str = "solid/no-store-mutation-outside-setter";

const STORE: &str = "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0, list: [1], user: { name: \"a\" }, flag: true });\n";

/// How the module is checked.
#[derive(Clone)]
struct Run {
    dialect: SourceType,
    programs: TypeScope,
    render: RenderConfig,
    /// The type layer's answer to "does TypeScript accept the write" (`None`: no layer).
    accepted: Option<Answer>,
    /// What the host's resolver says of the module's Solid specifiers.
    redirects: Redirected,
}

impl Default for Run {
    /// A `.jsx` file no checking program holds, in a project's client build.
    fn default() -> Self {
        Run {
            dialect: SourceType::jsx(),
            programs: TypeScope::Unchecked,
            render: client(),
            accepted: None,
            redirects: Redirected::NONE,
        }
    }
}

impl Run {
    fn go(&self, source: &str) -> Vec<String> {
        let allocator = Allocator::default();
        let module = solid_syntax::parse_source(&allocator, source, self.dialect)
            .unwrap_or_else(|error| panic!("{}: {source}", error.message));
        let redirects = || self.redirects;
        let options = AnalysisOptions {
            host: Host {
                programs: self.programs,
                render: &self.render,
                ask_redirects: Some(AskRedirects(&redirects)),
                ..Host::default()
            },
            ..AnalysisOptions::default()
        };
        let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
        let check = solid_check::rule(RULE).expect("the rule");
        let checked = solid_check::run_typed(
            &module,
            &facts,
            None,
            &options,
            &[solid_check::RuleSetting::new(check, Severity::Error)],
            &solid_check::Shared::default(),
        );
        let mut diagnostics = checked.diagnostics;
        for case in &checked.pending {
            let resolved = case.resolve(|question| match question.ask {
                Ask::Rejected(codes) => {
                    assert_eq!(codes.as_slice(), [2339, 2540, 2542, 2551, 2704, 2790, 7053]);
                    match self.accepted {
                        Some(Answer::Yes) => Answer::No,
                        Some(Answer::No) => Answer::Yes,
                        _ => Answer::Unknown,
                    }
                }
                other => panic!("asked {other:?}"),
            });
            diagnostics.extend(resolved.iter().cloned());
        }
        diagnostics.sort_by_key(|diagnostic| diagnostic.span.start);
        diagnostics
            .iter()
            .map(|diagnostic| {
                assert_eq!(diagnostic.code, RULE);
                assert!(diagnostic.suggestions.is_empty(), "no fix");
                assert!(diagnostic.message.contains("STORE_WRITE_OUTSIDE_SETTER"));
                assert_eq!(diagnostic.severity, Severity::Error);
                source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
            })
            .collect()
    }
}

fn reported(source: &str) -> Vec<String> {
    Run::default().go(source)
}

#[track_caller]
fn silent(source: &str) {
    assert_eq!(reported(source), Vec::<String>::new(), "{source}");
}

fn client() -> RenderConfig {
    RenderConfig {
        build: Ok(Build::Client),
        ..RenderConfig::UNKNOWN
    }
}

#[test]
fn writes_in_timers() {
    let source = format!(
        r#"{STORE}export function start(e) {{
  setTimeout(() => state.count++);
  setInterval(() => {{ state.count = 1; state.count += 2; state.flag ||= false; }}, 10);
  queueMicrotask(() => {{ delete state.flag; }}); // a microtask (#4): not reported (#83)
  requestAnimationFrame(() => {{ state[e.target.name] = e.target.value; }});
  requestIdleCallback(function () {{ state.count--; }});
  setTimeout(() => {{ (state).count = 0; }});
}}
"#
    );
    assert_eq!(
        reported(&source),
        [
            "state.count",
            "state.count",
            "state.count",
            "state.flag",
            "state[e.target.name]",
            "state.count",
            "(state).count"
        ]
    );
}

/// A native handler may be entered by a synchronous dispatch (`form.requestSubmit()`,
/// `el.click()`) inside a setter's callback, where the write lands: never reported.
#[test]
fn handlers_are_silent() {
    silent(&format!(
        "{STORE}export const App = () => <button onClick={{() => {{ state.count++; delete state.flag; }}}} />;\n"
    ));
    // The second review's reproducer: a click dispatches submit inside the setter.
    silent(&format!(
        r#"{STORE}export const App = () => {{
  let form;
  return <>
    <form ref={{el => {{ form = el; }}}} onSubmit={{e => {{ e.preventDefault(); state.count++; }}}} />
    <button type="button" onClick={{() => setState(() => {{ form.requestSubmit(); }})}} />
  </>;
}};
"#
    ));
}

#[test]
fn every_store_kind() {
    let source = r#"import { createStore, createOptimisticStore, createProjection } from "solid-js";
const [a] = createStore({ n: 0 });
const [b, setB] = createOptimisticStore({ n: 0 });
const [c] = createStore((draft) => { draft.n = 1; }, { n: 0 });
const d = createProjection((draft) => { draft.n = 2; }, { n: 0 });
const [e] = createStore([1]);
const f = createProjection((draft) => { draft.n = 2; });
setTimeout(() => { a.n = 1; b.n = 1; c.n = 1; d.n = 1; e[0] = 2; f.n = 1; });
"#;
    assert_eq!(
        reported(source),
        ["a.n", "b.n", "c.n", "d.n", "e[0]", "f.n"]
    );
}

/// Solid serves a `markRaw`'d root (or one a shallow store ingested, or of an unwrappable
/// class) as is, where the write works: only a fresh object or array literal is a proxy.
#[test]
fn raw_or_unknown_roots_are_silent() {
    for create in [
        "import { markRaw } from \"solid-js\";\nconst [state] = createStore(markRaw({ n: 0 }));",
        "const init = { n: 0 };\nconst [state] = createStore(init);",
        "const [state] = createStore(new Map());",
        "const [state] = createStore({ __proto__: null, n: 0 });",
        "const [state] = createStore((d) => {}, makeSeed());",
        "const args = [{ n: 0 }];\nconst [state] = createStore(...args);",
        "import { createProjection } from \"solid-js\";\nconst state = createProjection(() => {}, seed);",
        "import { createOptimisticStore } from \"solid-js\";\nconst [state] = createOptimisticStore(seed);",
    ] {
        silent(&format!(
            "import {{ createStore }} from \"solid-js\";\n{create}\nsetTimeout(() => {{ state.n++; }});\n"
        ));
    }
}

/// A namespace import's member is the primitive too; `@solidjs/signals` exports it.
#[test]
fn namespace_and_signals() {
    let source = r#"import * as S from "solid-js";
import { createStore } from "@solidjs/signals";
const [a] = S.createStore({ n: 0 });
const [b] = createStore({ n: 0 });
setTimeout(() => { a.n = 1; b.n = 1; });
"#;
    assert_eq!(reported(source), ["a.n", "b.n"]);
}

/// The draft write stays silent: inside a setter's callback, through the draft or the store's
/// own binding; a projection's or derived store's function; a helper a setter's callback calls.
#[test]
fn draft_writes_are_silent() {
    silent(&format!(
        r#"{STORE}function bump() {{ state.count++; }}
setTimeout(() => setState((s) => {{ s.count++; delete s.flag; s.list.push(2); }}));
setTimeout(() => setState(() => {{ state.count = 5; }}));
setTimeout(() => setState(() => bump()));
setTimeout(() => setState(function () {{ state.count = 1; }}));
"#
    ));
    silent(
        r#"import { createStore, createProjection } from "solid-js";
const [c] = createStore((draft) => { draft.n = 1; c.n = 2; }, { n: 0 });
const d = createProjection((draft) => { draft.n = 2; d.n = 3; }, { n: 0 });
"#,
    );
}

/// Only the callback's own code: a nested function may run anywhere (a callback, a helper).
#[test]
fn nested_functions_and_helpers_are_silent() {
    for callback in [
        "() => helper()",
        "function f(n) { if (n) f(0); state.count = 4; }",
        "async () => { state.count = 5; }",
        "function* () { state.count = 7; }",
        "() => { class A { static { state.count = 6; } } }",
    ] {
        silent(&format!(
            "{STORE}function helper() {{ state.count = 1; }}\nconst named = () => {{ state.count = 2; }};\nsetTimeout({callback});\n"
        ));
    }
}

/// Fact C4 (#83): an array method's callback a timer's own code runs on an array the realm
/// made runs only while the timer's callback does, and a `const` function used only as a
/// timer's callback, registered where it is declared, is that timer's callback.
#[test]
fn array_callbacks_and_by_name_timers() {
    for (code, reported_at) in [
        (
            "setTimeout(() => [1].forEach(() => { state.count = 3; }));",
            true,
        ),
        (
            "setTimeout(() => { [1, 2].map((n) => { state.count = n; }); });",
            true,
        ),
        (
            "setTimeout(() => [1].forEach(() => [2].forEach(() => { state.count = 1; })));",
            true,
        ),
        (
            "setTimeout(() => { const xs = [1]; xs.forEach(() => { state.count = 1; }); });",
            true,
        ),
        (
            "setTimeout(() => Object.keys(state).forEach((k) => { state.count = 1; }));",
            true,
        ),
        (
            "const named = () => { state.count = 2; };\nsetTimeout(named);",
            true,
        ),
        (
            "const named = function () { state.count = 2; };\nsetInterval(named, 10);",
            true,
        ),
        // Inside the setter: the write lands.
        (
            "setTimeout(() => setState(() => [1].forEach(() => { state.count = 3; })));",
            false,
        ),
        (
            "setTimeout(() => setState(() => { [1].forEach(() => { state.count = 3; }); }));",
            false,
        ),
        // The by-name function also runs elsewhere, or may.
        (
            "const named = () => { state.count = 2; };\nsetTimeout(named);\nnamed();",
            false,
        ),
        (
            "export const named = () => { state.count = 2; };\nsetTimeout(named);",
            false,
        ),
        (
            "let named = () => { state.count = 2; };\nsetTimeout(named);",
            false,
        ),
        (
            "const named = () => { state.count = 2; };\nconst alias = named;\nsetTimeout(alias);",
            false,
        ),
        (
            "const named = () => { state.count = 2; };\nexport function start() { setTimeout(named); }",
            false,
        ),
        (
            "function named() { state.count = 2; }\nsetTimeout(named);",
            false,
        ),
        (
            "const named = async () => { state.count = 2; };\nsetTimeout(named);",
            false,
        ),
        // The receiver may be anything, or touched.
        (
            "export function start(items) { setTimeout(() => items.forEach(() => { state.count = 1; })); }",
            false,
        ),
        (
            "setTimeout(() => { const xs = [1]; register(xs); xs.forEach(() => { state.count = 1; }); });",
            false,
        ),
        (
            "setTimeout(() => { const xs = [1]; xs.forEach = (f) => f(); xs.forEach(() => { state.count = 1; }); });",
            false,
        ),
        (
            "class List extends Array { forEach(f) { setState(() => f()); } }\nsetTimeout(() => new List(1).forEach(() => { state.count = 1; }));",
            false,
        ),
        (
            "setTimeout(() => (state.list as number[]).forEach(() => { state.count = 1; }));",
            false,
        ),
        // Deferred, or in JSX.
        (
            "setTimeout(async () => { [1].forEach(() => { state.count = 1; }); });",
            false,
        ),
        (
            "setTimeout(() => [1].forEach(async () => { state.count = 1; }));",
            false,
        ),
        (
            "setTimeout(() => <i>{[1].map(() => { state.count = 1; })}</i>);",
            false,
        ),
        // A handler's array callback: a handler is never one.
        (
            "export const B = () => <button onClick={() => [1].forEach(() => { state.count = 1; })} />;",
            false,
        ),
    ] {
        let source = format!("{STORE}{code}\n");
        // A `.tsx` file (for `as` and JSX) TypeScript checks and accepts the write in.
        let run = Run {
            dialect: SourceType::tsx(),
            programs: TypeScope::Unknown,
            accepted: Some(Answer::Yes),
            ..Run::default()
        };
        let found = run.go(&source);
        assert_eq!(found.len(), usize::from(reported_at), "{code}: {found:?}");
    }
}

/// Writes elsewhere: the module body, a component's body, an effect, a cleanup, a memo.
#[test]
fn other_places_are_silent() {
    silent(&format!(
        r#"{STORE}import {{ createEffect, onCleanup, createMemo }} from "solid-js";
state.count = 1;
export const App = () => {{
  state.count = 2;
  createEffect(() => state.count, () => {{ state.count = 3; }});
  onCleanup(() => {{ state.count = 4; }});
  createMemo(() => {{ state.count = 5; }});
  return <Child onClick={{() => {{ state.count = 6; }}}} />;
}};
"#
    ));
}

/// Deeper than the root: a value below it may be raw (a shallow store's, a `Date`, `markRaw`).
#[test]
fn deeper_paths_and_other_receivers_are_silent() {
    silent(&format!(
        r#"{STORE}const alias = state;
export function start(props) {{
  setTimeout(() => {{ state.user.name = "b"; state.list[0] = 2; state.list.push(3); }});
  setTimeout(() => {{ alias.count = 1; }});
  setTimeout(() => {{ Object.assign(state, {{ count: 1 }}); [state.count] = [1]; }});
  setTimeout((state) => {{ state.count = 1; }});
  setTimeout(() => {{ props.state.count = 1; }});
}}
"#
    ));
}

#[test]
fn not_solid_stores() {
    silent(
        r#"import { createStore } from "solid-js/store";
import { createMutable } from "solid-js";
import { createStore as mine } from "./store";
const [a] = createStore({ n: 0 });
const b = createMutable({ n: 0 });
const [c] = mine({ n: 0 });
setTimeout(() => { a.n = 1; b.n = 1; c.n = 1; });
"#,
    );
    // An opaque module: `eval` may reach any binding.
    silent(&format!(
        "{STORE}eval(\"\");\nsetTimeout(() => {{ state.count = 1; }});\n"
    ));
}

/// A bundler alias or the project's resolver may send Solid's specifiers elsewhere: no store is
/// proven then (`CheckCx::solid_host`).
#[test]
fn not_through_a_redirected_solid() {
    let source = format!("{STORE}setTimeout(() => {{ state.count = 1; }});\n");
    assert_eq!(reported(&source), ["state.count"]);
    for alias in [
        Alias::Text {
            find: "solid-js".to_owned(),
            replacement: "./compat.js".to_owned(),
        },
        Alias::Regex {
            source: "^solid".to_owned(),
            flags: String::new(),
        },
        Alias::Opaque,
    ] {
        let run = Run {
            render: RenderConfig {
                aliases: Known::Known(vec![alias]),
                ..client()
            },
            ..Run::default()
        };
        assert_eq!(run.go(&source), Vec::<String>::new());
    }
    let run = Run {
        redirects: Redirected::ALL,
        ..Run::default()
    };
    assert_eq!(run.go(&source), Vec::<String>::new());
}

/// Only a project's proven client build: `solid-js`'s server entry makes a store a plain
/// object, and an unknown build may be the server's.
#[test]
fn timers_in_the_client_build() {
    let source = format!(
        r#"{STORE}export function start() {{
  setTimeout(() => {{ state.count++; }}, 10);
  requestAnimationFrame(() => {{ state.count = 1; }});
  queueMicrotask(() => {{ delete state.flag; }}); // a microtask (#4): not reported (#83)
}}
"#
    );
    assert_eq!(reported(&source), ["state.count", "state.count"]);
    for render in [
        RenderConfig::UNKNOWN,
        RenderConfig {
            build: Ok(Build::Server),
            ..RenderConfig::UNKNOWN
        },
    ] {
        let run = Run {
            render,
            ..Run::default()
        };
        assert_eq!(run.go(&source), Vec::<String>::new());
    }
    // A shadowed timer is anyone's function.
    let shadowed =
        format!("{STORE}const setTimeout = (f) => f();\nsetTimeout(() => {{ state.count++; }});\n");
    assert_eq!(reported(&shadowed), Vec::<String>::new());
}

/// A compile host (no resolver of its own: `Host::ask_redirects` is `None`) infers its build
/// from its output, and its bundler may resolve the server entry or redirect `solid-js`
/// (`resolve.conditions`, a plugin's `resolveId`): silent even for a client build.
#[test]
fn compile_hosts_are_silent() {
    let source = format!("{STORE}setTimeout(() => {{ state.count++; }}, 0);\n");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::jsx()).unwrap();
    let render = client();
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unchecked,
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).unwrap();
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Error)],
    );
    assert!(diagnostics.is_empty());
}

/// A timer global the module writes, or the global object it names, may run the callback
/// synchronously (`globalThis.setTimeout = fn => fn()` inside a setter's callback).
#[test]
fn replaceable_timers_are_silent() {
    for replace in [
        "setState(() => {\n  const original = globalThis.setTimeout;\n  try { globalThis.setTimeout = fn => fn(); setTimeout(() => { state.count++; }, 0); }\n  finally { globalThis.setTimeout = original; }\n});",
        "window.setTimeout = (fn) => fn();\nsetTimeout(() => { state.count++; });",
        "setTimeout = (fn) => fn();\nsetTimeout(() => { state.count++; });",
        "queueMicrotask = (fn) => fn();\nsetTimeout(() => { state.count++; });",
        "Object.assign(self, { setTimeout: (fn) => fn() });\nsetTimeout(() => { state.count++; });",
    ] {
        silent(&format!("{STORE}{replace}\n"));
    }
}

/// TypeScript: reported only where the coverage fact proves the file unchecked, or the type
/// layer answers that TypeScript reports none of the codes at the target.
#[test]
fn typescript() {
    let body = "setTimeout(() => { state.count = 1; });\n";
    let source = format!("{STORE}{body}");
    let tsx = Run {
        dialect: SourceType::tsx(),
        programs: TypeScope::Unknown,
        ..Run::default()
    };
    assert_eq!(tsx.go(&source), Vec::<String>::new(), "no type layer");
    let accepted = Run {
        accepted: Some(Answer::Yes),
        ..tsx.clone()
    };
    assert_eq!(accepted.go(&source), ["state.count"]);
    let rejected = Run {
        accepted: Some(Answer::No),
        ..tsx.clone()
    };
    assert_eq!(rejected.go(&source), Vec::<String>::new());
    let nocheck = format!("// @ts-nocheck\n{STORE}{body}");
    assert_eq!(tsx.go(&nocheck), ["state.count"]);
    // JavaScript under `// @ts-check`: asked, as TypeScript.
    let check = format!("// @ts-check\n{STORE}{body}");
    assert_eq!(reported(&check), Vec::<String>::new());
    let checked_js = Run {
        accepted: Some(Answer::Yes),
        ..Run::default()
    };
    assert_eq!(checked_js.go(&check), ["state.count"]);
    // JavaScript the host does not place, with no type layer: silent.
    let unknown = Run {
        programs: TypeScope::Unknown,
        ..Run::default()
    };
    assert_eq!(unknown.go(&source), Vec::<String>::new());
}

#[test]
fn server_only_code_is_silent() {
    silent(&format!(
        r#"{STORE}export async function act() {{
  "use server";
  setTimeout(() => {{ state.count = 1; }});
}}
"#
    ));
}

/// One walk and constant work per write: linear in the number of timers.
#[test]
fn linear_in_timers() {
    assert_linear(
        "store writes in timers",
        512,
        |n| {
            let mut source = String::from(STORE);
            for _ in 0..n {
                source.push_str("setTimeout(() => { state.count++; delete state.flag; });\n");
            }
            source
        },
        |source| {
            let found = reported(source);
            assert!(!found.is_empty());
        },
    );
}

/// The first review's reproducers (`reviews/pr9.md`, findings 1 to 5): each write runs inside a
/// setter's callback, or below a root a raw value may hold, or where TypeScript reports it;
/// all silent.
#[test]
fn first_review_reproducers_stay_silent() {
    for body in [
        // 1: functions a setter's callback reaches.
        "class Counter { inc() { state.count++ } }\nconst c = new Counter(); setState(() => c.inc());",
        "function makeInc() { return () => { state.count++ } }\nconst inc = makeInc(); setState(() => inc());",
        "let handler; handler = () => { state.count++ };\nsetState(() => handler());",
        "const actions = { inc() { state.count++ } };\nconst { inc } = actions; setState(() => inc());",
        "const registry = []; registry.push(() => { state.count++ });\nsetState(() => registry.forEach(f => f()));",
        // 2: the setter escapes.
        "const api = { set: setState };\napi.set(() => { state.count++ });",
        "setState.call(null, () => { state.count = 3 });",
        "function Child(props) { return <button onClick={() => props.update(() => { state.count++ })} /> }\nexport function App() { return <Child update={setState} /> }",
        "function bump() { const up = setState; up(() => { state.count++ }) }",
        "function helper(set) { set(() => { state.count = 2 }) }\nhelper(setState);",
        // 4: a Solid call as the setter's argument.
        "import { untrack } from \"solid-js\";\nsetState(untrack(() => () => { state.count = 5 }));",
        // 5: a raw value below the root.
        "import { markRaw } from \"solid-js\";\nconst [raw] = createStore({ buffer: markRaw([]) });\nsetTimeout(() => { raw.buffer.push(1); raw.buffer.length = 0; });",
    ] {
        silent(&format!("{STORE}{body}\n"));
    }
    // 3: a declared `readonly` type: TypeScript reports the write (TS2540), the layer says so.
    let source = format!(
        "{STORE}type S = {{ readonly count: number }};\nconst [s]: [S, unknown] = createStore({{ count: 0 }});\nsetTimeout(() => {{ s.count = 1; }});\n"
    );
    let rejected = Run {
        dialect: SourceType::tsx(),
        programs: TypeScope::Unknown,
        accepted: Some(Answer::No),
        ..Run::default()
    };
    assert_eq!(rejected.go(&source), Vec::<String>::new());
}
