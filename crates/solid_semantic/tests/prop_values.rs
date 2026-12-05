//! What each render site passes at a key (research C1, `solid_semantic::prop_constancy`):
//! `PropConstancy::values` (one `SiteValue` per site), `PropConstancy::aliased` (one site
//! passing the same binding at two keys) and `PropConstancy::inert_method` (a method of the props
//! called with the object as `this`, inert). A site not seen is `Unknown(Sites)` for every key; a
//! site that spreads a binding, or whose spread, namespaced or `__proto__` attribute hides its
//! keys, is `Unknown` there; a key given twice at a site is its last writer there.
//! `PropConstancy::constant`: the one primitive every site passes at a key, when the module's
//! constants know it at each. Runtime agreement for the readers that ask it: `solid_equiv`'s
//! `prop_constancy`, `signal_writes` and `no_module_scope_reactive_primitive` probes.

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, FnId, Host};
use solid_semantic::evaluation::{Evaluation, Inputs};
use solid_semantic::prop_constancy::{Aliasing, PropConstancy, SiteValue, Unproven};
use solid_semantic::values::Const;
use solid_semantic::{AnalysisOptions, Imports, Needs, Origins, Values, analyze, build_scoping};

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// Builds the fact over `source` and runs `ask` with the function whose body holds `/*C*/`.
fn with_fact<T>(source: &str, ask: impl FnOnce(&PropConstancy, FnId) -> T) -> T {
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
    };
    let evaluation = Evaluation::new();
    let analyzed = analyze(&module, Needs::JSX, &AnalysisOptions::default());
    let found = PropConstancy::find_reading(
        &module.program,
        &scoping,
        &calls,
        analyzed.jsx(),
        &|expression| evaluation.of(&inputs, expression).never_changes(),
        &|_| false,
        &values,
    );
    let at = source.find("/*C*/").expect("a /*C*/ marker") as u32;
    ask(&found, calls.enclosing(at))
}

fn values(source: &str, key: &str) -> Result<Vec<SiteValue>, Unproven> {
    with_fact(source, |found, id| {
        found.values(id, key).map(Iterator::collect)
    })
}

fn aliased(source: &str, a: &str, b: &str) -> Aliasing {
    with_fact(source, |found, id| found.aliased(id, a, b))
}

fn inert_method(source: &str, key: &str) -> bool {
    with_fact(source, |found, id| found.inert_method(id, key))
}

fn constant(source: &str, key: &str) -> Option<Const> {
    with_fact(source, |found, id| found.constant(id, key))
}

/// `C`, rendered by `sites` (an `App` of `p`), after `declarations`.
fn module(declarations: &str, sites: &str) -> String {
    format!(
        "{declarations}\nfunction C(props) {{ /*C*/ return <b>{{props.a}}</b>; }}\nexport const App = (p: any) => <>{sites}</>;\n"
    )
}

use SiteValue::{Constant, Getter, Plain};

fn unknown(value: SiteValue) -> Option<Unproven> {
    match value {
        SiteValue::Unknown(why) => Some(why),
        _ => None,
    }
}

#[test]
fn one_value_per_site_in_source_order() {
    let source = module(
        "const K = \"k\";",
        "<C a=\"s\" b={p} c={p.x} d={{ x: p.y }} e={p.f()} on /><C a={K} {...{ b: 2 }} /><C {...p.rest} />",
    );
    let spread = |values: &[SiteValue]| matches!(unknown(values[2]), Some(Unproven::Spread(_)));
    let a = values(&source, "a").unwrap();
    // A string; an identifier the compiler writes `a: K` (plain: the evaluation fact is not
    // asked).
    assert_eq!(a[..2], [Constant, Plain]);
    assert!(spread(&a));
    let b = values(&source, "b").unwrap();
    // A parameter's identifier, written `b: p` and evaluated once; a literal spread the
    // compiler passes as it is, one source object holding `2`.
    assert_eq!(b[..2], [Plain, Plain]);
    assert!(spread(&b));
    // A member read: a getter, fresh (the member may be a getter building an object at each
    // read). Absent at the second site: `undefined`.
    assert_eq!(
        values(&source, "c").unwrap()[..2],
        [Getter { fresh: true }, Constant]
    );
    // An object literal holding a member read, a call: a getter building anew at each read.
    assert_eq!(
        values(&source, "d").unwrap()[..2],
        [Getter { fresh: true }, Constant]
    );
    assert_eq!(
        values(&source, "e").unwrap()[..2],
        [Getter { fresh: true }, Constant]
    );
    // `on`: `true`. A key never passed: `undefined` wherever a site's keys are known.
    assert_eq!(values(&source, "on").unwrap()[..2], [Constant, Constant]);
    assert_eq!(values(&source, "zzz").unwrap()[..2], [Constant, Constant]);
    // The aggregate agrees: the spread hides every key of the component.
    with_fact(&source, |found, id| {
        assert!(matches!(
            found.prop(id, "a"),
            solid_semantic::prop_constancy::Constancy::Unknown(Unproven::Spread(_))
        ));
    });
}

#[test]
fn children_ref_and_elements() {
    let source = module(
        "",
        "<C ref={p.r} x={<i />}>text</C><C>{p}</C><C>{p.x}</C><C>a{p.x}</C><C><i /></C>",
    );
    let children = values(&source, "children").unwrap();
    assert_eq!(
        children,
        [
            Constant,
            Plain,
            Getter { fresh: true },
            Getter { fresh: true },
            Getter { fresh: true }
        ]
    );
    // Each shape as the emitters write it (DOM, SSR, both hydratable modes): one text child
    // (`children: "A"`); several, text only included once a comment or `{}` is dropped (a
    // getter of a new array); a whitespace run with a line break around one child (dropped);
    // a spread child, static (`children: p`) or not (a getter returning it); a fragment.
    for (child, value) in [
        ("A", Constant),
        ("\n  A\n", Constant),
        ("A{/* c */}B", Getter { fresh: true }),
        ("A{}B", Getter { fresh: true }),
        ("A{\"B\"}", Getter { fresh: true }),
        ("\n  {p}\n", Plain),
        ("{...p}", Plain),
        ("{...p.list}", Getter { fresh: true }),
        ("<>A</>", Getter { fresh: true }),
    ] {
        let source = module("", &format!("<C>{child}</C>"));
        assert_eq!(values(&source, "children").unwrap(), [value], "{child}");
        let stable = with_fact(&source, |found, id| found.stable(id, "children"));
        assert_eq!(stable, matches!(value, Constant | Plain), "{child}");
    }
    let reference = values(&source, "ref").unwrap();
    assert!(matches!(unknown(reference[0]), Some(Unproven::Value(_))));
    assert_eq!(values(&source, "x").unwrap()[0], Getter { fresh: true });
}

/// A key given twice at a site: the props object reads its last writer in source order (the
/// compiled object literal keeps its last property; Solid 2.0.4's `merge` reads the right-most
/// source that defines the key, `undefined` or not), and only that one counts, at the site and
/// for the key's constancy.
#[test]
fn a_key_given_twice_is_its_last_writer() {
    use solid_semantic::prop_constancy::Constancy;
    let prop = |source: &str, key: &str| with_fact(source, |found, id| found.prop(id, key));
    for (sites, key, value) in [
        // An attribute written again.
        ("<C a={p.y} a=\"x\" />", "a", Constant),
        ("<C a=\"x\" a={p.y} />", "a", Getter { fresh: true }),
        // A literal spread giving it too, before or after (#C1 review: the later `a={0}` wins).
        ("<C {...{ a: p.read() }} a={0} />", "a", Plain),
        (
            "<C a={0} {...{ a: p.read() }} />",
            "a",
            Getter { fresh: true },
        ),
        // Twice in one literal spread.
        ("<C {...{ a: p.y, a: 2 }} />", "a", Constant),
        // An attribute and the children: the children come last.
        ("<C children={p.y}>z</C>", "children", Constant),
    ] {
        let source = module("", sites);
        assert_eq!(values(&source, key).unwrap(), [value], "{sites}");
        let changing = matches!(value, Getter { .. });
        assert_eq!(!prop(&source, key).is_constant(), changing, "{sites}");
    }
    // Children the transform drops (a whitespace run with a line break, a comment): no
    // `children` passed, the attribute keeps the key.
    for sites in [
        "<C children={p.y}>\n</C>",
        "<C children={p.y}>{/* c */}</C>",
        "<C children={p.y}>{}</C>",
    ] {
        let source = module("", sites);
        assert_eq!(
            values(&source, "children").unwrap(),
            [Getter { fresh: true }],
            "{sites}"
        );
    }
    let source = module("", "<C children={p.y}>\n  {p}\n</C>");
    assert_eq!(values(&source, "children").unwrap(), [Plain]);
    // A direct call's literal naming it twice.
    let source = module("", "{C({ a: 1, a: 2 })}");
    assert_eq!(values(&source, "a").unwrap(), [Constant]);
    // A spread `const` after an attribute hides it; an attribute after one hides its key.
    for (declarations, sites, constant) in [
        ("const S = { a: 1 };", "<C a={p.y} {...S} />", true),
        (
            "const S = { a: p0 };\nlet p0 = 1;",
            "<C {...S} a=\"y\" />",
            true,
        ),
        ("const S = { a: 1 };", "<C {...S} a={p.y} />", false),
        (
            "const S = { a: p0 };\nlet p0 = 1;",
            "<C a=\"y\" {...S} />",
            false,
        ),
        // Written again at one site only: the other one reads the `const`'s.
        (
            "const S = { a: p0 };\nlet p0 = 1;",
            "<C {...S} a=\"y\" /><C {...S} />",
            false,
        ),
        // A `const`'s own key written twice: its last property.
        (
            "const S = { a: p0, a: 1 };\nlet p0 = 1;",
            "<C {...S} />",
            true,
        ),
    ] {
        let source = module(declarations, sites);
        assert_eq!(prop(&source, "a").is_constant(), constant, "{sites}");
    }
    // Two `const`s sharing a key at one site: the site hides every key.
    let source = module(
        "const S = { a: 1 };\nconst T = { a: 2 };",
        "<C {...S} {...T} />",
    );
    assert!(matches!(
        prop(&source, "zzz"),
        Constancy::Unknown(Unproven::Spread(_))
    ));
    // Two `const`s each giving its own keys: both count.
    let source = module(
        "const S = { a: 1 };\nconst T = { b: p0() };\nfunction p0() { return 1; }",
        "<C {...S} {...T} />",
    );
    assert!(prop(&source, "a").is_constant());
    assert!(matches!(
        prop(&source, "b"),
        Constancy::Unknown(Unproven::Changing(_))
    ));
    // More than four different `const`s at one site: every key hidden.
    let source = module(
        "const S1 = {}; const S2 = {}; const S3 = {}; const S4 = {}; const S5 = {};",
        "<C {...S1} {...S2} {...S3} {...S4} {...S5} />",
    );
    assert!(matches!(
        prop(&source, "a"),
        Constancy::Unknown(Unproven::Spread(_))
    ));
    // One `const` spread again and again: once.
    let source = module(
        "const S = {};",
        "<C {...S} {...S} {...S} {...S} {...S} {...S} />",
    );
    assert!(prop(&source, "a").is_constant());
}

/// A `__proto__` attribute: the official compiler sets the props object's prototype (any key may
/// then read it, or run its getters with the props object as `this`): every key unknown there.
#[test]
fn a_proto_attribute_hides_every_key() {
    use solid_semantic::prop_constancy::Constancy;
    let source = module("", "<C __proto__={p.carrier} a={0} />");
    for key in ["a", "f", "__proto__"] {
        assert!(
            matches!(
                unknown(values(&source, key).unwrap()[0]),
                Some(Unproven::Prototype(_))
            ),
            "{key}"
        );
    }
    assert!(!inert_method(&source, "f"));
    assert!(matches!(
        with_fact(&source, |found, id| found.prop(id, "a")),
        Constancy::Unknown(Unproven::Prototype(_))
    ));
    assert!(matches!(
        aliased(&source, "a", "b"),
        Aliasing::Unknown(Unproven::Prototype(_))
    ));
    // Inside a literal spread, a spread `const` or a call's literal: not followed.
    for (declarations, sites) in [
        ("", "<C {...{ __proto__: p.carrier }} a={0} />"),
        ("", "<C {...{ \"__proto__\": p.carrier }} a={0} />"),
        ("const S = { __proto__: null };", "<C {...S} a={0} />"),
    ] {
        let source = module(declarations, sites);
        assert!(!inert_method(&source, "f"), "{sites}");
        assert!(
            unknown(values(&source, "a").unwrap()[0]).is_some(),
            "{sites}"
        );
    }
    let source = module("", "{C({ __proto__: null, a: 0 })}");
    assert_eq!(values(&source, "a"), Err(Unproven::Sites));
}

/// The compiler's own plain-or-getter test (`solid_plan`'s component props): a value the static
/// marker marks is written as a data property.
#[test]
fn a_static_marker_makes_a_value_plain() {
    let source = module("", "<C a={/*@static*/ p.item} b={p.item} />");
    assert_eq!(values(&source, "a").unwrap(), [Plain]);
    assert_eq!(values(&source, "b").unwrap(), [Getter { fresh: true }]);
    // A member read whose receiver has a getter building an object at each read: fresh.
    let source = module(
        "const obj = { get item() { return {}; } };",
        "<C a={obj.item} b={p ? obj.item : 1} c={(p.x(), q)} d={p.x() + 1} />\ndeclare const q: any;",
    );
    for key in ["a", "b", "c"] {
        assert_eq!(
            values(&source, key).unwrap(),
            [Getter { fresh: true }],
            "{key}"
        );
    }
    assert_eq!(values(&source, "d").unwrap(), [Getter { fresh: false }]);
}

#[test]
fn a_spread_hides_every_key_at_its_site() {
    for (why, declarations, sites) in [
        ("a binding not followed", "", "<C a=\"x\" {...p} />"),
        ("a member", "", "<C a=\"x\" {...p.rest} />"),
        (
            "a computed key",
            "const k = \"a\";",
            "<C {...{ [k]: 1 }} />",
        ),
        ("a getter", "", "<C {...{ get a() { return 1; } }} />"),
        ("a method", "", "<C {...{ a() {} }} />"),
        ("`__proto__`", "", "<C {...{ __proto__: { a: 1 } }} />"),
        ("a spread inside", "", "<C {...{ ...p }} />"),
        (
            "a `const` written",
            "const S = { a: 1 };\nS.a = 2;",
            "<C {...S} />",
        ),
        // A followed `const` literal: a lone spread passes the module's object itself, which
        // the props' code may write (the props object handed on, `<Kid {...props} />`).
        ("a `const` followed", "const S = { a: 1 };", "<C {...S} />"),
        (
            "a `const` and an attribute",
            "const S = { a: 1 };",
            "<C {...S} a={2} />",
        ),
        (
            "a `const` read elsewhere",
            "const S = { a: 1 };\nexport const s = S;",
            "<C {...S} />",
        ),
        ("a `let`", "let S = { a: 1 };", "<C {...S} />"),
        ("a namespaced attribute", "", "<C prop:a=\"x\" />"),
    ] {
        let source = module(declarations, sites);
        let found = values(&source, "a").unwrap();
        assert!(
            matches!(
                unknown(found[0]),
                Some(Unproven::Spread(_) | Unproven::Namespaced(_))
            ),
            "{why}: {found:?}"
        );
    }
    // Every key there, omitted ones included; the other sites keep their values.
    let source = module("const S = { a: 1 };", "<C {...S} /><C b=\"s\" />");
    for key in ["a", "b", "c"] {
        let found = values(&source, key).unwrap();
        assert!(
            matches!(unknown(found[0]), Some(Unproven::Spread(_))),
            "{key}"
        );
        assert_eq!(found[1], Constant, "{key}");
    }
}

#[test]
fn every_way_of_rendering_not_seen_is_unknown_sites() {
    for (why, declarations, sites) in [
        ("an alias", "const C2 = C;", "<C a=\"x\" /><C2 a={p.x} />"),
        ("passed as a prop", "", "<C a=\"x\" /><p.X comp={C} />"),
        ("passed as children", "", "<C a=\"x\" /><p.X>{C}</p.X>"),
        (
            "lazy",
            "import { lazy } from \"solid-js\";\nconst L = lazy(() => Promise.resolve({ default: C }));",
            "<C a=\"x\" /><L a={p.x} />",
        ),
        (
            "createComponent",
            "import { createComponent } from \"@solidjs/web\";",
            "<C a=\"x\" />{createComponent(C, { a: p.x })}",
        ),
        (
            "<Dynamic>",
            "import { Dynamic } from \"@solidjs/web\";",
            "<C a=\"x\" /><Dynamic component={C} a={p.x} />",
        ),
        ("stored", "export const all = { C };", "<C a=\"x\" />"),
        (
            "returned",
            "export function get() { return C; }",
            "<C a=\"x\" />",
        ),
        (
            "a direct call with a value not constant",
            "",
            "<C a=\"x\" />{C({ a: p.x })}",
        ),
        (
            "a call through `.call`",
            "",
            "<C a=\"x\" />{C.call(null, { a: p.x })}",
        ),
        (
            "an argument of another call",
            "",
            "<C a=\"x\" />{p.items.map(C)}",
        ),
        ("reassigned", "", "<C a=\"x\" />"),
        ("unused", "", ""),
    ] {
        let mut source = module(declarations, sites);
        if why == "reassigned" {
            source = source.replace("function C(props)", "let C = function (props)")
                + "C = (x: any) => x;\n";
        }
        assert_eq!(values(&source, "a"), Err(Unproven::Sites), "{why}");
        assert_eq!(
            aliased(&source, "a", "b"),
            Aliasing::Unknown(Unproven::Sites),
            "{why}"
        );
        assert!(!inert_method(&source, "a"), "{why}");
    }
    // Exported.
    let source = module("", "<C a=\"x\" />").replace("function C", "export function C");
    assert_eq!(values(&source, "a"), Err(Unproven::Sites));
}

#[test]
fn direct_calls_rows_and_member_tags() {
    let source = module("", "{C({ a: \"x\", f: () => 0 })}<C a=\"y\" />");
    assert_eq!(values(&source, "a").unwrap(), [Constant, Constant]);
    assert!(inert_method(&source, "f"));
    let rows = "const ROWS = [{ a: 1 }, { a: 2 }];\nfunction C(props) { /*C*/ return <b>{props.a}</b>; }\nexport const App = () => <>{ROWS.map(C)}</>;\n";
    assert_eq!(values(rows, "a").unwrap(), [Constant]);
    assert_eq!(aliased(rows, "a", "b"), Aliasing::Unknown(Unproven::Rows));
    assert!(!inert_method(rows, "a"));
    let members = "const icons = { Close: (props: any) => { /*C*/ return <b>{props.a}</b>; } };\nexport const App = (p: any) => <><icons.Close a=\"x\" /><icons.Close a={p.x} /></>;\n";
    assert_eq!(
        values(members, "a").unwrap(),
        [Constant, Getter { fresh: true }]
    );
}

#[test]
fn a_frozen_literals_own_data_property_is_constant() {
    let constant = |declarations: &str| {
        values(&module(declarations, "<C a={o.m} />"), "a").unwrap()[0] == Constant
    };
    assert!(constant("const o = Object.freeze({ m() { return 0; } });"));
    assert!(constant("const o = Object.freeze({ m: [] as any[] });"));
    assert!(constant(
        "const o = Object.freeze({ \"m\": p0 });\nlet p0 = 1;"
    ));
    for declarations in [
        "const o = { m() { return 0; } };",
        "let o = Object.freeze({ m() { return 0; } });",
        "const o = Object.freeze({ get m() { return 0; } });",
        "const o = Object.freeze({ m() {}, get m() { return 0; } });",
        "const o = Object.freeze({ ...{ m: [] } });",
        "const o = Object.freeze({ [k]: [] });\nconst k = \"m\";",
        "const o = Object.freeze({ __proto__: { m: [] } });",
        "const Object = { freeze: (x: any) => x };\nconst o = Object.freeze({ m: [] });",
        "const o = Object.freeze?.({ m: [] });",
        "const o = Object.seal({ m: [] });",
        "const o = Object.freeze({ m: [] }, 1);",
        "const o = Object.freeze(p0);\nconst p0 = { m: [] };",
    ] {
        assert!(!constant(declarations), "{declarations}");
    }
}

#[test]
fn aliasing() {
    let at = |declarations: &str, sites: &str| aliased(&module(declarations, sites), "a", "b");
    // The same binding at both keys.
    assert!(matches!(at("", "<C a={p} b={p} />"), Aliasing::Shared(_)));
    assert!(matches!(
        at("", "<C a=\"x\" /><C a={p} b={p as any} />"),
        Aliasing::Shared(_)
    ));
    // One of them absent or a primitive at every site.
    assert_eq!(
        at(
            "",
            "<C a={p} /><C b={p} /><C a={p} b=\"s\" /><C a={1 + 2} b={p} />"
        ),
        Aliasing::Disjoint
    );
    assert_eq!(at("", "<C a={`x${p}`} b={p} />"), Aliasing::Disjoint);
    // Two bindings, a member, a call, a literal: not proven distinct objects.
    for sites in [
        "<C a={p} b={p.q} />",
        "<C a={p.q} b={p.q} />",
        "<C a={p} b={p.f()} />",
        "<C a={p} b={{ x: p }} />",
        "<C a={p} b={[p]} />",
        "<C a={/x/} b={p} />",
    ] {
        assert!(
            matches!(at("", sites), Aliasing::Unknown(Unproven::Distinct(_))),
            "{sites}"
        );
    }
    assert!(matches!(
        at("const q = {};", "<C a={p} b={q} />"),
        Aliasing::Unknown(Unproven::Distinct(_))
    ));
    // A site hiding its keys, spreading a `const`; a key given twice: its last writer.
    assert!(matches!(
        at("", "<C a={p} b={p} {...p.rest} />"),
        Aliasing::Unknown(Unproven::Spread(_)) | Aliasing::Shared(_)
    ));
    assert!(matches!(
        at("", "<C a=\"x\" {...p.rest} />"),
        Aliasing::Unknown(Unproven::Spread(_))
    ));
    assert!(matches!(
        at("const S = { b: 1 };", "<C a={p} {...S} />"),
        Aliasing::Unknown(Unproven::Spread(_))
    ));
    assert!(matches!(
        at("const S = { c: 1 };", "<C a={p} {...S} />"),
        Aliasing::Unknown(Unproven::Spread(_))
    ));
    assert!(matches!(
        at("", "<C a={p} b=\"x\" b={p} />"),
        Aliasing::Shared(_)
    ));
    assert_eq!(at("", "<C a={p} b={p} b=\"x\" />"), Aliasing::Disjoint);
    // A key `Object.prototype` holds, absent at a site: the prototype's value, which the other
    // key may pass (`p.a === p.toString`).
    let source = module("", "<C a={Object.prototype.toString} />");
    for key in [
        "toString",
        "constructor",
        "valueOf",
        "hasOwnProperty",
        "__proto__",
    ] {
        assert_eq!(
            aliased(&source, "a", key),
            Aliasing::Unknown(Unproven::Inherited),
            "{key}"
        );
        assert_eq!(
            aliased(&source, key, "a"),
            Aliasing::Unknown(Unproven::Inherited),
            "{key}"
        );
    }
    // Passed at every site, or the other key a primitive: as any key.
    let source = module("", "<C a=\"s\" toString={p} /><C a={p} toString={1} />");
    assert_eq!(aliased(&source, "a", "toString"), Aliasing::Disjoint);
}

#[test]
fn inert_methods() {
    let free = |sites: &str| {
        inert_method(
            &module(
                "const o = Object.freeze({ m() { return 0; }, t() { return this; }, a: () => 1 });",
                sites,
            ),
            "f",
        )
    };
    assert!(free("<C f={() => 0} />"));
    assert!(free("<C f={function () { return 0; }} />"));
    assert!(free(
        "<C f={function () { return function () { return this; }; }} />"
    ));
    assert!(free("<C f=\"s\" /><C />"));
    assert!(free("<C f={o.m} /><C f={o.a} />"));
    // Given twice: the last writer.
    assert!(free("<C f={() => 0} f={() => 1} />"));
    assert!(!free("<C f={() => 0} f={function () { return this; }} />"));
    assert!(free("<C f={function () { return this; }} f={() => 0} />"));
    for sites in [
        "<C f={function () { return this; }} />",
        "<C f={function () { return () => this; }} />",
        "<C f={function () { class K { x = this; } return K; }} />",
        "<C f={o.t} />",
        "<C f={p.f} />",
        "<C f={p} />",
        "<C f={() => 0} {...p} />",
        // Not returning a constant, taking parameters, `async`, a generator, `arguments`,
        // more than one statement.
        "<C f={() => p.x()} />",
        "<C f={() => { return p.x(); }} />",
        "<C f={(x: any) => 0} />",
        "<C f={(...x: any[]) => 0} />",
        "<C f={async () => 0} />",
        "<C f={function* () {}} />",
        "<C f={async function () { return 0; }} />",
        "<C f={function () { return arguments.length; }} />",
        "<C f={function () { return () => arguments.length; }} />",
        "<C f={() => { p.x(); return 0; }} />",
        "<C f={function (x: any) { return 0; }} />",
    ] {
        assert!(!free(sites), "{sites}");
    }
    // A frozen method taking a parameter, or returning what changes.
    for declarations in [
        "const o = Object.freeze({ m(x: any) { return 0; } });",
        "declare const q: any;\nconst o = Object.freeze({ m() { return q.x(); } });",
        "const o = Object.freeze({ async m() { return 0; } });",
        "const o = Object.freeze({ m() { return arguments[0]; } });",
    ] {
        assert!(
            !inert_method(&module(declarations, "<C f={o.m} />"), "f"),
            "{declarations}"
        );
    }
    // `Object.prototype`'s keys: a site without one passes the prototype's method.
    let source = module("", "<C toString={() => \"\"} />");
    assert!(!inert_method(&source, "toString"));
    assert!(!inert_method(&source, "__defineGetter__"));
}

/// n tags each spreading one `const` of n keys and passing one attribute, asked about a key
/// and an aliasing: each `const`'s keys added once per component (not once per site), each
/// site's `const`s looked up only for the key asked, each answer linear in the sites.
/// The one primitive every site passes (research C1 for `no-module-scope-reactive-primitive`'s
/// props premise): written in place or through a `const` the constants know, by a tag's
/// attribute, a literal spread, a direct call's literal; absent is `undefined`. Anything else at
/// any site, a site not seen or hiding its keys, two values, is `None`.
#[test]
fn the_one_constant_every_site_passes() {
    let seen = || Some(Const::String("s".into()));
    // A string attribute, a literal, an untagged template, a `const`, a literal spread, a
    // direct call's literal: one value.
    let same = module(
        "const K = \"s\";",
        "<C a=\"s\" /><C a={\"s\"} /><C a={`s`} /><C a={K} /><C {...{ a: \"s\" }} />",
    );
    assert_eq!(constant(&same, "a"), seen());
    assert_eq!(
        constant(&format!("{same}C({{ a: \"s\" }});\n"), "a"),
        seen()
    );
    // Absent everywhere: `undefined`; an attribute with no value: `true`; a number.
    assert_eq!(constant(&same, "zzz"), Some(Const::Undefined));
    assert_eq!(
        constant(&module("", "<C on /><C on={true} />"), "on"),
        Some(Const::Bool(true))
    );
    assert_eq!(
        constant(&module("", "<C n={-1} /><C n={-1} />"), "n"),
        Some(Const::Number(-1.0))
    );
    // A key's last writer at its site.
    assert_eq!(
        constant(&module("", "<C a=\"x\" {...{ a: \"s\" }} />"), "a"),
        seen()
    );
    // Two values, or a site that leaves the key `undefined`.
    for sites in [
        "<C a=\"s\" /><C a=\"t\" />",
        "<C a=\"s\" /><C />",
        "<C a={0} /><C a={-0} />",
        "<C a=\"s\" /><C a={p.a} />",
        "<C a=\"s\" /><C a={p} />",
    ] {
        assert_eq!(constant(&module("", sites), "a"), None, "{sites}");
    }
    // Not a primitive the constants know: a new object at each evaluation (an object or array
    // literal, a function), a call, a `let`, a fold through a built-in a program may replace, a
    // value chosen by a condition.
    for (declarations, value) in [
        ("", "{{ x: 1 }}"),
        ("", "{[1]}"),
        ("", "{() => 1}"),
        ("", "{String(1)}"),
        ("let L = \"s\";", "{L}"),
        ("const B = String(1);", "{B}"),
        ("const A = [1, 2].join();", "{A}"),
        ("", "{p.on ? \"s\" : \"t\"}"),
    ] {
        let source = module(declarations, &format!("<C a={value} /><C a={value} />"));
        assert_eq!(constant(&source, "a"), None, "{value}");
    }
    // A site hiding its keys, spreading a binding or a `const`, a row, a site not seen.
    for (declarations, sites) in [
        ("", "<C a=\"s\" {...p} />"),
        ("const O = { b: 1 };", "<C a=\"s\" {...O} />"),
        ("", "<C a=\"s\" on:click={p} />"),
        ("", "<C a=\"s\" __proto__={p} />"),
    ] {
        let source = module(declarations, &format!("<C a=\"s\" />{sites}"));
        assert_eq!(constant(&source, "a"), None, "{sites}");
    }
    let rows = "const ROWS = [{ a: \"s\" }, { a: \"s\" }];\nfunction C(props) { /*C*/ return <b>{props.a}</b>; }\nexport const App = () => <>{ROWS.map(C)}</>;\n";
    assert_eq!(constant(rows, "a"), None);
    let exported = "export function C(props) { /*C*/ return <b>{props.a}</b>; }\nexport const App = () => <C a=\"s\" />;\n";
    assert_eq!(constant(exported, "a"), None);
    // A key `Object.prototype` holds: absent, the prototype's; passed at every site, its value.
    assert_eq!(constant(&module("", "<C /><C />"), "toString"), None);
    assert_eq!(
        constant(&module("", "<C toString=\"s\" />"), "toString"),
        seen()
    );
}

#[test]
fn values_over_spread_sites_cost_linear_work() {
    let source = |n: usize| {
        let keys: String = (0..n).map(|k| format!("k{k}: {k}, ")).collect();
        let tags: String = (0..n)
            .map(|i| format!("<C {{...S}} a={{p}} b=\"{i}\" />"))
            .collect();
        module(&format!("const S = {{ {keys} }};"), &tags)
    };
    let sample = source(3);
    with_fact(&sample, |found, id| {
        assert!(found.prop(id, "k1").is_constant())
    });
    assert!(
        values(&sample, "k1")
            .unwrap()
            .iter()
            .all(|value| unknown(*value).is_some())
    );
    scaling::assert_linear(
        "prop values: n spread sites of n keys",
        32,
        source,
        |source| {
            with_fact(source, |found, id| {
                (
                    found.values(id, "k0").map(Iterator::count),
                    found.aliased(id, "a", "b"),
                    found.inert_method(id, "f"),
                    found.constant(id, "b"),
                )
            })
        },
    );
    // n tags of n attributes each would be n² input; n tags of one attribute, n keys asked.
    let wide = |n: usize| {
        let tags: String = (0..n).map(|i| format!("<C k{i}={{p}} />")).collect();
        (module("", &tags), n)
    };
    scaling::assert_linear(
        "prop values: n sites, n keys asked",
        32,
        wide,
        |(source, n)| {
            with_fact(source, |found, id| {
                (0..*n)
                    .map(|k| found.prop(id, &format!("k{k}")).is_constant())
                    .filter(|constant| *constant)
                    .count()
            })
        },
    );
}

/// One tag of n copies of a literal spread giving `a` and n copies of a spread `const` (the C1
/// review's shape): each key's last writer found by one hash map, each `const` counted once at
/// its site, each attribute checked against the site's few different `const`s. Re-scanning the
/// site's spreads per attribute, or per value asked, would be quadratic.
#[test]
fn repeated_spreads_at_one_site_cost_linear_work() {
    let source = |n: usize| {
        let spreads: String = (0..n).map(|_| "{...{ a: 1 }} {...empty} ").collect();
        module("const empty = {};", &format!("<C {spreads}b={{p}} />"))
    };
    let sample = source(3);
    with_fact(&sample, |found, id| {
        assert!(found.prop(id, "a").is_constant());
        assert!(found.inert_method(id, "f"));
    });
    scaling::assert_linear(
        "prop values: one site of n literal spreads and n `const` spreads",
        64,
        source,
        |source| {
            with_fact(source, |found, id| {
                (
                    found.values(id, "a").map(Iterator::count),
                    found.aliased(id, "a", "b"),
                    found.prop(id, "a"),
                    found.inert_method(id, "f"),
                )
            })
        },
    );
}

/// `PropConstancy::writers`: each site's value with the attribute, child or property it is read
/// from (its last writer), `None` where the site passes nothing at the key or hides its keys.
#[test]
fn each_value_with_its_writer() {
    let source = module(
        "const R = { a: 1 };",
        "<C a=\"x\" /><C /><C a=\"y\" a=\"z\" /><C {...{ a: 1 }} /><C {...R} a=\"w\" /><C {...p} a=\"v\" /><C __proto__={{}} a=\"u\" />",
    );
    let writers: Vec<(SiteValue, Option<&str>)> = with_fact(&source, |found, id| {
        found
            .writers(id, "a")
            .unwrap()
            .map(|(value, span)| {
                (
                    value,
                    span.map(|span| &source[span.start as usize..span.end as usize]),
                )
            })
            .collect()
    });
    assert_eq!(
        writers[..4],
        [
            (Constant, Some("a=\"x\"")),
            (Constant, None),
            (Constant, Some("a=\"z\"")),
            (Plain, Some("a: 1")),
        ]
    );
    // A spread `const` (its object passed itself), a spread of a binding, `__proto__`: unknown,
    // no writer.
    assert!(
        writers[4..]
            .iter()
            .all(|(value, span)| unknown(*value).is_some() && span.is_none()),
        "{writers:?}"
    );
    // The same values as `PropConstancy::values`.
    assert_eq!(
        writers.iter().map(|(value, _)| *value).collect::<Vec<_>>(),
        values(&source, "a").unwrap()
    );
}
