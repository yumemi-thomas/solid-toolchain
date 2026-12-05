//! When callbacks run: mapped rows, array methods, by-name callbacks (fact C4, [`Calls::when`]).
//!
//! [`Calls::runs`] answers [`When::Unknown`] for every function passed on: a function literal
//! given to a method, a function child of a component, a binding passed by name. Three of
//! those Solid or the realm run in a way the module shows, and [`Calls::when`] names it; every
//! other function keeps [`Calls::runs`]' answer, and so does every reader that asks
//! [`Calls::runs`] (an opt-in: no reader's answer changes unless it asks [`Calls::when`]).
//!
//! - **Mapped rows and branches** ([`Scheduled::Mapped`]): a function literal written as the
//!   only JSX child of a proven `For`, `Repeat`, `Show` or `Match` (a `Match` its proven
//!   `Switch` holds: [`SolidComponent::trusted`]), where the component calls such a function
//!   ([`SolidComponent::maps`]: `Show` and `Match` only one that declares a parameter); or the
//!   literal given in place as a proven `mapArray`'s second argument (no spread). The element
//!   has no spread attribute and no `children` attribute, and its other children are
//!   whitespace the compiler drops (a line break in it) or empty `{}`: a text child would make
//!   the children an array. Not `async`, not a generator, and no site of the module runs it.
//! - **Array callbacks** ([`When::Now`]): a function literal written in place as the
//!   callback of a built-in array method that calls it synchronously, zero or more times,
//!   before it returns (`every`, `filter`, `find`, `findIndex`, `findLast`, `findLastIndex`,
//!   `flatMap`, `forEach`, `map`, `reduce`, `reduceRight`, `some`, `sort`, `toSorted`: argument
//!   0), or as `Array.from`'s map function (argument 1, `Array` the unshadowed global). The
//!   call is a plain one (no `?.`, no spread argument), written in the holder's own code
//!   outside any JSX (the compiler defers JSX expressions into getters and effects), and the
//!   receiver is an array the realm made **by provenance**, never by a type (an `Array`
//!   subclass may override `map` and call the callback whenever it likes; an assertion `as T[]`
//!   proves nothing about the value):
//!   - an array built in place ([`Origins::dense_array`]: a literal, `Array.from(…)`,
//!     `Object.keys/values/entries(…)`, `Array.of(…)`, or a built-in array method's result on
//!     such an array: species is `Array` for an array no code could touch);
//!   - or a `const` initialized with one ([`Origins::dense_array`] of its initializer, no
//!     binding followed), whose every use the module shows ([`Calls::uses`]) is this call's
//!     receiver, a member read or a member chain passed on, or `typeof`: nothing can define an
//!     own `map` (or `constructor`) on it, change its prototype, or receive the array itself (a
//!     second method call may return it: `sort`, `reverse`, `fill` and `copyWithin` return
//!     their receiver, so one method call at most), and it is not exported.
//!
//!   Not `async`, not a generator (its body after an `await` runs later), and no site of the
//!   module runs it. Every run is while the holder runs: the method runs it before it returns.
//! - **By-name callbacks** ([`When::Scheduled`] with the role a literal written in place
//!   gets): a `const` initialized with a function literal, used nowhere but as the first
//!   argument of a proven `onCleanup` ([`Scheduled::Cleanup`]), an unshadowed global timer
//!   ([`Scheduled::Timer`]), `queueMicrotask` ([`Scheduled::Microtask`]) or a global observer's
//!   constructor ([`Scheduled::Observer`]), registered in the code of the function the `const`
//!   is declared in (its holder). One use: not exported, not called, not aliased, not passed
//!   anywhere else.
//!
//! The receiver rests on the realm's built-ins being intact (the call facts' core premise:
//! `Array.prototype.map` and its siblings, `Array`, `Object.keys`). An opaque module answers
//! [`Calls::runs`]' answer for every function.
//!
//! Recorded by the walk (each candidate a push, the `const` initializers asked
//! [`Origins::dense_array`] once each), decided on the first question behind a `OnceLock`:
//! linear in the candidates and the uses of their receivers' bindings, which each receiver
//! reads once. Held to the development build by `solid_equiv/tests/pure_writes.rs`.

use oxc_ast::ast::*;
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use super::{
    Calls, Escape, FnId, FunctionKind, Mapper, Scheduled, SolidComponent, Unrun, UseKind, Walk,
    When, literal_node, strip, unparenthesized,
};
use crate::origins::Origins;

/// The built-in array methods that call their first argument synchronously, zero or more
/// times, before they return.
const METHODS: [&str; 14] = [
    "every",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flatMap",
    "forEach",
    "map",
    "reduce",
    "reduceRight",
    "some",
    "sort",
    "toSorted",
];

/// What an array callback's receiver is ([`Calls::when`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Receiver {
    /// An array built in place ([`Origins::dense_array`]), or the global `Array` of
    /// `Array.from`.
    Built,
    /// A binding: an array when it is a `const` built in place whose uses leave it alone.
    Binding(SymbolId),
}

/// What the walk records for [`Calls::when`].
#[derive(Debug, Default)]
pub(super) struct Recorded {
    /// The function children of mapping components, by node ([`Walk::record_mapped`]).
    pub mapped: Vec<(NodeId, SolidComponent)>,
    /// The array callbacks written in place, by node ([`Walk::record_array_callback`]).
    pub array: Vec<(NodeId, Receiver)>,
    /// The `const`s initialized with an array built in place.
    pub built: rustc_hash::FxHashSet<SymbolId>,
    /// [`Origins::dense_array_memo`]'s answers for the calls of the method chains asked of:
    /// each link of a chain is judged once, however many of its calls take a callback.
    pub dense: FxHashMap<NodeId, bool>,
}

/// The candidates [`Calls::when`] decides on its first question.
#[derive(Debug, Default)]
pub(super) struct Candidates {
    pub mapped: Vec<(FnId, SolidComponent)>,
    pub array: Vec<(FnId, Receiver)>,
    pub built: rustc_hash::FxHashSet<SymbolId>,
    /// A use of a `const` holding a function as the first argument of a callback-taking host
    /// function or a proven `onCleanup`: the function, the binding as written, the role, and
    /// the function whose code holds the use.
    pub by_name: Vec<(FnId, SymbolId, Scheduled, FnId)>,
}

impl Walk<'_> {
    /// A function literal written as the only JSX child of a mapping component
    /// ([`SolidComponent::maps`]), `proven` (the host resolves its import), `held` (directly
    /// among a trusted `Switch`'s children) for a `Match`.
    pub(super) fn record_mapped(
        &mut self,
        element: &JSXElement<'_>,
        proven: Option<SolidComponent>,
        held: bool,
    ) {
        let Some(component) = proven else {
            return;
        };
        let Some(mapper) = component.maps() else {
            return;
        };
        if component == SolidComponent::Match && !held {
            return;
        }
        let attributes_plain = element.opening_element.attributes.iter().all(|attribute| {
            matches!(attribute, JSXAttributeItem::Attribute(attribute)
                if !matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "children"))
        });
        if !attributes_plain {
            return;
        }
        let mut only = None;
        for child in &element.children {
            match child {
                JSXChild::Text(text) => {
                    if !text.value.trim().is_empty() || !text.value.contains('\n') {
                        return;
                    }
                }
                JSXChild::ExpressionContainer(container) => match &container.expression {
                    JSXExpression::EmptyExpression(_) => {}
                    expression => {
                        let Some(expression) = expression.as_expression() else {
                            return;
                        };
                        if only.is_some() {
                            return;
                        }
                        only = Some(expression);
                    }
                },
                _ => return,
            }
        }
        let Some(expression) = only else {
            return;
        };
        let parameter = match unparenthesized(expression) {
            Expression::ArrowFunctionExpression(arrow) => &arrow.params,
            Expression::FunctionExpression(function) => &function.params,
            _ => return,
        };
        // `Function.prototype.length`: the parameters before the first default or rest.
        let counted = parameter
            .items
            .first()
            .is_some_and(|item| item.initializer.is_none());
        if mapper == Mapper::WithParameter && !counted {
            return;
        }
        if let Some(node) = literal_node(expression) {
            self.c4.mapped.push((node, component));
        }
    }

    /// A function literal written in place as a built-in array method's callback (see the
    /// module documentation), in the function's own code outside any JSX.
    pub(super) fn record_array_callback(&mut self, call: &CallExpression<'_>) {
        if call.optional || self.flow.jsx > 0 || self.flow.props > 0 {
            return;
        }
        let Expression::StaticMemberExpression(member) = strip(&call.callee) else {
            return;
        };
        if member.optional || call.arguments.iter().any(Argument::is_spread) {
            return;
        }
        let name = member.property.name.as_str();
        let (receiver, index) = if METHODS.contains(&name) {
            let receiver =
                if Origins::dense_array_memo(self.scoping, &member.object, &mut self.c4.dense) {
                    Receiver::Built
                } else if let Expression::Identifier(identifier) = strip(&member.object)
                    && let Some(symbol) = identifier
                        .reference_id
                        .get()
                        .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                {
                    Receiver::Binding(symbol)
                } else {
                    return;
                };
            (receiver, 0)
        } else if name == "from"
            && let Expression::Identifier(object) = &member.object
            && object.name == "Array"
            && object.reference_id.get().is_some_and(|reference| {
                self.scoping.get_reference(reference).symbol_id().is_none()
            })
        {
            (Receiver::Built, 1)
        } else {
            return;
        };
        if let Some(node) = call
            .arguments
            .get(index)
            .and_then(Argument::as_expression)
            .and_then(literal_node)
        {
            self.c4.array.push((node, receiver));
        }
    }

    /// A `const` initialized with an array built in place ([`Origins::dense_array`]).
    pub(super) fn record_built_array(&mut self, symbol: SymbolId, init: &Expression<'_>) {
        if matches!(
            strip(init),
            Expression::ArrayExpression(_)
                | Expression::CallExpression(_)
                | Expression::NewExpression(_)
        ) && Origins::dense_array_memo(self.scoping, init, &mut self.c4.dense)
        {
            self.c4.built.insert(symbol);
        }
    }
}

impl Calls {
    /// When `id` runs, relative to the function it is written in, with fact C4's answers for
    /// callbacks (see `callbacks`' documentation): [`Scheduled::Mapped`] for a mapped row or
    /// branch, [`When::Now`] for an array method's callback on an array the realm made, a
    /// literal's role for a `const` function passed by name to `onCleanup`, a timer,
    /// `queueMicrotask` or an observer and used nowhere else. Every other function: its
    /// [`Calls::runs`] answer. A [`When::Now`] function with no site ([`Calls::sites`]) is an
    /// array callback. Decided for every candidate on the first question (a `OnceLock`), then
    /// constant time; independent of the order of questions.
    pub fn when(&self, id: FnId) -> When {
        let base = self.runs[id.index()].when;
        if self.opaque {
            return base;
        }
        self.refined
            .get_or_init(|| self.refine())
            .get(&id)
            .copied()
            .unwrap_or(base)
    }

    fn refine(&self) -> FxHashMap<FnId, When> {
        let mut refined = FxHashMap::default();
        let candidates = &self.candidates;
        // Passed on in place (a JSX child, an argument) and run by nothing else of the module.
        let free = |id: FnId, escape: Escape| {
            let function = &self.functions[id.index()];
            function.kind == FunctionKind::Function
                && !function.deferred
                && self.sites(id).is_empty()
                && self.runs[id.index()].when == When::Unknown(Unrun::Escapes(escape))
        };
        for &(id, component) in &candidates.mapped {
            solid_kernel::work::tick();
            if free(id, Escape::Other) || free(id, Escape::Passed) {
                refined.insert(id, When::Scheduled(Scheduled::Mapped(component)));
            }
        }
        // Each binding's uses read once, however many callbacks it receives.
        let mut clean: FxHashMap<SymbolId, bool> = FxHashMap::default();
        for &(id, receiver) in &candidates.array {
            solid_kernel::work::tick();
            let array = match receiver {
                Receiver::Built => true,
                Receiver::Binding(symbol) => *clean
                    .entry(symbol)
                    .or_insert_with(|| self.untouched_array(symbol)),
            };
            if array && free(id, Escape::Passed) {
                refined.insert(id, When::Now);
            }
        }
        for &(id, symbol, role, from) in &candidates.by_name {
            solid_kernel::work::tick();
            let function = &self.functions[id.index()];
            if function.kind == FunctionKind::Function
                && !function.hoisted
                && function.parent == Some(from)
                && self.sites(id).is_empty()
                && self.runs[id.index()].when == When::Unknown(Unrun::Escapes(Escape::Passed))
                && self.bindings.get(&symbol) == Some(&id)
                && self.uses(symbol).len() == 1
            {
                refined.insert(id, When::Scheduled(role));
            }
        }
        refined
    }

    /// Whether `symbol` is a `const` holding an array built in place that no code may have
    /// touched: every use is one method call (the callback's), a member read, a member chain
    /// passed on or `typeof` (see the module documentation).
    fn untouched_array(&self, symbol: SymbolId) -> bool {
        if !self.candidates.built.contains(&symbol) {
            return false;
        }
        let mut methods = 0;
        self.uses(symbol).iter().all(|(_, used)| {
            solid_kernel::work::tick();
            match used.kind {
                UseKind::MethodCall => {
                    methods += 1;
                    methods == 1
                }
                UseKind::Member { write } => !write,
                UseKind::MemberEscape | UseKind::Typeof => true,
                _ => false,
            }
        })
    }
}
