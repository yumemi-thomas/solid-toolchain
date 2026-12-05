# `no-write-in-pure-computation`

Added 2026-12-03 (`crates/solid_check/src/rules/no_write_in_pure_computation.rs`),
eslint-plugin-solid 0.20.1's rule of the same name, **rebuilt on the call-graph facts**
(`solid_semantic::calls`, PR #36) after PR #10's review: a signal's or store's setter called in
a pure owned scope, where Solid 2.0.4's development build throws
`REACTIVE_WRITE_IN_OWNED_SCOPE` (`setSignal` and `storeSetter` reject a write while an owner
runs, outside a ref callback or a disposal). Report only: where the write belongs (the initial
value, a derivation, the effect half, a handler) is the author's choice.

It reports only what the facts' confident core proves: the scope, the setter, `Reach::Yes`
from the scope to the write, and (#105) that the client build, the one that throws, loads the
module, creates the scope and runs the write. Anything they leave unknown is silent.

## What it reports

```tsx
import { createSignal, createStore, createMemo, createEffect } from "solid-js";

function Counter() {
  const [count, setCount] = createSignal(0);
  const [state, setState] = createStore({ ready: false });
  setCount(1);                                                // reported: component setup
  const double = createMemo(() => { setCount(2); return count() * 2; }); // reported: memo
  createEffect(() => { setState("ready", true); return count(); }, (v) => setCount(v));
  //                   ^ reported: compute half            the effect half: not reported
  return <button onClick={() => setCount(count() + 1)}>{double()}</button>;
}
const app = <Counter />;  // rendered here only (an exported `App` rendering it: silent, below)
```

- **The scope is proven.** A function literal given in place (parentheses aside) to a proven
  `createMemo` (`Role::Compute`); or to a proven `createEffect` or `createRenderEffect` whose
  effect half is a function literal written in place too (the compute half). Or a component: a
  function rendered by a tag naming its own binding (`Rendered::Written`: a function
  declaration or a `const`, under Solid's JSX), that does not escape and that no site runs but
  those tags. In development every tag's `createComponent` runs the setup in a new root
  (`observedComponent` → `createRoot`), whatever runs the tag, so the setup always has an owner.
- **The setter is proven.** The second element of the standard `const [x, setX] = …` tuple
  (`PrimitiveCall::setter`) of a proven `createStore` (`storeSetter`'s guard has no exemption);
  or of a proven `createSignal` whose first argument is provably not a function
  (`PrimitiveCall::value_first`: a derived signal's setter is `setMemo`) with no options, or an
  object literal of plain, statically named properties that leaves `ownedWrite` off
  (`ownedWrite: false` written as the literal is allowed). Called directly by that name.
- **The write is reached in the scope.** The call is in the scope's own body: `Calls::region`
  answers `Reach::Yes` for the scope itself ("runs whenever execution reaches the site"; never
  for an `async` function, a generator or a function in a derived class's constructor), and
  the call is not inside JSX the scope holds (the compiler defers it: a component's prop is a
  getter the child may read in a handler). Not in a component's parameter list: a default
  there never runs (`createComponent` always passes props).
- **The build is the client's** (#105). Solid 2.0.4 throws only in its development build in
  the browser: the server build and production run the write (`pure_writes_reach`, below).
  The host must prove the client build loads the module (`CheckCx::loads`: a DOM compile's own
  build, a project with no server render on a browser platform; where a project's build is
  unknown for want of its module graph, the report waits on that graph, `Ask::Loaded`). An SSR
  compile, a project on Node, a test runner's module (Vitest's `environment: "node"` loads
  Solid's server entries), a universal renderer, conditions that pick different entries, and a
  host that does not say are silent.
- **The write runs in the client build** (#105: the mode facts, `CheckCx::reach`, with C3's
  reach through the call graph). `Run::Runs` there: every condition between the scope's body
  and the write folds in its favour, by `isServer` from `@solidjs/web` (by name, through its
  namespace, or a re-export the host proves), `window`/`document`, `import.meta.env.SSR` where
  the host attests Vite (`DEV`/`PROD` where it also knows `dev`), constants and abrupt
  completions. Everything else is silent: `Never` (under `if (isServer)`, after the client's
  `return`), and every `Unknown`, runtime data among them, since a flag imported from another
  module may be the build's own (`if (isServerSide) setX(…)`). A conditional write
  (`if (props.eager) setStore(…)`) is therefore silent.
- **The scope is created in the client build.** Some chain of sites runs it from the module's
  own code, each site `Run::Runs` in the client build where it is written (`Calls::sites_from`,
  one pass per module): a component rendered only under `isServer ? <Row /> : null`, a memo in
  a helper only the server calls, or a scope created under a condition the facts do not decide
  (a `Show`'s children, `import.meta.env.SSR ? <Row /> : null` unattested) is silent.
- **Nothing before it may complete abruptly in the client build** (#105 review). `Run::Runs`
  claims nothing of a call before the node: `assertServer(); setD(1)`, where `assertServer`
  throws unless `isServer`, runs the write in no build. On the chain of sites that creates the
  scope, nothing in a function's own code before the next site, nor in the scope before the
  write, may be anything not proven to complete normally there, and neither may sit in a loop
  or a `catch` clause of its function (see below).
- **The scope is created only by the module's own code.** Solid 2.0.4's guard stands down while
  an owner is disposed (`disposalDepth > 0`: `onCleanup` callbacks and the cleanups effects
  return), so a component or memo created there writes freely. Every site that creates the
  scope (the call its compute function is given to, the tags that render it) and every
  function enclosing it, up to the module, must be out of reach of every function that escapes,
  through any site of the module (`Calls::escapes`, `Calls::sites_from`): another module may run
  an escaping function from its own cleanup, and a cleanup registered here is itself passed or
  returned. No site may sit in the props or children of a component other than Solid's own
  `Show` or `Switch` (with a `Match` element written directly among its children, not inside `{…}`), and those only directly among a native element's children (`Site::props`): the compiler makes them getters
  (`get children() { return createComponent(Bye) }`) that the component reads where it likes,
  its own `onCleanup` included; a native element's children are created in place. And the
  module references Solid's `onCleanup` (or `cleanup`) nowhere: not by import, alias or
  namespace member (`Calls` gives `onCleanup` no role, so the simplest sound rule silences the
  module).

## What it leaves out, and why

| Left out | Why |
| --- | --- |
| A write in a function the scope holds: an IIFE, `untrack(() => …)`, an array callback, a local helper (`reset()`), a compute function passed by name | The call graph gives no call site `Reach::Yes` (only `runWithOwner(null, fn)`, which runs with no owner, where a write is allowed: checked in the runtime). The old engine's helper fixed point, `await` ordering and array-origin callbacks are gone with it. |
| `createDeferred`, `createProjection`, a derived signal's or store's function, `createOptimistic`, `createOptimisticStore` | No verified role (or setter) in the facts. |
| `createEffect(fn)`, `createEffect(fn, init)`, an effect half by name or as `{ effect }` | The one-argument form throws `MISSING_EFFECT_FN` before computing; Solid 1's `createEffect(fn, initialValue)` is TypeScript's error (review finding 5); a half by name is not proven. |
| A component that is exported, passed, stored, rendered through an alias or `<Dynamic>`, also called directly, a `let`, or declared in a block | It may run outside `createComponent` (another module, a handler) where no owner is open (review findings 1a, 1b, 3). Type-only references (`typeof Toast`) are no uses. |
| An anonymous component-shaped function (object property, array element, return value, `new` argument, ternary branch, `export default`, a HOC's argument) | Same: not rendered by a tag naming its own binding (review finding 1a). |
| Options through a binding, a spread, a computed key, `__proto__`, a getter, or `ownedWrite` set to anything but the literal `false` | `ownedWrite` may be set (the runtime skips its guard). |
| A setter through an alias, a member, a parameter, an import, a `let` tuple | Not the standard tuple's binding called by name. |
| Writes in JSX the scope holds (`<div title={set(1)}>`, `ref={bind()}`) | Deferred by the compiler; a native element's are in a render effect, a component's are its own to read. |
| A scope another module or a cleanup may create: a component rendered by an exported or otherwise escaping function (`export const App = () => <Counter />`, `render(() => <App />, el)`), a memo in an exported hook (`useFlag`) or in a function one calls, anything declared inside an exported function, a component tag in a cleanup or an effect's returned cleanup | Created while an owner is disposed, the scope's writes never throw in Solid 2.0.4 (merge gate B1: p41, p93, p26, p40, `xm`). Only module-level tags and non-escaping callers are proven to create it outside a disposal. |
| A tag or a memo in the props or children of any component but Solid's `Show`, `Switch` and a `Match` directly inside a `Switch` (`<Wrapper><Bye /></Wrapper>`, `<Host farewell={<Bye />} />`, `<Wrapper>{createMemo(…)()}</Wrapper>`, a local `Wrap` handing its children to a foreign registration), at any depth inside it (a native element or a `Show` in between) | The compiler wraps them in getters the component may read in its cleanup, where the guard stands down (merge gate round 2, B4: n8, n8b, n8c, n8d). `Show` and `Switch` read theirs only in their own eager memos (`solid.dev.js`); `For` reads `each`, `children` and `fallback` only when its returned list is first called, and `Match` hands its props to whoever holds it (merge gate round 3, B5), so both count as foreign (a `Match` element written directly among a trusted `Switch`'s children, or a fragment's there, excepted; not one inside `{…}`, which may hand its props elsewhere: merge gate 4, B6); `Loading`, `Errored`, `Reveal` (a disposed boundary re-derives its reveal order's other slots), `Repeat`, `Dynamic` and `Portal` count as foreign. Even `Show`, `Switch` and a fragment's `{…}` are memos whose accessor is their value: trusted only directly among a native element's JSX children, where only its `insert` holds it; elsewhere (a `const`, an argument, a component's top-level return, an array, `{…}`) a foreign cleanup may pull it while an owner is disposed in a flush (merge gate 5, B7). |
| A module that references `onCleanup` (or `cleanup`), or uses a Solid namespace other than through static members | A cleanup here may create any scope of the module (merge gate B1); `onCleanup` has no role in the facts, so the whole module is skipped. |
| A write in a component's parameter default (`function Foo(props = (set(1), {}))`) | Never runs: `createComponent` always passes `props` (merge gate B3, p66). A compute function's default does run (`prev` starts `undefined`), but whether a default runs is runtime data to the mode facts: silent since #105. |
| A write the client build never runs, or that the mode facts do not prove runs there: under `if (isServer)`, after `if (!isServer) return`, `isServer && …`; under runtime data (`if (props.eager)`, an imported flag), an unattested `import.meta.env.*`, `process.env.*`, `isServer` from a module the host does not prove re-exports `@solidjs/web`'s (`solid-js/web`, `./env`), a getter, a fold through a built-in a program may replace (`String(isServer)`) | The server build never throws this error, and only `Run::Runs` proves the client build runs the write (review finding 2, #105). A module that merely mentions `isServer` is no longer skipped: its client-side writes are reported. |
| A scope created only on the server's side or under a condition the facts do not decide: `{isServer ? <Row /> : null}`, a helper only `if (isServer)` calls, `<Show when={…}><Row /></Show>`, `{on() ? <Row /> : null}` | Its creation is not proven in the client build (#105). Missed reports: a `Show`'s or a `Switch`'s children (runtime data to the mode facts) throw when rendered. |
| With Vite attested and `dev: false`, a module that reads `import.meta` | The mode facts fold `DEV`/`PROD` for the production build, which never throws; the development build reads them the other way (`if (import.meta.env.PROD) set(…)` never runs there). |
| A write, or a site creating its scope, after anything not proven to complete normally in the client build: a server-only assertion (`assertServer()`, `invariant(isServer, …)`), a helper that throws, any call but those below, a getter (`o.x`, `props.x`), a conversion (`count() + 1`, `` `${v}` ``), a global the browser lacks (`process.env`), destructuring, a loop, a `return`, `break` or `continue` the facts do not decide, a binding read in its temporal dead zone, a component or custom element, a native element with a `ref`, a directive, a spread or a dynamic attribute or child; a write or site in a loop or a `catch` clause; a scope a callback creates unless a proven Solid primitive is given it | #105 review: each may throw (or never end) in the client build, and the write then runs in no build. An earlier write in the same scope throws first: the later one is reported once that one is fixed. `setCount(count() + 1)` is silent: the signal's value is converted first. |
| A module the host does not prove the client build loads (an SSR compile, a project on Node, a test runner's module, a universal renderer, conflicting conditions, a host that does not say) | Solid's server entries never throw this error (#105). |
| Server-only code (`"use server"`) | `CheckCx::report`. |
| An opaque module (`eval`, `with`, a classic script) | The facts prove nothing there. |

## Review fixes

PR #10's review (`pr10.md`, at `ca0e2bb`) and the triage (`TRIAGE.md` #10). Every reproducer is
a test in `crates/solid_check/tests/no_write_in_pure_computation.rs`, now silent:

| Finding | Now | Test |
| --- | --- | --- |
| 1a. Anonymous component-shaped functions (object values, array elements, returns, `new` args, ternary branches) reported as setup | Components only from `Rendered::Written` with no escape and only render sites | `anonymous_component_shapes_are_silent` |
| 1b. A type reference blocked the "only called" demotion | The facts count value uses only; a function only called is no component | `type_references_do_not_make_a_component` |
| 2. Writes under `if (isServer)` / after `if (!isServer) return` | Nothing in a module mentioning `isServer`; since #105, the mode facts (`Run::Runs` in the client build) | `server_guards_silence_the_module`, `client_writes_in_a_module_with_server_paths_are_reported` |
| 3. Exported PascalCase function called imperatively from another module | An exported component escapes: silent | `components_that_escape_or_are_called_are_silent` |
| 4. Maintainability (`Declared`, dead `KNOWN` entries, duplicated component logic, `closures` re-derived) | `solid_semantic::purity` (841 lines) is gone: the rule reads `calls` | — |
| 5. `createEffect(fn, initIdent)` reported though TypeScript rejects it | Only a literal effect half | `effect_half_not_written_in_place` |
| The review's other cases (`d_ref`, `j_sw`, `i_effect_ident`, `q.jsx`, `r.tsx`) | Silent | `review_reproducers`, `anonymous_component_shapes_are_silent` |

## Merge gate fixes

The merge gate at `6e30b38e` (`gate-pr10.md`). Each reproducer is a failing test first, in
`crates/solid_check/tests/no_write_in_pure_computation.rs`:

| Blocker | Fix | Test |
| --- | --- | --- |
| B1. A scope created during a disposal (a farewell component rendered from `onCleanup`, `render` from a cleanup, a memo created in a cleanup, an exported hook another module calls from its cleanup) was reported, but Solid 2.0.4's dev build skips the guard while `disposalDepth > 0`: the write never throws | The scope is reported only when every site creating it and every function enclosing it is out of reach of every escaping function (which covers cleanups: passed or returned), and nothing in a module referencing `onCleanup` | `merge_gate_scopes_created_during_disposal_are_silent` (12 shapes, each reported before; the module-level `<App />` and memo stay reported) |
| B2. The JSX containment test scanned every JSX element per write: quadratic (+29, +117, +369 ms at 8k, 16k, 32k) | The walk keeps the JSX depth per function and records no write inside JSX; the JSX list is gone. Whether a scope is created only here is cached per scope (one component with many tags and many writes) | `merge_gate_many_writes_and_jsx_are_linear`, `many_tags_and_writes_of_one_component_are_linear` (8k, 16k, 32k: the 32k run under nine times the 8k run; each failed before at about 16 times) |
| B3. A write in a component's parameter default was reported; `createComponent` always passes props, so it never runs | Writes in a component's parameter list are skipped; a compute function's stay | `merge_gate_component_parameter_defaults_never_run` |

The gate's non-blocking notes are unchanged: a tag or memo inside a `ref` callback,
`createTrackedEffect`, `onSettled` or an effect half (another diagnostic throws first), a lazy
memo never read, and a write after `return`.

## Merge gate, round 2

The gate at `8980badd` (`gate2-pr10.md`). Each reproducer is a failing test first:

| Blocker | Fix | Test |
| --- | --- | --- |
| B4. A tag or memo in a component element's children or props (`<Wrapper><Bye /></Wrapper>`, `farewell={<Bye />}`, `{createMemo(…)()}`, a local `Wrap` that registers a foreign cleanup reading `props.children`) was reported; the compiler makes it a getter the receiver read in its `onCleanup`, so the write ran without a throw | A call-graph fact: `Site::props` marks every site written in the props or children of a component element other than Solid's `Show`, `Switch`, `Match` (round 3: `For` dropped, `Match` only as an element directly among a trusted `Switch`'s children) (proven imports from `solid-js` or `@solidjs/web`, or such a namespace's member). The rule treats such a site, and every function it runs, as created outside the module; `Calls::region` never proves `Reach::No` through one. One counter per function frame in the existing walk: still linear | `merge_gate_scopes_in_foreign_component_props_are_silent` (n8, n8b, n8c, n8d and six close variants, each reported before; `<div>`, `<Show>`, `<Switch>`/`<Match>`, a fragment and a memo in a `<div>` child stay reported); `calls::props_sites_of_foreign_components` |
| B5 (round 3). A `For` (fallback, children, `each`) or a `Match` outside a `Switch` whose value reaches another module's cleanup was reported; `For` reads its props only when its list is first called and `Match` returns its props as is, so the write ran without a throw | `For` dropped from `SOLID_FLOW` (now the prop table `SolidComponent::reads`, FACTS2 S); `Match` trusted only as a direct JSX child of a trusted `Switch` (a flag in the walk's per-frame `Flow`) | `merge_gate_for_and_stray_match_are_foreign` (b1, b2, b9, e3, `<For fallback>`); `calls::props_sites_of_foreign_components` |
| B6 (round 4). A `Match` inside `{…}` among a trusted `Switch`'s children (`{wrap(<Match …>)}`, `{box.m = <Match …>}`, `.map(wrap)`) was trusted; the expression hands its props elsewhere, and a foreign cleanup read them without a throw | `{…}` and spread children clear the walk's `switch_children` flag | `merge_gate_match_in_switch_expressions_is_foreign` (n1, n3b, n31 silent; n6, n40 inside a `<div>` still reported) |
| B7 (round 5). A `Show`, `Switch` or fragment `{…}` whose value (a memo accessor) reached another module was reported; that module's cleanup pulled it while a root was disposed in a flush, the memo recomputed with the guard down, and the write ran without a throw | A per-frame `contained` flag: Solid's control flow is trusted only directly among a native element's JSX children (or a trusted flow's there); a fragment's `{…}` outside one counts as `Site::props`. Missed reports: a top-level `Show`/`Switch` in a component's return (allowed) | `merge_gate_flow_memos_not_held_by_native_elements_are_foreign` (h2, h4, h13, h16, h20 silent; k1, k2, p10, h15 reported) |

## Limits

- **`flush()` in another module's cleanup.** A cleanup that calls `flush()` may re-run this
  module's pulled computations (a `<Show>` that now renders a component tag) inside the
  disposal, where the write does not throw. No module-local fact sees that. In Solid 2.0.4 it
  needs all three of: a disposal outside a flush (a root's `dispose()` called imperatively:
  `flush()` is a no-op while the global queue runs, which is where `Show`, `Switch` and other memo
  re-runs dispose, so the scope is then created after the disposal and throws); a cleanup that
  calls `flush()` synchronously, directly or through a synchronously dispatched event; and
  pending work that creates this module's scope for the first time. The gate found no such
  cleanup in the corpus (the 7 non-test files calling `flush(` do so in handlers, timers or doc
  comments) nor in `@solidjs/signals` itself.
- **Solid's own control flow is trusted by name.** `Show` and `Switch` (and a `Match` element written
  directly among such a `Switch`'s children, not inside `{…}`) imported from `solid-js` or `@solidjs/web` are taken to read their
  children only in their eager memos, as
  Solid 2.0.4's sources do; a bundler alias that replaces them unproves the import
  (`Host::resolves`).
- **Solid's control flow and a fragment's `{…}` are reported only directly under a native
  element.** Each is a memo whose accessor is its value; anywhere else (a component's
  top-level `<Show>` or `<Switch>`, a `const`, an argument, an array, `{…}`) that accessor may
  reach a foreign cleanup, so nothing under it is reported. Proving a component's top-level
  return safe through every tag site rendering it needs value flow through those sites: not
  done (merge gate 5).
- **A module first evaluated inside another module's cleanup.** A synchronous load during a
  disposal (Node's `require(esm)` called from a cleanup) runs this module's module-level tags
  with the guard down, so their writes do not throw. No module-local fact sees how the module
  is loaded; the same class as the `flush()` limit above (merge gate 6).

## Rebuilt on call-graph facts

| Question | Before (PR #10's `solid_semantic::purity`) | Now |
| --- | --- | --- |
| Is this a pure scope? | Its own table of Solid imports and component shapes (`components`), with a demotion for functions "only called by name" | `Calls::callbacks` (`Role::Compute` of a proven primitive) and `Calls::rendered` / `escape` / `sites` |
| Is this Solid's primitive, and its setter? | Import names; `const` aliases followed | `PrimitiveCall::proven`, `setter`, `value_first` (added here) |
| Does the write run in the scope? | Its own synchronous-frame model: IIFEs, `untrack`, array callbacks, helpers to a fixed point, `await` order | `Calls::region`: `Reach::Yes` for the scope itself only |
| Server code | `ServerOnly` extended with `isServer` branches (uncommitted fix) | The mode facts and C3's reach through calls (#105): the write and the scope's creation `Run::Runs` in the client build, in a module the client build loads; `ServerOnly` unchanged |

## Real code

`solid-check` with the default preset (release build, `--no-cache --no-types`) on codeimage
`bba0b86` (1,222 files), smail `bcd543d` (92) and the corpus (5,384), against the old PR's
branch with its review fixes (`bf225f3b`) on the same inputs:

| | codeimage | smail | corpus | in-repo inputs (`checks.golden`) |
| --- | ---: | ---: | ---: | ---: |
| PR #10 (`bf225f3b`) | 0 | 0 | 6 | 1 |
| rebuilt | 0 | 0 | **0** | **0** |
| with the merge gate fixes | 0 (1,222 files) | 0 (92) | **0** (5,384) | **0** |

The old reports, each now silent by design:

| Where | Old report | Why silent now |
| --- | --- | --- |
| corvu `solid-presence/src/presence.ts:62`, `:67`, `:72`, `:74` | `setPresentState(…)` through a helper, inside `untrack(() => …)` in a `createMemo` compute | Through a helper and `untrack`: never `Reach::Yes` |
| solid-devtools `extension/src/panel.tsx:98` | `connect_port()` in a component's body, whose body calls `setPort(…)` | Through a helper |
| solid-start `apps/tests/src/routes/client-only/_component.tsx:7` | `setOutput(…)` in an `export default` component's body | Exported (rendered by another module, which the facts do not see). Its mention of `isServer` no longer silences anything (#105): the same component rendered by a tag of its own module is reported (`client_writes_in_a_module_with_server_paths_are_reported`) |
| `checks.golden`: solid's `web/test/server/diagnostics-server-scenario.spec.tsx:120` | `setCount(1)` in a component's body, in a server render | A function declared in a block (`try`): never a plain binding |

The six corpus reports were genuine under Solid 2's semantics (the old fuzzer's runtime
agreement); they are the price of reporting only what the facts prove. They return when the
call graph proves `Reach::Yes` through calls and cross-module render sites (FACTS.md G).

**Against the runtime** (Solid 2.0.4, `solid-js`/`@solidjs/signals` browser development build,
Node with `--conditions=browser,development`): a write in a memo compute, a store write in a
memo, `ownedWrite: false`, a render effect's compute half and a component's setup through
`createComponent` (with and without an owner) throw `REACTIVE_WRITE_IN_OWNED_SCOPE`; a user
effect's compute half reports the same error through the effect's error path. A write in the
effect half and in `runWithOwner(null, …)` inside a memo does not. The server build never
throws (it warns `SERVER_WRITE` on any write). Checked in: `crates/solid_equiv/tests/pure_writes.rs`
runs the merge gates' probes (controls, B4 foreign props, B5 `For` and stray `Match`, B6
wrapped `Match`, B7 uncontained flow, effect halves, handlers, `runWithOwner(null)`, parameter
defaults) in the development build: every reported write throws; and one probe per cell of
the prop table (`SolidComponent::reads`) the rule's trust rests on.

## #105: the build from the mode facts

The module-level text gate (nothing in a module whose text says `isServer` or `env.SSR`) is
gone. In its place the rule asks the facts three questions, all for the client build, whose
development build is the one that throws: does the host prove that build loads the module
(`CheckCx::loads`), does the write run there wherever its scope's body runs (`CheckCx::reach`
`Run::Runs`, C3's reach through the call graph included), and is the scope created there
(`client_runs`: a chain of `Run::Runs` sites from the module's own code). `Never` and every
`Unknown` are silent: runtime data too, since a condition on another module's flag may be the
build's own.

**Against the runtime**: `crates/solid_equiv/tests/pure_writes_reach.rs` runs 98 marked writes
(`isServer` branches and early returns, its namespace, a module with both paths,
`import.meta.env.SSR`/`DEV`/`PROD` with Vite's replacement, sites under either side,
helpers and chains called on one side, a re-exported `isServer`, aliases and shadowing,
getters, coercion, short-circuits, `switch`, `try`/`finally`, labels, hoisting, data, `Show`'s
children) compiled for the DOM, DOM hydratable and SSR, under the `production` and
`development` conditions, and the rule under five hosts (command line, a project proving the
re-export, Vite attested with `dev` unknown, `true` and `false`). Every write reported under
any host throws in the development build's client and hydratable runs; the server build runs
every write without a throw, in development too; production never throws; and every probe's
reports are the ones it declares (33 reported, 19 silent writes that throw: missed reports).

Missed reports this adds (losing recall is allowed): a write under runtime data
(`if (props.eager)`), a compute function's parameter default, a fold through a replaceable
built-in, an environment test the host does not attest, and a component rendered only in a
`Show`'s or a `Switch`'s children or a conditional's branch.

## #105 review: what may complete abruptly before the write

The review of the first #105 commit found a false positive class: `Run::Runs` claims nothing
of whether a call before the node returns, so a write after a module-local helper that throws
in the client build (`function assertServer() { if (!isServer) throw … }`,
`invariant(isServer, …)`, the same before a site rendering the scope, inside a memo) was
reported under every host, though it runs in no build. The rule now proves the whole way to the
write (`Prefix` in the rule): along a chain of sites from the module's own code, in each
function's own code before the next site (in the scope, before the write), every item is one
proven to complete normally in the client build, or one that build never runs
(`CheckCx::reach` `Run::Never`). Proven:

- literals (a template without substitutions), function literals, `!`, `typeof`, `void`, `===`,
  `!==`, `&&`, `||`, `??`, `?:`, sequences, TypeScript's assertions, array and object literals
  without spreads or computed keys;
- a read of a `var`, a function, a `catch` binding, an import of Solid's or one the
  host proves is `isServer` re-exported (only where the host proves Solid's identity,
  `CheckCx::solid_host`: Solid's packages import nothing of the module, so their bindings are
  initialized before it runs), `undefined`, `NaN`, `Infinity`, `globalThis` (not `window` or
  `document`: the client build's entries load in a Web Worker too, which lacks them); a read
  of, or `=`/`&&=`/`||=`/`??=` to, a `let`, `const`, class or parameter initialized on the
  chain before it (never one declared directly in a `switch` case; a parameter once its own
  default has run: a default reads only the parameters before it, and none of the body's
  declarations); a component's tag counts as such a read (it is read before the props);
- a static member of a Solid namespace, of `import.meta`, and `import.meta.env.*` where the host
  attests Vite;
- a native element whose attributes are literals or event handlers, with text, literal or
  element children; `const [a, setA] = createSignal(…)` (a proven primitive's tuple);
- calls: `createSignal` over a value and `createStore` over an array literal or a plain object
  literal (no options, or a plain object literal: every property `key: value` under a static
  key, no spread, getter, setter, method, computed key or `__proto__`, since Solid reads absent
  options and an inherited getter would run; Solid 2.0.4's `createStore` throws in the
  browser over `null`, `undefined`, a string, a boolean or a number: `STORE_OWNER`, a `WeakMap`
  key); `createMemo(fn)` and `createEffect(fn, effect)` (Solid 2.0.4 catches what
  their compute function throws at creation, with or without an `Errored` boundary, and a write
  after them still throws: dev and prod, at a root and in a component's setup);
  `createRenderEffect(fn, effect)` when both halves are proven (it lets either half's throw
  through); a function of the module (a plain binding's, or an IIFE) whose own code is all
  proven, that is neither `async` nor a generator, with no recursion, a binding it reads from an
  enclosing function counting as uninitialized.

Everything else may complete abruptly and hides what follows: `throw`; `return`, `break`,
`continue` the facts do not fold away; loops; `await`, `yield`; other operators and template
substitutions (conversions); member reads (getters); `new`, tagged templates, `import()`,
spreads, destructuring; classes, decorators, `enum`s, namespaces; every other call (another
module's, a method, a setter, Solid's other primitives); component and custom elements (a
member tag, a spread of props: read before the component runs); any other global. A write or a site in a loop or a `catch` clause of its own function is not
proven to run; a callback creates a scope only where a proven Solid primitive is given it
(`[].forEach(cb)`, `setTimeout(cb)` may never call it); a generator's call runs none of its
body, so no chain enters one.

An earlier write in the same scope throws first, so the later one never runs until it is fixed:
only the first is reported (`pure_writes_reach`'s "an earlier write in the scope": `a`
throws, `b` is never reached).

**Not C5.** The effects oracle (`solid_semantic::effects`, `CheckCx::effects`, merged after
the review) answers the same kind of question, but stops at any JSX (not a step a caller can
accept) and counts a read of a `let` or `const` declared outside the asked range as
uninitialized (only Solid's imports are `ready`): every write through a setter declared at the
module's top and every tag site would be silent. Moving this walk onto it needs a JSX step
callers can accept and a chain-aware `ready`.

**Against the runtime**: `pure_writes_reach` holds the review's reproducers (the four blockers
and a helper that always throws: silent) and the self-review's (an earlier `return` under a
fold, `await`, a getter, `valueOf`, an earlier throwing write, `try`/`finally`, a loop that may
run zero times, a callback never invoked, a generator, a `ref` before and after a component
sibling: the compiled order is the source's), each run in the six builds; the markers there are now assignments to flags of the module, which the rule proves,
not calls.

**Re-review.** Three more ways to a write that never runs, each now silent and held by
`pure_writes_reach`: a component's tag read in its temporal dead zone
(`createRoot(() => <Box />)` before `const Late = …` that `Box` renders: a `ReferenceError` in
native modules, `createComponent(undefined)` in esbuild's bundle), with a hoisted `Box`, a memo in
the late component, a local `const v = <Late />` before `Late`, a spread of props in its dead zone;
`createStore` over `null` or a primitive (it throws in the browser; only an object or array
literal is proven); a default reading a later parameter (`function (p = q, q)`, through an
IIFE, `(p = p)`) or a function of the body. The self-review's: a class's `extends`, a computed
key, a native element's spread, a tagged template, `new`, `typeof` and a default-exported class
read in their dead zones were already abrupt or now read as such; `createSignal` with any options
literal, `createMemo` with any options literal or over a non-function, and a store literal with a
throwing getter all return at creation (run in the browser builds, development and production);
`createOptimistic`, `createOptimisticStore` and `createProjection` are not proven. esbuild's
bundle turns a top-level `const` or class into a `var`, so some dead-zone probes run their write
there (missed reports); native modules throw. Round 3: Solid reads options it is not given
(`createStore`'s `shallow`), so an options literal whose `__proto__` installs a getter threw
before the write; an options literal or a store's seed is now proven only plain (`key: value`
under static keys, no `__proto__`, spread, getter, setter, method or computed key).

## Cost

In process, release build, every source file under the directory (parsing and analysis
outside the timer; the best of 9 rounds, the order of the three runs rotated each round):

| | all rules | all but this one | this rule alone |
| --- | ---: | ---: | ---: |
| the corpus (5,477 files) | 21.8 ms | 17.3 ms | 5.6 ms |
| codeimage (1,227 files) | 4.2 ms | 3.6 ms | 1.0 ms |

A light walk of each module importing `createSignal` or `createStore` (a necessary condition:
a call by name, directly in a function that may be a scope, of a name some `[…, set] = …`
pattern binds) gates building the call graph; without it the rule alone cost 13.5 ms on the
corpus. Whole process (`solid-check <dir> --no-cache --no-types`, the default preset, CPU time,
median of 21 alternating runs): the corpus 607.1 ms on `main` and 606.2 ms with the rule;
codeimage 155.9 and 154.0 ms, within the run-to-run spread (interquartile ranges 59 to 80 ms and
about 10 ms). Nothing changes in compiled output (`crates/solid_diff/tests/checks.rs`).

After the merge gate fixes (whole process, release, `--no-cache --no-types`, median of 21
rotated runs for the corpus, 11 for codeimage, 7 for the gate inputs; CPU time):

| | `main` | rule on | rule off |
| --- | ---: | ---: | ---: |
| the corpus (5,384 files) | 538.3 ms | 530.6 ms | 526.0 ms |
| codeimage (1,222 files) | 131.4 ms | 133.2 ms | 131.6 ms |
| gate input, N = 8,000 (`const eK = <div>{n()}</div>; setN(K);`, N reports) | 9.9 ms | 15.8 ms | 9.9 ms |
| N = 16,000 | 14.6 ms | 26.4 ms | 14.6 ms |
| N = 32,000 | 25.7 ms | 48.8 ms | 25.8 ms |

The rule's own share on the gate input is +5.9, +11.8 and +23.1 ms, linear (it was +29, +117
and +369 ms). Real code is within noise of `main`.
