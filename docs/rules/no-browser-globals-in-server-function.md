# `solid/no-browser-globals-in-server-function`

eslint-plugin-solid 0.20.1's rule of the same name (MIT): "Disallow browser-only globals inside
server functions, which run exclusively on the server". Rebuilt on the facts, narrowed to what
provably throws. No options, no fix.

## What it reports

A read of `document` in the body of a function the server-function pass extracts, where nothing
before it can stop the body:

```ts
export async function saveTitle() {
  "use server";
  return document.title; // reported: ReferenceError: document is not defined
}
```

The pass registers the body on the server and replaces it on the client; Solid's runtime calls
it there. No server runtime defines `document`, so the read throws, every time the body runs.
Only the first such read of a body can run: it throws.

## What the host must attest

The rule reports only where the host says both premises hold; otherwise it is silent (#88):

- **The pass runs on the module.** `RenderConfig::server_directive` known and set: a project's
  `serverDirective` in `solid-check.json`, the Vite plugin's `serverFunctions` for that module, a
  compile's `serverDirective`. A project that does not say (no `serverDirective`) is not assumed
  to run one: a plain Vite SPA's `"use server"` functions stay where they are written.
- **Nothing installs a DOM on the server.** `RenderConfig::server_installs_dom` known `false`:
  the command line and the language server read the project's manifests
  (`solid_project::installs`): the root's `package.json`, and every `package.json` above it,
  list no DOM installer (jsdom, happy-dom and `@happy-dom/*`, linkedom, global-jsdom,
  jsdom-global, domino) in any dependency field and no script that preloads a module
  (`--require`, `-r`, `--import`, `--preload`, `--loader`, `NODE_OPTIONS`); no `bunfig.toml`
  names `preload`, no `.npmrc` sets `node-options`; and the root is in no workspace (a
  `workspaces` field, a `pnpm-workspace.yaml`), whose other packages are not read. A host that
  reads no manifest (the Vite plugin, a compile) leaves it unknown. What a deployment's own
  start command or environment adds is the premise left.

## The facts it reads

| Question | Fact |
| --- | --- |
| Is this function's body what the server runs? | The pass's own sites under the host's directive (`server::extracted`, the slot `CheckCx::server_functions`): a declaration, expression or block-bodied arrow whose directive prologue holds the directive; not a method or an accessor; not nested in another; nothing where the host does not attest a pass (`RenderConfig::server_directive`) |
| Is `document` the global? | Scoping: a reference with no symbol, read (a write such as `document = x` is not; `typeof document` looks nothing up) |
| Does nothing before it stop the body? | Normal completion from the body's start (`solid_semantic::effects`): the read is the body's first evaluation not proven to complete normally. Proven: literals, function and arrow expressions, declarations of plain identifiers, `typeof` of a binding, `void`, `!`, `===`/`!==`, array and object literals without spread, `await` of a primitive literal, reads of parameters, `var`s, functions, `let`/`const` already declared and Solid's own imports, and a branch the mode facts decide. Not: a call (`await Promise.reject(1)`, a helper that throws), a member read, `await` of anything else (`await new Promise(() => {})`), a conversion, a loop, `try`, a `switch` past its first test, `typeof` of anything but a name and `delete` (their operand is not judged), a branch on runtime data, an earlier `document` read, a read of a top-level `var` or function (or, outside its block, of a function declared in a top-level block: Annex B) in a file that may be a classic script (the global object's property: an accessor may run), any read in a file with a `with` |
| Does it run in the server build? | The mode facts (`CheckCx::reach`): `Run::Runs` only. Where the function is created, and every condition on the way: `typeof document` guards, `process.env`, request data are `Unknown`; code after an `isServer` exit (`@solidjs/web`) is `Never` |
| Is there no DOM shim? | The host's `server_installs_dom` (above); in the module: no reference to `global`, `globalThis` or `require`, no side-effect import, no import of a DOM installer, no `import()` |
| Is it TypeScript's? | The gate (`Ask::Rejected` on TS2304, TS2349, TS2351, TS2552, TS2584 at the token): only where TypeScript is known to accept the token, or does not check the file |

## Why only `document`

The rule claims the read throws, so the name must be absent from every runtime a Solid 2.0.4
server can run on (its `node`, `deno`, `worker` conditions). Node 26.13 and Bun 1.4.4 (run
here, with and without Node's `--localstorage-file`) define no `document`; nor do workerd or
Deno 1 and 2 (their documented globals). Every other name the plugin lists is defined somewhere (sol-pr21
P1): `window` by Deno 1, `localStorage` by Node with `--localstorage-file` and by Deno and Bun,
`location` by Deno with `--location`, `alert` by Bun, `caches` by workerd, `navigator` by all of
them. A read of those may succeed, so none is reported. The runtime a host names
(`render.serverRuntime`, which the Vite plugin fills from `ssr.target`) is a build target, not
the deployment's runtime, so it proves no other name absent. A server that installs a DOM shim
on `globalThis` (jsdom, happy-dom, linkedom) is outside the premise: the host attests there is
none, and a module whose text may install one is silent.

## What it leaves out

Silence, never a guess:

- a read after anything not proven to complete normally (a call, a member read, `await` of a
  promise, a guard on runtime data, a loop, `try`, an earlier read), or one the mode facts do not
  prove runs in the server build (any `Unknown`), or prove never runs;
- a read in a nested function or class (a callback: whether and when it runs is the callee's),
  in JSX (when the server's markup reads it is the renderer's), in the parameters (a default runs
  only without an argument), in a generator (its body runs when iterated). One callback is
  followed (#88, fact C4): where the body's first evaluation not proven to complete is the method
  read of `[…].m(fn)` on a non-empty array literal with no spread or hole, `m` one of `forEach`,
  `map`, `some`, `every`, `find`, `findIndex`, `findLast`, `findLastIndex`, `flatMap`, given only
  `fn`, a function literal with plain parameters that the call facts say runs now
  (`Calls::when`): a `document` read that is `fn`'s first evaluation is reported. This rests on
  the call facts' premise that the realm's array methods are intact. `filter` (which the
  constants already treat as replaceable, `Why::Builtins`), `reduce`, `reduceRight`, `sort`,
  `toSorted` (nothing called for one element) and any receiver but a literal written there are
  left out;
- a helper the server function calls, a module-level `"use server"` file;
- a project that does not attest the pass (no `serverDirective`) or a DOM-free server (a DOM
  installer or a preload in its manifests, a workspace, the Vite plugin, a compile);
- a module naming `@solidjs/web` where the host may redirect Solid's packages (`CheckCx::solid_host`): M folds `isServer` by its specifier, so a guard on it proves nothing there;
- a file TypeScript checks when no type layer answers (the compile's own checks,
  `solid-check --no-types`): TypeScript reports TS2584 there without the DOM library.

Each is a follow-up in issue #88. One assumption stays: a direct `eval` in an enclosing sloppy
function could declare a `var document` the analysis does not see (the code is in a string).

## TypeScript

`tsc` 6.0.3, `lib: ["es2022"]`: `document` is TS2584 ("Cannot find name 'document'. Do you need
to change your target library?") at the token, so TypeScript already reports it. With the DOM
library TypeScript accepts the read (`document.title`); a call or `new` of it is TS2349/TS2351 at
the token. The gate asks those codes there and reports only on a "no".

## Runtime agreement

`crates/solid_equiv/tests/no_browser_globals_in_server_function.rs`: each probe compiled by
`transformDirectives` in server mode, bundled for Node, looked up in Solid 2.0.4's registry
(`@solidjs/web/server-functions`) and called, in production and development, with the realm's
built-ins intact and replaced (`runner/captures.cjs`). The 16 reported probes throw
`ReferenceError: document is not defined` in all 4 runs (a read after a proven prefix among
them). The operand of `typeof` or `delete` is not judged (`typeof document.title` stays silent). The 21 silent probes, the
review's reproducers among them, run to completion in all 4 runs. The 6 probes whose read
follows a prefix that never completes (#88: `await Promise.reject(1)`, a helper that throws, a
`throw`, a TDZ read, a missing global, a member of `undefined`) end with that prefix's error in
all 4 runs, never the read's.

## Corpus

| Input | Reports |
| --- | ---: |
| corpus (5,384 files), as it is | 0 (no server function reads `document`) |
| injected: `document.title;` after each `"use server"` that opens a block in the corpus's 34 files that hold one, `// @ts-nocheck`, a git root with `serverDirective` and a `package.json` that lists no DOM installer | **44** of 48 extracted sites |

The 42 injected sites not reported are 37 inside template strings of spec files (test inputs,
not code), one generator, and the 4 sites of 3 modules that call `import()` (it may load a
shim). Every report is an injected read. Without `serverDirective`, or with a DOM installer in
the `package.json`, nothing is reported.

## Cost

One walk of the module for the pass's sites (`server::extracted`, once per module), one walk to
find them again, and from each site's body start one walk in evaluation order that stops at the
first evaluation not proven to complete (`solid_semantic::effects`: each node at most once,
one hash-set lookup per identifier); the mode facts asked for a branch and per candidate (a
binary search). Cheap gates first: the name's text, the host's attestations, the module's shim
gates, the directive's text, the depth gate. Scaling shapes:
`siblings/server-function-document-reads`, `siblings/server-function-proven-prefix` and
`nesting/server-function-document-deep`, linear by counters and allocations in every workload.
