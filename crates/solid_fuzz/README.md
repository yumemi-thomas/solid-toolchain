# solid_fuzz

## Purpose

Property fuzzing (`solid-fuzz`): generates JSX modules or mutates known inputs, and checks every
outcome under every task for properties that need no second compiler: no panic, the same outcome
twice and on another thread, output that parses and prints back the same, declared names, and
span independence.

It also holds the **fix check** (`fixes`, FACTS.md X): every fix a lint rule offers keeps the
output its rule declares, in every mode.

## Layer

Harness (dev-only). Above `solid_diff` and `solid_equiv`; nothing depends on it.

## Depends on / Used by

- **Depends on** (all behind the default `harness` feature): `solid_diff`, `solid_equiv` (the
  fix check's runtime half), `solidjs-compiler` (the binding's `check`), `solid_compile`,
  `solid_check` (`solid/imports`' table, for the host-only fixes' contract), `solid_kernel`,
  `solid_syntax`. Without `harness` only the generator builds. Tests also use `solid_project`
  and `solid_resolve` (the project host).
- **Used by:** none.

## Key types and entry points

- Binary `solid-fuzz` (`required-features = ["harness"]`): `src/main.rs` (`--seed`,
  `--iterations`, `--start`, `--threads`, `--mode`, `--all-tasks`, `--out`, `--print`).
- `generate::module`, `generate::mutate`: `src/generate.rs`; `properties`:
  `src/properties.rs`; `run`, `Config`, `Mode`, `gate_tasks`, `seeds`: `src/check.rs`.
- `fixes` (`src/fixes.rs`): `Contract`, `DECLARED`, `Renames` (`Imports`: the host-only
  fixes' imports read as meant), `offers`, `check_offer`, `run_pairs`,
  `typecheck` and `type_checked` (the type half, `typecheck.cjs`), `check`, `minimize`, the
  inputs (`rule_test_cases`, `golden_cases`, `fuzz_cases`,
  `corpus_cases`, `dir_cases`); `solid-fuzz --fixes`.

## Invariants

- Dev-only: never a dependency of the shipped host.
- Deterministic: a seed and an iteration index name an input exactly, so a finding replays
  with `--seed <n> --start <i> --iterations 1`.
- The gate's `KNOWN` list is exact: a new violation fails, and so does a listed one that no
  longer violates.

## The fix check

A lint fix is checked as an editor or `--fix` applies it. The rules run through the binding's
`check` under each mode's options (`fix_tasks`: DOM, SSR, both hydratable, dev, `lowerShow` off,
universal, dynamic; the compile's own render configuration), each suggestion is applied alone,
and so are all of a run's first suggestions at once (`--fix`). Under every task of the family it
was offered in (a web build's DOM and SSR, universal, dynamic):

1. the fixed source compiles wherever the original did;
2. the rule reports fewer cases after it;
3. the output is what the rule declares (`Contract`): by default **the same code** (the source
   locations dev builds and source names write masked, but a location the source itself writes,
   a string the user wrote, kept; `self-closing-comp` also lets a comment move: both outputs are
   reprinted without comments, so whitespace between tokens is the printer's and every string,
   template and text keeps its own). A fix that changes code on purpose declares a runtime
   contract in `DECLARED`, with the rule's own words: the same behaviour, or the same first
   render (what happens on updates is the fix's purpose), or named `solid-equiv` categories that
   may change, or a rename (`Renames`: the props its edits rename, by their names in the
   original, read on both sides as the rule says they mean, on the elements those edits rename
   only: both sources mark each such element with the names its edits rename,
   `data-equiv-fix="className"`, and an edit that writes anything but the rule's mapping
   renames nothing). The two sources then run under Solid 2.0.4 (`solid_equiv::FixRun`: client,
   SSR, SSR with hydration, the client hydrating its own server's HTML; every bound event
   dispatched, what its handler does observed whole; the whole document outside its container
   (a `<Portal>`'s content wherever it mounts, a detached mount's tree, `document.title`, what
   a ref writes on `body` or `<html>`), and the built-in stateful properties a `prop:` binding
   sets that no attribute reflects (`indeterminate`, `volume`, `muted`, `currentTime`,
   `playbackRate`, `scrollTop`, `scrollLeft`, `open`, `disabled`, `srcObject`, where they differ
   from a fresh element's) serialized with the DOM, an object such a property or an expando
   holds by class, content and identity; calls compared as a multiset, each counted exactly
   unless the contract declares `reads`, and, unless it declares `order`, in order; the client
   once more with no props), which must find no other difference. Under a first-render
   contract that declares `after_events`, the DOM the events leave (every handler run on the
   first render's state, the runtime's updates applied) is compared too; under one that
   declares `dom-reads`, each handler reads the attributes and text the first render left (the
   runtime's updates to them set back before each event), all else as updated;
4. **the types**: where the input is a TypeScript file (`.ts`, `.tsx`; not one opening with
   the canonical `// @ts-nocheck` line: any other spelling, which TypeScript versions may read
   apart, is left to the type half's TypeScript), every configuration that accepts the original accepts the fixed source too
   (`Failure::Types`: its first diagnostic and the configuration). `typecheck.cjs` runs four
   configurations, each in its own worker thread:
   - TypeScript 6.0.3 (`typescript`, in process) and 7.0.2 (`typescript7`, the native `tsc` on
     scratch files), both pinned in `packages/compiler`'s devDependencies;
   - each with `strictNullChecks` on and off;
   - all under `strict` and `noUncheckedIndexedAccess` (#170: a narrowing a fix loses on an
     index signature's member shows only there), Solid 2.0.4's JSX types and
     `jsxImportSource: "@solidjs/web"`, each file a module of its own.

   A fix to a file every configuration already rejects is not compared (most of the fuzzer's
   modules and the rule tests' untyped `props`). The reproductions in `fixes/` are written to
   type-check.

   **Pragmas** (`fixes::pragmas`, `Stats::pragmas`): on every TypeScript or JavaScript input
   that writes `@ts-`, the two versions' pragma scanners are asked whether they check the file.
   Each distinct leading comment region is probed once, followed by a statement a checked file
   rejects. An input on which they disagree is flagged. Examples: `//` then a no-break space
   then `@ts-nocheck` (6 does not check, 7 does), and `@ts-nocheck2` (6 checks, 7 does not).
   The gate's `KNOWN_PRAGMAS` list is exact (one entry today:
   `fixes/no-destructure-nocheck-digit.tsx`, written to disagree): a new disagreement fails it,
   because a rule that relies on TypeScript checking such a file must answer Unknown there;
5. **the directives** (`moved_directive`, under every contract: no compiler output shows what
   a linter or formatter reads): every next-node directive keeps the node it preceded. A
   comment spelled as one (`NEXT_NODE_DIRECTIVES`: `@ts-ignore`, `@ts-expect-error`,
   `eslint-`/`oxlint-disable-next-line`, `biome-ignore`, `rome-ignore`, `deno-lint-ignore`,
   `stylelint-disable-next-line`, `noinspection`, Flow's `$FlowFixMe` family,
   `prettier-ignore`, `deno-fmt-ignore`, `dprint-ignore`, `istanbul`/`c8`/`v8 ignore`,
   `deno-coverage-ignore`, `@__PURE__`, `@__NO_SIDE_EFFECTS__`) must precede the same token
   after the fix: not one the fix deleted, nor text it inserted (`Failure::Directive`). A token
   an edit rewrites in place (a rename) is the same node. The list is the check's own, not the
   comment classifier the removals refuse by (`solid_syntax::comments`), so a directive the
   classifier misses fails here.

The declared contracts: `self-closing-comp` the same code, a comment may move (the outputs'
comment texts are still compared as a sequence: none added, removed or rewritten; the
annotations a bundler reads, `@__PURE__`, `@__NO_SIDE_EFFECTS__`, `webpackChunkName`, stay in
the reprint on the call they apply to, so one moved to another call differs);
`components-return-once` the same first render; `reactivity`, `no-destructure` the same first
render, `reads` (a prop read where it is used runs its getter there: a render-time call with no
arguments counts once);
`prefer-for` the same first render, `order` may change, no absent-props run (an absent list:
`.map` throws, `<For>` renders nothing), and the DOM the events leave (`after_events`: `<For>`
keeps a row where `.map` makes it again, so a row must show what `.map`'s new one shows: the
index read where the compiler tracks `i()`, nothing that changes read once where the callback
runs; #146); `no-react-specific-props` the same behaviour with
`className`/`htmlFor` read as `class`/`for` and `key` left out; `event-handlers` the same
behaviour with the renamed attribute read as the listener for the rule's event (`onclick`:
`click`, `ondoubleclick`/`onDoubleClick`: `dblclick`), or a spread's constant listener as the
attribute; `no-innerhtml`'s `textContent` the same behaviour (its only fix: React's
`dangerouslySetInnerHTML` is reported, never migrated).

**The host-only fixes** (#138). `solid/imports`' moves and `solid/removed-api`'s `isEqual as
equalFn` are offered only by a project host that answers the link facts of installed packages
(`Ask::MissingExport`, `Ask::ExportedBy`, `Ask::Renamed`), so `tests/fixes.rs`'
`host_only_fixes_keep_their_contract` runs them on a fixture project: `host/` (a `package.json`
and `src/*.jsx`, JavaScript no TypeScript program checks, where the rules report), copied
outside the repository with a `.git` of its own and `node_modules` linked to the workspace's
installed Solid 2.0.4 packages (`solid-js`, `@solidjs/web`, `@solidjs/signals`: `pnpm install
--frozen-lockfile`, offline in CI). The project (`solid_project` over `NodeResolver`, the
packages loaded as `solid-check` loads them) must offer exactly the fixes `HOST_OFFERS` lists,
under the browser conditions and the node ones, so a fix that stops being offered fails. Each,
applied as the project applies it (`Suggestion::apply`):

1. the project, checking the fixed source, reports the rule less;
2. the static half (compiles in every web task, no directive moved);
3. the runtime half under their contract, the same behaviour with the import the original does
   not link read as meant (`Renames::Imports`, `solid_equiv::FixRename::imports`): on the
   original's side the touched specifier's name is the export of the module eslint-plugin-solid's
   table places it in (`solid_check::preferred_source`), or 1.x's `equalFn` is `isEqual`
   (`REMOVED_API_RENAMES`), by the rule's table, never the edit's text; every pair must render
   and be compared;
4. the types: with its `@ts-nocheck` removed, as `.tsx` (the type half's `typecheck.cjs`), the
   original is rejected for a missing export (TS2305, TS2724), the fixed source accepted (or
   rejected only for a name the project still reports, the other of two broken names), and the
   source with every fix applied, a pass at a time, accepted.

`a_host_fix_that_changes_more_than_its_import_fails` holds the mutants: a fix that also
changes what renders, drops the specifier, moves a name the other module does not export, or
binds another function to the local name fails, and so does the right fix with nothing read as
meant (the runner loads the unlinked original with the binding `undefined`).

Not covered there: the `--fix` of several host fixes at once (each is applied alone, and the
two-name fixture's both one pass at a time); the type half runs TypeScript 6 only (the gate's
`typecheck.cjs`); and a use the rules leave silent (a binding used only in a component's
children) gets no fix to check.

A rule not in `DECLARED` gets the strictest contract, so a new rule is gated by default. Inputs
that are no valid program (most are the fuzzer's: a mutation that does not parse, an import
beside a declaration of the same name) are left out. At run time a scenario the original fails on
its first render (an error before its first observation: the mount's DOM, the server's HTML, the
hydrated DOM) is left out, the others compared; an error later (an update, a disposal) is
compared like any observation. A pair whose original renders no scenario, a runtime spec, or one
that never finishes on both sides is not comparable (its static half still runs); a fixed source
that never finishes where the original does (run alone) fails (`Failure::NeverFinishes`).

**What the runtime half does not see** (a fix whose code differs is accepted there unless the
web build's run shows a difference):

- A universal or dynamic renderer's code difference under a runtime contract: there is no
  runtime to run it on (a logging `@solidjs/universal` renderer would be).
- Option variants (`lowerShow` off, no wrapped conditionals, dev, source names, props hoisting
  off): the pairs run with the default options only.
- Server functions are never called: a fix's change to what one throws or returns is seen only
  through the default contract (the same code).
- Props are either all stubs (there, truthy) or all absent: a condition over two props with one
  present and one absent (`props.x && props.y`) is not reached, nor a stub's falsy value (`""`,
  `0`, `false`: `?? "none"` and `|| "none"` read alike); a stub list has two items (a fix that
  keeps only two passes).
- Under `reactivity` and `no-destructure` (`reads`), a call with no arguments made while
  rendering is a read: counted once (a read a fix moves into a tracked scope runs more often),
  so there a render-time initializer `props.init()` called twice passes; a handler's calls, and
  every call under the other contracts, count exactly.
- A call's arguments are compared by value when they are plain data (primitives, plain objects
  and arrays of them, three levels, getters read untracked); a function, a stub, a node or a
  class instance by its shape. A callback passed to a stub is never called, so its body is not
  checked.
- A component's children read outside their insertion and then dropped (`String(arguments[0]
  .children);` while the component runs, or in an effect, beside the in-place
  `{props.children}`): `.map` then builds its rows twice, once outside the insertion, and
  nothing observable differs. Only a read whose value reaches the output (a `title`, a text
  child) shows the difference; `solid/prefer-for` withholds the fix for any such read
  (`CheckCx::in_props_not_in_place`, #135 B1).
- Events: only the render container's elements (not a `<Portal>`'s, mounted outside it), the first
  64, those present when the dispatch starts (an element an earlier dispatch creates gets none);
  each dispatch sees the state the earlier ones left, not the first render's; events carry no
  data (no key, target value or coordinates). Under a first-render contract the handlers' own
  console output and DOM writes (before the runtime's update) are compared, what renders after
  is not.
- A dynamic `className` (`className={props.c}` → `class={props.c}`): Solid 2's `class` reads a
  stub object or function unlike the `classname` attribute's text, so the correct fix fails the
  check; no gate input has one today.
- A driver that calls an exported setter after the first render is not run.
- Outside the run's document: globals a module sets (`globalThis.x`), a shadow root's content,
  a detached element a `<Portal>` is not mounted in, and exported non-components (a helper's
  return value, a constant) are not observed. An object a property holds is read three levels
  deep, its accessors unrun.
- `style` on an element a style rename marks is read from jsdom 25's CSSOM; a declaration it
  drops is read from the attribute's text when its name is one jsdom knows or has a `-`. A
  newer single-word property jsdom does not know is missed, and a dropped declaration that
  jsdom rewrites out of the attribute at a later CSSOM write (where a browser keeps it) is
  missed on both sides, or seen on one side only (a false failure). A browser-grade CSS parser
  would close both.
- The fixes only a project host offers (`solid/imports`, `solid/removed-api`'s `equalFn`)
  are reached on the fixture project only (`host/`, below), not on the gate's other inputs
  (the binding's `check` never offers them); `solid_equiv/tests/imports.rs` and
  `removed_api.rs` also run them as ES modules under Node's own loader (that a fix links).
- A user's `data-hk` attribute is left out with the runtime's hydration keys, and a function's
  text (`fn.toString()`) reads as `[function]` (fable-pr50).

**The rule fuzzer template.** A rule PR's fuzzer is this check on its rule:

```sh
solid-fuzz --fixes --rule solid/<id> --iterations 50000            # tests, in-repo inputs, fuzz
solid-fuzz --fixes --rule solid/<id> --set <dir-of-repros> --minimize --out <dir>
solid-fuzz --fixes --rule solid/<id> --set corpus                  # after `corpus.mjs fetch`
```

`SOLID_FIX_SHOW=1` prints each failing fix's source and fixed text, `SOLID_FIX_TRACE=1` every
undeclared runtime difference and why a pair was not comparable. The gate
(`tests/fixes.rs`) runs every rule on its tests' sources (every string literal of
`crates/solid_check/tests`), the in-repo inputs and 10,000 fuzzed modules: a new rule's tests are
in it by default. Its `KNOWN` list holds the merged rules' fixes that fail today, exactly: by
rule, input, fix and the failure's signature (every undeclared difference), so another failure on
a listed input fails the gate.

### Known failures (merged rules)

None: the gate's `KNOWN` list is empty. A new failure fails the gate.

### Gained fixes (C8 consumers)

Fixes a fact newly lets through, each a reproduction in `fixes/` the gate renders and passes:

- `style-prop-raw-markup-dynamic.tsx`, `style-prop-raw-markup-innerhtml.tsx` (#69 item 4): a
  style string's object form in a module whose server markup is raw (`Reasons::MARKUP_RAW`:
  a `<Dynamic>` that renders `<plaintext>`, which reads the rest of the markup as text, or an
  `innerHTML="<textarea>"`, before the element in its own root). The two forms print the same
  bytes, so the markup around them parses alike: 4 offers, 4 rendered, 0 failing.

### Fixed findings (#60)

The comment classifier missed formatters' and other tools' next-node directives, so a removal
right after one moved it onto the next sibling (`deno fmt` then formats a node it was told to
leave as written, and `dprint-ignore` likewise). The removals refuse there now; each
reproduction fails the gate's directive check (5. above) on the classifier before #60:

- `no-restated-default-options-deno-fmt-ignore.tsx`: `// deno-fmt-ignore` before
  `lazy: false`, `name` after it; its control (the directive on `name`, `lazy` after it)
  keeps its fix.
- `no-restated-default-options-dprint-ignore.tsx`: `// dprint-ignore` before `<For keyed>`.
- `no-restated-default-options-next-node-directives.tsx`: `rome-ignore`,
  `stylelint-disable-next-line`, `noinspection`, `$FlowFixMe` and `deno-coverage-ignore`.

### Fixed findings (#149)

- `components-return-once-snapshot-const.tsx` (review of #157, B3): `const missing =
  !props.user; if (missing) return …` was fixed to `<Show when={missing}>` or `<>{missing ?
  … : …}</>`, which read the same snapshot: the first render is the same (the contract), and
  every later one too, so the fix changed nothing at run time and only silenced the report.
  The rule now offers no fix where the condition reads a binding holding a snapshot
  (`a_snapshot_condition_gets_no_fix`: the rule reports and offers nothing; under Solid 2.0.4
  the old fix shows no difference from the original after the signal is written, the source
  moved into JSX does).

### Fixed findings (audit 3, item 8)

The third eslint audit's `components-return-once` fixes that failed `tsc --strict` (FP-CRO1 to
FP-CRO3: narrowings #126 missed), each a reproduction in `fixes/` that fails the gate's type
half before and passes after (the rule offers the fragment alone there):

- `components-return-once-later-match.tsx` (FP-CRO1): a later `<Match when>` read what an
  earlier test narrowed (`!props.user ? … : props.user.admin ? …`): TS18048.
- `components-return-once-destructured-union.tsx` (FP-CRO2): a destructured discriminated
  union, the test reading `kind`, the branch `payload`: TS18047.
- `components-return-once-truthy-union.tsx` (FP-CRO3, #124's remaining gap): props told
  apart by a prop's truthiness (`props.ok ? props.value : props.error`): TS2339.
- From #161's review: `components-return-once-aliased-condition.tsx` (B2: a `const` alias of
  the condition, `const none = !props.user`, narrows a readonly prop for TypeScript 4.4+:
  TS18048, TS2339), `components-return-once-default-union.tsx` (B3: a default parameter of a
  union type: TS2339), `components-return-once-this-guard.tsx` (S1: a `this is` method guard,
  `props.shape.isCircle()`: TS2339).

### Fixed findings (#170, #171: the round 2 review)

Each a reproduction in `fixes/` that fails the gate before (on `5e6b1e0e`) and is offered no
fix after:

- `no-destructure-for-head.tsx`: a `for…of` head writing the prop (`for (props.inbox of …)`)
  and a `for…in` head writing a member narrowed the property read the fix wrote: TS2339,
  TS2551.
- `no-destructure-write-nocheck.tsx` (under `// @ts-nocheck`) and
  `no-destructure-write-alias.tsx` (`const alias = props.inbox; alias.value = …`): the moved
  read rendered `<b>after</b>` where the local rendered `<b>before</b>`. `no-destructure` now
  withholds its fix wherever the component writes a member, deletes, or writes a props binding,
  in every file.
- `prefer-for-sparse-binding.tsx`: a `const` holding an array literal made sparse
  (`rows.length = 2`): `.map` skipped the hole, `<For>` rendered a row for it. `prefer-for` now
  fixes only a dense array made where it is written (`Origins::dense_array`); a type-only
  proof is reported without a fix (the type layer's reproductions, which this gate cannot
  answer, are `solid_check`'s tests: `types.rs`, `prefer_for_type_only_proofs_report_without_a_fix`).

### Fixed findings (#146)

The third eslint audit's wrong fixes (items 2, 3 and 6), each a reproduction in `fixes/` that
fails the gate on the rules before #146 and passes after (the rule now offers no fix there, or
a fix that keeps the program):

- `prefer-for-index-in-setup.tsx` (FP-PF1): `(x, i) => { const n = i + 1; … }` became a
  `<For>` row that read `i()` once: after the first item is removed the rows show `2:b 3:c`,
  not `1:b 2:c` (`after_events`).
- `prefer-for-signal-in-callback.tsx` (FP-PF2): `selected() === x ? <b/> : <i/>` read where
  the callback runs: `.map`'s run tracked it, `<For>`'s row never reads it again.
- `prefer-for-typed-index.tsx` (FP-PF3): `(x: string, i: number)` kept its `number` where
  `<For>` passes an accessor (TS2769, the type half).
- `reactivity-ts-wrapper.tsx` (FIX-1): `const a = props.text!` fixed to `props.text`, its `!`
  dropped (TS2322). The fix now writes `(props.text!)`.
- `reactivity-narrowed-snapshot.tsx` (FIX-2): `typeof text !== "string"` narrowed the
  binding, not the read written in its place (TS2322).
- `reactivity-guarded-use.tsx` (FIX-3): `{t !== undefined && <Child text={t} />}` with only the
  inner use fixed: the guard kept the old value, the use read `undefined`, and `Child` threw.
- `reactivity-reset-to-snapshot.tsx` (FIX-4): `setN(start)` became `setN(n())`, a reset that
  does nothing (a later handler logs `1`, not `0`).
- `no-destructure-member-set.tsx` (FP-ND1): `const [first] = props.tags` became
  `props.tags[0]`, `undefined` on a `Set` (and TS7053).

`prefer-for-index-in-jsx.tsx` is the control: the index read where the compiler tracks it, a
row the list keeps shows its new index, and the fix passes `after_events`.

### Fixed findings (#61)

At the fix check's introduction (FACTS.md X) the gate pinned three findings in merged rules;
their reproductions stay in `fixes/` as inputs.

- **F1, `solid/no-destructure`** ("Use `props` and read each prop where it is used", "Read each
  member where it is used"): a destructured function called bare became a call through the
  object it came from, so the callee's `this` changed from `undefined` to that object
  (`function Spinner({ show }) { return <i>{show()}</i>; }` → `props.show()`; on the corpus,
  `tanstack-solid`'s `Auth.tsx` and `Spinner.tsx`); `<Icon>` became `<props.Icon>`, which SSR
  calls as `props.Icon({...})`; with no props, `Spinner`'s original renders `<i></i>` (the
  compiler inserts the callee itself for `{show()}`) where `props.show()` throws. Now a called
  local becomes `(0, props.show)()`: unbound, and still a plain zero-argument call, so the
  compiler inserts `(0, props.show)` itself as it inserted `show`. No fix where a local is called
  in a function of the component's own (`onClick={() => onPick()}`: with the prop absent it
  throws later, its message naming the callee as written, `onPick is not a function`), or used
  as a tag.
- **F2, `solid/components-return-once`** ("Render the branches with <Show>"): a function the
  component returns (`return props.on ? props.label : <></>`, `if ((x = props.v)) return x;`) is
  a value the runtime calls with no argument; as `<Show>`'s child it is a render callback, called
  with the condition's accessor. Now `<Show>` (and `<Switch>`/`<Match>`) is offered only when
  every branch it makes a child is never a function (JSX, a literal, an operator's primitive
  result); the fragment fix keeps the value a value.
- **F3, `solid/prefer-for`** (`fuzz/5eed/8062`): hydrating a later list's row set a `prop:value`
  that the original's hydration skipped. The official `@solidjs/compiler` 2.0.3 shows the same
  difference, so it is Solid 2.0.4's, not this compiler's: the fixed `.map` was in a stub
  component's children, which the component reads (the check logs its props) but does not
  insert. `.map` creates its rows when the children are read, `<For>` when its accessor is, so
  the module's later elements claim other hydration keys. Now there is no fix inside JSX a user
  component is handed (its children or an attribute's value, at any depth:
  `CheckCx::in_props_not_in_place`); the runtime's in-place control flow (`<Show>`, `<Switch>`,
  `<Match>`, `<For>`, `<Repeat>`) does not count, nor (#118) a component of the module proven to
  insert that prop in place (nor, #134, an imported one a module summary proves: the gate's
  modules stand alone, so `tests/fixes.rs`' `a_list_in_an_imported_component_inserted_in_place_*`
  writes an exporter beside the importer, has the project offer the fix, and runs both modules) (`<div>{props.children}</div>`, read nowhere else): the generator
  declares one (`Box`) beside one that reads its children without inserting them (`Peek`), and
  their twins reading through `arguments[0]` (`BoxArgs`, `PeekArgs`; #135 B1), and the gate
  passes the fixes offered in the first and sees none in the others.

## Tests

The gate: `cargo test -p solid_fuzz --release --test short` (seed `0x5eed`, 2,000 iterations,
generated and mutated).
`tests/fixed.rs`: the properties of fixed findings' probes (in `solid_diff/probes`), which the
gate's iterations need not reach.
The fix check: `cargo test -p solid_fuzz --release --test fixes -- --include-ignored` (Node and
`pnpm install` for the runtime and type halves and the host fixture's packages; CI's `solid-equiv` job). On a shared 8-core
machine the gate (`every_fix_keeps_its_contract`) takes 30 to 35 s. About 12 s of that is the
type half, whose four configurations run in parallel and take about 2 s longer than TypeScript 6
alone; the pragma probe adds about 1 s. Without `--include-ignored` only its static probes run.
