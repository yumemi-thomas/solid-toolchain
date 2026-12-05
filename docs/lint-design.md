# Lint design: aligned with eslint-plugin-solid

> Status: **plan**. Linting is a proof of concept: the rule count stays at six until decided
> otherwise. This document fixes the *design* so that any rule added later, and the
> configuration around the rules, match eslint-plugin-solid's `v2-strict` (0.20.1).

## Principles

1. **Same names and configuration as eslint-plugin-solid.** A rule that exists in the plugin
   has the plugin's id (`solid/<name>`), meaning, options shape and default level. A user moving
   from `eslint-plugin-solid` (or running both) reads the same names.
2. **Built on the compiler's facts.** Rules read D4 facts, D8 summaries and, where needed, D12
   type answers; they never re-parse or re-derive what the compiler knows.
3. **Never duplicate TypeScript's check** (D12). A rule reports only what TypeScript accepts but
   is wrong for Solid. Where the plugin's rule is a TypeScript duplicate, solid-check does not
   ship it.
4. **Never duplicate the compiler.** Where the compiler already rejects or warns about
   something the plugin lints, the compiler's diagnostic is exposed under the plugin's rule id
   (so configuration and suppression use one name), not reimplemented.
5. **Precision over coverage:** zero false positives on the real apps and the corpus; every fix
   compiles and removes its diagnostic, and keeps the output its rule declares (the fix check,
   `solid_fuzz::fixes`: the same code in every mode unless the rule declares what may change,
   then checked by running both under Solid 2.0.4); the plugin's valid/invalid cases are ported
   as tests, each non-reported invalid case documented.
6. **Solid 2 only.** Solid 1.x is out of scope: imports of `solid-js`, `@solidjs/signals` and
   `@solidjs/web` are Solid 2.0.4's by premise, unless the host's bundler aliases may redirect
   them or their packages' internal imports (`solid_semantic::Host::aliased`).

## Configuration

`solid-check.json` (and the LSP's `solid` settings) take the plugin's presets and levels:

```json
{
  "extends": "solid/v2-strict",
  "rules": { "solid/prefer-for": "off", "solid/reactivity": ["warn", { "customReactiveFunctions": ["useThing"] }] }
}
```

- Presets: `solid/recommended`, `solid/typescript`, `solid/v2`, `solid/v2-strict`, with the
  plugin's levels (`0`/`1`/`2` and `"off"`/`"warn"`/`"error"` both accepted). A preset entry for
  a rule solid-check does not ship is accepted and ignored (listed by `--list-rules` as
  "not shipped: reason").
<!-- presets:begin -->
- Default with no config: `solid/v2-strict` (before: every rule on as a warning).
- Rule options: the plugin's option names where the rule exists; unknown options are a config
  warning, not an error.
- Status: shipped (`solid_project::presets`, `solid_project::config`). The preset table lists
  every plugin rule id with its levels; a rule's level is looked up by id, and whether it runs
  by whether a rule is registered under that id, so a new rule under a plugin id needs no
  configuration change. The same configuration is read by `solid-check`, the LSP settings
  (`solid.extends`, `solid.rules`), the compiler's `check`/`checks` and the Vite plugin's
  `checks`, where `true` stays "every `v2-strict` rule as a warning" (an error fails the
  transform; a preset name opts into its errors). No shipped rule reads an option yet: the
  plugin's options are accepted and reported as unsupported.
<!-- presets:end -->

**Compatibility with eslint-plugin-solid 0.20.1, exactly.** The same: the 38 `solid/*` rule
ids; each preset's level for each of them (`solid/recommended`, `solid/typescript`, `solid/v2`,
`solid/v2-strict`, also written `plugin:solid/<name>`); a level written `0`/`1`/`2` (any JSON
number equal to one: `1.0` too) or `"off"`/`"warn"`/`"error"`, alone or as `[level, options]`;
`extends` as one preset or an array of them (a later one wins), with `rules` over them. It is
not an ESLint config, and an ESLint config's `rules` do not all carry over:

- Only `solid/*` ids: an ESLint core rule (the plugin's own configs set `"no-unassigned-vars":
  0`) is an unknown rule, a configuration error. So is an unknown `solid/` id, even at `"off"`
  (ESLint accepts that).
- `solid-check.json` takes `extends`, `rules` and its own keys (`resolve`, `builtIns`,
  `staticMarker`); any other key, such as ESLint's `settings` (the plugin's
  `settings.solid.version`), is an error. The checker always analyzes Solid 2.
- Options: no shipped rule reads one. An option key a shipped rule does not take is a warning
  and the rule still runs (ESLint rejects the configuration); a rule not shipped ignores its
  options without a word. A preset's options (`solid/typescript`'s `jsx-no-undef`
  `typescriptEnabled`) are not kept, and an entry in the language server's `solid.rules`
  replaces the file's entry, options included (ESLint keeps inherited options under a bare
  level; `--rule id=level` does keep them).
- Extensions ESLint rejects: `"warning"`, and `"0"`/`"1"`/`"2"` as strings.

## Rule map (eslint-plugin-solid 0.20.1, `v2-strict` levels)

<!-- rule-list:rule-map begin: generated from docs/rules/listing/ by `SOLID_UPDATE_RULE_LISTS=1 cargo test -p solid_project --test rule_lists` -->
| Plugin rule | v2-strict | solid-check | Plan |
| --- | --- | --- | --- |
| `action-yield-after-await` | not in a preset | — | not planned |
| `components-return-once` | warn | ✅ shipped | — |
| `event-handlers` | error | ✅ shipped (scoped to what TypeScript accepts: unchecked JavaScript, object literal spreads, `any` spreads; behaviour-identical forms not reported) | — |
| `imports` | warn | ✅ shipped, narrowed (an import proven not to link under every installed copy and `exports` condition set, only in JavaScript that TypeScript neither checks nor can emit: TS2305 otherwise; a name the module re-exports is the same binding, not reported) ([`docs/rules/imports.md`](rules/imports.md)) | — |
| `jsx-no-duplicate-props` | error | TypeScript duplicate (TS17001) | not shipped |
| `jsx-no-script-url` | error | ✅ shipped, native elements (a `javascript:` URL the element's own attributes leave in a URL sink, per build: mode reach, the writers, the namespace fact, the printed text and the constants' known starts; nothing TypeScript rejects; no fix) | a component's prop, an imported constant, a spread, two writers of the URL: see [`docs/rules/jsx-no-script-url.md`](rules/jsx-no-script-url.md) |
| `jsx-no-undef` | error | TypeScript duplicate | not shipped |
| `jsx-uses-vars` | error | ESLint scope helper | not applicable |
| `no-accessor-as-prop` | error | ✅ shipped (renamed from `uncalled-signal`; scoped to what TypeScript accepts, D12) | done |
| `no-array-handlers` | off | — | not planned |
| `no-boolean-enumerated-attribute` | error | ✅ shipped, narrowed to `draggable` where the printed value is no keyword and the element's default is the other state (`true` on an HTML element not draggable by default, `false` on an `<img>`; the render facts' writers and tree membership, the printed text, the mode facts; a host that does not hydrate; nothing TypeScript rejects) | the other enumerated attributes (`spellcheck`, `contenteditable`, `translate`, `autocorrect`, `writingsuggestions`, `aria-*`), whose state without a keyword depends on ancestors, input types or roles: see [`docs/rules/no-boolean-enumerated-attribute.md`](rules/no-boolean-enumerated-attribute.md) |
| `no-browser-globals-in-server-function` | error | ✅ shipped, narrowed to what provably throws: `document` (no server runtime defines it) read in an extracted server function's body where everything before it provably completes and the mode facts prove it runs on the server; only where the host attests the pass and no DOM shim; nothing TypeScript rejects ([`docs/rules/no-browser-globals-in-server-function.md`](rules/no-browser-globals-in-server-function.md)) | `window`, `localStorage` and the other globals some runtime defines (no host attests the deployment's runtime); reads after a call or under runtime data, in callbacks or helpers, module-level `"use server"`; the Vite plugin's shim attestation (follow-up, #88) |
| `no-destructure` | error | ✅ shipped (also covers destructured prop members) | — |
| `no-innerhtml` | error | ✅ shipped, narrowed (the text fact: a value not proven to be text the program writes, whatever its type; the content writers per mode for the children conflict, not where both print the same; a constant with no markup; React's form, no fix; nothing TypeScript rejects; the `textContent` fix held to Solid 2.0.4 by the fix check) | `allowStatic: false`, a spread's or a component's `innerHTML`, an imported constant (reported): see [`docs/rules/no-innerhtml.md`](rules/no-innerhtml.md) |
| `no-invalid-server-capture` | error | ✅ shipped (the server-function pass's capture check, every capture at its reference, `this`/`arguments` of a marked arrow too; the method error is `valid-use-server`'s; the directive the host's pass extracts (`serverDirective`), nothing where none runs; an untyped `this` (TS2683) and a module-level `arguments` (TS2304) TypeScript rejects left to it; field/static-block `arguments` and misplaced `super` are parse errors) | — |
| `no-module-scope-reactive-primitive` | error | ✅ shipped, narrowed to an SSR compile or an export a project's graph proves the server renders per request (from a Vite app's SSR entry rendering with `@solidjs/web`, through rendered tags): a top-level `createSignal(value)` whose setter a component the module renders on the server writes once, from props, at a tag directly in an export | — |
| `no-proxy-apis` | off | — | not planned |
| `no-react-deps` | off in v2 | — | not planned (obsolete in Solid 2) |
| `no-react-specific-props` | error | ✅ shipped | — |
| `no-restated-default-options` | error | ✅ shipped, widened and narrowed (Solid 2.0.4's defaults table, `solid_semantic::defaults`: `<For keyed>`, `<Show keyed={false}>` where `lowerShow` decides the same, and primitive options such as `createMemo(fn, { lazy: false })`; literal forms TypeScript accepts; fixes held to Solid 2.0.4 by the fix check) | `<Match>`, an unbound built-in, options read by presence: see [`docs/rules/no-restated-default-options.md`](rules/no-restated-default-options.md) |
| `no-single-arg-create-effect` | error | ✅ shipped, narrowed to what throws and TypeScript does not report: only where the coverage fact proves the file unchecked (Solid 2.0.4's types reject the call, TS2554), only in the build the host says runs the module (`solid-js`: the client build; a compile's `generate`, a project's `serverRender: false` with its resolver's platform and conditions, or a module the project's graph proves the client build loads from a Vite `index.html`'s scripts) and where the mode facts prove it runs ([`docs/rules/no-single-arg-create-effect.md`](rules/no-single-arg-create-effect.md)) | SSR entries given on the command line (`vite build --ssr`) or by a custom server (follow-up) |
| `no-store-mutation-outside-setter` | error | ✅ shipped, narrowed to a depth-one write to a proven store binding over a fresh literal root, in the own code of a client-build timer callback written in place (a project host), where no setter can be open; only where TypeScript accepts the write; report only ([`docs/rules/no-store-mutation-outside-setter.md`](rules/no-store-mutation-outside-setter.md)) | deeper paths, aliases, helpers, effects (follow-up issue) |
| `no-unassigned-vars` | error | ✅ shipped (`ref={el}` by the compiler's own ref rule; only where TypeScript checks nothing, `// @ts-nocheck` or JavaScript with no `// @ts-check` that the host knows no checking program holds (unknown coverage is silent): in a checked file its control-flow typing reports these, TS2454/TS2722/TS18048/TS7005/TS7034, and what it accepts is a documented false negative) | future: a ref read before it is assigned (`new MutationObserver(cb).observe(el)` with `ref={el}`, read at setup), exact from facts once they record ref-only bindings and body evaluation order; it reports only what TypeScript does not (`let el!: T`, `observe(el!)`, unchecked `.jsx`, no `strictNullChecks`) ([`docs/rules/prefer-onSettled-for-side-effects.md`](rules/prefer-onSettled-for-side-effects.md)) |
| `no-unknown-namespaces` | error (off in `typescript`) | removed prefixes on native elements: the DOM and SSR builds (`solid/removed-attribute`), not solid-check or the LSP yet (the `removed-api` gap); declared/undeclared props: TypeScript (TS2322) where the name is checked | not shipped (see [`docs/rules/no-unknown-namespaces.md`](rules/no-unknown-namespaces.md)) |
| `no-unused-signal` | error | ✅ shipped, narrowed (facts: `solid_semantic::signal_tuples` on `solid_semantic::calls`; `createSignal` over a primitive literal or nothing, no options; not stores or optimistic values; nothing where `DEV`/`getOwner` is imported; "never read" only with a referenced setter; report only; a binding TypeScript reports unused, TS6133, left to it wherever it checks the file) | wider initial values, stores and options only with an exact answer to what they share or call back ([`docs/rules/no-unused-signal.md`](rules/no-unused-signal.md)) |
| `no-write-in-pure-computation` | error | ✅ shipped, narrowed (facts: `solid_semantic::calls`' confident core: a proven `createMemo` compute, `createEffect`/`createRenderEffect` compute half with a literal effect half, or a component rendered only by its own tag and not escaping; the standard setter of a proven `createSignal` (value, no `ownedWrite`) or `createStore`; the write directly in the scope (`Reach::Yes`), not in JSX or a component's parameter defaults; the scope created only by the module's own code, out of reach of every escaping function and outside any foreign component's props (`Site::props`), and nothing where `onCleanup` is referenced (Solid's guard stands down during disposal); only where the client build provably loads the module, creates the scope and runs the write with nothing before it that may complete abruptly there (the mode facts and the rule's own prefix walk, #105); report only) | writes through helpers, `untrack`, IIFEs, exported components and derived computations only with facts that prove them (`Reach::Yes` through calls, cross-module render sites) ([`docs/rules/no-write-in-pure-computation.md`](rules/no-write-in-pure-computation.md)) |
| `prefer-classlist` | off in v2 | — | not planned (obsolete in Solid 2) |
| `prefer-for` | error | ✅ shipped | — |
| `prefer-onSettled-for-side-effects` | warn | — | not shipped: the plugin's report is not exact; its exact part (an observer on a ref read before it is assigned) belongs to the ref-read check under `no-unassigned-vars` (measured: [`docs/rules/prefer-onSettled-for-side-effects.md`](rules/prefer-onSettled-for-side-effects.md)) |
| `prefer-show` | off | — | not planned |
| `prefer-structured-class` | error | ✅ shipped (facts: the class's sole writer, a proven re-run, printed text and tokens; whole class names; report only) | done |
| `reactivity` | warn | ✅ shipped (narrow subset) | widen within zero-false-positive bar |
| `removed-api` | error | ✅ shipped, narrowed (1.x imports proven not to link or resolve under every installed copy and `exports` condition set, only in JavaScript TypeScript neither checks nor can emit: TS2305/TS2307 otherwise; the removed 1.x JSX forms as the configured web compile's own verdict, in check-only hosts, where TypeScript reports no TS2322: the compile reports its own error) ([`docs/rules/removed-api.md`](rules/removed-api.md)) | — |
| `require-async-server-function` | error | ✅ shipped, narrowed to what is always true: an extracted server function, not `async`, every `return` a value that is never a Promise, with no expected return type TypeScript checks; the message names the default runtime and the client's call only ([`docs/rules/require-async-server-function.md`](rules/require-async-server-function.md)) | returns of unknown type (types), module-level `"use server"`, inline arguments and annotated functions (follow-up) |
| `self-closing-comp` | warn | ✅ shipped ("no children" is the compiler's; fix ` />`, the same output; the plugin's `component`/`html` options, read from `solid-check.json` and the LSP settings) | — |
| `style-prop` | warn | ✅ shipped, narrowed (render facts' writers, the constants' keys, the style sink's printed declarations; a camelCase key whose lowercase spelling no CSS property is, unless TypeScript rejects it (TS2353/TS2561, asked); a string written in place; fixes held to Solid 2.0.4 by the fix check) | numbers on lengths (quirks mode), names the data does not know, `style={S}`: see [`docs/rules/style-prop.md`](rules/style-prop.md) |
| `valid-use-server` | error | ✅ shipped, narrowed (`docs/rules/valid-use-server.md`: a directive file's export that is never a function, the pass's method error in check-only hosts, the exact directive text after another statement; no fix, no near misses, no wrappers) | — |
| `validate-jsx-nesting` | error | ✅ shipped, the compiler's verdict renamed (`CheckCx::invalid_templates`: the templates each web mode's `validate` refuses, from the emitters' own layout; in check-only hosts only, `CheckCx::host_compiles`; every mode the host may build refuses it, a build may render it (M); not where an attribute may keep it) | inserted elements (`<p>{c && <div/>}</p>`), through components: see [`docs/rules/validate-jsx-nesting.md`](rules/validate-jsx-nesting.md) |
<!-- rule-list:rule-map end -->

## Order, when rules are allowed again

1. Naming and configuration: the rename, presets, levels, options, compiler diagnostics under
   plugin ids. No new rule logic.
2. Solid 2 correctness rules, most valuable first.
3. Small rules; then style rules.

Each step keeps the bar above and is measured against eslint-plugin-solid on oxlint and ESLint
(`docs/real-apps/lint-comparison.md`, each rule's page in `docs/rules/`).
