"use strict";
// The runtime's oracle for the mode facts (`solid_semantic::modes`, FACTS.md M): which marked
// nodes run in the client build and in the server build of Solid 2.0.4.
//
// Input (stdin): a JSON array of cases `{ key, env, client, hydrate, server }`, each the probe
// compiled by this compiler: `client` in DOM mode, `hydrate` in DOM mode with `hydratable`,
// `server` in SSR mode; `env` is `production` or `development`, the package condition and
// `NODE_ENV` the three are bundled under (Solid's `dev.js` entries and its development checks
// in the latter); with `vite: true`, `import.meta.env.SSR`, `DEV` and `PROD` are replaced as
// Vite replaces them (`SSR` true in the server build only, `DEV` in development). Output
// (stdout): a JSON array of `{ key, env, client, hydrate, server, errors }`, each build's list
// the names `m(name)` logged, in order.
//
// A probe that goes on after its module's evaluation (an `await`, a timer) sets
// `globalThis.done` to a promise: the marks are read once it settles and one more task has run.
// The built-ins a probe may replace (the facts fold through them) are put back after each run
// of the server build, which shares this process's realm.
//
// The client builds are bundled for the browser (`@solidjs/web`'s `browser` entry: `isServer`
// false) and run in a fresh jsdom window (`window` and `document` defined); the server build is
// bundled for Node (its `node` entry, `server.js`: `isServer` true) and run in this process, where
// neither `window` nor `document` exists. A probe flushes its own effects (it imports `flush`
// from `solid-js`) so a native element's holes run before the marks are read.

const { requireFromCompiler, compilerDir } = require("./paths.cjs");

const esbuild = requireFromCompiler("esbuild");
const { JSDOM } = requireFromCompiler("jsdom");

async function bundle(code, platform, env, vite) {
  const result = await esbuild.build({
    stdin: { contents: code, resolveDir: compilerDir, sourcefile: "probe.ts", loader: "ts" },
    bundle: true,
    write: false,
    format: platform === "node" ? "cjs" : "iife",
    platform,
    target: "es2022",
    logLevel: "silent",
    // A probe may import a module outside the package (the review matrix's helpers).
    nodePaths: [require("path").join(compilerDir, "node_modules")],
    conditions: env === "development" ? ["development"] : [],
    define: {
      "process.env.NODE_ENV": JSON.stringify(env),
      ...(vite
        ? {
            "import.meta.env.SSR": String(platform === "node"),
            "import.meta.env.DEV": String(env === "development"),
            "import.meta.env.PROD": String(env !== "development")
          }
        : {})
    }
  });
  return result.outputFiles[0].text;
}

async function runClient(code, errors, label) {
  const marks = [];
  const dom = new JSDOM("<!doctype html><html><body></body></html>", { runScripts: "outside-only" });
  const { window } = dom;
  window.m = (name) => marks.push(name);
  window.console.error = (...args) => errors.push(label + " console.error: " + args.map(String).join(" "));
  window.addEventListener("error", (event) => errors.push(label + " uncaught: " + (event.message || event.error)));
  try {
    window.eval(code);
  } catch (error) {
    errors.push(label + " eval: " + (error && error.message || String(error)));
  }
  await settled(window, errors, label);
  window.close();
  return marks;
}

// Waits for the probe's own completion (`done`, when it set one) and one more task.
async function settled(scope, errors, label) {
  try {
    await scope.done;
  } catch (error) {
    errors.push(label + " done: " + (error && error.message || String(error)));
  }
  await new Promise((resolve) => setTimeout(resolve, 0));
}

// The built-ins the constants fold through (`solid_semantic::values`).
const BUILTINS = [
  [globalThis, "String"],
  [globalThis, "Boolean"],
  [String.prototype, "trim"],
  [Array.prototype, "join"],
  [Array.prototype, "filter"],
  [Array.prototype, "toString"]
];

async function runServer(code, errors) {
  const marks = [];
  const saved = BUILTINS.map(([object, name]) => Object.getOwnPropertyDescriptor(object, name));
  const restore = () => BUILTINS.forEach(([object, name], index) => Object.defineProperty(object, name, saved[index]));
  globalThis.m = (name) => marks.push(name);
  try {
    const module = { exports: {} };
    new Function("require", "module", "exports", code)(require, module, module.exports);
  } catch (error) {
    restore();
    errors.push("server eval: " + (error && error.message || String(error)));
  }
  restore();
  await settled(globalThis, errors, "server");
  restore();
  delete globalThis.done;
  delete globalThis.m;
  return marks;
}

async function run(testCase) {
  const env = testCase.env || "production";
  const out = { key: testCase.key, env, client: [], hydrate: [], server: [], errors: [] };
  try {
    const vite = Boolean(testCase.vite);
    out.client = await runClient(await bundle(testCase.client, "browser", env, vite), out.errors, "client");
    out.hydrate = await runClient(await bundle(testCase.hydrate, "browser", env, vite), out.errors, "hydrate");
    out.server = await runServer(await bundle(testCase.server, "node", env, vite), out.errors);
  } catch (error) {
    out.errors.push("bundle: " + (error && error.message || String(error)));
  }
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
