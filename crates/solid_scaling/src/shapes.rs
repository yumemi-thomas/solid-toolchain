//! The shape catalog: every construct a module grows by, in every context it is written in, as a
//! TSX module of size `n`. Four patterns:
//!
//! - **siblings**: `n` of one thing side by side (elements, attributes on one element, exports,
//!   class members, imports, object keys, JSX children, statements);
//! - **nesting**: one thing nested `n` deep (JSX, `+` chains, member chains, conditionals,
//!   arrows, `Show` callbacks, parentheses, templates, blocks); these double as the stack-safety
//!   shapes (`tests/crash_parity.rs`);
//! - **references**: `n` references to one thing (one import, one `const`, one string, one
//!   signal, one prop, one component);
//! - **size**: one item of size `n` (a long string, a long import specifier, a long template, a
//!   long class list, a long comment).
//!
//! A shape is a construct (which builds the text that grows) in a context (which places it in a
//! module: at the top level, in a component, in an attribute, in a `Show` callback, …), so a cost
//! that only appears in one position (a rule reading only attributes, a pass only callbacks) is
//! met. Names are `pattern/construct@context`, stable: the pins name them.

use std::fmt::Write as _;

/// How a shape grows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    Siblings,
    Nesting,
    References,
    Size,
}

impl Pattern {
    pub fn name(self) -> &'static str {
        match self {
            Pattern::Siblings => "siblings",
            Pattern::Nesting => "nesting",
            Pattern::References => "references",
            Pattern::Size => "size",
        }
    }

    /// The smallest size the gate measures (then twice and four times it): items for siblings
    /// and references, levels for nesting, characters for size. `SOLID_SCALING_SCALE=<k>` multiplies
    /// it (to look at a case at larger sizes; the gate and its pins are at 1).
    pub fn n(self) -> usize {
        let scale = std::env::var("SOLID_SCALING_SCALE")
            .ok()
            .and_then(|scale| scale.parse::<usize>().ok())
            .unwrap_or(1);
        scale
            * match self {
                Pattern::Siblings | Pattern::References => 64,
                Pattern::Nesting => 256,
                Pattern::Size => 8192,
            }
    }
}

/// Where a construct's text goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Top-level items (declarations, imports, exports).
    Module,
    /// Statements.
    Statements,
    /// One expression.
    Expression,
    /// JSX children.
    Children,
    /// Attributes of one element.
    Attributes,
    /// Top-level items of a module TypeScript does not check (`// @ts-nocheck` before the
    /// prelude): what the rules that leave checked files to TypeScript read (`solid/imports`).
    Unchecked,
    /// A module graph: the top-level items of the module checked, then the modules its imports
    /// lead through, each after a [`FILE`] line. The check workload loads them as files of one
    /// project (so the cross-module rules' export queries walk the graph); a compile sees one
    /// module.
    Graph,
    /// Top-level items of a module-level `"use server"` file (the directive before the
    /// prelude): every export is a server function, so the pass traces each one's value.
    ServerModule,
}

/// What starts each further file of a [`Slot::Graph`] shape: this, the file's path, a line
/// break, then its text. A comment to a compile.
pub const FILE: &str = "\n//// ";

/// A construct: the text that grows with `n`, for one slot.
pub struct Construct {
    pub name: &'static str,
    pub pattern: Pattern,
    pub slot: Slot,
    pub build: fn(usize) -> String,
}

/// A context: a module holding a slot's text.
pub struct Context {
    pub name: &'static str,
    pub slot: Slot,
    pub wrap: fn(&str) -> String,
}

/// One shape of the catalog.
#[derive(Clone, Copy)]
pub struct Shape {
    pub construct: &'static Construct,
    pub context: &'static Context,
}

impl Shape {
    /// `pattern/construct@context`.
    pub fn name(&self) -> String {
        format!(
            "{}/{}@{}",
            self.construct.pattern.name(),
            self.construct.name,
            self.context.name
        )
    }

    pub fn pattern(&self) -> Pattern {
        self.construct.pattern
    }

    /// The module of size `n`.
    pub fn source(&self, n: usize) -> String {
        (self.context.wrap)(&(self.construct.build)(n))
    }
}

/// Every shape: each construct in each context of its slot. The constructs are [`CONSTRUCTS`],
/// then those added one file each under `src/shapes/` ([`ADDED`], in file name order).
pub fn all() -> Vec<Shape> {
    CONSTRUCTS
        .iter()
        .chain(ADDED.iter().flat_map(|constructs| constructs.iter()))
        .flat_map(|construct| {
            CONTEXTS
                .iter()
                .filter(move |context| context.slot == construct.slot)
                .map(move |context| Shape { construct, context })
        })
        .collect()
}

/// The shape named `name`.
pub fn named(name: &str) -> Option<Shape> {
    all().into_iter().find(|shape| shape.name() == name)
}

/// What every module starts with: Solid's primitives and control flow imported, a signal, a
/// constant, a local component, so the rules and the facts that read them have something to
/// read.
pub const PRELUDE: &str = "import { createSignal, createMemo, createEffect, Show, For } from \"solid-js\";\n\
import { helper, Comp } from \"./helper\";\n\
const [s, setS] = createSignal(0);\n\
const K = \"k\";\n";

fn module(body: &str) -> String {
    format!("{PRELUDE}{body}\n")
}

static CONTEXTS: [Context; 26] = [
    Context {
        name: "graph",
        slot: Slot::Graph,
        wrap: |text| module(text),
    },
    Context {
        name: "module",
        slot: Slot::Module,
        wrap: |text| module(text),
    },
    Context {
        name: "server-module",
        slot: Slot::ServerModule,
        wrap: |text| format!("\"use server\";\n{}", module(text)),
    },
    Context {
        name: "nocheck",
        slot: Slot::Unchecked,
        wrap: |text| format!("// @ts-nocheck\n{}", module(text)),
    },
    Context {
        name: "top",
        slot: Slot::Statements,
        wrap: |text| module(text),
    },
    Context {
        name: "function",
        slot: Slot::Statements,
        wrap: |text| module(&format!("export function f() {{\n{text}\n}}")),
    },
    Context {
        name: "component-body",
        slot: Slot::Statements,
        wrap: |text| {
            module(&format!(
                "export function App(props) {{\n{text}\nreturn <div />;\n}}"
            ))
        },
    },
    Context {
        name: "effect",
        slot: Slot::Statements,
        wrap: |text| module(&format!("createEffect(() => s(), (v) => {{\n{text}\n}});")),
    },
    Context {
        name: "const",
        slot: Slot::Expression,
        wrap: |text| module(&format!("export const q = ({text});")),
    },
    Context {
        name: "attribute",
        slot: Slot::Expression,
        wrap: |text| {
            module(&format!(
                "export const App = (props) => <div title={{{text}}} />;"
            ))
        },
    },
    Context {
        name: "class",
        slot: Slot::Expression,
        wrap: |text| {
            module(&format!(
                "export const App = (props) => <div class={{{text}}} />;"
            ))
        },
    },
    Context {
        name: "child",
        slot: Slot::Expression,
        wrap: |text| {
            module(&format!(
                "export const App = (props) => <div>{{{text}}}</div>;"
            ))
        },
    },
    Context {
        name: "show-callback",
        slot: Slot::Expression,
        wrap: |text| {
            module(&format!(
                "export const App = (props) => <Show when={{s()}}>{{(v) => {text}}}</Show>;"
            ))
        },
    },
    Context {
        name: "memo",
        slot: Slot::Expression,
        wrap: |text| module(&format!("export const m = createMemo(() => {text});")),
    },
    Context {
        name: "handler",
        slot: Slot::Expression,
        wrap: |text| {
            module(&format!(
                "export const App = (props) => <button onClick={{() => {text}}} />;"
            ))
        },
    },
    Context {
        name: "element",
        slot: Slot::Children,
        wrap: |text| module(&format!("export const e = <div>{text}</div>;")),
    },
    Context {
        name: "component-children",
        slot: Slot::Children,
        wrap: |text| {
            module(&format!(
                "export function App(props) {{\nreturn <section>{text}</section>;\n}}"
            ))
        },
    },
    Context {
        name: "show",
        slot: Slot::Children,
        wrap: |text| {
            module(&format!(
                "export const App = (props) => <Show when={{s()}}>{text}</Show>;"
            ))
        },
    },
    Context {
        name: "for",
        slot: Slot::Children,
        wrap: |text| {
            module(&format!(
                "export const App = (props) => <For each={{props.items}}>{{(item) => <li>{text}</li>}}</For>;"
            ))
        },
    },
    Context {
        name: "fragment",
        slot: Slot::Children,
        wrap: |text| module(&format!("export const e = <>{text}</>;")),
    },
    Context {
        name: "native",
        slot: Slot::Attributes,
        wrap: |text| module(&format!("export const App = (props) => <div {text} />;")),
    },
    Context {
        name: "component-props",
        slot: Slot::Attributes,
        wrap: |text| module(&format!("export const App = (props) => <Comp {text} />;")),
    },
    Context {
        name: "spread",
        slot: Slot::Attributes,
        wrap: |text| {
            module(&format!(
                "export const App = (props) => <div {{...props}} {text} />;"
            ))
        },
    },
    Context {
        name: "svg",
        slot: Slot::Attributes,
        wrap: |text| {
            module(&format!(
                "export const App = (props) => <svg><path {text} /></svg>;"
            ))
        },
    },
    Context {
        name: "input",
        slot: Slot::Attributes,
        wrap: |text| module(&format!("export const App = (props) => <input {text} />;")),
    },
    Context {
        name: "custom-element",
        slot: Slot::Attributes,
        wrap: |text| {
            module(&format!(
                "export const App = (props) => <my-element {text} />;"
            ))
        },
    },
];

/// `n` items from `item(i)`, joined by `separator`.
fn items(n: usize, separator: &str, item: impl Fn(usize) -> String) -> String {
    let mut text = String::new();
    for index in 0..n {
        if index > 0 {
            text.push_str(separator);
        }
        text.push_str(&item(index));
    }
    text
}

/// A server function whose one capture never runs: the server-function check (the compile's
/// and `solid/no-invalid-server-capture`) asks the mode facts about it, so a shape holding it
/// measures them over the whole module. Not a capture at the module's top level, where the
/// check still reads the facts (the directive's text is there).
const MODE_ASKS: &str =
    "const local = 1;\nconst action = async () => { \"use server\"; if (false) local; return 0; };";

/// [`MODE_ASKS`] as an expression (an arrow called in place).
const MODE_ASKS_EXPRESSION: &str = "(() => { const local = 1; const action = async () => { \"use server\"; if (false) local; return 0; }; return action; })()";

/// `open` `n` times, `middle`, `close` `n` times.
fn nest(n: usize, open: &str, middle: &str, close: &str) -> String {
    format!("{}{middle}{}", open.repeat(n), close.repeat(n))
}

macro_rules! construct {
    ($name:literal, $pattern:ident, $slot:ident, $build:expr) => {
        Construct {
            name: $name,
            pattern: Pattern::$pattern,
            slot: Slot::$slot,
            build: $build,
        }
    };
}

static CONSTRUCTS: &[Construct] = &[
    // ---- Expressions ------------------------------------------------------------------------
    construct!("array-elements", Siblings, Expression, |n| format!(
        "[{}]",
        items(n, ", ", |i| format!("x{i}()"))
    )),
    construct!("object-keys", Siblings, Expression, |n| format!(
        "({{ {} }})",
        items(n, ", ", |i| format!("k{i}: s() + {i}"))
    )),
    construct!("call-arguments", Siblings, Expression, |n| format!(
        "helper({})",
        items(n, ", ", |i| format!("a{i}"))
    )),
    construct!("left-plus", Siblings, Expression, |n| format!(
        "\"a\" + {}",
        items(n, " + ", |i| format!("x{}()", i % 8))
    )),
    construct!("template-parts", Siblings, Expression, |n| format!(
        "`{}`",
        items(n, " ", |i| format!("c{i} ${{s() ? \"on\" : \"\"}}"))
    )),
    construct!("class-join", Siblings, Expression, |n| format!(
        "[{}].join(\" \")",
        items(n, ", ", |i| format!("s() > {i} ? \"c{i}\" : \"\""))
    )),
    construct!("comma-sequence", Siblings, Expression, |n| format!(
        "({})",
        items(n, ", ", |i| format!("f{i}()"))
    )),
    construct!("and-chain", Siblings, Expression, |n| items(
        n,
        " && ",
        |i| format!("x{i}()")
    )),
    construct!("nullish-chain", Siblings, Expression, |n| items(
        n,
        " ?? ",
        |i| format!("p.v{i}")
    )),
    construct!("conditional-siblings", Siblings, Expression, |n| format!(
        "[{}]",
        items(n, ", ", |i| format!("s() === {i} ? <b /> : <i />"))
    )),
    construct!("member-chain", Nesting, Expression, |n| format!(
        "props{}",
        ".a".repeat(n)
    )),
    construct!("calls", Nesting, Expression, |n| nest(
        n, "helper(", "s()", ")"
    )),
    construct!("right-plus", Nesting, Expression, |n| nest(
        n, "s() + (", "\"a\"", ")"
    )),
    construct!("conditionals-right", Nesting, Expression, |n| format!(
        "{}0",
        items(n, "", |i| format!("s() === {i} ? {i} : "))
    )),
    construct!("conditionals-left", Nesting, Expression, |n| format!(
        "{}s(){}",
        "(".repeat(n),
        ") ? 1 : 0".repeat(n)
    )),
    construct!("parens", Nesting, Expression, |n| nest(n, "(", "s()", ")")),
    construct!("arrows", Nesting, Expression, |n| format!(
        "{}s()",
        "() => ".repeat(n)
    )),
    construct!("arrays", Nesting, Expression, |n| nest(n, "[", "s()", "]")),
    construct!("objects", Nesting, Expression, |n| format!(
        "({})",
        nest(n, "{ a: ", "s()", " }")
    )),
    construct!("templates", Nesting, Expression, |n| nest(
        n, "`a ${", "s()", "}`"
    )),
    construct!("not", Nesting, Expression, |n| format!(
        "{}s()",
        "!".repeat(n)
    )),
    construct!("and-right", Nesting, Expression, |n| nest(
        n, "s() && (", "s()", ")"
    )),
    construct!("jsx-in-expressions", Nesting, Expression, |n| nest(
        n, "<i>{", "s()", "}</i>"
    )),
    construct!("one-import", References, Expression, |n| format!(
        "[{}]",
        items(n, ", ", |_| "helper".to_owned())
    )),
    construct!("one-const", References, Expression, |n| format!(
        "[{}]",
        items(n, ", ", |_| "K".to_owned())
    )),
    construct!("one-string", References, Expression, |n| format!(
        "[{}]",
        items(n, ", ", |_| "\"same\"".to_owned())
    )),
    construct!("one-signal", References, Expression, |n| format!(
        "[{}]",
        items(n, ", ", |_| "s()".to_owned())
    )),
    construct!("one-prop", References, Expression, |n| format!(
        "[{}]",
        items(n, ", ", |_| "props.a".to_owned())
    )),
    construct!("long-string", Size, Expression, |n| format!(
        "\"{}\"",
        "a".repeat(n)
    )),
    construct!("long-template", Size, Expression, |n| format!(
        "`{}${{s()}}{}`",
        "a".repeat(n / 2),
        "b".repeat(n / 2)
    )),
    construct!("long-class-list", Size, Expression, |n| format!(
        "\"{}\"",
        items(n / 4, " ", |i| format!("c{}", i % 100))
    )),
    construct!("long-identifier", Size, Expression, |n| format!(
        "{}()",
        "a".repeat(n)
    )),
    construct!("long-regex", Size, Expression, |n| format!(
        "/{}/.test(\"a\")",
        "a".repeat(n)
    )),
    construct!("long-joined-string", Size, Expression, |n| format!(
        "[\"{}\", s() ? \"x\" : \"\"].join(\" \")",
        "a".repeat(n)
    )),
    // `solid/prefer-structured-class` (PR #33): what it reads per class value grows with its
    // pieces (a `+` chain, a filtered join), per class attribute, per element and per const
    // object, each read once.
    construct!("class-plus-tokens", Siblings, Expression, |n| format!(
        "\"base\" + {}",
        items(n, " + ", |i| format!("(s() ? \" c{i}\" : \"\")"))
    )),
    // The printed text's class array (sol-pr33 #2, #3): fixed classes before one that changes.
    construct!("class-fixed-tokens", Siblings, Expression, |n| format!(
        "[\"base\", {}, s() ? \"on\" : \"off\"].join(\" \")",
        items(n, ", ", |i| format!("\"c{i}\""))
    )),
    construct!("class-filtered-join", Siblings, Expression, |n| format!(
        "[\"base\", {}].filter(Boolean).join(\" \")",
        items(n, ", ", |i| format!("s() > {i} && \"c{i}\""))
    )),
    // `solid/no-restated-default-options`: one options object of n / 10 keys (one width each),
    // two of them restated defaults: one pass over the keys, one hash lookup per key.
    construct!("long-options", Size, Expression, |n| format!(
        "createMemo(() => s(), {{ lazy: false, {}sync: false }})",
        items(n / 10, "", |i| format!("k{i:04}: 1, "))
    )),
    // The same with a comment between every two keys.
    construct!("long-commented-options", Size, Expression, |n| format!(
        "createMemo(() => s(), {{ lazy: false, {}sync: false }})",
        items(n / 18, "", |i| format!("/* c */ k{i:04}: 1, "))
    )),
    // The evaluation fact (FACTS2 E): `solid/prefer-for` asks it of a `.map` child, which walks
    // the receiver.
    construct!("mapped-array", Siblings, Expression, |n| format!(
        "[{}].filter(Boolean).map((v) => <i>{{v}}</i>)",
        items(n, ", ", |i| if i % 2 == 0 {
            format!("x{}() && \"a{i}\"", i % 8)
        } else {
            format!("p.v{i} ?? \"b{i}\"")
        })
    )),
    construct!("mapped-and-chain", Siblings, Expression, |n| format!(
        "({}).map((v) => <i>{{v}}</i>)",
        items(n, " && ", |i| format!("x{}()", i % 8))
    )),
    construct!("mapped-member-chain", Nesting, Expression, |n| format!(
        "props{}.map((v) => <i>{{v}}</i>)",
        ".a".repeat(n)
    )),
    // Chains the evaluation fact walks link by link (PR #68 review, finding 7: each
    // `.filter(Boolean)` re-walked its receiver chain, each member prefix asked alone re-walked
    // the chain from its own end). Short chains, under the facts' depth gate at every size, so
    // the walk itself is what is measured (the nesting shapes are past the gate): `n / 4`
    // links of members and keys, and `n / 8` calls, because oxc's codegen walks a call chain's
    // callees at each call (`oxc_codegen::gen::callee_start_span`, a pair of units per pair of
    // calls): at 8, 16 and 32 calls that stays under the compile workloads' curvature bound,
    // while a walk of ours per call (25 units per pair, as the review measured) is five times
    // the check workload's.
    construct!("mapped-filter-chain", Siblings, Expression, |n| format!(
        "[\"a\", x0()]{}.map((v) => <i>{{v}}</i>)",
        ".filter(Boolean)".repeat(n / 8)
    )),
    construct!("mapped-keyed-chain", Siblings, Expression, |n| format!(
        "props{}.map((v) => <i>{{v}}</i>)",
        ".a[x0()]".repeat(n / 4)
    )),
    construct!("mapped-optional-chain", Siblings, Expression, |n| format!(
        "props{}?.map((v) => <i>{{v}}</i>)",
        "?.a?.[x0()]".repeat(n / 4)
    )),
    // ---- JSX children -----------------------------------------------------------------------
    construct!("static-elements", Siblings, Children, |n| items(
        n,
        "",
        |i| format!("<p title=\"t{i}\">{i}</p>")
    )),
    construct!("dynamic-elements", Siblings, Children, |n| items(
        n,
        "",
        |i| format!("<p class={{s() ? \"a\" : \"b\"}}>{{s() + {i}}}</p>")
    )),
    construct!("text-and-expressions", Siblings, Children, |n| items(
        n,
        "",
        |i| format!("t{i} {{s()}}")
    )),
    construct!("components", Siblings, Children, |n| items(
        n,
        "",
        |i| format!("<Comp i={{{i}}} />")
    )),
    construct!("shows", Siblings, Children, |n| items(n, "", |i| format!(
        "<Show when={{s() > {i}}}><p>{i}</p></Show>"
    ))),
    construct!("fors", Siblings, Children, |n| items(n, "", |i| format!(
        "<For each={{props.l{i}}}>{{(x) => <p>{{x}}</p>}}</For>"
    ))),
    construct!("fragments", Siblings, Children, |n| items(
        n,
        "",
        |i| format!("{{<><b>{i}</b></>}}")
    )),
    construct!("class-candidates", Siblings, Children, |n| items(
        n,
        "",
        |i| format!("<p class={{\"a \" + (s() ? \"b{i}\" : \"\")}} />")
    )),
    construct!("class-join-candidates", Siblings, Children, |n| items(
        n,
        "",
        |i| format!("<p class={{[\"c{i}\", s() ? \"on\" : \"\"].join(\" \")}} />")
    )),
    construct!("refs", Siblings, Children, |n| items(n, "", |i| format!(
        "<p ref={{r{i}}} />"
    ))),
    construct!("handlers", Siblings, Children, |n| items(
        n,
        "",
        |i| format!("<button onClick={{() => setS({i})}} />")
    )),
    construct!("inputs", Siblings, Children, |n| items(n, "", |i| format!(
        "<input value={{s()}} onInput={{(e) => setS({i})}} />"
    ))),
    construct!("elements", Nesting, Children, |n| nest(
        n,
        "<div>",
        "<p class={s()} />",
        "</div>"
    )),
    construct!("fragments", Nesting, Children, |n| nest(
        n, "{<>", "<p />", "</>}"
    )),
    construct!("containers", Nesting, Children, |n| nest(
        n, "<div>{", "<p />", "}</div>"
    )),
    construct!("show-callbacks", Nesting, Children, |n| nest(
        n,
        "<Show when={s()}>{(v) => ",
        "<p>{v()}</p>",
        "}</Show>"
    )),
    construct!("shows", Nesting, Children, |n| nest(
        n,
        "<Show when={s()}>",
        "<p />",
        "</Show>"
    )),
    construct!("fors", Nesting, Children, |n| nest(
        n,
        "<For each={props.l}>{(x) => ",
        "<p>{x}</p>",
        "}</For>"
    )),
    construct!("components", Nesting, Children, |n| nest(
        n, "<Comp>", "<p />", "</Comp>"
    )),
    construct!("attribute-values", Nesting, Children, |n| nest(
        n, "<i a={", "<p />", "} />"
    )),
    // `solid/no-restated-default-options`: `<For keyed>` (reported: the component's props, the
    // module planned once) and `<Show keyed={false}>` with a function child (the lowering
    // verdict, one analysis per module) side by side.
    construct!("restated-props", Siblings, Children, |n| items(
        n,
        "",
        |i| if i % 2 == 0 {
            format!("<For each={{props.l}} keyed>{{(x) => <p>{{x}}{i:03}</p>}}</For>")
        } else {
            format!(
                "<Show when={{s()}} keyed={{false}}>{{function () {{ return <p>{i:03}</p>; }}}}</Show>"
            )
        }
    )),
    construct!("one-signal", References, Children, |n| items(
        n,
        " ",
        |_| "{s()}".to_owned()
    )),
    construct!("one-prop", References, Children, |n| items(n, " ", |_| {
        "{props.a}".to_owned()
    })),
    construct!("one-component", References, Children, |n| items(
        n,
        "",
        |_| "<Comp />".to_owned()
    )),
    construct!("long-text", Size, Children, |n| "a ".repeat(n / 2)),
    construct!("long-attribute-value", Size, Children, |n| format!(
        "<p title=\"{}\" />",
        "a".repeat(n)
    )),
    construct!("style-elements", Siblings, Children, |n| items(
        n,
        "",
        |i| format!(
            "<p style={{{{ fontSize: \"{i:03}px\", \"line-height\": s() }}}} /><i style=\"color: red; width: {i:03}px\" />"
        )
    )),
    // `solid/no-innerhtml`: every report's shape side by side (a dynamic value, a constant with
    // no markup, a constant beside a child, React's form with a constant), names of one width;
    // one element with `innerHTML` and many children (the content writers and what the
    // children print, once per element); one long constant written as HTML, text and markup.
    construct!("innerhtml-elements", Siblings, Children, |n| items(
        n,
        "",
        |i| match i % 4 {
            0 => format!("<p innerHTML={{props.h}} title=\"{i:03}\" />"),
            1 => format!("<p innerHTML=\"text {i:03}\" />"),
            2 => format!("<p innerHTML={{s() ? \"<b>a</b>\" : \"<i>{i:03}</i>\"}}><b /></p>"),
            _ => format!("<p dangerouslySetInnerHTML={{{{ __html: \"<b>{i:03}</b>\" }}}} />"),
        }
    )),
    // `solid/jsx-no-script-url`: every value form side by side (a URL attribute written in
    // place, a known start before a dynamic part, a safe URL, SVG's `href`), names of one width;
    // one URL attribute whose template holds many substitutions after its scheme (the known
    // start, once per node).
    construct!("script-url-elements", Siblings, Children, |n| items(
        n,
        "",
        |i| match i % 4 {
            0 => format!("<a href=\"javascript:go({i:03})\" />"),
            1 => format!("<a href={{`javascript:${{s()}}{i:03}`}} />"),
            2 => format!("<form action=\"/x{i:03}\" />"),
            _ => format!("<svg><use href=\"javascript:u{i:03}\" /></svg>"),
        }
    )),
    construct!("script-url-template", Siblings, Children, |n| format!(
        "<a href={{`javascript:{}`}} />",
        items(n, "", |_| "${s()}x".to_owned())
    )),
    construct!("innerhtml-children", Siblings, Children, |n| format!(
        "<div innerHTML={{props.h}}>{}</div>",
        items(n, "", |i| format!("<b>{i:03}</b>{{s()}}"))
    )),
    // n characters and two more, as `long-text` (`n / 2` of a 2-byte unit, plus one): past the
    // constants' 8 KiB at every size, so the value is unknown at each (held at n and unknown
    // from 2n would be a step down, which the curvature bound reads as super-linear) and the
    // shape measures a long attribute text through the compile and the check's own walk; the
    // printed-text fact's scan of a text it holds is `innerhtml-elements`' and the rule's own
    // tests' (`solid_check/tests/no_innerhtml.rs`, counted). Not a quarter of that (2,048 to
    // 8,192 characters, as first written): a compile passes the text on at 11 to 13
    // instructions per character beside a constant of about 215,000, so the growth from 2n to
    // 4n was 17% of the count, just past the instruction judge's bound for judging a shape
    // (`NEGLIGIBLE`), where the runner's 1% run-to-run variation is a tenth of the growth it
    // divides by: `dom` read 237,591 / 259,927 / 311,848 (2.325, failing) and the same emitter
    // under `dom-hydratable` 243,541 / 269,452 / 318,538 (1.894) on CI at 07bc1f60. It is
    // linear: Q = 9 counter units and 1 allocation at every workload. At this size the growth
    // is two thirds of the count, as `long-text`'s (2.003 there).
    construct!("long-innerhtml-text", Size, Children, |n| format!(
        "<p innerHTML=\"{}\" />",
        "a ".repeat(n / 2 + 1)
    )),
    // The same beside a child (a conflict candidate whose value is unknown), 8-byte units.
    construct!("long-innerhtml-markup", Size, Children, |n| format!(
        "<p innerHTML=\"{}\"><i /></p>",
        "<b>a</b>".repeat(n / 8 + 1)
    )),
    construct!("long-class", Size, Children, |n| format!(
        "<p class=\"{}\" />",
        items(n / 4, " ", |i| format!("c{}", i % 100))
    )),
    // ---- Attributes -------------------------------------------------------------------------
    construct!("static-attributes", Siblings, Attributes, |n| items(
        n,
        " ",
        |i| format!("data-a{i}=\"v{i}\"")
    )),
    construct!("dynamic-attributes", Siblings, Attributes, |n| items(
        n,
        " ",
        |i| format!("data-a{i}={{s() + {i}}}")
    )),
    construct!("repeated-attribute", Siblings, Attributes, |n| items(
        n,
        " ",
        |i| format!("title={{x{i}()}}")
    )),
    construct!("repeated-class", Siblings, Attributes, |n| items(
        n,
        " ",
        |i| format!("class={{s() ? \"c{i}\" : \"\"}}")
    )),
    construct!("repeated-class-templates", Siblings, Attributes, |n| items(
        n,
        " ",
        |i| format!("class={{`c{i} ${{s() ? \"on\" : \"\"}}`}}")
    )),
    construct!("events", Siblings, Attributes, |n| items(
        n,
        " ",
        |i| format!("onEv{i}={{() => setS({i})}}")
    )),
    construct!("delegated-events", Siblings, Attributes, |n| items(
        n,
        " ",
        |i| format!(
            "on{}={{() => setS({i})}}",
            ["Click", "Input", "KeyDown", "PointerUp"][i % 4]
        )
    )),
    construct!("properties", Siblings, Attributes, |n| items(
        n,
        " ",
        |i| format!("prop:p{i}={{s()}}")
    )),
    construct!("aria-attributes", Siblings, Attributes, |n| items(
        n,
        " ",
        |i| format!("aria-x{i}={{s() ? \"true\" : \"false\"}}")
    )),
    construct!("spreads", Siblings, Attributes, |n| items(
        n,
        " ",
        |i| format!("{{...p{i}}}")
    )),
    // `solid/jsx-no-script-url`: one URL attribute written n times (an `<input>`'s
    // `formaction`; elsewhere no URL), each beside a candidate that is no URL there (`cite`),
    // then another: one writers question each. Two attributes per item, not one: with one, the
    // compile's constant was half of W(n) and `ssr-hydratable … @native` read 480,080 /
    // 726,045 / 1,268,166 by instructions (2.204, just past the judge's bound) on CI at
    // d36bbe45. It is linear: Q = -21 counter units and -1 allocation in that workload, and a
    // timed compile from 512 to 8,192 items doubles with n in every SSR mode.
    construct!("script-url-attributes", Siblings, Attributes, |n| format!(
        "{} src={{`javascript:${{s()}}`}}",
        items(n, " ", |i| format!(
            "formaction=\"javascript:{i:03}\" cite=\"javascript:{i:03}\""
        ))
    )),
    // `solid/no-innerhtml`: spreads before a content writer (the writers' reasons, once).
    construct!("innerhtml-spreads", Siblings, Attributes, |n| format!(
        "{} innerHTML={{props.h}} children={{s()}}",
        items(n, " ", |i| format!("{{...p{i}}}"))
    )),
    // The same attribute n times beside another content writer (sol-pr20-r2 6: the conflict is
    // asked once per element, not once per `innerHTML`): markup, text, a dynamic value and
    // React's form in turn, one width each.
    construct!("innerhtml-repeated", Siblings, Attributes, |n| format!(
        "{} children={{s()}}",
        items(n, " ", |i| match i % 4 {
            0 => format!("innerHTML=\"<i>{i:03}</i>\""),
            1 => format!("innerHTML=\"text{i:03}\""),
            2 => "innerHTML={props.h}".to_owned(),
            _ => "dangerouslySetInnerHTML={{ __html: K }}".to_owned(),
        })
    )),
    construct!("booleans", Siblings, Attributes, |n| items(
        n,
        " ",
        |i| format!("b{i}")
    )),
    construct!("one-signal", References, Attributes, |n| items(
        n,
        " ",
        |i| format!("data-s{i}={{s()}}")
    )),
    construct!("long-value", Size, Attributes, |n| format!(
        "title=\"{}\"",
        "a".repeat(n)
    )),
    construct!("long-name", Size, Attributes, |n| format!(
        "data-{}=\"x\"",
        "a".repeat(n)
    )),
    construct!("long-style", Size, Attributes, |n| format!(
        "style=\"{}\"",
        items(n / 8, ";", |i| format!("--v{}:1", i % 100))
    )),
    // `solid/style-prop`: a style object's keys (camelCase, kebab, custom, computed, numbers
    // on lengths), one style string's declarations (each name once: the printed-text fact's
    // whole parse), and spreads beside a style object and string. Names of one width (`{i:03}`),
    // so no item grows with n.
    construct!("style-keys", Siblings, Attributes, |n| format!(
        "style={{{{ {} }}}}",
        items(n, ", ", |i| match i % 5 {
            0 => format!("fontSize{i:03}: \"1px\""),
            1 => format!("marginTop: s() + {i:03}"),
            2 => format!("\"--v{i:03}\": 1"),
            3 => format!("[K + {i:03}]: \"1px\""),
            _ => "width: 1".to_owned(),
        })
    )),
    // Each declaration as short as a name of one width allows (`--v000:1`, joined by `;`).
    // Under the compile workloads a style string is one attribute's text, and `universal`
    // passes it on unread: about 160 instructions per 13-byte declaration beside a constant
    // of about 170,000. Written `--v000: 1px; `, the growth from 2n to 4n was 10% of the
    // count, the instruction judge's own bound for judging a shape (`NEGLIGIBLE`), so a 1% dip
    // of the runner's count at 2n decided the verdict (`universal`: 183,266 / 192,045 /
    // 215,089, ratio 2.625 on CI at 08949ebc; the same case unjudged in the recording
    // container, 177,361 / 188,207 / 208,531). It is linear: 61,003 / 67,061 / 79,185 counters
    // and 140 allocations at each size, and 144 to 169 instructions per declaration at every
    // doubling from 64 to 4,096 declarations. The shorter text keeps `universal`'s growth at
    // 8% (172,453 / 181,214 / 197,742 in the container), clear of the bound, and the other
    // compile workloads judged and linear (1.75 to 1.99; with n / 2 declarations their own
    // growth fell to the bound instead: 2.29 to 2.56). `check`, where the rule parses each
    // declaration, grows by its whole count.
    construct!("style-declarations", Siblings, Attributes, |n| format!(
        "style=\"{}\"",
        items(n, ";", |i| format!("--v{i:03}:1"))
    )),
    // The rename's proof on an object whose keys are all known: every definition counted
    // (`once`), every neighbour's value read (`inert`). Many names twice, so no rename is
    // offered where a name repeats; then keys that write nothing, each renamed.
    construct!("style-repeated-keys", Siblings, Attributes, |n| format!(
        "style={{{{ {} }}}}",
        items(n, ", ", |i| match i % 3 {
            0 => format!("fontSize{:03}: \"1px\"", i / 2),
            1 => format!("\"--v{i:03}\": 1"),
            _ => format!("fontSize{:03}: \"2px\"", i / 2),
        })
    )),
    construct!("style-inert-keys", Siblings, Attributes, |n| format!(
        "style={{{{ {} }}}}",
        items(n, ", ", |i| match i % 2 {
            0 => format!("fontSize{i:03}: \"1px\""),
            _ => format!("\"--v{i:03}\": \"a b\""),
        })
    )),
    // Computed keys the constants fold: each name known through one question.
    construct!("style-computed-keys", Siblings, Attributes, |n| format!(
        "style={{{{ {} }}}}",
        items(n, ", ", |i| format!("[\"fontSize\" + \"{i:03}\"]: \"1px\""))
    )),
    construct!("style-spreads", Siblings, Attributes, |n| format!(
        "{} style={{{{ fontSize: \"1px\", color: s() }}}} {} style=\"color: red; width: 1px\"",
        items(n / 2, " ", |i| format!("{{...p{i:03}}}")),
        items(n - n / 2, " ", |i| format!("{{...q{i:03}}}"))
    )),
    // ---- Statements -------------------------------------------------------------------------
    construct!("consts", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| format!("const c{i} = {i};")
    )),
    // `Calls::changes` (sol-pr33 #5): a chain of memos each reading the one before, and many
    // memos reading one signal, each edge followed once.
    construct!("memo-chain", References, Statements, |n| format!(
        "const [w, setW] = createSignal(0);\nsetW(1);\nconst m0 = createMemo(() => w());\n{}",
        items(n, "\n", |i| format!(
            "const m{} = createMemo(() => m{i}());",
            i + 1
        ))
    )),
    construct!("memo-readers", Siblings, Statements, |n| format!(
        "const [w, setW] = createSignal(0);\nsetW(1);\n{}",
        items(n, "\n", |i| format!(
            "const r{i} = createMemo(() => w() + {i});"
        ))
    )),
    construct!("signals", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| format!("const [g{i}, set{i}] = createSignal({i});")
    )),
    construct!("effects", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| format!("createEffect(() => s(), (v) => setS(v + {i}));")
    )),
    construct!("functions", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| format!("function h{i}() {{ return s() + {i}; }}")
    )),
    construct!("ifs", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| format!("if (s() === {i}) setS({i});")
    )),
    construct!("calls", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| format!("helper({i});")
    )),
    construct!("memos", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| format!("const m{i} = createMemo(() => s() + {i});")
    )),
    construct!("lets", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| format!("let l{i}; l{i} = {i};")
    )),
    // `solid/no-restated-default-options`: many primitive calls, each restating a default
    // (reported, with a fix removing the option or the whole options argument) beside an option
    // that is not one, and a spread that keeps the call silent (the keys fact read anyway).
    construct!("restated-options", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| match i % 4 {
            0 => format!(
                "const m{i:03} = createMemo(() => s() + {i:03}, {{ lazy: false, name: \"m{i:03}\" }});"
            ),
            1 => format!(
                "createEffect(() => s() + {i:03}, (v) => {{ helper(v); }}, {{ defer: false }});"
            ),
            2 =>
                format!("const [g{i:03}, h{i:03}] = createSignal({i:03}, {{ ownedWrite: false }});"),
            _ => format!(
                "createMemo(() => s() + {i:03}, {{ ...helper, sync: false, transparent: false }});"
            ),
        }
    )),
    // The same calls with comments around and inside each options object (the comments fact:
    // one lookup per removal, never a scan of the module's comments).
    construct!("commented-options", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| format!(
            "createMemo(() => s() + {i:03}, {{ /* c{i:03} */ lazy: false, // why {i:03}\n  name: \"m{i:03}\" /* d */ }});"
        )
    )),
    construct!("jsx-consts", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| format!("const e{i} = <p>{{s() + {i}}}</p>;")
    )),
    construct!("blocks", Nesting, Statements, |n| nest(
        n,
        "{ ",
        "helper();",
        " }"
    )),
    construct!("ifs", Nesting, Statements, |n| format!(
        "{}helper();",
        "if (s()) ".repeat(n)
    )),
    construct!("functions", Nesting, Statements, |n| nest(
        n,
        "function g() { ",
        "return s();",
        " }"
    )),
    construct!("loops", Nesting, Statements, |n| nest(
        n,
        "for (const x of [1]) { ",
        "helper(x);",
        " }"
    )),
    construct!("tries", Nesting, Statements, |n| nest(
        n,
        "try { ",
        "helper();",
        " } finally {}"
    )),
    construct!("iifes", Nesting, Statements, |n| nest(
        n,
        "(() => { ",
        "helper();",
        " })();"
    )),
    // Nested classes: the printer indents each level twice (the class body, the method's),
    // which made the output quadratic in the depth (issue #143; the output meter).
    construct!("classes", Nesting, Statements, |n| nest(
        n,
        "class A { m() { ",
        "helper();",
        " } }"
    )),
    construct!("static-blocks", Nesting, Statements, |n| nest(
        n,
        "class A { static { ",
        "helper();",
        " } }"
    )),
    construct!("one-const", References, Statements, |n| format!(
        "const k = 1;\n{}",
        items(n, "\n", |_| "helper(k);".to_owned())
    )),
    construct!("one-setter", References, Statements, |n| items(
        n,
        "\n",
        |_| "setS(1);".to_owned()
    )),
    construct!("one-import", References, Statements, |n| items(
        n,
        "\n",
        |_| "helper();".to_owned()
    )),
    construct!("long-string", Size, Statements, |n| format!(
        "helper(\"{}\");",
        "a".repeat(n)
    )),
    construct!("long-comment", Size, Statements, |n| format!(
        "/* {} */ helper();",
        "a ".repeat(n / 2)
    )),
    // Stale captures (`solid/reactivity`, `solid_semantic::snapshots`): values read once from
    // a signal the module writes, read later by timers, handlers, cleanups, effects and
    // re-running memos. In a component's body they are snapshots; elsewhere the fact still
    // walks them. Many captures, each read by its own closure.
    construct!("stale-captures", Siblings, Statements, |n| format!(
        "setS(1);\n{}",
        items(n, "\n", |i| format!(
            "const c{i} = s() + {i};\nsetTimeout(() => helper(c{i}));"
        ))
    )),
    // One capture, many closures of every kind that runs later.
    construct!("stale-closures", Siblings, Statements, |n| format!(
        "setS(1);\nconst id = s();\n{}",
        items(n, "\n", |i| format!(
            "setTimeout(() => helper(id, {i}));\ncreateMemo(() => s() > {i} && helper(id));\ncreateEffect(() => s(), () => helper(id));\nconst e{i} = <button onClick={{() => helper(id)}}>{{() => id}}</button>;"
        ))
    )),
    // A handler's helper calling the next, n deep: the callers' pass.
    construct!("stale-helper-chain", Siblings, Statements, |n| format!(
        "setS(1);\nconst id = s();\nconst f0 = () => helper(id);\n{}\nconst e = <button onClick={{() => f{}()}} />;",
        items(n, "\n", |i| format!("const f{} = () => f{i}();", i + 1)),
        n
    )),
    // Closures nested n deep in a timer.
    construct!("stale-nested-closures", Nesting, Statements, |n| format!(
        "setS(1);\nconst id = s();\nsetTimeout(() => {}helper(id){});",
        "(() => ".repeat(n),
        ")()".repeat(n)
    )),
    // One capture derived from n reads.
    construct!("stale-derived-chain", Siblings, Statements, |n| format!(
        "setS(1);\nconst sum = {};\nsetTimeout(() => helper(sum));",
        items(n, " + ", |i| format!("(s() * {i})"))
    )),
    // Memos over memos over a signal, read once at the end: the re-runs' fixed point.
    construct!("stale-memo-chain", Siblings, Statements, |n| format!(
        "setS(1);\nconst m0 = createMemo(() => s());\n{}\nconst v = m{}();\nsetTimeout(() => helper(v));",
        items(n, "\n", |i| format!(
            "const m{} = createMemo(() => m{i}() + 1);",
            i + 1
        )),
        n
    )),
    // Many captures computed from one shared binding, read by one handler (review of PR #4,
    // blocker 7): whether the binding is written is asked once, not once per read.
    construct!("stale-shared-reads", References, Statements, |n| format!(
        "const table = {{ offset: 0 }};\nfunction Shared(p) {{\n{}\nreturn <button onClick={{() => helper([{}])}} />;\n}}",
        items(n, "\n", |i| format!("const v{i} = p.n + table.offset;")),
        items(n, ", ", |i| format!("v{i}"))
    )),
    // Components nested in components, each with a capture its handler reads: one use index
    // and one timing for the module, not one walk per enclosing component. n / 4 levels, so
    // every size stays under the facts' depth gate (a `Nesting` shape is past it); no name of
    // an outer scope is read, so the scopes' own resolution of free names (pinned for the
    // nested callbacks) is not what the shape measures.
    construct!("stale-nested-components", Siblings, Statements, |n| {
        let depth = n / 4;
        format!(
            "{}{}",
            items(depth, "\n", |i| format!(
                "function C{i}(p) {{ const v = p.n;"
            )),
            "\nreturn <button onClick={() => v} />; }".repeat(depth)
        )
    }),
    // Closed data and the evaluation fact (FACTS2 D, E): many const objects, each read in a
    // guard `solid/components-return-once` asks the fact about.
    construct!("constant-guards", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| format!(
            "const g{i} = {{ on: {i} > 0, k: \"v{i}\", inner: {{ d: {i} }} }} as const;\nif (g{i}.on && g{i}.inner.d > 1 && typeof window !== \"undefined\") helper();"
        )
    )),
    // The mode facts (FACTS.md M): environment tests the facts fold per build (`typeof window`,
    // `typeof document`), early exits, chains, switches and nesting, in a module whose
    // server-function check asks them (a server function with a dead capture: `MODE_ASKS`).
    construct!("mode-early-returns", Siblings, Statements, |n| format!(
        "{MODE_ASKS}\n(() => {{\n{}\n}})();",
        items(n, "\n", |i| format!(
            "if (typeof window === \"undefined\" || s() === {i}) return;\nhelper();"
        ))
    )),
    construct!("mode-branches", Siblings, Statements, |n| format!(
        "{MODE_ASKS}\n{}",
        items(n, "\n", |i| format!(
            "if (typeof document === \"undefined\") helper(); else if (s() === {i}) helper();\ntypeof window !== \"undefined\" && helper();"
        ))
    )),
    construct!("mode-switch", Siblings, Statements, |n| format!(
        "{MODE_ASKS}\nswitch (typeof window === \"undefined\" ? s() : -1) {{\n{}\ndefault: helper();\n}}",
        items(n, "\n", |i| format!("case {i}: helper(); break;"))
    )),
    construct!("mode-and-chain", Siblings, Expression, |n| format!(
        "({MODE_ASKS_EXPRESSION}, typeof window !== \"undefined\" && {} && helper())",
        items(n, " && ", |i| format!("s() !== {i}"))
    )),
    construct!("mode-ifs", Nesting, Statements, |n| format!(
        "{MODE_ASKS}\n{}helper();",
        "if (typeof window !== \"undefined\") ".repeat(n)
    )),
    construct!("mode-ternaries", Nesting, Expression, |n| format!(
        "({MODE_ASKS_EXPRESSION}, {})",
        nest(n, "typeof window !== \"undefined\" ? (", "s()", ") : 0")
    )),
    // sol-pr76 §4: function declarations no `eval` sees, beside as many direct `eval`s that
    // see none of them. The facts find the scopes an `eval` sees once, not per declaration.
    construct!("mode-blind-evals", Siblings, Statements, |n| format!(
        "{MODE_ASKS}\n{}\n{}",
        items(n, "\n", |i| format!("{{ function blind{i}() {{}} }}")),
        items(n, "\n", |_| "(function () { eval(\"\"); })();".to_owned())
    )),
    // ---- Module items -----------------------------------------------------------------------
    construct!("exports", Siblings, Module, |n| items(
        n,
        "\n",
        |i| format!("export const x{i} = () => {i};")
    )),
    construct!("export-consts", Siblings, Module, |n| items(
        n,
        "\n",
        |i| format!("export const v{i} = {i};")
    )),
    // sol-pr76 §4: helpers only a server function reaches, each through the next, declared
    // last to first (`ServerOnly`: each settles once the one before it has), in a module whose
    // native element names an import: the cross-module rule's candidate, which asks for the
    // server-only code as the lint rules' reports do.
    construct!("server-helper-chain", References, Unchecked, |n| format!(
        "import {{ chained }} from \"./chained\";\nexport async function chainEntry() {{ \"use server\"; return chain0(); }}\n{}\nexport const ChainView = () => <div title={{chained}} />;",
        (0..n)
            .rev()
            .map(|i| if i + 1 == n {
                format!("function chain{i}() {{ return chained; }}")
            } else {
                format!("function chain{i}() {{ return chain{}(); }}", i + 1)
            })
            .collect::<Vec<_>>()
            .join("\n")
    )),
    construct!("components", Siblings, Module, |n| items(
        n,
        "\n",
        |i| format!("export function C{i}(props) {{ return <div class={{props.c}}>{i}</div>; }}")
    )),
    construct!("class-const-objects", Siblings, Module, |n| items(
        n,
        "\n",
        |i| format!(
            "const o{i} = {{ on: true }} as const;\nexport const C{i} = () => <p class={{\"c \" + (o{i}.on ? \"a\" : \"\") + (s() ? \" b\" : \"\")}} />;"
        )
    )),
    // A signal something writes (`Calls::changes`, sol-pr33 #5): the rule goes on to the render
    // facts and reports each element.
    construct!("class-written-signal", Siblings, Module, |n| format!(
        "const [w, setW] = createSignal(0);\nexport const bump = () => setW(1);\n{}",
        items(n, "\n", |i| format!(
            "export const W{i} = () => <p class={{`c{i} ${{w() ? \"on\" : \"off\"}}`}} />;"
        ))
    )),
    construct!("one-const-object", References, Module, |n| format!(
        "const o = {{ on: true }} as const;\nexport const e = <div>{}</div>;",
        items(n, "", |i| format!(
            "<p class={{\"c{i} \" + (o.on ? \"a\" : \"\") + (s() ? \" b\" : \"\")}} />"
        ))
    )),
    construct!("imports", Siblings, Module, |n| items(
        n,
        "\n",
        |i| format!("import {{ a{i} }} from \"./m{i}\";")
    )),
    // `solid/jsx-no-script-url`: a chain of `const`s each reading the one before (the
    // constants' known starts, once per `const`) into one URL attribute; components forwarding
    // a URL prop through n of them (out of the rule: it must stay cheap there); n imported
    // values in URL attributes.
    construct!("script-url-consts", Siblings, Module, |n| format!(
        "const u0 = `javascript:${{s()}}`;\n{}\nexport const App = () => <a href={{u{}}} />;",
        items(n, "\n", |i| format!("const u{} = u{i} + s();", i + 1)),
        n
    )),
    construct!("script-url-forwarding", Siblings, Module, |n| format!(
        "function L0(p) {{ return <a href={{p.to}} />; }}\n{}\nexport const App = () => <L{n} to=\"javascript:x\" />;",
        items(n, "\n", |i| format!(
            "function L{}(p) {{ return <L{i} to={{p.to}} />; }}",
            i + 1
        ))
    )),
    // Components forwarding a URL prop unchanged into a URL attribute (#80 item 1, reported at
    // the render site): n render sites of one, and one site passing n keys one forwards.
    construct!("script-url-forwarded-sites", Siblings, Module, |n| format!(
        "function L(p) {{ return <a href={{p.to}} title={{p.t}} />; }}\nexport const App = () => <div>{}</div>;",
        items(n, "", |i| format!("<L to=\"javascript:{i}\" t=\"t\" />"))
    )),
    construct!("script-url-forwarded-keys", Siblings, Module, |n| format!(
        "function L(p) {{ return <div>{}</div>; }}\nexport const App = () => <L {} />;",
        items(n, "", |i| format!("<a href={{p.u{i}}} />")),
        items(n, " ", |i| format!("u{i}=\"javascript:{i}\""))
    )),
    construct!("script-url-imports", Siblings, Module, |n| format!(
        "{}\nexport const App = () => <div>{}</div>;",
        items(n, "\n", |i| format!(
            "import {{ u{i:03} }} from \"./urls\";"
        )),
        items(n, "", |i| format!("<a href={{u{i:03}}} />"))
    )),
    construct!("imports-one-module", Siblings, Module, |n| items(
        n,
        "\n",
        |i| format!("import {{ b{i} }} from \"./one\";")
    )),
    construct!("class-members", Siblings, Module, |n| format!(
        "export class A {{ {} }}",
        items(n, " ", |i| format!("m{i}() {{ return {i}; }}"))
    )),
    construct!("class-fields", Siblings, Module, |n| format!(
        "export class B {{ {} }}",
        items(n, " ", |i| format!("f{i} = {i};"))
    )),
    construct!("export-list", Siblings, Module, |n| format!(
        "{}\nexport {{ {} }};",
        items(n, "\n", |i| format!("const e{i} = {i};")),
        items(n, ", ", |i| format!("e{i}"))
    )),
    construct!("type-aliases", Siblings, Module, |n| items(
        n,
        "\n",
        |i| format!("export type T{i} = {{ a: {i} }};")
    )),
    construct!("server-functions", Siblings, Module, |n| items(
        n,
        "\n",
        |i| format!("export async function sf{i}() {{ \"use server\"; return {i}; }}")
    )),
    // A comment before each call-shaped component: the refresh fact's `@refresh component`
    // search (FACTS2 §5 debt 7, PR #45).
    construct!("commented-call-components", Siblings, Module, |n| format!(
        "import {{ styled }} from \"x\";\n{}",
        items(n, "\n", |i| format!(
            "// note {i}\nexport const K{i} = styled(\"div\");\nconst k{i} = <K{i} />;"
        ))
    )),
    construct!("class-methods", Nesting, Module, |n| format!(
        "export class A {{ m() {{ {} return s(); {} }} }}",
        "return class { m() {".repeat(n),
        "} };".repeat(n)
    )),
    construct!("class-fields", Nesting, Module, |n| format!(
        "export const q = {}s(){};",
        "class { f = ".repeat(n),
        " }".repeat(n)
    )),
    construct!("namespaces", Nesting, Module, |n| format!(
        "export namespace N{} {{}}",
        ".M".repeat(n)
    )),
    construct!("types", Nesting, Module, |n| format!(
        "export type T = {};",
        nest(n, "Array<", "string", ">")
    )),
    construct!("exported-functions", Nesting, Module, |n| format!(
        "export function f0() {{ {} return s(); {} }}",
        "function g() {".repeat(n),
        "}".repeat(n)
    )),
    construct!("one-import", References, Module, |n| items(
        n,
        "\n",
        |i| format!("export const r{i} = helper;")
    )),
    construct!("one-type", References, Module, |n| format!(
        "type U = {{ a: 1 }};\n{}",
        items(n, "\n", |i| format!("export const u{i}: U = {{ a: 1 }};"))
    )),
    construct!("long-specifier", Size, Module, |n| format!(
        "import {{ z }} from \"./{}\";\nexport {{ z }};",
        "s/".repeat(n / 2)
    )),
    construct!("long-comment", Size, Module, |n| {
        let mut text = String::from("/*\n");
        for _ in 0..n / 64 {
            let _ = writeln!(
                text,
                " * @jsxImportSource solid-js @refresh reload eslint-disable x"
            );
        }
        text.push_str(" */\nexport const c = 1;");
        text
    }),
    construct!("long-export-string", Size, Module, |n| format!(
        "export const ls = \"{}\";",
        "a".repeat(n)
    )),
    // ---- A module TypeScript does not check ------------------------------------------------
    // `solid/imports`: names written in the module that does not export them, each a candidate
    // with its fix (the host's answers asked once per module and name). Each binding is used
    // (an exported list): the rule reports a name only where the module keeps a use of it.
    construct!("solid-specifiers", Siblings, Unchecked, |n| format!(
        "import {{ Portal }} from \"@solidjs/web\";\nimport {{ {} }} from \"solid-js\";\nexport const used = [{}];",
        items(n, ", ", |i| format!("render as r{i}")),
        items(n, ", ", |i| format!("r{i}"))
    )),
    construct!("solid-declarations", Siblings, Unchecked, |n| format!(
        "import {{ Portal }} from \"@solidjs/web\";\n{}\nexport const used = [{}];",
        items(n, "\n", |i| format!(
            "import {{ render as r{i} }} from \"solid-js\";"
        )),
        items(n, ", ", |i| format!("r{i}"))
    )),
    construct!("solid-pairs", Siblings, Unchecked, |n| format!(
        "import {{ Portal }} from \"@solidjs/web\";\n{}\nexport const used = [{}];",
        items(n, "\n", |i| format!(
            "import {{ createSignal as s{i}, /* c{i} */ render as r{i} }} from \"solid-js\";"
        )),
        items(n, ", ", |i| format!("r{i}"))
    )),
    construct!("solid-reexports", Siblings, Unchecked, |n| items(
        n,
        "\n",
        |i| format!("export {{ render as e{i}, For as f{i} }} from \"@solidjs/web\";")
    )),
    // `solid/no-single-arg-create-effect`: many one-function effect calls (`solid-js`'s, a
    // render effect, a `@solidjs/signals` namespace member, a two-function one), each a proven
    // candidate that asks the host's build and the mode facts (computed once, then a binary
    // search per call).
    construct!("single-arg-effects", Siblings, Unchecked, |n| format!(
        "import {{ createRenderEffect }} from \"solid-js\";\nimport * as Signals from \"@solidjs/signals\";\n{}",
        items(n, "\n", |i| match i % 4 {
            0 => format!("createEffect(() => s() + {i});"),
            1 => format!("createRenderEffect(() => s() + {i});"),
            2 => format!("Signals.createEffect(() => s() + {i});"),
            _ => format!("createEffect(() => s() + {i}, (v) => helper(v));"),
        })
    )),
    // The same calls under `isServer` tests M folds per build, each item a few levels deep
    // (below the depth gate: every call's reach is decided), and n levels deep (past it): an
    // `&&` chain, a call at every level, which nests no scope (a call in n nested blocks would
    // measure oxc's resolution of a name from each depth, the pinned debt 4).
    construct!(
        "single-arg-effects-is-server",
        Siblings,
        Unchecked,
        |n| format!(
            "import {{ isServer }} from \"@solidjs/web\";\n{}",
            items(n, "\n", |i| format!(
                "if (!isServer) {{ createEffect(() => s() + {i}); if (isServer) {{ createEffect(() => s()); }} else if (s()) {{ createEffect(() => s()); }} else {{ createEffect(() => s()); }} }}"
            ))
        )
    ),
    construct!(
        "single-arg-effects-deep-is-server",
        Nesting,
        Unchecked,
        |n| format!(
            "import {{ isServer }} from \"@solidjs/web\";\n{};",
            nest(
                n,
                "!isServer && (createEffect(() => s()), ",
                "helper()",
                ")"
            )
        )
    ),
    // Many aliases and namespaces of the effects, each called once (the import table and the
    // call graph read once per module, never per call).
    construct!(
        "single-arg-effect-aliases",
        Siblings,
        Unchecked,
        |n| format!(
            "{}\n{}",
            items(n, "\n", |i| format!(
                "import {{ createEffect as e{i}, createRenderEffect as r{i} }} from \"solid-js\";\nimport * as N{i} from \"@solidjs/signals\";"
            )),
            items(n, "\n", |i| format!(
                "e{i}(() => s()); r{i}(() => s()); N{i}.createEffect(() => s());"
            ))
        )
    ),
    // ---- Module graphs ----------------------------------------------------------------------
    // An imported signal set as an attribute: the cross-module rule resolves the import through
    // `n` modules of re-exports (`solid_project::query`), each answered once (sol-pr34 3).
    // Deep: a chain of `export *`, a chain of re-exports by name.
    construct!("modules-star-chain", Siblings, Graph, |n| format!(
        "{GRAPH_USE}{}{FILE}/src/g{n}.ts\n{GRAPH_LEAF}",
        items(n, "", |i| format!(
            "{FILE}/src/g{i}.ts\nexport * from \"./g{}\";",
            i + 1
        ))
    )),
    construct!("modules-named-chain", Siblings, Graph, |n| format!(
        "import {{ d0 as deep }} from \"./g0\";\nexport const view = <div data-title={{deep}} />;{}{FILE}/src/g{n}.ts\nimport {{ createSignal as make }} from \"solid-js\";\nexport const [d{n}, setDeep] = make(0);",
        items(n, "", |i| format!(
            "{FILE}/src/g{i}.ts\nexport {{ d{} as d{i} }} from \"./g{}\";",
            i + 1,
            i + 1
        ))
    )),
    // Wide: one module with `n` stars, the name behind the last.
    construct!("modules-star-wide", Siblings, Graph, |n| format!(
        "{GRAPH_USE}{FILE}/src/g0.ts\n{}\nexport * from \"./g{n}\";{}{FILE}/src/g{n}.ts\n{GRAPH_LEAF}",
        items(n, "\n", |i| format!("export * from \"./w{i}\";")),
        items(n, "", |i| format!(
            "{FILE}/src/w{i}.ts\nexport const w{i} = {i};"
        ))
    )),
    // Deep and wide: two modules per level, each with a star to both of the next (2^n paths
    // to the last level: a walk that answers a module once per path never ends).
    construct!("modules-star-ladder", Siblings, Graph, |n| format!(
        "{GRAPH_USE}{FILE}/src/g0.ts\nexport * from \"./a0\";\nexport * from \"./b0\";{}{FILE}/src/a{n}.ts\n{GRAPH_LEAF}{FILE}/src/b{n}.ts\nexport const other = 1;",
        items(n, "", |i| {
            let both = format!(
                "export * from \"./a{}\";\nexport * from \"./b{}\";",
                i + 1,
                i + 1
            );
            format!("{FILE}/src/a{i}.ts\n{both}{FILE}/src/b{i}.ts\n{both}")
        })
    )),
];

/// The checked module of a [`Slot::Graph`] shape: `deep`, imported through the graph, set as
/// an attribute.
const GRAPH_USE: &str =
    "import { deep } from \"./g0\";\nexport const view = <div data-title={deep} />;";

/// The module a graph shape's chain ends at: `deep`, a signal.
const GRAPH_LEAF: &str =
    "import { createSignal as make } from \"solid-js\";\nexport const [deep, setDeep] = make(0);";

// The constructs added one file each (`src/shapes/<name>.rs`, `src/shapes/README.md`): their
// modules and [`ADDED`], generated by `build.rs`. A new construct goes there, not at the end of
// [`CONSTRUCTS`], so two PRs adding constructs never touch the same lines.
include!(concat!(env!("OUT_DIR"), "/constructs.rs"));
