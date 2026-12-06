# solid_equiv

## Purpose

The runtime-equivalence harness (`solid-equiv`): whether two compilers' outputs of the same input
**behave** the same. `solid-diff` decides whether outputs are byte- (or canonically) identical;
this harness runs them. Two sides, A and B, compile every input; both outputs are executed in
Node + jsdom against the pinned Solid runtime, and what the code does is compared: the DOM after
mount and after each update step, SSR HTML, hydration of either side's HTML by either side's
client, the order of component bodies, effects, cleanups and refs, and the `this` of calls.

Uses: an intended output change in this compiler (outputs saved before, `--save`, against the
new build), an upstream sync (this compiler against the official one), an option on and off,
and a future optimizer (its pass on and off), which must not change behaviour.

## Layer

Harness (dev-only). Above `solid_diff`; nothing depends on it.

## Depends on / Used by

- **Depends on** (all behind the default `harness` feature): `solid_diff` (inputs, the
  official compiler's Node backend, its allowlist and canonical comparison), `solidjs-compiler`
  (the napi layer as plain Rust), `oxc_*` (free names, imports, roots). Node side: esbuild,
  jsdom 25, `solid-js`/`@solidjs/web`/`@solidjs/signals` 2.0.4, all `packages/compiler`
  devDependencies (`pnpm install`).
- **Used by:** none (CI's `solid-equiv` job).

## Key types and entry points

- Binary `solid-equiv` (`src/main.rs`): `--a`/`--b <side>` (`ours`, `official:<dir>`,
  `saved:<dir>`, each with `+<option>=<value>` overrides), `--official <dir>` (= `--b
  official:<dir>`), `--set conformance,probes,corpus,pairs` (default `conformance,probes`),
  `--filter`, `--corpus-stride`, `--threads`, `--save <dir>` (writes side A's outputs),
  `--normalize-keys`, `--report`, `--tsv`, `--show`, `--dump` (every run's log), `--no-fail`,
  `--expected <file>` (the differences must be exactly the file's) with `--record-expected`.
- Data: `official-expected.tsv`, this compiler's known behaviour differences from the official
  2.0.3 on conformance + probes (`key`, `scenario`, `category`), which CI checks exactly.
- `run`, `Config`, `CaseResult`, `cases`, `Set`, `FixRun`: `src/lib.rs` (the Node worker pool;
  `Config::fix_check` runs a lint fix's check for `solid_fuzz::fixes`, below);
  `Backend`, `Mode`: `src/backend.rs`; `CaseInput`, `build_case`: `src/graph.rs` (module graphs,
  free names, roots); `pairs`: `src/pairs.rs`; `report`: `src/report.rs`.
- The runner, `runner/*.cjs`: `worker.cjs` (one case per stdin line, the scenarios),
  `run.cjs` (one run: module loader, render/SSR/hydrate/spec, the log), `runtime.cjs` (the
  runtime bundles and their instrumentation), `host.cjs` (virtual timers, seeded `Math`, fixed
  clock, a fresh document), `stubs.cjs`, `vitest.cjs`, `serialize.cjs`, `compare.cjs`;
  `requests.cjs` (two server requests on one module evaluation).
- `pairs/<case>/`: hand-written variant pairs, the harness's own tests (below).

## Design

### What runs

Rust builds each **case**: the entry module and the modules its relative imports resolve to
(at most 40; `./x.js` finds `./x.ts`, as TypeScript's ESM style writes it), each compiled by
both sides in four modes (`dom`, `dom` + `hydratable`, `ssr`, `ssr` + `hydratable`: the
`solid-diff` tasks `jsx/dom`, `jsx/dom-hydratable`, `jsx/ssr`, `jsx/ssr-hydratable`).
Scripts load as written. A pool of Node workers (`runner/worker.cjs`, one per thread, a 20 s
limit per case) runs the case and answers with its differences.

Each **run** is one side's graph in one environment, against a fresh instance of the runtime:
the published production builds, bundled once per environment by esbuild (the client gets the
`browser` entries, the server the `node` ones) and evaluated anew for every run, so no run sees
another's owner tree, hydration counters, delegated events or `createUniqueId` state. Compiled
modules are converted to CommonJS by esbuild (TypeScript stripped) and evaluated as functions
of the run's host globals.

**Environment: jsdom.** It is the DOM this repository's runtime suites already pin (jsdom 25 in
`packages/compiler`), it implements what hydration and the runtime touch (`template`, comments,
`TreeWalker`, events with bubbling and delegation, `innerHTML` parsing, form control
properties) closer to the spec than happy-dom, and its cost (one window per worker) is paid once:
each run only creates a fresh `document`.

**Determinism.** Each run's host replaces the timers with virtual ones that fire only when the
harness settles (earliest due first, then creation order), `Math.random` with a seeded one,
`Date`/`performance` with a fixed clock, and the document with a new one. Settling drains
microtasks, then fires timers one at a time, until quiet or a budget runs out. After a run its
log is closed (a test still running cannot write into it), the global object's and the window's
own properties are put back, and Web Storage is cleared. Node's once-per-process warnings are not
logged. Generated names that reach an observation through source text (a function stringified
into an attribute, an error message) read as `_$gen`.

### Roots, props and free names

- **Roots** (what a module case renders): a module with exports renders its exported
  components (functions or classes named with a capital, the default export, or containing JSX)
  and its exported JSX values; a module without exports (Babel fixtures) renders every top-level
  binding that contains JSX, in source order. The module is loaded *inside* the render root, so
  its top-level JSX is owned and hydrates in order.
- **Props**: every component root gets a stub props object (`App.props`). There is no "no
  required props" filter: whatever a component reads from its props is a stub.
- **Free names** (`state`, `createSignal` and `Child` in fixtures, `declare const` in probes) and
  **imports the graph does not hold** (`./state`, npm packages) are **stubs**. Free names come
  from the sources, never from the outputs: a compiler that emits a reference it does not
  declare must fail with a `ReferenceError`, not get a stub.
- A **stub** is named by its access path. Reading a property gives the stub one path further
  (and reads the run's `tick` signal, so stubs read in tracked scopes are reactive); calling one
  logs `call <path>(<args>) this=<this>` and returns an object stub; as a primitive it is
  `<path>@<tick>`; it iterates as two items. A stub's data ends 12 hops down (so recursion over
  it stops at the same depth every run), and a run may make 200,000 stub accesses (so a loop
  over a stub ends). Keys runtimes probe (`then`, `nodeType`, symbols) are `undefined`. An object
  stub reaching `insert`, the server's `escape`, a root or a component result renders as its text.
- **Runtime specs** (`conformance/solid/packages/web/test/**/*.spec.tsx`): the spec's own tests
  are the scripted steps. A `vitest` shim runs them in order (hooks, `.each`, `vi.fn`, timers
  driven by the run's host) and logs every `expect()`'s matcher, received value and verdict,
  and each test's result. The spec's mode follows its directory: `server/` → SSR hydratable,
  `hydration/` → DOM hydratable, the rest → DOM. Imports of the web package's sources by path
  (`../src/index.js`) are the run's runtime instance. A test that does not finish ends the spec
  there (its body may still run, so nothing after it is deterministic).
- **Pairs and fuzz programs** use the same roots rule; a generated program is a module like any
  other (`--set` takes the sets; a fuzz set can be added the same way).

### What is compared

Every run produces an ordered log of `<category> <text>` entries. Two runs' logs are compared
per category, each as a sequence; the report gives each differing category's first difference.

| category | entries |
| --- | --- |
| `dom` | the serialized DOM after each step: elements, attributes sorted by name, form control `value`/`checked`/`selected`, expando properties (`prop:`), text with adjacent nodes merged; no comments (insertion and hydration markers) and no `_hk` keys |
| `html` | SSR output as the tree it parses to (attributes sorted; markers and hydration keys kept, since the client hydrates against them) |
| `html-bytes` | SSR output, exactly (`--normalize-keys` replaces `_hk`/`data-hk` values, for two outputs known to number keys differently) |
| `hydration` | how many server-rendered elements hydration reused, and how many it created |
| `order` | component bodies (`createComponent`), the effect phase of user effects and its cleanup, `onCleanup` callbacks when they run, ref callbacks, `log()` from the `solid-equiv` module, disposal |
| `calls` | stub calls with their arguments and `this` |
| `expect` | a spec's tests and `expect()` values |
| `console` | console output (hydration mismatch warnings included) |
| `error` | thrown errors: load, render, a root, an event, flush, uncaught |
| `compile` | one side compiled a mode the other failed to |

Pure phases (an effect's compute function, a memo) are not logged: how often a compiler
re-evaluates a pure computation is not behaviour, and what such a computation does that is
(a `log()`, a stub call) is logged by itself. Only user-facing exports are wrapped, never the
runtime's internal effects, so two compilers grouping bindings differently are not reported.

### Scenarios

| scenario | output | what happens |
| --- | --- | --- |
| `client` | `dom` | render the roots; settle; write `tick` (every stub binding updates); click every element (and `input`/`change` on form controls); write `tick` again; dispose. A DOM snapshot after each step |
| `ssr` | `ssr` | `renderToString` of the roots, then disposal (cleanup order) |
| `ssr-hydratable` | `ssr` + `hydratable` | the same, producing the HTML the hydration runs start from |
| `hydrate B/B vs A/A` | `dom` + `hydratable` | each side's client hydrates its own server's HTML, then the client steps; B's run is compared with A's |
| `hydrate A→B vs A/A`, `hydrate B→A vs A/A` | | side B's client hydrates side A's HTML (and the reverse), compared with A/A |
| `spec (<mode>)` | the spec's mode | the spec's tests |

Whether A/A hydration reused every element is reported as a **note**, not a difference: some
inputs do not hydrate cleanly on either side.

The runner's own wrappers (stubs turned to text on their way into `insert` and `escape`) keep
what the runtime reads on the values they wrap: a hydratable hole's accessor carries the `$s` tag
`scope()` gives it, which makes its insert's effect an owner with a hydration id, as the server's
scope reserves one. Dropping it shifted every later id on the client (lowered `<Show>`s, and the
elements after them, failed to hydrate on both sides).

A case that never finishes (a synchronous loop, or a microtask loop that grows until the worker's
1 GB heap limit) is **not comparable** and reported as such, not as a failure.

### Fix checks (`FixRun`)

`solid_fuzz::fixes` runs a source and the same source with a lint fix applied, both compiled by
this compiler (`Config::fix_check`). One build's server and client always come from one source,
so each client hydrates only its own server's HTML (no `A→B`/`B→A`), and keys are normalized.
What only stands for the harness's stubs is made to read the same both ways: a stub behaves as
its two-item array under array methods and index reads (`items.map(f)` and `<For
each={items}>` render the same items at the same paths); the runtime's own components (`For`,
`Show`) are not logged as component bodies; a callable stub escaped on its own, or an object stub
a `memo` or a built-in's result yields, is its text. Only what the runtime writes is masked: the
hydration keys of its `_hk`/`data-hk` attributes and of the serialized resolvers
(`_$HY.r["…"]`) read as `#`, and a function stringified (into an attribute, the server's HTML)
reads as `[function]` at the source (`Function.prototype.toString` during the run, native code
aside); a literal attribute value or text is compared as written.

What a fix may change is compared exactly otherwise:

- `calls` is a multiset, each call counted exactly (a render-time `props.init()` run twice is a
  difference). Under a contract that declares `reads` (`FixCase::reads_once`: a fix that reads a
  prop where it is used) a call with no arguments made while rendering (a stub getter's read)
  counts once however often it ran (a read moved into a tracked scope runs it more often, which
  is not behaviour); a call with arguments, and any call a dispatched handler makes, still counts
  each time, so a handler run twice, a new call, or one with another `this` or arguments is a
  difference. Unless the contract declares `order` (`FixCase::calls_ordered`), the calls (but
  for such reads) must also come in the same order. Plain-data arguments (primitives, plain
  objects and arrays of them, three levels, getters read untracked and unlogged) are described by
  value (`{"id":1}`), anything else by its shape. Counted in maps: linear in the entries.
- **After the events** (`FixCase::after_events`, #146): under `FixRun::first_render`, the run's
  DOM once every event was dispatched and the runtime applied the updates they made
  (`dom after events:`), for a fix whose rows must show what the original's show after an
  update (`solid/prefer-for`: a `<For>` row kept where `.map` made it again).
- **The first render's DOM to the handlers** (`FixCase::first_render_dom`): under
  `FixRun::first_render`, a contract that declares `dom-reads` has each attribute and text node
  of a native element the runtime's updates (`flush`) wrote set back to what it held before the
  next event is dispatched (the DOM's own methods, taken before any module runs), so a handler
  reads the DOM the first render and the handlers left, not the update the fix is for
  (`solid/no-destructure`: `title={props.open ? "a" : "b"}` read as `e.currentTarget.title`).
  Never on or in a custom element, for `open`, `src`, `href`, `value`, `checked` and the like,
  or in a run whose code made a `MutationObserver` (a restore would run its code). Inserted or
  removed nodes, unreflected properties, and everything a handler reads outside the DOM stay as
  the update left them.
- **The whole document** (#58): each DOM snapshot also logs the run's document outside its
  container (`<#container>` in its place) when it is not what it was as the container was
  attached: a `<Portal>`'s content wherever it mounts (`body`, `document.head`,
  `documentElement`, an element before the container), `document.title`, what a ref writes on
  `body` or `<html>`. A `<Portal>`'s `mount` read as a detached element is logged too, its tree
  whole (`detached:`). A built-in property no attribute reflects (`indeterminate`, `volume`,
  `srcObject`, …) and an expando (`prop:x={…}`) holding an object are described by class and
  content, three levels, accessors unrun, with an identity numbered per run (`#1Stream{id:1}`),
  so another object that prints the same shape, or one object shared where two were, differs.
- Every difference carries `digest`, a hash of its category's whole entries on both sides (in no
  order for multiset calls): a pinned difference is that difference exactly.
- **Events**: the runner sees every event a run binds (`addEventListener` on any node, the
  runtime's delegation included), and the update step gives each element (the first 64) a
  click, `input`/`change` on a form control, then every other bound event, in name order. A call
  a dispatched event makes is logged with the event and the element (`(on dblclick <i>#2)`), so
  a handler moved to another event or element differs although `calls` has no order.
- Every function listener a run binds is wrapped, so what it throws is logged (`error listener
  <event> <tag>#n`; jsdom swallows a listener's error in a window-less document), and each
  dispatch logs the handler's own DOM writes (a `MutationObserver`'s records taken before the
  runtime's update: `dom write (…)`).
- `first_render`: no update step; the elements are given those events on the first render's
  state and the `calls` and `error` entries that makes are kept, with what the handlers did
  themselves (their console output and DOM writes); what renders after an update is the fix's
  declared difference.
- `FixCase::absent_props`: the client also renders every root with no props (each
  `undefined`), compared where the original renders that without an error: the else branches
  and defaults a stub (always there, always truthy) never reaches.
- `FixCase::renames` (`FixRename`): both sides read the props a fix renames as the rule says
  they mean, on the elements whose edits rename them only, so a correct rename compares equal and
  nothing else is excused. Both sources mark each such element (`data-equiv-fix="<names>"`, the
  props its edits rename; left out of what is compared), and every rename applies to a marked
  element's listed names: an attribute read as another name or left out (`classname` as `class`,
  `key` gone) in the DOM and HTML compared (`serialize.cjs`, the bytes by one pass over the
  tags); a prop or attribute given a handler bound as the listener for the rule's event
  (`onclick={fn}`: `click`; `onDoubleClick`: `dblclick`) through the runtime's own `addEvent`
  (`setAttribute`, a spread's sources, a listener bound by name renamed by the event hook); the
  handler attribute the server writes, and a spread's constant `onClick="code"` as the attribute
  `onclick`, left out of the server's HTML on both sides (the client compares them).
  A style object's key renamed (`FixRename::style_renames`: `fontSize` to `font-size`, marked
  `style style:fontSize`) is read one way only (each run knows its side): the original's
  declaration block whole, from the element's own CSSOM (names, values, priorities; no scratch
  copy), failing as `!already writes` when it holds what the destination writes (the run's CSS
  engine names that: the block of `to: inherit`); the fixed side's block without what the
  destination writes; the original's HTML bytes with that one declaration's name changed; and
  every `setProperty`/`removeProperty` the run's code makes logged (`hookStyles`), the key
  under its new name. A declaration jsdom's CSS parser drops though a browser may apply it (a
  value it rejects, `color: light-dark(…)`; a hyphenated property it does not know) is read from
  the attribute's text, `?name:value`, beside the block (not a camelCase key's text: no browser
  has that property). A style string's object form declares nothing: `style` is compared as
  written.
  An import the original does not link (`FixRename::imports`: `(module, name, meant module,
  meant name)`, `solid_fuzz`'s `Renames::Imports` for the host-only fixes of `solid/imports`
  and `solid/removed-api`) is read as meant on the original's side only: its `require` of the
  runtime's module gets that module with the name bound to the meant module's export
  (`run.cjs`, `renamedModule`), every other name the module's own. Unread, the binding is
  `undefined` (the runner loads modules as CommonJS, so the unlinked import runs).

A scenario the original fails on its first render (an error logged before its first
observation: the mount's DOM, the server's HTML, the hydrated DOM) is not compared (a note);
the others are, and an error after that first observation is compared like any entry. The runner
reports `stats.errored` only when no scenario was compared: such a pair is not comparable.

## Validation

### The pairs (`pairs/`, `cargo test -p solid_equiv --release -- --include-ignored`)

Each pair has `a.<ext>`, `b.<ext>`, optionally `b.server.<ext>` (what side B's SSR modes compile
instead), and `expect.tsv`, the exact `scenario<TAB>category` differences the harness must find.
The negative cases port the solid-optimizer experiment's repros
(`docs/experiments/solid-optimizer/README.md` §3), B written as the optimizer transformed A:

| pair | change | found |
| --- | --- | --- |
| `f-this-receiver` | `props.greet()` → `(obj.greet)()` | `this` text in the client, SSR and hydrated DOM; the inlined component's body no longer runs (`order`) |
| `g-effect-order` | inlined bodies hoisted to the host top | `order` in the client, SSR and hydration; shifted hydration keys break cross-build hydration both ways |
| `b2-cleanup-owner` | `onCleanup` memo inlined into the attribute | SSR disposal order (`B2 cleanup` after `B memo cleanup`), as the experiment saw; client and self-hydration equal; shifted keys break cross-build hydration |
| `k-env-divergent-fold` | B's server folds a `<Show>` its client keeps | B/B and B→A hydration throw and stop updating; A→B is fine |
| `equal-static-text`, `equal-show-lowered` | a folded child; `<Show>` vs the conditional it lowers to | equal |
| `equal-attribute-order` | attributes in another order | only `html-bytes` |
| `show-truthy-swap` | `<Show>` lowered vs kept (a local alias), `when` from one truthy value to another | only the component's body (`order`) and its hydration keys: refs, component bodies and cleanups run once on both sides (`console`) |
| `show-halt-effect-order` | the same in a `<For>` row, while a sibling root's insert throws in the update's flush | as above, plus tick 1's DOM after self-hydration: the throw halts the reactive system and drops the rest of the effect queue; the lowered rows' label inserts run before the throwing insert, the component's after |
| `equal-module-this-capture` | module-level roots reading `this`, and the `undefined` it is there | equal (before the fix: SSR's TDZ error, the client's undeclared `_self$`) |

The other tests: A/A on the DOM probes is equal; `lowerShow` on and off renders the same client
DOM, and each build hydrates its own HTML the same (elements reused, DOM, errors, console; one
named exception, `dom-show-nested.tsx`'s halted flush, which `show-halt-effect-order` pins);
side specs parse.

### Recorded results (2026-12-01, macOS arm64, 8 workers)

**A/A** (this compiler on both sides), conformance + probes: 1,288 cases (592 modules, 696
runtime specs), 6,504 runs, **0 different**, 2 not comparable (`refresh-signature-syntax.tsx`:
an infinite loop when run; `lazy-edges.tsx`: a `lazy()` created in a child accessor re-creates
itself forever), about 22 s. Corpus: 3,542 modules, **0 different**, 18 s. Three repeated runs
gave the same result. Coverage on conformance + probes (side A): 386 modules rendered a
non-empty DOM, 118 changed it in an update step, 269 hydrated with every element reused, 49
failed to load (they need a free name at their top level that a stub cannot stand for, or read
unvendored files); the specs ran 4,118 tests (1,675 pass against the published 2.0.4 runtime;
the rest pin unreleased runtime behaviour, which is the same on both sides) and compared 7,192
`expect` values.

**This compiler against the official `@solidjs/compiler` 2.0.3**, conformance + probes: 1,221
behaviour-equal, **69 different**, 2 not comparable; every difference is on an input with an
allowlisted code difference (none where the entry's outputs are canonically equal). Corpus:
3,542 of 3,542 behaviour-equal (its only code differences in these modes are 4 hex integers and
1 SSR temp, all equal in behaviour). By allowlist reason (the reason `official-allowlist.tsv`
gives an input's first matching code difference):

| reason | inputs | equal | different | does the behaviour difference match the reason? |
| --- | ---: | ---: | ---: | --- |
| oxc 0.160: hex integers; a comment after a `case` label | 6 | 6 | 0 | yes: equal |
| oxc 0.160: lone surrogate as WTF-8 | 1 | 0 | 1 | yes: the text holds U+FFFD on one side and the surrogate on the other |
| batch 1 step 1 (TSRX keeps its spans) | 11 | 10 | 1 | yes: `tsrx-static-markers.tsrx` honours `/*@static*/` (upstream clears it and stays reactive) |
| batch 1 step 2 (TSRX built-in shadowing) | 5 | 1 | 4 | yes: the `tsrx-shadow-*` inputs call the user's binding where upstream calls the built-in |
| batch 1 step 16 (SSR temps declared where read) | 16 | 2 | 14 | yes: upstream reads undeclared temps (`ReferenceError`), this compiler renders |
| solid-equiv finding: a module-level `this` capture before the setup that reads it | 11 | 1 | 10 | yes: upstream throws at load (an undeclared `_self$` in the DOM, its TDZ in SSR), this compiler renders |
| batch 1 steps 5/6, batch 2 steps 9/10, batch 4 follow-up B, textarea, SSR `children` object, batch 5 (C4, `this` in parameters), batch 6 step 2b | 20 | 20 | 0 | yes: equal |
| batch 2 step 7 (bare `this` ref) | 2 | 1 | 1 | yes: upstream assigns to a constant (`TypeError`) |
| batch 2 step 8 (a hole's marker) | 3 | 2 | 1 | yes: upstream inserts before an undeclared marker |
| batch 3 step 1 (`prop:` names) | 1 | 0 | 1 | yes: upstream's output does not parse (`Invalid assignment target`) |
| batch 3 step 2 (member tags; operand parentheses) | 3 | 1 | 2 | yes: one compile error; upstream's printer drops parentheses and the output does not parse |
| batch 3 step 3 (folded text ends a run of holes) | 2 | 1 | 1 | yes: child order |
| batch 4 follow-up A (optional component refs) | 7 | 0 | 7 | yes: 6 compile errors here; `dom-ref-optional-kept.tsx` calls the ref upstream drops |
| batch 4 step 12 (several option values) | 2 | 0 | 2 | yes: SSR selection |
| batch 4 step 13 (`import`/`export` not at the top) | 4 | 0 | 4 | yes: compile errors here |
| batch 4: `&&` with JSX in its left | 3 | 0 | 3 | yes: upstream builds the JSX twice, which shifts hydration keys (and breaks cross-build hydration) |
| batch 4: JSX element as an attribute value | 1 | 0 | 1 | yes: upstream does not compile it |
| batch 4: `<Show>` callbacks keep the component | 4 | 1 | 3 | yes: only the `<Show>` body (`order`) and hydration keys; the same DOM |
| batch 4: objects with methods/accessors; static values by scoping | 5 | 2 | 3 | yes: upstream loses a getter's style, a method, a scoped value |
| batch 5 C5a-b, C5d | 2 | 0 | 2 | yes: upstream's undeclared temps |
| batch 6 steps 1 and 2 (kept as written) | 5 | 1 | 4 | yes: a folded empty child (upstream's output fails to hydrate its own HTML); a user binding shadowing a built-in is called; a class key without text |
| batch 7 (static values by one rule) | 3 | 2 | 1 | yes |
| `solid/option-value-jsx` | 3 | 0 | 3 | yes: compile errors here |

The reasons are the allowlist's, each the precise entry for its difference: broad entries (the
hex integers, the TSRX spans) once matched first and gave five inputs another input class's
reason (fixed in the allowlist; `the_allowlist_gives_precise_reasons` pins it).

Outcomes of the first run's findings:

- **`ssr-stolen-setup-capture-declarator.tsx`, SSR (ours):** a module-level root wrapped in its
  `this` capture wrote its SSR temps before `const _self$ = this;` (a TDZ `ReferenceError`), and
  its DOM setup outside the capture's arrow (an undeclared `_self$`). Fixed: both go in the arrow
  after the capture (its own allowlist entry: upstream and Babel write the broken order; the pair
  `equal-module-this-capture`).
- **`universal-declarators.tsx` (JSX in a non-DOM tag's attribute) and `dom-show-callbacks.tsx`
  with `lowerShow` on:** a harness bug, not the compilers'. The runner's `insert` wrapper dropped
  `scope()`'s tag, which shifted the client's hydration ids (above). With it fixed both hydrate
  every element with either compiler; the attribute's `a="[object Object]"` is what Babel writes
  too (the server renders the JSX value as no node; the client sets it to the element's text on
  its first update).
- **`dom-show-nested.tsx` with `lowerShow` on and off:** after self-hydration, tick 1 updates the
  lowered `<Show>`'s labels and not the component's. Both builds' flushes throw at the same root
  insert (a stub object inserted as a node) and halt the reactive system; the runtime drops the
  rest of the effect queue, and the lowered rows' label inserts are queued before that insert,
  the component's after it (traced in `runEffect`). Not a `<Show>` difference (with no throw both
  are equal, truthy-to-truthy `when` included) and the same upstream (official 2.0.3 and the
  Babel plugin lower identically): accepted, pinned by `show-halt-effect-order` and
  `show-truthy-swap` (`docs/upstream-sync.md`, "Behaviour notes").

## Invariants

- Dev-only: never a dependency of the shipped host.
- A/A is equal: a difference with the same compiler on both sides is a harness bug
  (nondeterminism or a leak between runs), never accepted.
- Free names come from sources, never from outputs.
- Every pair differs exactly as its `expect.tsv` says.

## Tests

`cargo test -p solid_equiv` (unit: roots, free names, spec modes, side parsing).
`cargo test -p solid_equiv --release -- --include-ignored` adds the Node-backed tests (pairs,
A/A on the DOM probes, an option on and off, the render facts' agreement, and
`tests/evaluation.rs`: the evaluation fact and closed data (FACTS2 E + D) against an evaluation
counter under Solid 2.0.4 in DOM and hydration, seeded with the #33 reviews' rev5/rev6 probes
the reproducers of PR #68's review and a generator over the fact's leaf kinds, the class-string
combinators and every conversion: one source is written at a time, `No` evaluates once per
mount, `Yes` re-runs in the phase that writes its evidence's own source, and `Calls::data` is
asked directly (closed data evaluates once); `tests/printed.rs`: the printed text table,
FACTS2 P, every answer rendered in DOM, SSR (read back through the HTML parser) and hydration,
and held again after each of four updates of the probe's signal; `tests/pure_writes.rs`:
`solid/no-write-in-pure-computation`, the Solid component prop table and `Calls::runs`, FACTS2
S, against Solid 2.0.4's development build through `runner/dev_writes.cjs`, the #10 merge
gates' probes: every reported write throws `REACTIVE_WRITE_IN_OWNED_SCOPE`, every table cell is
read in the phase it says (while the element is built, on demand, never) and observed or not
as it says, and every function `When::Now` runs only while its holder does);
`tests/modes.rs`: the mode facts (FACTS.md M, `solid_semantic::modes`) against Solid 2.0.4
through `runner/modes.cjs`: each probe compiled in DOM, DOM-hydratable and SSR mode, the
clients run in jsdom on `@solidjs/web`'s browser entry, the server in Node on its server entry;
every `Runs` mark ran in that build's runs and no `Never` mark ran, seeded with the reachability
findings FACTS.md lists (pr10 §2, sol-pr19, rereview-opus-pr19 N4, rereview-sol-pr19 §7,
sol-pr21 P1, sol-pr22 P1, sol-pr26 P1, sol-pr76 §1, §3, §6 and the shapes that share their
causes) and a generator over condition shapes (29 conditions, 17 shapes, every pair nested),
each in production and in development (the package condition, `NODE_ENV` and this compiler's
`dev`); a probe that goes on after its module's evaluation sets `globalThis.done`, awaited
before the marks are read. `the_review_matrix_agrees_with_the_runtime`: sol-pr76's 402
modules (`tests/modes-review-pr76.matrix`), every `Never` in every run that completes.
`native_controls_agree_with_the_engine` (`runner/native.cjs`): the shapes esbuild rewrites (a
function declared in a `switch` case, sol-pr76 §2), run by the engine as written;
`tests/server_captures.rs`: the server-function capture check's dead-code proof through
`runner/captures.cjs`: every accepted server function that names a variable of the function
around it is extracted by `transformDirectives`, registered and called in Solid 2.0.4's
server-function registry, in production and development, with the built-ins intact and
replaced, and never reads it; each rejected one's control does;
`tests/server_bubbling.rs`: the server-function pass's rewrite of function declarations
(#74, #89: a function or a server function declared in a `switch` case, a discriminant that
reads a hoisted name, an `eval` that could read the discriminant's generated binding, a name a `var`, a parameter or another declaration also binds, the
exports TypeScript erases; #193: a helper declaration a module of an import cycle calls before
this one runs, or the module assigns, or a TypeScript namespace merges into, a server function
the module assigns; and the bails: #177, `eval`, `with`, #197's classic scripts) through
`runner/server_modules.cjs`, which loads each module as an
ES module in Node with no bundler (esbuild rewrites a case's function declaration itself),
beside the untouched modules of its import cycle when it has one, and
Solid 2.0.4's own server or browser build: the server build behaves as the module as written
(its references called in a request event), and the client build's references carry the same
ids;
`tests/client_removal.rs`: client dead-code removal (#206) through the same runner: a
binding only a server function reads, in every pattern position beside a helper the client still
calls, built for the client and the server, in production and development, as JavaScript and
TypeScript; each build behaves as written and the client build never loads the server-only module;
`tests/server_extraction.rs`: the default-exported server functions (#204: an anonymous
`export default async function () {}` among them) through `transformDirectives` then the JSX
transform in all four modes, production and development, via `runner/server_results.cjs`: no
server body in any client output, the client's ids are the server's, and a client call goes
over the wire to the registered function; the shapes it cannot extract (a default export's
method, #205's CommonJS exports) are errors in both builds;
`tests/style_prop.rs`: `solid/style-prop`'s verdicts against what the DOM, SSR and hydration
leave, each string's fix as an unread pair, and `the_fixes_hold_in_a_browser`, which reads the
server's markup of each fix (the rule's, and the ones it refuses, applied by hand) in a real
CSS engine: `SOLID_EQUIV_BROWSER=<path to a Chromium>` (headless, `--dump-dom`; without the
variable it checks nothing and says so: jsdom knows no alias, no escape and few shorthands);
`tests/jsx_no_script_url.rs`: `solid/jsx-no-script-url`'s verdicts against Solid 2.0.4: each
probe's every attribute, its element's `namespaceURI` and the protocol Node's `URL` parses it
to, in the fresh DOM, the server's markup (the hydrating client's container before it hydrates)
and the hydrated DOM: a reported probe holds a `javascript:` URL in a URL sink, a silent safe
one holds none, a silent missed one is a documented false negative (the reviews' reproducers
and the implementer checklist's B and C probes among them);
`tests/no_boolean_enumerated_attribute.rs`: `solid/no-boolean-enumerated-attribute` and
Solid 2.0.4: 26 probes run by `runner/modes.cjs` (DOM, hydratable DOM and SSR, production and
development: `el.draggable` on the clients, the server's markup through HTML's algorithm) and
through the harness's hydration; each reported probe leaves the other state everywhere, each
agreeing one the same, and the rule's verdict is the probe's under a host that does not hydrate
(silent where it may: sol-pr22 and sol-pr22-r2's reproducers among them);
`tests/no_innerhtml.rs`: `solid/no-innerhtml`'s verdicts against Solid 2.0.4 (DOM, SSR,
hydratable SSR, hydration): a payload routed through every source the module does not write
reaches the fresh DOM, the server's markup and the hydrated DOM exactly where "dangerous" is
reported, under every literal type a program can give it (an assertion, an annotation over
`any`, a typed function, a generic, an overload, an enum, `as const`, a JSDoc cast: `.tsx`
probes); every reported conflict's DOM and server markup differ (`""` and `null` beside
children that print among them) and the agreeing shapes' do not (the same markup as the
children write); each `textContent` fix runs as a pair with no difference and each refused one
(applied by hand) differs, a `ref` on the element, an ancestor or a sibling that sees which
property is set among them; React's form is the `[object Object]` attribute everywhere and has
no fix; sol-pr20's and sol-pr20-r2's reproducers among the 113 probes;
`tests/no_single_arg_create_effect.rs`: `solid/no-single-arg-create-effect` and Solid 2.0.4's
builds: 20 probes, each run by `runner/modes.cjs` (DOM, hydratable DOM and SSR, production and
development: which build's runs throw is the probe's declared outcome) and against its twin with
the effect filled in the harness's scenarios (the client hydrating the server's HTML included);
the rule's verdict under a client, a server and an unknown build is the probe's, and a reported
call throws whenever that build runs it (gate-pr23 A's guards and server helper, sol-pr23 P1,
`@solidjs/signals` in either build, the documented false negatives); and the project host's
premises (`runner/entries.cjs`, opus-pr23-r2): the entry of `solid-js` that Node, Bun and
esbuild load for 20 platform and condition rows against `Build::of_resolution`, and a `paths`
alias to a compatibility module with its siblings (`baseUrl`, an extended config, a linked
directory, a package installed under the name, a `browser` field), which a browser bundle
follows without throwing and the rule leaves alone;
`tests/no_module_scope_reactive_primitive.rs`: `solid/no-module-scope-reactive-primitive` and
Solid 2.0.4's server build (`runner/requests.cjs`): each probe compiled in SSR mode, its module
evaluated once and two requests rendered after each other, in production and development; a
probe leaks when request B's HTML differs from a fresh evaluation's. Every report leaks; the
silent probes are guarded writes (no leak) and the rule's documented misses (leaks: an updater,
a store's draft function, a constant, an exported writer, a component between the export and
the writer, a flow's children, code after a `switch` on data). A store's value write is no probe: the server setter throws on it;
`tests/no_restated_default_options.rs`: `solid/no-restated-default-options` and Solid 2.0.4's
defaults table (`solid_semantic::defaults`): each reported shape against its fix as a pair
(DOM, SSR, hydration, `lowerShow` on and off: no difference, no error logged), each important
silent one against a removal by hand (a difference: `Match`, a lowerable `Show`, `__proto__`, a
spread, a value that is not the default, `loadingValue`, a sibling getter or method that reads
the options object, a default `Object.prototype` supplies), each reported probe held to its
exact number of fixes, and the options in the development
build through `runner/dev_writes.cjs` (`ownedWrite`'s refused write);
`tests/imports.rs`: `solid/imports` through the project host over the installed packages
(`solid_project`, `solid_resolve`, as `solid-check` loads them; browser and node platforms),
each probe then linked by Node as an ES module: every report fails to link before its fix, every
fix links to the preferred module's own export, every silent re-export links to the same
binding; then 30 projects where a loader could load or run something else than the checker read
(sol-pr34: `paths`, a `.ts` sibling, a workspace package, CommonJS behind a star, conditions,
`browser` fields, two installed copies, configs that emit JavaScript, ...), each run under plain
Node, `--conditions=browser` and `--conditions=development`: a report never links under any, a
fix links under all, and what each silent project actually does is asserted; and a ladder of
shared stars answered in steps linear in its modules; they need `pnpm install`.
The gate (CI's `solid-equiv` job, about 25 s per run on 4 workers): `cargo run -p solid_equiv
--release` (A/A, conformance + probes) and `cargo run -p solid_equiv --release -- --official <dir>
--expected crates/solid_equiv/official-expected.tsv`. The corpus (3,542 modules, about 20 s per
run here) is the manual `solid-equiv on the corpus` job (`gh workflow run ci.yml`).

Debugging: `--dump` prints every run's log; `SOLID_EQUIV_TRACE=1` names each run and test on
stderr; `SOLID_EQUIV_SAVE_CASE=<file>` keeps the last request a worker got, to replay it with
`node crates/solid_equiv/runner/worker.cjs < <file>`.
