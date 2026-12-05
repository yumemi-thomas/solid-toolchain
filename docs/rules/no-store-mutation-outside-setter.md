# `no-store-mutation-outside-setter`

A correctness rule (`crates/solid_check/src/rules/no_store_mutation_outside_setter.rs`),
eslint-plugin-solid's id, `error` in `solid/v2` and `solid/v2-strict`. Built on the call
graph's facts; report only.

Solid 2.0.4's store proxy accepts a write only while the store's family is in the open setter's
write scopes (`storeSetter` opens them around its callback) or while a projection's draft
operation runs. Anywhere else the `set`, `deleteProperty` and `defineProperty` traps return
`true` and do nothing; the development build warns `STORE_WRITE_OUTSIDE_SETTER` once per
property. Nothing throws and nothing updates.

```jsx
import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0, flag: true });

setTimeout(() => { state.count = 0; }, 100);                 // reported in the client build
queueMicrotask(() => { delete state.flag; });                // reported in the client build

setTimeout(() => setState((s) => { s.count++; }));           // fine: the draft
setTimeout(() => setState(() => { state.count++; }));        // fine: inside the setter
setTimeout(() => { state.user.name = "b"; });                // silent: below the root
setTimeout(() => [1, 2].forEach((n) => { state.count = n; })); // reported: the array callback runs in the timer
const tick = () => { state.count = 1; };
setTimeout(tick);                                            // reported: `tick` is only the timer's callback
setTimeout(() => helper());                                  // silent: helper may run anywhere
<button onClick={() => state.count++} />;                    // silent: a dispatch may be synchronous
```

## What decides a report

- **The host**: a project host (the CLI, the language server: `Host::ask_redirects`, whose
  resolver the facts read) in a proven client build (`CheckCx::module_build`): `solid-js`'s
  server entry makes a store a plain object. A compile (the Vite plugin, the compiler's
  `checks`) reports nothing: it infers its build from its output, and its bundler may resolve
  the server entry (`resolve.conditions: ["worker"]`) or redirect `solid-js` (a plugin's
  `resolveId`).
- **The store**: the binding `Calls::tracked` says holds a store (`Tracked::Store`): the first
  element of a proven `createStore` or `createOptimisticStore` tuple (the derived form
  `createStore(fn, seed)` included), or a proven `createProjection`'s result. Proven means the
  import binding itself or a namespace member, of `solid-js` or `@solidjs/signals`, with no
  bundler alias and no redirect of the project's own resolver (`CheckCx::solid_host`); nothing
  in an opaque module. Its root is one Solid wraps: a fresh object literal (no `__proto__` key)
  or array literal, or no seed. Solid serves a `markRaw`'d root (or one a shallow store
  ingested, or of an unwrappable class) as is, where the write works.
- **The write**: an assignment (any operator), an update or a `delete` whose target is a member
  of that binding itself, one level deep. The root is always the proxy (a shallow store's
  too); below it a value may be raw (`{ shallow: true }`, a `Date`, `markRaw`), where a write
  works, so deeper paths are not reported.
- **No setter can be open**: the write is in the own code of a timer's callback
  (`Scheduled::Timer`: `setTimeout`, `setInterval`, `requestAnimationFrame`,
  `requestIdleCallback`; `Calls::when`) that no site of the module calls (`Calls::sites`
  empty), not `async` nor a generator, in a module that writes none of those globals (nor
  `queueMicrotask`) and names no global object (`globalThis`, `window`, `self`, `global`,
  `frames`, `top`): a replaced timer (`globalThis.setTimeout = fn => fn()`) may run the callback
  synchronously inside a setter. The callback is written in place, or (fact C4, #83) a `const`
  function used nowhere but as the timer's first argument, registered in the function it is
  declared in. Or the write is in an array method's callback the timer's own code runs (fact
  C4, `When::Now` with no site: a literal given to `forEach`, `map`, … of an array the realm
  made by provenance, a literal or a `const` built so and left alone, outside JSX), nested to
  any depth: it runs only while the timer's callback does. A setter's callback is never walked
  through, so an array callback inside one stays silent.

  A setter's callback, a projection's function, a draft parameter, and every helper a callback
  may call are never these: **the draft write stays silent**.
- **TypeScript**: Solid 2.0.4's `Store<T>` is `T`, so TypeScript accepts a store write unless
  the user's own types reject it. Reported at once where the coverage fact proves the file
  unchecked; in a checked file only where the type layer answers that TypeScript reports none
  of TS2339, TS2540, TS2542, TS2551, TS2704, TS2790 or TS7053 at the target; nothing without a
  type layer. Nothing in server-only code.

## Handlers

A browser's dispatch (user input) starts on an empty stack, where a handler's write is
ignored. But code may dispatch synchronously inside a setter's callback
(`setState(() => button.click())`, `form.requestSubmit()`), and that run's write lands; the
call facts do not know every such call (another module's, a library's), so handlers are not
reported. `solid_equiv/tests/store_writes.rs` runs both.

## Not reported (missed, on purpose)

Deeper paths (`state.user.name = 1`, `state.list.push(1)`), aliases (`const s = state`),
`Object.assign`/`Reflect.set`/destructuring targets, `as` casts on the receiver, every event
handler, a root that is not a fresh literal, timers in a module that may replace them, every
compile host's module, functions a timer calls (but a `const` passed by name only to it), callbacks
other than an array method's on an array the realm made, effects, cleanups, component bodies, the
module body, timers outside a known client build, a store reached through props or an import,
and every write in a checked file with no type layer. Listed in the rule's follow-up issue.

## Evidence

- `crates/solid_check/tests/no_store_mutation_outside_setter.rs`: the stores, the write forms,
  the draft writes, nested functions, roots, hosts, builds, redirects, replaced timers,
  TypeScript, the reviews' reproducers (`reviews/pr9.md`, `reviews/sol-pr9.md`), and a linear
  scaling check.
- `crates/solid_equiv/tests/store_writes.rs` (Node, `--include-ignored`): every reported shape
  ignored by Solid 2.0.4 in development (with its warning) and production, and the silent
  shapes' writes landing.
