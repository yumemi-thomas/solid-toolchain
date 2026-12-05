<!-- solid/jsx-no-script-url: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/jsx-no-script-url` | on a native element a web renderer lays out, decided from facts (`docs/rules/jsx-no-script-url.md`): in a build the mode facts do not rule out (`CheckCx::reach`, `Run::possible`) and the mode emits, an attribute that is the URL sink's winner with nothing else on the element that may write it but a `ref` (`Render::writers`), in a namespace that makes it a URL (`Render::namespace`, the catalog `solid_html::url`), whose value is a `javascript:` URL as the WHATWG parser reads it: the compiler's folded text (parsed as markup), or a result leaf the constants know (`print`) or whose known start decides the scheme (`Values::prefix`); not a fold that rests on a replaceable built-in; nothing when another JSX transform may compile the module (`Calls::solid_jsx`). In a checked file only the spellings Solid's JSX types declare, written once, through the TS2322 gate (`report_unless_rejected` for a value TypeScript types `string` by construction, else `report_where_accepted`) | none |

## check-readme-facts

- `jsx-no-script-url`: mode reach (`reach`), the render facts' writers, writes, emission and namespaces (planned on first use, after a cheap literal gate), the printed text (`print`), the constants' result leaves and known starts (`Values::each_leaf`, `Values::prefix`, `relies_on_builtins`), the call graph's JSX identity (`Calls::solid_jsx`), the coverage fact and types (`Ask::Rejected`, both forms); for a prop a component forwards unchanged (#80 item 1), reported at the render site: `renders_alone`, `prop_written_by` (C1's `PropConstancy::writers`), `props_forwarded` (`cx/forwarded.rs`: every use of the parameter a JSX container's whole `props.key`), the sink running whenever the component's body does (`Run::Runs`), types (`report_where_accepted` only).

## compiler-readme

| `solid/jsx-no-script-url` | a `javascript:` URL, as the URL parser reads it, that a native element's own attributes leave in a URL attribute (`<a href>`, `<form action>`, `<button formaction>`, `<iframe src>`, SVG's `href`, their `prop:` forms) in a build that may render it: a string, a constant, or a value whose known start decides the scheme (`` `javascript:${code}` ``); a component's prop only where the component forwards it unchanged and unconditionally; not an import, a dynamic value, an element with a spread or two writers of the URL; nothing TypeScript rejects; no fix (see `docs/rules/jsx-no-script-url.md`) |

## architecture

- `solid/jsx-no-script-url` (security): on a native element a web renderer lays out, a
  `javascript:` URL (the WHATWG parser's scheme) that the element's own attributes leave in a
  URL sink (`solid_html::url`, by the render facts' namespace per mode) in a build the mode
  facts do not rule out; the value from the compiler's folded text, the printed text of a
  constant, or the constants' known start (`Values::prefix`). No fix; nothing TypeScript
  rejects; a component's prop only forwarded unchanged and unconditionally; not an imported constant.

## lint-design-status

✅ shipped, native elements (a `javascript:` URL the element's own attributes leave in a URL sink, per build: mode reach, the writers, the namespace fact, the printed text and the constants' known starts; nothing TypeScript rejects; no fix)

## lint-design-plan

a component's prop, an imported constant, a spread, two writers of the URL: see [`docs/rules/jsx-no-script-url.md`](rules/jsx-no-script-url.md)
