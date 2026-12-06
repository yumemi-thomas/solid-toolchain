"use strict";
// A solid-equiv worker: reads one case per stdin line (JSON, from crates/solid_equiv/src/lib.rs),
// runs both sides through every scenario, and writes one JSON result line.
//
// Scenarios for a module case (each side's outputs of the same input):
//   client     `dom` output: render the roots, settle, tick 1, click everything, tick 2, dispose
//   ssr        `ssr` output: renderToString of the roots, then disposal
//   ssr-hydratable   `ssr` + `hydratable` output: the HTML hydration starts from
//   hydrate A/A, B/B, A→B, B→A   `dom` + `hydratable` output of the second side hydrating the
//              first side's HTML, then the client steps; each compared with A/A
// A spec case (Solid's runtime specs) runs its tests once per side in the spec's mode.

const readline = require("readline");
const { requireFromCompiler } = require("./paths.cjs");
const { Run } = require("./run.cjs");
const { compare: compareLogs } = require("./compare.cjs");
const { prepare } = require("./runtime.cjs");

const { JSDOM, VirtualConsole } = requireFromCompiler("jsdom");
const dom = new JSDOM("<!doctype html><html><head></head><body></body></html>", {
  url: "http://localhost/",
  pretendToBeVisual: true,
  virtualConsole: new VirtualConsole()
});
// The window's globals, as vitest's jsdom environment installs them: the runtime and the
// compiled modules read `Node`, `HTMLElement`, `Event`, `window`, … as globals.
for (const key of Object.getOwnPropertyNames(dom.window)) {
  if (key in globalThis || key.startsWith("_")) continue;
  try {
    globalThis[key] = dom.window[key];
  } catch {}
}
globalThis.window = dom.window;
// Node's own (experimental) Web Storage would warn once per process and persist nothing useful;
// the window's is per origin and cleared before every run (run.cjs).
for (const key of ["localStorage", "sessionStorage"]) {
  Object.defineProperty(globalThis, key, { value: dom.window[key], configurable: true, writable: true });
}
// The fix check's `firstRenderDom` restore (run.cjs, `restoreUpdates`) calls the DOM's own
// methods, taken before any module runs (a module may wrap them), and knows whether the run's
// code made a `MutationObserver` of its own (a restore would run its callback): the window's
// constructor counts them; the harness uses the native one.
{
  const window = dom.window;
  const data = Object.getOwnPropertyDescriptor(window.CharacterData.prototype, "data");
  const NativeObserver = window.MutationObserver;
  class CountedObserver extends NativeObserver {
    constructor(callback) {
      super(callback);
      CountedObserver.made = true;
    }
  }
  CountedObserver.made = false;
  try {
    window.MutationObserver = CountedObserver;
  } catch {}
  Object.defineProperty(window, "__harnessDom", {
    value: Object.freeze({
      Observer: NativeObserver,
      Counted: CountedObserver,
      setAttributeNS: window.Element.prototype.setAttributeNS,
      removeAttributeNS: window.Element.prototype.removeAttributeNS,
      getAttribute: window.Element.prototype.getAttribute,
      hasAttribute: window.Element.prototype.hasAttribute,
      localName: Object.getOwnPropertyDescriptor(window.Element.prototype, "localName").get,
      parentNode: Object.getOwnPropertyDescriptor(window.Node.prototype, "parentNode").get,
      nodeType: Object.getOwnPropertyDescriptor(window.Node.prototype, "nodeType").get,
      setData: data.set,
    }),
  });
}
for (const key of ["Node", "Element", "HTMLElement", "SVGElement", "Event", "MouseEvent", "KeyboardEvent", "CustomEvent", "DocumentFragment", "Text", "Comment", "MutationObserver", "navigator", "location", "history", "getComputedStyle"]) {
  try {
    globalThis[key] = dom.window[key];
  } catch {}
}

function graph(caseData, side, mode) {
  const modules = {};
  for (const [id, record] of Object.entries(caseData.modules)) {
    const output = record[side][mode];
    modules[id] = {
      filename: record.filename,
      imports: record.imports,
      free: record.free,
      tops: id === caseData.entry ? record.tops : [],
      code: output.code,
      error: output.error
    };
  }
  return { entry: caseData.entry, roots: caseData.roots, modules };
}

const MODES = ["dom", "domH", "ssr", "ssrH"];

async function runCase(caseData) {
  const started = process.hrtime.bigint();
  // `fixCheck` (a lint fix's check, `FixRun` in src/lib.rs): side B is side A's source with a
  // fix applied; `firstRender` stops each run after its first render.
  const fixCheck = caseData.fixCheck ?? null;
  const options = { normalizeKeys: !!caseData.normalizeKeys, fixCheck };
  const differences = [];
  const notes = [];
  let runs = 0;
  const logs = caseData.dump ? {} : null;
  const window = dom.window;
  const run = async (side, mode, env, scenario, arg, extra = null) => {
    runs++;
    if (process.env.SOLID_EQUIV_TRACE) process.stderr.write(`solid-equiv trace: ${caseData.key} ${scenario} ${side}:${mode}\n`);
    const r = new Run({ graph: graph(caseData, side, mode), env, window, options: { ...options, side, ...extra } });
    const entries = await r[scenario](arg);
    if (logs) logs[`${scenario} ${side}:${mode}${arg !== undefined ? " (html given)" : ""} #${runs}`] = entries;
    return { entries, html: r.html };
  };
  const compare = (a, b) =>
    compareLogs(a, b, { callsAsSet: !!fixCheck, callsOrdered: !!fixCheck?.callsOrdered, readsOnce: !!fixCheck?.readsOnce });
  const add = (scenario, found) => {
    for (const difference of found) differences.push({ scenario, ...difference });
  };
  // A fix check compares a scenario only where the original renders it: an error the original
  // logs before its first observation of the render (`first`: the mount's DOM, the server's
  // HTML, the hydrated DOM) makes that scenario two errors' comparison, left out (a note). An
  // error after it (an update, a disposal) is compared as any observation is.
  let compared = 0;
  const firstRenderFails = (entries, first) => {
    const error = entries.findIndex(e => e.startsWith("error "));
    if (error < 0) return false;
    const shown = entries.findIndex(e => e.startsWith(first));
    return shown < 0 || error < shown;
  };
  const addFix = (scenario, a, b, first) => {
    if (fixCheck && firstRenderFails(a.entries, first)) {
      notes.push(`${scenario}: the original fails on its first render (not compared)`);
      return;
    }
    compared++;
    add(scenario, compare(a.entries, b.entries));
  };

  // Compile outcomes: a mode where one side failed to compile and the other did not.
  const failed = { a: {}, b: {} };
  for (const mode of MODES) {
    for (const side of ["a", "b"]) {
      failed[side][mode] = Object.values(caseData.modules).some(record => record[side][mode]?.error != null);
    }
    if (failed.a[mode] !== failed.b[mode]) {
      const entry = caseData.modules[caseData.entry];
      add(`compile ${mode}`, [
        { category: "compile", index: 0, a: entry.a[mode].error ?? "(compiled)", b: entry.b[mode].error ?? "(compiled)" }
      ]);
    } else if (failed.a[mode]) {
      notes.push(`${mode}: both sides fail to compile`);
    }
  }
  const usable = mode => !failed.a[mode] && !failed.b[mode];
  // What side A's runs exercised, for the report's coverage table.
  const stats = {};
  const count = (entries, prefix) => entries.filter(e => e.startsWith(prefix)).length;

  if (caseData.kind === "spec") {
    const mode = caseData.specMode;
    if (usable(mode)) {
      const env = mode.startsWith("ssr") ? "server" : "client";
      const a = await run("a", mode, env, "spec");
      const b = await run("b", mode, env, "spec");
      add(`spec (${mode})`, compare(a.entries, b.entries));
      stats.tests = count(a.entries, "expect test ");
      stats.passed = count(a.entries, "expect passed ");
      stats.expects = a.entries.filter(e => e.startsWith("expect ") && / (held|FAILED)$/.test(e)).length;
    }
  } else {
    if (usable("dom")) {
      const a = await run("a", "dom", "client", "client");
      const b = await run("b", "dom", "client", "client");
      addFix("client", a, b, "dom mount: ");
      const mount = a.entries.find(e => e.startsWith("dom mount: "));
      stats.rendered = !!mount && mount.length > "dom mount: ".length;
      stats.loadError = a.entries.some(e => e.startsWith("error load"));
      stats.updated = new Set(a.entries.filter(e => e.startsWith("dom ") && !e.startsWith("dom disposed")).map(e => e.slice(e.indexOf(":")))).size > 1;
      // A fix check renders the roots once more with no props at all: the branches and
      // defaults a stub (always there, always truthy) never reaches. Compared only where the
      // original renders it cleanly (a component that reads a prop's member throws here).
      if (fixCheck?.absentProps) {
        const absent = { absentProps: true };
        const a = await run("a", "dom", "client", "client", undefined, absent);
        if (!firstRenderFails(a.entries, "dom mount: ")) {
          const b = await run("b", "dom", "client", "client", undefined, absent);
          add("client (no props)", compare(a.entries, b.entries));
        }
      }
    }
    if (usable("ssr")) {
      const a = await run("a", "ssr", "server", "server");
      const b = await run("b", "ssr", "server", "server");
      addFix("ssr", a, b, "html ");
    }
    if (usable("ssrH")) {
      const a = await run("a", "ssrH", "server", "server");
      const b = await run("b", "ssrH", "server", "server");
      addFix("ssr-hydratable", a, b, "html ");
      if (usable("domH")) {
        // The HTML as rendered, keys included, whatever the comparison normalizes.
        const aa = await run("a", "domH", "client", "hydrate", a.html);
        const bb = await run("b", "domH", "client", "hydrate", b.html);
        addFix("hydrate B/B vs A/A", aa, bb, "dom hydrated: ");
        // A fix check: one build's server and client always come from the same source, so no
        // cross-build hydration.
        if (!fixCheck) {
          const ab = await run("b", "domH", "client", "hydrate", a.html);
          const ba = await run("a", "domH", "client", "hydrate", b.html);
          add("hydrate A→B vs A/A", compare(aa.entries, ab.entries));
          add("hydrate B→A vs A/A", compare(aa.entries, ba.entries));
        }
        const line = aa.entries.find(e => e.startsWith("hydration "));
        const match = line && /reused (\d+)\/(\d+), created (\d+)/.exec(line);
        stats.hydrated = !!match && match[2] !== "0" && match[1] === match[2] && match[3] === "0" && !aa.entries.some(e => e.startsWith("error "));
        for (const [label, result] of [["A/A", aa], ["B/B", bb]]) {
          const line = result.entries.find(e => e.startsWith("hydration "));
          const match = line && /reused (\d+)\/(\d+), created (\d+)/.exec(line);
          if (match && (match[1] !== match[2] || match[3] !== "0")) notes.push(`hydrate ${label}: ${line.slice(10)}`);
          if (result.entries.some(e => e.startsWith("error "))) notes.push(`hydrate ${label}: errors`);
        }
      }
    }
  }
  // A fix check where the original renders no scenario: nothing was compared.
  if (fixCheck && caseData.kind !== "spec" && compared === 0) stats.errored = true;
  const ms = Number(process.hrtime.bigint() - started) / 1e6;
  return { key: caseData.key, runs, ms: Math.round(ms), differences, notes, stats, ...(logs ? { logs } : {}) };
}

const lines = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
let queue = prepare();
lines.on("line", line => {
  if (!line) return;
  queue = queue.then(async () => {
    let result;
    try {
      const caseData = JSON.parse(line);
      // Debugging: keep the request, to replay it with `node worker.cjs < file`.
      if (process.env.SOLID_EQUIV_SAVE_CASE) require("fs").writeFileSync(process.env.SOLID_EQUIV_SAVE_CASE, line + "\n");
      try {
        result = await runCase(caseData);
      } catch (error) {
        result = { key: caseData.key, runs: 0, ms: 0, differences: [], notes: [], crash: String(error && error.stack || error) };
      }
    } catch (error) {
      result = { key: "?", runs: 0, ms: 0, differences: [], notes: [], crash: `bad request: ${error}` };
    }
    // Lone surrogates (inputs that hold them) as U+FFFD: the reply must be valid UTF-8 JSON.
    process.stdout.write(JSON.stringify(result, (_, value) => (typeof value === "string" ? value.toWellFormed() : value)) + "\n");
  });
});
lines.on("close", () => queue.then(() => process.exit(0)));
