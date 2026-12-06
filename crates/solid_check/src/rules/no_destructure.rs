//! `solid/no-destructure`: a component's props destructured, in its parameter
//! (`function Greeting({ name })`, eslint-plugin-solid's `no-destructure`), in its body
//! (`const { name } = props`, which eslint-plugin-solid reports under `reactivity`), or a prop's
//! value destructured in its body (`const { address } = props.inbox`, also `reactivity` there).
//!
//! Props are getters: the compiler passes `name={user().name}` to a component as a getter, and
//! the component sees a change only where it reads `props.name` in a tracked place.
//! Destructuring reads every prop once, when the component runs.
//!
//! The props are the component's parameter and what Solid derives from it in the body
//! (`merge(defaults, props)`, `mergeProps`, `omit(props, ...)`, `splitProps(props, ...)`, imported
//! from Solid): their members are the same getters.
//!
//! - **Parameter**: reported unless no local it binds is read anywhere but where Solid binds a
//!   value once by design (`tracked::read_beyond_once`: a native element's event handler or
//!   `ref` given the local itself, a component's tag, a `/*@static*/` value), or nothing is
//!   read at all (`({})`, unused locals): there the local holds what `props.key` would, whatever
//!   the parent passes later. Nor when every key the pattern takes is a prop constant at every
//!   render site (the per-prop constancy fact, `CheckCx::prop_constancy`: the component is
//!   rendered only by this module's tags, each passing a constant, a value the compiler writes
//!   as a plain data property (#145) or nothing at the key, with no spread, and its props never
//!   written nor handed on (`CheckCx::props_unwritten`); a plain local, or a default the
//!   evaluation fact proves constant; a rest only when every prop is): each local holds what `props.key` reads at every read, which never
//!   changes. Setup code counts: what it computes from the local is stale (a
//!   runtime oracle rendered both forms and updated the props). Fixed when it can be written faithfully: every property a
//!   plain `key` or `key: local` (no default, no nested pattern, no rest, no computed key but a
//!   string literal), every use of the locals a read (`local` becomes `props.key`, a shorthand
//!   `{ local }` becomes `{ local: props.key }`), and the name `props` bound or read nowhere in
//!   the function but by a local the fix removes (`({ props })` becomes `(props)`, its uses
//!   `props.props`). A default is not fixed: `merge({ a: 5 }, props)` keeps an explicit
//!   `a={undefined}` (Solid's `merge` takes a key that is present), the default does not; a rest
//!   would need `omit`, which a Solid 1 project does not have.
//! - **Body, the props object** (`const { a } = props`): reported like the parameter (the
//!   same constancy exception, through `merge`/`omit`); no
//!   fix (what the rest of the body expects of the locals varies).
//! - **Body, a prop's value** (`const { a, b } = props.inbox`, `const [first] = props.items`):
//!   reported when one of its locals is used in a position of the component's JSX that the
//!   compiler tracks (reads through it included: `address()`, `user.name`), so a pattern used
//!   only in event handlers, effects or setup code is not. Destructuring reads the prop once and
//!   each member once: had the JSX read `props.inbox.address()`, the compiler would have tracked
//!   the prop (a new object from the parent) and the member (a store's write). Fixed when the
//!   declaration is that one pattern of plain properties or elements and every use of its locals
//!   is a read where the root (`props`) means the same binding: each use reads the member there
//!   (`address` becomes `props.inbox.address`) and the declaration goes. Not an array pattern
//!   (`const [first] = props.tags`): it iterates the value, and `props.tags[0]` is the same read
//!   only over an array, which nothing proves of a prop's member (a `Set` has no `0`, a
//!   string's is half a surrogate pair; #146).
//!
//! Both fixes keep a call unbound: a called local becomes `(0, props.key)()`, so the callee's
//! `this` stays `undefined` (`props.key()` would pass the props), and `{show()}` still inserts
//! the callee itself (the compiler's plain zero-argument call: with no props, nothing). Not
//! fixed: a local called in a function of the component's own (`onClick={() => onPick()}`), which
//! may run after the first render, where an absent prop throws a message naming the callee as
//! written (`onPick is not a function`); a local used as a tag (`<Icon />`), which the server
//! build would call as a method (`props.Icon({...})`).
//!
//! Nor where a use would lose what TypeScript narrowed (#170), in a file it may check: a local
//! keeps its narrowing inside a function created after the test and through an aliased
//! condition (`const ok = typeof a === "string"`), a property read neither. So no fix where a
//! use the fix replaces sits in a function (a handler, a callback) inside the one whose test
//! narrowed the local, a sibling of the same destructuring, or (for a prop's value) what the
//! access reads (`if (!props.inbox) return null;` before `const { a } = props.inbox`); where an
//! aliased condition narrowed it; nor where a use is `typeof local` in a type (`typeof
//! props.key` names the property's declared type). The tests are those the narrowing fact of
//! `components-return-once` reads (`narrowing::Narrowing`): an `if`, loop or `?:` test (a test
//! within a `do`'s body or a `for`'s initializer too), a `switch`, a logical operator's left,
//! and whatever is given to a call made as a statement, an optional one too (an assertion
//! function's: `assert(typeof a === "string")`), with the `const`s they read followed (an
//! aliased condition, a destructured discriminant: `const { kind } = item`). Where that evidence
//! is uncertain the fix is withheld: a `const` not found where it is looked for, and a pragma
//! TypeScript versions read apart (`solid_semantic::pragmas::ambiguous`: whether TypeScript
//! checks the file is unknowable).
//!
//! Nor, in any file (checked, unchecked or `// @ts-nocheck`), where the component writes
//! anything the moved reads could see: a member written in any way (`=`, a compound
//! assignment, `++`/`--`, a destructuring assignment's target, a `for…in`/`for…of` head:
//! `for (props.inbox of list)`), since the object may be the props, a props member or an alias
//! of either (`const box = props.inbox; box.value = …`); a `delete`; a props object's binding
//! written (`props = other`); a replaced local written. TypeScript narrows a reference by what
//! is assigned to it, and the read moved to the use sees the new value where the local kept
//! the old one. Any member write withholds the fix, an unrelated object's too (`ref.current =
//! el`): a cost in fixes for a rule with no alias tracking.
//!
//! The member fix is not offered where the component may hand on a value at a path strictly
//! above one of the locals' (#181): the fix moves each read (`props.inbox.value`) from the
//! destructuring to its use, and code given an object that read goes through may change what it
//! sees (`Object.assign(props.inbox, { value: "after" })`: the local kept `"before"`;
//! `solid_equiv/tests/no_destructure.rs`). Above every path: the props object itself, Solid's
//! `merge`/`omit`/`splitProps` of it, a method of it called (`props.onPick()`: `this` is the
//! props), a rest of it, and any value whose path a computed key or a literal hides past the
//! keys it shows; an object literal's spread holds the value's members, not the value
//! (`mutate({ ...props.inbox })` hands on what is below `inbox`). Handed on: a call's or `new`'s argument (spread, `.call` and `.apply`
//! included), a method call's receiver at any depth, a tagged template's part or receiver, a
//! member tag's object (`<props.inbox.View />`: a method call on the server), an attribute,
//! spread or child of a component tag (Solid's `<For>` and `<Show>` included) or a custom
//! element, a `ref`, `use:` or `prop:` attribute, any event handler (an object's `handleEvent`
//! runs with `this` the object), each member of a native element's spread, an array spread,
//! `for…of` or array pattern (the iterator), an `await` (`then`), a `using` (the disposer), a
//! conversion (a template literal's part, `+`, `<`, loose `==` and the other operators that
//! convert, `instanceof`'s both sides, `++` of a binding, a computed key of a member, an object
//! literal, a pattern or a class, a dynamic `import()`'s specifier), a value returned,
//! thrown, yielded, stored or bound anywhere but the body's own top-level declarations (a
//! member written or deleted withholds every fix already, above). A direct `eval` is above
//! every path. No call is proven to leave its arguments alone (`String(props.inbox)` counts). A
//! hand-off of the local's own value, of a value below it or beside it (`mutate(value)`,
//! `` `${value}` ``, `mutate(props.other)`) gives the code the object the moved read returns,
//! and keeps the fix as far as hand-offs go; so does the parameter form, whose only path above
//! a local's is the props object, which it cannot name but through `arguments` (refused).
//!
//! Nor is the member fix offered unless the path is proven plain data at every render site
//! (#192, #195): the props the component's parameter itself, the component rendered by this
//! module's tags alone and neither writing nor handing on its props object
//! (`CheckCx::props_unwritten`), and every tag passing, along each local's path, object literals
//! of data properties down to a value read once, a constant that builds no object, or a
//! signal's bare read alone or combined by operators that run no code
//! (`CheckCx::props_literal_path`); a literal the parent's getter builds again at each read
//! only when every value it holds is such a value or a literal of them (a sibling's `next()`
//! would run once more per moved read). Anything else may be an object the parent shares with
//! another prop or a closure (`inbox={BOX} target={BOX}`, `bump={() => BOX.value++}`), builds
//! anew at each read (`inbox={{ value: { text: t() } }}`: a mutation of the local's object is
//! lost to the moved reads), or computes in a getter, a method or a proxy trap of its own that
//! the component's code runs in between (an object spread runs the getters, bound or not).
//!
//! The parameter fix may change what renders only by following a reactive write: it moves each
//! read (`props.inbox`) to every use, where the parent's expression runs again. So it is
//! offered only where every key the pattern takes is proven the same value, the same object,
//! at every read until a reactive write (`CheckCx::prop_stable`): the component rendered by
//! this module's tags alone, its props neither written nor handed on, and every tag passing the
//! key nothing, a string, a value the compiler passes plain (evaluated once), a constant that
//! builds no object, a bare read of a signal holding a value (`count()`,
//! `Origins::value_signal`), or such reads and constants combined by operators that run no code
//! (`!open()`, `mode() === "edit"`, `on() ? "a" : "b"`, `box() ?? NONE`: what C1 calls a getter
//! that is not fresh, narrowed to the ones whose value follows the signals alone). An
//! operator that converts (`` `${box()}` ``, `n() + 1`: the value's `toString` or `valueOf`
//! runs at each read) or a call that is no signal's read (`next() * 1`: a new value per read)
//! is not stable, though not fresh either. Anything else may give each read a new object
//! (`item={{ id }}`: `item === initial` turns false, a mutation of the local's object is lost, a
//! getter or trap runs once per read: #192), a new JSX node (`icon={<b />}` rendered twice: one
//! node moves, two do not), or plain data a call of the component's changed in between
//! (`inbox={BOX.inner}`, then `swap()`: #195). A prop forwarded from the parent's own props,
//! a memo and a derived signal are not proven (a memo or a derived signal may be pending where
//! the destructuring read was not). Where every key is constant the pattern is not reported at
//! all, so the fix remains only where some key is a signal's read. The report stays.
//!
//! A key that follows a signal (stable, not passed plain nor constant) keeps its fix only where
//! every use of its local is read while the component renders (its own code) or where a native
//! element reads it (once when built, or in the effect the compiler writes, which reads it
//! again at each change: the update the fix is for). A use read later sees the signal's value
//! then through the moved read, the one read at render through the local (#224): in a function
//! written in the component (a handler, a callback, an effect, `onSettled`, a timer, a
//! `.then`, a `ref` callback, a row or a render prop, a function returned or handed on), in a
//! component element's attribute or child (the component may read it in a handler of its own;
//! Solid's `<Show>` and `<For>` too), in a native element's spread, in a class body, or in an
//! `async` or generator component. The member fix holds its last value to the same rule: a
//! signal's read there needs every use of the local read at render. So does a use the
//! compiler reads in an effect, in a native element's attribute or child or a fragment's
//! child, unless that expression only reads bindings through operators that run no code
//! (`quiet`: no call, global or not, no member read, conversion, `new`, assignment or JSX) and,
//! for an attribute, every attribute of the same template does too (the compiler reads them
//! in one effect): the effect runs that code again at each write, where it ran once
//! (`{Child({ x: open })}` creates a new `Child`; `data-other={make()}` beside the moved read
//! calls `make` again; `Math.random()` draws again). And a use in an attribute the runtime sets
//! as a live property or whose write starts the element's own work (`value`, `checked`,
//! `open`, `src`, `prop:…`: `LIVE`), or anywhere in a custom element or a native element given
//! a `ref` (their code runs at each write). An event handler's or a `ref`'s value is read
//! once, at render.
//!
//! Any use of a local in a `ref`'s value refuses every fix, for every key: the compiler
//! assigns a value that is not a function (`ref={r}` is `r = el`), and `props.r = el` writes a
//! getter that drops it, so the element is never stored.
//!
//! `solid/reactivity` owns a prop's value bound whole (`const inbox = props.inbox`) and the
//! signal and store reads, destructured or not: there the question is what was read once, here
//! what destructuring props does.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{ReferenceId, SymbolId};
use oxc_span::GetSpan;
use oxc_str::Ident;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::{Edit, Span, Suggestion};
use solid_semantic::evaluation::static_chain;

use super::narrowing::{self, Alias, Narrowing, Path, Root};
use super::tracked::read_beyond_once;
use super::{Scopes, member_access, props_objects, quote, snapshot_name, static_key, unwrap_ts};
use crate::types::TypeScope;
use crate::{Check, CheckCx, ComponentFn, Visits};

pub struct NoDestructure;

const PARAMETER: &str = "Destructuring a component's props reads each prop once, when the component runs, which breaks Solid's reactivity: use property access instead (`props.name`)";

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoDestructure, crate::Presets::all(2));

impl Check for NoDestructure {
    fn rule(&self) -> &'static str {
        "solid/no-destructure"
    }

    fn description(&self) -> &'static str {
        "a component's props, or a prop's value, destructured, which reads them once"
    }

    fn visits(&self) -> Visits {
        Visits {
            components: true,
            ..Visits::default()
        }
    }

    fn component(&self, cx: &mut CheckCx<'_, '_>, component: ComponentFn<'_, '_>) {
        let mut found = Vec::new();
        Scan {
            cx: &*cx,
            found: &mut found,
            handed: std::cell::OnceCell::new(),
        }
        .component(component);
        for (span, message, suggestion) in found {
            cx.report(span, message, suggestion.into_iter().collect());
        }
    }
}

struct Scan<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
    found: &'s mut Vec<(Span, String, Option<Suggestion>)>,
    /// The paths below the props the component may hand to code that can mutate what is there
    /// ([`HandOffs`]), found once per component: every member fix of it asks. Then the paths
    /// whose every member may be handed on (a native element's spread).
    handed: std::cell::OnceCell<(FxHashSet<KeyPath>, FxHashSet<KeyPath>)>,
}

/// A path below the props: the keys read, in order, from a props object (`props.inbox.value`
/// is `["inbox", "value"]`; the props object itself, Solid's `merge`/`omit`/`splitProps` of it,
/// is the empty path).
type KeyPath = Vec<String>;

/// A prop's value destructured in the body.
struct Member<'b, 'a> {
    statement: &'b Statement<'a>,
    declaration: &'b VariableDeclaration<'a>,
    pattern: &'b BindingPattern<'a>,
    /// The value as written (`props.inbox`), its path below the props, its root and the root's
    /// name.
    init: &'b Expression<'a>,
    source: &'a str,
    path: KeyPath,
    root: SymbolId,
    root_name: &'b str,
}

impl<'a> Scan<'_, '_, 'a> {
    fn component(&mut self, component: ComponentFn<'_, 'a>) {
        let params = component.params();
        let statements = component.statements();
        if params.items.len() != 1 || params.rest.is_some() {
            return;
        }
        let parameter = &params.items[0];
        match &parameter.pattern {
            BindingPattern::ObjectPattern(pattern) => {
                if !self.read_beyond_once(component, &parameter.pattern)
                    || self.called_with_primitives(component, pattern)
                {
                    return;
                }
                // The props premise, last: every prop the pattern takes is constant at every
                // render site, so each local holds what `props.key` would, at every read.
                if self.constant_pattern(pattern, None, component) {
                    return;
                }
                let fix = self.fix(parameter, pattern, component);
                self.found.push((pattern.span, PARAMETER.to_owned(), fix));
            }
            BindingPattern::BindingIdentifier(_) => self.body(component, statements),
            _ => {}
        }
    }

    /// Whether a local the pattern binds is read anywhere but where Solid binds the value once
    /// by design ([`read_beyond_once`]): a pattern whose locals are read only as a native
    /// element's handler or `ref`, a component's tag or a `/*@static*/` value, or never, holds
    /// what `props.key` would have there.
    fn read_beyond_once(
        &self,
        component: ComponentFn<'_, 'a>,
        pattern: &BindingPattern<'a>,
    ) -> bool {
        let locals: FxHashSet<SymbolId> = pattern
            .get_binding_identifiers()
            .iter()
            .filter_map(|local| local.symbol_id.get())
            .collect();
        read_beyond_once(self.cx, component, |symbol| locals.contains(&symbol))
    }

    /// Whether the parameter holds only primitives: every key of `pattern` binds a local
    /// directly (no nested pattern, default or rest), and every use of the function is a direct
    /// call whose arguments are primitive literals or object literals of them
    /// (`solid_semantic::calls::FunctionUse::primitive_calls_only`). Each local then holds what
    /// `props.key` would: a value nothing changes. Asked last, so the call graph is built only
    /// for a pattern this rule would report.
    fn called_with_primitives(
        &self,
        component: ComponentFn<'_, 'a>,
        pattern: &ObjectPattern<'a>,
    ) -> bool {
        pattern.rest.is_none()
            && pattern
                .properties
                .iter()
                .all(|property| matches!(property.value, BindingPattern::BindingIdentifier(_)))
            && self
                .cx
                .calls()
                .function_use(component.node_id())
                .primitive_calls_only()
    }

    /// Whether every local `pattern` binds holds a prop that never changes (the per-prop
    /// constancy fact, `CheckCx::prop_constancy`): each property a plain local at a static key,
    /// or one with a default the evaluation fact proves constant (it holds the default only
    /// where the prop is absent, which a constant prop always or never is), never a nested
    /// pattern; each key constant at every render site (of `object`, a props object the body
    /// destructures, through `merge`/`omit`; of the parameter itself when `None`); a rest only
    /// of the parameter, every prop of which is then constant. Asked only of a pattern the rule
    /// would report.
    fn constant_pattern(
        &self,
        pattern: &ObjectPattern<'a>,
        object: Option<SymbolId>,
        component: ComponentFn<'_, 'a>,
    ) -> bool {
        let cx = self.cx;
        let Some(id) = cx.calls().function(component.node_id()) else {
            return false;
        };
        // Every answer below needs this module to render it alone: the cheap test first.
        if !cx.renders_alone(id) {
            return false;
        }
        // A value passed plain stays only while the component neither writes nor hands on a
        // props object (`CheckCx::props_unwritten`): asked of the props objects the captures
        // hold (none for a destructured parameter: its `arguments` alone).
        let all = cx.captures(component);
        if !cx.props_unwritten(component, id, &all) {
            return false;
        }
        let captures = object.map(|_| all);
        let parameter = match (object, &captures) {
            (None, _) => true,
            (Some(object), Some(captures)) => captures.props().iter().any(|props| {
                props.symbol == object
                    && props.from == solid_semantic::snapshots::Derived::Parameter
            }),
            _ => false,
        };
        if pattern.rest.is_some() && !(parameter && cx.prop_constancy().every(id).is_constant()) {
            return false;
        }
        pattern.properties.iter().all(|property| {
            solid_kernel::work::tick();
            let Some(key) = static_key(&property.key) else {
                return false;
            };
            let plain = match &property.value {
                BindingPattern::BindingIdentifier(_) => true,
                BindingPattern::AssignmentPattern(assignment) => {
                    matches!(assignment.left, BindingPattern::BindingIdentifier(_))
                        && cx.reruns(&assignment.right).never_changes()
                }
                _ => false,
            };
            plain
                && match (object, &captures) {
                    (Some(object), Some(captures)) => {
                        cx.props_member_constant(component, captures, object, key)
                    }
                    _ => cx.prop_constant(id, key).is_constant(),
                }
        })
    }

    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.cx
            .facts
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()
    }

    fn body<'b>(&mut self, component: ComponentFn<'b, 'a>, statements: &'b [Statement<'a>]) {
        let destructures = statements.iter().any(|statement| {
            matches!(statement, Statement::VariableDeclaration(declaration)
            if declaration.declarations.iter().any(|declarator| {
                !matches!(declarator.id, BindingPattern::BindingIdentifier(_))
            }))
        });
        if !destructures {
            return;
        }
        let props = props_objects(self.cx, component.params(), statements);
        if props.is_empty() {
            return;
        }
        let mut members = Vec::new();
        for statement in statements {
            let Statement::VariableDeclaration(declaration) = statement else {
                continue;
            };
            for declarator in &declaration.declarations {
                let Some(init) = &declarator.init else {
                    continue;
                };
                let init = unwrap_ts(init);
                match (init, &declarator.id) {
                    (Expression::Identifier(object), BindingPattern::ObjectPattern(pattern))
                        if let Some(symbol) = self.symbol(object)
                            && props.contains(&symbol)
                            && self.read_beyond_once(component, &declarator.id)
                            && !self.constant_pattern(pattern, Some(symbol), component) =>
                    {
                        self.found.push((
                            pattern.span,
                            format!(
                                "Destructuring `{}` reads each prop once, when the component runs, which breaks Solid's reactivity: use property access instead (`{}.name`), or `splitProps`/`omit` to pass a group on",
                                object.name, object.name
                            ),
                            None,
                        ));
                    }
                    (
                        Expression::StaticMemberExpression(member),
                        BindingPattern::ObjectPattern(_) | BindingPattern::ArrayPattern(_),
                    ) => {
                        // The chain walk the rules share (`solid_semantic::evaluation`).
                        let Some((Expression::Identifier(root), first)) = static_chain(member)
                        else {
                            continue;
                        };
                        let Some(symbol) = self.symbol(root) else {
                            continue;
                        };
                        if !props.contains(&symbol) || first == "children" || snapshot_name(first) {
                            continue;
                        }
                        members.push(Member {
                            statement,
                            declaration,
                            pattern: &declarator.id,
                            init,
                            source: self.cx.text(init),
                            path: chain_keys(member),
                            root: symbol,
                            root_name: root.name.as_str(),
                        });
                    }
                    _ => {}
                }
            }
        }
        if !members.is_empty() {
            self.members(component, &members, &props);
        }
    }

    /// The prop values destructured whose locals the JSX reads where the compiler tracks it.
    fn members(
        &mut self,
        component: ComponentFn<'_, 'a>,
        members: &[Member<'_, 'a>],
        objects: &FxHashSet<SymbolId>,
    ) {
        // Each local: its member, and the pattern it is bound by.
        let mut locals: FxHashMap<SymbolId, usize> = FxHashMap::default();
        for (index, member) in members.iter().enumerate() {
            for local in member.pattern.get_binding_identifiers() {
                if let Some(symbol) = local.symbol_id.get() {
                    locals.insert(symbol, index);
                }
            }
        }
        // The first use of each pattern's locals in tracked JSX (the use index's answer).
        let scoping = &self.cx.facts.scoping;
        let placements = self.cx.placements();
        let mut first: FxHashMap<usize, (u32, SymbolId)> = FxHashMap::default();
        for (&symbol, &index) in &locals {
            for &reference in scoping.get_resolved_reference_ids(symbol) {
                solid_kernel::work::tick();
                let Some(placement) = placements.of(reference) else {
                    continue;
                };
                if !placement.tracked || placement.marked {
                    continue;
                }
                let start = placement.span.start;
                let entry = first.entry(index).or_insert((start, symbol));
                if start < entry.0 {
                    *entry = (start, symbol);
                }
            }
        }
        let used: FxHashMap<usize, SymbolId> = first
            .into_iter()
            .map(|(index, (_, symbol))| (index, symbol))
            .collect();
        for (index, member) in members.iter().enumerate() {
            let Some(&local) = used.get(&index) else {
                continue;
            };
            let name = scoping.symbol_name(local);
            let access = match member.pattern {
                BindingPattern::ObjectPattern(pattern) => pattern
                    .properties
                    .iter()
                    .find(|property| {
                        property
                            .value
                            .get_binding_identifiers()
                            .iter()
                            .any(|id| id.symbol_id.get() == Some(local))
                    })
                    .and_then(|property| static_key(&property.key))
                    .map(|key| format!("{}{}", member.source, member_access(key))),
                // Array destructuring iterates: an index read is the same only over an array,
                // which nothing proves of a prop's member (a `Set`, a string, #146).
                _ => None,
            };
            let read = access.map_or_else(String::new, |access| format!(" (`{access}`)"));
            let message = format!(
                "Destructuring `{source}` reads the prop, and each member taken from it, once when the component runs: the JSX that uses `{name}` keeps the member read then, and never sees a new `{source}` from the parent nor a member replaced on it. Read the member where it is used{read}",
                source = member.source
            );
            let fix = self.member_fix(component, member, objects);
            self.found.push((member.pattern.span(), message, fix));
        }
    }

    /// Each use of the pattern's locals reading the member there, and the declaration removed.
    fn member_fix(
        &self,
        component: ComponentFn<'_, 'a>,
        member: &Member<'_, 'a>,
        objects: &FxHashSet<SymbolId>,
    ) -> Option<Suggestion> {
        if member.declaration.declarations.len() != 1
            || self.reads_arguments(component)
            || self.coverage_unknowable()
        {
            return None;
        }
        let mut accesses: FxHashMap<SymbolId, (String, bool)> = FxHashMap::default();
        // What each local's access reads, as a reference TypeScript narrows (`props.inbox.a`).
        let mut replaced: FxHashMap<SymbolId, Path<'a>> = FxHashMap::default();
        let source = narrowing::path(self.cx, member.init);
        // Each local's path below the props: the member's, then its key.
        let mut paths: Vec<KeyPath> = Vec::new();
        // Each path's local, in the same order.
        let mut symbols: Vec<SymbolId> = Vec::new();
        match member.pattern {
            BindingPattern::ObjectPattern(pattern) => {
                if pattern.rest.is_some() {
                    return None;
                }
                for property in &pattern.properties {
                    let BindingPattern::BindingIdentifier(local) = &property.value else {
                        return None;
                    };
                    let key = static_key(&property.key)?;
                    let mut path = member.path.clone();
                    path.push(key.to_owned());
                    paths.push(path);
                    let access = member_access(key);
                    let plain = access.starts_with('.');
                    let symbol = local.symbol_id.get()?;
                    symbols.push(symbol);
                    accesses.insert(symbol, (format!("{}{access}", member.source), plain));
                    if let Some(source) = &source {
                        let mut path = source.clone();
                        path.members.push(key);
                        replaced.insert(symbol, path);
                    }
                }
            }
            // `const [first] = props.tags` iterates the value: `props.tags[0]` is the same read
            // only over an array (a `Set` has no `0`, a string's `[0]` is half a surrogate pair,
            // TypeScript rejects both: #146). Neither the facts (`Origins::is_array` proves no
            // prop's member) nor a type question prove a prop's member an array: no fix.
            _ => return None,
        }
        let props = narrowing::union_free_props(self.cx, component, false);
        let narrow = Narrow::of(self.cx, component, &props, &accesses);
        let mut uses = Uses::new(self.cx, &accesses, narrow);
        uses.root = Some((member.root_name, member.root));
        uses.props = Some(objects);
        component.visit(&mut uses);
        if uses.refused
            || !uses.complete(&accesses)
            || uses.narrowing_lost(|symbol| replaced.get(&symbol), source.is_none())
        {
            return None;
        }
        let late = uses.late_in(component);
        let late: Vec<bool> = symbols.iter().map(|&symbol| late.has(symbol)).collect();
        if self.hands_on_above(component, &paths)
            || !self.literal_provenance(component, member, &paths, &late)
        {
            return None;
        }
        let mut edits = uses.edits;
        edits.push(Edit::new(
            statement_removal(self.cx.source(), member.statement.span()),
            "",
        ));
        Some(Suggestion::new("Read each member where it is used", edits))
    }

    /// Whether `component` is a `function` whose code reads its `arguments`: `arguments[0]` is
    /// the props object, which that code may write or hand on, so a read moved to the use may
    /// see another value than the destructuring did. No fix then. A lookup in the module's set
    /// (`CheckCx::reads_arguments`, built once), not a scan of its references per pattern.
    fn reads_arguments(&self, component: ComponentFn<'_, 'a>) -> bool {
        matches!(component, ComponentFn::Function(_))
            && component
                .scope()
                .is_none_or(|scope| self.cx.reads_arguments().contains(&scope))
    }

    /// Whether a pragma TypeScript versions may read apart leaves unknowable whether
    /// TypeScript checks the file (`solid_semantic::pragmas::ambiguous`): what it narrows, which
    /// the fixes keep, is unknowable too, so no fix.
    fn coverage_unknowable(&self) -> bool {
        self.cx.file_type_scope() == Some(TypeScope::Unknown)
    }

    /// Whether the component may hand on a value at a path strictly above one of `locals`
    /// (#181): the fix moves each read from the destructuring to its use, so code given an
    /// object the read goes through (`Object.assign(props.inbox, …)` above `props.inbox.value`,
    /// `mutate(props)` above every path, `props.onPick()` whose `this` is the props) may change
    /// what the moved read sees. A hand-off of the local's own value, of something below it or
    /// beside it, gives the code the object the moved read returns too. Found once per
    /// component ([`HandOffs`]), after every other test of a fix passed; then a lookup of each
    /// local's proper prefixes (and of the paths one key above them, whose members are handed).
    fn hands_on_above(&self, component: ComponentFn<'_, 'a>, locals: &[KeyPath]) -> bool {
        let (handed, members) = self.handed.get_or_init(|| self.handed_paths(component));
        locals.iter().any(|local| {
            (0..local.len()).any(|end| {
                solid_kernel::work::tick();
                handed.contains(&local[..end]) || (end > 0 && members.contains(&local[..end - 1]))
            })
        })
    }

    /// Whether every local's path (`paths`, each two keys or more: `inbox.value`) is a plain
    /// data path at every render site: the member's root is the component's parameter itself,
    /// the component is rendered by this module's tags alone and neither writes nor hands on
    /// its props object, and every tag passes along the path object literals of data
    /// properties down to a stable value (`inbox={{ value: v }}`, `CheckCx::props_literal_path`).
    /// The moved read then goes through objects no code but the component's own holds, with no
    /// getter, method or prototype of their own, to a value that is the same at every read: what
    /// the destructuring read (#192, #195). Anything else may be an object the parent shares
    /// with another prop or a closure (`inbox={BOX} target={BOX}`, `bump={() => BOX.value++}`),
    /// builds again at each read (`inbox={{ value: { text: t() } }}`), or computes in a getter,
    /// a method or a proxy trap of its own, which the component's code may run in between: the
    /// fix is not offered. Asked last, after every cheaper test passed.
    fn literal_provenance(
        &self,
        component: ComponentFn<'_, 'a>,
        member: &Member<'_, 'a>,
        paths: &[KeyPath],
        late: &[bool],
    ) -> bool {
        let cx = self.cx;
        let params = component.params();
        let [parameter] = params.items.as_slice() else {
            return false;
        };
        let BindingPattern::BindingIdentifier(binding) = &parameter.pattern else {
            return false;
        };
        if binding.symbol_id.get() != Some(member.root) {
            return false;
        }
        let Some(id) = cx.calls().function(component.node_id()) else {
            return false;
        };
        if !cx.renders_alone(id) || !cx.props_unwritten(component, id, &cx.captures(component)) {
            return false;
        }
        paths.iter().zip(late).all(|(path, &late)| {
            let keys: Vec<&str> = path.iter().map(String::as_str).collect();
            cx.props_literal_path(id, &keys, late)
        })
    }

    /// Whether every key `pattern` takes is proven to read the same value, the same object, at
    /// every read until a reactive write, at every render site: the component rendered by this
    /// module's tags alone, its props neither written nor handed on, and each key passed plain,
    /// a constant that builds no object, a bare read of a signal holding a value, or such reads
    /// combined by operators that run no code (`!open()`, `CheckCx::prop_stable`). Neither
    /// aliasing between keys nor a function of the props called matters here: each key is the
    /// same object at every read, so a mutation through one local or a closure of the parent's
    /// is seen alike by the local and the moved read. The parameter fix moves each read
    /// (`props.inbox`) from the destructuring to every use, so the parent's expression runs
    /// again there; it may change what renders only by following a reactive write. Anything
    /// else may give each read a new object (an alias's identity, a mutation of the local's, a
    /// getter run per read: #192), a new JSX node (one node inserted twice moves, two do not),
    /// or plain data a call of the component's changed in between (#195). A key that follows a
    /// signal (stable, not constant: `CheckCx::prop_constant`) needs its local read at render
    /// only (`late`, [`Uses::late_in`]): read later, the local holds what the component read,
    /// the moved read what the signal holds then (#224). Asked last.
    fn stable_parameter(
        &self,
        component: ComponentFn<'_, 'a>,
        pattern: &ObjectPattern<'a>,
        late: &Late,
    ) -> bool {
        let cx = self.cx;
        let Some(id) = cx.calls().function(component.node_id()) else {
            return false;
        };
        cx.renders_alone(id)
            && cx.props_unwritten(component, id, &cx.captures(component))
            && pattern.properties.iter().all(|property| {
                solid_kernel::work::tick();
                // A nested pattern (`{ inbox: { value } }`) binds no local here: not proven.
                let Some(local) = property
                    .value
                    .get_binding_identifier()
                    .and_then(|local| local.symbol_id.get())
                else {
                    return false;
                };
                static_key(&property.key).is_some_and(|key| {
                    cx.prop_stable(id, key)
                        && (!late.has(local) || cx.prop_constant(id, key).is_constant())
                })
            })
    }

    /// The paths below the props `component` may hand on ([`HandOffs`]). The props objects hold
    /// the empty path; the bindings the body's own top-level declarations take from them hold
    /// theirs, in order (`const { a } = props.inbox`: `a` at `inbox.a`). Then the paths whose
    /// every member is handed on.
    fn handed_paths(
        &self,
        component: ComponentFn<'_, 'a>,
    ) -> (FxHashSet<KeyPath>, FxHashSet<KeyPath>) {
        let props = props_objects(self.cx, component.params(), component.statements());
        let mut walk = HandOffs {
            scoping: &self.cx.facts.scoping,
            roots: props
                .iter()
                .map(|&symbol| {
                    let holds = Holds {
                        path: KeyPath::new(),
                        extends: true,
                        members: false,
                    };
                    (symbol, vec![holds])
                })
                .collect(),
            exempt: FxHashSet::default(),
            explored: FxHashSet::default(),
            functions: 0,
            handed: FxHashSet::default(),
            members: FxHashSet::default(),
        };
        for statement in component.statements() {
            let Statement::VariableDeclaration(declaration) = statement else {
                continue;
            };
            for declarator in &declaration.declarations {
                solid_kernel::work::tick();
                let Some(init) = &declarator.init else {
                    continue;
                };
                // A props object Solid derives (`merge(d, props)`, `omit`, `splitProps`): Solid's
                // own call, which reads the props and writes nothing; the result a root already.
                // Asked of `props_objects`' own bindings, never of the roots: a `var` declared
                // again (`var box = mutate(props.inbox)`) is no props object.
                if let Expression::CallExpression(call) = unwrap_ts(init)
                    && declarator
                        .id
                        .get_binding_identifiers()
                        .iter()
                        .filter_map(|id| id.symbol_id.get())
                        .any(|symbol| props.contains(&symbol))
                {
                    walk.exempt.insert(call.span.start);
                    walk.exempt.insert(declarator.span.start);
                    continue;
                }
                let holds = walk.paths(init);
                if !holds.is_empty() {
                    // `using r = props.inbox`: its disposer runs with `this` the value.
                    if matches!(
                        declaration.kind,
                        VariableDeclarationKind::Using | VariableDeclarationKind::AwaitUsing
                    ) {
                        walk.handed
                            .extend(holds.iter().map(|holds| holds.path.clone()));
                    }
                    // `const { a } = props.inbox`, `const box = props.inbox`: each local a root.
                    walk.bind(&declarator.id, holds);
                    walk.exempt.insert(declarator.span.start);
                }
            }
        }
        // A question above may have left containers half explored: the walk starts afresh.
        walk.explored.clear();
        component.visit(&mut walk);
        (walk.handed, walk.members)
    }

    /// The parameter rewritten to `props` and every use of its locals to a property access.
    fn fix(
        &self,
        parameter: &FormalParameter<'a>,
        pattern: &ObjectPattern<'a>,
        component: ComponentFn<'_, 'a>,
    ) -> Option<Suggestion> {
        if parameter.initializer.is_some()
            || pattern.rest.is_some()
            || self.reads_arguments(component)
            || self.coverage_unknowable()
        {
            return None;
        }
        // Each local's symbol, and the access it becomes.
        let mut accesses: FxHashMap<SymbolId, (String, bool)> = FxHashMap::default();
        for property in &pattern.properties {
            let BindingPattern::BindingIdentifier(local) = &property.value else {
                return None;
            };
            let key = match &property.key {
                PropertyKey::StaticIdentifier(key) => key.name.as_str(),
                PropertyKey::StaticStringLiteral(key) | PropertyKey::StringLiteral(key) => {
                    key.value.as_str()?
                }
                _ => return None,
            };
            let access = member_access(key);
            let plain = access.starts_with('.');
            let access = if plain {
                format!("props{access}")
            } else {
                format!("props[{}]", quote(key))
            };
            accesses.insert(local.symbol_id.get()?, (access, plain));
        }
        let none = narrowing::Props::default();
        let narrow = Narrow::of(self.cx, component, &none, &accesses);
        let mut uses = Uses::new(self.cx, &accesses, narrow);
        uses.check_props = true;
        component.visit(&mut uses);
        // `props` is no binding before the fix: only what the locals were narrowed by is lost.
        if uses.refused
            || uses.spells_props
            || !uses.complete(&accesses)
            || uses.narrowing_lost(|_| None, false)
        {
            return None;
        }
        // No hand-off above a local is possible (#181): each local's path is one key
        // (`props.inbox`), and only the props object itself is above it, which the component
        // cannot name but through `arguments` (refused above). Handing on a local, or a member
        // of it, gives the code the object `props.inbox` returns, which the moved read sees as
        // the local did, unless the parent's getter builds a new one at each read (#192).
        let late = uses.late_in(component);
        if !self.stable_parameter(component, pattern, &late) {
            return None;
        }
        let mut edits = uses.edits;
        edits.push(Edit::new(pattern.span, "props"));
        Some(Suggestion::new(
            "Use `props` and read each prop where it is used",
            edits,
        ))
    }
}

/// `span` (a statement) with the indentation before it and the line end after it, when it
/// stands on lines of its own.
fn statement_removal(source: &str, span: Span) -> Span {
    let before = &source[..span.start as usize];
    let indent = before.len() - before.trim_end_matches([' ', '\t']).len();
    let line_start = before.len() - indent;
    let after = &source[span.end as usize..];
    let trailing = after.len() - after.trim_start_matches([' ', '\t']).len();
    let rest = &after[trailing..];
    let own_line = (line_start == 0 || source[..line_start].ends_with('\n'))
        && (rest.is_empty() || rest.starts_with('\n') || rest.starts_with("\r\n"));
    if !own_line {
        return span;
    }
    let newline = if rest.starts_with("\r\n") {
        2
    } else {
        usize::from(rest.starts_with('\n'))
    };
    Span::new(line_start as u32, span.end + (trailing + newline) as u32)
}

/// The uses of destructured locals in a component, as the edits that turn them into property
/// accesses; refused when one is not a plain read.
struct Uses<'s, 'c, 'a> {
    scoping: &'s oxc_semantic::Scoping,
    locals: &'s FxHashMap<SymbolId, (String, bool)>,
    edits: Vec<Edit>,
    shorthands: FxHashSet<ReferenceId>,
    /// Whether the name `props` must be free: bound or read somewhere in the function by
    /// anything but a local the fix replaces.
    check_props: bool,
    spells_props: bool,
    /// The root every access starts at, when it must mean the same binding at each use.
    root: Option<(&'s str, SymbolId)>,
    /// The locals called (`show()`, `` tag`x` ``): their access stays an unbound callee,
    /// `(0, props.show)()`, so the call's `this` stays `undefined`.
    callees: FxHashSet<ReferenceId>,
    /// The functions around the walk: the component's own is the first.
    functions: u32,
    /// The component elements around the walk (`<Child …>`, `<Show …>`, `<o.Item …>`): what
    /// their attributes and children read is handed to code that may read it again later.
    components: u32,
    /// The native elements' spread attributes and class bodies around the walk: read when the
    /// compiler or a later `new` decides.
    deferred: u32,
    /// The locals with a use that may run after the render, or in an effect of the
    /// compiler's beside code doing more than read ([`Uses::late_in`]).
    late: FxHashSet<SymbolId>,
    /// The `ref` attributes around the walk: a use there refuses the fix.
    refs: u32,
    /// The next expression container is an event handler's or a `ref`'s value, which the
    /// compiler reads once at render, never in an effect.
    untracked_value: bool,
    /// The next expression container is a native element's attribute value, which the
    /// compiler reads in its template's one effect, with every other attribute of the template
    /// ([`Template`]).
    attribute_value: bool,
    /// The attributes around the walk the runtime sets as a live property or that start
    /// work of the element's own (`value`, `checked`, `open`, `src`, `prop:…`: [`LIVE`]), and
    /// the custom elements (`<my-el>`, `is=`), whose code runs at each write: a use there is
    /// late.
    lives: u32,
    /// The expression containers and component elements around the walk: a native element
    /// starts a template of its own when this differs from its parent template's.
    containers: u32,
    /// The native elements' templates around the walk, innermost last ([`Template`]).
    templates: Vec<Template>,
    /// The module names a `MutationObserver`: its code may see every DOM write an update
    /// makes (`takeRecords()`, a callback), so every local is late ([`Uses::late_in`]).
    observed: bool,
    /// The expression containers around the walk the compiler may read in an effect of its
    /// own, innermost last ([`Effect`]).
    effects: Vec<Effect>,
    /// The type queries around the walk (`typeof local` written in a type).
    types: u32,
    /// What TypeScript narrows in the component; `None` in a file it does not check.
    narrow: Option<Narrow<'s, 'c, 'a>>,
    /// The props objects (the root the replaced reads start at, and what Solid derives from
    /// it), whose binding a write replaces.
    props: Option<&'s FxHashSet<SymbolId>>,
    scopes: Scopes,
    refused: bool,
}

/// What TypeScript narrows in a component (#170), for [`Uses::narrowing_lost`]. A local is a
/// `const` (or a parameter never assigned), whose narrowing TypeScript keeps inside a function
/// created after it and through an aliased condition (`const ok = typeof a === "string"`); the
/// property read written in its place is narrowed only in the function that tests it, and never
/// through an alias. The tests ([`Narrowing`], the evidence `components-return-once` reads too)
/// are the walk's: an `if`, loop or `?:` test, a `switch`'s discriminant or a case's test, a
/// logical operator's left, and a reference given to a call made as a statement or holding the
/// method it calls (an assertion function's, `asserts this`: every argument but a function, of
/// any shape, `assert(typeof a === "string")`, an optional call's too). Each is read whole, once:
/// a test within the one last read is that one's. A `const` a test reads is followed
/// ([`narrowing::alias`]: an aliased condition, a destructured discriminant), the locals the fix
/// replaces excepted (their own narrowing is the walk's). Uncertain evidence withholds the fix:
/// a `const` not found. A write the reads could see withholds it in any file, whatever this
/// finds ([`Uses`]' `refused`).
struct Narrow<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
    props: &'s narrowing::Props,
    /// The locals the fix replaces: never followed as an alias.
    locals: &'s FxHashMap<SymbolId, (String, bool)>,
    /// The component's own statements, where a `const` a test reads before the walk reaches it
    /// is looked for ([`narrowing::alias`]), then the module's.
    body: &'s [Statement<'a>],
    /// What the tests of the component's own code narrow: lost in every function in it.
    outer: Narrowing<'s, 'c, 'a>,
    /// What the tests of the functions in it narrow: lost in the functions inside those.
    inner: Narrowing<'s, 'c, 'a>,
    /// What each `const` the walk met narrows by itself, and the names it reads, as a test
    /// reading it follows them ([`Alias::Narrows`]).
    consts: FxHashMap<SymbolId, (Vec<Path<'a>>, Vec<SymbolId>)>,
    /// The span of the test last read (a test within it is that one's: a loop's test is read
    /// before its body or initializer, which may hold tests of their own), and the end of the
    /// `const`'s initializer being walked.
    test: (u32, u32),
    const_end: u32,
    /// A test read a `const` whose initializer was not found: anything may be narrowed.
    unknown: bool,
    /// Each use replaced: its local, and the functions around it.
    uses: Vec<(SymbolId, u32)>,
}

impl<'s, 'c, 'a> Narrow<'s, 'c, 'a> {
    /// `None` in a file TypeScript does not check (its pragma or its dialect): nothing to keep.
    fn of(
        cx: &'s CheckCx<'c, 'a>,
        component: ComponentFn<'s, 'a>,
        props: &'s narrowing::Props,
        locals: &'s FxHashMap<SymbolId, (String, bool)>,
    ) -> Option<Self> {
        (cx.file_type_scope() != Some(TypeScope::Unchecked)).then(|| Self {
            cx,
            props,
            locals,
            body: component.statements(),
            outer: Narrowing::new(cx, props),
            inner: Narrowing::new(cx, props),
            consts: FxHashMap::default(),
            test: (0, 0),
            const_end: 0,
            unknown: false,
            uses: Vec::new(),
        })
    }

    /// `test`, in `functions` functions (the component's own: 1), unless it lies in the test
    /// last read.
    fn test(&mut self, test: &Expression<'a>, functions: u32) {
        let span = test.span();
        if self.test.0 <= span.start && span.end <= self.test.1 {
            return;
        }
        self.test = (span.start, span.end);
        let (cx, body, consts, locals) = (self.cx, self.body, &self.consts, self.locals);
        let module = &cx.module.program.body[..];
        let lookup = |symbol: SymbolId| {
            if locals.contains_key(&symbol) {
                return Alias::None;
            }
            match consts.get(&symbol) {
                Some((paths, reads)) => Alias::Narrows { paths, reads },
                None => narrowing::alias(cx, body, module, symbol),
            }
        };
        let narrowing = if functions <= 1 {
            &mut self.outer
        } else {
            &mut self.inner
        };
        if !narrowing.test(test, &lookup) {
            self.unknown = true;
        }
    }

    /// A `const` `symbol` initialized to `init`: what a test reading it narrows by itself, and
    /// the names it reads ([`Narrowing::narrows`]), followed when a test reads it. Not within
    /// another one's initializer (each initializer is read once: such a `const` is looked for
    /// as any other, and found nowhere).
    fn constant(&mut self, symbol: SymbolId, init: &Expression<'a>) {
        let span = init.span();
        if span.start < self.const_end {
            return;
        }
        self.const_end = span.end;
        let narrows = Narrowing::new(self.cx, self.props).narrows(init);
        self.consts.insert(symbol, narrows);
    }
}

impl<'s, 'c, 'a> Uses<'s, 'c, 'a> {
    fn new(
        cx: &'s CheckCx<'c, 'a>,
        locals: &'s FxHashMap<SymbolId, (String, bool)>,
        narrow: Option<Narrow<'s, 'c, 'a>>,
    ) -> Self {
        Self {
            scoping: &cx.facts.scoping,
            locals,
            edits: Vec::new(),
            shorthands: FxHashSet::default(),
            check_props: false,
            spells_props: false,
            root: None,
            callees: FxHashSet::default(),
            functions: 0,
            components: 0,
            deferred: 0,
            late: FxHashSet::default(),
            refs: 0,
            untracked_value: false,
            attribute_value: false,
            lives: 0,
            containers: 0,
            templates: Vec::new(),
            observed: cx.source().contains("MutationObserver"),
            effects: Vec::new(),
            types: 0,
            narrow,
            props: None,
            scopes: Scopes::default(),
            refused: false,
        }
    }

    /// A use of `symbol` replaced here.
    fn used(&mut self, symbol: SymbolId) {
        if self.functions > 1 || self.components > 0 || self.deferred > 0 || self.lives > 0 {
            self.late.insert(symbol);
        }
        // A `ref` the compiler assigns when its value is not a function: `ref={r}` compiles to
        // `r = el` (`ref(r$) { … r = r$ }` on a component), and `props.r = el` writes a getter
        // that drops it. Anything in a `ref`'s value refuses the fix, whatever wraps it
        // (`r!`, `r as T`, `(r)`, a callback: the cheapest line to hold).
        if self.refs > 0 {
            self.refused = true;
        }
        let functions = self.functions;
        if let Some(effect) = self.effects.last_mut()
            && effect.functions == functions
        {
            effect.locals.push(symbol);
        }
        if let Some(narrow) = &mut self.narrow {
            narrow.uses.push((symbol, self.functions));
        }
    }

    fn tested(&mut self, test: &Expression<'a>) {
        let functions = self.functions;
        if let Some(narrow) = &mut self.narrow {
            narrow.test(test, functions);
        }
    }

    /// Whether a use replaced reads, where it is, a narrowing the local had and the access
    /// does not (#170): one narrowed through an aliased condition, anywhere; one narrowed by a
    /// test of a function around the use's own (the component's code, for a use in a handler
    /// or a callback). Read on the local ([`narrowing::Narrowed::reads`]: a sibling of a
    /// narrowed local of the same destructuring too), and on what the access reads
    /// (`replaced`: `props.inbox.a`, which a test of `props.inbox` narrowed where the
    /// destructuring read it). `unplaced`: what an access reads is not known. Never in a file
    /// TypeScript does not check.
    fn narrowing_lost<'r>(
        &self,
        replaced: impl Fn(SymbolId) -> Option<&'r Path<'a>>,
        unplaced: bool,
    ) -> bool
    where
        'a: 'r,
    {
        let Some(narrow) = &self.narrow else {
            return false;
        };
        if narrow.unknown {
            return true;
        }
        let cx = narrow.cx;
        narrow.uses.iter().any(|&(symbol, functions)| {
            solid_kernel::work::tick();
            let local = Path {
                root: Root::Symbol(symbol),
                members: Vec::new(),
            };
            let access = replaced(symbol);
            let reads = |narrowed: &narrowing::Narrowed<'a>| {
                narrowed.reads(cx, &local) || access.is_some_and(|path| narrowed.reads(cx, path))
            };
            reads(&narrow.outer.aliased)
                || reads(&narrow.inner.aliased)
                || (functions > 1 && (unplaced || reads(&narrow.outer.narrowed)))
                || (functions > 2 && reads(&narrow.inner.narrowed))
        })
    }

    fn local(
        &self,
        identifier: &IdentifierReference<'_>,
    ) -> Option<(ReferenceId, &'s (String, bool))> {
        let reference = identifier.reference_id.get()?;
        let symbol = self.scoping.get_reference(reference).symbol_id()?;
        Some((reference, self.locals.get(&symbol)?))
    }

    /// Whether the root means the same binding here.
    fn root_in_reach(&self) -> bool {
        self.root.is_none_or(|(name, symbol)| {
            self.scoping
                .find_binding(self.scopes.current(), Ident::from(name))
                == Some(symbol)
        })
    }

    /// A local called through `callee` (parentheses and type syntax keep a member callee's
    /// `this`, so they are looked through).
    fn callee(&mut self, callee: &Expression<'_>) {
        if let Expression::Identifier(identifier) = unwrap_ts(callee)
            && let Some((reference, _)) = self.local(identifier)
        {
            // Called in a function of its own (a handler, a callback), the call may run after
            // the first render, where an absent prop throws a message naming the callee as
            // written: `onPick is not a function` would become `(0 , props.onPick) is not a
            // function`.
            if self.functions > 1 {
                self.refused = true;
            }
            self.callees.insert(reference);
        }
    }

    /// The locals whose value may be read after the render, where a signal's read returns what
    /// the signal holds then (#224): the local keeps what it read when the component ran, the
    /// moved read follows the signal. Each other use runs while the component renders (its own
    /// code) or where a native element reads it (once when the element is built, or in the
    /// effect the compiler writes, which reads it again at each change: the update the fix
    /// is for).
    fn late_in(&self, component: ComponentFn<'_, '_>) -> Late {
        let deferred = self.observed
            || match component {
                ComponentFn::Function(function) => function.r#async || function.generator,
                ComponentFn::Arrow(arrow) => arrow.r#async,
            };
        if deferred {
            Late::All
        } else {
            Late::Some(self.late.clone())
        }
    }

    /// Every reference of the locals was found where the tree holds it.
    fn complete(&self, locals: &FxHashMap<SymbolId, (String, bool)>) -> bool {
        let references: usize = locals
            .keys()
            .map(|symbol| self.scoping.get_resolved_reference_ids(*symbol).len())
            .sum();
        self.edits.len() == references
    }
}

impl<'a> Visit<'a> for Uses<'_, '_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn enter_scope(
        &mut self,
        _: oxc_syntax::scope::ScopeFlags,
        scope: &std::cell::Cell<Option<oxc_syntax::scope::ScopeId>>,
    ) {
        self.scopes.enter(scope);
    }

    fn leave_scope(&mut self) {
        self.scopes.leave();
    }

    fn visit_binding_identifier(&mut self, identifier: &BindingIdentifier<'a>) {
        if self.check_props
            && identifier.name == "props"
            && !identifier
                .symbol_id
                .get()
                .is_some_and(|symbol| self.locals.contains_key(&symbol))
        {
            self.spells_props = true;
        }
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if property.shorthand
            && let Expression::Identifier(value) = &property.value
            && let Some((reference, (access, _))) = self.local(value)
        {
            if !self.root_in_reach() {
                self.refused = true;
            }
            let replacement = format!("{}: {access}", value.name);
            self.shorthands.insert(reference);
            self.edits.push(Edit::new(property.span, replacement));
            if let Some(symbol) = self.scoping.get_reference(reference).symbol_id() {
                self.used(symbol);
            }
            return;
        }
        walk::walk_object_property(self, property);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let local = self.local(identifier);
        if self.check_props && identifier.name == "props" && local.is_none() {
            self.spells_props = true;
        }
        // A props object's binding written (`props = other`, `for (props of list)`): the reads
        // moved to the uses would read another object.
        if let Some(props) = self.props
            && let Some(reference) = identifier.reference_id.get()
            && let reference = self.scoping.get_reference(reference)
            && reference.is_write()
            && reference
                .symbol_id()
                .is_some_and(|symbol| props.contains(&symbol))
        {
            self.refused = true;
        }
        let Some((reference, (access, _))) = local else {
            return;
        };
        if self.shorthands.contains(&reference) {
            return;
        }
        // `typeof local` in a type: `typeof props.key` may type otherwise (the property's
        // declared type, not the local's; an index's under `noUncheckedIndexedAccess`).
        if self.scoping.get_reference(reference).is_write()
            || !self.root_in_reach()
            || self.types > 0
        {
            self.refused = true;
            return;
        }
        if let Some(symbol) = self.scoping.get_reference(reference).symbol_id() {
            self.used(symbol);
        }
        let access = if self.callees.contains(&reference) {
            format!("(0, {access})")
        } else {
            access.clone()
        };
        self.edits.push(Edit::new(identifier.span, access));
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        self.functions += 1;
        walk::walk_function(self, function, flags);
        self.functions -= 1;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.functions += 1;
        walk::walk_arrow_function_expression(self, arrow);
        self.functions -= 1;
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.callee(&call.callee);
        walk::walk_call_expression(self, call);
    }

    // A `ref`'s value refuses the fix ([`Uses::used`]); an event handler's and a `ref`'s are
    // read once, at render: no effect of the compiler's reads them again.
    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        let (reference, handler) = match &attribute.name {
            JSXAttributeName::Identifier(name) => (
                name.name == "ref",
                name.name.strip_prefix("on").is_some_and(|event| {
                    event.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
                }),
            ),
            JSXAttributeName::NamespacedName(name) => (
                false,
                matches!(name.namespace.name.as_str(), "on" | "oncapture"),
            ),
        };
        let live = match &attribute.name {
            JSXAttributeName::Identifier(name) => LIVE.contains(&name.name.as_str()),
            JSXAttributeName::NamespacedName(_) => !handler,
        };
        self.refs += u32::from(reference);
        self.lives += u32::from(live);
        self.untracked_value = reference || handler;
        self.attribute_value = !self.untracked_value;
        walk::walk_jsx_attribute(self, attribute);
        self.untracked_value = false;
        self.attribute_value = false;
        self.lives -= u32::from(live);
        self.refs -= u32::from(reference);
    }

    // A native element's attribute or child, a fragment's child: the compiler reads it in an
    // effect of its own when it is not plain, and runs it again at each change of what it
    // reads. A local's read moved there (`props.open`) is one such change: code that does more
    // than read, which ran once with the local, now runs again at each write
    // (`{Child({ x: open })}` creates a new `Child`, its state anew).
    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        self.containers += 1;
        let attribute = std::mem::take(&mut self.attribute_value);
        if std::mem::take(&mut self.untracked_value) {
            walk::walk_jsx_expression_container(self, container);
            self.containers -= 1;
            return;
        }
        self.effects.push(Effect {
            functions: self.functions,
            locals: Vec::new(),
        });
        walk::walk_jsx_expression_container(self, container);
        let effect = self.effects.pop().expect("pushed above");
        let quiet = container
            .expression
            .as_expression()
            .is_none_or(|expression| quiet(expression));
        if attribute && let Some(template) = self.templates.last_mut() {
            template.quiet &= quiet;
            template.locals.extend(effect.locals.iter().copied());
        }
        if !quiet {
            self.late.extend(effect.locals);
        }
        self.containers -= 1;
    }

    // Where a use may be read after the render ([`Uses::late`]), and the templates whose one
    // effect reads every attribute ([`Template`]).
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        let opening = &element.opening_element;
        let component = !matches!(
            opening.name,
            JSXElementName::Identifier(_) | JSXElementName::NamespacedName(_)
        );
        // A custom element (or a namespaced tag, not known): its code runs at each attribute
        // write (`attributeChangedCallback`) and may observe its children.
        let custom = match &opening.name {
            JSXElementName::Identifier(name) => name.name.contains('-'),
            JSXElementName::NamespacedName(_) => true,
            _ => false,
        } || opening.attributes.iter().any(|attribute| {
            matches!(attribute, JSXAttributeItem::Attribute(attribute)
                if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "is"))
        });
        // A native element given a `ref`: its code holds the element and may wrap what the
        // runtime calls on it at each write (`el.setAttribute = …`).
        let referenced = !component
            && opening.attributes.iter().any(|attribute| {
                matches!(attribute, JSXAttributeItem::Attribute(attribute)
                    if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "ref"))
            });
        let custom = custom || referenced;
        self.components += u32::from(component);
        self.lives += u32::from(custom);
        self.containers += u32::from(component);
        let template = !component
            && self
                .templates
                .last()
                .is_none_or(|template| template.containers != self.containers);
        if template {
            self.templates.push(Template {
                containers: self.containers,
                quiet: true,
                locals: Vec::new(),
            });
        }
        // A native element's spread takes its attributes into the runtime's `spread`.
        if !component
            && opening
                .attributes
                .iter()
                .any(|attribute| matches!(attribute, JSXAttributeItem::SpreadAttribute(_)))
            && let Some(template) = self.templates.last_mut()
        {
            template.quiet = false;
        }
        walk::walk_jsx_element(self, element);
        if template {
            let template = self.templates.pop().expect("pushed above");
            if !template.quiet {
                self.late.extend(template.locals);
            }
        }
        self.containers -= u32::from(component);
        self.lives -= u32::from(custom);
        self.components -= u32::from(component);
    }

    fn visit_jsx_spread_attribute(&mut self, spread: &JSXSpreadAttribute<'a>) {
        self.deferred += 1;
        walk::walk_jsx_spread_attribute(self, spread);
        self.deferred -= 1;
    }

    fn visit_jsx_spread_child(&mut self, spread: &JSXSpreadChild<'a>) {
        self.deferred += 1;
        walk::walk_jsx_spread_child(self, spread);
        self.deferred -= 1;
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        self.deferred += 1;
        walk::walk_class(self, class);
        self.deferred -= 1;
    }

    fn visit_ts_type_query(&mut self, query: &TSTypeQuery<'a>) {
        self.types += 1;
        walk::walk_ts_type_query(self, query);
        self.types -= 1;
    }

    // The tests TypeScript narrows by ([`Narrow`]), each before its walk.
    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.tested(&statement.test);
        walk::walk_if_statement(self, statement);
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.tested(&statement.test);
        walk::walk_while_statement(self, statement);
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        // Its body runs before its test, but a `continue` there reaches the test first.
        self.tested(&statement.test);
        walk::walk_do_while_statement(self, statement);
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        if let Some(test) = &statement.test {
            self.tested(test);
        }
        walk::walk_for_statement(self, statement);
    }

    fn visit_switch_statement(&mut self, statement: &SwitchStatement<'a>) {
        self.tested(&statement.discriminant);
        walk::walk_switch_statement(self, statement);
    }

    fn visit_switch_case(&mut self, case: &SwitchCase<'a>) {
        if let Some(test) = &case.test {
            self.tested(test);
        }
        walk::walk_switch_case(self, case);
    }

    fn visit_conditional_expression(&mut self, conditional: &ConditionalExpression<'a>) {
        self.tested(&conditional.test);
        walk::walk_conditional_expression(self, conditional);
    }

    fn visit_logical_expression(&mut self, logical: &LogicalExpression<'a>) {
        self.tested(&logical.left);
        walk::walk_logical_expression(self, logical);
    }

    fn visit_expression_statement(&mut self, statement: &ExpressionStatement<'a>) {
        // An assertion function narrows what it is given (`assert(x)`, `assert(typeof x ===
        // "string")`, `assertString?.(x)`), an `asserts this` method its object (`x.check()`):
        // every argument but a function, and the callee's object, read as tests.
        if self.narrow.is_some()
            && let Some(call) = statement_call(&statement.expression)
        {
            if let Some(member) = unwrap_ts(&call.callee).as_member_expression() {
                self.tested(member.object());
            }
            for argument in &call.arguments {
                if let Some(argument) = argument.as_expression()
                    && !matches!(
                        unwrap_ts(argument),
                        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                    )
                {
                    self.tested(argument);
                }
            }
        }
        walk::walk_expression_statement(self, statement);
    }

    // A write the fix's reads could see (#170): any member written (an assignment of any kind,
    // `++`/`--`, a destructuring assignment's or a `for…in`/`for…of` head's target), since
    // the object may be the props, a props member or an alias of either (`const box =
    // props.inbox; box.value = …`), and TypeScript narrows a reference by what it assigns. In
    // every file, checked or not: the write also changes what the moved read sees.
    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if !matches!(
            target,
            SimpleAssignmentTarget::AssignmentTargetIdentifier(_)
        ) {
            self.refused = true;
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete {
            self.refused = true;
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let Some(narrow) = &mut self.narrow
            && let BindingPattern::BindingIdentifier(id) = &declarator.id
            && let Some(symbol) = id.symbol_id.get()
            && self.scoping.symbol_flags(symbol).is_const_variable()
            && let Some(init) = &declarator.init
            && !matches!(
                init.without_parentheses(),
                Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
            )
        {
            narrow.constant(symbol, init);
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.callee(&tagged.tag);
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_jsx_element_name(&mut self, name: &JSXElementName<'a>) {
        // `<local />` would become `<props.key />`, which the server build calls as a method
        // (`props.key({...})`, `this` the props), where it calls `local` with none.
        if let JSXElementName::IdentifierReference(identifier) = name
            && self.local(identifier).is_some()
        {
            self.refused = true;
        }
        walk::walk_jsx_element_name(self, name);
    }

    fn visit_jsx_member_expression_object(&mut self, object: &JSXMemberExpressionObject<'a>) {
        if let JSXMemberExpressionObject::IdentifierReference(identifier) = object
            && let Some((_, (_, member))) = self.local(identifier)
            && !member
        {
            self.refused = true;
        }
        walk::walk_jsx_member_expression_object(self, object);
    }
}

/// An expression container the compiler may read in an effect ([`Uses`]'
/// `visit_jsx_expression_container`): the locals used in it, in the function it is written
/// in. Unless the container is [`quiet`], its locals count as late: a key that follows a
/// signal would run its code again at each write.
struct Effect {
    functions: u32,
    locals: Vec<SymbolId>,
}

/// A native element's template (the element and the native elements in it, up to an
/// expression container or a component element): the compiler reads every dynamic attribute
/// of it in one effect, so a moved read in one attribute runs every other again. Unless every
/// attribute container is [`quiet`] and no element spreads, the locals in its attributes count
/// as late (`title={open ? "a" : "b"} data-other={make()}`).
struct Template {
    containers: u32,
    quiet: bool,
    locals: Vec<SymbolId>,
}

/// The attributes the runtime sets as a live property no attribute reflects, or whose write
/// starts the element's own work (a load, a `toggle` event): withheld for a key that follows a
/// signal, like any namespaced attribute (`prop:…`, `attr:…`) and a custom element's.
const LIVE: &[&str] = &[
    "value",
    "checked",
    "selected",
    "muted",
    "indeterminate",
    "defaultValue",
    "defaultChecked",
    "defaultSelected",
    "defaultMuted",
    "volume",
    "currentTime",
    "playbackRate",
    "scrollTop",
    "scrollLeft",
    "srcObject",
    "open",
    "textContent",
    "innerText",
    "innerHTML",
    "src",
    "srcset",
    "srcdoc",
    "href",
    "data",
    "poster",
];

/// Whether evaluating `expression` runs no code but reading bindings: identifiers, literals,
/// `!`, `typeof`, `void`, `===`, `!==`, `&&`, `||`, `??`, `?:`, a sequence, an object literal
/// of plain keys and an array literal without spread whose parts are such, a template without
/// substitutions, a function created (not run). A call, `new`, a member read (a getter), a
/// conversion (`+`, `` `${x}` ``, `<`), an assignment, an update and JSX (a component or a
/// custom element created) are not. A worklist.
fn quiet(expression: &Expression<'_>) -> bool {
    let mut stack = vec![expression];
    while let Some(expression) = stack.pop() {
        solid_kernel::work::tick();
        match unwrap_ts(expression) {
            Expression::Identifier(_)
            | Expression::NullLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_) => {}
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {}
            Expression::UnaryExpression(unary)
                if matches!(
                    unary.operator,
                    UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void
                ) =>
            {
                stack.push(&unary.argument);
            }
            Expression::BinaryExpression(binary)
                if matches!(
                    binary.operator,
                    BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
                ) =>
            {
                stack.push(&binary.left);
                stack.push(&binary.right);
            }
            Expression::LogicalExpression(logical) => {
                stack.push(&logical.left);
                stack.push(&logical.right);
            }
            Expression::ConditionalExpression(conditional) => {
                stack.push(&conditional.test);
                stack.push(&conditional.consequent);
                stack.push(&conditional.alternate);
            }
            Expression::SequenceExpression(sequence) => stack.extend(sequence.expressions.iter()),
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    match element.as_expression() {
                        Some(element) => stack.push(element),
                        None => return false,
                    }
                }
            }
            Expression::ObjectExpression(object) => {
                for property in &object.properties {
                    let ObjectPropertyKind::ObjectProperty(property) = property else {
                        return false;
                    };
                    if !matches!(
                        property.key,
                        PropertyKey::StaticIdentifier(_)
                            | PropertyKey::StringLiteral(_)
                            | PropertyKey::NumericLiteral(_)
                    ) {
                        return false;
                    }
                    stack.push(&property.value);
                }
            }
            _ => return false,
        }
    }
    true
}

/// The locals a fix replaces whose value may be read after the render ([`Uses::late_in`]).
enum Late {
    /// Every one: the component is `async` or a generator, whose code may run after it returns,
    /// or the module names a `MutationObserver`, whose code may see each write an update makes.
    All,
    /// Those with a use in a function written in the component (a handler, a callback, an
    /// effect, a timer, a `ref`, a row or a render prop), in a component element's attribute or
    /// child (`<Child onPick={pick} />`, `<Show>{label}</Show>`: the component may read it in
    /// a handler of its own), in a native element's spread, or in a class body; and those in
    /// an expression container the compiler reads in an effect, beside code doing more than
    /// read (`{Child({ x: open })}`, `{format(open)}`: a key that follows a signal runs that
    /// code again at each write, [`Effect`]).
    Some(FxHashSet<SymbolId>),
}

impl Late {
    fn has(&self, symbol: SymbolId) -> bool {
        match self {
            Late::All => true,
            Late::Some(late) => late.contains(&symbol),
        }
    }
}

/// The call an expression statement makes, through parentheses, type syntax and an optional
/// chain (`assert(x)`, `assertString?.(x)`, `(x.check)()`).
fn statement_call<'b, 'a>(expression: &'b Expression<'a>) -> Option<&'b CallExpression<'a>> {
    match unwrap_ts(expression) {
        Expression::CallExpression(call) => Some(call),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => Some(call),
            _ => None,
        },
        _ => None,
    }
}

/// The keys of a static member chain from its root (`props.inbox.deep`: `inbox`, `deep`).
fn chain_keys(member: &StaticMemberExpression<'_>) -> KeyPath {
    let mut keys = vec![member.property.name.as_str().to_owned()];
    let mut object = &member.object;
    while let Expression::StaticMemberExpression(inner) = object {
        solid_kernel::work::tick();
        keys.push(inner.property.name.as_str().to_owned());
        object = &inner.object;
    }
    keys.reverse();
    keys
}

/// What a binding (or an expression) may hold: the value at `path` below the props, or (not
/// `extends`) a value somewhere below it, whose own keys are not the props': one reached
/// through an array or object literal, a computed key, a private field or an array pattern. A
/// member read extends the path only where it `extends`; elsewhere the shorter path stands for
/// it, which is above more paths. A value that `members` is a new object holding the members of
/// the value at `path` (an object literal's spread of it), not that value: handing it on hands
/// those members alone. Only [`HandOffs::hand`] and a native element's spread tell it apart;
/// anywhere else it stands for the value at `path` (not `extends`), which is above more paths.
#[derive(Clone, Debug)]
struct Holds {
    path: KeyPath,
    extends: bool,
    members: bool,
}

/// The walk of [`Scan::handed_paths`]: the paths below the props of the values the component
/// may hand to code that can mutate them (#181). A value's path ([`HandOffs::paths`]): a root
/// binding's, extended by a member chain's static keys, through parentheses, type syntax, a
/// conditional's branches, a logical operand, a sequence's last expression, `await`, and an
/// array or object literal holding it (an assignment is a hand-off of its own); an object
/// literal's spread of it holds its members ([`Holds::members`]). A hand-off:
/// - an argument of a call or `new`, spread or not (`Object.assign(props.inbox, …)`,
///   `mutate(props)`, `f.call(x, props.inbox)`, a store setter given `props.inbox`), the
///   receiver of a method call at any depth (`props.inbox.push(x)`: `inbox`; `props.onPick()`:
///   the props themselves), a tagged template's tag receiver or a part;
/// - an array spread or a `for…of` (they call the value's iterator), `yield`, `throw`, a
///   `return` (or an arrow's expression body) in a function of the component's own, a binding
///   or assignment other than the body's own top-level declarations (which make roots), a
///   default value, a class field;
/// - `await` (`then`), an array pattern (the iterator), a `using` declaration (the disposer);
/// - a conversion (`toString`, `valueOf`, `Symbol.toPrimitive`, `this` the value): a template
///   literal's part, an operand of a converting operator (`+`, `<`, loose `==` but against
///   `null`/`undefined`, …), `++`/`--` or a compound assignment of a binding, a computed key
///   (a member's, an object literal's, a class member's, a pattern's), the left of `in`;
///   both sides of `instanceof` (`C[Symbol.hasInstance](x)`); a dynamic `import()`'s specifier
///   (its options are only read);
/// - in JSX: a member tag's object (`<props.inbox.View />`, a method call on the server), any
///   attribute, spread or child of a component tag (Solid's own included: `<For>` hands each
///   item to its callback, which nothing here follows), of a custom element (its properties are
///   its code's), and a `ref`, a `use:` or `prop:` attribute or any event handler (an object's
///   `handleEvent`; `[handler, data]` calls the handler with the data) on any element; each
///   member of a native element's spread (it sets each as a handler, `ref` or attribute);
/// - a direct `eval`: the props themselves.
///
/// A value handed on to a binding the walk does not follow (an inner `const`, an assignment, a
/// function's return) is recorded where it goes: whatever later reaches it through that binding
/// is at or below that path. No call is known to leave its arguments alone: `PURE_GLOBALS`
/// (`solid_semantic::retained`) lists what bundlers drop, `Object.assign` among them. Reads that
/// may run a getter the value defines (a member read, an object spread) are not counted: the
/// destructuring reads the same members. A conversion counts like any hand-off: only above a
/// local (`${props.inbox.value}` keeps the fix).
struct HandOffs<'s> {
    scoping: &'s oxc_semantic::Scoping,
    /// Each root binding: what it may hold.
    roots: FxHashMap<SymbolId, Vec<Holds>>,
    /// The calls and declarators the body's own top-level declarations already accounted for
    /// (by their start): a root bound, or Solid's `merge`/`omit`/`splitProps` of the props.
    exempt: FxHashSet<u32>,
    /// The array and object literals [`HandOffs::paths`] explored (by span), their paths
    /// recorded: an array spread's argument is one within the array that holds the spread, each
    /// is explored once.
    explored: FxHashSet<(u32, u32)>,
    /// The functions around the walk: the component's own is the first.
    functions: u32,
    /// The paths handed on; the empty path once the props themselves are.
    handed: FxHashSet<KeyPath>,
    /// The paths whose every member is handed on, not the value itself: a native element's
    /// spread (`<button {...props.inbox} />` sets each member as a handler, a `ref` or an
    /// attribute; an object handler's `handleEvent` runs with `this` the object, an attribute
    /// converts it).
    members: FxHashSet<KeyPath>,
}

impl HandOffs<'_> {
    /// What `expression`'s value may hold, of the props (see the type's documentation). A
    /// worklist (no recursion on the expression's nesting) of each part, the keys read from it
    /// (outermost first) and whether a literal or a computed key came between.
    fn paths(&mut self, expression: &Expression<'_>) -> Vec<Holds> {
        let mut found = Vec::new();
        let mut stack: Vec<(&Expression<'_>, Vec<&str>, bool, bool)> =
            vec![(expression, Vec::new(), false, false)];
        while let Some((expression, mut keys, closed, members)) = stack.pop() {
            solid_kernel::work::tick();
            let expression = unwrap_ts(expression);
            let (object, key) = match expression {
                Expression::Identifier(identifier) => {
                    let start = found.len();
                    self.holds_of(identifier, &keys, closed, &mut found);
                    // An object literal's spread: the members of the value at the path, where the
                    // path is the value's own (a closed one may hide a member of it).
                    if members {
                        for holds in &mut found[start..] {
                            if holds.extends {
                                holds.extends = false;
                                holds.members = true;
                            }
                        }
                    }
                    continue;
                }
                Expression::StaticMemberExpression(member) => {
                    (&member.object, Some(member.property.name.as_str()))
                }
                Expression::ComputedMemberExpression(member) => (&member.object, None),
                Expression::PrivateFieldExpression(member) => (&member.object, None),
                Expression::ChainExpression(chain) => match &chain.expression {
                    ChainElement::StaticMemberExpression(member) => {
                        (&member.object, Some(member.property.name.as_str()))
                    }
                    ChainElement::ComputedMemberExpression(member) => (&member.object, None),
                    ChainElement::PrivateFieldExpression(member) => (&member.object, None),
                    ChainElement::TSNonNullExpression(inner) => {
                        stack.push((&inner.expression, keys, closed, members));
                        continue;
                    }
                    ChainElement::CallExpression(_) => continue,
                },
                Expression::ConditionalExpression(conditional) => {
                    stack.push((&conditional.consequent, keys.clone(), closed, members));
                    stack.push((&conditional.alternate, keys, closed, members));
                    continue;
                }
                Expression::LogicalExpression(logical) => {
                    stack.push((&logical.left, keys.clone(), closed, members));
                    stack.push((&logical.right, keys, closed, members));
                    continue;
                }
                Expression::SequenceExpression(sequence) => {
                    if let Some(last) = sequence.expressions.last() {
                        stack.push((last, keys, closed, members));
                    }
                    continue;
                }
                Expression::AwaitExpression(inner) => {
                    stack.push((&inner.argument, keys, closed, members));
                    continue;
                }
                // A literal holding the value: its own keys are not the props'. (A literal's
                // members are its elements and property values, whatever `members` says of it.)
                Expression::ArrayExpression(array) => {
                    if self.explored.insert((array.span.start, array.span.end)) {
                        for element in &array.elements {
                            match element {
                                ArrayExpressionElement::SpreadElement(spread) => {
                                    stack.push((&spread.argument, Vec::new(), true, false));
                                }
                                ArrayExpressionElement::Elision(_) => {}
                                _ => stack.extend(
                                    element
                                        .as_expression()
                                        .map(|element| (element, Vec::new(), true, false)),
                                ),
                            }
                        }
                    }
                    continue;
                }
                Expression::ObjectExpression(object) => {
                    if self.explored.insert((object.span.start, object.span.end)) {
                        for property in &object.properties {
                            match property {
                                ObjectPropertyKind::ObjectProperty(property) => {
                                    stack.push((&property.value, Vec::new(), true, false));
                                }
                                // It copies the value's own members (reads, which run its
                                // getters), not the value: the literal holds those members.
                                ObjectPropertyKind::SpreadProperty(spread) => {
                                    stack.push((&spread.argument, Vec::new(), false, true));
                                }
                                // A method's or accessor's return is a `return` of its own.
                                ObjectPropertyKind::MethodProperty(_) => {}
                            }
                        }
                    }
                    continue;
                }
                _ => continue,
            };
            // A member: its object, with this key read below it; a computed key or a private
            // field drops the keys below (the value is somewhere below the object).
            match key {
                Some(key) => {
                    keys.push(key);
                    stack.push((object, keys, closed, members));
                }
                None => stack.push((object, Vec::new(), true, members)),
            }
        }
        found
    }

    /// What `identifier` holds, with `keys` (outermost first) read below it (see [`Holds`]).
    fn holds_of(
        &self,
        identifier: &IdentifierReference<'_>,
        keys: &[&str],
        closed: bool,
        found: &mut Vec<Holds>,
    ) {
        let holds = identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            .and_then(|symbol| self.roots.get(&symbol));
        for holds in holds.into_iter().flatten() {
            let mut path = holds.path.clone();
            if holds.extends {
                path.extend(keys.iter().rev().map(|key| (*key).to_owned()));
            }
            found.push(Holds {
                path,
                extends: holds.extends && !closed,
                members: false,
            });
        }
    }

    /// The value at `identifier` handed on (a compound assignment's binding, converted).
    fn hand_identifier(&mut self, identifier: &IdentifierReference<'_>) {
        let mut found = Vec::new();
        self.holds_of(identifier, &[], false, &mut found);
        self.handed
            .extend(found.into_iter().map(|holds| holds.path));
    }

    /// A JSX member tag's object handed on: the server build calls `<props.inbox.View />` as a
    /// method of `props.inbox`.
    fn hand_tag_object(&mut self, object: &JSXMemberExpressionObject<'_>) {
        let mut keys = Vec::new();
        let mut object = object;
        loop {
            solid_kernel::work::tick();
            match object {
                JSXMemberExpressionObject::IdentifierReference(identifier) => {
                    let mut found = Vec::new();
                    self.holds_of(identifier, &keys, false, &mut found);
                    self.handed
                        .extend(found.into_iter().map(|holds| holds.path));
                    return;
                }
                JSXMemberExpressionObject::MemberExpression(member) => {
                    keys.push(member.property.name.as_str());
                    object = &member.object;
                }
                JSXMemberExpressionObject::ThisExpression(_) => return,
            }
        }
    }

    /// `pattern`'s bindings as roots, each holding what `holds` does at its keys (a plain
    /// property extends the path; a computed key or an array element does not). A worklist.
    fn bind(&mut self, pattern: &BindingPattern<'_>, holds: Vec<Holds>) {
        let close = |holds: &[Holds]| -> Vec<Holds> {
            holds
                .iter()
                .map(|holds| Holds {
                    path: holds.path.clone(),
                    extends: false,
                    members: false,
                })
                .collect()
        };
        let mut stack = vec![(pattern, holds)];
        while let Some((pattern, holds)) = stack.pop() {
            solid_kernel::work::tick();
            match pattern {
                BindingPattern::BindingIdentifier(identifier) => {
                    if let Some(symbol) = identifier.symbol_id.get() {
                        self.roots.entry(symbol).or_default().extend(holds);
                    }
                }
                BindingPattern::ObjectPattern(object) => {
                    for property in &object.properties {
                        let child = match static_key(&property.key) {
                            Some(key) => holds
                                .iter()
                                .map(|holds| {
                                    let mut path = holds.path.clone();
                                    if holds.extends {
                                        path.push(key.to_owned());
                                    }
                                    Holds {
                                        path,
                                        extends: holds.extends,
                                        members: false,
                                    }
                                })
                                .collect(),
                            None => close(&holds),
                        };
                        stack.push((&property.value, child));
                    }
                    if let Some(rest) = &object.rest {
                        // The rest holds the other members, each at its own key below.
                        stack.push((&rest.argument, holds.clone()));
                    }
                }
                BindingPattern::ArrayPattern(array) => {
                    // It runs the value's iterator, `this` the value.
                    self.handed
                        .extend(holds.iter().map(|holds| holds.path.clone()));
                    let closed = close(&holds);
                    for element in array.elements.iter().flatten() {
                        stack.push((element, closed.clone()));
                    }
                    if let Some(rest) = &array.rest {
                        stack.push((&rest.argument, closed.clone()));
                    }
                }
                BindingPattern::AssignmentPattern(assignment) => {
                    stack.push((&assignment.left, holds));
                }
            }
        }
    }

    /// `expression`'s value handed on: its paths recorded (a new object holding a value's
    /// members: their path). Nothing more once the props themselves are (the empty path, above
    /// every other).
    fn hand(&mut self, expression: &Expression<'_>) {
        if self.handed.contains(&KeyPath::new()) {
            return;
        }
        for holds in self.paths(expression) {
            if holds.members {
                self.members.insert(holds.path);
            } else {
                self.handed.insert(holds.path);
            }
        }
    }

    /// A method call's receiver: the object of a member callee (through parentheses, which
    /// keep `this`).
    fn receiver(&mut self, callee: &Expression<'_>) {
        match unwrap_ts(callee) {
            Expression::StaticMemberExpression(member) => self.hand(&member.object),
            Expression::ComputedMemberExpression(member) => self.hand(&member.object),
            Expression::PrivateFieldExpression(member) => self.hand(&member.object),
            _ => {}
        }
    }

    fn arguments(&mut self, arguments: &[Argument<'_>]) {
        for argument in arguments {
            match argument {
                Argument::SpreadElement(spread) => self.hand(&spread.argument),
                _ => {
                    if let Some(expression) = argument.as_expression() {
                        self.hand(expression);
                    }
                }
            }
        }
    }
}

impl<'a> Visit<'a> for HandOffs<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        self.functions += 1;
        walk::walk_function(self, function, flags);
        self.functions -= 1;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.functions += 1;
        // An expression body is the arrow's return value.
        if self.functions > 1
            && let Some(body) = arrow.body.as_expression()
        {
            self.hand(body);
        }
        walk::walk_arrow_function_expression(self, arrow);
        self.functions -= 1;
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        // The component's own return value is what Solid renders.
        if self.functions > 1
            && let Some(argument) = &statement.argument
        {
            self.hand(argument);
        }
        walk::walk_return_statement(self, statement);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if !self.exempt.contains(&call.span.start) {
            self.receiver(&call.callee);
            self.arguments(&call.arguments);
        }
        // A direct `eval` may name anything in reach: the props above every path.
        if let Expression::Identifier(callee) = unwrap_ts(&call.callee)
            && callee.name == "eval"
            && callee
                .reference_id
                .get()
                .is_none_or(|reference| self.scoping.get_reference(reference).symbol_id().is_none())
        {
            self.handed.insert(KeyPath::new());
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_await_expression(&mut self, expression: &AwaitExpression<'a>) {
        // `await` calls the value's `then`, `this` the value.
        self.hand(&expression.argument);
        walk::walk_await_expression(self, expression);
    }

    fn visit_template_literal(&mut self, literal: &TemplateLiteral<'a>) {
        // Each part converted: the value's `toString` or `Symbol.toPrimitive`, `this` the value.
        for expression in &literal.expressions {
            self.hand(expression);
        }
        walk::walk_template_literal(self, literal);
    }

    fn visit_binary_expression(&mut self, expression: &BinaryExpression<'a>) {
        let nullish = |side: &Expression<'_>| match unwrap_ts(side) {
            Expression::NullLiteral(_) => true,
            Expression::Identifier(identifier) => identifier.name == "undefined",
            _ => false,
        };
        match expression.operator {
            // Converted to a primitive (`==` unless against `null` or `undefined`).
            BinaryOperator::Equality | BinaryOperator::Inequality
                if nullish(&expression.left) || nullish(&expression.right) => {}
            BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => {}
            // `key in object` converts the key.
            BinaryOperator::In => self.hand(&expression.left),
            // Both operands converted; `x instanceof C` calls `C[Symbol.hasInstance](x)`, `this`
            // `C`, given `x`.
            _ => {
                self.hand(&expression.left);
                self.hand(&expression.right);
            }
        }
        walk::walk_binary_expression(self, expression);
    }

    fn visit_unary_expression(&mut self, expression: &UnaryExpression<'a>) {
        match expression.operator {
            UnaryOperator::UnaryPlus | UnaryOperator::UnaryNegation | UnaryOperator::BitwiseNot => {
                self.hand(&expression.argument)
            }
            _ => {}
        }
        walk::walk_unary_expression(self, expression);
    }

    fn visit_property_key(&mut self, key: &PropertyKey<'a>) {
        // A computed key converted to a property key: an object literal's, a class member's, a
        // pattern's (`{ [props.inbox]: 1 }`). A key written as a name is no expression.
        if let Some(expression) = key.as_expression() {
            self.hand(expression);
        }
        walk::walk_property_key(self, key);
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        // `box++` converts the binding's value (a member target is a write, which withholds
        // every fix: `Uses`).
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) = &update.argument {
            self.hand_identifier(identifier);
        }
        walk::walk_update_expression(self, update);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        // The key converted to a property key.
        self.hand(&member.expression);
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_import_expression(&mut self, import: &ImportExpression<'a>) {
        // The specifier converted to a string: its `toString`, `this` the value. The options
        // are only read (`Get(options, "with")`, then the attributes' own members, each a
        // string or the import rejects), as a member read or an object spread reads.
        self.hand(&import.source);
        walk::walk_import_expression(self, import);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        self.arguments(&new.arguments);
        walk::walk_new_expression(self, new);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.receiver(&tagged.tag);
        for expression in &tagged.quasi.expressions {
            self.hand(expression);
        }
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_array_expression(&mut self, array: &ArrayExpression<'a>) {
        // A spread runs the value's iterator (a call's spread is an argument above; an object's
        // copies its members, a read).
        for element in &array.elements {
            if let ArrayExpressionElement::SpreadElement(spread) = element {
                self.hand(&spread.argument);
            }
        }
        walk::walk_array_expression(self, array);
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        self.hand(&statement.right);
        walk::walk_for_of_statement(self, statement);
    }

    fn visit_yield_expression(&mut self, expression: &YieldExpression<'a>) {
        if let Some(argument) = &expression.argument {
            self.hand(argument);
        }
        walk::walk_yield_expression(self, expression);
    }

    fn visit_throw_statement(&mut self, statement: &ThrowStatement<'a>) {
        self.hand(&statement.argument);
        walk::walk_throw_statement(self, statement);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if !self.exempt.contains(&declarator.span.start)
            && let Some(init) = &declarator.init
        {
            self.hand(init);
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if matches!(
            assignment.operator,
            AssignmentOperator::Assign
                | AssignmentOperator::LogicalOr
                | AssignmentOperator::LogicalAnd
                | AssignmentOperator::LogicalNullish
        ) {
            self.hand(&assignment.right);
        } else {
            // `x += box`: both sides converted (a member target is a write, which withholds
            // every fix: `Uses`).
            self.hand(&assignment.right);
            if let AssignmentTarget::AssignmentTargetIdentifier(identifier) = &assignment.left {
                self.hand_identifier(identifier);
            }
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_assignment_pattern(&mut self, pattern: &AssignmentPattern<'a>) {
        self.hand(&pattern.right);
        walk::walk_assignment_pattern(self, pattern);
    }

    fn visit_formal_parameter(&mut self, parameter: &FormalParameter<'a>) {
        if let Some(initializer) = &parameter.initializer {
            self.hand(initializer);
        }
        walk::walk_formal_parameter(self, parameter);
    }

    fn visit_assignment_target_with_default(&mut self, target: &AssignmentTargetWithDefault<'a>) {
        self.hand(&target.init);
        walk::walk_assignment_target_with_default(self, target);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        if let Some(init) = &property.init {
            self.hand(init);
        }
        walk::walk_assignment_target_property_identifier(self, property);
    }

    fn visit_property_definition(&mut self, definition: &PropertyDefinition<'a>) {
        if let Some(value) = &definition.value {
            self.hand(value);
        }
        walk::walk_property_definition(self, definition);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        let opening = &element.opening_element;
        if let JSXElementName::MemberExpression(tag) = &opening.name {
            self.hand_tag_object(&tag.object);
        }
        let component = solid_semantic::jsx::is_component_tag(&opening.name);
        // A custom element's attributes are set as its properties, which its code may keep.
        let custom = !component
            && (matches!(&opening.name, JSXElementName::Identifier(name) if name.name.contains('-'))
                || opening.attributes.iter().any(|attribute| {
                    matches!(attribute, JSXAttributeItem::Attribute(attribute)
                        if attribute.is_identifier("is"))
                }));
        for attribute in &opening.attributes {
            match attribute {
                JSXAttributeItem::SpreadAttribute(spread) => {
                    if component || custom {
                        self.hand(&spread.argument);
                    } else {
                        // A native element's: each member set as a handler, a `ref` or an
                        // attribute. A value whose path stops short (a literal, a computed key)
                        // may be the member itself.
                        for holds in self.paths(&spread.argument) {
                            if holds.extends || holds.members {
                                self.members.insert(holds.path);
                            } else {
                                self.handed.insert(holds.path);
                            }
                        }
                    }
                }
                JSXAttributeItem::Attribute(attribute) => {
                    let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                    else {
                        continue;
                    };
                    let Some(value) = container.expression.as_expression() else {
                        continue;
                    };
                    let handed = component
                        || custom
                        || match &attribute.name {
                            // An event handler may be an object: its `handleEvent` runs with
                            // `this` the object.
                            JSXAttributeName::Identifier(name) => {
                                name.name == "ref" || name.name.starts_with("on")
                            }
                            JSXAttributeName::NamespacedName(name) => matches!(
                                name.namespace.name.as_str(),
                                "use" | "prop" | "ref" | "on" | "oncapture"
                            ),
                        };
                    if handed {
                        self.hand(value);
                    }
                }
            }
        }
        // A component's children are one of its props.
        if component {
            for child in &element.children {
                match child {
                    JSXChild::ExpressionContainer(container) => {
                        if let Some(expression) = container.expression.as_expression() {
                            self.hand(expression);
                        }
                    }
                    JSXChild::Spread(spread) => self.hand(&spread.expression),
                    _ => {}
                }
            }
        }
        walk::walk_jsx_element(self, element);
    }
}
