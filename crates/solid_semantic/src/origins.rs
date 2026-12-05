//! Value origins: what a binding is known to hold from its declaration and Solid's imports, and
//! whether an expression's value is known to be an array. Decided once per module from the
//! declarations, resolved by symbol through the scopes, so the lint rules (`solid_check`), the
//! project host's cross-module rule (`solid_project`) and anything else asking read the same
//! answers instead of matching syntax of their own.
//!
//! Only what the declaration settles is known, and only for a binding that is never written
//! (its value is its initializer's wherever it is read):
//!
//! - [`Holds::Primitive`]: a `const` declared from one of Solid's primitives, imported from
//!   Solid ([`crate::imports::is_solid_module`]): `const [count] = createSignal(0)` an accessor,
//!   `const [state] = createStore({})` a store.
//!   A signal's accessor whose tuple is destructured without its setter and whose initial value
//!   is a literal (`const [mode] = createSignal("dark")`, `createOptimistic`) never changes
//!   ([`Origins::constant_accessor`]): nothing can write it.
//! - [`Holds::Array`]: an array ([`Origins::is_array`]: a literal, `Array.from`, `Object.keys`,
//!   an array method's result on an array, ...), with no type annotation or an array type's.
//! - [`Holds::Function`]: a function or class declared, or a `function`, arrow or class
//!   expression written as the initializer with no type annotation: its type is its own
//!   function or class type, never an alias of one (so never Solid's `Accessor<T>`).
//! - [`Holds::Value`]: a literal, a template, an object, a regular expression, JSX or an
//!   operator's result written as the initializer, with no type annotation: not a function.
//!
//! Separately, [`Origins::constant_array`]: an array whose items never change, an array literal
//! of constants (each element folds to a string or number as the compiler folds a static value,
//! or is `true`, `false` or `null`) or a `const` never written whose initializer is one (through
//! `as const`, `satisfies` and parentheses).
//!
//! And [`Origins::constant`]: a `const` never written whose initializer is an expression
//! whose value never changes after it is first read, static by the JSX classification ([`crate::jsx::is_static_expression`]: no call, no
//! member access, ...) and reading only a global's type (`typeof window`), `undefined`, `NaN`,
//! `Infinity`, Solid's imports (`isServer`) and `const`s never written whose initializer is
//! such an expression (`const flag = true`). A parameter, a `let`, another import or a global's
//! value may hold a snapshot of a reactive read (or is undeclared here), so it is not one.
//!
//! And [`Origins::environment`]: a `const` never written whose initializer is a read of the
//! build's environment, [`environment_read`] (`import.meta.env.VITE_ID`, through type
//! assertions and parentheses): the bundler's value for this build, the same at every read.
//!
//! And [`Origins::literal_object`]: a `const` never written whose initializer is an object or
//! array literal (an ordinary object, never a proxy); [`Origins::built_array`]: the fresh array
//! an expression is when the realm's built-ins make it in place (the shapes
//! [`Origins::is_array`] knows by syntax: a literal, `Array(…)`, `new Array(…)`, `Array.of`,
//! `Array.from`, `Object.keys/values/entries`), with what its items come from.
//!
//! A type assertion (`x as T`, `<T>x`) gives a value the asserted type: it is known only when
//! that type is written as an array type (`T[]`, a tuple, `readonly` either) or `as const` on
//! an array. Anything else (a call's result, a member read, a parameter, an import) is not
//! known here: the module summaries (D8) or the type layer (D12) decide it.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::imports::Imports;
use crate::static_value::{Unbound, static_expression};

/// What a binding declared from one of Solid's primitives holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primitive {
    /// An accessor: a signal's getter (`const [count] = createSignal(0)`, `createOptimistic`,
    /// `createResource`), a memo (`createMemo`, `createDeferred`).
    Accessor,
    /// A store proxy, whose members are reactive (`const [state] = createStore({})`,
    /// `createOptimisticStore`, `createProjection`, `createMutable`).
    Store,
}

/// The primitives and where their result holds the binding: the first element of the tuple they
/// return, or the result itself.
const PRIMITIVES: [(&str, Primitive, bool); 9] = [
    ("createSignal", Primitive::Accessor, true),
    ("createOptimistic", Primitive::Accessor, true),
    ("createResource", Primitive::Accessor, true),
    ("createMemo", Primitive::Accessor, false),
    ("createDeferred", Primitive::Accessor, false),
    ("createStore", Primitive::Store, true),
    ("createOptimisticStore", Primitive::Store, true),
    ("createProjection", Primitive::Store, false),
    ("createMutable", Primitive::Store, false),
];

/// What Solid's primitive `name` binds, and whether it returns a tuple (the binding its first
/// element): `createSignal` an [`Primitive::Accessor`] in a tuple.
pub fn primitive(name: &str) -> Option<(Primitive, bool)> {
    PRIMITIVES
        .iter()
        .find(|(primitive, ..)| *primitive == name)
        .map(|(_, primitive, tuple)| (*primitive, *tuple))
}

/// What a binding is known to hold (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    Primitive(Primitive),
    Array,
    Function,
    Value,
}

/// The module's known bindings, by symbol (see the module documentation).
#[derive(Debug, Default)]
pub struct Origins {
    holds: FxHashMap<SymbolId, Holds>,
    /// The `const`s holding an array literal of constants ([`Origins::constant_array`]).
    constant_arrays: FxHashSet<SymbolId>,
    /// The `const`s whose initializer never changes ([`Origins::constant`]).
    constants: FxHashSet<SymbolId>,
    /// The accessors nothing can write ([`Origins::constant_accessor`]).
    constant_accessors: FxHashSet<SymbolId>,
    /// The accessors of a signal holding a value ([`Origins::value_signal`]).
    value_signals: FxHashSet<SymbolId>,
    /// The `const`s holding a read of the build's environment ([`Origins::environment`]).
    environment: FxHashSet<SymbolId>,
    /// The `const`s holding an object or array literal ([`Origins::literal_object`]).
    literal_objects: FxHashSet<SymbolId>,
}

/// A fresh array the realm's built-ins make where it is written ([`Origins::built_array`]),
/// and what its items come from.
#[derive(Clone, Copy, Debug)]
pub enum BuiltArray<'b, 'a> {
    /// An array literal: its elements (and what its spreads iterate).
    Literal(&'b ArrayExpression<'a>),
    /// `Array(…)`, `new Array(…)` or `Array.of(…)` of the globals: the arguments are the items
    /// (or the length), and nothing of them is read.
    Values(&'b [Argument<'a>]),
    /// `Object.keys(…)` of the globals: the built-in enumerates its first argument's own keys
    /// (reading no value).
    Keys(&'b [Argument<'a>]),
    /// `Array.from(…)`, or `Object.values/entries(…)` of the globals: the built-in reads its
    /// first argument (iterates it, or reads its own values) and calls the rest
    /// (`Array.from`'s map function).
    Read(&'b [Argument<'a>]),
}

/// How a call of the globals makes a fresh array from its arguments ([`maker`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Maker {
    Values,
    Keys,
    Read,
}

/// Whether a binding is known to be one of Solid's accessors, known not to be one, or not known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accessor {
    /// Declared from one of Solid's accessor primitives.
    Yes,
    /// A function or class of its own type, a value that is not a function, or anything
    /// imported from Solid's modules (none of their exports is an accessor).
    No,
    Unknown,
}

impl Origins {
    /// The origins of `program`'s bindings, resolved through `scoping` (built on this tree) and
    /// `imports` ([`Imports::find`]).
    pub fn find(program: &Program<'_>, scoping: &Scoping, imports: &Imports) -> Self {
        let mut collect = Collect {
            scoping,
            imports,
            declared: FxHashMap::default(),
            holds: FxHashMap::default(),
            constant_arrays: FxHashSet::default(),
            constants: FxHashSet::default(),
            constant_accessors: FxHashSet::default(),
            value_signals: FxHashSet::default(),
            environment: FxHashSet::default(),
            literal_objects: FxHashSet::default(),
        };
        collect.visit_program(program);
        let Collect {
            declared,
            mut holds,
            constant_arrays,
            constants,
            constant_accessors,
            value_signals,
            environment,
            literal_objects,
            ..
        } = collect;
        // An array through the bindings its initializer names (a cycle is not one), decided
        // once per symbol: a chain is followed until a binding already decided, and every
        // binding on it takes the chain's answer (`None` while it is being followed).
        let mut arrays: FxHashMap<SymbolId, Option<bool>> =
            FxHashMap::with_capacity_and_hasher(declared.len(), Default::default());
        let mut chain = Vec::new();
        for (&symbol, own) in &declared {
            if holds.contains_key(&symbol) || arrays.contains_key(&symbol) {
                continue;
            }
            let mut origin = own.array;
            arrays.insert(symbol, None);
            chain.push(symbol);
            let array = loop {
                match origin {
                    ArrayOrigin::Known(array) => break array,
                    ArrayOrigin::Via(next) => {
                        if let Some(known) = holds.get(&next) {
                            break *known == Holds::Array;
                        }
                        match arrays.get(&next) {
                            Some(&Some(decided)) => break decided,
                            Some(None) => break false,
                            None => {}
                        }
                        match declared.get(&next) {
                            Some(declared) => {
                                arrays.insert(next, None);
                                chain.push(next);
                                origin = declared.array;
                            }
                            None => break false,
                        }
                    }
                }
            };
            for symbol in chain.drain(..) {
                arrays.insert(symbol, Some(array));
            }
        }
        for (&symbol, own) in &declared {
            if holds.contains_key(&symbol) {
                continue;
            }
            let array = arrays.get(&symbol).copied().flatten() == Some(true);
            let decided = if array { Some(Holds::Array) } else { own.shape };
            if let Some(decided) = decided {
                holds.insert(symbol, decided);
            }
        }
        Self {
            holds,
            constant_arrays,
            constants,
            constant_accessors,
            value_signals,
            environment,
            literal_objects,
        }
    }

    /// What `symbol` is known to hold.
    pub fn holds(&self, symbol: SymbolId) -> Option<Holds> {
        self.holds.get(&symbol).copied()
    }

    /// The primitive `symbol` was declared from (a `const`, never written).
    pub fn primitive(&self, symbol: SymbolId) -> Option<Primitive> {
        match self.holds(symbol)? {
            Holds::Primitive(primitive) => Some(primitive),
            _ => None,
        }
    }

    /// Whether `symbol` is an accessor nothing can write: a signal's (`createSignal`,
    /// `createOptimistic`) whose tuple is destructured without its setter, initialized with a
    /// literal (a function would make it a derived signal).
    pub fn constant_accessor(&self, symbol: SymbolId) -> bool {
        self.constant_accessors.contains(&symbol)
    }

    /// Whether `symbol` is the accessor of a signal holding a value: `const [count, setCount] =
    /// createSignal(0)`, imported from Solid, never written, its initial value absent or a
    /// literal, a template, an object, an array, JSX or an operator's result (never a function:
    /// `createSignal(fn)` is a derived signal, which may compute anew or be pending). A read
    /// returns what the signal holds, which only its setter changes: the same value, the same
    /// object, at every read until a reactive write.
    pub fn value_signal(&self, symbol: SymbolId) -> bool {
        self.value_signals.contains(&symbol)
    }

    /// Whether `symbol` is one of Solid's accessors (see [`Accessor`]).
    pub fn accessor(&self, symbol: SymbolId, imports: &Imports) -> Accessor {
        match self.holds(symbol) {
            Some(Holds::Primitive(Primitive::Accessor)) => Accessor::Yes,
            Some(Holds::Primitive(Primitive::Store)) => Accessor::Unknown,
            Some(Holds::Array | Holds::Function | Holds::Value) => Accessor::No,
            None if imports.from_solid(symbol) => Accessor::No,
            None => Accessor::Unknown,
        }
    }

    /// Whether `expression` is an array whose items never change (see the module
    /// documentation): an array literal of constants, or a `const` holding one.
    pub fn constant_array(&self, scoping: &Scoping, expression: &Expression<'_>) -> bool {
        match without_types(expression) {
            Expression::ArrayExpression(array) => constant_literal(array),
            Expression::Identifier(identifier) => identifier
                .reference_id
                .get()
                .and_then(|reference| scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| self.constant_arrays.contains(&symbol)),
            _ => false,
        }
    }

    /// Whether `symbol` is a `const` never written whose initializer never changes after it is
    /// first read (see the module documentation): what the evaluation fact's
    /// `Settled::Invariant` reads for a binding the constants do not know as one value
    /// ([`crate::evaluation`]: one they know only as a choice, `Value::OneOf`, is invariant
    /// only when this holds).
    pub fn constant(&self, symbol: SymbolId) -> bool {
        self.constants.contains(&symbol)
    }

    /// Whether `symbol` is a `const` never written whose initializer is a read of the build's
    /// environment ([`environment_read`]: `const id = import.meta.env.VITE_ID`).
    pub fn environment(&self, symbol: SymbolId) -> bool {
        self.environment.contains(&symbol)
    }

    /// Whether `symbol` is a `const` never written whose initializer (through parentheses and
    /// TypeScript's wrappers) is an object or array literal: an ordinary object, never a proxy,
    /// so enumerating its own keys (`Object.keys`) runs no code and subscribes to nothing,
    /// whatever is later written to it. Its values may be getters: a read of them is not
    /// covered.
    pub fn literal_object(&self, symbol: SymbolId) -> bool {
        self.literal_objects.contains(&symbol)
    }

    /// The fresh array `expression` is when the realm's built-ins make it where it is
    /// written (through parentheses and TypeScript's wrappers): an array literal, or a call of
    /// the globals `Array`, `Array.of`, `Array.from`, `Object.keys`, `Object.values`,
    /// `Object.entries` (not optional), or `new Array(…)` ([`BuiltArray`]). The matches
    /// [`Origins::is_array`] knows these by.
    pub fn built_array<'b, 'a>(
        scoping: &Scoping,
        expression: &'b Expression<'a>,
    ) -> Option<BuiltArray<'b, 'a>> {
        match without_types(expression) {
            Expression::ArrayExpression(array) => Some(BuiltArray::Literal(array)),
            Expression::CallExpression(call) if !call.optional => {
                maker(scoping, &call.callee).map(|maker| match maker {
                    Maker::Values => BuiltArray::Values(&call.arguments),
                    Maker::Keys => BuiltArray::Keys(&call.arguments),
                    Maker::Read => BuiltArray::Read(&call.arguments),
                })
            }
            Expression::NewExpression(new) => matches!(&new.callee,
                Expression::Identifier(callee) if global(scoping, callee, "Array"))
            .then_some(BuiltArray::Values(&new.arguments)),
            _ => None,
        }
    }

    /// Whether `expression`'s value is a dense array (every index below its length present)
    /// made where it is written, as its syntax alone proves (through parentheses and
    /// TypeScript's wrappers, which keep the value: no type is trusted, no binding followed):
    ///
    /// - an array literal without a hole (`[a, , b]` has one); a spread is iterated, and each
    ///   value it yields is stored, so it leaves none;
    /// - `Array.from(…)`, `Object.keys/values/entries(…)` of the globals; `Array(…)`,
    ///   `new Array(…)` or `Array.of(…)` with no spread and not one argument (`Array(3)` is three
    ///   holes, and `Array.of(x)` is not told apart from it);
    /// - one of [`Origins::is_array`]'s array methods but `concat` (whose arguments may hold
    ///   holes) called on a dense array: `filter`, `flat`, `flatMap`, `toSorted`, `toReversed`,
    ///   `toSpliced` and `with` leave none, the others keep the receiver's.
    ///
    /// What a rule needs where `.map` (which skips a hole) and a renderer that visits every
    /// index (Solid's `<For>`) must agree. The realm's built-ins are intact.
    pub fn dense_array(scoping: &Scoping, expression: &Expression<'_>) -> bool {
        Self::dense(scoping, expression, None)
    }

    /// [`Origins::dense_array`], with each call of a method chain judged once over every
    /// question that shares `memo` (a walk asking of each link of `a.f().g().h()` in turn
    /// stays linear in the chain).
    pub fn dense_array_memo(
        scoping: &Scoping,
        expression: &Expression<'_>,
        memo: &mut FxHashMap<NodeId, bool>,
    ) -> bool {
        Self::dense(scoping, expression, Some(memo))
    }

    fn dense(
        scoping: &Scoping,
        expression: &Expression<'_>,
        mut memo: Option<&mut FxHashMap<NodeId, bool>>,
    ) -> bool {
        let Some(expression) = without_array_assertions(expression) else {
            return false;
        };
        if let Some(built) = Self::built_array(scoping, expression) {
            return match built {
                BuiltArray::Literal(array) => !array
                    .elements
                    .iter()
                    .any(|element| matches!(element, ArrayExpressionElement::Elision(_))),
                BuiltArray::Values(arguments) => {
                    arguments.len() != 1 && !arguments.iter().any(Argument::is_spread)
                }
                BuiltArray::Keys(_) | BuiltArray::Read(_) => true,
            };
        }
        let Expression::CallExpression(call) = expression else {
            return false;
        };
        if let Some(known) = memo.as_deref().and_then(|memo| memo.get(&call.node_id())) {
            return *known;
        }
        solid_kernel::work::tick();
        let dense = match &call.callee {
            Expression::StaticMemberExpression(member)
                if !call.optional
                    && !member.optional
                    && member.property.name != "concat"
                    && ARRAY_RESULTS.contains(&member.property.name.as_str()) =>
            {
                Self::dense(scoping, &member.object, memo.as_deref_mut())
            }
            _ => false,
        };
        if let Some(memo) = memo {
            memo.insert(call.node_id(), dense);
        }
        dense
    }

    /// Whether `expression`'s value is known to be an array (see the module documentation):
    /// an array literal; `Array.from(…)`, `Array.of(…)`, `Array(n)`, `new Array(n)`,
    /// `Object.keys/values/entries(…)` of the globals; `filter`, `map`, `slice`, `concat`,
    /// `flat`, `flatMap`, `sort`, `reverse`, `toSorted`, `toReversed`, `toSpliced`, `with`,
    /// `fill`, `copyWithin` or `splice` called on an array; a binding known to hold one; an
    /// assertion to an array type or `as const` of an array.
    pub fn is_array(&self, scoping: &Scoping, expression: &Expression<'_>) -> bool {
        match array_origin(scoping, expression) {
            ArrayOrigin::Known(array) => array,
            ArrayOrigin::Via(symbol) => self.holds(symbol) == Some(Holds::Array),
        }
    }
}

/// Whether an expression is an array: known from its syntax, or as the binding it names is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArrayOrigin {
    Known(bool),
    Via(SymbolId),
}

/// What a variable's declaration settles, before the bindings it names are decided.
#[derive(Clone, Copy)]
struct Declared {
    /// Its value is an array ([`ArrayOrigin::Known`] `false` when a type annotation that is no
    /// array type's says otherwise).
    array: ArrayOrigin,
    /// Otherwise: a function or a value of its own type, when it has no type annotation.
    shape: Option<Holds>,
}

struct Collect<'s> {
    scoping: &'s Scoping,
    imports: &'s Imports,
    declared: FxHashMap<SymbolId, Declared>,
    holds: FxHashMap<SymbolId, Holds>,
    constant_arrays: FxHashSet<SymbolId>,
    constants: FxHashSet<SymbolId>,
    constant_accessors: FxHashSet<SymbolId>,
    value_signals: FxHashSet<SymbolId>,
    environment: FxHashSet<SymbolId>,
    literal_objects: FxHashSet<SymbolId>,
}

impl Collect<'_> {
    fn unwritten(&self, symbol: SymbolId) -> bool {
        !self
            .scoping
            .get_resolved_references(symbol)
            .any(|reference| reference.is_write())
    }

    /// Whether `init` calls `createSignal` or `createOptimistic` with a literal: a value its
    /// setter alone could change.
    fn writable_once(&self, init: &Expression<'_>) -> bool {
        let Expression::CallExpression(call) = without_types(init) else {
            return false;
        };
        let Expression::Identifier(callee) = &call.callee else {
            return false;
        };
        let Some(symbol) = callee
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        else {
            return false;
        };
        (self.imports.is_solid(symbol, "createSignal")
            || self.imports.is_solid(symbol, "createOptimistic"))
            && call.arguments.first().is_none_or(|argument| {
                argument.as_expression().is_some_and(|value| {
                    let value = without_types(value);
                    matches!(
                        value,
                        Expression::BooleanLiteral(_) | Expression::NullLiteral(_)
                    ) || static_expression(value, &Unbound).is_some()
                })
            })
    }

    /// Whether `init` calls Solid's `createSignal` with no argument, or with a first argument
    /// that is a value of its own shape ([`shape`]: a literal, a template, an object, an array,
    /// JSX, an operator's result), never a function ([`Origins::value_signal`]).
    fn value_signal_call(&self, init: &Expression<'_>) -> bool {
        let Expression::CallExpression(call) = without_types(init) else {
            return false;
        };
        let Expression::Identifier(callee) = &call.callee else {
            return false;
        };
        let Some(symbol) = callee
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        else {
            return false;
        };
        self.imports.is_solid(symbol, "createSignal")
            && match call.arguments.first() {
                None => true,
                Some(argument) => argument
                    .as_expression()
                    .is_some_and(|value| shape(value) == Some(Holds::Value)),
            }
    }

    /// The Solid primitive `init` calls (through type assertions and parentheses), and whether
    /// it returns a tuple.
    fn primitive_call(&self, init: &Expression<'_>) -> Option<(Primitive, bool)> {
        let Expression::CallExpression(call) = without_types(init) else {
            return None;
        };
        let Expression::Identifier(callee) = &call.callee else {
            return None;
        };
        let symbol = self
            .scoping
            .get_reference(callee.reference_id.get()?)
            .symbol_id()?;
        PRIMITIVES
            .iter()
            .find(|(name, ..)| self.imports.is_solid(symbol, name))
            .map(|(_, primitive, tuple)| (*primitive, *tuple))
    }
}

impl<'a> Visit<'a> for Collect<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        let constant = declaration.kind == VariableDeclarationKind::Const;
        for declarator in &declaration.declarations {
            let Some(init) = &declarator.init else {
                continue;
            };
            if constant && let Some((primitive, tuple)) = self.primitive_call(init) {
                let binding = match (&declarator.id, tuple) {
                    (BindingPattern::ArrayPattern(pattern), true) => match pattern.elements.first()
                    {
                        Some(Some(BindingPattern::BindingIdentifier(first))) => Some(first),
                        _ => None,
                    },
                    (BindingPattern::BindingIdentifier(result), false) => Some(result),
                    _ => None,
                };
                if let Some(symbol) = binding.and_then(|binding| binding.symbol_id.get())
                    && self.unwritten(symbol)
                {
                    self.holds.insert(symbol, Holds::Primitive(primitive));
                    if let BindingPattern::ArrayPattern(pattern) = &declarator.id
                        && pattern.elements.len() == 1
                        && pattern.rest.is_none()
                        && self.writable_once(init)
                    {
                        self.constant_accessors.insert(symbol);
                    }
                    if matches!(declarator.id, BindingPattern::ArrayPattern(_))
                        && self.value_signal_call(init)
                    {
                        self.value_signals.insert(symbol);
                    }
                }
                continue;
            }
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                continue;
            };
            let Some(symbol) = id.symbol_id.get() else {
                continue;
            };
            if !self.unwritten(symbol) {
                continue;
            }
            if constant
                && let Expression::ArrayExpression(array) = without_types(init)
                && constant_literal(array)
            {
                self.constant_arrays.insert(symbol);
            }
            // In source order: a `const` read before its declaration is not known yet.
            if constant && never_changes(self.scoping, self.imports, &self.constants, init) {
                self.constants.insert(symbol);
            }
            if constant && environment_read(without_types(init)) {
                self.environment.insert(symbol);
            }
            if constant
                && matches!(
                    without_types(init),
                    Expression::ObjectExpression(_) | Expression::ArrayExpression(_)
                )
            {
                self.literal_objects.insert(symbol);
            }
            let declared = match &declarator.type_annotation {
                None => Declared {
                    array: array_origin(self.scoping, init),
                    shape: shape(init),
                },
                Some(annotation) if is_array_type(&annotation.type_annotation) => Declared {
                    array: array_origin(self.scoping, init),
                    shape: None,
                },
                Some(_) => Declared {
                    array: ArrayOrigin::Known(false),
                    shape: None,
                },
            };
            self.declared.insert(symbol, declared);
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if function.is_declaration()
            && let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
            && self.unwritten(symbol)
        {
            self.holds.insert(symbol, Holds::Function);
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        if class.is_declaration()
            && let Some(symbol) = class.id.as_ref().and_then(|id| id.symbol_id.get())
            && self.unwritten(symbol)
        {
            self.holds.insert(symbol, Holds::Function);
        }
        walk::walk_class(self, class);
    }
}

/// A function or a value of its own type, when `init` (with no type annotation) is one.
fn shape(init: &Expression<'_>) -> Option<Holds> {
    match without_values(init) {
        Expression::ArrowFunctionExpression(_)
        | Expression::FunctionExpression(_)
        | Expression::ClassExpression(_) => Some(Holds::Function),
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::RegExpLiteral(_)
        | Expression::TemplateLiteral(_)
        | Expression::ObjectExpression(_)
        | Expression::ArrayExpression(_)
        | Expression::JSXElement(_)
        | Expression::JSXFragment(_)
        | Expression::UnaryExpression(_)
        | Expression::BinaryExpression(_)
        | Expression::UpdateExpression(_) => Some(Holds::Value),
        _ => None,
    }
}

/// [`Origins::never_changes`], with the `const`s known so far.
fn never_changes(
    scoping: &Scoping,
    imports: &Imports,
    constants: &FxHashSet<SymbolId>,
    expression: &Expression<'_>,
) -> bool {
    if !crate::jsx::is_static_expression(expression) {
        return false;
    }
    let mut names = ConstantNames {
        scoping,
        imports,
        constants,
        all: true,
    };
    names.visit_expression(expression);
    names.all
}

/// Whether every name an expression reads (outside nested functions, which it does not call)
/// is a global's type, `undefined`/`NaN`/`Infinity`, one of Solid's imports or a known
/// constant.
struct ConstantNames<'s> {
    scoping: &'s Scoping,
    imports: &'s Imports,
    constants: &'s FxHashSet<SymbolId>,
    all: bool,
}

impl ConstantNames<'_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
    }
}

impl<'a> Visit<'a> for ConstantNames<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        // `typeof window`: whether a global exists, not what it holds.
        if unary.operator == UnaryOperator::Typeof
            && let Expression::Identifier(identifier) = &unary.argument
            && self.symbol(identifier).is_none()
        {
            return;
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let constant = match self.symbol(identifier) {
            Some(symbol) => self.imports.from_solid(symbol) || self.constants.contains(&symbol),
            None => matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity"),
        };
        self.all &= constant;
    }
}

/// An array literal of constants: every element folds to a string or number as the compiler
/// folds a static value ([`static_expression`] with no binding: literals, templates and
/// operators of them), or is `true`, `false` or `null`.
fn constant_literal(array: &ArrayExpression<'_>) -> bool {
    array.elements.iter().all(|element| {
        element.as_expression().is_some_and(|element| {
            let element = without_types(element);
            matches!(
                element,
                Expression::BooleanLiteral(_) | Expression::NullLiteral(_)
            ) || static_expression(element, &Unbound).is_some()
        })
    })
}

/// `expression` without what keeps its value and its type: parentheses, `satisfies`, `!`.
fn without_values<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

/// `expression` without every TypeScript wrapper and parentheses (assertions included): what
/// the runtime evaluates.
/// Whether `expression` reads one entry of the build's environment: `import.meta.env.NAME`
/// (a static name; `import.meta` names the module itself, nothing shadows it). A bundler
/// replaces it with this build's value (Vite's `import.meta.env.VITE_*`, `MODE`, `DEV`, `PROD`,
/// `SSR`), so it is the same at every read. Not `import.meta.env` itself (an object code may
/// change), a deeper chain, a computed key, an optional chain, nor `import.meta`'s other
/// members (`url` names the module; `hot` is a live handle).
pub fn environment_read(expression: &Expression<'_>) -> bool {
    let Expression::StaticMemberExpression(entry) = expression else {
        return false;
    };
    if entry.optional {
        return false;
    }
    let Expression::StaticMemberExpression(env) = &entry.object else {
        return false;
    };
    !env.optional && env.property.name == "env" && matches!(env.object, Expression::ImportMeta(_))
}

fn without_types<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

/// `expression` without parentheses, `satisfies` and `!`, and through an assertion only to an
/// array type (or `as const` of an array literal): `None` past any other assertion (`as Bag`,
/// `as any`), whose receiver TypeScript then types as something `For` may not accept.
fn without_array_assertions<'b, 'a>(
    mut expression: &'b Expression<'a>,
) -> Option<&'b Expression<'a>> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner)
                if asserts_array(&inner.type_annotation, &inner.expression) =>
            {
                &inner.expression
            }
            Expression::TSTypeAssertion(inner)
                if asserts_array(&inner.type_annotation, &inner.expression) =>
            {
                &inner.expression
            }
            Expression::TSAsExpression(_) | Expression::TSTypeAssertion(_) => return None,
            _ => return Some(expression),
        };
    }
}

/// A type written as an array: `T[]`, a tuple, or `readonly` one of them.
fn is_array_type(ty: &TSType<'_>) -> bool {
    match ty {
        TSType::TSArrayType(_) | TSType::TSTupleType(_) => true,
        TSType::TSTypeOperatorType(operator) => {
            operator.operator == TSTypeOperatorOperator::Readonly
                && is_array_type(&operator.type_annotation)
        }
        TSType::TSParenthesizedType(inner) => is_array_type(&inner.type_annotation),
        _ => false,
    }
}

/// Whether `identifier` reads the global `name` (nothing in scope binds it).
fn global(scoping: &Scoping, identifier: &IdentifierReference<'_>, name: &str) -> bool {
    identifier.name == name
        && identifier
            .reference_id
            .get()
            .is_some_and(|reference| scoping.get_reference(reference).symbol_id().is_none())
}

/// The array methods whose result is an array.
const ARRAY_RESULTS: [&str; 15] = [
    "filter",
    "map",
    "slice",
    "concat",
    "flat",
    "flatMap",
    "sort",
    "reverse",
    "toSorted",
    "toReversed",
    "toSpliced",
    "with",
    "fill",
    "copyWithin",
    "splice",
];

fn array_origin(scoping: &Scoping, expression: &Expression<'_>) -> ArrayOrigin {
    let known = ArrayOrigin::Known;
    match without_values(expression) {
        Expression::ArrayExpression(_) => known(true),
        Expression::TSAsExpression(assertion) => known(asserts_array(
            &assertion.type_annotation,
            &assertion.expression,
        )),
        Expression::TSTypeAssertion(assertion) => known(asserts_array(
            &assertion.type_annotation,
            &assertion.expression,
        )),
        Expression::CallExpression(call) => array_call(scoping, call),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => array_call(scoping, call),
            _ => known(false),
        },
        Expression::NewExpression(new) => known(
            matches!(&new.callee, Expression::Identifier(callee) if global(scoping, callee, "Array")),
        ),
        Expression::Identifier(identifier) => identifier
            .reference_id
            .get()
            .and_then(|reference| scoping.get_reference(reference).symbol_id())
            .map_or(known(false), ArrayOrigin::Via),
        _ => known(false),
    }
}

/// `value as ty` (or `<ty>value`) is an array: `ty` is written as one, or `as const` of an
/// array literal.
fn asserts_array(ty: &TSType<'_>, value: &Expression<'_>) -> bool {
    if is_const_type(ty) {
        matches!(without_values(value), Expression::ArrayExpression(_))
    } else {
        is_array_type(ty)
    }
}

fn is_const_type(ty: &TSType<'_>) -> bool {
    matches!(ty, TSType::TSTypeReference(reference)
        if matches!(&reference.type_name, TSTypeName::IdentifierReference(name) if name.name == "const"))
}

fn array_call(scoping: &Scoping, call: &CallExpression<'_>) -> ArrayOrigin {
    let known = ArrayOrigin::Known;
    if maker(scoping, &call.callee).is_some() {
        return known(true);
    }
    match &call.callee {
        Expression::StaticMemberExpression(member) => match &member.object {
            Expression::Identifier(object)
                if global(scoping, object, "Array") || global(scoping, object, "Object") =>
            {
                known(false)
            }
            object if ARRAY_RESULTS.contains(&member.property.name.as_str()) => {
                array_origin(scoping, object)
            }
            _ => known(false),
        },
        _ => known(false),
    }
}

/// Whether a call of `callee` makes a fresh array, the global `Array` itself, `Array.of`,
/// `Array.from`, `Object.keys`, `Object.values` or `Object.entries` (nothing in scope binds
/// `Array` or `Object`), and how ([`Maker`]).
fn maker(scoping: &Scoping, callee: &Expression<'_>) -> Option<Maker> {
    match callee {
        Expression::Identifier(callee) => global(scoping, callee, "Array").then_some(Maker::Values),
        Expression::StaticMemberExpression(member) => {
            let method = member.property.name.as_str();
            match &member.object {
                Expression::Identifier(object) if global(scoping, object, "Array") => {
                    match method {
                        "of" => Some(Maker::Values),
                        "from" => Some(Maker::Read),
                        _ => None,
                    }
                }
                Expression::Identifier(object) if global(scoping, object, "Object") => match method
                {
                    "keys" => Some(Maker::Keys),
                    "values" | "entries" => Some(Maker::Read),
                    _ => None,
                },
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether the function whose own scope is `function` reads its `arguments` object: a
/// reference to `arguments` that no binding resolves, in it or in an arrow function inside it
/// (arrows have no `arguments` of their own), not in a nested `function`.
pub fn reads_arguments(scoping: &Scoping, function: ScopeId) -> bool {
    let Some(references) = scoping.root_unresolved_references().get("arguments") else {
        return false;
    };
    references.iter().any(|&reference| {
        let mut scope = scoping.get_reference(reference).scope_id();
        loop {
            // Charged: a caller asking per function pays every reference's climb.
            solid_kernel::work::tick();
            let flags = scoping.scope_flags(scope);
            if flags.is_function() && !flags.is_arrow() {
                return scope == function;
            }
            match scoping.scope_parent_id(scope) {
                Some(parent) => scope = parent,
                None => return false,
            }
        }
    })
}
