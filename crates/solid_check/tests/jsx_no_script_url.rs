//! `solid/jsx-no-script-url`: a `javascript:` URL in a URL sink of a native element, decided
//! from facts: mode reachability (`CheckCx::reach`), the render facts' writers, fates and
//! namespaces, the printed text and the constants' result leaves and known starts
//! (`Values::prefix`), and TypeScript's verdict on the attribute (`Ask::Rejected`). The runtime
//! premises (what Solid 2.0.4 leaves in the DOM, the server's markup and a hydrating client) are
//! `solid_equiv/tests/jsx_no_script_url.rs`.

mod support;

use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask, TypeScope};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};
use support::scaling::assert_linear;
use support::{BUILT_INS, dom_render, spans};

const RULE: &str = "solid/jsx-no-script-url";

/// Where the rule runs: the file's dialect, what the host knows of TypeScript's coverage and of
/// the output mode, and the type layer's answers (`None`: no layer).
#[derive(Clone)]
struct Setup {
    dialect: SourceType,
    programs: TypeScope,
    generate: Option<OutputMode>,
    accepted: Option<Answer>,
}

/// A `.jsx` file no TypeScript program checks, compiled for the DOM, no type layer.
const JSX: Setup = Setup {
    dialect: SourceType::jsx(),
    programs: TypeScope::Unchecked,
    generate: Some(OutputMode::Dom),
    accepted: None,
};

/// A `.tsx` file, compiled for the DOM, with no type layer.
const TSX: Setup = Setup {
    dialect: SourceType::tsx(),
    programs: TypeScope::Unknown,
    generate: Some(OutputMode::Dom),
    accepted: None,
};

/// A `.tsx` file, the type layer saying TypeScript accepts the attribute.
const TYPED: Setup = Setup {
    accepted: Some(Answer::Yes),
    ..TSX
};

fn run(setup: &Setup, source: &str) -> Vec<Diagnostic> {
    run_under(setup, None, source)
}

/// [`run`] under the host render configuration `render` (`None`: the setup's output mode).
fn run_under(setup: &Setup, render: Option<&RenderConfig>, source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, setup.dialect)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let render = match (render, setup.generate.clone()) {
        (Some(render), _) => render.clone(),
        (None, Some(mode)) => RenderConfig {
            generate: Known::Known(mode),
            ..dom_render()
        },
        (None, None) => RenderConfig::UNKNOWN,
    };
    let options = AnalysisOptions {
        built_ins: &built_ins,
        universal: setup.generate == Some(OutputMode::Universal),
        host: Host {
            programs: setup.programs,
            render: &render,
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
        let resolved = case.resolve(|question| {
            // TypeScript's codes over the whole attribute: the only question the rule asks.
            let text = &source[question.span.start as usize..question.span.end as usize];
            let _ = text;
            match question.ask {
                Ask::Rejected(codes) => {
                    assert_eq!(codes.as_slice(), [2322]);
                    match setup.accepted {
                        Some(Answer::Yes) => Answer::No,
                        Some(Answer::No) => Answer::Yes,
                        _ => Answer::Unknown,
                    }
                }
                other => panic!("asked {other:?}"),
            }
        });
        diagnostics.extend(resolved.iter().cloned());
    }
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
    diagnostics
}

/// The source text of each report.
fn reported(setup: &Setup, source: &str) -> Vec<String> {
    let diagnostics = run(setup, source);
    for diagnostic in &diagnostics {
        assert!(diagnostic.suggestions.is_empty(), "a fix: {source}");
    }
    spans(source, &diagnostics)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// `source` reports exactly `expected` (source texts) under `setup`.
#[track_caller]
fn assert_reports(setup: &Setup, source: &str, expected: &[&str]) {
    assert_eq!(reported(setup, source), expected, "{source}");
}

/// Silent under every setup.
#[track_caller]
fn assert_silent(source: &str) {
    for setup in [&TSX, &TYPED] {
        assert_reports(setup, source, &[]);
    }
    if !source.contains("declare ") && !source.contains(": ") {
        assert_reports(&JSX, source, &[]);
    }
}

#[test]
fn literal_values() {
    for (source, span) in [
        (
            r#"export const A = () => <a href="javascript:void(0)">x</a>;"#,
            r#"href="javascript:void(0)""#,
        ),
        (
            r#"export const A = () => <a href="JaVaScRiPt:x">x</a>;"#,
            r#"href="JaVaScRiPt:x""#,
        ),
        (
            r#"export const A = () => <a href={" \u0001\t java\tscr\nipt:x"}>x</a>;"#,
            r#"href={" \u0001\t java\tscr\nipt:x"}"#,
        ),
        (
            r#"export const A = () => <a href="jav&#x09;ascript:x">x</a>;"#,
            r#"href="jav&#x09;ascript:x""#,
        ),
        (
            r#"export const A = () => <a href="&#106;avascript&#58;x">x</a>;"#,
            r#"href="&#106;avascript&#58;x""#,
        ),
        (
            r#"export const A = () => <a href={`javascript:x`}>x</a>;"#,
            "href={`javascript:x`}",
        ),
        (
            r#"export const A = () => <a prop:href={"\0javascript:x"}>x</a>;"#,
            r#"prop:href={"\0javascript:x"}"#,
        ),
    ] {
        for setup in [&TSX, &TYPED, &JSX] {
            assert_reports(setup, source, &[span]);
        }
    }
    // A JSX string holds no escapes; `&Tab;` and `&colon;` are not decoded; markup turns a NUL
    // into U+FFFD; near misses.
    for source in [
        r#"export const A = () => <a href=" java\tscript:x">x</a>;"#,
        r#"export const A = () => <a href="java&Tab;script:x">x</a>;"#,
        r#"export const A = () => <a href="javascript&colon;x">x</a>;"#,
        r#"export const A = () => <a href={"\0javascript:x"}>x</a>;"#,
        r#"export const A = () => <a href={`\0javascript:${1}`}>x</a>;"#,
        r#"export const A = () => <a href="javascriptx:x">x</a>;"#,
        r#"export const A = () => <a href={" javascript:x"}>x</a>;"#,
        r#"export const A = () => <a href="/javascript:x">x</a>;"#,
        r#"export const A = () => <a href={undefined}>x</a>;"#,
        r#"export const A = () => <a href>x</a>;"#,
    ] {
        assert_silent(source);
    }
}

#[test]
fn computed_values() {
    // In place (TypeScript types it `string`): reported with no type layer too.
    for (source, span) in [
        (
            r#"const S = "java"; export const A = () => <a href={`${S}script:x`}>x</a>;"#,
            "href={`${S}script:x`}",
        ),
        (
            r#"declare const code: string; export const A = () => <a href={`javascript:${code}`}>x</a>;"#,
            "href={`javascript:${code}`}",
        ),
        (
            r#"declare const code: string; export const A = () => <a href={"javascript:" + code}>x</a>;"#,
            r#"href={"javascript:" + code}"#,
        ),
        (
            r#"declare const c: boolean; export const A = () => <a href={c ? "javascript:a()" : "/"}>x</a>;"#,
            r#"href={c ? "javascript:a()" : "/"}"#,
        ),
        (
            r#"declare const p: { x: string }; export const A = () => <a href={`\0javascript:${p.x}`}>x</a>;"#,
            "href={`\\0javascript:${p.x}`}",
        ),
    ] {
        assert_reports(&TSX, source, &[span]);
        assert_reports(&TYPED, source, &[span]);
    }
    // Through a name or a type assertion: only where TypeScript is known to accept it.
    for (source, span) in [
        (
            r#"declare const code: string; const U = `javascript:${code}`; export const A = () => <a href={U}>x</a>;"#,
            "href={U}",
        ),
        (
            r#"export const A = () => <a href={"javascript:x" as string}>x</a>;"#,
            r#"href={"javascript:x" as string}"#,
        ),
        (
            r#"const U = "javascript:x"; export const A = () => <a href={U}>x</a>;"#,
            "href={U}",
        ),
        // A `let` nothing writes: the compiler folds it into the template.
        (
            r#"let s = "javascript:x"; export const A = () => <a href={s}>x</a>;"#,
            "href={s}",
        ),
        // A result leaf that is one (`c` true).
        (
            r#"declare const c: boolean; export const A = () => <a href={c && "javascript:x"}>x</a>;"#,
            r#"href={c && "javascript:x"}"#,
        ),
    ] {
        assert_reports(&TSX, source, &[]);
        assert_reports(&TYPED, source, &[span]);
    }
    // A result leaf that may be one, through `||`, `??` (a known start is never falsy, never
    // nullish: the right operand never runs).
    for (source, span) in [
        (
            r#"declare const code: string; export const A = () => <a href={`javascript:${code}` || "/safe"}>x</a>;"#,
            r#"href={`javascript:${code}` || "/safe"}"#,
        ),
        (
            r#"declare const code: string; export const A = () => <a href={("javascript:" + code) ?? "/safe"}>x</a>;"#,
            r#"href={("javascript:" + code) ?? "/safe"}"#,
        ),
    ] {
        assert_reports(&TSX, source, &[]);
        assert_reports(&TYPED, source, &[span]);
        assert_reports(
            &JSX,
            &source.replace(
                "declare const code: string; ",
                "let code = \"x\"; code = \"y\"; ",
            ),
            &[span],
        );
    }
    // Never the result (#80, opus-pr19-r2 3): a string of known non-empty start is truthy, so
    // `&&` gives its right operand; a test of known start takes the consequent.
    for source in [
        r#"declare const code: string; export const A = () => <a href={`javascript:${code}` && "/safe"}>x</a>;"#,
        r#"declare const code: string; export const A = () => <a href={("javascript:" + code) && "/safe"}>x</a>;"#,
        r#"declare const code: string; const U = `javascript:${code}`; export const A = () => <a href={U && "/safe"}>x</a>;"#,
        r#"declare const code: string; export const A = () => <a href={`javascript:${code}` ? "/safe" : "javascript:x"}>x</a>;"#,
        r#"declare const code: string; export const A = () => <a href={"/" || `javascript:${code}`}>x</a>;"#,
    ] {
        for setup in [&TSX, &TYPED] {
            assert_reports(setup, source, &[]);
        }
        assert_reports(
            &JSX,
            &source.replace(
                "declare const code: string; ",
                "let code = \"x\"; code = \"y\"; ",
            ),
            &[],
        );
    }
    // Values the constants do not know, or whose known part decides nothing.
    for source in [
        r#"declare const code: string; export const A = () => <a href={code}>x</a>;"#,
        r#"declare const code: string; export const A = () => <a href={code + "javascript:x"}>x</a>;"#,
        r#"declare const code: string; export const A = () => <a href={`java${code}script:x`}>x</a>;"#,
        r#"declare const f: () => string; export const A = () => <a href={f()}>x</a>;"#,
        r#"let s = "javascript:x"; s = "/"; export const A = () => <a href={s}>x</a>;"#,
    ] {
        for setup in [&TSX, &TYPED] {
            assert_reports(setup, source, &[]);
        }
    }
}

#[test]
fn sinks_and_namespaces() {
    assert_reports(
        &TSX,
        r#"export const A = () => <form action="javascript:x"><button formaction="javascript:y">b</button><input formaction="javascript:z" /></form>;"#,
        &[
            r#"action="javascript:x""#,
            r#"formaction="javascript:y""#,
            r#"formaction="javascript:z""#,
        ],
    );
    assert_reports(
        &TSX,
        r#"export const A = () => <div><iframe src="javascript:x" /><object data="javascript:x" /><video poster="javascript:x" /><q cite="javascript:x" /><img longdesc="javascript:x" /></div>;"#,
        &[
            r#"src="javascript:x""#,
            r#"data="javascript:x""#,
            r#"poster="javascript:x""#,
            r#"cite="javascript:x""#,
            r#"longdesc="javascript:x""#,
        ],
    );
    assert_reports(
        &TSX,
        r#"export const A = () => <div><a prop:href="javascript:x" /><button prop:formAction="javascript:x" /></div>;"#,
        &[
            r#"prop:href="javascript:x""#,
            r#"prop:formAction="javascript:x""#,
        ],
    );
    // SVG: `href` on the elements Solid's types declare it on.
    assert_reports(
        &TSX,
        r#"export const A = () => <svg><a href="javascript:x" /><use href="javascript:x" /><image href="javascript:x" /></svg>;"#,
        &[
            r#"href="javascript:x""#,
            r#"href="javascript:x""#,
            r#"href="javascript:x""#,
        ],
    );
    for source in [
        // Not a URL there.
        r#"export const A = () => <a title="javascript:x">x</a>;"#,
        r#"export const A = () => <div href="javascript:x" />;"#,
        r#"export const A = () => <x-link href="javascript:x" />;"#,
        r#"export const A = () => <svg><iframe src="javascript:x" /></svg>;"#,
        r#"export const A = () => <div><use href="javascript:x" /></div>;"#,
        r#"export const A = () => <math><a href="javascript:x" /></math>;"#,
        r#"export const A = () => <svg><a prop:href="javascript:x" /></svg>;"#,
        // No element made.
        r#"export const A = () => <div><textarea><a href="javascript:x" /></textarea></div>;"#,
        r#"export const A = () => <div><form action="/"><div><form action="javascript:x" /></div></form></div>;"#,
    ] {
        assert_silent(source);
    }
}

#[test]
fn typescript_spellings_and_duplicates() {
    // TypeScript's own errors where it checks the file; the rule's where it does not, when the
    // spelling lands in the sink (an HTML element lowercases names).
    for (source, unchecked) in [
        (
            r#"export const A = () => <a HREF="javascript:x">x</a>;"#,
            Some(r#"HREF="javascript:x""#),
        ),
        (
            r#"export const A = () => <button formAction="javascript:x">x</button>;"#,
            Some(r#"formAction="javascript:x""#),
        ),
        (
            r#"export const A = () => <a href="/" href="javascript:x">x</a>;"#,
            Some(r#"href="javascript:x""#),
        ),
        // SVG's `xlink:href` is the XLink attribute itself (#80).
        (
            r#"export const A = () => <svg><use xlink:href="javascript:x" /></svg>;"#,
            Some(r#"xlink:href="javascript:x""#),
        ),
        (
            r#"export const A = () => <div><svg><a xlink:href="javascript:x" /></svg></div>;"#,
            Some(r#"xlink:href="javascript:x""#),
        ),
        // Beside `href`, which a browser follows first; on an HTML element, no URL.
        (
            r#"export const A = () => <div><svg><a href="/" xlink:href="javascript:x" /></svg></div>;"#,
            None,
        ),
        (
            r#"export const A = () => <div><a xlink:href="javascript:x">x</a></div>;"#,
            None,
        ),
        (
            r#"export const A = () => <svg><animate href="javascript:x" /></svg>;"#,
            Some(r#"href="javascript:x""#),
        ),
        (
            r#"export const A = () => <button prop:formaction="javascript:x">x</button>;"#,
            None,
        ),
    ] {
        for setup in [&TSX, &TYPED] {
            assert_reports(setup, source, &[]);
        }
        assert_reports(&JSX, source, unchecked.as_slice());
    }
    // `// @ts-nocheck` is a file TypeScript does not check.
    assert_reports(
        &TSX,
        "// @ts-nocheck\nexport const A = () => <a HREF=\"javascript:x\">x</a>;",
        &[r#"HREF="javascript:x""#],
    );
    // The type layer rejects the attribute: silent.
    let rejected = Setup {
        accepted: Some(Answer::No),
        ..TSX
    };
    assert_reports(
        &rejected,
        r#"export const A = () => <a href="javascript:x">x</a>;"#,
        &[],
    );
}

#[test]
fn writers() {
    for source in [
        // Another writer of the sink, in either order, or a spread that may hold it.
        r#"export const A = () => <a href="javascript:x" prop:href="/">x</a>;"#,
        r#"export const A = () => <a prop:href="javascript:x" href="/">x</a>;"#,
        r#"export const A = () => <a href={(() => "/")()} prop:href="javascript:x">x</a>;"#,
        r#"declare const rest: object; export const A = () => <a href="javascript:x" {...rest}>x</a>;"#,
        r#"declare const rest: object; export const A = () => <a {...rest} href="javascript:x">x</a>;"#,
    ] {
        assert_silent(source);
    }
    // A mode that keeps it (#80): the server's markup omits `prop:` and keeps `href`, under a
    // root whose tag decides the markup's namespace; two names, no TS17001. Only where the
    // host says a server renders: the DOM sets the property before the link is inserted, so a
    // client-only project (or one whose server render is unknown) never holds the URL.
    let kept = r#"export const A = () => <div><a href="javascript:x" prop:href="/">x</a></div>;"#;
    let server = RenderConfig {
        server_render: Known::Known(true),
        ..dom_render()
    };
    for setup in [&TSX, &TYPED, &JSX] {
        assert_eq!(
            spans(kept, &run_under(setup, Some(&server), kept)),
            [r#"href="javascript:x""#],
        );
        assert_reports(setup, kept, &[]);
    }
    let no_server = RenderConfig {
        server_render: Known::Known(false),
        ..dom_render()
    };
    assert_eq!(run_under(&TSX, Some(&no_server), kept).len(), 0);
    assert_eq!(run_under(&TSX, Some(&RenderConfig::UNKNOWN), kept).len(), 0);
    // The same name twice is TS17001, whichever mode keeps which.
    assert_reports(
        &TSX,
        r#"export const A = () => <div><a href="/" href="javascript:x">x</a></div>;"#,
        &[],
    );
    assert_reports(
        &JSX,
        r#"export const A = () => <div><a href="/" href="javascript:x">x</a></div>;"#,
        &[r#"href="javascript:x""#],
    );
    // A ref runs after the attributes are written.
    assert_reports(
        &TSX,
        r#"let seen: Element; export const A = () => <a ref={(el) => (seen = el)} href="javascript:x">x</a>;"#,
        &[r#"href="javascript:x""#],
    );
}

#[test]
fn builds() {
    // Neither build renders it (sol-pr19, rereview-opus N4, rereview-sol §7).
    for source in [
        r#"import { isServer } from "@solidjs/web";
export function V() { if (isServer) return <div />; return isServer ? <a href="javascript:x" /> : <div />; }"#,
        r#"import { isServer } from "@solidjs/web";
export function V() { if (isServer === true) return <div />; return isServer ? <a href="javascript:x" /> : <div />; }"#,
        r#"import { isServer } from "@solidjs/web";
export function V() { if (isServer) { if (1 > 0) { return <div />; } } return isServer ? <a href="javascript:x" /> : <div />; }"#,
        r#"import { isServer } from "@solidjs/web";
export function V() { if (isServer) return <div />; else return <b />; return <a href="javascript:x" />; }"#,
        r#"export function V() { return <div />; return <a href="javascript:x" />; }"#,
    ] {
        assert_silent(source);
    }
    // One build renders it.
    let client = r#"import { isServer } from "@solidjs/web";
export const V = () => <div>{isServer ? <b /> : <a href="javascript:x" />}</div>;"#;
    assert_reports(&TSX, client, &[r#"href="javascript:x""#]);
    // Only the server renders it, in an element whose namespace the server's markup decides.
    let server = r#"import { isServer } from "@solidjs/web";
export const V = () => <div>{isServer ? <div><a href="javascript:x" /></div> : <b />}</div>;"#;
    assert_reports(&TSX, server, &[r#"href="javascript:x""#]);
    // ... unless the host says no server renders.
    let no_server = RenderConfig {
        server_render: Known::Known(false),
        ..dom_render()
    };
    assert_eq!(run_under(&TSX, Some(&no_server), server).len(), 0);
    assert_eq!(run_under(&TSX, Some(&no_server), client).len(), 1);
    // The server's markup of a root whose own tag does not decide its namespace: unknown.
    let root = r#"import { isServer } from "@solidjs/web";
export const V = () => <div>{isServer ? <a href="javascript:x" /> : <b />}</div>;"#;
    assert_reports(&TSX, root, &[]);
    // A condition the environment decides (not folded): may render (opus-pr19-r2 B2).
    assert_reports(
        &TSX,
        r#"export const V = () => <div>{import.meta.env.DEV ? <a href="javascript:x" /> : <b />}</div>;"#,
        &[r#"href="javascript:x""#],
    );
    // Host data read in the client (`location`, `document`): may render.
    assert_reports(
        &TSX,
        r#"export const V = () => <div>{location.pathname !== "/" ? <a href="javascript:x" /> : <b />}</div>;"#,
        &[r#"href="javascript:x""#],
    );
    // Data in a module the environment entangles (a `fetch` flowing into a value): may render.
    assert_reports(
        &TSX,
        r#"const load = () => fetch("/x");
export const V = (p: { ok: boolean }) => <div>{p.ok ? <a href="javascript:x" /> : <b />}</div>;"#,
        &[r#"href="javascript:x""#],
    );
    // Runtime data: may render.
    assert_reports(
        &TSX,
        r#"declare const c: boolean; export const V = () => <div>{c ? <a href="javascript:x" /> : <b />}</div>;"#,
        &[r#"href="javascript:x""#],
    );
    // A hydrating client adopts the server's markup.
    let hydrating = RenderConfig {
        hydratable: Known::Known(true),
        ..dom_render()
    };
    assert_eq!(
        run_under(
            &TSX,
            Some(&hydrating),
            r#"export const A = () => <div><a href="javascript:x" /></div>;"#
        )
        .len(),
        1
    );
    // ... and renders fresh wherever it is not hydrating (a client navigation, a branch shown
    // after hydration): a root whose own tag does not decide the markup's namespace is the
    // DOM template's (opus-pr19-r2 B1).
    for source in [
        r#"export const Nav = () => <a href="javascript:void(0)">x</a>;"#,
        r#"export const C = (p: { ok: boolean }) => <div>{p.ok ? <a href="javascript:void(0)">x</a> : null}</div>;"#,
    ] {
        assert_eq!(
            run_under(&TSX, Some(&hydrating), source).len(),
            1,
            "{source}"
        );
    }
}

#[test]
fn components_and_universal_elements_are_out() {
    for source in [
        r#"export function Link(props: { to: string }) { return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"export const A = () => <Foo href="javascript:x" />;"#,
    ] {
        assert_silent(source);
    }
    let universal = Setup {
        generate: Some(OutputMode::Universal),
        ..TSX
    };
    assert_reports(
        &universal,
        r#"export const A = () => <a href="javascript:x">x</a>;"#,
        &[],
    );
}

/// A prop a component of this module writes unchanged into a native URL sink (#80 item 1):
/// reported at the render site's attribute, where the value is judged and where TypeScript
/// judges it against the component's props.
#[test]
fn forwarded_by_a_component() {
    const LINK: &str = "function Link(props) { return <a href={props.to}>x</a>; }\n";
    // Reported, `.tsx` and `.jsx` alike (a `.jsx` with no import is a module: #220).
    for (site, span) in [
        (r#"<Link to="javascript:x" />"#, r#"to="javascript:x""#),
        (r#"<Link to={"javascript:x"} />"#, r#"to={"javascript:x"}"#),
        (r#"<Link to={U} />"#, "to={U}"),
        (
            r#"<Link to={`javascript:${code}`} />"#,
            "to={`javascript:${code}`}",
        ),
        (
            r#"<Link to="&#106;avascript&#58;x" />"#,
            r#"to="&#106;avascript&#58;x""#,
        ),
        // Only the site whose value is proven: a safe and an unknown one elsewhere.
        (
            r#"<><Link to="/" /><Link to={unknown()} /><Link to="javascript:x" /></>"#,
            r#"to="javascript:x""#,
        ),
        // The site's last writer of the key.
        (
            r#"<Link to="/" to="javascript:x" />"#,
            r#"to="javascript:x""#,
        ),
    ] {
        let source = format!(
            "{LINK}const U = \"javascript:x\"; let code = \"x\"; export const touch = () => {{ code = \"y\"; }};\nexport const A = () => {site};"
        );
        assert_reports(&JSX, &source, &[span]);
        // Where TypeScript may check, only where the type layer accepts the attribute, even a
        // value written in place: the component's props type judges it (TS2322), not `string`.
        assert_reports(&TSX, &source, &[]);
        let expected: &[&str] = if site.contains(r#"to="/" to="#) {
            &[]
        } else {
            &[span]
        };
        assert_reports(&TYPED, &source, expected);
    }
    for source in [
        // An arrow, a deeper element, parentheses.
        "const Link = (props) => <div><span><a href={(props.to)}>x</a></span></div>;\nexport const A = () => <Link to=\"javascript:x\" />;",
        // Read elsewhere too, each use a JSX expression container's whole value.
        "import { Show } from \"solid-js\";\nfunction Link(props) { return <div title={props.title}><Show when={props.on}>{props.to}</Show><a href={props.to}>x</a></div>; }\nexport const A = () => <Link to=\"javascript:x\" />;",
        // A key `Object.prototype` holds: the site's own property shadows it.
        "function Link(props) { return <a href={props.toString}>x</a>; }\nexport const A = () => <Link toString=\"javascript:x\" />;",
    ] {
        assert_eq!(reported(&JSX, source).len(), 1, "{source}");
    }
    // The message names the site and the sink; a form's other attributes are not read here.
    let diagnostics = run(
        &JSX,
        "function Go(props) { return <div><a href={props.to}>x</a><form action={props.to} /></div>; }\nexport const A = () => <Go to=\"javascript:x\" />;",
    );
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics[0].message,
        "A `javascript:` URL in `<Go to>`, which writes it into `<a href>`: the browser runs it as script. For security, don't use `javascript:` URLs: use an event handler instead."
    );
    let diagnostics = run(
        &JSX,
        "function Go(props) { return <div><form action={props.to} /></div>; }\nexport const A = () => <Go to=\"javascript:x\" />;",
    );
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].message.ends_with(
        "the attribute holds a URL, and this one is script. Don't use `javascript:` URLs: use a real URL."
    ));
    // TypeScript at the caller, for every value: reported only where it accepts the attribute
    // (TS2322 against the component's props). With no type layer, silent: a props type may
    // reject even a string written in place (tsc 6.0.3: TS2322 at `to`).
    let typed = "function Link(props: { to: string }) { return <a href={props.to}>x</a>; }\n";
    let rejected = Setup {
        accepted: Some(Answer::No),
        ..TSX
    };
    let source = format!("{typed}export const A = () => <Link to=\"javascript:x\" />;");
    assert_reports(&TYPED, &source, &[r#"to="javascript:x""#]);
    assert_reports(&TSX, &source, &[]);
    assert_reports(&rejected, &source, &[]);
    let narrow = "function Link(props: { to: `https://${string}` }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;";
    assert_reports(&TSX, narrow, &[]);
    assert_reports(&rejected, narrow, &[]);
    let source =
        format!("{typed}const U = \"javascript:x\";\nexport const A = () => <Link to={{U}} />;");
    assert_reports(&TYPED, &source, &["to={U}"]);
    assert_reports(&TSX, &source, &[]);
    assert_reports(&rejected, &source, &[]);
    // A sink spelling TypeScript rejects at the element is its own error where it checks.
    let source = "function Link(props) { return <a HREF={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;";
    assert_reports(&TSX, source, &[]);
    assert_reports(&JSX, source, &[r#"to="javascript:x""#]);
}

/// Where a forwarded prop is not proven to reach the sink unchanged, or the site's value is not
/// what the props object reads: silent.
#[test]
fn forwarded_but_unproven() {
    for source in [
        // The issue's reproducers: an alias, `arguments`, a method's `this`, comment-only
        // children.
        r#"function Link(props) { const p = props; p.to = "/"; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { arguments[0].to = "/"; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { const read = () => arguments[0]; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { props.init(); return <a href={props.to}>x</a>; }
export const A = () => <Link init={() => 1} to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props.children}>x</a>; }
export const A = () => <Link children="javascript:x">{/* c */}</Link>;"#,
        // Every other use of the parameter.
        r#"function Link(props) { props.to = "/"; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { delete props.to; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { props.tag`x`; return <a href={props.to}>x</a>; }
export const A = () => <Link tag={function () { this.to = "/"; }} to="javascript:x" />;"#,
        r#"function Link(props) { props.f.call(props); return <a href={props.to}>x</a>; }
export const A = () => <Link f={function () { this.to = "/"; }} to="javascript:x" />;"#,
        r#"function Link(props) { props.f?.(); return <a href={props.to}>x</a>; }
export const A = () => <Link f={function () { this.to = "/"; }} to="javascript:x" />;"#,
        r#"function Link(props) { (0, props.f)(); props["f"](); return <a href={props.to}>x</a>; }
export const A = () => <Link f={() => 1} to="javascript:x" />;"#,
        r#"function Link(props) { for (const k in props) {} return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { const f = () => props; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props.to}>{props}</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { Object.assign(props, { to: "/" }); return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { const { to, ...rest } = props; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a {...props} href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { console.log(props); return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { merge } from "solid-js";
function Link(props) { const p = merge({ to: "/" }, props); return <a href={p.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { omit } from "solid-js";
function Link(props) { const p = omit(props, "x"); return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        // Sites not all seen: exported, `<Dynamic>`, passed on, stored, called.
        r#"export function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { Dynamic } from "@solidjs/web";
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Dynamic component={Link} to="javascript:x" />;"#,
        r#"import { Dynamic } from "@solidjs/web";
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <><Link to="javascript:x" /><Dynamic component={Link} /></>;"#,
        r#"function Link(props) { return <a href={props.to}>x</a>; }
export const L = [Link];
export const A = () => <Link to="javascript:x" />;"#,
        // A site whose keys are not all known: a spread, `__proto__`, a namespaced name; a later
        // writer of the key.
        r#"const rest = { title: "t" }; function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link {...rest} to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props.to}>x</a>; }
export const A = (p) => <Link to="javascript:x" {...p} />;"#,
        r#"function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link __proto__={{ title: "t" }} to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link on:click={() => 1} to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" {...{ to: "/" }} />;"#,
        // The value changed on the way, or read elsewhere than a native URL sink.
        r#"function Link(props) { return <a href={props.to + ""}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={`${props.to}`}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const clean = (u) => u; function Link(props) { return <a href={clean(props.to)}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props?.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props["to"]}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a title={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <button onClick={() => { location.href = props.to; }}>x</button>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <Other href={props.to} />; }
function Other(props) { return <b />; }
export const A = () => <Link to="javascript:x" />;"#,
        // Two levels: the outer site passes a member read.
        r#"function Link(props) { return <a href={props.to}>x</a>; }
function Outer(props) { return <Link to={props.to} />; }
export const A = () => <Outer to="javascript:x" />;"#,
        // A value the constants do not prove.
        r#"function Link(props) { return <a href={props.to}>x</a>; }
let u = "javascript:x"; export const set = () => { u = "/"; };
export const A = () => <Link to={u} />;"#,
        // The component decides whether the sink renders (review B2): a condition, a throw, a
        // component element or a loop between its body's start and the sink, on the prop or on
        // anything else; a use of the parameter other than a container's whole value.
        r#"function Link(props) { if (/^javascript:/i.test(props.to)) return <span />; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const ok = (u) => !/^javascript:/i.test(u);
function Link(props) { return ok(props.to) ? <a href={props.to}>x</a> : <span />; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { Show } from "solid-js";
function Link(props) { return <Show when={props.to !== "javascript:x"}><a href={props.to}>x</a></Show>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { Show } from "solid-js";
function Link(props) { return <Show when={props.show}><a href={props.to}>x</a></Show>; }
export const A = () => <><Link show to="/" /><Link show={false} to="javascript:x" /></>;"#,
        r#"import { Show } from "solid-js";
function Link(props) { return <Show when={props.show}>{() => <a href={props.to}>x</a>}</Show>; }
export const A = () => <Link show={false} to="javascript:x" />;"#,
        r#"import { Switch, Match } from "solid-js";
function Link(props) { return <Switch><Match when={props.show}><a href={props.to}>x</a></Match></Switch>; }
export const A = () => <Link show={false} to="javascript:x" />;"#,
        r#"function Link(props) { if (props.hide) return null; return <a href={props.to}>x</a>; }
export const A = () => <><Link to="/" /><Link hide to="javascript:x" /></>;"#,
        r#"function Link(props) { return props.ok ? <a href={props.to}>x</a> : <span />; }
export const A = () => <Link ok={false} to="javascript:x" />;"#,
        r#"const assertSafe = (u) => { if (/^javascript:/i.test(u)) throw new Error(u); };
function Link(props) { assertSafe(props.to); return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const assertSafe = (u) => { if (/^javascript:/i.test(u)) throw new Error(u); };
function Link(props) { try { assertSafe(props.to); } catch { return null; } return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const check = (u) => { if (/^javascript:/i.test(u)) throw new Error(u); };
function Link(props) { const run = () => check(props.to); run(); return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const ok = (u) => !/^javascript:/i.test(u);
function Link(props) { const el = <a href={props.to}>x</a>; return ok(props.to) ? el : null; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const ok = (u) => !/^javascript:/i.test(u);
function Link(props) { const make = () => <a href={props.to}>x</a>; return ok(props.to) ? make() : null; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { for (const u of [props.to].filter((u) => u.startsWith("/"))) return <a href={props.to}>x</a>; return null; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { For } from "solid-js";
function Link(props) { return <For each={props.items}>{() => <a href={props.to}>x</a>}</For>; }
export const A = () => <Link items={[]} to="javascript:x" />;"#,
        r#"function Hide(props) { return <span />; }
function Link(props) { return <Hide><a href={props.to}>x</a></Hide>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const [open] = [() => false];
function Link(props) { return open() && <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props.to} onClick={() => props.to.length}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        // Unreached: an element after a folded return, a site neither build takes.
        // Unreached: an element after a folded return, a site neither build takes.
        r#"function Link(props) { if (false) { return <a href={props.to}>x</a>; } return <b />; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { isServer } from "@solidjs/web";
function Link(props) { return <div><a href={props.to}>x</a></div>; }
export const A = () => <div>{isServer && !isServer ? <Link to="javascript:x" /> : null}</div>;"#,
        // A site in a component nothing renders; a name declared twice (the later one runs).
        r#"function Link(props) { return <a href={props.to}>x</a>; }
function Dead() { return <Link to="javascript:x" />; }
export const A = () => <Link to="/" />;"#,
        r#"export function App() {
  function Link(props) { return <a href={props.to}>x</a>; }
  function Link(props) { return <b>{props.to}</b>; }
  return <Link to="javascript:x" />;
}"#,
        // Another JSX runtime.
        r#"/** @jsxImportSource react */
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        // A writer the element keeps over it.
        r#"function Link(props) { return <a href={props.to} {...props.rest}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
    ] {
        assert_silent(source);
    }
}

#[test]
fn messages() {
    let diagnostics = run(
        &TSX,
        r#"export const A = () => <div><a href="javascript:x" /><q cite="javascript:x" /><svg><use href="javascript:x" /></svg></div>;"#,
    );
    let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(
        messages,
        [
            "A `javascript:` URL in `<a href>`: the browser runs it as script. For security, don't use `javascript:` URLs: use an event handler instead.",
            "A `javascript:` URL in `<q cite>`: the attribute holds a URL, and this one is script. Don't use `javascript:` URLs: use a real URL.",
            "A `javascript:` URL in `<use href>`: the attribute holds a URL, and this one is script. Don't use `javascript:` URLs: use a real URL.",
        ]
    );
    assert!(diagnostics.iter().all(|d| d.severity == Severity::Error));
    // The element's own attributes may leave a URL that runs when followed inert (#80,
    // opus-pr19-r2 7): `srcdoc` wins over `src`, a sandbox without `allow-scripts` runs no
    // `javascript:` URL, and `formaction` runs only when the element submits a form (outside
    // one it never does), with a type that submits.
    const RUNS: &str = "the browser runs it as script. For security, don't use `javascript:` URLs: use an event handler instead.";
    const SUBMITS: &str = "the browser runs it as script when this element submits a form to it. For security, don't use `javascript:` URLs: use an event handler instead.";
    const HELD: &str = "the attribute holds a URL, and this one is script. Don't use `javascript:` URLs: use a real URL.";
    for (source, said) in [
        (r#"<iframe src="javascript:x" />"#, RUNS),
        (r#"<iframe src="javascript:x" srcdoc="<p>x</p>" />"#, HELD),
        (r#"<iframe srcdoc="" src="javascript:x" />"#, HELD),
        (
            r#"<iframe src="javascript:x" sandbox="allow-scripts" />"#,
            HELD,
        ),
        (r#"<form action="javascript:x" />"#, RUNS),
        (r#"<form method="POST" action="javascript:x" />"#, RUNS),
        (r#"<form method="dialog" action="javascript:x" />"#, HELD),
        (r#"<form method={"get"} action="javascript:x" />"#, RUNS),
        (
            r#"<button formmethod="dialog" formaction="javascript:x">b</button>"#,
            HELD,
        ),
        (
            r#"<button formmethod="get" formaction="javascript:x">b</button>"#,
            SUBMITS,
        ),
        (
            r#"<form><button formaction="javascript:x">b</button></form>"#,
            SUBMITS,
        ),
        (r#"<button formaction="javascript:x">b</button>"#, SUBMITS),
        (
            r#"<button type="submit" formaction="javascript:x">b</button>"#,
            SUBMITS,
        ),
        (
            r#"<button type="menu" formaction="javascript:x">b</button>"#,
            SUBMITS,
        ),
        (
            r#"<button type=" Button " formaction="javascript:x">b</button>"#,
            HELD,
        ),
        (
            r#"<button type="reset" formaction="javascript:x">b</button>"#,
            HELD,
        ),
        (
            r#"<input type="submit" formaction="javascript:x" />"#,
            SUBMITS,
        ),
        (
            r#"<input type="IMAGE" formaction="javascript:x" />"#,
            SUBMITS,
        ),
        (r#"<input formaction="javascript:x" />"#, HELD),
        (r#"<input type="text" formaction="javascript:x" />"#, HELD),
    ] {
        let source = format!("export const A = () => <div>{source}</div>;");
        let diagnostics = run(&TSX, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(
            diagnostics[0].message.ends_with(said),
            "{source}: {}",
            diagnostics[0].message
        );
    }
    // A `type` not written as a string: the conditional message.
    let source = r#"declare const t: "button" | "submit"; export const A = () => <div><button type={t} formaction="javascript:x">b</button></div>;"#;
    let diagnostics = run(&TSX, source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].message.ends_with(SUBMITS));
}

/// Linear in the elements, the attributes, a concatenation's operands and the `const`s a value
/// reads (the scaling kit's counter).
#[test]
fn linear() {
    assert_linear(
        "jsx-no-script-url, many URL attributes",
        128,
        |n| {
            let mut source = String::from("export const A = () => <div>");
            for index in 0..n {
                source.push_str(&format!("<a href=\"javascript:{index}\" title=\"t\" />"));
            }
            source.push_str("</div>;\n");
            source
        },
        |source| run(&TYPED, source).len(),
    );
    assert_linear(
        "jsx-no-script-url, many attributes on one element",
        128,
        |n| {
            let mut source = String::from("export const A = () => <a");
            for index in 0..n {
                source.push_str(&format!(" data-x{index}=\"x\""));
            }
            source.push_str(" href=\"javascript:x\" />;\n");
            source
        },
        |source| run(&TYPED, source).len(),
    );
    // Left-nested: below the depth gate (`MAX_PLANNED_DEPTH`) at 4n.
    assert_linear(
        "jsx-no-script-url, a long concatenation",
        32,
        |n| {
            let mut source = String::from(
                "declare const c: string;\nexport const A = () => <a href={\"javascript:\"",
            );
            for _ in 0..n {
                source.push_str(" + c");
            }
            source.push_str("} />;\n");
            source
        },
        |source| run(&TYPED, source).len(),
    );
    assert_linear(
        "jsx-no-script-url, a template of many substitutions",
        128,
        |n| {
            let mut source = String::from(
                "declare const c: string;\nexport const A = () => <a href={`javascript:",
            );
            for _ in 0..n {
                source.push_str("${c}");
            }
            source.push_str("`} />;\n");
            source
        },
        |source| run(&TYPED, source).len(),
    );
    // A prop forwarded by a component: n render sites of it, and one site passing n keys it
    // forwards (each site's writers listed once per component and key, the module walked once).
    assert_linear(
        "jsx-no-script-url, many sites of a forwarding component",
        128,
        |n| {
            let mut source = String::from(
                "function L(p) { return <a href={p.to} title={p.t} />; }\nexport const App = () => <div>",
            );
            for index in 0..n {
                source.push_str(&format!("<L to=\"javascript:{index}\" t=\"t\" />"));
            }
            source.push_str("</div>;\n");
            source
        },
        |source| run(&TYPED, source).len(),
    );
    assert_linear(
        "jsx-no-script-url, many forwarded keys at one site",
        128,
        |n| {
            let mut source = String::from("function L(p) { return <div>");
            for index in 0..n {
                source.push_str(&format!("<a href={{p.u{index}}} />"));
            }
            source.push_str("</div>; }\nexport const App = () => <L");
            for index in 0..n {
                source.push_str(&format!(" u{index}=\"javascript:{index}\""));
            }
            source.push_str(" />;\n");
            source
        },
        |source| run(&TYPED, source).len(),
    );
    assert_linear(
        "jsx-no-script-url, a chain of consts",
        128,
        |n| {
            let mut source =
                String::from("declare const c: string;\nconst s0 = `javascript:${c}`;\n");
            for index in 1..n {
                source.push_str(&format!("const s{index} = s{} + c;\n", index - 1));
            }
            source.push_str(&format!(
                "export const A = () => <a href={{s{}}} />;\n",
                n - 1
            ));
            source
        },
        |source| run(&TYPED, source).len(),
    );
}

/// eslint-plugin-solid 0.20.1's own suite for the rule (`d3e946c`, MIT): every valid case
/// silent; every invalid one reported, but the two whose attribute is a prop of a component
/// (`<Link to>`, `<Foo bar>`): nothing proves the value reaches a URL attribute (the plugin
/// reports any attribute of any element). With the type layer accepting the attribute (a
/// name's value is not one TypeScript types `string` by construction).
#[test]
fn eslint_plugin_suite() {
    const VALID: &[&str] = &[
        r#"let el = <a href="https://example.com" />"#,
        r#"let el = <Link to="https://example.com" />"#,
        r#"let el = <Foo bar="https://example.com" />"#,
        r#"const link = "https://example.com";
    let el = <a href={link} />"#,
    ];
    const INVALID: &[&str] = &[
        r#"let el = <a href="javascript:alert('hacked!')" />"#,
        r#"let el = <Link to="javascript:alert('hacked!')" />"#,
        r#"let el = <Foo bar="javascript:alert('hacked!')" />"#,
        r#"const link = "javascript:alert('hacked!')";
    let el = <a href={link} />"#,
        r#"const link = "\tj\na\tv\na\ts\nc\tr\ni\tpt:alert('hacked!')";
    let el = <a href={link} />"#,
        r#"const link = "javascrip" + "t:alert('hacked!')";
    let el = <a href={link} />"#,
    ];
    for source in VALID {
        assert_reports(&TYPED, source, &[]);
    }
    for (index, source) in INVALID.iter().enumerate() {
        let expected = if [1, 2].contains(&index) { 0 } else { 1 };
        assert_eq!(reported(&TYPED, source).len(), expected, "{source}");
    }
}

/// The implementer checklist's classes A (identity), C (builds, control flow, host options) and
/// E (TypeScript's coverage), each with probes; the runtime half of B and C is
/// `solid_equiv/tests/jsx_no_script_url.rs`.
#[test]
fn checklist_identity_builds_and_coverage() {
    const URL: &str = r#"href="javascript:x""#;
    // A1: a JSX pragma, or a redirected `@solidjs/web`: another transform may compile the JSX.
    assert_reports(
        &TSX,
        "/** @jsxImportSource preact */\nexport const A = () => <a href=\"javascript:x\">x</a>;",
        &[],
    );
    // C10a (#92): `@jsxImportSource @solidjs/web` names Solid's own runtime; another pragma
    // beside it still names another.
    assert_eq!(
        reported(
            &TSX,
            "/** @jsxImportSource @solidjs/web */\nexport const A = () => <a href=\"javascript:x\">x</a>;"
        )
        .len(),
        1
    );
    assert_reports(
        &TSX,
        "/** @jsxImportSource @solidjs/web */\n/** @jsx h */\nexport const A = () => <a href=\"javascript:x\">x</a>;",
        &[],
    );
    for alias in [
        solid_semantic::host::Alias::Text {
            find: "@solidjs/web".to_owned(),
            replacement: "./web-shim".to_owned(),
        },
        solid_semantic::host::Alias::Opaque,
    ] {
        let aliased = RenderConfig {
            aliases: Known::Known(vec![alias]),
            ..dom_render()
        };
        assert_eq!(
            run_under(
                &TSX,
                Some(&aliased),
                r#"export const A = () => <a href="javascript:x">x</a>;"#
            )
            .len(),
            0
        );
    }
    // An alias of another package changes nothing.
    let other = RenderConfig {
        aliases: Known::Known(vec![solid_semantic::host::Alias::Text {
            find: "~".to_owned(),
            replacement: "./src".to_owned(),
        }]),
        ..dom_render()
    };
    assert_eq!(
        run_under(
            &TSX,
            Some(&other),
            r#"export const A = () => <a href="javascript:x">x</a>;"#
        )
        .len(),
        1
    );
    // A2: `isServer` through a namespace (not folded: the environment's, may render), a
    // shadowing parameter (data: may render), a `const` alias (folded).
    assert_reports(
        &TSX,
        r#"import * as W from "@solidjs/web";
export const V = () => <div>{W.isServer ? <b /> : <a href="javascript:x" />}</div>;"#,
        &[URL],
    );
    assert_reports(
        &TSX,
        r#"export const V = (isServer: boolean) => <div>{isServer ? <b /> : <a href="javascript:x" />}</div>;"#,
        &[URL],
    );
    assert_reports(
        &TSX,
        r#"import { isServer } from "@solidjs/web";
const server = isServer;
export function V() { if (server) return <b />; return server ? <a href="javascript:x" /> : <b />; }"#,
        &[],
    );
    // An `isServer` of another module: not Solid's.
    assert_reports(
        &TSX,
        r#"import { isServer } from "./env";
export function V() { if (isServer) return <b />; return isServer ? <a href="javascript:x" /> : <b />; }"#,
        &[URL],
    );
    // C2: `import.meta.env`, `typeof window` on the server: the environment's, may render.
    assert_reports(
        &TSX,
        r#"export const V = () => <div>{import.meta.env.SSR ? <div><a href="javascript:x" /></div> : <b />}</div>;"#,
        &[URL],
    );
    // C3: a `switch` case that returns, a labelled jump, a loop whose body returns, a hoisted
    // function declaration after a return (reached through its hoisting), a classic script.
    assert_reports(
        &TSX,
        r#"export function V() { switch (1) { case 1: return <b />; } return <a href="javascript:x" />; }"#,
        &[],
    );
    assert_reports(
        &TSX,
        r#"export function V() { out: { break out; } return <a href="javascript:x" />; }"#,
        &[URL],
    );
    assert_reports(
        &TSX,
        r#"declare const items: number[]; export function V() { for (const _ of items) { return <b />; } return <a href="javascript:x" />; }"#,
        &[URL],
    );
    assert_reports(
        &TSX,
        r#"export function V() { return <L />; function L() { return <a href="javascript:x" />; } }"#,
        &[URL],
    );
    assert_reports(
        &TSX,
        r#"const A = () => <a href="javascript:x">x</a>;"#,
        &[URL],
    );
    // C4: `effectWrapper: false`, `hydratable: false`, a static marker.
    for render in [
        RenderConfig {
            effect_wrapper: Known::Known(false),
            ..dom_render()
        },
        RenderConfig {
            hydratable: Known::Known(false),
            ..dom_render()
        },
    ] {
        assert_eq!(
            run_under(
                &TYPED,
                Some(&render),
                "declare const code: string;\nexport const A = () => <a href={`javascript:${code}`}>x</a>;"
            )
            .len(),
            1
        );
    }
    assert_reports(
        &TSX,
        "declare const code: string;\nexport const A = () => <a href={/*@static*/ `javascript:${code}`}>x</a>;",
        &["href={/*@static*/ `javascript:${code}`}"],
    );
    // E: a JavaScript file under `// @ts-check`, or whose coverage the host does not know: a
    // spelling TypeScript may reject is left to it.
    assert_reports(
        &JSX,
        "// @ts-check\nexport const A = () => <a HREF=\"javascript:x\">x</a>;",
        &[],
    );
    let unknown_js = Setup {
        programs: TypeScope::Unknown,
        ..JSX
    };
    assert_reports(
        &unknown_js,
        r#"export const A = () => <a HREF="javascript:x">x</a>;"#,
        &[],
    );
    assert_reports(
        &unknown_js,
        r#"export const A = () => <a href="javascript:x">x</a>;"#,
        &[URL],
    );
    // A `.ts`-dialect file with `// @ts-nocheck`: unchecked.
    assert_reports(
        &TSX,
        "// @ts-nocheck\nexport const A = () => <a href=\"/\" href=\"javascript:x\">x</a>;",
        &[URL],
    );
}
