# Architecture

This repository is an experimental, independent Solid toolchain built on a rebuilt Solid JSX
compiler. This document has three parts:

1. **Where the compiler is today**: a summary of [`DESIGN.md`](DESIGN.md), which stays the
   detailed reference for the current layered design.
2. **Where it should go**: twelve architecture decisions, in the order to build them, each with
   its reason and its cost.
3. **The toolchain around it**: the Vite plugin, staying in sync with upstream Solid,
   binaries, the boundary with ReactiveScript, what not to copy from rsvelte, and the risks.

Background research: [`docs/research/rx-tooling-architecture.md`](docs/research/rx-tooling-architecture.md)
(a study of rsvelte's shared analysis layer and what ReactiveScript's tools need). Sections
below cite it as "the report".

## Crate dependency graph

Internal crates only, from each `Cargo.toml` (normal dependencies; dashed edges are optional,
behind a feature: `tsrx` for `solid_tsrx`/`solid_tsrx_typecheck`, `harness` for `solid_fuzz` and
`solid_equiv`).
Every edge points down the layers: kernel and leaves (`solid_html`, `solid_style`,
`solid_props`), syntax, frontends (`solid_tsrx`, `solid_tsrx_typecheck`) and analysis
(`solid_semantic`, `solid_plan`, `solid_check`), emitters, passes, pipeline, host, dev-only harnesses. The
project layer sits above the pipeline: `solid_summary` (D8) reads a module's syntax and the
pipeline's public facts API (D4) and nothing internal, and the project host (`solid_project`,
D10) stores, per file over its module graph (which reads specifiers with `solid_syntax`
alone), a summary and, when it checks, the D4 analysis and diagnostics it gets from
`solid_compile`'s public API on one load of the file; it holds the cross-module rules. The
tools' per-file front end, `solid_frontend` (D11), sits above `solid_syntax` and `solid_tsrx`
and below the project layer, with no analysis dependency: the store loads every file through
it (a `.tsrx` file with the `tsrx` feature), and the language server asks it per-request syntax
questions. `solid-check` (`solid_check_cli`) and the language server `solid-lsp` (`solid_lsp`) are the binaries over
it, with `solid_resolve` (module resolution, packages' summaries) and `solid_cache` (the
persistent cache of each file's results) beside the project host, and `solid_types` (D12: the
type layer's oracle over TypeScript 7's API). No compiler crate depends on any of them. tsrs,
which serves that API in process, is outside this workspace: the types workspace
(`tools/types`, its own `Cargo.lock`) holds `solid_types_tsrs` and `solid_typed`, the
`solid-check` and `solid-lsp` builds that link it (D12, *tsrs in process*). The
type-checking tools (`ts_content_mapper`, a leaf with no internal dependency,
`solid_tsrx_mapper` above the frontends, and `solid_tsrx_mapper_shim`, the mapper package's
Windows entry with no dependency at all) sit beside the compiler: nothing in it depends on them.

```mermaid
graph TD
  host["solidjs-compiler (packages/compiler)"]
  solid_html --> solid_kernel
  solid_syntax --> solid_kernel
  solid_tsrx --> solid_kernel
  solid_tsrx --> solid_style
  solid_tsrx --> solid_syntax
  solid_tsrx_typecheck --> solid_kernel
  solid_tsrx_typecheck --> solid_syntax
  solid_tsrx_typecheck --> solid_tsrx
  solid_semantic --> solid_kernel
  solid_semantic --> solid_syntax
  solid_plan --> solid_kernel
  solid_plan --> solid_html
  solid_plan --> solid_syntax
  solid_plan --> solid_semantic
  solid_check --> solid_kernel
  solid_check --> solid_syntax
  solid_check --> solid_semantic
  solid_check --> solid_plan
  solid_emit_dom --> solid_kernel
  solid_emit_dom --> solid_html
  solid_emit_dom --> solid_props
  solid_emit_dom --> solid_syntax
  solid_emit_dom --> solid_semantic
  solid_emit_dom --> solid_plan
  solid_emit_ssr --> solid_kernel
  solid_emit_ssr --> solid_html
  solid_emit_ssr --> solid_props
  solid_emit_ssr --> solid_syntax
  solid_emit_ssr --> solid_semantic
  solid_emit_ssr --> solid_plan
  solid_passes --> solid_kernel
  solid_passes --> solid_syntax
  solid_passes --> solid_semantic
  solid_passes --> solid_plan
  solid_passes --> solid_emit_dom
  solid_passes --> solid_emit_ssr
  solid_compile --> solid_kernel
  solid_compile --> solid_syntax
  solid_compile -.-> solid_tsrx
  solid_compile --> solid_semantic
  solid_compile --> solid_plan
  solid_compile --> solid_check
  solid_compile --> solid_emit_dom
  solid_compile --> solid_emit_ssr
  solid_compile --> solid_passes
  host --> solid_style
  host -.-> solid_tsrx
  host -.-> solid_tsrx_typecheck
  host --> solid_compile
  solid_diff --> solid_kernel
  solid_diff --> solid_syntax
  solid_diff --> solid_tsrx_typecheck
  solid_diff --> solid_compile
  solid_diff --> host
  solid_fuzz -.-> solid_kernel
  solid_fuzz -.-> solid_syntax
  solid_fuzz -.-> solid_compile
  solid_fuzz -.-> solid_diff
  solid_fuzz -.-> solid_equiv
  solid_equiv -.-> solid_diff
  solid_equiv -.-> host
  solid_tsrx_mapper --> ts_content_mapper
  solid_tsrx_mapper --> solid_tsrx
  solid_tsrx_mapper --> solid_tsrx_typecheck
  solid_frontend --> solid_kernel
  solid_frontend --> solid_syntax
  solid_frontend -.-> solid_tsrx
  solid_summary --> solid_kernel
  solid_summary --> solid_syntax
  solid_summary --> solid_compile
  solid_summary --> solid_semantic
  solid_project --> solid_kernel
  solid_project --> solid_syntax
  solid_project --> solid_check
  solid_project --> solid_compile
  solid_project --> solid_summary
  solid_project --> solid_frontend
  solid_check_cli --> solid_kernel
  solid_check_cli --> solid_compile
  solid_check_cli --> solid_project
  solid_lsp --> solid_kernel
  solid_lsp --> solid_syntax
  solid_lsp --> solid_frontend
  solid_lsp --> solid_compile
  solid_lsp --> solid_project
  solid_types --> solid_kernel
  solid_types --> solid_check
  solid_types --> solid_project
  solid_check_cli --> solid_types
  solid_lsp --> solid_types
```

| Crate | Lines | Purpose |
| --- | ---: | --- |
| [`solid_kernel`](crates/solid_kernel/README.md) | 705 | documents, spans, diagnostics with fix suggestions, the line index, names and imports, printing, xxHash32 |
| [`solid_html`](crates/solid_html/README.md) | 700 | HTML facts for string templates: void/SVG/MathML, stateful properties, escaping, `validate` |
| [`solid_style`](crates/solid_style/README.md) | 2,374 | scoped CSS for `<style>` blocks: parse, scope, hash (no AST, no frontend) |
| [`solid_props`](crates/solid_props/README.md) | 346 | props-object builders the DOM and SSR emitters share |
| [`solid_syntax`](crates/solid_syntax/README.md) | 2,872 | parses TSX/JSX into the `Module` every later crate reads; the lossless token table (D7); the origin table type (D11) |
| [`solid_tsrx`](crates/solid_tsrx/README.md) | 6,262 | the TSRX frontend: engine call, tape, semantic IR, lowering to a `Module` (`lower_module`); for the tools, the origin table and the `.tsrx` token table (D11) |
| [`solid_tsrx_typecheck`](crates/solid_tsrx_typecheck/README.md) | 2,089 | TSRX's typecheck projection to virtual TSX, with maps back to the TSRX |
| [`solid_semantic`](crates/solid_semantic/README.md) | 6,732 | facts about the untouched tree, keyed by `NodeId`/`SymbolId` |
| [`solid_plan`](crates/solid_plan/README.md) | 5,925 | the mode-neutral render plan of each JSX root |
| [`solid_check`](crates/solid_check/README.md) | 2,238 | read-only checks (lint rules) on the tree, facts and plans: the `Check` kind, one shared walk, the rules |
| [`solid_emit_dom`](crates/solid_emit_dom/README.md) | 7,693 | DOM, universal and dynamic output modes |
| [`solid_emit_ssr`](crates/solid_emit_ssr/README.md) | 7,248 | SSR output mode, props hoisting |
| [`solid_passes`](crates/solid_passes/README.md) | 4,000 | whole-file passes: jsx, lazy, refresh, server functions, source names |
| [`solid_compile`](crates/solid_compile/README.md) | 2,864 | the pipeline and the per-file analysis `Session`: parse once, analyze, plan, passes, checks, print once; what a host's analysis cache keeps; the facts API and `check` |
| [`solid_frontend`](crates/solid_frontend/README.md) | 252 | the tools' front ends (D11): `load` a file to its `Module`, lazy token table and origin table whatever the language; the tool-side filters; the front-end identity a persistent cache keys by |
| [`solid_summary`](crates/solid_summary/README.md) | 1,549 | per-module summaries (D8): each export and its kind, re-exports by specifier, position-free, versioned text format, FNV-1a hash |
| [`solid_project`](crates/solid_project/README.md) | 4,128 | the project host (D10): specifiers per file, pluggable resolution, the reverse graph, edge diffs, the dirty set; the store of summaries with their hash cutoff, and the re-export-resolving queries; each file's analysis and diagnostics from one load through its front end (`.tsrx` included, D11), and the cross-module rules; the disk cache's key and encoding; the `solid-check.json` configuration the tools share |
| [`solid_check_cli`](crates/solid_check_cli/README.md) | 858 | `solid-check`: the project-wide check CLI over the project host (walk of `.jsx`/`.tsx`/`.js`/`.ts`/`.tsrx`, parallel load, human/JSON output, rule config, `--watch`) |
| [`solid_lsp`](crates/solid_lsp/README.md) | 2,438 | `solid-lsp`: the Solid language server beside the TypeScript server, over the project host (diagnostics, code actions, hover, inlay hints, `.tsrx` files included; overlay, lazy load, watched files) |
| [`solid_types`](crates/solid_types/README.md) | 554 | the type layer (D12): the rules' type questions answered through TypeScript 7's API, served by the backend the binary links; the client trait, the snapshot, the declaration-signature comparison |
| [`solid_types_tsrs`](tools/types/README.md) | 71 | types workspace (`tools/types`, D12): tsrs's `tsrs_api::Session` in process, the backend `solid-check` and `solid-lsp` link; the only crate that depends on tsrs |
| [`solid_typed`](tools/types/README.md) | 12 | types workspace: the `solid-check` and `solid-lsp` binaries with the type layer linked (the builds to use), running those crates' test files with types |
| [`solidjs-compiler`](packages/compiler/README.md) | 2,324 | host: napi/WASI exports, the Rust API, option decoding, the analysis cache |
| [`solid_diff`](crates/solid_diff/README.md) | 2,682 | snapshot harness `solid-diff` (dev-only) |
| [`solid_fuzz`](crates/solid_fuzz/README.md) | 3,128 | property fuzzer `solid-fuzz` and its gate; the lint fix check (`fixes`, every rule's fixes keep their declared output; dev-only) |
| [`solid_equiv`](crates/solid_equiv/README.md) | 2,121 | runtime-equivalence harness `solid-equiv`: two compilers' outputs executed in Node + jsdom and compared by behaviour (dev-only; its runner is `crates/solid_equiv/runner/`) |
| [`ts_content_mapper`](crates/ts_content_mapper/README.md) | 1,035 | the TypeScript 7.1 / tsrs content-mapper protocol: framing, messages, concurrent server, span-map checker (no oxc) |
| [`solid_tsrx_mapper`](crates/solid_tsrx_mapper/README.md) | 417 | the `.tsrx` content mapper, binary `solid-tsrx-mapper` (npm: `packages/tsrx-mapper`) |
| [`solid_tsrx_mapper_shim`](crates/solid_tsrx_mapper_shim/README.md) | 102 | `bin/solid-tsrx-mapper.exe` of `packages/tsrx-mapper`: starts the platform package's binary on Windows |

Lines: Rust in each crate's `src/` (in-file unit tests included; `tests/`, `benches/`,
fixtures and data excluded). Each crate's README gives its layer, entry points, invariants and
tests.

---

## 1. Today: the layered compiler (summary of DESIGN.md)

**Goal.** Adding a feature touches one place. A new JSX attribute kind, child kind or built-in is
one plan variant, and the compiler does not build until every output mode handles it. A new
whole-file pass is one `Pass` implementation that every host runs. A new frontend lowers into
the same tree. A new warning is one `Diagnostic`; a new lint rule is one `Check`.

**Contract.** Output is held byte for byte by two gates:

- the **corpus ledger** (`corpus/`): hashes of every task's output on about 3,600 real-world
  files fetched at pinned commits;
- the **snapshot harness** (`crates/solid_diff`): 84 tasks (each mode, one variant per option,
  each pass, the Vite chain) over every in-repo input (Babel-plugin fixtures, probes, pass
  fixtures, Solid's own runtime tests and examples, vendored under `conformance/solid/`), hashed
  per field (code, map, CSS, metadata, error) against `crates/solid_diff/snapshot.tsv`.

An intended output change is its own commit, with the snapshot or ledger diff showing every
file it touched.

**Crates**, each depending only on crates listed before it (a strict layering):

| Layer | Crates | Knows |
| --- | --- | --- |
| kernel | `solid_kernel` | documents, spans, diagnostics, names, output |
| leaves | `solid_html`, `solid_style`, `solid_props` | HTML facts and validation; scoped CSS; props-object builders |
| syntax | `solid_syntax` | the TSX/JSX tree every later crate reads |
| frontends | `solid_tsrx`, `solid_tsrx_typecheck` | TSRX lowered to that tree; TSRX's TSX projection |
| analysis | `solid_semantic`, `solid_plan`, `solid_check` | facts about the untouched tree; the mode-neutral `RenderPlan`; read-only checks over both |
| emit | `solid_emit_dom` (DOM, universal), `solid_emit_ssr` | the output modes |
| passes | `solid_passes` | lazy, refresh, server functions, DCE, JSX |
| pipeline | `solid_compile` | the pipeline and its options |
| host | `packages/compiler` (`solidjs-compiler`) | napi/WASI exports, option decoding |
| harness | `solid_diff`, `solid_fuzz` | snapshot gate, property fuzzing |

**Pipeline.** `parse → analyze → plan → passes → print`, on one `solid_compile::Session` per
file and run (D1). Analysis (`analyze(&Module, Needs, &AnalysisOptions)` and `plan(&Module,
&Facts, &AnalysisOptions)`) runs once per generation of the tree, fills the session's slots and
takes `&Module` only. Passes take
`&mut Module` and `&Facts`, never call `analyze`, and refer to the tree by `NodeId`/`SymbolId`,
so Rust rejects a fact that borrows the tree while a pass changes it. One parse, one print, one
source map per call; `transform({ passes })` runs lazy, refresh and JSX on that one parse.

---

## 2. Target decisions (the roadmap)

Ordered so each step is useful on its own and the later ones build on the earlier ones. Costs
are rough engineering estimates for one person who knows the codebase.

### D1. A per-file analysis `Session`

**Status: done.** `solid_compile::Session<'a, 'o>` holds one file and one `AnalysisOptions` with
typed slots: document (source, path) and parse (filled when the session is made: a module that
does not parse has no session), line index (`solid_kernel::location::LineIndex`, filled on the
first position anything renders), scoping, facts (grown on the same scoping when a later
request needs more: `solid_semantic::analyze_scoped`), plans (`analyze_jsx`: precheck, facts,
`solid_plan::build`) and diagnostics. Each is computed at most once per generation of the tree;
`run_passes` and `module_mut` end a generation (refresh's re-analysis is the next request on the
session), and `into_parts` consumes the session for the emit, so no analysis outlives the tree
it describes. A stage that changed nothing (no pass marked a change, the attribute-value
normalization rewrote nothing) hands its scoping to the next generation instead of having it
built again; debug builds check that the tree is unchanged and the scoping is a rebuild's
(`solid_semantic::current::check`). The oxc arena is the caller's (`&'a Allocator`: `transform` keeps one per call,
`compile_program`'s caller built its program in its own); facts and plans own their data, so a
host cache (D3) can keep them. On it: `transform`, `transform_module`, `analyze_transform`,
`transform_unknown_generate`, the pass-only exports (`transformLazy`, `transformRefresh`,
`transformSourceNames`, `transformDirectives`), `transform`'s `passes`, `compile_program`, and
`solid_diff`'s fact checks (`tests/facts.rs`, `tests/control.rs`). Passes and emitters read the
session's line index through `PassCx::lines` (dev `loc`, refresh `location`, source-name
`loc`). The TSRX typecheck projection and the content mapper parse the projected TSX, a
different document from any compile's, so they have nothing to share with a compile session.
`solid_compile/tests/session.rs` checks the slot rules. Output unchanged (0 moved, repo and
corpus; `--passes` identical); the divan bench is within noise of main.

**What.** One `Session` per file and run, holding lazily filled slots: parse, scoping, facts
(per `Needs`), plans, the line index, diagnostics. Every consumer in a run (client compile, SSR
compile, `analyze`, lint checks, a future formatter) reads the same slots instead of
re-deriving them. This is rsvelte's `DocumentContext` (the report, §1.2), but with **plain typed
fields** instead of `TypeId`/`dyn Any` slots (§10 of the report): one language, about ten slots,
and a missing slot is a compile error, not a panic.

**Why.** Today each napi call parses and analyzes from scratch. The Vite dev server compiles a
file for the client and again for SSR; a linter would analyze it a third time. The pipeline
already separates read-only analysis from mutation, so the slots exist conceptually and only
need an owner.

**Cost.** Medium (2–3 weeks). The hard part is lifetimes: the oxc arena owns the tree, so the
`Session` owns the allocator and hands out `&Module`; passes that mutate need either a fresh
parse from the cached source or a clone. Start with *analysis* slots shared and the mutable tree
per consumer: that is safe and already captures most of the cost.

**Order.** First. Everything below either fills a slot or reads one.

### D2. Analysis options separated from emit options

**Status: done.** `solid_semantic::AnalysisOptions` is the one options type `analyze`,
`solid_plan::build` and `precheck` read (`PlanOptions` and the old facts `Options` are gone):
static marker, built-ins, lower show, refresh and server analysis, and the few mode rules that
change meaning as explicit fields (`wrap_conditionals`, `memo_wrapper`, `universal`,
`dom_elements`). `solid_compile` derives it with `TransformOptions::analysis` and
the rest with `TransformOptions::emit` (`EmitOptions`: the mode with its printing options, the
source map), and runs the transform as `analyze_transform`/`analyze_jsx` (from
`AnalysisOptions` alone) then the emit. The analysis crates cannot name the emitters' option
types, so analysis reading an emit option does not compile. SSR's binding timing (`collect_at`)
first stayed a real analysis input, folded into the key; simplification batch 7
(`docs/simplification-batch-7.md`) replaced it with one rule for every mode, so the client and
SSR compiles of a module now derive **equal keys** and get equal facts and plans.
`solid_compile/tests/analysis.rs` checks that every mode, with printing options varied, gets
identical facts and plans from the same `AnalysisOptions` over the probes and Babel fixtures,
that printing options derive equal keys, that the DOM and SSR keys are equal, and that the DOM
and SSR compiles under their own keys analyze identically. D2 itself moved no output (0 moved,
repo and corpus). `requireImportSource`, file
dialect and TSRX stay with the pipeline: they decide whether and how the module is built, before
analysis.

**What.** Split `CompileOptions` in the types into `AnalysisOptions` (what facts and plans
depend on: built-ins, `requireImportSource`, renderers, validation, file dialect) and
`EmitOptions` (mode, dev, hydratable, wrappers, source maps, module name, quoting/spacing).
`analyze` and `plan` take only `AnalysisOptions`.

**Why.** A fact or plan is only cacheable if its key is known. DESIGN.md's open question
"client/SSR sharing" depends on this: facts and plans are mode-neutral by design, but nothing in
the types proves it. With the split, the compiler checks it.

**Cost.** Small to medium (1 week), mostly mechanical; any option that turns out to be read in
both phases is either a real dependency (it moves into the analysis key) or a leak to fix.

**Order.** With or right after D1, before any cache.

### D3. A host content-hash cache

**Status: done, off by default.** The host keeps one bounded LRU of JSX analyses per process
(`packages/compiler/src/cache.rs`), turned on with `SOLID_COMPILER_CACHE=1`; output is the same
hit or miss. It is off by default because, measured, it does not pay in the Vite plugin (below).

*Where the time goes* (3,542 corpus files, one thread, best of 5): a DOM `transform` with a
source map takes 129 ms; of that, parse 21 ms (16%), attribute normalization 3, scoping 12.5
(10%), facts 23 (18%), plans 17 (13%): analysis is 41% of a compile, parse and emit/print the
rest. The parse cannot be kept (the emit changes the tree, which lives in the call's arena), so
the cache keeps scoping, facts and plans.

*Design.*

- **What is kept** (`solid_compile::CachedAnalysis`): the facts and plans of the JSX transform
  (they own their data: D1) and the ids analysis wrote into the tree. Oxc's `SemanticBuilder`
  numbers every node and fills the scope, symbol, reference and label cells of the tree it
  analyzes, and facts, plans and the emitters read those ids back from the nodes; a fresh parse
  has none. `solid_semantic::Stamps` records them in visit order on a miss (3.7 ms over the
  corpus) and writes them into the fresh parse on a hit (3.7 ms, against 12.5 for scoping);
  `solid_compile/tests/cache.rs` checks over every probe and fixture that two analyses number a
  tree identically and that a stamped parse equals an analyzed one, and a tree of another shape
  is refused (the compile then analyzes).
- **Key** (`solid_compile::AnalysisKey`): the source, the file name (dialect, `lazy()` and
  refresh locations), `requireImportSource`, `passes` with their settings, the
  `AnalysisOptions` and the JSX pass's `Needs` (`lazy` beside it): everything the tree after
  the passes and the analysis depend on, and none of the printing options. The passes before
  the JSX transform (naming, refresh) change the tree, so their settings are part of the key:
  that keys the post-pass analysis by the inputs that determine the post-pass tree. The map
  hashes everything but the source, so an entry is the latest analysis of a file under given
  inputs (a new version replaces it), and a hit compares the source exactly: no hash collision
  can share an entry. TSRX modules and `compile_program`'s trees are not cached.
- **Bounds.** `SOLID_COMPILER_CACHE_MB` (default 64 MiB) of estimated size (17 bytes per
  source byte, measured: 137 MB of resident memory for the corpus's 8 MB) and 8,192 entries,
  least recently used out first; an entry larger than the bound is not kept. One mutex around
  the map (a lookup and a recency bump; the analysis is an `Arc` used outside the lock), shared
  by every call (sync, `transformAsync` on the thread pool, the Rust `compile`).
  `analysisCacheStats()` and `clearAnalysisCache()` expose it.
- **Invisible.** `solid-diff --repeat` compiles every outcome twice in a row with the cache on
  (361,883 outcomes: 0 differ, 84.6% hits); `solid-diff` holds 0 moved with it on and off (both
  in CI); `tests/cache.rs` compares cached and uncached output client-then-SSR and
  SSR-then-client, build and dev passes; `packages/compiler/tests/analysis_cache.rs` checks
  eviction order, the size bound and 16 threads compiling the same and different files through
  a cache that evicts as they run.

*Measured.* A hit compile takes 88 ms instead of 129 (−32%); a miss about 5% more (the key, the
source copy and the id record). The divan `corpus/app_build` (each module for the client, then
for the server, `lazy` on) goes from 36.4 to 33.9 ms (−7%). The Vite plugin's benchmark (527
modules, best of 5, cache on against off): an app build (client then SSR in one process, as
`vite build --app` or SolidStart run it) hits on half its compiles (287 of 577) and takes
152 ms either way; client and SSR builds in their own process never hit (±1%, noise); a dev
server transforming every module for the client and then the server never hits (0 of 855),
because the client's refresh pass changes the tree its JSX analysis reads (and naming the
server's), so the two keys differ. The compile is too small a share of a build's wall time for
a third of half its compiles to show, so the cache stays behind the flag rather than costing
every single-environment process its misses. An editor host (the same text analyzed on every
request until it changes) is where it would pay first.

**What.** In the host (napi), key the `Session`'s analysis slots by
`hash(source) × hash(AnalysisOptions) × compiler version`, kept in a bounded LRU across calls.
The client compile and the SSR compile of the same file then share parse, facts and plans; an
editor host keeps them across keystrokes until the text changes.

**Why.** The measured saving for the chained-vs-single call (§3.1) shows how much of a compile
is parse + analysis. The cache must be **invisible to output**: a "no cache" switch (rsvelte's
`Sharing::Isolated`, the report §10) runs `solid-diff` both ways in CI and fails on any
difference.

**Cost.** Small (under 1 week) once D1 and D2 exist. Memory bound and eviction policy need
measurement on a large app.

**Order.** After D2. Not before: a cache keyed on the whole `CompileOptions` would share nothing
between client and SSR. Since batch 7 the client and SSR keys of a module are equal (they differ
only when the two compiles configure `wrapConditionals`, the memo helper or the `lowerShow`
module differently), so the cache shares facts and plans between them, not just the parse.

### D4. Facts as a public, versioned query API

**Status: done.** `solid_compile::analyze(source, &AnalyzeOptions)`
(`crates/solid_compile/src/facts.rs`) runs the JSX transform's analysis on a `Session` (the `requireImportSource` skip and the attribute-value
normalization as `transform` does them with no pass, then `analyze_jsx`; no emit, no print) and
returns an owned `Analysis`: tables keyed by byte range, no `NodeId` and no internal type.
`expressions` (each value an element, component or fragment holds: role, whether it is
reactive and the `reads` that make it so, the compiler's own syntactic rule, call or member
chain with its root identifier; how the compiled code evaluates it, `Evaluation::{Static, Once,
Effect, Getter, Memo, Handler, Ref}`, read from the render plan; its folded value),
`elements` (native, component, built-in or fragment, built-in shadowing, root, parent, and the
plan's summary: layout and counts), `identifiers` (the bindings `StaticValues` resolves and
their values), and with `refresh` the refresh pass's `components` (signature, dependencies;
computed before the normalization, which changes a component's print, or in the same analysis
when the module has nothing to normalize), and with `component_shapes` (1.1) the
`component_shapes`: each function shaped like a component, the lint rules' definition
(`solid_semantic::components`, decided by its `Finder` on the table walk itself, a lowercase-named
function added when the call graph proves Solid renders it, `Calls::function_use`, built for the first function with JSX of
its own under `Host::SOLID`: free without the option; not the refresh pass's set, see D6). Queries by
position: `expression_at`, `element_at`, `identifier_at`, `component_at`,
`component_shape_at`, `expressions_in`, `reads_in`, `tracked_reads`. The host
exports `solidjs_compiler::analyze` (`AnalyzeOptions { compile, refresh, component_shapes }`,
types under
`solidjs_compiler::facts`) and the napi `analyze(code, options)`: one JSON string with UTF-16
ranges (the table converted once per source), parsed in `index.js` (`Facts` in `types.d.ts`).

*Versioning.* `FACTS_API_VERSION` is `major.minor` (`1.1`: 1.0 plus `component_shapes`). Every public type is
`#[non_exhaustive]`; within a major the API only grows (a table, a field, an enum variant or
string value, each bumping the minor); a removal, a rename or a changed meaning bumps the major.
A change of the compiler's decisions is not an API change; `crates/solid_diff/facts_api.golden`
(one hash of the public answers per probe) shows each one.

*Tests.* `packages/compiler/tests/facts.rs` (known cases: a signal read in JSX is an effect with
one call read, `props.x` an effect or a getter, a module constant static and folded, the static
marker, handlers, components, built-ins and a shadowed one, a lowered `<Show>`, refresh signatures
equal to `transformRefresh`'s, byte ranges, printing options ignored, skipped and failing
modules); `crates/solid_diff/tests/facts_api.rs`: over the 1,189 in-repo JSX inputs, each of the
10,889 expressions is located in the DOM output through the source map (9,212 are; folded
values are not) and the code around it must agree: a tracked one sits in a function handed to
`insert`/`effect`/`memo`/`spread`/`mergeProps`, in a getter, or is a call handed over as its
callee; an untracked one never does, relative to where its element is built; a folded string is
in the output. 0 disagreements. The golden test, and `__tests__/facts.test.js` for the JavaScript
surface (UTF-16 ranges, the probes' tables well formed and their folded values in the output).

*Measured* (divan, the corpus sample, DOM, no map): `transform` 15.3 ms, Rust `analyze` 10.7 ms
(−30%), the napi `analyze` with its JSON 12.3 ms (−20%); the analysis alone is 9.5 ms, the
tables and the tree walk 1.2, the JSON 1.6. Output unchanged (0 moved).

**What.** A stable Rust API over `solid_semantic::Facts` (which identifiers are reactive, which
JSX roots exist, which components, built-ins, imports, server functions, refusals), with a
`FACTS_VERSION`, and a napi `analyze(code, options)` that returns a serializable subset.

**Why.** A linter, an editor plugin, a devtools overlay, or the Vite plugin's HMR boundary
decisions all ask questions the compiler already answers. Today they would re-implement them in
JS (as `eslint-plugin-solid` does), and drift.

**Cost.** Medium (2 weeks). Most of it is deciding what is public: facts keyed by `NodeId` are
internal; the public form uses spans or stable paths and is serialized once. `solid-diff
--facts` and `crates/solid_diff/facts.golden` already give a golden test for the answers.

**Order.** After D1 (it reads the session), before D6 (lint rules consume it).

### D5. One `Diagnostic` model with fix suggestions

**Status: done (the model and the first fixes).** `solid_kernel::Diagnostic` carries
`suggestions: Vec<Suggestion>`, each `Suggestion { message, edits: Vec<Edit { span,
replacement }> }`, a complete alternative whose edits make the code compile without the
diagnostic. The Rust API's `CompileError::diagnostic()`/`code()` and
`CompileOutput::diagnostics` own them (byte offsets); the napi `transform`/`transformAsync`
return the error as data and `index.js` throws the same message with `code` and `diagnostics`
(UTF-16 offsets, line and column rendered once at the boundary), and returns warnings as
`TransformResult.diagnostics`; the Vite plugin raises the error through the plugin context at
the compiler's position (`loc`, a code frame) and keeps `code`/`diagnostics` on it, and reports
warnings with `this.warn`. Fixes: `solid/ref-optional-target` (a callback ref assigning the
member when its object is set; none for a chain ending in a call),
`solid/module-declaration-position` (an `export` of a declaration in a statement list loses
its `export`, a comment after it kept; an `import` moves to the module top with its leading
and trailing comments when nothing else binds its names; none for `export default`,
`export { }`, `export *`; both edits come from the token table, D7). No fix where none is known to be correct: the
member-tag `solid/parse` error (`<class.v />`: nothing can be named `class`),
`solid/option-value-jsx`, `solid/removed-attribute` (the replacement depends on intent:
`on:` is not `onClick`, `attr:` may mean a property). Tests apply each suggestion and compile
the result in every web mode (`packages/compiler/tests/suggestions.rs`, the vitest
`diagnostics.test.js`). Parse errors still carry no span (oxc's labels are not kept yet).

**What.** Extend `solid_kernel::Diagnostic { code, severity, span, message, notes }` with
`fixes: Vec<Fix>` where `Fix { message, edits: Vec<Replacement> }`, and render line/column once
at the boundary (the report §1.6). Compile errors, warnings and lint findings all use it; the
napi layer returns diagnostics as data, not only as thrown messages.

**Why.** One model means one renderer, one LSP mapping, one test format. Fixes are what make
lint worth running.

**Cost.** Small (1 week) for the type and the napi surface; each fix is then written per rule.

**Order.** Before D6.

### D6. A `Check` pass kind

**Status: done (the kind, the entry points, five rules).** `solid_check::Check`
(`crates/solid_check`, the analysis layer beside `solid_plan`: it depends on kernel, syntax,
semantic and plan only, so it cannot name an emitter, a pass or anything that changes a tree,
and it only ever holds `&Module`) reads the tree, the facts the JSX transform computed, the
plans when the caller has them and the `AnalysisOptions`, and reports D5 `Diagnostic`s whose
code is the rule id (`solid/<rule>`), with suggestions where an edit is known to be safe. A
check either walks the module itself (`run`) or asks for hooks (`visits`: each component, each
JSX opening element, each JSX child with its scope) that the runner calls from **one shared
walk**, so the rules together cost one walk; `solid_check::run(module, facts, plans, options,
rules)` runs a selection (`RuleSetting`: a rule and its severity). What checks read
(`solid_check::NEEDS`) lies within the JSX transform's own facts (asserted in `solid_compile`).
A rule may also declare `Needs::TYPES` and leave a case to the type layer (D12): without one,
the compile's checks resolve it to the rule's fast-facts result.
Nothing is reported in server-only code: `"use server"` functions and modules and, to a fixed
point, the module's unexported functions referenced only from them (JSX there renders once, on
the server): the facts layer's `solid_semantic::server::ServerOnly`, computed on demand with the
server-function pass's own directive test. TSRX modules are not checked (lowered tree; a TSX fix would not be TSRX); D11
gives the tools what they need to check them (the origin table and the fix filter).

*Entry points.* `solid_compile::check(source, &CheckOptions { transform, rules })`: the
transform's preparation and `analyze_jsx` on one `Session` (no pass, no emit), then
`Session::run_checks`; it returns the analysis's warnings and the rules' diagnostics, or the
compile error `transform` would report (ReactiveScript's ask 3). `transform_with_checks(source,
options, cache, rules)`: the rules on the compile's own analysis, before the JSX pass changes
the tree (a cache hit's facts included); with `passes`, on the first analysis the passes read
(the module as written), the facts slot grown to the union so it is one scoping. Host:
`solidjs_compiler::check(source, &CheckOptions { compile, rules })`, `check_rules()`,
`CompileOptions::checks`; napi `check(code, options)` (`rules`: id to `"off" | "warn" |
"error"`, all as warnings when absent; JSON with UTF-16 offsets), `checkRules()`, and
`transform`'s `checks: true | { [rule]: level }` (an unknown rule or level is an option error).
`types.d.ts` (`CheckOptions`, `CheckRules`, `CheckRuleId`) and the package README document them.

*Rules* (eslint-plugin-solid's names and semantics, MIT, narrowed to what the facts decide;
every one tested reported and not reported, every fix applied and re-checked):

<!-- rule-list:architecture-rules begin: generated from docs/rules/listing/ by `SOLID_UPDATE_RULE_LISTS=1 cargo test -p solid_project --test rule_lists` -->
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
- `solid/event-handlers` (rule: event-handlers): an attribute named like an event handler that
  Solid 2 does not bind as one or binds to an event no browser fires, from the compiler's own
  event rule (`solid_semantic::events`, `jsx::is_event_name`): a function written as
  `onclick={fn}` (an attribute: its source text, never run; fix `onClick`; only a declared
  event's name or a React spelling, not `once`/`online`), React's `onDoubleClick` (fix
  `onDblClick`) and `on<Event>Capture` (no fix), a constant bound as a listener because the
  element has a spread (`{...rest} onClick="code"`: throws, unless a later spread supplies it;
  fix `onclick`). No fix next to a spread that is no object literal (it may carry the handler)
  nor for SVG `onbegin`/`onend`/`onrepeat` (the browser fires `endEvent`). Only where TypeScript does not check the attribute (D12, `TypeScope`: unchecked
  JavaScript, `// @ts-nocheck`; an object literal spread's undeclared props; an element whose
  one spread is `any`, asked with the `Ask::Any` gate).
- `solid/imports`: `import { X }` from `solid-js` or `@solidjs/web` that does not link (no file
  the module can load exports the name: `Ask::MissingExport`, from the resolver's runtime link
  fact), where eslint-plugin-solid's `v2` table places `X` in the other module, only in
  JavaScript that TypeScript does not check and no TypeScript program can emit (TS2305
  otherwise). A name the module re-exports is the same binding: not reported. Fixed by moving
  the specifier into the file's import of the other module when that import links
  (`Ask::ExportedBy`) and no comment stands in either declaration; nothing without a project
  host.
- `solid/jsx-no-script-url` (security): on a native element a web renderer lays out, a
  `javascript:` URL (the WHATWG parser's scheme) that the element's own attributes leave in a
  URL sink (`solid_html::url`, by the render facts' namespace per mode) in a build the mode
  facts do not rule out; the value from the compiler's folded text, the printed text of a
  constant, or the constants' known start (`Values::prefix`). No fix; nothing TypeScript
  rejects; not a component's prop nor an imported constant.
- `solid/no-boolean-enumerated-attribute`: a boolean on `draggable` (`true` bare or `{true}`,
  `{false}`; the constants' attribute value, `CheckCx::attribute_value`) on an HTML element by
  the parser's breakout list (`solid_plan::breaks_out`, not a universal tag), where the state
  it prints (`effective::print`: `""` or no attribute, no keyword) differs from the element's
  default (`true` on a tag not draggable by default, `false` on `<img>`); the element built
  (`Render::in_root_tree`), the attribute the sole writer in every web mode (`Render::emitted`,
  `Writers::of`), rendered by a build (`CheckCx::reach`), only where nothing hydrates
  (`hydratable` or `server_render` known `false`) and TypeScript accepts the value
  (`report_where_accepted`). No fix (`docs/rules/no-boolean-enumerated-attribute.md`).
- `solid/no-browser-globals-in-server-function`: an unbound `document` read in a server function
  the pass extracts (`server::extracted`, the slot `CheckCx::server_functions`) that is the
  body's first evaluation not proven to complete normally (`solid_semantic::effects`), where
  M proves it runs in the server build; only `document` (no server runtime defines it); only
  where the host attests the pass (`serverDirective`) and no DOM shim (`server_installs_dom`),
  and TypeScript accepts the token (the `Ask::Rejected` gate, in server code).
- `solid/no-destructure`: props destructured in a component's parameter (fixed to `props` and
  `props.key` at each use, a shorthand kept, when every property is plain, every use a read, and
  `props` is neither bound nor read in the function but by a local the fix removes) or in its
  body (`const { a } = props`, the props being the parameter or Solid's `merge`/`mergeProps`/
  `omit`/`splitProps` of it), unless no local is read anywhere but where Solid binds a value
  once by design (a native element's handler or `ref` given the local, a component's tag,
  `/*@static*/`), or the parameter binds each key directly and every use of the function is a
  direct call whose arguments are primitive literals or object literals of them
  (`Calls::function_use`), or every key it takes (a plain local, a default the evaluation
  fact proves constant; a rest only when every prop is) is constant at every render site of a
  component only this module's tags render (`CheckCx::prop_constancy`): there it holds what
  `props.key` would; and a prop's value destructured in the body (`const { a } =
  props.inbox`) when one of its locals is read in a tracked JSX position (a read through it
  included: `a()`), fixed by reading each member at its uses and removing the declaration. No
  fix for a default (`merge` keeps an explicit `undefined`, a default does not) or a rest
  (`omit` is Solid 2's). A called local stays an unbound call (`(0, props.show)()`: `this` stays
  `undefined`, and `{show()}` still inserts the callee itself); no fix where a local is called in
  a function of the component's own (a handler: with the prop absent, the error names the
  callee as written) or used as a tag (`<props.Icon>` is a method call on the server) (#61).
  No fix, in any file, where the component writes what a moved read could see: any member
  written (an assignment of any kind, `++`/`--`, a destructuring assignment's or a
  `for…in`/`for…of` head's target), a `delete`, a props object's binding or a replaced local
  written; nor where TypeScript's narrowing of a local would be lost, or whether TypeScript
  checks the file is unknowable (a pragma its versions read apart) (#170). No member fix where the component may hand on a value at a path strictly above a local's (`props.inbox` above `inbox.value`; the props themselves, a method of them called, above every path) to code that can mutate it: a call's or `new`'s argument, a method call's receiver, a tagged template, a member tag's object (`<props.inbox.View />`), a component's prop, spread or child, a `ref`, `use:` or `prop:` attribute or event handler, an iterator, `await`, `using` or conversion, or a value bound, returned or stored anywhere but the body's own top-level declarations; nor where it calls `eval`. The moved read could see what that code wrote (#181). Handing on the local's own value, or one below or beside it, keeps the fix. It owns destructuring props; `solid/reactivity` the reads bound whole
  and the signal and store reads.
- `solid/no-innerhtml` (security): on a native element a web renderer lays out, `innerHTML`
  (or `prop:innerHTML`) whose value is not proven to be text the program writes (the text
  fact, `solid_semantic::written`: the constants' result leaves and closed data; anything
  dynamic or unknown is reported, and no type is asked of the value: a type says what the
  program claims, not where a value comes from), `innerHTML` the server drops for the children
  while the DOM keeps it (the writers' `kept` content writers per mode; not where both print
  the same, `print::children_markup`), a constant with no markup (`print::markup_text`; fixed
  to `textContent` where the DOM write is final and nothing in the module can run with the
  element first), React's `dangerouslySetInnerHTML` (no fix). Every report gated on TypeScript
  reporting no TS2322 in the attribute (`Ask::Rejected`) where it may check the file.
- `solid/no-invalid-server-capture`: the server-function pass's capture check exposed
  (`solid_semantic::server::invalid_captures`, the pass's validator going on past its first
  error): a function-level server function reading a binding declared between the module and
  itself, or a marked arrow's `this`/`arguments`, each at its reference, in server-only code
  too, and `new.target`, `super` and an enclosing class's private names. The pass's
  eligibility, gate and literal directive, the directive the host's pass extracts
  (`serverDirective`: Vite's `serverFunctions.directive` where its filter admits the module,
  `false` elsewhere; `solid-check.json`'s for the CLI and the LSP, unknown where it names
  none), nothing where no pass runs or none is known, nothing on a `.tsrx` module (Vite's pass
  runs on its compiled output there). The method error stays `solid/valid-use-server`'s. The JSX
  transform never runs that pass and `transformDirectives` runs no rules; in Vite the pass
  rejects a capturing module before the JSX compile's rules see it: one report per channel. No
  fix.
- `solid/no-module-scope-reactive-primitive`: a proven `createSignal(value)` (`Calls::primitive`,
  `value_first`, its setter bound) created in the module's own body where the server build runs
  it (`CheckCx::reach`), in an SSR compile (`module_build` the server's, `server_render` true),
  or in a project host where the build fact proves a server build renders the export holding
  the tag per request (`CheckCx::loads`, the `Ask::Rendered` gate at that export; loading the
  module is not enough; a test runner's file is silent), whose setter's only use (`Calls::uses`)
  is a call with a parameter or member read (`CheckCx::value`'s source) in a component this
  module renders by a tag (`Calls::runs`: `Scheduled(Render)`) held directly by an export, at a
  point and from a tag M proves runs in the server build. No fix. One walk of the module, only when a write survives (`Check::run`).
- `solid/no-react-specific-props`: `className`/`htmlFor`/`key` on a native element the DOM or
  SSR output lays out (`universal_tag` decides: a universal renderer's elements are left
  alone); the compiler writes them as plain attributes (`setAttribute(el, "className", ...)`).
  Reported only where TypeScript does not already report TS2322 on the attribute (Solid's JSX
  types declare none of them): a file it does not check, or the type layer's no.
- `solid/no-restated-default-options` (style): an option or prop passed the value Solid 2.0.4
  uses without it, from one table (`solid_semantic::defaults`: primitive options read by their
  truth, `mapArray`'s and `<For>`'s `keyed: true`, `<Show>`'s `keyed={false}` where
  `lowerShow`'s verdict is the same without it), on a proven primitive call or Solid component
  (`Calls::primitive`, `Calls::component`, built with the host's aliases: none that may apply
  to Solid), nothing that can observe the options object (`defaults::restated`), no prototype
  named in the module (`CheckCx::standard_prototypes`), written as a literal
  TypeScript accepts there (`defaults::literal`), nothing else supplying it (the component's
  props, `ComponentProps`; the options object's keys, `values::keys`), not where TypeScript
  reports the span (TS2322/TS2353/TS2769, asked). Fixed by the comments fact's removals
  (`fix::remove_attribute`, `remove_property`, `remove_argument`), declared to the fix check
  as the same behaviour. On the shared walk (`Check::jsx_whole_element`, `Check::call`).
- `solid/no-single-arg-create-effect`: Solid's `createEffect`/`createRenderEffect` called with
  one argument where that throws: a proven primitive call (`Calls::primitive`, `arity` 1) whose
  package (`PrimitiveCall::package`) throws in the build that runs the module (`solid-js` in the
  client build only, its server entry running the call; `@solidjs/signals` in either), the build
  being the host's (`RenderConfig::build`: a compile's own `generate`, a project's with no
  server render from its resolver's platform and conditions; else, in a project host, the build
  fact's proof that the client build loads the module, `CheckCx::loads` and the `Ask::Loaded`
  gate; unknown is silent, a test runner's file among them), the identity the host's too (`CheckCx::solid_host`: no bundler alias and no
  redirect of the project's own resolver, `Resolver::solid_redirects`), the call proven to run there
  by the mode facts (`CheckCx::reach`, asked for a candidate only). Only where the coverage fact
  proves the file unchecked (`report_unless_checked`: TypeScript rejects the call, TS2554). No
  fix. On the shared walk (`Check::call`).
- `solid/no-store-mutation-outside-setter`: a depth-one write (assignment, update, `delete`) to
  the binding that holds a proven store's proxy (`Calls::tracked`: `createStore`,
  `createOptimisticStore`, `createProjection`) over a fresh object or array literal, in the
  own code of a timer's callback written in place that no site of the module calls
  (`Calls::runs`, `Calls::sites`), in a module that replaces no timer global; only a project
  host's proven client build (`Host::ask_redirects`, `CheckCx::module_build`). No setter or projection draft is open there, and
  Solid 2.0.4's store traps ignore the write. Only where TypeScript accepts the write
  (`report_where_accepted`). No fix. A walk of its own, in a module holding a proven store.
- `solid/no-unassigned-vars`: a `let`/`var` with no initializer and one declaration that the
  scopes show read and never written, unless a `ref` the compiler assigns names it
  (`solid_plan::assigned_ref`, the plans' own rule per element kind) or its only reads become a
  ref or a ref's fallback (`ref={c ? el : f}`, `ref={el ?? f}`, `ref={el ? el : f}`:
  `undefined` there is no ref); not with a direct `eval` or `with`, nor at the top level of a
  possible classic script (`solid_semantic::script`: no import or export, its globals are other
  scripts' to assign; never a file the compiler transforms, JSX, `.jsx`/`.tsx` or `.tsrx`,
  which is an ES module, nor CommonJS, where a top-level `var` of a module function
  parameter's name keeps the parameter's value), nor a namespace's exported `let`/`var` (a
  property of the namespace object, `N.x`, which `N.x = 5` writes). Only where TypeScript checks nothing (D12):
  in a checked file (a TypeScript dialect, `.tsrx` included, or `// @ts-check`) its
  control-flow typing reports these variables where a read can go wrong (TS2454, TS2722,
  TS18048, TS7005, TS7034), so the rule is silent there and what TypeScript accepts is a
  documented false negative; under `// @ts-nocheck`, every case; in JavaScript with no pragma
  the coverage fact decides (`TypeScope`, D12 *Host facts*): none where a checking program
  holds the file or the host cannot tell; where the host knows no checking program holds it,
  every case but what `checkJs` would report (a JSDoc `@type`, an exported `let`/`var`, a
  script global read in a flow container), kept so the move to the fact added no report. In sloppy code (a possible classic script or CommonJS), a `var` an Annex B
  block function assigns and `var arguments` are skipped. A pruned walk: only the statements
  and expressions holding a candidate's declaration or JSX (`Extents`); whether a read is in a
  function is found once per scope; a ref's conditionals are decided in one walk.
- `solid/no-unused-signal`: a `createSignal` tuple, destructured in a `const`, over a primitive
  literal (or nothing) and with no options, from the facts layer's
  `solid_semantic::signal_tuples` on the call-graph facts (`solid_semantic::calls`: the proven
  primitive, the tuple's standard shape, every value use of each half, opacity), built only where a light pre-check leaves a report possible. **Never written**: no
  setter, or one with no value use, while the getter is read. **Never read**: the setter used,
  every use of it a call whose result is dropped and whose arguments cannot let the value out,
  and the getter absent or with no value use (every use is a read: no code, the module body
  included, is provably untracked); an updater's parameter inert only while every value written
  is a non-bigint primitive. Report only, no fix. Not stores or optimistic values, nor an exported
  declaration, nor a module importing Solid's `DEV` or `getOwner`, binding a Solid module as a
  whole (namespace, default, dynamic `import()`, `require`) or reading an owner's
  `sourceMap`. A binding TypeScript reports unused (TS6133) is left to it wherever it
  checks the file (D12: `solid_semantic::pragmas::type_checked` with the host's
  `AnalysisOptions::checks_js`; no `tsconfig.json` option is read).
- `solid/no-write-in-pure-computation`: a signal's or store's setter called by its name directly
  in a pure owned scope, where Solid 2.0.4's dev build throws (`REACTIVE_WRITE_IN_OWNED_SCOPE`),
  decided only from the call-graph facts' confident core (`solid_semantic::calls`): the scope a
  proven `createMemo` compute, a proven `createEffect`/`createRenderEffect` compute half with a
  literal effect half, or a component rendered only by tags naming its own binding and not
  escaping; the setter the standard tuple's of a proven `createStore` or of a proven
  `createSignal` over a non-function value with no options or a plain literal leaving
  `ownedWrite` off; the write in the scope's own body (`Reach::Yes`), not in JSX it holds nor
  in a component's parameter defaults. The scope created only by the module's own code: no
  function that escapes (another module, a cleanup) reaches a site creating it or a function
  enclosing it (Solid's guard stands down during disposal), and no such site sits in the
  props or children of a component other than Solid's `Show`/`For`/`Switch`/`Match`
  (`Site::props`: getters the component may read in its cleanup); nothing in a module
  referencing `onCleanup`. Nothing in a module mentioning `isServer` or `import.meta.env.SSR`. Report only.
  A light walk (a necessary condition, linear: JSX depth per function) gates building the call
  graph.
- `solid/prefer-for`: `{items.map(item => <li />)}` as a JSX child that the compiler
  re-evaluates (the JSX facts: it reads something reactive, no static marker) and that holds
  JSX, over a receiver proven an array (`Origins::is_array`, or the type layer's
  `Ask::ArrayMap`, with `Ask::Declared` at each name the receiver is read through; unknown:
  silent; either only where TypeScript checks the module, #171,
  unless the receiver is a dense array the facts prove, `Origins::dense_array`), but not a plain list (evaluating
  it subscribes to nothing, and its mutation re-runs nothing; a literal of constants, or a
  `const` holding one: `Origins::constant_array`; a fresh array the built-ins make from values
  that read nothing, `Array.from({ length: 5 })`, `[...Array(3)]`, `Object.keys(CONFIG)`:
  `Origins::built_array`, the evaluation fact; Solid 2.0.4 runs each row of such a `.map`
  once, as `<For>` does); fixed to `<For each>` only over a dense array made where it is
  written (an array literal without a hole, `Array.from`, `Object.keys`/`values`/`entries`, an
  array method of one: no type trusted, no binding followed), when `For` is the
  built-in there (imported by the same fix when unbound, so TypeScript resolves it:
  `CheckCx::built_ins_for_fix`), for a callback with no parameter, the item, or the item and an index (each
  read of the index becomes `i()`: `<For>` passes an accessor). No fix inside JSX a user
  component is handed (its children or an attribute's value, at any depth): the component may
  read the rows without inserting them, and in hydration `.map` and `<For>` create them at
  different times, which shifts the later elements' hydration keys (#61).
- `solid/prefer-structured-class`: a native element's `class` built as a string (eslint-plugin-
  solid's trigger: a template or `+` holding a conditional, logical or call part, or
  `.join(…)`), decided from the facts only: the writers (FACTS2 W, `Render::writers`, DOM mode:
  the attribute is the class's sole writer, `Sole::Yes`: no spread, no `ref` in any form, no
  other spelling or refused form, not a custom element; no class token written apart; its one
  write is this value, not under a static marker, `WriteValue::Dynamic { marked }`, and bound
  in an effect, `WritePath::Unknown { effect }` under the host's `RenderConfig::effect_wrapper`;
  not a compile for the server), the evaluation fact (FACTS2 E, `CheckCx::reruns`:
  `Reruns::Yes`, a proven signal, memo or store read of a source `Calls::changes` shows can
  change; `untrack`, closed data, props, unproven calls, a memo over constants and a signal
  nothing writes are not) and the printed text (FACTS2 P: each piece's result leaves,
  `Values::leaves`, every one known; `print::class_item`: each outcome's token sequence, the
  same as a class array's item prints in the DOM and on the server, no inherited name, index
  or repeat; `print::class_array`: the array's writes keep that order, one piece changing, the
  last that prints, with at most two outcomes where the element may hydrate), then whole class
  names (no outcome glued to a name before it) and a list (a class always there before the
  piece that changes). What is promised is the sequence of class tokens after every write, not
  the white space around them. Report only: the string form rewrites the whole attribute and wipes classes code
  outside the element adds, the array form keeps them; no fact proves which one the page sees.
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
  tagged template or member read rooted at a global or an import through members only, not a
  primitive call given a memo's, an effect's or a root's function; the `await` of such code's
  value), and then only when the source did not escape the module (it, or a function that reads
  it, is passed, stored, returned, exported or handed to a component's props; for a store, also
  a member of it passed on, not only converted: a nested proxy; `Calls::escaped_sources`) and
  feeds no memo such code may reach (`Escapes::feeds`). When that code calls an accessor or runs
  code the module does not see, only a plain signal's call after the `await` may be reported: a
  memo's, a prop's or a store's read may be computed from what it read. Any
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
- `solid/removed-api`: Solid 1.x APIs and forms that fail under Solid 2.0.4. An import of a 1.x
  name from `solid-js`/`@solidjs/web` that does not link (`Ask::MissingExport`, the runtime link
  fact), or from a 1.x subpath that loads nowhere (`Ask::MissingModule`, one report at the
  module), only where TypeScript does not check the file (TS2305/TS2307 otherwise) and no
  alias touches Solid; a name only where the module keeps a use of it that may run in the
  host's build (`CheckCx::import_use`: import retention, `solid_semantic::retained`, with the
  mode facts and `CheckCx::module_build`; a build that leaves Solid external drops an unused
  import, and then nothing fails); fixed only `equalFn` → `isEqual as equalFn` where `isEqual`
  links (`Ask::Renamed`). The link facts answer for every copy of the package the workspace
  holds (a bundler may resolve from another root), and the coverage fact follows what an
  editor attests of its inferred project (`solid_project::InferredProject`). And a removed 1.x attribute form where the host's web output refuses it:
  the compiler's own verdict (`solid_plan::effective::Verdict::RemovedAttribute`, every one) in
  the modes the host's render configuration names (`CheckCx::host_modes`), renamed, only in a
  check-only host (`CheckCx::host_compiles`: a compile reports its own error) and where
  TypeScript reports no TS2322 in the attribute (`Ask::Rejected`). Nothing without a project
  host for the imports, nothing for an unknown or universal output.
- `solid/require-async-server-function`: a function the server-function pass extracts
  (`server::extracted`, the slot `CheckCx::server_functions`), not `async`, whose every
  `return` gives a value that is never a Promise (syntax only, no types), where TypeScript has
  no expected return type to check them against; the message states the client's call under
  the default runtime only (`docs/rules/require-async-server-function.md`).
- `solid/self-closing-comp` (style): an element with no children written with a closing tag,
  "no children" being the compiler's (`solid_plan::text::trim_jsx_text` drops every child), so
  the fix (` />`) compiles byte for byte the same (but for where the printer keeps a comment
  written in a tag); the plugin's options as configured static
  instances (`SelfClosingComp::with_options`, picked by `solid_project`'s `Config::checks` from
  the rule's options), which also report the other way (`></tag>`).
  Beside a spread or a content property too: whitespace children are none there in every mode
  (`solid_plan`'s `has_jsx_children`, which the DOM, SSR and universal emitters read alike).
  ASCII whitespace only (SSR
  reads a non-breaking space as an `<option>`'s value). On the shared walk
  (`Check::jsx_whole_element`).
- `solid/style-prop` (style): a native element's `style` as the render facts' writers say it is
  written (the plan's winner of the style sink, no later spread, no unordered spelling, the
  host's output mode known): a camelCase key, which no CSS property spells (Solid 2.0.4 writes
  names as written; `setProperty` and the CSS parser drop it), named by the style object fact
  (`CheckCx::style_object`: the constants' keys, `values::keys`, and for each the property both
  readers of the key see, `print::style_name`), reported only where TypeScript does not
  (TS2353/TS2561, asked), renamed only where that adds one declaration and changes no other
  (the key defined once, beside keys that write nothing); a string written in place (the
  plugin's default), whose fix, the object of its declarations, comes from the printed-text
  fact (`print::style_declarations`: what every mode sets for the text, plain declarations
  only, and only where the object prints the string's own text). Fixes declared to the fix check (`Renames::Styles`) and held
  to Solid 2.0.4 there. On the shared walk (`Check::jsx_whole_element`).
- `solid/valid-use-server`: a server directive the server-function pass ignores or rejects,
  from the pass's own facts, report only. A module-level directive file's export whose traced
  value is never a function (a literal, template, array or object literal, unary, binary or
  update expression: `ExportedBinding::not_a_function`), which Solid 2.0.4's
  `registerServerReference` throws on at load; nothing where the pass rejects the file. A
  directive on a method, getter or setter: the pass's own error and message, in a check-only
  host only (`Host::compiles`: a compile leaves it to the pass, one owner). The directive's
  exact text as a string statement past a module's or function body's prologue
  (`server::misplaced_directives`), not in server-only code. Only where the host's pass runs
  (`serverDirective`). No fix (moving a directive moves code between client and server), no
  near misses or templates (intent is not a fact), no client wrappers.
- `solid/validate-jsx-nesting`: the compiler's template verdict renamed (FACTS.md V). The
  templates each web mode's `validate` refuses (`CheckCx::invalid_templates`: the emitters'
  layout, `solid_compile::verdicts::layout`, lent through `Shared::with_layout`, on the render
  facts' plans), reported only in a check-only host (`CheckCx::host_compiles`), where every
  mode the host may build refuses it, Solid compiles the JSX (`Calls::solid_jsx`) and a build
  may render it (`CheckCx::reach`); not where an attribute may keep it. A tag-level pre-filter
  in the JSX facts (`JsxFacts::may_restructure`: HTML nesting, SVG content and raw text, each
  within its template) skips a module whose templates certainly round-trip. No fix (`docs/rules/validate-jsx-nesting.md`).
<!-- rule-list:architecture-rules end -->

*Facts.* The rules decide from facts, not from the shape of the syntax: D4's scopes, JSX
classification, static folding and built-in shadowing (`shadowing_at`, the same rule as the
compiler's per-tag answer), the facts layer's import table and value origins
(`solid_semantic::imports`, `solid_semantic::origins`, shared with `solid_project`), its
component shapes and server-only code (`solid_semantic::components`, eslint-plugin-solid's
component rule, decided by its `Finder` on the rules' shared walk and shared with the facts
API's `component_shapes`; `solid_semantic::server::ServerOnly`), D8's summaries and, last,
D12's type answers. The component shapes are not the refresh pass's registrations (top-level,
capitalized, at most one parameter, JSX or not): neither holds the other, and each stays its
consumer's. `crates/solid_check/README.md` holds the audit: each decision a rule made from
syntax, what it reads now, and what is kept because it is the rule's definition
(eslint-plugin-solid's naming conventions, JSX's native tags, control flow).

- *Value kinds* (`Calls::kind`, fact C2; no rule reads it yet): what every value a proven
  `createSignal` or `createOptimistic` holds is (`Primitive`, `DenseArray`, `PlainObject`, or
  `Unknown` with its reason), its first argument and every setter write built in place joined
  (an updater through its parameter: a least fixed point over the signal's own writes), an
  array or an object kept only when nothing may change it in place (`Unkinded::Shared`); any
  other setter use is an escape. Found per signal on its first question. Store paths are not
  followed (`Unkinded::Store`); the realm's built-ins are intact, as for `Origins::dense_array`.

*Tests.* `crates/solid_check/tests/` (per rule, and server code); `crates/solid_diff/tests/
checks.rs` over the 4,794 JSX inputs (in-repo and corpus): every diagnostic on an in-repo input
listed in `checks.golden` and reviewed, every suggestion (462) compiles and removes one
diagnostic of its rule, `transform` with every rule prints byte for byte what it prints without
and reports the same rule diagnostics as `check`; `solid-diff --checks` (every task's
`transform` with `checks: true`): 0 of 98,148 repo and 0 of 263,735 corpus outcomes moved;
`packages/compiler/__tests__/checks.test.js` (UTF-16 offsets, fixes applied in JavaScript,
levels, option errors, the probes in DOM and SSR with and without checks, refresh `passes`).

*Findings.* On the in-repo inputs the rules report 101 diagnostics (`checks.golden`); none is a
false positive of its rule's definition, and the real-app examples (`conformance/solid/
examples`) report only `sierpinski`, which destructures props and returns early on purpose
(static recursion sizes). The rest are compiler probes and Solid's runtime tests, which read
props and signals once and branch at setup deliberately (they test exactly that). Precision
work the review drove: server-only code (the Solid 2 examples' server components), IIFEs and
methods are not components, `.map` to strings or over a constant literal is not a re-created
list, and a captured value read through (`location.query.show`) is not stale. The corpus (third-
party Solid 1 and 2 code) reports 453, sampled and genuine by the same definitions (most:
destructured parameters in route components, `.map` in children, early returns on loader data).
eslint-plugin-solid's own suites for the shared rules are ported
(`crates/solid_check/tests/eslint_plugin_solid.rs`): every valid case is silent but one the
plugin's own comment leaves to its `reactivity` (`let { a } = props`), and each invalid case is
reported or listed as an intentional non-report with its reason (runtime semantics of Solid's
API, reads outside JSX, handlers: see `docs/real-apps/lint-comparison.md`, "Rules improved").

*Measured* (divan, the corpus sample, DOM, no map, medians): `check` (every rule, with its
JSON) 9.9 ms, `analyze` 12.6 ms, `transform` 15.9 ms, `transform` with `checks: true` 17.0 ms:
the five rules cost about 1 ms on the compile's own analysis (0.7 ms of rules cold, one shared
walk; separate walks per rule had cost 2.4 ms), and `check` is the analysis plus the rules,
cheaper than `analyze` (no public tables). Without `checks`, `transform` is within noise of
main (`corpus/jsx_dom`, `fixtures/dom`, `fixtures/ssr_hydratable`, interleaved runs).

 Beside `Pass` (mutating), a `Check` that takes `&Module`, `&Facts`, optionally
`&Plans`, and pushes `Diagnostic`s. It never mutates and never emits code. Lint rules are
`Check`s; the compiler's own validations can become `Check`s too. `transform` can run selected
checks for free on the same session; a `check(code, options)` entry runs only analysis + checks.

**Why.** Lint on the compiler's facts sees exactly what the compiler sees (reactivity, built-ins,
renderers) at no extra parse. The phase split already guarantees checks can run anywhere after
analysis.

**Cost.** Small for the kind and the entry point (under 1 week); each rule is its own work.

**Order.** After D4 and D5.

### D7. A lossless token table in `solid_syntax`

**Status: done (the table, its queries, the test, and the first consumer: the
`solid/module-declaration-position` fixes).**
`solid_syntax::tokens::Tokens` lays out every byte of a TSX/JSX/JS/TS source as one entry:
a token with oxc's lexer `Kind` (`JSXText`, `TemplateHead`/`Middle`/`Tail` with their backtick
and `${`, `RegExp`, `LParen`, a `Str` whose quotes are its text) or trivia (`Whitespace` runs,
`Newline` runs, `Comment(Line | Block | Jsdoc | Pragma | Hashbang)`, `Bom`). It is built by
parsing the source again with oxc's token collection on (`TokensParserConfig`): oxc's parser
decides regex against division, template pieces, JSX text and `>>` in type arguments from its
context, which a lexer alone cannot; the gaps between tokens are filled from that parse's
comments, and anything else in a gap is an error (`LexError::Unclassified`), never a silent
loss. Offsets are UTF-8 bytes; stored as parallel `starts: Vec<u32>` and `kinds:
Vec<EntryKind>` (6 bytes an entry, an entry ends where the next starts).
Lazy: `Module::tokens()` builds it on the first call and keeps it (a `OnceLock` on the module;
`None` for the compile's TSRX module; the tools' TSRX module answers with the `.tsrx` lexer,
D11);
`Tokens::of(&Document)` and `Tokens::lex(source, source_type)` build one without a module. A
normal compile never asks, so it pays nothing: the divan bench, best of 5 interleaved runs, is
within ±1.1% of main on every workload. When D1's `Session` wants it shared across consumers
(lint, a formatter, the LSP), it becomes a session slot filled the same way: the module's
`OnceLock` already gives one table per parse.
Queries: `entry_at`/`token_at(offset)`, `entry_starting_at`/`entry_ending_at`,
`previous_token`/`next_token` (trivia skipped), `tokens_in(span)`, `find_token(span, kind)` (the
`export` of an export declaration without slicing), `leading_comments(span)`/
`trailing_comments(span)` by line rules (a comment on the previous token's line before a line
break trails it; a run with no line break leads the next token), `with_trailing_whitespace`
(deleting a keyword keeps the comment after it), `line_breaks` (blank lines; `\r\n` once).
`check_lossless(source)`: entries non-empty, contiguous from 0 to the end on character
boundaries, each trivia entry holding only its kind, and laid end to end the source.
`crates/solid_syntax/tests/lossless.rs` runs it on every TSX/JSX/JS/TS input in the repository
(probes, `conformance/solid`, the compiler's fixtures and tests, the Vite plugin: 2,109 files,
8.7 MB, 2.4M entries) and the fetched corpus when present (5,484 files, 15.5 MB, 4.0M entries),
and checks every AST node starts and ends on token boundaries (3.3M nodes; a template quasi sits
inside its token, an empty JSX container's expression and the hashbang are checked as trivia),
plus 2,000 generated and mutated modules from `solid_fuzz::generate` (no panic; lossless when
they parse) and edge cases (BOM, CRLF, hashbang, U+2028, regex after `)` and at a line start,
nested templates, `>>` in type arguments, `<T,>` in TSX, `a < b && <i/>`). Cost
(`cargo run --release -p solid_syntax --example tokens_corpus`, best of 5): 51.7 ms for the
corpus against 33.8 ms for a plain parse (1.5x), 24 MB of table for 15.5 MB of source.
First consumer: `solid_plan::precheck`'s `solid/module-declaration-position` fixes, which
ask `Module::tokens()` only once that error is raised (a compile without it builds no table).
The `export` fix is `with_trailing_whitespace` of the statement's first token when it is
`Kind::Export` and the next token starts the declaration (`export /* c */ const x` gives
`/* c */ const x`); the `import` fix moves the import with its `leading_comments` and
`trailing_comments`, its lines' indentation dropped and the file's line break (`\r\n` in a CRLF
file) after it, and deletes its whole line when nothing else is on it. A tree whose spans are
not the source's (the fuzz span property) misses the token lookups and gets the error without
a fix (`crates/solid_fuzz/tests/fixed.rs`).

**What.** A side table of every token, trivia included (whitespace, comments, parentheses,
quote kinds), beside the oxc AST, with a `check_lossless` test: the tokens laid end to end are
the source, for every fixture, probe and corpus file. Not a CST; the AST stays as it is
(the report §1.5, §5).

**Why.** Groundwork for a formatter and for autofixes that preserve comments and formatting.
Without it, every fix re-derives trivia by scanning bytes.

**Cost.** Medium (2 weeks). oxc already exposes tokens and comments; TSRX needs its own pass.
The test is cheap once the table exists and runs over the whole corpus.

**Order.** Independent of D3–D6; schedule when a formatter or non-trivial autofix is planned.

### D8. Per-module summaries with a hash

**Status: done for project files.** `solid_summary::summarize(source, path)` (new crate
`crates/solid_summary`, above the pipeline: it reads `solid_syntax` and D4's public
`solid_compile::analyze`, nothing internal; no `solid_compile` change) and the store, cutoff and
queries in `solid_project` (`Project`, `query`).

*The summary.* Per export, by exported name, a `Binding`: `Local(ExportKind)` or
`ReExport { specifier, imported }` (`imported`: a name, `"default"`, or the namespace); the
`export *` specifiers; and a `server` flag for a `"use server"` module. Kinds:

- `component`: what the refresh pass registers, read through D4 (`analyze` with `refresh`: a
  capitalized, sync, non-generator function or arrow with at most one parameter; a call-shaped
  declarator the module renders as a JSX tag or marks `@refresh component`), plus the same shape
  rule applied directly (so `@refresh skip`/`reload`, document shells and modules the
  transform refuses still classify), `lazy()`, an anonymous default export of that shape holding
  JSX, and any otherwise-unknown binding D4's element table shows rendered as a component tag;
- `context` (`createContext`), `signal` (an accessor or signal tuple: `createSignal`,
  `createMemo`, `createAsync`, `createResource`, `createOptimistic`, `createSelector`,
  `createDeferred`, the accessor destructured from one, or a call of a module-local signal
  function), `store` (`createStore`, `createMutable`, `createProjection`,
  `createOptimisticStore`, `createAsyncStore`, or the store destructured from one), each only
  when imported from Solid's packages (`solid-js`, `solid-js/store`, `solid-js/web`,
  `@solidjs/signals`, `@solidjs/web`, `@solidjs/router`, `@solidjs/start`), through aliases and
  namespace imports;
- `signal-function` / `store-function`: a function whose `return` (or expression body) is, names
  or holds (array elements, object property values) a signal or store, through its own local
  bindings and the module's;
- `server-function`: the body starts with `"use server"`, or the module does (then every value
  export);
- `function`, `value` (literals, objects, arrays, classes, enums), `type` (erased; a value
  of the same name wins), `unknown` (an unknown call, a member read, an undeclared binding).

A summary depends on its module's text and path (the dialect) only: an imported binding is a
`ReExport` when exported (`import { a } from "./a"; export { a }` included) and `unknown` when
only used. It holds no position and is canonical (exports sorted, one per name; stars sorted),
so a body edit, a comment, reordered statements or a new import keep it.

*Exported constants* (`solid_summary::constants`, `Summary::constant`): one bounded entry per
exported top-level `const` (never `let`/`var`, `declare`, a namespace member or anything in a
declaration file; a local `export { a as b }` and `export default a` included, and `export
default <expression>` for its value once) whose initializer the module's own constants
(`solid_semantic::values`, no `Outside`) fold to a primitive (an object or array never: any
importer may change it), or that reads the build's environment (`import.meta.env.NAME`: one
value per build, `Constant::Environment`). A `const` is never written (an assignment throws), so
each importer's read either throws (its temporal dead zone, a cycle) or sees that value. Strings
at most 1 KiB, at most 256 entries and 16 KiB of strings per summary. Only a module with a
candidate (an exported `const` whose initializer has a foldable shape) pays for scopes (the
caller's when it has them) and the fold. In the project host, an importer's checks read them
through the host's `ask_import` (`solid_semantic::host`), the constants' `Outside` seam:
`query::ConstantQuery` resolves the import to the declaring module's entry only through relative
specifiers, or aliases every host that may build the importer maps alike, that the graph resolves
to project files (a bare specifier or an absolute path may load another file, #86), each the
only candidate any host could take for it (`resolve::names_one_file`, `resolve::one_file`: Vite
tries `.js` before `.ts` and reads a directory's `package.json`, TypeScript and esbuild do
neither, so two candidates, on the project's files or on disk through
`Resolver::exists_beyond_project`, are no answer). An alias is `Resolver::alias_targets`'s to
prove (`NodeResolver`): a `#` specifier through the nearest `package.json`'s `imports` (an exact
key or the one matching pattern; every target any condition set may pick, `types` aside, so a
`browser` and a `node` target are both kept and the import is answered only where all of them
hold the same constant; no fallback array, no package target, no `paths` mapping it too), or
another one through one `paths` pattern of the importer's config with one target, mapped alike
by every config at or above it that maps it, and naming no installed package, Node builtin or
the package itself. The hosts that apply `paths` (tsc, esbuild, `vite-tsconfig-paths`, and Vite
8 itself: rolldown reads the tsconfig with oxc_resolver's rules, for TypeScript importers and
JavaScript ones under `allowJs`) then load the mapped file, and a host that does not apply
them finds no package of that name to load instead. Vite's `resolve.alias` is not read: a
specifier only it maps stays opaque. A non-relative import is asked at all only for a name some
summary can hold as a constant (`query::constant_names`: declared constants, closed over
by-name re-export renames; kept by the project until a summary changes), so the imports of
functions and components (`Show`, `Button`) cost no alias work. A deferred alias a constant is
read through is wanted worked out (`Project::take_demand`). What moves an answer with no
edge to the importer is indexed: by name, the files reading it through an alias
(`Project::alias_readers`: a summary that gains, changes or loses the name asks them again,
such as a condition's target the graph did not pick); by stem, the files reading a constant
through a specifier (`Project::stem_readers`: a file created or removed beside it, a `c.js` or
a `c.mjs` the project does not hold, `Project::disk_changed`); and a config edit asks every
alias reader again (`Project::invalidate`, `resolve_all`). Never from a `"use server"`
module (its exports are server references on the client), re-exports and stars
followed as `resolve_export` follows them (a cycle, an ambiguous star or an opaque module is no
answer). The file's checks record every answer they read (`FileChecks::constants`, in the
cache too); after a load or an edit the store asks them again for the dirty files
(`Project::reconstant`: the D8 cutoff makes an importer dirty when the declaring module's
summary, so its `const` line, changed) and processes again each file whose answer moved, once
(a summary depends on its text alone). A load's threads do not share the graph: they record
what they read, unanswered, and `reconstant` answers it after the load.
The same question answers a component tag's import (#134, `query::ConstantQuery::fact`,
`solid_summary::Fact`): the props the export it resolves to inserts in place (the summary's
`inplace` lines, #118's rule proven by the exporting module over its own functions), under the
same resolution, records and staleness; `solid/prefer-for` then offers `<For>` inside that
component's children. A component's question (`Host::ask_component`) also wants loaded,
summaries only, a module a relative step names that the project does not hold (a hidden or
ignored directory's, such as `.storybook/ui`: `Packages::load_demanded`).

*Format and hash.* `Summary::encode` writes line-oriented text: `solid-summary 1.4`, then
`server`, `export <name> <kind>`, `reexport <name> <specifier> <imported|*>` sorted by name,
`star <specifier>` sorted, `plain <name>` sorted (1.1: a declared export whose type is its
declaration's own, `Summary::plain`: a function or class declaration, an enum, a `const` with
no type annotation holding a function, class or literal written in place, never an alias
such as Solid's `Accessor<T>`, so the project host answers "is this import an accessor" no
without the type layer, D12), `const <name> <kind> [<value>]` sorted (1.2: the exported
constants, `undefined`, `null`, `true`, `false`, `env`, `number <text>`, `string <text>`),
`inplace <name> <prop>` sorted (1.3, #134: the props an exported component inserts in place,
`Summary::in_place`; 1.4: a type-only re-export, `export type { A } from`, is `export A type`,
not a `reexport`: TypeScript erases it, so it provides no value); fields escape `\`, space, newline, CR, tab, the empty string and a
name spelled `*`. `Summary::decode` reads it back. `FORMAT_VERSION` is `major.minor`, as D4's:
within a major the format only grows (a reader skips unknown line tags and reads an unknown kind
as `unknown`), a newer or older major is refused (`DecodeError::NewerMajor`/`OlderMajor`), and a
change of a classification rule bumps the minor so stored hashes go stale with it.
`Summary::hash` is FNV-1a 64 of the encoding: stable across processes and builds. Over the
corpus the encodings are 6.6% of the source size (963 KB for 14.5 MB). The format is the cache
format too: the store keeps summaries in memory, and a persistent cache (a file per module next
to D3's) can store the encoding as is.

*In the project host.* `Project<R>` (`solid_project`) holds each file's text and summary over
the module graph; every edit (`update`, `update_many`, `set_module` for another frontend's
specifiers and summary, `remove`, `rename`, `resolve_all`) returns an `Update`: the graph's
`Change` and the dirty set after the cutoff. The cutoff summarizes a dirty file again only when
its text changed (or it was renamed: the extension decides the dialect) and answers "changed"
when the summary's hash (then value) changed, or when the file forwards anything and its edges
changed or a file it forwards from (directly, or through other forwarding files, cycles
included) changed in the walk: a barrel's own summary is the same when what it forwards changes,
but its importers' view is not. A text that does not parse keeps its last summary (as the graph
keeps its last edges) with the error in `summary_error`.

*Query API for cross-module checks* (`solid_project::query`, and the same methods on
`Project`): `resolve_export(file, name)`, `resolve_import(importer, specifier, imported)` and
`exports(file)` (stars expanded) answer a `Resolved`: `Export { file, name, kind }` at the end of
the chain, `Namespace(file)`, `External { specifier, name }` (outside the project, or behind an
external star), `Unresolved`, `Opaque(file)` (a project file with no summary), `Missing`,
`Ambiguous` (two stars, two origins), `Cycle`. Re-exports are resolved lazily at query time,
explicit exports before stars, `default` never through a star, a star leading back skipped
(the specification's `exportStarSet`). This is what D6's cross-module rules read ("this import
is a component", "a server function called from client code"); no rule is built here.

*Tests.* `crates/solid_summary/tests/summary.rs`: a positive and a negative case per kind,
re-exports recorded by specifier, body edits keeping the hash, export changes changing it, the
encoding and its escapes, versioning, errors, bounded recursion (17 tests).
`crates/solid_project/tests/summaries.rs`: re-export chains, namespaces, externals, ambiguous
stars, re-export and star cycles, frontend-supplied modules, the cutoff (body edits stop at the
file, export changes at the importers, barrels and forwarding cycles propagate, removal, parse
errors, rename), and 2,000 random modules, body edits, removals and renames after each of
which every stored summary equals a fresh `summarize`, every file's resolved exports equal a
project built from scratch, every file whose view of its dependencies (each import's target and
its resolved exports) changed is dirty, and a body edit's dirty set is entirely cut.

*Measured* (Apple silicon, release, best of 3; the machine shared with other builds).
`summarize_corpus`: 5,412 corpus modules (14.5 MB, 0 errors) in 147 ms, 27 µs mean (median 20,
p90 53, p99 189, max 1.4 ms) against 6.8 µs for the parse alone: D4's `analyze` (run only for a
module with a JSX tag or the `@refresh component` pragma) is most of it. `summary_bench`, D10's
5,000-module synthetic project: loading it with every summary 148 ms (30 µs a module). A body
edit to a random file through `Project::update` (scan, summarize, cutoff, dirty walk) takes
89–111 µs and leaves 1 file dirty, against 477 on average without the cutoff; to the most
imported module 0.43 ms and 1 file against 4,989. An edit that adds or removes an export leaves
the file and its direct importers dirty (2.95 files on average for a random file, 37 for the
hub) against 459 and 4,989. The remaining cost of a hub edit was the dirty walk itself, which
visited every reachable importer to order them (0.46 ms) before the cutoff stopped at the
root. The walk is now lazy (D10, *Dirty set*): it goes through an order of the graph's import
cycles the graph keeps across edits, so it visits only what the cutoff lets through. In
`summary_bench`, a body edit through `Project::update` takes 8 µs for the hub (was 394–455)
and 10–11 µs for a random file (was 67); an export edit 11 µs for the hub (was 393–400) and
7–8 µs for a random file (was 61–64); the load is unchanged (18 ms).

Summaries of `node_modules` packages are built (D10, *Module resolution*): the module a
package's `exports` resolve to under the condition set (its JSX sources for a Solid package
publishing `solid`), summarized like a project file, then what it re-exports; a `.d.ts` stays
opaque. Building that exposed an exponential case in the classifier (local functions returning
calls of each other were read once per path, up to the nesting cap: a 55 KB bundled module took
4.6 s); function and arrow kinds are now memoized per node, with no summary changed over the
corpus's 5,412 modules or codeimage's 1,222 (`tests/summary.rs` holds the shape linear).
A package module is summarized only when a question steps through it (D10, *Cold start*).

Summaries persist across processes (D10, *Cold start*): `solid_project::cache` keeps each
file's summary with the rest of its results, and package modules' summaries by path, package
version and text, in `solid_cache`'s pack; the key includes `FORMAT_VERSION`, so a classification
change (a minor bump) or any change to the summarizer's sources (the build id) leaves no stale
summary behind.

*Left.* TSRX modules (their frontend can supply one through
`set_module`; `summarize` takes TSX/JSX/TS/JS; D11 part 2 summarizes the lowered module in the
store like any file);
deriving more kinds across modules (a binding imported from another module and re-wrapped, or
a call of an imported signal function, is `unknown`; a derived accessor `() => count()` is a
plain `function`). The first cross-module check reading the query API, `solid/no-accessor-as-prop`,
is built (D10).

**What.** For each module, a small summary: its exports and what kind each is (component,
signal-returning function, store, server function, plain value), and the facts another module
needs from it. Hash the summary; dependents are re-checked only when the hash changes (early
cutoff, like TypeScript's `.d.ts` signature or ReactiveScript's `.d.rx`, the report §7).

**Why.** Cross-module checks ("this import is a component", "this is a server function called
from the client") need facts about other files without re-analyzing their bodies. The hash makes
editor and watch-mode invalidation cheap and correct.

**Cost.** Medium to large (3+ weeks): summary format, versioning ("refuse newer major"), cache
location, and invalidation through the reverse import graph (D10's `ModuleGraph::dirty`
and its `Cutoff` hook are built for it).

**Order.** After D4 (the summary is a projection of the public facts). Last of the analysis
items.

### D9. Finish position-free decisions

**Status: done.** `declared_before` is decided by the hoisting walk (a binding counts once the
walk has left its declaration), hoisting's sites and capture arrows are keyed by the nodes the
output wrote, the `this` prefilter is a JSX fact, and coverage pragmas read comments associated
with their JSX containers when the module is built (`solid_syntax::trivia`) and key components
by `NodeId`. `solid_compile/tests/spans.rs` compiles modules with spans cleared, reversed and
shuffled to the same code in every mode, `hoistProps` and pragmas included; the fuzz property
checks cleared and reversed spans with `hoistProps` on. Corpus: 0 moved. One intended change:
a TSRX dynamic tag's generated site (empty span) used to sort before every declaration and kept
its props literal; it now hoists as Babel does (probe `tsrx-ssr-hoist-dynamic.tsrx`, and
`ssr-capture-maps.test.js` lost its exemption). Comments themselves stay positional: codegen
prints them where they are attached.

**What.** Remove the remaining decisions that compare source spans. Known case: SSR props
hoisting's `declared_before(symbol, site: Span)` compares `Declared::At(span)` with the site's
span (`crates/solid_emit_ssr/src/hoist.rs:697`). Decide it from statement order or the pre-order
`NodeId` extents `solid_semantic` already has.

**Why.** A decision based on spans changes when spans do: generated code (TSRX lowering, a
ReactiveScript program carrying `.rx` spans, a pass's inserted nodes) gets a different answer.
`solid_fuzz` already checks "span independence"; this case is exempt today. It is also
ReactiveScript's ask 2 (the report §6.3).

**Cost.** Small (days), held to zero `solid-diff` moves.

**Order.** Any time; cheap and unblocks ReactiveScript's source maps. A good first task.

### D10. A project host

**Status: the core is done (`crates/solid_project`): the module graph, the store of each
file's text, summary (D8), D4 analysis and diagnostics with the summary-hash cutoff, the first
cross-module rule, its first consumer, the `solid-check` CLI with `--watch`
(`crates/solid_check_cli`), and the language server `solid-lsp` (`crates/solid_lsp`) with its
VS Code extension (`packages/vscode-solid`), and module resolution (`crates/solid_resolve`:
`tsconfig` `paths`, `package.json` `exports`, workspace packages, `node_modules` packages
summarized), and a cold start that resolves and summarizes only what a question needs, with a
disk cache (*Cold start*, below), and the Vite dev server (*Third consumer*, below: the store
fed by the modules Vite transforms, each recorded from its own compile, over Vite's
resolution).**

**What.** One long-lived, in-memory store per project, owned by the process that serves it:
for each file its text, its `Session`'s analysis (D1, kept as D3 keeps it), its public facts
(D4) and later its summary (D8) with the summary's hash; the import graph and the reverse
graph. An edit (`update(file, text)`) recomputes only what it touches: the file itself, then
its importers in dependency order, stopping at any file whose summary hash did not change
(early cutoff). Every tool asks the store instead of re-deriving: the LSP (diagnostics, hover,
the cross-file checks D8 enables), a project-wide `check` CLI (load the project once, check
every file, print diagnostics; `--watch` is the same store fed by file events), and the Vite
dev server (HMR boundaries and cross-module diagnostics from the graph it already keeps, the
client and SSR compiles of a file sharing its analysis).

This is the shared-database model rsvelte is cited for, one store every task reads, made
persistent and incremental. rsvelte's own `DocumentContext` is per document and per run, with
no reuse across edits (the report §0, §1.2); the parts it lacks are the ones that matter in an
editor: the graph, the reverse graph and the cutoff (the report §2.7, "a persistent,
signature-cut database").

*Built now (no D4/D8 needed):* `solid_project::ModuleGraph`.

- **Edges.** A file's specifiers come from `solid_syntax`'s parse (`scan_imports`: `import`,
  `export … from`, `export *`, `import x = require()`, literal `import()`, each marked
  `Import`, `ReExport`, `Dynamic` or `TypeOnly`, with its span); a loader outside the store
  supplies its own (`set_imports`, for a CSS module or a package's module). The store's files,
  `.tsrx` included, are scanned from the tree their front end loads (D11). A file that
  does not parse keeps its last edges (a half-typed line does not drop the graph).
- **Resolution is pluggable.** A `Resolver` answers `File(path)`, `External` or `Unresolved`
  and sees the project only through `Lookup::exists`, which records every path asked. The graph
  watches those paths per import, so adding or removing a file re-resolves exactly the imports
  whose answer it can change (an `./util` that found `util.ts` moves to a new `util.tsx`;
  one that found nothing finds the new file), and nothing else. `External` specifiers are never
  re-resolved. Shipped: `RelativeResolver` (relative and absolute specifiers, extensions,
  `index`, `.js` → `.ts`); the hosts plug in `solid_resolve::NodeResolver` (below, *Module
  resolution*).
- **Edits.** `update` (a body edit, same specifiers: no resolution, no edge change),
  `update_many` (a project load: every file is in before any import resolves), `remove`,
  `rename` (the id is kept; its relative imports re-resolve from the new directory), and
  `resolve_all` (after a resolver configuration change). Each returns a `Change`: the roots to
  recheck and one `EdgeDiff` (added, removed targets) per importer whose edges moved.
- **Dirty set.** `dirty(roots, cutoff)`: the roots and their transitive importers, ordered
  dependencies first (an import cycle is one unit, its members together by id).
  `Cutoff::summary_changed(file)` is called on each dirty file after the dirty files it
  imports; a file is dirty only if it is a root or imports a file whose summary changed. Until
  D8 it is `NoCutoff` (always changed). This is the hook D8 fills.
  The walk is lazy: it visits only the roots and the importers of files whose summary changed,
  nothing past a cut. It goes through an order the graph keeps (`dirty::Order`): Tarjan's
  components over the whole graph, ranked dependencies first, built in one pass on the first
  walk that needs it (64 µs for the 5,000-module bench). A min-heap of ranks pops each
  component after every component it imports that the walk reached (those rank below it, and
  the walk only moves up to importers, so nothing reached later ranks below). Edits keep the
  order: a new file ranks above every other, and an importer's edges keep it when each file it
  now imports ranks at or below it and it dropped no import inside its own cycle. Otherwise the
  edit drops it (a cycle made or broken, an import against the order, a file importing a new
  file), and the next walk builds it again. A walk from many roots with no order built (more
  than 64 roots, and at least one in eight files: a project's load) runs the previous, eager
  walk instead (`dirty_eager`, kept public as the reference). It visits every reachable
  importer and orders them with one components pass. The two make the same files dirty and cut
  and ask the cutoff about the same files. Their order differs only among files that do not
  depend on each other. The tests compare them on every step of both randomized tests
  (`tests/walks/mod.rs`).
- **Tests** (`crates/solid_project/tests/graph.rs`): scanning, resolution, edge diffs,
  parse errors, deletion, rename, cycles, the dirty set and the cutoff, and 3,000 random edits,
  removals and renames after each of which the incremental graph equals two built from scratch
  (file by file, and `update_many` importers first) and the dirty set equals the brute-force
  reverse closure.
- **Measured** (`cargo run --release -p solid_project --example graph_bench`, Apple silicon,
  5,000 synthetic Solid modules, 3 MB, four project imports and `solid-js` each, 19,945 edges):
  scanning every file 9.8 ms; building the graph 26 ms dependencies first, 25 ms with
  `update_many` in any order (102 ms one file at a time importers first, each file
  re-resolving its waiting importers); an edit 3.3 µs with the same specifiers and 7.5 µs with
  a changed import (parse included); a dirty set 59 µs for a random file (464 files dirty on
  average) and 0.46 ms for the most depended-on module (4,989 of 5,000 dirty); removing and
  re-adding that module 0.13 ms. The graph is never the cost of an edit: checking the dirty
  files is, which is what the cutoff is for. With the lazy walk and the order kept (the bench,
  next to `dirty_eager` in the same build, interleaved runs): the full dirty set of a random file
  26–35 µs (eager 53–63) and of the hub 0.18–0.57 ms (eager 0.48–0.50, noisy); with a cutoff
  that stops at the root, 80–172 ns for a random file and 77–99 ns for the hub (eager 53–55 µs
  and 0.39–0.52 ms); the root changed and its importers cut, 0.26 µs and 1.3–1.4 µs (eager
  55–57 µs and 0.40–0.48 ms); an import edit and its walk 6–14 µs, the order rebuilt when the
  edit drops it (eager 68–82 µs).

*Built: the store over analyses and checks.* `Project::with_checks(resolver, Checks)`
(`Checks`: built-ins, static marker, the D6 `RuleSetting`s and the cross-module
`ProjectRuleSetting`s) keeps, per file, beside its text and summary:

- **One parse for everything.** When a file's text changes, `store::process` parses it once
  (loads it through `solid_frontend::load` since D11: a script parsed, a `.tsrx` file lowered)
  and, from that tree, scans its specifiers (`scan_program`, handed to the graph through
  `ModuleGraph::update_scanned`), runs the check-only analysis on a `Session` it made
  (`solid_compile::analyze_for_checks`, below, with the refresh facts a summary reads),
  summarizes the module (`solid_summary::summarize_checked`, reading that analysis), runs the
  D6 rules on the same session (`Session::run_checks`) and collects the file's side of the
  cross-module rules from the same tree and scopes. A second parse happens only when the
  checks' analysis options are not the summary's (`Checks::shares_summary_analysis`: other
  built-ins or static marker): the summary then analyzes under its own options, so it stays a
  function of the text and path alone and its hash never moves with the configuration.
  Before, a checked file took five parses (the graph's scan, `summarize`'s parse and its
  `analyze`, a separate `analyze`, and `check`). `tests/checks.rs` holds the store's results
  equal to `analyze`, `check` and `summarize` run separately on the full analysis over every
  repository and corpus input (7,320 modules, the `__tests__` pass fixtures included).
- **Only what a consumer reads** (`store`'s module documentation). The store's consumers are
  the D6 rules, the summary and the cross-module rules' file side; none of them reads the
  render plans or D4's expression, element and identifier tables, which were about a third of
  a file's analysis (codeimage, one thread, per pass: parse 11.5 ms, import scan 1.9, scoping
  7.8, the rules' and refresh facts 9.5, the transform's other facts with the precheck and the
  plans 11.4, D4's tables 8.6, summary 2.4, rules 3.0, cross-module uses 2.3). So the store
  runs `solid_compile::analyze_for_checks(session, options, rules)`: the preparation
  `analyze_in` does (the `requireImportSource` skip, the refresh facts on the module as
  written, the attribute-value normalization), the JSX precheck (a refused module is the same
  compile error), the facts in `solid_check::NEEDS`, and a `CheckAnalysis`: the refresh
  registrations and the identifier tags the plan makes components, the only part of D4's
  analysis a summary reads (`CheckAnalysis::of` projects a full `Analysis` onto it). Each
  consumer declares what it reads: a rule through `Check::needs` (the facts, plus
  `Needs::PLANS` when it reads `CheckCx::plans`: `analyze_for_checks` builds the plans only
  when a rule of the run declares them, `solid_check::reads_plans`; none does today), the
  summary through `CheckAnalysis`. Without plans one difference is left by construction: the
  plans' own error, an internal compile error on a broken invariant no valid module reaches,
  is not raised (no repository or corpus input raises it). D4's `Analysis` itself is computed
  for a file only when `Project::analysis` asks for it (an editor's hover), from the stored
  text, and kept until the text or the checks change. `transform`, `analyze`, `check` and the
  napi and Vite paths are unchanged. Tests: `solid_compile/tests/check_analysis.rs` (the
  projection on registrations, normalization, built-ins and shadowing, member and `this` tags;
  plans only for a rule declaring them; the refused module's error) and the equality above,
  which also asserts `analyze_for_checks` equals `CheckAnalysis::of(analyze)` on every input.
- **Results split by what they depend on** (the design the ask required; today every D6 rule
  is single-file):
  - *single-file* (`local_diagnostics`, `analysis`, `uses`): keyed by (text, `Checks`). They
    are computed by `update`/`update_many` when the text changes and by `set_checks` when the
    options do (`analysis` on its first request after that), and never because a dependency
    changed: a file that is dirty only through its imports keeps its `Arc<Analysis>` (the test
    checks the allocation is the same) and its D6 diagnostics.
  - *cross-module* (`cross_diagnostics`): keyed by the file's uses and the summaries they
    resolve through. A rule has two halves: the file's side (`rules::collect_uses`: what it does
    with each import, positions and names, no answer from another file) stored with the
    single-file results, and the resolution (`rules::check_uses`: each use through
    `query::resolve_import`), which reads no syntax. After every edit's dirty walk the store
    reruns the resolution for each file of the dirty set. By D8's cutoff that set holds every
    file whose view of its dependencies changed (a summary it reads changed, through
    re-exports and stars included, or one of its imports resolves elsewhere), and nothing whose
    view did not, so a body edit reruns nothing in other files.
  - `diagnostics(file)` merges the two in source order.
- **Parallel load.** `update_many` processes every file on every core
  (`SOLID_PROJECT_THREADS` overrides), then builds the graph from the scans
  (`update_many_scanned`) and runs one dirty walk; `set_checks` reprocesses in parallel.
- **Invariants tested** (`tests/checks.rs`): besides the equality above, 600 random edits,
  body edits and removals over modules with signals, stores, values, re-exports, stars,
  namespace imports and JSX uses, after each of which every file's single-file and
  cross-module diagnostics equal those of a project built from scratch.

*The first cross-module rule: `solid/no-accessor-as-prop`.* An imported binding that D8
classifies as `signal` (an accessor or signal tuple: `createSignal`, `createMemo`,
`createAsync`, `createSelector`, ... or the accessor destructured from one), followed through
re-exports, stars and namespace members (`ns.count`), used bare as the value of a native
element's attribute: `<div data-count={count}>`. The DOM output writes the function itself
(`setAttribute(el, "title", count)`, or `className`/`style` with a function, which they do not
call), so the attribute never reads or tracks the signal. Of the two candidates the summaries
could decide, this is the one they make exact: a bare `{count}` child is not a bug (`insert`
calls a function child), and "a server function called during render" needs a notion of
render-time calls that a summary alone does not give. Precision: the binding must resolve, by
scopes, to the module's import (a parameter or local of the same name is not it); only plain
attributes count (not `on*` handlers, `ref`, `children`, or a namespaced name: `prop:` may
hold a function, and `attr:`/`bool:`/`on:`/`use:` are removed in Solid 2, the compiler's
`solid/removed-attribute` error); only lowercase tags without `-` or `is` (no components, no custom elements, whose
properties may hold functions); in a file TypeScript checks, only the attributes whose value
TypeScript accepts (D12: `data-*`, and a hyphenated name the type layer
proves accepts a function); not in `"use server"` modules or functions; never for an
import that resolves elsewhere than a project file's `signal` export. No fix suggestion: the
summary does not tell an accessor from a tuple, so `count()` is not always the read. A signal
the file declares itself (`const [count] = createSignal(0)` or `createMemo(...)`, a `const`
never written, the primitive resolving to the module's import from Solid:
`solid_check::primitive`) is decided from the file alone: found in the same walk as the
imported uses, reported among the file's single-file diagnostics, and fixed to `count()` (an
accessor, known). Tests:
each reported form and each excluded one, chains (`export { a as b } from`, `export *`,
`import; export { }`, `export * as ns`), and dependency edits turning the export into a value
and back, removing and re-adding the barrel. On the real apps and the corpus it reports
nothing (none of them sets an imported signal as an attribute), which is the expected result
for a rule that has to be exact; its value is in the editor, as the code is written.

*First consumer: `solid-check`* (`crates/solid_check_cli`, a binary above the project layer;
usage in its README). It walks a directory with `ignore`'s rules (`.gitignore`, `.ignore`,
hidden files; `node_modules` always skipped) for `.jsx`/`.tsx`/`.js`/`.ts` (not `.d.ts`) and
`.tsrx` (D11, feature `tsrx`, on by default), reads
on up to 4 threads, loads into `Project::with_checks`, and prints `path:line:column  severity  message
rule` lines or one JSON object (`--format json`, with byte offsets and suggestions). Rules come
from `solid-check.json` (`rules`, `builtIns`, `staticMarker`) or `--rule id=off|warn|error`;
exit 1 on an error (or a warning with `--deny-warnings`), 2 on a usage error. `--watch` feeds
`notify` events (batched within 30 ms) into the same store and prints only the files of the
edit's dirty set whose printed results changed; `--timings` prints the load and each edit's
time in the store and in total.

*Measured* (Apple silicon, 14 cores, release, best of 3; the machine shared with other builds,
load average 5–9).

| Input | Files | Walk and read | Load and check, all cores (1 core) | Total | Peak RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| codeimage (`bba0b86`, the whole monorepo) | 1,222 | 26 ms | 21 ms (81 ms) | 50 ms | 35 MB |
| smail (`bcd543d`) | 92 | 5 ms | 1.7 ms (5.8 ms) | 7 ms | 15 MB |
| the corpus (9 repositories) | 5,384 | 113 ms | 80 ms (302 ms) | 205 ms | 94 MB |

*After the check-only analysis* (above) and a walk that reads on at most 4 threads (reading
many small files from 14 threads contended in the kernel: codeimage's walk took 0.25 s of system
time, more than the whole analysis), 7 interleaved rounds, load average 11, medians:
codeimage 1,222 files in 27.6 ms total (walk 14.0, load 13.3; 53.0 on one core), 0.12 s of CPU
(was 0.37), 29 MB; the corpus 5,384 files in 99.7 ms (walk 55.2, load 41.6; 180.5 on one
core), 0.45 s of CPU (was 1.65), 66 MB (was 97). Per edit, `update` 0.40 ms against 0.70 on
the codeimage edit below. Details and the stage profile: `docs/real-apps/lint-comparison.md`.

Diagnostics: codeimage 15 (8 `components-return-once`, 7 `reactivity`), smail 1, the corpus
444 (as D6 counted with `check`), 0 cross-module. The one parse (`examples/store_bench`, corpus,
one thread): summaries only 213 ms against 241 for the graph's scan plus `summarize` (three
parses of a JSX module); with checks 312 ms against 647 for scan, `summarize`, `analyze` and
`check` separately (five parses): **−52%**. Every core: 58 ms with summaries, 79 ms with
checks; the rest of a load is the graph's resolution and one dirty walk, sequential. Memory:
94 MB peak for the corpus's 14.9 MB of source with every analysis kept (about 6 bytes per
source byte, the process included; D3 estimated 17 for its cache entries, which also keep
plans). The synthetic `summary_bench` project (5,000 modules) now loads in 65 ms (was 148:
parallel, one parse) and a body edit through `Project::update` takes 79 µs.

Per edit in `--watch` (`update`: parse, analysis, rules, summary, cutoff, cross-module
recheck; total: with reading the file and printing; 10 edits each, medians):

| Edit | Dirty files | `update` | Total |
| --- | ---: | ---: | ---: |
| codeimage, body edit of `src/i18n/index.ts` (116 importers) | 1 | 0.5 ms | 0.7 ms |
| codeimage, export added to it | 126 | 0.37 ms | 1.1 ms |
| codeimage, body edit of a dialog component | 1 | 0.27 ms | 0.4 ms |
| corpus, body edit of kobalte's `polymorphic.tsx` (behind a barrel of 236 importers) | 1 | 0.3 ms | 0.45 ms |
| corpus, export added to it | 265 | 0.34 ms | 1.3 ms |
| corpus, body edit of kobalte's `button-root.tsx` | 1 | 0.25 ms | 0.38 ms |
| corpus, export added to it | 26 | 0.29 ms | 0.5 ms |

An export edit reruns only the cross-module half for its dirty importers (no parse), so it
costs about what a body edit does; the rest of its total is rendering the dirty files' results
to compare them with the last print.

*Against eslint-plugin-solid* (0.20.1, ESLint 9.39.5 with `typescript-eslint`'s parser, no type
information, the five rules D6 implements, over the same codeimage checkout): 1,254 files in
2.17 s and 520 MB peak, against `solid-check`'s 50 ms and 35 MB (about 40× faster, 15× less
memory). The findings differ by design: eslint's `reactivity` is broader (54 reports against
the 7 of D6's narrow subset) and it fails to parse 30 files the compiler reads.

*Built with D8:* `Project`, the store of each file's text and summary over the graph; the
cutoff that re-summarizes a dirty file whose text changed and compares hashes (and follows
re-exports, so a barrel whose forwarded exports changed still propagates); the queries that
resolve re-exports through the graph (D8 above). `solid_project` depends on `solid_summary`
and `solid_compile`'s public API.

*Left.*

- **LSP: what is left.** Rename and references across modules (the graph has the edges, not
  the bindings' positions); checking only what an
  editor shows (`Checks` is per project, so a background-loaded file is checked too: 21 ms for codeimage,
  cheap enough that it stays); semantic tokens marking reactive reads (inlay hints do it today); an npm package and a
  marketplace build of the extension.
- **Vite dev server: what is left.** HMR acceptance from the facts is evaluated, not
  implemented (*Third consumer*); the scripts the plugin runs only its naming and `lazy()`
  passes on are parsed by the store a second time (those passes are separate calls); the
  client and SSR compiles of a file still analyze it each (the store takes one record per
  text, whichever compiles first); packages are outside the dev store.
- **Cold start: what is left.** A warm start no longer reads unchanged files and the graph no
  longer allocates per probe (*Warm runs without reading every file*, below). Left: the walk
  itself (directory reads and `.gitignore` matching, about 6 ms of codeimage's 7.8 on 4 threads);
  stale entries of other builds stay in the pack until 30 days or the size bound, and the pack
  is read whole at start (a pack holding several builds' entries reads proportionally slower);
  relative imports that miss the project's files (`./a.css`) go to `oxc_resolver`, which reads
  the nearest `package.json` (a third of the graph build); the open documents' closure is still
  read file by file.
- **Resolution: what is left.** Yarn PnP (`oxc_resolver`'s `yarn_pnp` feature, off);
  `node_modules` changes (an install) are a restart or `resolve_all`, not watched; a new
  source file that changes a workspace manifest's `dist` → `src` mapping is seen at the
  manifest's next read; package modules over 1 MiB are opaque. The Vite dev server takes Vite's own resolution
  (*Third consumer*).
- **More cross-module rules** on the same two halves (an imported component called as a
  function, a server function referenced from client-only code), each needing the precision
  bar `no-accessor-as-prop` holds.
- **Memory bounds.** Only what the checks read is kept, D4's analysis only for files it was
  asked for (66 MB peak for the corpus, was 94 with every analysis kept); an editor host on a very
  large project would bound the stored `Analysis` tables (they are an `Arc`, so dropping one
  costs a reparse on the next request).

**Why.** Without a store, every tool reloads and re-analyzes what it needs per request (the
report §2.6–2.7 measured this in ReactiveScript's server: stale cross-file diagnostics, and
the whole reachable graph re-checked per keystroke). D3's cache keeps one file's analysis but
knows nothing about who imports it; D8's summaries need someone to hold them and walk the
reverse graph. The host is that someone, shared by the LSP, `check` and the dev server
instead of three ad-hoc caches.

**Cost.** The graph: done. The store over sessions and facts: medium (2 weeks),
mostly ownership (an analysis owns its data, D1, so it can live in the store) and memory
bounds (D3's estimate, 17 bytes per source byte, is the starting figure). The cutoff: small
once D8's hash exists. Each consumer (LSP, `check`, dev server) is its own work.

*Module resolution* (`crates/solid_resolve`, its README has the design;
`solid_project`'s additions are additive: `Resolver::invalidate` and `prepare` with default
bodies, `ModuleGraph`/`Project::invalidate`, `set_resolver`, `ModuleGraph::unloaded`,
`Project::set_modules`, `config::ResolveConfig`).

- **`NodeResolver`** over `oxc_resolver` 11 (the oxc port of webpack's `enhanced-resolve`,
  Rolldown's and oxlint's resolver), evaluated against writing one: it already implements the
  `exports`/`imports` algorithm, `tsconfig` discovery (nearest including config, `extends`,
  `references`), `paths`/`baseUrl`, extension aliases, the `browser` field, builtins and
  symlinks, so it is used and wrapped rather than rewritten. Relative imports of project files
  still go through `RelativeResolver` against the store's files first (an editor's unsaved
  files included); every other specifier through `oxc_resolver`, with `jsconfig.json` as
  TypeScript's fallback, `.js` → `.ts` aliases, `module` then `main`, and the condition set
  `solid`, `browser` (or `node`), `import`, `module`, `default` (never `require`, `types`,
  `development`): configurable as `solid-check.json`'s `resolve` (`enabled`, `platform`,
  `conditions`, `packages`, `workspaceSources`), `solid-check` flags, and `solid.resolve` in
  the language server's settings.
- **Workspace packages** resolve through their `node_modules` links to their real paths, and
  their manifests are read with build outputs mapped back to sources (an `exports` target
  under `dist/` or the package's `outDir`, past a format directory, becomes the existing file
  under `src/` or its `rootDir`; the `source` field for the main entry), so a monorepo's
  imports land on project files without a build.
- **Packages** (`solid_resolve::Packages`): an import answered with a file under
  `node_modules` is listed by `ModuleGraph::unloaded`; the host loads it as a *library*: read,
  summarized (D8), added with only the specifiers its summary forwards from (`set_modules`, one
  batch and one dirty walk per level, summaries on every core), never checked; `.d.ts` and
  files over 1 MiB opaque. Only what project files import (type-only imports excepted), then
  what libraries re-export; cached by (path, package version); pruned when nothing imports
  them. Since *Cold start* (below) the hosts load a package module only when a question steps
  through it.
- **Invalidation.** `oxc_resolver` caches every stat and parse until `clear_cache()`, and its
  resolve context reports a `package.json` only on the cache miss that read it (never a
  `tsconfig`), so `NodeResolver` reports per import, through `Lookup::exists`, the paths
  `oxc_resolver` probed outside `node_modules`, the importer's config chain and the answer's
  `package.json`. A project file added or removed drops the cache when its existence differs
  from what was seen; a `package.json`/`tsconfig`/`jsconfig` edit is the host's
  `Project::invalidate(&[path])` (exactly the imports that read it resolve again; tested); a
  config created or deleted is `resolve_all`. Resolutions are memoized by (directory, config,
  specifier), and a batch load resolves its distinct specifiers on every core first
  (`Resolver::prepare`).
- **Tests.** `solid_resolve/tests/resolve.rs` and `packages.rs` (on-disk fixtures: `paths`,
  `extends`, nearest config, `jsconfig`, conditions, `module`/`main`, `#imports`,
  `.js` → `.ts`, workspace links and their `dist` → `src` mapping, config and `package.json`
  edits re-resolving only their readers, packages summarized through re-exports and stars,
  `.d.ts` opaque, pruning, the version cache, `solid/no-accessor-as-prop` across a workspace
  package), `solid_project/tests/graph.rs` (`unloaded`, `invalidate`), the CLI on a monorepo
  fixture, and an LSP protocol scenario (first diagnostics through a workspace package, then
  a published package's, hovers through the renaming re-export and `export *`, a watched
  `package.json` edit).
- **Measured on codeimage** (`bba0b86`, the whole pnpm monorepo, 1,222 files, `pnpm install`
  done; Apple silicon, release, best of 5 on a machine shared with other builds, load average
  10–30). Imports of the project files:

  | | to project files | to package modules | external | unresolved |
  | --- | ---: | ---: | ---: | ---: |
  | before (`RelativeResolver`) | 2,839 | — | 3,159 | 77 |
  | after | 3,931 | 1,581 (1,187 modules loaded) | 542 | 21 |

  The 1,092 new project edges are `tsconfig` aliases (`@codeimage/store/*`, `@core/*`,
  `@ui/*`) and workspace packages (`@codeimage/ui`, `locale`, `config`, `highlight`, ...)
  mapped from their unbuilt `dist/` to `src/`. The 77 unresolved before were relative imports
  of assets (CSS, SCSS, images, JSON, `?raw`: now external) and of `.mjs`/`.js` files the
  walk does not read (now loaded as libraries); the 21 left are type-only imports of
  packages, which are not loaded. The 542 external are assets, builtins and packages that do
  not resolve to a module. `solid-check`
  cold, whole repository:

  | | load and check | packages | total | peak RSS |
  | --- | ---: | ---: | ---: | ---: |
  | before | 15 ms | — | 34 ms | 26 MB |
  | `--no-resolve` | 14 ms | — | 26 ms | 27 MB |
  | `--no-packages` | 33 ms | — | 46 ms | 35 MB |
  | after (default) | 37 ms | 56 ms | 103 ms | 82 MB |

  Resolution costs about 20 ms (1,583 distinct `oxc_resolver` resolutions, on every core);
  packages 56 ms (1,187 modules, 15 MB of package source read and summarized; `typescript.js`,
  9 MB, is over the cap). Diagnostics are unchanged (15; codeimage sets no imported signal as
  an attribute). `solid-lsp` (`tests/measure.rs`, the same file as below): first diagnostics
  35–36 ms after `initialized` (44–48 ms from spawn) against 13 ms, because the opened file's
  real import closure is now 621 files against 91 (its packages are read right after the
  first publication); the background load 153 ms against 57; a keystroke 0.34 ms either way
  (the per-edit path is unchanged: pruning runs only after an edit removed edges, probing
  only for files with unloaded imports); a body edit of the 116-importer hub 0.13 ms against
  0.11 and an export added 0.23 ms against 0.21 (the dirty walk visits a larger, now complete
  graph: also 0.13 with packages off, 0.11 with resolution off); 76–84 MB resident against
  27.

*Cold start: lazy resolution, packages on demand, a disk cache.* Module resolution made a
cold `solid-check` of codeimage go from 34 ms and 26 MB to 103 ms and 82 MB (above), and
`solid-lsp`'s first diagnostics from 13 to 35 ms, mostly from resolving every specifier and
summarizing 1,187 package modules that only `solid/no-accessor-as-prop` and a hover on an import
ever read. Following the `Needs` principle (*Only what a consumer reads*), the hosts now
resolve and read only what a question needs, and keep what is expensive and content-addressed
on disk.

- **Questions record what they step through.** Every step of a cross-module query goes through
  one place (`query::step`), which tells the summary store when an import is unresolved
  (`Summaries::unresolved`, nothing by default). `Project` records those steps while it reruns
  the cross-module rules after each dirty walk, and `Project::demand_import` for a single
  question (a hover); `Project::take_demand` hands the host what they need: the deferred imports
  among them worked out (with the updates that recheck their importers) and the modules the
  resolver named that the project does not hold.
- **Packages on demand** (`solid_resolve::Packages::load_lazy`, `load_demanded`,
  `resolve_import`): the host loads what it was told, a package module as a library, a
  workspace file through its `classify`; adding them dirties their importers, whose rules ask
  again and may need the next module of a re-export chain, until nothing is wanted. Since a
  rule's answer depends only on the modules its resolution steps through, the answers are those
  of loading everything (`tests/lazy.rs` holds it over random packages, chains, stars,
  namespaces, project barrels, edits and config changes).
- **Lazy resolution** (`ResolveOptions::lazy`, on in both hosts): a project file's non-relative
  specifiers are `Resolution::Deferred` without touching the disk, and worked out
  (`Resolver::resolve_now`, `ModuleGraph::resolve_deferred`) when a question steps through
  them. Measured first: deferring only packages after classifying each bare specifier (not a
  `paths`/`baseUrl` alias, not the importer's own package or in its `browser` field, its
  `node_modules` entry not a workspace link) left 25 ms of `tsconfig` discovery, classification
  and alias resolution that did not scale across cores (the file-system calls serialize), for
  edges nothing read. A file's own results never read another file, and its cross-module
  results read only the imports its rules step through, so deferring every non-relative import
  changes no diagnostic and no answer; the graph only lacks edges no question needed (the
  dirty walk still reaches every file whose results depend on an edit, through the edges its
  questions worked out). Relative imports are answered as before, from the project's files.
  An import worked out stays worked out; a re-resolution that changes what an import answers
  now makes its importer a root even when its edges do not move; `resolve_all` drops the
  resolver's caches first (`Resolver::invalidate_all`: before, a config created or deleted was
  hidden by `oxc_resolver`'s cached lookups). `--eager-packages` keeps the old behavior for
  comparison.
- **A disk cache** (`solid_project::cache`, `crates/solid_cache`). The project host stays
  I/O-free: it defines a `Store` (bytes by a 128-bit key), the key and the encoding, and takes a
  file's results (import records, summary, single-file diagnostics with their suggestions,
  uses: everything one parse gives the store) from it when a batch load (`update_many`,
  `set_checks`) meets the same text; a keystroke's `update` never touches it. The key is the
  xxh3-128 of the encoding's version, the build (`BUILD_ID`: `build.rs` hashes the sources of
  every crate results depend on and `Cargo.lock`, so the CLI and the server built from one tree
  share entries and any compiler change makes them stale), D4's and D8's format versions, the
  checks, the path and the text; an entry checks its path, text length and hash and its own
  checksum, so a collision or a damaged byte is a miss. Package modules' summaries go through
  the same store by path, version and text. `solid_cache::DiskCache` keeps one pack per project
  root, in `<root>/node_modules/.cache/solid-check` when the root has `node_modules` (where
  JavaScript tools keep per-project caches: ignored by version control, gone with the
  dependencies), else the platform's cache directory (`SOLID_CHECK_CACHE_DIR` over both): read
  whole once (codeimage: 0.6 MB), written atomically (temporary file, rename), merged first with
  a pack another process wrote meanwhile (the CLI and the server at once), checksummed (a
  corrupt or other-version pack reads as empty and is replaced), bounded (entries unused for 30
  days, then the least recently used beyond 128 MiB, `SOLID_CHECK_CACHE_MB`). `--no-cache` and
  the server's `cache` setting turn it off. `solid_project/tests/cache.rs` holds warm results
  equal to parsing over every repository and corpus input, across edits and other checks; the
  CLI and the server have the same over a real directory (edits between runs, a corrupt pack).

Diagnostics are byte-identical (`--format json`) with the binary before, with
`--eager-packages` and with `--no-cache`, on codeimage, smail and the corpus.

*Measured* (Apple silicon, release, 7 interleaved rounds, best / median; load average 4–15,
other agents building). `solid-check`, wall time of the process and peak RSS:

| | codeimage (1,222 files) | smail (92; `--timings` total, median) | the corpus (5,384; 5 rounds) |
| --- | ---: | ---: | ---: |
| before (eager resolution and packages) | 126 / 127 ms, 93 MB | 14.5 ms, 24 MB | 241 / 257 ms, 92 MB |
| cold (no cache) | 39 / 40 ms, 30 MB | 5.2 ms, 15 MB | 139 / 144 ms, 68 MB |
| warm cache | 33 / 36 ms, 25 MB | 4.7 ms, 12 MB | 124 / 136 ms, 64 MB |
| `--no-resolve --no-cache` (as before resolution) | 35 / 37 ms, 29 MB | 4.9 ms, 15 MB | — |

On codeimage the load (`--timings`' load and check, median) is 18.6 ms cold and 14.2 warm
against 40.3 before; in a warm load every file's results come from the pack in 1.3 ms (against
7–12 ms of parsing and analysis on every core), and what is left is the walk (12–18 ms) and the
graph over the relative imports, which the build before resolution paid too. A first run
writes the pack in under 1 ms. No package module is read: no rule's resolution steps into one
(the import counts of `--timings`, worked out after the timings, are unchanged).

`solid-lsp` (`tests/measure.rs`, the same file as below; the server before, then this one with
an empty cache directory and with a warm one):

| | before | cold | warm |
| --- | ---: | ---: | ---: |
| first diagnostics, from `initialized` (from spawn) | 31.3 ms (33.3) | 5.3 ms (7.3) | 4.2 ms (6.2) |
| files in the store then | 621 | 47 | 47 |
| background load done, from `initialized` | 164 ms | 64 ms | 56 ms |
| resident memory after the load | 90 MB | 32 MB | 28 MB |
| keystroke until the next request is answered (median, p90) | 0.34, 0.40 ms | 0.33, 0.38 ms | 0.34, 0.46 ms |
| keystroke, the flush in the server | 0.29 ms | 0.28 ms | 0.28 ms |
| body edit of the 116-importer hub; export added to it | 0.12; 0.23 ms | 0.11; 0.22 ms | 0.12; 0.22 ms |

The first diagnostics are complete (they read the workspace files and package modules the
rules need before the publication; before, the packages came in a second one), and the opened
file's closure is its relative imports and what its rules step through (47 files) instead of
every resolved import (621). Keystrokes do not change: they never touch the cache, and the
demand they record is what their dirty files' rules ask, which is loaded already.

*Warm runs without reading every file.* After the above, a warm `solid-check` still read and
hashed every file to find its results in the pack, which had become most of a warm run, and
building the graph over relative imports allocated for every candidate path.

- **Results by digest.** An entry's key and its own check use the text's `Digest` (length and
  xxh3-128) instead of the text (`cache::FORMAT` 3). A batch load takes `Contents::Text` or
  `Contents::Unread(Digest)` (`Project::update_many_contents`): an unread file's results come
  from the store by digest, and its text is read through the project's `Reader` only on a miss
  (other checks, an evicted entry), on the first `text`/`analysis` request (kept only if it still
  has the digest), or by `read_unread`, which a host calls before printing positions; a file
  changed on disk since the load is then an edit, as in `set_checks` and `rename`.
- **Stamps** (`solid_cache::DiskCache::contents`, the `files` module). Each read records, under
  the path, the file's stamp (device, inode, mode, size, modification and status-change times to
  the nanosecond) with the text's digest; a later stat with the same stamp gives the digest and
  the file is not read. Anything that changes content changes the inode or the status-change
  time, which the kernel sets and no tool can (an edit, a checkout, an editor's save by rename,
  a `cp -p` or an archive putting old modification times back). The one thing a stamp cannot
  see is git's *racily clean* case: a write in the same clock tick as the read the stamp was
  recorded with. So a stamp is recorded only when the file's last change is more than
  `RACY_MARGIN` (5 s) older than the clock before the stat: any later write stamps a later time,
  whatever the file system's granularity (a nanosecond to two seconds), and a file system clock
  behind this machine's by less than the margin (a network share, a container mount) is
  covered too. A file changed within the margin, with a time in the future or at zero is read
  every time until it settles. Unix only (elsewhere every file is read). An open document's text
  is always the editor's: the server's overlay goes through `update`, and the background load
  skips open documents as before.
- **Hosts.** `solid-check` opens the pack before the walk, stats instead of reading, and reads
  the texts of the files it prints diagnostics for (`--timings` counts the unread files); the
  server's background loader hands unchanged files over by digest, and a file's text is read
  when a diagnostic of it is published (no longer for every file on a workspace publication).
- **The graph build** (`normalize_path` returns a normalized path as is and normalizes into one
  buffer; `RelativeResolver` builds candidates in one reused buffer; the graph keeps a
  resolver's normalized answer and adds watches without cloning; `in_node_modules` scans bytes):
  codeimage's `update_many_scanned` with lazy resolution 6.5–7.0 ms → 4.7–4.8 ms (best of 30,
  5 interleaved rounds); a third of what is left is `oxc_resolver` reading `package.json` for
  relative imports that miss the project's files.

Results are byte-identical: `--format json` with a warm cache, with `--no-cache` and with the
binary before, on codeimage and the corpus; `solid_project/tests/cache.rs` holds unread loads
equal to parsing over every repository and corpus input (warm without a read, cold by reading,
files changed after the load as edits); `solid_cache/tests/files.rs` the stamp on real files
(same-size edits with the modification time put back, a replacement by rename, a mode change,
racy and future files never trusted); the CLI's and the server's warm-vs-cold tests the same
end to end, with an unsaved buffer over an unread file. Found on the way: reloading an unchanged
file with a parse error cleared the graph's error (fixed).

*Measured* (Apple silicon, release, 7 interleaved rounds, best / median; load average 10–21,
other agents building; the binary before is `b3760ae`). `solid-check`, the process's wall
time, CPU time (user and system) and peak RSS, and its `--timings` total (median run):

| | codeimage cold (`--no-cache`) | codeimage warm | the corpus cold | the corpus warm |
| --- | ---: | ---: | ---: | ---: |
| before, wall | 85 / 96 ms | 80 / 85 ms | 236 / 246 ms | 219 / 245 ms |
| after, wall | 79 / 82 ms | 68 / 71 ms | 216 / 239 ms | 173 / 182 ms |
| before, CPU | 170 / 185 ms | 112 / 127 ms | 582 / 614 ms | 392 / 462 ms |
| after, CPU | 165 / 170 ms | 86 / 87 ms | 558 / 618 ms | 258 / 278 ms |
| peak RSS, before → after | 36 → 37 MB | 32 → 28 MB | 89 → 89 MB | 85 → 72 MB |
| `--timings` total, before → after | 37.4 → 28.2 ms | 28.2 → 16.9 ms | 137 → 131 ms | 133 → 81 ms |

Warm on codeimage the walk is 14.5 → 7.8 ms (1,222 files, none read) and the load 13.6 → 8.9
ms (the graph, and no text hashed); on the corpus 66.6 → 23.7 and 63.9 → 49.9 ms. The wall
times include about 50 ms of process start and exit on this loaded machine (the `--timings`
total is the work). The pack holds a stamp per file beside its results (codeimage: 2,444
entries).

`solid-lsp` (`tests/measure.rs` on codeimage, the same file as above, before and after,
each with an empty cache directory and a warm one; medians):

| | before cold | before warm | after cold | after warm |
| --- | ---: | ---: | ---: | ---: |
| first diagnostics, from `initialized` (from spawn) | 5.3 ms (7.4) | 4.3 ms (6.5) | 5.0 ms (7.0) | 4.0 ms (6.4) |
| background load done, from `initialized` | 58.8 ms | 49.2 ms | 52.5 ms | 30.1 ms |
| resident memory after the load | 30.5 MB | 26.8 MB | 28.6 MB | 20.8 MB |
| keystroke until the next request is answered (median, p90) | 0.35, 0.42 ms | 0.36, 0.46 ms | 0.35, 0.44 ms | 0.34, 0.45 ms |
| keystroke, the flush in the server | 0.29 ms | 0.30 ms | 0.29 ms | 0.29 ms |
| body edit of the 116-importer hub; export added to it | 0.11; 0.23 ms | 0.11; 0.23 ms | 0.12; 0.23 ms | 0.11; 0.22 ms |

A warm background load reads none of the files it adds (1,029 here: the server's log says
`1029 new in the store (1029 unread)`; the others were in the store already, read with the open
document's closure as before) and keeps no text for them until one is needed; the walk is 8.8
ms. Keystrokes do not change.

*Second consumer: `solid-lsp`* (`crates/solid_lsp`, its README has the design and the
numbers; `packages/vscode-solid` is the VS Code client). A language server beside the
TypeScript server (it reports no type errors; since D12 its rules ask tsrs's API, in process,
what the facts cannot decide, in a debounced second pass), on `lsp-server`: one thread owns a `Project` with checks,
an overlay of the open documents over the disk state, and what it last published. Edits are
applied to the overlay as they arrive and reach the store when no message waits (or before a
request), so a burst of keystrokes is one `update`; the update's dirty set (after D8's cutoff)
names the files whose diagnostics can have changed, and only those whose converted
diagnostics differ are republished. An opened document is loaded with what its relative
imports name and what its cross-module rules step through (workspace files and package
modules, *Cold start* above) before its first diagnostics; the rest of the workspace is walked and read on a
background thread that starts once the open documents have their diagnostics. Features:
diagnostics (D6 rules, cross-module rules with the declaration they read as related
information, compile errors), code actions from D5 suggestions (quick fixes, fix all of a rule
in a file, `source.fixAll.solid`), hover from D4's facts (role, reactive and its reads, the
evaluation, the folded value; a tag's kind and plan) and from D8's summaries (an imported
binding's kind through re-exports and stars), optional inlay hints, `.tsrx` files as files of
the store like any other (D11), `solid-check.json` (now `solid_project::config`, shared with the CLI) and editor
settings over it, watched files. Tests: an LSP protocol suite over the binary's stdio
(`tests/protocol.rs`, 12 scenarios) and the extension in a real VS Code 1.148.0 beside the
built-in TypeScript extension (16 checks). Measured on codeimage (1,222 files, release, a busy
machine): the opened file's first diagnostics 13 ms after `initialized` (21 ms from spawning
the server; 91 files loaded by then), the whole workspace in the store 61 ms after
`initialized`, a keystroke 0.45 ms until the next request is answered (0.44 ms until a changed
diagnostic is published), an export added to a module with 116 importers 0.2 ms, 29 MB
resident.

*Third consumer: the Vite dev server* (`packages/compiler`'s `DevProject`, the plugin's
`src/project-store.ts`; the plugin README, "Cross-module rule and the project store", has what
users see and the numbers). The plugin keeps a `Project` (no single-file rule: the compile runs
those; the cross-module rules) for the dev server, and for a build when the cross-module rule
is on.

- **One parse.** A module's record comes from its own compile:
  `solid_compile::transform_observed` shows the module as written to an `AsWritten` observer
  once, before any pass or normalization, with the facts the compile reads next (so they are
  computed once for both); `solid_project::Observer` computes there what the store's load
  (`process`) computes, through `analyze_for_checks_as_written` (the check-only analysis that
  leaves the tree, its generation and the diagnostics alone), and
  `Project::update_observed` takes it. It declines (the store then loads the file) where the
  record would differ: other built-ins or static marker, a universal renderer, single-file
  rules in the store, a bare JSX attribute value the analysis normalizes first.
  `solid_project/tests/observe.rs` holds, over every repository and corpus input under four
  dev option sets, the compile's output byte for byte with and without the observer and the
  store's records equal to its own loads (28,576 records; 4 declined). The store parses a
  module itself only when no compile gives it that (a script the plugin runs only passes on,
  another compile route, a module a question needs before Vite transformed it, an edit no
  transform follows within 250 ms). On codeimage the record costs about 30 µs over the
  compile, half of what the store's own load costs.
- **Vite's resolution.** The resolver (`ViteResolver`) defers every import; when a rule steps
  through one, `resolve_now` answers from the host's answers or, without one, answers
  `Unresolved` and probes a key of its own that the host's answer invalidates
  (`Project::invalidate`), so exactly the waiting imports resolve again. The plugin resolves
  what `drain` lists through the client environment's plugin container (aliases, virtual
  modules), loads the modules a question needs the way Vite loads them, and reports a module
  it cannot load (`unloadable`); `drain` lists the files whose diagnostics changed only once
  nothing is left to resolve or load, so a re-resolution never makes a warning go and come
  back. A file created or deleted re-asks every answer (`resolve_all`); a delete removes the
  file; a restart starts a new store with the new server. The disk cache (`solid_cache`) does
  not fit: every module the server serves is compiled anyway, and its record comes from that
  compile.
- **Fixes as the tools offer them.** The store checks fixes on request
  (`Project::set_fix_checks_on_request`); what `drain` and `diagnostics` report goes through
  `Project::fixes_of`, so a `.tsrx` fix is checked to load again only when the store reports
  its file's diagnostics, once per text, and the plugin prints (`Fix:`) and returns only fixes
  `solid-check` and the language server would offer. On codeimage (all `.tsx`) no fix is
  checked and the edit latencies are unchanged.
- **HMR facts** (`hmrFacts`): `DevProject::exports` gives each export's kind through
  re-exports and whether every value export is a component. Evaluated, not implemented: of
  codeimage's 201 modules that register components, 24 also export other values, which a
  self-accepting update leaves stale in their importers; declining those (Fast Refresh's rule)
  widens their edits to their importers, and 11 of their exports are `unknown` to the summary
  (mostly components it cannot classify), so the rule would decline wrongly.
- **Measured** on codeimage (load average 18–44, best / median of 7 interleaved rounds): the
  541-module client graph transformed in 862.6 / 869.6 ms with `checks` off and 869.0 / 904.3
  with the store; a component's body edit re-transformed 2.4 / 3.9 ms against 2.6 / 4.2, an
  export added 2.5 / 3.9 against 2.8 / 4.2, both within noise; the store 8.5 ms of work over the
  graph and 4.4 MB for the app's 574 modules; `vite build` 1,333 / 1,373 against 1,336 / 1,356,
  its output byte for byte the same.

**Order.** The graph is independent and landed first; the summary store and the cutoff with
D8; the store over D4's facts and the checks, with `solid-check` as the first consumer (load,
`update_many` and the dirty set without an editor); then the LSP (done); the dev server last (done), since
Vite keeps its own module graph and the host had to take its resolution.

### D11. One analysis, several front ends

**Status: done.** Part 1 (the front-end side): the origin table of a lowered `.tsrx` module and
its audit, the `.tsrx` token table, and the per-file entry point `solid_frontend::load` with the
two tool-side filters. Part 2 (the tools on it, *Part 2*, below): the store loads every file
through `load`, the six D6 rules and the cross-module rule run on `.tsrx` files with no logic of
their own, summaries come from the normal path, and `solid-check` and `solid-lsp` treat `.tsrx`
files as files of the store like any other. The compile is untouched: `lower_module` builds the
same tree, records nothing and sets no lexer, and `transform` and `check` run no rule on TSRX
(0 moved, the napi and Vite check suites unchanged).

**What.** Every language has a *front end* that produces the same oxc `Module`, with every span
in the **original** file and the nodes it generated marked; everything above it is written once
and never asks which language a file was written in:

```text
 .tsx/.jsx/.ts/.js ──solid_syntax::parse_source──┐
                                                  ├─► Module (spans in the original file)
 .tsrx ──solid_tsrx::lower_module_with_origin─────┘     + Origin  (which nodes are generated)
          (engine, scan, projection, scaffold parse,    + Module::tokens() (lazy, per language)
           lowering)
                     solid_frontend::load(allocator, path, text, options)   ◄── the one `match`
 ─────────────────────────────────────────────────────────── language boundary, per file ──
 Session (D1): scoping, facts by Needs, plans · Check rules (D6) · D4 facts · D8 summaries
 D5 diagnostics and fixes · the D10 store, cut by summary hash · solid-check · solid-lsp
 ─────────────────────────────────────────────────────────── tool-side filters ────────────
 FrontEnd::admits (no diagnostic on generated code) · admits_suggestion (fixes on authored
 tokens that reload in the file's language)
```

The compile already works this way for `.tsrx` (the pipeline only ever sees `Module`, and
`Module::is_tsrx` is the only TSRX fact downstream). The tools did not: D6's rules skipped TSRX
modules (`solid_check::run`), the store loaded only `.js`/`.ts`/`.jsx`/`.tsx`, a `.tsrx` summary
could only come in through `set_module`, there was no `.tsrx` token table, and `solid-lsp` had a
separate `.tsrx` path (compile errors and hovers only). D11 removed that second path.

*Four speed rules* (so a second language costs nothing on the first):

1. **The language is decided once per file**: one `match` in `load`, on the path (or
   `LoadOptions::tsrx`). Nothing below the boundary is called per node through a language
   switch.
2. **No per-node trait objects**: no `dyn Node`, no facet registry consulted per node; the
   analysis walks oxc's concrete types with its existing visitors.
3. **No generic AST**: one tree type, oxc's `Program` in a `solid_syntax::Module`; a front end
   lowers into it rather than the analysis abstracting over trees.
4. **Facts in side tables, computed by `Needs`**: what a consumer reads is computed on the
   session when it asks (D1, D10 "only what a consumer reads"); per-language extras are side
   tables too (`Origin`, the token table), built only for the tools and only when asked. A
   `.tsx` file pays for none of it: its origin table is `Origin::authored()` (empty, no walk),
   and `Module` gained one `Option<fn>` (the lexer), which the compile never sets.

*The origin table* (`solid_syntax::origin::Origin`, recorded by `solid_tsrx/src/origin.rs`). A
generated node has either an empty span (cleared to `(0, 0)`) or a non-empty span **borrowed**
from the construct it stands for, which the source map needs (`<Switch>`/`<Match>` over an
`@case` block, the arm's `===`, the `return` of a `@{ ... }` code block, a `@for` key callback,
a `@catch` callback and its parameters). Empty spans need no table; the table lists the borrowed
ones by `(span, node type)`, and `is_generated_span` answers for a bare span (what a
diagnostic carries) when no authored node shares it. It is built by
`lower_module_with_origin` only: one walk of the scaffold parse right after it is parsed (its
nodes at their rebased spans are exactly the authored ones; the lowering clones authored leaves
out of it), and one walk of the lowered tree (a node with a non-empty span missing from that
set is generated, except an identifier whose span reads its own name: an authored `@for` index
or `@catch` binding the lowering rebuilt). No per-node cost on the `.tsx` path, no NodeId
(ids are assigned later, by scoping), no change to the tree.

*The audit* (`crates/solid_tsrx/tests/origin.rs`, every `.tsrx` input in the repository: 95, of
which 78 lower and 17 are error probes the compile refuses; the fetched corpus has none). Every
non-empty span is inside the source on character boundaries; every node the table calls
authored reads as itself at its span (identifiers their name, strings their quotes, elements
`<...>`, `return` its keyword, ...) and starts and ends on token boundaries of the `.tsrx` token
table; every generated node with a span is a shape the lowering builds; recording the origin
changes neither the tree nor its print. Of 7,016 nodes, 4,477 are authored with their `.tsrx`
span, 2,093 have no span, and 446 are generated with a borrowed span (89 code-block `return`s,
32 `<Match>` elements (switch cases and `@else if` branches) with their opening, closing,
name, `when` attribute and container, 21 case `===`, 25 key and catch callbacks with their parameters). Findings:

- **Authored spans are right.** Every authored leaf (identifiers, literals, JSX elements without
  control flow inside, statements, expressions) keeps its exact `.tsrx` span; no generated node
  is mistaken for one.
- **Empty spans alone do not mark generated code**: 446 generated nodes borrow authored spans
  (above), so the table is needed; and `GeneratedSubtreeUnspanner` already clears a key
  callback's parameters.
- **Authored containers lose their span.** A node whose authored text the projection
  interleaved with generated text has no contiguous authored span and gets `(0, 0)` like a
  generated one: every component `function V() @{ ... }` (91 functions, 99 bodies, 120 export
  declarations over the inputs), JSX elements holding control flow (88), and the scaffolds'
  statements. A tool cannot point at them, which is the safe answer (no rule reports on a whole
  function or element today); giving them their extent would move source maps, so it is not done.
- **Two statements end on trivia**: a statement the scanner ends with a `;` before line-leading
  markup keeps the line break and indentation before it (`b++\n  `, `tsrx-semicolonless.tsrx`).
  Harmless for diagnostics (the start is right); recorded in the test, not fixed (spans feed
  source maps).
- `AuthoredJsxTextSanitizer` re-anchors JSX text whose rebased span does not read it to the
  nearest occurrence of its text: a heuristic, but every such text reads as itself.
- A `@switch` discriminant is cloned into each arm's `===` with its authored span: a diagnostic
  on it repeats per arm (`admit` keeps one, part 2).

*The `.tsrx` token table* (D7 for TSRX, `solid_tsrx::tokens::lex`): the same
`solid_syntax::tokens::Tokens` type, so the same queries (`find_token`,
`with_trailing_whitespace`, `leading_comments`/`trailing_comments`, `check_lossless`, ...). It
lays out the parser projection with oxc's lexer (`Tokens::lex`), carries every entry lying
inside one projection segment back to its `.tsrx` offset with its kind, takes each raw
`<style>`/`<script>` body as one `JSXText` token, and lexes the bytes the projection rewrote with
a small lexer (`@` is `At`, `if`/`for`/`switch`/`case`/`default`/`try`/`catch` their keyword
kinds, `empty`/`pending` `Ident`, punctuators, strings, trivia); anything else is
`Unclassified`, never a silent loss. No new token kind: `solid_syntax`'s `Tokens::from_entries`
is the only addition there. It is built lazily: `lower_module_with_origin` sets it as the
module's lexer (`Module::with_lexer`, a plain `fn`), so `Module::tokens()` answers for a `.tsrx`
module exactly as for a `.tsx` one; the compile's module has no lexer and never builds one.
`crates/solid_tsrx/tests/tokens.rs`: lossless on all 91 inputs the scanner accepts (30 KB, 11,873
entries; 4 error probes are refused by the scanner, `Fatal`), edge cases (BOM, hashbang, CRLF,
non-ASCII text, every control-flow word); `tests/origin.rs` checks every authored node against
it.

*The entry point* (`crates/solid_frontend`, new; README there). `load(allocator, path, text,
&LoadOptions) -> Result<FrontEnd, Diagnostic>` with `FrontEnd { language, module, origin, css }`
and `tokens()`; errors are the compile's (`solid/parse`, `solid/configuration` for an unknown
extension or TSRX without the `tsrx` feature, the TSRX frontend's). It sits above `solid_syntax`
and `solid_tsrx` (optional, feature `tsrx`, on by default) and below the project layer, with no
analysis or pipeline dependency, so the store calls it where it parses today and hands
`front.module` to `Session::new`.

*The tool-side filters* (on `FrontEnd`, a pass-through for a script):

- **No diagnostic whose primary span is generated** (`admits`): empty, or a borrowed span no
  authored node shares. A compile error is always kept (the file does not compile, wherever the
  cause sits).
- **A fix only when its edits cover authored text and the result re-parses** in the file's
  language (`admits_suggestion`): every replaced span is not generated-only, every edit starts
  and ends between two entries of the file's token table (no token cut), and the edited text
  loads again as `.tsrx` (scan, engine, lowering). A TSX fix that is not TSRX is dropped, not
  rewritten.

*ReactiveScript (`.rx`) is not a front end here.* Its semantic layer is its own checker (§3.4,
the report §6.2): D6 rules over a lowered `.rx` program would describe the lowered TSX, not
`.rx`. It shares only infrastructure: `solid_kernel::Diagnostic` (D5), the token-table shape
and `check_lossless` (D7), the store's graph, resolver and summary hash/cutoff pattern (D8,
D10), the LSP shell, and the tsrs content-mapper client (`ts_content_mapper`); its front end,
checker and lint are its own. Nothing in `solid_frontend` names it.

*Against rsvelte* (the report §1). rsvelte keeps a full stack per language
(`languages/<lang>/{syntax,semantic,compile,format,lint,check}`: Svelte's semantic and lint are
39k lines of their own) and shares one analysis across languages only for type checking (one
`Check` finish task over the `TypeScriptView` facet, chosen per document by `applies`). Here the
lint analysis itself is shared, because TSRX lowers into the tree the analysis already reads;
the price is the origin table and the filters, which rsvelte's lint does not need (it walks the
Svelte tree). rsvelte parses template expressions in place into one arena with spans in the
component's text, on an oxc fork (`parse_expression_at`); the TSRX front end gets original
spans by rebasing a projection parse through its segments, on released oxc. Its facets are
`TypeId`-keyed slots answered per document; here the language is one `match` per file and every
slot is a typed field (D1). Its lossless token table is the model for both of ours.

*What a language still costs* (part 1 adds nothing to the compile). The TSRX front end scans,
projects and parses the file twice: the engine (`tsrx_parser_engine`) does all three for its
diagnostics and tape and returns none of them, and the lowering redoes them
(`scan_for_parser`, `project_for_parser`, the scaffold parse). That is about 30% of a `.tsrx`
`transform` (163.5 of 553.8 ms over the 27 compiler-suite inputs). An upstream request asking
the engine to return or accept its scan and projection (or return its parsed program) is drafted
(`issue-drafts/13-tsrx-engine-expose-scan-and-projection.md` in the Solid checkout), not filed.
For the tools, the token table adds a third scan, projection and lex, only when a consumer asks
for tokens; the origin adds two walks. Measured
(`cargo run --release -p solid_tsrx --example tools_cost`, the 78 inputs that lower, best of 5,
a busy machine): `lower_module` 4.9 ms a pass, `lower_module_with_origin` 5.3 ms (+7 to 11%),
`tokens::lex` 0.47 ms (under 10% of a lowering).

*Unchanged for `.tsx`* (against `ba209e1`, interleaved, load average 15–20): a DOM `transform`
with source maps of the corpus's 3,545 `.tsx`/`.jsx` files, best of 7 per run, 8 runs each:
best 172.8 ms before, 173.7 after, medians 178 both; `solid-check` on the corpus (5,384 files),
cold, 9 runs each: best 0.73 s of CPU before, 0.70 after, same output.

*Part 2 (the tools on it): done.* What shipped (`solid_project`, `solid_check`,
`solid_check_cli`, `solid_lsp`; additive in `solid_frontend`, `solid_compile`, `solid_summary`,
`solid_resolve`, `solid_syntax`, `solid_tsrx`):

1. **The store loads through `load`.** `store::process` calls `solid_frontend::load` instead of
   `source_type` + `parse_source` (the summary's second load too, when the checks' analysis is
   not the summary's), scans specifiers from the loaded tree, and makes the `Session` from it;
   `Project::analysis` (a hover) loads the same way and runs `solid_compile::analyze_module`
   (new, additive: `analyze` on a front end's module). `solid_project` has a `tsrx` feature
   (`solid_frontend/tsrx`, `solid_compile/tsrx`), off for the library and on in both binaries;
   without it a `.tsrx` file is held with the configuration error its load reports. What the
   store keeps of the origin table is its span view (`Origin::generated_only`, new;
   `Project::generated_spans` and `is_generated_span`; `None` for a script): the table's node
   types answer only for a tree, and the store keeps none.
2. **Rules run on TSRX.** `solid_check::run` dropped its skip; `solid_compile::check` (the napi
   `check`) now skips TSRX itself, and `transform` with checks never handed TSRX its rules, so
   the napi and Vite outputs are unchanged. The store passes a `.tsrx` file's single-file
   diagnostics (the analysis's warnings, the D6 rules', `no-accessor-as-prop`'s file-local ones)
   through `FrontEnd::admit`, and drops a cross-module use whose span is generated at
   collection (`FrontEnd::admits_span`, new). `admit` also keeps once a diagnostic repeated with
   the same rule, span and message (the `@switch` discriminant read once per case), collapses an
   edit a suggestion repeats (the same fix of the same copy), and refuses a suggestion whose
   edits overlap: `no-destructure`'s fix on a component with a `@switch` rewrote the
   discriminant once per copy, which `Suggestion::apply` cannot apply (it panicked in the
   reload check before the guard; with the collapse that fix is now offered once and reloads).
3. **Summaries for `.tsrx`** come from `summarize_checked` on the lowered module like any file
   (`solid_summary::wants_analysis` reads `.tsrx` as JSX, so the component evidence is read).
   `set_module` stays for loaders outside the store (package modules, CSS modules); its test no
   longer stands in for a `.tsrx` file. Resolution tries `.tsrx` right after `.tsx`
   (`RelativeResolver`, `oxc_resolver`'s extensions, `solid_resolve`'s module files).
4. **`solid-check`** walks `.tsrx` files (feature `tsrx`, on by default). **The disk cache**
   keys every entry by the build's front ends too (`solid_frontend::identity`: `script`, plus
   `tsrx <engine revision>` with the feature; `solid_tsrx::ENGINE_REV`, held to `Cargo.lock`
   by a test), since `BUILD_ID` hashes the sources and `Cargo.lock` but not the features: a
   build without TSRX never reads a TSRX build's `.tsrx` entries, and an engine bump misses
   them. The entry format is 2 (the generated spans are encoded).
5. **`solid-lsp`** dropped its separate path (the `tsrx` analyses map, `analyze_tsrx`, the
   `is_tsrx` branches in `close`, `flush`, `reload_checks`, `diagnostics` and `hover`):
   `.tsrx` files are opened, walked, watched and loaded as imports like any file
   (`loader::checked_file`), and get the store's diagnostics with related information, code
   actions (fixes already filtered), hovers from `Project::analysis` and the store's import
   answers (`binding_at`, `export_range` load through `solid_frontend` and never answer on a
   generated node), and inlay hints. No hover or hint points at a generated span (a `@case`
   block's `<Match>` borrows its span: without the check the hover described it), and the
   copies of one authored expression give one hint.
6. **Tests.** `solid_project/tests/tsrx.rs`: a mixed project (a `.tsx` file reading a signal a
   `.tsrx` module exports through a re-export and directly, the reverse with a namespace
   import, `./view` resolving to `view.tsrx`, the export turned into a value rechecking the
   importer), a rule's fix on `.tsrx` applied and checked again, a discriminant reported twice by
   the raw rule run and once by the store with its fix, a compile error; over every `.tsrx`
   input of the repository, the store equal to the separate entry points (the rules on the full
   analysis under `admit`, `analyze`, `summarize_parsed`), no diagnostic on generated code or
   repeated, and every offered fix compiling as TSRX (or failing as the original does) and
   removing its diagnostic. `tests/cache.rs` covers the `.tsrx` inputs and the generated spans.
   `solid-check`: a `.tsrx` project with a warm cache equal to a cold run. `solid-lsp`: a
   protocol scenario on a `.tsrx` document (an imported signal with its declaration, the
   discriminant once, its code action applied, hovers, none on a `<Match>`, hints without
   repeats, a compile error).

*On the repository's `.tsrx` inputs* (95: 78 lower, 17 error probes; reviewed by hand, the
list printed by `tests/tsrx.rs`'s ignored `print_tsrx_diagnostics`): 17 compile errors, each
the compile's own refusal, and 72 warnings, all on authored code, all true positives under
Solid's semantics:

- 67 `no-destructure` on a component's destructured parameter (`function One({ ready }) @{`).
  The lowering keeps the pattern (`export function One({ ready }) { return
  createComponent(Show, { when: ready, ... }) }`), so each prop is read once, as in TSX. 62
  offer the fix and it reloads; 4 offered by the rule were dropped by `admit` because they would
  write `<Input {props.value} />` or leave `<{props.as}>...</{as}>`, which are not TSRX
  (shorthand attributes and dynamic tags; now offered in TSRX's spelling, *After part 2*
  below), and one has none from the rule (a default value, as in TSX).
- 3 `reactivity`: a prop's value held in a `const` and shown (`tsrx-semicolonless`'s `a`,
  `tsrx-shadow-local`'s `For`, the mapper's `Blocks.tsrx` `doubled`), each with its fix.
- 2 `components-return-once`: `guardReturn`'s early returns (`return null` and a `return <p>`
  before the markup), which a component that runs once never decides again.

Not reported: `Blocks.tsrx`'s `Inline`, whose `{@{ const s = props.n; <b>{s}</b> }}` is an
expression-position code block; counted here as a false negative of component detection, it
is none (*After part 2*). 65 fixes are offered and all compile and clear their diagnostic.

*Measured* (Apple silicon, release, interleaved with the build before, medians, load average
6–19). Unchanged for scripts: `solid-check` on codeimage (1,222 files, cold) loads in 59.1 ms on
one core against 58.9 (best 57.9 against 58.1) and 18.2 against 17.6 on every core, the
corpus (5,384) in 219.3 against 221.4 on one core and 73.3 against 74.1 on every core, with
byte-identical JSON output on both; peak RSS the same within the threads' variation. `solid-lsp`
on codeimage (cold, 10 rounds): first diagnostics 4.75 ms from `initialized` against 4.65 (best
4.6 against 4.5), 6.4 against 6.3 from spawn; the background load 53.9 against 53.0 ms;
keystrokes and hub edits unchanged. `.tsrx` costs: the 95 inputs (30 KB) load in 7.8 ms on one
core with the rules off and 13.7 ms with them; about 6 ms of that verifies the ~70 fixes, each by
loading the edited file again (`admits_suggestion`), which the disk cache then keeps (now only
when the fixes are printed or shown: *After part 2*, 4).

*After part 2* (what it left; no rule added or changed, the compile untouched: `solid_diff`
0 moved):

1. **Fixes in TSRX's spelling.** The rules write TSX against the lowered tree and stay unaware
   of the language; where their edit has no TSRX reading but an exact TSRX one, the front end
   rewrites it before checking it (`solid_tsrx::spelling`, applied by `FrontEnd::admit`):
   a shorthand attribute whose value a fix replaces (`<Input {value} />`, lowered to
   `value={value}`) is written out (`value={props.value}`), and an edit of a dynamic tag's
   expression (`<{as}>`, lowered to `<Dynamic component={as}>`, whose closing name is
   generated) is made in its `</{as}>` too, the closing tag found by nesting among the tags
   spelled the same, on token boundaries. The constructs are found in one walk per file, only
   when a fix is offered; the result is checked as any fix (authored text, token boundaries,
   the edited file lowering again), so a fix still not TSRX stays dropped. On the repository's
   `.tsrx` inputs (100 now: 79 lower, 21 error probes) the diagnostics are unchanged (74
   warnings: 69 `no-destructure`, 3 `reactivity`, 2 `components-return-once`, reviewed by
   hand) and the four fixes dropped before (`propShorthand`'s two components, the universal
   `dynamicTags`, `tsrx-dynamic-tags`) are offered; all 71 fixes compile as TSRX and clear
   their diagnostic, each read by hand. The only warnings without a fix are the three the
   rules give none (a default value, two early returns). `solid-check` over the 100 files:
   15.2 ms on one core against 15.0 (the four fixes' reloads), 3.6 ms on every core both.
2. **The expression-position code block was not a false negative.** `Inline`'s
   `{@{ const s = props.n; <b>{s}</b> }}` compiles to `insert(el, () => { const s = props.n;
   ... })`: the whole block is the inserted expression, run again in its effect when `props.n`
   changes, so `s` is never stale and a `reactivity` report would be false. Seeing code-block
   functions as components changes nothing either (tried over every input: the rules read a
   component's own props parameter, and a block has none), so component detection is
   unchanged; `tests/tsrx.rs` pins the non-report and the compiled shape it rests on. What is
   missed is elsewhere and not TSRX's: a block in a component's setup (`const title = @{ const
   label = props.name; <span>{label}</span> };`, an IIFE run once) shows a stale `label`, and
   so does the same IIFE in TSX; reporting it needs `reactivity` to read a once-run IIFE's
   `const`s as the component's setup, for both languages (left).
3. **The LSP's hover syntax per document version.** A hover on a binding loaded the file
   again (for `.tsrx`, a lowering) and built its scopes each time. `solid_lsp::syntax::Bindings`
   holds what a hover reads of one text (every node a cursor can find a module-scope binding
   through, in walk order, with its answer), built in one load; an open document keeps it until
   its next change. A repeated hover on an import of a 16.6 KB `.tsrx` file takes 0.04 ms
   against 10.0 (release, medians of 200; the first hover, which builds the analysis too, 20.7
   ms both), of a 447-byte one 0.03 against 0.12, and of a 15.9 KB `.tsx` file 0.05 against
   0.14 (its first 0.8 ms both).
4. **A fix's reload checked when the fix is shown.** The store checked every fix of a `.tsrx`
   file by lowering the edited text whenever it processed the file, so an editor paid one
   lowering per fix on every keystroke: a 23 KB file with 120 fixable `reactivity` warnings
   took 367 ms per keystroke (release; a `.tsx` file pays nothing, `admit` passes a script's
   fixes through). The check is a function of the text and the fix alone, so it is split off
   (`solid_frontend::suggestion_loads`; `FrontEnd::admit_unverified` does the rest: the
   spelling, authored text, token boundaries, disjoint edits) and a store can defer it
   (`Project::set_fix_checks_on_request`): `Project::fixes`/`fixes_of` check what a tool is
   about to offer, together (`solid_frontend::suggestions_load`: the fixes whose edits keep
   clear of one another applied at once, a load per group, halved down to the fix that fails
   when a group does not load; a load per fix made N fixes cost N full lowerings, 4.5 s for
   1,024 in a 12 KB file), and keep the verdict for the text by the fix's edits; every
   tool reads its fixes through them, so what is offered is the same and a fix that does not
   load as TSRX is never offered (a cross-module rule's `.tsrx` fix is now checked too). The
   language server defers: listing code actions checks the range's fixes, and a "fix all"
   action is resolved (`codeAction/resolve`) when chosen. `solid-check` defers when it prints
   no fixes (the human format, `--watch` included); its JSON checks them as each file is
   processed, so the disk cache (an entry records whether its fixes were checked; format 7)
   keeps the answer and either kind of store reads the other's entries. One reload for
   several fixes applied together was first not chosen (that the sum loads does not say each
   one does), then taken once a load per fix proved quadratic (1,024 fixes, 4.5 s): a rejected
   fix is still one that failed alone, and the cost accepted is a pair of fixes that each
   break the file and only repair each other (no rule offers one) being admitted. Not chosen:
   re-parsing a fix's surroundings only (a lowering can refuse what the parse accepts).
   Measured (release, medians, interleaved): the 23 KB file's keystroke 367 → 3.6 ms, its
   first diagnostics about 400 → under 30 ms, the code actions at a diagnostic after an edit 0.33 → 3.1 ms
   (one lowering; 0.06 ms asked again for the version), a "fix all" resolved 36 ms (120
   reloads); codeimage unchanged (a keystroke 0.34 ms, code actions 0.05 ms, the background
   load 68 ms); `solid-check` human, cold, the repository's 102 `.tsrx` inputs on one core
   25.6 → 19.2 ms and the 23 KB file 391 → 11 ms; its JSON byte for byte the same on those,
   codeimage and the corpus, cold and warm within noise.

*Rename beside TypeScript.* TypeScript (tsgo, tsrs) renames and finds references across `.ts`,
`.tsx` and `.tsrx` through the content mapper, and an editor takes one rename provider's answer,
so `solid-lsp` offers none where TypeScript is right (components and their closing tags, props
across component boundaries, re-export chains, `@for`/`@catch` bindings, copies such as a
`@switch` discriminant: measured with tsgo 7.1.0-beta and tsrs6 at every identifier of a mixed
project, `packages/vscode-solid/test/rename-compare.mjs`). Two gaps were TSRX spellings, the
same two as the fixes' (*After part 2*, item 1). A dynamic tag's closing `</{expr}>` was
generated, so a rename broke the file: the typecheck projection now copies the closing
expression verbatim (`__tsrx_closing={expr}`), and TypeScript renames, finds and hovers it. A
binding a shorthand attribute reads (`<input {title} />`) has no TypeScript edit that is TSRX
(TypeScript wrote `{label}`, renaming the attribute too): `solid_frontend::rename::renamable`
decides those bindings from the lowered tree's scoping, origin table and spelling (declared in
the file, imports included, not exported by name, every occurrence authored), the content
mapper strips the rename feature from their occurrences (the projection's verdict keeps the
tree it lowers, `solid_tsrx::check_with_origin`, to ask it), and `solid-lsp` answers
`prepareRename`/`rename` there only, in TSRX's spelling (`title={label}`, `{ title: label }`,
`title as label`). One function, two readers, held equal over every `.tsrx` input; a shorthand's
name is a navigation-only alias, so a prop rename never rewrites the value. Left to TypeScript,
as gaps: an exported binding a shorthand reads (its rename is cross-file, TypeScript's own;
it still writes `{renamed}`), and a prop passed as a shorthand, which a prop rename now leaves
stale (a type error) rather than rebound. Cost: the mapper's transform of a file with shorthand
attributes +0.84 ms on a 22 KB file with 120 of them (11.15 → 11.99 ms, the origin table and
the scoping; files without one unchanged); `solid-lsp`, a table per document version (12–15 ms
the first request on that file, 0.03–0.05 ms after; `.ts`/`.tsx` answer `null` without a load).

*Left.* The two-scan cost of the TSRX front end (upstream, above); `.tsrx` files under
`node_modules` or outside the walked directory are summarized by `solid_summary::summarize`,
which reads scripts only (they are opaque, as before); a diagnostic's related declaration in a
`.tsrx` file (`syntax::export_range`) still loads it per publication; a once-run IIFE's
`const`s in a component's setup (a statement-position code block, in TSX an IIFE) are not read
as setup by `reactivity` (item 2).

**Why.** A second analysis per language is where tools drift: rules written twice, summaries
that disagree, an editor that knows less about `.tsrx` than about `.tsx`. The compile proved
that one tree can serve both; the tools need only the two things a lowered tree lacks, which
nodes were written and the file's tokens, both as side tables a `.tsx` file never pays for.

**Cost.** Part 1: small (days). Part 2: as estimated, mostly the store's and the LSP's wiring
and their tests; the rules needed no change beyond the skip, since they are position-free (D9)
and read the tree. The remaining per-language cost is upstream's (the double scan above) and
the reload that checks each `.tsrx` fix.

**Order.** After D10 (the store is what loads through it) and D7 (the table shape); part 2
after the store's cold start and disk cache.

### D12. A type layer for the rules, demand-driven

**Status: done for the existing rules (`solid/no-accessor-as-prop`, `solid/prefer-for`,
`solid/reactivity`).** `solid_check::types` (the questions), `solid_project::types` (which files
ask, staleness, the disk cache), `crates/solid_types` (the oracle over tsrs's API, in process),
and their hosts: `solid-check` (on by default, `--no-types`) and `solid-lsp` (a debounced second
pass, `"types": false` to turn it off). No rule was added; linting stays a proof of concept.

**Principle: the rules never duplicate TypeScript's type check.** A rule reports only what
TypeScript accepts but is wrong for Solid; what TypeScript already rejects is left to it,
and the type layer is never asked to find it again. Where the facts or the syntax can tell
that TypeScript checks something (an attribute Solid's JSX types declare), the rule is silent
there and asks nothing; it asks the type layer only where they cannot.

**What.** Where the compiler's facts (D4) and the module summaries (D8) cannot decide a case, a
rule asks the type layer one narrow question at an identifier's token, and its diagnostic hangs
on the answer. The type layer is TypeScript 7's own API (the methods `tsrs --api` serves:
`createSnapshot`/`updateSnapshot`, `getDefaultProjectForFile`, `getTypesAtPositions`,
`getAliasSymbolOfType`, `getSymbolsAtPositions`, `getParentOfSymbol`, `getDeclarationEmit`),
answered by tsrs linked into the binary.

- **The questions** (`solid_check::types`). A rule that declares `Needs::TYPES` (a flag, not a
  fact: the analysis computes nothing for it) reports such a case with `CheckCx::ask(questions,
  yes, no, unknown)`: a `Pending` with one diagnostic per outcome. `yes` when every answer
  proves it, `no` when one disproves it, `unknown` otherwise, and `unknown` is the rule's
  fast-facts result, what it reported before the type layer existed. So the compile's own
  checks (`transform` with checks, the napi `check`), which have no type layer, resolve every
  case as unknown and report exactly what they reported (`solid_check::run` does it; `run_typed`
  keeps the cases; `Session::run_checks_typed`). Three questions:
  - `Ask::Accessor`: the type at the token carries an alias named `Accessor`,
    `SourceAccessor`, `Resource` or `InitializedResource` **declared in `solid-js` or
    `@solidjs/signals`** (checked by the alias declaration's file under `node_modules`, never
    by name alone; `createSignal` returns `SourceAccessor<T>`, a custom primitive
    `Accessor<T>`). A structural `() => T`, an alias of one's own, no type: no. `any` (an
    untyped value, an import of a package that is not installed): unknown.
  - `Ask::ArrayMap`: the symbol at a `.map` token is the standard library's
    `Array`/`ReadonlyArray` `map` (declared in tsrs's bundled `lib.*.d.ts`, its parent
    `Array` or `ReadonlyArray`). Unions of arrays, `readonly` arrays, tuples and an optional
    chain answer yes; a custom collection's `map`, a typed array's: no; `any`: unknown.
  - `Ask::AcceptsFunction`, a **gate** (unless it answers yes, its case reports nothing,
    whatever its other answers; so nothing without a type layer): at a JSX attribute's name,
    whether TypeScript accepts a function as its value. The attribute's symbol gives its
    `JsxAttribute` node handle; the value expression is three nodes after it in the
    protocol's pre-order node index (checked by asking the symbol at the name's node), and
    `getContextualType` there is the type TypeScript checks the value against. None (an
    undeclared hyphenated name, no JSX types), `any`, `unknown`, or a call signature in it or
    a member of its union: yes. Anything else: no (a hyphenated name typed only by an index
    signature included, which TypeScript does not check in JSX: a miss, never a report).
  - `Ask::Any` (rule: event-handlers), a **gate**: the type at the token (a spread's
    identifier or member name) is `any` (`getTypesAtPositions`, the `any` flag): TypeScript
    then checks none of the element's attributes. Another type: no; no type: unknown.
  - `Ask::Checked` and `Ask::Rejected`: the coverage questions (*Host facts*, *Coverage
    through the type layer*). `Ask::Reported` (research T2): `Ask::Rejected` with no code
    filter, the gate `CheckCx::report_where_unreported` (silence tier: never repeats a
    TypeScript *semantic* error, whatever its code; syntactic errors are not read). A file's
    own canonical `// @ts-check` is an effective `checkJs` for it in `Ask::Checked` (T3, #188:
    the type layer reads it from the text; `noCheck`, config errors and membership still
    decide, and such a file is never proven unchecked); a `// @ts-nocheck` or an ambiguous
    spelling: unknown. T3's declaration form (#171), `Ask::Declared` (silence tier): the
    symbol at a token, through its aliases, is declared only in TypeScript's own library or in
    files `Ask::Checked` answers yes for that are no declaration file and hold no `declare`;
    `prefer-for` asks it at each name its receiver is read through. It reads the declaring
    files' leading comments and `declare`s, which their signatures do not show: a stale file
    asking it asks again when an edit changed those (`coverage_token`).
  - **Fix gates and `Ask::Verify`** (research 2.3, T1 and T4). A case's suggestion may hang on
    questions of its own (`Pending::gate`): offered only when each answers yes, withheld
    otherwise and with no type layer; the diagnostic keeps its own outcome. A rule marks a fix
    `Suggestion::verified` (`solid_kernel`); the runner (`solid_check::run_typed`) clears the
    mark and gates it on `Ask::Verify` (the key hashes the edits) in a file TypeScript may
    check, offers it unasked in one it does not, and withholds it where TypeScript versions may
    read the pragmas apart. The oracle answers it last, and only where a case reports that
    suggestion under the file's other answers (`Pending::offers`, from the request's
    `TypeRequest::verify`): it layers the edited text over the snapshot (`updateSnapshot`, a
    `layer` file system, released after) and compares, in every program judging the file
    (`Ask::Rejected`'s), the edited text's syntactic and semantic diagnostics with the
    original's as a multiset of (code, message with its chain, anchor): the anchor is a start
    outside the edits (the original's moved by them), so an error the fix moves is not new and
    one it makes elsewhere with the same text as one it removes is; one starting inside an edit
    is always new (opus-23 B2: within an edit nothing tells an error kept from one moved).
    tsrs lists a file's diagnostics by position and merges only exact repeats (same position,
    text and related information). Other files are not checked: the edited file's declaration
    emit (`getDeclarationEmit`: exports, `declare global`/`declare module`, a script's
    globals, with the emit's own diagnostics) and the program's source files must be the
    original's, or the answer is unknown (opus-23 B1: an importer's TS2322, a global clash's
    TS2403 land in another file). The emit stands for what other files read except where it
    drops a type they still observe, which answers unknown outright: a `private` member
    (`new A()["x"]` is typed; the `.d.ts` prints `private x;`), an `@internal` declaration
    (`stripInternal`), any diagnostic of the emit's own (a type it cannot print; round 2).
    Same declarations and files: no other file's diagnostics can change, and the snapshot read nothing the base's did not (the disk cache's outside
    inputs stay complete). Clean in every program, all of them asked: yes; new in one: no;
    otherwise unknown. It decides that a fix type-checks under TypeScript 7, never that it
    behaves the same (the rule's proof); a fix clean under 7 and rejected under 6 is the fix
    gate's to catch. An edit drops the file's verdicts (`carry`), and a live project drops
    every file's verdicts on any edit of any file (opus-23 B5: a `declare global` in a module
    is neither an import nor a script, so the staleness cutoff does not see it). Cost: one
    snapshot per verified fix a case shows, at most `solid_types::MAX_VERIFIED` per file (the
    rest withheld), and per program two diagnostics requests, a declaration emit and a source
    listing; a host whose output shows no suggestion (the human CLI) asks none
    (`Project::set_verify_fixes`).
  <!-- imports:begin -->
  - `Ask::MissingExport` (a **gate**) and `Ask::ExportedBy(module)` (rule: imports), asked of
    no type layer (it answers unknown), at an imported name's token: whether the import of the
    name from the module written is proven not to link when the file runs, and whether an
    import of it from the module the rule names (the question carries it: the host derives
    nothing) is proven to link. `solid_project`'s `settle_imported` answers both from its
    resolver's **runtime link fact** (`Resolver::runtime_export`: exported, missing, or unknown
    with a `RuntimeUnknown` reason), never from the graph's edges, which are resolved for
    analysis and may name a file no loader loads. `solid_resolve` reads the installed packages
    for it (`src/runtime.rs`): every installed copy the importer reaches and every `exports`
    condition set must agree, each module summarized (D8) and each (module, name) answered
    once; a TypeScript dialect, JavaScript a TypeScript program may emit, a path mapping, a
    workspace package, a package without `exports`, a `browser` field object and a module that
    is not provably an ES module are unknown. Always decided at once, the same in every mode.
  <!-- imports:end -->
  <!-- removed-api:begin -->
  - `Ask::MissingModule` (a **gate**) and `Ask::Renamed(name)` (rule: removed-api), answered
    the same way, never by the type layer: whether the module an import names (its token is the
    module literal, the `ImportedToken`'s `imported` empty) loads nowhere
    (`Resolver::runtime_module`: every installed copy's `exports` names no such subpath and
    holds no pattern or directory mapping that could; the importer's conditions as for
    `runtime_export`), and whether the Solid 2 name the question carries (`Rename`: `isEqual`)
    is proven to link from the token's module. Each (directory, module) is read once.
  <!-- removed-api:end -->
- **Per rule.**
  - `solid/no-accessor-as-prop` (eslint-plugin-solid's id; `solid/uncalled-signal` before):
    any binding of the file set bare as a native element's attribute
    (a parameter, a local holding a custom primitive's or a library's accessor) is reported,
    with the `name()` fix, when its type is proven an accessor; an import whose summary cannot
    decide (a plain function, an unknown value, a package's export, an unresolved or opaque
    module) likewise. An import D8 classifies as `signal` (an accessor or a tuple) is reported
    as before, and gets the `count()` fix when the type proves an accessor. **Scoped to what
    TypeScript accepts** (the principle above): in a file TypeScript checks (a TypeScript
    dialect, `.tsrx` included; JavaScript a checking program holds, the coverage fact (*Host
    facts* below), or under `// @ts-check`; not under `// @ts-nocheck`; a file whose coverage
    the host cannot tell is read as checked),
    an attribute Solid's types declare (a plain name, `aria-*`) is skipped unasked: TypeScript
    rejects an accessor there (TS2322). `data-*` (a hyphenated name TypeScript does not check)
    and the namespaced `attr:`/`bool:` (which Solid's types do not declare) are reported as
    before (since: not at all; removed in Solid 2, they are the compiler's error, and
    TypeScript rejects them for any value). Any other hyphenated name (`stroke-width`, `my-attr`) adds the
    `Ask::AcceptsFunction` gate at its name. A JavaScript file TypeScript does not check keeps
    the facts-only behavior on every value attribute. The file's coverage is an input of its
    parse (`FileChecks::programs`, part of its disk cache key); a configuration change, or an
    import edge that moves it, recomputes the JavaScript files' checks (`Project::rescope_js`)
    and reports them dirty. Not covered, by the principle: a plain-named
    attribute typed `any` (`inlist` in `@solidjs/web` 2.0.4) and a project without JSX types.
  - Before asking, the facts and the summaries answer what they know (*Facts first*, below);
    only the rest is asked.
  - `solid/prefer-for`: asked at the `map` token; reported only where the `.map` is proven an
    array's (with the `<For>` fix). Unknown (no type layer, an untyped receiver) or no:
    silent, since `<For>` over a custom collection whose own `.map` renders the rows renders
    nothing (facts-gaps L2).
  - `solid/reactivity`: a zero-argument call of a `const`, an import or a member of one
    (`value()`, `props.count()`, `const { a } = data()`) is a read made once when the callee
    is proven an accessor: a custom primitive's, a library's, a memo passed as a prop. Every
    callee of a derived value must be (`count() * 2`). Unknown: silent, as before. Still zero
    false positives by construction: only a proven accessor counts.
  - `solid/removed-api`: the import questions above (never the type layer's), `Ask::Checked`
    where the file's coverage is unknown, and `Ask::Rejected` for TS2322 at a removed attribute
    in a file TypeScript may check (`report_where_accepted`).
- **Batched per file, at identifier spans.** One batch for the project (each file's
  `getTypesAtPositions` and `getSymbolsAtPositions` over its tokens; byte offsets converted to
  the API's UTF-16 ones), then one request per distinct alias or parent symbol.
- **Demand-driven.** The oracle (`solid_types::TsrsOracle`) creates its `tsrs_api::Session`
  on the first batch that asks something: a run whose rules ask nothing, or whose answers all
  come from the disk cache, never creates it. The snapshot opens the asked files
  (`openFiles`: each file's nearest `tsconfig`, a monorepo's many projects included, or an
  inferred project) and is updated per batch with the changed files (`fileNotifications`) and
  the editor's unsaved texts (a `fileSystem` layer; ignored unless the files are opened in the
  same update, the gotcha the research found, so they are).
- **Invalidation** (`solid_project::types`, module documentation). A file's answers are kept
  while its text is unchanged (an edit carries the answers of the code it did not touch,
  provisionally, so an editor does not flicker, and asks again), while no file of its
  recorded closure changed its **declaration signature**, and while the environment is
  unchanged. Each answer set records the project files of its transitive import closure (the
  imports lazy resolution deferred are worked out before a file first asks) with their text
  hashes; an edit marks stale exactly the answer sets whose closure holds the edited file, and
  the next batch asks the oracle for the edited file's `.d.ts` before and after the update
  (`getDeclarationEmit`, what `tsc --build` compares): unchanged, the stale answers stand and
  nothing is asked (a body edit); changed, the dependents ask again. Only answers the oracle
  gave in this process can be compared this way (its snapshot held the old text); answers from
  the disk cache are asked again. The environment is a hash of the oracle's identity (tsrs's
  version), every `tsconfig*.json`/`jsconfig.json`/`package.json` and the files their `extends`
  chains reach under any name (`solid_resolve::extended_configs`: a `./base.json`, a workspace
  package's config; tsrs merges their options, so `strict: false` over a strict base is an
  answer's input, issue #56), the lockfile and the project's `.d.ts` files, and the set of
  source paths (a new file can change what an import resolves to); a script's edit (no import,
  no export: global declarations) stales everything. An edit to one of these files is told to
  the oracle (`Project::types_changed`: the program reads the config again) and runs a pass
  even when nothing else asks: the new hash resets every file to the facts, each published
  again with its new answers (`--watch`, the language server).
- **Across processes.** Answers are kept in the disk cache (D10) under (environment, path,
  the text's digest) with the closure as path hashes and one digest of their texts' digests;
  a hit verifies it against the digests the project holds (a file loaded unread included, D10
  *warm runs*), so a warm run reads, resolves and starts nothing. Only a file whose questions
  are asked is read (`Project::text`). Each file's entry also holds its pending cases and the
  uses' tokens, and with `no-accessor-as-prop`'s attribute gates and the file's coverage in
  its key; with the cases whose questions name an import and those tokens: `cache::FORMAT` 6.
- **Outside inputs** (#164). What the programs read that the project does not hold (the
  packages under `node_modules`, the workspace root's included; a `node_modules` directory in
  the sources; a gitignored module) is in no key above, and no lockfile stands in for it (one
  outside the checked directory, gitignored or missing; patch-package, `npm link`, a hand
  edit). The oracle's reply lists every source file of the programs that answered
  (`TypeReply::inputs`); before keeping an answer the project records, per environment, a
  manifest (`solid_project::outside`) of what each input it does not hold was on disk, the
  directories holding it (down from its package's root), and the `node_modules` directory
  beside every directory above an input. TypeScript's API does not tell where resolution
  looked and found nothing, so that directory's state covers every package in it, read or
  not: names, link targets, each package root's listing and `package.json`, scopes alike (an
  untyped package gaining `index.d.ts`, a file beside one read). Each is settled before the
  oracle's session began (by its status-change time: a future modification time does not
  block it). Stamps are never trusted on a file system without a real status-change time
  (FAT, exFAT, FUSE, network shares: `statfs` once per device); there every entry is read. Every answer's key holds the manifest's generation, a
  hash of its entries (a run that records more grows it, the earlier generations' answers
  still taken); a warm run checks each entry once (a stat, a read only when the
  metadata changed: `DiskCache::disk`, with the stamps of `DiskCache::contents`) and takes
  nothing once one differs. On u1 and solid-primitives the warm run is unchanged; a project
  reading ~130 installed declaration files pays about 1 ms; reading them through a whole
  pnpm tree (583 hoisted packages, each covered) about 5 ms, the price of covering lookups the
  API does not name. The membership key's universe
  takes a declaration file's digest the same way (a built tree's 3,000 gitignored `.d.ts`: a
  warm run from 32 ms to 12 ms).
- **Fallback.** A build without the type layer, a session that fails, or a batch that does
  not answer in time (`SOLID_CHECK_TYPES_TIMEOUT_MS`, 120 s by default; the CLI runs the
  batch on a thread and gives it up) gives the fast-facts results and one notice (stderr in the
  CLI, `window/showMessage` in the server), never an error exit.
- **The editor** (`solid-lsp`). The facts' diagnostics are published first, as before; a type
  pass runs on a worker thread 60 ms after the edits pause (one batch in flight; the main
  thread plans it and applies the reply, which drops answers to a text edited since), and
  only the files whose diagnostics the answers change are published again. **Open documents
  first** (below): a batch asks the open documents' questions alone whenever one of them
  waits; the other files' are asked afterwards, in background batches of at most 32 files,
  only when `diagnostics.workspace` publishes them, and otherwise when one is opened.
- **`.tsrx` files** are asked like any file, through their content mapper (*`.tsrx` through
  the content mapper*, below): the program holds the mapper's virtual TSX, each question's
  position is mapped into it, and the store filters each case's outcomes as `FrontEnd::admit`
  filters a diagnostic. Without a `tsconfig` that maps `.tsrx`, their questions answer
  unknown (the fast-facts result, as before).
- **Not ours: generic type-aware TypeScript rules.** tsrs ships `tsrs-lint` (tsrs ≥ 0.23), the
  backend of `oxlint --type-aware` (typescript-eslint's `no-floating-promises` and the rest).
  Run it beside `solid-check` for those; this layer serves only the Solid rules above, and
  none of them is duplicated here.

*tsrs in process.* tsrs's `tsrs_api` and `tsrs_vfs` come from git, pinned to
`v7.1.0-beta.tsrs9` (`982472047384ee68363d543cdfdb4a3b9c407f95`), the release the npm pin
(`packages/tsrx-mapper`) uses; a test holds `solid_types_tsrs::TSRS_VERSION` to the lock. The
client is `ApiClient` (a method name and JSON parameters in, JSON out): `InProcess` calls
`tsrs_api::Session::handle_request`, the handler `tsrs --api` serves, over the bundled
libraries and the real file system; a sidecar (`tsrs --api` over stdio) would be another
`ApiClient`, nothing else would change. No internal checker API is called.

*A workspace of its own.* tsrs uses no oxc crate, so no oxc version conflicts, but it pins
`unicode-id-start = "=1.1.2"`, which oxc 0.161 accepts (`^1`). In one workspace with one
`Cargo.lock`, that pin resolved everything: the lock moved from 1.4.0 to 1.1.2 (older Unicode
identifier tables in oxc's lexer) and `smallvec` from 1.15.2 to 1.16.6, for the compiler, the
napi binding and the harness too, though none of them links tsrs. A feature does not prevent
it: Cargo writes optional dependencies into the lockfile whatever the features. A lint layer
must not change the compiler's dependency resolution, so tsrs lives in a second Cargo
workspace, `tools/types`, with its own lock (seeded from the main one: the shared crates at the
same versions, apart from tsrs's pins):

- `solid_types` (main workspace) holds the oracle and the `ApiClient` boundary and never
  depends on tsrs. A binary links a backend in `main` (`solid_types::link(Backend { identity,
  connect })`); `TsrsOracle::linked(cwd)` is `None` without one, and the rules answer from the
  facts (the fallback below).
- `solid_check_cli` and `solid_lsp` are libraries with a `main` and thin binaries over it; their
  main-workspace binaries link no backend.
- `tools/types/solid_types_tsrs` is the backend (`InProcess`, `TSRS_VERSION`, `link()`), the only
  crate that depends on tsrs; `tools/types/solid_typed` builds `solid-check` and `solid-lsp`
  (`link()`, then the crate's `main`), the builds to use, and runs those crates' test files
  against them with its `types` feature (`cfg(feature = "types")`: the type-layer tests).
  The shared crates come by path from `crates/`.

`cargo tree -i unicode-id-start` resolves 1.4.0 everywhere in the main workspace and 1.1.2
only in `tools/types`; CI's `lockfiles` job fails if the main `Cargo.lock` holds a tsrs crate or
a `unicode-id-start` older than 1.4, and its `types` job runs the types workspace's fmt, clippy
and tests. The compile output did not move either way (`solid-diff`: 0 of 98,208 repository
and 0 of 263,735 corpus outcomes, with the analysis cache on and `--repeat` too, on 1.1.2 and
again back on 1.4.0).

*Rejected alternatives.* A `[patch]` relaxing tsrs's pin means maintaining a fork of tsrs's
manifests at every bump. Keeping tsrs optional in the main workspace does not help (the lock
holds optional dependencies). Pinning the main workspace to 1.1.2 is the problem itself. A
sidecar (`tsrs --api` as a process) would keep one workspace, but costs a process, IPC and a
tsrs install beside the binaries; the `ApiClient` boundary leaves it open.

**Why.** The facts and summaries cannot tell a custom primitive's accessor from any other
function, nor an array's `.map` from anyone's: those rules either stayed silent (missing real
bugs in code built on custom primitives and libraries) or, for `.map`, reported whatever had a
`map` member. TypeScript knows; asking it only where the facts stop keeps the rules exact and
the cost where it is needed.

**Cost** (Apple silicon, 14 cores, release; the machine shared with other agents' builds, load
average 7–38 during these runs; best and median of interleaved rounds).

*Questions asked.* codeimage (1,222 files): 745 questions in 137 files (742 no: class names,
ids, hooks shown whole; 3 unknown; 0 yes). smail (92): 17 in 6 (16 no; 1 yes, the
`GHOST_ROWS.map` that stays reported). The corpus (5,384, no packages installed): 320 in 196
(112 yes, 137 no, 71 unknown). Diagnostics on all three are unchanged, rule by rule and fix by
fix (`docs/real-apps/lint-comparison.md`, "The type layer"): compiling TypeScript cannot hold
an accessor in a `string` attribute, the apps' `.map`s are arrays', and their reads made once
are of Solid's own primitives, which the facts already see. Its value is in the editor (code
being written) and in untyped attributes (`data-*`, `any`).

*`solid-check`, cold (no cache)* | `--no-types` | types (session started)
--- | ---: | ---:
smail | 5.5–6.6 ms, 16 MB | 31 ms, 86 MB
codeimage | 37–40 ms, 42 MB | 217–250 ms, 244 MB
the corpus | 99 ms, 66 MB | 588 ms

*Warm (disk cache)* the session is never created: codeimage's type pass takes 2.0–2.2 ms (745
answers checked against their closures' digests) and the run 22.2–22.7 ms against 18.2–18.4
ms with `--no-types`, with no file read either way (D10's warm runs: all 1,222 unread); smail's 0.2–0.3 ms. The pack grows from 606 KB to 920 KB
(codeimage: 137 answer sets, about 2.3 KB each).

*`solid-lsp` on codeimage* (`tests/measure.rs`, `sections.tsx` opened, no cache; types on
against `"types": false`, interleaved, the range of the medians over 8 rounds):

| | types on | types off |
| --- | ---: | ---: |
| first diagnostics (the facts), from `initialized` | 15.0–16.4 ms | 14.7–15.6 ms |
| type-refined diagnostics, from `initialized` | 409–431 ms (the batch builds codeimage's program) | – |
| keystroke until the next request is answered (median) | 0.35–0.38 ms | 0.35–0.39 ms |
| keystroke, the flush in the server (median) | 0.30–0.32 ms | 0.29–0.31 ms |
| body edit of the 116-importer hub; export added to it | 0.13–0.17; 0.42–0.52 ms | 0.11–0.13; 0.38–0.43 ms |
| an edit's type pass on the worker (median) | 24–25 ms | – |
| from an edit until its type pass is done (60 ms debounce included) | 85–86 ms | – |
| resident memory after the type pass | 245 MB | 39 MB |

Keystrokes do not wait for the type layer: it runs on its own thread after the debounce. What
is left on the hub edits (in the server's update: 65 against 57 µs for the body edit, 335
against 306 µs for the export) is the graph itself: before a file first asks, its closure's
imports deferred by lazy resolution are worked out (3,473 edges against 2,616), so the dirty
walk visits more and an export change reaches its 182 real importers instead of the 126 lazy
resolution had found, the cost D10 recorded for a complete graph (`--eager-packages`). A body
edit of the hub had made 26 files dirty: in the complete graph it is in a 26-file import cycle,
and the walk rechecked a cycle as a unit; now a cycle where no summary changed and nothing
outside changed rechecks only its edited roots (`ModuleGraph::dirty`, also for
`--eager-packages`). That left the dirty walk visiting every reachable importer to order them
before the cutoff stopped at the root; the walk is now lazy (D10, *Dirty set*). On a fresh
clone of codeimage at `bba0b86`, current main measures lower than the table above: the type
layer asks 2 questions where it asked 745, since the facts decide more. Interleaved against
current main on that clone, the same dirty sets: `solid-check --watch --timings` (the repository
root, 12 edits of each kind a run, 3 runs a build, medians), the store's update for a body edit
of the hub 0.14 ms against 0.21 (types on) and 0.14 against 0.20 (`--no-types`), for an export
added (183 files dirty) 0.19 against 0.24 and 0.18 against 0.24. `tests/measure.rs`, from the
change to the answered request (4 rounds), body edit 0.08–0.09 against 0.10–0.11 ms (on and
off), export added 0.13–0.14 against 0.14–0.15 ms.
Three costs on the main thread were measured and removed on the way: `wants_types` scanned every
file's questions on each flush (now a candidate set of the files whose questions, answers or
staleness changed), an edit's staleness walked every file's closure (now a reverse index from
closure members to dependents, checked on use), and carrying answers through an edit compared
the text a byte at a time (now a word at a time): the store's update of `sections.tsx` with
answers went from +9 µs to parity (305.5 against 305.8 µs over 200 edits).

*Build and binary* (clean release builds of both binaries, `CARGO_BUILD_JOBS=4`, macOS arm64):
60 s without the type layer, 89 s with it (+29 s: tsrs's crates); `solid-check` 12.8 → 39.5 MB
and `solid-lsp` 14.3 → 41.1 MB (+27 MB: tsrs's checker, compiler and bundled `lib.*.d.ts`). The
compiler, napi and Vite builds do not build tsrs (they do not depend on `solid_types`); the
workspace's `cargo test` builds it once, for the binaries' default feature.

**Order.** After D10 (the store, its dirty walk and disk cache carry the answers) and D11 (the
front ends; `.tsrx` is the part left).

*Since the TypeScript scope* (`solid/no-accessor-as-prop` skipping the attributes TypeScript
checks; `docs/rules/no-accessor-as-prop.md` has the tables): questions asked fell from 745 to
24 on codeimage, 17 to 6 on smail and 320 to 209 on the corpus, with every diagnostic and fix
unchanged; `accepts-function` is asked nowhere on them. The session still starts cold (the
other rules ask); codeimage's cold run went from 215–224 to 164–171 ms and 232 to 219 MB
(best–median of 6 interleaved rounds, load average 12–17).

*Open documents first* (`solid-lsp`). The first batch used to ask every loaded file (21 files,
two programs on codeimage: the app's and `apps/website`'s), after a debounce the background
load kept pushing back. Now:

- **Which files a batch asks.** `Project::types_wanted` hands the host the files whose
  questions wait and `Project::type_plan_files` plans the ones it picks (`type_plan` is both,
  for `solid-check`). The server asks the open documents alone whenever one of them waits
  (the first time without the debounce); the rest wait in a background set, asked 32 files a
  batch once no open document waits, and only with `diagnostics.workspace`: otherwise a
  closed file's answers are invisible, and it is asked when opened. An open document's
  answers wait at most for one background batch.
- **What the time is.** Building the program is most of the first batch, whatever it asks:
  on codeimage the worker took 80 ms for the open document's one question (the app's
  program) and 105–150 ms for the 21 files' 24 (the website's program too). It cannot be
  cut without changing answers (a smaller root set would drop the `tsconfig`'s global
  declarations). So it is moved earlier, not made smaller: as soon as an open document's facts ask something, the worker opens the session
  and a snapshot with the open documents (`TsrsOracle::open`), and a thread hashes the
  environment (31 ms of walking on the main thread before), while the background load
  completes the store. The first batch is planned once the open documents' closures are
  loaded (*Closures loaded ahead*, below: during the load) and only asks.
- **Closures loaded ahead.** Each answer records its file's import closure, which must be
  whole for the invalidation above. The open documents' facts load only what the facts read
  (relative value imports; lazy resolution defers the rest), so asked as they stood, their
  closures lacked the files the load had not brought in yet (46 of 382 on codeimage): each one
  arriving changed an edge, reset the answers and dropped the reply. So the first batch used
  to wait for the whole load. Now, during the load, a pass that an open document waits for
  first completes the open documents' closures (`solid_lsp`'s `load_open_closures`): the imports
  they deferred are worked out (`Project::resolve_type_closures`, what the plan does anyway),
  the workspace files their imports of every kind name (`Project::closure_unloaded`: type-only
  and dynamic imports too, which the facts' loads skip and a type reads through) are loaded as
  the background load would load them, and again until nothing changes; then the open
  documents alone are asked. The background load skips the files the store holds, so what it
  brings later is none of the closures' members and moves none of their edges: the answers
  stand (asked once), and the recorded closures are the ones the whole store gives (checked
  file by file on codeimage and the corpus: the same members, the same answers). The other
  files wait for the load's end, as before. Two things the load used to hide: the
  environment's hash is no longer waited for on the main thread (a pass that finds it still
  computing runs again 2 ms later; its walk is now parallel), and a script's first load (a
  file with no import or export, whose declarations are global) no longer stales every answer
  (`TypeState::first_loads`): the oracle read it from the disk already, and a file a host adds
  while running changes the environment's set of paths instead. On the corpus, 23 scripts
  (`public/*.js`, `commitlint.config.js`) arriving after the open document's answers made it
  ask again in full (their declarations cannot be compared: no project holds them).
- **First loads are not edits.** A file's first load into the store (the background load,
  an open document's imports) is no longer sent to the oracle as changed: it reads the same
  disk (an open document is an overlay). Sent, the 1,175 paths of the load made the next
  batch re-check most of the program (68 ms against 4–5 ms). A watched change on disk still
  is (`Project::types_changed`), whether the store held the file or not.
- **The cutoff and deferred files.** The oracle compares an edited file's declarations
  across the update that carries its change; a file whose answers that edit made stale but
  that the batch leaves out (a closed importer of the edited open document) is asked after
  that update, where nothing can compare them: it asks again in full
  (`Project::unanchor_deferred`). In full, codeimage's two importers of the edited file cost
  0.5–0.7 ms; comparing the declaration emits made the edit's pass 22 ms instead of 5.

Measured on codeimage (`sections.tsx` opened, no cache, the build before against this one,
6 interleaved rounds, medians; the solid-lsp README has the table): type-refined diagnostics
117 ms from `initialized` against 254 (with `diagnostics.workspace`: 115 against 249, every
file's answers 156 against 249); the final diagnostics, with and without
`diagnostics.workspace`, and every one of the 24 answers identical; keystrokes and hub edits
unchanged (0.34 ms); an edit's type pass 4.8 ms on the worker against 22.7 (the closed
importers are no longer asked without `diagnostics.workspace`); RSS after the first pass
178 MB against 218 (the website's program is not built). The background load ends later
(95 ms from `initialized` against 54): tsrs builds the program at the same time, on the same
cores.

*Facts first.* A question is asked only where the compiler's facts and the summaries cannot
answer it. The facts layer holds what the rules used to match by syntax, computed once per run
and shared by `solid_check` and `solid_project`: `solid_semantic::imports` (the value imports
by symbol) and `solid_semantic::origins` (`Origins::find`: Solid's primitives, arrays,
functions and classes of their own type, values that are no function, each for a binding
never written; `Origins::is_array`, `Origins::accessor`, `reads_arguments`), and which
functions the rules look at and where they report: `solid_semantic::components` (the
component-shaped functions) and `solid_semantic::server::ServerOnly` (server-only code).
Settled before asking:

- `prefer-for`: a receiver `Origins::is_array` proves (a literal, `Array.from`/`of`,
  `Object.keys`/`values`/`entries`, array methods of an array, a binding holding one, an
  array-typed assertion or `as const`) is reported unasked, which is what a yes gives.
- `reactivity`: a callee that `Origins::accessor` knows is none (anything imported from
  Solid's modules, a function, class or value of its own type) is not a read, which is what a
  no gives. An imported callee carries its import (`solid_check::types::ImportedToken`), and
  the project host settles its question with the summaries (`solid_project::rules::
  settle_imported`, beside the cross-module rules and recomputed with them): an export D8
  marks `plain` answers no. `Pending::settle` keeps only the open questions; it gives every
  outcome resolving the whole case would (a test runs every combination).
- `no-accessor-as-prop`: a local binding known to be no accessor asks nothing; its accessors
  from Solid's primitives come from the same origins (its own by-name walk is gone); an import
  whose summary is a `plain` function asks nothing.

Measured (`docs/real-apps/lint-comparison.md`, "Facts first"), with every diagnostic and fix
the same, with types and without: questions 24 → 3 on codeimage, 6 → 0 on smail (the cold run
no longer starts tsrs: 43 → 15 ms, 89 → 17 MB), 209 → 55 on the corpus (598 → 389 ms, 314 →
232 MB; its warm run asks 13 → 0 and starts nothing: 211 → 128 ms, 139 → 66 MB). The questions
left are what no fact settles (a parameter, `import.meta.env`, a call's result, props), so
codeimage still starts tsrs cold, for 3. The facts cost nothing measurable (`--no-types`, CPU
on one thread: codeimage +0.9 ms of 104, the corpus −3 ms of 440, paired medians). The open-document numbers above
predate this: `sections.tsx`, the document they open, now asks nothing (its one question,
`useI18n`, is settled by the workspace package's summary).

*Closures loaded ahead, measured* (Apple silicon, release, the build before against this one,
6 interleaved rounds, the best and the median, no cache, load average about 40: other agents'
builds). The corpus as one workspace (5,392 files, its 8 repositories under one root, no
packages installed), whose background load (270–325 ms from `initialized`) takes longer than
the open document's program:

| | before | closures ahead |
| --- | ---: | ---: |
| ark-solid `date-picker/tests/basic.tsx` (7 questions): type-refined diagnostics, from `initialized` | 266–329 ms | 159–198 ms |
| tanstack `kitchen-sink/src/main.tsx` (2): type-refined diagnostics | 245–254 ms | 138–145 ms |
| background load done (ark; tanstack) | 263–325; 243–252 ms | 272–286; 252–257 ms |
| RSS after the load (ark; tanstack) | 142–144; 100–102 MB | 142–143; 99–102 MB |
| keystroke until answered (ark; tanstack) | 0.08–0.15; 0.33–0.35 ms | 0.08–0.11; 0.33–0.36 ms |
| an edit's type pass on the worker (ark; tanstack) | 2.8–3.4; 1.2 ms | 2.7–3.1; 1.1–1.3 ms |

Codeimage, `sections.tsx` (1 question, `useI18n`; this checkout has no packages installed, so
the summary that settles it elsewhere is missing): type-refined diagnostics 76–79 against
79–82 ms (its load already ended before tsrs built the program), the load done 79–83 against
73–76 ms, keystrokes (0.35; flush 0.30 ms), an edit's pass (2.9 against 2.7–2.9 ms) and memory
(104 MB) the same. The open document is asked once in every run (one file, its questions
once), and its recorded closure (210 files on codeimage; 72 and 4 on the corpus) is the one
the whole store gives. Loading the closures is main-thread work the background load did
later anyway (the same files, not loaded twice): 15–18 ms on ark-solid's document, under 0.1
ms on tanstack's, 49 ms on codeimage's (333 files, during its load). `solid-check`'s output on
codeimage and the corpus is byte for byte the same.

*`.tsrx` through the content mapper.* tsrs's API session takes a content-mapper spawner
(`SessionOptions::content_mapper_spawner`, with `run_external_code`), the seam its own tests
use to serve mappers in process over `tsrs_ipc::pipe()`. The backend
(`solid_types_tsrs::InProcess`) sets one: a `tsconfig` whose `contentMappers` names
`@yumemi-thomas/solid-toolchain-tsrx-mapper` (the setup that type-checks `.tsrx` with tsrs,
`packages/tsrx-mapper`) gets this build's `solid_tsrx_mapper::TsrxMapper`, served on a thread
by `ts_content_mapper::serve`; tsrs resolves the package (its `package.json` name identifies
it) but its binary never starts, and any other mapper is refused (the type layer runs no
external code). So the program holds each `.tsrx` file as the mapper's virtual TSX, and the
API's positions are offsets in that text: the oracle maps each question's `.tsrx` span into it
through the mapper's own verbatim runs (`solid_tsrx_mapper::virtual_starts`, over the same
`transform_tsrx` the mapper serves, so the texts agree whatever package version is installed),
and a token no run copies whole (generated code, an atom's) is not asked: unknown. The store
keeps a `.tsrx` file's cases pending with each outcome filtered as `FrontEnd::admit` filters a
diagnostic (generated spans, fixes on authored text that reload as TSRX, TSRX's spelling), and
a diagnostic its copies repeat is kept once when the cases are resolved. A file no project
holds (no `contentMappers`) made tsrs refuse the whole snapshot; the oracle now leaves it out
and opens the rest (its questions unknown, until the process restarts). Tested with the real
tsrs: a `.tsrx` component with a custom primitive's accessor set bare and a `.map` on a custom
collection gets the `.tsx` equivalent's results (the accessor proven, the collection's `.map`
no longer reported), and keeps them through an unsaved edit; unmapped, it keeps the facts'
results; and in `solid-lsp` end to end. The binaries grow by 0.4 MB (the mapper).

*Left.* A sidecar `ApiClient` if a host ever wants tsrs out of process (memory: tsrs's program
is most of the 245 MB); loading the open documents' closures in steps rather than in one turn
of the main loop (49 ms on codeimage, the same work the background load did later).

*Host facts: TypeScript coverage and render configuration.* Two facts every rule reads
(`solid_semantic::host`), carried to the checks as `AnalysisOptions::host` and read by no fact
or plan (a compile's analysis cache keys on `AnalysisOptions::facts_key`, so the DOM and SSR
compiles of a module still share an entry).

- **`TypeScope`: `Checked`, `Unchecked`, `Unknown`.** The file's last leading pragma as
  TypeScript 7 reads it, then its dialect, then, for JavaScript with no pragma, what the host
  knows of the TypeScript programs that hold it (`Host::programs`). A rule that leaves checked
  files to TypeScript reads `Unknown` as checked (`TypeScope::may_be_checked`): it reports
  only what TypeScript would not, whatever the answer. `Unchecked` is a proof, so it is
  answered only where no program can check the file. A leading comment that is, as a whole, a
  directive line naming `@ts-check`/`@ts-nocheck` not spelled canonically (`// @ts-nocheck2`,
  `//\u{a0}@ts-check`: `solid_semantic::pragmas::ambiguous`) may be read by TypeScript 6 and
  not 7, or the reverse, so whether TypeScript checks the file is unknowable: every rule
  declaring `Needs::COVERAGE` is silent there (`solid_check::run_typed`, `no-accessor-as-prop`
  alike), neither reporting nor asking the host, and no fix resting on narrowing or a type
  answer is offered. Prose that mentions a pragma is no directive line and never changes the
  coverage. The host's answer comes from
  `Resolver::js_programs` (`solid_resolve::programs`): every JSON-ish file of the workspace
  `tsc -p` may open (any `*.json`/`*.jsonc`/`*.json5`, any `tsconfig*`/`jsconfig*` file) (`NodeResolver::set_workspace`: `solid-check`'s root, the language server's
  folders, the Vite workspace root through the compiler's `setConfigRoots`), searched from the
  repository or package-manager workspace that holds it (a monorepo sibling's config may include
  the root's files), hidden directories included, of the searched roots' ancestors, and the
  projects they reference, less the bases others only `extends` (never a `tsconfig.json` or
  `jsconfig.json`: `tsc -p <dir>` opens it). `include`/`exclude` compare without case on macOS
  and Windows, as TypeScript does there. A program with an effective `checkJs`
  (`allowJs ?? checkJs`) that includes the file: checked (one index lookup per ancestor
  directory, whatever the programs). No such program, every config read, and no base checking
  JavaScript: unchecked; a config that fails to load (a missing `extends`, a cycle, a package's
  `"tsconfig"` field) or a base that checks JavaScript leaves it unknown instead. Otherwise only
  an import from a checking program's files can bring the file in (`JsPrograms::Imported`): the
  project host, which holds the workspace's import graph, proves it checked when the programs'
  imports reach it (`Project::reach_programs`: one forward walk from the program roots and one
  backward walk from the files left waiting, linear in the graph, once per change that can move
  a file); a file it does not reach is unknown, never unchecked, since an import the graph does
  not hold may bring it in (an unloaded `.mts`/`.mjs`/`.d.ts` importer, a JSDoc `@import`,
  `require`, `/// <reference>`, a deferred `paths` alias or workspace package, a hidden or
  ignored importer). A host without the graph (the Vite plugin's per-module `checkJs`, the dev
  project) answers unknown. A checking program whose `include` reaches outside the workspace, or
  no workspace given (`--no-resolve`, a bare compile): unknown.
  Invalidation: a config edit, or one of a file a config extends under another name
  (`Resolver::reads_config`: `--watch` and the language server, which watches every name the
  search reads (`**/*.{json,jsonc,json5}`, `**/{tsconfig,jsconfig}*`), its markers and the
  lockfiles, pass it as a config's), drops the programs and rescopes the JavaScript files; a config created
  or removed (`Project::resolve_all`) walks the configs again. An edit rescopes only when it can
  move a file (`Project::moves_programs`: an import from a reached file or a program root
  removed, or one added towards a file that leads to a waiting one; a package's file is no
  program's), so an ordinary import edit costs O(its edges).
  Cost: asked only when a rule needs it (`Host::ask_programs`: a finding in JavaScript with no
  pragma, `no-unused-signal`'s TS6133 case included, or a `no-accessor-as-prop` use; the rules
  read such a file as unchecked until then and
  ask before reporting), so a load whose rules ask nothing reads no config; then once per
  workspace, by the thread that asks (from `solid-check`'s walk's list; another JavaScript file
  asked meanwhile is answered `Pending`, processed as unknown, and asked again when the load
  propagates). A file records the answer its results read (none when no rule asked), which a
  config change compares and the disk cache entry keeps. A program root's answer and each
  file's are kept per path until a config changes. Cache directories (a signed `CACHEDIR.TAG`:
  Cargo's `target`, the compiler corpus's fetched sources) the ignore rules leave out, a link
  to one included, are outside the search, and a file in one is never unchecked. The proof
  fails closed (review fixes round 5): a file it cannot read with certainty (not UTF-8,
  duplicate keys, not clean JSONC, unreadable, an unreadable directory) counts as checking;
  `tsconfig*`/`jsconfig*` files of any extension, `*.jsonc`/`*.json5`, and the paths
  `package.json` scripts pass to `tsc -p`/`-b` are read; a package base resolves from its real
  path (pnpm); `extends` backslashes read as slashes. Review fixes round 6: a file with any
  backslash is parsed (an escape JSON lacks, which TypeScript 7 decodes in a key, fails the
  strict parse: uncertain); a command line's `-checkJs` (one dash or two) in any string
  value, `--p`/`-project`/`-b` with any number of dashes, a path with an escape (uncertain)
  and an existing response file (`tsc @args`: uncertain) are read; an `extends` package that
  is not installed makes the search incomplete (no host hears `node_modules` events); for a
  live host each `extends` package lookup and the package's files and directories are compared
  (`Programs::fresh`: a pnpm link retargeted), lockfiles are inputs, and the language server
  observes nothing when its client registers no file watcher. Round 7 (performance): that
  comparison runs at most once per 250 ms refresh window (`REFRESH_WINDOW`; within it a question
  gets the last comparison's answer, and an edit there, which sends no event, is seen by the
  first question after the window; a result reported within the window stays displayed until
  that file's next update), off the host's thread while it asks (a keeper compares
  every half window and stops 10 s after the last question; `--watch` begins one at a batch's
  first event and its update waits for it, unless it began longer than the window before the
  update (a batch skipped earlier, or one whose events kept coming): then the update compares
  again), and an ancestor directory is listed only when its times moved (modification and, on Unix, status-change time, trusted once 3 s old). A
  watching build (`vite build --watch`) observes nothing: Rollup reports no config's edit, so
  what needs observing is unknown there. Option names are read in any ASCII case although
  TypeScript 7.0.2 rejects `"CheckJs"` (TS5025) and ignores `"CompilerOptions"`: such a file
  counts as naming the option, so its answer is unknown where it could have been unchecked,
  never wrong. Known limits, both answering unchecked where `tsc` checks: a non-config-named
  JSON file reached first by the walk and then by a script or another such file is not marked
  reached, so a missing package only it extends does not make the search incomplete (T1); a
  script that changes directory before `tsc` (`cd sub && tsc -p ts.cfg`, `pnpm --dir sub exec
  tsc`) has its non-JSON `-p` or response-file path read from the package's directory (T2).
  A live host decides again on any event
  that can change the answer (`Programs::changed_by`: a directory moved in or out, a cache
  tag), and not on a JSON write that says nothing (a build's `.next/**/*.json`). Each answer
  was recorded against `typescript@7.0.2` (`solid_resolve`'s `tests/coverage.rs` and
  `tests/coverage_fail_closed.rs`; `tests/coverage_cost.rs` for 4,000 checking programs and a
  4,000-way shared barrel; `tests/coverage_live_hosts.rs` for round 6). Not answered under
  `noCheck`: a workspace where a config of the programs sets it claims no file checked
  (`Programs::no_check`). Not read: configs with other names passed to `tsc -p`
  outside a `package.json` script (a shell script), configs outside the searched roots no file
  reaches. With the type layer, a rule asks the rest of the two coverage questions (facts T steps 2
  and 3; next item).
- **Coverage through the type layer.** Two questions, through `CheckCx` (a rule declaring
  `Needs::TYPES`):
  - `Ask::Checked` (`CheckCx::checked_question`, `CheckCx::report_unless_checked`): does a
    TypeScript program of the workspace check the file. Asked only where the file (pragma,
    dialect) and the host's coverage leave `TypeScope::Unknown`. The resolver's universe
    (`Resolver::program_configs`, `solid_resolve` `programs::discover` with `everything`) is
    every JSON file the search reads whose `extends` chain may set `checkJs`, whatever its name,
    with the coverage's own completeness, plus certainty (every file read with certainty, no
    command line's `-checkJs`, no chain deeper than `MAX_DEPTH`); read only when a batch holds
    the question, kept, dropped and refreshed (live hosts' stamps, events) as the coverage's
    programs are. The batch carries it (`TypeBatch::programs`); the oracle opens those configs
    as projects (`openProjects`, sent again each such batch: tsrs rebuilds an opened project's
    program only when asked for) and reads each project's parsed options, root files and
    references from the snapshot. **Yes**: the file's default project or a listed one holds it
    (`getSourceFileMetadata`; not an external library), with `checkJs` for JavaScript, no
    `noCheck`, no config error (TS18003 aside), not dirty, not a base (a config only extended,
    which TypeScript builds only when named on a command line), and as its own file (a root,
    when the project has references). **No**: JavaScript none of them holds, every listed config
    opened, the universe complete, the file under no skipped cache and not under
    `node_modules`. Unknown otherwise; without a workspace (`--no-resolve`), only yes or
    unknown. The program's own semantics decide, so a config tsc reads differently than the
    coverage's search does (`checkJs: false` over a package base's `true`, an option in the
    wrong case) is answered as tsc answers.
  - Coverage as the premise of a typed answer (#171): a report or fix granted on what the
    declared types say of a value needs those types to be TypeScript's check of what runs:
    `prefer-for` on `Ask::ArrayMap` (or an array-typed assertion) reports, and never fixes,
    and only with `Ask::Checked` asked with it (yes: a project holds the module and checks it,
    no `noCheck`, `checkJs` for JavaScript; never asked under `// @ts-nocheck` or a pragma
    TypeScript 6 and 7 read apart, `pragmas::ambiguous`): a value declared `string[]` may come
    through a local function, a cast, an ambient declaration, `JSON.parse` or an unchecked
    caller, so its `<For>` fix rests on the facts alone (`Origins::dense_array`: a dense array
    made where it is written). Left alone on purpose, since no answer of theirs grants a fix
    that changes behavior: `Ask::Accessor` (`reactivity` reports a
    read once, no fix), `Ask::Any` (`event-handlers`: whether TypeScript checks a spread
    element's attributes, a coverage question itself), `Ask::Rejected` (what TypeScript reports:
    an unchecked file reports nothing, answered no by design), and the host's link and build
    questions (never the type layer's).
  - `Ask::Rejected(Codes)` (`Question::rejected`; two forms on `CheckCx`, chosen by what the
    rule proved: the non-gate `report_unless_rejected` reports on no and unknown, for a value
    form proven accepted; the gate `report_where_accepted` reports only on no, unasked in a file
    known unchecked, so never where `tsc` may report the same span without a type layer): does
    TypeScript report one of up to eight codes on the span. One `getSemanticDiagnostics` per file
    whatever its questions, in its default project; yes when a diagnostic of a code starts in
    the span (at its start, for an empty one), no when the file's diagnostics came back without
    one (a file TypeScript does not check reports none; `@ts-ignore`/`@ts-expect-error` remove
    theirs), unknown with no type layer, no default project or a failed request. Only the
    semantic diagnostics' top-level codes: never a parse error, an options or global diagnostic,
    or a chained message's code. `no-invalid-server-capture`'s TS2683 (`this`) and TS2304
    (`arguments`) asks are this question (they were `Ask::ThisAccepted`/`ArgumentsAccepted`), and
    so is `style-prop`'s, in the gate form: TS2353 and TS2561 at a style object's property (a
    computed key's `[`), held to `typescript@7.0.2` by `solid_types_tsrs`'s `tests/style_prop.rs`,
    and `no-restated-default-options`', in the non-gate form (the forms it reports are ones
    TypeScript accepts): TS2322, TS2353 and TS2769 at the prop or property (TypeScript
    elaborates an overload failure elsewhere on a `<For>` onto `keyed`), held by
    `tests/no_restated_default_options.rs`. `no-innerhtml` asks it for TS2322 anywhere in the
    attribute (at the name, or at the value for some types: `() => string`), as its gate
    (`report_where_accepted`) or, for a string written in place, its non-gate form; held by
    `tests/no_innerhtml.rs`, whose rows also hold that it asks no type of the value.
  - **Which programs judge a file (#103).** `Ask::Rejected` reads the file's default project
    and every other program holding it that the workspace's builds type-check
    (`ProgramConfigs::run`): what the `package.json` scripts' compilers run, read as a shell
    splits them (`solid_resolve`'s `scripts`: `&&`, `||`, `;`, `|` and redirections end a
    command, so `tsc -b && echo ok` builds `.` alone; double quotes are read; `pnpm run
    "/^dev:.*/"` runs nothing itself), `tsc -p X`, `tsc -b` with every word that is no option
    (`tsc -b --verbose X` builds `X`) and every config their references reach, a plain
    `tsc`'s nearest `tsconfig.json` upward, and a quoted command line run as it is (`sh -c
    "tsc -p X"`, `concurrently "tsc -p X" vite`). A program no build runs (codeimage's
    catch-all root `tsconfig.json`, with no `include` and no `jsx`) holds the file but cannot
    veto it. The run set is trusted only when every compiler invocation was resolved to an
    existing config in a known directory: a misread run takes a judge away and turns a
    rejected file into a wrong "accepted", so any doubt widens the set back to every program,
    never narrows it. Every program judges, as before, when no script runs a compiler; when
    one runs it after a `cd`, under an option that moves it (`--dir`, `--filter`, `-r`,
    `--cwd`, `--prefix`, `--workspace`) or behind any word that is not a runner known to run
    it as it is (`yarn workspace web tsc`, `lerna exec`, `nx exec`, `yarn workspaces
    foreach`); when a config it names does not exist from the `package.json`'s directory
    (it ran elsewhere, or `cmd.exe` read `x.json^`); for a path that may expand, a response
    or source file, a compiler inside a quoted word not read as a command line (`echo
    "tsc"`, `tsc-watch --onSuccess "tsc -p X"`); and for a task runner's file such as nx's
    `project.json` naming a compiler. A program is opened only from a file: a JSON file
    naming `compilerOptions` only through an escape elsewhere (smail's `package.json`) is
    none. Blind spots: CI files, Makefiles, a compiler typed by hand, which run what the
    scripts do not show (a strict config only CI checks can still look accepted).
  - **Invalidation.** `Ask::Rejected` answers live with the file's other answers (closure,
    signatures, environment). An `Ask::Checked` answer also depends on every import edge into
    the file and on the universe: in a process, every file's membership answers become
    provisional (shown until asked again) on any edit that changes an import specifier or a
    resolution (`ModuleGraph::specifier_edits`, the change's edges), on an edited text, before
    or after, holding a reference the graph does not record (`require`, `@import`, `import(`,
    `<reference`), and on any config event (`rescope_js`); a reply planned before one of those
    is provisional too. On disk, their key (and an `Ask::Rejected` one's) adds the universe's
    digest and every project file's path and text. The digest holds every file the search read,
    and every other file under the searched roots outside `node_modules`, `.git` and the cache
    directories (#158): its path, and a declaration file's bytes, so a module the host does not
    load (a `.mjs`, a gitignored importer) appearing or disappearing asks again. A module's edit
    is not keyed: an answer read through a program holding one the host does not track, or a
    file outside the searched roots or in a cache directory, is never kept
    (`TypeReply::volatile`). None is kept when a program may take files the walk does not list
    (`ProgramConfigs::listed`: a config outside the search, a path option naming a directory
    outside it or in a cache, a symbolic link out of it, an unreadable directory), nor by a live
    host, whose walk is read once while such modules come and go unheard. A plan with no
    request keeps the changed
    paths for the next one (a host never sends an empty batch, so the oracle would have read
    them stale).
  - **One computation per file per run** (the rsvelte rule, `docs/research/rx-tooling-
    architecture.md` §1.2): the answers live in the file's one answer slot (`FileTypes::answers`,
    by question), which every rule's case reads; no rule derives them. The oracle keeps each
    file's diagnostics index (by configured project), each file's membership answer and the
    batch's membership index while nothing they depend on changes (no changed path, no editor
    text, the same universe), so a run asks TypeScript at most once per file whatever its
    batches; any change drops them, so they are invisible to the answers. Validated against
    `typescript@7.0.2` on the value forms of sol-facts-pr28's ledger with Solid 2.0.4's own
    types (`solid_types_tsrs` `tests/ledger.rs`, 51 rows, both forms).
  - **Cost.** Nothing unless a rule asks: the universe's walk and the opened projects only for a
    batch holding `Ask::Checked`; one semantic-diagnostics request per file that holds an
    `Ask::Rejected`. `cache::FORMAT` 9 (the questions' spellings, the key's membership part).
- **`RenderConfig`.** What the project builds, each field `Known(..)` or `Unknown`: the output
  mode (`dom`, `ssr`, `universal`, `dynamic` with its DOM tags), hydration, whether a server
  render exists, the server runtime, the server-function directive (`None`: no pass runs on the
  module), the bundler's aliases, development or production. A compile fills its own mode,
  hydration, `dev` and directive (`TransformOptions::render_config`) over what the host knows
  beyond it (the compiler's `render` option: the Vite plugin's `ssr`/`start`, `ssr.target`,
  string `resolve.alias`; another plugin's `resolveId` hook goes as `Alias::OpaqueSolidAsk`,
  read as keeping Solid's packages in place in the one check run; the diagnostics of the
  rules whose outcome rests on that (`solid_check::identity_rules`: those that read the host or
  a fact built on it) are kept apart, so no pass stage or emit fails on their errors, and the
  compile says whether there are any (`Output::identity_read`); only for such a module does
  the plugin ask Vite's own resolver, from that module's full id (query included) in its
  environment with the hook in place, whether Solid's imports and Solid's own imports
  transitively reach Solid 2's installed packages, and compiles it again with `Alias::Opaque`
  when they do not; never under Vitest, whose `vi.mock` replaces modules after resolution:
  `packages/vite-plugin/src/solid-identity.ts`, #86); `solid-check` and the language server read `solid-check.json`'s
  `render` section and `serverDirective`. A rule whose premise is a field reports only when it
  is known: `no-react-specific-props` needs the output mode (a DOM or SSR write), and
  `no-invalid-server-capture` a known directive. Part of `Checks`, so part of the disk cache
  key and of `Project::set_checks`.

### Suggested sequence

`D9` (done) → `D1` + `D2` (done) → `D3` (done, off by default) → `D5` (done) → `D4` (done) → `D6` (done) → `D8` (done for project files);
`D7` (done: the table, and TSRX's lexer with D11; the consumers when formatting or autofix work starts);
`D10` (core done: the graph, the store of summaries, analyses and diagnostics with the cutoff, the
first cross-module rule, `solid-check`, `solid-lsp`, module resolution, the lazy cold start and
the disk cache; the dev server next);
`D11` (done: the `.tsrx` origin and token tables, `solid_frontend::load` and the filters; the
store, the rules, summaries, `solid-check` and `solid-lsp` on it; fixes in TSRX's spelling and
the LSP's per-version hover syntax after it);
`D12` (done for the existing rules: type questions answered by tsrs's API in process, on
demand, cached and invalidated by declaration signature; `.tsrx` through its content mapper,
served in process).

---

## 3. The toolchain around the compiler

### 3.1 The Vite plugin (`packages/vite-plugin/`)

A fork of `@solidjs/vite-plugin` 3.0.1, imported with its history
(`@yumemi-thomas/solid-toolchain-vite-plugin`, private). What changed, the behavior
differences and the benchmark: [`packages/vite-plugin/README.md`](packages/vite-plugin/README.md).

- **Reuse before rewrite (done).** Upstream's options, `solid-refresh` integration, SSR
  detection, `sourceNames`, start mode and server functions are kept as they are, and its unit,
  example-app and Playwright suites pass unchanged, so a project switches by aliasing one
  package name. Differences are documented, not accidental.
- **One napi call per JSX module (done).** `transformAsync(code, { ..., passes: { sourceNames,
  lazy, refresh } })`: naming, lazy, refresh and the JSX transform on one parse and one print,
  with one source map against the source (`passes.sourceNames` was added for this). The chain
  remains only where `passes` cannot apply: TSRX and other front ends, `compiler: "babel"`, the
  `babel` option. The compiler's `transformAsync` runs on the libuv thread pool, so the
  bundler's concurrent transforms compile in parallel.
- **Hook filters (done).** The main transform filters on JSX ids; plain scripts reach
  JavaScript only when their code mentions `solid-js`/`@solidjs/signals`, or, in server
  environments, when they are app scripts that need the `$$moduleUrl` export. Upstream already
  filtered its virtual-module `resolveId`/`load` hooks.
- **Measured** (benchmark app, 527 modules, best of 5, against the official plugin on
  `@solidjs/compiler`): client build −27%, SSR build −31%, client dev transform −33%, SSR dev
  transform −19%.
- **A thin JS plugin.** The plugin holds options, resolves the dev/SSR/HMR context and calls
  the native binding; what JavaScript still does per module (asset-URL and CSS-module rewrites
  ahead of the compiler, `lazy()` URL resolution through Vite's resolver) needs Vite's context.
- **Later:** a native combined pass for scripts that need both naming and `lazy()` (two calls
  today, rare); with D3 (`SOLID_COMPILER_CACHE=1`), the client and SSR builds of one file share
  analysis in an app build (measured within noise of wall time, so off by default).
- **Lint rules (D6), done:** the plugin's `checks` option passes `transform`'s `checks` to the
  module's one `transformAsync`, so the rules run on the compile's own analysis; warnings reach
  `this.warn` with their position and code frame, once per file version across environments,
  and `"error"` fails the transform. On a real app (codeimage, 229 modules) the build's wall
  time is unchanged and the rules cost 1.5 ms of compile work (the plugin README).
- **The project store (D10), done:** with the cross-module rule (`checks`) or `hmrFacts`, the
  dev server keeps the compiler's `DevProject`, each module recorded from its own compile,
  over Vite's resolution; dependency edits recheck their importers (D10, *Third consumer*).

### 3.2 Staying in sync with upstream Solid

- **Conformance suite.** `conformance/solid/` vendors Solid's compiler fixtures
  (`packages/babel-plugin/test/__*_fixtures__`) and the JSX/TSX sources of Solid's runtime tests
  and examples, at a recorded upstream commit (`conformance/solid/UPSTREAM`).
  `scripts/sync-conformance.mjs` re-copies them from a Solid checkout or from GitHub
  (`--github`, default ref: the latest `@solidjs/compiler` release); the vitest fixture suites and
  `solid-diff` then show every difference. New upstream fixtures join automatically.
- **Scheduled diff against the official compiler** (built: `docs/upstream-sync.md`).
  `.github/workflows/upstream-sync.yml` (weekly and manual) installs the latest
  `@solidjs/compiler` from npm and runs `solid-diff --official <dir> --compare`: every task on
  every in-repo and corpus input, on both compilers, compared in canonical form. The official
  compiler is a `solid_diff` backend (`crates/solid_diff/src/official.rs`): Node workers that
  load the package's napi binding and answer the harness's calls, so `--record`, `--against` and
  `--dump` also run on it. Differences named in `crates/solid_diff/official-allowlist.tsv` (with
  their reason) are intended; the rest is new divergence, and the workflow opens or updates the
  "Upstream sync report" issue with it and with the inputs the latest release changed. Each
  reported file/task is either an upstream fix to port, an intended difference to list, or a
  regression here. Recorded against 2.0.3: 0 new of 361,969 outcomes (40,477 intended: 28,314
  of them oxc 0.160 source-map changes).
- **Porting fixes.** An upstream fix is ported as its own commit with its fixture; the
  snapshot/ledger change rides in that commit, nothing else.

- **Behaviour, not just bytes** (built: `crates/solid_equiv/README.md`). `solid-diff` says
  whether two outputs are the same text; `solid-equiv` says whether they do the same thing. Two
  sides (this compiler, the official one through `solid_diff`'s Node backend, outputs a `--save`
  run kept, each with option overrides) compile every input in `dom`, `ssr` and their hydratable
  modes; Node workers execute both against the pinned `solid-js`/`@solidjs/web` 2.0.4 production
  builds in jsdom, a fresh runtime instance, document, virtual timers and seeded `Math`/`Date`
  per run, and compare:
  - **client**: the DOM after mount and after each update step (a write of the `tick` signal
    every stub reads, a click on every element, another write);
  - **SSR**: the HTML (as bytes and as the tree it parses to) and the cleanup order at
    disposal;
  - **hydration**: each side's client on its own HTML and on the other side's, with how many
    server elements it reused, its errors and warnings, then the client steps;
  - **order**: component bodies, the effect phase of user effects and its cleanups,
    `onCleanup`, ref callbacks, calls of stubs with their `this`;
  - **runtime specs**: Solid's own `packages/web/test` specs run under a `vitest` shim, their
    `expect()` values and results.

  Roots are a module's exported components and JSX values (every JSX binding in a module without
  exports), rendered with stub props; free names and imports outside the input set are stubs
  (named by access path, reactive, calls logged), and free names come from the sources so an
  undeclared generated reference fails as it would in an app. Validated three ways: A/A is equal
  on the conformance set, the probes and the corpus; hand-written pairs port the solid-optimizer
  experiment's repros (`this` receiver, effect order, SSR cleanup order, a client/server fold
  divergence that breaks hydration) and must differ exactly where `expect.tsv` says; and against
  the official 2.0.3 compiler every behaviour difference falls on an input with an allowlisted
  code difference, each matching its reason (the per-reason table, and what came of the first
  run's findings, are in the README: one compiler fix, one harness fix, the allowlist's reasons
  made precise). CI's `solid-equiv` job runs the pairs, A/A, and ours against official 2.0.3 with an
  exact list of the known differences (`crates/solid_equiv/official-expected.tsv`); the corpus is
  a manual job.

### 3.3 Binaries

- **Built, not published.** `.github/workflows/binaries.yml` builds the napi binding for every
  target in `packages/compiler/package.json` (Linux x64/arm64 gnu on the napi-rs cross toolchain,
  glibc 2.17; macOS x64/arm64; Windows x64; `wasm32-wasip1-threads`), runs the vitest suites on
  the Linux x64, macOS arm64 and WASI artifacts, and packs installable tarballs (README.md,
  "Binaries").
- **Publishing, if it is ever enabled: WASI first.** One `wasm32-wasip1-threads` package covers
  every platform; measure it against native on the Vite benchmark before deciding it is enough,
  then add the native packages with WASI as the fallback (the loader in `index.js` already
  prefers native and falls back to WASI).
- Nothing is published from this repository today; every `package.json` is `"private": true`.
- `solid-check` (`crates/solid_check_cli`, D10) is a workspace binary (`cargo build --release
  -p solid_check_cli`), not packaged; an npm package would follow the mapper's (a platform
  binary per target). The same holds for `solid-lsp` (`crates/solid_lsp`), which the
  `packages/vscode-solid` extension starts from `solid.server.path` or this repository's build.

### 3.4 Boundary with ReactiveScript

- ReactiveScript calls two Rust entry points: `compile_program(allocator, program, source,
  &CompileOptions)` (an oxc `Program` in, JS + map + diagnostics out) and `style` (scoped CSS).
  It owns everything up to the oxc `Program` and the style elements; this repo owns everything
  after (the report §6.4).
- **Do not share** `solid_semantic` facts or `solid_plan` with ReactiveScript's checker: they
  describe the lowered TSX, not `.rx` source (the report §6.2).
- **Its asks** (the report §6.3), which this roadmap adopts:
  1. keep `compile_program` and `style` public and stable, and treat the oxc version as part of
     the API (re-export `solidjs_compiler::oxc` so callers build the `Program` with the same
     oxc);
  2. decide SSR props hoisting without spans (D9), so its program can carry `.rx` spans;
  3. optionally, a check-only entry that returns compile errors without emitting (D6's
     `check`).
- The oxc version skew (ReactiveScript on 0.144, this compiler on 0.161) must be resolved before
  ReactiveScript moves to this compiler.

### 3.5 What NOT to copy from rsvelte

From the report §10, adapted:

- **Parity layers with other tools.** No second parse to reproduce another tool's view (rsvelte's
  `ParsedAsSvelteEslintParser`). Babel parity stays a test-time comparison, not an artifact.
- **An oxc fork.** Stay on released oxc.
- **`TypeId`/`dyn Any` slot registries.** Typed fields (D1).
- **Per-run contexts as the whole story.** An editor needs persistence (D3, D10) and
  cross-module cutoff (D8 through D10's dirty set), which rsvelte does not have.
- **An LSP assembled from other servers.** One server over the session when the time comes.

What to copy: immutable trees and one span type, facts in side tables, the lossless token table
and its test (D7), one `Diagnostic` with fixes (D5), refusal (`Unsupported`) instead of
approximation, structure tests over crate dependencies, and an isolated "no sharing" mode to
prove caches change nothing (D3).

### 3.6 Risks

- **Cache correctness.** A wrong key returns stale output silently. Mitigation: D2 makes the key
  explicit in the types; CI runs `solid-diff` with the cache on and off.
- **Drift from upstream.** This is an independent fork of a moving compiler. Mitigation: the
  conformance suite and the scheduled diff (§3.2); port fixes promptly and one per commit.
- **Fact API lock-in.** A public fact API freezes internals. Mitigation: version it, keep it a
  projection (not the internal `Facts`), and keep it small.
- **Arena lifetimes in a session.** Sharing an oxc tree across mutating consumers is unsafe;
  only immutable analysis is shared (D1).
- **WASI speed.** WASI-only binaries may be too slow for large dev servers; measure before
  committing to phase 1 only.
- **Scope creep.** Lint, format, LSP and cross-module analysis are each large. The order above
  keeps each step shippable; none is promised.

### 3.7 Type checking `.tsrx` with tsrs (`packages/tsrx-mapper/`)

- **Built (design steps 1–6, [`docs/typecheck-design.md`](docs/typecheck-design.md)).** tsrs
  reads `.tsrx` through a content mapper: `solid-tsrx-mapper` (`crates/solid_tsrx_mapper`)
  answers `transform` with `project_tsrx_for_mapper`'s TSX, which is the projection as written,
  without a reparse or reprint. It works in UTF-8, on a thread pool, with a per-project cache.
  Frontend rejections are the compile's error as a mapper diagnostic (`solid-tsrx1`/`2`/`3`),
  over the parser's editor recovery (the editor keeps the file's types) or, when that fails, a
  stub module; never RPC errors.
- **Atoms.** The projector records, for each piece of text it generates, the authored construct
  it stands for: a `<__tsrx_For0>` tag for `@for`, ` each=` for the iterable, a helper import
  for its first use. Type errors on generated code are therefore reported on authored syntax.
  The source-map path (`projectTsrxForTypecheck`) prints the same text once.
- **The protocol is its own crate.** `ts_content_mapper` has no oxc and no tsrs dependency, so
  ReactiveScript's `.rx` mapper (on another oxc) can share it, and its `validate` enforces
  tsrs's span-map rules in our tests.
- **No Node at startup.** The package's `exec` is `./bin/solid-tsrx-mapper`: a `sh` script that
  `exec`s the platform binary (macOS, Linux) or a native shim (`.exe`, Windows), with the Node
  launcher as the fallback (design §8.1).
- **Measured.** On 1000 generated components, tsrs + mapper checks in about 105 ms against about
  1800 ms for tsc 6 on the pre-projected TSX (`packages/tsrx-mapper/README.md`). The mapper costs
  about 15 ms over tsrs reading the same TSX directly.
- **Editors.** TypeScript 7.1's own language server (`typescript@7.1.0-beta`, the release tsrs
  ports) runs the same mapper unchanged: diagnostics equal the CLI's, and hover, definition,
  completion, references and rename work in `.tsrx` (design §8). In VS Code the TSRX team's
  extension (`TSRX.tsrx-vscode-plugin`) hands `.tsrx` to it; setup in
  `packages/tsrx-mapper/README.md`. CI checks tsgo's CLI and both language servers against the
  tsrs goldens.
- **Next.** Platform packages and a release workflow (including the Windows shim), and `.rx` on
  the shared crate. tsrs's own language server runs the mapper since `tsrs@7.1.0-beta.tsrs6`
  (pinned: `7.1.0-beta.tsrs9`; `LSP_SERVER=tsrs node test/lsp.mjs`, in CI).
- **Rename.** Through the mapper, TypeScript renames and finds every `.tsrx` occurrence, a
  dynamic tag's closing expression included (projected a second time), except a binding a
  shorthand attribute reads, whose rename the mapper declines and `solid-lsp` answers in TSRX's
  spelling (D11, *Rename beside TypeScript*).
