//! Per-prop constancy (facts-gaps F12, `solid_semantic::prop_constancy`):
//! [`CheckCx::prop_constancy`].
//!
//! Question: does `props.key` of a component read the same value at every read, at every render
//! site? Answer: `Constancy::{Constant, Unknown(why)}`, `Constant` only when every render site
//! is a tag of this module (the component neither escapes nor is called: an exported component
//! is `Unknown`, its other modules' tags unseen) and every tag passes there a value the compiler
//! writes as a plain data property (a keyed `<For>` item, a `<Show keyed>` parameter, a
//! forwarded `ctx={ctx}`), a constant, or nothing (no spread, no namespaced attribute). Built on
//! first use, by a rule about to report on the props premise (never before its cheaper checks),
//! from the call graph ([`CheckCx::calls`]), the JSX facts (the compiler's plain-or-getter
//! decision) and the evaluation fact ([`CheckCx::reruns`]); one walk of the module, skipped when
//! no function qualifies. The same whichever rule asks first. Underneath, what each render site
//! passes at a key (research C1): [`CheckCx::prop_values`] (one `SiteValue` per site) and
//! [`CheckCx::props_aliased`] (one site passing the same binding at two keys).
//!
//! A value passed plain is a data property of the props object, which code holding the object
//! can write (`props.text = …`, `Object.assign(props, …)`, a helper given `props`): a later read
//! then returns the new value. So a component is asked about only while none of its props
//! objects (the parameter, its aliases, `merge`/`omit` of it) is used but to read its members
//! ([`CheckCx::props_unwritten`], opus-pr151 B1): no member written (`Calls::uses`'
//! `Member { write: true }`, at any key and depth), and no reference that may hand the object
//! on (`solid_semantic::prop_constancy::HandedOn`: anything but a member read that is not a
//! method's receiver (a method called on the parameter at a static key whose every site's value
//! is inert, `PropConstancy::inert_method`, #207, is no hand-off), an object
//! pattern's initializer, a JSX spread at a tag that also passes
//! an attribute or a kept child (else the component may get the object itself:
//! `createComponent(D, props)`, or `merge`'s one truthy source), or the initializer of
//! another of its props objects); and, for a `function`, its code never reads its `arguments`
//! (`arguments[0]` is the props object: `solid_semantic::origins::reads_arguments`' rule).

use std::cell::{OnceCell, RefCell};

use rustc_hash::{FxHashMap, FxHashSet};

use oxc_semantic::{ScopeId, SymbolId};
use solid_semantic::calls::{FnId, Tracked, UseKind};
use solid_semantic::prop_constancy::{
    Aliasing, Constancy, HandedOn, PropConstancy, SiteValue, Unproven,
};
use solid_semantic::snapshots::{Captures, Snapshot};
use solid_semantic::values::Const;

use crate::{CheckCx, ComponentFn};

#[derive(Default)]
pub(crate) struct Cells {
    constancy: OnceCell<PropConstancy>,
    /// [`CheckCx::renders_alone`]'s answers, by function: each asked once.
    alone: RefCell<FxHashMap<FnId, bool>>,
    /// [`CheckCx::props_unwritten`]'s answers, by function: each asked once.
    unwritten: RefCell<FxHashMap<FnId, bool>>,
    /// [`CheckCx::parameter_component`]'s unwritten test, by function: each asked once.
    /// Keyed by the function though computed from the parameter: `Calls::tracked` gives `Props`
    /// to a function's first parameter only, so one function has one such parameter.
    parameter: RefCell<FxHashMap<FnId, bool>>,
    /// The scopes of the `function`s whose code reads their `arguments`, found once.
    arguments: OnceCell<FxHashSet<ScopeId>>,
    /// Where each binding may be handed on, found once.
    handed: OnceCell<HandedOn>,
}

impl CheckCx<'_, '_> {
    /// The module's per-prop constancy, built on first use.
    pub fn prop_constancy(&self) -> &PropConstancy {
        self.shared.props.constancy.get_or_init(|| {
            PropConstancy::find_reading(
                &self.module.program,
                &self.facts.scoping,
                self.calls(),
                self.facts.jsx(),
                &|expression| self.reruns(expression).never_changes(),
                &|expression| self.reads_value_signal(expression),
                self.values(),
            )
        })
    }

    /// Whether the prop `key` of the component `id` never changes
    /// ([`PropConstancy::prop`]). The module's walk is built only for a component this module
    /// renders alone ([`CheckCx::renders_alone`]).
    pub fn prop_constant(&self, id: FnId, key: &str) -> Constancy {
        if !self.renders_alone(id) {
            return Constancy::Unknown(Unproven::Sites);
        }
        self.prop_constancy().prop(id, key)
    }

    /// What each render site of the component `id` passes at `key` (research C1,
    /// [`PropConstancy::values`]): `Err(Unproven::Sites)` unless this module renders it alone
    /// ([`CheckCx::renders_alone`]) and the walk matched every site.
    pub fn prop_values(
        &self,
        id: FnId,
        key: &str,
    ) -> Result<impl Iterator<Item = SiteValue> + '_, Unproven> {
        if !self.renders_alone(id) {
            return Err(Unproven::Sites);
        }
        self.prop_constancy().values(id, key)
    }

    /// The one primitive every render site of the component `id` passes at `key` (research C1,
    /// [`PropConstancy::constant`]): `None` unless this module renders it alone
    /// ([`CheckCx::renders_alone`]), the walk matched every site, and each passes there the same
    /// value the module's constants know ([`CheckCx::value`]'s `Known`), or nothing
    /// (`undefined`).
    pub fn prop_value(&self, id: FnId, key: &str) -> Option<Const> {
        if !self.renders_alone(id) {
            return None;
        }
        self.prop_constancy().constant(id, key)
    }

    /// Whether some render site of the component `id` passes the same binding at `a` and `b`
    /// (research C1, [`PropConstancy::aliased`]). Built only for a component this module renders
    /// alone.
    pub fn props_aliased(&self, id: FnId, a: &str, b: &str) -> Aliasing {
        if !self.renders_alone(id) {
            return Aliasing::Unknown(Unproven::Sites);
        }
        self.prop_constancy().aliased(id, a, b)
    }

    /// Whether `props.key` of the component `id` reads the same value, the same object, at every
    /// read until a reactive write, at every render site ([`PropConstancy::stable`]): passed
    /// plain, a constant that builds no object, or a bare read of a signal holding a value
    /// ([`CheckCx::reads_value_signal`]). Built only for a component this module renders alone.
    pub fn prop_stable(&self, id: FnId, key: &str) -> bool {
        self.renders_alone(id) && self.prop_constancy().stable(id, key)
    }

    /// Whether `expression` is a bare call of a signal's accessor holding a value (`count()`,
    /// `Origins::value_signal`): what it returns only the signal's setter changes.
    fn reads_value_signal(&self, expression: &oxc_ast::ast::Expression<'_>) -> bool {
        use oxc_ast::ast::Expression;
        let Expression::CallExpression(call) = expression.without_parentheses() else {
            return false;
        };
        let Expression::Identifier(callee) = call.callee.without_parentheses() else {
            return false;
        };
        call.arguments.is_empty()
            && callee
                .reference_id
                .get()
                .and_then(|reference| self.facts.scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| self.origins().value_signal(symbol))
    }

    /// Whether every render site of the component `id` is a tag passing, along `path`, object
    /// literals of data properties down to a stable value, a fixed one when the reader reads
    /// it after the render too (`late`, [`PropConstancy::literal`]). Built only for a
    /// component this module renders alone.
    pub fn props_literal_path(&self, id: FnId, path: &[&str], late: bool) -> bool {
        self.renders_alone(id) && self.prop_constancy().literal(id, path, late)
    }

    /// Whether every render site of `id` is a tag of this module, from the call graph alone
    /// ([`PropConstancy::qualifies`]): the cheap test before the walk, kept by function.
    pub fn renders_alone(&self, id: FnId) -> bool {
        if let Some(&alone) = self.shared.props.alone.borrow().get(&id) {
            return alone;
        }
        let alone = PropConstancy::qualifies(self.calls(), id);
        self.shared.props.alone.borrow_mut().insert(id, alone);
        alone
    }

    /// Whether the member `key` of `object`, one of `component`'s props objects (`captures`':
    /// the parameter, an alias, `merge`/`omit` of it), never changes
    /// ([`Captures::props_constant`] over [`CheckCx::prop_constant`]). `false` when the
    /// component is not one of the call graph's functions.
    pub fn props_member_constant(
        &self,
        component: ComponentFn<'_, '_>,
        captures: &Captures,
        object: SymbolId,
        key: &str,
    ) -> bool {
        let Some(id) = self.calls().function(component.node_id()) else {
            return false;
        };
        self.renders_alone(id)
            && self.props_unwritten(component, id, captures)
            && captures.props_constant(object, key, &mut |key| {
                self.prop_constant(id, key).is_constant()
            })
    }

    /// Whether `component`'s own code (`id` in the call graph) writes no member of any of its
    /// props objects (`captures`': the parameter, its aliases, `merge`/`omit` of it; any key,
    /// any depth) and does not read its `arguments` (a `function`'s, which arrows inside it
    /// share): a prop passed plain then keeps the value the tag passed. Kept by function; linear
    /// in the props objects' uses.
    pub fn props_unwritten(
        &self,
        component: ComponentFn<'_, '_>,
        id: FnId,
        captures: &Captures,
    ) -> bool {
        if let Some(&unwritten) = self.shared.props.unwritten.borrow().get(&id) {
            return unwritten;
        }
        let objects: Vec<SymbolId> = captures
            .props()
            .iter()
            .map(|object| object.symbol)
            .collect();
        let function = matches!(component, ComponentFn::Function(_));
        let parameter =
            component
                .params()
                .items
                .first()
                .and_then(|parameter| match &parameter.pattern {
                    oxc_ast::ast::BindingPattern::BindingIdentifier(binding) => {
                        binding.symbol_id.get()
                    }
                    _ => None,
                });
        let unwritten =
            self.objects_unwritten(&objects, function, component.scope(), (id, parameter));
        self.shared
            .props
            .unwritten
            .borrow_mut()
            .insert(id, unwritten);
        unwritten
    }

    /// [`CheckCx::props_unwritten`]'s test, over the props objects `objects` of a function
    /// whose scope is `scope` (`function`: a non-arrow `function`, which has its own
    /// `arguments`): no member written, none handed on but to another of `objects`, and no
    /// `arguments` read. A method called on the parameter (`parameter`: the component `id`'s
    /// props parameter, `props.f()`) hands it on as `this` unless every render site passes at
    /// that key an inert value ([`PropConstancy::inert_method`]: an arrow function or a
    /// function literal of no parameter returning a constant, naming no `this`, nothing); on
    /// any other props object, it does. Linear in the objects' uses.
    fn objects_unwritten(
        &self,
        objects: &[SymbolId],
        function: bool,
        scope: Option<ScopeId>,
        (id, parameter): (FnId, Option<SymbolId>),
    ) -> bool {
        let calls = self.calls();
        let written = objects.iter().any(|&object| {
            calls.uses(object).iter().any(|(_, used)| {
                solid_kernel::work::tick();
                matches!(used.kind, UseKind::Member { write: true })
            })
        });
        // Handed on: an escaping reference, or a declarator taking it that is not one of the
        // props objects (a set of them, built once for the component: a lookup per hand-off).
        let handed = !written && {
            let handed = self.handed_on();
            let symbols: FxHashSet<SymbolId> = objects.iter().copied().collect();
            objects.iter().any(|&object| {
                let receivers = handed.receivers(object);
                handed.escapes(object)
                    || handed.into(object).iter().any(|into| {
                        solid_kernel::work::tick();
                        !symbols.contains(into)
                    })
                    || (!receivers.is_empty()
                        && (Some(object) != parameter
                            || !self.renders_alone(id)
                            || receivers.iter().any(|key| {
                                solid_kernel::work::tick();
                                !self.prop_constancy().inert_method(id, key)
                            })))
            })
        };
        let arguments =
            function && scope.is_none_or(|scope| self.reads_arguments().contains(&scope));
        !written && !handed && !arguments
    }

    /// Whether `props.key`, read on `parameter` itself, never changes: `parameter` is the props
    /// parameter of a rendered component ([`Calls::tracked`](solid_semantic::Calls::tracked)
    /// is `Props`), the component's only props object (nothing takes it in a declarator: no
    /// alias, no `merge`/`omit` of it, [`HandedOn::into`] empty), unwritten
    /// ([`CheckCx::props_unwritten`]'s test over that one object), rendered by this module's
    /// tags alone, and the key constant at every render site ([`CheckCx::prop_constant`]).
    /// For a reader that holds a read of the parameter but not its function (the after-`await`
    /// kind of `solid/reactivity`, asked from a call inside the component). The function is
    /// found from the parameter's scope; the answer is kept by function.
    pub fn parameter_member_constant(&self, parameter: SymbolId, key: &str) -> bool {
        self.parameter_component(parameter)
            .is_some_and(|id| self.prop_constant(id, key).is_constant())
    }

    /// What `props.key`, read on `parameter` itself, reads at every read in every render: the
    /// one primitive every render site passes at `key` ([`CheckCx::prop_value`]), `parameter`
    /// held as for [`CheckCx::parameter_member_constant`] (a rendered component's props
    /// parameter, its only props object, unwritten, rendered by this module's tags alone).
    pub fn parameter_member_value(&self, parameter: SymbolId, key: &str) -> Option<Const> {
        let id = self.parameter_component(parameter)?;
        self.prop_value(id, key)
    }

    /// The component whose props parameter `parameter` is, when the props object is held so
    /// that a read of `parameter.key` returns what the render sites pass: the parameter of a
    /// rendered component ([`Calls::tracked`](solid_semantic::Calls::tracked) is `Props`), the
    /// component's only props object (no alias, no `merge`/`omit` of it: [`HandedOn::into`]
    /// empty), unwritten ([`CheckCx::props_unwritten`]'s test over that one object), rendered
    /// by this module's tags alone. Kept by function.
    fn parameter_component(&self, parameter: SymbolId) -> Option<FnId> {
        let calls = self.calls();
        if calls.tracked(parameter) != Some(Tracked::Props) {
            return None;
        }
        let scoping = &self.facts.scoping;
        let scope = scoping.symbol_scope_id(parameter);
        let flags = scoping.scope_flags(scope);
        if !flags.is_function() {
            return None;
        }
        let id = calls.function(scoping.get_node_id(scope))?;
        if !self.renders_alone(id) {
            return None;
        }
        let cached = self.shared.props.parameter.borrow().get(&id).copied();
        let unwritten = cached.unwrap_or_else(|| {
            let unwritten = self.handed_on().into(parameter).is_empty()
                && self.objects_unwritten(
                    &[parameter],
                    !flags.is_arrow(),
                    Some(scope),
                    (id, Some(parameter)),
                );
            self.shared
                .props
                .parameter
                .borrow_mut()
                .insert(id, unwritten);
            unwritten
        });
        unwritten.then_some(id)
    }

    /// Where each binding of the module may be handed on ([`HandedOn`]), one walk on first use.
    fn handed_on(&self) -> &HandedOn {
        self.shared
            .props
            .handed
            .get_or_init(|| HandedOn::find(&self.module.program, &self.facts.scoping))
    }

    /// The scopes of the `function`s whose code reads their `arguments`: each reference to
    /// `arguments` no binding resolves belongs to the nearest enclosing `function` (arrows have
    /// none of their own: [`solid_semantic::origins::reads_arguments`]' rule). Once per module,
    /// each scope climbed once (the owner found from a scope is kept for every scope below it on
    /// the way); then a lookup per function. Shared by the rules that ask it per function
    /// (`no-destructure`'s fixes, `prefer-for`'s callbacks).
    pub(crate) fn reads_arguments(&self) -> &FxHashSet<ScopeId> {
        self.shared.props.arguments.get_or_init(|| {
            let scoping = &self.facts.scoping;
            let mut found = FxHashSet::default();
            let Some(references) = scoping.root_unresolved_references().get("arguments") else {
                return found;
            };
            // Each scope climbed: the `function` owning its `arguments` (`None`: the module's).
            let mut owners: FxHashMap<ScopeId, Option<ScopeId>> = FxHashMap::default();
            let mut path: Vec<ScopeId> = Vec::new();
            for &reference in references {
                let mut scope = Some(scoping.get_reference(reference).scope_id());
                let owner = loop {
                    solid_kernel::work::tick();
                    let Some(current) = scope else { break None };
                    if let Some(&owner) = owners.get(&current) {
                        break owner;
                    }
                    let flags = scoping.scope_flags(current);
                    if flags.is_function() && !flags.is_arrow() {
                        break Some(current);
                    }
                    path.push(current);
                    scope = scoping.scope_parent_id(current);
                };
                for climbed in path.drain(..) {
                    owners.insert(climbed, owner);
                }
                found.extend(owner);
            }
            found
        })
    }

    /// Whether nothing `snapshot` (one of `captures`', `component`'s) holds can change: every
    /// read its initializer makes is a member of a props object ([`Snapshot::props`]: no
    /// signal, memo, store or candidate read, no read declined), and every one of them never
    /// changes ([`CheckCx::props_member_constant`]). Asked by a rule about to report the
    /// snapshot on the props premise, never before.
    pub fn snapshot_constant(
        &self,
        component: ComponentFn<'_, '_>,
        captures: &Captures,
        snapshot: &Snapshot,
    ) -> bool {
        let Some(reads) = &snapshot.props else {
            return false;
        };
        if reads.is_empty() || !snapshot.pending.is_empty() || !snapshot.candidates.is_empty() {
            return false;
        }
        reads
            .iter()
            .all(|(object, key)| self.props_member_constant(component, captures, *object, key))
    }
}
