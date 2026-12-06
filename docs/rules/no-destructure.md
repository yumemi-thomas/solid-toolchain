# `solid/no-destructure`

What the rule reports, and when it fixes, is in its module documentation
(`crates/solid_check/src/rules/no_destructure.rs`) and its listing
([`listing/no-destructure.md`](listing/no-destructure.md)). This page holds what is the rule's
alone.

## Fixes withheld where an object above a local is handed on (#181)

The member fix moves a read from the destructuring, which runs once when the component runs, to
each use: `value` becomes `props.inbox.value`. Code that mutates an object that read goes
through, between the two, changes what the moved read sees:

```tsx
function Mailbox(props) {
  const { value } = props.inbox;
  Object.assign(props.inbox, { value: "after" });
  return <p>{value}</p>; // "before"; main's fix rendered "after"
}
```

`crates/solid_equiv/tests/no_destructure.rs` runs this shape under Solid 2.0.4, along with a
helper, a method and the props object handed on. Main's fix renders differently in the client
DOM, in SSR, in hydratable SSR and when hydrating.

**The rule.** Each local has a path below the props: `const { value } = props.inbox` gives
`value` the path `inbox.value`. The fix is withheld when the component may hand on a value at
a path strictly above some local's path:
- `props.inbox` is above `inbox.value`.
- The props object itself is the empty path, above every local. So are Solid's `merge`, `omit`
  and `splitProps` of it, a method of it called (`props.onPick()`, whose `this` is the props),
  and a rest of it.
- A value is mapped to its path through aliases and the body's top-level destructuring.
  Through a computed key, a private field or an array or object literal, the path stops at the
  keys it shows, so it is above more paths. An object literal's spread (`{ ...props.inbox }`)
  copies the value's members, not the value: handing the literal on hands on what is below
  `inbox`, as a native element's spread does (`mutate({ ...props.inbox })` withholds the fix
  of `inbox.value.text`, not of `inbox.value`).

These positions count as handing a value on:
- an argument of a call or `new`, including spreads, `.call`, `.apply` and `Reflect.apply`;
- the receiver of a method call at any depth;
- a tagged template's part or receiver;
- the object of a member tag (`<props.inbox.View />`, `<props.View />`): the server build calls
  the tag as a method of that object;
- an attribute, spread or child of a component tag, including Solid's `<For>` and `<Show>`;
- an attribute of a custom element;
- a `ref`, `use:` or `prop:` attribute, or any `on…`, `on:` or `oncapture:` handler (an object's
  `handleEvent` runs with `this` the object);
- each member of a native element's spread, which sets it as a handler, a `ref` or an
  attribute: `<button {...props.inbox} />` hands on what is below `inbox` (above
  `inbox.value.text`, not `inbox.value`), as does `<button {...{ ...props.inbox }} />`, and
  `<button {...{ onClick: props.inbox }} />` hands on `inbox`;
- an array spread, a `for…of`, an array pattern (each runs the value's iterator), an `await`
  (its `then`), a `using` declaration (its disposer);
- a conversion: a template literal's part, an operand of `+`, `-`, `<`, `==` and the other
  arithmetic, relational, bitwise and loose-equality operators (not `===`, nor `==` against
  `null` or `undefined`), a unary `+`, `-` or `~`, `++` or `--` of a binding, the left of
  `in`, both sides of `instanceof` (`C[Symbol.hasInstance](x)` runs with `this` `C`, given
  `x`), either side of a compound assignment, and a computed key: a member's
  (`table[props.inbox]`), an object literal's or method's (`{ [props.inbox]: 1 }`), a
  pattern's (`const { [props.inbox]: x } = t`), a class member's, and a dynamic `import()`'s
  specifier (`import(props.inbox)` runs `inbox.toString` with `this` `inbox`; its options are
  only read: `with`, then the attributes' own members, each a string or the import rejects);
- a value returned (from a function of the component's own), yielded, thrown, stored, or bound
  anywhere but the body's own top-level declarations.

A direct `eval` in the component withholds every member fix. So does any member written or
deleted (`props.inbox.value = …`, `const box = props.inbox; box.value = …`, `delete box.value`),
by the write check of #170 that the rule runs first.

No call is proven to leave its arguments alone. `PURE_GLOBALS` in `solid_semantic::retained`
lists what bundlers may drop, and `Object.assign` is on it. So `String(props.inbox)` withholds
the fix too. The report never changes; only the fix goes.

**What keeps the fix.** Handing on the local's own value (`mutate(value)`,
`<Editor value={value} />`, `` `${value}` ``), a value below it
(`mutate(value.deep)`) or one beside it (`mutate(props.other)`, `props.list.sort()`). The code
then gets the object that the moved read returns as well, so it sees the same mutation either
way. A conversion counts only above a local: `` `${props.inbox.value}` `` keeps the fix,
`` `${props.inbox}` `` does not. In the parameter form, the only path above a local's
(`props.key`) is the props object, which the component can name only through `arguments`, and
that already refuses the fix; what withholds it there is below.

**Recall lost.** Measured with `solid_diff`'s `rules_over_every_input` over the corpus and the
in-repo inputs, with the check off and on (on #182's base). The reports stay at 175 and the
fixes go from 150 to 148. The two withheld fixes are both in solid-devtools:
- `OwnerNode` (`structure.tsx`): `toggleCollapsed(props.owner)` hands on the object above
  `owner.name`.
- `dgraph.tsx`: `props.listenToUpdate(pingUpdated)` hands on the props themselves as `this`.

Counting the member tags, handlers, native spreads, iterators, `await`, conversions and `eval`
(#181's third and fourth rounds) withholds no further fix there: the counts are the same.

So a component loses the fix when it passes the destructured member's object, or the props, to a
call, a method, a child component or a `ref`, or converts it.

## Fixes withheld where the parent's value is not proven the same at every read (#192, #195)

**The principle.** Both fixes move a read from the destructuring, which runs once, to every
use, where the parent's expression (`props.inbox` is the parent's getter) runs again. A fix may
change what renders only by following a reactive write: the update the destructuring missed.
Any other difference makes it unsafe: a new object or a new JSX node at each read, a getter or
a proxy trap with effects run once per read, plain data a call changed in between. The report
stays everywhere; only the fix is withheld.

Handing on is not the only way the moved read and the local part:

- **A getter building a new value at each read** (#192): `inbox={{ value: { text: t() } }}`,
  `items={list().filter(…)}`, `item={{ id: ROW.id }}`, `icon={<b>x</b>}`. The local holds the
  first; each moved read gets another, so a mutation of the local's is lost (`items.sort()`),
  an alias is no longer the same object (`const initial = item; item === initial` turns
  `false`), a getter or trap counting its reads restarts (`v1|v2` becomes `v1|v1`, a proxy's
  `has`), and a JSX node inserted twice is two nodes where the source moved one.
- **An object the parent shares** (#195): `<Mailbox inbox={BOX} target={BOX} />`, then
  `mutate(props.target)`; or a closure of the parent, `bump={() => { BOX.value = "after"; }}`,
  then `const bump = props.bump; bump();`. In the parameter form, a getter reading plain data a
  call of the component's changes (`inbox={BOX.inner}`, then `swap()`): `before` becomes
  `after` with no reactive write.
- **Code of the value's own** (#195, from the #200 review): a getter writing `this.value` while
  a copy is spread (`const copy = { ...props.inbox };`, handed on nowhere), a proxy's `ownKeys`
  trap writing, a member closing over its parent (`reset() { BOX.value = … }` called through a
  spread copy), a getter returning `this` (`mutate(props.inbox.self)`).

Each shape is a probe in `crates/solid_equiv/tests/no_destructure.rs`: main's fix renders
differently (in the client DOM, SSR, hydratable SSR and hydration, or for a new node inserted
twice in the client), and the rule now offers no fix (`the_runtime_probes_withhold_the_fix` in
the rule's tests). The probes compare as every lint fix is compared (`solid_fuzz::fixes`): a
build's server and client come from one source. Hydrating one build's markup with the other's
client is printed but not held to: it breaks with any change to a template, and the parameter
fix makes one wherever a local inserted as it is (`{icon}`) becomes a member read inserted in an
effect (`{props.icon}`).

**The member fix needs provenance.** It is offered only where the props are the component's
parameter itself, the component is rendered by this module's tags alone
(`PropConstancy::qualifies`: no export, no direct call, no row callback, no spread or
namespaced attribute at a tag), it neither writes nor hands on its props object
(`CheckCx::props_unwritten`), and every tag passes, along each local's path, object literals of
data properties down to a stable value (`PropConstancy::literal`):

- every key but the last names an object literal of data properties at static keys: no getter,
  setter, method, spread, computed key or `__proto__`, and the key given once at the tag;
- the last key's value is stable: the compiler passes the attribute plain (evaluated once when
  the tag runs), or the value is a constant the evaluation fact proves that builds no object
  (not a literal, a call, `new`, a function or JSX), a bare read of a signal holding a value,
  or such reads and constants combined by operators that run no code (`!`, `typeof`, `void`,
  `===`, `!==`, `?:`, `&&`, `||`, `??`);
- behind a getter (the attribute is not passed plain), every value the literal holds, at any
  depth, is a nested literal of data or stable as above: the whole literal is built again at
  each moved read, its siblings of the path included. On main before C1's consumer, `inbox={{
  value: "x", id: next() }}` kept the fix, and each moved read of `props.inbox.value` called
  `next()` once more (probe `literal-sibling-call`, a different render in every mode).

The objects the moved read goes through are then built by the parent's JSX and held by no code
but the component's own, which the hand-off and write checks above already watch. They run no
code of their own, and the value at the end is the same at every read. A value the parent names
(`inbox={BOX}`), computes (`inbox={make()}`) or spreads, and any parent outside the module, is
not proven: no fix. This is a choice for safety over recall: a type (`inbox: { value: string }`)
proves nothing about sharing or getters, so no type grants the member fix.

**The parameter fix needs every key the same at every read until a reactive write.** It is
offered only where the component is rendered by this module's tags alone, neither writes nor
hands on its props, and every tag passes every key the pattern takes one of
(`PropConstancy::stable`):

- nothing, or a string;
- a value the compiler passes plain: evaluated once when the tag runs, a data property of the
  props (`items={LIST}`, `inbox={{ value: v }}`, a function child);
- a constant the evaluation fact proves that builds no object (`n={1}`, `label={LABELS.save}`);
- a bare read of a signal holding a value (`inbox={box()}`, with `const [box, setBox] =
  createSignal(…)` imported from Solid, never written, its initial value not a function:
  `Origins::value_signal`). It returns the same value, the same object, until its setter runs:
  the reactive write the fix is meant to follow;
- such reads and constants that build no object, combined by operators that run no code
  whatever their operands hold: `!`, `typeof`, `void`, `===`, `!==`, `?:`, `&&`, `||`, `??`
  (`open={!closed()}`, `active={mode() === "edit"}`, `tone={on() ? "a" : "b"}`,
  `inbox={box() ?? NONE}`). The value follows the signals and nothing else (research C1's
  render-site values: a getter that is not fresh, narrowed to these).

Not stable: `ref`, JSX, a child that is not text or plain, a call, a member read of plain data,
a memo or a derived signal (computed, and possibly pending where the destructuring read was
not), a signal read inside an expression that builds an object or converts
(`box() ?? {}`; `` `${box()}` `` and `n() + 1` run the value's `toString` or `valueOf` at each
read), an operator over a call that is no signal's read (`next() * 1`: C1 calls the getter not
fresh, yet it is a new value at each read; probe `unfresh-call-per-read`), a binding a call may
reassign (`on() ? TONE : "c"` with `let TONE`), a prop the parent forwards (its
own parent may compute it at each read), a literal spread at the tag that computes any of its
values anew (the compiler passes it as a function source, evaluated again at the read of every
key), and any key a spread of a binding gives (`<A {...P} />`: the moved read runs `P.inbox`
again, after a call may have written it; probe `site-spread-binding`).

Where every key is constant, the pattern is not reported at all (the constancy exception), so
the parameter fix remains only where some key is a signal's read; in practice it nearly
disappears (below). That is the cost of the principle, accepted.

**A key that follows a signal is read at render only (#224).** A signal's read, alone or under
operators that run no code, is the same until the signal is written, and a handler runs after
that: the local keeps what the component read, the moved read returns what the signal holds
then (`open={!closed()}`, one button calling `setClosed(true)`, another logging `open`: `true`
before the fix, `false` after). So for such a key the fix is kept only where every use of the
local is read while the component renders (its own code, not a function written in it) or where
a native element reads it (once when built, or in the effect the compiler writes, which reads
it again at each change: the update the fix is for). Withheld for a use in a function written
in the component (a handler, a callback, an effect, `onSettled`, a timer, a `.then`, a `ref`
callback, a row or a render prop, a function returned or handed on, even one called at once),
in a component element's attribute or child (`<Child x={open} />`, `<Show>{open}</Show>`: the
component may read it in a handler of its own), in a native element's spread, in a class body,
and in an `async` or generator component. A key passed plain or constant is the same forever:
its local may be read anywhere. The member fix holds a signal's read at the end of its literal
path to the same rule. Before this, main offered the fix for a bare read used in a handler
(`open={closed()}`); the fix gate's reproductions `no-destructure-handler-*.tsx` keep these
withheld, and `no-destructure-handler-tracked.tsx` and `no-destructure-handler-given.tsx` (the
local given as a native element's handler, read once when the element is built) keep the fix
where the reads are at render.

The same holds for a use the compiler reads in an effect (a native element's attribute or
child, a fragment's child) unless that expression only reads bindings through operators that
run no code (`open`, `open ? "a" : "b"`, `!open`, `{ on: open }`): no call, the globals'
`String`, `Number` and `Math.*` included, no member read (a getter), no conversion (`+`,
`` `${open}` ``), no `new`, assignment or JSX. The effect runs again at each change of the moved
read, and that code with it, where it ran once with the local: `{Child({ x: open })}` creates
a new `Child` at each write (`no-destructure-call-child.tsx`); `title={(saved = open, "x")}`
writes `saved` again (`-seq-assign.tsx`); `Math.random()` draws again, a conversion's
`valueOf` runs again (`-math-random.tsx`, `-math-coercion.tsx`). The compiler reads every
dynamic attribute of a template (an element and the native elements in it) in one effect, so
an attribute needs every other attribute of its template quiet too, and no spread there:
`title={open ? "a" : "b"} data-other={make()}` calls `make` again (`-sibling-attribute-call.tsx`).
An event handler's value is read once, when the element is built: `onClick={make(open)}` keeps
the fix (`-handler-call.tsx`).

Withheld too, for such a key, in an attribute the runtime sets as a live property or whose
write starts the element's own work (`value`, `checked`, `selected`, `muted`, `indeterminate`,
`open`, `src`, `href`, `textContent`, any `prop:` or namespaced attribute:
`-input-value.tsx`), and anywhere in a custom element (a name with `-`, or `is=`: its
`attributeChangedCallback` runs at each write, `-custom-element-callback.tsx`) or a native
element given a `ref` (its code may wrap what the runtime calls, `-wrapped-setter.tsx`).

A handler that reads a native element's attribute or text the fix now updates
(`title={open ? "a" : "b"}` and `e.currentTarget.title`, a stored element's `textContent`)
reads the new value after a write, where the original kept the first one. That is the update
the fix is for, and the fix gate's contract declares it (`dom-reads`: before each event, what
the runtime's updates wrote to a native element's attribute or text node is set back to what
the first render left, through the DOM's own methods; never on or in a custom element, for a
live or working attribute, or where the program made a `MutationObserver`; the reproductions
`no-destructure-title-read.tsx`, `-stored-element-read.tsx`). Everything else a handler reads,
the prop itself or a local computed from it, is compared exactly.

**A `ref` given the local withholds the fix, for every key.** The compiler assigns a `ref`
whose value is not a function: `ref={r}` compiles to `r = el` (on a component, `ref(r$) { … r
= r$ }`). After the fix that is `props.r = el`, a write to the getter the compiler defines for
the key, which drops it: the element is never stored, and a later read differs on the first
render (`r={on() ? keep : undefined}`, `r={el()}` with `createSignal(null)`: the reproductions
`no-destructure-ref-*.tsx`; the bare read was on main since #212). Any use of a local in a
`ref`'s value refuses the fix, whatever wraps it (`r!`, `r as T`, `(r)`, a callback), on a
native element or a component, in `<Show>` or `<For>` children too. A spread
(`{...{ ref: r }}`) gives the `ref` to the runtime, which calls it or drops it and never
assigns it: a constant key keeps its fix there (`no-destructure-ref-spread-constant.tsx`).

**What C1 does not change.** Aliasing between keys (`<A inbox={BOX} target={BOX} />`) does not
matter to the parameter fix: each key is the same object at every read, so a mutation through
one local, or a closure of the parent's called (#195), is seen alike by the local and the moved
read. It would matter to the member fix, which reads below the key at each use, but there a
value the parent names is not enough even when C1 proves the keys disjoint and no function of
the props is called: a call of the module's own may change the object
(`plain-disjoint-module-call`: `inbox={BOX}`, then `swap()` writes `BOX.value`). So the member
fix keeps needing object literals at every site, and C1's `Constant` is not enough for the
parameter fix either: a constant behind a getter may build an equal object at each read
(`item={[LABELS.a]}`, probe `constant-new-object`).

What the fix may still change, by design: a reactive write before the moved read. A component
that sets the signal in its setup (`setBox("after")`, then `{inbox}`) renders the new value
with the fix and the one read before the write without it (`signal-written-in-setup`).

**Kept, checked at runtime** (`solid_equiv`, every same-build mode the same): a value passed
plain whose getter counts its reads, read twice and compared by identity; a signal holding such
an object; a function child called twice; one node, passed plain or held by a signal, inserted
once, twice, through an alias, inside a function, or at two render sites; a primitive signal
inserted twice at two sites; a literal spread of a signal's read and a constant; a hand-off of
a plain array or of a signal's object.

**Recall lost.** Measured with the delta gate (`crates/solid_diff/scripts/delta-gate.sh`) over
the corpus, the in-repo fixtures with every rule-test literal, and the matrix, against main
at `84cec70a`. The reports are the same on both sides (793), and only fixes go (424 rows, every
one a lost `no-destructure` fix):

| inputs | reports | parameter fixes | member fixes |
|---|---:|---:|---:|
| corpus (`packages/compiler/corpus`) | 168 | 145 → 0 | 0 → 0 |
| Solid's conformance sources | 6 | 2 → 0 | 1 → 0 |
| `crates/solid_fuzz/fixes` | 34 | 3 → 1 | 2 → 0 |
| rule-test literals | 577 | 219 → 0 | 63 → 10 |

The parameter fix is gone from the corpus: its components are exported or rendered from
another module, so no render site is seen, and where one is, every key is constant and the
pattern is not reported. It remains where a module renders its own component and passes some
key a signal's read (`crates/solid_fuzz/fixes/no-destructure-call.tsx`). That is the cost of
the principle, accepted: the report still names every destructuring.
