//! `solid/jsx-no-script-url`: a `javascript:` URL in an attribute that holds a URL, on a native
//! element (eslint-plugin-solid's rule of the same name, after eslint-plugin-react's; MIT),
//! decided from facts. No fix: replacing the URL changes what the element does.
//!
//! A `javascript:` URL runs as script when a browser follows it (a link clicked, a form
//! submitted, a frame loaded): the code is a string, outside every handler and every content
//! security policy that forbids inline script.
//!
//! # What is reported (security parity, premises)
//!
//! An attribute of a native element, in a build that may render it, whose value the element's
//! own attributes leave in a URL sink as a `javascript:` URL. Each part is a fact:
//!
//! - **In some build** (FACTS M, [`CheckCx::reach`]): the client's (the DOM output; when the
//!   host says the project hydrates, also the hydrating client's) or the server's (unless the host
//!   says no server render exists), where the mode facts do not rule the element out:
//!   [`Run::may_run`](solid_semantic::modes::Run::may_run) (`Runs`, or a condition on runtime
//!   data, on data the build may entangle, or on the environment: `location`, `document`,
//!   `import.meta.env`, none of which proves it never renders). An `isServer` branch the other
//!   build takes, code after an early exit, an unreferenced function: not reported in that
//!   build; a fold on replaceable built-ins, a module too deep: silent.
//! - **Emitted** in that mode (the render facts' `emitted`): not a value the mode drops.
//! - **A URL sink** in the element's namespace in that mode (the render facts' namespace,
//!   `RenderFacts::namespace`; the sink catalog `solid_html::url`): HTML's attributes reflected
//!   as a URL (`<a href>`, `<form action>`, `<button formaction>`, `<iframe src>`, `<object
//!   data>`, ...), their `prop:` IDL names (`prop:href`, `prop:formAction`), SVG's `href`. A DOM
//!   template's namespace is its root's wrapper's, down through each parent; the server's
//!   markup is parsed where a caller writes it, so only an element under a root whose own tag
//!   decides it (a breakout tag such as `div`) has one there. Where the parser makes no element
//!   (inside a `textarea`, a `select`, a nested `form`), nothing.
//! - **The final writer** (the writers fact, FACTS2 W, [`Render::writers`]): the attribute is the
//!   sink's winner in that mode, and nothing else on the element may write the sink: no spread,
//!   no other spelling or property of it, nothing the platform rewrites, a markup the parser
//!   builds as written. A `ref` (or a directive) is allowed: it runs after the attributes are
//!   written, so the element has held the URL (code outside the element is outside the facts).
//!   An alias reason is allowed only where the spelling is known to land in the sink: a `prop:`
//!   IDL name the catalog says reflects it, a case variant on an HTML element (which lowercases
//!   names) or `xlink:href` on an SVG element (the XLink attribute itself) in a file
//!   TypeScript does not check.
//! - **The printed text** (FACTS2 P): a value the compiler folds into the template (the render
//!   facts' `Text`/`Folded` write) is parsed as markup, where U+0000 becomes U+FFFD
//!   (`solid_html::url::markup_value`); a value written at run time is each result leaf of the
//!   expression ([`solid_semantic::values::Values::each_leaf`]): a value the constants know is
//!   printed by Solid 2.0.4's table (`solid_plan::effective::print`: the client's `setAttribute`
//!   or property keeps the string as it is, the server's markup is parsed, and a NUL or a
//!   carriage return there is unknown), and a value whose start the constants know
//!   ([`Values::prefix`]: `` `javascript:${code}` ``, `"javascript:" + code`, through `const`s)
//!   is reported when that start alone decides the scheme. A leaf the constants know nothing of
//!   (a prop, a call, an import, a `let`) is silent.
//! - **A `javascript:` URL** as the WHATWG URL parser reads it
//!   (`solid_html::url::{is_javascript_url, scheme_prefix}`: leading C0 controls and spaces
//!   stripped, tabs and newlines removed anywhere, the scheme ASCII case-insensitive). JSX
//!   string entities are decoded as the compiler decodes them (the render facts' text and
//!   [`Values::of_attribute`]): `&#x09;` is a tab, `&Tab;` is not decoded.
//!
//! A leaf any of whose values is such a URL is reported (`c ? "javascript:a()" : "/"`): the
//! program writes it. The message says the browser runs the URL where following it does (a
//! hyperlink, a form's `action`, a frame: `solid_html::url::runs_url`) and the element's own
//! attributes leave it live (not an `<iframe src>` beside `srcdoc` or `sandbox`, not a form
//! that may submit with the `dialog` method); that it runs
//! when the element submits a form to it for a `formaction` (outside a form, in one whose
//! method is `dialog`, or on a control whose type does not submit, it never does); and that the attribute holds a URL elsewhere (`cite`,
//! `longdesc`, media sources, and those inert cases).
//!
//! # Forwarded by a component (#80 item 1)
//!
//! A component's render site whose attribute passes a value judged as above (a string, a
//! leaf the constants know, a known start: never a compiler fold, a prop is passed at run
//! time), when the component writes that prop unchanged into an attribute judged as above:
//! `function Link(props) { return <a href={props.to} />; }` then `<Link to="javascript:x" />`.
//! Reported at the site's attribute, where the URL is written, the value judged and TypeScript
//! judges it against the component's props. Each part is a fact:
//!
//! - **Every render site seen** ([`CheckCx::renders_alone`]): not exported, passed on, stored,
//!   `<Dynamic>`- or `createComponent`-rendered.
//! - **The site's writer** ([`CheckCx::prop_written_by`], research C1): the props object reads
//!   this attribute at the key (its last writer, at a site with no spread of a binding and no
//!   namespaced or `__proto__` attribute). Not `children` (a kept child may write it), not
//!   `ref`.
//! - **Only forwards** ([`CheckCx::props_forwarded`]): every use of the props parameter is
//!   the whole value of a JSX expression container (`{props.key}`, an attribute's or a
//!   child's), so no code of the component tests, checks or passes on a prop (a validating
//!   `if`, a `ok(props.to) ? … : …`, a throwing check, `props.items.map`); no `arguments`
//!   read; the element's attribute's whole value is `props.key`.
//! - **The element** as above, in a build where the site may run and the element **runs**
//!   whenever the component's body does ([`Run::Runs`](solid_semantic::modes::Run::Runs):
//!   no condition the build leaves undecided on the way, a component element's among them, so
//!   not under `<Show>`, `<Match>`, `<For>`, a function child or any component's children),
//!   the value printed by that sink in that mode. Its other attributes are not read: a sink
//!   that runs the URL only as they allow (an `<iframe src>`, a form's `action`, a
//!   `formaction`) says it holds a URL.
//! - **TypeScript** at the site's attribute, only where the type layer accepts it (TS2322:
//!   the component's props type, not a native attribute's `string`, judges even a value
//!   written in place) or TypeScript does not check the file; TS17001 for the name written
//!   twice; the element's spelling as a native attribute's.
//!
//! # TypeScript (D12)
//!
//! Reported only as TypeScript accepts it. In a file TypeScript may check, only the spellings
//! Solid's JSX types declare as a string (`solid_html::url::typed_url_attribute`: `HREF`,
//! `formAction`, `xlink:href`, SVG `href` on an element whose type lacks it are TypeScript's
//! own TS2322), only an attribute whose name is written once (the same name twice is TS17001;
//! another spelling of the sink beside it, `prop:href` beside `href`, is the writers'), and through
//! the type gate (`Ask::Rejected` on TS2322 at the attribute): a value written in place (a
//! string, a template, a `+` from a string, a conditional of those: TypeScript types it
//! `string`, which every one of these attributes accepts) is reported unless TypeScript is
//! known to reject the attribute; any other value only where it is known to accept it
//! ([`CheckCx::report_where_accepted`]). A file TypeScript does not check
//! (`// @ts-nocheck`, JavaScript without `checkJs`) is reported whatever the spelling, where
//! the spelling lands in the sink.
//!
//! # Not reported (false negatives)
//!
//! - A component's prop where any part above is not proven (a component another module may
//!   render, a spread at the site, a parameter used otherwise than by member reads, a value
//!   changed on the way, a second level of forwarding, `children`, a direct call).
//! - An imported value the module summaries do not prove constant (`values::Outside`, D8's
//!   `const` lines: a project host proves an exported `const` folded to a string, which is
//!   reported as a local one is), and any import outside a project host.
//! - A spread on the element, two writers of the sink in a mode that keeps both or the other
//!   (`href` beside `prop:href`: the DOM keeps the property; the server's markup omits it and
//!   keeps `href`, reported where the markup's namespace is known and the host says a server
//!   renders), a name written twice.
//! - The server's markup of an element under a root whose tag does not decide its namespace
//!   (a component returning `<a href>`): the DOM's template is reported, not the markup.
//! - A value only a dynamic part decides; a start longer than the constants' bound.
//!
//! # Cost
//!
//! One pass over each element's attributes against the catalog (no allocation, no fact asked
//! for an element with no candidate). For a candidate, the gates first: a string written in
//! place is judged with no fact, any other value through the constants alone (its result
//! leaves and starts, kept by node: [`may_be_script`]); only a value that may be a script URL
//! asks for the call graph's identity, the render facts (planned once per module, on first
//! use), a hash lookup per mode for the sink's writers and the mode facts' binary search. Linear
//! in the module; the corpus gate's total moves by +0.043% (the same machine, against main).
//! A component tag costs a hash lookup of its binding, then the same value gate per
//! attribute; only a site whose value may be a script URL asks for the forwarding facts (one
//! walk of the module, each component's test and each key's site writers once).

use oxc_ast::ast::{
    BinaryOperator, Expression, JSXAttribute, JSXAttributeItem, JSXAttributeName,
    JSXAttributeValue, JSXElement, JSXElementName, JSXExpression,
};
use solid_html::namespace::Namespace;
use solid_html::url::{
    Prefix, is_javascript_url, markup_value, runs_url, scheme_prefix, typed_url_attribute,
    url_attribute, url_property,
};
use solid_plan::Confident;
use solid_plan::effective::print::{Printed, print};
use solid_plan::effective::{Mode, Reasons, Sink, WritePath, WriteValue};
use solid_semantic::Needs;
use solid_semantic::modes;
use solid_semantic::values::Values;

use crate::types::TypeScope;
use crate::{Check, CheckCx, Render, Visits};

pub struct JsxNoScriptUrl;

/// Where following the URL runs it.
const RUNS: &str = "the browser runs it as script. For security, don't use `javascript:` URLs: use an event handler instead";

/// Where submitting a form with the element runs it (`formaction`): a button outside a form, in
/// one whose method is `dialog` (which navigates nowhere), or one whose type does not submit,
/// never does.
const SUBMITS: &str = "the browser runs it as script when this element submits a form to it. For security, don't use `javascript:` URLs: use an event handler instead";

/// Where the attribute holds the URL without a browser running it from there (`cite`,
/// `longdesc`, a media source), or where the element's own attributes leave it inert (an
/// `<iframe src>` beside `srcdoc` or `sandbox`, a `formaction` on a control that does not
/// submit).
const STORES: &str = "the attribute holds a URL, and this one is script. Don't use `javascript:` URLs: use a real URL";

/// What TypeScript reports for a JSX attribute it does not accept.
const REJECTED: [u32; 1] = [2322];

/// The last word of every attribute name the catalog accepts, lowercase: the gate that keeps an
/// element with no candidate free.
const URL_WORDS: [&str; 8] = [
    "href",
    "src",
    "action",
    "formaction",
    "data",
    "poster",
    "cite",
    "longdesc",
];

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&JsxNoScriptUrl, crate::Presets::all(2));

impl Check for JsxNoScriptUrl {
    fn rule(&self) -> &'static str {
        "solid/jsx-no-script-url"
    }

    fn description(&self) -> &'static str {
        "A `javascript:` URL in an attribute that holds a URL, on a native element: the browser runs it as script"
    }

    fn needs(&self) -> Needs {
        // `CheckCx::render` plans the module on first use, for a candidate only.
        Needs::JSX | Needs::TYPES | Needs::COVERAGE
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_whole_elements: true,
            ..Visits::default()
        }
    }

    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        let tag = match &element.opening_element.name {
            JSXElementName::Identifier(tag) => tag,
            JSXElementName::IdentifierReference(component) => {
                forwarded(cx, element, component);
                return;
            }
            _ => return,
        };
        let tag = tag.name.as_str();
        // The host's element lists, read once per element with a candidate.
        let mut native: Option<bool> = None;
        for item in &element.opening_element.attributes {
            solid_kernel::work::tick();
            let JSXAttributeItem::Attribute(attribute) = item else {
                continue;
            };
            let Some(name) = candidate_name(attribute) else {
                continue;
            };
            let native = *native.get_or_insert_with(|| {
                !cx.options.universal_tag(tag) && cx.render_config().dom_tag(tag) != Some(false)
            });
            if !native {
                return;
            }
            check(cx, element, tag, attribute, &name);
        }
    }
}

/// The attribute's name as written (`href`, `prop:href`, `xlink:href`) when its last word is one
/// the catalog holds (any case).
fn candidate_name(attribute: &JSXAttribute<'_>) -> Option<String> {
    let word = match &attribute.name {
        JSXAttributeName::Identifier(name) => name.name.as_str(),
        JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
    };
    // The word first: nothing is allocated for an attribute that is no candidate.
    if !URL_WORDS
        .iter()
        .any(|candidate| word.eq_ignore_ascii_case(candidate))
    {
        return None;
    }
    Some(match &attribute.name {
        JSXAttributeName::Identifier(name) => name.name.to_string(),
        JSXAttributeName::NamespacedName(name) => {
            format!("{}:{}", name.namespace.name, name.name.name)
        }
    })
}

/// The builds the project has, each with the output mode its markup is read in: the client's
/// (the DOM, or a hydrating client, which also renders fresh, as the DOM does, wherever it is
/// not hydrating: a client navigation, a branch shown after hydration), and the server's
/// unless the host says none renders.
fn builds(cx: &CheckCx<'_, '_>) -> Vec<(modes::Mode, Mode)> {
    let config = cx.render_config();
    let hydratable = config.hydratable.known().copied() == Some(true);
    let mut builds = vec![(modes::Mode::Client, Mode::Dom)];
    if hydratable {
        builds.push((modes::Mode::Client, Mode::DomHydratable));
    }
    if config.server_render.known().copied() != Some(false) {
        builds.push((
            modes::Mode::Server,
            if hydratable {
                Mode::SsrHydratable
            } else {
                Mode::Ssr
            },
        ));
    }
    builds
}

/// The content attribute `name` (as written) lands in on `tag` in `namespace`, when that is a
/// URL sink: a `prop:` IDL name the catalog says reflects one, or the attribute itself (its
/// lowercase name on an HTML element, which lowercases names).
fn url_sink(namespace: Namespace, tag: &str, name: &str) -> Option<String> {
    if let Some(property) = name.strip_prefix("prop:") {
        return url_property(namespace, tag, property).map(str::to_owned);
    }
    if !url_attribute(namespace, tag, name) {
        return None;
    }
    Some(match namespace {
        Namespace::Html => name.to_ascii_lowercase(),
        _ => name.to_owned(),
    })
}

/// A `javascript:` URL the element's attribute leaves in its sink, in some build: the place
/// for the message, and whether following it runs it.
struct Found {
    sink: String,
    runs: Runs,
}

/// What the message says of following the URL ([`runs`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Runs {
    /// Following it runs it ([`RUNS`]).
    Followed,
    /// Submitting a form with the element runs it ([`SUBMITS`]).
    Submitted,
    /// The attribute holds it ([`STORES`]).
    Held,
}

fn check(
    cx: &mut CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    tag: &str,
    attribute: &JSXAttribute<'_>,
    name: &str,
) {
    // The cheap gates first: the value (a string written in place decides alone, with no fact;
    // any other value through the constants only), then the module's identity, the coverage,
    // and only then the render facts and the modes.
    if !may_be_script(cx, attribute) {
        return;
    }
    // Identity: Solid's transform compiles the module's JSX (no `@jsx…` pragma, no
    // redirected `@solidjs/web`: `Calls::solid_jsx`, from the host the facts are built with).
    if !cx.calls().solid_jsx() {
        return;
    }
    let typed = typed_url_attribute(tag, name);
    // A spelling TypeScript rejects is its own error, unless it does not check the file.
    let unchecked = cx.type_scope() == TypeScope::Unchecked;
    if !typed && !unchecked {
        return;
    }
    let Some(render) = cx.render() else {
        return;
    };
    let reach = cx.reach(element.span);
    let sink = Sinked {
        node: element.node_id(),
        tag,
        name,
        attribute: attribute.span,
    };
    let Some((sink, namespace)) = live_sink(
        cx,
        render,
        &sink,
        |build| reach.of(build).may_run(),
        unchecked,
        &|sink, mode| dynamic_script_url(cx, attribute, sink, mode),
    ) else {
        return;
    };
    let found = Found {
        runs: runs(element, namespace, tag, &sink),
        sink,
    };
    let message = format!(
        "A `javascript:` URL in `<{tag} {}>`: {}.",
        found.sink,
        found.runs.says()
    );
    report(cx, attribute, message);
}

/// Reports `message` at `attribute` through the type gate: a value written in place unless
/// TypeScript is known to reject the attribute, any other only where it is known to accept it.
fn report(cx: &mut CheckCx<'_, '_>, attribute: &JSXAttribute<'_>, message: String) {
    let diagnostic = cx.diagnostic(attribute.span, message, Vec::new());
    if in_place(attribute) {
        cx.report_unless_rejected(&REJECTED, attribute.span, diagnostic);
    } else {
        cx.report_where_accepted(&REJECTED, attribute.span, diagnostic);
    }
}

impl Runs {
    fn says(self) -> &'static str {
        match self {
            Runs::Followed => RUNS,
            Runs::Submitted => SUBMITS,
            Runs::Held => STORES,
        }
    }
}

/// A native element's attribute that may write a URL sink: the element's node, its tag, the
/// attribute's name as written and its span.
#[derive(Clone, Copy)]
struct Sinked<'s> {
    node: oxc_syntax::node::NodeId,
    tag: &'s str,
    name: &'s str,
    attribute: oxc_span::Span,
}

/// The first build (in [`builds`]' order) where `sinked` is the final writer of a URL sink and
/// writes a `javascript:` URL there (see the module documentation), with the sink and the
/// element's namespace in that build: a build `may_run` allows, whose output emits the
/// element, where the parser makes it in a namespace with that sink. `dynamic` judges a value
/// written at run time in a mode.
fn live_sink(
    cx: &CheckCx<'_, '_>,
    render: Render<'_>,
    sinked: &Sinked<'_>,
    may_run: impl Fn(modes::Mode) -> bool,
    unchecked: bool,
    dynamic: &dyn Fn(&Sink, Mode) -> bool,
) -> Option<(String, Namespace)> {
    // Whether a client build renders the element (with another writer winning there).
    let mut client_renders = false;
    let server_known = cx.render_config().server_render.known().copied() == Some(true);
    for (build, mode) in builds(cx) {
        if !may_run(build) {
            continue;
        }
        if render.emitted(sinked.node, mode) != Some(true) {
            continue;
        }
        // An element the client renders without the URL (a mode-kept writer: `prop:href`
        // beside `href`) holds it only in the server's markup. Report that only where the host
        // says a server renders: an unknown one may be a client-only project (an ordinary Vite
        // SPA, whose config the CLI does not read), where the URL is never held.
        if build == modes::Mode::Server && client_renders && !server_known {
            continue;
        }
        if build == modes::Mode::Client {
            client_renders = true;
        }
        let Some(namespace) = render.namespace(sinked.node, mode) else {
            continue;
        };
        let Some(sink) = url_sink(namespace, sinked.tag, sinked.name) else {
            continue;
        };
        if writes_script_url(render, sinked, namespace, mode, unchecked, dynamic) {
            return Some((sink, namespace));
        }
    }
    None
}

/// A render site's attribute `<Link to="javascript:x" />` whose component writes the prop
/// unchanged into a native URL sink (`function Link(props) { return <a href={props.to} />; }`,
/// #80 item 1): reported at the site's attribute, where the URL is written and where
/// TypeScript judges it against the component's props (see the module documentation,
/// "Forwarded by a component").
fn forwarded(
    cx: &mut CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    component: &oxc_ast::ast::IdentifierReference<'_>,
) {
    // The cheap gates first, with no fact: the tag names a binding of this module, and an
    // attribute's value may be a script URL by its own text ([`site_shape_may_be_script`]);
    // then the call graph (the component's identity, its sites, its parameter), and only then
    // the constants.
    let Some(symbol) = component
        .reference_id
        .get()
        .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
    else {
        return;
    };
    let mut candidates: Vec<(&JSXAttribute<'_>, &str)> = Vec::new();
    for item in &element.opening_element.attributes {
        solid_kernel::work::tick();
        let JSXAttributeItem::Attribute(attribute) = item else {
            continue;
        };
        let JSXAttributeName::Identifier(key) = &attribute.name else {
            continue;
        };
        let key = key.name.as_str();
        // `children` a kept child may write instead; `ref` the compiler passes as a function.
        if key == "children" || key == "ref" || !site_shape_may_be_script(cx, attribute) {
            continue;
        }
        candidates.push((attribute, key));
    }
    if candidates.is_empty() {
        return;
    }
    let Some(id) = cx.calls().bound(symbol) else {
        return;
    };
    if !cx.calls().solid_jsx() || !cx.renders_alone(id) {
        return;
    }
    candidates.retain(|&(attribute, key)| {
        cx.props_may_forward(id, key) && site_may_be_script(cx, attribute)
    });
    if candidates.is_empty() {
        return;
    }
    // How many times each name is written at the site: one pass, for a site with a candidate.
    let mut names: rustc_hash::FxHashMap<&str, u32> = rustc_hash::FxHashMap::default();
    for item in &element.opening_element.attributes {
        solid_kernel::work::tick();
        if let JSXAttributeItem::Attribute(attribute) = item
            && let JSXAttributeName::Identifier(name) = &attribute.name
        {
            *names.entry(name.name.as_str()).or_default() += 1;
        }
    }
    for (attribute, key) in candidates {
        let twice = names.get(key).is_some_and(|&count| count > 1);
        forwarded_attribute(
            cx,
            element,
            component.name.as_str(),
            id,
            (attribute, key, twice),
        );
    }
}

fn forwarded_attribute(
    cx: &mut CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    component: &str,
    id: solid_semantic::calls::FnId,
    (attribute, key, twice): (&JSXAttribute<'_>, &str, bool),
) {
    // The props object reads this attribute at the key (its site's last writer, every key of
    // the site known), and the component writes it unchanged into native attributes.
    if !cx.prop_written_by(id, key, attribute.span) {
        return;
    }
    let forwards = cx.props_forwarded(id, key).to_vec();
    if forwards.is_empty() {
        return;
    }
    let Some(render) = cx.render() else {
        return;
    };
    let unchecked = cx.type_scope() == TypeScope::Unchecked;
    // A name written twice at the site is TypeScript's TS17001 where it checks the file.
    if !unchecked && twice {
        return;
    }
    let site = cx.reach(element.span);
    let mut found: Option<(String, String, Runs)> = None;
    for forward in &forwards {
        solid_kernel::work::tick();
        let (tag, name) = (forward.tag.as_str(), forward.name.as_str());
        if !URL_WORDS.iter().any(|word| {
            name.rsplit(':')
                .next()
                .is_some_and(|last| last.eq_ignore_ascii_case(word))
        }) {
            continue;
        }
        if cx.options.universal_tag(tag) || cx.render_config().dom_tag(tag) == Some(false) {
            continue;
        }
        // A spelling TypeScript rejects is its own error at the element.
        if !typed_url_attribute(tag, name) && !unchecked {
            continue;
        }
        let reach = cx.reach(forward.element_span);
        let sinked = Sinked {
            node: forward.element,
            tag,
            name,
            attribute: forward.attribute,
        };
        if let Some((sink, namespace)) = live_sink(
            cx,
            render,
            &sinked,
            // The site may run; the sink runs whenever the component's body does: no condition
            // the build leaves undecided between them, a component element's among them.
            |build| site.of(build).may_run() && reach.of(build) == modes::Run::Runs,
            unchecked,
            &|sink, mode| dynamic_script_url(cx, attribute, sink, mode),
        ) {
            found = Some((
                tag.to_owned(),
                sink.clone(),
                forwarded_runs(namespace, tag, &sink),
            ));
            break;
        }
    }
    let Some((tag, sink, runs)) = found else {
        return;
    };
    let message = format!(
        "A `javascript:` URL in `<{component} {key}>`, which writes it into `<{tag} {sink}>`: {}.",
        runs.says()
    );
    // Only where TypeScript is known to accept the attribute: the component's props type, not
    // a native attribute's `string`, judges a value even written in place.
    let diagnostic = cx.diagnostic(attribute.span, message, Vec::new());
    cx.report_where_accepted(&REJECTED, attribute.span, diagnostic);
}

/// [`runs`] for a sink whose element's other attributes are not read here (a forwarded
/// prop's): following it runs it only where the catalog says so and no other attribute of the
/// element can leave it inert (not an `<iframe src>`, a form's `action` or a `formaction`);
/// else held, which is true of every attribute this rule reports.
fn forwarded_runs(namespace: Namespace, tag: &str, sink: &str) -> Runs {
    if runs_url(namespace, tag, sink) && !matches!(sink, "src" | "action" | "formaction") {
        Runs::Followed
    } else {
        Runs::Held
    }
}

/// Whether a render site's attribute may pass a script URL by its own text, before any fact: a
/// string written in place that is one; else, through parentheses, TypeScript's wrappers, the
/// branches of a conditional or a logical operator and the left operand of a `+`, a string or
/// a template whose start leaves the scheme open or makes it `javascript:`, or a name or a
/// static member (a constant's value, which [`site_may_be_script`] then asks the constants
/// for) in a module whose text holds `script:` at all
/// ([`CheckCx::mentions_script`]). A gate only: what is reported is decided by the constants.
fn site_shape_may_be_script(cx: &CheckCx<'_, '_>, attribute: &JSXAttribute<'_>) -> bool {
    // A `javascript:` URL, past the C0 controls and spaces the URL parser strips (tabs and
    // newlines among them), starts with a `j`: anything else is rejected at its first
    // character (markup only turns U+0000 into U+FFFD, which no scheme starts with). Then the
    // scheme's own test.
    let first = |text: &str| text.trim_start_matches(|c: char| c <= ' ').chars().next();
    let open = |text: &str| match first(text) {
        None => true,
        Some('j' | 'J') => {
            scheme_prefix(text) != Prefix::Other
                || scheme_prefix(&markup_value(text)) != Prefix::Other
        }
        Some(_) => false,
    };
    let script = |text: &str| {
        matches!(first(text), Some('j' | 'J'))
            && (is_javascript_url(text) || is_javascript_url(&markup_value(text)))
    };
    if let Some(text) = literal_text(attribute) {
        return script(&text);
    }
    let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
        return false;
    };
    let Some(expression) = container.expression.as_expression() else {
        return false;
    };
    // Each part with whether it starts a longer string (a `+`'s left operand): then a start
    // that leaves the scheme open may still make it, else the part is the whole value.
    let mut pending: Vec<(&Expression<'_>, bool)> = vec![(expression, false)];
    while let Some((expression, starts)) = pending.pop() {
        solid_kernel::work::tick();
        match expression {
            Expression::ParenthesizedExpression(inner) => pending.push((&inner.expression, starts)),
            Expression::TSAsExpression(inner) => pending.push((&inner.expression, starts)),
            Expression::TSSatisfiesExpression(inner) => pending.push((&inner.expression, starts)),
            Expression::TSNonNullExpression(inner) => pending.push((&inner.expression, starts)),
            Expression::TSTypeAssertion(inner) => pending.push((&inner.expression, starts)),
            Expression::ConditionalExpression(conditional) => {
                pending.push((&conditional.consequent, starts));
                pending.push((&conditional.alternate, starts));
            }
            Expression::LogicalExpression(logical) => {
                pending.push((&logical.left, starts));
                pending.push((&logical.right, starts));
            }
            Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
                pending.push((&binary.left, true));
            }
            Expression::StringLiteral(literal) => {
                // A string a `&str` cannot hold (a lone surrogate) is no URL the rule judges.
                let Some(text) = literal.value.as_str() else {
                    continue;
                };
                if if starts { open(text) } else { script(text) } {
                    return true;
                }
            }
            Expression::TemplateLiteral(template) => {
                let start = template.quasis.first().map_or("", |quasi| {
                    quasi
                        .value
                        .cooked
                        .as_ref()
                        .and_then(|cooked| cooked.as_str())
                        .unwrap_or(quasi.value.raw.as_str())
                });
                let whole = template.expressions.is_empty() && !starts;
                if if whole { script(start) } else { open(start) } {
                    return true;
                }
            }
            Expression::Identifier(_) | Expression::StaticMemberExpression(_)
                if cx.mentions_script() =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Whether a render site's attribute passes a value the constants judge may be a `javascript:`
/// URL: a string written in place that is one (as written, or as markup makes it), or a result
/// leaf known to be one or whose known start decides it. Stricter than [`may_be_script`]: a
/// prop is passed at run time, never folded by the compiler into a template.
fn site_may_be_script(cx: &CheckCx<'_, '_>, attribute: &JSXAttribute<'_>) -> bool {
    use solid_semantic::values::{Const, Value};
    let script = |text: &str| is_javascript_url(text) || is_javascript_url(&markup_value(text));
    if let Some(text) = literal_text(attribute) {
        return script(&text);
    }
    let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
        return false;
    };
    let Some(expression) = container.expression.as_expression() else {
        return false;
    };
    let values = cx.values();
    let scoping = &cx.facts.scoping;
    let mut may = false;
    values.each_leaf(scoping, expression, |leaf_expression, leaf| {
        if may {
            return;
        }
        may = match &leaf.value {
            Value::Known(_) | Value::OneOf(_) => leaf.value.candidates().is_some_and(|values| {
                values
                    .iter()
                    .any(|value| matches!(value, Const::String(text) if script(text)))
            }),
            Value::Dynamic(_) => values
                .prefix(scoping, leaf_expression)
                .is_some_and(|start| {
                    scheme_prefix(&start) == Prefix::JavaScript
                        || scheme_prefix(&markup_value(&start)) == Prefix::JavaScript
                }),
            Value::Unknown => false,
        };
    });
    may
}

/// What following the URL in `sink` (a content attribute, lowercase) of `element` does, as far
/// as the message may say (F2: only what is always true of the code). Where the catalog says
/// following it runs it (`solid_html::url::runs_url`), the element's own attributes may still
/// leave it inert:
///
/// - `<iframe src>` beside a `srcdoc` (it wins: the frame never loads `src`) or a `sandbox`
///   (a sandbox without `allow-scripts` runs no `javascript:` URL), in any spelling or value:
///   held;
/// - a form submitted with the `dialog` method closes a dialog and navigates nowhere: a
///   `<form action>` beside a `method`, a `formaction` beside a `formmethod`, that is not
///   written as a string naming `get` or `post`: held;
/// - `formaction` runs only when the element submits a form, which needs a form owner and a
///   type that submits: said as such ([`SUBMITS`]); a `<button>` whose every `type` is a
///   string other than `submit` (`button`, `reset`), or an `<input>` whose `type` is not
///   provably `submit` or `image` (none is a text field): held.
///
/// Any other doubt says less, never more: the held message is true of every attribute this
/// rule reports. One pass over the element's attributes, for a report only.
fn runs(element: &JSXElement<'_>, namespace: Namespace, tag: &str, sink: &str) -> Runs {
    if !runs_url(namespace, tag, sink) {
        return Runs::Held;
    }
    let iframe = sink == "src";
    let submits = sink == "formaction";
    // The attribute that may pick the `dialog` method.
    let method = match sink {
        "action" => Some("method"),
        "formaction" => Some("formmethod"),
        _ => None,
    };
    if !iframe && method.is_none() {
        return Runs::Followed;
    }
    // The `type`s written on the element (lowercase, ASCII white space trimmed), `None` for one
    // not written as a string.
    let mut types: Vec<Option<String>> = Vec::new();
    for item in &element.opening_element.attributes {
        solid_kernel::work::tick();
        let JSXAttributeItem::Attribute(attribute) = item else {
            return Runs::Held;
        };
        let word = match &attribute.name {
            JSXAttributeName::Identifier(name) => name.name.as_str(),
            JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
        };
        if iframe && (word.eq_ignore_ascii_case("srcdoc") || word.eq_ignore_ascii_case("sandbox")) {
            return Runs::Held;
        }
        let text = || {
            literal_text(attribute).map(|text| {
                text.trim_matches(|c: char| c.is_ascii_whitespace())
                    .to_ascii_lowercase()
            })
        };
        if method.is_some_and(|method| word.eq_ignore_ascii_case(method))
            && !text().is_some_and(|text| text == "get" || text == "post")
        {
            return Runs::Held;
        }
        if submits && word.eq_ignore_ascii_case("type") {
            types.push(text());
        }
    }
    if !submits {
        return Runs::Followed;
    }
    let submitting = |kinds: &[&str]| {
        !types.is_empty()
            && types
                .iter()
                .all(|kind| kind.as_deref().is_some_and(|kind| kinds.contains(&kind)))
    };
    let held = match tag {
        // A `<button>`'s missing or invalid type is `submit`.
        "button" => {
            !types.is_empty()
                && types.iter().all(|kind| {
                    kind.as_deref()
                        .is_some_and(|kind| kind == "button" || kind == "reset")
                })
        }
        _ => !submitting(&["submit", "image"]),
    };
    if held { Runs::Held } else { Runs::Submitted }
}

/// Whether `attribute`, the URL sink's final writer in `mode` (see the module documentation),
/// writes a `javascript:` URL there.
fn writes_script_url(
    render: Render<'_>,
    sinked: &Sinked<'_>,
    namespace: Namespace,
    mode: Mode,
    unchecked: bool,
    dynamic: &dyn Fn(&Sink, Mode) -> bool,
) -> bool {
    let Sinked {
        node,
        tag,
        name,
        attribute,
    } = *sinked;
    let (Some(writers), Some(effective)) =
        (render.writers(node, mode), render.effective(node, mode))
    else {
        return false;
    };
    let sink = Sink::attribute(name, tag);
    let writers = writers.of(&sink);
    let Some(winner) = writers.winner else {
        return false;
    };
    let Some(written) = effective.attributes.get(winner) else {
        return false;
    };
    if written.span != attribute {
        return false;
    }
    // A name written twice is TypeScript's TS17001 where it checks the file; another spelling
    // of the sink beside it (`prop:href` beside `href`) is not, and a mode that keeps this one
    // (the server's markup omits `prop:`) is the writers' answer.
    if !unchecked
        && writers.planned.iter().any(|&other| {
            other != winner
                && effective
                    .attributes
                    .get(other)
                    .is_none_or(|other| other.name == name)
        })
    {
        return false;
    }
    // A spelling that lands in the sink: a `prop:` IDL name the catalog knows (checked by the
    // caller); a case variant on an HTML element in a file TypeScript does not check; SVG's
    // `xlink:href`, which is the XLink sink itself (the parser's foreign attribute, the
    // runtime's `setAttributeNS`), there too (TypeScript rejects it: TS2322).
    let lands = name.starts_with("prop:")
        || (namespace == Namespace::Html && !name.contains(':') && unchecked)
        || (namespace == Namespace::Svg && name == "xlink:href" && unchecked);
    let mut allowed = Reasons::REF_MAY_WRITE | Reasons::DIRECTIVE;
    if lands {
        allowed |= Reasons::ALIAS;
    }
    if !writers.reasons.without(allowed).is_empty() {
        return false;
    }
    // Markup: what the HTML parser reads (the server's, a hydrating client's adopted element).
    let markup = mode.server() || mode == Mode::DomHydratable;
    written.writes.iter().any(|write| match &write.value {
        WriteValue::Text(text) | WriteValue::Folded(Confident::Str(text)) => {
            if write.path == WritePath::Template || markup {
                is_javascript_url(&markup_value(text))
            } else {
                is_javascript_url(text)
            }
        }
        WriteValue::Dynamic { .. } => dynamic(&sink, mode),
        WriteValue::Folded(_) | WriteValue::Bare | WriteValue::Nullish => false,
    })
}

/// Whether a value written at run time may be a `javascript:` URL in `mode`: one of its result
/// leaves is, as printed (a value the constants know) or by its known start alone.
fn dynamic_script_url(
    cx: &CheckCx<'_, '_>,
    attribute: &JSXAttribute<'_>,
    sink: &Sink,
    mode: Mode,
) -> bool {
    let values: &Values = cx.values();
    let scoping = &cx.facts.scoping;
    let container = match &attribute.value {
        Some(JSXAttributeValue::ExpressionContainer(container)) => container,
        // A render site's string, passed as a prop and written at run time where the
        // component forwards it (a native element's string is the render facts' write): its
        // text as the transform decodes it.
        Some(value @ JSXAttributeValue::StringLiteral(_)) => {
            return match print(sink, mode, &values.of_attribute(scoping, value)) {
                Printed::Text(text) => is_javascript_url(&text),
                Printed::OneOf(texts) => texts.iter().flatten().any(|text| is_javascript_url(text)),
                Printed::Absent | Printed::Unknown(_) => false,
            };
        }
        _ => return false,
    };
    let Some(expression) = container.expression.as_expression() else {
        return false;
    };
    let mut found = false;
    values.each_leaf(scoping, expression, |leaf_expression, leaf| {
        if found {
            return;
        }
        // A fold that rests on a built-in a program may replace (`String(x)`, `.join()`) is
        // no proof (the compiler's own folding is the render facts' write, not this).
        if values.relies_on_builtins(leaf_expression) {
            return;
        }
        if leaf.value.candidates().is_some() {
            found = match print(sink, mode, &leaf.value) {
                Printed::Text(text) => is_javascript_url(&text),
                Printed::OneOf(texts) => texts.iter().flatten().any(|text| is_javascript_url(text)),
                Printed::Absent | Printed::Unknown(_) => false,
            };
            return;
        }
        let Some(start) = values.prefix(scoping, leaf_expression) else {
            return;
        };
        if values.relies_on_builtins(leaf_expression) {
            return;
        }
        // The client writes the string as it is; the server's markup is parsed (a hydrating
        // client keeps it: both must decide).
        let raw = scheme_prefix(&start) == Prefix::JavaScript;
        let parsed = scheme_prefix(&markup_value(&start)) == Prefix::JavaScript;
        found = match mode {
            Mode::Dom => raw,
            Mode::Ssr | Mode::SsrHydratable => parsed,
            Mode::DomHydratable => raw && parsed,
            Mode::Universal => false,
        };
    });
    found
}

/// Whether the attribute's value may be a `javascript:` URL, before any planning: a string
/// written in place that is one (as written, or as markup makes it); else a result leaf the
/// constants know to be one, whose known start decides it, or that the compiler may fold where
/// the constants do not (a `let` or `var` nothing writes, `Source::Binding`; an answer they do
/// not give). A leaf the constants know is something else (a member read, a call, a prop) is
/// not. Only a gate: what is reported is decided from the render facts' writes.
fn may_be_script(cx: &CheckCx<'_, '_>, attribute: &JSXAttribute<'_>) -> bool {
    use solid_semantic::values::{Const, Source, Value};
    let script = |text: &str| is_javascript_url(text) || is_javascript_url(&markup_value(text));
    if let Some(text) = literal_text(attribute) {
        return script(&text);
    }
    let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
        return false;
    };
    let Some(expression) = container.expression.as_expression() else {
        return false;
    };
    let values = cx.values();
    let scoping = &cx.facts.scoping;
    let mut may = false;
    values.each_leaf(scoping, expression, |leaf_expression, leaf| {
        if may {
            return;
        }
        may = match &leaf.value {
            Value::Known(_) | Value::OneOf(_) => leaf.value.candidates().is_some_and(|values| {
                values
                    .iter()
                    .any(|value| matches!(value, Const::String(text) if script(text)))
            }),
            Value::Dynamic(Source::Binding | Source::Mixed) | Value::Unknown => true,
            Value::Dynamic(_) => values
                .prefix(scoping, leaf_expression)
                .is_some_and(|start| {
                    scheme_prefix(&start) == Prefix::JavaScript
                        || scheme_prefix(&markup_value(&start)) == Prefix::JavaScript
                }),
        };
    });
    may
}

/// The text of a value written in place as a string, when that is its whole value: a string
/// attribute's, its character references decoded by the transform's own decoder (the one the
/// constants and the render facts read: `solid_semantic::entities`; only when it holds an `&`),
/// or a string literal's in braces. No fact is built for it: the gate runs on every candidate.
fn literal_text<'a>(attribute: &'a JSXAttribute<'_>) -> Option<std::borrow::Cow<'a, str>> {
    match attribute.value.as_ref()? {
        JSXAttributeValue::StringLiteral(literal) => {
            let text = literal.value.as_str()?;
            Some(if text.contains('&') {
                std::borrow::Cow::Owned(solid_semantic::entities::decode_jsx_attribute_entities(
                    text,
                ))
            } else {
                std::borrow::Cow::Borrowed(text)
            })
        }
        JSXAttributeValue::ExpressionContainer(container) => match &container.expression {
            JSXExpression::StringLiteral(literal) => {
                Some(std::borrow::Cow::Borrowed(literal.value.as_str()?))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether the attribute's value is one TypeScript types `string` by construction: a string
/// attribute, or in braces a string, a template, a `+` whose leftmost operand is a string or a
/// template, or a conditional whose branches are all such (parentheses and `as` aside: `as`
/// may claim another type, so it is not one).
fn in_place(attribute: &JSXAttribute<'_>) -> bool {
    let expression = match &attribute.value {
        Some(JSXAttributeValue::StringLiteral(_)) => return true,
        Some(JSXAttributeValue::ExpressionContainer(container)) => match &container.expression {
            JSXExpression::EmptyExpression(_) => return false,
            expression => match expression.as_expression() {
                Some(expression) => expression,
                None => return false,
            },
        },
        _ => return false,
    };
    let mut pending: Vec<&Expression<'_>> = vec![expression];
    while let Some(mut expression) = pending.pop() {
        solid_kernel::work::tick();
        loop {
            match expression {
                Expression::ParenthesizedExpression(inner) => expression = &inner.expression,
                Expression::BinaryExpression(binary)
                    if binary.operator == BinaryOperator::Addition =>
                {
                    expression = &binary.left;
                }
                _ => break,
            }
        }
        match expression {
            Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => {}
            Expression::ConditionalExpression(conditional) => {
                pending.push(&conditional.consequent);
                pending.push(&conditional.alternate);
            }
            _ => return false,
        }
    }
    true
}
