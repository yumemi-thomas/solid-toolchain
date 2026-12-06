"use strict";
// One run: one side's compiled module graph, executed in one environment against a fresh
// runtime instance and host, producing an ordered log of observations.
//
// Log entries are `<category> <text>`; the categories are compared separately (compare.cjs):
//   dom        a serialized DOM snapshot after a step
//   html       SSR output, as the tree it parses to (attributes sorted, markers and keys kept)
//   html-bytes SSR output, exactly (but for generated names, serialize.cjs)
//   hydration  how many server-rendered elements hydration reused
//   order      component bodies, user effects/memos (created, compute, run, cleanup),
//              `onCleanup` (registered, run), ref callbacks, `log()` from `solid-equiv`
//   calls      calls of stubs, with their `this`
//   expect     values a spec's `expect()` received, test results
//   console    console output (warnings and errors included: hydration mismatches)
//   error      thrown errors (load, render, steps, uncaught)

const vm = require("vm");
const nodeModule = require("module");
const path = require("path");
const { pathToFileURL } = require("url");
const { requireFromCompiler, repoDir } = require("./paths.cjs");
const { instantiate, HOST_GLOBALS, hostArgs } = require("./runtime.cjs");
const { createHost } = require("./host.cjs");
const { createStubs, describeValue } = require("./stubs.cjs");
// `MARKER`: the attribute a fix check writes on every element a fix's edit touches (both
// sources, by `solid_fuzz::fixes`): the declared renames apply there only.
const {
  MARKER,
  markerNames,
  serializeDom,
  serializeDocument,
  serializeNodes,
  resetIdentities,
  serializeHtml,
  serializeValue,
  normalizeMessage,
  renameHtmlAttributes,
  scratchStyles
} = require("./serialize.cjs");
const { vitestShim } = require("./vitest.cjs");

const esbuild = requireFromCompiler("esbuild");

// Names a module wrapper must not take as parameters.
const RESERVED = new Set([
  "arguments",
  "eval",
  "undefined",
  "NaN",
  "Infinity",
  "globalThis",
  "exports",
  "require",
  "module",
  "__filename",
  "__dirname",
  "__equivHost",
  ...HOST_GLOBALS
]);

const LOG_LIMIT = 4000;

// The run whose events the window's hook (`hookEvents`) sees: runs are sequential in a worker.
let activeRun = null;
const hookedWindows = new WeakSet();

// Whether `node` is an element a fix's edits rename the prop `name` of (`MARKER` names it).
function marked(node, name) {
  try {
    return typeof node?.getAttribute === "function" && !!markerNames(node.getAttribute(MARKER))?.has(name.toLowerCase());
  } catch {
    return false;
  }
}

// A fix check sees which events a run binds (`addEventListener` on any node, the runtime's
// delegation included), to dispatch them (`Run.events`), renames the listeners a fix declares
// it renames on the elements its edits touch (`onDoubleClick`'s `doubleclick`: run.cjs
// `listenerRenames`), and wraps each function listener so what it throws is logged (jsdom
// swallows a listener's error in a window-less document). Outside a fix check's run the hook
// passes every call through unchanged.
function hookEvents(window) {
  if (hookedWindows.has(window)) return;
  hookedWindows.add(window);
  const proto = window.EventTarget.prototype;
  // Each listener's wrapper, so `removeEventListener` finds the one added.
  const wrappers = new WeakMap();
  const wrap = (run, listener) => {
    if (typeof listener !== "function") return listener;
    let wrapper = wrappers.get(listener);
    if (!wrapper) {
      const inner = listener;
      wrapper = function (...args) {
        try {
          return inner.apply(this, args);
        } catch (error) {
          // Swallowed afterwards, as the browser reports and goes on.
          if (activeRun === run) run.error(`listener ${run.dispatching ?? "(no dispatch)"}`, error);
        }
      };
      wrappers.set(listener, wrapper);
    }
    return wrapper;
  };
  for (const method of ["addEventListener", "removeEventListener"]) {
    const original = proto[method];
    proto[method] = function (type, listener, ...rest) {
      const run = activeRun;
      if (run && run.boundEvents && typeof type === "string") {
        const renamed = run.listenerRenames.get(type);
        if (renamed !== undefined && typeof listener === "function" && marked(this, `on${type}`)) type = renamed;
        if (method === "addEventListener") run.boundEvents.add(type);
        listener = wrap(run, listener);
      }
      return original.call(this, type, listener, ...rest);
    };
  }
}

// A fix check that declares a style key's rename sees every write the run makes through the
// CSSOM (`setProperty`, `removeProperty`: Solid's `style()` for each dynamic key, and user code),
// with its name, value and priority, the renamed key under its new name on both sides: the fixed
// side must write the value the original wrote under the old name, write for write (a rename
// that revives a value the object had dropped, `{ fontSize: "10px", get fontSize() {} }`, writes
// another value). Outside such a run the hook passes every call through unchanged.
const hookedStyles = new WeakSet();
function hookStyles(window) {
  const proto = window.CSSStyleDeclaration?.prototype;
  if (!proto || hookedStyles.has(window)) return;
  hookedStyles.add(window);
  // Only the calls the run's code makes: jsdom's own CSS engine calls these same methods from
  // inside them (a longhand's setter removes its shorthand) and from the `cssText` setter (the
  // `style` attribute's parse, each declaration set in turn), which are no writes of the run.
  let depth = 0;
  const inside = (original, self, args) => {
    depth++;
    try {
      return original.apply(self, args);
    } finally {
      depth--;
    }
  };
  for (const method of ["setProperty", "removeProperty"]) {
    const original = proto[method];
    proto[method] = function (name, ...rest) {
      const run = activeRun;
      if (depth === 0 && run && run.styleRenames && run.styleRenames.size > 0 && !run.closed && !scratchStyles.has(this)) {
        const shown = run.styleRenames.get(name) ?? name;
        run.log("order", `style ${method} ${shown}${rest.length > 0 ? ` ${rest.map(value => JSON.stringify(String(value))).join(" ")}` : ""}`);
      }
      return inside(original, this, [name, ...rest]);
    };
  }
  const cssText = Object.getOwnPropertyDescriptor(proto, "cssText");
  if (cssText && cssText.set) {
    Object.defineProperty(proto, "cssText", {
      ...cssText,
      set(value) {
        return inside(cssText.set, this, [value]);
      }
    });
  }
}

// The event an element is given for `type`, as a browser would fire it.
function makeEvent(window, type) {
  const init = { bubbles: true, cancelable: true, composed: true };
  if (/^(?:click|dblclick|auxclick|contextmenu|mouse|pointer)/.test(type)) return new window.MouseEvent(type, init);
  if (/^key/.test(type)) return new window.KeyboardEvent(type, init);
  if (/^(?:focus|blur)/.test(type) && window.FocusEvent) return new window.FocusEvent(type, init);
  return new window.Event(type, init);
}

const transformCache = new Map();
const scriptCache = new Map();

function loaderFor(filename) {
  if (/\.(?:ts|mts|cts|tsrx)$/.test(filename)) return "ts";
  return "tsx";
}

// Compiled output (ESM, maybe TypeScript) as a CommonJS function body. Cached across runs: the
// same text compiles the same.
function toCommonJs(code, filename, tops, id) {
  const exportTops = tops.length
    ? `\nexport { ${tops.map(name => `${name} as __equivTop_${name}`).join(", ")} };\n`
    : "";
  const key = `${id}\0${filename}\0${exportTops}\0${code}`;
  let cached = transformCache.get(key);
  if (cached) return cached;
  try {
    cached = {
      code: esbuild.transformSync(code + exportTops, {
        loader: loaderFor(filename),
        format: "cjs",
        target: "esnext",
        sourcefile: filename,
        logLevel: "silent",
        // `import.meta.url` names the module's file, as in an ESM loader (specs read fixtures
        // beside them).
        define: { "import.meta.url": JSON.stringify(pathToFileURL(path.join(repoDir, id)).href) },
        tsconfigRaw: { compilerOptions: { useDefineForClassFields: true, experimentalDecorators: false } }
      }).code
    };
  } catch (error) {
    cached = { error: `transform: ${error.errors?.[0]?.text ?? error.message}` };
  }
  if (transformCache.size > 2000) transformCache.clear();
  transformCache.set(key, cached);
  return cached;
}

function compileModule(cjs, filename, free) {
  const params = ["exports", "require", "module", "__equivHost", ...HOST_GLOBALS, ...free];
  const key = `${params.join(",")}\0${cjs}`;
  let fn = scriptCache.get(key);
  if (!fn) {
    const source = `(function (${params.join(", ")}) {\n${cjs}\n})`;
    fn = new vm.Script(source, { filename }).runInThisContext();
    if (scriptCache.size > 2000) scriptCache.clear();
    scriptCache.set(key, fn);
  }
  return fn;
}

// A module that is not part of the run: every export is a stub.
function stubModule(stubs, specifier) {
  const fallback = new Proxy(
    {},
    {
      get: (_, name) => (typeof name === "symbol" ? undefined : stubs.module(specifier, name))
    }
  );
  return new Proxy(
    { __esModule: true },
    {
      get(target, name) {
        if (name === "__esModule") return true;
        if (typeof name === "symbol" || name === "then") return undefined;
        return stubs.module(specifier, name);
      },
      getPrototypeOf: () => fallback,
      ownKeys: () => ["__esModule", "default"],
      getOwnPropertyDescriptor(target, name) {
        if (name === "__esModule") return { value: true, enumerable: false, configurable: true, writable: false };
        if (name === "default") {
          return { value: stubs.module(specifier, "default"), enumerable: true, configurable: true, writable: false };
        }
        return undefined;
      }
    }
  );
}

class Run {
  // `graph`: { entry, modules: { id: { filename, imports, free, tops, code | error } } } for this
  // side and mode. `env`: "client" | "server".
  constructor({ graph, env, window, options = {} }) {
    this.graph = graph;
    this.env = env;
    this.window = window;
    // Whether this run's code made a `MutationObserver` (`dispatchAll`'s restore).
    if (window?.__harnessDom) window.__harnessDom.Counted.made = false;
    this.options = options;
    this.entries = [];
    this.host = createHost(window);
    // Closed when the run ends: code still running then (a test that did not finish, a stray
    // promise) must not write into a log that is being compared, at a time that depends on
    // scheduling.
    this.closed = false;
    // Set when the log reached LOG_LIMIT: the run stops settling (firing timers) and skips its
    // remaining steps, so a runaway loop (a boundary re-creating its children forever) costs the
    // same small, deterministic amount every time.
    this.full = false;
    const fixCheck = !!this.options.fixCheck;
    const renames = this.options.fixCheck?.renames ?? null;
    // A fix check: the events bound (dispatched by `events`), the listeners renamed by event
    // (`hookEvents`), the attributes renamed in what is compared (serialize.cjs).
    this.boundEvents = fixCheck ? new Set() : null;
    this.listenerRenames = new Map();
    this.attributeRenames = null;
    this.styleRenames = null;
    this.serverRenames = null;
    if (renames) {
      for (const [name, event] of renames.handlers ?? []) {
        // A name Solid binds as a listener (`on` and an upper-case letter): for its own event.
        const code = name.charCodeAt(2);
        if (code > 64 && code < 91) this.listenerRenames.set(name.slice(2).toLowerCase(), event);
      }
      this.attributeRenames = new Map((renames.attributes ?? []).map(([from, to]) => [from.toLowerCase(), to]));
      // A style key's rename: the marked elements' `style` read as its block, the original's
      // (side A) and the fixed one's apart (serialize.cjs, `readStyleBlock`).
      this.styleRenames = new Map(renames.styleRenames ?? []);
      if (this.styleRenames.size > 0) {
        this.attributeRenames.set("style", { renames: renames.styleRenames, original: this.options.side === "a" });
      }
      // The server's HTML (and the DOM a client hydrates from it) of a constant the fix makes an
      // attribute: the compiler writes it into the fixed source's HTML, and leaves the
      // original's listener out, so neither side's server shows it (the client compares it).
      this.serverRenames = new Map(this.attributeRenames);
      for (const [, attribute] of renames.constants ?? []) this.serverRenames.set(attribute.toLowerCase(), null);
      // The server writes no listener: a handler attribute the original writes there (a
      // function, read as `[function]`) is none on the fixed side.
      for (const [name] of renames.handlers ?? []) this.serverRenames.set(name.toLowerCase(), null);
      if (this.attributeRenames.size === 0) this.attributeRenames = null;
      if (this.serverRenames.size === 0) this.serverRenames = null;
    }
    // A fix check's imports read as meant (`FixRename::imports`): on the original's side only,
    // `name` from the runtime's module `module` is `meantName` from `meantModule`; the module
    // object is made once per run (`require`).
    this.importRenames = null;
    if (renames && this.options.side === "a" && (renames.imports ?? []).length > 0) {
      this.importRenames = new Map();
      for (const [module, name, meantModule, meantName] of renames.imports) {
        if (!this.importRenames.has(module)) this.importRenames.set(module, []);
        this.importRenames.get(module).push([name, meantModule, meantName]);
      }
    }
    this.renamedModules = new Map();
    this.hydrating = false;
    this.dispatching = null;
    // The log positions a dispatched handler wrote synchronously (`dispatchAll`).
    this.handlerEntries = new Set();
    this.log = (category, text) => {
      if (this.closed) return;
      if (fixCheck && (category === "dom" || category === "html" || category === "html-bytes")) {
        text = normalizeFixCheck(text);
      }
      // A call a dispatched event made names the event and the element it was given to (the
      // calls are compared in no order: `dispatchAll`).
      if (category === "calls" && this.dispatching) text = `${text} (on ${this.dispatching})`;
      if (this.entries.length < LOG_LIMIT) this.entries.push(`${category} ${text}`);
      else if (!this.full) {
        this.full = true;
        this.entries.push("error log truncated");
      }
    };
    // A fix check: the elements `<Portal>`s were given as `mount`, in the order first read
    // (`snapshot` shows the ones outside the document).
    this.portalMounts = fixCheck ? new Set() : null;
    if (fixCheck) resetIdentities();
    // The document outside the container as the run starts (`snapshot` logs it when it differs).
    this.outsideBefore = null;
    const runtime = instantiate(env, this.host, text => this.log("order", text), () => this.full, {
      fixCheck,
      renames,
      onPortalMount: fixCheck ? mount => this.portalMounts.add(mount) : null
    });
    this.runtime = runtime;
    const raw = runtime.raw.solid;
    const [tick, setTick] = raw.createSignal(0);
    this.setTick = value => setTick(value);
    this.stubs = createStubs({
      log: text => {
        if (this.full) throw new Error("solid-equiv: the run's log is full (a loop that never ends?)");
        this.log("calls", text);
      },
      readTick: track => (track ? tick() : raw.untrack(tick)),
      arrays: fixCheck,
      // A fix check compares a call's plain-data arguments by value (`describeArgument`).
      untrack: fixCheck ? fn => raw.untrack(fn) : null
    });
    this.modules = new Map();
    this.vitest = null;
  }

  error(where, error) {
    const message = error && typeof error === "object" && "message" in error ? String(error.message) : String(error);
    this.log("error", `${where}: ${normalizeMessage(message)}`);
  }

  require(specifier, from) {
    const runtimeModule = this.runtime.modules[specifier];
    if (runtimeModule) return this.importRenames?.has(specifier) ? this.renamedModule(specifier) : runtimeModule;
    if (specifier === "solid-equiv") {
      return { log: text => this.log("order", `log ${text}`) };
    }
    if (specifier === "vitest") {
      this.vitest ??= vitestShim(this);
      return this.vitest.module;
    }
    const target = this.graph.modules[from]?.imports?.[specifier];
    // `=<specifier>`: an alias the graph gives (Solid's specs import the web package's sources by
    // path; the run gives them its runtime instance).
    if (target && target.startsWith("=")) return this.require(target.slice(1), from);
    if (target) return this.load(target);
    if (specifier.startsWith("node:") || nodeModule.isBuiltin(specifier)) return require(specifier);
    return stubModule(this.stubs, specifier);
  }

  // The runtime's module `specifier` with the names a fix check reads as meant
  // (`importRenames`): the same object for every importer of the run, every other name the
  // module's own.
  renamedModule(specifier) {
    let module = this.renamedModules.get(specifier);
    if (!module) {
      module = { ...this.runtime.modules[specifier] };
      for (const [name, meantModule, meantName] of this.importRenames.get(specifier)) {
        module[name] = this.runtime.modules[meantModule]?.[meantName];
      }
      this.renamedModules.set(specifier, module);
    }
    return module;
  }

  load(id) {
    const cached = this.modules.get(id);
    if (cached) return cached.exports;
    const record = this.graph.modules[id];
    const module = { exports: {} };
    this.modules.set(id, module);
    if (!record) throw new Error(`module ${id} is not in the graph`);
    if (record.error != null) throw new Error(`compile error in ${id}: ${record.error}`);
    const cjs = toCommonJs(record.code, record.filename, record.tops ?? [], id);
    if (cjs.error) throw new Error(`${id}: ${cjs.error}`);
    const free = (record.free ?? []).filter(name => !RESERVED.has(name) && !(name in globalThis));
    const fn = compileModule(cjs.code, record.filename, free);
    fn.call(
      undefined,
      module.exports,
      specifier => this.require(specifier, id),
      module,
      this.host,
      ...hostArgs(this.host),
      ...free.map(name => this.stubs.global(name))
    );
    return module.exports;
  }

  // The values the run renders: every root of the entry module, a component (called with stub
  // props) or a value, in source order. Loaded here so the module's top level runs inside the
  // render root, as an app's module does under its entry's `render`.
  app() {
    const web = this.runtime.modules["@solidjs/web"];
    let exports;
    try {
      exports = this.load(this.graph.entry);
    } catch (error) {
      this.error("load", error);
      return [];
    }
    return (this.graph.roots ?? []).map(root => {
      try {
        const value = root.export != null ? exports[root.export] : exports[`__equivTop_${root.name}`];
        if (typeof value === "function") {
          // A fix check's `absentProps` run: every prop `undefined` (the else branches and
          // defaults a stub, always there and truthy, never takes).
          return web.createComponent(value, this.options.absentProps ? {} : this.stubs.props(root.name));
        }
        // A root that is a stub (the result of a stubbed component) renders as its text in both
        // environments.
        let stub = false;
        try {
          stub = value != null && value.__equivStub === true;
        } catch {}
        return stub ? String(value) : value;
      } catch (error) {
        this.error(`root ${root.name}`, error);
        return `[${root.name} threw]`;
      }
    });
  }

  flush() {
    try {
      this.runtime.raw.solid.flush();
    } catch (error) {
      this.error("flush", error);
    }
  }

  async settle() {
    if (this.full) return;
    this.flush();
    const quiet = await this.host.settle(() => this.full);
    this.flush();
    if (!quiet) this.log("error", "did not settle (timers kept firing)");
  }

  snapshot(container, label) {
    const renames = this.hydrating ? this.serverRenames : this.attributeRenames;
    const fixCheck = !!this.options.fixCheck;
    this.log("dom", `${label}: ${serializeDom(container, renames, fixCheck)}`);
    // A fix check: the run's document outside its container (`<Portal>` content wherever it
    // is mounted in the document, `document.title`, what a ref writes on `body` or `<html>`:
    // fable-pr50 X2, #58) when it is not what it was as the run started, and the detached
    // trees a `<Portal>` was given as `mount`. Linear in the document (the run's own: a fresh
    // one per run, host.cjs).
    if (fixCheck) {
      const text = serializeDocument(this.host.document, container, renames);
      if (text !== this.outsideBefore) this.log("dom", `${label} outside: ${text}`);
      const detached = new Set();
      for (const mount of this.portalMounts) {
        try {
          if (mount && typeof mount.getRootNode === "function" && !mount.isConnected) detached.add(mount.getRootNode());
        } catch {}
      }
      if (detached.size > 0) this.log("dom", `${label} detached: ${serializeNodes([...detached], renames)}`);
    }
  }

  // A fix check: the run's container appended, the document outside it noted as it is.
  attach(container) {
    this.host.document.body.appendChild(container);
    if (this.options.fixCheck) this.outsideBefore = serializeDocument(this.host.document, container, null);
  }

  // A fix check's events: every element (the first 64) is clicked, a form control also given
  // `input` and `change`, and then given each other event any listener of the run is bound to
  // (the runtime's delegation included), in name order. Elements × events bound: linear in
  // what rendered.
  //
  // What a handler does itself, before the runtime applies any update (`flush`), is logged with
  // the dispatch: its console output and its direct DOM writes (a `MutationObserver`'s records,
  // taken before the flush), which `steps` keeps under `firstRender` too (`handlerEntries`).
  //
  // `firstRenderDom` (a contract declaring `dom-reads`): after each flush, the attributes and
  // text nodes the runtime's update wrote are set back to what they held (the records' old
  // values, newest first), so the next handler reads the DOM the first render and the handlers
  // left. Nodes inserted or removed, and properties no attribute reflects, stay as updated.
  dispatchAll(container) {
    const bound = [...this.boundEvents].filter(type => type !== "click").sort();
    const elements = [...container.querySelectorAll("*")].slice(0, 64);
    const harness = this.window.__harnessDom;
    const observer = new (harness?.Observer ?? this.window.MutationObserver)(() => {});
    // Never where the run's code made an observer of its own: a restore would run its callback.
    const restore = !!this.options.fixCheck?.firstRenderDom && !!harness && !harness.Counted.made;
    observer.observe(container, {
      subtree: true,
      childList: true,
      attributes: true,
      characterData: true,
      attributeOldValue: restore,
      characterDataOldValue: restore,
    });
    try {
      for (let index = 0; index < elements.length; index++) {
        const element = elements[index];
        if (this.full) return;
        if (!container.contains(element)) continue;
        const tag = element.nodeName.toLowerCase();
        const types = ["click"];
        if (tag === "input" || tag === "textarea" || tag === "select") types.push("input", "change");
        for (const type of bound) types.push(type);
        for (const type of new Set(types)) {
          if (this.full) return;
          this.dispatching = `${type} <${tag}>#${index}`;
          const start = this.entries.length;
          observer.takeRecords();
          try {
            element.dispatchEvent(makeEvent(this.window, type));
          } catch (error) {
            this.error(`event ${type} on <${tag}>`, error);
          }
          // The handler's own writes, before the runtime's update.
          const writes = observer.takeRecords();
          if (writes.length) this.log("dom", `write (${this.dispatching}): ${describeWrites(writes, container)}`);
          for (let at = start; at < this.entries.length; at++) this.handlerEntries.add(at);
          this.dispatching = null;
          this.flush();
          if (restore && !harness.Counted.made) {
            restoreUpdates(observer.takeRecords(), harness);
            observer.takeRecords();
          }
        }
      }
    } finally {
      observer.disconnect();
      this.dispatching = null;
    }
  }

  // Writes `tick`, clicks every element, writes `tick` again: the update steps every rendered
  // input goes through, with a DOM snapshot after each.
  async steps(container) {
    // A fix check's `firstRender`: only what renders before anything changes (the fix's
    // declared difference is what happens on updates).
    if (this.full) return;
    if (this.options.fixCheck?.firstRender) {
      // What the handlers do when they run on the first render's state: the calls they make
      // and what they throw. What renders after (an update) is the fix's declared difference.
      const start = this.entries.length;
      this.dispatchAll(container);
      await this.settle();
      // The calls and errors anywhere, and what the handlers themselves did (console, direct
      // DOM writes); not what the runtime renders after (an update).
      const kept = this.entries
        .splice(start)
        .filter(
          (entry, at) => entry.startsWith("calls ") || entry.startsWith("error ") || this.handlerEntries.has(start + at)
        );
      this.entries.push(...kept);
      // `afterEvents` (a contract whose fix must keep what its rows show on updates): the DOM
      // the events left, once they all ran and the runtime applied their updates.
      if (this.options.fixCheck.afterEvents) this.snapshot(container, "after events");
      return;
    }
    this.setTick(1);
    await this.settle();
    this.snapshot(container, "tick 1");
    if (this.boundEvents) this.dispatchAll(container);
    const elements = this.boundEvents ? [] : [...container.querySelectorAll("*")].slice(0, 64);
    for (const element of elements) {
      if (this.full) return;
      if (!container.contains(element)) continue;
      try {
        element.dispatchEvent(new this.window.MouseEvent("click", { bubbles: true, cancelable: true, composed: true }));
        const tag = element.nodeName.toLowerCase();
        if (tag === "input" || tag === "textarea" || tag === "select") {
          element.dispatchEvent(new this.window.Event("input", { bubbles: true }));
          element.dispatchEvent(new this.window.Event("change", { bubbles: true }));
        }
      } catch (error) {
        this.error(`event on <${element.nodeName.toLowerCase()}>`, error);
      }
      this.flush();
    }
    await this.settle();
    this.snapshot(container, "events");
    this.setTick(2);
    await this.settle();
    this.snapshot(container, "tick 2");
  }

  async client() {
    return this.guard(async () => {
      const web = this.runtime.modules["@solidjs/web"];
      const container = this.host.document.createElement("div");
      this.attach(container);
      let dispose;
      try {
        dispose = web.render(() => this.app(), container);
      } catch (error) {
        this.error("render", error);
      }
      this.snapshot(container, "mount");
      await this.settle();
      this.snapshot(container, "settled");
      await this.steps(container);
      this.dispose(dispose);
      await this.settle();
      this.snapshot(container, "disposed");
    });
  }

  dispose(dispose) {
    this.log("order", "dispose");
    try {
      if (typeof dispose === "function") dispose();
    } catch (error) {
      this.error("dispose", error);
    }
  }

  // Returns the log; the HTML as rendered (keys unnormalized) is `this.html`.
  async server() {
    let html = null;
    const entries = await this.guard(async () => {
      const web = this.runtime.modules["@solidjs/web"];
      try {
        html = web.renderToString(() => this.app());
      } catch (error) {
        this.error("renderToString", error);
      }
      const shown =
        html == null ? "(none)" : normalizeMessage(this.options.normalizeKeys ? normalizeKeys(html) : html);
      this.log("html", html == null ? "(none)" : serializeHtml(shown, this.host.document, this.serverRenames));
      this.log("html-bytes", renameHtmlAttributes(shown, this.serverRenames));
      await this.settle();
    });
    this.html = html;
    return entries;
  }

  async hydrate(html) {
    return this.guard(async () => {
      const web = this.runtime.modules["@solidjs/web"];
      this.hydrating = true;
      const container = this.host.document.createElement("div");
      this.attach(container);
      container.innerHTML = html ?? "";
      const before = [...container.querySelectorAll("*")];
      globalThis._$HY = { events: [], completed: new WeakSet(), r: {}, fe() {} };
      let dispose;
      try {
        dispose = web.hydrate(() => this.app(), container);
      } catch (error) {
        this.error("hydrate", error);
      }
      await this.settle();
      const reused = before.filter(element => container.contains(element)).length;
      const created = [...container.querySelectorAll("*")].filter(element => !before.includes(element)).length;
      this.log("hydration", `reused ${reused}/${before.length}, created ${created}`);
      this.snapshot(container, "hydrated");
      await this.steps(container);
      this.dispose(dispose);
      await this.settle();
      this.snapshot(container, "disposed");
      delete globalThis._$HY;
    });
  }

  // A spec: its tests in order, each to completion (or its budget), with `expect()` values and
  // results logged.
  async spec() {
    return this.guard(async () => {
      try {
        this.load(this.graph.entry);
      } catch (error) {
        this.error("load", error);
      }
      if (this.vitest) await this.vitest.runAll();
    });
  }

  // Console output and uncaught errors land in this run's log while it runs.
  async guard(body) {
    // What the code under test leaves on the global object or the window (`window.$$dispose =
    // …`) must not reach the next run: own properties are put back as they were afterwards.
    const globals = [globalThis, this.window].map(target => ({
      target,
      descriptors: Object.getOwnPropertyDescriptors(target)
    }));
    for (const storage of [this.window.localStorage, this.window.sessionStorage]) {
      try {
        storage.clear();
      } catch {}
    }
    const saved = {};
    for (const level of ["log", "info", "warn", "error", "debug", "trace"]) {
      saved[level] = console[level];
      console[level] = (...args) => {
        const text = args.map(arg => (typeof arg === "string" ? arg : describeValue(arg))).join(" ");
        // Node's process warnings (once per process, whichever run triggers them first).
        if (/^\(node:\d+\) /.test(text)) return;
        this.log("console", `${level} ${normalizeMessage(text)}`);
      };
    }
    const onError = error => this.error("uncaught", error);
    process.on("uncaughtException", onError);
    process.on("unhandledRejection", onError);
    // A fix check: a function stringified (into an attribute, the server's HTML) reads as
    // `[function]`, its source being the compiled code a fix rewrites.
    const toString = Function.prototype.toString;
    if (this.boundEvents) {
      hookEvents(this.window);
      hookStyles(this.window);
      activeRun = this;
      // Native code (the runtime's own, jsdom's) reads its own source as before.
      Function.prototype.toString = function () {
        const text = toString.call(this);
        return text.endsWith("{ [native code] }") ? text : "[function]";
      };
    }
    try {
      await body();
    } catch (error) {
      this.error("run", error);
    } finally {
      Function.prototype.toString = toString;
      if (activeRun === this) activeRun = null;
      this.closed = true;
      Object.assign(console, saved);
      for (const { target, descriptors } of globals) {
        for (const key of Reflect.ownKeys(target)) {
          if (!(key in descriptors)) {
            try {
              delete target[key];
            } catch {}
          }
        }
        for (const [key, descriptor] of Object.entries(descriptors)) {
          const now = Object.getOwnPropertyDescriptor(target, key);
          if (now && now.value === descriptor.value && now.get === descriptor.get && now.set === descriptor.set) continue;
          try {
            Object.defineProperty(target, key, descriptor);
          } catch {}
        }
      }
      process.off("uncaughtException", onError);
      process.off("unhandledRejection", onError);
    }
    return this.entries;
  }
}

// A fix check's DOM and HTML: what renders, not how the compiler's code numbers it. Hydration
// keys where the runtime writes them (the `_hk`/`data-hk` attributes, also inside the escaped
// HTML a `<noscript>` holds as text) and the serialized resolvers' keys (`_$HY.r["…"]`, which
// `normalizeMessage` already reads as `_$gen.r["…"]`) read as `#`. A literal attribute value or text is kept as written; a function stringified into the
// DOM reads as `[function]` at the source (`Function.prototype.toString` during a fix check's
// run, `guard`), not by its look.
function normalizeFixCheck(text) {
  return text
    .replace(/(?<=[\s;<"]|^)(_hk|data-hk)=(\\?"[^"\\]*\\?"|&quot;[^&]*&quot;|[0-9A-Za-z#-]+)/g, "$1=#")
    .replace(/_\$(HY|gen)\.r\[(\\?")[^"\\]*\\?"\]/g, "_$$$1.r[#]");
}

// The attributes and text nodes the runtime's update wrote (`records`, a flush's), set back to
// what they held before it, newest first (`firstRenderDom`), through the DOM's own methods
// (`harness`, taken before any module ran). Only where no code of the run's can see the write:
// never on a custom element (its `attributeChangedCallback`; `is=`, or a name with `-`) nor a
// text node in one, nor an attribute whose write starts the element's own work or is not what
// a live property holds (`RESTORE_SKIPS`: `open` fires `toggle`, `src` loads, `value`). The
// run's own `MutationObserver`s are excluded by the caller. Inserted or removed nodes are left
// as they are.
const RESTORE_SKIPS = new Set([
  "open", "src", "srcset", "srcdoc", "href", "data", "poster", "value", "checked", "selected", "muted",
]);
function restoreUpdates(records, harness) {
  const custom = element =>
    harness.localName.call(element).includes("-") || harness.hasAttribute.call(element, "is");
  for (let at = records.length - 1; at >= 0; at--) {
    const record = records[at];
    if (record.type === "attributes") {
      const { target, attributeName, attributeNamespace, oldValue } = record;
      if (custom(target) || RESTORE_SKIPS.has(attributeName.toLowerCase())) continue;
      if (oldValue === null) harness.removeAttributeNS.call(target, attributeNamespace, attributeName);
      else harness.setAttributeNS.call(target, attributeNamespace, attributeName, oldValue);
    } else if (record.type === "characterData") {
      const parent = harness.parentNode.call(record.target);
      if (!parent || (harness.nodeType.call(parent) === 1 && custom(parent))) continue;
      harness.setData.call(record.target, record.oldValue ?? "");
    }
  }
}

// The records of a handler's own DOM writes, as `dom` shows them: each its kind, the written
// node's tag path from the container, and the new value.
function describeWrites(records, container) {
  const where = node => {
    const parts = [];
    for (let at = node; at && at !== container; at = at.parentNode) {
      parts.push(at.nodeType === 1 ? at.nodeName.toLowerCase() : "#text");
    }
    return parts.reverse().join(">");
  };
  return records
    .map(record => {
      if (record.type === "attributes") {
        const value = record.target.getAttribute(record.attributeName);
        return `attr ${where(record.target)} ${record.attributeName}=${JSON.stringify(value)}`;
      }
      if (record.type === "characterData") return `text ${where(record.target)} ${JSON.stringify(record.target.data)}`;
      return `children ${where(record.target)} +${record.addedNodes.length} -${record.removedNodes.length}`;
    })
    .join("; ");
}

// `_hk="…"` / `data-hk` values and the ids `createUniqueId` derives from them, for
// `--normalize-keys` runs (two outputs known to number hydration keys differently).
function normalizeKeys(html) {
  return html.replace(/(_hk|data-hk)=("[^"]*"|[^\s>]*)/g, "$1=#");
}

module.exports = { Run };
