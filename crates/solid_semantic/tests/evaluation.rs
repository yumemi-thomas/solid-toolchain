//! The evaluation fact (`solid_semantic::evaluation`, FACTS2 E) and closed data
//! (`Calls::data`, FACTS2 D): the confident core's edges, the #33 review rounds' const-object
//! cases (rev5 B2, rev6 B1/B2, sol3), and linear cost when every expression is asked. Runtime
//! agreement (an evaluation counter under Solid 2.0.4) is `solid_equiv/tests/evaluation.rs`.

use std::fmt::Write as _;

use oxc_allocator::Allocator;
use oxc_ast::ast::{BindingPattern, Expression, VariableDeclarator};
use oxc_ast_visit::{Visit, walk};
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Data, DataOrigin, Host, Tracked, Undecided as DataUndecided};
use solid_semantic::evaluation::{Evaluation, Inputs, Reruns, Settled, Slots, Undecided};
use solid_semantic::{Imports, Origins, Values, build_scoping};

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// The answers for the `const`s whose names start with `q`, by name, and closed data for every
/// binding named `o*` or `s*`.
struct Answers {
    reruns: Vec<(String, Reruns)>,
    slots: Vec<(String, Slots)>,
    data: Vec<(String, Data)>,
}

impl Answers {
    /// The kind of the read a derived accessor's call makes in `name`'s initializer
    /// ([`Slots::derived`], fact C7).
    fn derived(&self, name: &str) -> Option<Tracked> {
        self.slots
            .iter()
            .find(|(asked, _)| asked == name)
            .unwrap_or_else(|| panic!("no const {name}"))
            .1
            .derived
            .map(|evidence| evidence.kind)
    }

    fn get(&self, name: &str) -> Reruns {
        self.reruns
            .iter()
            .find(|(asked, _)| asked == name)
            .unwrap_or_else(|| panic!("no const {name}"))
            .1
    }

    fn data(&self, name: &str) -> Data {
        self.data
            .iter()
            .find(|(asked, _)| asked == name)
            .unwrap_or_else(|| panic!("no binding {name}"))
            .1
    }
}

fn answers(source: &str) -> Answers {
    answers_in(source, Host::SOLID)
}

fn answers_in(source: &str, host: Host) -> Answers {
    answers_at(source, "test.tsx", host)
}

fn answers_at(source: &str, path: &str, host: Host) -> Answers {
    let source = format!("{source}\nexport {{}};");
    let allocator = Allocator::default();
    let document = Document::new(&source, path);
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, host);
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
    struct Asked<'s, 'f> {
        inputs: &'s Inputs<'f>,
        evaluation: &'s Evaluation,
        reruns: Vec<(String, Reruns)>,
        slots: Vec<(String, Slots)>,
    }
    impl<'a> Visit<'a> for Asked<'_, '_> {
        fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
            if let BindingPattern::BindingIdentifier(id) = &declarator.id
                && id.name.starts_with('q')
                && let Some(init) = &declarator.init
            {
                let answer = self.evaluation.of(self.inputs, init);
                self.reruns.push((id.name.to_string(), answer));
                let slots = self.evaluation.slots(self.inputs, init);
                self.slots.push((id.name.to_string(), slots));
            }
            walk::walk_variable_declarator(self, declarator);
        }
    }
    let mut asked = Asked {
        inputs: &inputs,
        evaluation: &evaluation,
        reruns: Vec::new(),
        slots: Vec::new(),
    };
    asked.visit_program(&module.program);
    let data = scoping
        .symbol_ids()
        .filter(|&symbol| {
            let name = scoping.symbol_name(symbol);
            name.starts_with('o') || name.starts_with('s')
        })
        .map(|symbol| (scoping.symbol_name(symbol).to_owned(), calls.data(symbol)))
        .collect();
    Answers {
        reruns: asked.reruns,
        slots: asked.slots,
        data,
    }
}

fn yes(answer: Reruns) -> Option<Tracked> {
    match answer {
        Reruns::Yes(evidence) => Some(evidence.kind),
        _ => None,
    }
}

/// `<T>x` is TypeScript's assertion outside TSX.
#[test]
fn closed_through_an_angle_bracket_assertion() {
    let a = answers_at(
        "const o = <{ on: boolean }>{ on: true };\nvoid o.on;",
        "test.ts",
        Host::SOLID,
    );
    assert!(matches!(a.data("o"), Data::Closed(_)));
}

const PRELUDE: &str = "import { createSignal, createMemo, createStore, untrack, isServer } from 'solid-js';\nconst [read, setRead] = createSignal(0);\nconst memo = createMemo(() => read());\nconst [store, setStore] = createStore({ on: true, list: [] });\nexport const write = () => { setRead(1); setStore('on', false); };\n";

#[test]
fn proven_reads_are_yes() {
    let a = answers(&format!(
        "{PRELUDE}const q1 = read();\nconst q2 = memo() + 1;\nconst q3 = store.on ? 'a' : 'b';\nconst q4 = `x ${{store.list.length}}`;\nfunction Row(props) {{ const q5 = props.name; return <i title={{props.name}} />; }}\nconst q6 = <Row name='a' />;\nfunction Helper(props) {{ const q7 = props.name; return 1; }}\nHelper({{ name: 'a' }});\nconst q8 = [read(), 'b'].join(' ');\nconst q9 = read() && 'on';\n"
    ));
    assert_eq!(yes(a.get("q1")), Some(Tracked::Accessor));
    assert_eq!(yes(a.get("q2")), Some(Tracked::Memo));
    assert_eq!(yes(a.get("q3")), Some(Tracked::Store));
    assert_eq!(yes(a.get("q4")), Some(Tracked::Store));
    // A prop is a getter only where the parent passes an expression the compiler wraps
    // (`<Row name='a' />` passes a plain value, read once): not evidence, with that reason.
    assert!(matches!(
        a.get("q5"),
        Reruns::Unknown(why) if why.kind == Undecided::Props
    ));
    // Not rendered as a component: its parameter is whatever the call passes.
    assert!(matches!(
        a.get("q7"),
        Reruns::Unknown(why) if why.kind == Undecided::Member
    ));
    assert_eq!(yes(a.get("q8")), Some(Tracked::Accessor));
    assert_eq!(yes(a.get("q9")), Some(Tracked::Accessor));
    // The evidence is the first tracked read in evaluation order.
    let a = answers(&format!("{PRELUDE}const q = store.on + read();"));
    assert_eq!(yes(a.get("q")), Some(Tracked::Store));
}

/// sol-pr33 #5: a tracked read of a source the module does not show can change subscribes the
/// expression and never notifies it: `Unknown` with `Undecided::Unchanging`, never `Yes`
/// (`Calls::changes`). Held to Solid 2.0.4 by `solid_equiv/tests/evaluation.rs`.
#[test]
fn a_source_nothing_changes_is_no_evidence() {
    let sources = "import { createSignal, createMemo, createStore, createProjection, createOptimistic, untrack } from 'solid-js';
const [read, setRead] = createSignal(0);
export const write = () => setRead(1);
const [bare] = createSignal(0);
const [idle, setIdle] = createSignal(0);
const [passed, setPassed] = createSignal(0);
export const hand = setPassed;
const [fixed] = createStore({ on: true });
const [kept, setKept] = createStore({ on: true });
export const keep = () => setKept('on', false);
const [hopeful] = createOptimistic(0);
const m1 = createMemo(() => read());
const m2 = createMemo(() => m1() + 1);
const m3 = createMemo(() => { const value = read(); return value; });
const m4 = createMemo(() => { if (bare()) return 1; return read(); });
const m5 = createMemo(function () { return read(); });
const c1 = createMemo(() => true);
const c2 = createMemo(() => untrack(read));
const c3 = createMemo(() => untrack(() => read()));
const c4 = createMemo(() => bare());
const c5 = createMemo(() => c2());
const c6 = createMemo(() => false && read());
const c7 = createMemo(() => (bare() ? read() : 0));
const c8 = createMemo(() => () => read());
const c9 = createMemo(() => { for (const x of []) read(); return 0; });
const c10 = createMemo(() => { try { return read(); } catch { return 0; } });
const c11 = createMemo(() => <i title={read()} />);
const c12 = createMemo(async () => read());
const compute = () => read();
const c13 = createMemo(compute);
const c14 = createMemo(() => kept.on);
const c15 = createMemo(() => idle());
const p1 = createProjection((draft) => { draft.on = read(); }, { on: 0 });
const p2 = createProjection((draft) => { draft.on = 1; }, { on: 0 });
";
    let asked = "const q1 = read();\nconst q2 = passed();\nconst q3 = kept.on;\nconst q4 = m1();\nconst q5 = m2();\nconst q6 = m3();\nconst q7 = m5();\nconst q9 = bare() + read();\n";
    let a = answers(&format!("{sources}{asked}"));
    for (name, kind) in [
        ("q1", Tracked::Accessor),
        ("q2", Tracked::Accessor),
        ("q3", Tracked::Store),
        ("q4", Tracked::Memo),
        ("q5", Tracked::Memo),
        ("q6", Tracked::Memo),
        ("q7", Tracked::Memo),
        // The first read that can change is the evidence, after one that cannot.
        ("q9", Tracked::Accessor),
    ] {
        assert_eq!(yes(a.get(name)), Some(kind), "{name}");
    }
    let unchanging = [
        "bare()",
        "idle()",
        "fixed.on",
        "hopeful()",
        "m4()",
        "c1()",
        "c2()",
        "c3()",
        "c4()",
        "c5()",
        "c6()",
        "c7()",
        "c8()",
        "c9()",
        "c10()",
        "c11()",
        "c12()",
        "c13()",
        "c14()",
        "c15()",
        "p1.on",
        "p2.on",
    ];
    let asked: String = unchanging
        .iter()
        .enumerate()
        .map(|(index, read)| format!("const q{index} = {read};\n"))
        .collect();
    let a = answers(&format!("{sources}{asked}"));
    for (index, read) in unchanging.iter().enumerate() {
        assert!(
            matches!(
                a.get(&format!("q{index}")),
                Reruns::Unknown(why) if why.kind == Undecided::Unchanging
            ),
            "{read}: {:?}",
            a.get(&format!("q{index}"))
        );
    }
}

/// Research 2.2: the evaluation is a silence-tier reader of `Calls::changes`. A source not shown
/// to change (`Changes::NotShown`) and one proven never to (`Changes::Never`) are both an
/// unknown leaf, never `No`: a leaf's answer must not move a sibling's (#166). The longer proof
/// `Calls::never` answers (`Never::Inert`) is never asked here: such a read stays `Yes`, as on
/// `main`.
#[test]
fn neither_not_shown_nor_never_grants_an_evaluation() {
    use solid_semantic::calls::{Changes, Never, Unshown};
    let source = "import { createSignal, createOptimistic, createMemo } from 'solid-js';
const [read, setRead] = createSignal(0);
setTimeout(() => setRead(1));
const [bare] = createSignal(0);
const [hopeful] = createOptimistic(0);
const [inert, setInert] = createSignal(0);
function never() { setInert(1); }
const c1 = createMemo(() => true);
";
    let full = format!("{source}\nexport {{}};");
    let allocator = Allocator::default();
    let document = Document::new(&full, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let symbol = |name: &str| {
        scoping
            .symbol_ids()
            .find(|&symbol| scoping.symbol_name(symbol) == name)
            .unwrap()
    };
    assert_eq!(
        calls.changes(symbol("bare")),
        Changes::Never(Never::Setterless)
    );
    assert_eq!(
        calls.changes(symbol("hopeful")),
        Changes::NotShown(Unshown::Unwritten)
    );
    assert_eq!(
        calls.changes(symbol("c1")),
        Changes::NotShown(Unshown::Unread)
    );
    assert!(matches!(calls.changes(symbol("inert")), Changes::Shown(_)));
    assert_eq!(calls.never(symbol("inert")), Some(Never::Inert));

    let asked = "const q1 = bare();\nconst q2 = hopeful();\nconst q3 = c1();\nconst q4 = bare() + 1;\nconst q5 = !hopeful();\nconst q6 = inert();\nconst q7 = inert() + bare();\nconst q8 = bare() + read();\nconst q9 = hopeful() || read();\nconst q10 = c1() ? 1 : read();\n";
    let a = answers(&format!("{source}{asked}"));
    for name in ["q1", "q2", "q3", "q4", "q5"] {
        assert!(
            matches!(a.get(name), Reruns::Unknown(why) if why.kind == Undecided::Unchanging),
            "{name}: {:?}",
            a.get(name)
        );
    }
    // `Never::Inert` is no evidence the evaluation drops.
    assert_eq!(yes(a.get("q6")), Some(Tracked::Accessor));
    assert_eq!(yes(a.get("q7")), Some(Tracked::Accessor));
    // A sibling that changes keeps its answer beside either.
    assert_eq!(yes(a.get("q8")), Some(Tracked::Accessor));
    for name in ["q9", "q10"] {
        assert!(
            !matches!(a.get(name), Reruns::No(_)),
            "{name}: {:?}",
            a.get(name)
        );
    }
}

#[test]
fn untracked_and_unreachable_reads_are_not_evidence() {
    let a = answers(&format!(
        "{PRELUDE}const OFF = false;\nconst q1 = untrack(() => read());\nconst q2 = OFF && read();\nconst q3 = OFF ? read() : 'x';\nconst q4 = () => read();\nconst q5 = untrack(read);\n"
    ));
    assert_eq!(a.get("q1"), Reruns::No(Settled::Snapshot));
    assert_eq!(a.get("q2"), Reruns::No(Settled::Invariant));
    assert_eq!(a.get("q3"), Reruns::No(Settled::Invariant));
    assert_eq!(a.get("q4"), Reruns::No(Settled::Invariant));
    assert_eq!(a.get("q5"), Reruns::No(Settled::Snapshot));
    // A local `untrack` is not Solid's: not proven.
    let a = answers(
        "const untrack = (f) => f();\nimport { createSignal } from 'solid-js';\nconst [read] = createSignal(0);\nconst q = untrack(() => read());",
    );
    assert!(matches!(a.get("q"), Reruns::Unknown(why) if why.kind == Undecided::Call));
}

#[test]
fn leaves_that_subscribe_to_nothing_are_no() {
    let a = answers(&format!(
        "{PRELUDE}const NAME = 'x';\nconst flag = isServer;\nconst t = 'a b';\nlet changing = 1;\nfunction f(p) {{ const q7 = p; const q8 = `${{p}}`; return 1; }}\nconst q1 = `btn ${{NAME}}`;\nconst q2 = typeof window === 'undefined';\nconst q3 = flag ? NAME : undefined;\nconst q4 = String(t).trim() + t.trim() + t.length;\nconst q5 = ['a', NAME, null].filter(Boolean).join(' ');\nconst q6 = changing;\nconst q9 = `${{changing}}`;\nconst q10 = !changing;\n"
    ));
    for name in ["q1", "q2", "q3", "q4", "q5"] {
        assert_eq!(a.get(name), Reruns::No(Settled::Invariant), "{name}");
    }
    // Read as a whole value, a binding runs no code; converted, it may be an object.
    assert_eq!(a.get("q6"), Reruns::No(Settled::Snapshot));
    assert_eq!(a.get("q7"), Reruns::No(Settled::Snapshot));
    assert!(matches!(a.get("q8"), Reruns::Unknown(why) if why.kind == Undecided::Converted));
    assert!(matches!(a.get("q9"), Reruns::Unknown(why) if why.kind == Undecided::Converted));
    assert_eq!(a.get("q10"), Reruns::No(Settled::Snapshot));
}

#[test]
fn undecided_leaves_carry_their_reason() {
    let a = answers(&format!(
        "{PRELUDE}import {{ items }} from './items';\nconst f = () => 1;\nconst q1 = f();\nconst q2 = items.map((x) => x);\nconst q3 = items.length;\nconst q4 = window.innerWidth;\nconst q5 = <div />;\nconst q6 = new Date();\nconst q7 = {{ ...items }};\nconst q8 = 'k' in items;\nlet maybe = true;\nconst q9 = maybe && read();\n"
    ));
    let kind = |name: &str| match a.get(name) {
        Reruns::Unknown(why) => why.kind,
        answer => panic!("{name}: {answer:?}"),
    };
    assert_eq!(kind("q1"), Undecided::Call);
    assert_eq!(kind("q2"), Undecided::Call);
    assert_eq!(kind("q3"), Undecided::Member);
    assert_eq!(kind("q4"), Undecided::Global);
    assert_eq!(kind("q5"), Undecided::Jsx);
    assert_eq!(kind("q6"), Undecided::Other);
    assert_eq!(kind("q7"), Undecided::Other);
    assert_eq!(kind("q8"), Undecided::Other);
    // A proven read on a branch not decided may never run: no evidence.
    assert_eq!(kind("q9"), Undecided::Conditional);
}

#[test]
fn opaque_modules_keep_only_the_leaves_that_need_no_module_fact() {
    let a = answers(
        "const NAME = 'x';\nlet v = 1;\neval('v = 2');\nconst q1 = typeof window === 'undefined';\nconst q2 = v;\nconst q3 = NAME + '!';\nconst q4 = NAME;",
    );
    assert_eq!(a.get("q1"), Reruns::No(Settled::Invariant));
    assert!(matches!(a.get("q2"), Reruns::Unknown(why) if why.kind == Undecided::Opaque));
    // A constant read as a whole; converted, only what the constants fold is a primitive, and
    // an opaque module's constants fold nothing.
    assert!(matches!(a.get("q3"), Reruns::Unknown(why) if why.kind == Undecided::Opaque));
    assert_eq!(a.get("q4"), Reruns::No(Settled::Invariant));
}

/// The const objects of #33's review rounds (rev5 B2, rev6 B1/B2, sol3's alias): closed data
/// through TypeScript wrappers and `Object.freeze`, with methods, written with primitives; and
/// every declined form.
#[test]
fn closed_data_core() {
    let cases: &[(&str, Option<bool>)] = &[
        // (declaration and uses, Some(written) when closed)
        ("const o = { on: true };\nvoid o.on;", Some(false)),
        ("const o = { on: true } as const;\nvoid o.on;", Some(false)),
        (
            "type F = { on: boolean };\nconst o = { on: true } satisfies F;\nvoid o.on;",
            Some(false),
        ),
        (
            "const o = Object.freeze({ on: true });\nvoid o.on;",
            Some(false),
        ),
        (
            "const o = Object.freeze({ on: true } as const);\nvoid o.on;",
            Some(false),
        ),
        ("const o = ({ on: true })!;\nvoid o.on;", Some(false)),
        (
            "const o = { on: true, f() { return 1; }, g: () => 2 };\nvoid o.on;",
            Some(false),
        ),
        (
            "const o = { on: true };\no.on = false;\nvoid o.on;",
            Some(true),
        ),
        (
            "const o = { on: true };\nexport const flip = () => { o.on = !o.on; };",
            Some(true),
        ),
        ("const o = { on: true };\ndelete o.on;", Some(true)),
        ("const o = { n: 0 };\no.n++;\no.n += 2;", Some(true)),
        (
            "const o = { a: 'x', inner: { on: true } };\nf(o.inner.on);\nfunction f(x) {}",
            Some(false),
        ),
        (
            "const o = { a: 'x' };\nconst v = o.a;\nf(`${o.a}`);\nfunction f(x) {}",
            Some(false),
        ),
        (
            "const o = ['a', , 'b'];\nconst v = o[0] + o.length;",
            Some(false),
        ),
        (
            "const o = { 'quoted': 1, 2: 'two' };\nvoid o.quoted;",
            Some(false),
        ),
        (
            "const o = { s: 'a' };\nconst v = o.s.toUpperCase();",
            Some(false),
        ),
        // Declined.
        ("const o = { get on() { return true; } };\nvoid o.on;", None),
        ("const o = { set on(v) {} };\nvoid o.on;", None),
        (
            "const k = 'on';\nconst o = { [k]: true };\nvoid o.on;",
            None,
        ),
        ("const on = true;\nconst o = { on };\nvoid o.on;", None),
        (
            "const base = { on: true };\nconst o = { ...base };\nvoid o.on;",
            None,
        ),
        ("const o = { __proto__: null };\nvoid o.on;", None),
        (
            "const o = { toString() { return 'x'; } };\nvoid o.on;",
            None,
        ),
        (
            "const o = { on: true };\nObject.defineProperty(o, 'on', { get() { return 1; } });",
            None,
        ),
        (
            "const o = { inner: { on: true } };\nObject.defineProperty(o.inner, 'on', { get() { return 1; } });",
            None,
        ),
        (
            "const o = { child: { on: true } };\nconst alias = o.child;",
            None,
        ),
        // Per key (#65 item 1): a chain passed on that reads a primitive is closed, though the
        // literal holds an object at that depth; one that reads the object is not.
        (
            "const o = { a: 'x', inner: { on: true } };\nconst v = o.a;",
            Some(false),
        ),
        (
            "const o = { a: 'x', inner: { on: true } };\nconst v = o['a'];",
            Some(false),
        ),
        (
            "const o = { list: ['x', { on: true }] };\nconst v = o.list[0];",
            Some(false),
        ),
        (
            "const o = { a: 'x', inner: { on: true } };\nconst v = o.inner.on;",
            Some(false),
        ),
        (
            "const o = { a: 'x', inner: { on: true } };\nconst v = o.missing;",
            Some(false),
        ),
        (
            "const o = { a: 'x', inner: { on: true } };\no.a.toUpperCase();",
            Some(false),
        ),
        (
            "const o = { a: 'x', inner: { on: true } };\nconst v = o.inner;",
            None,
        ),
        (
            "const o = { a: 'x', list: [{ on: true }] };\nconst v = o.list[0];",
            None,
        ),
        (
            "const o = { a: 'x', inner: { on: true } };\nconst v = o[k];",
            None,
        ),
        (
            "const o = { a: 'x', inner: { on: true } };\no.inner.toString();",
            None,
        ),
        // The same key twice: the last wins, and either may be the object.
        (
            "const o = { a: { on: true }, a: 'x' };\nconst v = o.a;",
            None,
        ),
        (
            "const o = { a: 'x', a: { on: true } };\nconst v = o.a;",
            None,
        ),
        // A use before the declaration (a hoisted function): the depth rule.
        (
            "function f() { return o.a; }\nconst o = { a: 'x', inner: { on: true } };",
            None,
        ),
        (
            "const o = { on: true };\no.__proto__ = { get on() { return 1; } };",
            None,
        ),
        ("const o = { on: true };\no['__proto__'] = 1;", None),
        ("const k = 'a';\nconst o = { on: true };\no[k] = 1;", None),
        ("const o = { inner: {} };\no.inner = { on: true };", None),
        ("const o = { on: true };\no.on = window.value;", None),
        ("export const o = { on: true };\nvoid o.on;", None),
        ("let o = { on: true };\nvoid o.on;", None),
        ("const o = { on: true, f() {} };\no.f();", None),
        ("const o = { on: true };\nconst p = o;", None),
        ("const o = { re: /x/ };\nvoid o.re;", None),
        ("const o = { t: `${1}` };\nvoid o.t;", None),
        (
            "const Object = { freeze: (x) => x };\nconst o = Object.freeze({ on: true });\nvoid o.on;",
            None,
        ),
        ("const o = { list: [1] };\no.list.push(2);", None),
    ];
    for (source, expected) in cases {
        let a = answers(source);
        let data = a.data("o");
        match (expected, data) {
            (Some(written), Data::Closed(closed)) => {
                assert_eq!(closed.written, *written, "{source}");
                assert_eq!(closed.origin, DataOrigin::Literal, "{source}");
            }
            (None, Data::Unknown(_)) => {}
            _ => panic!("{source}: {data:?}, expected closed {expected:?}"),
        }
    }
    let a = answers("export const o = {};");
    assert_eq!(a.data("o"), Data::Unknown(DataUndecided::Exported));
    // Closure and write evidence are answered independently (review of #73/#65, blocker 3): a
    // write wins over an export or an escape seen before it, an escape over an export.
    for source in [
        "export const o = { on: true };\no.on = window.value;",
        "const o = { on: true };\nexport { o };\no.on = window.value;",
        "const o = { on: true };\nf(o);\no.on = window.value;",
        // A write whose value is always a primitive is the module's write too (review round 2
        // of #73/#65): a template or `+` of what comes from elsewhere is that text.
        "export const o = { on: \"\" };\no.on = `${window.value}`;",
        "export const o = { on: \"\" };\no.on = \"\" + window.value;",
        "export const o = { on: \"\" };\no.on += window.value;",
        "const o = { on: \"\" };\no[\"on\"] = `${window.value}`;\nexport { o };",
    ] {
        assert!(
            matches!(
                answers(source).data("o"),
                Data::Unknown(DataUndecided::Written(_))
            ),
            "{source}: {:?}",
            answers(source).data("o")
        );
    }
    for source in [
        "export const o = { inner: { on: true } };\nconst alias = o.inner;",
        "const o = { on: true };\nexport { o };\nObject.assign(o, { on: window.value });",
    ] {
        assert!(
            matches!(
                answers(source).data("o"),
                Data::Unknown(DataUndecided::Escapes(_))
            ),
            "{source}: {:?}",
            answers(source).data("o")
        );
    }
}

/// Review of #73/#65, blocker 1: a numeric key is never spelled by Rust's float formatting.
/// JavaScript names `1000000000000000.25` `"1000000000000000.2"` (Rust's shortest digits break
/// the tie to `...0.3`), so neither a literal's member nor a lookup is keyed by a number other
/// than a whole one up to 2^53: the chain keeps the depth rule. Each was closed on 7b34d563.
#[test]
fn a_numeric_key_is_keyed_only_as_a_whole_number() {
    for source in [
        "const o = { 1000000000000000.25: { html: 'x' } };\nconst alias = o['1000000000000000.2'];",
        "const o = { '1000000000000000.2': { html: 'x' } };\nconst alias = o[1000000000000000.25];",
        "const o = { 1000000000000000.25: { html: 'x' }, a: 'x' };\nconst v = o.a;",
        "const o = { 0.5: { html: 'x' } };\nconst alias = o['0.5'];",
        "const o = { 1e21: { html: 'x' } };\nconst alias = o['1e+21'];",
        "const o = { a: 'x', inner: { on: true } };\nconst alias = o[1.5];",
        // A whole number names its key exactly: the object it reads is still handed out.
        "const o = { 1: { html: 'x' } };\nconst alias = o['1'];",
        "const o = { '1': { html: 'x' } };\nconst alias = o[1];",
        "const o = [{ html: 'x' }];\nconst alias = o[0];",
    ] {
        assert!(
            matches!(
                answers(source).data("o"),
                Data::Unknown(DataUndecided::Escapes(_))
            ),
            "{source}: {:?}",
            answers(source).data("o")
        );
    }
    // A whole number names its key exactly: a primitive beside an object.
    for source in [
        "const o = { 1: 'x', 2: { on: true } };\nconst v = o[1];",
        "const o = { 1: 'x', 2: { on: true } };\nconst v = o['1'];",
        "const o = ['x', { on: true }];\nconst v = o[0];",
        "const o = { 0x10: 'x', 2: { on: true } };\nconst v = o['16'];",
    ] {
        assert!(
            matches!(answers(source).data("o"), Data::Closed(_)),
            "{source}: {:?}",
            answers(source).data("o")
        );
    }
    // The review's `Evaluation::link` reproducer: a signal getter installed through the alias
    // is read through the other spelling. It may re-run: not `No(Invariant)`.
    let a = answers(
        "import { createSignal } from 'solid-js';
const [label, setLabel] = createSignal('before');
export const write = () => setLabel('after');
const o = { 1000000000000000.25: { label: 'initial' } };
const member = o['1000000000000000.2'];
Object.defineProperty(member, 'label', { get: label });
const q = o['1000000000000000.2'].label;",
    );
    assert!(matches!(
        a.data("o"),
        Data::Unknown(DataUndecided::Escapes(_))
    ));
    assert!(!matches!(a.get("q"), Reruns::No(_)), "{:?}", a.get("q"));
}

/// PR #68 review, finding 1: a function is an object at any depth. A literal that holds one
/// (an arrow, a function expression, a method; frozen or not, in an array or an object) keeps
/// its plain member reads, and declines every chain passed on or called that reaches it or
/// goes through it: whoever receives the function, or its `prototype`, can define a getter
/// on it. A chain whose static keys lead to a primitive beside it is closed (#65 item 1,
/// #65's PR #68 follow-up 2).
#[test]
fn a_function_valued_member_passed_on_opens_the_data() {
    let closed: &[&str] = &[
        "const o = { f() {} };
if (o.f.x) {}",
        "const o = { on: true, f: () => 1 };
void o.on;
void o.f.length;",
        "const o = Object.freeze({ f() {} });
void o.f;",
        "const o = [function () {}];
void o[0].x;",
        // No function: a chain below the deepest object hands out a primitive.
        "const o = { a: 'x', inner: { k: 'v' } };
const v = o.inner.k;",
        // Per key: a primitive beside a function.
        "const o = { label: 'x', f() {} };
const v = o.label;",
        "const o = { label: 'x', inner: { f: () => 1, k: 'v' } };
const v = o.inner.k;",
    ];
    for source in closed {
        assert!(
            matches!(answers(source).data("o"), Data::Closed(_)),
            "{source}"
        );
    }
    let declined: &[&str] = &[
        "const o = { f() {} };
const alias = o.f;",
        "const o = Object.freeze({ f() {} });
const alias = o.f;",
        "const o = { f: function () {} };
const proto = o.f.prototype;",
        "const o = [function () {}];
const alias = o[0];",
        "const o = { inner: { f: () => 1 } };
const alias = o.inner.f;",
        "const o = { f() {} };
Object.defineProperty(o.f, 'x', { get: () => 1 });",
        "const o = { f() {} };
o.f.call(null);",
        "const o = { f() {} };
o.f.bind(null);",
        "const o = { f() {} };
new o.f();",
        "const o = { f() {} };
o.f``;",
        "const o = { f() {} };
const { f } = o;",
        "const o = { f() {} };
const e = <button onClick={o.f} />;",
        "const o = { f() {} };
export default o.f;",
        "const o = { label: 'x', f() {} };
const v = o[label];",
        "const o = { label: 'x', inner: { f: () => 1 } };
const v = o.inner;",
    ];
    for source in declined {
        assert!(
            matches!(
                answers(source).data("o"),
                Data::Unknown(DataUndecided::Escapes(_))
            ),
            "{source}: {:?}",
            answers(source).data("o")
        );
    }
    // The review's reproducer: the guard is not a constant.
    let a = answers(
        "import { createSignal } from 'solid-js';
const [s, setS] = createSignal(true);
export const write = () => setS(false);
const o = { f() {} };
const alias = o.f;
Object.defineProperty(alias, 'x', { get: s });
const q = o.f.x;",
    );
    assert!(matches!(a.get("q"), Reruns::Unknown(why) if why.kind == Undecided::Member));
}

/// PR #68 review, finding 2: a spread runs its source's getters, a conversion runs whatever
/// conversion method the value holds, copies or inherits, and `untrack` ends before its result
/// is converted.
#[test]
fn spreads_and_conversions_run_user_code() {
    let a = answers(&format!(
        "{PRELUDE}const o = {{ a: 1 }};
void o.a;
const K = 'toString';
const q1 = Boolean({{ ...{{ get x() {{ return read(); }} }} }});
const q2 = String({{ ...{{ toString: () => String(read()) }} }});
const q3 = String({{ __proto__: {{ toString: () => String(read()) }} }});
const q4 = String(untrack(() => ({{ toString: () => String(read()) }})));
const q5 = untrack(() => String(read()));
const q6 = `${{untrack(() => (read() ? 'on' : ''))}}`;
const q7 = 'a' + untrack(read);
const q8 = String({{ [K]: () => String(read()) }});
const q9 = `${{{{ valueOf() {{ return read(); }} }}}}`;
const q10 = Boolean({{ ...{{ a: 1 }}, ...{{ ...{{ b: 2 }} }} }});
const q11 = String({{ ...{{ a: 1 }} }});
const q12 = Boolean({{ ...{{ set x(v) {{}} }} }});
const q13 = String({{ a: 1 }});
const q14 = Boolean({{ toString: () => read() }});
const q15 = 'a' + untrack(() => read() + 1);
const q16 = `${{untrack(() => read() || {{}})}}`;
const q17 = +untrack(() => store);
const q18 = untrack(() => store) < 1;
const q19 = {{ [untrack(() => store)]: 1 }};
const q20 = [untrack(read)].join(' ');
"
    ));
    let kind = |name: &str| match a.get(name) {
        Reruns::Unknown(why) => why.kind,
        answer => panic!("{name}: {answer:?}"),
    };
    assert_eq!(kind("q1"), Undecided::Other);
    assert_eq!(kind("q2"), Undecided::Converted);
    assert_eq!(kind("q3"), Undecided::Converted);
    assert_eq!(kind("q4"), Undecided::Converted);
    assert_eq!(a.get("q5"), Reruns::No(Settled::Snapshot));
    // A callback that yields a primitive: nothing to convert.
    assert_eq!(a.get("q6"), Reruns::No(Settled::Snapshot));
    assert_eq!(kind("q7"), Undecided::Converted);
    assert_eq!(kind("q8"), Undecided::Converted);
    assert_eq!(kind("q9"), Undecided::Converted);
    assert_eq!(a.get("q10"), Reruns::No(Settled::Invariant));
    assert_eq!(kind("q11"), Undecided::Converted);
    assert_eq!(kind("q12"), Undecided::Other);
    assert_eq!(a.get("q13"), Reruns::No(Settled::Invariant));
    // Not converted: holding a conversion method runs nothing.
    assert_eq!(a.get("q14"), Reruns::No(Settled::Invariant));
    assert_eq!(a.get("q15"), Reruns::No(Settled::Snapshot));
    for name in ["q16", "q17", "q18", "q19", "q20"] {
        assert_eq!(kind(name), Undecided::Converted, "{name}");
    }
}

/// A `const` whose initializer never changes is constant as a whole value; converted, it may
/// be an object whose conversion method is user code (found by the runtime probes: `const hk
/// = { toString: () => String(s()) }` was `No(Constant)` in a template), and so may a
/// function (`f.toString = …`).
#[test]
fn a_constant_object_is_not_a_constant_text() {
    let a = answers(&format!(
        "{PRELUDE}const hk = {{ toString: () => String(read()) }};\nconst flag = isServer;\nconst fn1 = () => 1;\nconst fn2 = () => 2;\nfn2.toString = () => String(read());\nconst q1 = hk;\nconst q2 = `${{hk}}`;\nconst q3 = [hk].join(' ');\nconst q4 = hk + '';\nconst q5 = `${{flag}}`;\nconst q6 = `${{fn1}}`;\nconst q7 = `${{fn2}}`;\nconst q8 = flag ? 'a' : 'b';\n"
    ));
    assert_eq!(a.get("q1"), Reruns::No(Settled::Invariant));
    for name in ["q2", "q3", "q4", "q5", "q6", "q7"] {
        assert!(
            matches!(a.get(name), Reruns::Unknown(why) if why.kind == Undecided::Converted),
            "{name}: {:?}",
            a.get(name)
        );
    }
    assert_eq!(a.get("q8"), Reruns::No(Settled::Invariant));
}

/// A store's proxy tracks a read of an own or absent key; it hands out what its target
/// inherits (`toString`, an array's `map`, `constructor`) untracked (found by the runtime
/// probes: `store.toString` was `Yes` and never re-ran).
#[test]
fn a_stores_inherited_members_are_not_evidence() {
    let a = answers(&format!(
        "{PRELUDE}const K = 'on';\nconst M = 'map';\nlet k: any;\nconst q1 = store.on;\nconst q2 = store.toString;\nconst q3 = store.constructor;\nconst q4 = store.list.map;\nconst q5 = store.map;\nconst q6 = store[K];\nconst q7 = store[M];\nconst q8 = store[k];\nconst q9 = store[0];\nconst q10 = store.missing;\nconst q11 = store.__proto__;\nconst q12 = store.length;\n"
    ));
    for name in ["q1", "q4", "q6", "q9", "q10", "q12"] {
        assert_eq!(yes(a.get(name)), Some(Tracked::Store), "{name}");
    }
    for name in ["q2", "q3", "q5", "q7", "q11"] {
        assert!(
            matches!(a.get(name), Reruns::Unknown(why) if why.kind == Undecided::Member),
            "{name}: {:?}",
            a.get(name)
        );
    }
    // A key not known may name an inherited member (or be a symbol).
    assert!(matches!(a.get("q8"), Reruns::Unknown(_)));
}

/// #149: a `const` the constants know only as a choice (`Value::OneOf`) holds the value its
/// initializer chose when it ran. Reading it again gives that value (`Settled::Fixed`: it never
/// changes, `Reruns::never_changes`), but what chose it may have changed since: it is
/// `Settled::Invariant` only when its initializer is (`Origins::constant`). It used to be
/// `Invariant` whatever chose it, so `const ok = !props.user; if (ok) return null` was a
/// condition that never changes.
#[test]
fn a_choice_is_fixed_not_invariant() {
    let a = answers(&format!(
        "{PRELUDE}const PICK = typeof window === 'undefined' ? 'server' : 'client';
const ON = isServer ? 1 : 2;
const ONE = 'x';
const dev = import.meta.env.MODE === 'development';
const chosen = read() === 1;
const q1 = PICK;
const q2 = ON === 1;
const q3 = ONE;
const q4 = dev;
const q5 = chosen;
const q6 = chosen ? 'a' : 'b';
const q7 = `${{chosen}}`;
const q8 = !chosen && ONE;
function Card(props) {{
  const ok = !props.user;
  const big = props.n > 1;
  const label = props.wide ? 'wide' : 'w';
  const q9 = ok;
  const q10 = big ? 'b' : 's';
  const q11 = label.length;
  const q12 = typeof ok;
  const name = props.name;
  const q13 = name;
  return null;
}}
"
    ));
    // Chosen by what never changes: invariant.
    for name in ["q1", "q2", "q3"] {
        assert_eq!(a.get(name), Reruns::No(Settled::Invariant), "{name}");
        assert!(
            a.get(name).invariant() && a.get(name).never_changes(),
            "{name}"
        );
    }
    // Chosen by a signal's read, a prop, the build's environment (which the rule that needs it
    // asks itself: `Origins::environment`): the value never changes, its source may.
    for name in ["q4", "q5", "q6", "q7", "q8", "q9", "q10", "q11", "q12"] {
        assert_eq!(a.get(name), Reruns::No(Settled::Fixed), "{name}");
        assert!(!a.get(name).invariant(), "{name}");
        assert!(a.get(name).never_changes(), "{name}");
    }
    // A `const` the constants do not know at all: a snapshot, as before.
    assert_eq!(a.get("q13"), Reruns::No(Settled::Snapshot));
    assert!(!a.get("q13").never_changes());
}

/// `typeof` of a global runs its accessor when a module defined one on the global object: only
/// the hosts' own globals are whether they exist.
#[test]
fn typeof_a_global_is_decided_for_the_hosts_own() {
    let a = answers(
        "const q1 = typeof window === 'undefined';
const q2 = typeof document;
const q3 = typeof PR68Global;
const q4 = typeof process !== 'undefined' && typeof requestAnimationFrame;
let local = 1;
const q5 = typeof local;",
    );
    assert_eq!(a.get("q1"), Reruns::No(Settled::Invariant));
    assert_eq!(a.get("q2"), Reruns::No(Settled::Invariant));
    assert!(matches!(a.get("q3"), Reruns::Unknown(why) if why.kind == Undecided::Global));
    assert_eq!(a.get("q4"), Reruns::No(Settled::Invariant));
    assert_eq!(a.get("q5"), Reruns::No(Settled::Snapshot));
}

/// PR #68 review, finding 3: what an optional chain evaluates after a `?.` (a key, the
/// arguments) may never run; a logical assignment's right side neither.
#[test]
fn what_a_short_circuit_may_skip_is_not_evidence() {
    let a = answers(&format!(
        "{PRELUDE}const o = {{}};
void o.x;
const f = null;
let x: any;
const q1 = o.missing?.[read()];
const q2 = f?.(read());
const q3 = x?.a.b[read()];
const q4 = x?.a.b(read());
const q5 = x.a?.(read());
const q6 = (x?.a)[read()];
const q7 = (x?.a)(read());
const q8 = x[read()]?.a;
const q9 = x(read())?.a;
const q10 = x?.[read()];
const q11 = x?.a!.b[read()];
const q12 = x?.a(1)[read()];
const q13 = (x ||= read());
const q14 = (x &&= read());
const q15 = (x ??= read());
const q16 = (x = read());
const q17 = read?.();
const q18 = store?.on;
const q19 = x?.a.b(1).c(read());
const q20 = x?.[0][read()];
"
    ));
    for name in [
        "q1", "q2", "q3", "q4", "q5", "q10", "q11", "q12", "q13", "q14", "q15", "q19", "q20",
    ] {
        assert!(
            matches!(a.get(name), Reruns::Unknown(_)),
            "{name}: {:?}",
            a.get(name)
        );
    }
    // With nothing else undecided before it, the reason is the read that may never run.
    for name in ["q1", "q2", "q13", "q14", "q15"] {
        assert!(
            matches!(a.get(name), Reruns::Unknown(why) if why.kind == Undecided::Conditional),
            "{name}: {:?}",
            a.get(name)
        );
    }
    // A parenthesis ends the chain: what follows it runs (or the read throws).
    for name in ["q6", "q7", "q8", "q9", "q16", "q17"] {
        assert_eq!(yes(a.get(name)), Some(Tracked::Accessor), "{name}");
    }
    // A store is never nullish: its first read runs.
    assert_eq!(yes(a.get("q18")), Some(Tracked::Store));
}

/// PR #68 review, finding 3: each link of a member chain has its own answer, whichever
/// expression around it was asked first.
#[test]
fn a_parts_answer_does_not_depend_on_the_order_of_questions() {
    let source = format!(
        "{PRELUDE}const o = {{ x: {{}} }};
void o.x;
export const all = [o.x[read()], store.a.b[read()], [read()].filter(Boolean).filter(Boolean).join(' '), o.x?.[read()]];"
    );
    let allocator = Allocator::default();
    let document = Document::new(&source, "test.tsx");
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
    // The expressions in source order (outer first), by a visitor that asks as it goes, and the
    // same in the opposite order of questions: collect the answers by span and compare.
    struct Ask<'s, 'f> {
        inputs: &'s Inputs<'f>,
        evaluation: &'s Evaluation,
        inner_first: bool,
        answers: Vec<(oxc_span::Span, Reruns)>,
    }
    impl<'a> Visit<'a> for Ask<'_, '_> {
        fn visit_expression(&mut self, expression: &Expression<'a>) {
            use oxc_span::GetSpan as _;
            if self.inner_first {
                walk::walk_expression(self, expression);
            }
            let answer = self.evaluation.of(self.inputs, expression);
            self.answers.push((expression.span(), answer));
            if !self.inner_first {
                walk::walk_expression(self, expression);
            }
        }
    }
    let ask = |inner_first: bool| {
        let evaluation = Evaluation::new();
        let mut ask = Ask {
            inputs: &inputs,
            evaluation: &evaluation,
            inner_first,
            answers: Vec::new(),
        };
        ask.visit_program(&module.program);
        ask.answers.sort_by_key(|(span, _)| (span.start, span.end));
        ask.answers
    };
    let outer = ask(false);
    let inner = ask(true);
    assert_eq!(outer, inner);
    // And each alone, on a fresh fact.
    struct Alone<'s, 'f> {
        inputs: &'s Inputs<'f>,
        answers: Vec<(oxc_span::Span, Reruns)>,
    }
    impl<'a> Visit<'a> for Alone<'_, '_> {
        fn visit_expression(&mut self, expression: &Expression<'a>) {
            use oxc_span::GetSpan as _;
            let answer = Evaluation::new().of(self.inputs, expression);
            self.answers.push((expression.span(), answer));
            walk::walk_expression(self, expression);
        }
    }
    let mut alone = Alone {
        inputs: &inputs,
        answers: Vec::new(),
    };
    alone.visit_program(&module.program);
    alone
        .answers
        .sort_by_key(|(span, _)| (span.start, span.end));
    assert_eq!(outer, alone.answers);
    // The review's case: `o.x` is closed data whoever asks, and `o.x[read()]` reads.
    let text = |span: oxc_span::Span| &source[span.start as usize..span.end as usize];
    let of = |wanted: &str| {
        outer
            .iter()
            .find(|(span, _)| text(*span) == wanted)
            .unwrap_or_else(|| panic!("{wanted}"))
            .1
    };
    assert_eq!(of("o.x"), Reruns::No(Settled::Invariant));
    assert_eq!(yes(of("o.x[read()]")), Some(Tracked::Accessor));
    assert_eq!(yes(of("store.a")), Some(Tracked::Store));
    assert_eq!(yes(of("store.a.b[read()]")), Some(Tracked::Store));
    assert!(
        matches!(of("o.x?.[read()]"), Reruns::Unknown(why) if why.kind == Undecided::Conditional)
    );
}

/// What closed data means to the evaluation: `No`, `Constant` when nothing writes it.
#[test]
fn closed_members_are_not_evidence() {
    let a = answers(&format!(
        "{PRELUDE}const o = {{ on: true, label: 'x' }} as const;\nconst w = {{ on: true }};\nexport const flip = () => {{ w.on = !w.on; }};\nconst q1 = 'base ' + (o.on ? 'on' : '');\nconst q2 = [o.label, w.on && 'x'].join(' ');\nconst q3 = `${{o.label}} ${{read() ? 'a' : ''}}`;\n"
    ));
    assert_eq!(a.get("q1"), Reruns::No(Settled::Invariant));
    assert_eq!(a.get("q2"), Reruns::No(Settled::Snapshot));
    assert_eq!(yes(a.get("q3")), Some(Tracked::Accessor));
}

/// A stylesheet import is closed only under a host that knows its bundler.
#[test]
fn stylesheet_imports_need_the_bundler_premise() {
    let source = "import styles from './x.module.css';\nimport * as other from './y.css?inline';\nconst q = `${styles.a} ${other.b}`;";
    let a = answers(source);
    assert!(matches!(a.data("styles"), Data::Unknown(_)));
    assert!(matches!(a.get("q"), Reruns::Unknown(_)));
    let a = answers_in(source, Host::SOLID.bundled(true));
    assert!(matches!(
        a.data("styles"),
        Data::Closed(closed) if closed.origin == DataOrigin::Stylesheet
    ));
    assert_eq!(a.get("q"), Reruns::No(Settled::Invariant));
}

/// A store or a rendered component's props is open data: its reads are tracked.
#[test]
fn reactive_sources_are_open() {
    let a = answers(&format!(
        "{PRELUDE}function Row(props) {{ return <i title={{props.t}} />; }}\nconst e = <Row t='a' />;\n"
    ));
    assert_eq!(a.data("store"), Data::Open(Tracked::Store));
}

/// Every expression of the module asked (the most a rule can ask): linear in the module on
/// the shapes that grow what the fact walks.
#[test]
fn asking_every_expression_is_linear() {
    fn sweep(source: &str, inner_first: bool) -> usize {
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
        struct Every<'s, 'f> {
            inputs: &'s Inputs<'f>,
            evaluation: &'s Evaluation,
            inner_first: bool,
            yes: usize,
        }
        impl<'a> Visit<'a> for Every<'_, '_> {
            fn visit_expression(&mut self, expression: &Expression<'a>) {
                if self.inner_first {
                    walk::walk_expression(self, expression);
                }
                if self.evaluation.of(self.inputs, expression).is_yes() {
                    self.yes += 1;
                }
                if !self.inner_first {
                    walk::walk_expression(self, expression);
                }
            }
        }
        let mut every = Every {
            inputs: &inputs,
            evaluation: &evaluation,
            inner_first,
            yes: 0,
        };
        every.visit_program(&module.program);
        every.yes
    }
    let prelude = "import { createSignal } from 'solid-js';\nconst [a, setA] = createSignal(0);\nexport const write = () => setA(1);\n";
    type Shape = (&'static str, fn(usize) -> String);
    let shapes: [Shape; 15] = [
        // Fact C7: n derived accessors, each calling the one before and called once.
        ("derived accessor chain", |n| {
            let mut source = String::from("const f0 = () => a();\n");
            for index in 1..n {
                writeln!(
                    source,
                    "const f{index} = () => a() + f{}();\nexport const q{index} = f{index}() ? 'x' : '';",
                    index - 1
                )
                .unwrap();
            }
            source
        }),
        // One accessor called n times, each call in a function of its own.
        ("derived accessor called often", |n| {
            let mut source = String::from("const f = () => a() + 1;\n");
            for index in 0..n {
                writeln!(source, "export const q{index} = () => f() + f();").unwrap();
            }
            source
        }),
        // PR #68 review, finding 7: each `.filter(Boolean)` walked its whole receiver chain.
        ("chained filters", |n| {
            format!(
                "export const q = ['x', a()]{}.join('');\n",
                ".filter(Boolean)".repeat(n)
            )
        }),
        ("keyed member chain", |n| {
            format!("export const q = o{}.x;\n", ".x[a()]".repeat(n))
        }),
        ("optional chain", |n| {
            format!("export const q = store{}?.x;\n", "?.x[a()]".repeat(n))
        }),
        ("call chain", |n| {
            format!("export const q = store{};\n", ".x(a())?.y".repeat(n))
        }),
        ("spread literals", |n| {
            format!(
                "export const q = String({{ {} }});\n",
                "...{ k: a(), get g() { return 1; } }, ".repeat(n)
            )
        }),
        ("untrack converted", |n| {
            format!(
                "import {{ untrack }} from 'solid-js';\nexport const q = [{}].join(' ');\n",
                "untrack(() => (a() ? 'x' : a() ? 'y' : 'z')), ".repeat(n)
            )
        }),
        ("many candidates", |n| {
            let mut source =
                String::from("const o = { k: 'x' };\nexport const C = () => <section>\n");
            for index in 0..n {
                writeln!(source, "<p class={{a() + ' ' + o.k + '{index}'}} />").unwrap();
            }
            source.push_str("</section>;\n");
            source
        }),
        ("long && chain", |n| {
            let mut source = String::from("export const q = a()");
            for index in 0..n {
                write!(source, " && x{}", index % 10).unwrap();
            }
            source.push_str(";\n");
            source
        }),
        ("long ?? chain", |n| {
            let mut source = String::from("export const q = a()");
            for index in 0..n {
                write!(source, " ?? 'v{index}'").unwrap();
            }
            source.push_str(";\n");
            source
        }),
        ("big array joined", |n| {
            let mut source = String::from("export const q = [");
            for index in 0..n {
                write!(source, "'c{index}', a() ? 'x' : '', ").unwrap();
            }
            source.push_str("].filter(Boolean).join(' ');\n");
            source
        }),
        ("deep member chain", |n| {
            let mut source = String::from("export const q = [store");
            for index in 0..n {
                write!(source, ".m{index}").unwrap();
            }
            source.push_str("];\n");
            source
        }),
        // #149: each choice's binding answered from the constants and the origins, its
        // `.length` from the binding's answer.
        ("many chosen consts", |n| {
            let mut source = String::new();
            for index in 0..n {
                writeln!(
                    source,
                    "const c{index} = a() === {index};\nconst s{index} = c{index} ? 'ab' : 'c';\nexport const q{index} = s{index}.length + (c{index} ? `${{s{index}}}` : '');"
                )
                .unwrap();
            }
            source
        }),
        ("many const objects", |n| {
            let mut source = String::new();
            for index in 0..n {
                writeln!(
                    source,
                    "const o{index} = {{ on: {index} > 1, inner: {{ k: 'v' }} }} as const;\nexport const q{index} = o{index}.on ? o{index}.inner.k : 'no';"
                )
                .unwrap();
            }
            source
        }),
    ];
    for (name, shape) in shapes {
        scaling::assert_linear(
            &format!("evaluation: {name}"),
            64,
            |n| {
                format!(
                    "{prelude}const x0 = 1, x1 = 2, x2 = 3, x3 = 4, x4 = 5, x5 = 6, x6 = 7, x7 = 8, x8 = 9, x9 = 0;\nconst store = {{}};\nconst o = {{ x: {{}} }};\n{}",
                    shape(n)
                )
            },
            |source| sweep(source, false),
        );
        // The same, each prefix asked before the expression around it (shortest first).
        scaling::assert_linear(
            &format!("evaluation, inner first: {name}"),
            64,
            |n| {
                format!(
                    "{prelude}const x0 = 1, x1 = 2, x2 = 3, x3 = 4, x4 = 5, x5 = 6, x6 = 7, x7 = 8, x8 = 9, x9 = 0;\nconst store = {{}};\nconst o = {{ x: {{}} }};\n{}",
                    shape(n)
                )
            },
            |source| sweep(source, true),
        );
    }
}

/// Fact C7: a call of a derived accessor (a `const` arrow with no parameter, not `async`, whose
/// body is an expression, used only by calls) reads what its body reads: the body's certain
/// read fills `Slots::derived`, and the call's summary stays `main`'s unknown leaf.
#[test]
fn a_derived_accessors_call_reads_its_body() {
    let a = answers(&format!(
        "{PRELUDE}const open = () => read();
const big = () => memo() > 1;
const on = () => store.on;
const typed = (() => read() + 1) as () => number;
const q1 = open();
const q2 = big();
const q3 = on();
const q4 = `x ${{open()}}`;
const q5 = !open() && 'shut';
const q6 = typed();
const q7 = open() ? 'a' : 'b';
export const later = () => {{ const q8 = open(); return q8; }};
"
    ));
    assert_eq!(a.derived("q1"), Some(Tracked::Accessor));
    assert!(matches!(a.get("q1"), Reruns::Unknown(why) if why.kind == Undecided::Call));
    assert_eq!(a.derived("q2"), Some(Tracked::Memo));
    assert_eq!(a.derived("q3"), Some(Tracked::Store));
    assert_eq!(a.derived("q4"), Some(Tracked::Accessor));
    assert_eq!(a.derived("q5"), Some(Tracked::Accessor));
    assert_eq!(a.derived("q6"), Some(Tracked::Accessor));
    assert_eq!(a.derived("q7"), Some(Tracked::Accessor));
    assert_eq!(a.derived("q8"), Some(Tracked::Accessor));
}

/// What C7 does not follow: anything but a `const` arrow of that shape, one that escapes or is
/// rendered, an alias, a call with an argument or a `?.`, a body naming its enclosing
/// function's `this`, `arguments` or `new.target`, a call that may run before the binding is
/// initialized, a call on a branch the constants do not decide, and a body whose read is not
/// certain.
#[test]
fn what_a_derived_accessor_is_not() {
    let a = answers(&format!(
        "{PRELUDE}let l = () => read();
const fe = function () {{ return read(); }};
const p = (x) => read();
const as = async () => read();
const block = () => {{ return read(); }};
export const ex = () => read();
const passed = () => read();
untrack(passed);
const memoed = () => read();
const m2 = createMemo(memoed);
const member = () => read();
member.call(null);
const Tag = () => read();
const t = <Tag />;
const aliased = () => read();
const alias = aliased;
const args = () => read();
const opt = () => read();
let x = 1;
const cond = () => (x ? read() : 0);
const q1 = l();
const q2 = fe();
const q3 = p();
const q4 = as();
const q5 = block();
const q6 = ex();
const q7 = passed();
const q8 = memoed();
const q9 = member();
const q10 = Tag();
const q11 = alias();
const q12 = aliased();
const q13 = args(1);
const q14 = opt?.();
const q15 = cond();
const q16 = x ? opt() : 0;
const q17 = store?.[opt()];
"
    ));
    for name in [
        "q1", "q2", "q3", "q4", "q5", "q6", "q7", "q8", "q9", "q10", "q11", "q13", "q14", "q15",
        "q16", "q17",
    ] {
        assert_eq!(a.derived(name), None, "{name}");
    }
    // A plain alias is no escape: the binding's own calls are still followed.
    assert_eq!(a.derived("q12"), Some(Tracked::Accessor));

    let a = answers(&format!(
        "{PRELUDE}export function Holder() {{
  const me = () => this.on + read();
  const args = () => arguments[0] + read();
  const target = () => new.target && read();
  const q1 = me();
  const q2 = args();
  const q3 = target();
  return 1;
}}
"
    ));
    for name in ["q1", "q2", "q3"] {
        assert_eq!(a.derived(name), None, "{name}");
    }
}

/// Initialized wherever the call runs: written after the declarator, in its function or a
/// function written inside it that is not a declaration (hoisted, it may run first).
#[test]
fn a_derived_accessor_is_called_where_it_is_initialized() {
    let a = answers(&format!(
        "{PRELUDE}const q1 = early();
const early = () => read();
function hoisted() {{ const q2 = late(); return q2; }}
const late = () => read();
hoisted();
const inner = () => {{ const q3 = late(); return q3; }};
export const run = inner;
export class K {{ m() {{ const q4 = late(); return q4; }} }}
"
    ));
    assert_eq!(a.derived("q1"), None);
    assert_eq!(a.derived("q2"), None);
    assert_eq!(a.derived("q3"), Some(Tracked::Accessor));
    assert_eq!(a.derived("q4"), Some(Tracked::Accessor));
}

/// One level: a body that calls another accessor (or anything but a proven accessor or memo,
/// which may write the source it then reads) is no derived accessor's; a cycle answers nothing
/// and ends. A shadowing binding is its own accessor.
#[test]
fn nested_and_recursive_derived_accessors() {
    let a = answers(&format!(
        "{PRELUDE}const leaf = () => read();
const through = () => leaf();
const both = () => leaf() + memo();
const a1 = () => b1();
const b1 = () => a1();
const a2 = () => read() + b2();
const b2 = () => a2();
const self1 = () => self1();
const q1 = through();
const q2 = both();
const q3 = a1();
const q4 = a2();
const q5 = b2();
const q6 = self1();
{{
  const leaf = () => 1;
  const q7 = leaf();
}}
const q8 = leaf();
const writes = () => (setRead(1), read());
const assigns = () => ((store.x = 1), read());
const method = () => [1].includes(read());
const global = () => String(read());
const fresh = () => new Date(read()).getTime();
const q9 = writes();
const q10 = assigns();
const q11 = method();
const q12 = global();
const q13 = fresh();
const memoOnly = () => memo() > 1 && read() < 3;
const q14 = memoOnly();
"
    ));
    for name in ["q9", "q10", "q11", "q12", "q13"] {
        assert_eq!(a.derived(name), None, "{name}");
    }
    assert_eq!(a.derived("q14"), Some(Tracked::Memo));
    assert_eq!(a.derived("q1"), None);
    assert_eq!(a.derived("q2"), None);
    assert_eq!(a.derived("q3"), None);
    assert_eq!(a.derived("q4"), None);
    assert_eq!(a.derived("q5"), None);
    assert_eq!(a.derived("q6"), None);
    assert_eq!(a.derived("q7"), None);
    assert_eq!(a.derived("q8"), Some(Tracked::Accessor));
}

/// A derived accessor's body that reads a prop or a `let` written later is no certain read:
/// a prop is a getter only where the parent passes a wrapped expression (`Undecided::Props`).
#[test]
fn a_derived_accessors_unknown_leaves_are_no_evidence() {
    let a = answers(&format!(
        "{PRELUDE}export function Row(props) {{
  const open = () => props.open;
  const q1 = open();
  return <i title={{q1}} />;
}}
const t = <Row open={{read()}} />;
let later;
const reads = () => later;
const q2 = reads();
later = read;
"
    ));
    assert_eq!(a.derived("q1"), None);
    assert_eq!(a.derived("q2"), None);
}

/// C7's answers do not depend on which part, or which accessor, is asked first: every
/// expression asked outer first, inner first, and each alone on a fresh fact, around nested
/// and mutually recursive accessors.
#[test]
fn derived_answers_do_not_depend_on_the_order_of_questions() {
    let source = format!(
        "{PRELUDE}const leaf = () => read();
const pick = () => (memo() > 1 ? 'a' : 'b');
const through = () => leaf() + memo();
const a1 = () => store.on + b1();
const b1 = () => a1() + leaf();
export const all = [through(), b1(), leaf() && a1(), `${{pick()}}`, leaf() + pick()];"
    );
    let allocator = Allocator::default();
    let document = Document::new(&source, "test.tsx");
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
    struct Ask<'s, 'f> {
        inputs: &'s Inputs<'f>,
        evaluation: Option<&'s Evaluation>,
        inner_first: bool,
        answers: Vec<(oxc_span::Span, Slots)>,
    }
    impl<'a> Visit<'a> for Ask<'_, '_> {
        fn visit_expression(&mut self, expression: &Expression<'a>) {
            use oxc_span::GetSpan as _;
            if self.inner_first {
                walk::walk_expression(self, expression);
            }
            let answer = match self.evaluation {
                Some(evaluation) => evaluation.slots(self.inputs, expression),
                None => Evaluation::new().slots(self.inputs, expression),
            };
            self.answers.push((expression.span(), answer));
            if !self.inner_first {
                walk::walk_expression(self, expression);
            }
        }
    }
    let ask = |inner_first: bool, shared: bool| {
        let evaluation = Evaluation::new();
        let mut ask = Ask {
            inputs: &inputs,
            evaluation: shared.then_some(&evaluation),
            inner_first,
            answers: Vec::new(),
        };
        ask.visit_program(&module.program);
        ask.answers.sort_by_key(|(span, _)| (span.start, span.end));
        ask.answers
    };
    let outer = ask(false, true);
    assert_eq!(outer, ask(true, true));
    assert_eq!(outer, ask(false, false));
    let text = |span: oxc_span::Span| &source[span.start as usize..span.end as usize];
    let derived = |wanted: &str| {
        outer
            .iter()
            .find(|(span, _)| text(*span) == wanted)
            .unwrap_or_else(|| panic!("{wanted}"))
            .1
            .derived
            .map(|evidence| evidence.kind)
    };
    // A body calling another accessor is no derived accessor's.
    assert_eq!(derived("through()"), None);
    assert_eq!(derived("a1()"), None);
    assert_eq!(derived("b1()"), None);
    assert_eq!(derived("leaf() && a1()"), Some(Tracked::Accessor));
    assert_eq!(derived("`${pick()}`"), Some(Tracked::Memo));
    assert_eq!(derived("leaf() + pick()"), Some(Tracked::Accessor));
}
