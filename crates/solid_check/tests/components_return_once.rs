mod support;
use support::*;

const RULE: &str = "solid/components-return-once";

#[test]
fn early_return() {
    let source = "export function Profile(props) {\n  if (!props.user) return <p>Loading</p>;\n  return <h1>{props.user.name}</h1>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["return <p>Loading</p>;"]);
    // A guard right before the final return: see `a_guard_before_the_final_return`. Its final
    // return reads `props.user`, which the condition narrows: the fragment alone (#124).
    assert_eq!(diagnostics[0].suggestions.len(), 1);
}

#[test]
fn ternary_to_show_or_fragment() {
    let source = "export function Profile(props) {\n  return props.ready ? <h1>{props.name}</h1> : <p>Loading</p>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(
        spans(source, &diagnostics),
        ["props.ready ? <h1>{props.name}</h1> : <p>Loading</p>"]
    );
    assert_eq!(diagnostics[0].suggestions.len(), 2);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nexport function Profile(props) {\n  return <Show when={props.ready} fallback={<p>Loading</p>}><h1>{props.name}</h1></Show>;\n}"
    );
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 1),
        "export function Profile(props) {\n  return <>{props.ready ? <h1>{props.name}</h1> : <p>Loading</p>}</>;\n}"
    );
}

#[test]
fn ternary_with_nothing() {
    let source = "export function A(props) { return props.hidden ? null : <i>{props.label}</i>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={!(props.hidden)}><i>{props.label}</i></Show>; }"
    );
    // An empty fragment is nothing too; a branch that is never a function becomes an
    // expression child.
    let source = "export function A(props) { return props.on ? `${props.label}` : <></>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={props.on}>{`${props.label}`}</Show>; }"
    );
}

/// F2 (crates/solid_fuzz README): a branch that may be a function is no `<Show>` or `<Match>`
/// child, which would make it a render callback (called with the condition's accessor) where
/// the component returned it for the runtime to call with no argument. The fragment keeps it a
/// value.
#[test]
fn a_branch_that_may_be_a_function_is_no_show_child() {
    for (source, fragment) in [
        (
            "export const A = (props) => { return props.on ? props.label : <></>; };",
            "export const A = (props) => { return <>{props.on ? props.label : <></>}</>; };",
        ),
        (
            "export function A(props) { if ((x = props.v)) return x; return <b />; }",
            "export function A(props) { return <>{(x = props.v) ? x : <b />}</>; }",
        ),
        (
            "export function A(props) { if (props.on) return props.render; return <i />; }",
            "export function A(props) { return <>{props.on ? props.render : <i />}</>; }",
        ),
        (
            "export function A(props) { const b = <b />; return props.on && props.label; }",
            "export function A(props) { const b = <b />; return <>{props.on && props.label}</>; }",
        ),
        (
            "export function S(props) {\n  return props.a ? <A /> : props.b ? props.label : <C />;\n}",
            "export function S(props) {\n  return <>{props.a ? <A /> : props.b ? props.label : <C />}</>;\n}",
        ),
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        let messages: Vec<&str> = diagnostics[0]
            .suggestions
            .iter()
            .map(|suggestion| suggestion.message.as_str())
            .collect();
        assert_eq!(messages.len(), 1, "{source}: {messages:?}");
        assert_eq!(
            fixed_by(RULE, source, &diagnostics[0], 0),
            fragment,
            "{source}"
        );
    }
}

#[test]
fn nested_ternary_to_switch() {
    let source =
        "export function S(props) {\n  return props.a ? <A /> : props.b ? <B /> : <C />;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Switch, Match } from \"solid-js\";\nexport function S(props) {\n  return <Switch fallback={<C />}>\n<Match when={props.a}><A /></Match>\n<Match when={props.b}><B /></Match>\n</Switch>;\n}"
    );
}

#[test]
fn logical() {
    let source =
        "export function A(props) { return props.open && <dialog>{props.children}</dialog>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={props.open}><dialog>{props.children}</dialog></Show>; }"
    );
    let source = "export function A(props) { return props.content || <Empty />; }";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics[0].suggestions.len(), 1);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "export function A(props) { return <>{props.content || <Empty />}</>; }"
    );
}

#[test]
fn show_only_where_it_is_the_built_in() {
    // A local `Show` that is not Solid's: only the fragment.
    let source = "import { Show } from './ui';\nexport function A(props) { return props.a ? <i /> : <b />; }";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics[0].suggestions.len(), 1);
    assert!(diagnostics[0].suggestions[0].message.contains("fragment"));
    // Solid's own import is fine.
    let source = "import { Show } from 'solid-js';\nexport function A(props) { return props.a ? <i /> : <b />; }";
    assert_eq!(check(RULE, source)[0].suggestions.len(), 2);
}

#[test]
fn not_reported() {
    for source in [
        // One final return of JSX; declarations after it.
        "export function A(props) { const x = 1; return <i>{x}</i>; function helper() { return 1; } }",
        // Returns in nested functions.
        "export function A(props) { const f = () => { if (a) return 1; return 2; }; return <i onClick={f} />; }",
        // Render props and callbacks may return early.
        "export function A(props) { return <For each={props.items}>{(item) => { if (!item) return null; return <i />; }}</For>; }",
        "const memo = createMemo(() => (a() ? <i /> : <b />));",
        "export function A(props) { const view = createMemo(() => { if (!props.a) return <i />; return <b />; }); return <>{view()}</>; }",
        // Lowercase helpers are not components.
        "function renderItem(item) { if (!item) return null; return <i />; }",
        // An expression-bodied arrow.
        "export const A = (props) => (props.a ? <i /> : <b />);",
        // Not a component: no JSX of its own.
        "export function Util(a) { if (a) return 1; return 2; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn methods_are_not_components() {
    for source in [
        "class View { render() { if (!this.ready) return <i />; return <b />; } }",
        "class View { Render = () => { if (!this.ready) return <i />; return <b />; }; }",
        "const view = { Render() { if (!a) return <i />; return <b />; }, get Body() { return a ? <i /> : <b />; } };",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn iife_is_not_a_component() {
    assert_none(
        RULE,
        "export function A(props) { return <div>{(() => { if (props.error) return <i />; return <b />; })()}</div>; }",
    );
}

#[test]
fn a_guard_before_the_final_return() {
    let source = "export function Profile(props) {\n  const name = () => props.user.name;\n  if (!props.user) {\n    return <Spinner />;\n  }\n  return <p>{name()}</p>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nexport function Profile(props) {\n  const name = () => props.user.name;\n  return <Show when={!props.user} fallback={<p>{name()}</p>}><Spinner /></Show>;\n}"
    );
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 1),
        "export function Profile(props) {\n  const name = () => props.user.name;\n  return <>{!props.user ? <Spinner /> : <p>{name()}</p>}</>;\n}"
    );
    // Nothing on one side: `<Show>` without a fallback, or on the negated condition.
    for (source, show) in [
        (
            "export function A(props) { if (props.hidden) return null; return <i />; }",
            "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={!(props.hidden)}><i /></Show>; }",
        ),
        (
            "export function A(props) { if (props.open) return <i />; return; }",
            "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={props.open}><i /></Show>; }",
        ),
        (
            "export function A(props) { if ((x = props.v)) return <i />; return <b />; }",
            "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={(x = props.v)} fallback={<b />}><i /></Show>; }",
        ),
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(fixed_by(RULE, source, &diagnostics[0], 0), show, "{source}");
    }
}

/// #124: a `<Show>`'s or `<Match>`'s child is typed outside the condition, so a branch that
/// reads what the condition narrows would lose the narrowing (`tsc --strict`: TS2604, TS18048,
/// TS2349, TS2339, TS18046 on these). The fragment keeps the conditional, which narrows.
#[test]
fn a_branch_reading_what_the_condition_narrows_keeps_the_fragment() {
    for (source, fragment) in [
        // An identifier (the issue's `RootComp`), in a guard.
        // A member chain, read as a tag and as a value.
        (
            "export function A(props) { return props.icon ? <props.icon size={2} /> : <span />; }",
            "export function A(props) { return <>{props.icon ? <props.icon size={2} /> : <span />}</>; }",
        ),
        (
            "export function A(props) { return props.a.b ? <i>{props.a.b.c}</i> : null; }",
            "export function A(props) { return <>{props.a.b ? <i>{props.a.b.c}</i> : null}</>; }",
        ),
        // `!== undefined`, in a guard.
        (
            "export function A(props) { if (props.user !== undefined) return <h1>{props.user.name}</h1>; return <p />; }",
            "export function A(props) { return <>{props.user !== undefined ? <h1>{props.user.name}</h1> : <p />}</>; }",
        ),
        // `typeof … === \"function\"`, the fallback narrowed too.
        (
            "export function A(props) { return typeof props.render === \"function\" ? <div>{props.render()}</div> : <i>{props.render.length}</i>; }",
            "export function A(props) { return <>{typeof props.render === \"function\" ? <div>{props.render()}</div> : <i>{props.render.length}</i>}</>; }",
        ),
        // `&&`.
        (
            "export function A(props) { return props.item && <b>{props.item.title}</b>; }",
            "export function A(props) { return <>{props.item && <b>{props.item.title}</b>}</>; }",
        ),
        // `instanceof`, a type guard's argument, `in`.
        (
            "export function A(props) { return isUser(props.who) ? <i>{props.who.name}</i> : <b />; }",
            "export function A(props) { return <>{isUser(props.who) ? <i>{props.who.name}</i> : <b />}</>; }",
        ),
        (
            "export function A(props) { const r = props.r; return \"error\" in r ? <i>{r.error}</i> : <b />; }",
            "export function A(props) { const r = props.r; return <>{\"error\" in r ? <i>{r.error}</i> : <b />}</>; }",
        ),
        // A discriminant narrows its object: by truthiness (not on the props), by a comparison
        // with a literal (on the props too).
        (
            "export function A(props) { const r = props.result; return r.ok ? <b>{r.value}</b> : <i>{r.error}</i>; }",
            "export function A(props) { const r = props.result; return <>{r.ok ? <b>{r.value}</b> : <i>{r.error}</i>}</>; }",
        ),
        (
            "export function A(props) { return props.kind === \"a\" ? <b>{props.a}</b> : <i>{props.b}</i>; }",
            "export function A(props) { return <>{props.kind === \"a\" ? <b>{props.a}</b> : <i>{props.b}</i>}</>; }",
        ),
        // A branch reading what holds the narrowed member, or reading it in a callback.
        (
            "export function A(props) { return props.user ? <Card {...props} /> : null; }",
            "export function A(props) { return <>{props.user ? <Card {...props} /> : null}</>; }",
        ),
        (
            "export function A(props) { return props.user ? <i onClick={() => save(props.user.id)} /> : null; }",
            "export function A(props) { return <>{props.user ? <i onClick={() => save(props.user.id)} /> : null}</>; }",
        ),
        // A chain: no `<Switch>`.
        (
            "export function A(props) { return props.a ? <i>{props.a.x}</i> : props.b ? <b>{props.b.y}</b> : null; }",
            "export function A(props) { return <>{props.a ? <i>{props.a.x}</i> : props.b ? <b>{props.b.y}</b> : null}</>; }",
        ),
    ] {
        let diagnostics = check(RULE, source);
        let fixes: Vec<_> = diagnostics[0]
            .suggestions
            .iter()
            .map(|suggestion| suggestion.message.as_str())
            .collect();
        assert_eq!(fixes.len(), 1, "{source}: {fixes:?}");
        assert_eq!(
            fixed_by(RULE, source, &diagnostics[0], 0),
            fragment,
            "{source}"
        );
    }
    // Still `<Show>`: the branches read nothing the condition narrows (a props member's
    // truthiness narrows the member, not the props; a call's result is never narrowed; `s.a.on`
    // may narrow `s.a`, not `s`).
    for (source, show) in [
        (
            "export function A(props) { return props.open && <dialog>{props.children}</dialog>; }",
            "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={props.open}><dialog>{props.children}</dialog></Show>; }",
        ),
        (
            "export function A(props) { return !props.post() ? <p /> : <h2>{props.post().title}</h2>; }",
            "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={!props.post()} fallback={<h2>{props.post().title}</h2>}><p /></Show>; }",
        ),
        (
            "export function A(props) { const s = props.s; return s.a.on ? <i>{s.b}</i> : null; }",
            "import { Show } from \"solid-js\";\nexport function A(props) { const s = props.s; return <Show when={s.a.on}><i>{s.b}</i></Show>; }",
        ),
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(fixed_by(RULE, source, &diagnostics[0], 0), show, "{source}");
    }
    // No fix at all where the condition reads a `const` holding a snapshot of a changing prop
    // as a whole (#149 B3): moved into JSX it reads the same snapshot (`s.a.on` above reads a
    // member again, `"error" in r` the object's keys).
    for source in [
        "export function A(props) { const RootComp = props.root; if (RootComp) return <RootComp />; return null; }",
        "export function A(props) { const e = props.error; return e instanceof Error ? <i>{e.message}</i> : <b />; }",
        "export function A(props) { const v = props.v; return v !== undefined ? <i>{props.w}</i> : <b>{undefined}</b>; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

#[test]
fn an_early_return_without_a_fix() {
    for source in [
        // Something runs between the guard and the final return.
        "export function A(props) { if (props.a) return <i />; track(); return <b />; }",
        // An `else`, more than the return in it, two early returns, a nested return.
        "export function A(props) { if (props.a) return <i />; else log(); return <b />; }",
        "export function A(props) { if (props.a) { log(); return <i />; } return <b />; }",
        "export function A(props) { if (props.a) return <i />; if (props.b) return <u />; return <b />; }",
        "export function A(props) { for (const x of props.xs) { if (x) return <i />; } return <b />; }",
    ] {
        let diagnostics = check(RULE, source);
        assert!(!diagnostics.is_empty(), "{source}");
        assert!(
            diagnostics
                .iter()
                .all(|diagnostic| diagnostic.suggestions.is_empty()),
            "{source}"
        );
    }
}

/// A condition whose value never changes decides the branch once and for all: a runtime oracle
/// flipping every reactive source saw the same DOM as the condition moved into JSX.
#[test]
fn conditions_that_never_change_not_reported() {
    for source in [
        "export function A() { if (typeof window === 'undefined') return null; return <i />; }",
        "import { isServer } from '@solidjs/web';\nexport function A() { if (isServer) { return <b />; } return <i />; }",
        "export const SSR = typeof document === 'undefined';\nexport function A() { if (SSR) return null; return <i />; }",
        "export function A() { const flag = true; if (!flag) return null; return <i />; }",
        "export const DEBUG = false;\nexport function A() { if (DEBUG) { if (DEBUG === undefined) return <b />; } return <i />; }",
        "export function A() { const flag = true; return flag ? <b /> : <i />; }",
        "export function A() { return typeof window !== 'undefined' && <i />; }",
    ] {
        assert_none(RULE, source);
    }
}

/// Reported only where a condition deciding the return is proven able to change: a props
/// member (the props premise), a snapshot of a source that changes, a local the props pattern
/// binds, a signal whose setter is used; through operators, calls and members evaluated
/// whenever the condition is.
#[test]
fn conditions_that_may_change_stay_reported() {
    let signal = "import { createSignal } from 'solid-js';\nconst [s, set] = createSignal(1);\nexport const bump = () => set(2);\n";
    for source in [
        // A snapshot of a prop, a local the props pattern binds.
        "export function A(props) { const on = props.on; if (!on) return null; return <i />; }",
        "export function A({ on }) { if (!on) return null; return <i />; }",
        "export function A({ on = false }) { if (!on) return null; return <i />; }",
        // A top-level pattern of the props object (sierpinski's `let { x, y, s } = props`).
        "export function A(props) { const { on } = props; if (!on) return null; return <i />; }",
        "export function A(props: { s: number }) { let { s } = props; if (s <= 1) return null; return <i />; }",
        "import { merge } from 'solid-js';\nexport function A(props) { const p = merge({ on: true }, props); const { on } = p; if (!on) return null; return <i />; }",
        // A `const` holding an operator over reactive reads (audit 3, FN-CRO1).
        "export function A(props) { const ok = props.user === 1; if (ok) return null; return <b>x</b>; }",
        "export function A(props) { const ok = !props.user; if (ok) return null; return <b>x</b>; }",
        "export function A(props) { const big = props.n > 1; return big ? <i /> : <b />; }",
        &format!(
            "{signal}export function A() {{ const ok = s() === 1; if (ok) return null; return <b>x</b>; }}"
        ),
        &format!("{signal}export function A() {{ if (s() > 1) return null; return <b>x</b>; }}"),
        // A call reading a prop, a member of a prop, a prop called.
        "export function A(props) { if (!isValid(props.value)) return null; return <i />; }",
        "export function A(props) { if (props.items.length === 0) return null; return <i />; }",
        "export function A(props) { if (props.when()) return null; return <i />; }",
        "export function A(props) { if (props.user?.name) return null; return <i />; }",
        // A static test inside a dynamic one; a loop or a `switch` over a prop.
        "export const DEBUG = true;\nexport function A(props) { if (props.a) { if (DEBUG) return <b />; } return <i />; }",
        "export function A(props) { for (const x of props.xs) { if (x) return <b />; } return <i />; }",
        "export function A(props) { switch (props.kind) { case 1: return <b />; } return <i />; }",
        "export function A(props) { while (props.more) { return <b />; } return <i />; }",
        // The constants select the side that reads the prop.
        "export function A(props) { const flag = true; return flag && props.a ? <b /> : <i />; }",
        "export function A(props) { if (false || props.a) return null; return <i />; }",
        // Through an assignment's value, a sequence, a template.
        "export function A(props) { let x; if ((x = props.v)) return <i />; return <b />; }",
        "export function A(props) { if (`${props.v}`) return <i />; return <b />; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// Audit 3, item 8 (L3): a condition nothing shows can change is unknown, and the rule is
/// silent there (it may hold a value that never changes: `matchMedia`, `localStorage`, a
/// module `let`, an imported context or flag, a global, `Math.random()`).
#[test]
fn conditions_not_proven_to_change_not_reported() {
    for source in [
        "export function A() { const dark = window.matchMedia('(prefers-color-scheme: dark)').matches; if (dark) return null; return <i />; }",
        "export function A() { if (localStorage.getItem('k')) return null; return <i />; }",
        "let count = 0;\nexport function A() { count++; if (count > 1) return null; return <i />; }",
        "import { useContext } from 'solid-js';\nimport { RouterCtx } from './router';\nexport function A() { if (useContext(RouterCtx).isServer) return null; return <i />; }",
        "import { enabled } from './flags';\nexport function A() { if (!enabled) return null; return <i />; }",
        "import { CFG } from '#c';\nexport function A() { if (CFG.debug) return null; return <i />; }",
        "export function A() { if (condition) return null; return <i />; }",
        "export function A() { return Math.random() > 0.5 ? <i /> : <b />; }",
        "export function A() { if (untrack(() => on())) return null; return <i />; }",
        "export function A() { let flag = true; if (!flag) return null; return <i />; }",
        // A signal nothing writes never notifies.
        "import { createSignal } from 'solid-js';\nconst [s] = createSignal(1);\nexport function A() { if (s() > 1) return null; return <i />; }",
        // Constants deciding, a loop over constants, a `switch` on a constant, a `try`.
        "export const DEBUG = true;\nexport function A() { for (const x of [1]) { if (DEBUG) return <b>{x}</b>; } return <i />; }",
        "export const MODE = 1;\nexport function A() { switch (MODE) { case 1: return <b />; } return <i />; }",
        "export function A() { try { return <b>{run()}</b>; } catch { return <i />; } }",
        // A prop read only where an unknown operand lets it run.
        "export function A(props) { if (window.x && props.a) return null; return <i />; }",
        "export function A(props) { return window.x ? (props.a ? <b /> : <i />) : <u />; }",
        "export function A(props) { if (window.x?.[props.k]) return null; return <i />; }",
        // A branch the constants never take: its return never runs.
        "export const DEBUG = false;\nexport function A(props) { if (props.a) { if (DEBUG) return <b />; } return <i />; }",
        // A truthiness the constants settle, whatever the prop.
        "export function A(props) { if (props.a ? 1 : 2) return null; return <i />; }",
        // A local of a pattern written later, a key `omit` hides, a pattern of something else.
        "export function A(props) { let { s } = props; s = 2; if (s <= 1) return null; return <i />; }",
        "import { omit } from 'solid-js';\nexport function A(props) { const rest = omit(props, 'on'); const { on } = rest; if (!on) return null; return <i />; }",
        "export function A(props) { const { on } = window.cfg; if (!on) return null; return <i />; }",
        // A function only ever called with primitives: its props hold what the call wrote.
        "function Card(props) { if (!props.x) return null; return <b>{props.x}</b>; }\nexport const c = Card({ x: 1 });",
    ] {
        assert_none(RULE, source);
    }
}

/// Audit 3, item 8: the final return is the first one at the top of the body; what follows it
/// never runs, a return there included.
#[test]
fn a_final_return_followed_by_dead_code() {
    for source in [
        "export function A(props) { return <i>{props.a}</i>; console.log('never'); }",
        "export function A(props) { return <i>{props.a}</i>; if (props.b) return <b />; }",
        "export function A(props) { return <i>{props.a}</i>; function helper() { if (props.b) return 1; return 2; } }",
    ] {
        assert_none(RULE, source);
    }
    // The final return keeps its own report, an early one before it too.
    let source = "export function A(props) { if (props.b) return <b />; return props.a ? <i /> : <u />; foo(); }";
    assert_eq!(check(RULE, source).len(), 2, "{source}");
}

/// PR #68 review, findings 1 and 2: guards Solid 2.0.4 shows are reactive (the original stays
/// on its first branch after the signal changes, the fragment form switches). A function
/// passed on from a literal can be given a getter; a spread copies a conversion method; a
/// constant object may hold one; `typeof` of a global nobody's host defines runs its accessor.
/// No fact proves these change (the getters are user code): unknown, so not reported (audit 3,
/// item 8). They stay out of what the rule takes for constant either way.
#[test]
fn guards_that_run_user_code_are_unknown() {
    let prelude =
        "import { createSignal } from 'solid-js';\nconst [s, set] = createSignal(true);\n";
    for body in [
        "const o = { f() {} };\nconst alias = o.f;\nObject.defineProperty(alias, 'x', { get: s });\nexport function App() { if (o.f.x) return <div>A</div>; return <div>B</div>; }",
        "const o = Object.freeze({ f() {} });\nconst alias = o.f;\nObject.defineProperty(alias, 'x', { get: s });\nexport function App() { if (o.f.x) return <div>A</div>; return <div>B</div>; }",
        "const o = [function () {}];\nconst alias = o[0];\nObject.defineProperty(alias, 'x', { get: s });\nexport function App() { if (o[0].x) return <div>A</div>; return <div>B</div>; }",
        "export function App() { if (String({ ...{ toString: () => (s() ? 'yes' : '') } })) return <div>A</div>; return <div>B</div>; }",
        "export function App() { if (String({ __proto__: { toString: () => (s() ? 'yes' : '') } })) return <div>A</div>; return <div>B</div>; }",
        "export function App() { if (Boolean({ ...{ get x() { return s(); } } })) return <div>A</div>; return <div>B</div>; }",
        "const hook = { toString: () => (s() ? 'yes' : '') };\nexport function App() { if (`${hook}`) return <div>A</div>; return <div>B</div>; }",
        "Object.defineProperty(globalThis, 'PR68Global', { get: s, configurable: true });\nexport function App() { if (typeof PR68Global === 'boolean') return <div>A</div>; return <div>B</div>; }",
    ] {
        let source = format!("{prelude}{body}");
        assert_none(RULE, &source);
    }
    // The closed forms beside them stay silent.
    for body in [
        "const o = { on: true, f() {} };\nexport function App() { if (o.on) return <div>A</div>; return <div>B</div>; }",
        "const o = { on: true, f() {} };\nexport function App() { if (o.f.x) return <div>A</div>; return <div>B</div>; }",
        "export function App() { if (String({ a: 1 })) return <div>A</div>; return <div>B</div>; }",
    ] {
        let source = format!("{prelude}{body}");
        assert_none(RULE, &source);
    }
}

/// #104: the build's environment is one value per build (the bundler replaces
/// `import.meta.env.NAME`), so a return it decides is decided once and for all: Solid 2.0.4
/// renders the same DOM with the condition in JSX (`solid_equiv`'s probe, both builds).
#[test]
fn the_build_environment_never_changes() {
    for source in [
        // codeimage `UmamiScript.tsx`.
        "export function Umami() {\n  const id = import.meta.env.VITE_ID;\n  if (!id) return null;\n  return <script data-id={id} />;\n}",
        "export function A() { if (!import.meta.env.VITE_ID) return null; return <i />; }",
        "export function A() { if (import.meta.env.SSR) return null; return <i />; }",
        "export function A() { if (import.meta.env.DEV && !import.meta.env.PROD) return <b />; return <i />; }",
        "export function A() { if (import.meta.env.MODE === 'test') return <b />; return <i />; }",
        "export function A() { if (import.meta.env.VITE_X == null) return <b />; return <i />; }",
        "export function A() { return import.meta.env.DEV ? <b /> : <i />; }",
        "export function A() { return (import.meta.env.MODE as string) !== 'x' && <i />; }",
        "const mode = import.meta.env.MODE;\nconst DEBUG = true;\nexport function A() { if (DEBUG || mode === 'dev') return <b />; return <i />; }",
    ] {
        assert_none(RULE, source);
    }
    // Not the build's environment: unknown, so silent too (audit 3, item 8).
    for source in [
        "export function A() { if (import.meta.url) return null; return <i />; }",
        "export function A() { if (import.meta.hot) return null; return <i />; }",
        "export function A() { if (import.meta.env) return null; return <i />; }",
        "export function A() { if (import.meta.env.VITE_X.length) return null; return <i />; }",
        "export function A() { if (import.meta.env?.VITE_X) return null; return <i />; }",
        "export function A() { if (import.meta.env['VITE_X']) return null; return <i />; }",
        "export function A() { let id = import.meta.env.VITE_ID; if (!id) return null; return <i />; }",
        "export function A() { if (import.meta.env.VITE_N > 1) return <b />; return <i />; }",
        // The prop is read only in the builds where the environment's value lets it run.
        "export function A(props) { if (import.meta.env.DEV && props.debug) return <b />; return <i />; }",
    ] {
        assert_none(RULE, source);
    }
    // A reactive part beside it, read whatever the build.
    let source = "export function A(props) { if (props.debug && import.meta.env.DEV) return <b />; return <i />; }";
    assert_eq!(check(RULE, source).len(), 1, "{source}");
}

/// #104: a function that is an object literal's property under a lowercase key is named like a
/// helper, not a component (as a lowercase declarator is): codeimage `sections.tsx` calls such
/// a `control` inside a JSX child, which re-runs it on every change it reads.
#[test]
fn lowercase_object_properties_are_not_components() {
    for source in [
        "export const RELEASES = [{ id: 'a', where: null }, { id: 'b', where: 'x' }];\nexport const rows = RELEASES.map((h) => ({\n  control: () => {\n    if (h.where === null) return;\n    return <button>{h.id}</button>;\n  },\n}));\nexport function Row(props) { return <div>{props.row.control()}</div>; }",
        // The same with a store row: the call in the JSX child re-runs on its writes, so the
        // original switches branches as `<Show>` would (Solid 2.0.4).
        "import { createStore } from 'solid-js';\nconst [releases] = createStore([{ id: 'a', where: null }]);\nexport const rows = [0].map((i) => ({ control: () => { const h = releases[i]; if (h.where === null) return; return <button>{h.id}</button>; } }));",
        "const view = { render: function () { if (!a) return <i />; return <b />; }, 'body': () => (a ? <i /> : <b />) };",
    ] {
        assert_none(RULE, source);
    }
    // A PascalCase key (`<ui.Card />`), a named function expression with a PascalCase name, a
    // computed key: still components.
    for source in [
        // (A value not proven constant: `title='x'` at its only tag is a constant, audit 3 FP-4.)
        "export const ui = { Card: (props) => { if (!props.title) return null; return <b>{props.title}</b>; } };\nexport const App = (p) => <ui.Card title={p.title} />;",
        "export const ui = { card: function Card(props) { if (!props.title) return null; return <b />; } };",
        "export const ui = { [name]: (props) => { if (!props.title) return null; return <b />; } };",
        // Passed to a call, or a key naming a component: code that renders it may get it
        // (TanStack Router's `createFileRoute(…)({ errorComponent })`).
        "export const Route = createFileRoute('/a')({ errorComponent: (props) => { if (props.error.message === 'x') return <Login />; return <b />; } });",
        "export const options = { pendingComponent: (props) => { if (!props.title) return null; return <b />; } };",
        "export const options = { component: (props) => { if (!props.title) return null; return <b />; } };",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// #109 (`solid_semantic::calls::FunctionUse`): a lowercase key a member tag or a `<Dynamic
/// component>` renders is a component, run once. Rows and calls keep the shape rule (opus-pr116
/// B1e, B2a): a `<For>` row and a call in setup code run once, untracked, so their early return
/// never re-evaluates.
#[test]
fn rendered_lowercase_keys_and_untracked_runs() {
    for source in [
        "const rows = { item: (props) => { if (!props.label) return null; return <li>{props.label}</li>; } };\nexport function List(props) { return <ul><rows.item label={props.label} /></ul>; }",
        "import { Dynamic } from '@solidjs/web';\nconst icons = { close: (props) => { if (!props.size) return null; return <svg width={props.size} />; } };\nexport function Button(props) { return <Dynamic component={icons.close} size={props.size} />; }",
        // B1e: a `<For>` row.
        "import { For } from 'solid-js';\nconst Row = (item) => { if (!item.ok) return <li>OLD</li>; return <li>{item.label}</li>; };\nexport const App = (props) => <ul><For each={props.items}>{Row}</For></ul>;",
        // B2a: called once in setup code with a primitive argument.
        "import { createSignal } from 'solid-js';\nconst [user, setUser] = createSignal('OLD');\nexport const reset = () => setUser('NEW');\nexport function Card({ title }) { if (user() === 'OLD') return <h1>OLD</h1>; return <h1>{title}</h1>; }\nexport function App() { const c = Card({ title: 'NEW' }); return <div>{c}</div>; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// Audit 3, item 8 (FP-CRO1 to FP-CRO3): three narrowings #126 missed, where the `<Show>` or
/// `<Switch>` fix failed `tsc --strict` (TS18048, TS18047, TS2339). The fragment alone.
#[test]
fn narrowings_the_show_fix_would_lose() {
    for source in [
        // A later `<Match when>` reads what an earlier test narrowed.
        "type U = { admin: boolean };\nexport function T2(props: { user?: U }) { return !props.user ? <i>login</i> : props.user.admin ? <b>admin</b> : <u>user</u>; }",
        // A destructured discriminated union: the test reads `kind`, the branch `payload`.
        "type A = { kind: 'a'; payload: { x: string } } | { kind: 'b'; payload: null };\nexport function T4(props: { action: A; off?: boolean }) {\n  const { kind, payload } = props.action;\n  if (props.off || kind !== 'a') return null;\n  return <b>{payload.x}</b>;\n}",
        "type A = { kind: 'a'; payload: { x: string } } | { kind: 'b'; payload: null };\nexport function T5({ kind, payload }: A) { return kind === 'a' ? <b>{payload.x}</b> : null; }",
        // Props told apart by a prop's truthiness: a union type.
        "type R = { ok: true; value: string } | { ok: false; error: string };\nexport function T1(props: R) { return props.ok ? <b>{props.value}</b> : <i>{props.error}</i>; }",
        // A type that may be a union: imported, generic, or an arrow's contextual type.
        "import type { R } from './r';\nexport function T1(props: R) { return props.ok ? <b>{props.value}</b> : <i />; }",
        "import type { ParentProps } from 'solid-js';\nexport function T1(props: ParentProps<{ ok: boolean; value: string }>) { return props.ok ? <b>{props.value}</b> : <i />; }",
        "import type { Component } from 'solid-js';\nexport const T1: Component<{ ok: boolean; value: string }> = (props) => { return props.ok ? <b>{props.value}</b> : <i />; };",
        "type R = { ok: true; value: string } | { ok: false };\ntype P = R;\nexport function T1(props: P) { return props.ok ? <b>{props.value}</b> : <i />; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        let fixes: Vec<_> = diagnostics[0]
            .suggestions
            .iter()
            .map(|suggestion| suggestion.message.as_str())
            .collect();
        assert!(
            fixes.iter().all(|fix| fix.contains("fragment")),
            "{source}: {fixes:?}"
        );
    }
    // A props type proven not a union keeps `<Show>`: a type literal, an interface, a type
    // alias of one (exported too), an intersection of these; a `function` with no type in a
    // TypeScript file (no contextual type).
    for source in [
        "export function T(props: { ok: boolean; value: string }) { return props.ok ? <b>{props.value}</b> : <i />; }",
        "interface P { ok: boolean; value: string }\nexport function T(props: P) { return props.ok ? <b>{props.value}</b> : <i />; }",
        "type P = { ok: boolean; value: string };\nexport function T(props: P) { return props.ok ? <b>{props.value}</b> : <i />; }",
        "export type P = { ok: boolean } & Q;\ninterface Q { value: string }\nexport const T = (props: P) => { return props.ok ? <b>{props.value}</b> : <i />; };",
        "export function T(props) { return props.ok ? <b>{props.value}</b> : <i />; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert_eq!(diagnostics[0].suggestions.len(), 2, "{source}");
        assert!(
            diagnostics[0].suggestions[0].message.contains("<Show>"),
            "{source}"
        );
    }
    // A chain whose later tests read nothing an earlier one narrowed keeps `<Switch>`.
    let source = "export function S(props: { a: boolean; b: boolean }) { return props.a ? <i /> : props.b ? <b /> : <u />; }";
    let diagnostics = check(RULE, source);
    assert!(
        diagnostics[0].suggestions[0].message.contains("<Switch>"),
        "{source}"
    );
}

/// #161 review B1: a truthiness settled whatever the unknown part holds: a constant on either
/// side of `&&`/`||`, a literal that is always truthy, `typeof`. Solid 2.0.4 (`solid_equiv`)
/// shows no difference: the branch can never change.
#[test]
fn a_truthiness_settled_whatever_the_rest_holds_not_reported() {
    let signal = "import { createSignal } from 'solid-js';\nconst [s, set] = createSignal(1);\nexport const bump = () => set(2);\n";
    for body in [
        "const SHOW_DEBUG = false;\nexport function Panel(props) { if (props.debug && SHOW_DEBUG) return <pre>debug</pre>; return <div>panel</div>; }",
        "const FORCE_SPINNER = true;\nexport function Loader(props) { if (props.loading || FORCE_SPINNER) return <i>spinner</i>; return <div>content</div>; }",
        "const FORCE_SPINNER = true;\nexport function Final(props) { return props.loading || FORCE_SPINNER ? <i>spinner</i> : <div>content</div>; }",
        "export function A() { if ([s()]) return <i />; return <b />; }",
        "export function A() { if ({ v: s() }) return <i />; return <b />; }",
        "export function A() { if (`${s()}x`) return <i />; return <b />; }",
        "export function A() { if (typeof s()) return <i />; return <b />; }",
        "export function A() { return [s()] && <i />; }",
        "export function A(props) { if (!(props.a || [])) return <i />; return <b />; }",
        "export function A(props) { if (props.a ? true : 'yes') return <i />; return <b />; }",
    ] {
        let source = format!("{signal}{body}");
        assert_none(RULE, &source);
    }
    // Not settled: the changing side decides.
    for body in [
        "const ON = true;\nexport function A(props) { if (props.debug && ON) return <i />; return <b />; }",
        "const OFF = false;\nexport function A(props) { if (props.debug || OFF) return <i />; return <b />; }",
        "export function A() { if (`${s()}`) return <i />; return <b />; }",
    ] {
        let source = format!("{signal}{body}");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #161 review S3: returns never decided by what the condition reads: a finalizer that
/// returns overrides the block's return; a `do … while` body's first pass runs whatever the
/// test; `default` alone runs whatever the discriminant; a loop over a literal runs as many
/// times; a return after an `if`/`else` that always returns is dead.
#[test]
fn returns_the_condition_does_not_decide_not_reported() {
    // `set(0)` flips the truthiness: `set(2)` would not (`Calls::range`, #207).
    let signal = "import { createSignal } from 'solid-js';\nconst [s, set] = createSignal(1);\nexport const bump = () => set(0);\n";
    for body in [
        "export function A(props) { try { if (props.on) return <i />; } finally { return <b>fin</b>; } }",
        "export function A(props) { do { return <i>yes</i>; } while (props.on); }",
        "export function A() { switch (s()) { default: return <i />; } }",
        "export function A() { for (const _ of [s()]) return <i />; return <b />; }",
        "export function A() { if (true) { return <i />; } else { return <b />; } return s() ? <u /> : <p />; }",
    ] {
        let source = format!("{signal}{body}");
        assert_none(RULE, &source);
    }
    // The returns before a dead final return keep their reports; a dead one has none.
    let source = format!(
        "{signal}export function A() {{ if (s()) return <a />; else return <b />; return s() ? <u /> : <p />; }}"
    );
    let diagnostics = check(RULE, &source);
    assert_eq!(
        spans(&source, &diagnostics),
        ["return <a />;", "return <b />;"]
    );
    // A finalizer that does not return, a `do … while` test deciding a later pass's return.
    for body in [
        "export function A(props) { try { if (props.on) return <i />; } finally { log(); } return <b />; }",
        "export function A(props) { let n = 0; do { if (props.on) return <i />; n++; } while (n < 2); return <b />; }",
        "export function A() { switch (s()) { case 1: return <i />; default: return <b />; } }",
    ] {
        let source = format!("{signal}{body}");
        assert!(!check(RULE, &source).is_empty(), "{source}");
    }
}

/// #161 review S4: a function used only as the rows of a `const` list of constants is handed
/// those items, no props' getters: its early return is never stale (Solid 2.0.4,
/// `solid_equiv`: no difference). Per-prop constancy's row sites (#159), `<For>` too.
#[test]
fn rows_of_a_constant_list_not_reported() {
    for source in [
        "const ROWS = [{ hidden: true, n: 1 }, { hidden: false, n: 2 }];\nfunction Row(props) { if (props.hidden) return null; return <li>{props.n}</li>; }\nexport const App = () => <ul>{ROWS.map(Row)}</ul>;",
        "import { For } from 'solid-js';\nconst ROWS = [{ hidden: true, n: 1 }];\nfunction Row(item) { if (item.hidden) return null; return <li>{item.n}</li>; }\nexport const App = () => <ul><For each={ROWS}>{Row}</For></ul>;",
    ] {
        assert_none(RULE, source);
    }
    // A list that may change or hold a proxy, a row also rendered or exported: reported.
    for source in [
        "import { createSignal } from 'solid-js';\nconst [items, set] = createSignal([{ hidden: true }]);\nexport const reset = () => set([]);\nfunction Row(props) { if (props.hidden) return null; return <li />; }\nexport const App = () => <ul>{items().map(Row)}</ul>;",
        "import { createStore } from 'solid-js';\nconst [store, set] = createStore({ a: { hidden: true } });\nexport const write = () => set('a', 'hidden', false);\nconst first = store.a;\nfunction Row(props) { if (props.hidden) return null; return <li />; }\nexport const App = () => <ul>{[first].map(Row)}</ul>;",
        "const ROWS = [{ hidden: true }];\nexport function Row(props) { if (props.hidden) return null; return <li />; }\nexport const App = () => <ul>{ROWS.map(Row)}</ul>;",
        "const ROWS = [{ hidden: true }];\nfunction Row(props) { if (props.hidden) return null; return <li />; }\nexport const App = (props) => <ul>{ROWS.map(Row)}<Row hidden={props.h} /></ul>;",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// #161 review S7: `untrack(fn)` runs `fn` whenever the test runs, read once there: as stale
/// as the read itself (base reported these; Solid 2.0.4 shows them stale).
#[test]
fn untracked_reads_of_changing_sources_stay_reported() {
    for source in [
        "import { createSignal, untrack } from 'solid-js';\nconst [s, set] = createSignal(false);\nexport const flip = () => set(true);\nexport function A() { if (untrack(s)) return <i />; return <b />; }",
        "import { untrack } from 'solid-js';\nexport function A(props) { if (untrack(() => props.x)) return <i />; return <b />; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// Research 2.2: `untrack(a)` reads `a` directly, so a source not shown to change
/// (`Changes::NotShown`) and one proven never to (`Changes::Never`) both only silence that read
/// (`main`'s answer); a read beside it that changes keeps the report.
#[test]
fn untrack_of_an_accessor_is_silenced_only_as_its_own_read() {
    let page = |declaration: &str, test: &str| {
        format!(
            "import {{ createSignal, createOptimistic, untrack }} from 'solid-js';\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);\n{declaration}\nexport function A() {{ if ({test}) return <i />; return <b />; }}"
        )
    };
    let shown = "const [a, setA] = createSignal(false);\nsetTimeout(() => setA(true));";
    let quiet = [
        "const [a] = createSignal(false);",
        "const [a, setA] = createSignal(false);",
        "const [a] = createOptimistic(false);",
        "const [a] = createSignal(() => false);",
    ];
    let source = page(shown, "untrack(a)");
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    for declaration in quiet {
        assert_none(RULE, &page(declaration, "untrack(a)"));
        for test in ["untrack(a) + b()", "b() || untrack(a)"] {
            let source = page(declaration, test);
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
}

/// #161 review B2, B3, S1: three more narrowings a `<Show>` fix would lose (tsc 6.0.3 with Solid
/// 2.0.4's types: TS18048, TS2339): through a `const` alias of the condition (TS 4.4's
/// aliased conditions, a readonly prop); through a default parameter of a union type; through
/// a `this is` method guard. The fragment alone.
#[test]
fn more_narrowings_the_show_fix_would_lose() {
    for source in [
        "export function Profile(props: Readonly<{ user?: { name: string } }>) {\n  const none = !props.user;\n  return none ? <b>none</b> : <i>{props.user.name}</i>;\n}",
        "export function Profile(props: Readonly<{ user?: { name: string } }>) {\n  const none = !props.user;\n  if (none) return <b>none</b>;\n  return <i>{props.user.name}</i>;\n}",
        "export function V(props: { readonly value: string | number }) {\n  const str = typeof props.value === 'string';\n  return str ? <b>{props.value.toUpperCase()}</b> : <i>{props.value.toFixed(1)}</i>;\n}",
        "interface P { readonly user?: { admin: boolean } }\nexport function U(props: P) {\n  const ok = !!props.user;\n  return ok && <i>{props.user.admin ? 'a' : 'b'}</i>;\n}",
        // An alias of an alias, beside a prop that decides.
        "export function Profile(props: Readonly<{ on?: boolean; user?: { name: string } }>) {\n  const has = !!props.user;\n  const none = !has;\n  return props.on || none ? <b>none</b> : <i>{props.user.name}</i>;\n}",
        "type Result = { ok: true; value: string } | { ok: false; error: string };\nconst DEFAULT: Result = { ok: false, error: 'none' };\nexport function Outcome(props = DEFAULT) {\n  return props.ok ? <b>{props.value}</b> : <i>{props.error}</i>;\n}",
        "class Circle { r = 1; isCircle(): this is Circle { return true; } }\nclass Square { s = 1; isCircle(): this is Circle { return false; } }\nexport function Shape(props: { shape: Circle | Square }) {\n  return props.shape.isCircle() ? <i>{props.shape.r}</i> : <b>x</b>;\n}",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        let fixes: Vec<&str> = diagnostics[0]
            .suggestions
            .iter()
            .map(|suggestion| suggestion.message.as_str())
            .collect();
        assert!(
            fixes.iter().all(|fix| fix.contains("fragment")),
            "{source}: {fixes:?}"
        );
    }
    // #149 B3: an alias holding a snapshot of a changing prop is reported with no fix (moved
    // into JSX it reads the same snapshot); an alias the evidence does not rest on (Solid's
    // `isServer`) keeps `<Show>` where the branches read nothing.
    let source = "export function A(props: { on: boolean }) { const on = props.on; if (!on) return null; return <i />; }";
    let diagnostics = check(RULE, source);
    assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    let source = "import { isServer } from 'solid-js';\nexport function A(props: { off?: boolean }) { const client = !isServer; if (props.off || !client) return null; return <i />; }";
    let diagnostics = check(RULE, source);
    assert!(
        diagnostics[0].suggestions[0].message.contains("<Show>"),
        "{source}"
    );
}

/// #161 review S6: what the narrowing compares costs what the tests and branches read, not
/// their product (the work meter counts each step: one test reading `n` members of the props,
/// one branch reading `n` others).
#[test]
fn the_narrowing_check_is_linear() {
    let source = |n: usize| {
        let reads = |prefix: &str| {
            (0..n)
                .map(|i| format!("props.{prefix}{i}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "export function A(props) {{ return f({}) ? <i>{{g({})}}</i> : null; }}",
            reads("a"),
            reads("b")
        )
    };
    support::scaling::assert_linear("narrowed_in, n tested and n read", 256, source, |source| {
        check(RULE, source).len()
    });
}

/// #149 (audit 3, FN-CRO1): a `const` the component's run initializes decides its return as its
/// initializer would, written in place: holding a choice made from a prop or a signal (`const
/// ok = !props.user`), it holds a snapshot, as `const on = props.on` does, and is reported.
/// These were all silent. The report has no fix (#149 B3): moved into JSX, `ok` reads the same
/// snapshot.
#[test]
fn a_const_holding_a_choice_is_a_snapshot() {
    let prelude = "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(0);\nexport const bump = () => setS(1);\n";
    for body in [
        "export function V2(props) { const ok = props.user === 1; if (ok) return null; return <b>x</b>; }",
        "export function V3(props) { const ok = !props.user; if (ok) return null; return <b>x</b>; }",
        "export function V5() { const ok = s() === 1; if (ok) return null; return <b>x</b>; }",
        "export function V9(props) { const big = props.n > 1; return big ? <i /> : <b />; }",
        "export function V10(props) { const ok = props.a !== undefined && props.b === 2; if (!ok) return null; return <b>x</b>; }",
        "export function V11(props) { const kind = props.wide ? 'wide' : 'narrow'; if (kind === 'wide') return <i />; return <b />; }",
        "export function V12(props) { const kind = props.wide ? 'ab' : 'c'; if (kind.length > 1) return <i />; return <b />; }",
        // Through another `const` of the component.
        "export function V14(props) { const u = props.user; const ok = u !== undefined; if (!ok) return null; return <b>x</b>; }",
    ] {
        let source = format!("{prelude}{body}");
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    // Chosen by what never changes: still silent.
    for body in [
        "const PICK = typeof window === 'undefined' ? 'server' : 'client';\nexport function A() { if (PICK === 'server') return null; return <b>x</b>; }",
        "import { isServer } from '@solidjs/web';\nexport function A() { const on = isServer ? 1 : 2; if (on === 1) return null; return <b>x</b>; }",
        "const DEBUG = false;\nexport function A() { const on = !DEBUG; if (on) return null; return <b>x</b>; }",
    ] {
        let source = format!("{prelude}{body}");
        assert_none(RULE, &source);
    }
}

/// #149 B1 (review of #157): a `const` the component initializes is decided exactly as its
/// initializer written in place: by the evaluation fact (a Solid namespace member, closed data
/// nothing writes), the props premise (a prop constant at every render site), the context
/// premise, the build's environment. Each of these was silent before #157, which reported them;
/// each inline form is silent.
#[test]
fn a_const_decides_as_its_initializer_written_in_place() {
    for source in [
        // A Solid namespace member.
        "import * as Web from '@solidjs/web';\nexport function C() { const ssr = Web.isServer === true; if (ssr) return null; return <b />; }",
        "import * as Web from '@solidjs/web';\nexport function B() { if (Web.isServer) return null; return <b />; }",
        // Closed data nothing writes.
        "const CONFIG = { theme: 'dark', n: 2 };\nexport function P3() { const dark = CONFIG.theme === 'dark'; if (dark) return <b />; return <i />; }",
        "const CONFIG = { theme: 'dark', n: 2 };\nexport function P4() { const big = CONFIG.n > 1; if (big) return <b />; return <i />; }",
        "const CONFIG = { theme: 'dark', n: 2 };\nexport function P5() { if (CONFIG.n > 1) return <b />; return <i />; }",
        "const CONFIG = { theme: 'dark', n: 2 };\nexport function P9() { const c = CONFIG.n > 1 ? 'x' : 'y'; if (c === 'x') return <b />; return <i />; }",
        // A prop constant at every render site.
        "function Avatar(props) { const missing = !props.user; if (missing) return null; return <img alt={props.user} />; }\nfunction AvatarDirect(props) { if (!props.user) return null; return <img alt={props.user} />; }\nfunction Card(props) { const big = props.size > 2; if (big) return <b />; return <i />; }\nfunction CardDirect(props) { if (props.size > 2) return <b />; return <i />; }\nexport function App() { return <><Avatar user=\"ann\" /><AvatarDirect user=\"ann\" /><Card size={3} /><Card size={1} /><CardDirect size={3} /></>; }",
        // A context value constant at every provider and the default.
        "import { createContext, useContext } from 'solid-js';\nconst Ctx = createContext({ mode: 'a' });\nfunction P7() { const ctx = useContext(Ctx); const isA = ctx.mode === 'a'; if (isA) return <b />; return <i />; }\nfunction P8() { const ctx = useContext(Ctx); if (ctx.mode === 'a') return <b />; return <i />; }\nexport function App2() { return <Ctx value={{ mode: 'a' }}><P7 /><P8 /></Ctx>; }",
        // The build's environment, through two `const`s.
        "export function E() { const mode = import.meta.env.MODE; const dev = mode === 'development'; if (!dev) return null; return <b />; }",
    ] {
        assert_none(RULE, source);
    }
}

/// #149 B2 (review of #157): a `const` declared outside the component (the module, an enclosing
/// function) is initialized before the component runs and never written: whatever it was read
/// from, it holds one value for the component's whole life, and its fix would read that same
/// value. Not reported, whether the constants know it as a choice (`Settled::Fixed`) or not
/// (a snapshot, S1): runtime `opus-module-choice` saw no difference.
#[test]
fn a_const_declared_outside_the_component_never_changes_during_it() {
    for source in [
        "const PICK = window.innerWidth > 600;\nexport function V13() { if (PICK) return null; return <b>x</b>; }",
        "const isMac = navigator.platform === 'MacIntel';\nexport function Kbd() { if (isMac) return <kbd>Cmd</kbd>; return <kbd>Ctrl</kbd>; }",
        "const plat = navigator.platform;\nexport function Kbd() { if (plat === 'MacIntel') return <kbd>Cmd</kbd>; return <kbd>Ctrl</kbd>; }",
        "const dev = process.env.NODE_ENV !== 'production';\nexport function Debug() { if (!dev) return null; return <pre>debug</pre>; }",
        "const flag = globalThis.__FLAG__ === true;\nexport function A5() { if (!flag) return null; return <b />; }",
        "const testMode = import.meta.env.MODE === 'test' || process.env.VITEST === 'true';\nexport function A6() { if (testMode) return null; return <b />; }",
        "import { LEGACY } from './flags.js';\nconst legacyOff = !LEGACY;\nexport function G3() { if (legacyOff) return null; return <b />; }",
        "const debug = new URL(location.href).searchParams.get('debug') === '1';\nexport function H3() { if (debug) return <pre>debug</pre>; return null; }",
        "import { createSignal } from 'solid-js';\nconst [mode] = createSignal('dark');\nconst darkAtLoad = mode() === 'dark';\nexport function M() { if (darkAtLoad) return <b>dark</b>; return <i>light</i>; }",
        "import { createSignal } from 'solid-js';\nconst [t, setT] = createSignal('OLD');\nexport const write = () => setT('NEW');\nconst PICK = t() === 'OLD';\nexport function Box() { if (PICK) return <s>a</s>; return <u>b</u>; }",
        // An enclosing function's `const`.
        "export function make(options) { const compact = options.size < 2; return function Item() { if (compact) return <i />; return <b />; }; }",
    ] {
        assert_none(RULE, source);
    }
    // A parameter of the component is its own run's: a prop's value read once, reported (with
    // no fix: moved into JSX it reads the same value, #149 B3).
    let source = "export function A({ on }) { if (!on) return null; return <b />; }";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1, "{source}");
    assert!(diagnostics[0].suggestions.is_empty(), "{source}");
}

/// The fix gate's reproduction (`solid_fuzz/fixes`, #149 B3): reported, with no fix.
#[test]
fn the_snapshot_reproduction_is_reported_without_a_fix() {
    let source = include_str!("../../solid_fuzz/fixes/components-return-once-snapshot-const.tsx");
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(diagnostics[0].suggestions.is_empty());
}

/// #149: the `const`s a component initializes are decided once each, in source order, and
/// every test asks a lookup: a chain of n `const`s, each read by a nested `if`, costs linear work.
#[test]
fn aliases_decided_once_cost_linear_work() {
    let chain = |n: usize| {
        let mut source = String::from("export function Gate(props) {\n  const c0 = props.on;\n");
        for index in 1..n {
            source.push_str(&format!("  const c{index} = c{} === {index};\n", index - 1));
        }
        for index in 0..n {
            source.push_str(&format!("  if (c{index}) {{\n"));
        }
        source.push_str("  return <i />;\n");
        for _ in 0..n {
            source.push_str("  }\n");
        }
        source.push_str("  return <b />;\n}\n");
        support::Analyzed::new(
            source,
            solid_kernel::SourceType::tsx(),
            support::dom_options(),
        )
    };
    support::scaling::assert_linear(
        "components-return-once: a chain of consts",
        32,
        chain,
        |a| a.run(RULE),
    ); // Their truthiness too, once each (R1): a chain of `const`s each settled by the one before.
    let settled = |n: usize| {
        let mut source = String::from(
            "const FORCE = true;\nexport function Gate(props) {\n  const c0 = props.on || FORCE;\n",
        );
        for index in 1..n {
            source.push_str(&format!("  const c{index} = !c{};\n", index - 1));
        }
        for index in 0..n {
            source.push_str(&format!("  if (c{index} || props.off) {{\n"));
        }
        source.push_str("  return <i />;\n");
        for _ in 0..n {
            source.push_str("  }\n");
        }
        source.push_str("  return <b />;\n}\n");
        support::Analyzed::new(
            source,
            solid_kernel::SourceType::tsx(),
            support::dom_options(),
        )
    };
    support::scaling::assert_linear("components-return-once: settled consts", 32, settled, |a| {
        a.run(RULE)
    });
}

/// #149 review round 2, R1: a test whose truthiness is settled whatever its unknown parts hold
/// decides nothing (`if (v || FORCE)`), through a `const` of the component too: `settled` reads
/// each `const`'s settled truthiness (`Evidence::truthiness`, once per `const`, in source
/// order). The direct snapshot forms were false reports on #161 already; runtime: `solid_equiv`
/// `settled-alias-*` (no difference).
#[test]
fn a_const_whose_truthiness_is_settled_decides_nothing() {
    let prelude = "const FORCE = true;\n";
    for body in [
        // Through an alias of a snapshot.
        "export function A1(props: { v?: string }) { const v = props.v; const ok = v || FORCE; if (ok) return <b />; return <i />; }",
        "export function A1i(props: { v?: string }) { const v = props.v; if (v || FORCE) return <b />; return <i />; }",
        "export function A2(props: { name: string }) { const n = props.name; const label = `Hi ${n}`; if (!label) return null; return <b>{label}</b>; }",
        "export function A4(props: { v?: string }) { const v = props.v; const off = v && false; if (off) return <b />; return <i />; }",
        "export function A4i(props: { v?: string }) { const v = props.v; if (v && false) return <b />; return <i />; }",
        "export function A5(props: { v?: string }) { const v = props.v; const t = typeof v; if (!t) return null; return <b />; }",
        "export function D6(props: { v?: string }) { const v = props.v; const ok = v || FORCE; return ok && <b />; }",
        "export function D5(props: { v?: string }) { const v = props.v; const label = `Hi ${v}`; return !label ? null : <b />; }",
        // A snapshot itself (false reports on #161).
        "export function S1(props: { v?: string }) { const ok = props.v || FORCE; if (ok) return <b />; return <i />; }",
        "export function S2(props: { name: string }) { const label = `Hi ${props.name}`; if (!label) return null; return <b />; }",
        "export function S3(props: { v?: string }) { const off = props.v && false; if (off) return <b />; return <i />; }",
        "export function S4(props: { v?: string }) { const t = typeof props.v; if (!t) return null; return <b />; }",
        // A chain of them.
        "export function C(props: { v?: string }) { const ok = props.v || FORCE; const again = ok; const not = !again; if (not) return null; return <b />; }",
    ] {
        let source = format!("{prelude}{body}");
        assert_none(RULE, &source);
    }
    // Not settled: the value, or a test of it, still changes.
    for body in [
        "export function V(props: { v?: string }) { const v = props.v; const label = `Hi ${v}`; if (label === 'Hi x') return null; return <b />; }",
        "export function W(props: { v?: string }) { const v = props.v; const ok = v || ''; if (ok) return null; return <b />; }",
    ] {
        let source = format!("{prelude}{body}");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #149 review round 2, R2: a memo's call is evidence only when its value is shown to change
/// (`Timing::changes`), as `Captures` holds of a snapshot of it: `createMemo(() => { s(); return
/// "x"; })` re-runs to the same value. Inline (a false report on #161 already, its fix a
/// no-op), through a `const` the captures hold no record of (a block, `untrack`, an array), and
/// through one they do. Runtime: `solid_equiv` `memo-same-*` (no difference).
#[test]
fn a_memo_that_reruns_to_the_same_value_decides_nothing() {
    let prelude = "import { createSignal, createMemo, untrack } from 'solid-js';\nconst [s, setS] = createSignal(0);\nexport const bump = () => setS(1);\n";
    let memo = "const m = createMemo(() => { s(); return 'x'; });";
    for body in [
        "if (m() === 'x') return <b />; return <i />;",
        "const v = m(); if (v === 'x') return <b />; return <i />;",
        "const v = m(); const w = v; if (w === 'x') return <b />; return <i />;",
        "{ const v = m(); if (v === 'x') return <b />; } return <i />;",
        "const v = [m()][0]; if (v === 'x') return <b />; return <i />;",
        "const v = untrack(() => m()); if (v === 'x') return <b />; return <i />;",
        "if (untrack(m) === 'x') return <b />; return <i />;",
    ] {
        let source = format!("{prelude}export function M() {{ {memo} {body} }}");
        assert_none(RULE, &source);
    }
    // A memo whose value follows the signal changes: reported, inline and through a `const`.
    let changing = "const m = createMemo(() => s() + 1);";
    for body in [
        "if (m() === 1) return <b />; return <i />;",
        "{ const v = m(); if (v === 1) return <b />; } return <i />;",
        "const v = untrack(() => m()); if (v === 1) return <b />; return <i />;",
    ] {
        let source = format!("{prelude}export function M() {{ {changing} {body} }}");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #160, #162: an early return whose whole test is one read of a plain signal nothing writes
/// (`Calls::never`, `Never::Inert`: a setter used only in a function nothing runs, or only ever given the
/// literal the signal was created with) is silent: the test decides the same way on every run
/// (`solid_equiv`'s `signal_writes` probes: no difference under Solid 2.0.4). `!s()` and `s()
/// === literal` too. A write that may run, of another value or through code the facts do not
/// follow, keeps the report; so does one only a branch the constants never take holds (#173),
/// and so does every other test or source, which keeps `main`'s answer (#166 round 4).
#[test]
fn sources_no_write_can_change_not_reported() {
    let page = |test: &str| {
        format!("\nexport function Page() {{ if ({test}) return <i>yes</i>; return <b>no</b>; }}")
    };
    let silent = [
        // A setter nothing names (#160, `main`'s answer).
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);",
        // Used only in a function nothing runs, directly or through another one.
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nfunction never() { setS(true); }",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nfunction write() { setS(true); }\nfunction caller() { write(); }",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nfunction later() { setTimeout(() => setS(true)); }",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nconst never = () => { setS(true); };",
        // Only ever the initial literal (#162).
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => setS(false));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nexport const reset = () => setS(false);",
    ];
    for declarations in silent {
        for test in ["s()", "!s()", "(s())", "s() === true", "false !== s()"] {
            assert_none(RULE, &format!("{declarations}{}", page(test)));
        }
    }
    // Writes of other values of the same truthiness, from a timer: the test never flips
    // (`Calls::range`, #207; runtime: `signal_writes` `flip-never-*`).
    for declarations in [
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(0);\nsetTimeout(() => setS(0.0));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(0);\nsetTimeout(() => setS(''));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => setS(() => null));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false, { equals: false });\nsetTimeout(() => setS(false));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(1);\nsetTimeout(() => setS('x'));\nexport const more = () => setS(1e999);",
    ] {
        for test in ["s()", "!s()", "(s())", "!!s() && true"] {
            assert_none(RULE, &format!("{declarations}{}", page(test)));
        }
    }
    let narrowed = "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nfunction never() { setS(true); }";
    // Beside or compared with what never changes either (a `const` the constants know, a
    // literal; `s` holds a primitive, so a conversion of it runs no code): every leaf never
    // changes, and neither does the test (#207, `Slots::never`).
    for test in [
        "s() || x",
        "s() == true",
        "s() > 0",
        "s() === y",
        "`${s()}` === 'x'",
    ] {
        assert_none(
            RULE,
            &format!(
                "{narrowed}\nconst x = 0, y = 0;\nexport function Page() {{ if ({test}) return <i>yes</i>; return <b>no</b>; }}"
            ),
        );
    }
    // The read through a `?.`, beside what may change, through a `const`: `main`'s answer (a
    // conservative report here: the test never changes).
    for test in ["s()?.on", "s() || z()", "s() || w"] {
        let source = format!(
            "{narrowed}\nconst z = () => 0;\nlet w = 0;\nexport function Page() {{ if ({test}) return <i>yes</i>; return <b>no</b>; }}"
        );
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    let source = format!(
        "{narrowed}\nexport function Page() {{ const on = s(); if (on) return <i>yes</i>; return <b>no</b>; }}"
    );
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    // A final conditional return keeps `main`'s answer: a later test may change.
    let source =
        format!("{narrowed}\nexport function Page() {{ return s() ? <i>yes</i> : <b>no</b>; }}");
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    let reported = [
        // A write of another value that runs.
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => setS(true));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nfunction write() { setS(true); }\nfunction caller() { write(); }\nsetTimeout(caller);",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nif (Math.random() >= 0) setTimeout(() => setS(true));",
        "import { createSignal } from 'solid-js';\nimport { isServer } from '@solidjs/web';\nconst [s, setS] = createSignal(false);\nif (!isServer) setTimeout(() => setS(true));",
        // Before mount, in the component's body: Solid 2.0 defers it, the body read the old value.
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nexport function Other() { setS(true); return null; }",
        // The initial literal, then another; a literal of other text, or not a literal, of
        // the other truthiness (one of the same never flips the test: `Calls::range`, #207).
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => { setS(false); setS(true); });",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(0);\nsetTimeout(() => setS(0.5));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => setS(() => true));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => setS((v) => !v));",
        // Options (`equals: false` notifies on every write), an optimistic signal.
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false, { equals: false });\nsetTimeout(() => setS(true));",
        "import { createOptimistic } from 'solid-js';\nconst [s, setS] = createOptimistic(false);\nsetTimeout(() => setS(false));",
        "import { createOptimistic } from 'solid-js';\nconst [s, setS] = createOptimistic(false);\nfunction never() { setS(true); }",
        // Only in a branch the constants never take: not ruled out (#173; a conservative
        // report, no difference at runtime).
        "import { createSignal } from 'solid-js';\nconst DEBUG = false;\nconst [s, setS] = createSignal(false);\nif (DEBUG) setS(true);",
        // A use the facts do not follow: passed on, exported, aliased, `new`, a tagged template.
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nregister(setS);",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nexport { setS };",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nconst set = setS;\nsetTimeout(() => set(false));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => new setS(false));",
        // A function the facts cannot follow may run: exported, passed by name, a handler.
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nexport function write() { setS(true); }",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nfunction write() { setS(true); }\nregister(write);",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nexport const B = () => <button onClick={() => setS(true)} />;",
    ];
    for declarations in reported {
        let source = format!("{declarations}{}", page("s()"));
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    // A store is never narrowed: `main`'s answer (a conservative report here).
    let source = "import { createStore } from 'solid-js';\nconst [st, setSt] = createStore({ on: false });\nfunction never() { setSt((d) => { d.on = true; }); }\nexport function Page() { if (st.on) return <i>yes</i>; return <b>no</b>; }";
    assert_eq!(check(RULE, source).len(), 1, "{source}");
}

/// #166 round 3, 1: a derived signal, optimistic signal or store (a function given) changes
/// with what its function reads, whatever its setter does: never narrowed (runtime:
/// `signal_writes` `derived-*`, stale).
#[test]
fn a_derived_source_is_never_narrowed() {
    let live = "const [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));";
    for (source, test) in [
        (
            "const [a, setA] = createSignal(() => b() > 0);\nfunction never() { setA(true); }",
            "a()",
        ),
        (
            "const [a, setA] = createOptimistic(() => b() > 0);\nfunction never() { setA(true); }",
            "a()",
        ),
        (
            "const [st, setSt] = createStore((d) => { d.on = b() > 0; }, { on: false });\nfunction never() { setSt((d) => { d.on = true; }); }",
            "st.on",
        ),
    ] {
        let source = format!(
            "import {{ createSignal, createOptimistic, createStore }} from 'solid-js';\nexport function App() {{\n{live}\n{source}\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        );
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #166 B1, B2: a signal narrowed by this fact (a setter with uses, none of which can run and
/// write another value) keeps `main`'s answer everywhere but a lone read, so it never hides a
/// changing read beside or behind it. A memo that calls it whenever it runs changes by any read
/// behind its guard (`a() ? b() : 0`); a condition it decides may read a changing one (`a() ||
/// m()`). Each is stale at runtime (`solid_equiv` `signal_writes`: `memo-*`, `cro-*`), and
/// reported on `main`. A memo's early return (`if (!a()) return 0; return b();`) is silent, as
/// on `main` (a follow-up).
#[test]
fn an_unchanging_source_hides_no_changing_read() {
    let guards = |init: &str| {
        [
            format!("const [a, setA] = createSignal({init});\nfunction never() {{ setA(0); }}"),
            format!("const [a, setA] = createSignal({init});\nsetTimeout(() => setA({init}));"),
        ]
    };
    let memo = |guard: &str, memo: &str| {
        format!(
            "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App() {{\n{guard}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst n = createMemo({memo});\nif (n()) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        )
    };
    for guard in guards("true") {
        for body in ["() => a() ? b() : 0", "() => a() && b()", "() => a() + b()"] {
            let source = memo(&guard, body);
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
        assert_none(
            RULE,
            &memo(&guard, "() => { if (!a()) return 0; return b(); }"),
        );
    }
    for guard in guards("false") {
        let source = memo(&guard, "() => a() || b()");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
        for test in ["a() || m()", "a() ? 1 : m()", "!a() && m()"] {
            let source = format!(
                "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App() {{\n{guard}\nconst [b, setB] = createSignal(0);\nconst m = createMemo(() => b() * 2);\nsetTimeout(() => setB(1));\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
            );
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
    // A setterless guard whose literal skips the read: `main`'s answer, silent.
    for (init, test) in [
        ("true", "a() || m()"),
        ("0", "a() ? m() : 1"),
        ("false", "a() && m()"),
    ] {
        let source = format!(
            "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App() {{\nconst [a] = createSignal({init});\nconst [b, setB] = createSignal(0);\nconst m = createMemo(() => b() * 2);\nsetTimeout(() => setB(1));\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        );
        assert_none(RULE, &source);
    }
}

/// #166 round 2, 1: a function declaration after `if (ready()) return …` is hoisted and runs
/// from the `return` (`<Inner />`): its reads stay reads. Stale at runtime (`solid_equiv`
/// `signal_writes`: `hoisted-*`). The guard `ready()` alone, narrowed, is silent; one no writer
/// is named for is silent on `main` too.
#[test]
fn a_hoisted_declaration_after_a_folded_return_still_runs() {
    for ready in [
        "const [ready] = createSignal(true);",
        "const [ready, setReady] = createSignal(true);\nfunction never() { setReady(false); }",
    ] {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\n{ready}\nconst [n, setN] = createSignal(0);\nsetTimeout(() => setN(1));\nif (ready()) return <Inner />;\nfunction Inner() {{\nif (n()) return <i>yes</i>;\nreturn <b>no</b>;\n}}\nreturn null;\n}}"
        );
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    // What follows the return keeps `main`'s answer: no fold (a conservative report here).
    let source = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [ready] = createSignal(true);\nconst [n, setN] = createSignal(0);\nsetTimeout(() => setN(1));\nif (ready()) return <b>done</b>;\nif (n()) return <i>yes</i>;\nreturn <b>no</b>;\n}";
    assert_eq!(check(RULE, source).len(), 1, "{source}");
}

/// #166 round 2, 2: a narrowed source anywhere in what decides a branch (`(a() + zero()) ||
/// b()`, either operand order) keeps the branch's reads: `main` reported by `a()` alone, and the
/// branch's `b()` runs on every evaluation (runtime: `signal_writes` `cro-compound-*`).
#[test]
fn a_narrowed_operand_beside_an_unknown_one_keeps_the_branch() {
    for left in ["a() + zero()", "zero() + a()"] {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\nconst [a, setA] = createSignal(0);\nfunction never() {{ setA(1); }}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nfunction zero() {{ return 0; }}\nif (({left}) || b()) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        );
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #166 round 3, 2: a second short-circuit keeps the live read behind a narrowed decider:
/// `main`'s answer (runtime: `signal_writes` `nested-or-*`, stale). Both setter variants.
#[test]
fn a_second_short_circuit_keeps_the_live_read() {
    for guard in [
        "const [a, setA] = createSignal(0);\nfunction never() { setA(1); }",
        "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(0));",
    ] {
        for (local, test) in [
            (
                "const [hold, setHold] = createSignal(0, {});",
                "a() || (hold() || b())",
            ),
            ("function zero() { return 0; }", "a() || (zero() || b())"),
            (
                "const m = createMemo(() => { b(); return 0; });",
                "(a() || m()) || b()",
            ),
        ] {
            let source = format!(
                "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App() {{\n{guard}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\n{local}\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
            );
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
}

/// #166 round 2, 3: a source no writer is named for decides nothing about a branch: `main`'s
/// answer, silent (runtime: `signal_writes` `cro-setterless-or`: equal, `b` never runs).
#[test]
fn a_source_no_writer_is_named_for_keeps_branches_conditional() {
    let source = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [a] = createSignal(true, {});\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nif (a() || b()) return <i>yes</i>;\nreturn <b>no</b>;\n}";
    assert_none(RULE, source);
}

/// #166 round 2, 4 and round 3, 4: a read of a source a memo subscribes to whenever it runs is
/// no evidence that it reads what a dead branch reads (`false ? b() : 0` never reads `b`):
/// `main`'s answer, silent, for a source no writer is named for and for a narrowed one
/// (runtime: `signal_writes` `memo-dead-branch*`: equal).
#[test]
fn an_unrelated_subscription_adds_no_branch_read() {
    for guard in [
        "const [a] = createSignal(0, {});",
        "const [a, setA] = createSignal(0);\nfunction never() { setA(1); }",
        "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(0));",
    ] {
        let source = format!(
            "import {{ createMemo, createSignal }} from 'solid-js';\nexport function App() {{\n{guard}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst n = createMemo(() => {{ a(); return false ? b() : 0; }});\nif (n()) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        );
        assert_none(RULE, &source);
    }
}

/// Review of #166, round 4: a narrowed test runs its branch as plain code, but a return there
/// that is itself a conditional or logical choice that may change keeps the early return's
/// report (`main`'s answer). `solid_equiv`: each is stale under Solid 2.0.4 (the client keeps
/// `<b>y</b>` where the fragment shows `<i>x</i>`). A narrowed branch returning plain JSX
/// stays silent.
#[test]
fn a_narrowed_branch_returning_a_changing_choice_is_reported() {
    let declarations = "import { createSignal } from 'solid-js';\nconst [a, setA] = createSignal(false);\nfunction never() { setA(true); }\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);";
    for (body, reports) in [
        (
            "if (!a()) return b() ? <i>x</i> : <b>y</b>; return <b>no</b>;",
            1,
        ),
        (
            "if (!a()) { return b() ? <i>x</i> : <b>y</b>; } return <b>no</b>;",
            1,
        ),
        ("if (!a()) return b() && <i>x</i>; return <b>no</b>;", 1),
        (
            "if (a()) return <i>y</i>; else return b() ? <i>x</i> : <b>y</b>;",
            2,
        ),
    ] {
        let source = format!("{declarations}\nexport function App() {{ {body} }}");
        assert_eq!(check(RULE, &source).len(), reports, "{source}");
    }
    // The initial-literal form of the narrowing too.
    let source = "import { createSignal } from 'solid-js';\nconst [a, setA] = createSignal(false);\nsetTimeout(() => setA(false));\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);\nexport function App() { if (!a()) return b() ? <i>x</i> : <b>y</b>; return <b>no</b>; }";
    assert_eq!(check(RULE, source).len(), 1, "{source}");
    // A return in a function inside the branch is no return of the branch: still silent.
    let source = format!(
        "{declarations}\nexport function App() {{ if (!a()) {{ const f = () => b() ? 1 : 2; return <i>{{f}}</i>; }} return <b>no</b>; }}"
    );
    assert_none(RULE, &source);
}

/// Research 2.2: the narrowed `if` runs its branch as plain code only on a proof that its lone
/// read never changes (`Calls::never`: `Never::Inert` or `Never::Setterless`). A source not
/// shown to change (`Changes::NotShown`: an optimistic signal or a derived one with no setter
/// use) only silences a test that is its direct read (`main`'s answer), and silences nothing
/// beside a read that changes.
#[test]
fn only_a_proof_narrows_and_a_source_not_shown_silences_only_its_own_read() {
    let live = "const [b, setB] = createSignal(false);\nexport const flip = () => setB(true);";
    let page = |declaration: &str, test: &str| {
        format!(
            "import {{ createSignal, createOptimistic }} from 'solid-js';\n{live}\n{declaration}\nexport function App() {{ if ({test}) return <i>yes</i>; return <b>no</b>; }}"
        )
    };
    let shown = "const [a, setA] = createSignal(false);\nsetTimeout(() => setA(true));";
    let inert = "const [a, setA] = createSignal(false);\nfunction never() { setA(true); }";
    let setterless = "const [a] = createSignal(false);";
    let not_shown = [
        "const [a] = createOptimistic(false);",
        "const [a, setA] = createOptimistic(false);",
        "const [a] = createSignal(() => false);",
    ];
    // The lone read: reported only when a write is shown and not proven inert.
    let source = page(shown, "!a()");
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    for declaration in [inert, setterless].into_iter().chain(not_shown) {
        assert_none(RULE, &page(declaration, "!a()"));
    }
    // Beside a read that changes whenever the test runs, in either order: no tier silences it,
    // unless every value the signals can take settles the test's truthiness (`Calls::range`,
    // #207: `b() && a()`, `a` only ever `false`, is always falsy).
    for declaration in [shown, inert, setterless].into_iter().chain(not_shown) {
        for test in ["b() || a()", "a() + b()", "b() + a()", "b() && a()"] {
            let source = page(declaration, test);
            let reports = usize::from(!(declaration == setterless && test == "b() && a()"));
            assert_eq!(check(RULE, &source).len(), reports, "{source}");
        }
    }
    // Behind a source not shown to change (`Changes::NotShown`), a read that may not run is no
    // evidence: silent, `main`'s answer (stale: `signal_writes` `cro-optimistic-false-or`).
    // Behind a proof (`Never`) of a signal holding `false`, `b()` runs on every evaluation,
    // but the grant (#198) takes only a prop as evidence there, never a signal's read: silent
    // (reported with a prop: `a_signal_that_never_changes_decides_only_its_own_branch`).
    for declaration in not_shown.into_iter().chain([setterless]) {
        assert_none(RULE, &page(declaration, "a() || b()"));
    }
    for declaration in [shown, inert] {
        let source = page(declaration, "a() || b()");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #207: a write that runs only where nothing reaches it, or that nets to nothing, leaves its
/// signal inert (`Calls::never`): a member only a binding nothing uses holds (a getter,
/// `valueOf`, an arrow property, a class nothing constructs), a timer callback cleared by the
/// very next statement (a `const` handle with no other use, each timer by its own global),
/// a run of literal writes ending on the initial value with nothing between them. Runtime:
/// `signal_writes` `inert-*` (equal) and `kept-*`.
#[test]
fn writes_nothing_reaches_or_that_net_to_nothing_are_inert() {
    let page = |local: &str| {
        format!(
            "import {{ createSignal, flush }} from 'solid-js';\nexport function App() {{\nconst [a, setA] = createSignal(0);\n{local}\nif (a()) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        )
    };
    for local in [
        "const o = { get v() { setA(1); return 0; } };",
        "const o = { valueOf() { setA(1); return 0; } };",
        "const o = { set v(x) { setA(x); } };",
        "const o = { f: () => setA(1), g: function () { setA(2); } };",
        "const o = { __proto__: null, get v() { setA(1); return 0; }, w() { return this.v; } };",
        "class K { x = setA(2); constructor() { setA(1); } get g() { setA(3); return 0; } static m() { setA(4); } }",
        "const t = setTimeout(() => setA(1));\nclearTimeout(t);",
        "const t = setTimeout(() => setA(1), 10);\nclearTimeout(t);",
        "const t = setInterval(() => setA(1));\nclearInterval(t);",
        "const t = requestAnimationFrame(() => setA(1));\ncancelAnimationFrame(t);",
        "const t = requestIdleCallback(() => setA(1));\ncancelIdleCallback(t);",
        "setTimeout(() => { setA(1); setA(0); });",
        "setTimeout(() => { setA(1); setA(2); setA(0); });",
        "setA(1);\nsetA(0);",
    ] {
        assert_none(RULE, &page(local));
    }
    for local in [
        // Reached: read, spread, converted, exported through an alias, constructed, nested in
        // an object passed on while it is built.
        "const o = { get v() { setA(1); return 0; } };\no.v;",
        "const o = { get v() { setA(1); return 0; } };\nconst p = { ...o };",
        "const o = { valueOf() { setA(1); return 0; } };\nsetTimeout(() => +o);",
        "const o = { get v() { setA(1); return 0; } };\nconst p = o;",
        "const o = { inner: { get v() { setA(1); return 0; } } };",
        "let o = { get v() { setA(1); return 0; } };",
        "class K { constructor() { setA(1); } }\nsetTimeout(() => new K());",
        "class K { constructor() { setA(1); } }\nconst C = K;",
        // A class whose definition runs its code, or may hand it on.
        "class K { static { setA(1); } }",
        "class K { static x = setA(1); }",
        "class K { constructor() { setA(1); } static { new this(); } }",
        "class K { [setA(1)]() {} }",
        "class K extends Object { constructor() { super(); setA(1); } }",
        // A clear not proven to run right after the registration, or of another handle.
        "const t = setTimeout(() => setA(1));\nif (a() > 5) clearTimeout(t);",
        "const t = setTimeout(() => setA(1));\nconsole.log(t);\nclearTimeout(t);",
        "const t = setTimeout(() => setA(1));\nclearTimeout(t);\n(globalThis as any).t = t;",
        "const t = setTimeout(() => setA(1));\nclearInterval(t);",
        "let t = setTimeout(() => setA(1));\nclearTimeout(t);",
        "const t = setTimeout(() => setA(1)), u = 0;\nclearTimeout(t);",
        "function cb() { setA(1); }\nconst t = setTimeout(cb);\nclearTimeout(t);\nsetTimeout(cb);",
        "const t = setTimeout(() => setA(1), { valueOf: () => 0 } as any);\nclearTimeout(t);",
        "function clearTimeout(_: unknown) {}\nconst t = setTimeout(() => setA(1));\nclearTimeout(t);",
        // A revert not proven: code between, a flush, another end, a spelling not the initial's.
        "setTimeout(() => { setA(1); flush(); setA(0); });",
        "setTimeout(() => { setA(1); console.log(1); setA(0); });",
        "setTimeout(async () => { setA(1); await 0; setA(0); });",
        "setTimeout(() => { setA(0); setA(1); });",
        "setTimeout(() => { setA(1); setA(0x0); });",
        "setTimeout(() => { setA(1); if (a()) setA(0); });",
    ] {
        let source = page(local);
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #198 (research 2.9): a plain signal proven never to change (`Calls::held`: setterless, or
/// every write the literal it holds) decides the branch it guards by its literal, and only
/// that branch moves: a prop it selects is evidence (the props premise), the read it skips is
/// none, and the guard's own read stays a read of a source that does not change (checklist K:
/// both operand orders, beside each sibling class). A signal's read it selects is no evidence
/// (nothing local proves it changes after the read): `main`'s answer. Runtime: `signal_writes`
/// `held-*`, `rm-*`.
#[test]
fn a_signal_that_never_changes_decides_only_its_own_branch() {
    let guards = |init: &str| {
        [
            format!("const [a] = createSignal({init});"),
            format!("const [a, setA] = createSignal({init});\nsetTimeout(() => setA({init}));"),
        ]
    };
    let page = |guard: &str, test: &str| {
        format!(
            "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App(props) {{\n{guard}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst [c] = createSignal(0);\nfunction hold() {{ return 0; }}\nconst m = createMemo(() => {{ b(); return false ? b() : 0; }});\nconst [d] = createSignal(() => false);\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        )
    };
    // The selected branch reads `props.on` whenever the test runs: reported. The same branch
    // reading `b()` (a timer writes it) keeps `main`'s answer: silent beside the setterless
    // guard, reported beside the inert one by its own read (a write shown).
    for (init, test) in [
        ("false", "a() || b()"),
        ("false", "!a() && b()"),
        ("false", "a() ? 1 : b()"),
        ("false", "!a() ? b() : 1"),
        ("0", "a() || b()"),
        ("''", "a() || b()"),
        ("null", "a() ?? b()"),
        ("true", "a() && b()"),
        ("true", "a() ? b() : 1"),
        ("false", "a() || (c() || b())"),
        ("false", "b() || a()"),
    ] {
        for guard in guards(init) {
            let source = page(&guard, &test.replace("b()", "props.on"));
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
        let [setterless, inert] = guards(init);
        if test != "b() || a()" {
            assert_none(RULE, &page(&setterless, test));
        }
        let source = page(&inert, test);
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    // The branch it skips is never read; a sibling that does not change, an unknown call, a
    // memo over a dead branch or a derived signal decides nothing new. The inert guard's read
    // beside them keeps `main`'s conservative report (its setter's use is a write shown),
    // unless every leaf the test evaluates never changes (#207 track B, `Slots::never`: alone,
    // beside a setterless signal, behind a branch the constants skip), or the test's
    // truthiness never flips whatever values its signals take (#207 track A, `Calls::range`:
    // `a() && b()`, `a` only ever `false`, is always falsy; `signal_writes` `flip-never-*`);
    // nothing it decides adds one.
    for (init, test, inert_reports) in [
        ("false", "a() && b()", 0),
        ("false", "a() ? b() : 1", 0),
        ("false", "a() ?? b()", 1),
        ("true", "a() || b()", 0),
        ("false", "false ? b() : a()", 0),
        ("false", "a() || (false && b())", 0),
        ("false", "a() || c()", 0),
        ("false", "a() || hold()", 1),
        // Not in the test's deciding position (an operator between): no grant.
        ("false", "(a() || b()) && 1", 1),
        ("false", "(a() || b()) === 5", 1),
        ("false", "a() || b() === 5", 1),
        ("false", "a() || b() + 1", 1),
        ("false", "a() || m()", 1),
        ("false", "a() || d()", 1),
        ("false", "a()", 0),
    ] {
        let [setterless, inert] = guards(init);
        assert_none(RULE, &page(&setterless, test));
        let source = page(&inert, test);
        assert_eq!(check(RULE, &source).len(), inert_reports, "{source}");
    }
    // Not a proof: a function given, a value not written as a primitive literal.
    for guard in [
        "const [a] = createSignal(() => false);",
        "const [a] = createSignal(-0);",
        "const [a] = createSignal(undefined);",
    ] {
        assert_none(RULE, &page(guard, "a() || b()"));
    }
}

/// #198's grant needs a proof that the branch a held signal opens can move the test: a prop
/// under the props premise. A signal's read there is none, whatever writes it (a timer, a
/// microtask: the write may come before the read, be cleared, reset, or write the same value;
/// opus-29 rounds 2 and 3), nor a memo or a snapshot the fold alone made (runtime:
/// `signal_writes` `rm-*`, equal). The other operand order keeps `main`'s answer.
#[test]
fn a_branch_a_held_signal_opens_needs_a_proof_the_test_moves() {
    let page = |local: &str, test: &str| {
        format!(
            "import {{ createSignal, createMemo, createEffect, onCleanup }} from 'solid-js';\nexport function App(props) {{\n{local}\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        )
    };
    for (local, test) in [
        (
            "const [a] = createSignal(1);\nconst [b, setB] = createSignal(2);\nsetTimeout(() => setB(3));",
            "a() && b()",
        ),
        (
            "const [b] = createSignal(2);\nconst [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));",
            "b() && a()",
        ),
        (
            "const [b] = createSignal(2);\nconst [a, setA] = createSignal(1);\nfunction never() { setA(0); }",
            "b() && a()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst n = createMemo(() => b());",
            "a() || n()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst x = a() || b();",
            "x",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(v => v + 1));",
            "a() || b()",
        ),
        // A flip not deferred: before the read, in an IIFE, at disposal.
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetB(1);",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\n(() => setB(1))();",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nonCleanup(() => setB(1));",
            "a() || b()",
        ),
        // A prop not in the deciding position.
        ("const [a] = createSignal(false);", "a() || props.on === 1"),
        // opus-29: a handle that may be cleared, a write of the first truthiness back, another
        // timer resetting it, a write guarded by a value that never holds, an observer.
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nconst t = setTimeout(() => setB(1));\nclearTimeout(t);",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nconst t = setInterval(() => setB(1));\nclearInterval(t);",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nwindow.t = requestAnimationFrame(() => setB(1));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => { setB(1); setB(0); });",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nsetTimeout(() => setB(0));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => { if (b() > 5) setB(1); });",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nnew ResizeObserver(() => setB(1));",
            "a() || b()",
        ),
        // A deferred flip only a branch the constants never take holds, or after a return.
        (
            "const DEBUG = false;\nconst [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nif (DEBUG) setTimeout(() => setB(1));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => { if (false) setB(1); });",
            "a() || b()",
        ),
    ] {
        assert_none(RULE, &page(local, test));
    }
    // A timer's or a microtask's flip: no proof (the timer grant is dropped), silent.
    for (local, test) in [
        (
            "const [a] = createSignal(1);\nconst [b, setB] = createSignal(2);\nsetTimeout(() => setB(0));",
            "a() && b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetInterval(() => setB(1));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nqueueMicrotask(() => setB(1));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => { setB(1); });",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(0.0));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(async () => { await new Promise(() => {}); setB(1); });",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [c] = createSignal(0);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));",
            "a() || (c() || b())",
        ),
    ] {
        assert_none(RULE, &page(local, test));
    }
    // A prop under the premise: reported.
    for (local, test) in [
        ("const [a] = createSignal(1);", "a() && props.on"),
        ("const [a] = createSignal(1);", "a() && props.f()"),
        ("const [a] = createSignal(1);", "!!a() && !props.on"),
        ("const [a] = createSignal(true);", "a() ? props.on : 1"),
        (
            "const [a] = createSignal(false);\nconst [c] = createSignal(0);",
            "a() || (c() || props.on)",
        ),
    ] {
        let source = page(local, test);
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #170 review: a `this is` method of a props object proven not a union narrows it (to the
/// intersection with the guard's type), so a `<Show>` whose child reads the props loses that
/// narrowing; nine aliases read first do not hide it. Untyped props (`any`) have no guard: the
/// `<Show>` of `!props.post() ? … : props.post().title` above stays.
#[test]
fn a_this_guard_on_props_proven_not_a_union_keeps_the_fragment() {
    let aliases: String = (0..9)
        .map(|i| format!("const c{i} = Math.random() > 0.01;\n"))
        .collect();
    let source = format!(
        "{aliases}interface Props {{\n  flag: boolean;\n  inbox: {{ value: string | number }};\n  ready(): this is {{ inbox: {{ value: string }} }};\n}}\nexport function View(props: Props) {{\n  return props.flag && c0 && c1 && c2 && c3 && c4 && c5 && c6 && c7 && c8 && props.ready() ? <b>{{props.inbox.value.toUpperCase()}}</b> : <i />;\n}}\n"
    );
    let diagnostics = check(RULE, &source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    let fixes: Vec<&str> = diagnostics[0]
        .suggestions
        .iter()
        .map(|suggestion| suggestion.message.as_str())
        .collect();
    assert!(
        !fixes.is_empty() && fixes.iter().all(|fix| !fix.contains("<Show>")),
        "{fixes:?}"
    );
}

/// Checklist M: a decider whose setter escapes (exported with its tuple, aliased, handed on,
/// published) is no held signal: `a() || b()` keeps `main`'s answer, reported by `a()` itself
/// (a write shown), and the same with nothing writing `b` (so not by the grant).
#[test]
fn an_escaping_setter_is_no_held_decider() {
    for (module, local) in [
        ("export const [a, setA] = createSignal(false);", ""),
        (
            "",
            "const [a, setA] = createSignal(false);\nconst s = setA;\nsetTimeout(() => s(true));",
        ),
        (
            "",
            "const [a, setA] = createSignal(false);\nprops.take(setA);",
        ),
        (
            "",
            "const [a, setA] = createSignal(false);\nObject.assign(window, { setA });",
        ),
    ] {
        for write in ["setTimeout(() => setB(1));", ""] {
            let source = format!(
                "import {{ createSignal }} from 'solid-js';\n{module}\nexport function App(props) {{\n{local}\nconst [b, setB] = createSignal(0);\n{write}\nif (a() || b()) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
            );
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
}

/// #207: a test whose truthiness every value its signals can take settles never decides
/// differently (`Calls::range`): `a() && b()` with `a` written `1` then `2` and `b` holding `2`
/// is always truthy, in either operand order. A write of the other truthiness, of a value the
/// module does not know, or through a use it does not follow keeps the report. Runtime:
/// `signal_writes` `main-fp-*-same-truthiness` (silent, equal), `keep-flip-*` (stale).
#[test]
fn a_test_whose_truthiness_never_flips_is_not_reported() {
    let page = |declarations: &str, test: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App(props) {{\n{declarations}\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        )
    };
    let reachable = "const [b] = createSignal(2);\nconst [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));";
    let changing = "const [a] = createSignal(1);\nconst [b, setB] = createSignal(2);\nsetTimeout(() => setB(3));";
    for (declarations, test) in [
        (reachable, "a() && b()"),
        (reachable, "b() && a()"),
        (reachable, "!a() || !b()"),
        (changing, "b() && a()"),
        (changing, "a() ? b() : 0"),
        (
            "const [a, setA] = createSignal('x');\nsetTimeout(() => setA('y'));\nsetTimeout(() => setA((v) => 'z'));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(''));\nsetTimeout(() => setA(null));",
            "a() || false",
        ),
    ] {
        assert_none(RULE, &page(declarations, test));
    }
    // Always falsy, so the test is what it opens: a prop, which may change (the props premise).
    let source = page(
        "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(''));\nsetTimeout(() => setA(null));",
        "a() || props.on",
    );
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    for (declarations, test) in [
        // The other truthiness: `2` to `0`, `'x'` to `''`, `1` to `null`.
        (
            "const [b] = createSignal(2);\nconst [a, setA] = createSignal(2);\nsetTimeout(() => setA(0));",
            "a() && b()",
        ),
        (
            "const [a, setA] = createSignal('x');\nsetTimeout(() => setA(''));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(() => null));",
            "a()",
        ),
        // A value the module does not know: a prop, a global, a computed value, an updater.
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(props.v));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(NaN));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(-0));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(0n));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA((v) => v - 1));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA({ valueOf: () => 0 }));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(async () => 1));",
            "a()",
        ),
        // A use the facts do not follow: passed on, aliased, `.call`, a spread.
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));\nregister(setA);",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nconst set = setA;\nsetTimeout(() => set(0));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA.call(null, 0));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nconst v = [0];\nsetTimeout(() => setA(...v));",
            "a()",
        ),
        // The closed world of the setter's uses (checklist M): exported, handed to the global
        // object, called through `Reflect.apply` or a sequence, written through `eval` (an
        // opaque module reports nothing: `main`'s answer, silent, so not listed).
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));\nexport { setA };",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));\nObject.assign(window, { setA });",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => Reflect.apply(setA, null, [0]));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => (0, setA)(0));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA((0)));",
            "a()",
        ),
        // A derived signal, a nullish test.
        (
            "const [a, setA] = createSignal(() => 1);\nsetTimeout(() => setA(2));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));",
            "a() ?? props.on",
        ),
    ] {
        let source = page(declarations, test);
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    // A test that never flips runs its branch as plain code, but a changing choice it returns
    // keeps the early return's report (review of #166, round 4), as for a narrowed read.
    let source = page(
        "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));\nconst [c, setC] = createSignal(false);\nsetTimeout(() => setC(true));",
        "a()",
    )
    .replace("return <i>yes</i>;", "return c() ? <i>x</i> : <b>y</b>;");
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    // A final conditional return whose test never flips: silent.
    let source = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));\nreturn a() ? <i>yes</i> : <b>no</b>;\n}";
    assert_none(RULE, source);
}

/// #207 (review of #215, round 2): every signal a test reads counts, however many. Three to
/// six signals whose setters only a function nothing calls uses, `if (a() + b() + c() > 0)`:
/// silent (runtime: `signal_writes` `inert-three-dormant`, equal), past the evaluation's
/// inline set too (`Unchanging::join` proves the signals it holds on the spot); any one of
/// them written where it runs, first, in the middle or last, keeps the report.
#[test]
fn every_never_changing_signal_a_test_reads_counts_however_many() {
    let page = |count: usize, changing: Option<usize>| {
        let mut body = String::new();
        for index in 0..count {
            body += &format!("const [s{index}, set{index}] = createSignal({index});\n");
        }
        let writes: Vec<String> = (0..count).map(|index| format!("set{index}(9);")).collect();
        body += &format!("function dormant() {{ {} }}\n", writes.join(" "));
        if let Some(index) = changing {
            body += &format!("setTimeout(() => set{index}(7));\n");
        }
        let sum: Vec<String> = (0..count).map(|index| format!("s{index}()")).collect();
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\n{body}if ({} > 0) return <i>yes</i>;\nreturn <b>no</b>;\n}}",
            sum.join(" + ")
        )
    };
    for count in 3..=6 {
        assert_none(RULE, &page(count, None));
        for changing in [0, count / 2, count - 1] {
            let source = page(count, Some(changing));
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
}

/// Research C6 (#189): a narrowed `if` runs the branch it always takes as plain code; a return
/// there of a choice made once that may change is still stale, though not returned directly:
/// a binding holding a snapshot of the choice (JSX branches included), a call of a derived
/// function whose body is one, a sequence ending in one. Only that return is reported (the
/// other branch never runs), with no fix: moving the narrowed test into JSX leaves the choice
/// the one made once. `solid_equiv` `snapshot_choice`: each stale under Solid 2.0.4.
#[test]
fn a_narrowed_branch_returning_a_choice_made_once_is_reported() {
    let declarations = "import { createSignal } from 'solid-js';\nconst [a, setA] = createSignal(false);\nfunction never() { setA(true); }\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);";
    let choice = "const r = b() ? <i>x</i> : <b>y</b>;";
    for (body, returned) in [
        (format!("{choice} if (!a()) return r; return <b>no</b>;"), "return r;"),
        (format!("{choice} if (!a()) {{ log(); return r; }} return <b>no</b>;"), "return r;"),
        (format!("{choice} if (a()) return <b>no</b>; else return r;"), "return r;"),
        (format!("{choice} if (!a()) return (r); return <b>no</b>;"), "return (r);"),
        (
            "const r = b() ? 'x' : 'y'; if (!a()) return r; return <b>no</b>;".to_owned(),
            "return r;",
        ),
        (
            "const r = b() && <i>x</i>; if (!a()) return r; return <b>no</b>;".to_owned(),
            "return r;",
        ),
        (
            "const r = b() ? <>x</> : null; if (!a()) return r; return <b>no</b>;".to_owned(),
            "return r;",
        ),
        (
            "if (!a()) return (log(), b() ? <i>x</i> : <b>y</b>); return <b>no</b>;".to_owned(),
            "return (log(), b() ? <i>x</i> : <b>y</b>);",
        ),
        (
            "const pick = () => b() ? <i>x</i> : <b>y</b>; if (!a()) return pick(); return <b>no</b>;"
                .to_owned(),
            "return pick();",
        ),
    ] {
        let source = format!("{declarations}\nexport function App() {{ {body} }}");
        let diagnostics = check(RULE, &source);
        assert_eq!(spans(&source, &diagnostics), [returned], "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    // The initial-literal form of the narrowing too.
    let source = format!(
        "import {{ createSignal }} from 'solid-js';\nconst [a, setA] = createSignal(false);\nsetTimeout(() => setA(false));\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);\nexport function App() {{ {choice} if (!a()) return r; return <b>no</b>; }}"
    );
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    // A prop under the props premise decides the choice: an exported component.
    let source = format!(
        "{declarations}\nexport function Child(props) {{ const r = props.on ? <i>x</i> : <b>y</b>; if (!a()) return r; return <b>no</b>; }}"
    );
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
}

/// Research C6's adversarial cases: none is a choice made once that the component returns and
/// that may change, so each is silent (as on `main`).
#[test]
fn a_narrowed_branch_returning_no_stale_choice_is_silent() {
    let declarations = "import { createSignal, Show } from 'solid-js';\nimport { isServer } from '@solidjs/web';\nconst [a, setA] = createSignal(false);\nfunction never() { setA(true); }\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);\nconst [n, setN] = createSignal(1);\nsetTimeout(() => setN(2));\nconst [still] = createSignal(true);";
    for body in [
        // The branch never runs: `a` always holds `false`.
        "const r = b() ? <i>x</i> : <b>y</b>; if (a()) return r; return <b>no</b>;",
        "const r = b() ? <i>x</i> : <b>y</b>; if (!a()) return <b>no</b>; else return r;",
        // Both branches the same: either renders the same.
        "const r = b() ? <i>x</i> : <i>x</i>; if (!a()) return r; return <b>no</b>;",
        "const r = b() ? (<i>x</i>) : <i>x</i>; if (!a()) return r; return <b>no</b>;",
        // A test that never changes, or never flips (`n` only ever `1` or `2`), or reads a
        // source only on a branch, or is constant in each build.
        "const r = still() ? <i>x</i> : <b>y</b>; if (!a()) return r; return <b>no</b>;",
        "const r = n() ? <i>x</i> : <b>y</b>; if (!a()) return r; return <b>no</b>;",
        "const r = n() && <i>x</i>; if (!a()) return r; return <b>no</b>;",
        "const r = isServer ? <i>x</i> : <b>y</b>; if (!a()) return r; return <b>no</b>;",
        "const r = isServer ? b() : <b>y</b>; if (!a()) return r; return <b>no</b>;",
        "const r = false ? b() : <b>y</b>; if (!a()) return r; return <b>no</b>;",
        // Read in a tracked slot, not returned as a whole.
        "const r = b() ? <i>x</i> : <b>y</b>; if (!a()) return <div>{r}</div>; return <b>no</b>;",
        // A statement before it may skip the return; another return first.
        "const r = b() ? <i>x</i> : <b>y</b>; if (!a()) { if (cond) return null; return r; } return <b>no</b>;",
        // Declared after the return (it throws there), written (a `let`), in a block (no
        // snapshot), through a derived call's `const` (not followed).
        "if (!a()) return r; const r = b() ? <i>x</i> : <b>y</b>; return <b>no</b>;",
        "let r = b() ? <i>x</i> : <b>y</b>; r = <u />; if (!a()) return r; return <b>no</b>;",
        "if (!a()) { const r = b() ? <i>x</i> : <b>y</b>; return r; } return <b>no</b>;",
        "if (!a()) return pick(); const pick = () => b() ? <i>x</i> : <b>y</b>; return <b>no</b>;",
        "const pick = () => b() ? <i>x</i> : <b>y</b>; if (!a()) return pick(1); return <b>no</b>;",
        // A sequence ending in no choice.
        "if (!a()) return (b(), <i>x</i>); return <b>no</b>;",
        // `??` chooses by nullishness, which no truthiness proves moves: `b` only ever a
        // boolean, the choice is `b()` itself, and `false` and `true` both render nothing.
        "const r = b() ?? <i>x</i>; if (!a()) return r; return <b>no</b>;",
        "if (!a()) return (log(), b() ?? <i>x</i>); return <b>no</b>;",
        // In a `<Show>` child function: no component's return.
        "return <Show when={b()}>{() => { const r = b() ? <i>x</i> : <b>y</b>; if (!a()) return r; return null; }}</Show>;",
    ] {
        assert_none(
            RULE,
            &format!("{declarations}\nexport function App() {{ {body} }}"),
        );
    }
    // A prop every render site passes the same constant (fact C1): rendered alone, it never
    // changes.
    assert_none(
        RULE,
        &format!(
            "{declarations}\nfunction Child(props) {{ const r = props.on ? <i>x</i> : <b>y</b>; if (!a()) return r; return <b>no</b>; }}\nexport function App() {{ return <div><Child on={{true}} /><Child on={{true}} /></div>; }}"
        ),
    );
    // A `const` alias of an object holding the choice: no snapshot of a choice, whatever the
    // alias writes.
    assert_none(
        RULE,
        &format!(
            "{declarations}\nexport function App() {{ const box = {{ r: b() ? <i>x</i> : <b>y</b> }}; const alias = box; alias.r = <u />; if (!a()) return box.r; return <b>no</b>; }}"
        ),
    );
}
