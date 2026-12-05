//! The effects oracle (`solid_semantic::effects`, research C5): what is pure, the first step of
//! each kind, the forms the #181 review found missed, the module's context (a classic script,
//! `with`), the steps a caller accepts, and cost on long bodies.

use oxc_allocator::Allocator;
use oxc_ast::ast::{Function, Statement, WithStatement};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::scope::ScopeFlags;
use solid_kernel::Document;
use solid_semantic::build_scoping;
use solid_semantic::effects::{Allow, Context, Effect, Kind, Oracle, Runs};
use solid_semantic::modes::Run;

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// How a test asks.
#[derive(Clone, Copy, Default)]
struct Asked {
    /// Count a suspension (`Oracle::suspends`).
    suspends: bool,
    /// A file with no `export {}` appended (it may be a classic script).
    script: bool,
    /// Accept every call of a function named `accessor` (`Oracle::allow`).
    allow_accessor: bool,
    query: Query,
}

/// The answer for the body of the function named `probe` in `source` (every branch taken as
/// run), as `None` for pure or the kind and the text of the first step.
fn first_with(source: &str, name: &str, asked: Asked) -> Option<(Kind, String)> {
    let accessor = |kind: &Kind, expression: &oxc_ast::ast::Expression<'_>| {
        matches!(kind, Kind::Call)
            && matches!(expression, oxc_ast::ast::Expression::CallExpression(call)
                if matches!(&call.callee, oxc_ast::ast::Expression::Identifier(callee)
                    if callee.name == "accessor"))
    };
    let allow: Option<&Allow<'_>> = if asked.allow_accessor {
        Some(&accessor)
    } else {
        None
    };
    first_in(source, name, asked, allow)
}

/// [`first`] with the steps `allow` accepts.
fn first_allowing(source: &str, allow: &Allow<'_>) -> Option<(Kind, String)> {
    first_in(source, "test.tsx", Asked::default(), Some(allow))
}

fn first_in(
    source: &str,
    name: &str,
    asked: Asked,
    allow: Option<&Allow<'_>>,
) -> Option<(Kind, String)> {
    let source = if asked.script {
        source.to_owned()
    } else {
        format!("{source}\nexport {{}};")
    };
    let allocator = Allocator::default();
    let document = Document::new(&source, name);
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let reach = |_| Run::Runs;
    let ready = |_| false;
    let oracle = Oracle {
        scoping: &scoping,
        context: &Context::of(&module.program, &scoping),
        reach: &reach,
        ready: &ready,
        suspends: asked.suspends,
        allow,
    };
    let effect = match asked.query {
        Query::Program => oracle.statements(&module.program.body),
        query => {
            let mut find = Find {
                oracle: &oracle,
                query,
                answer: None,
            };
            find.visit_program(&module.program);
            find.answer.expect("the range asked for")
        }
    };
    match effect {
        Effect::Pure => None,
        Effect::Runs(Runs { span, kind }) => Some((
            kind,
            source[span.start as usize..span.end as usize].to_owned(),
        )),
    }
}

/// The range a test asks about.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Query {
    /// The body of the first function named `probe`, at any depth.
    #[default]
    Probe,
    /// The program's statements.
    Program,
    /// The body of the first `with` statement (a block).
    WithBody,
}

/// Asks the oracle about the range a [`Query`] names, where the walk meets it.
struct Find<'o, 's> {
    oracle: &'o Oracle<'s>,
    query: Query,
    answer: Option<Effect>,
}

impl<'a> Visit<'a> for Find<'_, '_> {
    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if self.answer.is_none()
            && self.query == Query::Probe
            && function.id.as_ref().is_some_and(|id| id.name == "probe")
            && let Some(body) = &function.body
        {
            self.answer = Some(self.oracle.body(body));
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_with_statement(&mut self, statement: &WithStatement<'a>) {
        if self.answer.is_none()
            && self.query == Query::WithBody
            && let Statement::BlockStatement(block) = &statement.body
        {
            self.answer = Some(self.oracle.statements(&block.body));
        }
        walk::walk_with_statement(self, statement);
    }
}

fn first(source: &str) -> Option<(Kind, String)> {
    first_with(source, "test.tsx", Asked::default())
}

/// Each body is pure: the confident core (module documentation).
#[test]
fn pure_core() {
    for body in [
        "",
        ";",
        "1; 'a'; null; true; 10n; /x/;",
        "var a; a;",
        "let a = 1; a;",
        "const a = 1, b = a; b;",
        "function f() {} f;",
        "(function g() {}); (() => 1);",
        "`a${1}b${'c'}`;",
        "var a; typeof a;",
        "var a; void a; !a;",
        "var a, b; a === b; a !== b;",
        "var a, b; a && b; a || b; a ?? b; a ? b : a;",
        "var a; (a, a);",
        "var a; [a, , a];",
        "var a; ({ a, b: a, [1]: a, ['k']: a, m() {}, get g() { return 1; }, set s(v) {}, __proto__: a });",
        "await 1;",
        "undefined; NaN; Infinity;",
        "var a; if (a) { a; } else a;",
        "{ var a; a; }",
        "var a; (a as any); (a satisfies unknown); a!;",
        "type T = 1; interface I {} declare const d: number; declare function e(): void;",
    ] {
        let source = format!("async function probe(p) {{ {body} }}");
        assert_eq!(first(&source), None, "{body}");
    }
}

/// The first step that may run code, by kind, with its text.
#[test]
fn first_step_by_kind() {
    let cases: &[(&str, Kind, &str)] = &[
        ("var f; f();", Kind::Call, "f()"),
        ("var f, a; f(a, a.b);", Kind::Getter, "a.b"),
        ("var C; new C();", Kind::New, "new C()"),
        ("var t; t`x`;", Kind::TaggedTemplate, "t`x`"),
        ("var o; o.k;", Kind::Getter, "o.k"),
        ("var o; o['k'];", Kind::Getter, "o['k']"),
        ("var o; o?.k;", Kind::Getter, "o?.k"),
        // An optional key that is not pure: the member is a step on a condition.
        ("var o; o?.[k()];", Kind::Control, "o?.[k()]"),
        ("var o; o?.['k'];", Kind::Getter, "o?.['k']"),
        // A key not proven primitive is converted before the read.
        ("var o, k; o[k];", Kind::Conversion, "o[k]"),
        ("var o, f; o?.m(f());", Kind::Getter, "o?.m"),
        ("var f; f?.(g());", Kind::Control, "f?.(g())"),
        ("var f; f?.(1);", Kind::Call, "f?.(1)"),
        ("var o; o.k = 1;", Kind::Setter, "o.k = 1"),
        ("var o; o.k += 1;", Kind::Getter, "o.k += 1"),
        ("var a; a = 1;", Kind::Write, "a = 1"),
        ("var a; a += 1;", Kind::Conversion, "a += 1"),
        ("var a; a ||= 1;", Kind::Control, "a ||= 1"),
        // A compound assignment reads its target, evaluates the value, then converts.
        ("var a; a += g();", Kind::Global("g".into()), "g"),
        ("var a, g; a += g();", Kind::Call, "g()"),
        (
            "document += 1;",
            Kind::Global("document".into()),
            "document",
        ),
        (
            "document ||= 1;",
            Kind::Global("document".into()),
            "document",
        ),
        ("var o, g; o[g()] += 1;", Kind::Call, "g()"),
        ("var a; [a] = [1];", Kind::Iterator, "[a] = [1]"),
        ("var a; ({ a } = {});", Kind::Getter, "{ a } = {}"),
        ("var a; a++;", Kind::Conversion, "a++"),
        ("document++;", Kind::Global("document".into()), "document"),
        ("var o; o.k++;", Kind::Getter, "o.k++"),
        ("var o, g; o[g()]++;", Kind::Call, "g()"),
        ("var a; a + 1;", Kind::Conversion, "a + 1"),
        ("var a; a == 1;", Kind::Conversion, "a == 1"),
        ("var a; a < 1;", Kind::Conversion, "a < 1"),
        ("var a, o; a in o;", Kind::Conversion, "a in o"),
        ("var a, C; a instanceof C;", Kind::Call, "a instanceof C"),
        ("var a; -a;", Kind::Conversion, "-a"),
        ("var a; `${a}`;", Kind::Conversion, "a"),
        ("var a; [...a];", Kind::Iterator, "...a"),
        ("var a, f; f(...a);", Kind::Iterator, "...a"),
        ("var a; ({ ...a });", Kind::Getter, "...a"),
        // A spread's argument runs before its iterator or its copy (sol-c5 6).
        ("var g; [...g()];", Kind::Call, "g()"),
        ("var g; ({ ...g() });", Kind::Call, "g()"),
        ("var f, g; f(...g());", Kind::Call, "g()"),
        ("var C, g; new C(...g());", Kind::Call, "g()"),
        ("var a; ({ [a]: 1 });", Kind::Conversion, "a"),
        ("var a; const [b] = a;", Kind::Iterator, "[b] = a"),
        ("var a; const { b } = a;", Kind::Getter, "{ b } = a"),
        (
            "var a, g; const { b = g() } = a;",
            Kind::Getter,
            "{ b = g() } = a",
        ),
        ("var a; await a;", Kind::Thenable, "await a"),
        ("var o; delete o.k;", Kind::Delete, "delete o.k"),
        ("var g; delete g().k;", Kind::Unlisted, "delete g().k"),
        ("eval('1');", Kind::Eval, "eval('1')"),
        ("document;", Kind::Global("document".into()), "document"),
        (
            "globalThis;",
            Kind::Global("globalThis".into()),
            "globalThis",
        ),
        ("typeof document;", Kind::Getter, "document"),
        ("var o; typeof o.k;", Kind::Unlisted, "typeof o.k"),
        ("x; let x = 1;", Kind::Uninitialized, "x"),
        ("declare var d: number; d;", Kind::Uninitialized, "d"),
        ("class A { x = f(); }", Kind::Class, "class A { x = f(); }"),
        (
            "(class { static x = 1 });",
            Kind::Class,
            "class { static x = 1 }",
        ),
        ("<div />;", Kind::Jsx, "<div />"),
        ("import('x');", Kind::Import, "import('x')"),
        ("var g; import(g());", Kind::Call, "g()"),
        // A member target's key is converted after the value of `=`, before a compound read.
        ("var o, k; o[k] = 1;", Kind::Conversion, "o[k] = 1"),
        ("var o, k, g; o[k] = g();", Kind::Call, "g()"),
        ("var o, k; o[k] += 1;", Kind::Conversion, "o[k] += 1"),
        ("var o, k; o[k]++;", Kind::Conversion, "o[k]++"),
        ("var o, k; delete o[k];", Kind::Conversion, "delete o[k]"),
        ("return 1;", Kind::Leaves, "return 1;"),
        ("throw 1;", Kind::Leaves, "throw 1;"),
        ("for (;;) {}", Kind::Control, "for (;;) {}"),
        (
            "var a; for (const b of a) {}",
            Kind::Control,
            "for (const b of a) {}",
        ),
        (
            "var a; switch (a) { case 1: }",
            Kind::Control,
            "switch (a) { case 1: }",
        ),
        ("var a, b; switch (a) { case b(): }", Kind::Call, "b()"),
        ("this;", Kind::Unlisted, "this"),
        ("var a; using b = a;", Kind::Unlisted, "using b = a;"),
    ];
    for (body, kind, text) in cases {
        let source = format!("async function probe() {{ {body} }}");
        assert_eq!(
            first(&source),
            Some((kind.clone(), (*text).to_owned())),
            "{body}"
        );
    }
    // A TypeScript assertion in a `.ts` file.
    assert_eq!(
        first_with(
            "function probe(a) { (<any>a); }",
            "test.ts",
            Asked::default()
        ),
        None
    );
    // A `yield`'s argument runs first; a delegated one then iterates.
    assert_eq!(
        first("function* probe(g) { yield g(); }"),
        Some((Kind::Call, "g()".to_owned()))
    );
    assert_eq!(
        first("function* probe(g) { yield* g; }"),
        Some((Kind::Iterator, "yield* g".to_owned()))
    );
    // A generator's `yield`.
    assert_eq!(
        first("function* probe() { yield 1; }"),
        Some((Kind::Suspends, "yield 1".to_owned()))
    );
}

/// The six forms the #181 review found `no-destructure`'s hand-off walk missed: each runs code.
#[test]
fn review_181_forms_run() {
    let cases: &[(&str, Kind, &str)] = &[
        // A member tag: the server build calls it as a method of its object.
        (
            "var props; <p><props.inbox.View /></p>;",
            Kind::Jsx,
            "<p><props.inbox.View /></p>",
        ),
        // A `var` redeclaration whose initializer hands a value on.
        (
            "var box = 1; var box = mutate(box);",
            Kind::Global("mutate".into()),
            "mutate",
        ),
        (
            "var mutate, box = 1; var box = mutate(box);",
            Kind::Call,
            "mutate(box)",
        ),
        // A handler object: the renderer calls its `handleEvent`.
        (
            "var inbox; <button onClick={inbox} />;",
            Kind::Jsx,
            "<button onClick={inbox} />",
        ),
        // `await` of a thenable: its `then` runs.
        ("var inbox; await inbox;", Kind::Thenable, "await inbox"),
        // An array pattern: the iterator runs.
        (
            "var inbox; const [first] = inbox;",
            Kind::Iterator,
            "[first] = inbox",
        ),
        // Conversions.
        ("var inbox; `${inbox}`;", Kind::Conversion, "inbox"),
        ("var inbox; '' + inbox;", Kind::Conversion, "'' + inbox"),
        ("var inbox; inbox == 1;", Kind::Conversion, "inbox == 1"),
        (
            "var inbox; String(inbox);",
            Kind::Global("String".into()),
            "String",
        ),
    ];
    for (body, kind, text) in cases {
        let source = format!("async function probe() {{ {body} }}");
        assert_eq!(
            first(&source),
            Some((kind.clone(), (*text).to_owned())),
            "{body}"
        );
    }
}

/// Built-ins a program can replace are never pure: a member read or a global lookup.
#[test]
fn replaceable_builtins_run() {
    for (body, kind, text) in [
        ("[1].map(f);", Kind::Getter, "[1].map"),
        (
            "Array.prototype.map;",
            Kind::Global("Array".into()),
            "Array",
        ),
        (
            "globalThis.x;",
            Kind::Global("globalThis".into()),
            "globalThis",
        ),
        (
            "Object.entries(o);",
            Kind::Global("Object".into()),
            "Object",
        ),
        ("Math.max(1, 2);", Kind::Global("Math".into()), "Math"),
    ] {
        let source = format!("function probe(f, o) {{ {body} }}");
        assert_eq!(first(&source), Some((kind, text.to_owned())), "{body}");
    }
}

/// An `await` that resumes counts only when the question asks (`Oracle::suspends`).
#[test]
fn suspensions_count_when_asked() {
    let source = "async function probe() { await 1; }";
    assert_eq!(first(source), None);
    assert_eq!(
        first_with(
            source,
            "test.tsx",
            Asked {
                suspends: true,
                ..Asked::default()
            }
        ),
        Some((Kind::Suspends, "await 1".to_owned()))
    );
}

/// The steps a caller accepts: the walk goes on past them, through their arguments.
#[test]
fn allowed_steps_continue() {
    let source = "function probe(accessor, other) { accessor(); accessor(other.k); other(); }";
    assert_eq!(first(source), Some((Kind::Call, "accessor()".to_owned())));
    let allowed = Asked {
        allow_accessor: true,
        ..Asked::default()
    };
    assert_eq!(
        first_with(source, "test.tsx", allowed),
        Some((Kind::Getter, "other.k".to_owned()))
    );
    // JSX is never accepted: its parts would go unjudged.
    let jsx = |_: &Kind, _: &oxc_ast::ast::Expression<'_>| true;
    assert_eq!(
        first_allowing("function probe(o) { <div onClick={o.k} />; o.k; }", &jsx),
        Some((Kind::Jsx, "<div onClick={o.k} />".to_owned()))
    );
    // Accepting a getter accepts that read alone: an optional key or argument that is not
    // pure is still judged (sol-c5 4).
    let getter = |kind: &Kind, _: &oxc_ast::ast::Expression<'_>| *kind == Kind::Getter;
    assert_eq!(
        first_allowing("function probe(o, g) { o?.[g()]; }", &getter),
        Some((Kind::Control, "o?.[g()]".to_owned()))
    );
    // After an optional link, a later call's arguments or member's key run on a condition
    // (opus-c5 round 2); a parenthesized chain is whole.
    for (source, step) in [
        ("function probe(o, g) { o?.f(g()); }", "o?.f(g())"),
        ("function probe(o, g) { o?.a[g()]; }", "o?.a[g()]"),
        ("function probe(o, g) { o?.a.b[g()]; }", "o?.a.b[g()]"),
        ("function probe(o, g) { o?.a!.f(g()); }", "o?.a!.f(g())"),
    ] {
        assert_eq!(
            first_in(source, "test.ts", Asked::default(), Some(&getter)),
            Some((Kind::Control, step.to_owned())),
            "{source}"
        );
    }
    assert_eq!(
        first_allowing("function probe(o, g) { (o?.a)[g()]; }", &getter),
        Some((Kind::Call, "g()".to_owned()))
    );
    assert_eq!(
        first_allowing("function probe(o, g) { o[g()]; }", &getter),
        Some((Kind::Call, "g()".to_owned()))
    );
    let call = |kind: &Kind, _: &oxc_ast::ast::Expression<'_>| *kind == Kind::Call;
    assert_eq!(
        first_allowing("function probe(f, o) { f?.(o.k); }", &call),
        Some((Kind::Control, "f?.(o.k)".to_owned()))
    );
    assert_eq!(
        first_allowing("function probe(f, o) { f?.(1); f(o.k); }", &call),
        Some((Kind::Getter, "o.k".to_owned()))
    );
    // Accepting a getter of a key not proven primitive does not accept its conversion.
    assert_eq!(
        first_allowing("function probe(o, k) { o[k]; }", &getter),
        Some((Kind::Conversion, "o[k]".to_owned()))
    );
    assert_eq!(
        first_with(
            "function probe(accessor, other) { accessor(); other(); }",
            "test.tsx",
            allowed
        ),
        Some((Kind::Call, "other()".to_owned()))
    );
    // An identifier read the walk does not prove pure is asked too, with the identifier: a
    // global's lookup, a binding not proven initialized. Accepted, the walk goes on.
    let names = |kind: &Kind, expression: &oxc_ast::ast::Expression<'_>| {
        matches!(kind, Kind::Global(_) | Kind::Uninitialized)
            && matches!(expression, oxc_ast::ast::Expression::Identifier(_))
    };
    assert_eq!(
        first_allowing(
            "function probe() { fetch; later; o.k; } let later = 1; const o = {};",
            &names
        ),
        Some((Kind::Getter, "o.k".to_owned()))
    );
    // Never a `typeof` operand, an update's or an assignment's target: their step is not the
    // read alone.
    for (source, kind, step) in [
        (
            "function probe() { later++; } let later = 1;",
            Kind::Uninitialized,
            "later",
        ),
        (
            "function probe() { later += 1; } let later = 1;",
            Kind::Uninitialized,
            "later",
        ),
        (
            "function probe() { typeof missing; }",
            Kind::Getter,
            "missing",
        ),
    ] {
        assert_eq!(
            first_allowing(source, &names),
            Some((kind, step.to_owned())),
            "{source}"
        );
    }
}

/// A classic script's top-level `var` is the global object's property: its read is a getter,
/// its initializer a setter. In a module it is a plain binding.
#[test]
fn classic_script_vars_are_global_properties() {
    let script = Asked {
        script: true,
        ..Asked::default()
    };
    assert_eq!(
        first_with("var name; function probe() { name; }", "a.js", script),
        Some((Kind::Getter, "name".to_owned()))
    );
    assert_eq!(
        first_with("function probe() { name; } var name;", "a.js", script),
        Some((Kind::Getter, "name".to_owned()))
    );
    // A function's own `var` and function: plain bindings.
    assert_eq!(
        first_with(
            "function probe() { function g() {} var v = 1; v; g; }",
            "a.js",
            script
        ),
        None
    );
    // A top-level function: the global's property (a V8 `vm` context keeps an accessor).
    assert_eq!(
        first_with("function g() {} function probe() { g; }", "a.js", script),
        Some((Kind::Getter, "g".to_owned()))
    );
    assert_eq!(first("function g() {} function probe() { g; }"), None);
    assert_eq!(first("var name; function probe() { name; }"), None);
}

/// The answer is a function of the range: asking in another order, or twice, changes nothing.
#[test]
fn answers_do_not_depend_on_order() {
    let source = "var o; async function probe() { let a = 1; a; o.k; }";
    let once = first(source);
    assert_eq!(once, first(source));
    assert_eq!(once, Some((Kind::Getter, "o.k".to_owned())));
}

/// A body of `n` declarations then a read, and a body nesting `n` levels: linear work in `n`
/// (the scaling kit's counter). The nesting stops at the depth bound.
#[test]
fn long_bodies_are_linear() {
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(|| {
            scaling::assert_linear(
                "effects, long body",
                256,
                |n| {
                    let mut source = String::from("function probe() {\n");
                    for index in 0..n {
                        source.push_str(&format!("const v{index} = `${{1}}` === 'a' && !1;\n"));
                    }
                    source.push_str("document;\n}");
                    source
                },
                |source| {
                    assert_eq!(
                        first(source),
                        Some((Kind::Global("document".into()), "document".to_owned()))
                    );
                },
            );
            scaling::assert_linear(
                "effects, nested sequence",
                64,
                |n| {
                    let mut source = String::from("function probe() {\n");
                    for _ in 0..n {
                        source.push_str("(1, ");
                    }
                    source.push('1');
                    for _ in 0..n {
                        source.push(')');
                    }
                    source.push_str(";\n}");
                    source
                },
                |source| first(source),
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

/// In a module with a `with` (sloppy code), any identifier read may be a property of its
/// object: a getter, a proxy's `has` and `get`.
#[test]
fn with_makes_every_read_a_trap() {
    let script = Asked {
        script: true,
        ..Asked::default()
    };
    assert_eq!(
        first_with(
            "var o = {}; function probe(a) { a; } with (o) {}",
            "a.js",
            script
        ),
        Some((Kind::ProxyTrap, "a".to_owned()))
    );
}

/// Annex B (sol-c5 1): in a classic script's sloppy code, reaching a block-level function
/// copies it to the variable of its name, at the top level the global object's property.
#[test]
fn block_functions_of_a_script_set_the_global() {
    let program = Asked {
        script: true,
        query: Query::Program,
        ..Asked::default()
    };
    assert_eq!(
        first_with("{ function hook() {} }", "a.js", program),
        Some((Kind::Setter, "function hook() {}".to_owned()))
    );
    // A function declared at the top level, or in a module (strict: no copy), is hoisted.
    assert_eq!(first_with("function hook() {}", "a.js", program), None);
    assert_eq!(first("function probe() { { function hook() {} } }"), None);
    // An `if` branch is evaluated as if it were a block (B.3.3), either branch (opus-c5 B1).
    for source in [
        "if (true) function hook() {}",
        "if (false) ; else function hook() {}",
    ] {
        assert_eq!(
            first_with(source, "a.js", program),
            Some((Kind::Setter, "function hook() {}".to_owned())),
            "{source}"
        );
    }
    // Inside a function of a script the copy goes to the function's declarative variable (or
    // is skipped): nothing runs where the declaration is.
    let script = Asked {
        script: true,
        ..Asked::default()
    };
    for source in [
        "function probe() { { function hook() {} } }",
        "function probe() { if (true) function hook() {} }",
        "function probe() { { let hook = 1; { function hook() {} } } }",
    ] {
        assert_eq!(first_with(source, "a.js", script), None, "{source}");
    }
}

/// Inside a function, Annex B skips the copy where a lexical binding of the name sits between
/// the block and the function (opus-c5 B3): a read outside the block then resolves past the
/// function. oxc resolves it to the function's symbol either way, so such a read is not judged.
#[test]
fn block_functions_in_functions_are_not_judged_outside_their_block() {
    let script = Asked {
        script: true,
        ..Asked::default()
    };
    for source in [
        // The seven shapes of the review: `let`, `const`, `class`, a destructured `catch`
        // parameter, a `for (let ...)` head, another `case`'s `let`, the function's own body.
        "function outer() { { let hook = 1; { function hook() {} } } (function probe() { hook; })(); }",
        "function outer() { { const hook = 1; { function hook() {} } } (function probe() { hook; })(); }",
        "function outer() { { class hook {} { function hook() {} } } (function probe() { hook; })(); }",
        "function outer() { try { throw {}; } catch ({ hook }) { { function hook() {} } } (function probe() { hook; })(); }",
        "function outer() { for (let hook of [1]) { function hook() {} } (function probe() { hook; })(); }",
        "function outer() { switch (1) { case 0: let hook; case 1: { function hook() {} } } (function probe() { hook; })(); }",
        "function probe() { { let hook = 1; { function hook() {} } } hook; }",
        // Where the copy is made, conservatively the same: before the block, after it, from a
        // nested function, an arrow, a method, several blocks deep, an `if` branch.
        "function probe() { hook; { function hook() {} } }",
        "function probe() { { function hook() {} } hook; }",
        "function outer() { { function hook() {} } (function probe() { hook; })(); }",
        "const outer = () => { { function hook() {} } (function probe() { hook; })(); };",
        "var o = { m() { { function hook() {} } (function probe() { hook; })(); } };",
        "function outer() { { { { function hook() {} } } } (function probe() { hook; })(); }",
        "function outer() { if (true) function hook() {} (function probe() { hook; })(); }",
        "function outer() { switch (1) { case 1: function hook() {} } (function probe() { hook; })(); }",
    ] {
        assert_eq!(
            first_with(source, "a.js", script),
            Some((Kind::Uninitialized, "hook".to_owned())),
            "{source}"
        );
    }
    // A parameter default reads past the body (its scope is the parameters'): oxc leaves the
    // read unresolved, a global.
    assert_eq!(
        first_with(
            "function outer(a = function probe() { hook; }) { { function hook() {} } }",
            "a.js",
            script
        ),
        Some((Kind::Global("hook".into()), "hook".to_owned()))
    );
    // Inside its block, the block's own binding; in a module (strict), block-scoped.
    for source in [
        "function outer() { { function hook() {} (function probe() { hook; })(); } }",
        "function outer() { { function hook() {} { (function probe() { hook; })(); } } }",
    ] {
        assert_eq!(first_with(source, "a.js", script), None, "{source}");
    }
    assert_eq!(
        first(
            "function outer() { { let hook = 1; { function hook() {} } } (function probe() { hook; })(); }"
        ),
        Some((Kind::Global("hook".into()), "hook".to_owned()))
    );
}

/// A classic script's block function read outside its block is the global object's property
/// (opus-c5 B2); inside its block, its own binding.
#[test]
fn block_functions_of_a_script_are_global_outside_their_block() {
    let script = Asked {
        script: true,
        ..Asked::default()
    };
    for source in [
        "function probe() { hook; } { function hook() {} }",
        "{ function hook() {} } function probe() { hook; }",
        "{ function hook() {} } function probe() { typeof hook; }",
        "if (true) function hook() {} function probe() { hook; }",
        "{ l: function hook() {} } function probe() { hook; }",
        "switch (1) { case 1: function hook() {} } function probe() { hook; }",
        "try { function hook() {} } finally {} function probe() { hook; }",
        "try {} catch (e) { function hook() {} } function probe() { hook; }",
        "{ function hook() {} } { function hook() {} } function probe() { hook; }",
        "{ { function hook() {} } function probe() { hook; } }",
    ] {
        assert_eq!(
            first_with(source, "a.js", script),
            Some((Kind::Getter, "hook".to_owned())),
            "{source}"
        );
    }
    // A switch's discriminant is outside its case block.
    let program = Asked {
        script: true,
        query: Query::Program,
        ..Asked::default()
    };
    assert_eq!(
        first_with(
            "switch (hook) { case 1: function hook() {} }",
            "a.js",
            program
        ),
        Some((Kind::Getter, "hook".to_owned()))
    );
    assert_eq!(
        first_with(
            "function probe() { hook; switch (hook) { case 1: function hook() {} } }",
            "a.js",
            script
        ),
        Some((Kind::Uninitialized, "hook".to_owned()))
    );
    for source in [
        "{ function hook() {} function probe() { hook; } }",
        "switch (1) { case 1: function hook() {} function probe() { hook; } }",
    ] {
        assert_eq!(first_with(source, "a.js", script), None, "{source}");
    }
    // `catch (e) { var e }` (B.3.4): the `var` is the global's property outside the catch.
    assert_eq!(
        first_with(
            "try {} catch (e) { var e = 1; } function probe() { e; }",
            "a.js",
            script
        ),
        Some((Kind::Getter, "e".to_owned()))
    );
    let inside = first_with(
        "try {} catch (e) { (function probe() { e; })(); var e = 1; }",
        "a.js",
        script,
    );
    assert!(
        matches!(&inside, None | Some((Kind::Getter, _))),
        "{inside:?}"
    );
    assert_eq!(
        first("{ function hook() {} } function probe() { hook; }"),
        Some((Kind::Global("hook".into()), "hook".to_owned()))
    );
}

/// `with` (sol-c5 2): a `var` initializer and an assignment to a name resolve it through the
/// object first.
#[test]
fn with_routes_var_initializers_and_assignments() {
    let with_body = Asked {
        script: true,
        query: Query::WithBody,
        ..Asked::default()
    };
    assert_eq!(
        first_with(
            "var obj; function outer() { with (obj) { var x = 1; } }",
            "a.js",
            with_body
        ),
        Some((Kind::ProxyTrap, "x = 1".to_owned()))
    );
    assert_eq!(
        first_with(
            "var obj; function outer() { with (obj) { var x; } }",
            "a.js",
            with_body
        ),
        None
    );
    let script = Asked {
        script: true,
        ..Asked::default()
    };
    assert_eq!(
        first_with(
            "function probe() { var x; x = 1; } with ({}) {}",
            "a.js",
            script
        ),
        Some((Kind::ProxyTrap, "x = 1".to_owned()))
    );
}

/// A parameter read while its list is evaluated (sol-c5 3): from a function created in an
/// enclosing function's default, from a later default, from a catch pattern.
#[test]
fn parameters_not_yet_bound_are_uninitialized() {
    assert_eq!(
        first("function outer(a = (function probe() { b; })(), b) {}"),
        Some((Kind::Uninitialized, "b".to_owned()))
    );
    assert_eq!(
        first("function outer(a = (function probe() { a; })()) {}"),
        Some((Kind::Uninitialized, "a".to_owned()))
    );
    assert_eq!(
        first("const outer = ({ a = (function probe() { b; })() }, b) => {};"),
        Some((Kind::Uninitialized, "b".to_owned()))
    );
    assert_eq!(
        first("try {} catch ({ a = (function probe() { b; })(), b }) {}"),
        Some((Kind::Uninitialized, "b".to_owned()))
    );
    // A body's read of its function's parameters, and a nested function's read of an
    // enclosing function's parameters from its body, are bound.
    assert_eq!(first("function probe(a = 1, b) { a; b; }"), None);
    assert_eq!(
        first("function outer(a = 1) { return function probe() { a; }; }"),
        None
    );
    // A simple list: nothing runs while it is bound.
    assert_eq!(
        first("function outer(a) { (function probe() { a; })(); }"),
        None
    );
}
