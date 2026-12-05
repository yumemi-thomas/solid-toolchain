# @yumemi-thomas/solid-toolchain-compiler

> **Experimental, private, not published.** This is the rebuilt native compiler from Solid's
> `@solidjs/compiler`, inside [solid-toolchain](../../README.md). The package name is a
> placeholder and every package here is `"private": true`. The documentation below is the
> upstream package's; the API is unchanged, and thrown messages keep their `@solidjs/compiler`
> prefix.

Solid 2.0's native Oxc JSX compiler. Integrations call `transform()` once per source module; this package is not a Vite, Rollup, or Babel plugin by itself. The JavaScript fallback is [`@solidjs/babel-plugin`](https://www.npmjs.com/package/@solidjs/babel-plugin).

> **Solid 2.0.** Pin exact versions. The Node `transform()` interface is the supported public contract; the Rust `compile` API is unstable.

## Installation

```bash
pnpm install && pnpm run build   # from the repository root; nothing is published
```

The package ships prebuilt native binaries as optional per-platform packages (`@yumemi-thomas/solid-toolchain-compiler-darwin-arm64`, `-darwin-x64`, `-linux-x64-gnu`, `-linux-arm64-gnu`, `-win32-x64-msvc`). Your package manager installs the one matching your platform. On other platforms, build from source with `pnpm run build` inside `packages/compiler` (requires a Rust toolchain).

### WebAssembly and StackBlitz

A WASI fallback covers environments such as StackBlitz WebContainers, where Node reports a native platform but cannot load `.node` addons. Package managers install `@yumemi-thomas/solid-toolchain-compiler-wasm32-wasi` as an optional dependency. The package entry prefers a native binding and falls back to WASI when native addons are unavailable.

- `NAPI_RS_FORCE_WASI=error` requires the WASI binding (useful in tests).
- `SOLID_COMPILER_NATIVE=/path/to/binding.node` loads an explicit native addon.

## Usage

Omitted options match `@solidjs/babel-plugin` (and the old `babel-preset-solid`): `moduleName` is `"@solidjs/web"`, `generate` is `"dom"`, and control-flow tags (`For`, `Show`, `Switch`, `Match`, `Loading`, `Reveal`, `Portal`, `Repeat`, `Dynamic`, `Errored`) are auto-imported from that module.

```js
const { transform } = require("@yumemi-thomas/solid-toolchain-compiler");

const result = transform(`const view = <div>Hello</div>;`, {
  filename: "App.jsx"
});

console.log(result.code);
```

`transformAsync()` is the same transform behind a promise, compiled on the libuv thread pool (a native async task), so a bundler's concurrent transform hooks compile in parallel.

### Client DOM

```js
const result = transform(source, {
  filename: "App.jsx",
  generate: "dom",
  hydratable: true
});
```

`contextToCustomElements` defaults to `true`. Use `dev: true` with `hydratable: true` to emit hydration walk helpers such as `getFirstChild` / `getNextSibling`.

### SSR

SSR still imports runtime helpers from `@solidjs/web`. Set `generate: "ssr"` (and `hydratable: true` when the client will hydrate).

```js
const result = transform(source, {
  filename: "entry-server.jsx",
  generate: "ssr",
  hydratable: true
});
```

### Universal and dynamic

Custom renderers use `generate: "universal"` with `moduleName` pointing at the renderer package. Dynamic mode uses that renderer as the fallback and can route a configured set of native tags to the DOM renderer.

```js
const result = transform(source, {
  filename: "hybrid.jsx",
  moduleName: "solid-custom-dom",
  generate: "dynamic",
  renderers: [
    {
      name: "dom",
      moduleName: "@solidjs/web",
      elements: ["div", "span", "button", "input"]
    }
  ]
});
```

### TSRX (experimental)

TSRX (TypeScript Render Extensions) is a syntax for declarative UI whose constructs (`@if`/`@else`, `@for … @empty`, `@switch`/`@case`, `@try`/`@catch`/`@pending`, and `@{}` statement containers) desugar to the Solid control-flow components. `.tsrx` filenames route through the TSRX frontend automatically and compile to the same output as `@solidjs/babel-plugin`'s TSRX support, byte for byte.

```js
const result = transform(tsrxSource, { filename: "App.tsrx" });
// TSRX <style> blocks are extracted alongside the JavaScript:
result.css;
result.cssHash;
```

Routing follows the filename by default (`syntax: "auto"`); pass `syntax: "tsrx"` or `syntax: "jsx"` to force a frontend regardless of filename. No extra install is needed — the shipped binaries include the frontend (Rust embedders can disable the default `tsrx` cargo feature).

Scoped `<style>` blocks are compile-time only. The compiler removes the style element, adds its `tsrx-<hash>` class to matching native and dynamic elements, scopes and prunes the CSS, and returns the stylesheet in `css` with its scope identifier in `cssHash`. Style expressions produce class-map objects, `<style ref={styles}>` initializes the requested class map, and `:global(...)` opts individual selectors out of scoping. A bundler integration must emit the returned CSS; the core compiler does not inject a runtime style helper.

Solid rejects authored TSRX lazy destructuring (`&{ … }` / `&[ … ]`). Keep accessor calls and reactive property reads explicit in Solid source.

Control-flow bindings pass through exactly as authored. `@for … index` and `@for … key` hand the callback the item as an accessor (and the index as an accessor under a custom key), and `@catch (err, reset)` receives Solid's `ErrorAccessor` — write `item()`, `i()`, `err()` as you would in JSX. Destructuring a binding in one of those positions is rejected with a diagnostic, since there is nothing to destructure; the default keyed `@for` item is a raw value and destructures as usual.

The frontend uses the community [oxc-tsrx](https://github.com/tsrx-org/oxc) parser at a pinned revision. Statement containers can be used as function bodies, statements, expressions (`const x = @{ … }`), and JSX children or expression containers. See `documentation/tsrx/frontend-notes.md` in the repository for the full frontend notes.

`projectTsrxForTypecheck(source, { filename })` is an experimental compiler-owned projection for editor and typecheck integrations. It returns independently typecheckable TSX without running the DOM/SSR/universal transforms, injecting collision-safe imports for generated Solid control-flow and dynamic-element helpers. For a module the compiler rejects (an incomplete editor snapshot), the tooling-only path projects the parser's editor recovery and returns the compiler's error, the message `transform` throws, in `error` (`null` otherwise), so an editor keeps the module's types; it throws that error when even the recovery does not project to valid TSX. Normal compilation remains strict. The result also includes an authored `.tsrx` source map, exact equal-text `mappings`, processed `css`/`cssHash`, and parser-authored embedded CSS/raw-script regions. Mapping and embedded offsets use JavaScript UTF-16 string coordinates. The ranges deliberately omit generated-only text; host adapters such as Volar attach feature capabilities to them.

### Source maps

Pass `sourceMap: true` to receive a JSON source map string in `result.map`. For TSRX, the compiler composes Oxc's generated-JavaScript map through the internal TSX text projection, returning the original `.tsrx` filename and source in `sources` and `sourcesContent`. Authored expressions and lazy/accessor rewrites map back to their TSRX locations; projection-only scaffolding remains explicitly unmapped rather than being attributed to nearby syntax.

### Options

- `filename`
- `moduleName` (default `"@solidjs/web"`)
- `syntax`: `"auto"`, `"jsx"`, or `"tsrx"` (default `"auto"` — routes `.tsrx` filenames through the TSRX frontend)
- `generate`: `"dom"`, `"ssr"`, `"universal"`, or `"dynamic"` (default `"dom"`)
- `hydratable`
- `dev`
- `root` (`string`, default the working directory): the project root `sourceNames.locations` paths (and `transformSourceNames`'s `loc`) are made relative to — the same meaning as `transformDirectives`'s `root`.
- `sourceNames` (`boolean | { components?: boolean; bindings?: boolean; locations?: boolean }`, default follows `dev`): names as written in source, carried into output so dev/observe runtimes can label the reactive graph after minification. Unset, every kind is on when `dev: true` and off otherwise; `true`/`false` sets every kind (`sourceNames: false` opts a dev build out); the object form picks, and each kind it leaves unspecified follows `dev`. Production output (`dev: false`) is byte-identical with the option set or unset. Same shape and defaults as `@solidjs/babel-plugin`'s option. `components` emits the source tag name as `createComponent`'s third argument (`createComponent(Home, props, "Home")`) — DOM and SSR output (SSR keeps the `createComponent` call it otherwise inlines to `Comp(props)`); not universal or dynamic. `bindings` names every compiled binding effect by what it writes — `effect(…, { name: "span.textContent" })`, a hole `insert(el, v, undefined, undefined, { name: "div.children" })`, a spread `spread(el, props, false, undefined, "div")` (labelled `div.spread` / `div.children` by the runtime) — DOM output only. `locations` adds the source position beside each name the other two kinds emit, as `<path>:<line>:<column>` with the path relative to `root` (posix separators, `..` when the file is outside the root) and the column 1-based (the stack-trace and editor convention, so `http://localhost:5173/src/App.tsx:18:3` links to the right place): `createComponent(Home, props, "Home", "src/App.tsx:12:5")` — the start of the opening element — and `loc` right after `name` in a binding's options, `effect(…, { name: "div.class", loc: "src/App.tsx:14:7" })` — the attribute's start, a hole's `{`, a spread's `{...props}` (a spread's location rides as one more positional string after the tag). Nothing is emitted without a `filename`. The production runtimes ignore the names. These are the JSX-level kinds only: naming the primitives themselves is the separate `transformSourceNames` pass below, which the build tool runs on every module independently of the JSX compiler
- `sourceMap`
- `contextToCustomElements` (default `true`)
- `delegateEvents`
- `delegatedEvents`
- `omitQuotes`
- `omitAttributeSpacing`
- `inlineStyles`
- `effectWrapper`: import name string, or `false` to disable
- `memoWrapper`: import name string, or `false` to disable
- `wrapConditionals`
- `staticMarker`
- `validate`
- `omitNestedClosingTags`
- `omitLastClosingTag`
- `builtIns` (default `["For", "Show", "Switch", "Match", "Loading", "Reveal", "Portal", "Repeat", "Dynamic", "Errored"]`)
- `requireImportSource`
- `hoistProps` (default `true`; SSR only)
- `renderers`
- `serverDirective` (default `"use server"`): the directive the server-function pass (`transformDirectives`) extracts on this module, or `false` where no pass runs on it (server functions off, or their filter leaves the module out). Only the lint rules read it: `solid/no-invalid-server-capture` reports that directive's functions, and nothing with `false`.
- `checkJs` (default: unknown): whether TypeScript checks this module when it is JavaScript (`.js`, `.jsx`, `.mjs`, `.cjs`) with no `// @ts-check` or `// @ts-nocheck`: `true` when it does, `false` when it is known not to. Only the lint rules read it: those that report only what TypeScript accepts (`solid/no-unassigned-vars`) report only in a module known unchecked. Left out (or `null`), it is unknown, and they are silent in such a module: a host passes the answer `checksJs(path)` gives (the Vite plugin does).
- `passes` (`{ sourceNames?: boolean | { locations? }; lazy?: boolean; refresh?: boolean | { bundler?, fixRender?, granular?, importSource? } }`, experimental): run `transformSourceNames`, `transformLazy` and then `transformRefresh` (with this call's `filename`, `root` and `sourceMap`) on the tree the JSX transform compiles, with one parse and one print instead of four calls. The map is against the source, and dev locations, error positions and refresh `location`s are positions in the source.

### Compile errors

Besides parse errors and the errors `@solidjs/babel-plugin` raises, `transform` rejects code that would otherwise compile to something wrong. Each is a compile error with a stable code.

A compile error thrown by `transform` or `transformAsync` keeps its message and also carries data (`CompileError` in `types.d.ts`):

- `error.code`: the stable code (`solid/parse`, `solid/ref-optional-target`, ...);
- `error.diagnostics`: the error first, as `{ code, severity, message, start, end, line, column, suggestions }`. `start`/`end` are UTF-16 offsets of the source (as JavaScript strings index), `line` is 1-based and `column` 0-based in UTF-16 code units;
- each suggestion is a fix, `{ message, edits: [{ start, end, replacement }] }`: its edits (UTF-16 offsets, non-overlapping, in source order) applied together give code that compiles without that diagnostic. A diagnostic has none where no edit is known to be correct.

Warnings, when there are any, are the result's `diagnostics` in the same shape. The Rust API gives the same data with byte offsets (`CompileError::code`, `CompileError::diagnostic`, `CompileOutput::diagnostics`, `Suggestion::apply`).

The codes, and their fixes:

- `solid/module-declaration-position`: an `import` or `export` declaration anywhere but the top level of a module (inside a block, a function body, a label's or a branch's body), which is not JavaScript. Fixes: an `export` of a declaration in a statement list (`export const`, `export function`, `export class`) loses its `export`, the declaration staying local to its block and a comment after `export` kept (`export /* c */ const x` becomes `/* c */ const x`); an `import` moves before the module's first statement (after its directives) when nothing else in the module binds a name it binds, with the comments on the lines above it and after it on its line, its line deleted when nothing else is on it, leaving `;` where a branch or label needs a statement. No fix for `export default`, `export { … }` or `export *`, which have no local form.
- `solid/ref-optional-target`: a component `ref` whose value is an optional chain other than `object?.property` (`ref={a?.[k]}`, `ref={a.b?.c}`, `ref={a?.()}`): nothing can be assigned to it. `ref={a?.b}` assigns when `a` is set. Fix, for a chain ending in a member: a callback ref that does the same, `ref={(el) => { const target = a; if (target != null) target[k] = el; }}` (names the chain spells are avoided). No fix for a chain ending in a call (`ref={a?.()}`).
- `solid/option-value-jsx`: in SSR output, JSX in an `<option>`'s `value`, `selected`, or sole text child where the server reads it again to mark the selected option (under a `<select value>`, or outside any `<select>`), which would render the JSX twice. An option's value, `selected` and text cannot be JSX there; under a `<select>` without a `value`, and in DOM, universal and dynamic output, it compiles.
- `solid/internal`: an internal compiler error, raised instead of output when an invariant breaks. Please report the module.

Without a fix: `solid/option-value-jsx` (the value needs JSX), the member-tag `solid/parse` error (`<class.v />`: nothing can be named `class`), `solid/removed-attribute` (the 2.0 replacement depends on intent: `on:click` is not `onClick`, `attr:` may mean a property), `solid/configuration`, and parse errors (which carry no range yet).

### Facts: what the compiler knows about a module

`analyze(code, options)` runs the compiler's analysis without emitting anything (parse, facts, render plans) and returns what it decided, so a linter, an editor or a devtools overlay asks the compiler instead of re-implementing its rules. The options are `transform`'s (its `passes` are ignored, printing options change nothing), plus `refresh: true` to include the refresh pass's components and `componentShapes: true` to include the component-shaped functions. It throws a `CompileError` where `transform` would; errors only the emit raises (a removed 1.x attribute form) are `transform`'s alone.

```js
const { analyze } = require("@yumemi-thomas/solid-toolchain-compiler");

const facts = analyze(code, { filename: "Counter.tsx" });
// Every JSX expression, sorted by `start` (UTF-16 offsets of `code`):
// { start, end, role: "child", element: 0, reactive: true, evaluation: "effect", tracked: true,
//   value: null, reads: [{ start, end, kind: "call", root: "count" }], ... }
for (const fact of facts.expressions) {
  if (fact.role === "attribute" && fact.reactive && !fact.tracked) {
    report(fact, `${fact.name} reads ${fact.reads.map((r) => r.root).join(", ")} once`);
  }
}
// Elements: { tag: "For", kind: "built-in", shadowsBuiltIn: false, root, parent, plan: { layout, ... } }
// Identifiers the transform evaluates: { name: "LABEL", constant: true, value: "Count" }
```

- `expressions`: each value a JSX element, component or fragment holds (`role`: `attribute` with its `name`, `child`, `spread`, `event`, `ref`). `reactive` says it reads something that can change and `reads` what: the compiler's rule is syntactic, so every call (`count()`) may read a signal and every member access (`props.name`, `store.a.b`) a prop or a store path; a chain is one read, nothing inside a function or nested JSX is one, and a namespace import's member is not one. `evaluation` says how the compiled code evaluates it: `static` (folded into the markup; `value` holds the result), `once`, `effect`, `getter`, `memo`, `handler` or `ref`; `tracked` is `effect`, `getter` or `memo`. `marked` is a `/*@static*/` marker. Evaluation is relative to the element that holds the expression: when that element is built again (a branch of a reactive condition, a reactive child), so is everything in it.
- `elements`: native element, component, built-in (`<For>`, unshadowed) or fragment; `shadowsBuiltIn` for a component tag spelled like a built-in that names a binding; `plan`: the layout (`template`, `universal`, `component`, `fragment`, `lowered` for a `<Show>` compiled to its conditional) and counts of static, once and tracked attributes, events, refs, spreads, static children and child expressions.
- `identifiers`: each identifier the transform evaluates in a JSX expression, with the binding it sees (`declared`, `constant`, `function`) and the value it is known to hold.
- `components` and `refresh` (with `refresh: true`): the components the refresh pass registers, with their hot-reload `signature` (the hex `solid-refresh` compares), their `dependencies`, and the module's refresh mode.
- `componentShapes` (with `componentShapes: true`, facts 1.1): each function shaped like a component, the set the lint rules look at (eslint-plugin-solid's rule: it holds JSX of its own and is not lowercase-named, a render prop, a callback of a non-PascalCase call, an IIFE, a method or a class field's value; and a lowercase-named one that the module renders through Solid, `<rows.item />` or `<Dynamic component>`), as `{ start, end }`. It is not the refresh pass's `components`: those are top-level, capitalized, at most one parameter, with or without JSX; neither set holds the other.

`facts.version` is `major.minor`. Within a major the facts only grow: a new table, field or string value bumps the minor (so handle values you do not know); a removal or a change of meaning bumps the major. A change of the compiler's own decisions (an expression it now folds) is not an API change: the facts describe what this compiler does. The Rust API is `solidjs_compiler::analyze` (byte offsets, owned `#[non_exhaustive]` types in `solidjs_compiler::facts`, with queries by position: `expression_at`, `element_at`, `identifier_at`, `component_at`, `component_shape_at`, `expressions_in`, `reads_in`). One call costs about 0.8 of a `transform` with JSON, 0.7 in Rust (no emit, no print; ARCHITECTURE.md D4).

### Lint rules: checks on the compiler's own analysis

`check(code, options)` runs the compiler's analysis (parse, facts, render plans; no emit) and lint rules over it, so the rules see exactly what the compiler sees: which bindings a name resolves to, which tags are the built-ins it imports, which JSX expressions it re-evaluates or marks static, which elements the DOM renderer lays out. It returns the analysis's warnings and the rules' diagnostics in source order, each with its rule id as `code` and fixes where an edit is known to be safe (UTF-16 offsets, as `transform`'s diagnostics). The options are `transform`'s (its `passes` and `checks` ignored), plus `rules`: eslint-plugin-solid's presets, `solid/*` rule ids and levels, as `solid-check.json` takes them (not an ESLint config: `docs/lint-design.md` lists the differences) — a preset (`"solid/recommended"`, `"solid/typescript"`, `"solid/v2"`, `"solid/v2-strict"`), an array of presets (a later one wins), `{ extends, rules }` (`rules` over the presets; `solid/v2-strict` without `extends`), or an object of rule levels alone (only the rules it turns on run). A level is `"off"`/`"warn"`/`"error"`, `0`/`1`/`2` or `[level, options]`. Without `rules`, `solid/v2-strict`'s levels (`no-destructure`, `prefer-for`, `no-react-specific-props` are errors; before presets, every rule was a warning). A plugin rule the compiler does not implement is accepted and ignored; an option no rule reads is a `solid/configuration` warning among the diagnostics; an unknown preset, rule or level throws. `check` throws a `CompileError` where `transform` would (a parse error, an unknown `generate`); its `diagnostics` hold the error first, then the configuration's warnings. `resolveChecks(config)` reads no source: it gives the levels a configuration turns on (`rules`; split into `compileRules`, single-file, and `projectRules`, cross-module) and its warnings, and throws only on an unknown preset, rule or level.

```js
const { check, checkRules } = require("@yumemi-thomas/solid-toolchain-compiler");

const diagnostics = check(code, { filename: "Greeting.tsx", rules: { "solid/prefer-for": "error" } });
// [{ code: "solid/prefer-for", severity: "error", message, start, end, line, column,
//    suggestions: [{ message: "Render the list with <For>", edits: [{ start, end, replacement }] }] }]
checkRules(); // [{ id: "solid/components-return-once", description }, ...]
```

`transform(code, { checks: true })` (every rule `solid/v2-strict` turns on, each as a warning, so a check never fails the compile) or `checks` as `check`'s `rules` (a rule at `"error"` fails the compile) runs the same rules inside a compile, on the compile's own analysis (no second parse or analysis), and adds their diagnostics to `diagnostics` (the configuration's warnings after them; when the compile fails, after the thrown error's in its `diagnostics`); the output is byte for byte the same with or without them. With `passes`, the rules read the module as written, before the passes change it. TSRX sources and modules `requireImportSource` skips are not checked.

`checksJs(path)` answers whether TypeScript checks a JavaScript file with no pragma, as `solid-check` and the language server read the workspace's configs (`setConfigRoots`): `true` when a program with an effective `checkJs` (through its `extends`; `allowJs` defaulting to `checkJs`) includes it, `false` only as a proof (no file the search reads can set `checkJs`, and the search was complete), and `null` when it cannot be told: a checking program's imports may reach the file, the search was incomplete (an `extends` package not installed, a file not read with certainty), no workspace was given, or the file is not JavaScript. The configs it reads are kept until `invalidateConfigs(paths)` names a path that can change them (a config, a file one extends, a JSON file that now names an option, a marker, a directory moved in or out); it answers whether it did, and a JSON write that says nothing (a build's output) changes nothing. With `observed` (a live host: `setConfigRoots(roots, observed)`), what was read outside the observed directories is compared at most once per 250 ms, on a thread of its own while questions keep coming, so a question costs no file-system call; an edit there is seen by the first question after that window. A watching build passes `observed: []`: it hears no config's edit, so what needs observing is `null`. `prefetchConfigs()` reads the configs on a thread of their own ahead of the first question (the Vite plugin calls it from `configResolved` when lint rules run).

<!-- rule-list:compiler-rules begin: generated from docs/rules/listing/ by `SOLID_UPDATE_RULE_LISTS=1 cargo test -p solid_project --test rule_lists` -->
| Rule | Reports |
| --- | --- |
| `solid/components-return-once` | an early `return`, or a final conditional `return`, in a component (it runs once); fixes: `<Show>`, `<Switch>`/`<Match>` or a fragment |
| `solid/event-handlers` | `onclick={fn}` on a native element (Solid 2 writes it as an attribute: it never runs), React's `onDoubleClick`/`onClickCapture`, a constant bound as a listener next to a spread; only where TypeScript does not check it; fixes: `onClick`, `onDblClick`, `onclick` (none next to a `{...spread}` that may carry the handler) |
| `solid/imports` | a name imported from `solid-js` or `@solidjs/web` that the module does not export (eslint-plugin-solid's `v2` table places it in the other), only in JavaScript that TypeScript neither checks (TS2305 there) nor can emit; a name the module re-exports is not reported; decided from the installed packages (every copy, every `exports` condition), so only with a project host (`solid-check`, the language server), never in `check()` or the Vite plugin's `checks`; fix: the specifier moved into the file's import of the other module, never around a comment |
| `solid/jsx-no-script-url` | a `javascript:` URL, as the URL parser reads it, that a native element's own attributes leave in a URL attribute (`<a href>`, `<form action>`, `<button formaction>`, `<iframe src>`, SVG's `href`, their `prop:` forms) in a build that may render it: a string, a constant, or a value whose known start decides the scheme (`` `javascript:${code}` ``); not a component's prop, an import, a dynamic value, an element with a spread or two writers of the URL; nothing TypeScript rejects; no fix (see `docs/rules/jsx-no-script-url.md`) |
| `solid/no-boolean-enumerated-attribute` | a boolean on `draggable`, which Solid prints as `""` or nothing, no `draggable` keyword: `true` (bare, or a constant) on an HTML element that is not draggable by default, `false` on an `<img>`; only where the element and its attribute are what every web mode builds, the host says nothing hydrates (`hydratable: false`), and TypeScript reports nothing in the attribute (in a checked file, with the type layer's answer); not `spellcheck`, `contenteditable`, `translate` or `aria-*`, whose default depends on ancestors or roles; no fix |
| `solid/no-browser-globals-in-server-function` | `document` read in a `"use server"` function the server-function pass extracts, where nothing before it can stop the body (no call, member read, `await` of a promise, guard on runtime data, `try`, callback or earlier read before it): no server runtime defines it, so it throws `ReferenceError`; only where the host says the pass runs (`serverDirective`) and its manifests rule out a DOM shim; not `window`, `localStorage` or another global some runtime defines; nothing TypeScript rejects (TS2584 without the DOM library); no fix (see `docs/rules/no-browser-globals-in-server-function.md`) |
| `solid/no-destructure` | a component's props destructured in its parameter or its body; fix: `props.name` at each use |
| `solid/no-innerhtml` | `innerHTML` on a native element whose value is not proven to be markup the program writes (a prop, a call, an import, a `let`, whatever its type; not a constant, `c() && "<b/>"`, closed data or an array of literals), `innerHTML` the server drops for the element's children while the browser writes it (not where both print the same), a constant with no markup (fix: `textContent`, the same output, where nothing in the module can run with the element before the write), React's `dangerouslySetInnerHTML` (no fix); nothing TypeScript rejects (TS2322) |
| `solid/no-invalid-server-capture` | a `"use server"` function capturing a variable, `this` or `arguments` from an enclosing non-module scope: the server-function pass's error (`transformDirectives` reports the first, without a location), every capture at its reference; no fix |
| `solid/no-module-scope-reactive-primitive` | in an SSR compile (or where a project's graph proves the server renders the component's exported holder per request), a `createSignal(value)` at a module's top level whose setter a component the module renders on the server writes with a non-constant value: every render the server runs shares it; no fix |
| `solid/no-react-specific-props` | `className`, `htmlFor` or `key` on a native element (written as plain attributes); fix: `class`, `for`, removal |
| `solid/no-restated-default-options` | an option or prop passed Solid 2.0.4's default: `<For keyed>`, `<Show keyed={false}>` (where `lowerShow` decides the same without it), `createMemo(fn, { lazy: false })`, `createEffect(c, e, { defer: false })`, `createSignal(v, { ownedWrite: false })`, `mapArray(l, f, { keyed: true })`, ...; fix: remove it (the same behaviour) |
| `solid/no-single-arg-create-effect` | Solid 1.x's one-function `createEffect(fn)`/`createRenderEffect(fn)`, which throws in Solid 2 (it takes a compute and an effect function): `solid-js`'s in the client build (a `generate: "dom"` compile; not `ssr`, whose `solid-js` runs it), `@solidjs/signals`' in either, where the mode facts prove the call runs (not under an `isServer` that rules it out, nor behind runtime data); only where TypeScript does not check the file (`// @ts-nocheck`; JavaScript with `checkJs: false`); no fix |
| `solid/no-store-mutation-outside-setter` | a write to a Solid store's read proxy one level deep (`state.key = value`, `state.key++`, `delete state.key`), on the binding of a proven `createStore`/`createOptimisticStore`/`createProjection` over a fresh literal, in the own code of a timer's callback written in place (the client build), which no site of the module calls: no setter can be open there, and Solid 2 ignores the write; only where TypeScript accepts the write; only in the project checker (CLI, language server): a compile cannot attest its bundler's build and resolution, and reports nothing; no fix |
| `solid/no-unassigned-vars` | a `let`/`var` read but never assigned (always `undefined`); `ref={el}`, which the compiler assigns, counts as an assignment; only where TypeScript checks nothing (`// @ts-nocheck`, JavaScript with no `// @ts-check` and no `checkJs`): in a checked file TypeScript's control-flow typing reports these (TS2454, TS2722, TS18048, TS7005, TS7034) |
| `solid/no-unused-signal` | a signal over a primitive literal (or nothing), with no options, never written (a plain value would do) or never read (its writes have no effect); stores, optimistic values and modules importing `DEV` or `getOwner` are not checked; a binding TypeScript reports unused (TS6133) is left to it wherever it checks the file; no fix |
| `solid/no-write-in-pure-computation` | a signal's or store's setter called directly in `createMemo`'s compute function, the compute half of `createEffect`/`createRenderEffect` (both halves written in place) or the setup of a component the module renders by its own name and nowhere else (Solid 2 throws, `REACTIVE_WRITE_IN_OWNED_SCOPE`); only what the call-graph facts prove: no helper, IIFE, `untrack`, JSX, alias, `ownedWrite`/derived/optimistic signal, exported or passed component, component parameter default; no scope that an escaping function (another module, a cleanup) may create, since Solid's guard stands down during disposal; nothing in a module referencing `onCleanup`; only where the client build provably loads the module, creates the scope and runs the write (`isServer`, Vite's attested `import.meta.env`; anything undecided, runtime data included, is silent), with nothing before it that may throw there (a call not proven to return, a getter, a conversion, a loop); no fix |
| `solid/prefer-for` | `{items.map(item => <li />)}` that the compiler re-evaluates: every change re-creates every element; fix: `<For>` |
| `solid/prefer-structured-class` | a native element's `class` built as a string (a template, a `+` chain or a `.join`) that re-runs on a proven read of a signal, memo or store something writes, written in an effect by that attribute alone (no spread, `ref` or other class writer; not with `effectWrapper: false`, not in a server compile), every piece's text known and whole class names, fixed classes before the one part that changes, with a class array of the same parts that Solid 2.0.4 leaves with the same class tokens in the same order after every write (the white space around them aside); Solid 2's `class` takes arrays and objects; no fix |
| `solid/reactivity` | a prop, store or signal read once into a `const` in a component's body, then shown in JSX (which never updates), read in a computation (which never tracks it) or read by code that runs later (an event handler, a timer, a cleanup, an effect: it reads the old value); fix: read it there, where that is the same program but for the read. Also a source read after an `await` in an async memo's or effect's compute function, which Solid does not track, and a prop assigned or updated (`props.label = …`): a getter the parent passed throws, a `merge`/`omit` result ignores the write, and nothing that read the prop updates; no fix |
| `solid/removed-api` | a Solid 1.x import that does not link or resolve under Solid 2.0.4 (`createResource`, `onMount`, `equalFn`, `solid-js/web`, ...), decided from the installed packages, so only with a project host (`solid-check`, the language server), only in JavaScript TypeScript neither checks nor can emit (TS2305/TS2307 otherwise); a removed 1.x attribute form (`classList`, `on:`, `oncapture:`, `attr:`, `bool:`, `use:`) where the configured web output refuses it (`render.generate`; in `check()` its own `generate`), in a check-only host (a compile reports its own `solid/removed-attribute` error), not where TypeScript reports TS2322 there; fix: `isEqual as equalFn` only |
| `solid/require-async-server-function` | a `"use server"` function the server-function pass extracts that is not `async` while every `return` gives a value that is never a Promise (a literal, a template, an operator's result, an array or plain object literal): with the default server-function runtime a client call returns a Promise of that value, while the server's in-process call returns the value itself; only a function declaration or a variable's direct initializer with no return or variable type, overloads or JSDoc type tags (no expected return type for TypeScript to check); not a module-level `"use server"` file; no fix (see `docs/rules/require-async-server-function.md`) |
| `solid/self-closing-comp` | an element with no children (whitespace the compiler drops) written with a closing tag; fix: ` />` (the same compiled output) |
| `solid/style-prop` | in a native element's `style` (the output mode known to lay it out): a camelCase key, which names no CSS property (`fontSize`; Solid writes names as written), unless TypeScript rejects it; a string (the object form); fixes: `"font-size"`, `{{"color":"red"}}` for a string of plain declarations |
| `solid/valid-use-server` | a module-level `"use server"` file's export whose value is never a function (`registerServerReference` throws on it at load), a directive on a method (the server-function pass's own error, reported here only by `check`: a compile leaves it to `transformDirectives`), the directive's exact text after another statement of its body (not a directive: the pass ignores it); no fix |
| `solid/validate-jsx-nesting` | the compiler's own template validation (`solid/invalid-markup`) under the plugin's id, in the hosts that check without compiling (`check`, `solid-check`, the language server): a template the HTML parser does not keep as written (`<p><div/></p>`, `<a>` in `<a>`, `<tr>` straight in `<table>`), refused by every web mode the project may build; silent in a transform (the compile reports it), for universal and dynamic output, and for inserted elements; no fix |
<!-- rule-list:compiler-rules end -->

The semantics and names follow eslint-plugin-solid, narrowed to what the facts decide: no rule reports in `"use server"` code (rendered once, on the server) or in functions only server code calls, and `reactivity` reports a captured value only where it is used whole (reading through it, `node.kind`, may still be reactive). The Rust API is `solidjs_compiler::check` (`CheckOptions { compile, rules }`, byte offsets) and `CompileOptions::checks`; `crates/solid_check/README.md` details each rule.

### Project store for a dev server (experimental)

`createDevProject(rules?, { serverDirective? }?)` makes the project store the Vite plugin keeps in its dev server
(ARCHITECTURE.md D10): every module the server transforms, its imports, its module summary
(the kind of each export: component, signal, store, ...) and the cross-module rules over
them (`solid/no-accessor-as-prop`; `rules` maps their ids to `"off"`, `"warn"` or `"error"`,
the rule as a warning when absent; `serverDirective`, the directive the project's
server-function pass extracts, as the compiles it observes read it). `project.transformAsync(code, options, path)` is
`transformAsync` (same output) that also records the module at `path` from the compile's own
parse and analysis; `updateAsync(path, text)` is the store's own load, for a module no compile
gives it. The store resolves nothing itself: `drain()` lists the imports its rules need resolved
(`resolve`, as `[importer, specifier]`) and the modules they need loaded (`load`), the host
hands back its resolver's answers (`answer([[importer, specifier, "file" | "external" |
"unresolved", id]])`) or reports a module it cannot load (`unloadable`), and `drain()` lists
each file whose cross-module diagnostics changed (`changed`, once nothing is left to resolve
or load). `remove(path)`, `resolveAll()` (forget every answer after a file is created or
deleted), `diagnostics(path)`, `exports(path)` (each export's kind through re-exports, and
whether every value export is a component) and `stats()` complete it. A diagnostic from
`drain()` or `diagnostics(path)` carries only the fixes `solid-check` and the language server
offer (`Project::fixes_of`): a `.tsrx` file's are checked to load again as TSRX when the store
reports them, once per text (`stats().fixLoads` counts the checks), never on an edit alone; a
script's are the rule's own. `transformAsync` and
`updateAsync` parse, on the libuv thread pool; the other calls parse nothing and run on the
calling thread. `createDevProject` is `null` with a binding that predates it.

### Server function directives (experimental)

`transformDirectives(code, options)` is a second pass for `"use server"`. It accepts ordinary JavaScript/TypeScript, including JSX/TSX. For a `.tsrx` module, run `transform()` first, then pass its generated code to `transformDirectives()` with the same original `.tsrx` filename so function IDs use the manifest path. `transformDirectives()` does not parse raw TSRX syntax itself.

```js
const { transformDirectives } = require("@yumemi-thomas/solid-toolchain-compiler");

const result = transformDirectives(source, {
  filename: "/project/src/api.ts",
  root: "/project",
  mode: "server" // or "client"
});

result.valid; // false when no directive matched — keep the original module
result.code;
result.functions; // [{ id, name, exports }] for manifest building
```

A function-level `"use server"` function is extracted out of its lexical position, so it may only reference its own parameters and locals, module top-level bindings, and globals. Capturing anything else is a compile error. That includes `this` and `arguments` in a marked arrow, which an arrow takes from the function it was written in. Use a `function` if the server function needs its own `this` or `arguments`.

A function-level directive only works where the pass can extract the function: a function declaration (at any nesting depth), a function expression, or an arrow with a block body. Methods, getters, and setters are never extracted, so a directive on one is a compile error rather than a directive that silently does nothing. Assign a function to a property instead.

A module-level `"use server"` module can only export server functions. Its client build is rebuilt from those exports alone, so anything else would be missing from the browser bundle. Re-exports, `export *`, class and enum exports, destructured exports, and exports declared without an initializer are compile errors naming the export and its position. Type-only and `declare` exports are erased and are fine.

The runtime module defaults to `@solidjs/web/server-functions`. Function IDs are `<name>-<xxhash32(root-relative path)>`, the same in every env. The name is the function's dotted binding path, such as `handlers.save`, built from every named container on the way down (variable bindings, property keys, class names, class members, and named functions), so an id identifies a function by where it is bound rather than by its position in the file. Adding, removing, or reordering functions does not move the ids of the others. There are also experimental `transformLazy` and `transformRefresh` passes.

### Source names for primitives

`transformSourceNames(code, { filename?, locations?, root?, sourceMap? })` is the pass behind `@solidjs/vite-plugin`'s `sourceNames.primitives` option: it names reactive primitives after the identifier they are declared as, so the dev and observe runtimes label graph nodes `count` / `doubled` / `todos.title` instead of `signal` / `computed` / `store.title`. With `locations` (default `true` — the pass only runs for the dev and observe postures) and a `filename`, the options literal also carries the call's position right after the name, `createSignal(0, { name: "count", loc: "src/store.ts:3:22" })` (`filename` relative to `root`, column 1-based); an explicit `name` is kept and `loc` still added, an explicit `loc` is never overridden. It is plain JavaScript in and out (JSX passes through untouched), which is why it is its own pass rather than a `transform()` option — primitives live in `.ts`/`.js` modules as much as in components. This standalone pass is the single owner of primitive naming: the build tool runs it on every module — `.ts`, `.js`, and JSX files alike — independently of which JSX compiler (this one or `@solidjs/babel-plugin`) handles the file's JSX, so there is no Babel counterpart and `transform()`'s `sourceNames` covers only the JSX-level kinds. `@solidjs/vite-plugin` (solid-vite-plugin #371, `solid: { sourceNames }`) runs it ahead of the JSX transform for the dev and `observe` postures.

```js
const [count, setCount] = createSignal(0);          // createSignal(0, { name: "count" })
const doubled = createMemo(() => count() * 2);      // createMemo(…, { name: "doubled" })
const [todos, setTodos] = createStore({ list: [] }); // createStore(…, { name: "todos" })
export function createCounter() {
  const [value, setValue] = createSignal(0);        // { name: "createCounter.value" }
  …
}
function Counter() {
  const [n, setN] = createSignal(0);                // { name: "n" } — no prefix in a component
}
```

The name comes from the first element of the array pattern, the variable binding, the object-literal property key, or the class field the call initialises; a call in any other position (a hole in the pattern, an argument, an assignment) is left alone. Inside a non-component function — anything not PascalCase: `createCounter`, `useTheme`, a method — the name is prefixed with that function's, so a composed primitive's nodes fold under it (`createCounter.value`, `createCounter.twice`); components contribute no prefix, and anonymous callbacks inherit the nearest named function. Only calls that resolve to imports from `solid-js` or `@solidjs/signals` are named (aliases and namespace imports included; a shadowing local or another library's `createSignal` is not). The pass never overrides an explicit `name`, leaves a spread or non-literal options argument alone, fills omitted positional arguments with `void 0`, and reaches the call through `as`/`satisfies`/`!` and type arguments. Named: `createSignal`, `createMemo`, `createOptimistic`, `createStore`, `createOptimisticStore`, `createProjection`. A two-argument `createStore(x, y)` is only named when `y` is a non-empty object literal of option keys (`shallow`/`name`) — otherwise it may be a derive passed by reference with its seed.

## Rust compiler core

The crate also exposes a host-independent Rust API. The crate name is `solidjs-compiler`; the Node `transform()` delegates to the same core.

```rust
use solidjs_compiler::{
    compile, project_tsrx_for_typecheck, CompileOptions,
    TsrxTypecheckProjectionOptions,
};

let output = compile(
    "const view = <div>{name()}</div>;",
    &CompileOptions::default(),
)?;

let tsrx_source = "export function View() @{ <div /> }";
let virtual_tsx =
    project_tsrx_for_typecheck(tsrx_source, &TsrxTypecheckProjectionOptions::default())?;
```

`CompileOptions::default()` uses `module_name: "@solidjs/web"` and the same control-flow `built_ins` as the Babel plugin. Build with `--no-default-features` when embedding without the Node-API adapter.

A frontend that builds its own Oxc AST instead of source text hands the program to `compile_program`, which runs the same back ends `compile` reaches after parsing. The program must be allocated in the allocator passed beside it, and `source` must be its `source_text`: the authored text its spans index, so source maps and diagnostics land on authored positions (keep authored spans on carried-over nodes and leave synthesized nodes at `SPAN`). The caller must build against the same Oxc release as this crate.

```rust
use oxc_allocator::Allocator;
use solidjs_compiler::{compile_program, CompileOptions};

let allocator = Allocator::default();
let program = my_frontend::lower(&allocator, authored_source)?; // oxc_ast::ast::Program
let output = compile_program(&allocator, program, authored_source, &CompileOptions::default())?;
```

TSRX's scoped-CSS engine is exported as `solidjs_compiler::style` for other frontends, in every build (it does not need the `tsrx` feature). It has no dependency on TSRX syntax or Oxc: describe the elements a `<style>` block governs as `Element` values, and `compile_style` returns the scoped stylesheet, its hash, the class map and the ids of the elements to annotate, the same bytes a `.tsrx` file with that stylesheet at that `StyleLocation` gets.

```rust
use solidjs_compiler::style::{compile_style, Element, ElementKind, StyleInput, StyleKind, StyleLocation};

let elements = [Element {
    id: 1,
    kind: ElementKind::Native("div".into()),
    attributes: Vec::new(),
    has_spread: false,
    children: Vec::new(),
}];
let output = compile_style(StyleInput {
    css: "div { color: red }",
    location: StyleLocation { filename: "view.rx", line: 3, column: 4 },
    elements: &elements,
    kind: StyleKind::Block,
    minify: false,
})?;
// output.css, output.hash, output.class_map, output.scoped_elements
```

A compile error's `CompileError::diagnostic()` (and `code()`) gives its range in bytes of the source and its fix suggestions; `Suggestion::apply(source)` applies one ("Compile errors" above).

The unstable Rust typecheck projection reports embedded ranges in authored UTF-8 bytes. The N-API adapter converts those ranges to UTF-16 code units for JavaScript tooling.

> **Stability:** the Rust API is unstable while the compiler is pre-1.0. Options, output, and error types may change in any release — pin an exact revision when embedding it.

## Performance

Compared against `@solidjs/babel-plugin` compiling identical sources under identical options (Apple M5, 10 cores, 32 GB RAM, Node 26, release build, in-process, median of 7 iterations after warmup — run `pnpm bench` in this package to reproduce):

| Workload                                        | babel-plugin | compiler | Speedup |
| ----------------------------------------------- | -----------: | -------: | ------: |
| Fixture corpus (88 files, 175 KB, all 10 modes) |       440 ms |    19 ms |     23x |
| 129 KB single module                            |       545 ms |   9.4 ms |     58x |
| 1 MB single module                              |    24,975 ms |    70 ms |    355x |

Native throughput stays roughly flat as input grows, while Babel's per-file cost grows super-linearly.

### Analysis cache

With `SOLID_COMPILER_CACHE=1` in the environment (read on the process's first compile),
`transform` and `transformAsync` keep each module's facts and render plans in one bounded,
thread-safe LRU per process and reuse them for any later compile whose analysis inputs are equal:
the client and SSR compiles of a module in an app build, or the same text compiled again. Output
is the same hit or miss. A hit still parses but skips scoping, facts and plans (about a third of
a compile); a miss costs about 5% more. It is off by default: in the Vite plugin's benchmark an
app build hits on half its compiles yet moves within noise, and other processes never hit
(ARCHITECTURE.md D3).

- `SOLID_COMPILER_CACHE_MB=<n>`: bound on its estimated size (default 64; 8,192 modules at
  most); least recently used out first. A new version of a file replaces the old one.
- `analysisCacheStats()`: `{ hits, misses, evictions, entries, bytes }` since the process
  started or `clearAnalysisCache()`, or `null` when the cache is off.
- TSRX modules are not cached.

## Architecture

Parse once with Oxc (`solid_syntax`; TSRX is lowered to the same tree by `solid_tsrx`, feature `tsrx`), compute the facts every pass needs on the untouched tree (`solid_semantic`), plan each JSX root independently of the output mode (`solid_plan`), lay out and splice each mode's output (`solid_emit_dom` for DOM and universal, `solid_emit_ssr`), run the passes on one tree and print once (`solid_compile`). The napi binding and the Rust API decode their options into that pipeline. This crate (`solidjs-compiler`) is the host: it depends on `solid_compile` and `solid_style`, and on `solid_tsrx` and `solid_tsrx_typecheck` with `tsrx`; only `solid_diff` (dev-only) depends on it. Its Rust tests are `tests/*.rs` (`cargo test -p solidjs-compiler --no-default-features [--features tsrx]`; the lib has `test = false`; `tests/analysis_cache.rs` covers the analysis cache in `src/cache.rs`), its JS suites `__tests__/` (`pnpm exec vitest run`). See the root `ARCHITECTURE.md` for the crate graph, each crate's README under `crates/`, and `DESIGN.md` for the crates' rules.
