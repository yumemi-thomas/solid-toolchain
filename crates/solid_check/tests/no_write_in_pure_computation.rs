mod support;
use solid_kernel::{Diagnostic, SourceType};
use solid_semantic::host::{Build, RenderConfig, Unbuilt};
use support::*;

#[path = "support/eslint_no_write_in_pure_computation.rs"]
mod cases;

const RULE: &str = "solid/no-write-in-pure-computation";

const IMPORTS: &str = "import { createSignal, createStore, createOptimistic, createOptimisticStore, createMemo, createDeferred, createEffect, createRenderEffect, createTrackedEffect, createProjection, onSettled, onCleanup, untrack, createRoot, runWithOwner, getOwner } from 'solid-js';\n";

/// A DOM compile's render configuration with its own build, the client's
/// (`RenderConfig::build`, as `solid_compile` sets it): the build the rule judges.
fn client() -> RenderConfig {
    RenderConfig {
        build: Ok(Build::Client),
        ..dom_render()
    }
}

/// The rule under [`client`] (`support::check`'s host leaves the build unstated, where the rule
/// is silent).
fn check(rule: &str, source: &str) -> Vec<Diagnostic> {
    check_under(rule, source, false, SourceType::tsx(), &client())
}

fn assert_none(rule: &str, source: &str) {
    let diagnostics = check(rule, source);
    assert!(diagnostics.is_empty(), "{source}\n{diagnostics:#?}");
}

/// The text of each diagnostic on `IMPORTS` + `body`.
fn found(body: &str) -> Vec<String> {
    let source = format!("{IMPORTS}{body}");
    spans(&source, &check(RULE, &source))
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn none(body: &str) {
    assert_none(RULE, &format!("{IMPORTS}{body}"));
}

#[test]
fn eslint_plugin_solid_valid() {
    for (index, source) in cases::VALID.iter().chain(cases::IMPORTS_VALID).enumerate() {
        let diagnostics = check(RULE, source);
        assert!(
            diagnostics.is_empty(),
            "valid[{index}]: {source}\n{diagnostics:#?}"
        );
    }
}

/// The plugin's invalid cases, narrowed: `createDeferred` has no verified role, `opts` held in
/// a `const` may be changed before the call, and a component nothing renders in the module is
/// only a function (another module, or a handler, may call it with no owner). Since the #105
/// review, a write whose arguments run code first is silent: `setCount(count() + 1)` reads a
/// signal and converts its value (`valueOf` may throw), `setLog(query())` calls a global the
/// module does not declare (a `ReferenceError` in the browser).
#[test]
fn eslint_plugin_solid_invalid() {
    let expected = [
        0, // createDeferred
        0, 0, 0, // `count() + 1`, `query()`, `width()` run before the write
        1, // a store's updater, a function literal
        0, // `count() + 1`
        0, // options through a `const`
        0, // `count() + 1`
        1, // a store's `ownedWrite` (no effect on stores)
        0, 0, 0, // components never rendered here
        0, // `count() + 1`
    ];
    let found: Vec<usize> = cases::INVALID
        .iter()
        .chain(cases::IMPORTS_INVALID)
        .map(|source| check(RULE, source).len())
        .collect();
    assert_eq!(found, expected);
    assert_eq!(
        expected.len(),
        cases::INVALID.len() + cases::IMPORTS_INVALID.len()
    );
}

#[test]
fn memo_compute() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst a = createMemo(() => { setN(1); return n(); });\nconst b = createMemo(function () { setN(2); return 1; }, { name: 'b' });"
        ),
        ["setN(1)", "setN(2)"]
    );
    let source = format!(
        "{IMPORTS}const [n, setN] = createSignal(0);\nconst a = createMemo(() => {{ setN(1); return n(); }});"
    );
    let diagnostics = check(RULE, &source);
    assert!(
        diagnostics[0].message.starts_with(
            "The signal setter `setN` is called inside `createMemo`'s compute function"
        )
    );
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn effect_compute_half_not_effect_half() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\ncreateEffect(() => { setN(1); return n(); }, (v) => setN(v));\ncreateRenderEffect(() => { setN(2); return n(); }, function (v) { setN(v); });"
        ),
        ["setN(1)", "setN(2)"]
    );
    // One argument: `createEffect` throws before computing (`MISSING_EFFECT_FN`).
    none(
        "const [n, setN] = createSignal(0);\ncreateEffect(() => setN(1));\ncreateRenderEffect(() => setN(2));",
    );
}

/// Review of the PR (finding 5) and its effect-half shapes: only `createEffect(fn, fn)` with
/// both literals written in place. Solid 1's `createEffect(fn, initialValue)` is TypeScript's
/// error; an effect half by name or as an `{ effect }` object is not proven here.
#[test]
fn effect_half_not_written_in_place() {
    none(
        "export function C() { const [n, setN] = createSignal(0); const init = 0; const list = [1]; createEffect(() => { setN(1); }, init); createEffect(() => { setN(2); }, list); createEffect(() => { setN(3); }, 5); return <div />; }",
    );
    none(
        "export function C() { const [n, setN] = createSignal(0); const run = () => {}; const handlers = { effect: () => {} }; createEffect(() => { setN(1); }, run); createEffect(() => { setN(2); }, handlers); return <div />; }",
    );
    let source = format!(
        "{IMPORTS}const [n, setN] = createSignal(0);\ncreateEffect(() => {{ setN(1); }}, 5);"
    );
    assert!(check_under(RULE, &source, false, SourceType::jsx(), &client()).is_empty());
}

#[test]
fn no_verified_role_is_silent() {
    none(
        "const [n, setN] = createSignal(0);\nconst a = createDeferred(() => { setN(1); return 1; });\nconst [d] = createSignal(() => { setN(2); return 1; });\nconst [s] = createStore((draft) => { setN(3); }, { a: 1 });\nconst p = createProjection((draft) => { setN(4); }, { a: 1 });\nconst [o] = createOptimistic(() => { setN(5); return 1; });\ncreateTrackedEffect(() => setN(6));\nonSettled(() => setN(7));",
    );
}

#[test]
fn compute_function_by_name_is_silent() {
    none(
        "const [n, setN] = createSignal(0);\nfunction compute() { setN(1); return n(); }\nconst m = createMemo(compute);\nconst step = () => { setN(2); return 1; };\ncreateEffect(step, (v) => {});",
    );
}

#[test]
fn component_setup() {
    assert_eq!(
        found(
            "function Counter() {\n  const [n, setN] = createSignal(0);\n  setN(1);\n  return <div>{n()}</div>;\n}\nconst Arrow = () => { const [s, setS] = createStore({ a: 1 }); setS('a', 2); return <p />; };\nfunction App() { return <><Counter /><Arrow /></>; }\nconst root = <App />;"
        ),
        // `Counter`'s setup throws first (its write): `Arrow` is never created until it is
        // fixed (#105 review: an earlier component element may complete abruptly).
        ["setN(1)"]
    );
    assert_eq!(
        found(
            "const Arrow = () => { const [s, setS] = createStore({ a: 1 }); setS('a', 2); return <p />; };\nfunction App() { return <><Arrow /></>; }\nconst root = <App />;"
        ),
        ["setS('a', 2)"]
    );
    let source = format!(
        "{IMPORTS}function C() {{ const [s, setS] = createStore({{ a: 1 }}); setS('a', 2); return <p />; }}\nconst root = <C />;"
    );
    assert!(
        check(RULE, &source)[0]
            .message
            .starts_with("The store setter `setS` is called during component setup")
    );
}

#[test]
fn optimistic_setters_are_silent() {
    none(
        "const [n, setN] = createOptimistic(0);\nconst a = createMemo(() => { setN(1); return n(); });\nconst [s, setS] = createOptimisticStore({ a: 0 });\nconst b = createMemo(() => { setS('a', 1); return 1; });",
    );
}

#[test]
fn owned_write_options() {
    for options in [
        "{ ownedWrite: true }",
        "{ 'ownedWrite': !0 }",
        "{ ['ownedWrite']: true }",
        "{ [key]: true }",
        "{ ownedWrite }",
        "{ ownedWrite() { return true; } }",
        "{ get ownedWrite() { return true; } }",
        "{ __proto__: base }",
        "{ ...base }",
        "props.options",
        "o",
    ] {
        none(&format!(
            "const o = {{ name: 'n' }};\nfunction C(props) {{ const [n, setN] = createSignal(0, {options}); const m = createMemo(() => {{ setN(1); return n(); }}); return <div />; }}"
        ));
    }
    // Derived form: another setter.
    none(
        "const [n, setN] = createSignal(() => 1, { name: 'n' });\nconst m = createMemo(() => { setN(1); return n(); });",
    );
    // Its first argument may be a function.
    none(
        "const v = 0;\nconst [n, setN] = createSignal(v);\nconst m = createMemo(() => { setN(1); return n(); });",
    );
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0, { ownedWrite: false, name: 'n', equals: (a, b) => a === b });\nconst [m, setM] = createSignal('', { 'name': 'm' });\nconst x = createMemo(() => { setN(1); return n(); });\nconst y = createMemo(() => { setM(''); return 1; });"
        ),
        ["setN(1)", "setM('')"]
    );
    // A store's setter has no such exemption.
    assert_eq!(
        found(
            "const [s, setS] = createStore({ a: 0 }, { ownedWrite: true });\nconst x = createMemo(() => { setS('a', 1); return 1; });"
        ),
        ["setS('a', 1)"]
    );
}

/// Only a write in the scope's own body is reached there for sure (`Reach::Yes`): anything a
/// nested function or a helper runs is unknown to the call-graph facts.
#[test]
fn nested_functions_and_helpers_are_silent() {
    none(
        "const [n, setN] = createSignal(0);\nfunction reset() { setN(0); }\nfunction C() {\n  untrack(() => setN(1));\n  (() => setN(2))();\n  [1, 2].forEach((i) => setN(i));\n  reset();\n  runWithOwner(null, () => setN(4));\n  return <div />;\n}\nconst root = <C />;\nconst m = createMemo(() => { reset(); untrack(() => setN(5)); return n(); });",
    );
}

#[test]
fn later_or_unknown_functions_are_silent() {
    none(
        "const [n, setN] = createSignal(0);\nfunction C(props) {\n  onSettled(() => setN(1));\n  onCleanup(() => setN(2));\n  createTrackedEffect(() => setN(3));\n  setTimeout(() => setN(4));\n  queueMicrotask(() => setN(5));\n  Promise.resolve().then(() => setN(6));\n  props.items.forEach(() => setN(7));\n  createRoot(() => setN(8));\n  const handler = () => setN(9);\n  return <button onClick={() => setN(10)} ref={(el) => setN(11)} onInput={handler}>{() => setN(12)}</button>;\n}\nconst root = <C />;",
    );
}

#[test]
fn async_and_generator_scopes_are_silent() {
    none(
        "const [n, setN] = createSignal(0);\nconst m = createMemo(async () => { setN(1); await 0; setN(2); });\nconst g = createMemo(function* () { setN(3); });\nasync function C() { setN(4); return <div />; }\nconst root = <C />;",
    );
}

#[test]
fn jsx_is_deferred() {
    none(
        "const [n, setN] = createSignal(0);\nfunction C() { return <div title={setN(1)}>{setN(2)}<Child value={setN(3)} /></div>; }\nconst root = <C />;\nconst m = createMemo(() => <p>{setN(4)}</p>);",
    );
    // A scope written inside JSX is still a scope.
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst root = <div>{createMemo(() => { setN(1); return 1; })()}</div>;"
        ),
        ["setN(1)"]
    );
}

#[test]
fn class_members_are_silent() {
    none(
        "const [n, setN] = createSignal(0);\nfunction C() { class A { x = setN(1); static { setN(2); } m() { setN(3); } } return <div />; }\nconst root = <C />;",
    );
}

#[test]
fn not_a_setter() {
    none(
        "function C(props, setP) { props.setN(1); setP(1); const pair = createSignal(0); pair[1](2); const [n, setN] = createSignal(0); const set = setN; set(3); return <div />; }\nconst root = <C />;",
    );
    // Shadowed.
    none(
        "const [n, setN] = createSignal(0);\nconst m = createMemo(() => { const setN = (v) => v; setN(1); return 1; });",
    );
    // Not Solid's.
    assert_none(
        RULE,
        "import { createSignal, createMemo } from 'my-signals';\nconst [n, setN] = createSignal(0);\nconst m = createMemo(() => { setN(1); return 1; });",
    );
    // A namespace import is Solid's.
    let source = "import * as S from 'solid-js';\nconst [n, setN] = S.createSignal(0);\nconst m = S.createMemo(() => { setN(1); return n(); });";
    assert_eq!(spans(source, &check(RULE, source)), ["setN(1)"]);
    // A `let` tuple or a reassigned setter.
    none("let [n, setN] = createSignal(0);\nconst m = createMemo(() => { setN(1); return 1; });");
}

#[test]
fn opaque_module_is_silent() {
    none(
        "const [n, setN] = createSignal(0);\nconst m = createMemo(() => { setN(1); eval('x'); return 1; });",
    );
}

#[test]
fn server_only_code_is_silent() {
    none(
        "const [n, setN] = createSignal(0);\nasync function load() { 'use server'; const m = createMemo(() => { setN(1); return 1; }); }",
    );
}

/// Review of the PR (finding 1a): a component-shaped function written anywhere but as a
/// binding rendered by its tag may be called from a handler, with no owner: its writes never
/// throw. Each was reported.
#[test]
fn anonymous_component_shapes_are_silent() {
    for body in [
        "const [open, setOpen] = createSignal(false);\nconst actions = { show: () => { setOpen(true); return <div /> } };\nexport function App() { return <button onClick={() => actions.show()}>x</button>; }",
        "export function useOpener() { const [o, setO] = createSignal(false); return [o, () => { setO(true); return <div /> }] as const; }",
        "const [n, setN] = createSignal(0);\nclass Btn { constructor(public f: () => unknown) {} }\nconst b = new Btn(() => { setN(1); return <div /> });\nexport function App() { return <button onClick={() => b.f()}>{n()}</button>; }",
        "const [n, setN] = createSignal(0);\nconst handler = n() > 0 ? () => { setN(0); return <span/> } : () => null;\nexport function App() { return <button onClick={() => handler()}>{n()}</button>; }",
        "const [n, setN] = createSignal(0);\nconst Panels = { Info: () => <div />, Reset: () => { setN(0); return null as any; } };\nexport function App() { return <button onClick={() => Panels.Reset()}>x</button>; }",
        "const [n, setN] = createSignal(0);\nexport const views = [() => { setN(1); return <p />; }];",
        "const [n, setN] = createSignal(0);\nexport default () => { setN(1); return <p />; };",
        "const [n, setN] = createSignal(0);\nconst A = Wrap(() => { setN(2); return <p />; });",
        "const [n, setN] = createSignal(0);\nconst routes = [{ path: '/', component: () => { return <div>{n()}</div>; } }];\nconst Panels = { Info: () => <div />, Reset: () => { setN(0); return null as any; } };\nexport function App() { return <button onClick={() => Panels.Reset()}>{routes.length}</button>; }",
    ] {
        none(body);
    }
}

/// Review of the PR (finding 1b): a type reference is no use; a function only called by name
/// is no component.
#[test]
fn type_references_do_not_make_a_component() {
    none(
        "const [toasts, setToasts] = createSignal<string[]>([]);\nfunction Toast(msg: string) { setToasts([...toasts(), msg]); return <div>{msg}</div>; }\ntype T = ReturnType<typeof Toast>;\nexport function App() { return <button onClick={() => Toast(\"x\")}>x</button>; }",
    );
}

/// Review of the PR (finding 3) and its neighbours: a component that is exported, passed on,
/// rendered through an alias or also called directly may run outside `createComponent`.
#[test]
fn components_that_escape_or_are_called_are_silent() {
    for body in [
        "const [n, setN] = createSignal(0);\nexport function OpenDialog() { setN(1); return <div />; }",
        "const [n, setN] = createSignal(0);\nexport function OpenDialog() { setN(1); return <div />; }\nconst root = <OpenDialog />;",
        "const [n, setN] = createSignal(0);\nfunction A() { setN(1); return <p />; }\nconst root = <A />;\nexport function open() { return A(); }",
        "const [n, setN] = createSignal(0);\nfunction B() { setN(2); return <p />; }\nconst root = <B />;\nrender(B);",
        "const [n, setN] = createSignal(0);\nfunction D() { setN(3); return <p />; }\nconst E = D;\nconst root = <E />;",
        "const [n, setN] = createSignal(0);\nlet F = () => { setN(4); return <p />; };\nconst root = <F />;",
        "const [n, setN] = createSignal(0);\nfunction G() { setN(5); return <p />; }\nconst root = <Dynamic component={G} />;",
    ] {
        none(body);
    }
}

/// Review of the PR (finding 2): a write guarded by `isServer` runs only on the server, whose
/// build never throws this error. Since #105 the mode facts decide it (`CheckCx::reach`), not a
/// mention of `isServer` in the module: a write the client build never runs, or that the facts
/// do not prove runs there (`solid-js/web`'s `isServer`, which they do not bind, an unattested
/// `import.meta.env.SSR`), is silent.
#[test]
fn server_guards_silence_the_module() {
    for body in [
        "import { isServer } from \"@solidjs/web\";\nfunction App() { const [d, setD] = createSignal(0); if (isServer) { setD(1); } return <div>{d()}</div>; }\nconst root = <App />;",
        "import { isServer } from \"solid-js/web\";\nfunction App() { const [d, setD] = createSignal(0); if (isServer) setD(1); return <div>{d()}</div>; }\nconst root = <App />;",
        "import { isServer } from \"solid-js/web\";\nfunction App() { const [d, setD] = createSignal(0); if (!isServer) setD(1); return <div>{d()}</div>; }\nconst root = <App />;",
        "import { isServer } from \"@solidjs/web\";\nfunction App() { const [d, setD] = createSignal(0); if (!isServer) return <div>{d()}</div>; setD(1); return <div>{d()}</div>; }\nconst root = <App />;",
        "import { isServer } from \"@solidjs/web\";\nfunction App() { const [d, setD] = createSignal(0); isServer && setD(1); const x = isServer ? setD(2) : 0; return <div>{d()}</div>; }\nconst root = <App />;",
        "import * as web from \"@solidjs/web\";\nconst [d, setD] = createSignal(0);\nconst m = web.isServer ? createMemo(() => { setD(1); return 1; }) : null;",
        "const [d, setD] = createSignal(0);\nconst m = import.meta.env.SSR ? createMemo(() => { setD(1); return 1; }) : null;",
        "const [d, setD] = createSignal(0);\nconst m = !import.meta.env.SSR ? createMemo(() => { setD(1); return 1; }) : null;",
        "const [d, setD] = createSignal(0);\nconst m = createMemo(() => { if (!import.meta.env.SSR) setD(1); return 1; });",
        // An `isServer` the host does not prove is `@solidjs/web`'s (no module summaries).
        "import { isServer } from \"./env\";\nconst [d, setD] = createSignal(0);\nconst m = createMemo(() => { if (isServer) setD(1); return 1; });",
        "import { isServer } from \"./env\";\nconst [d, setD] = createSignal(0);\nconst m = createMemo(() => { if (!isServer) setD(1); return 1; });",
    ] {
        none(body);
    }
}

/// #105: a write the client build runs is reported in a module that mentions `isServer` too:
/// unconditionally (solid-start's `client-only/_component.tsx`, rendered here), in the client
/// branch, after the server's early return, under `@solidjs/web`'s namespace.
#[test]
fn client_writes_in_a_module_with_server_paths_are_reported() {
    // One component per module: an earlier one's write throws first (#105 review).
    let header = "import { isServer } from \"@solidjs/web\";\nimport * as web from \"@solidjs/web\";\nconst [d, setD] = createSignal(0);\n";
    for (component, expected) in [
        (
            "function C() { setD(1); return <p>{isServer ? \"server\" : \"client\"}</p>; }",
            &["setD(1)"][..],
        ),
        (
            "function C() { if (!isServer) setD(2); if (isServer) setD(3); return <p />; }",
            &["setD(2)"],
        ),
        (
            "function C() { if (isServer) return <p />; setD(4); return <p />; }",
            &["setD(4)"],
        ),
        (
            "function C() { if (!web.isServer) setD(5); else setD(6); return <p />; }",
            &["setD(5)"],
        ),
    ] {
        assert_eq!(
            found(&format!(
                "{header}{component}\nconst root = <div><C /></div>;"
            )),
            expected
        );
    }
    assert_eq!(
        found(&format!(
            "{header}const a = createMemo(() => {{ isServer || setD(7); return 1; }});"
        )),
        ["setD(7)"]
    );
}

/// #105 and C3 (a): a scope created only where the client build never runs (a site under a
/// server guard, a helper only the server calls) is silent; one created on the client's side
/// is reported. A site the facts do not decide (runtime data, the environment) creates
/// nothing for sure in the client build: silent.
#[test]
fn scopes_created_on_one_side() {
    assert_eq!(
        found(
            "import { isServer } from \"@solidjs/web\";\nconst [d, setD] = createSignal(0);\nfunction ServerRow() { setD(1); return <i />; }\nfunction ClientRow() { setD(2); return <b />; }\nfunction serverMemo() { return createMemo(() => { setD(3); return 1; }); }\nfunction clientMemo() { return createMemo(() => { setD(4); return 1; }); }\nfunction DataRow() { setD(5); return <i />; }\nfunction EnvRow() { setD(6); return <i />; }\nif (isServer) serverMemo(); else clientMemo();\nconst root = <div>{isServer ? <ServerRow /> : <ClientRow />}{d() ? <DataRow /> : null}{import.meta.env.SSR ? null : <EnvRow />}</div>;"
        ),
        ["setD(2)", "setD(4)"]
    );
    // A helper a server-only helper calls, through a chain.
    none(
        "import { isServer } from \"@solidjs/web\";\nconst [d, setD] = createSignal(0);\nfunction Leaf() { setD(1); return <i />; }\nfunction chain() { return <div><Leaf /></div>; }\nconst v = isServer ? chain() : null;",
    );
}

/// The rule under `render` (a DOM compile's otherwise), with the host's module summaries
/// answering `imported`.
fn hosted(
    body: &str,
    render: &solid_semantic::host::RenderConfig,
    imported: &dyn Fn(&str, &str) -> Option<solid_semantic::values::Exported>,
) -> Vec<String> {
    use solid_kernel::Severity;
    use solid_semantic::AnalysisOptions;
    use solid_semantic::host::{AskImport, Host};
    let source = format!("{IMPORTS}{body}");
    let allocator = oxc_allocator::Allocator::default();
    let module =
        solid_syntax::parse_source(&allocator, &source, solid_kernel::SourceType::tsx()).unwrap();
    let options = AnalysisOptions {
        host: Host {
            render,
            ask_import: Some(AskImport(imported)),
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
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    spans(&source, &diagnostics)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// #105: the build the rule judges is the client's. A module the host does not prove that build
/// loads is silent: the server build's (an SSR compile, a project on Node), a test runner's
/// (Vitest's `environment: "node"` loads Solid's server entries; and its module reads no
/// attested flag either), a universal renderer's, conditions that pick different entries, and a
/// host that does not say.
#[test]
fn modules_the_client_build_may_not_load_are_silent() {
    let source = format!(
        "{IMPORTS}const [n, setN] = createSignal(0);\nconst a = createMemo(() => {{ setN(1); return 1; }});"
    );
    assert_eq!(spans(&source, &check(RULE, &source)), ["setN(1)"]);
    for build in [
        Ok(Build::Server),
        Err(Unbuilt::TestRunner),
        Err(Unbuilt::Universal),
        Err(Unbuilt::Conditions),
        Err(Unbuilt::ServerOutput),
        Err(Unbuilt::ServerRender),
        Err(Unbuilt::Unstated),
    ] {
        let render = RenderConfig {
            build,
            ..dom_render()
        };
        let found = check_under(RULE, &source, false, SourceType::tsx(), &render);
        assert!(found.is_empty(), "{build:?}: {found:#?}");
    }
    let found = check_hosted(RULE, &source, false, SourceType::tsx(), &client(), true);
    assert!(found.is_empty(), "a test runner's module: {found:#?}");
}

/// #105 and C3 (b): `import.meta.env.SSR` folds where the host attests Vite
/// (`RenderConfig::vite_env`), `DEV`/`PROD` where it also knows `dev`; an `isServer` the host
/// proves re-exports `@solidjs/web`'s (`Exported::IsServer`) folds as the import itself. A
/// production build's `DEV`/`PROD` are not the development build's: nothing is reported in a
/// module that reads `import.meta` under `dev: false`.
#[test]
fn attested_flags_decide_the_write() {
    use solid_semantic::host::Known;
    use solid_semantic::values::Exported;
    let nothing = |_: &str, _: &str| None;
    let vite = |dev: Known<bool>| solid_semantic::host::RenderConfig {
        vite_env: Known::Known(true),
        dev,
        ..client()
    };
    let flags = "const [d, setD] = createSignal(0);\nconst a = createMemo(() => { if (!import.meta.env.SSR) setD(1); return 1; });\nconst b = createMemo(() => { if (import.meta.env.SSR) setD(2); return 1; });\nconst c = createMemo(() => { if (import.meta.env.DEV) setD(3); return 1; });\nconst e = createMemo(() => { if (import.meta.env.PROD) setD(4); return 1; });\nconst f = createMemo(() => { setD(5); return 1; });";
    assert_eq!(hosted(flags, &client(), &nothing), ["setD(5)"]);
    assert_eq!(
        hosted(flags, &vite(Known::Unknown), &nothing),
        ["setD(1)", "setD(5)"]
    );
    assert_eq!(
        hosted(flags, &vite(Known::Known(true)), &nothing),
        ["setD(1)", "setD(3)", "setD(5)"]
    );
    assert!(hosted(flags, &vite(Known::Known(false)), &nothing).is_empty());
    // A re-exported `isServer`, proven by the host, and the same import unproven.
    let reexport = |source: &str, name: &str| {
        (source == "./env" && name == "isServer").then_some(Exported::IsServer)
    };
    let body = "import { isServer } from \"./env\";\nconst [d, setD] = createSignal(0);\nconst a = createMemo(() => { if (!isServer) setD(1); return 1; });\nconst b = createMemo(() => { if (isServer) setD(2); return 1; });\nfunction Row() { setD(3); return <i />; }\nconst v = isServer ? <Row /> : null;";
    assert_eq!(hosted(body, &client(), &reexport), ["setD(1)"]);
    assert!(hosted(body, &client(), &nothing).is_empty());
}

/// Review of the PR: the remaining reproducers (a ref helper, a `switch` before an `await`, an
/// effect half and the other later scopes).
#[test]
fn review_reproducers() {
    none(
        "export function App() {\n  const [el, setEl] = createSignal<HTMLElement>();\n  function bind() { setEl(undefined); return (e: HTMLElement) => {}; }\n  return <div ref={bind()} />;\n}",
    );
    none(
        "export function App(props: { mode: number }) {\n  const [n, setN] = createSignal(0);\n  async function load() { switch (props.mode) { case 1: await Promise.resolve(); } setN(1); }\n  const go = () => { load(); };\n  return <button onClick={go}>{n()}</button>;\n}",
    );
    none(
        "export function App() {\n  const [n, setN] = createSignal(0);\n  const owner = getOwner();\n  createEffect(() => n(), (v) => { setN(v + 1); untrack(() => setN(2)); });\n  onSettled(() => setN(3));\n  createTrackedEffect(() => setN(4));\n  onCleanup(() => setN(5));\n  queueMicrotask(() => runWithOwner(owner, () => setN(6)));\n  return <div>{n()}</div>;\n}",
    );
    // `q.jsx`: an `ownedWrite` signal is allowed; options through a `const` are not proven.
    let source = "import { createSignal, createMemo } from \"solid-js\";\nconst [n, setN] = createSignal(0, { ownedWrite: true });\nconst opts = { name: \"x\" };\nconst [m, setM] = createSignal(0, opts);\nexport const x = createMemo(() => { setN(1); setM(2); return n(); });";
    assert!(check_under(RULE, source, false, SourceType::jsx(), &client()).is_empty());
}

/// Merge gate B1: Solid 2.0.4's guard stands down while an owner is disposed (`disposalDepth`:
/// `onCleanup` callbacks and effect-returned cleanups), so a scope created there writes freely.
/// Each reproducer ran under the development build without a throw, and each was reported.
#[test]
fn merge_gate_scopes_created_during_disposal_are_silent() {
    for (name, body) in [
        // p41: a farewell component rendered from a cleanup.
        (
            "p41",
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nfunction Panel() { onCleanup(() => document.body.append(<Bye />)); return <div />; }\nconst root = <Panel />;",
        ),
        // p93: rendered by `render` from a cleanup.
        (
            "p93",
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nfunction Panel() { onCleanup(() => render(() => <Bye />, el)); return <div />; }\nconst root = <Panel />;",
        ),
        // p26: a cleanup at the root.
        (
            "p26",
            "const [n, setN] = createSignal(0);\nfunction Foo() { setN(1); return <p />; }\nonCleanup(() => document.body.append(<Foo />));",
        ),
        // p40: a memo created in a cleanup.
        (
            "p40",
            "const [n, setN] = createSignal(0);\nonCleanup(() => { const m = createMemo(() => { setN(1); return 1; }); m(); });",
        ),
        // xm: an exported hook another module may call from its own `onCleanup`.
        (
            "xm",
            "export function useFlag() { const [n, setN] = createSignal(0); return createMemo(() => { setN(1); return 1; }); }",
        ),
        // The same through a namespace or an alias of `onCleanup`.
        (
            "namespace",
            "import * as S from 'solid-js';\nconst [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nconst root = <Bye />;\nS.onCleanup(() => {});",
        ),
        (
            "alias",
            "import { onCleanup as atEnd } from 'solid-js';\nconst [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nconst root = <Bye />;\natEnd(() => {});",
        ),
        // An effect's returned cleanup runs at disposal too.
        (
            "effect cleanup",
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nfunction Panel() { createEffect(() => n(), () => { return () => document.body.append(<Bye />); }); return <div />; }\nconst root = <Panel />;",
        ),
        // A non-exported component rendered by an exported one (another module's cleanup may
        // render that), or by a function that escapes.
        (
            "exported parent",
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nexport function Farewell() { return <Bye />; }",
        ),
        (
            "escaping caller",
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nconst farewell = () => <Bye />;\nregister(farewell);",
        ),
        // A memo in a non-exported function an exported one calls.
        (
            "exported caller",
            "function setup() { const [n, setN] = createSignal(0); createMemo(() => { setN(1); return 1; }); }\nexport function useIt() { setup(); }",
        ),
        // A component declared inside an exported function.
        (
            "exported enclosing",
            "export function make() { const [n, setN] = createSignal(0); function Bye() { setN(1); return <p />; } return <Bye />; }",
        ),
    ] {
        let source = format!("{IMPORTS}{body}");
        let found = check(RULE, &source);
        assert!(found.is_empty(), "{name}: {source}\n{found:#?}");
    }
    // Still reported: nothing outside the module can create the scope, and no cleanup is
    // registered here.
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nfunction App() { return <Bye />; }\nconst m = createMemo(() => { setN(2); return 1; });\nconst root = <App />;"
        ),
        ["setN(1)", "setN(2)"]
    );
}

/// Merge gate round 2, B4: a tag or a memo written in the props or children of a component
/// other than Solid's own control flow is a getter that component may read in its cleanup
/// (`onCleanup(() => document.body.append(props.children))`), where the guard stands down.
/// Each reproducer ran under the development build without a throw, and each was reported.
#[test]
fn merge_gate_scopes_in_foreign_component_props_are_silent() {
    let lib = "import { Wrapper, Wrapper2, register } from './lib';\nconst [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <i />; }\n";
    for (name, body) in [
        // n8: a child of an imported component.
        (
            "n8",
            "function App() { return <Wrapper><Bye /></Wrapper>; }\nconst root = <App />;",
        ),
        // n8b: a JSX-valued prop.
        (
            "n8b",
            "function App() { return <Wrapper2 farewell={<Bye />} />; }\nconst root = <App />;",
        ),
        // n8c: a memo created in a child.
        (
            "n8c",
            "function App() { return <Wrapper>{createMemo(() => { setN(1); return 'x'; })()}</Wrapper>; }\nconst root = <App />;",
        ),
        // n8d: a local component that hands its children to a foreign registration.
        (
            "n8d",
            "function Wrap(props) { register(() => document.body.append(props.children)); return null; }\nfunction App() { return <Wrap><Bye /></Wrap>; }\nconst root = <App />;",
        ),
        // Close variants: nested in a native element or in Solid's control flow inside the
        // foreign component, a member tag, a module-level tag, a helper called in a child.
        (
            "native inside",
            "function App() { return <Wrapper><div><Bye /></div></Wrapper>; }\nconst root = <App />;",
        ),
        (
            "Show inside",
            "import { Show } from 'solid-js';\nfunction App() { return <Wrapper><Show when={n()}><Bye /></Show></Wrapper>; }\nconst root = <App />;",
        ),
        (
            "inside Show",
            "import { Show } from 'solid-js';\nfunction App() { return <Show when={n()}><Wrapper><Bye /></Wrapper></Show>; }\nconst root = <App />;",
        ),
        (
            "member tag",
            "import * as UI from './ui';\nfunction App() { return <UI.Card><Bye /></UI.Card>; }\nconst root = <App />;",
        ),
        ("module level", "const root = <Wrapper><Bye /></Wrapper>;"),
        (
            "helper in a child",
            "function make() { return <Bye />; }\nfunction App() { return <Wrapper>{make()}</Wrapper>; }\nconst root = <App />;",
        ),
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        let found = check(RULE, &source);
        assert!(found.is_empty(), "{name}: {source}\n{found:#?}");
    }
    // Still reported: a native element's children are created in place (c1). Solid's own
    // `Show` and `Switch` (with its direct `Match` children) read theirs in their eager memos,
    // never in a cleanup (n8f), but whether they render them is runtime data to the mode facts
    // (a component element's children), which may be the build's own (#105): silent.
    for (body, reported) in [
        (
            "function App() { return <div><Bye /></div>; }\nconst root = <App />;",
            1,
        ),
        (
            "import { Show } from 'solid-js';\nfunction App() { return <div><Show when={n()} fallback={<b />}><Bye /></Show></div>; }\nconst root = <App />;",
            0,
        ),
        (
            "import { Switch, Match } from '@solidjs/web';\nfunction App() { return <div><Switch><Match when={n()}><Bye /></Match></Switch></div>; }\nconst root = <App />;",
            0,
        ),
        (
            "function App() { return <><Bye /></>; }\nconst root = <App />;",
            1,
        ),
        (
            "function App() { return <div>{createMemo(() => { setN(2); return 'x'; })()}</div>; }\nconst root = <App />;",
            1,
        ),
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        assert_eq!(
            spans(&source, &check(RULE, &source)).len(),
            reported,
            "{body}"
        );
    }
}

/// Merge gate round 3, B5: `For` reads `each`, `children` and `fallback` only when its list is
/// first called, and `Match` hands its props to whoever holds it (only `Switch` reads them in a
/// memo): a foreign cleanup can be the first reader. Each ran under the development build
/// without a throw, and each was reported.
#[test]
fn merge_gate_for_and_stray_match_are_foreign() {
    let lib = "import { Wrapper, register } from './lib';\nimport { For, Match } from 'solid-js';\nconst [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <i />; }\n";
    for (name, body) in [
        (
            "b1",
            "function App() { const list = <For each={[]} fallback={<Bye />}>{(x) => x}</For>; return <Wrapper>{list}</Wrapper>; }\nconst root = <App />;",
        ),
        (
            "b2",
            "function App() { const m = <Match when={true}><Bye /></Match>; return <Wrapper>{m}</Wrapper>; }\nconst root = <App />;",
        ),
        (
            "b9",
            "function List() { return <For each={[]} fallback={<Bye />}>{(x) => x}</For>; }\nfunction App() { const l = <List />; return <Wrapper>{l}</Wrapper>; }\nconst root = <App />;",
        ),
        (
            "e3",
            "function List() { return <For each={[]} fallback={<Bye />}>{(x) => x}</For>; }\nconst v = <List />;\nregister(() => document.body.append(v()));",
        ),
        (
            "For fallback",
            "function App() { return <For each={[1]} fallback={<Bye />}>{() => null}</For>; }\nconst root = <App />;",
        ),
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        let found = check(RULE, &source);
        assert!(found.is_empty(), "{name}: {source}\n{found:#?}");
    }
}

/// Merge gate 4, B6: a `Match` inside `{…}` among a `Switch`'s children may hand its props to
/// what the expression calls or stores; a foreign cleanup then reads them, without a throw.
/// A `Match` element written among the children (or a fragment's there) stays trusted, but
/// whether it renders them is runtime data to the mode facts (#105): silent too.
#[test]
fn merge_gate_match_in_switch_expressions_is_foreign() {
    let lib = "import { wrap, register } from './lib';\nimport { Switch, Match } from 'solid-js';\nconst [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <i />; }\n";
    for (name, body) in [
        (
            "n1",
            "function App() { return <Switch>{wrap(<Match when={false}><Bye /></Match>)}</Switch>; }\nconst root = <App />;",
        ),
        (
            "n3b",
            "let saved;\nregister(() => saved.children);\nfunction App() { return <Switch>{(saved = <Match when={false}><Bye /></Match>)}</Switch>; }\nconst root = <App />;",
        ),
        (
            "n31",
            "function App() { return <Switch><>{wrap(<Match when={false}><Bye /></Match>)}</></Switch>; }\nconst root = <App />;",
        ),
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        let found = check(RULE, &source);
        assert!(found.is_empty(), "{name}: {source}\n{found:#?}");
    }
    for body in [
        "function App() { return <div><Switch><><Match when={true}><Bye /></Match></></Switch></div>; }\nconst root = <App />;",
        "function App() { return <div><Switch><Match when={false}>a</Match><><Match when={true}><Bye /></Match></></Switch></div>; }\nconst root = <App />;",
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        assert_eq!(spans(&source, &check(RULE, &source)).len(), 0, "{body}");
    }
}

/// Merge gate B3: `createComponent` always passes props (`props || {}`), so a component's
/// parameter default never runs. A compute function's does (`prev` is `undefined` at first),
/// but whether a default runs is runtime data to the mode facts (#105): silent too.
#[test]
fn merge_gate_component_parameter_defaults_never_run() {
    none(
        "const [n, setN] = createSignal(0);\nfunction Foo(props = (setN(1), {})) { return <p />; }\nconst root = <Foo />;\nconst m = createMemo((prev = (setN(2), 0)) => prev);",
    );
}

/// The rule's own work (`solid_kernel::work`, counted, never timed: the parse and the facts
/// outside the count) on `input` at `n`, `2n` and `4n` writes grows linearly, each write
/// reported.
fn assert_linear(name: &str, input: impl Fn(usize) -> String, n: usize) {
    support::scaling::assert_linear(
        name,
        n,
        |count| {
            let source = format!("{IMPORTS}{}", input(count));
            let render: &'static RenderConfig = Box::leak(Box::new(client()));
            let analyzed = Analyzed::new(
                source,
                solid_kernel::SourceType::jsx(),
                solid_semantic::AnalysisOptions {
                    host: solid_semantic::host::Host {
                        render,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
            (analyzed, count)
        },
        |(analyzed, count)| assert_eq!(analyzed.run(RULE).len(), *count),
    );
}

/// Merge gate B2: the JSX containment test scanned every JSX element per write (8k: +29 ms,
/// 16k: +117, 32k: +369 in release). The rule's own cost now grows linearly.
#[test]
fn merge_gate_many_writes_and_jsx_are_linear() {
    assert_linear(
        "many writes beside many JSX elements",
        |count| {
            // One write per memo (an earlier write in the same scope throws first), each
            // beside JSX.
            let mut body = String::from("function C() {\nconst [n, setN] = createSignal(0);\n");
            for index in 0..count {
                body.push_str(&format!(
                    "createMemo(() => {{ setN({index}); return <div>{{n()}}</div>; }});\n"
                ));
            }
            body.push_str("return <p />;\n}\nconst root = <C />;");
            body
        },
        1_000,
    );
}

/// Whether a scope is created only here is decided once per scope: one component rendered by
/// many tags and holding many writes stays linear.
#[test]
fn many_tags_and_writes_of_one_component_are_linear() {
    assert_linear(
        "one component, many tags and writes",
        |count| {
            // One write per memo of the component (an earlier write in the same scope throws
            // first).
            let mut body = String::from("const [n, setN] = createSignal(0);\nfunction Foo() {\n");
            for index in 0..count {
                body.push_str(&format!(
                    "createMemo(() => {{ setN({index}); return 1; }});\n"
                ));
            }
            body.push_str("return <p />;\n}\nconst root = <>");
            for _ in 0..count {
                body.push_str("<Foo />");
            }
            body.push_str("</>;");
            body
        },
        1_000,
    );
}

/// Merge gate 5, B7: a `Show`'s, a `Switch`'s or a fragment `{…}`'s value is a memo's accessor.
/// Not held by a native element, it may reach another module, whose cleanup reads it while a
/// root is disposed in a flush (a foreign memo calling a disposer): the memo recomputes with the
/// guard down and the write runs without a throw (h2, h4, h13, h16, h20). Held by a native
/// element's `insert`, nothing else can read it (k1, k2, p10, which throw), but whether the flow
/// renders its children is runtime data to the mode facts (#105): silent too.
#[test]
fn merge_gate_flow_memos_not_held_by_native_elements_are_foreign() {
    let lib = "import { readerRoot, Kill } from './lib';\nimport { Show, Switch, Match } from 'solid-js';\nconst [n, setN] = createSignal(0);\nconst [on, setOn] = createSignal(false);\nfunction Bye() { setN(1); return <i />; }\n";
    let kill = "const kill = readerRoot(s); return <Kill when={on()} kill={kill} />; }\nconst root = <App />;";
    for (name, body) in [
        ("h2", format!("function App() {{ const s = <Show when={{on()}}><Bye /></Show>; {kill}")),
        ("h4", format!("function App() {{ const s = <Switch><Match when={{on()}}><Bye /></Match></Switch>; {kill}")),
        ("h13", format!("function App() {{ const s = <>{{on() ? <Bye /> : null}}</>; {kill}")),
        ("h20", format!("function Box() {{ return <Show when={{on()}}><Bye /></Show>; }}\nfunction App() {{ const s = <Box />; {kill}")),
        ("p2", format!("function App() {{ const s = <div>{{(<Show when={{on()}}><Bye /></Show>)}}</div>; {kill}")),
        ("h16", "function App() { return <Show when={on()}><Bye /></Show>; }\nconst x = <App />;\nconst kill = readerRoot(x);\nconst k = <Kill when={on()} kill={kill} />;".to_string()),
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        let found = check(RULE, &source);
        assert!(found.is_empty(), "{name}: {source}\n{found:#?}");
    }
    for body in [
        format!(
            "function App() {{ const s = <div><Show when={{on()}}><Bye /></Show></div>; {kill}"
        ),
        format!(
            "function App() {{ const s = <div><Switch><Match when={{on()}}><Bye /></Match></Switch></div>; {kill}"
        ),
        format!(
            "function App() {{ const s = <><div><Show when={{on()}}><Bye /></Show></div></>; {kill}"
        ),
        format!("function App() {{ const s = <div>{{on() ? <Bye /> : null}}</div>; {kill}"),
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        assert_eq!(spans(&source, &check(RULE, &source)).len(), 0, "{body}");
    }
}

/// Merge gate B3 (p85) and the mode facts: a write the client build never runs is silent; so,
/// since #105, is one the facts do not prove runs there (`Run::Runs`): under runtime data, which
/// may be the build's own (an import's flag), or an environment test.
#[test]
fn writes_the_client_build_never_runs_are_silent() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst DEBUG = false;\nconst a = createMemo(() => { return 1; setN(1); });\nconst b = createMemo(() => { if (false) setN(2); return 1; });\nconst c = createMemo(() => { if (DEBUG) setN(3); return 1; });\nconst d = createMemo(() => { if (typeof window === \"undefined\") setN(4); return 1; });\nconst e = createMemo(() => { if (n()) setN(5); return 1; });\nconst f = createMemo(() => { if (import.meta.env.DEV) setN(6); return 1; });\nconst g = createMemo(() => { if (n()) { return 1; } else { throw 0; } setN(7); });\nconst h = createMemo(() => { if (typeof window !== \"undefined\") setN(8); return 1; });\nconst i = createMemo(() => { if (!DEBUG) setN(9); return 1; });"
        ),
        ["setN(8)", "setN(9)"]
    );
}

/// sol-pr76 §1, §3, §6: a write that does run is reported though a dead range is near it: in a
/// `switch` case's test that matches nothing, after a jump a finalizer cancels; a function
/// declared in another case too. A fold through a built-in a program may replace proves
/// nothing (`Why::Builtins`): silent since #105.
#[test]
fn writes_near_dead_code_that_do_run_are_reported() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst a = createMemo(() => { switch (0) { case (setN(1), 1): break; } return 1; });\nconst b = createMemo(() => { if (String(\"\")) setN(2); return 1; });\nconst c = createMemo(() => { if (\" \".trim()) setN(3); return 1; });\nconst d = createMemo(() => { out: { try { return 1; } finally { break out; } } setN(4); return 1; });\nconst e = createMemo(() => { while (true) { try { break; } finally { return 1; } } setN(5); return 1; });\nconst f = createMemo(() => { switch (0) { case 0: break; case (setN(6), 1): break; } return 1; });"
        ),
        // `setN(4)` runs (the finalizer's `break` cancels the `return`), but a `return`, `break`
        // or `continue` before a write is not followed (#105 review): silent.
        ["setN(1)"]
    );
}

/// #105 review (block): `Run::Runs` claims nothing of a call before the write. Anything before
/// the write in the scope, or before the site on the way to it, that is not proven to complete
/// normally in the client build hides it: a server-only assertion (the review's four
/// reproducers), a helper that always throws, a getter, a conversion, an undeclared global, a
/// loop, a `return` the facts do not decide, a binding in its temporal dead zone, an earlier
/// write; a write in a loop or a `catch` clause, or created by a callback nothing proves is
/// called.
#[test]
fn what_may_complete_abruptly_before_the_write_hides_it() {
    let web = "import { isServer } from \"@solidjs/web\";\nconst [d, setD] = createSignal(0);\nfunction assertServer() { if (!isServer) throw new Error(\"server only\"); }\n";
    for body in [
        // The review's reproducers.
        "const App = () => { assertServer(); setD(1); return <p />; };\nconst root = <App />;",
        "function invariant(c, m) { if (!c) throw new Error(m); }\nconst App = () => { invariant(isServer, \"server only\"); setD(1); return <p />; };\nconst root = <App />;",
        "function Row() { setD(1); return <p />; }\nconst App = () => { assertServer(); return <div><Row /></div>; };\nconst root = <App />;",
        "const App = () => { createMemo(() => { assertServer(); setD(1); return 1; }); return <p />; };\nconst root = <App />;",
        "function fail() { throw new Error(\"x\"); }\nconst App = () => { fail(); setD(1); return <p />; };\nconst root = <App />;",
        // Calls not proven: another module's, a method, a recursive helper, an async one.
        "import { check } from \"./check\";\nconst App = () => { check(); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { console.log(1); setD(1); return <p />; };\nconst root = <App />;",
        "function loop(n) { return n ? loop(n - 1) : 0; }\nconst App = () => { loop(1); setD(1); return <p />; };\nconst root = <App />;",
        "async function later() {}\nconst App = () => { later(); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createRenderEffect(() => { assertServer(); }, () => {}); setD(1); return <p />; };\nconst root = <App />;",
        // Getters, conversions, globals, iterators.
        "const o = { get x() { if (!isServer) throw 0; return 1; } };\nconst App = () => { o.x; setD(1); return <p />; };\nconst root = <App />;",
        "const v = { valueOf() { if (!isServer) throw 0; return 1; } };\nconst App = () => { const n = v + 1; setD(1); return <p />; };\nconst root = <App />;",
        "const v = {};\nconst App = () => { `${v}`; setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { const k = process.env.KEY; setD(1); return <p />; };\nconst root = <App />;",
        "const App = (props) => { const { a } = props; setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { const [a] = [1]; setD(1); return <p />; };\nconst root = <App />;",
        // Control: an earlier `return` the facts do not decide, a loop, `try`.
        "const App = () => { if (!import.meta.env.SSR) return <p />; setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { for (;;) { break; } setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { try { assertServer(); } catch { } setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { for (const x of []) setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { try { } catch { setD(1); } return <p />; };\nconst root = <App />;",
        // Temporal dead zones: a hoisted helper that throws, a `const` the module declares
        // after the memo that reads it, one declared in a `switch` case.
        "const App = () => { f(); setD(1); return <p />; function f() { if (!isServer) throw 0; } };\nconst root = <App />;",
        "createMemo(() => { if (!S) setD(1); return 1; });\nconst S = isServer;",
        "const App = () => { switch (d()) { case 0: const k = 1; default: } setD(1); return <p />; };\nconst root = <App />;",
        // A callback nothing proves is called creates nothing for sure.
        "const App = () => { [].forEach(() => { createMemo(() => { setD(1); return 1; }); }); return <p />; };\nconst root = <App />;",
        "const App = () => { setTimeout(() => { createMemo(() => { setD(1); return 1; }); }, 1); return <p />; };\nconst root = <App />;",
        // A generator's body: a call runs none of it.
        "function* rows() { createMemo(() => { setD(1); return 1; }); yield 1; }\nconst App = () => { rows(); return <p />; };\nconst root = <App />;",
        // A component element before the site: its setup may throw.
        "function Boom() { assertServer(); return <i />; }\nfunction Row() { setD(1); return <p />; }\nconst App = () => <div><Boom /><Row /></div>;\nconst root = <App />;",
        // A `ref` before the site: it may throw.
        "const boom = () => { throw 0; };\nfunction Row() { setD(1); return <p />; }\nconst App = () => <div><span ref={boom} /><Row /></div>;\nconst root = <App />;",
        // Re-review: a tag read in its temporal dead zone (native ESM: a `ReferenceError`;
        // esbuild's bundle: `createComponent(undefined)`), a member tag, a spread of props.
        "const Box = () => <div><Late2 /></div>;\ncreateRoot(() => <Box />);\nconst Late2 = () => { setD(1); return <i />; };",
        "function Box() { return <div><Late2 /></div>; }\ncreateRoot(() => <Box />);\nconst Late2 = () => { setD(1); return <i />; };",
        "const Box = () => <div><Late2 /></div>;\ncreateRoot(() => <Box />);\nconst Late2 = () => { createMemo(() => { setD(1); return 1; }); return <i />; };",
        "const App = () => { const v = <Late />; const Late = () => { setD(1); return <i />; }; return v; };\nconst root = <App />;",
        "const ns = { Row() { setD(1); return <p />; } };\nconst App = () => <div><ns.Row /></div>;\nconst root = <App />;",
        "function Row() { setD(1); return <p />; }\nconst App = () => <div><Row {...late} /></div>;\nconst root = <App />;\nconst late = {};",
        // Re-review: `createStore` over anything but an object or array literal throws.
        "const App = () => { createStore(null); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore(\"s\"); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore(true); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore(5); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore(`s`); setD(1); return <p />; };\nconst root = <App />;",
        // Round 3: options (or a store's seed) whose absent keys Solid reads: a `__proto__`
        // installing a getter, `__proto__: null`, a spread, an own getter, a method.
        "const App = () => { createStore({}, { __proto__: { get shallow() { throw 0; } } }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore({}, { __proto__: null }); setD(1); return <p />; };\nconst root = <App />;",
        "const opts = {};\nconst App = () => { createStore({}, { ...opts }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore({}, { get shallow() { throw 0; } }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore({ __proto__: { get x() { throw 0; } } }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createSignal(0, { __proto__: { get equals() { throw 0; } } }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createMemo(() => 1, { __proto__: { get equals() { throw 0; } } }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createMemo(() => 1, { equals() { return true; } }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createMemo(() => 1, { [\"name\"]: 1 }); setD(1); return <p />; };\nconst root = <App />;",
        // Re-review: a parameter read before it is initialized, a body's declaration read by a
        // default (not visible there).
        "createMemo(function (p = q, q) { setD(1); return 1; });",
        "createMemo((p = p) => { setD(1); return 1; });",
        "createMemo((p = (q = 1), q) => { setD(1); return 1; });",
        "createMemo((p = (() => q)(), q) => { setD(1); return 1; });",
        "createMemo(function (p = g()) { setD(1); return 1; function g() { return 1; } });",
        // A Web Worker has no `window` or `document`.
        "const App = () => { window; setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { document; setD(1); return <p />; };\nconst root = <App />;",
        // Self-review: other reads of a binding in its temporal dead zone.
        "const App = () => { const C = class extends Late {}; setD(1); return <p />; };\nconst root = <App />;\nclass Late {}",
        "const App = () => { const o = { [late]: 1 }; setD(1); return <p />; };\nconst root = <App />;\nconst late = 'k';",
        "const App = () => { const el = <div {...late} />; setD(1); return el; };\nconst root = <App />;\nconst late = {};",
        "const App = () => { late`x`; setD(1); return <p />; };\nconst root = <App />;\nconst late = () => 1;",
        "const App = () => { new Late(); setD(1); return <p />; };\nconst root = <App />;\nclass Late {}",
        "const App = () => { typeof late; setD(1); return <p />; };\nconst root = <App />;\nconst late = 1;",
        "const App = () => { Late; setD(1); return <p />; };\nconst root = <App />;\nexport default class Late {}",
        "const App = () => { const v = late; setD(1); return <p />; };\nconst root = <App />;\nlet late = 1;",
    ] {
        none(&format!("{web}{body}"));
    }
    // Proven to complete normally: a helper of the module that only returns, a client-only
    // assertion (it throws on the server only), Solid's primitives (a memo's or an effect's
    // compute function may throw: Solid catches it), a local signal, native elements.
    assert_eq!(
        found(&format!(
            "{web}function noop(x) {{ const y = x; return y; }}\nfunction assertClient() {{ if (isServer) throw new Error(\"client only\"); }}\nfunction Row() {{ createMemo(() => {{ throw 0; }}); createEffect(() => {{ throw 0; }}, () => {{}}); const [a, setA] = createSignal(0, {{ name: 'a' }}); const el = <div class=\"x\" onClick={{() => setA(1)}}>text</div>; setD(1); return el; }}\nconst App = () => {{ noop(1); assertClient(); return <div><span /><Row /></div>; }};\nconst root = <App />;"
        )),
        ["setD(1)"]
    );
    // `createStore` over an object or array literal, parameters read once initialized, a tag
    // declared before the site.
    assert_eq!(
        found(&format!(
            "{web}const App = (props, n = props) => {{ createStore({{ a: null }}, {{ name: \"s\" }}); createStore([]); createMemo(() => 1, {{ name: \"m\" }}); const v = n; setD(1); return <p />; }};\nconst root = <App />;"
        )),
        ["setD(1)"]
    );
    assert_eq!(
        found(&format!(
            "{web}const Early = () => {{ setD(1); return <i />; }};\nconst Box = () => <div><Early /></div>;\ncreateRoot(() => <Box />);"
        )),
        ["setD(1)"]
    );
    // What comes after the site in the source runs after it (`pure_writes_reach`: the compiled
    // order is the source's).
    assert_eq!(
        found(&format!(
            "{web}const boom = () => {{ throw 0; }};\nfunction Row() {{ setD(1); return <p />; }}\nconst App = () => <div><Row /><span ref={{boom}} /></div>;\nconst root = <App />;"
        )),
        ["setD(1)"]
    );
}
