//! Per-prop constancy (`solid_semantic::prop_constancy`, facts-gaps F12/L7, #145): a component
//! this module alone renders, every tag passing a value the compiler writes plain, a constant,
//! or nothing. Runtime agreement (a dropped
//! case never changes, a kept one goes stale) is `solid_equiv/tests/prop_constancy.rs`.

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::evaluation::{Evaluation, Inputs};
use solid_semantic::prop_constancy::{Constancy, PropConstancy, Unproven};
use solid_semantic::{AnalysisOptions, Imports, Needs, Origins, Values, analyze, build_scoping};

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// The answer for `key` of the function whose body holds the comment `/*name*/`, and every
/// prop's ([`PropConstancy::every`]).
fn constancy(source: &str, name: &str, key: &str) -> (Constancy, Constancy) {
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    let origins = Origins::find(&module.program, &scoping, &imports);
    let inputs = Inputs {
        scoping: &scoping,
        calls: &calls,
        values: &values,
        origins: &origins,
        imports: &imports,
        program: Some(&module.program),
    };
    let evaluation = Evaluation::new();
    let analyzed = analyze(&module, Needs::JSX, &AnalysisOptions::default());
    let found = PropConstancy::find(
        &module.program,
        &scoping,
        &calls,
        analyzed.jsx(),
        &|expression| evaluation.of(&inputs, expression).never_changes(),
    );
    let at = source
        .find(&format!("/*{name}*/"))
        .unwrap_or_else(|| panic!("no /*{name}*/")) as u32;
    let id = calls.enclosing(at);
    (found.prop(id, key), found.every(id))
}

fn prop(source: &str, key: &str) -> Constancy {
    constancy(source, "C", key).0
}

fn unknown(constancy: Constancy) -> Option<Unproven> {
    match constancy {
        Constancy::Constant => None,
        Constancy::Unknown(why) => Some(why),
    }
}

#[test]
fn literals_at_every_tag_are_constant() {
    let source = r#"
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = () => <><Label text="hello" /><Label text="world" on n={1} /></>;
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
    // Absent at one tag: `undefined` there, constant everywhere.
    assert_eq!(prop(source, "on"), Constancy::Constant);
    assert_eq!(prop(source, "n"), Constancy::Constant);
    // Never passed: `undefined`.
    assert_eq!(prop(source, "other"), Constancy::Constant);
    assert_eq!(constancy(source, "C", "text").1, Constancy::Constant);
}

#[test]
fn constants_the_evaluation_fact_proves() {
    let source = r#"
const LABEL = "x";
const SIZE = 2 * 3;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = () => <><Label text={LABEL} size={SIZE} t={`a${LABEL}`} /><Label text={"y"} /></>;
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
    assert_eq!(prop(source, "size"), Constancy::Constant);
    assert_eq!(prop(source, "t"), Constancy::Constant);
}

#[test]
fn one_expression_at_one_tag_is_unknown() {
    let source = r#"
import { createSignal } from "solid-js";
const [name, setName] = createSignal("a");
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = () => <><Label text="a" /><Label text={name()} other="b" /></>;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Changing(_))
    ));
    // The other keys stay constant.
    assert_eq!(prop(source, "other"), Constancy::Constant);
    assert!(matches!(
        unknown(constancy(source, "C", "x").1),
        Some(Unproven::Changing(_))
    ));
    // A member read, a call, an `in` test, a tagged template, a member inside a literal: the
    // compiler passes a getter, read again at each read.
    for value in [
        "p.x",
        "f()",
        "\"k\" in p",
        "tag`x`",
        "{ a: p.x }",
        "[p.x]",
        "p?.x",
        "p[k]",
    ] {
        let source = format!(
            "function Label(props) {{ /*C*/ return <b>{{props.text}}</b>; }}\nexport const App = (p) => <Label text={{{value}}} />;\n"
        );
        assert!(
            matches!(unknown(prop(&source, "text")), Some(Unproven::Changing(_))),
            "{value}"
        );
    }
}

#[test]
fn values_the_compiler_passes_plain_never_change() {
    // `{ text: item }`, `{ id: id }`, `{ n: n }`: a data property evaluated once when the tag
    // runs, whatever the binding holds later (#145).
    let source = r#"
import { For, Show } from "solid-js";
let n = 1;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <>
  <For each={p.rows}>{(item) => <Label text={item} n={n} />}</For>
  <Show when={p.cur} keyed>{(id) => <Label text={id} n={n} />}</Show>
</>;
setInterval(() => n++, 1);
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
    assert_eq!(prop(source, "n"), Constancy::Constant);
    assert_eq!(constancy(source, "C", "text").1, Constancy::Constant);
    // A recursive component forwarding its own value (solid-start's `SerovalViewer`): the
    // root passes an object literal of functions, each level the identifier it read.
    let source = r#"
import { For } from "solid-js";
function Tree(props) {
  /*C*/
  const ctx = props.ctx;
  return <For each={props.node.children}>{(child) => <Tree ctx={ctx} node={child} />}</For>;
}
export const App = (p) => <Tree ctx={{ get: (i) => p.read(i) }} node={p.root} />;
"#;
    assert_eq!(prop(source, "ctx"), Constancy::Constant);
    // `node` is a getter at the root.
    assert!(matches!(
        unknown(prop(source, "node")),
        Some(Unproven::Changing(_))
    ));
    // A member read in the root's literal makes it a getter (`get ctx() { return { … }; }`).
    let source = source.replace(
        "{ get: (i) => p.read(i) }",
        "{ get: (i) => p.read(i), n: p.n }",
    );
    assert!(matches!(
        unknown(prop(&source, "ctx")),
        Some(Unproven::Changing(_))
    ));
    // Functions, operators, `new`, `this`, `void`, `typeof`, a sequence, an array of
    // identifiers: plain.
    for value in [
        "() => p.x",
        "function () { return p.x; }",
        "x + 1",
        "-x",
        "`a${x}`",
        "x ? 1 : 2",
        "x && y",
        "[x]",
        "new Foo()",
        "void 0",
        "typeof x",
        "(x, y)",
    ] {
        let source = format!(
            "let x = 1, y = 2;\nfunction Label(props) {{ /*C*/ return <b>{{props.text}}</b>; }}\nexport const App = (p) => <Label text={{{value}}} />;\n"
        );
        assert_eq!(prop(&source, "text"), Constancy::Constant, "{value}");
    }
}

#[test]
fn the_static_marker_is_honored() {
    // The compiler's own test (`Dynamic::is_dynamic(true, true)`, the analysis options'
    // marker): a marked member read is written `text: p.x`, evaluated once (C1 review). A build
    // reading another marker passes it as a getter: a report lost, never one added.
    let source = r#"
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <Label text={/*@static*/ p.x} />;
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
    // Unmarked: a getter.
    let source = source.replace("/*@static*/ ", "");
    assert!(matches!(
        unknown(prop(&source, "text")),
        Some(Unproven::Changing(_))
    ));
}

#[test]
fn typescript_wrappers_keep_a_plain_value() {
    let source = r#"
let x: string | undefined = "a";
function Label(props: { text: string }) { /*C*/ return <b>{props.text}</b>; }
export const App = () => <><Label text={x!} /><Label text={x as string} /><Label text={x satisfies unknown as string} /></>;
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
}

#[test]
fn a_spread_makes_every_prop_unknown() {
    let source = r#"
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <><Label text="a" /><Label {...p} /></>;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Spread(_))
    ));
    assert!(matches!(
        unknown(prop(source, "other")),
        Some(Unproven::Spread(_))
    ));
    // A literal of plain data properties at static keys: its keys are attributes.
    let source = r#"
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <><Label {...{ text: "a", "data-x": 1 }} /><Label {...{ n: p.n }} /></>;
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
    assert_eq!(prop(source, "data-x"), Constancy::Constant);
    assert!(matches!(
        unknown(prop(source, "n")),
        Some(Unproven::Changing(_))
    ));
    // A literal the compiler passes plain is one source object, read at each access: its
    // values are the ones the tag evaluated. One with a member read is behind a function
    // (`mergeProps(() => ({ … }))`), evaluated again at each read: only its constants count.
    let source = r#"
let x = 1;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <><Label {...{ text: x, el: <i /> }} n={x} /><Label {...{ m: x, u: p.u, k: "k" }} /></>;
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
    assert_eq!(prop(source, "el"), Constancy::Constant);
    assert_eq!(prop(source, "n"), Constancy::Constant);
    assert_eq!(prop(source, "k"), Constancy::Constant);
    for key in ["m", "u"] {
        assert!(
            matches!(unknown(prop(source, key)), Some(Unproven::Changing(_))),
            "{key}"
        );
    }
    // A spread literal holding an accessor (opus-pr151 S2): no member inside, so the literal is
    // "plain" to the compiler, but `get text()` runs at every read. Not a data property: the
    // literal is no source of attributes, and every key is unknown.
    for accessor in [
        "{ get text() { return v; } }",
        "{ set text(x) {}, other: 1 }",
        "{ text() { return v; } }",
    ] {
        let source = format!(
            "let v = 1;\nfunction Label(props) {{ /*C*/ return <b>{{props.text}}</b>; }}\nexport const App = () => <Label {{...{accessor}}} />;\n"
        );
        assert!(
            matches!(unknown(prop(&source, "text")), Some(Unproven::Spread(_))),
            "{accessor}"
        );
    }
    // A getter, a computed key, `__proto__`, a nested spread: unknown.
    for spread in [
        "{ get text() { return 1; } }",
        "{ [k]: 1 }",
        "{ __proto__: { text: 1 } }",
        "{ ...o }",
    ] {
        let source = format!(
            "const k = 'text'; const o = {{}};\nfunction Label(props) {{ /*C*/ return <b>{{props.text}}</b>; }}\nexport const App = () => <Label {{...{spread}}} />;\n"
        );
        assert!(
            matches!(unknown(prop(&source, "text")), Some(Unproven::Spread(_))),
            "{spread}"
        );
    }
}

#[test]
fn a_namespaced_attribute_makes_every_prop_unknown() {
    let source = r#"
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = () => <Label text="a" prop:x="b" />;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Namespaced(_))
    ));
}

#[test]
fn every_render_site_must_be_a_tag_of_this_module() {
    for (why, source) in [
        (
            "exported",
            "export function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => <Label text=\"a\" />;",
        ),
        (
            "exported later",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => <Label text=\"a\" />;\nexport { Label };",
        ),
        (
            "default export",
            "export default function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => <Label text=\"a\" />;",
        ),
        (
            "called directly",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = (p) => <><Label text=\"a\" />{Label({ text: p.x })}</>;",
        ),
        (
            "a row callback",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = (p) => <><Label text=\"a\" />{p.items.map(Label)}</>;",
        ),
        (
            "passed",
            "import { Dynamic } from \"@solidjs/web\";\nfunction Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => <><Label text=\"a\" /><Dynamic component={Label} text={1} /></>;",
        ),
        (
            "stored",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const forms = { Label };\nexport const App = () => <Label text=\"a\" />;",
        ),
        (
            "never rendered",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => null;",
        ),
        // With a closing tag (the call graph counts its name as an escaping use, and keeps the
        // first escape only): every other use is still seen.
        (
            "closing tag, exported later",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => <Label text=\"a\">t</Label>;\nexport { Label };",
        ),
        (
            "closing tag, default export",
            "export default function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => <Label text=\"a\">t</Label>;",
        ),
        (
            "closing tag, called directly",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = (p) => <><Label text=\"a\">t</Label>{Label({ text: p.x })}</>;",
        ),
        (
            "closing tag, passed",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = (p) => <><Label text=\"a\">t</Label>{p.wrap(Label)}</>;",
        ),
        (
            "closing tag, aliased",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nconst L = Label;\nexport const App = (p) => <><Label text=\"a\">t</Label><L text={p.x} /></>;",
        ),
        (
            "eval",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\neval(\"\");\nexport const App = () => <Label text=\"a\" />;",
        ),
    ] {
        assert_eq!(
            unknown(prop(source, "text")),
            Some(Unproven::Sites),
            "{why}"
        );
        // The same holes with a value every visible tag passes plain: still not seen.
        let plain = format!("let v = 1;\n{}", source.replace("text=\"a\"", "text={v}"));
        assert!(
            why == "never rendered" || plain.contains("text={v}"),
            "{why}"
        );
        assert_eq!(
            unknown(prop(&plain, "text")),
            Some(Unproven::Sites),
            "{why}, plain"
        );
    }
    // A spread at one tag hides the key: a value passed plain elsewhere does not help.
    let source = r#"
let v = 1;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <><Label text={v} /><Label {...p.rest} /></>;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Spread(_))
    ));
    // A plain value after the spread does not either (a spread may define getters for any key).
    let source = r#"
let v = 1;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <Label {...p.rest} text={v} />;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Spread(_))
    ));
    // A plain value and a getter for the same key at one tag: the last one wins, a getter.
    let source = r#"
let v = 1;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <Label text={v} text={p.x} />;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Changing(_))
    ));
}

/// `source` with each `{slot}` replaced, the answer for `key` of the `/*C*/` function.
fn with(source: &str, slot: &str, key: &str) -> Constancy {
    prop(&source.replace("{slot}", slot), key)
}

#[test]
fn direct_calls_with_constant_arguments_are_sites() {
    // audit 3 FP-3 (`Card({ title: "static" })`): the call's argument is an object literal of
    // data properties at static keys, each a constant; the parameter holds it for the call's
    // life.
    let source = r#"
const T = "t";
function Card(props) { /*C*/ return <b>{props.title}</b>; }
export const App = () => <>{Card({ title: "static", n: 1, t: T, "data-x": `x` })}{Card({})}<Card title="tag" /></>;
"#;
    for key in ["title", "n", "t", "data-x", "absent"] {
        assert_eq!(prop(source, key), Constancy::Constant, "{key}");
    }
    assert_eq!(constancy(source, "C", "title").1, Constancy::Constant);
    // Every hole: a site not matched, so not seen.
    let base = r#"
let v = 1;
const o = { title: "a" };
function Card(props) { /*C*/ return <b>{props.title}</b>; }
const C2 = Card;
export const App = (p) => <>{Card({ title: "a" })}{slot}</>;
"#;
    for slot in [
        // A value the evaluation fact does not prove constant (evaluated once, but not proven).
        "{Card({ title: v })}",
        "{Card({ title: p.x })}",
        // A getter, a method, a spread, a computed key, `__proto__`.
        "{Card({ get title() { return v; } })}",
        "{Card({ title() { return v; } })}",
        "{Card({ ...o })}",
        "{Card({ [p.k]: 1 })}",
        "{Card({ __proto__: o })}",
        // Not an object literal; no argument; a spread argument.
        "{Card(o)}",
        "{Card(p)}",
        "{Card()}",
        "{Card(...[o])}",
        // Not a direct call of its binding.
        "{Card?.({ title: \"a\" })}",
        "{Card.call(null, { title: \"a\" })}",
        "{new Card({ title: \"a\" })}",
        "{C2({ title: \"a\" })}",
        "{[Card][0]({ title: \"a\" })}",
    ] {
        assert_eq!(
            unknown(with(base, slot, "title")),
            Some(Unproven::Sites),
            "{slot}"
        );
    }
    // Exported: other modules' calls unseen.
    let source = r#"
export function Card(props) { /*C*/ return <b>{props.title}</b>; }
export const App = () => <>{Card({ title: "a" })}</>;
"#;
    assert_eq!(unknown(prop(source, "title")), Some(Unproven::Sites));
}

#[test]
fn row_callbacks_over_a_constant_array_are_sites() {
    // audit 3 FP-3 (`ROWS.map(Row)`): each row is an element of a `const` array literal of
    // object literals of constants (or primitives), every use of the array one of these calls.
    let source = r#"
const ROWS = [{ label: "a", n: 1 }, { label: "b" }, "c", , 3];
function Row(item) { /*C*/ return <li>{item.label}</li>; }
export const App = () => <><ul>{ROWS.map(Row)}</ul><ol>{ROWS.map(Row)}</ol><Row label="tag" /></>;
"#;
    for key in ["label", "n", "absent"] {
        assert_eq!(prop(source, key), Constancy::Constant, "{key}");
    }
    let base = r#"
let v = 1;
{array}
function Row(item) { /*C*/ return <li>{item.label}</li>; }
function Other(item) { return <b />; }
export const App = (p) => <ul>{ROWS.map(Row)}{slot}</ul>;
"#;
    let constant = "const ROWS = [{ label: \"a\" }];";
    // A row function taking the array too (`(item, index, array)`) could write another row.
    for row in [
        "function Row(item, i, rows) { /*C*/ rows[0].label = i; return <li>{item.label}</li>; }",
        "function Row(item, ...rest) { /*C*/ return <li>{item.label}</li>; }",
        "const Row = (item, i) => { /*C*/ return <li>{item.label}</li>; };",
    ] {
        let source = format!(
            "const ROWS = [{{ label: \"a\" }}, {{ label: \"b\" }}];\n{row}\nexport const App = () => <ul>{{ROWS.map(Row)}}</ul>;"
        );
        assert_eq!(
            unknown(prop(&source, "label")),
            Some(Unproven::Sites),
            "{row}"
        );
    }
    for (array, slot) in [
        // The array written, mutated, handed on, exported, an element taken out.
        (constant, "{(ROWS[0].label = p.x)}"),
        (constant, "{(ROWS[0] = p.x)}"),
        (constant, "{ROWS.push(p.x)}"),
        (constant, "{p.f(ROWS)}"),
        (constant, "{p.f(ROWS[0])}"),
        (constant, "{ROWS.map(Other)}"),
        (constant, "{ROWS.forEach(Row)}"),
        (constant, "{ROWS.map(Row, p)}"),
        (constant, "{ROWS?.map(Row)}"),
        ("export const ROWS = [{ label: \"a\" }];", ""),
        // Not a `const`; an element not a literal of constants.
        ("let ROWS = [{ label: \"a\" }];", ""),
        ("var ROWS = [{ label: \"a\" }];", ""),
        ("const ROWS = [{ label: v }];", ""),
        ("const ROWS = [{ get label() { return v; } }];", ""),
        ("const ROWS = [{ label() { return v; } }];", ""),
        ("const ROWS = [{ ...p }];", ""),
        ("const ROWS = [{ __proto__: { label: 1 } }];", ""),
        ("const ROWS = [v];", ""),
        ("const ROWS = [...[1]];", ""),
        ("const ROWS = [[1]];", ""),
        ("const ROWS = p.rows;", ""),
        // Another array, or a call's result.
        (constant, "{[{ label: v }].map(Row)}"),
        (constant, "{p.rows.map(Row)}"),
        (constant, "{p.rows().map(Row)}"),
        // The function passed anywhere else.
        (constant, "{p.wrap(Row)}"),
    ] {
        let source = base.replace("{array}", array).replace("{slot}", slot);
        assert_eq!(
            unknown(prop(&source, "label")),
            Some(Unproven::Sites),
            "{array} {slot}"
        );
    }
}

#[test]
fn for_rows_over_a_constant_array_are_sites() {
    // #161 review S4: `<For each={ROWS}>{Row}</For>` hands `Row` the rows `ROWS.map(Row)`
    // would (Solid's `<For>`, proven; the binding the one child the transform keeps).
    let source = r#"
import { For } from "solid-js";
const ROWS = [{ label: "a", n: 1 }, { label: "b" }];
function Row(item) { /*C*/ return <li>{item.label}</li>; }
export const App = () => <ul><For each={ROWS}>{Row}</For>{ROWS.map(Row)}<For each={ROWS}>
  {Row}
</For></ul>;
"#;
    for key in ["label", "n"] {
        assert_eq!(prop(source, key), Constancy::Constant, "{key}");
    }
    let base = r#"
{import}
const ROWS = [{ label: "a" }];
let rows = [{ label: "b" }];
function Row(item) { /*C*/ return <li>{item.label}</li>; }
export const App = (p) => <ul>{list}</ul>;
"#;
    let solid = "import { For } from \"solid-js\";";
    for (import, list) in [
        // Not Solid's `For`.
        ("", "<For each={ROWS}>{Row}</For>"),
        (
            "import { For } from \"./ui\";",
            "<For each={ROWS}>{Row}</For>",
        ),
        // A spread, another child, another list, a call's result, the function elsewhere.
        (solid, "<For {...p} each={ROWS}>{Row}</For>"),
        (solid, "<For each={ROWS}>{Row}{p.x}</For>"),
        (solid, "<For each={rows}>{Row}</For>"),
        (solid, "<For each={p.rows}>{Row}</For>"),
        (solid, "<For each={ROWS.slice()}>{Row}</For>"),
        (solid, "<For each={ROWS}>{(item) => Row(item)}</For>"),
        (solid, "<For each={ROWS}>{Row}</For><div>{Row}</div>"),
        (solid, "<For each={ROWS}>{Row}</For>{p.f(ROWS)}"),
    ] {
        let source = base.replace("{import}", import).replace("{list}", list);
        assert_eq!(
            unknown(prop(&source, "label")),
            Some(Unproven::Sites),
            "{import} {list}"
        );
    }
}

#[test]
fn member_tags_are_sites() {
    // audit 3 FP-4 (`<icons.Close size={16} />`): the function an object literal of a `const`
    // holds at a static key, every use of the object one of its member tags (or a read that
    // passes nothing on): `Calls::function_use` proves nothing else replaces `o.k`.
    let source = r#"
const icons = { Close: (p) => { /*C*/ return <svg width={p.size} />; }, Open: function (p) { return <i />; } };
export const App = () => <><icons.Close size={16} /><icons.Close label="x" /><icons.Open size={1} />{icons.Close ? 1 : 2}</>;
"#;
    for key in ["size", "label", "absent"] {
        assert_eq!(prop(source, key), Constancy::Constant, "{key}");
    }
    let base = r#"
import { Dynamic, createComponent } from "@solidjs/web";
let v = 1;
{object}
export const App = (p) => <><icons.Close size={16} />{slot}</>;
"#;
    let constant = "const icons = { Close: (p) => { /*C*/ return <svg width={p.size} />; } };";
    for (object, slot) in [
        // A value not proven at one tag; a spread; children closing the tag.
        (constant, "<icons.Close size={p.size} />"),
        (constant, "<icons.Close size={v} {...p} />"),
        (constant, "<icons.Close size={1}>x</icons.Close>"),
        // Rendered or run some other way, written, handed on, exported.
        (
            constant,
            "<Dynamic component={icons.Close} size={p.size} />",
        ),
        (constant, "{createComponent(icons.Close, p)}"),
        (constant, "{icons.Close({ size: p.size })}"),
        (constant, "{icons.Close(p)}"),
        (constant, "{(icons.Close = p.f)}"),
        (constant, "{p.use(icons)}"),
        (constant, "{p.use(icons.Close)}"),
        (
            "export const icons = { Close: (p) => { /*C*/ return <svg width={p.size} />; } };",
            "",
        ),
        // Not a `const`; a key held twice.
        (
            "let icons = { Close: (p) => { /*C*/ return <svg width={p.size} />; } };",
            "",
        ),
        (
            "const icons = { Close: (p) => { /*C*/ return <svg width={p.size} />; }, Close: 1 };",
            "",
        ),
    ] {
        let source = base.replace("{object}", object).replace("{slot}", slot);
        assert!(!prop(&source, "size").is_constant(), "{object} {slot}");
    }
    // Never rendered: no site seen.
    let source = "const icons = { Close: (p) => { /*C*/ return <svg width={p.size} />; } };\nexport const App = () => null;";
    assert_eq!(unknown(prop(source, "size")), Some(Unproven::Sites));
}

#[test]
fn a_spread_of_a_const_object_of_constants() {
    // audit 3 FP-4 (`const shared = { t: "s" }; <C {...shared} />`): a `const` object literal of
    // data properties at static keys, each a constant, every use of it a spread at this
    // component's tags: its keys are attributes.
    let source = r#"
const T = "t";
const shared = { t: "s", n: 1, k: T };
function C(props) { /*C*/ return <u>{props.t}</u>; }
export const App = () => <><C {...shared} /><C {...shared} x="y" /><C t="lit" /></>;
"#;
    for key in ["t", "n", "k", "x", "absent"] {
        assert_eq!(prop(source, key), Constancy::Constant, "{key}");
    }
    assert_eq!(constancy(source, "C", "t").1, Constancy::Constant);
    let base = r#"
let v = 1;
{object}
function C(props) { /*C*/ return <u>{props.t}</u>; }
function D(props) { return <b />; }
export const App = (p) => <><C {...shared} />{slot}</>;
"#;
    let constant = "const shared = { t: \"s\" };";
    for (object, slot) in [
        // Written, handed on, aliased, spread elsewhere, read.
        (constant, "{(shared.t = p.x)}"),
        (constant, "{p.f(shared)}"),
        (constant, "{p.f(shared.t)}"),
        (constant, "{shared.t}"),
        (constant, "<D {...shared} />"),
        (constant, "<div {...shared} />"),
        (constant, "{{ ...shared }}"),
        (constant, "{Object.assign(shared, p)}"),
        ("export const shared = { t: \"s\" };", ""),
        // Not a `const`; a value not proven; an accessor, method, spread, computed key or
        // `__proto__`; not an object literal.
        ("let shared = { t: \"s\" };", ""),
        ("var shared = { t: \"s\" };", ""),
        ("const shared = { t: v };", ""),
        ("const shared = { get t() { return v; } };", ""),
        ("const shared = { t() { return v; } };", ""),
        ("const shared = { ...{ t: 1 } };", ""),
        ("const shared = { [v]: 1 };", ""),
        ("const shared = { __proto__: { t: 1 } };", ""),
        ("const shared = [1];", ""),
        ("const shared = p;", ""),
    ] {
        let source = base.replace("{object}", object).replace("{slot}", slot);
        // Every hole hides every key (a spread not followed), but a value not proven, which
        // hides its own key only.
        let why = unknown(prop(&source, "t"));
        assert!(
            matches!(why, Some(Unproven::Spread(_)))
                || (object == "const shared = { t: v };"
                    && matches!(why, Some(Unproven::Changing(_)))),
            "{object} {slot}: {why:?}"
        );
    }
    // A value after the spread at the same key keeps its own answer.
    let source = base
        .replace("{object}", constant)
        .replace("{slot}", "<C {...shared} t={p.x} />");
    assert!(matches!(
        unknown(prop(&source, "t")),
        Some(Unproven::Changing(_))
    ));
    // A `ref` in the object is a function the compiler calls.
    let source = base
        .replace("{object}", "const shared = { t: \"s\", ref: 1 };")
        .replace("{slot}", "");
    assert!(prop(&source, "ref") != Constancy::Constant);
    assert_eq!(prop(&source, "t"), Constancy::Constant);
}

#[test]
fn children_are_a_prop() {
    let source = r#"
function Box(props) { /*C*/ return <div>{props.children}</div>; }
export const App = (p) => <><Box title="a">text</Box><Box title="b" /></>;
"#;
    assert_eq!(prop(source, "children"), Constancy::Constant);
    assert_eq!(prop(source, "title"), Constancy::Constant);
    let source = r#"
function Box(props) { /*C*/ return <div>{props.children}</div>; }
export const App = (p) => <><Box title="a">{p.x}</Box><Box title="b">"x"</Box></>;
"#;
    assert!(matches!(
        unknown(prop(source, "children")),
        Some(Unproven::Changing(_))
    ));
    // The other keys stay constant.
    assert_eq!(prop(source, "title"), Constancy::Constant);
    // An element, a getter child, several children (a getter of an array: text around an
    // expression, two expressions): not constant.
    for child in [
        "<i />",
        "<>x</>",
        "{p.x}",
        "{f()}",
        " {x} ",
        "a{x}",
        "{x}{x}",
        // Several text children once a comment or `{}` is dropped: `["A", "B"]`, a new array
        // at each read (the C1 review's round 3).
        "A{/* c */}B",
        "A{}B",
    ] {
        let source = format!(
            "let x = 1;\nfunction Box(props) {{ /*C*/ return <div>{{props.children}}</div>; }}\nexport const App = (p) => <Box>{child}</Box>;\n"
        );
        assert!(unknown(prop(&source, "children")).is_some(), "{child}");
    }
    // One expression the compiler passes plain (`children: value`): a function, a literal, an
    // identifier; beside a comment container or a line break the transform drops
    // (`jsx::component_child_kept`, Babel's `filterChildren`).
    for child in [
        "{x}{/* c */}",
        "\n  {x}\n",
        "{() => <i />}",
        "{(row) => row.name}",
        "{\"x\"}",
        "{x}",
        "{[x]}",
    ] {
        let source = format!(
            "let x = 1;\nfunction Box(props) {{ /*C*/ return <div>{{props.children}}</div>; }}\nexport const App = (p) => <Box>{child}</Box>;\n"
        );
        assert_eq!(prop(&source, "children"), Constancy::Constant, "{child}");
    }
}

#[test]
fn ref_and_jsx_values_are_never_constant() {
    let source = r#"
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = () => <Label ref={() => {}} text={<i />} />;
"#;
    assert!(unknown(prop(source, "ref")).is_some());
    assert!(unknown(prop(source, "text")).is_some());
}

/// A module of `components` components, each rendered by `tags` tags passing `props` props.
fn module(components: usize, tags: usize, props: usize) -> String {
    let mut source = String::new();
    for c in 0..components {
        source.push_str(&format!(
            "function C{c}(props) {{ /*C{c}*/ const p = props.p0; return <b>{{p}}</b>; }}\n"
        ));
    }
    source.push_str("export const App = () => <>");
    for c in 0..components {
        for _ in 0..tags {
            source.push_str(&format!("<C{c}"));
            for p in 0..props {
                source.push_str(&format!(" p{p}=\"v\""));
            }
            source.push_str(" />");
        }
    }
    source.push_str("</>;\n");
    source
}

/// Builds the fact and asks every component about every key.
fn ask_all(source: &str, components: usize, props: usize) {
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    let origins = Origins::find(&module.program, &scoping, &imports);
    let inputs = Inputs {
        scoping: &scoping,
        calls: &calls,
        values: &values,
        origins: &origins,
        imports: &imports,
        program: Some(&module.program),
    };
    let evaluation = Evaluation::new();
    let analyzed = analyze(&module, Needs::JSX, &AnalysisOptions::default());
    let found = PropConstancy::find(
        &module.program,
        &scoping,
        &calls,
        analyzed.jsx(),
        &|expression| evaluation.of(&inputs, expression).never_changes(),
    );
    for c in 0..components {
        let at = source.find(&format!("/*C{c}*/")).unwrap() as u32;
        let id = calls.enclosing(at);
        for p in 0..props {
            assert_eq!(found.prop(id, &format!("p{p}")), Constancy::Constant);
        }
        assert_eq!(found.every(id), Constancy::Constant);
    }
}

/// n components × n tags × n props, each grown alone (the others fixed at 4), every component
/// asked about every key: one walk of the module, the answers hash lookups. A version that
/// walked the module per component, rescanned a component's tags per key, or matched each tag
/// against every site would be quadratic in one of them.
#[test]
fn components_tags_and_props_cost_linear_work() {
    scaling::assert_linear(
        "prop constancy: n components",
        64,
        |n| (module(n, 4, 4), n),
        |(source, n)| ask_all(source, *n, 4),
    );
    scaling::assert_linear(
        "prop constancy: n tags",
        64,
        |n| module(4, n, 4),
        |source| ask_all(source, 4, 4),
    );
    scaling::assert_linear(
        "prop constancy: n props",
        64,
        |n| (module(4, 4, n), n),
        |(source, n)| ask_all(source, 4, *n),
    );
}

/// The answer for `key` of every function marked `/*C{i}*/`, `i < count`, all `Constant`.
fn all_constant(source: &str, count: usize, key: &str) {
    for c in 0..count {
        assert_eq!(
            constancy(source, &format!("C{c}"), key).0,
            Constancy::Constant,
            "C{c}"
        );
    }
}

/// Builds the fact once and asks the function marked `/*C{c}*/`, for each `c < count`, about
/// `keys` keys: a fact walk and lookups.
fn ask_marked(source: &str, count: usize, keys: usize) {
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    let origins = Origins::find(&module.program, &scoping, &imports);
    let inputs = Inputs {
        scoping: &scoping,
        calls: &calls,
        values: &values,
        origins: &origins,
        imports: &imports,
        program: Some(&module.program),
    };
    let evaluation = Evaluation::new();
    let analyzed = analyze(&module, Needs::JSX, &AnalysisOptions::default());
    let found = PropConstancy::find(
        &module.program,
        &scoping,
        &calls,
        analyzed.jsx(),
        &|expression| evaluation.of(&inputs, expression).never_changes(),
    );
    for c in 0..count {
        let at = source.find(&format!("/*C{c}*/")).unwrap() as u32;
        let id = calls.enclosing(at);
        for p in 0..keys {
            assert_eq!(found.prop(id, &format!("p{p}")), Constancy::Constant);
        }
    }
}

/// n direct calls, n row calls over one array of n rows, n functions of one object each
/// rendered by member tags, n spreads of one object of n keys (audit 3 FP-3, FP-4): each
/// binding's uses are scanned once, each spread object's keys added once per component.
/// Scanning a binding's uses per call, per spread or per held function would be quadratic.
#[test]
fn calls_rows_member_tags_and_spreads_cost_linear_work() {
    let calls = |n: usize| {
        let mut source = String::from(
            "function Card(props) { /*C0*/ return <b>{props.p0}</b>; }\nexport const App = () => <>",
        );
        for i in 0..n {
            source.push_str(&format!("{{Card({{ p0: \"v{i}\", p{i}: 1 }})}}"));
        }
        source.push_str("</>;\n");
        source
    };
    all_constant(&calls(3), 1, "p0");
    scaling::assert_linear("prop constancy: n direct calls", 64, calls, |source| {
        ask_marked(source, 1, 1)
    });
    let rows = |n: usize| {
        let mut source = String::from("const ROWS = [");
        for i in 0..n {
            source.push_str(&format!("{{ p0: \"v{i}\" }}, "));
        }
        source.push_str("];\nfunction Row(item) { /*C0*/ return <li>{item.p0}</li>; }\nexport const App = () => <>");
        for _ in 0..n {
            source.push_str("{ROWS.map(Row)}");
        }
        source.push_str("</>;\n");
        source
    };
    all_constant(&rows(3), 1, "p0");
    scaling::assert_linear("prop constancy: n row calls", 64, rows, |source| {
        ask_marked(source, 1, 1)
    });
    let members = |n: usize| {
        let mut source = String::from("const ui = {");
        for c in 0..n {
            source.push_str(&format!(
                " K{c}: (p) => {{ /*C{c}*/ return <b>{{p.p0}}</b>; }},"
            ));
        }
        source.push_str(" };\nexport const App = () => <>");
        for c in 0..n {
            source.push_str(&format!("<ui.K{c} p0=\"v\" />"));
        }
        source.push_str("</>;\n");
        (source, n)
    };
    all_constant(&members(3).0, 3, "p0");
    scaling::assert_linear(
        "prop constancy: n member-tag functions",
        64,
        members,
        |(source, n)| ask_marked(source, *n, 1),
    );
    let spreads = |n: usize| {
        let mut source = String::from("const shared = {");
        for p in 0..n {
            source.push_str(&format!(" p{p}: \"v\","));
        }
        source.push_str(" };\nfunction C(props) { /*C0*/ return <b>{props.p0}</b>; }\nexport const App = () => <>");
        for _ in 0..n {
            source.push_str("<C {...shared} />");
        }
        source.push_str("</>;\n");
        (source, n)
    };
    all_constant(&spreads(3).0, 1, "p2");
    scaling::assert_linear(
        "prop constancy: n spreads of n keys",
        64,
        spreads,
        |(source, n)| ask_marked(source, 1, *n),
    );
}

/// The parser puts getters, setters and methods in their own variant
/// (`ObjectPropertyKind::MethodProperty`), never in `ObjectProperty`: the fact's object literal
/// checks (`data_literal`, `literal_spread`, the member-tag holders) take every
/// `ObjectProperty` for a data property on that ground alone (opus-pr159 S2).
#[test]
fn getters_and_methods_are_another_variant() {
    use oxc_ast::ast::{Expression, ObjectPropertyKind, Statement};
    let allocator = Allocator::default();
    let document = Document::new(
        "x = { get a() { return 1; }, set a(v) {}, m() {}, async n() {}, *g() {}, d: 1, f: () => 1, s };",
        "test.tsx",
    );
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let Statement::ExpressionStatement(statement) = &module.program.body[0] else {
        panic!("an expression statement");
    };
    let Expression::AssignmentExpression(assignment) = &statement.expression else {
        panic!("an assignment");
    };
    let Expression::ObjectExpression(object) = &assignment.right else {
        panic!("an object literal");
    };
    let data: Vec<bool> = object
        .properties
        .iter()
        .map(|property| matches!(property, ObjectPropertyKind::ObjectProperty(_)))
        .collect();
    assert_eq!(data, [false, false, false, false, false, true, true, true]);
    // And the fact's answer for each in a spread literal or a call's argument.
    for accessor in ["get t() { return v; }", "set t(x) {}", "t() { return v; }"] {
        let spread = format!(
            "let v = 1;\nfunction C(props) {{ /*C*/ return <b>{{props.t}}</b>; }}\nexport const App = () => <C {{...{{ {accessor} }}}} />;"
        );
        assert!(!prop(&spread, "t").is_constant(), "{accessor}");
        let call = format!(
            "let v = 1;\nfunction C(props) {{ /*C*/ return <b>{{props.t}}</b>; }}\nexport const App = () => <>{{C({{ {accessor} }})}}</>;"
        );
        assert!(!prop(&call, "t").is_constant(), "{accessor}");
    }
}
