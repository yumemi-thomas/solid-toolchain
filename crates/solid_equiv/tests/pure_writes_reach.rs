//! `solid/no-write-in-pure-computation`'s build premise (#105) against Solid 2.0.4: since the
//! rule reads the mode facts (`CheckCx::reach`, with C3's reach through the call graph and the
//! host's attested flags) instead of skipping every module that mentions `isServer`, each write
//! it reports must throw `REACTIVE_WRITE_IN_OWNED_SCOPE` in the build it is judged for, the
//! client's development build.
//!
//! Each probe module renders its own `App` under `createRoot` and flushes; each write is
//! marked `(__w_<key> = 1, setD(1), __ok_<key> = 1)` (a hit with no ok threw), flags of the
//! module that its `finally` logs as `m("w:<key>")`, `m("ok:<key>")` after one more task. A
//! marker is an assignment to a `let` the module declared first, which the rule proves
//! completes normally (a call of an outside `m` would not be: #105 review). `runner/modes.cjs`
//! runs it compiled for the DOM (`client`), DOM hydratable (`hydrate`) and SSR (`server`, Node,
//! Solid's server entries), each under the `production` and the `development` condition, with
//! `import.meta.env.SSR`, `DEV` and `PROD` replaced as Vite replaces them. The rule runs on
//! each probe under five hosts, every one a DOM compile (the client build's):
//!
//! - `cli`: no module summaries, no attested flag;
//! - `project`: module summaries that prove `modes-review-bridge.ts` re-exports `@solidjs/web`'s
//!   `isServer` (`Exported::IsServer`);
//! - `vite`: and the host attests Vite (`RenderConfig::vite_env`), `dev` unknown;
//! - `vite dev`, `vite prod`: and `dev` known.
//!
//! A write reported under any host must throw in the development build's client and
//! hydratable runs; no write throws in production (the guard is the development build's);
//! and each probe's reports under each host are the ones it declares (a silent write that
//! throws is a missed report, allowed, and declared so).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Document, Severity};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{AskImport, Build, Host, Known, OutputMode, RenderConfig};
use solid_semantic::values::Exported;

const RULE: &str = "solid/no-write-in-pure-computation";

const HEADER: &str = r#"import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createRoot, flush, Show, Errored } from "solid-js";
import { isServer } from "@solidjs/web";
import * as web from "@solidjs/web";
declare function m(name: string): void;
const [d, setD] = createSignal(0);
"#;

/// After the body: render, flush, and log the flags once one more task has run (`@MARKS@`).
const FOOTER: &str = "\ntry {\n  createRoot(() => <App />);\n  flush();\n} finally {\n  globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ });\n}\nexport {};\n";

/// The hosts, in the order of a probe's declared reports.
const HOSTS: [&str; 5] = ["cli", "project", "vite", "vite dev", "vite prod"];

/// (name, body after [`HEADER`] with `W(key)` for a marked write, the reports: `(key, hosts)`,
/// `hosts` the letters of the hosts that report it: `c` cli, `p` project, `v` vite, `d` vite
/// dev, `r` vite prod (release)).
type Probe = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

const ALL: &str = "cpvdr";

const PROBES: &[Probe] = &[
    // Controls.
    (
        "control memo",
        "const App = () => { createMemo(() => { W(a); return 1; }); return <p />; };",
        &[("a", ALL)],
    ),
    // #105: solid-start's `client-only/_component.tsx`, rendered here.
    (
        "#105 setup write beside isServer",
        "const App = () => { W(a); return <p>{isServer ? \"server\" : \"client\"}</p>; };",
        &[("a", ALL)],
    ),
    (
        "a module-level memo beside isServer",
        "const memo = createMemo(() => { W(a); return isServer; });\nconst App = () => <p />;",
        &[("a", ALL)],
    ),
    (
        "a module-level effect's compute half beside isServer",
        "createEffect(() => { W(a); return isServer; }, () => {});\nconst App = () => <p />;",
        &[("a", ALL)],
    ),
    // `isServer` branches.
    (
        "client branch",
        "const App = () => { if (!isServer) W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "server branch",
        "const App = () => { if (isServer) W(a); return <p />; };",
        &[],
    ),
    (
        "after the server's early return",
        "const App = () => { if (isServer) return <p />; W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "namespace isServer",
        "const App = () => { if (!web.isServer) W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "a module with both paths",
        "const App = () => { createMemo(() => { if (isServer) W(server); return 1; }); if (!isServer) W(client); return <p />; };",
        &[("client", ALL)],
    ),
    // `import.meta.env`, attested or not.
    (
        "!import.meta.env.SSR",
        "const App = () => { if (!import.meta.env.SSR) W(a); return <p />; };",
        &[("a", "vd")],
    ),
    (
        "import.meta.env.SSR",
        "const App = () => { if (import.meta.env.SSR) W(a); return <p />; };",
        &[],
    ),
    (
        "import.meta.env.DEV",
        "const App = () => { if (import.meta.env.DEV) W(a); return <p />; };",
        &[("a", "d")],
    ),
    (
        "import.meta.env.PROD",
        "const App = () => { if (import.meta.env.PROD) W(a); return <p />; };",
        &[],
    ),
    (
        "a site under !import.meta.env.SSR",
        "function Row() { W(a); return <i />; }\nconst App = () => <div>{import.meta.env.SSR ? null : <Row />}</div>;",
        &[("a", "vd")],
    ),
    (
        "a site under import.meta.env.SSR",
        "function Row() { W(a); return <i />; }\nconst App = () => <div>{import.meta.env.SSR ? <Row /> : null}</div>;",
        &[],
    ),
    // Helpers and components called on one side (C3 (a)).
    (
        "a component rendered on the server only",
        "function Row() { W(a); return <i />; }\nconst App = () => <div>{isServer ? <Row /> : null}</div>;",
        &[],
    ),
    (
        "a component rendered on the client only",
        "function Row() { W(a); return <i />; }\nconst App = () => <div>{isServer ? null : <Row />}</div>;",
        &[("a", ALL)],
    ),
    (
        "a helper called on the server only",
        "function serverMemo() { createMemo(() => { W(a); return 1; }); }\nconst App = () => { if (isServer) serverMemo(); return <p />; };",
        &[],
    ),
    (
        "a helper called on the client only",
        "function clientMemo() { createMemo(() => { W(a); return 1; }); }\nconst App = () => { if (!isServer) clientMemo(); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "a chain of helpers on the server only",
        "function Leaf() { W(a); return <i />; }\nfunction chain() { return <div><Leaf /></div>; }\nconst App = () => <div>{isServer ? chain() : null}</div>;",
        &[],
    ),
    // A re-exported `isServer`: proven by the project host, unproven on the command line.
    (
        "re-exported isServer, client branch",
        "import { isServer as S } from \"@TESTS@/modes-review-bridge.ts\";\nconst App = () => { if (!S) W(a); return <p />; };",
        &[("a", "pvdr")],
    ),
    (
        "re-exported isServer, server branch",
        "import { isServer as S } from \"@TESTS@/modes-review-bridge.ts\";\nconst App = () => { if (S) W(a); return <p />; };",
        &[],
    ),
    (
        "re-exported isServer, a component on the server only",
        "import { isServer as S } from \"@TESTS@/modes-review-bridge.ts\";\nfunction Row() { W(a); return <i />; }\nconst App = () => <div>{S ? <Row /> : null}</div>;",
        &[],
    ),
    // Identity: aliases, shadowing.
    (
        "an alias of isServer",
        "const S = isServer;\nconst App = () => { if (!S) W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "a local isServer from typeof window",
        "const App = () => { const isServer = typeof window === \"undefined\"; if (!isServer) W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "a local isServer shadows the import",
        "const App = () => { const isServer = d() > 5; if (!isServer) W(a); return <p />; };",
        &[],
    ),
    // Values: getters, coercion, short-circuits.
    (
        "a getter returning isServer",
        "const o = { get s() { return isServer; } };\nconst App = () => { if (!o.s) W(a); return <p />; };",
        &[],
    ),
    (
        "coercion through a built-in",
        "const App = () => { if (String(isServer) === \"false\") W(a); return <p />; };",
        &[],
    ),
    (
        "isServer || write",
        "const App = () => { isServer || W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "!!isServer && write",
        "const App = () => { !!isServer && W(a); return <p />; };",
        &[],
    ),
    // A substitution converts its value (`toString`, which may throw): not proven to complete.
    (
        "a template literal of isServer",
        "const App = () => { if (`${isServer}` === \"false\") W(a); return <p />; };",
        &[],
    ),
    // Control flow: `switch`, `try`/`finally`, labels, hoisting.
    (
        "switch on isServer, default",
        "const App = () => { switch (isServer) { case true: break; default: W(a); } return <p />; };",
        &[("a", ALL)],
    ),
    (
        "switch on isServer, the server's case",
        "const App = () => { switch (isServer) { case true: W(a); break; default: break; } return <p />; };",
        &[],
    ),
    (
        "try/finally",
        "const App = () => { try { W(a); } finally { m(\"finally\"); } return <p />; };",
        &[("a", ALL)],
    ),
    (
        "a label the client breaks",
        "const App = () => { out: { if (!isServer) break out; W(a); } return <p />; };",
        &[],
    ),
    (
        "a hoisted component",
        "const App = () => <div><Row /></div>;\nfunction Row() { if (!isServer) W(a); return <i />; }",
        &[("a", ALL)],
    ),
    // Runtime data: the facts do not decide it (missed reports).
    (
        "a data condition",
        "const App = () => { if (d() === 0) W(a); return <p />; };",
        &[],
    ),
    (
        "Show's children",
        "function Row() { W(a); return <i />; }\nconst App = () => <div><Show when={d() === 0}><Row /></Show></div>;",
        &[],
    ),
    // #105 review: `Run::Runs` claims nothing of a call before the write. A call that may
    // complete abruptly in the client build (anything not proven to complete normally) hides
    // the write, and so does a site after it.
    (
        "a server-only assertion before the write",
        "function assertServer() { if (!isServer) throw new Error(\"server only\"); }\nconst App = () => { assertServer(); W(a); return <p />; };",
        &[],
    ),
    (
        "invariant(isServer) before the write",
        "function invariant(cond, msg) { if (!cond) throw new Error(msg); }\nconst App = () => { invariant(isServer, \"server only\"); W(a); return <p />; };",
        &[],
    ),
    (
        "a server-only assertion before the site",
        "function assertServer() { if (!isServer) throw new Error(\"server only\"); }\nfunction Row() { W(a); return <i />; }\nconst App = () => { assertServer(); return <div><Row /></div>; };",
        &[],
    ),
    (
        "a server-only assertion in the memo",
        "function assertServer() { if (!isServer) throw new Error(\"server only\"); }\nconst App = () => { createMemo(() => { assertServer(); W(a); return 1; }); return <p />; };",
        &[],
    ),
    (
        "a helper that always throws",
        "function fail() { throw new Error(\"x\"); }\nconst App = () => { fail(); W(a); return <p />; };",
        &[],
    ),
    (
        "a client-only assertion before the write",
        "function assertClient() { if (isServer) throw new Error(\"client only\"); }\nconst App = () => { assertClient(); W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "a helper proven to return",
        "function noop(x) { const y = x; return y; }\nconst App = () => { noop(1); W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "a memo before the write",
        "const App = () => { createMemo(() => 1); W(a); return <p />; };",
        &[("a", ALL)],
    ),
    // Creation: Solid 2.0.4 catches what a memo's or an effect's compute function throws
    // there, so the call returns and the write after it runs (and throws); a render effect lets
    // it through.
    (
        "a server-only assertion in an earlier memo",
        "function assertServer() { if (!isServer) throw new Error(\"server only\"); }\nconst App = () => { createMemo(() => { assertServer(); return 1; }); W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "a memo that throws before the write",
        "const App = () => { createMemo(() => { throw new Error(\"x\"); }); W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "an effect whose compute throws before the write",
        "const App = () => { createEffect(() => { throw new Error(\"x\"); }, () => {}); W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "a memo that throws under Errored, before the write",
        "const Body = () => { createMemo(() => { throw new Error(\"x\"); }); W(a); return <i />; };\nconst App = () => <div><Errored fallback={() => null}><Body /></Errored></div>;",
        &[],
    ),
    (
        "a render effect that throws before the write",
        "const App = () => { createRenderEffect(() => { throw new Error(\"x\"); }, () => {}); W(a); return <p />; };",
        &[],
    ),
    (
        "a server-only assertion in a hoisted local function",
        "const App = () => { f(); W(a); return <p />; function f() { if (!isServer) throw 0; } };",
        &[],
    ),
    (
        "an earlier return the client takes (Vite unattested)",
        "const App = () => { if (!import.meta.env.SSR) return <p />; W(a); return <p />; };",
        &[],
    ),
    (
        "a getter before the write",
        "const o = { get x() { if (!isServer) throw 0; return 1; } };\nconst App = () => { o.x; W(a); return <p />; };",
        &[],
    ),
    (
        "valueOf before the write",
        "const v = { valueOf() { if (!isServer) throw 0; return 1; } };\nconst App = () => { const n = v + 1; W(a); return <p />; };",
        &[],
    ),
    (
        "process.env before the write",
        "const App = () => { const k = process.env.KEY; W(a); return <p />; };",
        &[],
    ),
    (
        "a const read in its temporal dead zone",
        "createMemo(() => { if (!S3) W(a); return 1; });\nconst S3 = isServer;\nconst App = () => <p />;",
        &[],
    ),
    (
        "an earlier write in the scope",
        "const App = () => { W(a); W(b); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "a write in try, after a call that may throw",
        "function assertServer() { if (!isServer) throw new Error(\"server only\"); }\nconst App = () => { try { assertServer(); W(a); } finally { } return <p />; };",
        &[],
    ),
    (
        "a write after a caught throw",
        "function assertServer() { if (!isServer) throw new Error(\"server only\"); }\nconst App = () => { try { assertServer(); } catch { } W(a); return <p />; };",
        &[],
    ),
    (
        "a write in a catch clause",
        "const App = () => { try { } catch { W(a); } return <p />; };",
        &[],
    ),
    (
        "a loop that runs zero times",
        "const App = () => { for (const x of []) W(a); return <p />; };",
        &[],
    ),
    (
        "a loop before the write",
        "const App = () => { for (;;) { break; } W(a); return <p />; };",
        &[],
    ),
    (
        "a callback nothing calls",
        "const App = () => { [].forEach(() => { createMemo(() => { W(a); return 1; }); }); return <p />; };",
        &[],
    ),
    (
        "a callback another module may never call",
        "const App = () => { setTimeout(() => { createMemo(() => { W(a); return 1; }); }, 0); return <p />; };",
        &[],
    ),
    (
        "a scope created after an await",
        "async function load() { await 0; createMemo(() => { W(a); return 1; }); }\nconst App = () => { load(); return <p />; };",
        &[],
    ),
    (
        "a write after try/finally whose try returns on the client",
        "const App = () => { try { if (!isServer) return <p />; } finally { } W(a); return <p />; };",
        &[],
    ),
    (
        "a write after try/finally whose try returns on the server",
        "const App = () => { try { if (isServer) return <p />; } finally { } W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "a component tag read in its temporal dead zone",
        "const Box = () => <div><Late2 /></div>;\ntry { createRoot(() => <Box />); } catch {}\nconst Late2 = () => { W(a); return <i />; };\nconst App = () => <p />;",
        &[],
    ),
    (
        "a hoisted component reading a tag in its temporal dead zone",
        "function Box() { return <div><Late2 /></div>; }\ntry { createRoot(() => <Box />); } catch {}\nconst Late2 = () => { W(a); return <i />; };\nconst App = () => <p />;",
        &[],
    ),
    (
        "a memo in a component whose tag is read in its temporal dead zone",
        "const Box = () => <div><Late2 /></div>;\ntry { createRoot(() => <Box />); } catch {}\nconst Late2 = () => { createMemo(() => { W(a); return 1; }); return <i />; };\nconst App = () => <p />;",
        &[],
    ),
    (
        "a local tag read in its temporal dead zone",
        "const App = () => { const v = <Late />; const Late = () => { W(a); return <i />; }; return v; };",
        &[],
    ),
    (
        "a tag declared before the site",
        "const Early = () => { W(a); return <i />; };\nconst Box = () => <div><Early /></div>;\nconst App = () => <Box />;",
        &[("a", ALL)],
    ),
    (
        "createStore(null) before the write",
        "const App = () => { createStore(null); W(a); return <p />; };",
        &[],
    ),
    (
        "createStore of a string before the write",
        "const App = () => { createStore(\"s\"); W(a); return <p />; };",
        &[],
    ),
    (
        "createStore(true) before the write",
        "const App = () => { createStore(true); W(a); return <p />; };",
        &[],
    ),
    (
        "createStore(5) before the write",
        "const App = () => { createStore(5); W(a); return <p />; };",
        &[],
    ),
    (
        "createStore of object and array literals before the write",
        "const App = () => { createStore({ a: null }); createStore([]); W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "createStore options whose __proto__ installs a throwing getter",
        "const App = () => { createStore({}, { __proto__: { get shallow() { throw new Error(\"shallow option\"); } } }); W(a); return <p />; };",
        &[],
    ),
    (
        "createStore options with __proto__: null",
        "const App = () => { createStore({}, { __proto__: null }); W(a); return <p />; };",
        &[],
    ),
    (
        "createStore options spreading an unknown object",
        "const opts = globalThis.__opts || {};\nconst App = () => { createStore({}, { ...opts }); W(a); return <p />; };",
        &[],
    ),
    (
        "createStore options with an own throwing getter",
        "const App = () => { createStore({}, { get shallow() { throw new Error(\"shallow option\"); } }); W(a); return <p />; };",
        &[],
    ),
    (
        "createStore with plain options before the write",
        "const App = () => { createStore({ a: 1 }, { name: \"s\" }); W(a); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "a default reading a later parameter",
        "const App = () => { createMemo(function (p = q, q) { W(a); return 1; }); return <p />; };",
        &[],
    ),
    (
        "a default reading a later parameter through an IIFE",
        "const App = () => { createMemo((p = (() => q)(), q) => { W(a); return 1; }); return <p />; };",
        &[],
    ),
    (
        "a default calling a function of the body",
        "const App = () => { createMemo(function (p = g()) { W(a); return 1; function g() { return 1; } }); return <p />; };",
        &[],
    ),
    (
        "a default reading an earlier parameter",
        "const App = () => { createMemo((p, q = p) => { W(a); return 1; }); return <p />; };",
        &[("a", ALL)],
    ),
    (
        "window before the write (a worker lacks it: a missed report here)",
        "const App = () => { window; W(a); return <p />; };",
        &[],
    ),
    (
        "typeof of a binding in its temporal dead zone",
        "const Probe = () => { typeof late; W(a); return <p />; };\ntry { createRoot(() => <Probe />); } catch {}\nconst late = 1;\nconst App = () => <p />;",
        &[],
    ),
    (
        "new of a class in its temporal dead zone",
        "const Probe = () => { new Late(); W(a); return <p />; };\ntry { createRoot(() => <Probe />); } catch {}\nclass Late {}\nconst App = () => <p />;",
        &[],
    ),
    (
        "a default-exported class read before its declaration",
        "const Probe = () => { Late; W(a); return <p />; };\ntry { createRoot(() => <Probe />); } catch {}\nexport default class Late {}\nconst App = () => <p />;",
        &[],
    ),
    (
        "a component's spread of a binding in its temporal dead zone",
        "function Row() { W(a); return <i />; }\nconst Probe = () => <div><Row {...late} /></div>;\ntry { createRoot(() => <Probe />); } catch {}\nconst late = {};\nconst App = () => <p />;",
        &[],
    ),
    (
        "a generator's body, called",
        "function* rows() { createMemo(() => { W(a); return 1; }); yield 1; }\nconst App = () => { rows(); return <p />; };",
        &[],
    ),
    (
        "an async function's body up to its first await (it runs: a missed report)",
        "async function load() { createMemo(() => { W(a); return 1; }); await 0; }\nconst App = () => { load(); return <p />; };",
        &[],
    ),
    (
        "a component before a sibling whose ref throws (the compiled order is the source's)",
        "const Row = () => { createMemo(() => { W(a); return 1; }); return null; };\nconst boom = () => { throw new Error(\"ref\"); };\nconst App = () => <div><Row /><span ref={boom} /></div>;",
        &[("a", ALL)],
    ),
    (
        "a component after a sibling whose ref throws",
        "const Row = () => { createMemo(() => { W(a); return 1; }); return null; };\nconst boom = () => { throw new Error(\"ref\"); };\nconst App = () => <div><span ref={boom} /><Row /></div>;",
        &[],
    ),
];

/// The probe's module: [`HEADER`], the body with each `W(key)` marked, [`FOOTER`].
fn module(body: &str) -> String {
    let tests = concat!(env!("CARGO_MANIFEST_DIR"), "/tests");
    let mut body = body.replace("@TESTS@", tests);
    let mut keys: Vec<String> = Vec::new();
    while let Some(at) = body.find("W(") {
        let end = body[at..].find(')').unwrap() + at;
        let key = body[at + 2..end].to_owned();
        let write = format!("(__w_{key} = 1, setD(1), __ok_{key} = 1)");
        body.replace_range(at..=end, &write);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let flags: String = keys
        .iter()
        .map(|key| format!("let __w_{key} = 0, __ok_{key} = 0;\n"))
        .collect();
    let marks: String = keys
        .iter()
        .map(|key| format!("if (__w_{key}) m(\"w:{key}\"); if (__ok_{key}) m(\"ok:{key}\"); "))
        .collect();
    format!("{HEADER}{flags}{body}{}", FOOTER.replace("@MARKS@", &marks))
}

/// The host `index` of [`HOSTS`]: a DOM compile's render configuration (the client build).
fn render(index: usize) -> RenderConfig {
    let base = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        build: Ok(Build::Client),
        server_directive: Known::Known(Some("use server".to_owned())),
        effect_wrapper: Known::Known(true),
        ..RenderConfig::UNKNOWN
    };
    match index {
        0 | 1 => base,
        2 => RenderConfig {
            vite_env: Known::Known(true),
            ..base
        },
        3 => RenderConfig {
            vite_env: Known::Known(true),
            dev: Known::Known(true),
            ..base
        },
        _ => RenderConfig {
            vite_env: Known::Known(true),
            dev: Known::Known(false),
            ..base
        },
    }
}

/// The keys the rule reports on `source` under the host `index`.
fn reported(source: &str, index: usize) -> Vec<String> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let render = render(index);
    let bridge = |specifier: &str, name: &str| {
        (specifier.ends_with("/modes-review-bridge.ts") && name == "isServer")
            .then_some(Exported::IsServer)
    };
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            ask_import: (index > 0).then_some(AskImport(&bridge)),
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("the rule");
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    diagnostics
        .iter()
        .map(|diagnostic| {
            let before = &source[..diagnostic.span.start as usize];
            let at = before.rfind("(__w_").expect("a marked write") + 5;
            let end = source[at..].find(' ').expect("a key") + at;
            source[at..end].to_owned()
        })
        .collect()
}

/// The environments: the package condition and `NODE_ENV`, and this compiler's `dev` with it.
const ENVIRONMENTS: [(&str, &str); 2] = [("production", "ours"), ("development", "ours+dev=true")];

/// One build's run: the marks, and the errors it recorded.
#[derive(Debug, Default)]
struct Ran {
    client: Vec<String>,
    hydrate: Vec<String>,
    server: Vec<String>,
    errors: Vec<String>,
}

/// Each probe in each environment, in order (a probe's runs are adjacent).
fn run(sources: &[(String, String)]) -> Vec<Ran> {
    let mut input: Vec<serde_json::Value> = Vec::new();
    for (key, source) in sources {
        for (env, side) in ENVIRONMENTS {
            let backend = Backend::parse(side).unwrap();
            let compile = |mode: Mode| match backend.compile(key, "probe.tsx", source, mode) {
                Ok(code) => code,
                Err(error) => panic!("{key}: compile: {error}"),
            };
            input.push(serde_json::json!({
                "key": key,
                "env": env,
                "vite": true,
                "client": compile(Mode::Dom),
                "hydrate": compile(Mode::DomHydratable),
                "server": compile(Mode::Ssr),
            }));
        }
    }
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("modes.cjs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(serde_json::to_string(&input).unwrap().as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let results: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let strings = |value: &serde_json::Value, field: &str| -> Vec<String> {
        value[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item.as_str().unwrap().to_owned())
            .collect()
    };
    results
        .iter()
        .map(|result| Ran {
            client: strings(result, "client"),
            hydrate: strings(result, "hydrate"),
            server: strings(result, "server"),
            errors: strings(result, "errors"),
        })
        .collect()
}

/// What a write did in one run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Did {
    /// Never reached.
    Skipped,
    /// Ran without a throw.
    Ran,
    /// Threw.
    Threw,
}

fn did(marks: &[String], key: &str) -> Did {
    let hit = marks.iter().any(|mark| *mark == format!("w:{key}"));
    let ok = marks.iter().any(|mark| *mark == format!("ok:{key}"));
    match (hit, ok) {
        (false, _) => Did::Skipped,
        (true, true) => Did::Ran,
        (true, false) => Did::Threw,
    }
}

fn short(did: Did) -> &'static str {
    match did {
        Did::Skipped => "-",
        Did::Ran => "ran",
        Did::Threw => "THREW",
    }
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_writes_throw_in_the_client_development_build() {
    let sources: Vec<(String, String)> = PROBES
        .iter()
        .map(|(name, body, _)| ((*name).to_owned(), module(body)))
        .collect();
    let ran = run(&sources);
    let mut failures = Vec::new();
    let mut table = Vec::new();
    let (mut reports, mut missed) = (0usize, 0usize);
    for (index, ((name, body, declared), (_, source))) in PROBES.iter().zip(&sources).enumerate() {
        let runs = &ran[index * ENVIRONMENTS.len()..(index + 1) * ENVIRONMENTS.len()];
        let [production, development] = runs else {
            unreachable!()
        };
        for run in runs {
            // A throw is the oracle's answer; a probe that does not build is the probe's bug.
            if run
                .errors
                .iter()
                .any(|error| error.starts_with("bundle") || error.contains("compile:"))
            {
                failures.push(format!("{name}: {:?}", run.errors));
            }
        }
        let found: Vec<Vec<String>> = (0..HOSTS.len())
            .map(|host| reported(source, host))
            .collect();
        let mut keys: Vec<&str> = Vec::new();
        let mut rest = *body;
        while let Some(at) = rest.find("W(") {
            let end = rest[at..].find(')').unwrap() + at;
            keys.push(&rest[at + 2..end]);
            rest = &rest[end..];
        }
        for key in keys {
            let hosts: String = (0..HOSTS.len())
                .filter(|&host| found[host].iter().any(|found| found == key))
                .map(|host| ALL.as_bytes()[host] as char)
                .collect();
            let expected = declared
                .iter()
                .find(|(declared, _)| *declared == key)
                .map_or("", |(_, hosts)| *hosts);
            if hosts != expected {
                failures.push(format!(
                    "{name} `{key}`: reported under `{hosts}`, declared `{expected}`"
                ));
            }
            let builds = |run: &Ran| {
                [
                    did(&run.client, key),
                    did(&run.hydrate, key),
                    did(&run.server, key),
                ]
            };
            let [dev_client, dev_hydrate, dev_server] = builds(development);
            let [prod_client, prod_hydrate, prod_server] = builds(production);
            if !hosts.is_empty() {
                reports += 1;
                if dev_client != Did::Threw || dev_hydrate != Did::Threw {
                    failures.push(format!(
                        "{name} `{key}`: reported under `{hosts}`, but the development build's client {dev_client:?}, hydratable {dev_hydrate:?} ({:?})",
                        development.errors
                    ));
                }
            } else if dev_client == Did::Threw {
                missed += 1;
            }
            if [prod_client, prod_hydrate, prod_server].contains(&Did::Threw) {
                failures.push(format!(
                    "{name} `{key}`: production threw: {:?}",
                    production.errors
                ));
            }
            table.push(format!(
                "{name} `{key}` | {} | dev client {} hydrate {} server {} | prod client {} hydrate {} server {}",
                if hosts.is_empty() { "silent" } else { &hosts },
                short(dev_client),
                short(dev_hydrate),
                short(dev_server),
                short(prod_client),
                short(prod_hydrate),
                short(prod_server),
            ));
        }
    }
    eprintln!("{}", table.join("\n"));
    eprintln!(
        "pure writes by build: {reports} reported writes threw in the client development build; {missed} silent writes threw there (missed reports, allowed)"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(reports >= 33, "{reports} reports");
}
