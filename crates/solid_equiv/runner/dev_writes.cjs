"use strict";
// The development build's oracle for `solid/no-write-in-pure-computation` and the Solid
// component prop table (`solid_semantic::calls::SolidComponent::reads`), FACTS2 S: runs each
// case against `solid-js` / `@solidjs/web` 2.0.4's development builds (the `browser` and
// `development` conditions), whose `setSignal` and `storeSetter` throw
// `REACTIVE_WRITE_IN_OWNED_SCOPE` in a pure owned scope; production never throws.
//
// Input (stdin): a JSON array of cases `{ key, probe }`, `probe` the compiled module (DOM,
// `dev: true`), which imports `./lib.js` (below). Output (stdout): a JSON array of
// `{ key, hits, oks, reads, trace, errors }`:
//   hits   the keys `__w(key)` logged (a write about to run), and those a module's exported
//          `__marks()` returns last (its writes marked with flags of its own),
//   oks    the keys `__ok(key)` logged (the write ran without throwing), and `__marks()`'s,
//   reads  `key@phase` for each `__r(key)` (a prop getter the table's probes read), with
//          `+tracked` when a computation observes the read (`getObserver()`),
//   trace  `key@phase|holders` for each `__t(key)` (a function that ran), `holders` the
//          functions then between their `__enter(name)` and `__leave(name)`, joined by `,`,
//   errors what threw or was logged as an error,
//   warnings the codes of the diagnostics the build warned with (`STRICT_READ_UNTRACKED`).
//
// Each case: the module renders itself (`createRoot((d) => { dispose = d; return <App />; })`,
// as the merge gates of #10 ran it: `gate-pr10.md` … `gate6-pr10.md`) or exports `App`, which is
// rendered so (phase `setup`); then `flush()` (`flush`), the module's optional `after()` and
// `flush()` (`after`), its optional `demand()` and `flush()` (`demand`: a table probe calls the
// accessor its component returned), `dispose()` and `flush()` (`dispose`), then the host's
// timers (`timers`).

const { requireFromCompiler, compilerDir } = require("./paths.cjs");

const esbuild = requireFromCompiler("esbuild");
const { JSDOM } = requireFromCompiler("jsdom");

// The foreign module: reads what it is given in its own cleanups (never in the module under
// test, which references no `onCleanup`).
const LIB = `
import { onCleanup } from "solid-js";
const resolve = (value, depth = 0) => {
  if (depth > 8) return;
  while (typeof value === "function") value = value();
  if (Array.isArray(value)) value.forEach((item) => resolve(item, depth + 1));
  else if (value && typeof value === "object" && !(value instanceof Node)) {
    resolve(value.children, depth + 1);
    resolve(value.fallback, depth + 1);
  }
};
export function Wrapper(props) {
  onCleanup(() => {
    props.before?.();
    resolve(props.children);
    resolve(props.farewell);
  });
  return null;
}
export function register(fn) { onCleanup(fn); }
export function wrap(value) { onCleanup(() => resolve(value)); return value; }
export const box = {};
export function drainBox() { onCleanup(() => resolve(box.m)); }
`;

// The probes' hooks, evaluated before the probe module (a write probe renders itself when it
// is imported).
const HOOKS = `
import { getObserver } from "solid-js";
const log = window.__log;
let phase = "setup";
const active = [];
window.__phase = (next) => { phase = next; };
window.__r = (key) => log.reads.push(key + "@" + phase + (getObserver() ? "+tracked" : ""));
window.__t = (key) => log.trace.push(key + "@" + phase + "|" + active.join(","));
window.__enter = (name) => { active.push(name); };
window.__leave = (name) => { active.splice(active.lastIndexOf(name), 1); };
`;

const ENTRY = `
import "./hooks.js";
import { createRoot, createComponent, flush } from "solid-js";
import * as probe from "./probe.js";
const log = window.__log;
const step = (name, fn) => {
  try { fn(); } catch (error) { log.errors.push(name + ": " + (error && error.message || String(error))); }
};
// A write probe renders itself (its \`App\` is a tag of its own module) and exports its
// disposer; a table probe exports \`App\`, rendered here.
window.__marks = probe.__marks;
let dispose = probe.dispose;
if (!dispose && probe.App) {
  step("render", () => { createRoot((d) => { dispose = d; return createComponent(probe.App, {}); }); });
}
window.__phase("flush");
step("flush", () => flush());
window.__phase("after");
if (probe.after) { step("after", () => probe.after()); step("flush", () => flush()); }
window.__phase("demand");
if (probe.demand) { step("demand", () => probe.demand()); step("flush", () => flush()); }
window.__phase("dispose");
step("dispose", () => dispose && dispose());
step("flush", () => flush());
window.__phase("timers");
`;

async function bundle(probe) {
  const files = { "./probe.js": probe, "./lib.js": LIB, "./hooks.js": HOOKS };
  const result = await esbuild.build({
    stdin: { contents: ENTRY, resolveDir: compilerDir, sourcefile: "entry.js", loader: "js" },
    bundle: true,
    write: false,
    format: "iife",
    platform: "browser",
    conditions: ["development"],
    target: "es2022",
    logLevel: "silent",
    define: { "process.env.NODE_ENV": '"development"' },
    plugins: [
      {
        name: "case-files",
        setup(build) {
          build.onResolve({ filter: /^\.\/(probe|lib|hooks)\.js$/ }, (args) => ({ path: args.path, namespace: "case" }));
          build.onLoad({ filter: /.*/, namespace: "case" }, (args) => ({
            contents: files[args.path],
            loader: "js",
            resolveDir: compilerDir
          }));
        }
      }
    ]
  });
  return result.outputFiles[0].text;
}

async function run(testCase) {
  const out = { key: testCase.key, hits: [], oks: [], reads: [], trace: [], errors: [], warnings: [] };
  let code;
  try {
    code = await bundle(testCase.probe);
  } catch (error) {
    out.errors.push("bundle: " + (error && error.message || String(error)));
    return out;
  }
  const dom = new JSDOM("<!doctype html><html><body></body></html>", { runScripts: "outside-only" });
  const { window } = dom;
  window.__log = out;
  window.__w = (key) => out.hits.push(key);
  window.__ok = (key) => out.oks.push(key);
  window.console.error = (...args) => out.errors.push("console.error: " + args.map(String).join(" "));
  window.console.warn = (...args) => {
    const code = /^\[([A-Z_]+)\]/.exec(String(args[0]));
    out.warnings.push(code ? code[1] : String(args[0]).slice(0, 80));
  };
  window.addEventListener("error", (event) => out.errors.push("uncaught: " + (event.message || event.error)));
  try {
    window.eval(code);
  } catch (error) {
    out.errors.push("eval: " + (error && error.message || String(error)));
  }
  // Let queued microtasks and the probe's timers settle.
  await new Promise((resolve) => setTimeout(resolve, 20));
  if (typeof window.__marks === "function") {
    try {
      const marks = window.__marks();
      out.hits.push(...marks.hits);
      out.oks.push(...marks.oks);
    } catch (error) {
      out.errors.push("marks: " + (error && error.message || String(error)));
    }
  }
  window.close();
  return out;
}

async function main() {
  let input = "";
  for await (const chunk of process.stdin) input += chunk;
  const cases = JSON.parse(input);
  const results = [];
  for (const testCase of cases) results.push(await run(testCase));
  process.stdout.write(JSON.stringify(results));
}

main().catch((error) => {
  process.stderr.write(String(error && error.stack || error));
  process.exit(1);
});
