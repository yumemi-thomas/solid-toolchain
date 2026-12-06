mod support;
use support::*;

const RULE: &str = "solid/no-destructure";

/// A render site of `Mailbox` passing object literals of data down every path the tests
/// destructure: the member fix needs that provenance at every render site (#192, #195).
const MAILBOX_SITE: &str = "\nexport const App = () => <Mailbox inbox={{ value: { text: \"t\" }, draft: { value: \"d\" }, inbox: open, address: address, pending: pending }} user={{ name: \"n\" }} />;";

/// A signal holding a value (its setter exported: it may change) and `tag`, the one render site
/// of a component: the parameter fix needs every key it moves the same value at every read
/// until a reactive write, here a bare read of the signal (`s()`).
fn signal_site(tag: &str) -> String {
    format!(
        "\nimport {{ createSignal }} from 'solid-js';\nconst [s, setS] = createSignal(\"x\");\nexport {{ setS }};\nexport const App = () => {tag};"
    )
}

#[test]
fn parameter() {
    let component = "function Greeting({ name }) { return <h1>Hello {name}</h1>; }";
    // No render site seen: reported, no fix.
    assert_eq!(spans(component, &check(RULE, component)), ["{ name }"]);
    assert!(check(RULE, component)[0].suggestions.is_empty());
    let site = signal_site("<Greeting name={s()} />");
    let source = format!("{component}{site}");
    assert_eq!(spans(&source, &check(RULE, &source)), ["{ name }"]);
    assert_eq!(
        fixed(RULE, &source),
        format!("function Greeting(props) {{ return <h1>Hello {{props.name}}</h1>; }}{site}")
    );
}

#[test]
fn arrow_with_types_renamed_and_quoted_keys() {
    let site = signal_site("<Card title={s()} aria-label={s()} />");
    let source = format!(
        r#"const Card = ({{ title: heading, "aria-label": label }}: Props) => (
  <section aria-label={{label}}><h2>{{heading}}</h2></section>
);{site}"#
    );
    assert_eq!(
        fixed(RULE, &source),
        format!(
            r#"const Card = (props: Props) => (
  <section aria-label={{props["aria-label"]}}><h2>{{props.title}}</h2></section>
);{site}"#
        )
    );
}

#[test]
fn shorthand_and_nested_functions() {
    // `id` is passed a constant, `label` a signal's read.
    let site = signal_site("<Item id={1} label={s()} />");
    let source = format!(
        "function Item({{ id, label }}) {{\n  const select = () => send({{ id }});\n  return <li onClick={{select}}>{{label}}</li>;\n}}{site}"
    );
    assert_eq!(
        fixed(RULE, &source),
        format!(
            "function Item(props) {{\n  const select = () => send({{ id: props.id }});\n  return <li onClick={{select}}>{{props.label}}</li>;\n}}{site}"
        )
    );
}

#[test]
fn component_tag() {
    // `<props.Icon>` would be called as a method of `props` by the server build (F1, #61): a
    // local used as a tag has no fix.
    let source =
        "function Frame({ Icon, label }) { return <div><Icon size={2}>{label}</Icon></div>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
}

/// A pattern whose locals are read only where Solid binds the value once by design, or never,
/// holds what `props.key` would have there: a runtime oracle rendered both forms, updated the
/// props and saw no difference.
#[test]
fn bound_once_not_reported() {
    for source in [
        // Unused, or nothing bound.
        "function A({ a }) { return <i />; }",
        "let A = ({}) => <div />;",
        // A native element's handler or `ref`, bound once.
        "function A({ onPick, ref }) { return <button onClick={onPick} ref={ref} />; }",
        // A component tag (created once either way), a value marked static.
        "function A({ Icon }) { return <div><Icon size={2} /></div>; }",
        "function A({ a }) { return <i>{/*@static*/ a}</i>; }",
        // The body form.
        "function A(props) { const { onPick } = props; return <button onClick={onPick} />; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn read_beyond_once_reported() {
    for source in [
        // Setup code: what it computes is shown, and never updates.
        "function A({ name }) { const message = name ? `Hi ${name}` : 'Hi'; return <p>{message}</p>; }",
        "function A({ initial }) { const [n] = createSignal(initial); return <i>{n()}</i>; }",
        // A handler that runs later reads the prop then.
        "function A({ onPick }) { return <button onClick={() => onPick()} />; }",
        // A component's attribute is a getter, whatever its name.
        "function A({ onPick }) { return <Button onClick={onPick} />; }",
        // An effect, a closure in setup code, a spread, a custom element's handler.
        "function A({ a }) { createEffect(() => a, (v) => log(v)); return <i />; }",
        "function A({ a }) { const read = () => a; return <i onClick={read} />; }",
        "function A({ a }) { return <i {...{ a }} />; }",
        "function A({ onPick }) { return <my-el onPick={onPick} />; }",
        "function A(props) { const { a } = props; return <i>{a}</i>; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

#[test]
fn reported_without_a_fix() {
    for source in [
        // A default, a rest, a nested pattern.
        "function A({ a = 1 }) { return <i>{a}</i>; }",
        "function A({ a, ...rest }) { return <i {...rest}>{a}</i>; }",
        "function A({ user: { name } }) { return <i>{name}</i>; }",
        // A computed key.
        "function A({ [key]: value }) { return <i>{value}</i>; }",
        // `props` already means something there.
        "function A({ a }) { const props = 1; return <i>{a}{props}</i>; }",
        "const props = {}; function A({ a }) { return <i>{a}{props.b}</i>; }",
        // A write.
        "function A({ a }) { a = 2; return <i>{a}</i>; }",
        // A parameter default.
        "function A({ a } = {}) { return <i>{a}</i>; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

#[test]
fn body() {
    let source = "function Greeting(props) {\n  const { name, title } = props;\n  return <h1>{title} {name}</h1>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["{ name, title }"]);
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn not_components() {
    for source in [
        // A callback's data item.
        "function List(props) { return <ul>{props.items.map(({ id }) => <li>{id}</li>)}</ul>; }",
        "const rows = items.map(({ id }) => <li>{id}</li>);",
        // A lowercase helper, a render prop.
        "function renderRow({ id }) { return <li>{id}</li>; }",
        "const row = ({ id }) => <li>{id}</li>;",
        "<Show when={x}>{({ id }) => <i>{id}</i>}</Show>;",
        // No JSX of its own.
        "function Store({ a }) { return () => <i>{a}</i>; }",
        "function format({ a }) { return a; }",
        // Two parameters.
        "function Pair({ a }, ref) { return <i>{a}</i>; }",
        // A destructure of something else in the body.
        "function A(props) { const { a } = store; return <i>{a}</i>; }",
        "function A(props) { const [local, rest] = splitProps(props, ['a']); return <i {...rest}>{local.a}</i>; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn hoc_argument_is_a_component() {
    // Reported; no render site is seen, so no fix.
    let source = "export default Wrap(({ a }) => <i>{a}</i>);";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["{ a }"]);
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn a_props_value_destructured_and_read_in_jsx() {
    // smail's `Mailbox`: an object of accessors passed as one prop, destructured once.
    let source = "import { Show } from 'solid-js';\nfunction Mailbox(props) {\n  const { inbox, address, pending } = props.inbox;\n  const busy = () => pending() !== null;\n  return <Show when={address()}>{inbox().status}{busy()}</Show>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["{ inbox, address, pending }"]);
    assert!(
        diagnostics[0]
            .message
            .contains("Destructuring `props.inbox` reads the prop"),
        "{}",
        diagnostics[0].message
    );
    assert!(diagnostics[0].message.contains("(`props.inbox.address`)"));
    // #104: `address` is an accessor still called in the JSX, which updates with its signal;
    // what goes stale is the member taken once: a new `props.inbox`, or a member replaced on it.
    assert_eq!(
        diagnostics[0].message,
        "Destructuring `props.inbox` reads the prop, and each member taken from it, once when the component runs: the JSX that uses `address` keeps the member read then, and never sees a new `props.inbox` from the parent nor a member replaced on it. Read the member where it is used (`props.inbox.address`)"
    );
    assert!(!diagnostics[0].message.contains("never sees a new value"));
    // `pending()` is called in a function of its own (`busy`): with the member absent, its
    // error would name `(0 , props.inbox.pending)` instead of `pending`. No fix (F1, #61).
    assert!(diagnostics[0].suggestions.is_empty());
    // Called in the JSX itself, each call stays unbound: `this` stays `undefined`.
    let source = "import { Show } from 'solid-js';\nfunction Mailbox(props) {\n  const { inbox, address } = props.inbox;\n  return <Show when={address()}>{inbox().status}</Show>;\n}";
    let source = format!("{source}{MAILBOX_SITE}");
    assert_eq!(
        fixed(RULE, &source),
        format!(
            "import {{ Show }} from 'solid-js';\nfunction Mailbox(props) {{\n  return <Show when={{(0, props.inbox.address)()}}>{{(0, props.inbox.inbox)().status}}</Show>;\n}}{MAILBOX_SITE}"
        )
    );
}

/// F1 (crates/solid_fuzz README, #61): a called local stays an unbound call, so the callee's
/// `this` stays `undefined`, and the compiler's plain zero-argument child (`{show()}`, which
/// inserts the callee itself) stays one. A call in a function of the component's own (a
/// handler) is not fixed: with the prop absent it throws a message naming the callee as written.
#[test]
fn a_called_local_stays_unbound() {
    // The called keys are the module's functions, passed plain: a key that follows a signal,
    // called in a child, would run its call again at each write (`{show()}` with `show={s()}`,
    // withheld below).
    let spinner = signal_site("<Spinner show={show} label={s()} />");
    let format = signal_site("<A format={format} value={s()} />");
    let tag = signal_site("<A tag={tag} value={s()} />");
    for (source, after) in [
        (
            format!("function show() {{}}\nfunction Spinner({{ show, label }}) {{ return <i>{{show()}}{{label}}</i>; }}{spinner}"),
            format!("function show() {{}}\nfunction Spinner(props) {{ return <i>{{(0, props.show)()}}{{props.label}}</i>; }}{spinner}"),
        ),
        (
            format!("function format() {{}}\nfunction A({{ format, value }}) {{ return <i title={{(format)(\"v\")}}>{{format?.(\"v\")}}{{value}}</i>; }}{format}"),
            format!("function format() {{}}\nfunction A(props) {{ return <i title={{((0, props.format))(\"v\")}}>{{(0, props.format)?.(\"v\")}}{{props.value}}</i>; }}{format}"),
        ),
        (
            format!("function tag() {{}}\nfunction A({{ tag, value }}) {{ return <i>{{tag`x`}}{{value}}</i>; }}{tag}"),
            format!("function tag() {{}}\nfunction A(props) {{ return <i>{{(0, props.tag)`x`}}{{props.value}}</i>; }}{tag}"),
        ),
        (
            "function address() {}\nfunction Mailbox(props) {\n  const { address } = props.inbox;\n  return <i>{address()}</i>;\n}\nexport const App = () => <Mailbox inbox={{ address: address }} />;".to_owned(),
            "function address() {}\nfunction Mailbox(props) {\n  return <i>{(0, props.inbox.address)()}</i>;\n}\nexport const App = () => <Mailbox inbox={{ address: address }} />;".to_owned(),
        ),
    ] {
        assert_eq!(fixed(RULE, &source), after, "{source}");
    }
    for source in [
        "function A({ onPick }) { return <button onClick={() => onPick()} />; }",
        "function A({ items, format }) { return <ul>{items.map((item) => <li>{format(item)}</li>)}</ul>; }",
        "function Auth(props) {\n  const { afterSubmit } = props.form;\n  return <form onSubmit={function () { afterSubmit(); }}>{afterSubmit}</form>;\n}",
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

#[test]
fn a_props_value_destructured_forms() {
    // An array pattern, a string key, a shorthand use, a merged props object.
    let source = "import { merge } from 'solid-js';\nfunction List(_props) {\n  const props = merge({ items: [] }, _props);\n  const [first, second] = props.items;\n  const { 'aria-label': label, tone } = props.style.text;\n  return <ul aria-label={label} style={{ tone }}>{first}{second.name}</ul>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(
        spans(source, &diagnostics),
        ["[first, second]", "{ 'aria-label': label, tone }"]
    );
    // The array pattern: reported, no fix, and no index read advised (#146: it iterates, and
    // nothing proves a prop's member an array; `props.items[0]` of a `Set` is `undefined`).
    assert!(diagnostics[0].suggestions.is_empty());
    assert!(
        diagnostics[0]
            .message
            .ends_with("Read the member where it is used"),
        "{}",
        diagnostics[0].message
    );
    // A merged props object: what `merge` reads at `style` is no render site's literal, so
    // nothing proves `style.text` a plain data path (#192, #195). The fix of a string key and a
    // shorthand use is below (`Row`).
    assert!(diagnostics[1].suggestions.is_empty());
    for source in [
        "function Tags(props) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}",
        "function Tags(props: { tags: Set<string> }) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}",
        "function Tags(props: { tags: string[] }) {\n  const [first, , third] = props.tags;\n  return <b>{first}{third}</b>;\n}",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(spans(source, &diagnostics).len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    let source = "function Row(props) {\n  const { 'aria-label': label, tone } = props.style;\n  return <i aria-label={label} style={{ tone }} />;\n}\nexport const App = () => <Row style={{ 'aria-label': \"l\", tone: \"t\" }} />;";
    assert_eq!(
        fixed(RULE, source),
        "function Row(props) {\n  return <i aria-label={props.style[\"aria-label\"]} style={{ tone: props.style.tone }} />;\n}\nexport const App = () => <Row style={{ 'aria-label': \"l\", tone: \"t\" }} />;"
    );
}

#[test]
fn a_props_value_destructured_without_a_fix() {
    for source in [
        // A rest, a default, a nested pattern, two declarators.
        "function A(props) { const { a, ...rest } = props.v; return <i>{a}{rest.b}</i>; }",
        "function A(props) { const { a = 1 } = props.v; return <i>{a}</i>; }",
        "function A(props) { const { a: { b } } = props.v; return <i>{b}</i>; }",
        "function A(props) { const { a } = props.v, c = 1; return <i>{a}{c}</i>; }",
        // A write, the root shadowed at a use.
        "function A(props) { let { a } = props.v; a = 2; return <i>{a}</i>; }",
        "function A(props) { const { a } = props.v; return <For each={props.rows}>{(props) => <i>{a}</i>}</For>; }",
        // `<local />` that `props.v["a-b"]` cannot spell.
        "function A(props) { const { a, 'a-b': Icon } = props.v; return <i>{a}<Icon /></i>; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

#[test]
fn a_props_value_destructured_not_reported() {
    for source in [
        // A component tag: the compiler creates it once either way.
        "function A(props) { const { Icon } = props.v; return <Icon />; }",
        // Its locals used only in handlers, effects, setup code or functions in the JSX.
        "function A(props) { const { save, close } = props.actions; return <button onClick={() => save()} on:keydown={close}>ok</button>; }",
        "import { createEffect } from 'solid-js';\nfunction A(props) { const { address } = props.inbox; createEffect(() => console.log(address())); return <div />; }",
        "function A(props) { const { label } = props.v; console.log(label); return <i>{() => label}</i>; }",
        "function A(props) { const { label } = props.v; return <i>{/*@static*/ label}</i>; }",
        // Snapshots on purpose, children.
        "function A(props) { const { a } = props.initialValues; return <i>{a}</i>; }",
        "function A(props) { const [first] = props.children; return <i>{first}</i>; }",
        // Not a prop's value: a call on props, an optional chain, another object, an inner block.
        "function A(props) { const { a } = props.get(); return <i>{a}</i>; }",
        "function A(props) { const { a } = props?.v; return <i>{a}</i>; }",
        "function A(props) { const { a } = other.v; return <i>{a}</i>; }",
        "function A(props) { if (x) { const { a } = props.v; return <i>{a}</i>; } return null; }",
        // Inside a memo or an effect, where destructuring re-runs.
        "import { createMemo } from 'solid-js';\nfunction A(props) { const v = createMemo(() => { const { item } = props.v; return item; }); return <i>{v()}</i>; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn the_props_object_derived_by_solid() {
    for (source, span) in [
        (
            "import { merge } from 'solid-js';\nfunction A(_props) { const props = merge({ a: 1 }, _props); const { a } = props; return <i>{a}</i>; }",
            "{ a }",
        ),
        (
            "import { splitProps } from 'solid-js';\nfunction A(props) { const [local, rest] = splitProps(props, ['a']); const { a } = local; return <i {...rest}>{a}</i>; }",
            "{ a }",
        ),
        (
            "import { omit } from 'solid-js';\nfunction A(props) { const rest = omit(props, 'a'); const { b } = rest; return <i>{b}</i>; }",
            "{ b }",
        ),
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(spans(source, &diagnostics), [span], "{source}");
    }
    // Not Solid's, or not of the props.
    assert_none(
        RULE,
        "import { merge } from 'lodash';\nfunction A(_props) { const props = merge({ a: 1 }, _props); const { a } = props; return <i>{a}</i>; }",
    );
    assert_none(
        RULE,
        "import { merge } from 'solid-js';\nfunction A(props) { const o = merge({ a: 1 }, other); const { a } = o; return <i>{a}</i>; }",
    );
}

#[test]
fn a_parameter_named_props_and_a_string_key() {
    let site = signal_site("<P props={s()} />");
    assert_eq!(
        fixed(
            RULE,
            &format!("const P = ({{ props }}) => <div>{{props}}</div>;{site}")
        ),
        format!("const P = (props) => <div>{{props.props}}</div>;{site}")
    );
    let site = signal_site("<Component a={s()} />");
    assert_eq!(
        fixed(
            RULE,
            &format!("const Component = ({{ ['a']: a }}) => <div a={{a}} />;{site}")
        ),
        format!("const Component = (props) => <div a={{props.a}} />;{site}")
    );
    // A `let` binding may be written: its render sites are not proven. Reported, no fix.
    let source = format!("let Component = ({{ ['a']: a }}) => <div a={{a}} />;{site}");
    assert!(check(RULE, &source)[0].suggestions.is_empty());
}

/// A component-shaped function called directly can still receive a reactive props object (an
/// accessor-bearing literal, or a props object passed on): destructuring it reads once, so the
/// diagnostic stays (PR #36 review §6).
#[test]
fn called_directly_with_reactive_props_still_reports() {
    for source in [
        "import { createSignal } from 'solid-js';\nfunction Card({ value }) { return <p>{value}</p>; }\nfunction App() { const [n, setN] = createSignal(1); const node = Card({ get value() { return n(); } }); return node; }",
        "function Card({ title }) { return <h1>{title}</h1>; }\nexport function Outer(props) { return Card(props); }",
        "function Card({ title }) { return <h1>{title}</h1>; }\nexport function Outer(props) { return Card({ ...props }); }",
        // Called with a fresh literal, and also rendered or passed on.
        "function Card({ title }) { return <h1>{title}</h1>; }\nexport const a = Card({ title: 'x' });\nexport const b = <Card title={t()} />;",
        "function Card({ title }) { return <h1>{title}</h1>; }\nexport const a = Card({ title: 'x' });\nexport const b = wrap(Card);",
    ] {
        assert_eq!(spans(source, &check(RULE, source)).len(), 1, "{source}");
    }
}

/// A parameter whose every value is a primitive written at the call: every use of the function
/// is a direct call whose arguments are primitive literals or object literals of them, and the
/// pattern binds each key directly (`FunctionUse::primitive_calls_only`). Each local holds what
/// `props.key` would, a value nothing changes, so destructuring loses nothing (the call-site proof
/// PR #36 asked for). Only this rule's parameter report reads it: the function stays a component
/// for every other rule (opus-pr116 B2).
#[test]
fn parameters_called_with_primitives_only() {
    for source in [
        // A direct call, never a tag (reported with a fix before).
        "function Card({ title }) { return <h1>{title}</h1>; }\nexport const node = Card({ title: 'static' });",
        "function Card({ title, n }) { return <h1>{title}{n}</h1>; }\nexport const a = Card({ title: 'a', n: 1 });\nexport const b = Card({ title: `b`, n: null });",
        "const rows = { item: ({ label }) => <li>{label}</li> };\nexport const first = rows.item({ label: 'a' });",
        // PR #36's handler call: a deliberate snapshot of a primitive.
        "function Toast({ msg }) { return <div>{msg}</div>; }\nexport function App() { return <button onClick={() => Toast({ msg: 'x' })}>x</button>; }",
    ] {
        assert_none(RULE, source);
    }
    for source in [
        // A value that is not a primitive literal (B2b, B2c), a nested pattern, a default.
        "function Card({ title }) { return <h1>{title}</h1>; }\nexport function App() { const c = Card({ title: t() }); return <div>{c}</div>; }",
        "import { createStore } from 'solid-js';\nconst [st] = createStore({ item: { label: 'a' } });\nfunction Card({ item: { label } }) { return <h1>{label}</h1>; }\nexport function App() { const c = Card({ item: st.item }); return <div>{c}</div>; }",
        "function B({ p: { label } }) { return <li>{label}</li>; }\nexport function Mid(props) { const b = B({ p: props }); return <ul>{b}</ul>; }",
        "function Card({ item: { label } }) { return <h1>{label}</h1>; }\nexport const c = Card({ item: 1 });",
        "function Card({ title = t() }) { return <h1>{title}</h1>; }\nexport const c = Card({});",
        // Rows (opus-pr116 B1): `.map` in JSX or in setup code, `<For>`, `mapArray`.
        "import { createSignal } from 'solid-js';\nfunction Row({ label }) { return <li>{label}</li>; }\nexport function List() { const [items] = createSignal([{ label: 'a' }]); return <ul>{items().map(Row)}</ul>; }",
        "function Row({ label }) { return <li>{label}</li>; }\nexport function App(props) { const rows = props.items.map(Row); return <ul>{rows}</ul>; }",
        "import { For } from 'solid-js';\nconst forms = { Compiled: ({ label }) => <li>{label}</li> };\nexport function List(props) { return <ul><For each={props.items}>{forms.Compiled}</For></ul>; }",
        "import { mapArray } from 'solid-js';\nconst Row = ({ label }) => <li>{label}</li>;\nexport function List(props) { const rows = mapArray(() => props.items, Row); return <ul>{rows()}</ul>; }",
        // Exported; called with a primitive and also passed on.
        "export function Row({ label }) { return <li>{label}</li>; }\nexport const r = Row({ label: 'a' });",
        "function Row({ label }) { return <li>{label}</li>; }\nexport const r = Row({ label: 'a' });\nexport const l = wrap(Row);",
        // The TanStack column's `cell`: the object goes to another module, which renders it.
        "const helper = createColumnHelper();\nexport const columns = [helper.accessor('name', { cell: ({ getValue }) => <b>{getValue()}</b> })];",
        // Unused.
        "function Card({ title }) { return <h1>{title}</h1>; }",
    ] {
        assert_eq!(spans(source, &check(RULE, source)).len(), 1, "{source}");
    }
}

/// #109: a function a proven Solid render site renders is a component whatever its name or
/// position: a lowercase key used as a member tag, or given to `<Dynamic component>`. Solid
/// 2.0.4 keeps the destructured value of `<rows.item />` stale
/// (`solid_equiv/tests/function_use.rs`).
#[test]
fn rendered_functions_are_components_whatever_their_name() {
    for source in [
        "const rows = { item: ({ label }) => <li>{label}</li> };\nexport function List(props) { return <ul><rows.item label={props.label} /></ul>; }",
        "import { Dynamic } from '@solidjs/web';\nconst icons = { close: ({ size }) => <svg width={size} /> };\nexport function Button(props) { return <Dynamic component={icons.close} size={props.size} />; }",
        "import { Dynamic } from '@solidjs/web';\nconst close = ({ size }) => <svg width={size} />;\nexport function Button(props) { return <Dynamic component={close} size={props.size} />; }",
        "import { createComponent } from 'solid-js';\nconst renderRow = ({ label }) => <li>{label}</li>;\nexport function List(props) { return createComponent(renderRow, { get label() { return props.label; } }); }",
    ] {
        assert_eq!(spans(source, &check(RULE, source)).len(), 1, "{source}");
    }
    // Not proven: `Dynamic` from elsewhere, a key written twice, an object that escapes.
    for source in [
        "import { Dynamic } from './dynamic';\nconst icons = { close: ({ size }) => <svg width={size} /> };\nexport function Button(props) { return <Dynamic component={icons.close} size={props.size} />; }",
        "const rows = { item: ({ label }) => <li>{label}</li>, item: ({ label }) => <p>{label}</p> };\nexport function List(props) { return <ul><rows.item label={props.label} /></ul>; }",
        "const rows = { item: ({ label }) => <li>{label}</li> };\nexport { rows };\nexport function List(props) { return <ul><rows.item label={props.label} /></ul>; }",
        "const rows = { item: ({ label }) => <li>{label}</li> };\nrows.item = other;\nexport function List(props) { return <ul><rows.item label={props.label} /></ul>; }",
    ] {
        assert_none(RULE, source);
    }
}

/// Review of #73/#65, blocker 1 (`Calls::data` per key): a signal getter installed on the
/// literal's object through an alias, read through the other spelling of a numeric key, passed
/// as a prop. The prop may change, so the destructured parameter is reported (7b34d563 was
/// silent; Solid 2.0.4 keeps the destructured `before` where `props.label` shows `after`).
#[test]
fn a_getter_behind_a_numeric_key_is_no_constant_prop() {
    for key in ["1000000000000000.25", "\"1000000000000000.2\""] {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';
const [label, setLabel] = createSignal('before');
export const update = () => setLabel('after');
const data = {{ {key}: {{ label: 'initial' }} }};
const member = data[\"1000000000000000.2\"];
Object.defineProperty(member, 'label', {{ get: label }});
function Child({{ label }}) {{ return <span>{{label}}</span>; }}
export function App() {{ return <Child label={{data[\"1000000000000000.2\"].label}} />; }}
"
        );
        assert_eq!(
            spans(&source, &check(RULE, &source)),
            ["{ label }"],
            "{source}"
        );
    }
}

/// #170: TypeScript keeps a local's narrowing inside a function created after it, and through an
/// aliased condition; a property read written in its place is narrowed only in the function
/// that tests it, and never through an alias. So the fix is withheld where a use it replaces
/// would lose a narrowing (`tsc` would fail on the fixed file), and where a use sits in a type
/// (`typeof local`). Every source here type-checks as written.
const NARROWED: &[&str] = &[
    // A test of the component's code, a use in a handler.
    "export function A({ first }: { first: string | number }) {\n  if (typeof first !== \"string\") return null;\n  return <b onClick={() => console.log(first.toUpperCase())}>{first}</b>;\n}",
    "export function B({ first }: { first?: string }) {\n  if (!first) return null;\n  return <b onClick={() => console.log(first.length)}>{first}</b>;\n}",
    "function assertStr(x: unknown): asserts x is string {\n  if (typeof x !== \"string\") throw new Error(\"no\");\n}\nexport function H({ first }: { first: string | number }) {\n  assertStr(first);\n  return <b onClick={() => console.log(first.toUpperCase())}>{first}</b>;\n}",
    "export function K({ first }: { first: Date | string }) {\n  return <i>{first instanceof Date && <b onClick={() => console.log(first.getTime())}>x</b>}{String(first)}</i>;\n}",
    "type P = { kind: \"n\"; value: number } | { kind: \"s\"; value: string };\nexport function M({ kind, value }: P) {\n  switch (kind) {\n    case \"n\":\n      return <b onClick={() => console.log(value.toFixed(1))}>{value}</b>;\n  }\n  return <i>{value}</i>;\n}",
    // An aliased condition: lost inline too.
    "export function E({ first }: { first: string | number }) {\n  const isStr = typeof first === \"string\";\n  return <b>{isStr ? first.toUpperCase() : null}</b>;\n}",
    "export function Pa({ first }: { first: string | number }) {\n  return <b onClick={() => { const ok = typeof first === \"string\"; if (ok) console.log(first.toUpperCase()); }}>{first}</b>;\n}",
    // A test in a handler, a use in a function inside it.
    "export function J({ first }: { first: string | number }) {\n  return <b onClick={() => { if (typeof first === \"string\") setTimeout(() => console.log(first.toUpperCase())); }}>{first}</b>;\n}",
    // `typeof local` in a type.
    "export function C({ first }: { first: string | undefined }) {\n  let copy: typeof first = undefined;\n  copy = first;\n  return <b>{first}{copy}</b>;\n}",
    // A prop's value destructured: the local narrowed, a sibling of a narrowed local, the
    // value narrowed before it was read, an index signature's member.
    "export function D(props: { inbox: { a: string | number } }) {\n  const { a } = props.inbox;\n  if (typeof a !== \"string\") return null;\n  return <b onClick={() => console.log(a.toUpperCase())}>{a}</b>;\n}",
    "type U = { kind: \"n\"; value: number } | { kind: \"s\"; value: string };\nexport function N(props: { inbox: U }) {\n  const { kind, value } = props.inbox;\n  if (kind !== \"n\") return null;\n  return <b onClick={() => console.log(value.toFixed(1))}>{value}</b>;\n}",
    "export function F(props: { inbox?: { a: string } }) {\n  if (!props.inbox) return null;\n  const { a } = props.inbox;\n  return <b onClick={() => console.log(a.length)}>{a}</b>;\n}",
    "type Q = { kind: \"a\"; inbox: { a: string } } | { kind: \"b\"; inbox: { a: number } };\nexport function L(props: Q) {\n  if (props.kind !== \"a\") return null;\n  const { a } = props.inbox;\n  return <b onClick={() => console.log(a.toUpperCase())}>{a}</b>;\n}",
    "export function O(props: { labels: Record<string, string> }) {\n  const { title } = props.labels;\n  if (!title) return null;\n  return <b onClick={() => console.log(title.length)}>{title}</b>;\n}",
    // The pre-PR review's (crates/solid_fuzz/fixes/no-destructure-*.tsx). An assertion given
    // a condition, called optionally, given a destructured discriminant's comparison, an `in`
    // test.
    "function assert(ok: unknown): asserts ok {\n  if (!ok) throw new Error();\n}\nexport function V({ value }: { value: string | number }) {\n  assert(typeof value === \"string\");\n  return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;\n}",
    "function assertString(v: unknown): asserts v is string {\n  if (typeof v !== \"string\") throw new Error();\n}\nconst maybe: ((v: unknown) => asserts v is string) | undefined = assertString;\nexport function V({ value }: { value: string | number }) {\n  maybe?.(value);\n  return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;\n}",
    "function assert(ok: unknown): asserts ok {\n  if (!ok) throw new Error();\n}\ntype U = { kind: \"s\"; value: string } | { kind: \"n\"; value: number };\nexport function V(props: { inbox: U }) {\n  const { kind, value } = props.inbox;\n  assert(kind === \"s\");\n  return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;\n}",
    "function assert(ok: unknown): asserts ok {\n  if (!ok) throw new Error();\n}\nexport function V(props: { inbox: { value: { s: string } | { n: number } } }) {\n  const { value } = props.inbox;\n  assert(\"s\" in value);\n  return <b onClick={() => console.log(value.s.length)}>{value.s}</b>;\n}",
    // A test before the loop's own in source order: a `do`'s body, a `for`'s initializer.
    "export function V({ value }: { value: string | number }) {\n  do {\n    if (typeof value !== \"string\") break;\n    return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;\n  } while (Math.random() > 0.5);\n  return <b>{value}</b>;\n}",
    "export function V({ value }: { value: string | number }) {\n  for (const text = typeof value === \"string\" ? () => value.toUpperCase() : () => \"\"; Math.random() > 0.5; ) {\n    return <b>{text()}{value}</b>;\n  }\n  return <b>{value}</b>;\n}",
    // An assignment under the source, before or after the destructuring.
    "export function V(props: { inbox: { value: string } | { value: number }; replacement: { value: string } }) {\n  props.inbox = props.replacement;\n  const { value } = props.inbox;\n  return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;\n}",
    "export function V(props: { inbox: { value: string } | { value: number } }) {\n  if (typeof props.inbox.value !== \"string\") return null;\n  const { value } = props.inbox;\n  props.inbox = { value: 42 };\n  return <b>{value.toUpperCase()}</b>;\n}",
    // A destructured discriminant narrows the object it was taken from.
    "type U = { kind: \"s\"; value: string } | { kind: \"n\"; value: number };\nexport function V({ item }: { item: U }) {\n  const { kind } = item;\n  if (kind !== \"s\") return null;\n  return <b onClick={() => console.log(item.value.toUpperCase())}>{item.value}</b>;\n}",
    "type U = { kind: \"s\"; value: string } | { kind: \"n\"; value: number };\nexport function V(props: { inbox: U }) {\n  const { kind } = props.inbox;\n  if (kind !== \"s\") return null;\n  const { value } = props.inbox;\n  return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;\n}",
    // A `this is` predicate on props proven not a union.
    "interface P { inbox: { value: string | number }; ready(): this is { inbox: { value: string } } }\nexport function V(props: P) {\n  if (!props.ready()) return null;\n  const { value } = props.inbox;\n  return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;\n}",
];

#[test]
fn a_narrowing_the_fix_would_lose_withholds_it() {
    for source in NARROWED {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}\n{diagnostics:#?}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

#[test]
fn a_narrowing_the_fix_keeps_leaves_it() {
    let i = signal_site("<I first={s()} />");
    // A use in a handler keeps the fix only where the key does not follow a signal (#224):
    // `first` constant, `n` the signal's read rendered.
    let j = signal_site("<J first=\"x\" n={s()} />");
    for (source, fixed_source) in [
        // Narrowed in place, or in the handler that uses it.
        (
            format!("function I({{ first }}: {{ first: string | number }}) {{\n  return <b>{{typeof first === \"string\" ? first : \"n\"}}</b>;\n}}{i}"),
            format!("function I(props: {{ first: string | number }}) {{\n  return <b>{{typeof props.first === \"string\" ? props.first : \"n\"}}</b>;\n}}{i}"),
        ),
        (
            format!("function J({{ first, n }}: {{ first: string | number; n: string }}) {{\n  return <b onClick={{() => {{ if (typeof first === \"string\") console.log(first.toUpperCase()); }}}}>{{first}}{{n}}</b>;\n}}{j}"),
            format!("function J(props: {{ first: string | number; n: string }}) {{\n  return <b onClick={{() => {{ if (typeof props.first === \"string\") console.log(props.first.toUpperCase()); }}}}>{{props.first}}{{props.n}}</b>;\n}}{j}"),
        ),
        // A test of another prop, the props' type proven not a union.
        (
            "function D(props: { busy: boolean; inbox: { a: string } }) {\n  if (props.busy) return null;\n  const { a } = props.inbox;\n  return <b onClick={() => console.log(a)}>{a}</b>;\n}\nexport const App = () => <D busy={false} inbox={{ a: \"x\" }} />;".to_owned(),
            "function D(props: { busy: boolean; inbox: { a: string } }) {\n  if (props.busy) return null;\n  return <b onClick={() => console.log(props.inbox.a)}>{props.inbox.a}</b>;\n}\nexport const App = () => <D busy={false} inbox={{ a: \"x\" }} />;".to_owned(),
        ),
    ] {
        assert_eq!(fixed(RULE, &source), fixed_source);
    }
    // A file TypeScript does not check: nothing to keep. (Rendered with a signal's read: the
    // fix is offered where nothing narrows.)
    // `first`, used in a handler, constant (#224); `n` the signal's read rendered.
    let narrowed = format!(
        "{}{}",
        NARROWED[0]
            .replacen("export function", "function", 1)
            .replacen(
                "({ first }: { first: string | number })",
                "({ first, n }: { first: string | number; n: string })",
                1
            )
            .replacen("{first}</b>", "{first}{n}</b>", 1),
        signal_site("<A first=\"x\" n={s()} />")
    );
    assert!(narrowed.contains("{first}{n}</b>"), "{narrowed}");
    assert!(check(RULE, &narrowed)[0].suggestions.is_empty());
    let source = format!("// @ts-nocheck\n{narrowed}");
    let diagnostics = check(RULE, &source);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].suggestions.len(), 1, "{source}");
    // A pragma TypeScript versions read apart (6 checks the file, 7 does not; 6 does not, 7
    // does): as in a checked file.
    for pragma in [
        "// @ts-nocheck2",
        "//\u{a0}@ts-nocheck",
        "// @ts-nochec\u{212a}",
    ] {
        let source = format!("{pragma}\n{narrowed}");
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1);
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

/// #170's cost: what the tests narrow is read once per fix. A test inside another (a
/// left-nested `&&` chain of n, `?:` tests inside an `if`'s) is read with it, not again; each
/// `const`'s initializer once, and a chain of n `const`s each reading the one before is followed
/// once per test that reads it, at most `ALIASES` deep; n tests and n uses in handlers cost a
/// lookup each. Linear work.
#[test]
fn the_narrowing_costs_linear_work() {
    let site = signal_site("<A first={s()} />");
    let nested = |n: usize| {
        let chain = (0..n).fold("first".to_owned(), |test, i| format!("({test} && x{i})"));
        let declared: String = (0..n)
            .map(|i| format!("const x{i} = props0 + {i};\n"))
            .collect();
        format!(
            "const props0 = 1;\n{declared}function A({{ first }}: {{ first: string }}) {{\n  if ({chain}) console.log(1);\n  return <b>{{first}}</b>;\n}}\n{site}"
        )
    };
    let aliases = |n: usize| {
        let consts: String = (0..n)
            .map(|i| {
                let before = if i == 0 {
                    "first".to_owned()
                } else {
                    format!("c{}", i - 1)
                };
                format!("  const c{i} = {before} !== \"\";\n")
            })
            .collect();
        let tests: String = (0..n)
            .map(|i| format!("  if (c{i}) console.log({i});\n"))
            .collect();
        format!(
            "function A({{ first }}: {{ first: string }}) {{\n{consts}{tests}  return <b>{{first}}</b>;\n}}\n{site}"
        )
    };
    // Uses in handlers keep the fix where the key does not follow a signal (#224): `first`
    // constant, `label` the signal's read rendered.
    let handled = signal_site("<A first=\"x\" label={s()} />");
    let handlers = |n: usize| {
        let tests: String = (0..n)
            .map(|i| format!("  if (globalThis.n === {i}) console.log({i});\n"))
            .collect();
        let uses: String = (0..n)
            .map(|i| format!("<i onClick={{() => console.log(first, {i})}}>{{String(first)}}</i>"))
            .collect();
        format!(
            "function A({{ first, label }}: {{ first: string; label: string }}) {{\n{tests}  return <b>{uses}{{label}}</b>;\n}}\n{handled}"
        )
    };
    // #170 review: n aliases of one comma-separated declaration, all read by one test: each
    // found by binary search (the statement, then its declarator), not a scan per alias.
    let comma = |n: usize| {
        let declared: Vec<String> = (0..n)
            .map(|i| format!("c{i} = Math.random() > 0.5"))
            .collect();
        let test: Vec<String> = (0..n).map(|i| format!("c{i}")).collect();
        format!(
            "const {};\nfunction A({{ first }}: {{ first: string }}) {{\n  if ({}) console.log(1);\n  return <b>{{first}}</b>;\n}}\n{site}",
            declared.join(", "),
            test.join(" && ")
        )
    };
    let measure = |source: &String| check(RULE, source).len();
    support::scaling::assert_linear("narrowing: a nested test of n", 16, nested, measure);
    support::scaling::assert_linear("narrowing: n aliases in a chain", 64, aliases, measure);
    support::scaling::assert_linear("narrowing: n tests, n handlers", 64, handlers, measure);
    support::scaling::assert_linear(
        "narrowing: n aliases of one declaration",
        64,
        comma,
        measure,
    );
    // Each gets its fix or not as the narrowing says: `first` is narrowed by the nested test
    // (no use in a function), through the aliases (withheld), and not at all in `handlers`.
    for (source, fixes) in [
        (nested(3), 1),
        (aliases(3), 0),
        (handlers(3), 1),
        (comma(3), 1),
    ] {
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert_eq!(diagnostics[0].suggestions.len(), fixes, "{source}");
    }
}

/// #170 round 2 review: a write the moved reads could see withholds the fix in every file,
/// checked or not (`// @ts-nocheck`, `.jsx`): any member written (an assignment of any kind,
/// `++`/`--`, a destructuring assignment, a `for…of`/`for…in` head), since the object may be
/// the props, a props member or an alias of either; a `delete`; a props object's binding
/// written. TypeScript narrows by what is assigned (the `for…of` head below made
/// `value.toUpperCase()` a TS2339 after the fix), and the moved read sees the new value (SSR
/// rendered `<b>BEFORE</b>`, then threw after the fix).
#[test]
fn a_write_the_reads_could_see_withholds_the_fix() {
    let writes = [
        // The review's reproducer: a `for…of` head writes the prop.
        "export function View(props: { inbox: { value: string } | { value: number } }) {\n  if (typeof props.inbox.value !== \"string\") return null;\n  const { value } = props.inbox;\n  for (props.inbox of [{ value: 42 }]) {\n    return <b>{value.toUpperCase()}</b>;\n  }\n  return <b>{value}</b>;\n}",
        // A `for…in` head writes a member that narrows a number-or-string property.
        "export function View(props: { inbox: { value: string | number; key: string } }) {\n  const { value } = props.inbox;\n  for (props.inbox.key in { a: 1 }) {\n    return <b>{value}</b>;\n  }\n  return <b>{value}</b>;\n}",
        // A direct write, before or after the destructuring.
        "export function View(props: { inbox: { value: string } }) {\n  const { value } = props.inbox;\n  props.inbox = { value: \"after\" };\n  return <b>{value}</b>;\n}",
        "export function View(props: { inbox: { value: string } }) {\n  const { value } = props.inbox;\n  props.inbox.value = \"after\";\n  return <b>{value}</b>;\n}",
        // Through an alias of a props member.
        "export function View(props: { inbox: { value: string } }) {\n  const { value } = props.inbox;\n  const alias = props.inbox;\n  alias.value = \"after\";\n  return <b>{value}</b>;\n}",
        "export function View(props: { inbox: { value: string } }) {\n  const { value } = props.inbox;\n  const box = props;\n  box.inbox[\"value\"] = \"after\";\n  return <b>{value}</b>;\n}",
        // A compound assignment, an update, a destructuring assignment, a `delete`.
        "export function View(props: { inbox: { value: string } }) {\n  const { value } = props.inbox;\n  props.inbox.value += \"!\";\n  return <b>{value}</b>;\n}",
        "export function View(props: { inbox: { value: string; n: number } }) {\n  const { value } = props.inbox;\n  props.inbox.n++;\n  return <b>{value}</b>;\n}",
        "export function View(props: { inbox: { value: string } }) {\n  const { value } = props.inbox;\n  ({ value: props.inbox.value } = { value: \"after\" });\n  return <b>{value}</b>;\n}",
        "export function View(props: { inbox: { value?: string } }) {\n  const { value } = props.inbox;\n  delete props.inbox.value;\n  return <b>{value}</b>;\n}",
        // In a handler.
        "export function View(props: { inbox: { value: string } }) {\n  const { value } = props.inbox;\n  return <b onClick={() => { props.inbox.value = \"after\"; }}>{value}</b>;\n}",
        // The parameter form: a member of a destructured local written, or any member.
        "export function View({ value }: { value: { text: string } }) {\n  value.text = \"after\";\n  return <b>{value.text}</b>;\n}",
        "const box = { n: 0 };\nexport function View({ value }: { value: string }) {\n  box.n++;\n  return <b>{value}</b>;\n}",
    ];
    for source in writes {
        for header in ["", "// @ts-nocheck\n"] {
            let source = format!("{header}{source}");
            let diagnostics = check(RULE, &source);
            assert_eq!(diagnostics.len(), 1, "{source}");
            assert!(diagnostics[0].suggestions.is_empty(), "{source}");
        }
    }
    // JavaScript, no types.
    for source in [
        "export function View(props) {\n  const { value } = props.inbox;\n  for (props.inbox of [{ value: 42 }]) {}\n  return <b>{value}</b>;\n}",
        "export function View(props) {\n  const { value } = props.inbox;\n  const alias = props.inbox;\n  alias.value = \"after\";\n  return <b>{value}</b>;\n}",
    ] {
        let diagnostics = check_in(RULE, source, false, solid_kernel::SourceType::jsx());
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    // Controls: writes to plain locals only, and a declaration in a loop head, keep the fix.
    for source in [
        "function View(props: { inbox: { value: string } }) {\n  const { value } = props.inbox;\n  let n = 0;\n  n += 1;\n  for (const x of [1]) n = x;\n  return <b>{value}{n}</b>;\n}\nexport const App = () => <View inbox={{ value: \"v\" }} />;".to_owned(),
        format!(
            "function View({{ value }}: {{ value: string }}) {{\n  let count = 0;\n  count++;\n  return <b>{{value}}{{count}}</b>;\n}}{}",
            signal_site("<View value={s()} />")
        ),
    ] {
        for header in ["", "// @ts-nocheck\n"] {
            let source = format!("{header}{source}");
            let diagnostics = check(RULE, &source);
            assert_eq!(diagnostics.len(), 1, "{source}");
            assert_eq!(diagnostics[0].suggestions.len(), 1, "{source}");
        }
    }
}

/// #181: the member fix moves each read from the destructuring to its use, so code given an
/// object that read goes through may change what the moved read sees:
/// `Object.assign(props.inbox, { value: "after" })` makes `props.inbox.value` read `"after"`
/// where `value` held `"before"` (`solid_equiv/tests/no_destructure.rs`). A hand-off of a value
/// at a path strictly above a local's withholds the fix: an ancestor (`props.inbox` above
/// `inbox.value`), or the props themselves, above every local. No call is known to leave its
/// arguments alone. The report stays.
#[test]
fn a_value_handed_on_above_a_local_withholds_the_fix() {
    let mailbox = |code: &str| {
        format!(
            "import {{ For, createStore }} from 'solid-js';\nfunction Mailbox(props) {{\n  const {{ value }} = props.inbox;\n  {code}\n  return <p>{{value}}</p>;\n}}{MAILBOX_SITE}"
        )
    };
    // The suggestions of the report on `{ value }`, which must be reported once.
    let suggestions = |source: &str| {
        let diagnostics = check(RULE, source);
        let at: Vec<_> = diagnostics
            .iter()
            .filter(|diagnostic| {
                &source[diagnostic.span.start as usize..diagnostic.span.end as usize] == "{ value }"
            })
            .collect();
        assert_eq!(at.len(), 1, "{source}\n{diagnostics:#?}");
        at[0].suggestions.len()
    };
    let mut withheld: Vec<String> = [
        // The issue's reproducers: the member's object, the props, a store's setter.
        "Object.assign(props.inbox, { value: 'after' });",
        "mutate(props.inbox);",
        "mutate(props);",
        "const [s, setS] = createStore({}); setS('box', props.inbox); setS('box', 'value', 'after');",
        "Object.defineProperty(props, 'inbox', { value: {} });",
        // A spread, `.call`, `.apply`, `Reflect.apply`.
        "mutate(...[props.inbox]);",
        "mutate.call(null, props.inbox);",
        "mutate.apply(null, [props.inbox]);",
        "Reflect.apply(mutate, null, [props.inbox]);",
        // A method's receiver, at any depth: `this` is the member's object, or the props.
        "props.inbox.reset();",
        "props.inbox?.reset();",
        "(props.inbox.reset)();",
        "props.inbox.reset.call(props.inbox);",
        "props.onOpen();",
        // `new`, a tagged template's part or receiver.
        "new Draft(props.inbox);",
        "tag`${props.inbox}`;",
        "props.inbox.tag`x`;",
        // Through an alias, a local, a function's return, a literal, a handler, an inner
        // declaration, an assignment, a loop.
        "const box = props.inbox; const done = Object.assign(box, { value: 'after' });",
        "const { inbox } = props; const done = mutate(inbox);",
        "const get = () => props.inbox; Object.assign(get(), { value: 'after' });",
        "function get() { return props.inbox; } Object.assign(get(), { value: 'after' });",
        "mutate({ box: props.inbox });",
        "mutate(flag ? props.inbox : other);",
        "mutate(other || props.inbox);",
        "const onClick = () => mutate(props.inbox);",
        "if (flag) { const box = props.inbox; const done = mutate(box); }",
        "let box; box = props.inbox;",
        "for (const item of [props.inbox]) {}",
        // A computed key, a literal: the path they hide counts as the shorter one.
        "mutate(props[key]);",
        "mutate(props.inbox[key]);",
        "const o = { box: props.inbox }; mutate(o.box);",
        "const { ...rest } = props; const done = mutate(rest);",
        // No built-in is proven to leave its argument alone.
        "String(props.inbox);",
        "JSON.stringify(props);",
        // A `var` declared again: the second is no props object Solid derives.
        "var box = props.inbox; var box = mutate(props.inbox);",
        // `await` (its `then`), an array pattern (its iterator), `using` (its disposer).
        "const load = async () => { await props.inbox; };",
        "const [first] = props.inbox;",
        "const { inbox: [first] } = props;",
        "const box = props.inbox; const [first] = box;",
        "using handle = props.inbox;",
        // A conversion (`toString`, `Symbol.toPrimitive`) of the member's object or the props.
        "log(`${props.inbox}`);",
        "log('' + props.inbox);",
        "log(+props.inbox);",
        "log(props.inbox < 1);",
        "log(props.inbox == 'x');",
        "log(props.inbox in table);",
        "log(table[props.inbox]);",
        "log(item instanceof props.inbox);",
        "log(props.inbox instanceof Draft);",
        // A computed key: an object literal's, a method's, a pattern's, a class field's.
        "log({ [props.inbox]: 1 });",
        "log({ [props.inbox]() {} });",
        "const { [props.inbox]: x } = table;",
        "class K { [props.inbox] = 1; }",
        "let text = ''; text += props.inbox;",
        "let box = props.inbox; box += '';",
        "let box = props.inbox; box++;",
        "let box = props.inbox; --box;",
        "log(`${props}`);",
        // A direct `eval`: it may name anything.
        "eval(code);",
        // A member written, updated or deleted, through an alias too. These seven are withheld on
        // the base already (#182: any member write or `delete` withholds every fix).
        "props.inbox.value = 'after';",
        "const box = props.inbox; box.value = 'after';",
        "const box = props.inbox; box.count++;",
        "const box = props.inbox; delete box.value;",
        "const box = props.inbox; [box.value] = ['after'];",
        "const p = props; p.inbox.value = 'after';",
        "const { inbox } = props; inbox.value = 'after';",
    ]
    .iter()
    .map(|code| mailbox(code))
    .collect();
    // JSX: a component's prop, spread or child (Solid's own included), a `ref`, a directive, a
    // custom element's property, an event handler's data.
    let jsx = |jsx: &str| {
        format!(
            "import {{ For }} from 'solid-js';\nfunction Mailbox(props) {{\n  const {{ value }} = props.inbox;\n  return <p>{{value}}{jsx}</p>;\n}}{MAILBOX_SITE}"
        )
    };
    withheld.extend(
        [
            "<Editor inbox={props.inbox} />",
            "<Editor {...props.inbox} />",
            "<Editor {...props} />",
            "<Editor>{props.inbox}</Editor>",
            "<For each={[props.inbox]}>{(item) => <i>{item.value}</i>}</For>",
            "<div ref={props.inbox} />",
            "<div use:draft={props.inbox} />",
            "<div prop:draft={props.inbox} />",
            "<inbox-view draft={props.inbox} />",
            "<button onClick={[mutate, props.inbox]} />",
            // An event handler object: its `handleEvent` runs with `this` the object.
            "<button onClick={props.inbox} />",
            "<button on:click={props.inbox} />",
            // A native element's spread sets each member: a handler object, an attribute.
            "<button {...{ onClick: props.inbox }} />",
            "<button {...props} />",
            // A member tag: the server build calls it as a method of its object.
            "<props.inbox.View />",
            "<props.View />",
            // A member tag of the props at any depth: withheld too, the provenance not proven
            // there (conservative).
            "<props.other.View />",
            "<props.inbox.value.View />",
        ]
        .map(jsx),
    );
    for source in &withheld {
        assert_eq!(suggestions(source), 0, "{source}");
    }
    // The local's own value, a value below it or beside it: the code gets the object the moved
    // read returns too. The fix stays.
    let mut kept: Vec<String> = [
        "mutate(value);",
        "value.reset();",
        "console.error(value);",
        "String(value);",
        "mutate(value.deep);",
        "mutate(props.other);",
        "mutate(props.inbox.other);",
        "props.list.sort();",
        "props.inbox.other.reset();",
        "const copy = [...props.list];",
        // (Not as a statement: #170 reads a statement call's argument as a possible assertion.)
        "const { other } = props.inbox; const done = mutate(other);",
        "const box = props.inbox.other; const done = mutate(box);",
        // The local's own value converted or awaited, a sibling's, a member compared.
        "log(`${value}`);",
        "log(`${props.inbox.value}`);",
        "log(props.inbox.value + 1);",
        "log(props.inbox === other);",
        "log(props.inbox == null);",
        "log({ [props.inbox.value]: 1 });",
        "log({ inbox: 1 });",
        "const load = async () => { await value; };",
        "const [first] = props.list;",
    ]
    .iter()
    .map(|code| mailbox(code))
    .collect();
    kept.extend(
        [
            "<Editor value={value} />",
            "<Editor other={props.other} />",
            "<For each={props.list}>{(item) => <i>{item}</i>}</For>",
            "<div ref={props.inbox.el} />",
            "<button onClick={props.onOpen} />",
            // A native spread of the member's own value: its members are below the local's.
            "<button {...props.inbox.value} />",
            "<button {...value} />",
            "<button {...props.other} />",
        ]
        .map(jsx),
    );
    let bad: Vec<_> = kept.iter().filter(|s| suggestions(s) != 1).collect();
    assert!(bad.is_empty(), "{bad:#?}");
    // Two members: an ancestor of one withholds that one's fix alone; the props themselves
    // withhold both.
    let two = |code: &str| {
        format!(
            "function Mailbox(props) {{\n  const {{ value }} = props.inbox;\n  const {{ name }} = props.user;\n  {code}\n  return <p>{{value}}{{name}}</p>;\n}}{MAILBOX_SITE}"
        )
    };
    let fixes = |source: &str| -> Vec<usize> {
        check(RULE, source)
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect()
    };
    assert_eq!(fixes(&two("mutate(props.inbox);")), [0, 1]);
    assert_eq!(fixes(&two("mutate(props.user);")), [1, 0]);
    assert_eq!(fixes(&two("mutate(props);")), [0, 0]);
    assert_eq!(fixes(&two("props.onOpen();")), [0, 0]);
    assert_eq!(fixes(&two("mutate(value, name);")), [1, 1]);
    // A deeper member: each key above it counts.
    let deep = format!(
        "function Mailbox(props) {{\n  const {{ value }} = props.inbox.draft;\n  mutate(props.inbox);\n  return <p>{{value}}</p>;\n}}{MAILBOX_SITE}"
    );
    assert_eq!(fixes(&deep), [0]);
    // The parameter form (#192, #195): each moved read runs the parent's expression again, so
    // the fix is offered only where every key is the same value, the same object, at every read
    // until a reactive write: every render site this module's tag, passing a value read once, a
    // constant that builds no object, or a signal's read. Whatever the component does with the
    // locals, read only or handed on. Given to a component (`<ErrorComponent error={inbox} />`,
    // `<For each={inbox}>`), which may read it again after a signal write, a signal's read
    // is withheld (#224): `late`.
    let components = [
        (
            "function A({ inbox, label }) { return <p>{inbox ? 'y' : 'n'}{label}</p>; }",
            false,
        ),
        (
            "function A({ inbox, label }) { mutate(inbox); return <p>{inbox ? 'y' : 'n'}{label}</p>; }",
            false,
        ),
        (
            "function A({ inbox, label }) { inbox.sort(); return <p>{inbox ? 'y' : 'n'}{label}</p>; }",
            false,
        ),
        (
            "function A({ inbox, label }) { console.error(inbox); return <><ErrorComponent error={inbox} />{label}</>; }",
            true,
        ),
        (
            "function A({ inbox, label }) { return <ul><For each={inbox}>{(item) => <li>{item}</li>}</For>{label}</ul>; }",
            true,
        ),
        (
            "function A({ inbox, label }) { const copy = { ...inbox }; return <p>{inbox ? 'y' : 'n'}{label}</p>; }",
            false,
        ),
        (
            "function A({ inbox, label }) { const initial = inbox; return <p title={initial}>{label}</p>; }",
            false,
        ),
    ];
    for (component, late) in components {
        for (tag, expected) in [
            // No render site seen: the parent may pass anything.
            ("", 0),
            // Read once, a literal read once, a signal's read.
            ("<A inbox={INBOX} label={s()} />", 1),
            ("<A inbox={{ value: v }} label={s()} />", 1),
            ("<A inbox={s()} label={s()} />", usize::from(!late)),
            // Computed at each read: a new object, a call of unknown effect.
            ("<A inbox={list().filter(Boolean)} label={s()} />", 0),
            ("<A inbox={{ value: v() }} label={s()} />", 0),
            ("<A inbox={[CONFIG.a]} label={s()} />", 0),
            ("<A inbox={<b>x</b>} label={s()} />", 0),
            ("<A inbox={BOX.inner} label={s()} />", 0),
            ("<A inbox={INBOX} label={label()} />", 0),
            (
                "<><A inbox={INBOX} label={s()} /><A inbox={{ value: v() }} label={s()} /></>",
                0,
            ),
        ] {
            let site = if tag.is_empty() {
                String::new()
            } else {
                signal_site(tag)
            };
            let source = format!(
                "const CONFIG = {{ a: 1 }};\nconst BOX = {{ inner: 'x' }};\nexport const swap = () => {{ BOX.inner = 'y'; }};\n{component}{site}"
            );
            assert_eq!(fixes(&source), [expected], "{source}");
        }
        // Exported too: a site not seen.
        let source = format!(
            "{component}{}\nexport {{ A }};",
            signal_site("<A inbox={INBOX} label={s()} />")
        );
        assert_eq!(fixes(&source), [0], "{source}");
    }
    // Calls given no value of the props, a value read and kept nowhere: the fix stays, as
    // written.
    for (code, after) in [
        ("console.log('x');", "console.log('x');"),
        (
            "log(`${props.inbox.value}`);",
            "log(`${props.inbox.value}`);",
        ),
        ("const n = props.count + 1;", "const n = props.count + 1;"),
        (
            "if (props.inbox.ready === true) start();",
            "if (props.inbox.ready === true) start();",
        ),
        ("mutate(value);", "mutate(props.inbox.value);"),
    ] {
        let source = format!(
            "function Mailbox(props) {{\n  const {{ value }} = props.inbox;\n  {code}\n  return <p>{{value}}</p>;\n}}{MAILBOX_SITE}"
        );
        assert_eq!(
            fixed(RULE, &source),
            format!(
                "function Mailbox(props) {{\n  {after}\n  return <p>{{props.inbox.value}}</p>;\n}}{MAILBOX_SITE}"
            ),
            "{source}"
        );
    }
    // The props merged by Solid: what `merge` reads at `inbox` is no render site's literal
    // (#192, #195). Reported, no fix.
    let source = format!(
        "import {{ merge }} from 'solid-js';\nfunction Mailbox(_props) {{\n  const props = merge({{ inbox: {{}} }}, _props);\n  const {{ value }} = props.inbox;\n  return <p>{{value}}</p>;\n}}{MAILBOX_SITE}"
    );
    assert_eq!(fixes(&source), [0]);
}

/// #200: a dynamic `import()` converts its specifier to a string (`inbox.toString`, `this`
/// `inbox`): above a local, it withholds the fix. An object literal's spread copies the value's
/// members, not the value: handing the literal on hands on what is below the value, as a native
/// element's spread does, so it withholds a deeper local's fix and keeps the member's own.
#[test]
fn an_import_specifier_and_an_object_spread_hand_on_what_they_reach() {
    // The suggestion counts of the report on `{ value }` (shallow, `inbox.value`) and on
    // `{ text }` (deep, `inbox.value.text`), each in a component of its own.
    let counts = |code: &str| -> [usize; 2] {
        let one = |local: &str, from: &str| {
            let name = &local[2..local.len() - 2];
            let source = format!(
                "function Mailbox(props) {{\n  const {local} = {from};\n  {code}\n  return <p>{{{name}}}</p>;\n}}{MAILBOX_SITE}"
            );
            let diagnostics = check(RULE, &source);
            let at: Vec<_> = diagnostics
                .iter()
                .filter(|diagnostic| {
                    &source[diagnostic.span.start as usize..diagnostic.span.end as usize] == local
                })
                .collect();
            assert_eq!(at.len(), 1, "{source}\n{diagnostics:#?}");
            at[0].suggestions.len()
        };
        [
            one("{ value }", "props.inbox"),
            one("{ text }", "props.inbox.value"),
        ]
    };
    for (code, expected) in [
        // The specifier, above both locals; the member's own value, above the deep one only.
        ("const load = () => import(props.inbox);", [0, 0]),
        (
            "const load = () => import(flag ? props.inbox : './x');",
            [0, 0],
        ),
        ("const load = () => import(props);", [0, 0]),
        ("const load = () => import(props.inbox.value);", [1, 0]),
        ("const load = () => import(props.inbox.value.text);", [1, 1]),
        ("const load = () => import(props.other);", [1, 1]),
        // The options are only read: `with`, then the attributes' own members.
        ("const load = () => import('./x', props.inbox);", [1, 1]),
        // An object literal's spread: the members of `inbox`, above `text`, not `value`.
        ("const done = mutate({ ...props.inbox });", [1, 0]),
        ("const done = mutate({ a: 1, ...props.inbox });", [1, 0]),
        (
            "const done = mutate({ ...(flag ? props.inbox : {}) });",
            [1, 0],
        ),
        ("const done = mutate({ ...{ ...props.inbox } });", [1, 0]),
        ("const done = mutate({ ...props.inbox.value });", [1, 1]),
        ("const done = mutate({ ...props });", [0, 0]),
        // A value held whole beside the spread, or a spread whose path a key hides: as before.
        (
            "const done = mutate({ ...props.other, box: props.inbox });",
            [0, 0],
        ),
        ("const done = mutate({ ...{ a: props.inbox } });", [0, 0]),
        ("const done = mutate({ ...[props.inbox] });", [0, 0]),
        ("const done = mutate({ ...props.inbox[key] });", [0, 0]),
        ("const done = mutate({ ...props[key] });", [0, 0]),
        // Bound first: the binding stands for the value, as before.
        (
            "const copy = { ...props.inbox }; const done = mutate(copy);",
            [0, 0],
        ),
        // A native element's spread of a spread: the members of `inbox`, as its own spread.
        ("const view = <button {...{ ...props.inbox }} />;", [1, 0]),
        ("const view = <button {...props.inbox} />;", [1, 0]),
        (
            "const view = <button {...{ onClick: props.inbox }} />;",
            [0, 0],
        ),
        ("const view = <Editor {...{ ...props.inbox }} />;", [1, 0]),
    ] {
        assert_eq!(counts(code), expected, "{code}");
    }
}

/// #192, #195: the member fix moves `props.inbox.value` from the destructuring to each use, so
/// every object the path crosses (`props.inbox`) is read again there. It is offered only where
/// every render site is a tag of this module passing, along the path, object literals of data
/// properties down to a value read once or a constant that builds no object: no code but the
/// component's own holds those objects, none computes in a getter, a method or a trap, and the
/// value is the same at every read. Anything else may be an object the parent shares with
/// another prop or a closure, builds again at each read, or computes in code the component may
/// run in between (`solid_equiv/tests/no_destructure.rs`).
#[test]
fn a_path_not_proven_plain_data_withholds_the_member_fix() {
    let fixes = |component: &str, site: &str| -> Vec<usize> {
        let source = format!(
            "import {{ For }} from 'solid-js';\nconst BOX = {{ value: {{ text: 'before' }} }};\nfunction Mailbox(props) {{\n{component}\n}}{site}"
        );
        check(RULE, &source)
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect()
    };
    let shallow = "  const { value } = props.inbox;\n  return <p>{value}</p>;";
    let deep = "  const { text } = props.inbox.value;\n  return <p>{text}</p>;";
    let app = |tag: &str| format!("\nexport const App = () => {tag};");
    // Withheld for both locals.
    for site in [
        // No render site seen: an exported component, or one nothing renders.
        "\nexport { Mailbox };".to_owned(),
        String::new(),
        // #195: two props alias one object; a parent closure mutates it.
        app("<Mailbox inbox={BOX} target={BOX} />"),
        app("<Mailbox inbox={BOX} bump={() => { BOX.value = { text: 'after' }; }} />"),
        // A value no literal shows: a getter, a method, a spread, a proxy, a computed key.
        app("<Mailbox inbox={{ get value() { return BOX.value; } }} />"),
        app("<Mailbox inbox={{ value: { text: 't' }, reset() { this.value = 1; } }} />"),
        app("<Mailbox inbox={{ ...BOX }} />"),
        app("<Mailbox inbox={new Proxy(BOX, {})} />"),
        app("<Mailbox inbox={{ ['value']: { text: 't' } }} />"),
        app("<Mailbox inbox={{ __proto__: BOX }} />"),
        // A key given twice, or by a spread too.
        app("<Mailbox inbox={{ value: { text: 't' } }} {...{ inbox: BOX }} />"),
        app("<Mailbox inbox={{ value: { text: 't' }, value: BOX.value }} />"),
        // #192: a getter building the object again at each read.
        app("<Mailbox inbox={{ value: { text: t() } }} />"),
        app("<Mailbox inbox={{ value: [BOX.value] }} />"),
        // One site of two passes no literal; a direct call.
        app("<><Mailbox inbox={{ value: { text: 't' } }} /><Mailbox inbox={BOX} /></>"),
        format!(
            "{}\nexport const row = Mailbox({{ inbox: {{ value: {{ text: 't' }} }} }});",
            app("<Mailbox inbox={{ value: { text: 't' } }} />")
        ),
    ] {
        assert_eq!(fixes(shallow, &site), [0], "{site}");
        assert_eq!(fixes(deep, &site), [0], "{site}");
    }
    // The last value changing (a getter), the path's objects literals: the shallow local's
    // value is not the same at every read; the deep one's object is built again at each.
    let site = app("<Mailbox inbox={{ value: { text: t() } }} />");
    assert_eq!(fixes(shallow, &site), [0], "{site}");
    assert_eq!(fixes(deep, &site), [0], "{site}");
    // Kept: object literals of data down to a value read once, at every site.
    for site in [
        app("<Mailbox inbox={{ value: { text: 't' } }} />"),
        app("<Mailbox inbox={{ value: { text: text } }} />"),
        app("<Mailbox inbox={{ value: { text: 't' }, other: 1 }} target={BOX} />"),
        app(
            "<><Mailbox inbox={{ value: { text: 'a' } }} /><Mailbox inbox={{ value: { text: 'b' } }} /></>",
        ),
    ] {
        assert_eq!(fixes(shallow, &site), [1], "{site}");
        assert_eq!(fixes(deep, &site), [1], "{site}");
    }
    // A shared object at the local itself: the moved read returns that object too.
    // A getter reading what a parent closure replaces (#195): not the same at every read.
    let site = app(
        "<Mailbox inbox={{ value: BOX.value }} bump={() => { BOX.value = { text: 'after' }; }} />",
    );
    assert_eq!(fixes(shallow, &site), [0], "{site}");
    let site = app("<Mailbox inbox={{ value: shared }} target={shared} />");
    assert_eq!(fixes(shallow, &site), [1], "{site}");
    assert_eq!(fixes(deep, &site), [0], "{site}");
    // The component writes or hands on its props object: no render site's literal stays.
    let site = app("<Mailbox inbox={{ value: { text: 't' } }} />");
    assert_eq!(
        fixes(
            "  const { value } = props.inbox;\n  mutate(props);\n  return <p>{value}</p>;",
            &site
        ),
        [0]
    );
}

/// The runtime probes of `solid_equiv/tests/no_destructure.rs` (#192, #195, and the review's B1
/// to B4): main's fix renders each differently from the source, with no reactive write.
/// Reported, no fix.
#[test]
fn the_runtime_probes_withhold_the_fix() {
    for source in [
        // fresh-member
        r#"function mutate(box) { box.text = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(value);
  return <p>{value.text}</p>;
}
export const App = () => <Mailbox inbox={{ value: { text: String("before") } }} />;
"#,
        // fresh-parameter
        r#"const LIST = ["b", "a"];
function Mailbox({ items, label }) {
  items.sort();
  return <p>{items.join(",")}{label}</p>;
}
export const App = () => <Mailbox items={LIST.filter(Boolean)} label={String("x")} />;
"#,
        // fresh-parameter-spread
        r#"const make = () => ({ value: "before", get x() { this.value = "after"; return 1; } });
function Mailbox({ inbox, label }) {
  const copy = { ...inbox };
  return <p>{inbox ? 'y' : 'n'}{label}</p>;
}
export const App = () => <Mailbox inbox={make()} label={String("x")} />;
"#,
        // aliased-props
        r#"const BOX = { value: "before" };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(props.target);
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} target={BOX} />;
"#,
        // parent-closure
        r#"const BOX = { value: "before" };
function Mailbox(props) {
  const { value } = props.inbox;
  const bump = props.bump;
  bump();
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} bump={() => { BOX.value = "after"; }} />;
"#,
        // spread-getter
        r#"const BOX = { value: "before", get x() { this.value = "after"; return 1; } };
function Mailbox(props) {
  const { value } = props.inbox;
  const copy = { ...props.inbox };
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        // spread-own-keys
        r#"const TARGET = { value: "before" };
const BOX = new Proxy(TARGET, { ownKeys(t) { t.value = "after"; return Reflect.ownKeys(t); } });
function Mailbox(props) {
  const { value } = props.inbox;
  const copy = { ...props.inbox };
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        // closing-member
        r#"const BOX = { value: "before", reset() { BOX.value = "after"; } };
function mutate(copy) { copy.reset(); }
function Mailbox(props) {
  const { value } = props.inbox;
  const done = mutate({ ...props.inbox });
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        // getter-this
        r#"const BOX = { value: "before", get self() { return this; } };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(props.inbox.self);
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        // getter-per-read
        r#"const make = () => ({ n: 0, get value() { this.n++; return "v" + this.n; } });
function Mailbox({ inbox }) {
  return <p>{inbox.value}|{inbox.value}</p>;
}
export const App = () => <Mailbox inbox={make()} />;
"#,
        // has-trap-per-read
        r#"const make = () => new Proxy({}, { has(t) { const was = !!t.seen; t.seen = true; return was; } });
function Mailbox({ inbox }) {
  return <p>{String("x" in inbox)}{String("x" in inbox)}</p>;
}
export const App = () => <Mailbox inbox={make()} />;
"#,
        // alias-identity
        r#"const ROW = { id: "a" };
export function Mailbox({ item }) {
  const initial = item;
  return <p>{String(item === initial)}</p>;
}
export const App = () => <Mailbox item={{ id: ROW.id }} />;
"#,
        // children-twice
        r#"function Twice({ children }) {
  return <><div>{children}</div><div>{children}</div></>;
}
export const App = () => <Twice><b>x</b></Twice>;
"#,
        // jsx-prop-twice
        r#"function Twice({ icon }) {
  return <><div>{icon}</div><div>{icon}</div></>;
}
export const App = () => <Twice icon={<b>x</b>} />;
"#,
        // call-changes-plain-data
        r#"const BOX = { inner: "before" };
function Mailbox({ inbox, swap }) {
  swap();
  return <p>{inbox}</p>;
}
export const App = () => <Mailbox inbox={BOX.inner} swap={() => { BOX.inner = "after"; }} />;
"#,
        // unfresh-call-per-read: C1's `Getter { fresh: false }`, a new value at each read.
        r#"let n = 0;
const next = () => ++n;
function Ids({ id }) {
  return <p>{id}|{id}</p>;
}
export const App = () => <Ids id={next() * 1} />;
"#,
        // unfresh-conversion-per-read
        r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ n: 0, toString() { return "v" + ++this.n; } });
export { setBox };
function Label({ label }) {
  return <p>{label}|{label}</p>;
}
export const App = () => <Label label={`${box()}`} />;
"#,
        // unfresh-reassigned-leaf
        r#"import { createSignal } from "solid-js";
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
        // plain-disjoint-module-call
        r#"const BOX = { value: "before" };
function swap() { BOX.value = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  swap();
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        // constant-new-object
        r#"import { createSignal } from "solid-js";
const LABELS = { a: "x" };
const [label, setLabel] = createSignal("l");
export { setLabel };
function Row({ item, label }) {
  item.push("!");
  return <p>{item.join(",")}{label}</p>;
}
export const App = () => <Row item={[LABELS.a]} label={label()} />;
"#,
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

/// The parameter fix's stable values (#192, #195): a render site may pass a bare read of a
/// signal holding a value, which only a reactive write changes. Not a memo or a derived signal
/// (computed, maybe pending where the destructuring read was not), a signal read inside a larger
/// expression, a prop the parent forwards (its own parent may compute it at each read), nor a
/// getter of a signal initialized with a function.
#[test]
fn a_parameter_fix_needs_every_key_stable() {
    let fixes = |declarations: &str, value: &str| -> Vec<usize> {
        let source = format!(
            "import {{ createSignal, createMemo }} from 'solid-js';\n{declarations}\nfunction A({{ inbox }}) {{ return <p>{{inbox ? 'y' : 'n'}}</p>; }}\nexport function App(props) {{ return <A inbox={{{value}}} />; }}"
        );
        check(RULE, &source)
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect()
    };
    let signal = "const [box, setBox] = createSignal({ value: 1 });\nexport { setBox };";
    assert_eq!(fixes(signal, "box()"), [1]);
    assert_eq!(
        fixes(
            "const [box, setBox] = createSignal();\nexport { setBox };",
            "box()"
        ),
        [1]
    );
    for (declarations, value) in [
        (signal, "box() ?? {}"),
        (signal, "box().inner"),
        (signal, "{ value: box() }"),
        ("const box = createMemo(() => ({ value: 1 }));", "box()"),
        (
            "const [box, setBox] = createSignal(() => ({ value: 1 }));\nexport { setBox };",
            "box()",
        ),
        (
            "const [box, setBox] = createSignal(make);\nexport { setBox };",
            "box()",
        ),
        (
            "let [box, setBox] = createSignal({ value: 1 });\nbox = () => ({});",
            "box()",
        ),
        ("", "props.inbox"),
        ("const box = () => ({ value: 1 });", "box()"),
    ] {
        assert_eq!(fixes(declarations, value), [0], "{declarations} {value}");
    }
}

/// One node inserted at two places (`solid_equiv`'s `signal-jsx-twice`, `plain-jsx-twice`,
/// `alias-jsx-twice`, `signal-jsx-two-sites`): the same object at every read, so the fix renders
/// the same in the client, SSR and hydration. Only hydrating one build's HTML with another
/// build's client tells them apart, as for any change to a template, which no fix is held to
/// (`solid_fuzz::fixes`): kept.
#[test]
fn a_node_inserted_twice_keeps_the_parameter_fix() {
    let fixes = |body: &str, tag: &str| -> Vec<usize> {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';
const [s, setS] = createSignal(<b>x</b>);
export {{ setS }};
function A({{ icon }}) {{ {body} }}
export const App = () => {tag};"
        );
        check(RULE, &source)
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect()
    };
    let once = "<A icon={s()} />";
    for body in [
        "return <><div>{icon}</div><div>{icon}</div></>;",
        "return <div>{[icon, icon]}</div>;",
        "const again = icon; return <><div>{icon}</div><div>{again}</div></>;",
    ] {
        assert_eq!(fixes(body, once), [1], "{body}");
    }
    // Read inside a function written in place: it may run after a write of the signal, where
    // the local and the moved read part (#224). Withheld, though this one runs at once.
    assert_eq!(
        fixes(
            "return <><div>{icon}</div><div>{(() => icon)()}</div></>;",
            once
        ),
        [0]
    );
    assert_eq!(
        fixes(
            "return <div>{icon}</div>;",
            "<><A icon={s()} /><A icon={s()} /></>"
        ),
        [1]
    );
}

/// A spread of a module's object at the tag (`<A {...P} />`) reads from plain data a call may
/// write in between (#195): no key it gives is stable.
#[test]
fn a_site_spread_of_a_binding_withholds_the_parameter_fix() {
    let source = format!(
        "const P = {{ inbox: \"a\" }};\nfunction A({{ inbox, n }}) {{ return <p>{{inbox}}{{n}}</p>; }}{}",
        signal_site("<A {...P} n={s()} />")
    );
    let found = check(RULE, &source);
    assert_eq!(found.len(), 1, "{source}");
    assert!(found[0].suggestions.is_empty(), "{source}");
}

/// A literal spread the compiler passes behind a getter (`merge(() => ({ … }))`) is evaluated
/// again at the read of any key: one value computed anew there makes every key of it unstable.
#[test]
fn a_site_spread_computed_anew_withholds_the_parameter_fix() {
    let fixes = |tag: &str| -> Vec<usize> {
        let source = format!(
            "function A({{ inbox }}) {{ return <p>{{inbox ? 'y' : 'n'}}</p>; }}{}",
            signal_site(tag)
        );
        check(RULE, &source)
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect()
    };
    assert_eq!(fixes("<A {...{ inbox: s(), n: 1 }} />"), [1]);
    assert_eq!(fixes("<A {...{ inbox: s(), n: tick() }} />"), [0]);
    assert_eq!(fixes("<A {...{ inbox: s(), n: [1] }} />"), [0]);
    assert_eq!(fixes("<A {...{ inbox: s() }} n={tick()} />"), [1]);
}

/// C1 (research): a getter combining reads of signals holding a value, and constants that build
/// no object, through operators that run no code (`!`, `typeof`, `void`, `===`, `!==`, `?:`,
/// `&&`, `||`, `??`) returns the same value, the same object, at every read until a reactive
/// write: the parameter fix is kept (`solid_equiv`'s `steady-*` probes). An operator that
/// converts, `in`, `instanceof`, a call that is no signal's bare read, a member, a binding a
/// call may reassign, or a literal leaf keeps it withheld (`unfresh-*`).
#[test]
fn a_parameter_fix_keeps_operators_that_run_no_code() {
    let fixes = |declarations: &str, value: &str| -> Vec<usize> {
        let source = format!(
            "import {{ createSignal, createMemo }} from 'solid-js';\n{declarations}\nfunction A({{ inbox }}) {{ return <p>{{inbox ? 'y' : 'n'}}</p>; }}\nexport function App() {{ return <A inbox={{{value}}} />; }}"
        );
        check(RULE, &source)
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect()
    };
    let signals = "const [box, setBox] = createSignal({ value: 1 });\nconst [on, setOn] = createSignal(true);\nconst NONE = { value: 0 };\nexport { setBox, setOn };";
    for value in [
        "!on()",
        "!!on()",
        "typeof box()",
        "void on()",
        "box() === NONE",
        "on() !== false",
        "on() ? 'a' : 'b'",
        "on() ? box() : NONE",
        "on() && box()",
        "box() || NONE",
        "box() ?? NONE",
        "(on() as boolean) ? ('a') : 'b'",
        "on() ? (box() ?? NONE) : !on()",
        // A member the evaluation fact proves constant (`NONE` is never written).
        "on() ? NONE.value : 1",
    ] {
        assert_eq!(fixes(signals, value), [1], "{value}");
    }
    let memo = "const m = createMemo(() => 1);";
    for (declarations, value) in [
        // Conversions run the value's own code.
        (signals, "`${box()}`"),
        (signals, "box() + 1"),
        (signals, "-on()"),
        (signals, "box() == NONE"),
        (signals, "on() < 1"),
        // A proxy's `has` trap, `Symbol.hasInstance`.
        (signals, "'value' in box()"),
        (signals, "box() instanceof Object"),
        // A new object at a branch, a member, a call that is no signal's read.
        (signals, "box() ?? {}"),
        (signals, "on() ? [] : NONE"),
        (signals, "box().value === 1"),
        (signals, "!tick()"),
        (memo, "!m()"),
        // A binding a call may reassign, a global.
        (
            "const [on, setOn] = createSignal(true);\nexport { setOn };\nlet tone = 'a';\nexport const swap = () => { tone = 'b'; };",
            "on() ? tone : 'c'",
        ),
        (signals, "on() ? window : NONE"),
        // Effects in an operand.
        (signals, "(tick(), on())"),
        (signals, "on() ? (tone = 'b') : 'c'"),
    ] {
        assert_eq!(fixes(declarations, value), [0], "{declarations} {value}");
    }
}

/// A literal the parent's getter builds again at each read runs every value it holds at each
/// moved read, a sibling of the path's too (`solid_equiv`'s `literal-sibling-call`: `id:
/// next()` called once more per read, a different render on main): the member fix needs every
/// value in it stable. A signal's bare read, or such reads combined by operators that run no
/// code, is stable there (`steady-member-literal`).
#[test]
fn a_literal_behind_a_getter_needs_every_value_stable() {
    let fixes = |site: &str| -> Vec<usize> {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';\nconst [box, setBox] = createSignal({{ text: 'v' }});\nexport {{ setBox }};\nconst BOX = {{ value: 'b' }};\nfunction Mailbox(props) {{\n  const {{ value }} = props.inbox;\n  return <p>{{value}}</p>;\n}}\nexport const App = () => {site};"
        );
        check(RULE, &source)
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect()
    };
    for site in [
        "<Mailbox inbox={{ value: 'x', id: next() }} />",
        "<Mailbox inbox={{ value: 'x', more: { id: next() } }} />",
        "<Mailbox inbox={{ value: 'x', id: box(), list: [] }} />",
        "<Mailbox inbox={{ value: 'x', id: `${box()}` }} />",
        "<Mailbox inbox={{ value: box(), id: (tick(), 1) }} />",
    ] {
        assert_eq!(fixes(site), [0], "{site}");
    }
    for site in [
        "<Mailbox inbox={{ value: box() }} />",
        "<Mailbox inbox={{ value: 'x', id: box() }} />",
        "<Mailbox inbox={{ value: !box(), more: { on: box() ?? BOX } }} />",
        "<Mailbox inbox={{ value: box() ? 'a' : 'b' }} />",
        // A member of a `const` literal nothing writes: a constant the evaluation fact proves.
        "<Mailbox inbox={{ value: 'x', id: BOX.value }} />",
    ] {
        assert_eq!(fixes(site), [1], "{site}");
    }
}

/// The self-review of C1's consumer: where a getter is stable (`!on()`), the parameter fix
/// still needs every render site seen and a pattern it can write faithfully. A spread of a
/// binding at a site, an exported component (a site in another module), one rendered through
/// `<Dynamic>` or passed as a value, a default, a nested pattern or a rest: no fix. A key
/// `Object.prototype` holds, absent at a site: the local and `props.toString` read the same
/// prototype method there, kept.
#[test]
fn a_stable_getter_keeps_every_other_gate() {
    let fixes = |component: &str, rest: &str| -> Vec<usize> {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';\nimport {{ Dynamic }} from '@solidjs/web';\nconst [on, setOn] = createSignal(true);\nexport {{ setOn }};\nconst P = {{ n: 1 }};\n{component}\n{rest}"
        );
        check(RULE, &source)
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect()
    };
    let panel = "function Panel({ open }) { return <p>{open ? 'y' : 'n'}</p>; }";
    assert_eq!(
        fixes(panel, "export const App = () => <Panel open={!on()} />;"),
        [1]
    );
    for (component, rest) in [
        (
            panel,
            "export function App(q) { return <Panel {...q} open={!on()} />; }",
        ),
        (
            "export function Panel({ open }) { return <p>{open ? 'y' : 'n'}</p>; }",
            "export const App = () => <Panel open={!on()} />;",
        ),
        (
            panel,
            "export const App = () => <Dynamic component={Panel} open={!on()} />;",
        ),
        (
            panel,
            "export const App = () => <><Panel open={!on()} />{[Panel].length}</>;",
        ),
        (
            "function Panel({ open = true }) { return <p>{String(open)}</p>; }",
            "export const App = () => <Panel open={!on()} />;",
        ),
        (
            "function Panel({ open: { v } }) { return <p>{String(v)}</p>; }",
            "export const App = () => <Panel open={on() ? P : P} />;",
        ),
        (
            "function Panel({ open, ...rest }) { return <p>{String(open)}{rest.n}</p>; }",
            "export const App = () => <Panel open={!on()} n={1} />;",
        ),
    ] {
        assert_eq!(fixes(component, rest), [0], "{component} {rest}");
    }
    // A spread of a `const` literal only spread here (C1 follows it: no `open` in it, nothing
    // else reaches it), the attribute after it the key's last writer: kept
    // (`solid_equiv`'s `steady-beside-const-spread`).
    assert_eq!(
        fixes(
            panel,
            "export const App = () => <Panel {...P} open={!on()} />;"
        ),
        [1]
    );
    assert_eq!(
        fixes(
            "function Panel({ toString }) { return <p>{toString ? 'y' : 'n'}</p>; }",
            "export const App = () => <><Panel toString={!on()} /><Panel /></>;",
        ),
        [1]
    );
    // A destructuring inside a nested function, a handler or an effect is not the parameter's:
    // reported or not as before, never given the parameter fix.
    let found = check(
        RULE,
        "import { createSignal, createEffect } from 'solid-js';\nconst [on, setOn] = createSignal(true);\nexport { setOn };\nfunction Panel(props) {\n  createEffect(() => { const { open } = props; console.log(open); });\n  const click = () => { const { open } = props; console.log(open); };\n  return <button onClick={click}>{String(props.open)}</button>;\n}\nexport const App = () => <Panel open={!on()} />;",
    );
    assert!(
        found
            .iter()
            .all(|diagnostic| diagnostic.suggestions.is_empty()),
        "{found:#?}"
    );
}

/// #224: a local read after the render keeps what the component read, while the moved read
/// returns what a signal holds then. For a key following a signal (stable, not constant: a
/// signal's read, alone or under operators that run no code), every use of its local must run
/// while the component renders or where a native element reads it (once, or in the effect the
/// compiler writes, which reads it again at each change). Anywhere else the fix is withheld:
/// a function written in the component (a handler, a callback, an effect, `onSettled`, a timer,
/// a `.then`, a `ref` callback, a row or a render prop, a function returned or handed on), a
/// component element's attribute or child (Solid's own too: the component may read it in a
/// handler of its own), a native element's spread, a class body, an `async` or generator
/// component. A key passed plain or constant keeps the fix wherever it is read.
#[test]
fn a_late_read_of_a_signal_key_withholds_the_fix() {
    let fixes = |body: &str, site: &str| -> Vec<usize> {
        let source = format!(
            "import {{ createSignal, createEffect, onSettled, Show, For }} from 'solid-js';\nconst [closed, setClosed] = createSignal(false);\nexport {{ setClosed }};\nfunction Child(props) {{ return <i>{{String(props.x)}}</i>; }}\n{body}\nexport const App = () => {site};"
        );
        check(RULE, &source)
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect()
    };
    let live = "<Panel open={!closed()} />";
    let bare = "<Panel open={closed()} />";
    let late = [
        "function Panel({ open }) { return <i onClick={() => console.log(open)}>{String(open)}</i>; }",
        "function Panel({ open }) { return <i on:click={() => console.log(open)}>x</i>; }",
        "function Panel({ open }) { setTimeout(() => console.log(open)); return <i>{String(open)}</i>; }",
        "function Panel({ open }) { createEffect(() => open, (v) => console.log(v)); return <i>x</i>; }",
        "function Panel({ open }) { onSettled(() => console.log(open)); return <i>x</i>; }",
        "function Panel({ open }) { Promise.resolve().then(() => console.log(open)); return <i>x</i>; }",
        "function Panel({ open }) { return <i ref={(el) => (el.title = String(open))}>x</i>; }",
        "function Panel({ open }) { const read = () => open; return <i>{String(read())}</i>; }",
        "function Panel({ open }) { return <i>{(() => String(open))()}</i>; }",
        "function Panel({ open }) { return <Child x={open} />; }",
        "function Panel({ open }) { return <Child x={1}><b>{String(open)}</b></Child>; }",
        "function Panel({ open }) { return <Show when={open}>x</Show>; }",
        "function Panel({ open }) { return <Show when={true}>{String(open)}</Show>; }",
        "function Panel({ open }) { return <Show when={true}>{() => String(open)}</Show>; }",
        "function Panel({ open }) { return <For each={[1]}>{(n) => <b>{n}{String(open)}</b>}</For>; }",
        "function Panel({ open }) { return <Child x={() => open} />; }",
        "function Panel({ open }) { return <i {...{ title: String(open) }}>x</i>; }",
        "function Panel({ open }) { class K { v = open; } return <i>{String(new K().v)}</i>; }",
        "function Panel({ open }) { const o = { get v() { return open; } }; return <i>{String(o.v)}</i>; }",
        "async function Panel({ open }) { return <i>{String(open)}</i>; }",
    ];
    for body in late {
        assert_eq!(fixes(body, live), [0], "{body}");
        assert_eq!(fixes(body, bare), [0], "{body}");
    }
    // Read while the component renders, or where a native element reads it: kept.
    let kept = [
        "function Panel({ open }) { return <i>{open ? 'y' : 'n'}</i>; }",
        "function Panel({ open }) { const shown = String(open); console.log(open); return <i onClick={() => console.log(shown)} title={open ? 'y' : 'n'}>{shown}</i>; }",
        "function Panel({ open }) { if (open) console.log('open'); return <i classList={{ on: open }} aria-hidden={open}>{open ? 'a' : 'b'}</i>; }",
        "function Panel({ open }) { return <><i>{open ? 'y' : 'n'}</i>{open}</>; }",
        "function Panel({ open }) { const node = <b>{open ? 'y' : 'n'}</b>; return <i>{node}</i>; }",
    ];
    for body in kept {
        assert_eq!(fixes(body, live), [1], "{body}");
        assert_eq!(fixes(body, bare), [1], "{body}");
    }
    // A key passed plain or constant beside one following a signal: its local may be read
    // anywhere.
    assert_eq!(
        fixes(
            "function Panel({ open, label }) { return <i onClick={() => console.log(label)}>{open}<Child x={label} /></i>; }",
            "<Panel open={!closed()} label=\"x\" />"
        ),
        [1]
    );
    // The member fix through a literal whose last value follows a signal: withheld where the
    // local is read in a handler too; a constant there keeps it.
    let member = |value: &str| {
        fixes(
            "function Panel(props) { const { value } = props.inbox; return <i onClick={() => console.log(value)}>{value}</i>; }",
            &format!("<Panel inbox={{{{ value: {value} }}}} />"),
        )
    };
    assert_eq!(member("closed() ? 'x' : 'y'"), [0]);
    assert_eq!(member("closed()"), [0]);
    assert_eq!(member("'x'"), [1]);
    let member_kept = fixes(
        "function Panel(props) { const { value } = props.inbox; return <i>{value}</i>; }",
        "<Panel inbox={{ value: closed() }} />",
    );
    assert_eq!(member_kept, [1]);
}

/// A `ref` the compiler assigns (`ref={r}` compiles to `r = el` when the value is no function;
/// on a component, `ref(r$) { … r = r$ }`): the fix would write `props.r = el`, a getter that
/// drops it, and the first render differs (the round-2 review of #224's fix). Any use of a
/// local in a `ref`'s value refuses the fix, for every key, whatever wraps it.
#[test]
fn a_local_in_a_ref_withholds_the_fix() {
    let fixes = |body: &str, site: &str| -> Vec<usize> {
        let source = format!(
            "import {{ createSignal, Show, For }} from 'solid-js';\nconst [on, setOn] = createSignal(false);\nconst [el, setEl] = createSignal(null);\nexport {{ setOn, setEl }};\nconst keep = (el: any) => console.log(el);\nfunction Box(props: any) {{ return <b ref={{props.ref}}>x</b>; }}\n{body}\nexport const App = () => {site};"
        );
        check(RULE, &source)
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect()
    };
    let rendered = "<u>{r ? 'y' : 'n'}</u>";
    for site in [
        "<Panel r={on() ? keep : undefined} />",
        "<Panel r={on() && keep} />",
        "<Panel r={el()} />",
    ] {
        for value in ["r", "r!", "r as any", "(r)", "(el) => r?.(el)"] {
            let body = format!(
                "function Panel({{ r }}: any) {{ return <p><i ref={{{value}}}>b</i>{rendered}</p>; }}"
            );
            assert_eq!(fixes(&body, site), [0], "{body} {site}");
        }
        for body in [
            format!(
                "function Panel({{ r }}: any) {{ return <p><Box ref={{r}} />{rendered}</p>; }}"
            ),
            format!(
                "function Panel({{ r }}: any) {{ return <p><Show when={{true}}><i ref={{r}}>b</i></Show>{rendered}</p>; }}"
            ),
            format!(
                "function Panel({{ r }}: any) {{ return <p><For each={{[1]}}>{{() => <i ref={{r}}>b</i>}}</For>{rendered}</p>; }}"
            ),
            format!(
                "function Panel({{ r }}: any) {{ return <p><i {{...{{ ref: r }}}}>b</i>{rendered}</p>; }}"
            ),
        ] {
            assert_eq!(fixes(&body, site), [0], "{body} {site}");
        }
    }
    // The typed shape: TypeScript accepts it, so the type layer does not withhold it.
    let typed = "function Panel({ r }: { r?: (el: HTMLElement) => void }) { return <p><i ref={r}>b</i><u>{r ? 'y' : 'n'}</u></p>; }";
    assert_eq!(
        fixes(
            typed,
            "<Panel r={on() ? (keep as (el: HTMLElement) => void) : undefined} />"
        ),
        [0]
    );
    // A constant key too: the cheapest line to hold.
    assert_eq!(
        fixes(
            "function Panel({ r, n }: any) { return <p><i ref={r}>b</i><u>{n ? 'y' : 'n'}</u></p>; }",
            "<Panel r={keep} n={on()} />"
        ),
        [0]
    );
    // A spread gives the `ref` to the runtime, which calls it or drops it, never assigns it:
    // a constant key keeps its fix there.
    assert_eq!(
        fixes(
            "function Panel({ r, n }: any) { return <p><i {...{ ref: r }}>b</i><u>{n ? 'y' : 'n'}</u></p>; }",
            "<Panel r={keep} n={on()} />"
        ),
        [1]
    );
}

/// An expression container the compiler reads in an effect runs again at each change of what
/// it reads: a key that follows a signal, moved there, runs code that ran once with the local
/// at each write (`{Child({ x: open })}` creates a new `Child`, its state anew: the round-2
/// review of #224's fix). Withheld unless the container only reads bindings through operators
/// that run no code (round 3: `String`, `Math.random()` and a conversion's `valueOf` run
/// again too), and unless every attribute of the same template does (the compiler reads them
/// in one effect); withheld for an attribute set as a live property or starting the element's
/// own work (`value`, `open`, `src`, `prop:`), and for a custom element's or a `ref`'d
/// element's (their code runs at each write). An event handler's value is read once, at
/// render, and keeps it.
#[test]
fn a_signal_key_beside_code_in_an_effect_withholds_the_fix() {
    let fixes = |body: &str, site: &str| -> Vec<usize> {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';\nconst [on, setOn] = createSignal(false);\nexport {{ setOn }};\nfunction Child(props) {{ return <i>{{String(props.x)}}</i>; }}\nconst cx = (v) => (v ? 'a' : 'b');\nconst t = (s, v) => s[0] + v;\nclass Foo {{ constructor(v) {{ this.v = v; }} }}\nlet saved;\n{body}\nexport const App = () => {site};"
        );
        check(RULE, &source)
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect()
    };
    let live = "<Panel open={!on()} />";
    let bare = "<Panel open={on()} />";
    for body in [
        "function Panel({ open }) { return <p>{Child({ x: open })}</p>; }",
        "function Panel({ open }) { const make = Child; return <p>{make({ x: open })}</p>; }",
        "function Panel({ open }) { return <p>{open && Child({})}</p>; }",
        "function Panel({ open }) { return <>{Child({ x: open })}</>; }",
        "function Panel({ open }) { return <p class={cx(open)}>x</p>; }",
        "function Panel({ open }) { return <p>{t`${open}`}</p>; }",
        "function Panel({ open }) { return <p>{String(new Foo(open).v)}</p>; }",
        "function Panel({ open }) { return <p title={(saved = open, 'x')} onClick={() => console.log(saved)}>x</p>; }",
        "function Panel({ open }) { return <p>{String(open).toUpperCase()}</p>; }",
        // Round 3: the globals run code too (`valueOf`, a random draw), so does a member read
        // (a getter) and a conversion.
        "function Panel({ open }) { return <p>{String(open)}</p>; }",
        "function Panel({ open }) { return <p title={String(Math.max(Number(open), Math.random()))}>x</p>; }",
        "function Panel({ open }) { return <p>{open.length}</p>; }",
        "function Panel({ open }) { return <p>{`${open}`}{open + 1}</p>; }",
        "function Panel({ open }) { return <p>{open ? <b>x</b> : null}</p>; }",
        // A sibling attribute in the template's one effect.
        "function Panel({ open }) { return <p title={open ? 'a' : 'b'} data-other={cx(1)}>x</p>; }",
        "function Panel({ open }) { return <div title={open ? 'a' : 'b'}><i data-other={cx(1)}>x</i></div>; }",
        "function Panel({ open }) { return <p title={open ? 'a' : 'b'} {...{ id: 'x' }}>x</p>; }",
        // A live property, an element's own work, a namespaced attribute.
        "function Panel({ open }) { return <input value={open ? 'a' : 'b'} />; }",
        "function Panel({ open }) { return <input checked={open} />; }",
        "function Panel({ open }) { return <details open={open}>x</details>; }",
        "function Panel({ open }) { return <img src={open ? 'a' : 'b'} />; }",
        "function Panel({ open }) { return <i prop:title={open ? 'a' : 'b'} />; }",
        // A custom element, a `ref`'d element.
        "function Panel({ open }) { return <my-el data-state={open ? 'a' : 'b'} />; }",
        "function Panel({ open }) { return <my-el>{open}</my-el>; }",
        "function Panel({ open }) { return <div is=\"my-div\" title={open ? 'a' : 'b'} />; }",
        "function Panel({ open }) { return <i ref={(el) => el} title={open ? 'a' : 'b'} />; }",
    ] {
        assert_eq!(fixes(body, live), [0], "{body}");
        assert_eq!(fixes(body, bare), [0], "{body}");
    }
    for body in [
        // Reads and operators that run no code, a nested element's own effect, a handler
        // built once.
        "function Panel({ open }) { return <p class={open ? 'a' : 'b'} style={{ color: open ? 'red' : 'blue' }}>{open}{!open ? 'n' : 'y'}</p>; }",
        "function Panel({ open }) { return <p>{Child({})}<b>{open ? 'y' : 'n'}</b></p>; }",
        "function Panel({ open }) { const make = (v) => () => console.log(v); return <p onClick={make(open)}>{open ? 'y' : 'n'}</p>; }",
    ] {
        assert_eq!(fixes(body, live), [1], "{body}");
        assert_eq!(fixes(body, bare), [1], "{body}");
    }
    // A key passed plain or constant: no effect tracks its moved read.
    assert_eq!(
        fixes(
            "function Panel({ open, n }) { return <p>{Child({ x: open })}{n ? 'y' : 'n'}</p>; }",
            "<Panel open=\"o\" n={on()} />"
        ),
        [1]
    );
    // A module naming a `MutationObserver`: its code may see each write an update makes.
    assert_eq!(
        fixes(
            "const seen = new MutationObserver(() => {});\nfunction Panel({ open }) { return <p>{open}</p>; }",
            live
        ),
        [0]
    );
    assert_eq!(
        fixes("function Panel({ open }) { return <p>{open}</p>; }", live),
        [1]
    );
    // A sibling template (a child's own) does not share the effect.
    assert_eq!(
        fixes(
            "function Panel({ open }) { return <p title={open ? 'a' : 'b'}>{cx(1)}</p>; }",
            live
        ),
        [1]
    );
}

/// A nested pattern in the parameter (`{ inbox: { value } }`) binds no local at its key: not
/// proven, withheld.
#[test]
fn a_nested_parameter_pattern_withholds_the_fix() {
    let source = format!(
        "function Panel({{ inbox: {{ value }} }}) {{ return <p>{{value}}</p>; }}{}",
        signal_site("<Panel inbox={{ value: s() }} />")
    );
    let diagnostics = check(RULE, &source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    assert!(diagnostics[0].suggestions.is_empty());
}
