# `jsx-no-script-url`

A security rule (`crates/solid_check/src/rules/jsx_no_script_url.rs`), eslint-plugin-solid's id,
`error` in every preset, no options, no fix. Rebuilt on the facts of #50, #68 and #76: mode
reachability (`CheckCx::reach`), the render facts' writers, writes, emission and namespaces
(`Render::writers`, `Render::effective`, `Render::emitted`, `Render::namespace`), the printed
text (`print`), the constants' result leaves and known starts (`Values::each_leaf`,
`Values::prefix`), the call graph's JSX identity (`Calls::solid_jsx`), the coverage fact and
TypeScript's verdict on the attribute (`Ask::Rejected`). It reads no syntax a fact answers.

```tsx
<a href="javascript:void(0)">                     // reported
<a href="jav&#x09;ascript:go()">                  // reported: the compiler decodes the tab
<a href={" \u0001\tjava\tscr\nipt:go()"}>         // reported: the URL parser strips and removes them
const S = "java"; <a href={`${S}script:x`}>       // reported: the constants fold it
<a href={`javascript:${code}`}>                   // reported: its known start decides the scheme
<a href={"javascript:" + code}>                   // reported
<a href={c ? "javascript:a()" : "/"}>             // reported: a result leaf is one
<a prop:href={"\0javascript:x"}>                  // reported: a property keeps U+0000, the URL parser strips it
<form action=…> <button formaction=…> <iframe src=…> <q cite=…> <svg><use href=…/></svg>
let s = "javascript:x"; <a href={s}>              // reported: the compiler folds a `let` nothing writes
<a href={`javascript:${code}` || "/"}>            // reported: a known start is truthy, `||` keeps it
<div><a href="javascript:x" prop:href="/"></div>  // reported where the host says a server renders: its markup omits `prop:` and keeps `href`
<svg><a xlink:href="javascript:x"/></svg>         // reported where TypeScript does not check the file (TS2322 otherwise)
function Link(props) { return <a href={props.to} />; }
<Link to="javascript:x" />                        // reported at `to`: the component writes the prop unchanged (below)

// Not reported:
<a href={`javascript:${code}` && "/"}>            // a known start is truthy: `&&` gives `/`
<a href={"\0javascript:x"}>                       // markup turns U+0000 into U+FFFD
<a href="java&Tab;script:x">                      // the compiler does not decode `&Tab;`
<a href=" java\tscript:x">                        // a JSX string holds no escapes: a backslash
<a HREF="javascript:x">                           // TypeScript's TS2322 (reported where it does not check the file)
<a href="/" href="javascript:x">                  // TypeScript's TS17001 (same)
<svg><iframe src="javascript:x"/></svg>           // an SVG `iframe`: no URL
<div><use href="javascript:x"/></div>             // an HTML `use`: no URL
<a href="javascript:x" {...rest}>                 // a spread may replace it
<a href="javascript:x" prop:href="/">             // the DOM keeps the property; the server's markup of a root is not judged
if (isServer) return <div/>; return isServer ? <a href="javascript:x"/> : <div/>;  // neither build renders it
<a href={String("javascript:x")}>                 // a replaceable built-in proves nothing
export function Link(props) { … }; <Link to="javascript:x" />  // other modules may render it
<a href={props.to + ""} />, <a href={sanitize(props.to)} />     // the value is not forwarded unchanged
if (/^javascript:/i.test(props.to)) return null; return <a href={props.to} />  // the component checks the prop first
import { U } from "./urls"; <a href={U} />        // an import, unless a project host's summaries prove it (below)
```

## What is reported, fact by fact

The premise is security parity: the program writes a `javascript:` URL into an attribute the
browser treats as a URL, in a build that may render it. Each step is a fact:

| Step | Fact | What it decides |
| --- | --- | --- |
| Identity | `Calls::solid_jsx` | Solid's transform compiles the JSX (no `@jsx…` pragma, no redirected `@solidjs/web`) |
| Value gate | the transform's entity decoder; `Values::each_leaf`, `Values::prefix` | a string written in place that is no `javascript:` URL, or a value whose every leaf the constants know is none (a member read, a call, a prop), is dropped before anything is planned |
| Build | `CheckCx::reach` (M) | the client's (DOM; a hydrating client when the host says so, judged both as it adopts the markup and as it renders fresh) and the server's (unless the host says none renders), each where `Run::may_run` (runtime data, entangled data and environment reads may render) |
| Emitted | `Render::emitted` | the mode emits the element |
| Sink | `Render::namespace`, `solid_html::url` | the namespace the parser creates the element in, in that mode, makes the attribute a URL sink |
| Final writer | `Render::writers` | the attribute is the sink's winner; nothing else on the element may write it (a `ref` aside: it runs after the attributes are written) |
| Text | the render facts' write, `print`, `Values::prefix` | a folded value parsed as markup; a known run-time value printed by Solid 2.0.4's table; a known start that decides the scheme |
| Scheme | `solid_html::url::{is_javascript_url, scheme_prefix}` | the WHATWG URL parser's scheme: leading C0 controls and spaces stripped, tabs and newlines removed, ASCII case-insensitive |

The namespace fact (`RenderFacts::namespace`) is new with this rule: a DOM template is parsed
in its root's wrapper (`xml_wrapper`, an `xmlns`), then each parent decides its children
(foreign content, breakout tags, integration points; no element inside an HTML `textarea`,
`select`, `script`..., nor a `form` in a `form`). The server's markup is parsed where a caller
writes it, which the module does not see: only a root whose own tag decides it (a breakout tag,
HTML wherever it is) and what is below it has a namespace there. So `<a href>` returned by a
component is judged in the DOM's template, which is what a fresh client builds; the server's
markup of the same root is not judged.

The known start (`Values::prefix`) is new too: the constants' answer for a string whose start
is known when the rest is not (a template's quasis and known substitutions up to the first
unknown one, a `+` after a string, through `const`s), kept by node and computed in one pass
over the question's parts.

## Forwarded by a component (#80 item 1)

`function Link(props) { return <a href={props.to} />; }` then `<Link to="javascript:x" />` is
reported at the render site's attribute: that is where the URL is written, where the value is
judged, and where TypeScript judges it against the component's props. Each step is a fact:

| Step | Fact | What it decides |
| --- | --- | --- |
| Value gate | the transform's entity decoder; `Values::each_leaf`, `Values::prefix` | the site's attribute is a string, or has a leaf, the constants know is a `javascript:` URL, or a known start that decides it (no compiler fold: a prop is passed at run time). Not `children` (a kept child may write it), not `ref` |
| Every site seen | `CheckCx::renders_alone` (C1's `Unproven::Sites`) | the component is rendered only by tags of this module: not exported, passed on, stored, `<Dynamic>`- or `createComponent`-rendered |
| The site's writer | `CheckCx::prop_written_by` (C1's `PropConstancy::writers`) | the props object reads this attribute at the key: its site's last writer, at a site with no spread of a binding, no namespaced or `__proto__` attribute |
| Only forwards | `CheckCx::props_forwarded` | the parameter (`Tracked::Props`) is used only by member reads: no write at any depth, no method called on it, no alias, argument, spread, rest or other hand-off (`Calls::uses`: each use a member read), no `arguments` read |
| Decides nothing | `CheckCx::props_forwarded` | each of those reads is a JSX expression container's whole value (`{props.key}`, counted against `Calls::uses`): no condition, check, throw, call or loop of the component computes with a prop, so none can skip the sink for the value it sees (`if (/^javascript:/i.test(props.to)) return …`, `ok(props.to) ? <a …/> : …`, `assertSafe(props.to)`) |
| Unchanged | `CheckCx::props_forwarded` | a native element's attribute whose whole value is `props.key` (parentheses aside; not `props?.key`, `props["key"]`, `props.key + ""`, a template, a call) |
| The element | as above | the site may run in the build (M), and the element **runs** whenever the component's body does (`Run::Runs`: no condition the build leaves undecided between them, a component element's among them: not under `<Show>`, `<Match>`, `<For>`, a function child or any component's children); the element emitted, a URL sink in its namespace, its final writer, the site's value printed by that sink in that mode |

The message names the site and the sink (``A `javascript:` URL in `<Link to>`, which writes it
into `<a href>`: …``); the element's other attributes are not read there, so a form's `action`,
an `<iframe src>` or a `formaction` say only that the attribute holds a URL. TypeScript is asked
at the site's attribute for every value, a string written in place too: the component's props
type judges it, not a native attribute's `string` (`to: \`https://${string}\`` rejects
`"javascript:x"`, TS2322), so it is reported only where the type layer accepts the attribute or
TypeScript does not check the file; TS17001 for the name written twice; the sink's spelling is
gated as a native attribute's.

Each site is judged alone: a safe value, or an unknown one, at another site of the same
component neither blocks nor adds a report. A second level (`Outer` passing `props.to` to
`Link`) is silent: the outer site's value is a member read the constants do not know.

## TypeScript (D12)

Reported only where TypeScript accepts the attribute, or does not check the file:

- In a file TypeScript may check, only the spellings Solid's JSX types declare as a string
  (`typed_url_attribute`: 56 element and spelling pairs, every one accepted by `tsc` 6.0.3 and
  7.1-beta; `HREF`, `formAction`, `xlink:href`, `prop:formaction`, SVG `href` on `script`,
  `animate`, `mpath`, `<image src>` rejected by both), and a name written once (TS17001).
- Then through the gate on TS2322 at the attribute: a value TypeScript types `string` by
  construction (a string, a template, a `+` from a string, a conditional of those) is reported
  unless TypeScript is known to reject it; any other value (a name, an assertion) only where it
  is known to accept it, so with no type layer nothing there (`"javascript:x" as unknown as
  number` is TypeScript's error, not the rule's).
- In a file TypeScript does not check (`// @ts-nocheck`, JavaScript the coverage fact says no
  program checks), every spelling that lands in the sink (a case variant on an HTML element,
  `xlink:href` on an SVG element: the parser's foreign attribute and the runtime's
  `setAttributeNS` both write the XLink attribute, which a browser follows on an SVG `<a>`
  when no `href` is there).
- `tools/types/solid_types_tsrs/tests/jsx_no_script_url.rs` holds the rule to TypeScript's own
  verdicts (the typed probe): each row's `tsc` column, and the rule's report beside it, under
  the real type layer.

## The message

What the message says is always true of the code (F2): that the browser runs the URL where
following it does (`<a href>`, `<area href>`, `<form action>`, SVG's `<a>`, an `<iframe src>`);
for `formaction`, that it runs when the element submits a form to it (outside a form, or in
one whose method is `dialog`, it never does);
and that the attribute holds a URL, which is script, everywhere else: `cite`, `longdesc`,
media sources, an `<iframe src>` beside `srcdoc` (which wins) or `sandbox` (no script runs
without `allow-scripts`), a `<button type="button">` or `"reset"`, an `<input>` whose `type`
is not `submit` or `image`, a form that may submit with the `dialog` method (a `method` or
`formmethod` not written as `get` or `post`), which navigates nowhere. Any doubt says less,
never more.

## Runtime agreement

`crates/solid_equiv/tests/jsx_no_script_url.rs` compiles 147 probes with this compiler and
renders them with Solid 2.0.4 in jsdom: the fresh DOM, the server's markup as the parser builds
it (the hydrating client's container before hydration) and the hydrated DOM. Every attribute is
read with its element's `namespaceURI` (an `xlink:href` with its own: the XLink attribute, or
another one) and parsed by Node's `URL`: a reported probe holds a
`javascript:` URL in a URL sink in at least one run; a silent safe probe in none; a silent missed
probe (a documented false negative) in one. The reviews' reproducers and the implementer
checklist's probes are among them.

## Not reported (false negatives by design)

- A component's prop where any step above is not proven: a component other modules may
  render, a site with a spread of a binding or a `__proto__` attribute, a parameter used
  otherwise than by member reads (`merge`, `omit`, a rest pattern, a method call) or read
  outside a container's whole value (`const t = props.title`, `onClick={() => use(props.to)}`,
  even where it decides nothing), a sink under any condition or component element of the
  component, a value transformed on the way, a second level of forwarding, `children`, a
  direct call (`Link({ to })`), a member tag (`<icons.Link>`), a component file with no type
  layer where TypeScript checks it.
- An imported value the module summaries do not prove constant: a `let`, a `declare const`, a
  declaration file's, an import through a bare specifier or an alias, a cycle or an `export *`
  collision, and any import outside a project host (a compile has no summaries). A project
  host (the CLI, the language server) reads an exported `const` folded to a string from the
  declaring module's summary (D8's `const` lines, `values::Outside`) and reports
  `import { U } from "./urls"; <a href={U} />` where `U` is `"javascript:…"`.
- A spread on the element; two writers of the sink in a mode that keeps both or the other
  (`href` beside `prop:href` in the DOM: the property wins; the server's markup omits it and
  keeps `href`, which is reported where the markup's namespace is known and the host says a
  server renders: in a client-only project the URL is never held); a value written at
  run time beside a property (the hydrating client keeps the property's).
- The server's markup of a root whose tag does not decide its namespace (an `isServer`-only
  `<a href>` returned as a root).
- A value whose scheme only a dynamic part decides; a fold that rests on a replaceable
  built-in; a getter or a `toString` that returns one; a `let` something writes.

## Cost

One pass over each element's attributes against a word list (no allocation, nothing asked
for an element with no candidate), then the value gates: a string written in place is judged
with no fact, any other value through the constants alone (result leaves and starts, kept by
node). Only a value that may be a script URL asks for the call graph's identity, the render
facts (planned once per module, on first use), a hash lookup per mode for the sink's writers
and the mode facts' binary search. The corpus gate's total moves by +0.043% against main on
the same machine (macOS: main +0.211%, this branch +0.254% over the Linux baseline). Linear:
`tests/jsx_no_script_url.rs::linear` (many URL attributes, many attributes on one element, a
long concatenation, a template of many substitutions, a chain of `const`s, many sites of a
forwarding component, many forwarded keys at one site) and the catalog's `script-url-*` shapes
(elements, a template, repeated attributes, a `const` chain, components forwarding a prop
through n levels, n sites of a forwarding component, n forwarded keys, imports). A forwarded
prop costs nothing until a component tag passes a value the constants judge a script URL; then
the module is walked once for its forwarding reads, and each component's only-forwards test
and each key's site writers are computed once.
