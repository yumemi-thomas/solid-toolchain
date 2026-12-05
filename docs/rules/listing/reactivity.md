<!-- solid/reactivity: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/reactivity` | a top-level `const` (or a `let` nothing writes) of a component holding a value read once (`CheckCx::captures`, `solid_semantic::snapshots`), at a path the module shows can change: a prop (`props.a`, on the props, Solid's `merge`/`omit` of them or an alias of either, `const p = props`: the props premise), a signal's call whose setter is used, a store's member chain at a path the module writes, a memo's call whose function re-runs on a read its result is computed from, a store's member destructured, or a value computed from such reads with operators only (`props.size ?? "md"`, `count() * 2`), unless every read is a prop constant at every render site, by per-prop constancy (`CheckCx::prop_constancy`: a component rendered only by this module's tags (its binding's, or member tags `<o.k />` of a `const` object), direct calls with an object literal of constants (`Card({ title: "x" })`) and row callbacks over a `const` array of such literals (`ROWS.map(Row)`), each passing a constant, a value the compiler writes as a plain data property (a keyed `<For>` item, a `<Show keyed>` parameter, a forwarded identifier), text children or nothing at the key, no spread (but of a literal, or of a `const` object of constants only this component's tags spread), the props never written); also the top-level `const`s of a function the body calls in place at its top level (an IIFE, a `.tsrx` setup code block) and `const x = (() => expression)()`, used as a whole value: in a tracked JSX position; in the own code of a computation or a native element's function child; in code that runs after the body (a native event handler and its helpers, a timer, an observer, `onCleanup`, an effect or a computation that re-runs). Not a member of a value (`props.user.name`, `user().name`), an array pattern, a use marked `/*@static*/`, a cleanup or computation under a `createRoot` callback. Also a source read after an `await` in an async computation (the in-place `async` compute function of a proven `createMemo`, `createEffect` or `createRenderEffect`): in its own code, in a top-level statement after one that awaits whenever it completes, a signal's or changing memo's call, a store member at a path the module writes, a rendered component's prop (not one constant at every render site: `CheckCx::parameter_member_constant`), when the code before the `await` cannot read the same source (the compute function's parameters plain names): the effects oracle (`CheckCx::effects`, every build) follows it to the `await` and accepts only a read of a binding it does not prove initialized (named, with its plain alias: `Calls::canonical`; a read rooted at either is silent), a call of a plain signal's accessor (`Calls::plain`, named too), and code the module does not see (a global's lookup; a call, `new`, tagged template or member read rooted at a global or an import through members only, never a primitive call given a memo's, an effect's or a root's function; the `await` of such code's value), and then only when the source did not escape the module (`Calls::escaped_sources`: neither it nor a function reading it passed, stored, returned, exported or handed to a component's props, nor, for a store, a member of it passed on other than to a conversion: a nested proxy) and feeds no memo such code may reach (`CheckCx::feeds`: its binding escaped, made in place or in a function handed out, or read by a memo or props); when that code calls an accessor or runs code the module does not see, every read after the `await` but a plain signal's call is silent (a memo's, a prop's, a store member may be computed from what it read); any other step it stops at silences the computation (a call of the module's code, a member read of its bindings, a store's or a prop's, a conversion, JSX, a class, a loop, `try`, an undecided branch, an `await` of another value) (no fix) Also a member of a rendered component's props object (the parameter, `merge`/`omit` of it, an alias: the props premise) assigned or updated (`props.label = …`, `props.n++`, `p[key] ??= …`), not a member of a member, `delete` or a destructuring target, nor a write that never runs in either build (`CheckCx::reach` is `Reach::NEVER`: `if (false)`, a `const` the constants fold, after a `return`), where TypeScript accepts the write (`report_where_accepted`: TS2540 on a `readonly` prop is TypeScript's) (no fix) | read the source there, when the value is one proven source's read (never a computed value), every name means the same at the use, and the use is not in an effect's callback or a helper the setup or an effect also calls |

## check-readme-decisions

| `reactivity` | the props objects; a value read once | its own syntax over the initializer (`source`, `derived`), `Origins::primitive` | `solid_semantic::snapshots::Captures` (the props premise with its hidden keys; `Calls::changes` for a signal, `snapshots::Stores` for a store's path, `Timing::changes` for a memo; `Inline` for the fix; `Unproven` with the reason otherwise), kept by component |
| `reactivity` | code that runs after the body; a tracked computation | — (JSX only) | `Calls::runs` roles (S, with `Microtask`, `Observer`, handlers bound by name, `Inserted`), `snapshots::Settled` and `Timing` (the module's re-runs under the props premise, `After` with its anchor, `strict`, `detached`) |
| `reactivity`, `no-destructure` | where a binding is read (tracked JSX, marked static, whole or through) | a walk of each component's subtree | `solid_semantic::snapshots::Placements`, one walk of the module, by reference (`CheckCx::placements`) |
| `reactivity` | a zero-argument call of a `const`/import is an accessor read | always the type layer (`Ask::Accessor` at the callee) | `Origins::accessor` first: anything imported from Solid (`createUniqueId`, `createSignal` destructured), a function, class or value of its own type is no accessor (nothing asked); an imported callee carries its import (`ImportedToken`) and `solid_project` settles it from the summaries (D8 `plain`); the type layer only for the rest |
| `reactivity` | `initial*`/`default*`/`static*` names, `props.children` | names | kept: eslint-plugin-solid's conventions |
| `reactivity` | a read after an `await` in an async computation | — | `Calls::primitive` (proven, the in-place first argument), `Calls::tracked`, `Calls::changes`, `Calls::canonical`, `Calls::plain` and `Calls::escaped_sources` (`CheckCx::escaped`, `CheckCx::feeds`), the effects oracle (`CheckCx::effects`, its accepted steps: no cap), `snapshots::Stores::read_changes`, `Timing::changes`, per-prop constancy for a prop (`CheckCx::parameter_member_constant`); the statements' order (a top-level statement after one that awaits) |
| `reactivity` | a write to a prop | — | `Calls::tracked` (`Props`: the parameter of a rendered component, never reassigned), `CheckCx::captures` (its props objects), `Calls::uses` (`UseKind::Member { write: true }`: the candidates, before any walk); the modes fact for a write that never runs (`CheckCx::reach`, asked of the writes found); TypeScript's rejection codes at the written member |

## check-readme-facts

- `reactivity`: components, imports, origins (primitives, accessors), scoping, the JSX facts; summaries and types for an unknown callee.

## compiler-readme

| `solid/reactivity` | a prop, store or signal read once into a `const` in a component's body, then shown in JSX (which never updates), read in a computation (which never tracks it) or read by code that runs later (an event handler, a timer, a cleanup, an effect: it reads the old value); fix: read it there, where that is the same program but for the read. Also a source read after an `await` in an async memo's or effect's compute function, which Solid does not track, and a prop assigned or updated (`props.label = …`): a getter the parent passed throws, a `merge`/`omit` result ignores the write, and nothing that read the prop updates; no fix |

## architecture

- `solid/reactivity` (a narrow subset): a top-level `const` (or a `let` no reference writes)
  of a component holding a value read once (`solid_semantic::snapshots::Captures`), at a path the module shows can change: a prop
  (`props.a`, on the props, Solid's `merge`/`omit` of them or an alias of either, `const p =
  props`: the props premise, a component's
  props may change; not a key `omit` removes or a later argument of `merge` defines; not when
  every read is a prop the per-prop constancy fact, `CheckCx::prop_constancy`, proves constant
  at every render site: a component only this module's tags (its binding's, or member tags of a
  `const` object), direct calls with an object literal of constants and row callbacks over a
  `const` array of such literals run, each passing a constant, a
  value the compiler writes as a plain data property (a keyed `<For>` item, a `<Show keyed>`
  parameter, a forwarded identifier) or nothing, the props never written, `merge`'s default a
  literal), a
  signal's call whose setter is used, a store's member chain at a path the module writes
  (`snapshots::Stores`), a memo's or a derived signal's call whose function re-runs on a read
  its result is computed from (`Settled`/`Timing`), a store's member destructured, or a value
  computed from such reads with operators, literals and constants only (`props.size ?? "md"`,
  `count() * 2`); the same for the top-level `const`s of a function the body calls in place at
  its top level (an IIFE, a `.tsrx` code block in setup; not one in JSX or in a closure) and for
  `const x = (() => expression)()`. Reported where it is stale: used as a whole value in a tracked JSX position
  (not in a function there, an event handler, a `ref`, a spread), in the own code of a
  computation (a compute function, a derived signal's function, a native element's function
  child: `Settled::tracking`), or in code that runs after the body (`Timing::after`: a native
  event handler and the helpers it calls, a timer, an observer, `onCleanup`, an effect half or
  the untracked code of a computation that re-runs, with what they hold). Fixed by reading the
  source there, only where that is the same program but for the read: the value is one proven
  source's read (`Inline::Exact`; a computed value is reported and never inlined), every name
  it reads is the same binding at the use, and the use is in no function that may run where a
  read is not a plain read (`Timing::strict`: an effect's callback, a helper the setup or an
  effect also calls). Not reported: `initial*`/`default*`/`static[A-Z]*` names,
  `props.children`, a `let` written anywhere (a JSX `ref={x}` the compiler assigns included), a `var`, a computation with a call, an object or a function, a member of a
  value (`props.user.name`, `user().name`, `const { name } = user()`: the object may stay the
  same while the source is replaced, `Unproven::Field`), an array pattern, a store path nothing
  writes, a memo that returns the same value, uses that read through the value (`node.kind`),
  a JSX tag, a use inside an expression marked `/*@static*/` (at any depth), a cleanup or a
  computation under an owner the module does not show to outlive it (`Timing::detached`:
  a `createRoot` callback and what it calls), code whose timing the facts do not show (a
  callback passed to a component or a function, `queueMicrotask`, `promise.then`), and a
  module that may be a classic script.
  A second kind: a source read after an `await` in an async computation (the `async` compute
  function written in place in a proven `createMemo`, `createEffect` or `createRenderEffect`):
  in its own code (not a callback, a nested function or JSX), in a top-level statement after
  one that awaits whenever it completes (`await x;`, `const v = await x;`), a signal's call
  whose setter is used, a memo's call that changes (`Calls::changes`, `Timing::changes`), a
  store's member at a path the module writes, a rendered component's prop (not one constant at
  every render site, `CheckCx::parameter_member_constant`); not when the code
  before the `await` may read the same source under any name (Solid tracks the source, not the
  name). The effects oracle (`CheckCx::effects`, every build) follows that code to the
  `await` and accepts only: a read of a binding it does not prove initialized, which names it
  (with its plain alias, `const get = s`: `Calls::canonical`; a read rooted at either is
  silent); a call of a plain signal's accessor (`Calls::plain`: a derived or optimistic
  signal's, a memo's, run code); code the module does not see (a global's lookup, a call, `new`,
  tagged template or member read rooted at a global or an import, the `await` of such code's
  value), and then only when the source did not escape the module (it, or a function that reads
  it, is passed, stored, returned, exported or handed to a component's props; for a store, also
  a member of it passed on, not only converted: a nested proxy; `Calls::escaped_sources`). Any
  other step it stops at silences the computation: a call of the module's code (a derived
  function, a helper, a memo, a local object's method), a member read of a binding the module
  declares (a getter, a `merge`/`omit` props object's), of a store or the props (a getter a
  render site wrote), a conversion, JSX, a class, a loop, `try`, an undecided branch, an `await`
  of another value (its `then` may be a getter the module wrote); also a compute function
  whose parameters are not plain names. Solid 2.0.4 tracks an async function's reads only until it awaits. No fix.
  A third kind: a member of a rendered component's props object (the parameter, `merge`/`omit`
  of it, an alias) assigned or updated, the object itself the target's object (not a member of a
  member, `delete` or a destructuring target, nor a write the modes fact proves never runs in
  either build, `CheckCx::reach`), where TypeScript accepts the write. In Solid
  2.0.4 a prop passed as an expression is a getter without a setter (the write throws in strict
  code), a `merge`/`omit` result ignores it, and a write that lands notifies nothing. No fix.
  A plain signal proven never to change (`Calls::held`) selects the branches of an initializer
  it decides (`a() || props.x`, `a` holding `false`): when `main`'s walk, which keeps every
  branch conditional, finds no snapshot, a stricter walk whose only source is a props member
  does (`Snapshot::folded`), in a component the module does not render alone
  (`CheckCx::renders_alone`). Where only memos are read, the first one decides whether the
  snapshot waits on a change (`Snapshot::waits_on_a_change`), or that grant does.
  A product that is `+0` whatever its sources hold reads no change (`Calls::range`: one factor
  only ever `0`, the other only ever a finite literal at least `+0`; `0 * b()`, `n() * m()`
  with `m` always `0`, #207); one that may be `NaN` or `-0` (`Infinity`, a negative or unknown
  write) is a snapshot as before.
  The lifetime premise: every report assumes the component may still be mounted when the
  source changes. A component its parent unmounts before the source changes is reported too;
  a caller the module does not see may render it conditionally.

## lint-design-status

✅ shipped (narrow subset)

## lint-design-plan

widen within zero-false-positive bar
