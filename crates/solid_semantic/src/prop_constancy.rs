//! Per-prop constancy (facts-gaps F12, L7): for a component this module alone renders, whether
//! a prop holds the same value at every render site, so that nothing a component reads from its
//! props object at that key can ever change.
//!
//! Question: may `props.key` of the component `id` read a different value later than when it
//! was first read? Answer: [`Constancy::Constant`] (never, at any site), or
//! [`Constancy::Unknown`] with the reason ([`Unproven`]): the props premise ("a component's
//! props may change") stays.
//!
//! Underneath, what each render site passes at a key (research C1, [`PropConstancy::values`]):
//! one [`SiteValue`] per site, `Constant`, `Plain` (a data property the compiler writes),
//! `Getter { fresh }` or `Unknown(why)`; whether one site passes the same binding at two keys
//! ([`PropConstancy::aliased`]); and whether a method of the props (`props.f()`, the props
//! object its `this`) is inert ([`PropConstancy::inert_method`]). [`PropConstancy::prop`] is
//! every site's value `Constant` or `Plain`.
//!
//! # The confident core
//!
//! `Constant` needs **every render site visible** and **every value proven constant**; one site
//! not seen, or one value not proven, is `Unknown`.
//!
//! - **Every render site is one this module shows**, of one of four kinds; every site of the
//!   function must be seen, and each sees the props object it passes:
//!   - **a tag naming its binding** ([`Calls::rendered`] is [`Rendered::Written`]: every
//!     [`Calls::sites`] entry a [`Role::Render`] tag or a direct call below), each tag found
//!     by this fact's walk matched to a site by its name's span, the counts agreeing;
//!   - **a direct call of its binding** (`Card({ title: "static" })`, audit 3 FP-3: a
//!     [`SiteKind::Call`] site): the call's first argument an object literal of data
//!     properties at static keys (no getter, setter, method, spread, computed key or
//!     `__proto__`), each value constant (the caller's `constant`). The literal is the
//!     parameter, a fresh object nothing else holds, so each key holds that constant (absent:
//!     `undefined`). Any other call (a value not proven constant, another argument, `?.()`,
//!     `.call`, `new`, through an alias) is a site not matched: `Unknown`;
//!   - **a row callback of its binding** (`ROWS.map(Row)`, FP-3), a function of one parameter
//!     (its third argument would be the array, whose other rows it could write): one argument, the callee
//!     `.map` of a `const` whose initializer is an array literal of primitive literals and of
//!     object literals of constants as above (holes allowed, no spread), every use of that
//!     array such a call for this one function. Each row is then one of those literals, which
//!     nothing else can reach or write. The realm's `Array.prototype.map` is assumed intact,
//!     as [`Calls`] assumes the realm's built-ins. The same rows given to Solid's `<For>`
//!     (proven, [`Calls::component`]): `<For each={ROWS}>{Row}</For>`, `each` the `const`'s
//!     identifier, the binding the one child the transform keeps, no spread (#161);
//!   - **a member tag** (`<icons.Close size={16} />`, FP-4): the function is a function literal
//!     at a static key of a `const` object literal, [`Calls::function_use`] proves it rendered
//!     only (every use of the object followed, so nothing replaces `o.k`, never called, never
//!     escaping: a closing tag or a `<Dynamic>`/`createComponent` use does), and every use of
//!     the object is one of the member tags the walk saw or a read that passes nothing on.
//!
//!   Every use of the function's binding must be one of these (or a closing tag's name,
//!   `typeof`): the call graph keeps a function's first escape only ([`Escape::Other`] for a
//!   closing tag, [`Escape::Passed`] for a row callback), so the walk checks each use. An
//!   exported, stored, aliased, otherwise passed, `<Dynamic>`- or `createComponent`-rendered
//!   function stays `Unknown`: its render sites in other modules, or the props another caller
//!   builds, are not seen (a later, cross-module fact).
//! - **No tag can supply an unknown key**: a spread attribute (`{...rest}`) makes every prop of
//!   the component unknown ([`Unproven::Spread`]), except a spread of an object literal whose
//!   every property is a plain data property at a static key other than `__proto__` (no getter,
//!   no method, no computed key, no spread inside): each of its keys counts as an attribute;
//!   and (audit 3 FP-4) a spread of a `const` whose initializer is such a literal with every
//!   value constant, every use of that `const` a spread at this component's tags (no other
//!   reference: nothing else reads, writes or hands it on, so no other component's code can
//!   write it either): each of its keys counts as an attribute holding that constant. A `ref`
//!   key never counts.
//!   A namespaced attribute (`on:click`, `prop:x`, `attr:x`) makes every prop unknown too
//!   ([`Unproven::Namespaced`]): its key is the compiler's choice.
//! - **At every tag, the prop's value never changes for that instance**: the compiler passes it
//!   as a plain data property (`{ key: value }`, never `get key() { … }`), or its value is
//!   constant; or the key is **absent at every tag** (absent is the constant `undefined`).
//!   - **Plain** is the compiler's own decision ([`JsxFacts`], the classification the render
//!     plan reads for a component's prop, with its own test: `Dynamic::is_dynamic(true,
//!     true)`): an expression with no call, member access, `in` test, tagged template or JSX
//!     outside a nested function (an identifier such as a keyed `<For>` item, a `<Show keyed>`
//!     parameter or a forwarded `ctx={ctx}`; an object or array literal of such; a function),
//!     or one the static marker marks (`/*@static*/ o.item`, the analysis options' marker), is
//!     written `key: value`, evaluated once when the tag runs, in every mode (DOM, SSR,
//!     universal, dynamic, hydratable, dev). The props object then holds that value for the
//!     component's life, however the binding it was read from changes later. A build reading
//!     another marker passes a marked value as a getter, which this fact then calls plain: a
//!     report lost, never one added.
//!   - **Constant**: a string attribute, an attribute without a value (`true`), or an
//!     expression whose value the evaluation fact proves never changes
//!     ([`Reruns::never_changes`](crate::evaluation::Reruns::never_changes): a literal, a
//!     binding the constants fold, a module or imported constant, closed data no code writes,
//!     a `const` holding one of several values chosen when it was initialized: the caller's
//!     `constant`), passed as a getter or not (a getter evaluates it again, to the same value).
//!
//!   A `ref` attribute never counts (the compiler passes a function that assigns), nor does an
//!   element or a fragment given as a value (a getter: each read builds new nodes).
//! - **A key given twice at a site** (an attribute written again, a literal spread or a spread
//!   `const` giving it too, a call's literal naming it twice): the props object reads its
//!   **last writer in source order** (Solid 2.0.4's `merge` reads the right-most source that
//!   defines the key, `undefined` or not; an object literal keeps its last property), and only
//!   that value counts. A spread `const` giving a key after an attribute hides the attribute;
//!   an attribute after it hides the `const`'s key at that site (its keys count once per
//!   component, those some site reads). A site spreading two `const` literals that share a key,
//!   or more than [`SITE_CONSTS`] different ones, hides every key ([`Unproven::Spread`]).
//! - **A `__proto__` attribute** hides every key at its site ([`Unproven::Prototype`]): the
//!   official compiler makes it the props object's prototype (any key may then read it, or run
//!   its getters with the props object as `this`), another compiler an own property. Inside a
//!   literal spread, a spread `const` or a direct call's literal, `__proto__` is no static key
//!   ([`static_key`]): the spread or the call is not followed.
//! - **A frozen literal's member** (`f={o.m}`, `const o = Object.freeze({ m() { … } })`, the
//!   realm's `Object`): a getter reading an own data property (a value or a method, never an
//!   accessor, no spread, computed key, `__proto__` or key written twice) of an object frozen
//!   before any read of `o` is constant.
//! - **`children`** is a prop too, written as the emitters write it (DOM, SSR and both
//!   hydratable modes alike), over the children the transform keeps
//!   ([`component_child_kept`](crate::jsx::component_child_kept): a whitespace run with a line
//!   break, `{}` and `{/* … */}` dropped): none passes no `children` (an attribute keeps the
//!   key); one text child, `children: "text"` (constant); one expression or spread child
//!   (`{...value}`) the render plan finds static, `children: value` (plain, as for an
//!   attribute), else a getter returning it; one element, fragment or component, a getter
//!   building it; several, text only included (`A{/* c */}B`), a getter building a new array at
//!   each read (`Getter { fresh: true }`, never stable). A `children` attribute is an attribute
//!   like any other, the children after it.
//! - **A spread of an object literal** whose every property is a plain data property at a
//!   static key: its properties count as attributes. When the compiler passes the whole literal
//!   plain (no call, member access, … in it: `Dynamic::is_dynamic(false, false)`, the render
//!   plan's test for a spread), the props object reads its properties from that one object,
//!   so each one counts; otherwise the literal is behind a function evaluated at each read
//!   (`mergeProps(() => ({ … }))`), and only a constant value counts.
//!
//! Neither "plain" nor "constant" says anything of the members of the value: a plain object
//! passed down keeps its identity while its fields change (a store row, a context object). The
//! readers ask only whether `props.key` itself reads the same value (`crate::snapshots`: a
//! member of a prop's value is never a source).
//!
//! A key passed at some tags and absent at others is constant when every value passed is: each
//! render of the component reads one fixed value at the key (the props object's keys are fixed
//! per tag). Constant means the value a read returns is the same at every read of one render,
//! not that every render gets the same value: `<Label text="a" />` and `<Label text="b" />`
//! render two components, each of which never sees a change.
//!
//! `merge(defaults, props)` and `omit(props, …)` are the reader's: a merged key is constant when
//! both the default and every site's value are (`crate::snapshots::Captures::props_constant`).
//!
//! # Site values (research C1)
//!
//! [`PropConstancy::values`] lists, for a component whose every render site is seen, one
//! [`SiteValue`] per site (tags and direct calls in source order, member tags, then row
//! callbacks), the key's last writer there: a site that does not pass the key passes
//! `undefined` ([`SiteValue::Constant`]; a key `Object.prototype` holds reads the prototype's
//! value, constant too); a site that spreads anything but an object literal written there
//! (a spread `const` too: a lone spread passes the module's object itself, which code the
//! site does not show may write through the props), or has a namespaced or `__proto__`
//! attribute, is [`SiteValue::Unknown`] at every key, omitted keys included; any site not seen
//! makes the whole answer `Err(Unproven::Sites)`. A value is [`SiteValue::Plain`] when the
//! compiler writes it as a data property (the JSX facts' decision, the evaluation fact not
//! asked), else [`SiteValue::Constant`] when the caller's `constant` or a frozen literal
//! proves it, else [`SiteValue::Getter`], `fresh` when a read may return a new object (it
//! builds one, [`builds_object`], or reads a member or a global, whose getter may), never when
//! [`PropConstancy::stable`] proves it the same object at every read until a reactive write
//! (a bare read of a signal holding a value, or such reads and constants combined by operators
//! that run no code: `!closed()`, `mode() === "edit"`, `on() ? "a" : "b"`).
//!
//! [`PropConstancy::aliased`] is [`Aliasing::Shared`] when some site passes the same binding at
//! both keys, [`Aliasing::Disjoint`] when at every site one of them is a primitive, or absent
//! and no key `Object.prototype` holds, and [`Aliasing::Unknown`] otherwise (two bindings may
//! hold one object; a member, a call or a literal may hold the other's object; an absent
//! inherited key reads the prototype's value, `Object.prototype.toString` at another key).
//!
//! [`PropConstancy::constant`] is the one primitive every site passes at a key: at each site
//! the key's last writer is a value the module's constants know ([`Values::of`]'s `Known`, asked
//! of a literal, an untagged template, an operator's result or a binding's identifier, at walk
//! time; never an array, never through a replaceable built-in), or the key is absent
//! (`undefined`, unless `Object.prototype` holds it), all the same (`Object.is`); `None` for a
//! site hiding its keys or spreading a `const`, a row callback, or any site not seen.
//!
//! [`PropConstancy::inert_method`] (for `props.f()`, which hands the props object on as `this`):
//! at every site the key is absent, a primitive, an arrow function, or a non-arrow function
//! literal or frozen literal's method whose code names neither `this`, `super` nor `arguments`
//! (the walk marks the innermost non-arrow function around each: an arrow's marks the function
//! around it, a class body's too), of no parameter, not `async` nor a generator, returning
//! nothing or a constant in its one statement: the call hands the object on to nothing and
//! returns the same value at every call (`() => count()` is not inert: the readers keep
//! reporting it). Never a key `Object.prototype` holds (`__defineGetter__` writes its `this`).
//!
//! # Cost
//!
//! Built once per module, on first use, by a consumer about to report on the props premise (a
//! rule never asks before its own cheaper checks passed). When no function qualifies, nothing is
//! walked. Otherwise one walk of the module (its calls looked up by their callee's binding, a
//! hash lookup; the declarators of `const` objects holding a member-tag function), and a
//! second one only when a tag spreads a `const`, a row callback maps one or a tag passes a
//! `const`'s member, which reads only those declarators. Each site's summary is kept until
//! then, and added once: each key's last writer found by one hash map per site; a `const`
//! spread many times at a site counted once there, each attribute checked against at most
//! [`SITE_CONSTS`] later literals (a hash lookup each), each pair of literals checked for a
//! shared key once per module (over the smaller), each literal's keys written again kept as an
//! intersection over the sites (no larger than the last site's attributes) and its keys added
//! once per component. Each binding's uses are scanned once (the spread or mapped `const`s,
//! the member tags' objects, each qualifying function's binding). Then attributes of the
//! qualifying components' tags only:
//! one map entry per (component, key) (keys inline up to 24 bytes). Whether a value is plain is
//! a lookup in the JSX facts (computed once per module, by node), asked before the evaluation
//! fact. Answers are hash lookups; [`PropConstancy::values`] and [`PropConstancy::aliased`] are
//! linear in the component's sites and the values passed at the keys asked.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_str::CompactStr;
use rustc_hash::{FxHashMap, FxHashSet};

use oxc_semantic::Scoping;
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;

use crate::calls::{Calls, Escape, FnId, Role, SiteKind, UseKind};
use crate::jsx::JsxFacts;
use crate::values::{Const, Value, Values};

/// Whether a prop never changes (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Constancy {
    /// The same value at every read, at every render site.
    Constant,
    /// Not proven, and why.
    Unknown(Unproven),
}

impl Constancy {
    pub fn is_constant(self) -> bool {
        self == Constancy::Constant
    }
}

/// Why a prop is not proven constant ([`Constancy::Unknown`]), why a site's value at a key is
/// not known ([`SiteValue::Unknown`]), or why two keys are not proven disjoint
/// ([`Aliasing::Unknown`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unproven {
    /// Some render site is not seen: the function is exported, passed on, stored, called,
    /// rendered through an alias, `<Dynamic>` or `createComponent`, unused, or the module is
    /// opaque.
    Sites,
    /// A tag spreads an object whose keys are not proven.
    Spread(Span),
    /// A tag has a namespaced attribute.
    Namespaced(Span),
    /// A tag passes a value at the key as a getter, and the value is not proven constant: the
    /// first one found.
    Changing(Span),
    /// A site has a `__proto__` attribute: the compilers disagree on what it does (the
    /// official one sets the props object's prototype, so any key may read the prototype's
    /// value or run its getter; another may write an own property), so every key there is
    /// unknown.
    Prototype(Span),
    /// A key `Object.prototype` holds (`toString`, `constructor`, …) that some site does not
    /// pass: the props object reads the prototype's value there, which another key may hold too
    /// ([`PropConstancy::aliased`]).
    Inherited,
    /// A site passes at the key a value this fact does not classify: `ref` (the compiler passes
    /// a function that assigns), an empty expression.
    Value(Span),
    /// A row callback's site (`ROWS.map(Row)`, `<For each={ROWS}>{Row}</For>`): every row's
    /// value is a constant, but which bindings the rows hold is not kept
    /// ([`PropConstancy::aliased`]).
    Rows,
    /// A site passes at both keys values not proven to be different objects
    /// ([`PropConstancy::aliased`]): neither is absent or a primitive, and they are not the
    /// same binding.
    Distinct(Span),
}

impl Unproven {
    fn span(self) -> Option<Span> {
        match self {
            Unproven::Sites | Unproven::Rows | Unproven::Inherited => None,
            Unproven::Spread(span)
            | Unproven::Namespaced(span)
            | Unproven::Changing(span)
            | Unproven::Prototype(span)
            | Unproven::Value(span)
            | Unproven::Distinct(span) => Some(span),
        }
    }
}

/// What one render site passes at a key (research C1, [`PropConstancy::values`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteValue {
    /// The same value at every read: nothing (`undefined`), a string, an attribute without a
    /// value (`true`), a constant (the caller's `constant`), an own data property of a frozen
    /// `const` literal (`o.m`, `const o = Object.freeze({ m() {} })`), text children, a row's
    /// value; passed plain or as a getter (a getter evaluates it again, to an equal value).
    Constant,
    /// A data property the compiler writes (`key: value`), evaluated once when the tag runs,
    /// whose value is not proven constant: the props object holds it for the component's life.
    Plain,
    /// A getter the compiler writes (`get key() { return value; }`), evaluated again at each
    /// read, whose value is not proven constant. `fresh`: evaluating it may build a new object
    /// at each read (an object or array literal, a function, a call, `new`, a regular
    /// expression, JSX: [`builds_object`]; or a member read or a global's, which may run a
    /// getter that builds one: `get item() { return {}; }`); otherwise each read returns what
    /// it reads (a binding of the module, an operator's result). Never fresh where
    /// [`PropConstancy::stable`] proves the getter the same object at every read until a
    /// reactive write (a bare read of a signal holding a value, `box()`, or such reads combined
    /// by operators that run no code, `!closed()`). Not fresh is not the same value: `next() *
    /// 1` is a new number at each read.
    Getter { fresh: bool },
    /// Not known at this site, and why: a spread or a namespaced attribute that hides every key
    /// ([`Unproven::Spread`], [`Unproven::Namespaced`]; any spread of a binding, in
    /// [`PropConstancy::values`]), a `__proto__` attribute ([`Unproven::Prototype`]), `ref` or
    /// an empty expression ([`Unproven::Value`]).
    Unknown(Unproven),
}

/// Whether one render site passes the same binding at two keys ([`PropConstancy::aliased`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aliasing {
    /// At every site, one of the keys is absent or holds a primitive: no object read at one key
    /// is the one read at the other.
    Disjoint,
    /// Some site passes the same binding at both keys (`<C a={x} b={x} />`): the attribute at
    /// the second key.
    Shared(Span),
    /// Not proven either way, and why.
    Unknown(Unproven),
}

/// What a value is, for [`PropConstancy::aliased`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// Always a primitive (a literal, an untagged template, an operator's result, text).
    Primitive,
    /// A binding's value, read where the site passes it.
    Binding(SymbolId),
    /// Anything else.
    Other,
}

/// Whether a value, called as a method of the props object (`props.f()`: `this` is the props
/// object), is inert: it runs nothing that may use its `this` or its arguments, and returns the
/// same value at every call ([`PropConstancy::inert_method`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum This {
    /// Inert: an arrow function of no parameter returning a constant ([`returns_constant`];
    /// its `this` is the one where it was written), a primitive (calling it throws before
    /// anything runs), nothing (`undefined`).
    Free,
    /// A non-arrow function literal of no parameter returning a constant: inert when nothing in
    /// its code names `this`, `super` or its `arguments` ([`Tags::uses_this`], known once the
    /// walk is done).
    Function(NodeId),
    /// Anything else.
    Bound,
}

/// What one site passes at one key, as the walk classified it.
#[derive(Clone, Debug)]
struct Found {
    key: CompactStr,
    value: SiteValue,
    /// The attribute, child or property.
    span: Span,
    /// The same value, the same object, at every read until a reactive write
    /// ([`PropConstancy::stable`]).
    stable: bool,
    shape: Shape,
    this: This,
    /// `o.k` passed as a getter, `o` a `const`: constant once the second walk finds `o` a
    /// frozen literal with an own data property `k` ([`frozen_literal`]).
    frozen: Option<(SymbolId, CompactStr)>,
    /// The primitive the constants know it is ([`known`]), for [`PropConstancy::constant`].
    known: Option<Const>,
}

impl Found {
    /// A primitive the same at every read: a string, `true`, text children.
    fn primitive(key: &str, span: Span) -> Self {
        Found {
            key: key.into(),
            value: SiteValue::Constant,
            span,
            stable: true,
            shape: Shape::Primitive,
            this: This::Free,
            frozen: None,
            known: None,
        }
    }

    /// A value not classified, or not one value.
    fn unknown(key: &str, why: Unproven, span: Span) -> Self {
        Found {
            key: key.into(),
            value: SiteValue::Unknown(why),
            span,
            stable: false,
            shape: Shape::Other,
            this: This::Bound,
            frozen: None,
            known: None,
        }
    }

    /// A getter building new nodes or a new array at each read (JSX, several children).
    fn nodes(key: &str, span: Span) -> Self {
        Found {
            value: SiteValue::Getter { fresh: true },
            ..Found::unknown(key, Unproven::Sites, span)
        }
    }

    /// `ref` is never a value this fact names: the compiler passes a function that assigns.
    fn reffed(self) -> Self {
        if self.key == "ref" {
            Found::unknown("ref", Unproven::Value(self.span), self.span)
        } else {
            self
        }
    }
}

/// What a site passes at a key, kept for [`PropConstancy::values`],
/// [`PropConstancy::aliased`] and [`PropConstancy::constant`].
#[derive(Clone, Debug)]
struct Passed {
    /// The site's index in [`Component::records`].
    site: u32,
    /// What the site passes: the key's last writer there.
    value: SiteValue,
    span: Span,
    shape: Shape,
    /// The primitive the constants know it is ([`known`]).
    known: Option<Const>,
}

/// What every site passes at one key: each value (the last writer at each site), and what they
/// all say together.
#[derive(Debug, Default)]
struct Key {
    /// Why some value is neither constant nor plain: the first one added.
    unproven: Option<Unproven>,
    /// Some value is not the same at every read ([`PropConstancy::stable`]).
    unstable: bool,
    /// Some value, called as a method of the props object, may use `this`
    /// ([`PropConstancy::inert_method`]).
    bound: bool,
    /// The values the sites' attributes, children and literals pass, each its site's last
    /// writer of the key (not a spread `const`'s, which [`PropConstancy::consts`] holds once).
    passed: Vec<Passed>,
}

impl Key {
    fn add(&mut self, value: SiteValue, span: Span, stable: bool, bound: bool) {
        solid_kernel::work::tick();
        if self.unproven.is_none() {
            self.unproven = match value {
                SiteValue::Constant | SiteValue::Plain => None,
                SiteValue::Getter { .. } => Some(Unproven::Changing(span)),
                SiteValue::Unknown(why) => Some(why),
            };
        }
        self.unstable |= !stable;
        self.bound |= bound;
    }
}

/// One render site of a component.
#[derive(Clone, Copy, Debug)]
struct Site {
    /// A spread, a namespaced or a `__proto__` attribute that hides every key there.
    hidden: Option<Unproven>,
    /// A `const` literal spread there (the first): its keys count for the aggregate, but
    /// [`PropConstancy::values`] and [`PropConstancy::aliased`] answer unknown at every key (a
    /// lone spread passes the module's object itself, which the props' code may write).
    spread: Option<Span>,
    /// A row callback (`ROWS.map(Row)`, `<For each={ROWS}>{Row}</For>`): every key constant.
    row: bool,
}

impl Site {
    const ROW: Site = Site {
        hidden: None,
        spread: None,
        row: true,
    };

    fn hidden(why: Unproven) -> Site {
        Site {
            hidden: Some(why),
            spread: None,
            row: false,
        }
    }
}

/// One component's render sites, as the walk found them.
#[derive(Debug, Default)]
struct Component {
    /// The render sites the call graph lists (tags naming its binding, direct calls); for a
    /// function run by member tags (`<o.k />`), the tags the walk matched, once accounted for.
    sites: u32,
    /// The binding its tags and calls name.
    symbol: Option<SymbolId>,
    /// Its closing tags' names, by start (the call graph counts each as a use that escapes).
    closing: FxHashSet<u32>,
    /// The tags and direct calls the walk matched to them.
    seen: u32,
    /// The direct calls matched (`Row({ … })`), by node: each a use of the binding.
    calls: FxHashSet<NodeId>,
    /// The row calls matched (`ROWS.map(Row)`), by node: each a use of the binding.
    rows: FxHashSet<NodeId>,
    /// The `<For>` children matched (`<For each={ROWS}>{Row}</For>`), by the start of the
    /// binding's identifier there: each a use of the binding.
    for_rows: FxHashSet<u32>,
    /// The first site's spread or namespaced attribute that hides every key.
    unknown: Option<Unproven>,
    /// Every site matched, tags and direct calls in the walk's order, member tags and rows
    /// after.
    records: Vec<Site>,
    /// Each key some site passes.
    keys: FxHashMap<CompactStr, Key>,
    /// The `const` literals some site spreads, each with the keys a later attribute writes
    /// again at every site spreading it (the intersection over those sites): the others are
    /// added to [`Component::keys`] once the sites are ([`Component::add_consts`]).
    consts: FxHashMap<SymbolId, FxHashSet<CompactStr>>,
    /// The tags (named or member) added: each a summary.
    tags: u32,
    /// Each key path a tag passes inside object literals ([`Summary::literals`]): how many tags
    /// pass one there, whether every one of them is an object literal there, and whether every
    /// one of them is stable (the same value, the same object, at every read).
    literals: FxHashMap<Vec<CompactStr>, LiteralPath>,
}

/// What the tags pass at a key path inside object literals ([`Component::literals`]): how many
/// tags pass one there, whether every one is an object literal there, whether every one is
/// stable (the same value, the same object, at every read until a reactive write), and whether
/// every one is fixed (no reactive write changes it either: evaluated once, or a constant).
#[derive(Clone, Copy, Debug)]
struct LiteralPath {
    tags: u32,
    object: bool,
    stable: bool,
    fixed: bool,
}

/// A spread `const` literal's keys ([`PropConstancy::consts`]).
type ConstKeys = FxHashMap<CompactStr, ConstKey>;

/// One key of a spread `const` literal: its value (the literal's last property at the key),
/// and that property when its value is not constant.
#[derive(Clone, Copy, Debug)]
struct ConstKey {
    value: SiteValue,
    span: Span,
}

/// How many different `const` literals one site may spread: a site spreading more hides every
/// key (each attribute is checked against each later one: bounded work per attribute).
const SITE_CONSTS: usize = 4;

/// What the second walk needs to add one site ([`Component::add_site`]).
struct Resolve<'r> {
    literals: &'r FxHashMap<SymbolId, Literal>,
    followed: &'r FxHashMap<SymbolId, Option<FnId>>,
    uses_this: &'r FxHashSet<NodeId>,
}

/// What adding the sites keeps across components: each spread `const` literal's keys, and
/// whether two of them share a key (each pair checked once, over the smaller).
#[derive(Default)]
struct Spreads {
    consts: FxHashMap<SymbolId, ConstKeys>,
    overlaps: FxHashMap<(SymbolId, SymbolId), bool>,
}

impl Spreads {
    fn keys(&mut self, symbol: SymbolId, literals: &FxHashMap<SymbolId, Literal>) -> &ConstKeys {
        self.consts
            .entry(symbol)
            .or_insert_with(|| match literals.get(&symbol) {
                Some(Literal::Object(keys)) => const_keys(keys),
                _ => ConstKeys::default(),
            })
    }

    /// Whether the literals `a` and `b` (both in [`Spreads::consts`]) share a key.
    fn overlap(&mut self, a: SymbolId, b: SymbolId) -> bool {
        let pair = if a < b { (a, b) } else { (b, a) };
        if let Some(&overlap) = self.overlaps.get(&pair) {
            return overlap;
        }
        let (a, b) = (&self.consts[&pair.0], &self.consts[&pair.1]);
        let (small, large) = if a.len() <= b.len() { (a, b) } else { (b, a) };
        let overlap = small.keys().any(|key| {
            solid_kernel::work::tick();
            large.contains_key(key)
        });
        self.overlaps.insert(pair, overlap);
        overlap
    }
}

impl Component {
    /// Each site, in [`PropConstancy::values`]' order, with the last writer of `key` it passes
    /// (none: the key is absent there, or the site hides it). The key's values are kept in site
    /// order, at most one per site: walked beside the sites, nothing allocated.
    fn given<'c>(&'c self, key: &str) -> impl Iterator<Item = (&'c Site, Option<&'c Passed>)> + 'c {
        let mut passed = self
            .keys
            .get(key)
            .map_or(&[][..], |key| &key.passed)
            .iter()
            .peekable();
        self.records.iter().enumerate().map(move |(index, site)| {
            solid_kernel::work::tick();
            (site, passed.next_if(|passed| passed.site as usize == index))
        })
    }

    /// One site's summary, once the second walk is done: its spreads resolved (each a
    /// followed `const` literal, at most [`SITE_CONSTS`] different ones sharing no key, else
    /// every key hidden), each value's frozen member and `this` resolved, and each key's last
    /// writer in source order added (the merge reads the right-most source that defines it,
    /// an object literal its last property): an attribute a later spread `const` gives is not
    /// read, nor is a spread `const`'s key a later attribute writes ([`Component::consts`]).
    fn add_site(
        &mut self,
        id: FnId,
        summary: Summary,
        tag: bool,
        resolve: &Resolve<'_>,
        spreads: &mut Spreads,
    ) {
        let site = self.records.len() as u32;
        if tag {
            self.tags += 1;
        }
        let mut hidden = summary.unknown;
        // Every spread a followed `const` literal, else every key hidden.
        if let Some((_, _, span)) = summary.spreads.iter().find(|(symbol, ..)| {
            solid_kernel::work::tick();
            resolve.followed.get(symbol) != Some(&Some(id))
                || !matches!(resolve.literals.get(symbol), Some(Literal::Object(_)))
        }) {
            hidden.get_or_insert(Unproven::Spread(*span));
        }
        // Each `const` spread there once, at its last spread (the same keys again).
        let mut consts: Vec<(SymbolId, Span)> = Vec::new();
        if hidden.is_none() {
            for &(symbol, _, span) in &summary.spreads {
                solid_kernel::work::tick();
                let full = consts.len() == SITE_CONSTS;
                match consts.iter_mut().find(|(seen, _)| *seen == symbol) {
                    Some(last) => last.1 = span,
                    None if full => {
                        hidden = Some(Unproven::Spread(span));
                        break;
                    }
                    None => consts.push((symbol, span)),
                }
            }
        }
        // Two literals giving one key: which one is read is their order's, kept nowhere.
        if hidden.is_none() {
            for &(symbol, _) in &consts {
                spreads.keys(symbol, resolve.literals);
            }
            'pairs: for (index, &(a, _)) in consts.iter().enumerate() {
                for &(b, span) in &consts[index + 1..] {
                    if spreads.overlap(a, b) {
                        hidden = Some(Unproven::Spread(span));
                        break 'pairs;
                    }
                }
            }
        }
        if let Some(why) = hidden {
            self.unknown.get_or_insert(why);
            self.records.push(Site::hidden(why));
            return;
        }
        // Each spread `const`'s keys an attribute after it writes again: not read there.
        for &(symbol, span) in &consts {
            solid_kernel::work::tick();
            let keys = &spreads.consts[&symbol];
            let later = summary.found.iter().filter(|found| {
                solid_kernel::work::tick();
                found.span.start > span.start && keys.contains_key(&found.key)
            });
            match self.consts.get_mut(&symbol) {
                // The intersection: a key some site reads stays (no larger than this site's).
                Some(overridden) => {
                    let here: FxHashSet<&str> = later.map(|found| found.key.as_str()).collect();
                    overridden.retain(|key| {
                        solid_kernel::work::tick();
                        here.contains(key.as_str())
                    });
                }
                None => {
                    let overridden = later.map(|found| found.key.clone()).collect();
                    self.consts.insert(symbol, overridden);
                }
            }
        }
        for mut found in summary.found {
            solid_kernel::work::tick();
            // A later spread `const` giving the key: the attribute is not read.
            if consts.iter().any(|(symbol, span)| {
                span.start > found.span.start && spreads.consts[symbol].contains_key(&found.key)
            }) {
                continue;
            }
            if let Some((object, key)) = &found.frozen
                && let Some(Literal::Frozen(properties)) = resolve.literals.get(object)
                && let Some(&this) = properties.get(key)
            {
                found.value = SiteValue::Constant;
                found.stable = true;
                found.this = this;
            }
            let bound = match found.this {
                This::Free => false,
                This::Function(node) => resolve.uses_this.contains(&node),
                This::Bound => true,
            };
            let key = self.keys.entry(found.key).or_default();
            key.add(found.value, found.span, found.stable, bound);
            key.passed.push(Passed {
                site,
                value: found.value,
                span: found.span,
                shape: found.shape,
                known: found.known,
            });
        }
        for (path, found) in summary.literals {
            solid_kernel::work::tick();
            let slot = self.literals.entry(path).or_insert(LiteralPath {
                tags: 0,
                object: true,
                stable: true,
                fixed: true,
            });
            slot.tags += 1;
            slot.object &= found.object;
            slot.stable &= found.stable;
            slot.fixed &= found.fixed;
        }
        self.records.push(Site {
            hidden: None,
            spread: consts.first().map(|&(_, span)| span),
            row: false,
        });
    }

    /// Once every site is added: each spread `const`'s keys some site reads (not written again
    /// after it at every site), read from an object the module holds, which a call may write
    /// in between: never stable, never proven inert. Each literal's keys once per component.
    fn add_consts(&mut self, spreads: &Spreads) {
        let mut consts: Vec<_> = self.consts.drain().collect();
        consts.sort_unstable_by_key(|(symbol, _)| *symbol);
        for (symbol, overridden) in consts {
            let Some(keys) = spreads.consts.get(&symbol) else {
                continue;
            };
            let mut keys: Vec<_> = keys.iter().collect();
            keys.sort_unstable_by_key(|(_, slot)| slot.span.start);
            for (key, slot) in keys {
                solid_kernel::work::tick();
                if !overridden.contains(key) {
                    self.keys
                        .entry(key.clone())
                        .or_default()
                        .add(slot.value, slot.span, false, true);
                }
            }
        }
    }
}

/// A spread `const` literal's keys ([`data_literal`]'s): a constant value is
/// [`SiteValue::Constant`], any other one a getter's read of what the object holds; a key
/// written twice holds its last property's value (an object literal's own rule).
fn const_keys(keys: &[(CompactStr, Option<Span>)]) -> ConstKeys {
    let mut found = ConstKeys::default();
    for (key, changing) in keys {
        solid_kernel::work::tick();
        let value = match changing {
            None => SiteValue::Constant,
            Some(_) => SiteValue::Getter { fresh: false },
        };
        found.insert(
            key.clone(),
            ConstKey {
                value,
                span: changing.unwrap_or_default(),
            },
        );
    }
    found
}

/// What one tag (or direct call) passes: each key's value, the first attribute that hides
/// every key, and the spreads of a binding left to check.
#[derive(Debug, Default)]
struct Summary {
    found: Vec<Found>,
    unknown: Option<Unproven>,
    /// `{...name}`: the binding, its identifier's start, the spread.
    spreads: Vec<(SymbolId, u32, Span)>,
    /// The key paths an attribute's object literal shows, each once ([`literal_paths`]): an
    /// attribute `inbox={{ value: v }}` gives `inbox` (an object) and `inbox.value`.
    literals: Vec<(Vec<CompactStr>, LiteralPath)>,
}

impl Summary {
    /// Each key's last writer only (an attribute written again, or given by a literal spread
    /// too, a call's literal naming it twice): the compiled object literal keeps its last
    /// property, the merge reads the right-most source that defines the key.
    fn last_writers(&mut self) {
        if self.found.len() < 2 {
            return;
        }
        let mut last: FxHashMap<CompactStr, usize> = FxHashMap::default();
        for (index, found) in self.found.iter().enumerate() {
            solid_kernel::work::tick();
            last.insert(found.key.clone(), index);
        }
        if last.len() == self.found.len() {
            return;
        }
        let mut index = 0;
        self.found.retain(|found| {
            solid_kernel::work::tick();
            let keep = last.get(&found.key) == Some(&index);
            index += 1;
            keep
        });
    }

    /// Each key path once, from a key passed once: a key passed twice at a tag (an attribute
    /// written again, or given by a spread too), any key a spread of a binding may give, and a
    /// path a literal shows twice (`{ value: a, value: b }`) are no literal path there.
    fn unique_literals(&mut self) {
        if self.literals.is_empty() {
            return;
        }
        if !self.spreads.is_empty() {
            self.literals.clear();
            return;
        }
        let mut keys: FxHashMap<&str, u32> = FxHashMap::default();
        for found in &self.found {
            solid_kernel::work::tick();
            *keys.entry(found.key.as_str()).or_default() += 1;
        }
        let mut paths: FxHashMap<Vec<CompactStr>, Option<LiteralPath>> = FxHashMap::default();
        for (path, found) in self.literals.drain(..) {
            solid_kernel::work::tick();
            let once = path
                .first()
                .is_some_and(|key| keys.get(key.as_str()) == Some(&1));
            paths
                .entry(path)
                .and_modify(|slot| *slot = None)
                .or_insert(once.then_some(found));
        }
        self.literals = paths
            .into_iter()
            .filter_map(|(path, found)| Some((path, found?)))
            .collect();
    }
}

/// Per-prop constancy of the module's components (see the module documentation).
#[derive(Debug, Default)]
pub struct PropConstancy {
    components: FxHashMap<FnId, Component>,
}

impl PropConstancy {
    /// The components' props, over the call graph and one walk of `program`; `jsx` is the
    /// module's JSX facts (whether the compiler passes a value plain), `constant` the evaluation
    /// fact's [`Reruns::never_changes`](crate::evaluation::Reruns::never_changes) for an
    /// attribute's expression.
    pub fn find(
        program: &Program<'_>,
        scoping: &Scoping,
        calls: &Calls,
        jsx: &JsxFacts,
        constant: &dyn Fn(&Expression<'_>) -> bool,
    ) -> Self {
        Self::find_reading(
            program,
            scoping,
            calls,
            jsx,
            constant,
            &|_| false,
            &Values::unknown(),
        )
    }

    /// [`PropConstancy::find`], with `reads`: whether an attribute's expression is a read that
    /// returns the same value, the same object, at every read until a reactive write (a signal's
    /// accessor called bare, `count()`: `Origins::value_signal`), for [`PropConstancy::stable`];
    /// and `values`, the module's constants, for [`PropConstancy::constant`].
    pub fn find_reading(
        program: &Program<'_>,
        scoping: &Scoping,
        calls: &Calls,
        jsx: &JsxFacts,
        constant: &dyn Fn(&Expression<'_>) -> bool,
        reads: &dyn Fn(&Expression<'_>) -> bool,
        values: &Values,
    ) -> Self {
        let mut components: FxHashMap<FnId, Component> = FxHashMap::default();
        // The tags' name spans, by start: each one a render site of a qualifying component.
        let mut tags: FxHashMap<u32, FnId> = FxHashMap::default();
        // The qualifying functions run by member tags only (`<o.k />`).
        let mut members: FxHashSet<FnId> = FxHashSet::default();
        if calls.opaque() {
            return Self::default();
        }
        for id in calls.ids() {
            solid_kernel::work::tick();
            match Self::run_by(calls, id) {
                None => continue,
                Some(RunBy::Own) => {
                    let sites = calls.sites(id);
                    tags.extend(
                        sites
                            .iter()
                            .filter(|site| site.kind == SiteKind::Callback(Role::Render))
                            .map(|site| (site.span.start, id)),
                    );
                    components.insert(
                        id,
                        Component {
                            sites: sites.len() as u32,
                            ..Component::default()
                        },
                    );
                }
                Some(RunBy::Members) => {
                    members.insert(id);
                    components.insert(id, Component::default());
                }
            }
        }
        if components.is_empty() {
            return Self::default();
        }
        let mut walk = Tags {
            scoping,
            calls,
            jsx,
            constant,
            reads,
            values,
            tags: &tags,
            members: &members,
            components: &mut components,
            held: FxHashMap::default(),
            member_tags: Vec::new(),
            pending: Vec::new(),
            rows: Vec::new(),
            parameters: FxHashSet::default(),
            functions: Vec::new(),
            uses_this: FxHashSet::default(),
        };
        walk.visit_program(program);
        let Tags {
            held,
            member_tags,
            pending,
            rows,
            parameters,
            uses_this,
            ..
        } = walk;

        // The literals spread at a tag, mapped to rows, or whose member a tag passes (a frozen
        // one): checked in a second walk, only of the declarators of the bindings asked about
        // (none in most modules).
        let summaries = pending
            .iter()
            .map(|(_, summary, _)| summary)
            .chain(member_tags.iter().map(|tag| &tag.summary));
        let mut wanted: FxHashSet<SymbolId> = FxHashSet::default();
        for summary in summaries {
            solid_kernel::work::tick();
            wanted.extend(summary.spreads.iter().map(|(symbol, ..)| *symbol));
            wanted.extend(
                summary
                    .found
                    .iter()
                    .filter_map(|found| found.frozen.as_ref().map(|(object, _)| *object)),
            );
        }
        wanted.extend(rows.iter().map(|row| row.array));
        let mut literals = Literals {
            scoping,
            constant,
            wanted,
            found: FxHashMap::default(),
        };
        if !literals.wanted.is_empty() {
            literals.visit_program(program);
        }
        let literals = literals.found;
        // Each binding spread or mapped, with the uses the walk matched (by the start of its
        // identifier) and the one function they all go to: any other use, or uses for two
        // functions, and the literal is not followed.
        let mut owners: FxHashMap<SymbolId, (Option<FnId>, FxHashSet<u32>)> = FxHashMap::default();
        let mut own = |symbol: SymbolId, id: FnId, at: u32| {
            let entry = owners
                .entry(symbol)
                .or_insert((Some(id), FxHashSet::default()));
            if entry.0 != Some(id) {
                entry.0 = None;
            }
            entry.1.insert(at);
        };
        for (id, summary, _) in &pending {
            for &(symbol, at, _) in &summary.spreads {
                own(symbol, *id, at);
            }
        }
        for row in &rows {
            own(row.array, row.function, row.at);
        }
        // Member tags, matched to the functions their objects hold.
        let mut resolved: Vec<(FnId, Summary)> = Vec::new();
        // Each object's member tags, by the start of its identifier.
        let mut objects: FxHashMap<SymbolId, FxHashSet<u32>> = FxHashMap::default();
        for tag in member_tags {
            solid_kernel::work::tick();
            objects.entry(tag.object).or_default().insert(tag.at);
            if let Some(&id) = held.get(&(tag.object, tag.key)) {
                for &(symbol, at, _) in &tag.summary.spreads {
                    own(symbol, id, at);
                }
                resolved.push((id, tag.summary));
            }
        }
        // Whether a binding is followed: its one function, when every use of it is a matched
        // one. Each binding's uses scanned once.
        let mut followed: FxHashMap<SymbolId, Option<FnId>> = FxHashMap::default();
        for (&symbol, (owner, at)) in &owners {
            let all = calls.uses(symbol).iter().all(|(used, found)| {
                solid_kernel::work::tick();
                *used == symbol && at.contains(&found.span.start)
            });
            followed.insert(symbol, owner.filter(|_| all));
        }
        // Each site added, its spreads and frozen members resolved.
        let resolve = Resolve {
            literals: &literals,
            followed: &followed,
            uses_this: &uses_this,
        };
        let mut spreads = Spreads::default();
        let sites = pending.into_iter().chain(
            resolved
                .into_iter()
                .map(|(id, summary)| (id, summary, true)),
        );
        for (id, summary, tag) in sites {
            let Some(component) = components.get_mut(&id) else {
                continue;
            };
            if members.contains(&id) {
                component.seen += 1;
            }
            component.add_site(id, summary, tag, &resolve, &mut spreads);
        }
        for component in components.values_mut() {
            component.add_consts(&spreads);
        }
        // A row callback over an array that is not followed, or one whose function takes more
        // than the row (`(item, index, array)`: the array is its own to write): a site not seen.
        // Any other is a site whose every key is a constant.
        for row in &rows {
            solid_kernel::work::tick();
            if let Some(component) = components.get_mut(&row.function) {
                if matches!(literals.get(&row.array), Some(Literal::Rows))
                    && followed.get(&row.array) == Some(&Some(row.function))
                    && !parameters.contains(&row.function)
                {
                    component.records.push(Site::ROW);
                } else {
                    component.seen = u32::MAX;
                }
            }
        }
        // Whether every use of an object holding functions run by member tags is one of its
        // member tags, or a read that passes nothing on (`Calls::function_use` followed every
        // one, so no other code replaces `o.k`): then those tags are each function's every
        // render site. Each object's uses scanned once.
        let mut holders: FxHashMap<FnId, SymbolId> = FxHashMap::default();
        let mut accounted_objects: FxHashMap<SymbolId, bool> = FxHashMap::default();
        for (&(object, _), &id) in &held {
            solid_kernel::work::tick();
            holders.insert(id, object);
            accounted_objects.entry(object).or_insert_with(|| {
                let tags = objects.get(&object);
                calls.uses(object).iter().all(|(used, found)| {
                    solid_kernel::work::tick();
                    *used == object
                        && match found.kind {
                            UseKind::Member { write: false } | UseKind::Typeof => true,
                            UseKind::MemberEscape => {
                                tags.is_some_and(|tags| tags.contains(&found.span.start))
                            }
                            _ => false,
                        }
                })
            });
        }

        for (&id, component) in components.iter_mut() {
            solid_kernel::work::tick();
            if members.contains(&id) {
                let accounted = holders
                    .get(&id)
                    .is_some_and(|object| accounted_objects[object]);
                if accounted && component.seen > 0 {
                    component.sites = component.seen;
                } else {
                    component.seen = u32::MAX;
                }
                continue;
            }
            if component.seen != component.sites {
                continue;
            }
            // Something runs it, and every use of its binding is one of its matched tags, their
            // closing tags, its matched direct calls or row calls (the call graph records a
            // closing tag's name as a use that escapes, `Escape::Other`, and an argument as
            // `Escape::Passed`, keeping the first escape only).
            let runs =
                component.seen > 0 || !component.rows.is_empty() || !component.for_rows.is_empty();
            let accounted = runs
                && component.symbol.is_some_and(|symbol| {
                    calls.uses(symbol).iter().all(|(used, found)| {
                        solid_kernel::work::tick();
                        *used == symbol
                            && match found.kind {
                                UseKind::Tag { component: true } => {
                                    tags.get(&found.span.start) == Some(&id)
                                }
                                UseKind::Other => {
                                    component.closing.contains(&found.span.start)
                                        || component.for_rows.contains(&found.span.start)
                                }
                                UseKind::Call { call } => component.calls.contains(&call),
                                UseKind::Argument { call, index: 0 } => {
                                    component.rows.contains(&call)
                                }
                                UseKind::Typeof => true,
                                _ => false,
                            }
                    })
                });
            if !accounted {
                component.seen = u32::MAX;
            }
        }
        Self { components }
    }

    /// Whether every render site of `id` may be one this fact sees, from the call graph alone
    /// (see the module documentation): its own binding's tags, direct calls and row callbacks
    /// (every site a tag or a direct call, escaping nowhere but maybe through a closing tag,
    /// [`Escape::Other`], or an argument, [`Escape::Passed`], which [`PropConstancy::find`]
    /// then checks use by use); or the member tags of an object `Calls::function_use` followed
    /// ([`FunctionUse::rendered`](crate::calls::FunctionUse), never called, not escaping).
    /// Linear in its sites.
    pub fn qualifies(calls: &Calls, id: FnId) -> bool {
        Self::run_by(calls, id).is_some()
    }

    fn run_by(calls: &Calls, id: FnId) -> Option<RunBy> {
        if calls.opaque() {
            return None;
        }
        let info = calls.get(id);
        let sites = calls.sites(id);
        if !sites.iter().all(|site| {
            solid_kernel::work::tick();
            matches!(site.kind, SiteKind::Callback(Role::Render) | SiteKind::Call)
        }) {
            return None;
        }
        match info.escape {
            None if !sites.is_empty() => return Some(RunBy::Own),
            // A closing tag's name, or a `<For>` child (`<For each={ROWS}>{Row}</For>`, no
            // site): the walk accounts for every use of the binding, and something must run
            // it (a matched tag, call or row).
            Some(Escape::Other | Escape::Passed) => return Some(RunBy::Own),
            _ => {}
        }
        let used = info
            .node
            .map(|node| calls.function_use(node))
            .unwrap_or_default();
        (sites.is_empty() && used.rendered && !used.called && !used.escapes)
            .then_some(RunBy::Members)
    }

    /// What each render site of the component `id` passes at `key` (research C1), one value
    /// per site: tags and direct calls in source order, then member tags, then row callbacks.
    /// `Err(Unproven::Sites)` when some render site is not seen. At each site, the key's last
    /// writer in source order (the merge reads the right-most source that defines it); a key a
    /// site does not pass is [`SiteValue::Constant`] there (`undefined`, or for a key
    /// `Object.prototype` holds, the prototype's value); a site that spreads anything but an
    /// object literal written there (a `const`'s too: a lone spread passes the module's object
    /// itself), or has a namespaced or `__proto__` attribute, is [`SiteValue::Unknown`] at
    /// every key. An iterator, allocating nothing: linear in the sites and the values passed at
    /// `key` once consumed.
    pub fn values(
        &self,
        id: FnId,
        key: &str,
    ) -> Result<impl Iterator<Item = SiteValue> + '_, Unproven> {
        let component = self.seen(id).ok_or(Unproven::Sites)?;
        Ok(component.given(key).map(|(site, given)| {
            match site.hidden.or(site.spread.map(Unproven::Spread)) {
                Some(why) => SiteValue::Unknown(why),
                None => given.map_or(SiteValue::Constant, |passed| passed.value),
            }
        }))
    }

    /// The one primitive every render site of the component `id` passes at `key` (research
    /// C1, over [`PropConstancy::values`]' sites): `props.key` reads it at every read, in every
    /// render. `Some` only when every site is seen, none hides its keys or spreads a `const`
    /// ([`SiteValue::Unknown`] there), none is a row callback (each row its own value), and at
    /// each one the key's last writer is a value the module's constants know ([`Values::of`]'s
    /// `Known`, never an array, never through a built-in a program may replace: a string
    /// attribute, an attribute without a value, a literal, a `const` holding one), or the key
    /// is absent there (`undefined`, unless `Object.prototype` holds the key), and all of them
    /// are the same value (`Object.is`). Linear in the sites and the values passed at `key`.
    pub fn constant(&self, id: FnId, key: &str) -> Option<Const> {
        let component = self.seen(id)?;
        let mut one: Option<&Const> = None;
        for (site, given) in component.given(key) {
            let value = match (site, given) {
                (
                    Site {
                        hidden: None,
                        spread: None,
                        row: false,
                    },
                    given,
                ) => match given {
                    Some(passed) => passed.known.as_ref()?,
                    None if OBJECT_PROTOTYPE.contains(&key) => return None,
                    None => &Const::Undefined,
                },
                _ => return None,
            };
            match one {
                Some(one) if one != value => return None,
                _ => one = Some(value),
            }
        }
        one.cloned()
    }

    /// Whether some render site of the component `id` passes the same binding at `a` and at
    /// `b` (research C1): [`Aliasing::Shared`] when one does (`<C a={x} b={x} />`, the first
    /// such site in [`PropConstancy::values`]' order), [`Aliasing::Disjoint`] when at every
    /// site one of the two holds a primitive (a string, `true`, a literal, an untagged
    /// template, an operator's result, text children) or is absent and not a key
    /// `Object.prototype` holds, else [`Aliasing::Unknown`]: a site not seen, a site hiding its
    /// keys or spreading a `const`, a row callback, an inherited key absent at a site
    /// ([`Unproven::Inherited`]: `p.toString` may be what `a={Object.prototype.toString}`
    /// passes), or two values not proven distinct objects (two bindings, a member, a call, a
    /// literal). Allocates nothing; linear in the sites and the values passed at the two keys.
    pub fn aliased(&self, id: FnId, a: &str, b: &str) -> Aliasing {
        let Some(component) = self.seen(id) else {
            return Aliasing::Unknown(Unproven::Sites);
        };
        // Each key's values in site order, at most one per site (its last writer): walked
        // beside the sites, nothing allocated.
        let passed = |key: &str| {
            component
                .keys
                .get(key)
                .map_or(&[][..], |key| &key.passed)
                .iter()
                .peekable()
        };
        let (mut first, mut second) = (passed(a), passed(b));
        let at = |values: &mut std::iter::Peekable<std::slice::Iter<'_, Passed>>, index: usize| {
            solid_kernel::work::tick();
            values
                .next_if(|passed| passed.site as usize == index)
                .map(|passed| (passed.shape, passed.span))
        };
        let inherited = (OBJECT_PROTOTYPE.contains(&a), OBJECT_PROTOTYPE.contains(&b));
        let mut unknown = None;
        for (index, site) in component.records.iter().enumerate() {
            solid_kernel::work::tick();
            let (first, second) = (at(&mut first, index), at(&mut second, index));
            let why = match site {
                Site {
                    hidden: Some(why), ..
                } => Some(*why),
                Site { row: true, .. } => Some(Unproven::Rows),
                Site {
                    spread: Some(span), ..
                } => Some(Unproven::Spread(*span)),
                _ => match (first, second) {
                    (Some((Shape::Primitive, _)), _) | (_, Some((Shape::Primitive, _))) => None,
                    // An absent inherited key reads the prototype's value.
                    (None, _) if inherited.0 => Some(Unproven::Inherited),
                    (_, None) if inherited.1 => Some(Unproven::Inherited),
                    (None, _) | (_, None) => None,
                    (Some((Shape::Binding(x), _)), Some((Shape::Binding(y), span))) if x == y => {
                        return Aliasing::Shared(span);
                    }
                    (_, Some((_, span))) => Some(Unproven::Distinct(span)),
                },
            };
            if unknown.is_none() {
                unknown = why;
            }
        }
        match unknown {
            Some(why) => Aliasing::Unknown(why),
            None => Aliasing::Disjoint,
        }
    }

    /// Whether the prop `key` of the component `id` never changes: every value a site passes
    /// there (its last writer, a spread `const`'s included) is [`SiteValue::Constant`] or
    /// [`SiteValue::Plain`].
    pub fn prop(&self, id: FnId, key: &str) -> Constancy {
        let Some(component) = self.seen(id) else {
            return Constancy::Unknown(Unproven::Sites);
        };
        if let Some(why) = component.unknown {
            return Constancy::Unknown(why);
        }
        match component.keys.get(key).and_then(|key| key.unproven) {
            Some(why) => Constancy::Unknown(why),
            // Constant wherever passed, absent elsewhere.
            None => Constancy::Constant,
        }
    }

    /// Whether `props.key` of the component `id` reads the same value, the same object, at
    /// every read until a reactive write, at every render site: every site is matched and
    /// every key at it known (no spread of unknown keys, no namespaced attribute), and every tag
    /// passes at the key nothing, a string, a value the compiler passes plain (evaluated once
    /// when the tag runs), a constant that builds no object ([`builds_object`]: not a literal,
    /// a call, `new`, a function or JSX), a bare read of a signal holding a value
    /// ([`PropConstancy::find_reading`]), or such reads and constants combined by operators that
    /// run no code (`!`, `typeof`, `void`, `===`, `!==`, `?:`, `&&`, `||`, `??`: `!closed()`,
    /// `mode() === "edit"`, `Tags::steady`); a direct call or a row passes a constant. Never
    /// `ref`, JSX, a child that is not text or plain, a key a spread of a binding gives, a key
    /// nor a getter computing anew: a new object, a new node, a getter with
    /// effects, plain data a call of the component's may change.
    pub fn stable(&self, id: FnId, key: &str) -> bool {
        self.seen(id).is_some_and(|component| {
            component.unknown.is_none()
                && !component.keys.get(key).is_some_and(|key| key.unstable)
                && ((component.rows.is_empty() && component.for_rows.is_empty())
                    || self.prop(id, key).is_constant())
        })
    }

    /// Whether `props.key()` (the props object as `this`) is inert at every render site of the
    /// component `id`, a tag or a direct call: it runs no code of the callers' that may use
    /// `this` or its arguments, and returns the same value at every call. The key is absent or
    /// a primitive (calling it throws first), an arrow function, or a non-arrow function
    /// literal (or a frozen `const` literal's method, `f={o.m}`) naming neither `this`, `super`
    /// nor `arguments`, of no parameter, not `async` nor a generator, whose body returns nothing
    /// or a constant (the caller's `constant`) in one statement ([`returns_constant`]). `false`
    /// when a site is not seen, hides its keys, is a row callback, or spreads a `const` giving
    /// the key, and for a key `Object.prototype` holds (a site without it passes the
    /// prototype's method there: `__defineGetter__` writes its `this`). The call then hands the
    /// props object on to nothing, and reads nothing that changes.
    pub fn inert_method(&self, id: FnId, key: &str) -> bool {
        !OBJECT_PROTOTYPE.contains(&key)
            && self.seen(id).is_some_and(|component| {
                component.unknown.is_none()
                    && component.rows.is_empty()
                    && component.for_rows.is_empty()
                    && !component.keys.get(key).is_some_and(|key| key.bound)
            })
    }

    /// Whether every render site of the component `id` is a tag, and every tag passes at
    /// `path`'s first key an object literal of data properties ([`literal_paths`]), each key
    /// of `path` but the last naming such a literal again, and the last one a stable value:
    /// `props.inbox.value` (`["inbox", "value"]`) reads at every tag what the tag wrote
    /// there (`inbox={{ value: v }}`, `v` evaluated once, constant or a signal's read alone or
    /// combined by operators that run no code), through objects that no code but the
    /// component's own holds, and that hold no getter, method or prototype of their own; a
    /// literal built again at each read only when every value in it is such a value
    /// ([`literal_paths`]: a sibling with effects would run once more per read). `late`: the
    /// reader reads the value after the render too (a handler, a callback), where a signal's
    /// read returns what the signal holds then: the last value must then be fixed, evaluated
    /// once or constant, at every tag (#224). `false` for a path of fewer than two keys, a
    /// component with a spread or a namespaced attribute at a tag, or rendered by a direct
    /// call or a row callback.
    pub fn literal(&self, id: FnId, path: &[&str], late: bool) -> bool {
        let Some(component) = self.seen(id) else {
            return false;
        };
        if path.len() < 2
            || component.unknown.is_some()
            || component.tags == 0
            || component.tags != component.seen
            || !component.rows.is_empty()
            || !component.for_rows.is_empty()
        {
            return false;
        }
        let mut prefix: Vec<CompactStr> = Vec::with_capacity(path.len());
        for (index, key) in path.iter().enumerate() {
            solid_kernel::work::tick();
            prefix.push((*key).into());
            let Some(found) = component.literals.get(&prefix) else {
                return false;
            };
            let last = index + 1 == path.len();
            if found.tags != component.tags
                || (!last && !found.object)
                || (last && !(found.stable && (found.fixed || !late)))
            {
                return false;
            }
        }
        true
    }

    /// Whether every prop of the component `id` never changes (a rest pattern's object holds
    /// them all), and its keys are fixed at every tag (no spread).
    pub fn every(&self, id: FnId) -> Constancy {
        let Some(component) = self.seen(id) else {
            return Constancy::Unknown(Unproven::Sites);
        };
        if let Some(why) = component.unknown {
            return Constancy::Unknown(why);
        }
        match component
            .keys
            .values()
            .filter_map(|key| key.unproven)
            .min_by_key(|why| why.span().map(|span| span.start))
        {
            Some(why) => Constancy::Unknown(why),
            None => Constancy::Constant,
        }
    }

    /// The component's sites, when every render site was matched to one.
    fn seen(&self, id: FnId) -> Option<&Component> {
        self.components
            .get(&id)
            .filter(|component| component.seen == component.sites)
    }
}

/// The keys `Object.prototype` holds in the realm (ECMAScript's and Annex B's): a props object
/// without its own property there reads the prototype's ([`PropConstancy::inert_method`]).
const OBJECT_PROTOTYPE: &[&str] = &[
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
];

/// How a qualifying function is run ([`PropConstancy::qualifies`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunBy {
    /// Through its own binding: tags, direct calls, row callbacks.
    Own,
    /// By member tags of the objects holding it.
    Members,
}

/// A member tag `<o.k … />`, matched to its function once the walk has seen `o`'s literal.
struct MemberTag {
    object: SymbolId,
    key: CompactStr,
    /// The start of `o`'s identifier.
    at: u32,
    summary: Summary,
}

/// A row callback `ROWS.map(Row)` of a qualifying function.
struct Row {
    function: FnId,
    array: SymbolId,
    /// The start of the array's identifier.
    at: u32,
}

/// What a `const` asked about holds ([`Literals`]).
#[derive(Debug)]
enum Literal {
    /// An object literal of data properties at static keys, each value constant: its keys.
    Object(Vec<(CompactStr, Option<Span>)>),
    /// An array literal whose every element is a constant primitive or such an object literal.
    Rows,
    /// `Object.freeze({ … })` of a literal ([`frozen_literal`]): each own data property's key,
    /// with whether its value, called as a method of another object, is inert ([`This`]).
    Frozen(FxHashMap<CompactStr, This>),
}

/// The walk over the qualifying components' tags, direct calls and row callbacks.
struct Tags<'w> {
    scoping: &'w Scoping,
    calls: &'w Calls,
    jsx: &'w JsxFacts,
    constant: &'w dyn Fn(&Expression<'_>) -> bool,
    reads: &'w dyn Fn(&Expression<'_>) -> bool,
    values: &'w Values,
    tags: &'w FxHashMap<u32, FnId>,
    members: &'w FxHashSet<FnId>,
    components: &'w mut FxHashMap<FnId, Component>,
    /// The functions run by member tags, by the `const` object holding them and the key.
    held: FxHashMap<(SymbolId, CompactStr), FnId>,
    member_tags: Vec<MemberTag>,
    /// The tags and direct calls of components run through their binding, in the walk's
    /// order, each with whether it is a tag: added once the second walk is done.
    pending: Vec<(FnId, Summary, bool)>,
    rows: Vec<Row>,
    /// The qualifying functions with more than one parameter (or a rest): a row callback's
    /// third argument is the array itself, whose other rows it could write.
    parameters: FxHashSet<FnId>,
    /// The non-arrow functions the walk is inside, innermost last.
    functions: Vec<NodeId>,
    /// The non-arrow functions whose code names `this` or `super` (their own: an arrow's
    /// marks the function around it; a class body's, conservatively, too).
    uses_this: FxHashSet<NodeId>,
}

impl Tags<'_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        let reference = identifier.reference_id.get()?;
        self.scoping.get_reference(reference).symbol_id()
    }

    /// The qualifying component a tag renders, when its name is one of the sites.
    fn component(&self, element: &JSXOpeningElement<'_>) -> Option<FnId> {
        let JSXElementName::IdentifierReference(name) = &element.name else {
            return None;
        };
        self.tags.get(&name.span.start).copied()
    }

    /// The qualifying function a binding holds, run through that binding.
    fn bound(&self, identifier: &IdentifierReference<'_>) -> Option<(FnId, SymbolId)> {
        let symbol = self.symbol(identifier)?;
        let id = self.calls.bound(symbol)?;
        (self.components.contains_key(&id) && !self.members.contains(&id)).then_some((id, symbol))
    }

    /// What `expression`, passed at `key` plain or not (`plain`) by the attribute or property
    /// at `span`, is: [`SiteValue::Plain`] when plain (the compiler's decision, the evaluation
    /// fact not asked), else [`SiteValue::Constant`] when the caller's `constant` proves it,
    /// else a getter's (fresh when it may build an object).
    fn found(&self, key: &str, expression: &Expression<'_>, plain: bool, span: Span) -> Found {
        let (fixed, stable) = self.value(expression, plain);
        let value = if plain {
            SiteValue::Plain
        } else if fixed {
            SiteValue::Constant
        } else {
            // A getter returning the same object at every read until a reactive write
            // (`stable`) never builds one.
            SiteValue::Getter {
                fresh: !stable && self.fresh(expression),
            }
        };
        let frozen = match unwrapped(expression) {
            Expression::StaticMemberExpression(member) if !fixed && !plain && !member.optional => {
                match unwrapped(&member.object) {
                    Expression::Identifier(object) => self
                        .symbol(object)
                        .filter(|&symbol| self.scoping.symbol_flags(symbol).is_const_variable())
                        .map(|symbol| (symbol, member.property.name.as_str().into())),
                    _ => None,
                }
            }
            _ => None,
        };
        Found {
            key: key.into(),
            value,
            span,
            stable,
            shape: self.shape(expression),
            this: this_of(expression, self.constant),
            frozen,
            known: self.known(expression),
        }
        .reffed()
    }

    /// The primitive the module's constants know `expression` is ([`Values::of`]'s `Known`),
    /// asked only of a literal, an untagged template, an operator's result or a binding's
    /// identifier ([`Tags::shape`]); never an array (a new object wherever it is written), nor
    /// an answer resting on built-ins a program may replace
    /// ([`Values::relies_on_builtins`]).
    fn known(&self, expression: &Expression<'_>) -> Option<Const> {
        if !matches!(self.shape(expression), Shape::Primitive | Shape::Binding(_)) {
            return None;
        }
        known(
            self.values.of(self.scoping, expression),
            self.values.relies_on_builtins(expression),
        )
    }

    /// What `expression` is, for aliasing: a binding's identifier, an expression that is always
    /// a primitive (a literal other than a regular expression, an untagged template, a unary,
    /// binary or update expression), or anything else.
    fn shape(&self, expression: &Expression<'_>) -> Shape {
        match unwrapped(expression) {
            Expression::Identifier(identifier) => {
                self.symbol(identifier).map_or(Shape::Other, Shape::Binding)
            }
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UpdateExpression(_)
            | Expression::PrivateInExpression(_) => Shape::Primitive,
            _ => Shape::Other,
        }
    }

    /// The one child the transform keeps, an expression (`tags`: the render plan's test for a
    /// container, the marker read) or a spread child's (not `tags`, no marker): written
    /// `children: value` when static, else behind a getter returning it.
    fn child(&self, expression: &Expression<'_>, tags: bool, span: Span) -> Found {
        let plain = self.plain(expression, tags, tags);
        let found = self.found("children", expression, plain, span);
        if plain {
            found
        } else {
            let stable = self.steady(expression);
            Found {
                value: SiteValue::Getter {
                    fresh: !stable && self.fresh(expression),
                },
                stable,
                frozen: None,
                ..found
            }
        }
    }

    /// What a tag's attributes and children pass.
    fn summary(&self, element: &JSXElement<'_>) -> Summary {
        let constant = self.constant;
        let mut summary = Summary::default();
        for attribute in &element.opening_element.attributes {
            solid_kernel::work::tick();
            match attribute {
                JSXAttributeItem::Attribute(attribute) => {
                    let JSXAttributeName::Identifier(name) = &attribute.name else {
                        summary
                            .unknown
                            .get_or_insert(Unproven::Namespaced(attribute.span));
                        continue;
                    };
                    let key = name.name.as_str();
                    let span = attribute.span;
                    // The official compiler sets the props object's prototype.
                    if key == "__proto__" {
                        summary.unknown.get_or_insert(Unproven::Prototype(span));
                        continue;
                    }
                    let found = match &attribute.value {
                        None => Found {
                            known: Some(Const::Bool(true)),
                            ..Found::primitive(key, span)
                        },
                        Some(value @ JSXAttributeValue::StringLiteral(_)) => Found {
                            known: known(self.values.of_attribute(self.scoping, value), false),
                            ..Found::primitive(key, span)
                        },
                        Some(JSXAttributeValue::ExpressionContainer(container)) => {
                            match container.expression.as_expression() {
                                Some(expression) => {
                                    let plain = self.plain(expression, true, true);
                                    literal_paths(
                                        key,
                                        expression,
                                        plain,
                                        &|value| {
                                            (constant(value) && !builds_object(value))
                                                || self.steady(value)
                                        },
                                        &|value| constant(value) && !builds_object(value),
                                        &mut summary.literals,
                                    );
                                    self.found(key, expression, plain, span)
                                }
                                None => Found::unknown(key, Unproven::Value(span), span),
                            }
                        }
                        // A getter building new nodes at each read.
                        Some(JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_)) => {
                            Found::nodes(key, span)
                        }
                    };
                    summary.found.push(found.reffed());
                }
                JSXAttributeItem::SpreadAttribute(spread) => {
                    // `{...name}`: a `const` object literal, checked once the walk is done.
                    if let Expression::Identifier(identifier) = unwrapped(&spread.argument)
                        && let Some(symbol) = self.symbol(identifier)
                        && self.scoping.symbol_flags(symbol).is_const_variable()
                    {
                        summary
                            .spreads
                            .push((symbol, identifier.span.start, spread.span));
                    } else if !self.literal_spread(&spread.argument, &mut summary) {
                        summary.unknown.get_or_insert(Unproven::Spread(spread.span));
                    }
                }
            }
        }
        // The children the transform keeps (a whitespace run with a line break, `{}` and
        // `{/* … */}` dropped): none passes no `children`, so an attribute keeps the key.
        let kept: Vec<&JSXChild<'_>> = element
            .children
            .iter()
            .filter(|child| {
                solid_kernel::work::tick();
                crate::jsx::component_child_kept(child)
            })
            .collect();
        // What the emitters write for them (`solid_emit_dom`'s `build_children`, `solid_emit_ssr`'s
        // `children`, the hydratable modes alike): one text child, `children: "text"`; one
        // expression or spread child the render plan finds static, `children: value`, else a
        // getter returning it; one element, fragment or component, a getter building it; several
        // children, text only included, a getter building a new array at each read.
        if let Some(first) = kept.first() {
            let span = first.span();
            let found = match kept.as_slice() {
                [JSXChild::Text(_)] => Found::primitive("children", span),
                [JSXChild::ExpressionContainer(container)] => {
                    match container.expression.as_expression() {
                        Some(expression) => self.child(expression, true, span),
                        None => Found::unknown("children", Unproven::Value(span), span),
                    }
                }
                // `{...value}`: the render plan's test for a spread child (no marker).
                [JSXChild::Spread(spread)] => self.child(&spread.expression, false, span),
                _ => Found::nodes("children", span),
            };
            summary.found.push(found);
        }
        summary.unique_literals();
        summary.last_writers();
        summary
    }

    fn element(&mut self, id: FnId, element: &JSXElement<'_>) {
        let summary = self.summary(element);
        let symbol = match &element.opening_element.name {
            JSXElementName::IdentifierReference(name) => self.symbol(name),
            _ => None,
        };
        let closing = match element
            .closing_element
            .as_ref()
            .map(|closing| &closing.name)
        {
            Some(JSXElementName::IdentifierReference(name)) => Some(name.span.start),
            _ => None,
        };
        let component = self
            .components
            .get_mut(&id)
            .expect("a qualifying component");
        component.seen += 1;
        component.see(symbol);
        component.closing.extend(closing);
        self.pending.push((id, summary, true));
    }

    /// `<o.k … />` with `o` an identifier: kept until the walk has seen what `o` holds.
    fn member_tag(&mut self, element: &JSXElement<'_>) {
        if self.members.is_empty() {
            return;
        }
        let JSXElementName::MemberExpression(member) = &element.opening_element.name else {
            return;
        };
        let JSXMemberExpressionObject::IdentifierReference(object) = &member.object else {
            return;
        };
        let Some(symbol) = self.symbol(object) else {
            return;
        };
        let summary = self.summary(element);
        self.member_tags.push(MemberTag {
            object: symbol,
            key: member.property.name.as_str().into(),
            at: object.span.start,
            summary,
        });
    }

    /// A direct call `Row(argument)` of a qualifying function's binding: a site whose
    /// argument is an object literal of constants ([`data_literal`]), each key holding its
    /// value (the literal is the props object); any other call is a site left unmatched.
    fn call(&mut self, call: &CallExpression<'_>) {
        let Expression::Identifier(callee) = unwrapped(&call.callee) else {
            return;
        };
        if call.optional {
            return;
        }
        let Some((id, symbol)) = self.bound(callee) else {
            return;
        };
        let constant = self.constant;
        let Some(Expression::ObjectExpression(object)) =
            call.arguments.first().and_then(Argument::as_expression)
        else {
            return;
        };
        if !data_literal(object, constant)
            .is_some_and(|keys| keys.iter().all(|(_, changing)| changing.is_none()))
        {
            return;
        }
        let mut summary = Summary::default();
        for property in &object.properties {
            solid_kernel::work::tick();
            if let ObjectPropertyKind::ObjectProperty(property) = property
                && let Some(key) = static_key(&property.key)
            {
                summary.found.push(Found {
                    key: key.into(),
                    value: SiteValue::Constant,
                    span: property.span,
                    stable: true,
                    shape: self.shape(&property.value),
                    this: this_of(&property.value, constant),
                    frozen: None,
                    known: self.known(&property.value),
                });
            }
        }
        summary.last_writers();
        let component = self
            .components
            .get_mut(&id)
            .expect("a qualifying component");
        component.seen += 1;
        component.see(Some(symbol));
        component.calls.insert(call.node_id());
        self.pending.push((id, summary, false));
    }

    /// `ROWS.map(Row)`, with `ROWS` an identifier and `Row` a qualifying function's binding:
    /// a row callback over `ROWS`, checked once the walk is done.
    fn row(&mut self, call: &CallExpression<'_>) {
        let Expression::StaticMemberExpression(member) = unwrapped(&call.callee) else {
            return;
        };
        if call.optional || member.optional || member.property.name != "map" {
            return;
        }
        let Expression::Identifier(array) = unwrapped(&member.object) else {
            return;
        };
        let [argument] = call.arguments.as_slice() else {
            return;
        };
        let Some(Expression::Identifier(callback)) = argument.as_expression().map(unwrapped) else {
            return;
        };
        let Some((id, symbol)) = self.bound(callback) else {
            return;
        };
        let Some(array_symbol) = self
            .symbol(array)
            .filter(|&symbol| self.scoping.symbol_flags(symbol).is_const_variable())
        else {
            return;
        };
        self.rows.push(Row {
            function: id,
            array: array_symbol,
            at: array.span.start,
        });
        let component = self
            .components
            .get_mut(&id)
            .expect("a qualifying component");
        component.see(Some(symbol));
        component.rows.insert(call.node_id());
    }

    /// `<For each={ROWS}>{Row}</For>` (Solid's `For`, proven), with `ROWS` a `const`'s
    /// identifier, `Row` a qualifying function's binding and the one child the transform keeps,
    /// no spread: rows over `ROWS`, as `ROWS.map(Row)`, checked once the walk is done.
    fn for_row(&mut self, element: &JSXElement<'_>) {
        if self.calls.component(element.node_id()) != Some(crate::calls::SolidComponent::For) {
            return;
        }
        let mut each = None;
        for attribute in &element.opening_element.attributes {
            solid_kernel::work::tick();
            match attribute {
                JSXAttributeItem::Attribute(attribute)
                    if matches!(&attribute.name, JSXAttributeName::Identifier(name)
                        if name.name == "each") =>
                {
                    each = match &attribute.value {
                        Some(JSXAttributeValue::ExpressionContainer(container)) => {
                            container.expression.as_expression().map(unwrapped)
                        }
                        _ => None,
                    };
                }
                JSXAttributeItem::Attribute(_) => {}
                JSXAttributeItem::SpreadAttribute(_) => return,
            }
        }
        let Some(Expression::Identifier(array)) = each else {
            return;
        };
        let mut kept = element.children.iter().filter(|child| {
            solid_kernel::work::tick();
            crate::jsx::component_child_kept(child)
        });
        let (Some(JSXChild::ExpressionContainer(child)), None) = (kept.next(), kept.next()) else {
            return;
        };
        let Some(Expression::Identifier(callback)) =
            child.expression.as_expression().map(unwrapped)
        else {
            return;
        };
        let Some((id, symbol)) = self.bound(callback) else {
            return;
        };
        let Some(array_symbol) = self
            .symbol(array)
            .filter(|&symbol| self.scoping.symbol_flags(symbol).is_const_variable())
        else {
            return;
        };
        self.rows.push(Row {
            function: id,
            array: array_symbol,
            at: array.span.start,
        });
        let component = self
            .components
            .get_mut(&id)
            .expect("a qualifying component");
        component.see(Some(symbol));
        component.for_rows.insert(callback.span.start);
    }

    /// Records a qualifying function that takes more than one parameter.
    fn parameters(&mut self, node: NodeId, parameters: &FormalParameters<'_>) {
        if (parameters.items.len() > 1 || parameters.rest.is_some())
            && let Some(id) = self.calls.function(node)
            && self.components.contains_key(&id)
        {
            self.parameters.insert(id);
        }
    }

    /// Whether the compiler passes `expression` as it is, evaluated once when the tag runs:
    /// the render plan's own test on the same JSX facts (`solid_plan`'s component props). A
    /// plain data property for an attribute or a child (`Dynamic::is_dynamic(true, true)`:
    /// Babel's `isDynamic(value, { checkMember: true, checkTags: true })`, a value the static
    /// marker marks, `/*@static*/`, passed plain), a source object of its own for a spread
    /// (`is_dynamic(false, false)`: the marker not read). An expression the JSX facts do not
    /// answer is not plain.
    fn plain(&self, expression: &Expression<'_>, tags: bool, marker: bool) -> bool {
        self.jsx
            .get(expression.node_id())
            .is_some_and(|dynamic| !dynamic.is_dynamic(tags, marker))
    }

    /// Whether a getter returning `expression` may return a new object at each read: it may
    /// build one ([`builds_object`]), or its value is a member read (a getter of the object may
    /// build one: `get item() { return {}; }`) or a global's (an accessor of the global object).
    /// A worklist over the operands that may be the value.
    fn fresh(&self, expression: &Expression<'_>) -> bool {
        if builds_object(expression) {
            return true;
        }
        let mut stack = vec![expression];
        while let Some(expression) = stack.pop() {
            solid_kernel::work::tick();
            match unwrapped(expression) {
                Expression::ConditionalExpression(conditional) => {
                    stack.push(&conditional.consequent);
                    stack.push(&conditional.alternate);
                }
                Expression::LogicalExpression(logical) => {
                    stack.push(&logical.left);
                    stack.push(&logical.right);
                }
                Expression::SequenceExpression(sequence) => {
                    stack.extend(sequence.expressions.last());
                }
                Expression::AssignmentExpression(assignment) => stack.push(&assignment.right),
                Expression::StaticMemberExpression(_)
                | Expression::ComputedMemberExpression(_)
                | Expression::PrivateFieldExpression(_) => return true,
                Expression::Identifier(identifier) if self.symbol(identifier).is_none() => {
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    /// Whether `expression`, passed plain or not (`plain`), is constant, and whether it is the
    /// same value, the same object, at every read ([`PropConstancy::stable`]): plain, a
    /// constant that builds no object, or [`Tags::steady`] (a bare read of a signal holding a
    /// value, `reads`, or such reads combined by operators that run no code).
    fn value(&self, expression: &Expression<'_>, plain: bool) -> (bool, bool) {
        if plain {
            return (true, true);
        }
        let fixed = (self.constant)(expression);
        let stable = (fixed && !builds_object(expression)) || self.steady(expression);
        (fixed, stable)
    }

    /// Whether a getter returning `expression` returns the same value, the same object, at
    /// every read until a reactive write, and runs no code of the program's but signal reads:
    /// a bare read of a signal holding a value (`reads`: `box()`), or an expression of the
    /// operators that run no code whatever their operands hold (`!`, `typeof`, `void`, `===`,
    /// `!==`, `?:`, `&&`, `||`, `??`) over such reads and constants that build no object
    /// (`!closed()`, `mode() === "edit"`, `on() ? "a" : "b"`, `box() ?? NONE`). Its value
    /// then follows the signals it reads and nothing else. Not an operator that converts its
    /// operand (`+`, `-`, `<`, `==`, a template: an object's `valueOf`, `toString` or
    /// `Symbol.toPrimitive` runs, which may count its calls), `in` or `instanceof` (a proxy's
    /// `has` trap, `Symbol.hasInstance`); not a call that is no bare signal read
    /// (`next() * 1`: a value per read), a member, or a binding the evaluation fact does not
    /// prove constant (a `let` a call reassigns). A worklist over the operands, entered only
    /// when the value is no bare read: what a getter of a constant or a bare read is, is
    /// asked as before.
    fn steady(&self, expression: &Expression<'_>) -> bool {
        if (self.reads)(expression) {
            return true;
        }
        if !runs_no_code(unwrapped(expression)) {
            return false;
        }
        let mut stack = vec![expression];
        while let Some(expression) = stack.pop() {
            solid_kernel::work::tick();
            let expression = unwrapped(expression);
            match expression {
                Expression::UnaryExpression(unary) if runs_no_code(expression) => {
                    stack.push(&unary.argument);
                }
                Expression::BinaryExpression(binary) if runs_no_code(expression) => {
                    stack.push(&binary.left);
                    stack.push(&binary.right);
                }
                Expression::ConditionalExpression(conditional) => {
                    stack.push(&conditional.test);
                    stack.push(&conditional.consequent);
                    stack.push(&conditional.alternate);
                }
                Expression::LogicalExpression(logical) => {
                    stack.push(&logical.left);
                    stack.push(&logical.right);
                }
                leaf => {
                    if !((self.reads)(leaf) || ((self.constant)(leaf) && !builds_object(leaf))) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// A spread of an object literal of plain data properties at static keys: each its own
    /// attribute. `false` for anything else.
    fn literal_spread(&self, argument: &Expression<'_>, summary: &mut Summary) -> bool {
        let Expression::ObjectExpression(object) = argument.without_parentheses() else {
            return false;
        };
        // The literal passed as it is, one source object: every value read from it is the one
        // evaluated when the tag ran.
        let plain = self.plain(argument, false, false);
        let start = summary.found.len();
        for property in &object.properties {
            solid_kernel::work::tick();
            // A data property at a static key (a getter or a method is another kind).
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                summary.found.truncate(start);
                return false;
            };
            let Some(key) = static_key(&property.key) else {
                summary.found.truncate(start);
                return false;
            };
            let found = self.found(key, &property.value, plain, property.span);
            summary.found.push(found);
        }
        // Behind a getter, the compiler passes the literal as a function source (`merge(() =>
        // ({ … }))`), evaluated again at the read of any key: one value computed anew there
        // runs at every read of the others too.
        if !plain && summary.found[start..].iter().any(|found| !found.stable) {
            for found in &mut summary.found[start..] {
                solid_kernel::work::tick();
                found.stable = false;
            }
        }
        true
    }
}

impl Component {
    /// One more site naming `symbol`: all must name the same binding.
    fn see(&mut self, symbol: Option<SymbolId>) {
        if self.symbol.is_none() {
            self.symbol = symbol;
        } else if symbol != self.symbol {
            self.seen = u32::MAX;
        }
    }
}

/// A property key written statically (an identifier, or a string), other than `__proto__`.
fn static_key<'b>(key: &'b PropertyKey<'_>) -> Option<&'b str> {
    match key {
        PropertyKey::StaticIdentifier(key) => Some(key.name.as_str()),
        PropertyKey::StaticStringLiteral(key) => key.value.as_str(),
        _ => None,
    }
    .filter(|key| *key != "__proto__")
}

/// How many keys deep [`literal_paths`] follows nested literals.
const LITERAL_DEPTH: usize = 8;

/// Whether an object literal holds only data properties at static keys (no getter, setter,
/// method, spread, computed key or `__proto__`): what it holds at a key is that property's
/// value, which no code of its own computes, and nothing names the literal itself.
fn data_object(object: &ObjectExpression<'_>) -> bool {
    object.properties.iter().all(|property| {
        solid_kernel::work::tick();
        matches!(property, ObjectPropertyKind::ObjectProperty(property)
            if static_key(&property.key).is_some())
    })
}

/// The key paths an attribute's value (`expression`, at `key`) shows through object literals of
/// data properties ([`data_object`]), into `out`: `key` itself when its value is one, then each
/// of its properties, through nested literals (up to [`LITERAL_DEPTH`] keys; a worklist). A
/// path is an object when its value is such a literal, and stable when it reads the same value,
/// the same object, at every read of the prop: always when the compiler passes the attribute
/// plain (evaluated once, when the tag runs); behind a getter (the literal built again at each
/// read) when the value is `stable` (a constant that builds no object, a bare read of a signal
/// holding a value, or such reads combined by operators that run no code: [`Tags::steady`]).
/// An object built behind a getter is new at each read, which nothing else holds: what matters
/// is what it holds. Behind a getter every value the literal holds, at any depth, runs again at
/// each read of the prop, a sibling of the path's too (`inbox={{ value: "x", id: next() }}`:
/// each moved read of `props.inbox.value` calls `next()` once more). So such a literal shows
/// no path unless every value in it is a nested literal of data or `stable`. A path is fixed
/// when no reactive write changes it either: plain, or `fixed` (a constant that builds no
/// object).
fn literal_paths(
    key: &str,
    expression: &Expression<'_>,
    plain: bool,
    stable: &dyn Fn(&Expression<'_>) -> bool,
    fixed: &dyn Fn(&Expression<'_>) -> bool,
    out: &mut Vec<(Vec<CompactStr>, LiteralPath)>,
) {
    let Expression::ObjectExpression(object) = unwrapped(expression) else {
        return;
    };
    if !data_object(object) || !(plain || quiet(object, stable)) {
        return;
    }
    let root = vec![CompactStr::from(key)];
    out.push((
        root.clone(),
        LiteralPath {
            tags: 1,
            object: true,
            stable: plain,
            fixed: plain,
        },
    ));
    let mut stack = vec![(root, &**object)];
    while let Some((path, object)) = stack.pop() {
        for property in &object.properties {
            solid_kernel::work::tick();
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                continue;
            };
            let Some(name) = static_key(&property.key) else {
                continue;
            };
            let mut child = path.clone();
            child.push(name.into());
            let value = &property.value;
            match unwrapped(value) {
                Expression::ObjectExpression(inner)
                    if child.len() < LITERAL_DEPTH && data_object(inner) =>
                {
                    out.push((
                        child.clone(),
                        LiteralPath {
                            tags: 1,
                            object: true,
                            stable: plain,
                            fixed: plain,
                        },
                    ));
                    stack.push((child, &**inner));
                }
                _ => out.push((
                    child,
                    LiteralPath {
                        tags: 1,
                        object: false,
                        stable: plain || stable(value),
                        fixed: plain || fixed(value),
                    },
                )),
            }
        }
    }
}

/// A value [`PropConstancy::constant`] can name: a primitive the constants know (`Known`), not
/// an array (a new object wherever it is written in place), and not an answer resting on the
/// realm's built-ins (`relies`).
fn known(value: Value, relies: bool) -> Option<Const> {
    match value {
        Value::Known(Const::Array(_)) => None,
        Value::Known(value) if !relies => Some(value),
        _ => None,
    }
}

/// Whether evaluating the object literal `object` again runs nothing but what `stable` allows
/// ([`literal_paths`] behind a getter): every value, at any depth, a nested literal of data
/// ([`data_object`], up to [`LITERAL_DEPTH`] keys) or `stable`. A worklist.
fn quiet(object: &ObjectExpression<'_>, stable: &dyn Fn(&Expression<'_>) -> bool) -> bool {
    let mut stack = vec![(1, object)];
    while let Some((depth, object)) = stack.pop() {
        for property in &object.properties {
            solid_kernel::work::tick();
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                return false;
            };
            match unwrapped(&property.value) {
                Expression::ObjectExpression(inner)
                    if depth + 1 < LITERAL_DEPTH && data_object(inner) =>
                {
                    stack.push((depth + 1, &**inner));
                }
                value if stable(value) => {}
                _ => return false,
            }
        }
    }
    true
}

/// Whether `expression` is an operator that runs no code of the program's whatever its operands
/// hold ([`Tags::steady`]): `!`, `typeof`, `void`, `===`, `!==`, `?:`, `&&`, `||`, `??`. Each
/// tests or compares without converting an object (no `valueOf`, `toString`,
/// `Symbol.toPrimitive`, proxy trap or `Symbol.hasInstance`). Its operands are not looked at.
fn runs_no_code(expression: &Expression<'_>) -> bool {
    match expression {
        Expression::UnaryExpression(unary) => matches!(
            unary.operator,
            UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void
        ),
        Expression::BinaryExpression(binary) => matches!(
            binary.operator,
            BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
        ),
        Expression::ConditionalExpression(_) | Expression::LogicalExpression(_) => true,
        _ => false,
    }
}

/// Whether evaluating `expression` may build a new object (a literal, a function, a call's
/// result, `new`, a regular expression, JSX): a constant such value is equal at each
/// evaluation, never the same object. A worklist over the operands that may be the value.
fn builds_object(expression: &Expression<'_>) -> bool {
    let mut stack = vec![expression];
    while let Some(expression) = stack.pop() {
        solid_kernel::work::tick();
        match unwrapped(expression) {
            Expression::ConditionalExpression(conditional) => {
                stack.push(&conditional.consequent);
                stack.push(&conditional.alternate);
            }
            Expression::LogicalExpression(logical) => {
                stack.push(&logical.left);
                stack.push(&logical.right);
            }
            Expression::SequenceExpression(sequence) => {
                stack.extend(sequence.expressions.last());
            }
            Expression::AssignmentExpression(assignment) => stack.push(&assignment.right),
            Expression::Identifier(_)
            | Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::UpdateExpression(_)
            | Expression::PrivateInExpression(_)
            | Expression::ThisExpression(_)
            | Expression::Super(_) => {}
            _ => return true,
        }
    }
    false
}

/// The keys of an object literal of data properties at static keys (no getter, setter,
/// method, spread, computed key or `__proto__`), each with its span when its value is not
/// constant (or the key is `ref`, which the compiler treats as a function to call); `None`
/// for any other literal.
fn data_literal(
    object: &ObjectExpression<'_>,
    constant: &dyn Fn(&Expression<'_>) -> bool,
) -> Option<Vec<(CompactStr, Option<Span>)>> {
    let mut keys = Vec::with_capacity(object.properties.len());
    for property in &object.properties {
        solid_kernel::work::tick();
        // Getters, setters and methods are another variant in oxc
        // (`ObjectPropertyKind::MethodProperty`), so an `ObjectProperty` is always a data
        // property: no test of its kind is needed, and none could be made. The evaluation
        // fact answers `Settled::Invariant` for any function value, so a getter taken for a
        // data property would read as a constant: `getters_and_methods_are_another_variant`
        // (tests/prop_constancy.rs) pins the parser's split. `literal_spread` and the
        // member-holder walk rely on it too.
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return None;
        };
        let key = static_key(&property.key)?;
        let fixed = key != "ref" && constant(&property.value);
        keys.push((key.into(), (!fixed).then_some(property.span)));
    }
    Some(keys)
}

/// Whether an array literal's every element is a primitive literal or an object literal of
/// constants ([`data_literal`]): a row read from it never changes while no code writes it.
fn row_literal(array: &ArrayExpression<'_>, constant: &dyn Fn(&Expression<'_>) -> bool) -> bool {
    array.elements.iter().all(|element| {
        solid_kernel::work::tick();
        match element {
            ArrayExpressionElement::SpreadElement(_) => false,
            ArrayExpressionElement::Elision(_) => true,
            element => match element.as_expression().map(unwrapped) {
                Some(Expression::ObjectExpression(object)) => data_literal(object, constant)
                    .is_some_and(|keys| keys.iter().all(|(_, changing)| changing.is_none())),
                Some(
                    expression @ (Expression::StringLiteral(_)
                    | Expression::NumericLiteral(_)
                    | Expression::BooleanLiteral(_)
                    | Expression::NullLiteral(_)
                    | Expression::BigIntLiteral(_)),
                ) => constant(expression),
                _ => false,
            },
        }
    })
}

/// `Object.freeze(literal)`, `Object` the realm's (no binding of the module names it, and
/// the realm's built-ins are assumed intact, as [`Calls`] assumes them), `literal` an object
/// literal of properties at static keys (no spread, computed key or `__proto__`): each own data
/// property's key (a value, or a method: never a getter or a setter, nor a key written twice),
/// with whether its value, called with another `this`, is inert ([`this_of`]; a method is a
/// non-arrow function). A `const` initialized so holds a frozen object from before any read of
/// it (a read before its initialization throws): `o.k` reads the same own property, never
/// written or redefined, at every read. `None` for anything else.
fn frozen_literal(
    scoping: &Scoping,
    call: &CallExpression<'_>,
    constant: &dyn Fn(&Expression<'_>) -> bool,
) -> Option<FxHashMap<CompactStr, This>> {
    let Expression::StaticMemberExpression(callee) = unwrapped(&call.callee) else {
        return None;
    };
    let Expression::Identifier(object) = unwrapped(&callee.object) else {
        return None;
    };
    let global = object
        .reference_id
        .get()
        .is_some_and(|reference| scoping.get_reference(reference).symbol_id().is_none());
    if call.optional
        || callee.optional
        || callee.property.name != "freeze"
        || object.name != "Object"
        || !global
    {
        return None;
    }
    let [argument] = call.arguments.as_slice() else {
        return None;
    };
    let Some(Expression::ObjectExpression(literal)) = argument.as_expression().map(unwrapped)
    else {
        return None;
    };
    // Each key with its value's `this`, `None` once it is an accessor or written twice.
    let mut keys: FxHashMap<CompactStr, Option<This>> = FxHashMap::default();
    for property in &literal.properties {
        solid_kernel::work::tick();
        let (key, this) = match property {
            ObjectPropertyKind::ObjectProperty(property) => (
                static_key(&property.key)?,
                Some(this_of(&property.value, constant)),
            ),
            ObjectPropertyKind::MethodProperty(method) => (
                static_key(&method.key)?,
                (method.kind == ObjectMethodKind::Method).then(|| {
                    if function_returns_constant(&method.value, constant) {
                        This::Function(method.value.node_id())
                    } else {
                        This::Bound
                    }
                }),
            ),
            ObjectPropertyKind::SpreadProperty(_) => return None,
        };
        keys.entry(key.into())
            .and_modify(|slot| *slot = None)
            .or_insert(this);
    }
    Some(
        keys.into_iter()
            .filter_map(|(key, this)| Some((key, this?)))
            .collect(),
    )
}

/// Whether `expression`'s value, called with the props object as `this`, is inert
/// ([`This`]): an arrow function or a non-arrow function literal (inert unless its code names
/// `this`, `super` or `arguments`, [`This::Function`]) returning a constant
/// ([`returns_constant`]); anything else may not be.
fn this_of(expression: &Expression<'_>, constant: &dyn Fn(&Expression<'_>) -> bool) -> This {
    match unwrapped(expression) {
        Expression::ArrowFunctionExpression(arrow)
            if !arrow.r#async
                && match arrow.get_expression() {
                    Some(expression) => no_parameters(&arrow.params) && constant(expression),
                    None => {
                        returns_constant(&arrow.params, arrow.body.as_function_body(), constant)
                    }
                } =>
        {
            This::Free
        }
        Expression::FunctionExpression(function)
            if function_returns_constant(function, constant) =>
        {
            This::Function(function.node_id())
        }
        _ => This::Bound,
    }
}

/// Whether a non-arrow function, called with no argument or any, returns the same value at
/// every call (its `this` and `arguments` aside: [`This::Function`]): not `async` nor a
/// generator (each call builds a new promise or iterator), and [`returns_constant`].
fn function_returns_constant(
    function: &Function<'_>,
    constant: &dyn Fn(&Expression<'_>) -> bool,
) -> bool {
    !function.r#async
        && !function.generator
        && returns_constant(&function.params, function.body.as_deref(), constant)
}

fn no_parameters(params: &FormalParameters<'_>) -> bool {
    params.items.is_empty() && params.rest.is_none()
}

/// Whether a function of these parameters and this body returns the same value at every call:
/// no parameter (an argument could reach the value returned), and a body that returns nothing
/// or a constant (`constant`) in its one statement.
fn returns_constant(
    params: &FormalParameters<'_>,
    body: Option<&FunctionBody<'_>>,
    constant: &dyn Fn(&Expression<'_>) -> bool,
) -> bool {
    no_parameters(params)
        && body.is_some_and(|body| match body.statements.as_slice() {
            [] => true,
            [Statement::ReturnStatement(statement)] => {
                statement.argument.as_ref().is_none_or(constant)
            }
            _ => false,
        })
}

/// The second walk: what each `const` asked about holds ([`Literal`]).
struct Literals<'w> {
    scoping: &'w Scoping,
    constant: &'w dyn Fn(&Expression<'_>) -> bool,
    wanted: FxHashSet<SymbolId>,
    found: FxHashMap<SymbolId, Literal>,
}

impl<'a> Visit<'a> for Literals<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let BindingPattern::BindingIdentifier(id) = &declarator.id
            && let Some(symbol) = id.symbol_id.get()
            && self.wanted.contains(&symbol)
            && self.scoping.symbol_flags(symbol).is_const_variable()
            && let Some(init) = &declarator.init
        {
            let literal = match unwrapped(init) {
                Expression::ObjectExpression(object) => {
                    data_literal(object, self.constant).map(Literal::Object)
                }
                Expression::ArrayExpression(array) => {
                    row_literal(array, self.constant).then_some(Literal::Rows)
                }
                Expression::CallExpression(call) => {
                    frozen_literal(self.scoping, call, self.constant).map(Literal::Frozen)
                }
                _ => None,
            };
            if let Some(literal) = literal {
                self.found.insert(symbol, literal);
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }
}

impl<'a> Visit<'a> for Tags<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if let Some(id) = self.component(&element.opening_element) {
            self.element(id, element);
        } else {
            self.member_tag(element);
            self.for_row(element);
        }
        walk::walk_jsx_element(self, element);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.call(call);
        self.row(call);
        walk::walk_call_expression(self, call);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        self.parameters(function.node_id(), &function.params);
        self.functions.push(function.node_id());
        walk::walk_function(self, function, flags);
        self.functions.pop();
    }

    fn visit_this_expression(&mut self, _: &ThisExpression) {
        self.uses_this.extend(self.functions.last().copied());
    }

    fn visit_super(&mut self, _: &Super) {
        self.uses_this.extend(self.functions.last().copied());
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        // A function's own `arguments` (no binding names it): its call's arguments.
        if identifier.name == "arguments" && self.symbol(identifier).is_none() {
            self.uses_this.extend(self.functions.last().copied());
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.parameters(arrow.node_id(), &arrow.params);
        walk::walk_arrow_function_expression(self, arrow);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        // `const o = { k: <function>, … }` holding a function run by member tags.
        if !self.members.is_empty()
            && let BindingPattern::BindingIdentifier(id) = &declarator.id
            && let Some(symbol) = id.symbol_id.get()
            && self.scoping.symbol_flags(symbol).is_const_variable()
            && let Some(Expression::ObjectExpression(object)) =
                declarator.init.as_ref().map(unwrapped)
        {
            for property in &object.properties {
                solid_kernel::work::tick();
                if let ObjectPropertyKind::ObjectProperty(property) = property
                    && let Some(key) = static_key(&property.key)
                    && let node = match unwrapped(&property.value) {
                        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
                        Expression::FunctionExpression(function) => Some(function.node_id()),
                        _ => None,
                    }
                    && let Some(function) = node.and_then(|node| self.calls.function(node))
                    && self.members.contains(&function)
                {
                    self.held.insert((symbol, key.into()), function);
                }
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }
}

/// How each binding of the module is used where a props object could be handed on
/// (opus-pr151 B1): the bindings with a reference anywhere but a read of one of its members, an
/// object pattern's initializer or a JSX spread's argument ([`HandedOn::escapes`]), and the
/// bindings a `const`/`let` declarator's initializer hands one on to, as the whole initializer
/// (an alias, `const p = props`) or as an argument of the call that is the whole initializer
/// (`const m = merge(d, props)`) ([`HandedOn::into`]), and the static keys of the methods
/// called on one ([`HandedOn::receivers`]).
///
/// A props object used only these ways is never written through code the component does not
/// show: a member read reads (never a method's receiver: `props.f()` hands `this` on, the
/// asker's to check: [`HandedOn::receivers`]), an object pattern reads, a JSX spread is read by `mergeProps` (but a spread at a component tag that
/// passes no attribute and no child the transform keeps: the component may get the object
/// itself, `createComponent(D, props)`, or `merge`'s one truthy source, `mergeProps(props,
/// none)`; an escape), and a binding it flows into is the
/// asker's to check (Solid's `merge`/`omit` results and aliases are props objects of their own;
/// any other binding is a hand-off). Any other use (an argument, `Object.assign(props, …)`,
/// `[props]`, `q = props`, `p={props}`, a returned or stored value, a member as an assignment,
/// update, `delete` or destructuring target, a method's receiver at a key not written
/// statically) is an escape.
///
/// One walk of the module, built on first use by a reader about to drop a report; a hash-set
/// insertion per escaping reference, nothing per other node.
#[derive(Debug, Default)]
pub struct HandedOn {
    escapes: rustc_hash::FxHashSet<SymbolId>,
    into: FxHashMap<SymbolId, Vec<SymbolId>>,
    receivers: FxHashMap<SymbolId, Vec<CompactStr>>,
}

impl HandedOn {
    pub fn find(program: &Program<'_>, scoping: &Scoping) -> Self {
        let mut walk = Handing {
            scoping,
            found: HandedOn::default(),
            target: 0,
        };
        walk.visit_program(program);
        walk.found
    }

    /// Whether some reference to `symbol` may hand it on (see the type's documentation).
    pub fn escapes(&self, symbol: SymbolId) -> bool {
        self.escapes.contains(&symbol)
    }

    /// The bindings a declarator's initializer hands `symbol` on to.
    pub fn into(&self, symbol: SymbolId) -> &[SymbolId] {
        self.into.get(&symbol).map_or(&[], Vec::as_slice)
    }

    /// The static keys of the members of `symbol` called as methods (`props.f()`,
    /// `props["f"]()`, `props.f?.()`, ``props.f`…` ``): each call hands `symbol` on as the
    /// callee's `this`, which is the asker's to check (`PropConstancy::inert_method`). A method
    /// called at a key not written statically is an escape ([`HandedOn::escapes`]).
    pub fn receivers(&self, symbol: SymbolId) -> &[CompactStr] {
        self.receivers.get(&symbol).map_or(&[], Vec::as_slice)
    }
}

/// The walk of [`HandedOn::find`].
struct Handing<'s> {
    scoping: &'s Scoping,
    found: HandedOn,
    /// Inside an assignment, update or `delete` target: a member's object there is written.
    target: u32,
}

/// `expression` through parentheses and TypeScript's wrappers.
fn unwrapped<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

impl Handing<'_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        let reference = identifier.reference_id.get()?;
        self.scoping.get_reference(reference).symbol_id()
    }

    fn escape(&mut self, identifier: &IdentifierReference<'_>) {
        if let Some(symbol) = self.symbol(identifier) {
            self.found.escapes.insert(symbol);
        }
    }

    /// A member's object: read, unless the member is written (an escape then).
    fn object(&mut self, object: &Expression<'_>) -> bool {
        match object {
            Expression::Identifier(identifier) => {
                if self.target > 0 {
                    self.escape(identifier);
                }
                true
            }
            _ => false,
        }
    }

    /// A callee whose member hands its object on as `this` (`props.f()`, `(props.f)()`,
    /// `props.f?.()`, ``props.f`…` ``).
    /// The method's key is kept when written statically ([`HandedOn::receivers`]); any other
    /// is an escape.
    fn receiver(&mut self, callee: &Expression<'_>) {
        fn computed<'k>(member: &'k ComputedMemberExpression<'_>) -> Option<&'k str> {
            match unwrapped(&member.expression) {
                Expression::StringLiteral(key) => key.value.as_str(),
                _ => None,
            }
        }
        let (object, key) = match unwrapped(callee) {
            Expression::StaticMemberExpression(member) => {
                (&member.object, Some(member.property.name.as_str()))
            }
            Expression::ComputedMemberExpression(member) => (&member.object, computed(member)),
            Expression::PrivateFieldExpression(member) => (&member.object, None),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => {
                    (&member.object, Some(member.property.name.as_str()))
                }
                ChainElement::ComputedMemberExpression(member) => {
                    (&member.object, computed(member))
                }
                ChainElement::PrivateFieldExpression(member) => (&member.object, None),
                _ => return,
            },
            _ => return,
        };
        let Expression::Identifier(identifier) = unwrapped(object) else {
            return;
        };
        match key.zip(self.symbol(identifier)) {
            Some((key, symbol)) => self
                .found
                .receivers
                .entry(symbol)
                .or_default()
                .push(key.into()),
            None => self.escape(identifier),
        }
    }

    /// A call, its arguments' identifiers handed on to `into` when it is a declarator's whole
    /// initializer.
    fn call<'a>(&mut self, call: &CallExpression<'a>, into: Option<SymbolId>) {
        solid_kernel::work::tick();
        self.receiver(&call.callee);
        self.visit_expression(&call.callee);
        for argument in &call.arguments {
            solid_kernel::work::tick();
            match (into, argument.as_expression().map(unwrapped)) {
                (Some(into), Some(Expression::Identifier(identifier))) => {
                    if let Some(symbol) = self.symbol(identifier) {
                        self.found.into.entry(symbol).or_default().push(into);
                    }
                }
                _ => self.visit_argument(argument),
            }
        }
    }
}

impl<'a> Visit<'a> for Handing<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        solid_kernel::work::tick();
        self.escape(identifier);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        solid_kernel::work::tick();
        if !self.object(&member.object) {
            self.visit_expression(&member.object);
        }
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        solid_kernel::work::tick();
        if !self.object(&member.object) {
            self.visit_expression(&member.object);
        }
        // The key is read whatever the member is.
        let target = std::mem::take(&mut self.target);
        self.visit_expression(&member.expression);
        self.target = target;
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.call(call, None);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.receiver(&tagged.tag);
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        self.target += 1;
        walk::walk_simple_assignment_target(self, target);
        self.target -= 1;
    }

    fn visit_assignment_target(&mut self, target: &AssignmentTarget<'a>) {
        self.target += 1;
        walk::walk_assignment_target(self, target);
        self.target -= 1;
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        let delete = unary.operator == UnaryOperator::Delete;
        self.target += u32::from(delete);
        walk::walk_unary_expression(self, unary);
        self.target -= u32::from(delete);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        // A component tag's props argument is the transform's: its spreads and one object
        // literal of its attributes and kept children, as they are when there is one source,
        // through `mergeProps` otherwise (`solid_emit_dom`'s and `solid_emit_ssr`'s
        // `build_component`). Solid 2.0.4's `merge` returns its one truthy source as it is
        // ("a single non-function source is returned as is"), and a spread may be `undefined`
        // at run time. So unless the tag also passes that object literal, a source that is
        // always an object (an attribute other than `ref`, whose target the transform may
        // drop; a child the transform keeps, `crate::jsx::component_child_kept`), any spread of
        // a binding may be the component's props object itself, which it may write: an escape.
        // A tag with that literal gets a `merge` view, which ignores writes.
        let opening = &element.opening_element;
        if crate::jsx::is_component_tag(&opening.name)
            && !opening.attributes.iter().any(|attribute| {
                matches!(attribute, JSXAttributeItem::Attribute(attribute)
                    if !attribute.is_identifier("ref"))
            })
            && !element
                .children
                .iter()
                .any(crate::jsx::component_child_kept)
        {
            for attribute in &opening.attributes {
                solid_kernel::work::tick();
                if let JSXAttributeItem::SpreadAttribute(spread) = attribute
                    && let Expression::Identifier(identifier) = unwrapped(&spread.argument)
                {
                    self.escape(identifier);
                }
            }
        }
        walk::walk_jsx_element(self, element);
    }

    fn visit_jsx_spread_attribute(&mut self, spread: &JSXSpreadAttribute<'a>) {
        // `mergeProps` reads the spread object's keys and values.
        if !matches!(unwrapped(&spread.argument), Expression::Identifier(_)) {
            walk::walk_jsx_spread_attribute(self, spread);
        }
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        let Some(init) = &declarator.init else {
            return walk::walk_variable_declarator(self, declarator);
        };
        match (&declarator.id, unwrapped(init)) {
            // An object pattern reads the keys it names (a rest copies the rest).
            (BindingPattern::ObjectPattern(pattern), Expression::Identifier(_)) => {
                self.visit_object_pattern(pattern);
            }
            (BindingPattern::BindingIdentifier(id), init) => {
                let into = id.symbol_id.get();
                match (into, init) {
                    (Some(into), Expression::Identifier(identifier)) => {
                        if let Some(symbol) = self.symbol(identifier) {
                            self.found.into.entry(symbol).or_default().push(into);
                        }
                    }
                    (into, Expression::CallExpression(call)) => self.call(call, into),
                    _ => walk::walk_variable_declarator(self, declarator),
                }
            }
            _ => walk::walk_variable_declarator(self, declarator),
        }
    }
}
