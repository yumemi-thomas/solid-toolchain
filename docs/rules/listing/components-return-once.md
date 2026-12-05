<!-- solid/components-return-once: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/components-return-once` | an early `return` in a component, or a final `return` of a ternary or logical expression, decided by a condition that changes, proven or under the props premise (an `if`'s test, a `switch`'s discriminant against a `case`, a loop's test or iterated value but a `do … while`'s or a literal's; a ternary's first test, a logical's left): it reads, whenever it is evaluated, a source that changes (`CheckCx::reruns` `Yes`, an `untrack`ed read too), a member of the props not constant at every render site (the props premise; `CheckCx::props_member_constant`), a snapshot of such a read (`Captures::snapshot`, or a `const` the component initializes from such a condition, `const ok = u !== undefined` over `const u = props.user`, #149), or a local the props pattern binds; under a test that never changes, a return of a changing choice in the branch it always takes, directly or held once (`const r = b() ? <i /> : <b />`, `return pick()`, `(x, b() ? …)`: research C6, #189, no fix); not an unknown condition (`matchMedia`, `localStorage`, a module `let`, an imported context: they may never change), a truthiness settled whatever the rest holds (`x && false`, `x \|\| FORCE`, `[s()]`, `typeof`), a branch the constants never take, a return a finalizer overrides, a function only ever called with primitives, or used only as the rows of a `const` list of constants (`ROWS.map(Row)`, `<For each={ROWS}>{Row}</For>`: per-prop constancy, #159), or code after a statement that always returns | `<Show>` (`!(test)` for an empty consequent), `<Switch>`/`<Match>` for a chain, when they can be the built-ins there (imported in the same fix when the file does not import them, so TypeScript resolves them; under the file's own alias when it has one) and no branch, nor a later `<Match>` test, reads what the condition narrows (TypeScript types a child outside the condition, #124: through a `const` alias of the condition too, a `this is` method's object, a destructured union's other locals; the props object itself unless its type is proven not a union); always a fragment around the condition; no fix at all where the condition reads a binding holding a snapshot (`const ok = !props.user`, `({ on }) => …`: moved into JSX it reads the same snapshot, #149). A guard (`if (c) return a;` directly before the final `return b;`, the only early return) becomes `<Show when={c} fallback={b}>a</Show>` or `<>{c ? a : b}</>` |

## check-readme-decisions

| `components-return-once`, `prefer-for` | `<Show>`/`<Switch>`/`<For>` is the built-in in a scope (a fix's condition), and how the fix writes and imports it | a lookup with its own copy of the compiler's shadowing flags | `solid_semantic::shadowing::shadowing_at`: the rule the compiler's `BuiltinShadowing` answers each tag with; `CheckCx::built_ins_for_fix` on the import facts (an alias of Solid's export, a type of that name at the top level, the declaration to join) |
| `components-return-once` | early, final and guard returns; what renders nothing | statements and literals | kept: control flow is the tree's (no fact orders returns) |
| `components-return-once` | a branch reads what the condition narrows (no `<Show>`/`<Match>`) | references: an identifier or `this` and its static members, by symbol | kept: TypeScript's narrowing is syntactic too (a test's references, a call's arguments, a method's object, the object of a member tested, except on the props objects unless compared with a literal or the props' type may be a union; a `const` the test reads followed to its initializer, TS 4.4's aliased conditions, one not found withholding the fix; a later `<Match>` test as a branch; the other locals of a destructuring, by their shared declaration: `solid_semantic::snapshots::props_objects`, the parameter's written type an object type literal, an interface or a top-level alias of these, or a plain parameter of a `function` with no default); no type is asked; a trie of the narrowed paths, linear in what is read |
| `components-return-once` | a condition that changes (reported) | everything not proven constant | the evaluation fact's `Reruns::Yes` (`CheckCx::reruns`; a memo's call only where `Timing::changes` shows its value changes, #149), at any part evaluated whenever the condition is, and through a proven `untrack(fn)`; else, through the operators, members, calls and literals evaluated whenever the condition is (not a logical's right or a conditional's branch the constants do not select, nothing after a `?.`), a props member (the props premise, unless `CheckCx::props_member_constant`), a snapshot (`CheckCx::captures`: not a candidate's, of a computed source that changes, not `CheckCx::snapshot_constant`), a `const` of the component's whose initializer is such a condition (the rule's own walk, once per `const` in source order, where the captures hold no snapshot of it; #149), a local the props pattern binds (unless `CheckCx::prop_constant`); none under the props premise when every use calls the function with primitives (`FunctionUse::primitive_calls_only`), or a member constant at every site counting rows of a `const` list of constants (`ROWS.map(Row)`, `<For each={ROWS}>{Row}</For>`, `CheckCx::prop_constancy`); a truthiness settled whatever the unknown parts hold is no change, and a branch it never takes is not walked |

## check-readme-facts

- `components-return-once`: components, server code, shadowing.

## compiler-readme

| `solid/components-return-once` | an early `return`, or a final conditional `return`, in a component (it runs once); fixes: `<Show>`, `<Switch>`/`<Match>` or a fragment |

## architecture

- `solid/components-return-once`: an early `return` in a component, or a final `return` of
  a ternary or logical expression, decided by a condition that changes (an enclosing `if`'s
  test, a `switch`'s discriminant against a `case`, a loop's test or iterated value, not a
  `do … while`'s nor an array literal's; a ternary's first test, a logical's left): it reads,
  whenever it is evaluated, a source that changes (the evaluation fact's `Reruns::Yes`, an
  `untrack`ed read too), or, under the props premise, a member of the props at a key not
  constant at every render site (`CheckCx::props_member_constant`), a snapshot of such a read
  (`Captures::snapshot`, or a `const` of the component's initialized from such a condition,
  #149), or a local the props parameter's pattern binds. Unknown conditions
  (`matchMedia`, `localStorage`, a module `let`, an imported context or flag) are not reported:
  they may never change. Nor a truthiness settled whatever the rest holds (`x && false`,
  `x || FORCE`, `[s()]`, `typeof x`; through a `const` of the component's too, #149) or by
  every value its signals can take (`Calls::range`: `a() && b()`, `a` only ever written `1` or
  `2`, is always truthy, #207), nor a memo
  that re-runs to the same value (`Timing::changes`, #149), a branch the constants never take, a return a
  finalizer overrides, a function only ever called with primitives
  (`FunctionUse::primitive_calls_only`) or used only as the rows of a `const` list of constants
  (`ROWS.map(Row)`, `<For each={ROWS}>{Row}</For>`: per-prop constancy, #159), or code after a statement that always returns (the
  first such statement at the top of the body). Fixed with `<Show>` (`<Show
  when={!(t)}>` for an empty
  consequent), `<Switch>`/`<Match>` for a chain, when those names are the built-ins there
  (unbound and in `builtIns`, or Solid's own import: the compiler's shadowing rule; an unbound
  one is imported by the same fix, so TypeScript resolves it, and an alias of Solid's export,
  `import { Show as When }`, is written instead: `CheckCx::built_ins_for_fix`) and every
  branch they make a child is never a function (a function child is a render callback; #61) and
  no branch, nor a later `<Match>` test, reads what the condition narrows (`x`, `x.y`, a
  member's object, a `this is` method's object, what a `const` alias of the condition reads,
  another local of the same destructuring, the props object unless its written type is proven
  not a union: TypeScript types a child outside the condition, so
  `<Show when={x}>{x.y}</Show>` loses the narrowing; #124), and always
  with a fragment around the condition. A guard, the only early return written as `if (c)
  return a;` directly before the final `return b;`, is fixed the same way (`<Show when={c}
  fallback={b}>a</Show>`, `<>{c ? a : b}</>`): nothing runs between the two. No fix where the
  condition reads a binding holding a snapshot (`const ok = !props.user`, `({ on }) => …`):
  moved into JSX it reads the same snapshot, so the fix would change nothing (#149). Components:
  functions holding JSX of their own, not lowercase-named (a declarator's name, or an object
  literal property's key: `{ control: () => <b /> }`, unless the key names a component or the
  object is passed directly to a call, `createFileRoute(…)({ errorComponent })`), render props, callbacks of a
  non-PascalCase call, IIFEs, methods or class fields (eslint counts the last three), nor
  functions only ever called directly at the top of a JSX child the compiler re-evaluates
  (`components::ReRendered`: their body runs again with every change it reads).
  A plain signal proven never to change (`Calls::held`: setterless, or every write the
  primitive literal it was given) decides the branches it selects: when nothing else is found,
  a test whose deciding position (through `!`, and a logical or conditional such a signal
  decides, into the branch it selects) is a member, or a member's call, of the props under the
  props premise is reported (`const [a] = createSignal(false); if (a() || props.f()) return …`,
  #198), in a component the module does not render alone (`CheckCx::renders_alone`: exported,
  or handed on, so a caller it does not see may pass a getter; rendered alone, the per-prop
  constancy decides and what it cannot prove constant is no grant). A signal's read there is
  not evidence: nothing local proves it changes after the component read it.
  The lifetime premise: every report assumes the component may still be mounted when the
  source changes (Solid's contract: a component lives while its sources change). A component
  its parent unmounts before the source changes (a `<Show>` closed first) is reported too;
  whether a caller the module does not see renders it conditionally is not decidable from the
  module.

## lint-design-status

✅ shipped

## lint-design-plan

—
