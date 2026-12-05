//! Who calls what in a module, which calls are Solid's own primitives, and which functions are
//! rendered as components (FACTS.md facts G, P and U). One walk of the tree, then one pass over
//! what it recorded: linear in the module (in nesting depth, nested class bodies, member-chain
//! length and repeated declarations too), plus a sort of the functions by position for [`Calls::enclosing`] and a
//! binary search per alias of a `var` or per read of a binding from a nested function (its
//! readiness). Computed on demand (no `Needs`
//! flag: the JSX transform does not read it; `solid_check`'s `CheckCx::calls` builds it for the
//! first rule that asks).
//!
//! # The confident core
//!
//! Every answer is sound in the conservative direction, and the confident answers ("proven",
//! [`Reach::Yes`], [`Reach::No`], [`Rendered::Written`], [`Rendered::No`], closed) are kept to a
//! small core that is easy to prove. Everything outside it is unknown ([`Reach::Unknown`],
//! [`Rendered::Unknown`], a candidate primitive, a binding that is not closed). A rule that
//! needs "yes" or "no" is silent on unknown.
//!
//! - **The module is an ES module** with no `eval` call (whatever binds the name) and no `with`
//!   statement. A classic script, strict or not, shares its top-level bindings with every other
//!   script of the realm, and `eval` and `with` let code reach any binding by name: such a module
//!   is **opaque** ([`Calls::opaque`]), and nothing in it is confident: every function escapes,
//!   every region answer is unknown (the contexts aside), nothing is closed, proven or rendered.
//! - **Primitive identity** ([`PrimitiveCall::proven`]): the callee is the import binding itself
//!   (`createSignal(…)`, never through another binding: an ES import is never reassigned), or a
//!   member of a namespace import written directly (`S.createSignal(…)`), of `solid-js`,
//!   `@solidjs/signals` or `@solidjs/web`, and the host attests those resolve to Solid 2.0.4
//!   ([`Host::resolves`]): no bundler alias touches any Solid specifier ([`Host::aliased`]: a
//!   `find` related by prefix to `solid-js`, `@solidjs/signals`, `@solidjs/web` or any of their
//!   subpaths, `solid-js/internal` included; a `find` starting with `.` or `/`, which may match
//!   the relative imports inside Solid's own packages (`./core/core.js`, `./dev-shared.js`,
//!   `../core/*.js`); or any regex alias). A call through a local alias is
//!   a candidate ([`Calls::primitive`] still names it), which a chain of `const` aliases read
//!   where each holds its value makes [`PrimitiveCall::aliased`]: the callee's identity, for
//!   the rules that read only that ([`PrimitiveCall::identified`]), never a proof for the facts
//!   below.
//! - **Callback roles** ([`Role`]): a function literal written as the argument itself
//!   (parentheses aside: no variable, no wrapper, no conditional), at a position whose runtime
//!   behaviour was verified against the Solid 2.0.4 sources (`@solidjs/signals`' `dev-shared.js`
//!   and `prod/`, `solid-js`' `server.js`), of a proven call with no spread argument:
//!   - `createMemo(fn)`, `createEffect(fn, …)`, `createRenderEffect(fn, …)`: [`Role::Compute`];
//!   - `createEffect(…, fn)`: [`Role::Effect`]; `createRenderEffect(…, fn)`:
//!     [`Role::RenderEffect`];
//!   - these three roles name the position only: the function also escapes
//!     ([`Escape::Exposed`], [`Role::exposed`]). Every computed node hands its compute function
//!     to an external source's bridge (`setupComputedNode` → `factory(self._fn, …)`, once
//!     `enableExternalSource` ran anywhere), and an effect's effect half is a field of the node
//!     `getOwner()` returns inside its compute: user code can run either anywhere;
//!   - `createRoot(fn)`: [`Role::Root`], run now or not at all (development's `createOwner` may
//!     throw first);
//!   - `runWithOwner(owner, fn)`: [`Role::WithOwner`], run now; with the literal `null` as owner
//!     nothing is read before (any other owner's flags are, which a Proxy may trap);
//!   - a setter's only argument, `set(fn)`: [`Role::Setter`], run now or not at all
//!     (development rejects a write in an owned scope first), when `set` is the second element
//!     of `const [a, set] = createSignal(v)` (`v` provably not a function: a derived signal's
//!     setter is a no-op on the server) or `const [a, set] = createStore(…)`, the standard shape
//!     (`[a, set]`, `[, set]`; no default, rest, nesting or other hole; the call through
//!     parentheses and type assertions, which do not run), never reassigned, and
//!     called directly by that name.
//!
//!   Every other primitive or position has no role, and its function escapes: `untrack` (an
//!   external source's bridge, registered anywhere, receives the function), `latest` and
//!   `isPending` (tracked, and they may refuse to run it), `onCleanup` (returns it), `onSettled`,
//!   `createTrackedEffect`, `mapArray`, `createProjection`, `createDeferred`, the optimistic
//!   primitives, `flush`, `action`, `createComponent`, `<Dynamic component>`.
//! - **Region `Yes`** ([`Calls::region`]): the contexts themselves (not a generator or an
//!   `async` function, nor a function written inside a derived class's constructor at any
//!   depth, [`FnInfo::derived`]: `this` or `super` read there before `super()` throws on the
//!   uninitialized `this` binding, a TDZ error), and a function literal with [`Role::WithOwner`], a `null` owner
//!   and no further argument (`runWithOwner(null, fn)` exactly) whose call runs whenever the function holding it runs up to it, from a function that is `Yes`:
//!   - not inside an `if` (any part but its test), a `switch` (its discriminant included), a loop, a labelled
//!     statement, a `try` block, a `catch`, the right operand of `&&`, `||`, `??` or a logical
//!     assignment, a conditional's branches, an optional chain, a parameter default or JSX
//!     (which the compiler defers); a `finally`, the code after a `try` statement, a logical
//!     operator's left operand and a conditional's test are evaluated whenever reached, and
//!     may hold it;
//!   - not after any loop, labelled statement, `return`, `throw`, `break` or `continue` earlier
//!     in its function;
//!   - not after a direct read, written in its function's own code (or in a class it defines:
//!     its `extends`, computed keys and static initializers run where it is defined), that may
//!     throw a TDZ error (round 7): a `let`, `const` or `using` binding not provably initialized
//!     there (declared later; declared in a `switch`, a branch or a loop; declared outside a
//!     function declaration or a function expression created before the declarator ran), any
//!     class, enum or namespace binding, any import but a proven Solid one (an import cycle may
//!     leave it uninitialized), a parameter or catch binding read before the end of the
//!     parameter that declares it (from an earlier or its own parameter's initializer, or a
//!     closure created there: round 10); `this` and `super` before `super()` are excluded
//!     with the whole derived constructor (above);
//!   - "after" in evaluation order, not source order (round 10): a site inside a destructuring
//!     pattern (a declarator's or an assignment's, nested ones included) comes after the whole
//!     declarator or assignment, whose right-hand side is evaluated first; a site in a class
//!     body with a computed key or a member (or member parameter) decorator comes after the
//!     whole class, whose keys and decorators are evaluated before any static initializer
//!     (conservatively: its own keys too), and so does a class body nested in either;
//!   - not after any decorator (on a class, a member, an accessor or a parameter) of a class
//!     its function defines (round 9): it runs where the class is defined, and TypeScript's
//!     `emitDecoratorMetadata` emits value reads of type annotations there (`design:type`,
//!     `design:paramtypes`, `design:returntype`) that may throw a TDZ error;
//!   - the literal's parameters are plain identifiers without defaults (binding them cannot
//!     throw), and it is no generator or `async` function.
//!
//!   No other site gives `Yes`: not a direct call, an IIFE, a tagged template, `new`, a setter
//!   or `createRoot`. Other abrupt completions before the site are inside the premise "runs up
//!   to it": an exception raised by a call, a TDZ error thrown inside the callee included (an
//!   IIFE `(() => late)()`, or a function a static initializer calls: `static x = (() =>
//!   late)()`), and a context's own parameter binding. The TDZ blockers above are the direct
//!   reads in the function's own code (and the class bodies it defines) and the decorators;
//!   a read inside a called function's body is the call's exception.
//! - **Region `No`**: every way the function can run is a site of this module (it does not
//!   escape: a declaration used only through its binding, or an expression whose position is a
//!   site or a plain binding; a returned, stored or conditionally chosen expression escapes
//!   whatever its own name), and no site that runs it is reached; pulled and later sites
//!   ([`Timing`]) never prove `No`. A function used with `new` escapes ([`Escape::Constructed`]:
//!   the instance's `constructor`, or a `new.target` its body captures, hands it back), as does
//!   every class, method and generator or `async` function ([`Escape::Deferred`]: its body runs
//!   when its iterator or promise resumes, wherever that is).
//! - **Rendered `Written`**: a tag (`<Row />`, an ASCII capital, `_` or `$` first, as Solid's
//!   compiler requires) naming the function's own binding (a function declaration or a
//!   `const`, never reassigned; not a `let`, a `var` or an alias: those escape), when the host attests Solid's JSX transform ([`Host::solid_jsx`]:
//!   no `@jsx…` pragma in the file but `@jsxImportSource @solidjs/web`, no alias of
//!   `@solidjs/web`). Syntactic: it does not prove
//!   the tag's code runs. **Rendered `No`**: the function does not escape and has a site.
//! - **Closed data** ([`Calls::data`], FACTS2 D): is a member read of this binding a plain
//!   data read, where no getter can run and no reactive value can be behind it?
//!   [`Data::Closed`] for a `const` (plain, never exported) initialized with a data literal
//!   written in place: an object or array literal through parentheses, `as`, `as const`,
//!   `satisfies`, `<T>` and `!`, optionally inside `Object.freeze` of the unshadowed global
//!   `Object`, whose values are primitive literals, templates without substitutions, the global
//!   `undefined`, functions and methods (reading `o.on` never runs them), or data literals
//!   again; static keys only (identifier, string or number), none `__proto__`, `toString` or
//!   `valueOf` (a conversion of the object would run them). Every use is a member read in a
//!   position that passes nothing on ([`UseKind::Member`]); a chain passed on or whose method
//!   is called ([`UseKind::MemberEscape`], [`UseKind::MethodCall`]) deeper than any object the
//!   literal holds, in a literal that holds no function at any level (it hands out a
//!   primitive, never an object that could be given a getter: sol3's `const alias = o.child`
//!   is declined, and so is every chain passed on from a literal with a function or a method,
//!   `const alias = o.f` or `o.f.prototype`: a function is an object whoever receives it can
//!   define a getter on, frozen container or not); or, per key (#65 item 1), a chain whose
//!   static keys (identifiers, strings, whole numbers up to 2^53, templates without
//!   substitutions; at most eight, no optional link; a literal's object or function under any
//!   other numeric key leaves the index unable to answer), followed through the literal,
//!   leave its own objects and
//!   functions before the chain ends (a primitive, a member of one, a key the literal does not
//!   hold): `f(o.label)` beside `inner: {}` or `f() {}` hands out a primitive (`KeyIndex`,
//!   built in the literal's own pass; only for a use after the declaration, else the depth
//!   rule); `typeof o`; or a member
//!   write at a static key other than `__proto__` whose value is always a primitive (a
//!   literal, a template, a unary, binary or update operation; a compound arithmetic, bitwise
//!   or shift assignment; `++`, `--`, `delete`), which changes what a chain reads but never
//!   makes it reactive ([`Closed::written`]). Declined, with the reason ([`Undecided`]): any
//!   other initializer (a getter, a setter, a spread, a computed or shorthand key), an export,
//!   the object passed anywhere (`Object.defineProperty(o, …)` included), a nested object
//!   passed on or written with a value that may be an object. Every use is seen whatever
//!   comes first: a write that may change what a chain reads ([`Undecided::Written`]) wins
//!   over an escape ([`Undecided::Escapes`]), which wins over an export
//!   ([`Undecided::Exported`]), so `Exported` says the module itself neither passes the
//!   binding on nor writes any member of it (an exported binding written with a primitive
//!   is `Written` too).
//!   A second kind, from the import table: a binding imported from a stylesheet
//!   ([`crate::imports::ImportKind::Stylesheet`]) is closed by the bundler's convention
//!   ([`DataOrigin::Stylesheet`]), only when the host knows its bundler ([`Host::bundled`]),
//!   with the same use rule. [`Data::Open`] for a binding that holds a reactive source
//!   ([`Calls::tracked`]: a proven store, a rendered component's props). Nothing a Solid
//!   primitive creates is closed: browser development hands every store and signal value to
//!   `DEV.hooks.onGraph`, which any module may set.
//!
//! The core rests on the realm's built-ins being intact (`Array.prototype[Symbol.iterator]`,
//! which the tuple pattern consults; `Object.prototype`, whose getters a read of a missing
//! property would run): code that replaces them is out of scope.
//!
//! # Plain bindings
//!
//! A binding holds one known value when it has exactly one declaration (overload signatures
//! aside), no write reference, and is a `const`, `let` or `var` declarator, or a function
//! declaration in a function's or the module's own scope (or a function expression's own name).
//! Parameters, catch bindings, block-level function declarations and anything redeclared are
//! never plain. `const g = f` with `g` plain makes `g` an alias of `f`, unless `f` is a `var`
//! that may not hold its value yet where `g`'s initializer reads it (`var g = f; var f = H;`).
//! Aliases are followed to find a function's sites (so that it does not escape); they never
//! prove a primitive (but [`PrimitiveCall::aliased`], through `const` links), a setter or a
//! render site.
//!
//! # Call graph
//!
//! Every function of the module ([`FnId`]: declarations, expressions, arrows, methods; plus the
//! module body and each class body, which run code too) with:
//!
//! - its **sites** ([`Calls::sites`]): where this module runs it, each from the function whose
//!   body holds the site: a direct call of a plain binding that holds it (through aliases), an
//!   IIFE, `new`, a tagged template, a role above, a component tag. Only the `runWithOwner`
//!   sites above are [`Site::certain`] (the literal itself may still be a generator or `async`,
//!   which [`Calls::region`] never answers `Yes` for). A site written in the props or children
//!   of a component element other than Solid's own that reads them under its own owner
//!   ([`SolidComponent::reads`], [`SolidComponent::trusted`]) is
//!   [`Site::props`]: the compiler makes it a getter, which runs wherever that component reads
//!   it (another module's cleanup included), not only where `from` runs.
//! - whether it **escapes** ([`Escape`]): any other use of it. Passed to a function (any, by
//!   name: only a literal written in place has a role), returned, stored in an object, array,
//!   class or member, exported, assigned, given to a JSX attribute or child, read as a member
//!   (`.call`, `.apply`, `.bind` included), a method, getter or setter (which run on a member
//!   access). An escaping function may run anywhere, at any time. Type-only references
//!   (`typeof Row` in a type) are not uses.
//!
//! [`Calls::region`] answers "can this function run inside these contexts" as [`Reach::Yes`],
//! [`Reach::No`] or [`Reach::Unknown`] (above), in two breadth-first passes over the sites (no
//! fixed point). Sites run their function at one of three [`Timing`]s:
//!
//! - **Synchronous** ([`Timing::Sync`]: calls, `createRoot`, `runWithOwner`, a setter): during
//!   the site, and only then. Uncertain ones carry [`Reach::Unknown`] from a reached function.
//! - **Pulled** ([`Timing::Pulled`]: compute functions, a render effect's apply half, component
//!   setup): when created and again whenever something reads it or disposes its owner, which no
//!   call in the module shows.
//! - **Later** ([`Timing::Later`]: an effect's effect half): from Solid's scheduler, which any
//!   code that reaches `flush()` drains, through any route.
//!
//! Functions given to pulled or later sites, or to any site in a foreign component's props
//! ([`Site::props`]), are [`Reach::Unknown`] wherever they are not contexts, and so is
//! everything they run. An `async` function or a generator escapes: never `Yes` (not even as a
//! context), never `No`.
//!
//! # When a function runs (FACTS2 S)
//!
//! [`Calls::runs`]: when each function runs relative to the function it is written in, its
//! holder ([`When`]). [`When::Now`]: only while the holder runs: the module body, or a function
//! whose every site is synchronous (a direct call, an IIFE, `createRoot`, `runWithOwner`, a
//! setter given a function) and written in the holder's own code, or in a function of the
//! holder's whose own sites are all so (one step). A synchronous site inside any other function
//! runs when that function does, which is not the holder's timing (`onCleanup(() => f())` runs
//! `f` at disposal): [`When::Unknown`] with [`Unrun::Caller`]. [`When::Scheduled`] with its role
//! ([`Scheduled`]): a computation's compute function, an effect's or a render effect's effect
//! half, a function given in place to a proven `onCleanup`, to a global timer (`setTimeout`,
//! `setInterval`, `requestAnimationFrame`, `requestIdleCallback`, unshadowed), to
//! `queueMicrotask` (unshadowed), to a global observer's constructor (`new ResizeObserver(fn)`,
//! unshadowed), a native element's event handler (written in place, or a plain binding used
//! only as native elements' event handlers: `onClick={select}`), a function written as a native
//! element's JSX child (inserted with a render effect), a component rendered by a tag. A role is
//! who runs the function, not a promise that it runs after the holder returned: an eager memo
//! and a render effect's both halves run when created; only a timer, a microtask and an
//! observer never run while the code that registered them does. [`When::Unknown`] otherwise,
//! with the reason: it escapes, a foreign
//! component's props run it, a role and another site both run it, or nothing does. And
//! whether code outside the module can run it ([`Runs::outside`]: one breadth-first pass over
//! the sites, from every function that escapes and every function a site in a foreign
//! component's props runs). Computed once, in the walk's linear pass. Held to the development
//! build's order of runs by `solid_equiv/tests/pure_writes.rs`.
//!
//! Which components are foreign comes from one table ([`SolidComponent::reads`]): where each of
//! Solid 2.0.4's built-in components reads each prop ([`ReadIn::Setup`], [`ReadIn::OwnMemo`],
//! [`ReadIn::Eager`], [`ReadIn::Lazy`], [`ReadIn::PassedOn`]), held to the development build by
//! `solid_equiv/tests/pure_writes.rs`. A component is trusted ([`SolidComponent::trusted`])
//! when every prop is read in its own memos or once in its setup (`Show`, `Switch`), or when it
//! is a `Match` held by a component that reads its `Match` children's props in its own memo
//! (`Switch`); a trusted component whose value is a memo's accessor
//! ([`SolidComponent::memo_valued`]) is trusted only where a native element holds that value
//! (merge gate 5, B7).
//!
//! # Component use sites
//!
//! [`Calls::rendered`]: [`Rendered::Written`] and [`Rendered::No`] as above; unused; otherwise
//! [`Rendered::Unknown`] (it escapes: exported, passed on, rendered through an alias,
//! `<Dynamic>` or `createComponent`). An exported function rendered in another module is
//! `Unknown` here: the reverse query over importers' uses is not built (FACTS.md G).
//!
//! [`Calls::function_use`] goes further for the component list (`function_use`'s
//! documentation): a render by `<Dynamic component>`, `createComponent` or a member tag of a
//! followed `const` object, and calls with primitive arguments only.
//!
//! # Bindings
//!
//! [`Calls::uses`] lists every value use of any binding, classified ([`UseKind`]). A member
//! chain is classified once, by where its value ends: only read ([`UseKind::Member`]), or passed
//! on ([`UseKind::MemberEscape`], which includes conversions and `instanceof`: they run code the
//! value or another object supplies). A read still runs the value's getter, or its Proxy's
//! `get` trap, with the value as receiver: [`Calls::data`] therefore also requires the binding
//! to hold plain data.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::imports::{ImportKind, Imports};

mod function_use;
mod kinds;

pub use function_use::FunctionUse;
pub use kinds::{Kinded, Unkinded, ValueKind};

/// One of Solid 2's primitives (2.0.4), recognized by import ([`Calls::primitive`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SolidPrimitive {
    CreateSignal,
    CreateOptimistic,
    CreateStore,
    CreateOptimisticStore,
    CreateProjection,
    CreateMemo,
    CreateDeferred,
    CreateEffect,
    CreateRenderEffect,
    CreateTrackedEffect,
    OnSettled,
    OnCleanup,
    Untrack,
    CreateRoot,
    RunWithOwner,
    Latest,
    IsPending,
    MapArray,
    Flush,
    Action,
    CreateComponent,
}

const PRIMITIVES: [(&str, SolidPrimitive); 21] = [
    ("createSignal", SolidPrimitive::CreateSignal),
    ("createOptimistic", SolidPrimitive::CreateOptimistic),
    ("createStore", SolidPrimitive::CreateStore),
    (
        "createOptimisticStore",
        SolidPrimitive::CreateOptimisticStore,
    ),
    ("createProjection", SolidPrimitive::CreateProjection),
    ("createMemo", SolidPrimitive::CreateMemo),
    ("createDeferred", SolidPrimitive::CreateDeferred),
    ("createEffect", SolidPrimitive::CreateEffect),
    ("createRenderEffect", SolidPrimitive::CreateRenderEffect),
    ("createTrackedEffect", SolidPrimitive::CreateTrackedEffect),
    ("onSettled", SolidPrimitive::OnSettled),
    ("onCleanup", SolidPrimitive::OnCleanup),
    ("untrack", SolidPrimitive::Untrack),
    ("createRoot", SolidPrimitive::CreateRoot),
    ("runWithOwner", SolidPrimitive::RunWithOwner),
    ("latest", SolidPrimitive::Latest),
    ("isPending", SolidPrimitive::IsPending),
    ("mapArray", SolidPrimitive::MapArray),
    ("flush", SolidPrimitive::Flush),
    ("action", SolidPrimitive::Action),
    ("createComponent", SolidPrimitive::CreateComponent),
];

impl SolidPrimitive {
    /// The export's name.
    pub fn name(self) -> &'static str {
        PRIMITIVES
            .iter()
            .find(|(_, primitive)| *primitive == self)
            .map_or("", |(name, _)| name)
    }

    /// The primitive `module` exports as `name`, with the package `module` names
    /// ([`SolidPackage::named`], the one list of Solid's specifiers): `solid-js` exports every one;
    /// `@solidjs/signals` every reactive one (not `createComponent`); `@solidjs/web` re-exports
    /// `untrack` and `createComponent` from `solid-js`. 1.x paths export none. (Checked against
    /// the 2.0.4 tarballs under every export condition.)
    pub fn exported(module: &str, name: &str) -> Option<(Self, SolidPackage)> {
        let package = SolidPackage::named(module)?;
        let primitive = PRIMITIVES
            .iter()
            .find(|(export, _)| *export == name)
            .map(|(_, primitive)| *primitive)?;
        let exported = match package {
            SolidPackage::SolidJs => true,
            SolidPackage::Signals => primitive != Self::CreateComponent,
            SolidPackage::Web => matches!(primitive, Self::Untrack | Self::CreateComponent),
        };
        exported.then_some((primitive, package))
    }

    /// The role of a function literal given as argument `index`, when Solid 2.0.4's runtime is
    /// verified to keep it to that role (see the module documentation's list); `None` for every
    /// other primitive and position: the function is passed to code this module does not know.
    pub fn role(self, index: usize) -> Option<Role> {
        use SolidPrimitive::*;
        Some(match (self, index) {
            (CreateMemo | CreateEffect | CreateRenderEffect, 0) => Role::Compute,
            (CreateEffect, 1) => Role::Effect,
            (CreateRenderEffect, 1) => Role::RenderEffect,
            (CreateRoot, 0) => Role::Root,
            (RunWithOwner, 1) => Role::WithOwner,
            _ => return None,
        })
    }

    /// The tuple it returns: `[getter, setter]` (signals) or `[store, setter]` (stores).
    pub fn returns_tuple(self) -> bool {
        matches!(
            self,
            Self::CreateSignal
                | Self::CreateOptimistic
                | Self::CreateStore
                | Self::CreateOptimisticStore
        )
    }

    /// Whether its setter, given a function, runs it synchronously or not at all (never later,
    /// never elsewhere), when the call's first argument is `value_first` (provably not a
    /// function): a store's (`storeSetter`) and a plain signal's (`setSignal`: `v = v(current)`
    /// after the owned-write check); not a derived signal's (`createSignal(fn)`: a no-op on the
    /// server), nor an optimistic one's (not verified).
    fn setter_runs_now(self, value_first: bool) -> bool {
        match self {
            Self::CreateStore => true,
            Self::CreateSignal => value_first,
            _ => false,
        }
    }
}

/// One of Solid 2.0.4's packages that export primitives ([`SolidPrimitive::exported`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SolidPackage {
    /// `solid-js`: a browser entry (the client build) and a server entry (`dist/server.js`),
    /// whose primitives differ (`crate::host::Build`).
    SolidJs,
    /// `@solidjs/signals`: one implementation under every condition (`dist/prod/index.js`,
    /// `dist/dev.js`), the client's.
    Signals,
    /// `@solidjs/web`.
    Web,
}

impl SolidPackage {
    /// Every package, in [`Redirected`]'s bit order.
    pub const ALL: [SolidPackage; 3] = [
        SolidPackage::SolidJs,
        SolidPackage::Signals,
        SolidPackage::Web,
    ];

    /// The specifier that names the package (and its directory under `node_modules`): the one
    /// place Solid's specifiers are written ([`SolidPackage::named`], [`Redirected`] and
    /// [`SolidPrimitive::exported`] read it).
    pub const fn specifier(self) -> &'static str {
        match self {
            SolidPackage::SolidJs => "solid-js",
            SolidPackage::Signals => "@solidjs/signals",
            SolidPackage::Web => "@solidjs/web",
        }
    }

    /// The package named by `specifier`, written exactly (no subpath).
    pub fn named(specifier: &str) -> Option<SolidPackage> {
        SolidPackage::ALL
            .into_iter()
            .find(|package| package.specifier() == specifier)
    }
}

/// How Solid runs a function it is given (verified against Solid 2.0.4's sources; see the
/// module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// `createMemo`'s, `createEffect`'s or `createRenderEffect`'s compute function: owned and
    /// tracked, run when created and again whenever something reads it.
    Compute,
    /// `createEffect`'s second argument: run by the scheduler after the update settles.
    Effect,
    /// `createRenderEffect`'s second argument: it may run before the registering call returns.
    RenderEffect,
    /// `createRoot`'s function: run now, under a new root, unless creating the root throws
    /// first (in development: a forbidden scope, an effect callback, a devtools hook).
    Root,
    /// `runWithOwner`'s function: run now, under the given owner; certain only when the owner is
    /// the literal `null` (any other owner is read first, which may throw or run a trap).
    WithOwner,
    /// A signal's or store's setter given a function: run now, or not at all (development
    /// rejects a write in an owned scope before running it; a derived signal's setter is a
    /// no-op on the server). Never certain.
    Setter,
    /// A component's setup: rendered as a tag.
    Render,
}

impl Role {
    /// Whether Solid also hands the function to code this module does not see (round 6): a
    /// computed node's compute function goes to every external source's bridge
    /// (`setupComputedNode` → `factory(self._fn, …)`, once `enableExternalSource` ran anywhere),
    /// and an effect's effect half is a field of the node `getOwner()` returns inside its
    /// compute. Such a function keeps its role and also escapes ([`Escape::Exposed`]).
    pub fn exposed(self) -> bool {
        matches!(self, Role::Compute | Role::Effect | Role::RenderEffect)
    }

    pub fn timing(self) -> Timing {
        match self {
            Role::Root | Role::WithOwner | Role::Setter => Timing::Sync,
            Role::Effect => Timing::Later,
            Role::Compute | Role::RenderEffect | Role::Render => Timing::Pulled,
        }
    }
}

/// When a site runs the function (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Timing {
    Sync,
    Pulled,
    Later,
}

/// What the host vouches for (FACTS.md H and P). Without it, the module's text alone proves no
/// primitive identity and no JSX transform: [`Host::UNKNOWN`]. Check hosts target Solid 2 only
/// (Solid 1.x is out of scope), so they pass [`Host::SOLID`], unless their bundler aliases a
/// Solid specifier ([`Host::aliased`], [`Host::regex_aliased`]): then no Solid identity is
/// proven.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Host {
    /// `solid-js`, `@solidjs/signals` and `@solidjs/web` resolve, from this module, to Solid
    /// 2.0.4's own packages and entry points, except those in [`Host::redirected`].
    pub solid_resolved: bool,
    /// The module's JSX is compiled by Solid's transform (a `@jsx…` pragma in the file other
    /// than `@jsxImportSource @solidjs/web`, or a redirected `@solidjs/web`, which the
    /// transform's output imports, overrides it: [`Calls::solid_jsx`]).
    pub solid_jsx: bool,
    /// The Solid specifiers the host's aliases send elsewhere: their identity is unknown. Since
    /// Solid's packages import each other, [`Host::aliased`] redirects all or none.
    pub redirected: Redirected,
    /// The host knows the bundler that builds the module (its configuration reached the
    /// checker), and that bundler applies the stylesheet convention every Solid host's does: a
    /// stylesheet import is a static object of class names or a string
    /// ([`crate::imports::ImportKind::Stylesheet`]). Only then is a stylesheet import closed
    /// data ([`Calls::data`]).
    pub bundled: bool,
    /// Why [`Host::redirected`] is not empty (the first reason met); `None` when it is.
    pub unproven: Option<Unproven>,
}

/// Why a host proves no Solid identity ([`Host::unproven`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unproven {
    /// An alias applies to a Solid specifier, or to an import inside Solid's packages
    /// ([`Host::aliased`]).
    Alias,
    /// A regular expression alias whose matches are not bounded.
    Regex(crate::host::Unbounded),
    /// An alias the host cannot describe ([`crate::host::Alias::Opaque`]: a custom resolver).
    OpaqueAlias,
    /// The host's own resolver does not send a Solid specifier, written in this module, to
    /// that package's installed copy ([`crate::host::Host::redirects`]): a `tsconfig.json`
    /// `paths` pattern or `baseUrl`, a workspace package or a linked directory of that name,
    /// a package installed under another's name, a `browser` field.
    Resolver,
}

/// A set of Solid's package specifiers ([`Host::redirected`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Redirected(u8);

impl Redirected {
    /// The specifiers Solid 2's identity rests on, by bit ([`SolidPackage::ALL`]).
    pub const SPECIFIERS: [&'static str; 3] = [
        SolidPackage::ALL[0].specifier(),
        SolidPackage::ALL[1].specifier(),
        SolidPackage::ALL[2].specifier(),
    ];

    /// No specifier.
    pub const NONE: Redirected = Redirected(0);

    /// Every specifier.
    pub const ALL: Redirected = Redirected(0b111);

    /// This set with `package`'s specifier.
    #[must_use]
    pub fn with(self, package: SolidPackage) -> Redirected {
        let bit = SolidPackage::ALL
            .iter()
            .position(|known| *known == package)
            .unwrap_or_default();
        Redirected(self.0 | (1 << bit))
    }

    /// The set as bits ([`Redirected::from_bits`] reads them back): a host's cache keeps it.
    pub fn bits(self) -> u8 {
        self.0
    }

    /// The set [`Redirected::bits`] wrote; `None` for bits no specifier has.
    pub fn from_bits(bits: u8) -> Option<Redirected> {
        (bits & !Redirected::ALL.0 == 0).then_some(Redirected(bits))
    }

    pub fn contains(self, specifier: &str) -> bool {
        Self::SPECIFIERS
            .iter()
            .position(|known| *known == specifier)
            .is_some_and(|bit| self.0 & (1 << bit) != 0)
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl Host {
    pub const UNKNOWN: Host = Host {
        solid_resolved: false,
        solid_jsx: false,
        redirected: Redirected(0),
        bundled: false,
        unproven: None,
    };
    /// A Solid 2.0.4 project: what a check host is by premise (Solid 1.x is out of scope).
    pub const SOLID: Host = Host {
        solid_resolved: true,
        solid_jsx: true,
        redirected: Redirected(0),
        bundled: false,
        unproven: None,
    };

    /// This host with its bundler known ([`Host::bundled`]).
    pub fn bundled(mut self, bundled: bool) -> Host {
        self.bundled = bundled;
        self
    }

    /// The host of a module whose bundler applies `aliases` (`None`: no bundler's configuration
    /// reached the checker, so the premise stands alone and stylesheets are not closed):
    /// [`Host::SOLID`], [`Host::bundled`] when every alias is described, with every Solid
    /// identity unknown ([`Host::redirected`], with the reason in [`Host::unproven`]) when
    /// one may apply to a module of Solid's ([`Host::aliased`]). One pass over the aliases:
    /// a checker computes it once per document and gives it to [`Calls::find`].
    pub fn of_bundler(aliases: Option<&[crate::host::Alias]>) -> Host {
        use crate::host::Alias;
        let Some(aliases) = aliases else {
            return Host::SOLID;
        };
        let mut host = Host::SOLID;
        let mut described = true;
        for alias in aliases {
            solid_kernel::work::tick();
            match alias {
                Alias::Text { find, .. } => host = host.aliased([find.as_str()]),
                Alias::Regex { .. } => match alias.prefixes() {
                    Ok(prefixes) => {
                        // Anchored: it applies only to what starts with one of them.
                        if prefixes.iter().any(|prefix| Host::anchored_touches(prefix)) {
                            host = host.unproven(Unproven::Alias);
                        }
                    }
                    Err(why) => host = host.unproven(Unproven::Regex(why)),
                },
                Alias::Opaque => {
                    described = false;
                    host = host.unproven(Unproven::OpaqueAlias);
                }
                // The host's resolver answers for Solid's packages before a report that rests
                // on them holds (the compile keeps those apart, and the host compiles again
                // with the entry opaque when the answer is no); for anything else it may still
                // apply.
                Alias::OpaqueSolidAsk => described = false,
            }
        }
        host.bundled(described)
    }

    /// This host with the bundler's string aliases applied. Vite applies aliases to every
    /// import of the build, `node_modules` included, and Solid's packages import each other,
    /// their own subpaths and their own files by relative specifier
    /// (`@solidjs/signals/dist/prod/index.js` imports `./core/core.js`, `dist/dev.js` imports
    /// `./dev-shared.js`, `store/*` imports `../core/*.js`). Vite matches a string `find` as
    /// `importee === find || importee.startsWith(find + "/")`. So a `find` touches Solid, and
    /// every Solid identity is then unknown, when it is a Solid specifier, a path under one (a
    /// subpath: `solid-js/internal`, which `@solidjs/web` imports) or a path one is under
    /// (`@solidjs`), or when it is empty or starts with `.` or `/` (it may match a relative or
    /// absolute import inside Solid, or the URL or file a development server loads Solid
    /// from). A trailing `/` is not read (`solid-js/` counts as `solid-js`: coarser than Vite
    /// on purpose). A `find` that only shares characters with a specifier (`@`, `solid`,
    /// `solidjs`) matches none: `@` and `~` are what most projects alias their sources to.
    pub fn aliased<'a>(self, finds: impl IntoIterator<Item = &'a str>) -> Host {
        let under = |path: &str, of: &str| {
            path.strip_prefix(of)
                .is_some_and(|rest| rest.starts_with('/'))
        };
        let mut host = self;
        for find in finds {
            let find = find.trim_end_matches('/');
            let touches = find.is_empty()
                || find.starts_with(['.', '/'])
                || Redirected::SPECIFIERS.iter().any(|specifier| {
                    *specifier == find || under(find, specifier) || under(specifier, find)
                });
            if touches {
                host = host.unproven(Unproven::Alias);
            }
        }
        host
    }

    /// Whether a regular expression alias held to the start of the specifier, which applies
    /// only to specifiers starting with `prefix` ([`crate::host::Alias::prefixes`]), may apply
    /// to a module of Solid's ([`Host::aliased`]): `prefix` starts a Solid specifier or one
    /// starts it, or it starts with `.` or `/`. A prefix under `/@vite/` is no project path:
    /// Vite serves its own client there (`/@vite/client`, `/@vite/env`, the two regular
    /// expressions it adds to every config), and a file of the project or of `node_modules`
    /// under a directory `@vite` at the root is out of scope, as Vite's own aliases already
    /// rewrite every request for one.
    fn anchored_touches(prefix: &str) -> bool {
        if prefix.starts_with("/@vite/") {
            return false;
        }
        prefix.starts_with(['.', '/'])
            || Redirected::SPECIFIERS
                .iter()
                .any(|specifier| specifier.starts_with(prefix) || prefix.starts_with(specifier))
    }

    /// This host with a regex alias (Vite's `resolve.alias` with a `RegExp` `find`) that may
    /// match any specifier: every Solid identity is unknown (see [`Host::aliased`]).
    pub fn regex_aliased(self) -> Host {
        self.unproven(Unproven::Regex(crate::host::Unbounded::Unanchored))
    }

    /// This host with what its own resolver says of the module's Solid specifiers
    /// ([`crate::host::Host::redirects`]): one it sends elsewhere than the package's installed
    /// copy leaves no Solid identity proven ([`Unproven::Resolver`]; all or none, as
    /// [`Host::aliased`]: Solid's packages import each other).
    #[must_use]
    pub fn resolved(self, redirected: Redirected) -> Host {
        if redirected.is_empty() {
            self
        } else {
            self.unproven(Unproven::Resolver)
        }
    }

    /// Whether a bundler alias the host forwarded may redirect a Solid specifier
    /// ([`Host::of_bundler`]'s reasons), whatever the host's own resolver says
    /// ([`Unproven::Resolver`], applied after them by [`Host::resolved`], so the first reason
    /// kept is an alias's when there is one). For a consumer whose own fact already reads the
    /// resolver's redirects, per specifier and per name (the runtime link fact of
    /// `solid/imports`): only what the resolver cannot see is left to ask.
    pub fn aliased_away(self) -> bool {
        matches!(
            self.unproven,
            Some(Unproven::Alias | Unproven::Regex(_) | Unproven::OpaqueAlias)
        )
    }

    /// This host with every Solid identity unknown, for the first reason given.
    fn unproven(mut self, why: Unproven) -> Host {
        self.redirected = Redirected::ALL;
        self.unproven.get_or_insert(why);
        self
    }

    /// Whether an import of `specifier` is proven to be Solid 2.0.4's.
    pub fn resolves(self, specifier: &str) -> bool {
        self.solid_resolved
            && Redirected::SPECIFIERS.contains(&specifier)
            && !self.redirected.contains(specifier)
    }
}

/// A function of the module, by index; [`FnId::MODULE`] is the module body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FnId(u32);

impl FnId {
    pub const MODULE: FnId = FnId(0);

    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What a [`FnId`] stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FunctionKind {
    /// The module body: runs once, when the module is first imported.
    Module,
    /// A `Function` or an `ArrowFunctionExpression` node.
    Function,
    /// A class body: its field initializers and static blocks (run on `new` or when the class
    /// is evaluated); it always escapes.
    Class,
}

/// Why a function may run anywhere (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escape {
    Exported,
    /// Passed to a function: by name, through a wrapper, to a primitive whose identity is not
    /// proven, at a position without a verified role, or with a spread argument.
    Passed,
    /// A method, getter, setter or class body, or read as a member (`f.call`, `f.bind`).
    Member,
    /// The binding holding it is not plain (reassigned, redeclared, a parameter), or it is
    /// assigned to a binding that is not.
    Reassigned,
    /// A JSX attribute's or child's value, a tag through an alias, or a tag the host does not
    /// attest as Solid's.
    Jsx,
    /// Returned, stored, spread, compared, or any other use (a function expression is used
    /// wherever it is written, whatever its own name).
    Other,
    /// Given a role by Solid, which also hands it to code this module does not see: a computed
    /// node's compute function goes to any external source's bridge (`enableExternalSource`,
    /// registered anywhere), and an effect's effect half sits on the node `getOwner()` returns.
    Exposed,
    /// Used with `new`: the instance's `constructor` (and any `new.target` its body captures)
    /// hands the function back to whoever holds the instance.
    Constructed,
    /// `async`, or a generator: its body runs (on) when its promise or iterator is resumed,
    /// from wherever that happens, not at its call.
    Deferred,
    /// The module is opaque: it calls `eval`, holds a `with` statement, or is a classic script.
    Eval,
}

/// What code outside the module may reach of its sources ([`Calls::escaped_sources`]).
#[derive(Clone, Debug, Default)]
pub struct Escapes {
    escaped: FxHashSet<SymbolId>,
    fed: FxHashMap<SymbolId, Feeder>,
}

impl Escapes {
    /// Whether code outside the module may read the source `symbol` (its binding, after
    /// [`Calls::canonical`]) itself: it, or a function whose code reads it, leaves the module.
    pub fn escaped(&self, symbol: SymbolId) -> bool {
        self.escaped.contains(&symbol)
    }

    /// Whether a memo's function other than `except` reads the source `symbol` (its binding,
    /// after [`Calls::canonical`]), or a component's props do: whoever reads that memo, or
    /// those props, may be subscribed to it. `except` is the asking computation's own function
    /// (its own reads are its question).
    pub fn feeds(&self, symbol: SymbolId, except: Option<FnId>) -> bool {
        match self.fed.get(&symbol) {
            None => false,
            Some(Feeder::Many) => true,
            Some(Feeder::One(id)) => Some(*id) != except,
        }
    }
}

/// The memo functions that read a source ([`Escapes::feeds`]): one, or more than one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Feeder {
    One(FnId),
    Many,
}

impl Feeder {
    fn join(self, other: Feeder) -> Feeder {
        match (self, other) {
            (Feeder::One(a), Feeder::One(b)) if a == b => self,
            _ => Feeder::Many,
        }
    }
}

/// Whether a function is rendered as a component (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rendered {
    /// A tag naming the function's own binding is written in this module, under Solid's JSX.
    /// Syntactic: whether the tag's code runs is not proven.
    Written,
    /// Never rendered here: every use is a call (direct, or by a primitive in a verified
    /// role), and it does not escape. Its parameter is whatever those calls pass, which may
    /// still be a reactive object.
    No,
    /// Never used, not exported.
    Unused,
    /// It escapes, or the module is opaque: something else may render it.
    Unknown,
}

/// Whether a function can run inside a region's contexts ([`Calls::region`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Yes,
    No,
    Unknown,
}

/// One function of the module.
#[derive(Clone, Debug)]
pub struct FnInfo {
    pub kind: FunctionKind,
    /// The function's node (the class's for [`FunctionKind::Class`], none for the module).
    pub node: Option<NodeId>,
    pub span: Span,
    /// The function (or class body, or module) whose code holds it.
    pub parent: Option<FnId>,
    pub escape: Option<Escape>,
    pub rendered: Rendered,
    /// `async`, or a generator: its body runs when its promise or iterator resumes, not (all)
    /// at its call. It escapes ([`Escape::Deferred`]): never [`Reach::Yes`] or [`Reach::No`].
    pub deferred: bool,
    /// A function declaration: it exists, hoisted, from the start of its scope.
    pub hoisted: bool,
    /// A derived class's constructor (its class has `extends`), or a function written inside
    /// one at any depth: `this` or `super` there may be read before `super()` ran, which throws
    /// (the uninitialized `this` binding, a TDZ error). Never [`Reach::Yes`].
    pub derived: bool,
}

/// Where a function is run (see [`Calls::sites`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    /// The function whose body holds the site.
    pub from: FnId,
    pub to: FnId,
    /// The call, the tag, or the argument.
    pub span: Span,
    pub kind: SiteKind,
    /// The site runs whenever `from` runs up to it (see the module documentation).
    pub certain: bool,
    /// Written in `from`'s own code inside the props or children of a component element that
    /// is not one of Solid's own that reads them under its own owner
    /// ([`SolidComponent::trusted`]): the compiler wraps them in
    /// getters (`get children() { return createComponent(Bye) }`), which run wherever the
    /// receiving component reads them, its cleanups included. Not `from`'s site alone.
    pub props: bool,
}

/// The global functions whose first argument runs later, from the host's event loop
/// ([`Scheduled::Timer`]; `queueMicrotask`'s is [`Scheduled::Microtask`]).
pub const TIMERS: [&str; 4] = [
    "setTimeout",
    "setInterval",
    "requestAnimationFrame",
    "requestIdleCallback",
];

/// The global function that cancels each of [`TIMERS`]' registrations, by its handle.
const CLEARS: [&str; 4] = [
    "clearTimeout",
    "clearInterval",
    "cancelAnimationFrame",
    "cancelIdleCallback",
];

/// The global observer constructors whose first argument the host calls back later, whenever
/// what the observer watches changes ([`Scheduled::Observer`]).
const OBSERVERS: [&str; 5] = [
    "IntersectionObserver",
    "MutationObserver",
    "PerformanceObserver",
    "ReportingObserver",
    "ResizeObserver",
];

/// When a function runs ([`Calls::runs`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Runs {
    pub when: When,
    /// Code outside this module may run it: it escapes, a site in a foreign component's props
    /// runs it ([`Site::props`]), or a function that may run from outside runs it through any
    /// site of the module.
    pub outside: bool,
}

/// When a function runs, relative to the function it is written in (its holder).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// Only while its holder runs, possibly not at all (a branch), never after it returned:
    /// the module body itself; or a function whose every site is synchronous (a direct call,
    /// an IIFE, `createRoot`, `runWithOwner`, a setter given a function) and written in the
    /// holder's own code, in the function's own (it calls itself), or in a function written in
    /// the holder whose own sites are all synchronous ones in the holder's code (one step:
    /// `createRoot(() => f())`, `const g = () => f(); g()`).
    Now,
    /// Solid or the host runs it in this role, and no call of the module's own does: when is
    /// the role's ([`Scheduled`]), which for most is both while the holder runs and after.
    Scheduled(Scheduled),
    /// Not decided, and why.
    Unknown(Unrun),
}

/// Why [`When::Unknown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unrun {
    /// It escapes: anything may run it, anywhere.
    Escapes(Escape),
    /// A site in a foreign component's props runs it ([`Site::props`]): when the component
    /// reads them.
    Props,
    /// No site of the module runs it.
    Unused,
    /// A synchronous site runs it from a function that is not proven to run only while the
    /// holder does: a callback Solid schedules (`onCleanup(() => f())`, a memo's compute
    /// function, an effect), a handler, a function that escapes (an export), or a function
    /// more than one step away. It runs when that function does.
    Caller(FnId),
    /// Solid runs it in a role and another site runs it too (a tag and a direct call, two
    /// roles).
    Mixed,
}

/// The role Solid or the host runs a function in ([`When::Scheduled`]), and when that is
/// (Solid 2.0.4's development build, `solid_equiv/tests/pure_writes.rs`). Only
/// [`Scheduled::Timer`], [`Scheduled::Microtask`] and [`Scheduled::Observer`] are never while the
/// holder's own synchronous code runs: every other role can run before the holder returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scheduled {
    /// A native element's event handler (`onClick`), bound by the DOM output: at each dispatch
    /// (which the holder itself can cause).
    Handler,
    /// A computation's compute function ([`Role::Compute`]): a memo's, an effect's and a
    /// render effect's run when created (while the holder runs), unless the memo is lazy (then
    /// when first read); each again whenever what it reads changes.
    Computation,
    /// `createEffect`'s effect half ([`Role::Effect`]): by the scheduler, at a flush after its
    /// compute function ran (the holder's own `flush()` included).
    Effect,
    /// `createRenderEffect`'s effect half ([`Role::RenderEffect`]): when created, before the
    /// registering call returns, and at later flushes.
    RenderEffect,
    /// A function given to a proven `onCleanup`: when its owner is disposed or re-runs.
    Cleanup,
    /// A global timer's callback (`setTimeout`, `setInterval`, `requestAnimationFrame`,
    /// `requestIdleCallback`): from the host's event loop, in a later task or frame, never while
    /// the synchronous code that registered it runs.
    Timer,
    /// `queueMicrotask`'s callback: when the current task's synchronous code is done, in the
    /// same task, possibly before Solid's own scheduled flush. Never while the code that
    /// registered it runs.
    Microtask,
    /// The callback of a global observer (`new ResizeObserver(fn)`, `MutationObserver`,
    /// `IntersectionObserver`, `PerformanceObserver`, `ReportingObserver`): from the host,
    /// whenever what the observer watches changes, never while the code that created it runs.
    Observer,
    /// A function written as a native element's JSX child (`<p>{() => …}</p>`): the DOM output
    /// inserts it, and the runtime calls it in a render effect of its own: when the element is
    /// created, and again whenever what it reads changes (a tracked position, like a compute
    /// function).
    Inserted,
    /// A component rendered by a tag ([`Role::Render`]): its setup runs when the JSX is
    /// created, which the compiler may defer (a getter a component reads, an effect).
    Render,
}

/// One of Solid 2.0.4's built-in components (`solid-js`, re-exported by `@solidjs/web`), by
/// the name it is exported as ([`SolidComponent::named`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SolidComponent {
    Show,
    Switch,
    Match,
    For,
    Repeat,
    Errored,
    Loading,
    Reveal,
    Dynamic,
    Portal,
    NoHydration,
    Hydration,
}

/// Where a Solid component reads a prop it is given ([`SolidComponent::reads`]), in a fresh
/// client render (a hydrating client creates `For`'s list at once).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReadIn {
    /// Once, in the component's own setup: when it is created, by the code that creates it,
    /// untracked (no computation observes the read), never again.
    Setup,
    /// Only in its own memos (tracked), computed eagerly when created and in the flush (never
    /// on a first read elsewhere), which only its owner's disposal stops: what the prop's
    /// getter runs, it runs under the component's owner. When its state calls for the prop
    /// (`Show`'s `children` only while `when` is truthy), at creation included.
    OwnMemo,
    /// When the component is created if its state calls for the prop then (a boundary's
    /// `fallback`: when its children throw or are pending at creation), and whenever it does
    /// later, under something the table does not trust: a boundary that re-derives its other
    /// slots' output when one is disposed (`Errored`, `Loading`, `Reveal`: a disposed boundary
    /// unregisters from its reveal order), a hydration context, the component `Dynamic`
    /// renders, another root (`Portal`), or a computation not verified (tracked or not).
    Eager,
    /// Not when the component is created: only when something calls the accessor it returns
    /// (which may be a cleanup of another module while an owner is disposed).
    Lazy,
    /// Never by the component: it returns the props (or passes them to what it renders), and
    /// whoever holds the value reads them where it likes.
    PassedOn,
}

/// One component's row of the table ([`SolidComponent::reads`]).
struct Row {
    component: SolidComponent,
    /// The name it is exported as.
    name: &'static str,
    /// The props it reads by name, and where.
    props: &'static [(&'static str, ReadIn)],
    /// Every other prop: handed out with the rest, or (`None`) never read.
    rest: Option<ReadIn>,
}

/// The table ([`SolidComponent::reads`]): the one place a component's name, its props and
/// where it reads each are written.
const TABLE: [Row; 12] = {
    use ReadIn::*;
    const fn row(
        component: SolidComponent,
        name: &'static str,
        props: &'static [(&'static str, ReadIn)],
        rest: Option<ReadIn>,
    ) -> Row {
        Row {
            component,
            name,
            props,
            rest,
        }
    }
    [
        row(
            SolidComponent::Show,
            "Show",
            &[
                ("when", OwnMemo),
                ("keyed", Setup),
                ("children", OwnMemo),
                ("fallback", OwnMemo),
            ],
            None,
        ),
        row(
            SolidComponent::Switch,
            "Switch",
            &[("children", OwnMemo), ("fallback", OwnMemo)],
            None,
        ),
        row(
            SolidComponent::Match,
            "Match",
            &[
                ("when", PassedOn),
                ("keyed", PassedOn),
                ("children", PassedOn),
            ],
            Some(PassedOn),
        ),
        row(
            SolidComponent::For,
            "For",
            &[
                ("each", Lazy),
                ("keyed", Setup),
                ("children", Lazy),
                ("fallback", Lazy),
            ],
            None,
        ),
        row(
            SolidComponent::Repeat,
            "Repeat",
            &[
                ("count", Eager),
                ("from", Eager),
                ("children", Eager),
                ("fallback", Eager),
            ],
            None,
        ),
        row(
            SolidComponent::Errored,
            "Errored",
            &[("children", Eager), ("fallback", Eager)],
            None,
        ),
        row(
            SolidComponent::Loading,
            "Loading",
            &[("children", Eager), ("fallback", Eager), ("on", Eager)],
            None,
        ),
        row(
            SolidComponent::Reveal,
            "Reveal",
            &[("children", Eager), ("order", Eager), ("collapsed", Eager)],
            None,
        ),
        row(
            SolidComponent::Dynamic,
            "Dynamic",
            &[("component", Eager)],
            Some(PassedOn),
        ),
        row(
            SolidComponent::Portal,
            "Portal",
            &[("mount", Eager), ("children", Eager)],
            None,
        ),
        row(
            SolidComponent::NoHydration,
            "NoHydration",
            &[("children", Eager)],
            None,
        ),
        row(
            SolidComponent::Hydration,
            "Hydration",
            &[("children", Eager)],
            None,
        ),
    ]
};

impl SolidComponent {
    fn row(self) -> &'static Row {
        TABLE
            .iter()
            .find(|row| row.component == self)
            .expect("every component has a row")
    }

    /// The component exported as `name`.
    pub fn named(name: &str) -> Option<SolidComponent> {
        TABLE
            .iter()
            .find(|row| row.name == name)
            .map(|row| row.component)
    }

    pub fn name(self) -> &'static str {
        self.row().name
    }

    /// Where it reads `prop` (`children` for its JSX children), `None` for a prop it never
    /// reads by name. Each cell is held to `solid-js` and `@solidjs/web` 2.0.4's development
    /// builds by `solid_equiv/tests/pure_writes.rs` (the phase of each read of an element built
    /// and never inserted, and whether a computation observes it), and was read off their
    /// sources (merge gates 3–5 of #10):
    ///
    /// | Component | Prop | Read in |
    /// | --- | --- | --- |
    /// | `Show` | `when`, `children`, `fallback` | its own memos (`computed`, not `lazy`: they recompute in the flush even unobserved) |
    /// | `Show` | `keyed` | its setup, once (`const keyed = props.keyed`) |
    /// | `Switch` | `children` (its `Match` elements' props too), `fallback` | its own memos |
    /// | `Match` | all | handed out: `Match(props)` returns `props` to its holder |
    /// | `For` | `each`, `children`, `fallback` | lazily: `mapArray` runs when the returned list is first called |
    /// | `For` | `keyed` | its setup, once |
    /// | `Repeat` | `count`, `from`, `children`, `fallback` | when created (its own computations are not verified) |
    /// | `Errored`, `Loading` | `children` | when created, under a boundary |
    /// | `Errored`, `Loading` | `fallback` | under the boundary, on an error or while loading: when created if the children throw or are pending then |
    /// | `Loading` | `on` | when created, under a computation |
    /// | `Reveal` | `children`, `order`, `collapsed` | when created, under a boundary |
    /// | `Dynamic` | `component` | when created; every other prop handed to what it renders |
    /// | `Portal` | `mount`, `children` | when created, under its own owner, rendered into another root |
    /// | `NoHydration`, `Hydration` | `children` | when created, under the hydration context |
    pub fn reads(self, prop: &str) -> Option<ReadIn> {
        let row = self.row();
        row.props
            .iter()
            .find(|(name, _)| *name == prop)
            .map(|(_, read)| *read)
            .or(row.rest)
    }

    /// Its row: the props it reads by name, and where ([`SolidComponent::reads`]).
    pub fn props(self) -> &'static [(&'static str, ReadIn)] {
        self.row().props
    }

    /// Whether its own memo reads the props its JSX children hand out ([`ReadIn::PassedOn`]):
    /// `Switch` reads each `Match` element written directly among its children (or a
    /// fragment's there; not inside `{…}`, where the expression may hand the props anywhere).
    pub fn reads_children_props(self) -> bool {
        self == SolidComponent::Switch
    }

    /// Whether its value is a memo's accessor (`Show`, `Switch`, `Match` through its holder):
    /// trusted only where a native element holds that value (directly among its JSX children,
    /// or a trusted flow's there): elsewhere another module may read the accessor in a cleanup
    /// while an owner is disposed in a flush, and the memo recomputes with the guard down
    /// (merge gate 5, B7). A fragment's `{…}` outside a native element is foreign too.
    pub fn memo_valued(self) -> bool {
        matches!(
            self,
            SolidComponent::Show | SolidComponent::Switch | SolidComponent::Match
        )
    }

    /// Whether every prop it is given runs only where the code that creates it does or under
    /// its own owner: every row is [`ReadIn::OwnMemo`] or [`ReadIn::Setup`] (and it reads no
    /// other prop), or it is a `Match` (every row [`ReadIn::PassedOn`]) that is `held`: written
    /// directly among the children of a trusted component that reads its `Match` children's
    /// props in its own memo ([`reads_children_props`](Self::reads_children_props)). Derived
    /// from the table: `Show`, `Switch`, and a `Match` a `Switch` holds.
    pub fn trusted(self, held: bool) -> bool {
        let row = self.row();
        let every = |accepted: &[ReadIn]| {
            row.props.iter().all(|(_, read)| accepted.contains(read))
                && row.rest.is_none_or(|read| accepted.contains(&read))
        };
        (row.rest.is_none() && every(&[ReadIn::OwnMemo, ReadIn::Setup]))
            || (held && self == SolidComponent::Match && every(&[ReadIn::PassedOn]))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteKind {
    /// A direct call, an IIFE, `new` or a tagged template.
    Call,
    /// Given to Solid, which runs it in this role (a component tag is [`Role::Render`]).
    Callback(Role),
}

impl SiteKind {
    pub fn timing(self) -> Timing {
        match self {
            SiteKind::Call => Timing::Sync,
            SiteKind::Callback(role) => role.timing(),
        }
    }
}

/// A call whose callee names one of Solid's primitives.
#[derive(Clone, Debug)]
pub struct PrimitiveCall {
    pub primitive: SolidPrimitive,
    /// The package the callee's import names (its specifier as written; whether it is that
    /// package is [`PrimitiveCall::proven`]).
    pub package: SolidPackage,
    /// The callee is the import binding itself (or a namespace import's member, written
    /// directly), the host attests the import resolves to Solid 2.0.4 ([`Host::resolves`]) and
    /// the module is not opaque: the callee is that primitive. Otherwise a candidate only.
    pub proven: bool,
    /// The callee is a `const` alias of such a callee, through a chain of them (`const effect
    /// = createEffect; effect(…)`, [`Calls::canonical`]'s chains restricted to `const`): each
    /// link a plain `const` (one declaration, no write) initialized with the previous link
    /// itself (parentheses and type assertions aside), each initializer reading a link that
    /// provably holds its value there, and the callee read where it provably holds its own
    /// (after its declarator in source order, in its function or a function expression created
    /// after it; never from a function declaration, which is hoisted: a TDZ error throws
    /// otherwise, and the call never runs). The callee is then that primitive whenever the call
    /// runs. Never with [`PrimitiveCall::proven`]: the facts built on that one (callback
    /// roles, setters, tracked sources) still need the import binding; a rule that reads only
    /// the callee's identity reads [`PrimitiveCall::identified`].
    pub aliased: bool,
    pub span: Span,
    /// The function whose body holds the call.
    pub from: FnId,
    /// The arguments as written (a spread counts as one).
    pub arguments: usize,
    /// An argument is spread: the arguments as written are at their run-time positions only
    /// without one, whatever [`PrimitiveCall::arity`] says.
    pub spread: bool,
    /// The arguments at run time: one per argument written, and a spread array literal's
    /// elements (`f(...[a, b])` is 2), when it has no hole and each spread it holds is such a
    /// literal again ([`spread_arity`]); unknown (`None`) when anything else is spread. Known
    /// with a spread argument, so a reader that indexes the arguments as written asks for no
    /// spread itself ([`PrimitiveCall::spread`]).
    pub arity: Option<usize>,
    /// Its first argument is missing or provably not a function (a literal, a template, an
    /// object or array literal, a unary or binary operation): `createSignal(v)` makes a plain
    /// signal, not a derived one.
    pub value_first: bool,
    /// The function literals it is given in place, by argument index, each with
    /// [`SolidPrimitive::role`] (only when proven, and only without a spread argument).
    pub callbacks: Vec<(usize, FnId)>,
    /// Every function literal it is given in place (the argument itself, parentheses aside),
    /// by argument index, with a role or not (`untrack(() => …)`'s): what a caller that knows
    /// the primitive's own behaviour reads (`solid_semantic::snapshots`: `untrack` runs its
    /// function at once).
    pub literals: Vec<(usize, FnId)>,
    /// `const [getter, setter] = …` (the standard shape: see the module documentation; each a
    /// plain `const`; through parentheses and type assertions) or `const result = …`.
    pub getter: Option<SymbolId>,
    pub setter: Option<SymbolId>,
    pub result: Option<SymbolId>,
}

impl PrimitiveCall {
    /// The callee is that primitive whenever the call runs: [`PrimitiveCall::proven`], or a
    /// proven `const` alias of it ([`PrimitiveCall::aliased`]).
    pub fn identified(&self) -> bool {
        self.proven || self.aliased
    }
}

/// One value use of a binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Use {
    pub span: Span,
    /// The function whose body holds it.
    pub from: FnId,
    pub kind: UseKind,
    /// It is evaluated whenever its function runs up to it: in no branch, loop, short-circuit,
    /// default or JSX, and after no `return`, `throw`, `break` or `continue` (as
    /// [`Site::certain`]). An exported binding's is `true` (the export is no evaluation).
    pub certain: bool,
    /// Written inside the props or children of a component element that is not one of Solid's
    /// own control flow ([`Site::props`]): the compiler wraps it in a getter the receiving
    /// component may run wherever it reads it.
    pub props: bool,
    /// With [`Use::props`], the innermost such element's tag binding, when its tag is a plain
    /// name the module resolves (`<Probe …>`); `None` otherwise (a member tag, a global, a
    /// fragment's value).
    pub receiver: Option<SymbolId>,
    /// A [`UseKind::MemberEscape`] whose chain's value a conversion consumes (an operand of
    /// arithmetic, a comparison, `in`, a template literal's part, unary `+`/`-`/`~`, a compound
    /// assignment's right side): its code may run, but nothing keeps the value.
    pub operand: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UseKind {
    /// The callee of a call, `new` or tagged template (`f()`, `f?.()`, `new f()`, ``f`…` ``).
    Call { call: NodeId },
    /// The initializer of a plain binding (`const g = f`).
    Alias(SymbolId),
    /// A JSX tag (`<F />`). `component` when Solid's compiler renders it as a component (its
    /// first character an ASCII capital, `_` or `$`); otherwise (`<π />`, `<Écran />`) Solid's
    /// compiler emits an element while other JSX transforms may render it.
    Tag { component: bool },
    /// Argument `index` of a call, as written (after a spread, not the run-time position).
    Argument { call: NodeId, index: usize },
    /// The root of a member chain (`s.a`, `s.a.b`, `s[k]`) whose value is only read where it
    /// ends, in a position that runs none of the value's own code: a condition, a discarded
    /// expression, an operand of `===`, `!==`, `!`, `typeof` or `void`, of `==` or `!=` against
    /// `null`. A conversion (arithmetic, a comparison, `==`, a template literal's part, a
    /// computed key, the left of `in`) calls the value's `valueOf`, `toString` or
    /// `@@toPrimitive`, and `instanceof` hands it to the right operand's `@@hasInstance`: those
    /// pass it on ([`UseKind::MemberEscape`]). `write` when the chain is assigned, updated or
    /// deleted at any depth.
    Member { write: bool },
    /// The root of a member chain whose value is passed on: an argument, an initializer, a
    /// return value, an element, a JSX value or tag, anything not listed under
    /// [`UseKind::Member`].
    MemberEscape,
    /// The root of a member call at any depth (`f.call()`, `state.list.push()`), or of the right
    /// operand of `instanceof` (its `@@hasInstance` is called).
    MethodCall,
    /// A JSX attribute's value (`<Dynamic component={F}>` included).
    JsxAttribute,
    /// `typeof f`.
    Typeof,
    /// Assigned or updated (`f = …`, `f++`).
    Write,
    /// `export { f }`, `export default f`, `export function f`, `export const f = …`.
    Export,
    /// Anything else: returned, stored, spread, a JSX child, an operand.
    Other,
}

/// A reactive source whose reads Solid tracks ([`Calls::tracked`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tracked {
    /// A signal's accessor, called to read.
    Accessor,
    /// A memo's (or a deferred value's) accessor, called to read.
    Memo,
    /// A store: its members are read through the store's proxy.
    Store,
    /// A component's props: its members are the getters the compiler made of the JSX props.
    Props,
}

/// Whether what a tracked source holds can change ([`Calls::changes`]), in three answers of
/// two tiers (research 2.2):
///
/// - [`Changes::Shown`] is evidence a reader may report on;
/// - [`Changes::NotShown`] is the silent answer: it may only silence a diagnostic whose subject
///   is a direct read of the source, never fold a branch, feed another fact a positive answer
///   or offer a fix;
/// - [`Changes::Never`] is a proof: only it may grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changes {
    /// A write is seen ([`Writer`]), and this answer does not rule it out. The possibility
    /// only: the setter may never run, a memo may compute an equal value; and a plain signal's
    /// may still be proven never to change by the longer question [`Calls::never`] asks
    /// ([`Never::Inert`]), which every reader whose subject is more than one direct read of it
    /// ignores (#166).
    Shown(Writer),
    /// No write is seen, and none is proven impossible.
    NotShown(Unshown),
    /// Proven never to change.
    Never(Never),
}

/// What [`Changes::Shown`] saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writer {
    /// A use of the signal's or the store's setter (bound in the same tuple): the first, in the
    /// walk's order ([`Calls::uses`]); the span of the setter's name there.
    Setter(Span),
    /// A memo's read, in its own code and whenever it runs ([`Use::certain`]), of an accessor
    /// or a memo that changes (the read that showed it first); the span of the callee's name.
    Read(Span),
}

/// Why [`Changes::NotShown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unshown {
    /// The module is opaque (`eval`, `with`, a classic script).
    Opaque,
    /// Not a tracked source the module creates in place with a tuple or a result it binds
    /// ([`Calls::tracked`]: a prop, an import, anything else).
    Untracked,
    /// A signal or a store whose setter is not bound or never used, and not proven never to
    /// change: a derived one (given a function: it changes with what its function reads), an
    /// optimistic one, a store, a projection.
    Unwritten,
    /// A memo or a deferred value whose function is not shown to read, in its own code and
    /// whenever it runs, an accessor or a memo that changes: given by name, `async`, a
    /// generator, reading a store's member, a prop, another module's accessor, nothing.
    Unread,
}

/// Why [`Changes::Never`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Never {
    /// A plain signal (a proven `createSignal` given a value, never a function: a derived
    /// signal changes with what its function reads) whose setter is not bound in the tuple
    /// (`const [mode] = createSignal("dark")`: the tuple is fresh, and nothing else holds it), or
    /// is bound and named nowhere.
    Setterless,
    /// A plain signal whose setter is named, every use of it sitting in a function nothing may
    /// run or writing, by a direct call, the primitive literal the signal was given
    /// ([`Calls::never`] only: found when first asked).
    Inert,
}

/// What every call of a plain signal's accessor returns ([`Calls::held`]): the primitive literal
/// it was given, by its truthiness and whether it is nullish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    pub truthy: bool,
    pub nullish: bool,
}

/// What every value a source's reads can return shares, when the module knows each one
/// ([`Calls::range`]): a set of primitive literals written as such (a boolean, a number, a
/// string, `null`; never a big integer, `NaN`, `-0` or anything computed), summarised. A literal
/// written as such is never negative and never `NaN`; `1e999` is `Infinity`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    /// The truthiness every value has, when they all share one.
    pub truthy: Option<bool>,
    /// Whether every value is nullish, or none is, when that is shared.
    pub nullish: Option<bool>,
    /// Every value is a finite number, at least `+0` (`0 * v` is `+0` for each).
    pub finite: bool,
    /// Every value is the number `+0`.
    pub zero: bool,
}

impl Range {
    /// What a primitive literal written as such holds (no parentheses), alone.
    pub fn literal(expression: &Expression<'_>) -> Option<Range> {
        let (truthy, nullish, finite, zero) = match expression {
            Expression::BooleanLiteral(literal) => (literal.value, false, false, false),
            Expression::NumericLiteral(literal) => {
                let value = literal.value;
                (
                    value != 0.0 && !value.is_nan(),
                    false,
                    value.is_finite() && value >= 0.0 && value.is_sign_positive(),
                    value == 0.0 && value.is_sign_positive(),
                )
            }
            Expression::StringLiteral(literal) => (!literal.value.is_empty(), false, false, false),
            Expression::NullLiteral(_) => (false, true, false, false),
            _ => return None,
        };
        Some(Range {
            truthy: Some(truthy),
            nullish: Some(nullish),
            finite,
            zero,
        })
    }

    /// What the values of both ranges share.
    fn join(self, other: Range) -> Range {
        let shared = |a: Option<bool>, b: Option<bool>| if a == b { a } else { None };
        Range {
            truthy: shared(self.truthy, other.truthy),
            nullish: shared(self.nullish, other.nullish),
            finite: self.finite && other.finite,
            zero: self.zero && other.zero,
        }
    }

    /// The one literal's [`Held`], when the range is one literal's truthiness and nullishness.
    fn held(self) -> Option<Held> {
        Some(Held {
            truthy: self.truthy?,
            nullish: self.nullish?,
        })
    }
}

/// What a function literal given first to a call returns, when its body is one expression
/// ([`CallRecord::returns`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Returned {
    /// A primitive literal written as such.
    Literal(Range),
    /// A call with no argument (not optional) of a binding.
    Read(SymbolId),
}

/// Whether a member read of a binding is a plain data read ([`Calls::data`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Data {
    /// No getter can run and no reactive value can be behind any member chain of it.
    Closed(Closed),
    /// It holds a reactive source: a member read goes through the store's proxy
    /// ([`Tracked::Store`]: tracked at an own or absent key) or may run a getter the compiler
    /// made of a JSX prop ([`Tracked::Props`]: only where the parent passes an expression the
    /// compiler wraps). Never plain data; whether one read subscribes is the evaluation fact's
    /// to say ([`crate::evaluation`]).
    Open(Tracked),
    /// Not decided, and why.
    Unknown(Undecided),
}

/// A closed binding ([`Data::Closed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Closed {
    /// A member is written somewhere (with a primitive, or deleted): what a chain reads may
    /// change, though nothing tracks it.
    pub written: bool,
    /// `Object.freeze` of the literal (shallow).
    pub frozen: bool,
    pub origin: DataOrigin,
}

/// Where closed data comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataOrigin {
    /// A data literal written in place.
    Literal,
    /// An import of a stylesheet (a CSS module's class names), closed by the bundler's
    /// convention ([`Host::bundled`]).
    Stylesheet,
}

/// Why [`Calls::data`] does not decide a binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undecided {
    /// The module is opaque (`eval`, `with`, a classic script).
    Opaque,
    /// Not a plain `const` initialized with a data literal (nor a stylesheet import under a
    /// known bundler, nor a reactive source).
    NotData,
    /// Exported, and neither passed on nor written by the module (a write or an escape wins,
    /// whatever their order): other modules may write it.
    Exported,
    /// A member written at a computed key, at `__proto__`, or with a value that may be an
    /// object (the first such use's span, whatever else the binding's uses are); or, for an
    /// exported binding, any member written (the first plain write's span).
    Written(Span),
    /// Passed on, called, aliased, converted, or a member that may hold an object passed on
    /// (the first such use's span), and no member written as [`Undecided::Written`] says.
    Escapes(Span),
}

/// The facts (see the module documentation).
#[derive(Debug, Default)]
pub struct Calls {
    functions: Vec<FnInfo>,
    by_node: FxHashMap<NodeId, FnId>,
    /// Sites by target, and the offsets of each target's.
    sites: Vec<Site>,
    sites_at: Vec<u32>,
    /// Sites by source, as indexes into `sites`.
    out: Vec<u32>,
    out_at: Vec<u32>,
    bindings: FxHashMap<SymbolId, FnId>,
    /// The bindings of closed data ([`Calls::data`]), by symbol; any other binding is
    /// decided when asked (in constant time).
    data: FxHashMap<SymbolId, Data>,
    /// What each binding that holds a reactive source holds ([`Calls::tracked`]).
    tracked: FxHashMap<SymbolId, Tracked>,
    /// The tracked sources the module shows can change, and the write seen
    /// ([`Changes::Shown`]).
    changing: FxHashMap<SymbolId, Writer>,
    /// The plain signals proven never to change while the facts are built
    /// ([`Never::Setterless`]).
    setterless: FxHashSet<SymbolId>,
    /// The accessors of the plain signals [`Calls::never`] may answer [`Never::Inert`] for (a
    /// proven `createSignal` given a value, with a setter that has a use).
    plain_signals: FxHashSet<SymbolId>,
    /// The setter uses that write the value their signal holds ([`Never::Inert`]), by start:
    /// the literal it was given, or another that a run of literal writes right after it ends
    /// with that one (`set(1); set(0);`).
    unchanged: FxHashSet<u32>,
    /// What may hold a function nothing runs however its holder runs ([`Never::Inert`]), as
    /// the walk found it; decided on [`Calls::never`]'s first question ([`Calls::dormant`]),
    /// never before (#207). Empty in an opaque module.
    dormant: Dormant,
    /// The plain signals given a primitive literal first, and what it holds ([`Calls::held`]).
    held: FxHashMap<SymbolId, Range>,
    /// The calls given exactly one argument (no spread, not `new` nor tagged) whose value it
    /// writes, if the callee is a setter, is a primitive literal written as such, or an updater
    /// arrow returning one ([`Calls::range`]), by node, in the walk's order.
    writes: Vec<(NodeId, Range)>,
    /// The proven memos given only an arrow whose body is one expression, and what it returns
    /// ([`Calls::range`]).
    memos: Vec<(SymbolId, Returned)>,
    /// The sources whose every value the module knows ([`Calls::range`]), found when first
    /// asked: a module no reader asks (the compiler's) never pays for them.
    ranges: std::sync::OnceLock<FxHashMap<SymbolId, Range>>,
    /// The plain signals [`Never::Inert`] holds of, found when first asked: a module no reader
    /// asks (the compiler's) never pays for them.
    inert: std::sync::OnceLock<FxHashSet<SymbolId>>,
    /// What the walk recorded of the values calls build and of what is done with the results
    /// of calls given no argument ([`Calls::kind`]).
    values: kinds::Values,
    /// [`Calls::kind`]'s index of those records and each signal's answer, built when first
    /// asked: a module no reader asks (the compiler's) never pays for them.
    kinds: std::sync::OnceLock<kinds::KindIndex>,
    /// A proven signal's accessor or store, to its setter, bound in the same tuple
    /// ([`Calls::setter`]).
    setters: FxHashMap<SymbolId, SymbolId>,
    /// Each alias's end of chain.
    canonical: FxHashMap<SymbolId, SymbolId>,
    uses: Vec<(SymbolId, Use)>,
    /// Offsets into `uses` by symbol index.
    uses_at: Vec<u32>,
    primitives: FxHashMap<NodeId, PrimitiveCall>,
    /// The JSX elements whose tag is one of Solid's components, proven ([`Calls::component`]).
    components: FxHashMap<NodeId, SolidComponent>,
    callbacks: Vec<(FnId, Role, NodeId)>,
    /// `eval` or `with` (see the module documentation).
    opaque: bool,
    /// From each offset on, up to the next, the innermost function ([`Calls::enclosing`]).
    bounds: Vec<(u32, FnId)>,
    /// When each function runs ([`Calls::runs`]), by `FnId`.
    runs: Vec<Runs>,
    /// The host attests its bundler ([`Host::bundled`]).
    bundled: bool,
    /// Solid's transform compiles the module's JSX ([`Calls::solid_jsx`]).
    solid_jsx: bool,
    /// How each function is used ([`Calls::function_use`]), by `FnId`; empty when nothing is
    /// decided (an opaque module).
    function_uses: Vec<FunctionUse>,
}

impl Calls {
    /// The facts of `program`, resolved through `scoping` (built on this tree), `imports`
    /// ([`Imports::find`]) and what the host attests ([`Host`]).
    pub fn find(program: &Program<'_>, scoping: &Scoping, imports: &Imports, host: Host) -> Self {
        let pragma =
            solid_syntax::comments::other_jsx_runtime(&program.comments, program.source_text);
        let mut walk = Walk {
            scoping,
            imports,
            source: program.source_text,
            recorder: function_use::Recorder::default(),
            script: !program.source_type.is_module(),
            host: Host {
                solid_jsx: host.solid_jsx && !pragma && !host.redirected.contains("@solidjs/web"),
                ..host
            },
            functions: vec![FnInfo {
                kind: FunctionKind::Module,
                node: None,
                span: program.span,
                parent: None,
                escape: None,
                rendered: Rendered::Unused,
                deferred: false,
                hoisted: false,
                derived: false,
            }],
            roles: Vec::new(),
            stack: vec![FnId::MODULE],
            flows: Vec::new(),
            flow: Flow::default(),
            pending: FxHashMap::default(),
            classified: vec![false; scoping.references_len()],
            uses: Vec::new(),
            decorators: Vec::new(),
            parameters: FxHashMap::default(),
            calls: Vec::new(),
            writes: Vec::new(),
            values: kinds::Values::default(),
            components: Vec::new(),
            props_tags: Vec::new(),
            handler_uses: Vec::new(),
            opening_foreign: 0,
            opening_receiver: None,
            receiver: None,
            declared: Vec::new(),
            declarators: FxHashMap::default(),
            pure: FxHashSet::default(),
            operands: FxHashSet::default(),
            operand: false,
            in_chain: false,
            data: FxHashMap::default(),
            plain_writes: FxHashSet::default(),
            depths: FxHashMap::default(),
            keyed: FxHashMap::default(),
            keyed_safe: FxHashSet::default(),
            first_parameters: Vec::new(),
            tagged_quasi: None,
            eval: false,
            by_node: FxHashMap::default(),
            bodiless: FxHashSet::default(),
            bodiless_nodes: FxHashSet::default(),
            derived_constructors: FxHashSet::default(),
            ends: vec![0],
            simple: Vec::new(),
            cleared: Vec::new(),
            reverted: FxHashMap::default(),
            run: Vec::new(),
            sealing: None,
            members: Vec::new(),
            classes: Vec::new(),
        };
        walk.visit_program(program);
        walk.finish()
    }

    pub fn functions(&self) -> &[FnInfo] {
        &self.functions
    }

    /// Every function's id, in [`Calls::functions`]' order.
    pub fn ids(&self) -> impl Iterator<Item = FnId> + '_ {
        (0..self.functions.len() as u32).map(FnId)
    }

    pub fn get(&self, id: FnId) -> &FnInfo {
        &self.functions[id.index()]
    }

    /// The function a `Function` or `ArrowFunctionExpression` node is.
    pub fn function(&self, node: NodeId) -> Option<FnId> {
        self.by_node.get(&node).copied()
    }

    /// Whether the module calls `eval`, holds a `with` statement or is a classic script (see the
    /// module documentation).
    pub fn opaque(&self) -> bool {
        self.opaque
    }

    /// The facts of a module no walk read (one nested too deep for the walk's recursion, say):
    /// opaque, nothing confident, and no function but the module's own (no node is a function,
    /// no call a primitive, nothing closed).
    pub fn unknown() -> Self {
        Calls {
            functions: vec![FnInfo {
                kind: FunctionKind::Module,
                node: None,
                span: Span::default(),
                parent: None,
                escape: None,
                rendered: Rendered::Unused,
                deferred: false,
                hoisted: false,
                derived: false,
            }],
            sites_at: vec![0, 0],
            out_at: vec![0, 0],
            opaque: true,
            runs: vec![Runs {
                when: When::Now,
                outside: true,
            }],
            ..Calls::default()
        }
    }

    /// The innermost function (or class body) whose span holds `offset`; the module otherwise.
    /// `O(log n)`.
    pub fn enclosing(&self, offset: u32) -> FnId {
        solid_kernel::work::tick();
        let after = self.bounds.partition_point(|(at, _)| *at <= offset);
        after
            .checked_sub(1)
            .map_or(FnId::MODULE, |index| self.bounds[index].1)
    }

    pub fn escapes(&self, id: FnId) -> bool {
        self.get(id).escape.is_some()
    }

    pub fn rendered(&self, id: FnId) -> Rendered {
        self.get(id).rendered
    }

    /// The sites that run `id` (see the module documentation), in no promised order; a
    /// function that escapes may also run elsewhere.
    pub fn sites(&self, id: FnId) -> &[Site] {
        let start = self.sites_at[id.index()] as usize;
        let end = self.sites_at[id.index() + 1] as usize;
        &self.sites[start..end]
    }

    /// The sites in `id`'s own body (not in the functions it holds).
    pub fn sites_from(&self, id: FnId) -> impl Iterator<Item = &Site> {
        let start = self.out_at[id.index()] as usize;
        let end = self.out_at[id.index() + 1] as usize;
        self.out[start..end]
            .iter()
            .map(|&site| &self.sites[site as usize])
    }

    /// The function `symbol` holds (a declaration's, or a plain binding's initializer, through
    /// plain aliases).
    pub fn bound(&self, symbol: SymbolId) -> Option<FnId> {
        self.bindings.get(&self.canonical(symbol)).copied()
    }

    /// The binding `symbol` aliases, through every plain `const g = f`; itself otherwise.
    /// Constant time.
    pub fn canonical(&self, symbol: SymbolId) -> SymbolId {
        self.canonical.get(&symbol).copied().unwrap_or(symbol)
    }

    /// `symbol`'s own value uses, in the walk's order (an outer call's arguments come before a
    /// nested call's callee: `s(s(), s)` lists the first `s`, the last, then the middle); its
    /// aliases' are under theirs.
    pub fn uses(&self, symbol: SymbolId) -> &[(SymbolId, Use)] {
        match (
            self.uses_at.get(symbol.index()),
            self.uses_at.get(symbol.index() + 1),
        ) {
            (Some(&start), Some(&end)) => &self.uses[start as usize..end as usize],
            _ => &[],
        }
    }

    /// Whether the host attests its bundler ([`Host::bundled`]): the premise of every answer
    /// that rests on a bundler convention (a stylesheet import is closed data, an asset import
    /// is its URL). Never in an opaque module.
    pub fn bundled(&self) -> bool {
        self.bundled && !self.opaque
    }

    /// Whether Solid's transform compiles the module's JSX, as the host attests it
    /// ([`Host::solid_jsx`]) and the module does not override it: no `@jsx…` pragma in a
    /// comment but `@jsxImportSource @solidjs/web`, Solid's own runtime
    /// ([`solid_syntax::comments::names_other_jsx`]), and no redirected `@solidjs/web`. (An
    /// opaque module's JSX is still the transform's: `eval` changes no compile.)
    pub fn solid_jsx(&self) -> bool {
        self.solid_jsx
    }

    /// How the function at `node` (a `Function` or an `ArrowFunctionExpression`) is used:
    /// rendered by a proven Solid render site, only called with primitive arguments, or
    /// escaping (see `function_use`'s documentation for what each needs proven). Nothing is decided in an opaque module, nor for a node that is no
    /// function of it. Constant time.
    pub fn function_use(&self, node: NodeId) -> FunctionUse {
        self.function(node)
            .and_then(|id| self.function_uses.get(id.index()).copied())
            .unwrap_or_default()
    }

    /// Whether a member read of `symbol` is a plain data read (FACTS2 D; see the module
    /// documentation, "Closed data"): [`Data::Closed`] when no getter can run and no reactive
    /// value can be behind it, [`Data::Open`] when the binding holds a reactive source (a
    /// proven store, a rendered component's props), [`Data::Unknown`] with the reason
    /// otherwise. Constant time.
    pub fn data(&self, symbol: SymbolId) -> Data {
        if self.opaque {
            return Data::Unknown(Undecided::Opaque);
        }
        if let Some(data) = self.data.get(&symbol) {
            return *data;
        }
        match self.tracked.get(&symbol) {
            Some(Tracked::Store) => Data::Open(Tracked::Store),
            Some(Tracked::Props) => Data::Open(Tracked::Props),
            _ => Data::Unknown(Undecided::NotData),
        }
    }

    /// What `symbol` holds when it is a reactive source whose reads Solid tracks: the
    /// accessor of a proven `createSignal` or `createOptimistic` tuple, the result of a proven
    /// `createMemo` or `createDeferred` (both called to read), the store of a proven
    /// `createStore`, `createOptimisticStore` or `createProjection`, or the props parameter (a
    /// plain identifier, never written) of a function rendered as a component
    /// ([`Rendered::Written`]). Nothing in an opaque module. Constant time.
    pub fn tracked(&self, symbol: SymbolId) -> Option<Tracked> {
        if self.opaque {
            return None;
        }
        self.tracked.get(&symbol).copied()
    }

    /// Whether what the tracked source `symbol` ([`Calls::tracked`]) holds can change, so that a
    /// computation subscribed to it can be run again ([`Changes`]; constant time):
    ///
    /// - [`Changes::Shown`]: a signal's accessor or a store (`createSignal`, `createOptimistic`,
    ///   `createStore`, `createOptimisticStore`) whose setter is bound in the tuple and used at
    ///   least once (called, passed on, exported); a memo's accessor (`createMemo`) whose
    ///   function is written in place, is neither `async` nor a generator, and calls, in its own
    ///   code and whenever it runs up to there ([`Use::certain`]), an accessor or a memo that
    ///   changes. The possibility only: see [`Changes::Shown`];
    /// - [`Changes::Never`] ([`Never::Setterless`]): a plain signal whose setter nothing names,
    ///   `const [mode] = createSignal("dark")`;
    /// - [`Changes::NotShown`] otherwise: a memo over a store's member, over a prop, over
    ///   another module's accessor, or given a function by name (`createMemo(() => true)`,
    ///   `createMemo(() => untrack(on))` and `createMemo(() => flag && on())` too), a deferred
    ///   value (`createDeferred`), a projection (`createProjection`), a derived signal or a store
    ///   without a used setter, and anything in an opaque module.
    ///
    /// [`Never::Inert`] is [`Calls::never`]'s alone: this answer is [`Changes::Shown`] there.
    pub fn changes(&self, symbol: SymbolId) -> Changes {
        if self.opaque {
            return Changes::NotShown(Unshown::Opaque);
        }
        if let Some(&writer) = self.changing.get(&symbol) {
            return Changes::Shown(writer);
        }
        if self.setterless.contains(&symbol) {
            return Changes::Never(Never::Setterless);
        }
        Changes::NotShown(match self.tracked.get(&symbol) {
            Some(Tracked::Accessor | Tracked::Store) => Unshown::Unwritten,
            Some(Tracked::Memo) => Unshown::Unread,
            Some(Tracked::Props) | None => Unshown::Untracked,
        })
    }

    /// Whether `symbol` is proven never to change: [`Calls::changes`]'s [`Changes::Never`], or
    /// [`Never::Inert`], the accessor of a plain signal that [`Calls::changes`] answers
    /// [`Changes::Shown`] for and that never changes all the same, because no use of its setter
    /// that can run may write another value:
    ///
    /// - the signal is a proven `createSignal` given a value, never a function
    ///   ([`PrimitiveCall::value_first`]: a derived signal changes with what its function
    ///   reads, whatever its setter does), its setter bound in the tuple and named at least
    ///   once; never `createOptimistic`, `createStore` or `createOptimisticStore`;
    /// - every use of its setter (called, passed on, exported, aliased: any use, followed or not)
    ///   sits in a function [`may_run`](self) rules out (the module's code and the creators of
    ///   the signals and stores, then what escapes, what the host schedules, and what a site in
    ///   a function that may run runs; never a function nothing reaches, nor one only such a
    ///   function reaches), or is a direct call that writes the value the signal holds: the
    ///   signal is given one primitive literal and no options, and the call gives the setter,
    ///   as its only argument, a literal of the same text (`createSignal(false)`, `set(false)`;
    ///   Solid's default `equals` is `===`).
    ///
    /// A setter use in code the constants never run (a dead branch, after a `return`) is not
    /// ruled out (#173). A proof, so any reader may rest on it; but a reader whose subject is
    /// more than one direct read of the accessor (an early return whose test is `a()`, a
    /// snapshot of exactly `a()`) does not ask: every other reader, memos and evaluation
    /// included, keeps [`Calls::changes`], so a read proven never to change never hides a read
    /// beside or behind it while the facts summarise an expression by its first witness (#166).
    /// [`Never::Inert`] is found on the first question (one pass over the functions and sites,
    /// one over the plain signals' setters' uses: linear); constant time after.
    pub fn never(&self, symbol: SymbolId) -> Option<Never> {
        match self.changes(symbol) {
            Changes::Never(never) => Some(never),
            Changes::Shown(Writer::Setter(_))
                if !self.plain_signals.is_empty()
                    && self
                        .inert
                        .get_or_init(|| self.find_inert())
                        .contains(&symbol) =>
            {
                Some(Never::Inert)
            }
            Changes::Shown(_) | Changes::NotShown(_) => None,
        }
    }

    /// Whether [`Calls::never`] may answer [`Never::Inert`] for `symbol`: the accessor of a
    /// plain signal [`Calls::changes`] answers [`Changes::Shown`] for, its setter's uses not
    /// looked at yet. Constant time, and never the pass over the module: a reader that needs
    /// the proof asks [`Calls::never`] where it is about to rest on it (#207).
    pub fn may_be_inert(&self, symbol: SymbolId) -> bool {
        matches!(self.changes(symbol), Changes::Shown(Writer::Setter(_)))
            && self.plain_signals.contains(&symbol)
    }

    /// Whether `symbol` is a plain signal's accessor: a proven `createSignal` given a value,
    /// never a function, its accessor bound in the tuple as a plain `const`. A call of it reads
    /// that signal and no other source, and runs no code of the module's (a derived signal's
    /// runs its function; a memo's, an optimistic signal's, are not this); its value is
    /// computed from nothing else. What is computed from it is another matter: a computation
    /// that calls it tracks it, so a memo over it, or a prop whose getter reads it, is fresh
    /// there too. Constant time.
    pub fn plain(&self, symbol: SymbolId) -> bool {
        !self.opaque && (self.plain_signals.contains(&symbol) || self.setterless.contains(&symbol))
    }

    /// Whether the accessor `getter` is a plain signal's given a primitive literal first:
    /// [`Calls::held`] answers once [`Calls::never`] proves it never changes. Constant time.
    pub fn holds_literal(&self, getter: SymbolId) -> bool {
        !self.opaque && self.held.contains_key(&getter)
    }

    /// What every call of the accessor `getter` returns, when the module proves it: a plain
    /// signal proven never to change ([`Calls::never`]: [`Never::Setterless`] or
    /// [`Never::Inert`]) whose first argument is a primitive literal written as such
    /// (`createSignal(false)`, `createSignal(0, { name })`: a boolean, a number, a string,
    /// `null`). Nothing writes it another value, so every read returns that literal. The
    /// grant tier of the proof (research 2.2: only `Never` may fold): a reader may decide a
    /// branch by it, and then must keep the read itself as what it is (a read of a source that
    /// does not change), so that only the branch it decides moves. Constant time after
    /// [`Calls::never`].
    pub fn held(&self, getter: SymbolId) -> Option<Held> {
        let held = self.held.get(&getter).copied()?.held()?;
        self.never(getter).map(|_| held)
    }

    /// What every value a call of `symbol` returns shares, when the module knows each value
    /// it can return ([`Range`]); constant time:
    ///
    /// - a plain signal's accessor (a proven `createSignal` given a value, never a function,
    ///   its tuple destructured into `const`s nothing writes) whose first argument is a
    ///   primitive literal written as such (`createSignal(1)`, options too: none changes what
    ///   it holds), and every use of whose setter, wherever it is (run or not), is a direct call
    ///   (not `new`, not tagged, no spread) given exactly one argument: a primitive literal, or
    ///   an arrow (not `async`) whose expression body is one (an updater: Solid 2.0.4's setter
    ///   calls a function with the value held and writes what it returns). Any other use (passed
    ///   on, exported, aliased, `.call`, another argument) leaves the values unknown. A setter
    ///   nothing names writes nothing;
    /// - a memo's accessor (a proven `createMemo` given only an arrow, not `async`, written in
    ///   place: no options, so no `loadingValue`) whose expression body is a primitive literal,
    ///   or a call with no argument of such a plain signal's accessor: what it returns is the
    ///   memo's value.
    ///
    /// A fact about values, not about time: the source may change among them
    /// ([`Calls::changes`] says whether it may). A reader may rest on what the values share
    /// (a test whose truthiness every value settles never decides differently), never on one
    /// value. `None` in an opaque module and for anything else.
    ///
    /// Found on the first question (one pass over the writes, one over each such signal's
    /// setter's uses: linear); constant time after.
    pub fn range(&self, symbol: SymbolId) -> Option<Range> {
        if self.held.is_empty() && self.memos.is_empty() {
            return None;
        }
        self.ranges
            .get_or_init(|| self.find_ranges())
            .get(&symbol)
            .copied()
    }

    /// The sources [`Calls::range`] answers for.
    fn find_ranges(&self) -> FxHashMap<SymbolId, Range> {
        let mut written: FxHashMap<NodeId, Range> = FxHashMap::default();
        for &(node, range) in &self.writes {
            solid_kernel::work::tick();
            written.insert(node, range);
        }
        let mut ranges: FxHashMap<SymbolId, Range> = FxHashMap::default();
        for (&getter, &initial) in &self.held {
            solid_kernel::work::tick();
            let mut range = Some(initial);
            if let Some(&setter) = self.setters.get(&getter) {
                for (_, used) in self.uses(setter) {
                    solid_kernel::work::tick();
                    range = match (range, used.kind) {
                        (Some(range), UseKind::Call { call }) => {
                            written.get(&call).map(|&write| range.join(write))
                        }
                        _ => None,
                    };
                    if range.is_none() {
                        break;
                    }
                }
            }
            if let Some(range) = range {
                ranges.insert(getter, range);
            }
        }
        // A memo returning a literal, or a plain signal's read whose values are known.
        for &(memo, returned) in &self.memos {
            solid_kernel::work::tick();
            let range = match returned {
                Returned::Literal(range) => Some(range),
                Returned::Read(getter) => self
                    .held
                    .contains_key(&getter)
                    .then(|| ranges.get(&getter).copied())
                    .flatten(),
            };
            if let Some(range) = range {
                ranges.insert(memo, range);
            }
        }
        ranges
    }

    /// The functions nothing may run however their holder runs ([`Never::Inert`]): a member of
    /// an object literal or a class body whose binding has no use (nothing reaches the object
    /// or the class: no read, call, `new`, export, alias, `typeof`), and a timer callback whose
    /// handle's only use is the clear right after its registration. Asked by
    /// [`Calls::find_inert`] alone; one pass over each list.
    fn dormant(&self) -> Vec<FnId> {
        let Dormant {
            members,
            classes,
            cleared,
        } = &self.dormant;
        let mut dormant = Vec::new();
        for &(node, symbol) in members {
            solid_kernel::work::tick();
            if self.uses(symbol).is_empty()
                && let Some(&id) = self.by_node.get(&node)
            {
                dormant.push(id);
            }
        }
        for &(id, symbol) in classes {
            solid_kernel::work::tick();
            if self.uses(symbol).is_empty() {
                dormant.push(id);
            }
        }
        for &(callback, handle, clear) in cleared {
            solid_kernel::work::tick();
            if let [(_, used)] = self.uses(handle)
                && used.kind
                    == (UseKind::Argument {
                        call: clear,
                        index: 0,
                    })
                && let Some(&id) = self.by_node.get(&callback)
            {
                dormant.push(id);
            }
        }
        dormant
    }

    /// The plain signals [`Never::Inert`] holds of ([`Calls::never`]).
    fn find_inert(&self) -> FxHashSet<SymbolId> {
        let creators = self
            .primitives
            .values()
            .filter_map(|call| (call.proven && call.setter.is_some()).then_some(call.from));
        let live = may_run(
            &self.functions,
            &self.runs,
            &self.sites,
            &self.out,
            &self.out_at,
            &self.dormant(),
            creators,
        );
        let mut inert = FxHashSet::default();
        for &getter in &self.plain_signals {
            solid_kernel::work::tick();
            let Some(&setter) = self.setters.get(&getter) else {
                continue;
            };
            if !self.uses(setter).iter().any(|(_, used)| {
                solid_kernel::work::tick();
                live[used.from.index()] && !self.unchanged.contains(&used.span.start)
            }) {
                inert.insert(getter);
            }
        }
        inert
    }

    /// The setter bound beside `getter` in a proven signal's or store's tuple (`const [n, setN]
    /// = createSignal(0)`, `createOptimistic`, `createStore`, `createOptimisticStore`; each a
    /// plain `const`): what writes the source `getter` reads. Nothing in an opaque module.
    /// Constant time.
    pub fn setter(&self, getter: SymbolId) -> Option<SymbolId> {
        if self.opaque {
            return None;
        }
        self.setters.get(&getter).copied()
    }

    /// Every setter [`Calls::setter`] answers. Nothing in an opaque module.
    pub fn setters(&self) -> impl Iterator<Item = SymbolId> + '_ {
        self.setters.values().copied().filter(|_| !self.opaque)
    }

    /// The primitive call at `call` (a `CallExpression`'s node), proven or candidate
    /// ([`PrimitiveCall::proven`]).
    pub fn primitive(&self, call: NodeId) -> Option<&PrimitiveCall> {
        self.primitives.get(&call)
    }

    pub fn primitive_calls(&self) -> impl Iterator<Item = (NodeId, &PrimitiveCall)> {
        self.primitives.iter().map(|(node, call)| (*node, call))
    }

    /// The Solid component the JSX element at `element` (a `JSXElement`'s node) renders, when it
    /// is proven: its tag is the binding of a value import of that component from `solid-js` or
    /// `@solidjs/web`, under any local name (`import { For as List }`), or a member of a
    /// namespace import of one of them written directly (`<S.For>`), the host attests the
    /// specifier Solid 2.0.4's ([`Host::resolves`]) and the module is not opaque. `None` for
    /// every other tag: an unbound built-in (the compiler imports it from the configured
    /// runtime, which the facts do not know), a local alias (`const List = For`), a re-export,
    /// a type-only import, another module's export of the same name. Constant time.
    pub fn component(&self, element: NodeId) -> Option<SolidComponent> {
        self.components.get(&element).copied()
    }

    /// Every function literal given a role by a proven primitive call or a proven setter
    /// ([`Role`]), with the call. Render sites (own-binding tags) are not listed: see
    /// [`Calls::sites`] and [`Calls::rendered`].
    pub fn callbacks(&self) -> impl Iterator<Item = (FnId, Role, NodeId)> + '_ {
        self.callbacks.iter().copied()
    }

    /// When `id` runs, relative to the function it is written in, and whether code outside the
    /// module can run it (FACTS2 S; see the module documentation, "When a function runs").
    /// Constant time.
    pub fn runs(&self, id: FnId) -> Runs {
        self.runs[id.index()]
    }

    /// The reactive sources ([`Calls::tracked`], by their binding) that code outside this
    /// module may read: the source, or a function whose code reads it, leaves the module. One
    /// pass over the functions, the sites and the uses: linear. Empty in an opaque module (no
    /// source is tracked there).
    ///
    /// - **Handed out**, a function code outside the module may run, under its caller's
    ///   listener: one that escapes ([`FnInfo::escape`]) but not only by Solid's role
    ///   ([`Escape::Exposed`]: a computation's own function tracks for itself), by being
    ///   `async` alone ([`Escape::Deferred`]), or as a native element's event handler or
    ///   inserted child (JSX, run by the DOM or a render effect of Solid's); one a site in a
    ///   foreign component's props runs ([`Site::props`]); and every function those run through
    ///   a synchronous site ([`Timing::Sync`]: a call; a computation's function, run under its
    ///   own listener, is not followed).
    /// - **Escaped**, a source: any use of it (or of a plain alias of it) in a handed-out
    ///   function other than the one that declares it (run again, that one declares a new
    ///   source: a component's props or own signal), but in a component's props, which the
    ///   compiler's getter reads, not that function's run; in a foreign component's props
    ///   ([`Use::props`]), unless the receiver is a function of the module's whose props
    ///   parameter is a tracked one ([`Tracked::Props`]): then the source escapes when that
    ///   parameter does (a fixpoint, linear: each parameter once); passed as an argument,
    ///   exported, stored, returned, spread or otherwise used ([`UseKind::Other`]), given to
    ///   JSX, aliased by a binding that is not plain, or written. An accessor's call passes a
    ///   value, not the source.
    /// - **Members passed on** ([`UseKind::MemberEscape`] but an operand, [`Use::operand`]: an
    ///   argument, an initializer, a return value, an element, a spread): a store's member may
    ///   be a nested proxy (`register(st.list)`), so the store escapes. A prop's member value
    ///   is no reader of the props (`fetch(props.url)` keeps them), but it may be a store's
    ///   proxy the module put there: a store (or props object) whose value or member is placed
    ///   in a local component's props escapes when that component's props pass a member on, or
    ///   escape (the same fixpoint).
    ///
    /// The answer also holds the sources each memo's function reads ([`Escapes::feeds`]): code
    /// outside the module that reads a memo (or a memo it creates) subscribes its caller to
    /// what that memo's function read, which an escape of the source itself does not show.
    pub fn escaped_sources(&self, scoping: &Scoping) -> Escapes {
        let mut escapes = Escapes::default();
        if self.opaque || self.tracked.is_empty() {
            return escapes;
        }
        let mut escaped = FxHashSet::default();
        let count = self.functions.len();
        let mut handed = vec![false; count];
        let mut queue: Vec<FnId> = Vec::new();
        for (index, function) in self.functions.iter().enumerate() {
            solid_kernel::work::tick();
            let id = FnId(index as u32);
            let escapes = match function.escape {
                None | Some(Escape::Exposed | Escape::Deferred) => false,
                Some(Escape::Jsx) => !matches!(
                    self.runs[index].when,
                    When::Scheduled(Scheduled::Handler | Scheduled::Inserted)
                ),
                Some(_) => true,
            };
            if escapes || self.sites(id).iter().any(|site| site.props) {
                handed[index] = true;
                queue.push(id);
            }
        }
        while let Some(id) = queue.pop() {
            solid_kernel::work::tick();
            for site in self.sites_from(id) {
                solid_kernel::work::tick();
                if site.kind.timing() == Timing::Sync && !handed[site.to.index()] {
                    handed[site.to.index()] = true;
                    queue.push(site.to);
                }
            }
        }
        // The function each source is declared in, on first need.
        let mut declared: FxHashMap<SymbolId, FnId> = FxHashMap::default();
        // Each component's tracked props parameter, by function.
        let mut parameters: FxHashMap<FnId, SymbolId> = FxHashMap::default();
        for (&symbol, &tracked) in &self.tracked {
            solid_kernel::work::tick();
            if tracked == Tracked::Props {
                parameters.insert(self.enclosing(scoping.symbol_span(symbol).start), symbol);
            }
        }
        // The sources a props parameter's escape takes with it.
        let mut follows: FxHashMap<SymbolId, Vec<SymbolId>> = FxHashMap::default();
        // The stores and props objects whose values or members a props parameter's members
        // passed on take with them.
        let mut member_follows: FxHashMap<SymbolId, Vec<SymbolId>> = FxHashMap::default();
        // The stores and props objects a member of which is passed on.
        let mut members_out: Vec<SymbolId> = Vec::new();
        for &(symbol, used) in &self.uses {
            solid_kernel::work::tick();
            let root = self.canonical(symbol);
            if !self.tracked.contains_key(&root) {
                continue;
            }
            let handed_out = handed[used.from.index()]
                && *declared
                    .entry(root)
                    .or_insert_with(|| self.enclosing(scoping.symbol_span(root).start))
                    != used.from;
            // In a component's props: the receiver's props parameter, when the module has it.
            let received = || {
                used.receiver
                    .and_then(|tag| self.bound(tag))
                    .and_then(|function| parameters.get(&function).copied())
            };
            let object = matches!(
                self.tracked.get(&root),
                Some(Tracked::Store | Tracked::Props)
            );
            // The value (or a member's value) is kept by whoever receives it.
            let kept = !matches!(
                used.kind,
                UseKind::Typeof | UseKind::Call { .. } | UseKind::Member { .. }
            ) && !used.operand;
            let out = match used.kind {
                UseKind::Typeof => false,
                // Read by the getter the compiler hands the receiver, not by `from`'s run.
                _ if used.props => match received() {
                    Some(parameter) if parameter != root => {
                        follows.entry(parameter).or_default().push(root);
                        if object && kept {
                            member_follows.entry(parameter).or_default().push(root);
                        }
                        false
                    }
                    Some(_) => false,
                    None => true,
                },
                _ if handed_out => true,
                UseKind::Argument { .. }
                | UseKind::Export
                | UseKind::Other
                | UseKind::JsxAttribute
                | UseKind::Tag { .. }
                | UseKind::Write => true,
                UseKind::Alias(alias) => self.canonical(alias) != root,
                UseKind::MemberEscape => {
                    if object && kept {
                        members_out.push(root);
                    }
                    false
                }
                UseKind::Call { .. } | UseKind::Member { .. } | UseKind::MethodCall => false,
            };
            if out {
                escaped.insert(root);
            }
        }
        // The fixpoint: an escaped source's members leave too; a store whose members leave
        // escapes; each follows its edges. Each symbol is entered once per set.
        enum Out {
            Escaped(SymbolId),
            Members(SymbolId),
        }
        let mut queue: Vec<Out> = escaped.iter().map(|&symbol| Out::Escaped(symbol)).collect();
        queue.extend(members_out.into_iter().map(Out::Members));
        escaped.clear();
        let mut members: FxHashSet<SymbolId> = FxHashSet::default();
        let edges = |map: &FxHashMap<SymbolId, Vec<SymbolId>>, symbol: SymbolId| {
            map.get(&symbol).map_or(&[][..], Vec::as_slice).to_vec()
        };
        while let Some(out) = queue.pop() {
            solid_kernel::work::tick();
            match out {
                Out::Escaped(symbol) => {
                    if escaped.insert(symbol) {
                        queue.push(Out::Members(symbol));
                        for source in edges(&follows, symbol) {
                            solid_kernel::work::tick();
                            queue.push(Out::Escaped(source));
                        }
                    }
                }
                Out::Members(symbol) => {
                    if members.insert(symbol) {
                        if self.tracked.get(&symbol) == Some(&Tracked::Store) {
                            queue.push(Out::Escaped(symbol));
                        }
                        for source in edges(&member_follows, symbol) {
                            solid_kernel::work::tick();
                            queue.push(Out::Members(source));
                        }
                    }
                }
            }
        }
        escapes.fed = self.fed_sources(&handed, &escaped, &parameters);
        escapes.escaped = escaped;
        escapes
    }

    /// The sources a memo's function reads, each with that function ([`Escapes::feeds`]), of
    /// the memos code outside the module may reach (read, or create and read): a memo written
    /// in place whose value no plain binding holds (`api.use(createMemo(fn))`), one whose
    /// binding escapes (`escaped`), one created in a function handed out (`handed`), or one
    /// that a memo's function or a component's props read (any memo's: a superset). A source
    /// is fed by a memo when a use of it (or of a plain alias of it) sits in that memo's
    /// function written in place, or in a function it runs through a synchronous site
    /// ([`Timing::Sync`]: a call); or in a local component's props (the getter the compiler
    /// makes runs wherever the receiver reads it) whose parameter a memo's function uses, or
    /// that are passed on or are not a tracked parameter's (any memo, then). An effect's
    /// function is no memo's: nothing reads an effect. Two passes over the callbacks, the sites
    /// and the uses (all the memos, then the reachable ones): linear.
    fn fed_sources(
        &self,
        handed: &[bool],
        escaped: &FxHashSet<SymbolId>,
        parameters: &FxHashMap<FnId, SymbolId>,
    ) -> FxHashMap<SymbolId, Feeder> {
        let memos: Vec<(FnId, &PrimitiveCall)> = self
            .callbacks
            .iter()
            .filter(|(_, role, _)| *role == Role::Compute)
            .filter_map(|&(id, _, call)| {
                solid_kernel::work::tick();
                let call = self.primitives.get(&call)?;
                (call.proven && call.primitive == SolidPrimitive::CreateMemo).then_some((id, call))
            })
            .collect();
        if memos.is_empty() {
            return FxHashMap::default();
        }
        let all = self.feeders(memos.iter().map(|(id, _)| *id), parameters);
        let reachable = memos.iter().filter_map(|&(id, call)| {
            let open = match call.getter.or(call.result) {
                None => true,
                Some(binding) => {
                    let binding = self.canonical(binding);
                    escaped.contains(&binding)
                        || handed[call.from.index()]
                        || all.contains_key(&binding)
                }
            };
            open.then_some(id)
        });
        self.feeders(reachable, parameters)
    }

    /// The sources the functions `memos` (memos' functions) read ([`Calls::fed_sources`]).
    fn feeders(
        &self,
        memos: impl Iterator<Item = FnId>,
        parameters: &FxHashMap<FnId, SymbolId>,
    ) -> FxHashMap<SymbolId, Feeder> {
        let mut labels: Vec<Option<Feeder>> = vec![None; self.functions.len()];
        let mut queue: Vec<FnId> = Vec::new();
        let label = |labels: &mut Vec<Option<Feeder>>, id: FnId, by: Feeder| {
            let at = &mut labels[id.index()];
            let joined = at.map_or(by, |held| held.join(by));
            if *at != Some(joined) {
                *at = Some(joined);
                true
            } else {
                false
            }
        };
        for id in memos {
            solid_kernel::work::tick();
            if label(&mut labels, id, Feeder::One(id)) {
                queue.push(id);
            }
        }
        while let Some(id) = queue.pop() {
            solid_kernel::work::tick();
            let Some(by) = labels[id.index()] else {
                continue;
            };
            for site in self.sites_from(id) {
                solid_kernel::work::tick();
                if site.kind.timing() == Timing::Sync && label(&mut labels, site.to, by) {
                    queue.push(site.to);
                }
            }
        }
        let join = |map: &mut FxHashMap<SymbolId, Feeder>, symbol: SymbolId, by: Feeder| {
            let entry = map.entry(symbol).or_insert(by);
            *entry = entry.join(by);
        };
        // The memos that read each props parameter; any memo when the props are passed on.
        let mut readers: FxHashMap<SymbolId, Feeder> = FxHashMap::default();
        for &(symbol, used) in &self.uses {
            solid_kernel::work::tick();
            let root = self.canonical(symbol);
            if self.tracked.get(&root) != Some(&Tracked::Props) {
                continue;
            }
            if used.props {
                join(&mut readers, root, Feeder::Many);
            } else if let Some(by) = labels[used.from.index()] {
                join(&mut readers, root, by);
            }
        }
        let mut fed: FxHashMap<SymbolId, Feeder> = FxHashMap::default();
        for &(symbol, used) in &self.uses {
            solid_kernel::work::tick();
            let root = self.canonical(symbol);
            if !self.tracked.contains_key(&root) {
                continue;
            }
            if let Some(by) = labels[used.from.index()] {
                join(&mut fed, root, by);
            }
            if used.props {
                let parameter = used
                    .receiver
                    .and_then(|tag| self.bound(tag))
                    .and_then(|function| parameters.get(&function));
                match parameter {
                    Some(parameter) => {
                        if let Some(&by) = readers.get(parameter) {
                            join(&mut fed, root, by);
                        }
                    }
                    None => join(&mut fed, root, Feeder::Many),
                }
            }
        }
        fed
    }

    /// Whether each function can run inside `contexts` (see the module documentation): two
    /// breadth-first passes over the sites, linear in functions and sites.
    pub fn region(&self, contexts: impl IntoIterator<Item = FnId>) -> Region {
        let count = self.functions.len();
        if self.opaque {
            let mut reach = vec![Reach::Unknown; count];
            for context in contexts {
                solid_kernel::work::tick();
                let function = &self.functions[context.index()];
                if !function.deferred && !function.derived {
                    reach[context.index()] = Reach::Yes;
                }
            }
            return Region { reach };
        }
        let mut reach = vec![Reach::No; count];
        let mut queue: Vec<FnId> = Vec::new();
        // An `async` function or a generator runs its code after an `await` or `yield` later:
        // reached synchronously, it is `Unknown`, and so is what it calls.
        let mut later: Vec<FnId> = Vec::new();
        let mut yes: Vec<FnId> = Vec::new();
        // So does a function inside a derived constructor, whose `this` may be uninitialized.
        let mut enter = |reach: &mut Vec<Reach>, queue: &mut Vec<FnId>, id: FnId| {
            let function = &self.functions[id.index()];
            if function.deferred || function.derived {
                later.push(id);
            } else if reach[id.index()] != Reach::Yes {
                reach[id.index()] = Reach::Yes;
                queue.push(id);
                yes.push(id);
            }
        };
        for context in contexts {
            solid_kernel::work::tick();
            enter(&mut reach, &mut queue, context);
        }
        while let Some(id) = queue.pop() {
            solid_kernel::work::tick();
            for site in self.sites_from(id) {
                solid_kernel::work::tick();
                if site.certain && site.kind.timing() == Timing::Sync {
                    enter(&mut reach, &mut queue, site.to);
                }
            }
        }
        let seed = |reach: &mut Vec<Reach>, queue: &mut Vec<FnId>, id: FnId| {
            if reach[id.index()] == Reach::No {
                reach[id.index()] = Reach::Unknown;
                queue.push(id);
            }
        };
        for id in later {
            solid_kernel::work::tick();
            seed(&mut reach, &mut queue, id);
        }
        for (index, function) in self.functions.iter().enumerate() {
            solid_kernel::work::tick();
            if function.escape.is_some() {
                seed(&mut reach, &mut queue, FnId(index as u32));
            }
        }
        // Pulled and later sites run their function whenever something reads it or drains the
        // scheduler, which any code may do; a site in a foreign component's props whenever the
        // component reads them.
        for site in &self.sites {
            solid_kernel::work::tick();
            if site.props || site.kind.timing() != Timing::Sync {
                seed(&mut reach, &mut queue, site.to);
            }
        }
        // What a reached function may run (uncertain sites included).
        queue.extend(yes);
        while let Some(id) = queue.pop() {
            solid_kernel::work::tick();
            for site in self.sites_from(id) {
                solid_kernel::work::tick();
                if reach[site.to.index()] == Reach::No {
                    reach[site.to.index()] = Reach::Unknown;
                    queue.push(site.to);
                }
            }
        }
        Region { reach }
    }

    /// Whether `function` can run inside `context` ([`Calls::region`] of one context; build a
    /// region once to ask about many functions).
    pub fn runs_in(&self, function: FnId, context: FnId) -> Reach {
        self.region([context]).get(function)
    }
}

/// The answer of [`Calls::region`] for every function.
#[derive(Clone, Debug)]
pub struct Region {
    reach: Vec<Reach>,
}

impl Region {
    pub fn get(&self, id: FnId) -> Reach {
        self.reach[id.index()]
    }

    /// The answer for the code at `offset` ([`Calls::enclosing`]).
    pub fn at(&self, calls: &Calls, offset: u32) -> Reach {
        self.get(calls.enclosing(offset))
    }
}

/// What the walk knows of a function from where it is written.
#[derive(Clone, Copy)]
enum Pending {
    /// Bound to a binding (a declarator's, a declaration's or its own name).
    Bound(SymbolId),
    /// The callee of a call (an IIFE) or of `new`: run there.
    Callee {
        call: u32,
    },
    /// Argument `index` (as written) of the recorded call `call`; `direct` when the argument is
    /// the function literal itself (parentheses aside: no wrapper, no variable).
    Argument {
        call: u32,
        index: usize,
        direct: bool,
    },
    /// `export default` of an anonymous function.
    Exported,
    Member,
    /// A JSX attribute's or child's value.
    Jsx,
    /// A native element's event handler (`onClick`, `on:click`): a JSX attribute's value
    /// ([`Escape::Jsx`]) the DOM output binds as a listener ([`Scheduled::Handler`]).
    Handler,
    /// A native element's JSX child (`<p>{() => …}</p>`): a JSX child's value
    /// ([`Escape::Jsx`]) the DOM output inserts with a render effect ([`Scheduled::Inserted`]).
    Inserted,
}

/// What a callee is, as written.
#[derive(Clone)]
enum Callee {
    Symbol(SymbolId),
    /// `ns.name` with `ns` a namespace import: the primitive it names, if any, and whether the
    /// host proves the namespace's specifier ([`Host::resolves`]).
    Namespace(Option<(SolidPrimitive, SolidPackage)>, bool),
    Other,
}

struct CallRecord {
    node: NodeId,
    span: Span,
    from: FnId,
    callee: Callee,
    arguments: usize,
    /// The index of the first spread argument.
    spread: Option<usize>,
    /// The arguments at run time ([`PrimitiveCall::arity`]).
    arity: Option<usize>,
    /// `new`, or a tagged template: never one of Solid's primitives.
    plain: bool,
    /// `new`: the function it runs escapes ([`Escape::Constructed`]).
    construct: bool,
    /// Runs whenever its function runs up to it (not `new`).
    certain: bool,
    /// Its function evaluates everything before this offset before the site runs: the site's
    /// end, or past it when the site sits where code written after it runs first (a
    /// destructuring pattern, whose right-hand side is evaluated first).
    after: u32,
    /// Its first argument is missing or provably not a function ([`not_a_function`]).
    value_first: bool,
    /// Its first argument is the literal `null`.
    null_first: bool,
    /// In a foreign component element's props ([`Site::props`]).
    props: bool,
    /// The callee is an unshadowed global timer (`setTimeout`, `setInterval`,
    /// `requestAnimationFrame`, `requestIdleCallback`: [`Scheduled::Timer`]), `queueMicrotask`
    /// ([`Scheduled::Microtask`]) or, with `new`, an observer ([`Scheduled::Observer`]): the
    /// host runs its first argument later, in that role.
    host: Option<Scheduled>,
    /// Its arguments are primitive ([`function_use::primitive_arguments`]), asked only for a
    /// callee that is an identifier or a one-level member of one.
    primitive: bool,
    /// The callee is `o.k`, `o` an identifier: `k`'s span.
    key: Option<Span>,
    /// Its only argument, when that is a primitive literal written as such (a boolean, a
    /// number, a string, `null`, a big integer; no parentheses): what an equal-value write
    /// compares by its text ([`Never::Inert`]).
    literal: Option<Span>,
    /// What its first argument holds, when that is a primitive literal written as such
    /// ([`Calls::held`], [`Calls::range`]).
    first: Option<Range>,
    /// What its first argument returns, when that is an arrow (not `async`) whose body is one
    /// expression ([`Returned`]: an updater given to a setter, a memo's function).
    returns: Option<Returned>,
}

struct RawUse {
    symbol: SymbolId,
    used: Use,
    /// The recorded call of a [`UseKind::Argument`] or [`UseKind::Call`].
    link: Option<u32>,
}

/// `const <pattern> = <call>`: the bindings it declares.
struct Declared {
    call: NodeId,
    first: Option<SymbolId>,
    second: Option<SymbolId>,
    whole: Option<SymbolId>,
    /// `[a, b] = call(…)`, `[, b] = …` or `[a] = …`: an array pattern of at most two
    /// identifiers, no default, no rest, no hole but a leading one (`const`: checked at the end).
    standard: bool,
}

/// Where a declarator initializes its bindings.
#[derive(Clone, Copy)]
struct Declarator {
    end: u32,
    function: FnId,
    /// It runs whenever its function runs up to it, outside any `switch`.
    certain: bool,
    /// Inside a `try` block: a statement before it may throw and resume after the `try`, where
    /// a `var` it declares is still `undefined` (a `let` or `const` is out of scope there).
    tried: bool,
}

/// The control flow around the walk's position, in its function.
#[derive(Clone, Copy, Default)]
struct Flow {
    /// Inside so many branches, loops, short-circuits, defaults or JSX.
    uncertain: u32,
    /// A `return`, `throw`, `break` or `continue` came earlier.
    jumped: bool,
    /// Inside so many `switch` statements.
    switches: u32,
    /// Inside so many `try` blocks (not their `catch` or `finally`).
    tries: u32,
    /// Inside the props or children of so many component elements that are not Solid's own
    /// control flow ([`Site::props`]).
    props: u32,
    /// Directly among the JSX children of a trusted `Switch`
    /// ([`SolidComponent::reads_children_props`]), or of a fragment
    /// there, not inside `{…}`, where a `Match` is
    /// read by `Switch`'s memo; anywhere else a `Match` hands its props to whoever holds it.
    switch_children: bool,
    /// Directly among the JSX children of a native element, or of trusted control flow there
    /// (a fragment's included; not inside `{…}`), where only the element's `insert` holds the
    /// value. Anywhere else the value of a `Show`, `Switch` or fragment `{…}` (a memo's
    /// accessor) may reach another module, whose cleanup can read it while an owner is disposed
    /// in a flush, so the memo recomputes with the guard down (merge gate 5, B7).
    contained: bool,
    /// The code of the function (and of the class bodies it defines) up to this offset runs
    /// before the walk's position, which may be earlier (0: none). Inside a destructuring
    /// pattern: its declarator's or assignment's end, whose right-hand side is evaluated first.
    /// Inside a class body with a computed key or a member decorator: the class's end, whose
    /// keys and decorators are evaluated before any static initializer, wherever written.
    runs_after: u32,
}

impl Flow {
    fn certain(self) -> bool {
        self.uncertain == 0 && !self.jumped
    }
}

struct Walk<'s> {
    scoping: &'s Scoping,
    imports: &'s Imports,
    /// The module's text: object keys are matched by it ([`function_use`]).
    source: &'s str,
    /// The positions [`function_use`] reads that a use's kind does not tell apart.
    recorder: function_use::Recorder,
    /// A script, not a module: its top-level bindings are shared with other scripts.
    script: bool,
    host: Host,
    functions: Vec<FnInfo>,
    /// Each function's pending role, by `FnId` (none for the module and classes).
    roles: Vec<[Option<Pending>; 2]>,
    stack: Vec<FnId>,
    /// The enclosing functions' flows.
    flows: Vec<Flow>,
    flow: Flow,
    /// Function nodes not entered yet, with what their parent knows.
    pending: FxHashMap<NodeId, Pending>,
    /// References already classified by their parent.
    classified: Vec<bool>,
    uses: Vec<RawUse>,
    /// Each decorator's start and the class it decorates (or whose member or parameter it
    /// decorates): it runs, and may throw, where that class is defined.
    decorators: Vec<(FnId, u32)>,
    /// Each parameter's and catch binding's end of its parameter (or catch parameter): it is
    /// initialized there, and a read before (from an earlier or its own parameter's
    /// initializer, or a closure created there) may throw a TDZ error.
    parameters: FxHashMap<SymbolId, u32>,
    calls: Vec<CallRecord>,
    /// [`Calls::writes`].
    writes: Vec<(NodeId, Range)>,
    /// [`Calls::values`].
    values: kinds::Values,
    /// Each JSX element whose tag names one of Solid's components by import
    /// ([`Walk::solid_component`]), with whether the host resolves its specifier.
    components: Vec<(NodeId, SolidComponent, bool)>,
    /// The tags (indexes into `uses`, ascending) written in a foreign component element's
    /// props ([`Site::props`]).
    props_tags: Vec<u32>,
    /// The uses (indexes into `uses`, ascending) that are a native element's event handler
    /// attribute's whole value (`onClick={select}`): the DOM output binds the binding's
    /// function as a listener.
    handler_uses: Vec<u32>,
    /// 1 when the element whose opening element the walk enters next is a foreign component
    /// ([`Walk::foreign`]), computed once by `visit_jsx_element`.
    opening_foreign: u32,
    /// The tag binding of the foreign component element whose opening element the walk enters
    /// next, with [`Walk::opening_foreign`].
    opening_receiver: Option<SymbolId>,
    /// The tag binding of the innermost foreign component element the walk is in the props or
    /// children of ([`Use::receiver`]).
    receiver: Option<SymbolId>,
    declared: Vec<Declared>,
    declarators: FxHashMap<SymbolId, Declarator>,
    /// Member expressions whose value is only read where it ends.
    pure: FxHashSet<NodeId>,
    /// Member expressions whose value a conversion consumes ([`Walk::mark_operand`]).
    operands: FxHashSet<NodeId>,
    /// The member chain being classified is an operand ([`Use::operand`]).
    operand: bool,
    /// Walking the object of a member expression that is itself a member chain: its root is
    /// classified by the outermost member already.
    in_chain: bool,
    /// Bindings initialized with a data literal, and its shape ([`Walk::data_shape`]).
    data: FxHashMap<SymbolId, Shape>,
    /// The member writes that keep data closed ([`Walk::plain_write`]), by the start of the
    /// written chain's root identifier.
    plain_writes: FxHashSet<u32>,
    /// How many members lead to the value of each member chain that is passed on
    /// ([`UseKind::MemberEscape`]) or whose method is called ([`UseKind::MethodCall`]: the
    /// receiver's), by the start of the chain's root identifier.
    depths: FxHashMap<u32, u32>,
    /// The own objects and functions of each data literal that holds one ([`KeyIndex`]).
    keyed: FxHashMap<SymbolId, KeyIndex>,
    /// The chains passed on or whose method is called whose static keys, followed through
    /// their root's data literal, reach none of its own objects or functions
    /// ([`KeyIndex::hands_out_own`]), by the start of the chain's root identifier.
    keyed_safe: FxHashSet<u32>,
    /// Each function's first parameter, when it is a plain identifier.
    first_parameters: Vec<(SymbolId, FnId)>,
    /// The template of the tagged template being walked.
    tagged_quasi: Option<NodeId>,
    eval: bool,
    by_node: FxHashMap<NodeId, FnId>,
    /// Functions without a body.
    bodiless: FxHashSet<FnId>,
    bodiless_nodes: FxHashSet<NodeId>,
    /// The constructors of classes with `extends` ([`FnInfo::derived`]).
    derived_constructors: FxHashSet<NodeId>,
    /// Each function's pre-order end: its descendants are the ids from it up to this, exclusive.
    ends: Vec<u32>,
    /// Whether each function's parameters are plain identifiers without defaults: binding them
    /// to no arguments cannot throw.
    simple: Vec<bool>,
    /// Each timer callback written in place whose registration (`const t = setTimeout(cb)`) is
    /// the statement right before its clear (`clearTimeout(t);`): the callback's node, the
    /// handle's binding and the clear's call ([`Walk::straight_line`]).
    cleared: Vec<(NodeId, SymbolId, NodeId)>,
    /// Each direct call of a binding given one primitive literal (`setB(1);`) that a run of such
    /// statements of the same binding follows right after, by its node: the run's last literal
    /// ([`Walk::straight_line`]).
    reverted: FxHashMap<NodeId, Span>,
    /// The run of such calls [`Walk::straight_line`] is in (reused).
    run: Vec<NodeId>,
    /// The object literal a plain `const` binding is initialized with, until the walk enters it.
    sealing: Option<(NodeId, SymbolId)>,
    /// The functions written as a member of an object literal that only a plain `const` binding
    /// holds (`const o = { get v() {…} }`): the function's node and the binding.
    members: Vec<(NodeId, SymbolId)>,
    /// The class bodies of class declarations whose definition runs none of their code (no
    /// static block or static initializer, no computed key, no decorator, no `extends`), and
    /// their binding.
    classes: Vec<(FnId, SymbolId)>,
}

/// What the walk found that may hold a function nothing runs ([`Calls::dormant`]).
#[derive(Debug, Default)]
struct Dormant {
    /// The functions written as a member of an object literal that only a plain `const`
    /// binding holds, and the binding ([`Walk::members`]).
    members: Vec<(NodeId, SymbolId)>,
    /// The class bodies whose definition runs none of their code, and their binding
    /// ([`Walk::classes`]).
    classes: Vec<(FnId, SymbolId)>,
    /// Each timer callback cleared by the statement right after its registration: the
    /// callback, the handle and the clear's call ([`Walk::cleared`]).
    cleared: Vec<(NodeId, SymbolId, NodeId)>,
}

/// Whether `class` evaluates code of its body before its static initializers wherever written:
/// a computed key, or a decorator on a member or a member's parameter.
fn evaluates_keys_first(class: &Class<'_>) -> bool {
    class.body.body.iter().any(|element| {
        element.computed()
            || match element {
                ClassElement::MethodDefinition(method) => {
                    !method.decorators.is_empty()
                        || method
                            .value
                            .params
                            .items
                            .iter()
                            .any(|item| !item.decorators.is_empty())
                }
                ClassElement::PropertyDefinition(property) => !property.decorators.is_empty(),
                ClassElement::AccessorProperty(property) => !property.decorators.is_empty(),
                _ => false,
            }
    })
}

/// `expression` without parentheses and TypeScript wrappers: what the runtime evaluates.
fn strip<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        solid_kernel::work::tick();
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            Expression::TSInstantiationExpression(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

fn function_node(expression: &Expression<'_>) -> Option<NodeId> {
    match strip(expression) {
        Expression::FunctionExpression(function) => Some(function.node_id()),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
        _ => None,
    }
}

/// The functions that may run ([`Never::Inert`]): the module's code, and each of `creators`
/// (the functions that create a signal or a store with a setter, and the functions they are
/// written in: whether a source changes is asked of a source that exists, so its creator ran);
/// then, once the function a function is written in may run (it exists only after its holder's
/// code reached it), one that escapes, that is scheduled ([`When::Scheduled`]: by the host or
/// in a role of Solid's), that is no plain function (a class body), or that a site in a
/// function that may run runs; but neither a member (a method, a getter, a setter, a class
/// body) only a binding nothing uses holds, nor a timer callback cleared right after its
/// registration (`dormant`: [`Calls::dormant`]), unless a site runs it. A function no such path
/// reaches (a declaration nothing uses, one called only from such a function, a component
/// nothing renders, a getter of an object nothing reads, a class nothing constructs) never
/// runs. Code a branch the
/// constants never take is not ruled out here. One pass over the functions and the sites:
/// linear.
fn may_run(
    functions: &[FnInfo],
    runs: &[Runs],
    sites: &[Site],
    out: &[u32],
    out_at: &[u32],
    dormant: &[FnId],
    creators: impl Iterator<Item = FnId>,
) -> Vec<bool> {
    let count = functions.len();
    // The functions written in each (a counting sort by holder).
    let mut children_at = vec![0u32; count + 1];
    for function in functions {
        solid_kernel::work::tick();
        if let Some(parent) = function.parent {
            children_at[parent.index() + 1] += 1;
        }
    }
    for index in 0..count {
        solid_kernel::work::tick();
        children_at[index + 1] += children_at[index];
    }
    let mut fill = children_at.clone();
    let mut children = vec![FnId::MODULE; children_at[count] as usize];
    for (index, function) in functions.iter().enumerate() {
        solid_kernel::work::tick();
        if let Some(parent) = function.parent {
            let slot = &mut fill[parent.index()];
            children[*slot as usize] = FnId(index as u32);
            *slot += 1;
        }
    }
    let mut called: Vec<bool> = functions
        .iter()
        .zip(runs)
        .map(|(function, runs)| {
            function.kind != FunctionKind::Function
                || function.escape.is_some()
                || matches!(runs.when, When::Scheduled(_))
        })
        .collect();
    // What escapes only into a holder nothing reaches, or into a timer cleared at once, is not
    // run that way (a site that runs it still does).
    for &id in dormant {
        solid_kernel::work::tick();
        called[id.index()] = false;
    }
    // A creator and its holders, each once (the walk up stops at one already marked).
    let mut created = vec![false; count];
    for creator in creators {
        solid_kernel::work::tick();
        let mut at = Some(creator);
        while let Some(id) = at
            && !created[id.index()]
        {
            solid_kernel::work::tick();
            created[id.index()] = true;
            called[id.index()] = true;
            at = functions[id.index()].parent;
        }
    }
    let mut live = vec![false; count];
    let mut queue: Vec<FnId> = Vec::new();
    let activate = |id: FnId, called: &[bool], live: &mut [bool], queue: &mut Vec<FnId>| {
        if !live[id.index()]
            && called[id.index()]
            && functions[id.index()]
                .parent
                .is_none_or(|holder| live[holder.index()])
        {
            live[id.index()] = true;
            queue.push(id);
        }
    };
    if count > 0 {
        live[0] = true;
        queue.push(FnId::MODULE);
    }
    while let Some(id) = queue.pop() {
        solid_kernel::work::tick();
        let index = id.index();
        for &site in &out[out_at[index] as usize..out_at[index + 1] as usize] {
            solid_kernel::work::tick();
            let to = sites[site as usize].to;
            if !called[to.index()] {
                called[to.index()] = true;
                activate(to, &called, &mut live, &mut queue);
            }
        }
        for &child in &children[children_at[index] as usize..children_at[index + 1] as usize] {
            solid_kernel::work::tick();
            activate(child, &called, &mut live, &mut queue);
        }
    }
    live
}

/// How many arguments `arguments` passes at run time ([`PrimitiveCall::arity`]): one per
/// argument written, and the elements of each spread array literal (through parentheses and
/// type assertions, which do not run), counted again through the array literals spread in it.
/// `None` when anything else is spread, or when a literal has a hole (`[, a]`: left out, its
/// value is read through the prototype chain). Spreading an array literal runs
/// `Array.prototype[Symbol.iterator]`, which the core takes as intact (module documentation).
/// Linear in the literals spread.
fn spread_arity(arguments: &[Argument<'_>]) -> Option<usize> {
    arguments.iter().try_fold(0usize, |count, argument| {
        solid_kernel::work::tick();
        match argument {
            Argument::SpreadElement(spread) => Some(count + spread_length(&spread.argument)?),
            _ => Some(count + 1),
        }
    })
}

/// How many values spreading `expression` gives, when it is an array literal with no hole
/// whose own spreads are such literals again ([`spread_arity`]).
fn spread_length(expression: &Expression<'_>) -> Option<usize> {
    let Expression::ArrayExpression(array) = strip(expression) else {
        return None;
    };
    array.elements.iter().try_fold(0usize, |count, element| {
        solid_kernel::work::tick();
        match element {
            ArrayExpressionElement::Elision(_) => None,
            ArrayExpressionElement::SpreadElement(spread) => {
                Some(count + spread_length(&spread.argument)?)
            }
            _ => Some(count + 1),
        }
    })
}

/// An argument that is a primitive literal written as such (a boolean, a number, a string,
/// `null`, a big integer; no parentheses): what an equal-value write compares by its text
/// ([`Never::Inert`]).
fn primitive_literal(argument: &Argument<'_>) -> Option<Span> {
    match argument {
        Argument::BooleanLiteral(literal) => Some(literal.span),
        Argument::NumericLiteral(literal) => Some(literal.span),
        Argument::StringLiteral(literal) => Some(literal.span),
        Argument::NullLiteral(literal) => Some(literal.span),
        Argument::BigIntLiteral(literal) => Some(literal.span),
        _ => None,
    }
}

/// Whether `expression`'s value is provably not a function: a literal, a template, an object or
/// array literal, or a unary or binary operation (whose result is a primitive).
fn not_a_function(expression: &Expression<'_>) -> bool {
    matches!(
        strip(expression),
        Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::ObjectExpression(_)
            | Expression::ArrayExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
    )
}

/// `expression` without parentheses (and nothing else).
fn unparenthesized<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    while let Expression::ParenthesizedExpression(inner) = expression {
        expression = &inner.expression;
    }
    expression
}

/// The function literal `expression` is, parentheses aside.
fn literal_node(expression: &Expression<'_>) -> Option<NodeId> {
    match unparenthesized(expression) {
        Expression::FunctionExpression(function) => Some(function.node_id()),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
        _ => None,
    }
}

/// What a data literal holds ([`Walk::data_shape`]).
#[derive(Clone, Copy, Debug)]
struct Shape {
    /// The deepest level whose value may be an object (the binding's own value is level 0;
    /// `{ a: { b: 1 } }` holds one at level 1): a chain deeper than this reads a primitive or
    /// a function.
    objects: u32,
    /// `Object.freeze` of the literal.
    frozen: bool,
    /// It holds a function (an arrow, a function expression, a method) at some level: an
    /// object of its own, whose members (`prototype`, anything defined on it) no level bounds.
    functions: bool,
}

/// A static property key, by its hash ([`Key::of`]): two different keys that collide only
/// make [`KeyIndex::hands_out_own`] decline more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
struct Key(u64);

impl Key {
    fn of(name: &str) -> Key {
        use std::hash::{Hash, Hasher};
        let mut hasher = rustc_hash::FxHasher::default();
        name.hash(&mut hasher);
        Key(hasher.finish())
    }
}

/// An own object or function of a data literal ([`KeyIndex`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Own {
    /// An object or array literal, by its id in the literal.
    Object(u32),
    Function,
    /// Two members of one object under keys of the same hash (or the same key twice).
    Ambiguous,
}

/// The own objects and functions a data literal holds, by their parent object (the root is 0)
/// and key ([`Calls::data`] per key, issue #65 item 1). Only those: a key it does not list
/// holds a primitive, or is no own key (what `Object.prototype` or `Array.prototype` gives,
/// `undefined`). Built in the shape's own pass: one entry per nested object or function.
#[derive(Debug, Default)]
struct KeyIndex {
    children: FxHashMap<(u32, Key), Own>,
    /// An own object or function under a key the index cannot name (a number other than a
    /// whole one up to 2^53, [`index_key`]).
    unkeyed: bool,
}

/// The most static keys [`key_path`] follows: longer chains keep the depth rule.
const MAX_KEY_PATH: usize = 8;

/// A chain's static keys, root first ([`key_path`]).
struct KeyPath {
    keys: [Key; MAX_KEY_PATH],
    len: usize,
}

impl KeyIndex {
    fn insert(&mut self, parent: u32, key: Key, own: Own) {
        solid_kernel::work::tick();
        self.children
            .entry((parent, key))
            .and_modify(|seen| *seen = Own::Ambiguous)
            .or_insert(own);
    }

    /// Whether the chain of static `keys` from the literal's root reads one of its own objects
    /// or functions (`Some(true)`), or leaves them before its end (`Some(false)`: a
    /// primitive, a member of one, a key the literal does not hold, whose value the realm's
    /// intact built-ins give). A chain through a function is its own object at any depth
    /// (`o.f.prototype`), and an ambiguous key is taken as one; `None` when the index cannot
    /// answer. Linear in the keys.
    fn hands_out_own(&self, keys: &[Key]) -> Option<bool> {
        if self.unkeyed {
            return None;
        }
        let mut parent = 0u32;
        for (at, key) in keys.iter().enumerate() {
            solid_kernel::work::tick();
            match self.children.get(&(parent, *key)) {
                None => return Some(false),
                Some(Own::Function | Own::Ambiguous) => return Some(true),
                Some(Own::Object(_)) if at + 1 == keys.len() => return Some(true),
                Some(Own::Object(child)) => parent = *child,
            }
        }
        // No key: the root itself.
        Some(true)
    }
}

/// A numeric key's name, only for a whole number from 0 to 2^53: its decimal digits, which
/// is how JavaScript's `Number::toString` prints it. `None` for any other number (a fraction,
/// an exponent past 2^53): its spelling is not computed here, and a wrong one would name
/// another key (`1000000000000000.25` is the key `"1000000000000000.2"`), so neither a
/// literal's member nor a lookup is keyed by it.
fn index_key(value: f64) -> Option<Key> {
    const MAX_SAFE: f64 = 9_007_199_254_740_992.0;
    (value.fract() == 0.0 && (0.0..=MAX_SAFE).contains(&value))
        .then(|| Key::of(&(value as u64).to_string()))
}

/// A static property key, by its name as `Object.keys` gives it (an identifier, a string, a
/// whole number, [`index_key`]); `None` for a computed key, any other number or a string no
/// `&str` holds.
fn property_key(key: &PropertyKey<'_>) -> Option<Key> {
    match key {
        PropertyKey::StaticIdentifier(key) => Some(Key::of(&key.name)),
        PropertyKey::StaticStringLiteral(key) => key.value.as_str().map(Key::of),
        PropertyKey::StaticNumericLiteral(key) => index_key(key.value),
        _ => None,
    }
}

/// A computed member's key when it is static: a string, a template without substitutions, a
/// whole number ([`index_key`]).
fn computed_key(expression: &Expression<'_>) -> Option<Key> {
    match strip(expression) {
        Expression::StringLiteral(key) => key.value.as_str().map(Key::of),
        Expression::NumericLiteral(key) => index_key(key.value),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => template
            .quasis
            .first()
            .and_then(|quasi| quasi.value.cooked)
            .and_then(|cooked| cooked.as_str())
            .map(Key::of),
        _ => None,
    }
}

/// The static keys from a member chain's root identifier to `expression` (the identifier
/// itself: none), root first; `None` when a link is not a plain static or computed member
/// with a static key (an optional chain, a private field, a computed key of unknown value)
/// or the chain is longer than [`MAX_KEY_PATH`]. Iterative.
fn key_path(expression: &Expression<'_>) -> Option<KeyPath> {
    let mut keys = [Key::default(); MAX_KEY_PATH];
    let mut len = 0;
    let mut expression = strip(expression);
    loop {
        solid_kernel::work::tick();
        let (key, object) = match expression {
            Expression::Identifier(_) => break,
            Expression::StaticMemberExpression(member) => {
                (Key::of(&member.property.name), &member.object)
            }
            Expression::ComputedMemberExpression(member) => {
                (computed_key(&member.expression)?, &member.object)
            }
            _ => return None,
        };
        if len == MAX_KEY_PATH {
            return None;
        }
        keys[len] = key;
        len += 1;
        expression = strip(object);
    }
    keys[..len].reverse();
    Some(KeyPath { keys, len })
}

/// How many member links lead from `expression` down to its chain's root (`o` 0, `o.a[k]` 2;
/// parentheses and TypeScript wrappers aside). Iterative.
fn chain_links(expression: &Expression<'_>) -> u32 {
    let mut links = 0;
    let mut expression = strip(expression);
    loop {
        solid_kernel::work::tick();
        expression = match expression {
            Expression::StaticMemberExpression(member) => strip(&member.object),
            Expression::ComputedMemberExpression(member) => strip(&member.object),
            Expression::PrivateFieldExpression(member) => strip(&member.object),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => strip(&member.object),
                ChainElement::ComputedMemberExpression(member) => strip(&member.object),
                ChainElement::PrivateFieldExpression(member) => strip(&member.object),
                _ => return links,
            },
            _ => return links,
        };
        links += 1;
    }
}

/// Whether `expression` always produces a primitive: a literal (not a regular expression), a
/// template, a unary, binary or update operation. Assigned to a member, it cannot hand the
/// data an object (a getter, a store).
fn primitive_valued(expression: &Expression<'_>) -> bool {
    matches!(
        strip(expression),
        Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UpdateExpression(_)
    )
}

/// The static key a member write names, when it is one that keeps data closed: written as an
/// identifier or a string literal, never `__proto__`.
fn plain_key<'b, 'a>(target: &'b SimpleAssignmentTarget<'a>) -> Option<&'b Expression<'a>> {
    match target {
        SimpleAssignmentTarget::StaticMemberExpression(member)
            if member.property.name != "__proto__" =>
        {
            Some(&member.object)
        }
        SimpleAssignmentTarget::ComputedMemberExpression(member) => match strip(&member.expression)
        {
            Expression::StringLiteral(key) if key.value.as_str() != Some("__proto__") => {
                Some(&member.object)
            }
            Expression::NumericLiteral(_) => Some(&member.object),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `object` (a member expression's) continues the chain [`member_root`] walks.
fn continues_chain(object: &Expression<'_>) -> bool {
    match strip(object) {
        Expression::StaticMemberExpression(_)
        | Expression::ComputedMemberExpression(_)
        | Expression::PrivateFieldExpression(_) => true,
        Expression::ChainExpression(chain) => matches!(
            chain.expression,
            ChainElement::StaticMemberExpression(_)
                | ChainElement::ComputedMemberExpression(_)
                | ChainElement::PrivateFieldExpression(_)
        ),
        _ => false,
    }
}

/// The identifier a member chain starts from (`s` of `s.a[k].b`), if any.
fn member_root<'b, 'a>(expression: &'b Expression<'a>) -> Option<&'b IdentifierReference<'a>> {
    let mut expression = strip(expression);
    loop {
        solid_kernel::work::tick();
        expression = match expression {
            Expression::StaticMemberExpression(member) => strip(&member.object),
            Expression::ComputedMemberExpression(member) => strip(&member.object),
            Expression::PrivateFieldExpression(member) => strip(&member.object),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => strip(&member.object),
                ChainElement::ComputedMemberExpression(member) => strip(&member.object),
                ChainElement::PrivateFieldExpression(member) => strip(&member.object),
                _ => return None,
            },
            Expression::Identifier(identifier) => return Some(identifier),
            _ => return None,
        };
    }
}

impl Walk<'_> {
    /// What consecutive statements of one list prove of writes ([`Never::Inert`]): nothing runs
    /// between two of them. A timer registered with a callback written in place, its handle a
    /// plain `const` (`const t = setTimeout(() => …)`, an optional numeric delay), cleared by
    /// the very next statement (`clearTimeout(t);`, each timer by its own global): the callback
    /// never runs ([`Walk::cleared`], once the handle has no other use). And a run of direct
    /// calls of one binding, each given one primitive literal (`setB(1); setB(0);`): no code
    /// runs between them, so a signal's observers see only the last value
    /// ([`Walk::reverted`]). Constant work per statement.
    fn straight_line(&mut self, statements: &[Statement<'_>]) {
        let scoping = self.scoping;
        let global = |identifier: &IdentifierReference<'_>| {
            identifier
                .reference_id
                .get()
                .is_some_and(|reference| scoping.get_reference(reference).symbol_id().is_none())
        };
        let symbol = |identifier: &IdentifierReference<'_>| {
            scoping
                .get_reference(identifier.reference_id.get()?)
                .symbol_id()
        };
        // `const t = setTimeout(() => …[, delay])`: the callback, the handle and the timer.
        let registered = |statement: &Statement<'_>| {
            let Statement::VariableDeclaration(declaration) = statement else {
                return None;
            };
            let [declarator] = declaration.declarations.as_slice() else {
                return None;
            };
            if declaration.kind != VariableDeclarationKind::Const {
                return None;
            }
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return None;
            };
            let Expression::CallExpression(call) = strip(declarator.init.as_ref()?) else {
                return None;
            };
            let Expression::Identifier(callee) = strip(&call.callee) else {
                return None;
            };
            let timer = TIMERS
                .iter()
                .position(|name| *name == callee.name.as_str())?;
            let (callback, delay) = match call.arguments.as_slice() {
                [callback] => (callback, None),
                [callback, delay] => (callback, Some(delay)),
                _ => return None,
            };
            if call.optional
                || !global(callee)
                || delay.is_some_and(|delay| !matches!(delay, Argument::NumericLiteral(_)))
            {
                return None;
            }
            Some((
                literal_node(callback.as_expression()?)?,
                id.symbol_id.get()?,
                timer,
            ))
        };
        // `clearTimeout(t);`: the call, the handle and the timer it clears.
        let clear = |statement: &Statement<'_>| {
            let Statement::ExpressionStatement(statement) = statement else {
                return None;
            };
            let Expression::CallExpression(call) = &statement.expression else {
                return None;
            };
            let (Expression::Identifier(callee), [Argument::Identifier(handle)]) =
                (strip(&call.callee), call.arguments.as_slice())
            else {
                return None;
            };
            let timer = CLEARS
                .iter()
                .position(|name| *name == callee.name.as_str())?;
            (!call.optional && global(callee)).then_some(())?;
            Some((call.node_id(), symbol(handle)?, timer))
        };
        // `f(literal);`: the call, the callee's binding and the literal.
        let literal_call = |statement: &Statement<'_>| {
            let Statement::ExpressionStatement(statement) = statement else {
                return None;
            };
            let Expression::CallExpression(call) = &statement.expression else {
                return None;
            };
            let (Expression::Identifier(callee), [argument]) =
                (strip(&call.callee), call.arguments.as_slice())
            else {
                return None;
            };
            if call.optional {
                return None;
            }
            Some((
                call.node_id(),
                symbol(callee)?,
                primitive_literal(argument)?,
            ))
        };
        let mut previous: Option<(NodeId, SymbolId, usize)> = None;
        let mut run: Option<(SymbolId, Span)> = None;
        self.run.clear();
        for statement in statements {
            solid_kernel::work::tick();
            if let Some((callback, handle, timer)) = previous.take()
                && let Some((call, cleared, clears)) = clear(statement)
                && cleared == handle
                && clears == timer
            {
                self.cleared.push((callback, handle, call));
            }
            previous = registered(statement);
            match literal_call(statement) {
                Some((call, callee, literal)) if run.is_some_and(|(of, _)| of == callee) => {
                    self.run.push(call);
                    run = Some((callee, literal));
                }
                found => {
                    self.end_run(run);
                    run = found.map(|(call, callee, literal)| {
                        self.run.push(call);
                        (callee, literal)
                    });
                }
            }
        }
        self.end_run(run);
    }

    /// Ends [`Walk::straight_line`]'s run of literal calls: each call but the last is followed
    /// by the last's literal.
    fn end_run(&mut self, run: Option<(SymbolId, Span)>) {
        if let Some((_, last)) = run
            && let Some((_, earlier)) = self.run.split_last()
        {
            for &call in earlier {
                solid_kernel::work::tick();
                self.reverted.insert(call, last);
            }
        }
        self.run.clear();
    }

    fn from(&self) -> FnId {
        *self.stack.last().expect("module")
    }

    /// The shape of `init` when it is a data literal ([`Calls::data`]'s core): an object or
    /// array literal, through parentheses and TypeScript wrappers (`as`, `as const`,
    /// `satisfies`, `<T>`, `!`), optionally the argument of `Object.freeze` of the global
    /// `Object`, whose values are primitive literals, templates without substitutions, the
    /// global `undefined`, functions (arrows, function expressions, methods: reading one never
    /// runs it) or data literals again. Declined: a spread, a getter or setter, a computed or
    /// shorthand property, a `__proto__` key, a `toString` or `valueOf` key (a conversion of
    /// the object would run it), a regular expression, a class, any other value. One pass over
    /// the literal, iterative (an explicit stack, however deep it nests).
    fn data_shape(&self, init: &Expression<'_>) -> Option<(Shape, KeyIndex)> {
        let mut root = strip(init);
        let mut frozen = false;
        if let Expression::CallExpression(call) = root
            && let Expression::StaticMemberExpression(member) = strip(&call.callee)
            && let Expression::Identifier(object) = strip(&member.object)
            && !call.optional
            && !member.optional
            && member.property.name == "freeze"
            && object.name == "Object"
            && object.reference_id.get().is_some_and(|reference| {
                self.scoping.get_reference(reference).symbol_id().is_none()
            })
            && let [Argument::ObjectExpression(_) | Argument::ArrayExpression(_)] | [_] =
                call.arguments.as_slice()
            && let Some(argument) = call.arguments[0].as_expression()
        {
            root = strip(argument);
            frozen = true;
        }
        if !matches!(
            root,
            Expression::ObjectExpression(_) | Expression::ArrayExpression(_)
        ) {
            return None;
        }
        let global = |identifier: &IdentifierReference<'_>| {
            identifier.reference_id.get().is_some_and(|reference| {
                self.scoping.get_reference(reference).symbol_id().is_none()
            })
        };
        let mut objects = 0;
        let mut functions = false;
        let mut index = KeyIndex::default();
        // The literal's own objects by id (the root is 0), as they are found.
        let mut next = 1u32;
        let mut pending: Vec<(&Expression<'_>, u32, u32)> = vec![(root, 0, 0)];
        while let Some((value, level, id)) = pending.pop() {
            solid_kernel::work::tick();
            // A member's value: an entry for each own object or function (the others are
            // primitives).
            let mut child =
                |index: &mut KeyIndex, key: &dyn Fn() -> Option<Key>, value: &Expression<'_>| {
                    let entry = match strip(value) {
                        Expression::ObjectExpression(_) | Expression::ArrayExpression(_) => {
                            next += 1;
                            Some(Own::Object(next - 1))
                        }
                        Expression::FunctionExpression(_)
                        | Expression::ArrowFunctionExpression(_) => Some(Own::Function),
                        _ => None,
                    };
                    if let Some(entry) = entry {
                        match key() {
                            Some(key) => index.insert(id, key, entry),
                            None => index.unkeyed = true,
                        }
                    }
                    match entry {
                        Some(Own::Object(child)) => child,
                        _ => u32::MAX,
                    }
                };
            match strip(value) {
                Expression::BooleanLiteral(_)
                | Expression::NullLiteral(_)
                | Expression::NumericLiteral(_)
                | Expression::BigIntLiteral(_)
                | Expression::StringLiteral(_) => {}
                Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_) => {
                    functions = true;
                }
                Expression::TemplateLiteral(template) if template.expressions.is_empty() => {}
                Expression::Identifier(identifier)
                    if identifier.name == "undefined" && global(identifier) => {}
                Expression::ArrayExpression(array) => {
                    objects = objects.max(level);
                    for (at, element) in array.elements.iter().enumerate() {
                        match element {
                            ArrayExpressionElement::Elision(_) => {}
                            ArrayExpressionElement::SpreadElement(_) => return None,
                            element => {
                                let element = element.as_expression()?;
                                let child =
                                    child(&mut index, &|| Some(Key::of(&at.to_string())), element);
                                pending.push((element, level + 1, child));
                            }
                        }
                    }
                }
                Expression::ObjectExpression(object) => {
                    objects = objects.max(level);
                    for property in &object.properties {
                        // A static key (identifier, string or number): a computed key is an
                        // expression, even a literal one.
                        let key = |key: &PropertyKey<'_>| {
                            match key {
                                PropertyKey::StaticIdentifier(key) => {
                                    Some(key.name.as_str() != "__proto__")
                                }
                                PropertyKey::StaticStringLiteral(key) => {
                                    Some(key.value.as_str() != Some("__proto__"))
                                }
                                PropertyKey::StaticNumericLiteral(_) => Some(true),
                                _ => None,
                            }
                            .filter(|plain| *plain)
                            .is_some()
                                && key.static_name().is_none_or(|name| {
                                    !matches!(name.as_str(), Some("toString" | "valueOf"))
                                })
                        };
                        match property {
                            ObjectPropertyKind::ObjectProperty(property) => {
                                if property.shorthand || !key(&property.key) {
                                    return None;
                                }
                                let child = child(
                                    &mut index,
                                    &|| property_key(&property.key),
                                    &property.value,
                                );
                                pending.push((&property.value, level + 1, child));
                            }
                            // A method is a data property holding a function.
                            ObjectPropertyKind::MethodProperty(method)
                                if method.kind == ObjectMethodKind::Method && key(&method.key) =>
                            {
                                functions = true;
                                match property_key(&method.key) {
                                    Some(key) => index.insert(id, key, Own::Function),
                                    None => index.unkeyed = true,
                                }
                            }
                            _ => return None,
                        }
                    }
                }
                _ => return None,
            }
        }
        Some((
            Shape {
                objects,
                frozen,
                functions,
            },
            index,
        ))
    }

    /// Records, for a chain rooted at `root` passed on (`object` and its outermost member's key
    /// `last`) or whose method is called (`object` the receiver, `last` none), that it hands
    /// out none of its root's own objects or functions ([`KeyIndex::hands_out_own`]). Only for
    /// a root bound to a data literal that holds one, declared before; the others keep the
    /// depth rule.
    fn keyed_escape(
        &mut self,
        root: &IdentifierReference<'_>,
        object: &Expression<'_>,
        last: Option<Key>,
    ) {
        if self.keyed.is_empty() {
            return;
        }
        let Some(symbol) = root
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        else {
            return;
        };
        let Some(index) = self.keyed.get(&symbol) else {
            return;
        };
        let Some(mut path) = key_path(object) else {
            return;
        };
        if let Some(last) = last {
            if path.len == MAX_KEY_PATH {
                return;
            }
            path.keys[path.len] = last;
            path.len += 1;
        }
        if index.hands_out_own(&path.keys[..path.len]) == Some(false) {
            self.keyed_safe.insert(root.span.start);
        }
    }

    /// Records a member write that keeps data closed ([`Calls::data`]): to a static key other
    /// than `__proto__` (`o.on = …`, `o.a.b = …`, `o["k"] = …`), of a value that is always a
    /// primitive (or a compound arithmetic, bitwise or shift assignment, whose result is one).
    fn plain_write(&mut self, target: &SimpleAssignmentTarget<'_>) {
        if let Some(object) = plain_key(target)
            && let Some(root) = member_root(object).or(match strip(object) {
                Expression::Identifier(identifier) => Some(identifier),
                _ => None,
            })
        {
            self.plain_writes.insert(root.span.start);
        }
    }

    /// Records `kind` for `expression` when it is a binding's reference, and marks it so the
    /// generic visit does not record it again; returns its symbol.
    fn classify(
        &mut self,
        expression: &Expression<'_>,
        kind: UseKind,
        call: Option<u32>,
    ) -> Option<SymbolId> {
        let Expression::Identifier(identifier) = strip(expression) else {
            return None;
        };
        self.classify_reference(identifier, kind, call)
    }

    /// Whether no use of `identifier` was recorded yet (its first classification wins).
    fn unclassified(&self, identifier: &IdentifierReference<'_>) -> bool {
        identifier.reference_id.get().is_some_and(|reference| {
            !self
                .classified
                .get(reference.index())
                .copied()
                .unwrap_or(false)
        })
    }

    fn classify_reference(
        &mut self,
        identifier: &IdentifierReference<'_>,
        kind: UseKind,
        call: Option<u32>,
    ) -> Option<SymbolId> {
        let reference = identifier.reference_id.get()?;
        match self.classified.get_mut(reference.index()) {
            // Classified by a nearer parent already (a member callee's object).
            Some(true) => return self.scoping.get_reference(reference).symbol_id(),
            Some(seen) => *seen = true,
            None => {}
        }
        let symbol = self.scoping.get_reference(reference).symbol_id()?;
        if self.flow.props > 0 && matches!(kind, UseKind::Tag { .. }) {
            self.props_tags.push(self.uses.len() as u32);
        }
        self.uses.push(RawUse {
            symbol,
            used: Use {
                span: identifier.span,
                from: self.from(),
                kind,
                certain: self.flow.certain(),
                props: self.flow.props > 0,
                receiver: self.receiver.filter(|_| self.flow.props > 0),
                operand: self.operand,
            },
            link: call,
        });
        Some(symbol)
    }

    fn pend(&mut self, expression: &Expression<'_>, pending: Pending) {
        if let Some(node) = function_node(expression) {
            self.pending.insert(node, pending);
        }
    }

    /// Marks `expression`'s member chains as only read where they end.
    fn mark_pure(&mut self, expression: &Expression<'_>) {
        self.mark(expression, false);
    }

    /// Marks `expression`'s member chains as an operand a conversion consumes (arithmetic, a
    /// comparison, a template literal's part): their value is passed on to no one
    /// ([`Use::operand`]).
    fn mark_operand(&mut self, expression: &Expression<'_>) {
        self.mark(expression, true);
    }

    /// [`Walk::mark_pure`] (`operand` false) or [`Walk::mark_operand`].
    fn mark(&mut self, expression: &Expression<'_>, operand: bool) {
        match strip(expression) {
            Expression::StaticMemberExpression(member) => {
                self.marked(member.node_id(), operand);
            }
            Expression::ComputedMemberExpression(member) => {
                self.marked(member.node_id(), operand);
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => {
                    self.marked(member.node_id(), operand);
                }
                ChainElement::ComputedMemberExpression(member) => {
                    self.marked(member.node_id(), operand);
                }
                _ => {}
            },
            Expression::LogicalExpression(logical) => {
                self.mark(&logical.left, operand);
                self.mark(&logical.right, operand);
            }
            Expression::ConditionalExpression(conditional) => {
                self.mark(&conditional.consequent, operand);
                self.mark(&conditional.alternate, operand);
            }
            Expression::SequenceExpression(sequence) => {
                // An operand's value is the last expression's; the others are discarded.
                let count = sequence.expressions.len();
                for (index, expression) in sequence.expressions.iter().enumerate() {
                    if !operand || index + 1 == count {
                        self.mark(expression, operand);
                    }
                }
            }
            _ => {}
        }
    }

    fn marked(&mut self, node: NodeId, operand: bool) {
        if operand {
            self.operands.insert(node);
        } else {
            self.pure.insert(node);
        }
    }

    /// Classifies the root of the member chain `node` heads, by where its value ends (`last`:
    /// the outermost member's static key, when it has one).
    fn member(&mut self, node: NodeId, object: &Expression<'_>, last: Option<Key>) {
        let Some(root) = member_root(object) else {
            return;
        };
        let write = root.reference_id.get().is_some_and(|reference| {
            self.scoping
                .get_reference(reference)
                .flags()
                .is_member_write_target()
        });
        let kind = if write {
            UseKind::Member { write: true }
        } else if self.pure.contains(&node) {
            UseKind::Member { write: false }
        } else {
            UseKind::MemberEscape
        };
        if kind == UseKind::MemberEscape && self.unclassified(root) {
            self.depths.insert(root.span.start, 1 + chain_links(object));
            if let Some(last) = last {
                self.keyed_escape(root, object, Some(last));
            }
        }
        self.operand = kind == UseKind::MemberEscape
            && !self.operands.is_empty()
            && self.operands.contains(&node);
        self.classify_reference(root, kind, None);
        self.operand = false;
    }

    /// Classifies the chain `node` heads unless it is inside a chain already, then walks its
    /// object as the chain's continuation.
    fn member_object(&mut self, node: NodeId, object: &Expression<'_>, last: Option<Key>) {
        if !self.in_chain {
            self.member(node, object, last);
        }
        let outer = self.in_chain;
        self.in_chain = continues_chain(object);
        self.visit_expression(object);
        self.in_chain = outer;
    }

    /// Walks a destructuring pattern whose right-hand side, evaluated first, ends at `end`.
    fn pattern(&mut self, end: u32, visit: impl FnOnce(&mut Self)) {
        let outer = self.flow.runs_after;
        self.flow.runs_after = outer.max(end);
        visit(self);
        self.flow.runs_after = outer;
    }

    /// Records `pattern`'s bindings as parameters initialized at `end`.
    fn parameter(&mut self, pattern: &BindingPattern<'_>, end: u32) {
        for id in pattern.get_binding_identifiers() {
            if let Some(symbol) = id.symbol_id.get() {
                self.parameters.insert(symbol, end);
            }
        }
    }

    /// Whether an element named `name` is a component other than one of Solid's own that reads
    /// every prop under its own owner ([`SolidComponent::trusted`], from the table
    /// [`SolidComponent::reads`]: `Show`, `Switch`, and a `Match` its `Switch` holds; imported
    /// under its own name from a module the host proves Solid 2.0.4's, or a member of such a
    /// namespace import): its props and children are getters it reads where it likes
    /// ([`Site::props`]). A tag Solid's compiler emits as an element (`<div>`, `<svg:rect>`, a
    /// lowercase or non-ASCII initial) is not; a member tag (`<UI.Button>`) and `<this>` are.
    fn foreign(&self, name: &JSXElementName<'_>) -> bool {
        // `solid-js` exports them, and `@solidjs/web` re-exports them; `@solidjs/signals` not.
        // The name as written is checked first (no lookup for any other tag): an import
        // renamed (`import { Show as When }`) counts as foreign.
        let held = self.flow.switch_children;
        let flow = |identifier: &IdentifierReference<'_>, name: &str, namespace: bool| {
            SolidComponent::named(name).is_some_and(|component| component.trusted(held))
                && identifier
                    .reference_id
                    .get()
                    .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                    .and_then(|symbol| self.imports.get(symbol))
                    .is_some_and(|import| {
                        import.is_namespace() == namespace
                            && (namespace || import.imported == name)
                            && matches!(&*import.source, "solid-js" | "@solidjs/web")
                            && self.host.resolves(&import.source)
                    })
        };
        match name {
            JSXElementName::Identifier(_) | JSXElementName::NamespacedName(_) => false,
            JSXElementName::IdentifierReference(identifier) => {
                identifier.name.starts_with(|first: char| {
                    first.is_ascii_uppercase() || first == '_' || first == '$'
                }) && !flow(identifier, &identifier.name, false)
            }
            JSXElementName::MemberExpression(member) => !matches!(
                &member.object,
                JSXMemberExpressionObject::IdentifierReference(object)
                    if flow(object, &member.property.name, true)
            ),
            JSXElementName::ThisExpression(_) => true,
        }
    }

    /// The Solid component a tag names by import ([`Calls::component`]): the binding of a value
    /// import of it from `solid-js` or `@solidjs/web` (any local name), or a member of a
    /// namespace import of one of them; with whether the host resolves the specifier. Constant
    /// time: two hash lookups for a component tag (`<List>`: any local name may bind one), none
    /// for a member tag whose member names no component.
    fn solid_component(&self, name: &JSXElementName<'_>) -> Option<(SolidComponent, bool)> {
        let (identifier, member) = match name {
            JSXElementName::IdentifierReference(identifier) => (identifier, None),
            JSXElementName::MemberExpression(member) => match &member.object {
                JSXMemberExpressionObject::IdentifierReference(object) => {
                    (object, Some(member.property.name.as_str()))
                }
                _ => return None,
            },
            _ => return None,
        };
        // The name decides first for a member: no lookup for any other tag.
        let named = member.map(SolidComponent::named);
        if named == Some(None) {
            return None;
        }
        let symbol = self
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()?;
        let import = self.imports.get(symbol)?;
        if !matches!(&*import.source, "solid-js" | "@solidjs/web") {
            return None;
        }
        let component = match named {
            Some(named) => named.filter(|_| import.is_namespace())?,
            None => SolidComponent::named(&import.imported)?,
        };
        // Every build of `@solidjs/web` exports them all; `solid-js` has no `Dynamic` and no
        // `Portal` (the renderer's): a member or import of that name there is `undefined`.
        if &*import.source == "solid-js"
            && matches!(component, SolidComponent::Dynamic | SolidComponent::Portal)
        {
            return None;
        }
        Some((component, self.host.resolves(&import.source)))
    }

    fn uncertain(&mut self, visit: impl FnOnce(&mut Self)) {
        self.flow.uncertain += 1;
        visit(self);
        self.flow.uncertain -= 1;
    }

    fn enter_frame(&mut self, id: FnId) {
        self.stack.push(id);
        self.flows.push(std::mem::take(&mut self.flow));
    }

    fn leave_frame(&mut self) {
        if let Some(id) = self.stack.pop() {
            self.ends[id.index()] = self.functions.len() as u32;
        }
        self.flow = self.flows.pop().unwrap_or_default();
    }

    fn enter_function(
        &mut self,
        node: NodeId,
        span: Span,
        own: Option<Pending>,
        deferred: bool,
        hoisted: bool,
        parameters: &FormalParameters<'_>,
    ) {
        let id = FnId(self.functions.len() as u32);
        let plain =
            |pattern: &BindingPattern<'_>| matches!(pattern, BindingPattern::BindingIdentifier(_));
        self.simple.resize(id.index(), true);
        self.simple.push(
            parameters
                .items
                .iter()
                .all(|item| item.initializer.is_none() && plain(&item.pattern))
                && parameters
                    .rest
                    .as_ref()
                    .is_none_or(|rest| plain(&rest.rest.argument)),
        );
        let derived = self.functions[self.from().index()].derived
            || (!self.derived_constructors.is_empty() && self.derived_constructors.contains(&node));
        self.functions.push(FnInfo {
            kind: FunctionKind::Function,
            node: Some(node),
            span,
            parent: Some(self.from()),
            escape: None,
            rendered: Rendered::Unused,
            deferred,
            hoisted,
            derived,
        });
        let pending = if self.pending.is_empty() {
            None
        } else {
            self.pending.remove(&node)
        };
        if let Some(BindingPattern::BindingIdentifier(first)) =
            parameters.items.first().map(|item| &item.pattern)
            && let Some(symbol) = first.symbol_id.get()
        {
            self.first_parameters.push((symbol, id));
        }
        self.roles.resize(id.index(), [None, None]);
        self.roles.push([pending, own]);
        self.ends.push(0);
        self.by_node.insert(node, id);
        self.enter_frame(id);
    }

    /// What `argument` returns, when it is an arrow (not `async`) whose body is one expression
    /// ([`Returned`]), parentheses around the arrow and around its body aside.
    fn returned(&self, argument: &Expression<'_>) -> Option<Returned> {
        let Expression::ArrowFunctionExpression(arrow) = unparenthesized(argument) else {
            return None;
        };
        if arrow.r#async {
            return None;
        }
        let body = unparenthesized(arrow.get_expression()?);
        if let Some(range) = Range::literal(body) {
            return Some(Returned::Literal(range));
        }
        let Expression::CallExpression(call) = body else {
            return None;
        };
        if call.optional || !call.arguments.is_empty() {
            return None;
        }
        let Expression::Identifier(callee) = &call.callee else {
            return None;
        };
        self.scoping
            .get_reference(callee.reference_id.get()?)
            .symbol_id()
            .map(Returned::Read)
    }

    fn record_call(
        &mut self,
        node: NodeId,
        span: Span,
        callee: &Expression<'_>,
        arguments: &[Argument<'_>],
        plain: bool,
        construct: bool,
    ) -> u32 {
        let index = self.calls.len() as u32;
        let callee_kind = match strip(callee) {
            Expression::Identifier(identifier) => self
                .classify_reference(identifier, UseKind::Call { call: node }, Some(index))
                .map_or(Callee::Other, Callee::Symbol),
            Expression::StaticMemberExpression(member) => {
                match self.classify(&member.object, UseKind::MethodCall, Some(index)) {
                    Some(object) => match self.imports.get(object) {
                        Some(import) if import.is_namespace() => Callee::Namespace(
                            SolidPrimitive::exported(&import.source, &member.property.name),
                            self.host.resolves(&import.source),
                        ),
                        _ => Callee::Other,
                    },
                    None => {
                        if let Some(root) = member_root(&member.object) {
                            if self.unclassified(root) {
                                self.depths
                                    .insert(root.span.start, chain_links(&member.object));
                                // The receiver: the chain without the method's key.
                                self.keyed_escape(root, &member.object, None);
                            }
                            self.classify_reference(root, UseKind::MethodCall, None);
                        }
                        Callee::Other
                    }
                }
            }
            member @ (Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::ChainExpression(_)) => {
                if let Some(root) = member_root(member) {
                    if self.unclassified(root) {
                        self.depths
                            .insert(root.span.start, chain_links(member).saturating_sub(1));
                    }
                    self.classify_reference(root, UseKind::MethodCall, None);
                }
                Callee::Other
            }
            _ => Callee::Other,
        };
        if let Some(node) = function_node(callee) {
            self.pending.insert(node, Pending::Callee { call: index });
        }
        let spread = arguments
            .iter()
            .position(|argument| matches!(argument, Argument::SpreadElement(_)));
        // What it builds, and a method called on a call's result ([`Calls::kind`]).
        if !plain && spread.is_none() {
            self.record_value(node, span, &callee_kind, arguments);
        }
        self.record_method(node, callee, arguments);
        let value_first = arguments.first().is_none_or(|argument| {
            argument
                .as_expression()
                .is_some_and(|argument| not_a_function(argument))
        });
        let (primitive, key) = match strip(callee) {
            Expression::Identifier(_) => (function_use::primitive_arguments(arguments), None),
            Expression::StaticMemberExpression(member) => {
                let direct = matches!(strip(&member.object), Expression::Identifier(_));
                (
                    direct && function_use::primitive_arguments(arguments),
                    direct.then_some(member.property.span),
                )
            }
            _ => (false, None),
        };
        let null_first = arguments.first().is_some_and(|argument| {
            argument.as_expression().is_some_and(|argument| {
                matches!(unparenthesized(argument), Expression::NullLiteral(_))
            })
        });
        let first = arguments
            .first()
            .and_then(Argument::as_expression)
            .and_then(Range::literal);
        // Only a call given one argument may be a setter's write or a memo's function
        // ([`Calls::range`]); a spread is no expression.
        let returns = match arguments {
            [argument] => argument
                .as_expression()
                .and_then(|argument| self.returned(argument)),
            _ => None,
        };
        if !plain
            && arguments.len() == 1
            && let Some(write) = first.or(match returns {
                Some(Returned::Literal(range)) => Some(range),
                _ => None,
            })
        {
            self.writes.push((node, write));
        }
        self.calls.push(CallRecord {
            node,
            span,
            from: self.from(),
            callee: callee_kind,
            arguments: arguments.len(),
            spread,
            arity: spread_arity(arguments),
            plain,
            construct,
            certain: !construct && self.flow.certain(),
            after: span.end.max(self.flow.runs_after),
            value_first,
            null_first,
            props: self.flow.props > 0,
            host: match strip(callee) {
                Expression::Identifier(identifier)
                    if identifier.reference_id.get().is_some_and(|reference| {
                        self.scoping.get_reference(reference).symbol_id().is_none()
                    }) =>
                {
                    let name = identifier.name.as_str();
                    if construct {
                        OBSERVERS.contains(&name).then_some(Scheduled::Observer)
                    } else if TIMERS.contains(&name) {
                        Some(Scheduled::Timer)
                    } else {
                        (name == "queueMicrotask").then_some(Scheduled::Microtask)
                    }
                }
                _ => None,
            },
            primitive,
            key,
            literal: match arguments {
                [argument] => primitive_literal(argument),
                _ => None,
            },
            first,
            returns,
        });
        for (position, argument) in arguments.iter().enumerate() {
            let Some(argument) = argument.as_expression() else {
                continue;
            };
            self.classify(
                argument,
                UseKind::Argument {
                    call: node,
                    index: position,
                },
                Some(index),
            );
            self.pend(
                argument,
                Pending::Argument {
                    call: index,
                    index: position,
                    direct: literal_node(argument).is_some(),
                },
            );
        }
        index
    }

    fn exported_binding(&mut self, id: &BindingIdentifier<'_>) {
        if let Some(symbol) = id.symbol_id.get() {
            self.uses.push(RawUse {
                symbol,
                used: Use {
                    span: id.span,
                    from: self.from(),
                    kind: UseKind::Export,
                    certain: true,
                    props: false,
                    receiver: None,
                    operand: false,
                },
                link: None,
            });
        }
    }
}

impl<'a> Visit<'a> for Walk<'_> {
    /// The scaling gate's work counter (`solid_kernel::work`): one unit per node entered.
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_ts_type(&mut self, _: &TSType<'a>) {}

    fn visit_ts_type_annotation(&mut self, _: &TSTypeAnnotation<'a>) {}

    fn visit_ts_type_parameter_instantiation(&mut self, _: &TSTypeParameterInstantiation<'a>) {}

    fn visit_ts_type_alias_declaration(&mut self, _: &TSTypeAliasDeclaration<'a>) {}

    fn visit_ts_interface_declaration(&mut self, _: &TSInterfaceDeclaration<'a>) {}

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let Some(reference) = identifier.reference_id.get() else {
            return;
        };
        if self
            .classified
            .get(reference.index())
            .copied()
            .unwrap_or(false)
        {
            return;
        }
        let reference = self.scoping.get_reference(reference);
        let flags = reference.flags();
        if !flags.is_value() {
            return;
        }
        let Some(symbol) = reference.symbol_id() else {
            return;
        };
        let kind = if flags.is_write() {
            UseKind::Write
        } else {
            UseKind::Other
        };
        self.uses.push(RawUse {
            symbol,
            used: Use {
                span: identifier.span,
                from: self.from(),
                kind,
                certain: self.flow.certain(),
                props: self.flow.props > 0,
                receiver: self.receiver.filter(|_| self.flow.props > 0),
                operand: self.operand,
            },
            link: None,
        });
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        // Any `eval` may be the intrinsic (a parameter or a local can hold it): direct eval.
        if let Expression::Identifier(callee) = strip(&call.callee)
            && callee.name == "eval"
        {
            self.eval = true;
        }
        self.record_call(
            call.node_id(),
            call.span,
            &call.callee,
            &call.arguments,
            false,
            false,
        );
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        // `new` throws on an arrow, a method, an async function or a generator; the function it
        // runs escapes: the instance's `constructor` hands it back (round 7).
        self.record_call(
            new.node_id(),
            new.span,
            &new.callee,
            &new.arguments,
            true,
            true,
        );
        walk::walk_new_expression(self, new);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.record_call(tagged.node_id(), tagged.span, &tagged.tag, &[], true, false);
        let outer = self.tagged_quasi.replace(tagged.quasi.node_id());
        walk::walk_tagged_template_expression(self, tagged);
        self.tagged_quasi = outer;
    }

    fn visit_template_literal(&mut self, template: &TemplateLiteral<'a>) {
        // A part is converted to a string: its own `toString` runs (not a read). A tagged
        // template's parts are the tag's arguments instead: passed on.
        if self.tagged_quasi != Some(template.node_id()) {
            for expression in &template.expressions {
                self.mark_operand(expression);
            }
        }
        walk::walk_template_literal(self, template);
    }

    fn visit_with_statement(&mut self, statement: &WithStatement<'a>) {
        self.eval = true;
        walk::walk_with_statement(self, statement);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        let at = Declarator {
            end: declarator.span.end,
            function: self.from(),
            certain: self.flow.certain() && self.flow.switches == 0,
            tried: self.flow.tries > 0,
        };
        for id in declarator.id.get_binding_identifiers() {
            if let Some(symbol) = id.symbol_id.get() {
                self.declarators.insert(symbol, at);
            }
        }
        if let Some(init) = &declarator.init {
            match &declarator.id {
                BindingPattern::BindingIdentifier(id) => {
                    if let Some(symbol) = id.symbol_id.get() {
                        self.classify(init, UseKind::Alias(symbol), None);
                        self.pend(init, Pending::Bound(symbol));
                        if self.scoping.symbol_flags(symbol).is_const_variable() {
                            self.recorder.object(symbol, init);
                            if let Expression::ObjectExpression(object) = strip(init) {
                                self.sealing = Some((object.node_id(), symbol));
                            }
                        }
                        if let Some((shape, index)) = self.data_shape(init) {
                            self.data.insert(symbol, shape);
                            if !index.children.is_empty() || index.unkeyed {
                                self.keyed.insert(symbol, index);
                            }
                        }
                        if let Expression::CallExpression(call) = strip(init) {
                            self.declared.push(Declared {
                                call: call.node_id(),
                                first: None,
                                second: None,
                                whole: Some(symbol),
                                standard: false,
                            });
                        }
                    }
                }
                BindingPattern::ArrayPattern(pattern) => {
                    // Through type assertions, as for a single binding: they do not run.
                    if let Expression::CallExpression(call) = strip(init) {
                        let plain = |index: usize| match pattern.elements.get(index) {
                            Some(Some(BindingPattern::BindingIdentifier(id))) => id.symbol_id.get(),
                            _ => None,
                        };
                        let identifier = |element: &Option<BindingPattern<'_>>| {
                            matches!(element, Some(BindingPattern::BindingIdentifier(_)))
                        };
                        let standard = pattern.rest.is_none()
                            && match pattern.elements.as_slice() {
                                [first] => identifier(first),
                                [first, second] => {
                                    (first.is_none() || identifier(first)) && identifier(second)
                                }
                                _ => false,
                            };
                        self.declared.push(Declared {
                            call: call.node_id(),
                            first: plain(0),
                            second: plain(1),
                            whole: None,
                            standard,
                        });
                    }
                }
                _ => {}
            }
        }
        if matches!(declarator.id, BindingPattern::BindingIdentifier(_))
            || declarator.init.is_none()
        {
            walk::walk_variable_declarator(self, declarator);
        } else {
            self.pattern(declarator.span.end, |walk| {
                walk.visit_binding_pattern(&declarator.id);
            });
            if let Some(init) = &declarator.init {
                self.visit_expression(init);
            }
        }
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        self.plain_write(&update.argument);
        walk::walk_update_expression(self, update);
    }

    fn visit_sequence_expression(&mut self, sequence: &SequenceExpression<'a>) {
        if let Some((_, discarded)) = sequence.expressions.split_last() {
            for expression in discarded {
                self.record_discarded(expression);
            }
        }
        walk::walk_sequence_expression(self, sequence);
    }

    fn visit_spread_element(&mut self, spread: &SpreadElement<'a>) {
        self.record_iterated(&spread.argument);
        walk::walk_spread_element(self, spread);
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        // A member of a call's result written ([`Calls::kind`]).
        self.record_target(target);
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        // `delete o.k` removes a data property: what a read then finds is `undefined`, or an
        // inherited built-in.
        if unary.operator == UnaryOperator::Delete
            && let Some(member) = unary.argument.get_member_expr()
            && member
                .static_property_name()
                .is_some_and(|key| key != "__proto__")
            && let Some(root) = member_root(member.object()).or(match strip(member.object()) {
                Expression::Identifier(identifier) => Some(identifier),
                _ => None,
            })
        {
            self.plain_writes.insert(root.span.start);
        }
        if unary.operator == UnaryOperator::Delete {
            self.record_member_write(&unary.argument);
        }
        if unary.operator == UnaryOperator::Void {
            self.record_discarded(&unary.argument);
        }
        if unary.operator == UnaryOperator::Typeof {
            self.classify(&unary.argument, UseKind::Typeof, None);
        }
        // `+`, `-` and `~` convert their operand (its `valueOf` runs); `delete` writes.
        if matches!(
            unary.operator,
            UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void
        ) {
            self.mark_pure(&unary.argument);
        } else if matches!(
            unary.operator,
            UnaryOperator::UnaryPlus | UnaryOperator::UnaryNegation | UnaryOperator::BitwiseNot
        ) {
            self.mark_operand(&unary.argument);
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        // Only strict equality, and loose equality against `null`, run none of an operand's
        // code; every other operator converts its operands, and `instanceof` calls the right
        // operand's `@@hasInstance` with the left.
        let null =
            |expression: &Expression<'_>| matches!(strip(expression), Expression::NullLiteral(_));
        match binary.operator {
            BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => {
                self.mark_pure(&binary.left);
                self.mark_pure(&binary.right);
            }
            BinaryOperator::Equality | BinaryOperator::Inequality
                if null(&binary.left) || null(&binary.right) =>
            {
                self.mark_pure(&binary.left);
                self.mark_pure(&binary.right);
            }
            // Converted: the value is consumed, not kept (`in` asks the right operand for a key).
            operator if operator != BinaryOperator::Instanceof => {
                self.mark_operand(&binary.left);
                self.mark_operand(&binary.right);
            }
            BinaryOperator::Instanceof => {
                if self
                    .classify(&binary.right, UseKind::MethodCall, None)
                    .is_none()
                    && let Some(root) = member_root(&binary.right)
                {
                    self.classify_reference(root, UseKind::MethodCall, None);
                }
            }
            _ => {}
        }
        walk::walk_binary_expression(self, binary);
    }

    fn visit_expression_statement(&mut self, statement: &ExpressionStatement<'a>) {
        self.record_discarded(&statement.expression);
        self.mark_pure(&statement.expression);
        walk::walk_expression_statement(self, statement);
    }

    // A chain is classified once, at its outermost member (by where its value ends); the
    // members inside it skip that (`in_chain`): an N-link chain costs O(N), not O(N²).
    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        self.record_member(&member.object);
        let last = (!self.keyed.is_empty()).then(|| Key::of(&member.property.name));
        self.member_object(member.node_id(), &member.object, last);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        // The key is converted to a property key: its own `toString` runs (not a read).
        self.record_member(&member.object);
        let last = if self.keyed.is_empty() {
            None
        } else {
            computed_key(&member.expression)
        };
        self.member_object(member.node_id(), &member.object, last);
        let outer = std::mem::replace(&mut self.in_chain, false);
        self.visit_expression(&member.expression);
        self.in_chain = outer;
    }

    fn visit_private_field_expression(&mut self, member: &PrivateFieldExpression<'a>) {
        self.member_object(member.node_id(), &member.object, None);
    }

    // ---- Control flow: what makes a site uncertain ------------------------------------------

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.mark_pure(&statement.test);
        self.visit_expression(&statement.test);
        self.uncertain(|walk| {
            walk.visit_statement(&statement.consequent);
            if let Some(alternate) = &statement.alternate {
                walk.visit_statement(alternate);
            }
        });
    }

    fn visit_conditional_expression(&mut self, conditional: &ConditionalExpression<'a>) {
        self.mark_pure(&conditional.test);
        self.visit_expression(&conditional.test);
        self.uncertain(|walk| {
            walk.visit_expression(&conditional.consequent);
            walk.visit_expression(&conditional.alternate);
        });
    }

    fn visit_logical_expression(&mut self, logical: &LogicalExpression<'a>) {
        self.visit_expression(&logical.left);
        self.uncertain(|walk| walk.visit_expression(&logical.right));
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if let Some(target) = assignment.left.as_simple_assignment_target()
            && !assignment.operator.is_logical()
            && (assignment.operator != AssignmentOperator::Assign
                || primitive_valued(&assignment.right))
        {
            self.plain_write(target);
        }
        // A compound arithmetic, bitwise or shift assignment converts its right side.
        if !assignment.operator.is_logical() && assignment.operator != AssignmentOperator::Assign {
            self.mark_operand(&assignment.right);
        }
        if assignment.operator.is_logical() {
            self.uncertain(|walk| walk::walk_assignment_expression(walk, assignment));
        } else if assignment.left.is_assignment_target_pattern() {
            self.pattern(assignment.span.end, |walk| {
                walk.visit_assignment_target(&assignment.left);
            });
            self.visit_expression(&assignment.right);
        } else {
            walk::walk_assignment_expression(self, assignment);
        }
    }

    fn visit_chain_expression(&mut self, chain: &ChainExpression<'a>) {
        self.uncertain(|walk| walk::walk_chain_expression(walk, chain));
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.mark_pure(&statement.test);
        self.uncertain(|walk| walk::walk_while_statement(walk, statement));
        // A loop may never end: nothing after it is certain.
        self.flow.jumped = true;
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        self.mark_pure(&statement.test);
        self.uncertain(|walk| walk::walk_do_while_statement(walk, statement));
        self.flow.jumped = true;
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        if let Some(test) = &statement.test {
            self.mark_pure(test);
        }
        self.uncertain(|walk| walk::walk_for_statement(walk, statement));
        self.flow.jumped = true;
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        self.uncertain(|walk| walk::walk_for_in_statement(walk, statement));
        self.flow.jumped = true;
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        self.record_iterated(&statement.right);
        self.uncertain(|walk| walk::walk_for_of_statement(walk, statement));
        self.flow.jumped = true;
    }

    fn visit_labeled_statement(&mut self, statement: &LabeledStatement<'a>) {
        // A labelled statement may be left by a `break` to its label: nothing in it or after it
        // is certain.
        self.uncertain(|walk| walk::walk_labeled_statement(walk, statement));
        self.flow.jumped = true;
    }

    fn visit_switch_statement(&mut self, statement: &SwitchStatement<'a>) {
        self.mark_pure(&statement.discriminant);
        for case in &statement.cases {
            if let Some(test) = &case.test {
                self.mark_pure(test);
            }
        }
        self.flow.switches += 1;
        self.uncertain(|walk| walk::walk_switch_statement(walk, statement));
        self.flow.switches -= 1;
    }

    fn visit_try_statement(&mut self, statement: &TryStatement<'a>) {
        // A statement in the block may throw and resume after it: its declarators may not run.
        // Nothing in it is certain either: a statement before may throw into the `catch`.
        self.flow.tries += 1;
        self.uncertain(|walk| walk.visit_block_statement(&statement.block));
        self.flow.tries -= 1;
        if let Some(handler) = &statement.handler {
            self.visit_catch_clause(handler);
        }
        if let Some(finalizer) = &statement.finalizer {
            self.visit_block_statement(finalizer);
        }
    }

    fn visit_catch_clause(&mut self, clause: &CatchClause<'a>) {
        if let Some(param) = &clause.param {
            self.parameter(&param.pattern, param.span.end);
        }
        self.uncertain(|walk| walk::walk_catch_clause(walk, clause));
    }

    fn visit_formal_parameters(&mut self, parameters: &FormalParameters<'a>) {
        for item in &parameters.items {
            self.parameter(&item.pattern, item.span.end);
        }
        if let Some(rest) = &parameters.rest {
            self.parameter(&rest.rest.argument, rest.span.end);
        }
        self.uncertain(|walk| walk::walk_formal_parameters(walk, parameters));
    }

    fn visit_assignment_pattern(&mut self, pattern: &AssignmentPattern<'a>) {
        self.visit_binding_pattern(&pattern.left);
        self.uncertain(|walk| walk.visit_expression(&pattern.right));
    }

    fn visit_assignment_target_with_default(&mut self, target: &AssignmentTargetWithDefault<'a>) {
        self.uncertain(|walk| walk::walk_assignment_target_with_default(walk, target));
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        target: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.uncertain(|walk| walk::walk_assignment_target_property_identifier(walk, target));
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        // The opening element counts its own attributes ([`Walk::foreign`]).
        let name = &element.opening_element.name;
        let proven = self.solid_component(name);
        if let Some((component, resolved)) = proven {
            self.components
                .push((element.node_id(), component, resolved));
        }
        let proven = proven
            .filter(|(_, resolved)| *resolved)
            .map(|(component, _)| component);
        self.recorder.opening = proven;
        let component = match name {
            JSXElementName::IdentifierReference(identifier) => {
                SolidComponent::named(&identifier.name)
            }
            JSXElementName::MemberExpression(member) => {
                SolidComponent::named(&member.property.name)
            }
            _ => None,
        };
        // Solid's control flow whose value is a memo's accessor: trusted only where a native
        // element holds its value (merge gate 5, B7).
        let memo = component.is_some_and(SolidComponent::memo_valued);
        let foreign = u32::from(self.foreign(name) || (memo && !self.flow.contained));
        // A trusted component that reads its children's props in its own memo (`Switch`): its
        // direct `Match` children are held. Any other element ends that.
        let switch = foreign == 0 && component.is_some_and(SolidComponent::reads_children_props);
        let saved = self.flow.switch_children;
        let saved_contained = self.flow.contained;
        self.flow.switch_children = false;
        self.flow.contained = false;
        self.flow.uncertain += 1;
        let receiver = match name {
            JSXElementName::IdentifierReference(identifier) if foreign == 1 => identifier
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id()),
            _ => None,
        };
        self.opening_foreign = foreign;
        self.opening_receiver = receiver;
        self.visit_jsx_opening_element(&element.opening_element);
        self.flow.props += foreign;
        let saved_receiver = self.receiver;
        if foreign == 1 {
            self.receiver = receiver;
        }
        self.flow.switch_children = switch;
        // A native element's or trusted control flow's children: held by its `insert` or memo.
        self.flow.contained = foreign == 0;
        // A function written as a native element's child: inserted with a render effect.
        if matches!(name, JSXElementName::Identifier(_)) {
            for child in &element.children {
                if let JSXChild::ExpressionContainer(container) = child
                    && let Some(expression) = container.expression.as_expression()
                    && literal_node(expression).is_some()
                {
                    self.pend(expression, Pending::Inserted);
                }
            }
        }
        self.visit_jsx_children(&element.children);
        self.flow.switch_children = saved;
        self.flow.contained = saved_contained;
        self.flow.props -= foreign;
        self.receiver = saved_receiver;
        if let Some(closing) = &element.closing_element {
            self.visit_jsx_closing_element(closing);
        }
        self.flow.uncertain -= 1;
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        // A fragment's `{…}` compiles to a memo; outside a native element its accessor is the
        // fragment's value, which may reach another module (merge gate 5, B7).
        let uncontained = u32::from(!self.flow.contained);
        self.flow.uncertain += 1;
        for child in &fragment.children {
            let expression = matches!(
                child,
                JSXChild::ExpressionContainer(_) | JSXChild::Spread(_)
            );
            let extra = if expression { uncontained } else { 0 };
            self.flow.props += extra;
            let saved_receiver = self.receiver;
            if extra == 1 {
                self.receiver = None;
            }
            self.visit_jsx_child(child);
            self.receiver = saved_receiver;
            self.flow.props -= extra;
        }
        self.flow.uncertain -= 1;
    }

    // A `Match` inside `{…}` among a `Switch`'s children may hand its props to anything the
    // expression calls or stores (`{wrap(<Match …>)}`): not trusted (merge gate 4, B6).
    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        let saved = std::mem::replace(&mut self.flow.switch_children, false);
        let saved_contained = std::mem::replace(&mut self.flow.contained, false);
        walk::walk_jsx_expression_container(self, container);
        self.flow.switch_children = saved;
        self.flow.contained = saved_contained;
    }

    fn visit_jsx_spread_child(&mut self, child: &JSXSpreadChild<'a>) {
        let saved = std::mem::replace(&mut self.flow.switch_children, false);
        let saved_contained = std::mem::replace(&mut self.flow.contained, false);
        walk::walk_jsx_spread_child(self, child);
        self.flow.switch_children = saved;
        self.flow.contained = saved_contained;
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        walk::walk_return_statement(self, statement);
        self.flow.jumped = true;
    }

    fn visit_throw_statement(&mut self, statement: &ThrowStatement<'a>) {
        walk::walk_throw_statement(self, statement);
        self.flow.jumped = true;
    }

    fn visit_break_statement(&mut self, statement: &BreakStatement<'a>) {
        walk::walk_break_statement(self, statement);
        self.flow.jumped = true;
    }

    fn visit_continue_statement(&mut self, statement: &ContinueStatement<'a>) {
        walk::walk_continue_statement(self, statement);
        self.flow.jumped = true;
    }

    // ---- Exports, JSX, functions, classes -----------------------------------------------------

    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        match &export.declaration {
            Declaration::FunctionDeclaration(function) => {
                if let Some(id) = &function.id {
                    self.exported_binding(id);
                }
            }
            Declaration::ClassDeclaration(class) => {
                if let Some(id) = &class.id {
                    self.exported_binding(id);
                }
            }
            Declaration::VariableDeclaration(declaration) => {
                for declarator in &declaration.declarations {
                    for id in declarator.id.get_binding_identifiers() {
                        self.exported_binding(id);
                    }
                }
            }
            _ => {}
        }
        walk::walk_export_declaration(self, export);
    }

    fn visit_export_named_declaration(&mut self, export: &ExportNamedDeclaration<'a>) {
        if !export.export_kind.is_type() {
            for specifier in &export.specifiers {
                if !specifier.export_kind.is_type()
                    && let ModuleExportName::IdentifierReference(local) = &specifier.local
                {
                    self.classify_reference(local, UseKind::Export, None);
                }
            }
        }
        walk::walk_export_named_declaration(self, export);
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        match &export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => match &function.id {
                Some(id) => self.exported_binding(id),
                None => {
                    self.pending.insert(function.node_id(), Pending::Exported);
                }
            },
            ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                if let Some(id) = &class.id {
                    self.exported_binding(id);
                }
            }
            declaration => {
                if let Some(expression) = declaration.as_expression() {
                    self.classify(expression, UseKind::Export, None);
                    self.pend(expression, Pending::Exported);
                }
            }
        }
        walk::walk_export_default_declaration(self, export);
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        match &element.name {
            JSXElementName::IdentifierReference(identifier) => {
                // Solid's compiler (`crate::jsx::is_component_tag`) renders a component only
                // for an ASCII capital, `_` or `$` initial; it emits any other tag as an element.
                let component = identifier.name.starts_with(|first: char| {
                    first.is_ascii_uppercase() || first == '_' || first == '$'
                });
                self.classify_reference(identifier, UseKind::Tag { component }, None);
            }
            JSXElementName::MemberExpression(member) => {
                self.recorder.tag(member);
                let mut object = &member.object;
                while let JSXMemberExpressionObject::MemberExpression(inner) = object {
                    object = &inner.object;
                }
                if let JSXMemberExpressionObject::IdentifierReference(identifier) = object {
                    self.classify_reference(identifier, UseKind::MemberEscape, None);
                }
            }
            _ => {}
        }
        // An attribute's value is the component's to use (`<Dynamic component={X}>` included:
        // what it renders depends on Solid's internals, which a bundler may replace).
        let foreign = std::mem::take(&mut self.opening_foreign);
        let receiver = std::mem::take(&mut self.opening_receiver);
        let opening = self.recorder.opening.take();
        self.flow.props += foreign;
        let saved_receiver = self.receiver;
        if foreign == 1 {
            self.receiver = receiver;
        }
        // A native element (a lowercase identifier tag): its event attributes are listeners.
        let native = matches!(&element.name, JSXElementName::Identifier(_));
        for attribute in &element.attributes {
            let JSXAttributeItem::Attribute(attribute) = attribute else {
                continue;
            };
            let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
                continue;
            };
            let Some(value) = container.expression.as_expression() else {
                continue;
            };
            self.recorder.attribute(opening, attribute, value);
            let handler = native
                && match &attribute.name {
                    JSXAttributeName::Identifier(name) => crate::jsx::is_event_name(&name.name),
                    JSXAttributeName::NamespacedName(name) => {
                        matches!(name.namespace.name.as_str(), "on" | "oncapture")
                    }
                };
            let before = self.uses.len();
            self.classify(value, UseKind::JsxAttribute, None);
            if handler && self.uses.len() > before {
                self.handler_uses.push(before as u32);
            }
            self.pend(
                value,
                if handler {
                    Pending::Handler
                } else {
                    Pending::Jsx
                },
            );
        }
        walk::walk_jsx_opening_element(self, element);
        self.receiver = saved_receiver;
        self.flow.props -= foreign;
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        // A declaration binds its name in the enclosing scope; an expression's own name binds it
        // inside: either way the name holds this function, when the binding is plain.
        // A declaration without a body (an overload signature, `declare function`) never runs.
        let own = function
            .id
            .as_ref()
            .filter(|_| function.body.is_some())
            .and_then(|id| id.symbol_id.get())
            .map(Pending::Bound);
        self.enter_function(
            function.node_id(),
            function.span,
            own,
            function.r#async || function.generator,
            function.is_declaration(),
            &function.params,
        );
        if function.body.is_none() {
            self.bodiless.insert(self.from());
            self.bodiless_nodes.insert(function.node_id());
        }
        walk::walk_function(self, function, flags);
        self.leave_frame();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.enter_function(
            arrow.node_id(),
            arrow.span,
            None,
            arrow.r#async,
            false,
            &arrow.params,
        );
        walk::walk_arrow_function_expression(self, arrow);
        self.leave_frame();
    }

    fn visit_decorator(&mut self, decorator: &Decorator<'a>) {
        // The innermost class frame: a parameter decorator sits in its method's frame.
        let class = self
            .stack
            .iter()
            .rev()
            .copied()
            .find(|id| self.functions[id.index()].kind == FunctionKind::Class)
            .unwrap_or_else(|| self.from());
        self.decorators.push((class, decorator.span.start));
        walk::walk_decorator(self, decorator);
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        for element in &class.body.body {
            match element {
                ClassElement::MethodDefinition(method) => {
                    self.pending.insert(method.value.node_id(), Pending::Member);
                    if method.kind == MethodDefinitionKind::Constructor && class.heritage.is_some()
                    {
                        self.derived_constructors.insert(method.value.node_id());
                    }
                }
                ClassElement::PropertyDefinition(property) => {
                    if let Some(value) = &property.value {
                        self.pend(value, Pending::Member);
                    }
                }
                ClassElement::AccessorProperty(property) => {
                    if let Some(value) = &property.value {
                        self.pend(value, Pending::Member);
                    }
                }
                _ => {}
            }
        }
        let id = FnId(self.functions.len() as u32);
        self.functions.push(FnInfo {
            kind: FunctionKind::Class,
            node: Some(class.node_id()),
            span: class.span,
            parent: Some(self.from()),
            escape: Some(Escape::Member),
            rendered: Rendered::Unknown,
            deferred: false,
            hoisted: false,
            derived: self.functions[self.from().index()].derived,
        });
        self.roles.resize(id.index() + 1, [None, None]);
        self.ends.push(0);
        // A class declaration whose definition runs none of its body's code: its body runs only
        // through its binding (`new K()`, `K.m()`, a subclass, an export).
        if class.r#type == ClassType::ClassDeclaration
            && class.decorators.is_empty()
            && class.heritage.is_none()
            && !evaluates_keys_first(class)
            && !class.body.body.iter().any(|element| match element {
                ClassElement::StaticBlock(_) => true,
                ClassElement::PropertyDefinition(property) => {
                    property.r#static && property.value.is_some()
                }
                ClassElement::AccessorProperty(property) => {
                    property.r#static && property.value.is_some()
                }
                _ => false,
            })
            && let Some(symbol) = class.id.as_ref().and_then(|id| id.symbol_id.get())
        {
            self.classes.push((id, symbol));
        }
        // A class body runs where it is defined: inside its definer's destructuring pattern too.
        let inherited = self.flow.runs_after;
        self.enter_frame(id);
        self.flow.runs_after = if evaluates_keys_first(class) {
            inherited.max(class.span.end)
        } else {
            inherited
        };
        walk::walk_class(self, class);
        self.leave_frame();
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        self.pend(&property.value, Pending::Member);
        walk::walk_object_property(self, property);
    }

    fn visit_object_expression(&mut self, object: &ObjectExpression<'a>) {
        // A plain `const`'s initializer: its own function members run only through the binding
        // (an object nested in it may be handed on while it is built).
        if let Some((node, symbol)) = self.sealing.take()
            && node == object.node_id()
        {
            for property in &object.properties {
                solid_kernel::work::tick();
                let function = match property {
                    ObjectPropertyKind::ObjectProperty(property) => function_node(&property.value),
                    ObjectPropertyKind::MethodProperty(method) => Some(method.value.node_id()),
                    ObjectPropertyKind::SpreadProperty(_) => None,
                };
                if let Some(function) = function {
                    self.members.push((function, symbol));
                }
            }
        }
        walk::walk_object_expression(self, object);
    }

    fn visit_statements(&mut self, statements: &oxc_allocator::Vec<'a, Statement<'a>>) {
        self.straight_line(statements);
        walk::walk_statements(self, statements);
    }

    fn visit_object_method_property(&mut self, property: &ObjectMethodProperty<'a>) {
        self.pending
            .insert(property.value.node_id(), Pending::Member);
        walk::walk_object_method_property(self, property);
    }
}

/// Every alias's end of chain, in one pass with memoization: each symbol is walked once.
fn canonical_table(aliases: &FxHashMap<SymbolId, SymbolId>) -> FxHashMap<SymbolId, SymbolId> {
    let mut table: FxHashMap<SymbolId, SymbolId> = FxHashMap::default();
    let mut path: Vec<SymbolId> = Vec::new();
    let mut on_path: FxHashSet<SymbolId> = FxHashSet::default();
    for &start in aliases.keys() {
        solid_kernel::work::tick();
        if table.contains_key(&start) {
            continue;
        }
        let mut current = start;
        path.push(start);
        on_path.insert(start);
        let end = loop {
            solid_kernel::work::tick();
            let Some(&next) = aliases.get(&current) else {
                break current;
            };
            if let Some(&known) = table.get(&next) {
                break known;
            }
            // A cycle (`const a = b, b = a`: a TDZ error at run time): stop where it closes.
            if !on_path.insert(next) {
                break current;
            }
            path.push(next);
            current = next;
        };
        for step in path.drain(..) {
            solid_kernel::work::tick();
            on_path.remove(&step);
            table.insert(step, end);
        }
    }
    table
}

impl Walk<'_> {
    fn finish(mut self) -> Calls {
        let imports = self.imports;
        let host = self.host;
        let sloppy = !self
            .scoping
            .scope_flags(self.scoping.root_scope_id())
            .is_strict_mode();
        // A classic script (strict or not) shares its top-level bindings with every other
        // script of the realm: nothing in it is proven.
        let opaque = self.eval || sloppy || self.script;
        let proven = |specifier: &str| !opaque && host.resolves(specifier);
        self.roles.resize(self.functions.len(), [None, None]);
        let scoping = self.scoping;
        let declarators = &self.declarators;
        let parameters = &self.parameters;
        let bodiless_nodes = &self.bodiless_nodes;

        // Plain bindings (see the module documentation).
        let script = self.script;
        let root = scoping.root_scope_id();
        // Memoized per symbol: a binding declared N times is counted once, not once per use
        // (round 7: O(N²) otherwise).
        let plain_memo: Vec<std::cell::Cell<u8>> = (0..scoping.symbols_len())
            .map(|_| std::cell::Cell::new(0))
            .collect();
        let plain_uncached = |symbol: SymbolId| -> bool {
            let flags = scoping.symbol_flags(symbol);
            if script && scoping.symbol_scope_id(symbol) == root && !flags.is_const_variable() {
                return false;
            }
            let declared = if flags.is_function() {
                scoping
                    .scope_flags(scoping.symbol_scope_id(symbol))
                    .is_var()
            } else {
                declarators.contains_key(&symbol)
            };
            declared
                && scoping
                    .symbol_declarations(symbol)
                    .filter(|node| !bodiless_nodes.contains(node))
                    .nth(1)
                    .is_none()
                && !scoping
                    .get_resolved_references(symbol)
                    .any(|reference| reference.is_write())
        };
        let plain = |symbol: SymbolId| -> bool {
            let memo = &plain_memo[symbol.index()];
            if memo.get() == 0 {
                memo.set(if plain_uncached(symbol) { 1 } else { 2 });
            }
            memo.get() == 1
        };

        // Ancestry in constant time: pre-order ids, each function's descendants up to its end,
        // and each function's children in id order (a counting sort).
        let functions_ref = &self.functions;
        self.ends[0] = functions_ref.len() as u32;
        let ends = &self.ends;
        let mut children_at = vec![0u32; functions_ref.len() + 1];
        for function in functions_ref {
            solid_kernel::work::tick();
            if let Some(parent) = function.parent {
                children_at[parent.index() + 1] += 1;
            }
        }
        for index in 0..functions_ref.len() {
            solid_kernel::work::tick();
            children_at[index + 1] += children_at[index];
        }
        let mut children = vec![FnId::MODULE; functions_ref.len().saturating_sub(1)];
        let mut fill = children_at.clone();
        for (index, function) in functions_ref.iter().enumerate() {
            solid_kernel::work::tick();
            if let Some(parent) = function.parent {
                children[fill[parent.index()] as usize] = FnId(index as u32);
                fill[parent.index()] += 1;
            }
        }

        // Whether `symbol` holds its value at `offset` in `from`: a declarator's binding only
        // after the declarator has run, which source order proves when the code is in the
        // declarator's function after it, or in a function expression created after it there.
        let ready = |symbol: SymbolId, from: FnId, offset: u32| -> bool {
            if scoping.symbol_flags(symbol).is_function() {
                return true;
            }
            let Some(at) = declarators.get(&symbol) else {
                return true;
            };
            if !at.certain || offset < at.end {
                return false;
            }
            if at.tried
                && scoping
                    .symbol_flags(symbol)
                    .contains(SymbolFlags::FunctionScopedVariable)
            {
                return false;
            }
            if from == at.function {
                return true;
            }
            if from < at.function || from.0 >= ends[at.function.index()] {
                return false;
            }
            // The child of the declarator's function that holds `from`.
            let own = &children[children_at[at.function.index()] as usize
                ..children_at[at.function.index() + 1] as usize];
            let child = own[own.partition_point(|&child| child <= from) - 1];
            let function = &functions_ref[child.index()];
            !(function.hoisted || function.span.start < at.end)
        };

        // Plain aliases (`const g = f`, `g` plain): `g` stands for `f`, unless `f` is a `var`
        // that may not hold its value yet where `g`'s initializer reads it (`var g = f; var f =
        // H;`: `g` holds `undefined`). A `let` or `const` read too early throws instead.
        let mut aliases = FxHashMap::default();
        for raw in &self.uses {
            solid_kernel::work::tick();
            if let UseKind::Alias(alias) = raw.used.kind
                && alias != raw.symbol
                && plain(alias)
                && (!scoping
                    .symbol_flags(raw.symbol)
                    .contains(SymbolFlags::FunctionScopedVariable)
                    || ready(raw.symbol, raw.used.from, raw.used.span.start))
            {
                aliases.insert(alias, raw.symbol);
            }
        }
        let canonical_of = canonical_table(&aliases);
        let canonical = |symbol: SymbolId| canonical_of.get(&symbol).copied().unwrap_or(symbol);

        // Primitive calls, by their callee's import.
        // Each with whether its import is proven Solid 2.0.4's.
        let solid = |symbol: SymbolId| -> Option<(SolidPrimitive, SolidPackage, bool)> {
            let import = imports.get(symbol)?;
            (!import.is_namespace())
                .then(|| SolidPrimitive::exported(&import.source, &import.imported))
                .flatten()
                .map(|(primitive, package)| (primitive, package, proven(&import.source)))
        };
        // The same chains restricted to `const` links whose initializer reads a link that holds
        // its value there ([`PrimitiveCall::aliased`]): a `let` or `var` alias, or one read too
        // early, ends its chain (at itself, which is no import). Only the chains that end at a
        // proven primitive's import are kept: nothing else is asked of them.
        let mut constant_aliases = FxHashMap::default();
        for raw in &self.uses {
            solid_kernel::work::tick();
            if let UseKind::Alias(alias) = raw.used.kind
                && aliases.get(&alias) == Some(&raw.symbol)
                && solid(canonical(alias)).is_some_and(|(_, _, proven)| proven)
                && scoping.symbol_flags(alias).is_const_variable()
                && ready(raw.symbol, raw.used.from, raw.used.span.start)
            {
                constant_aliases.insert(alias, raw.symbol);
            }
        }
        let constant_of = canonical_table(&constant_aliases);

        // Proven only when the callee is the import binding itself (an ES import is never
        // reassigned); through an alias, a candidate, which a proven `const` chain read where
        // its callee holds its value makes [`PrimitiveCall::aliased`].
        let mut primitive_of: Vec<Option<(SolidPrimitive, SolidPackage, bool)>> =
            Vec::with_capacity(self.calls.len());
        let mut aliased_calls: FxHashSet<NodeId> = FxHashSet::default();
        for record in &self.calls {
            solid_kernel::work::tick();
            let primitive = match (&record.callee, record.plain) {
                (Callee::Symbol(symbol), false) => solid(*symbol).or_else(|| {
                    let found = solid(canonical(*symbol))?;
                    if found.2
                        && constant_of
                            .get(symbol)
                            .and_then(|&end| solid(end))
                            .is_some_and(|(_, _, proven)| proven)
                        && ready(*symbol, record.from, record.span.start)
                    {
                        aliased_calls.insert(record.node);
                    }
                    Some((found.0, found.1, false))
                }),
                (Callee::Namespace(primitive, resolved), false) => {
                    primitive.map(|(primitive, package)| (primitive, package, *resolved && !opaque))
                }
                _ => None,
            };
            primitive_of.push(primitive);
        }
        let mut primitives: FxHashMap<NodeId, PrimitiveCall> = FxHashMap::default();
        // A `createSignal`'s only argument, when a primitive literal ([`Never::Inert`]); its
        // first, when one ([`Calls::held`]).
        let mut initials: FxHashMap<NodeId, Span> = FxHashMap::default();
        let mut firsts: FxHashMap<NodeId, Range> = FxHashMap::default();
        // A `createMemo` given only an arrow whose body is one expression: what it returns
        // ([`Calls::range`]).
        let mut memo_returns: FxHashMap<NodeId, Returned> = FxHashMap::default();
        for (index, record) in self.calls.iter().enumerate() {
            solid_kernel::work::tick();
            if let Some((primitive, package, proven)) = primitive_of[index] {
                if primitive == SolidPrimitive::CreateMemo
                    && record.arguments == 1
                    && record.spread.is_none()
                    && let Some(returned) = record.returns
                {
                    memo_returns.insert(record.node, returned);
                }
                if primitive == SolidPrimitive::CreateSignal
                    && let Some(literal) = record.literal
                {
                    initials.insert(record.node, literal);
                }
                if primitive == SolidPrimitive::CreateSignal
                    && let Some(first) = record.first
                {
                    firsts.insert(record.node, first);
                }
                primitives.insert(
                    record.node,
                    PrimitiveCall {
                        primitive,
                        package,
                        proven,
                        aliased: aliased_calls.contains(&record.node),
                        span: record.span,
                        from: record.from,
                        arguments: record.arguments,
                        spread: record.spread.is_some(),
                        arity: record.arity,
                        value_first: record.value_first,
                        callbacks: Vec::new(),
                        literals: Vec::new(),
                        getter: None,
                        setter: None,
                        result: None,
                    },
                );
            }
        }
        let value_first: FxHashSet<NodeId> = self
            .calls
            .iter()
            .filter(|record| record.value_first)
            .map(|record| record.node)
            .collect();
        // A plain `const` binding.
        let constant =
            |symbol: SymbolId| scoping.symbol_flags(symbol).is_const_variable() && plain(symbol);
        let mut setters: FxHashSet<SymbolId> = FxHashSet::default();
        let candidates: Vec<(SymbolId, Shape)> = self
            .data
            .iter()
            .map(|(symbol, shape)| (*symbol, *shape))
            .filter(|&(symbol, _)| constant(symbol))
            .collect();
        for declared in &self.declared {
            solid_kernel::work::tick();
            let Some(call) = primitives.get_mut(&declared.call) else {
                continue;
            };
            let plain = |symbol: Option<SymbolId>| symbol.filter(|&symbol| plain(symbol));
            if call.primitive.returns_tuple() {
                let declared_const = [declared.first, declared.second]
                    .into_iter()
                    .flatten()
                    .all(constant);
                if !declared.standard || !declared_const {
                    continue;
                }
                call.getter = plain(declared.first);
                call.setter = plain(declared.second);
                if call.proven
                    && call
                        .primitive
                        .setter_runs_now(value_first.contains(&declared.call))
                {
                    setters.extend(call.setter);
                }
            } else {
                call.result = plain(declared.whole);
            }
        }
        // Reads that may throw a TDZ error (round 7): a `let`, `const` or `using` binding not
        // provably initialized where it is read ([`ready`]), any class binding, any import but
        // Solid's own proven ones (an import cycle may leave it uninitialized), a parameter or
        // catch binding read before the end of its parameter (round 10: from an earlier or its
        // own parameter's initializer, or a closure created there, which may be called while
        // the parameters are bound). `var` and function declarations never throw on a read, nor
        // a parameter or catch binding after its parameter (its function's body, a later
        // parameter, code nested there). Each function's earliest such read; a class body's
        // reads (its `extends`, keys and static initializers run where it is defined) count in
        // the function holding the class. A site is checked against the reads before
        // [`CallRecord::after`], not its own end: code written after it may run first.
        let tdz_safe = |symbol: SymbolId, from: FnId, offset: u32| -> bool {
            if let Some(&end) = parameters.get(&symbol) {
                return offset >= end;
            }
            let flags = scoping.symbol_flags(symbol);
            if let Some(import) = imports.get(symbol) {
                return proven(&import.source);
            }
            if flags.intersects(SymbolFlags::Class | SymbolFlags::Import | SymbolFlags::Enum) {
                return false;
            }
            if flags.intersects(SymbolFlags::BlockScopedVariable | SymbolFlags::ConstVariable) {
                return declarators.contains_key(&symbol) && ready(symbol, from, offset);
            }
            flags.intersects(
                SymbolFlags::Function
                    | SymbolFlags::FunctionScopedVariable
                    | SymbolFlags::CatchVariable,
            )
        };
        // Each function's nearest ancestor that is not a class body, in one pre-order pass
        // (parents precede their children): linear in nested class bodies too.
        let mut lifted: Vec<FnId> = Vec::with_capacity(functions_ref.len());
        for (index, function) in functions_ref.iter().enumerate() {
            solid_kernel::work::tick();
            let id = match (function.kind, function.parent) {
                (FunctionKind::Class, Some(parent)) => lifted[parent.index()],
                (FunctionKind::Class, None) => FnId::MODULE,
                _ => FnId(index as u32),
            };
            lifted.push(id);
        }
        let lift = |id: FnId| lifted[id.index()];
        let mut first_unsafe = vec![u32::MAX; functions_ref.len()];
        for raw in &self.uses {
            solid_kernel::work::tick();
            let (from, offset) = (raw.used.from, raw.used.span.start);
            if !tdz_safe(raw.symbol, from, offset) {
                let slot = &mut first_unsafe[lift(from).index()];
                *slot = (*slot).min(offset);
            }
        }
        // Every decorator may throw where its class is defined (round 9): TypeScript's
        // `emitDecoratorMetadata` emits value reads of type annotations there
        // (`design:type`, `design:paramtypes`, `design:returntype`) that no reference records.
        for &(class, offset) in &self.decorators {
            solid_kernel::work::tick();
            let slot = &mut first_unsafe[lift(class).index()];
            *slot = (*slot).min(offset);
        }
        let simple = &self.simple;

        // The role of the function literal `id` given directly as argument `index` of recorded
        // call `call`, and whether its site is certain (see the module documentation): only a proven
        // primitive's verified position, or a proven setter's only argument; never with a spread.
        let runner = |call: u32, index: usize, id: FnId| -> Option<(Role, bool)> {
            let record = &self.calls[call as usize];
            if record.spread.is_some() {
                return None;
            }
            if let Some((primitive, _, proven)) = primitive_of[call as usize] {
                let role = proven.then(|| primitive.role(index)).flatten()?;
                let certain = record.certain
                    && role == Role::WithOwner
                    && record.null_first
                    && record.arguments == 2
                    && first_unsafe[lift(record.from).index()] >= record.after
                    && simple.get(id.index()).copied().unwrap_or(false);
                return Some((role, certain));
            }
            match (&record.callee, record.plain, index, record.arguments) {
                (Callee::Symbol(symbol), false, 0, 1) if setters.contains(symbol) => {
                    Some((Role::Setter, false))
                }
                _ => None,
            }
        };

        // The functions each binding holds.
        let mut functions = self.functions.clone();
        let mut bindings: FxHashMap<SymbolId, FnId> = FxHashMap::default();
        let mut sites: Vec<Site> = Vec::new();
        let mut callbacks: Vec<(FnId, Role, NodeId, usize)> = Vec::new();
        let mut literals: Vec<(FnId, NodeId, usize)> = Vec::new();
        let mut later: Vec<Option<Scheduled>> = vec![None; functions.len()];
        let escape = |functions: &mut Vec<FnInfo>, id: FnId, why: Escape| {
            let function = &mut functions[id.index()];
            if function.escape.is_none() {
                function.escape = Some(why);
            }
        };
        for (index, roles) in self.roles.iter().enumerate() {
            solid_kernel::work::tick();
            let id = FnId(index as u32);
            if functions[index].kind != FunctionKind::Function || self.bodiless.contains(&id) {
                continue;
            }
            // A function expression is used where it is written: with no role there (returned,
            // stored, chosen by a conditional, a default), it flows out, whatever its own name
            // (round 6). Only a declaration is used solely through its binding.
            let [placed, own] = roles;
            if placed.is_none() && (!functions[index].hoisted || own.is_none()) {
                escape(&mut functions, id, Escape::Other);
            }
            for role in roles.iter().flatten() {
                solid_kernel::work::tick();
                match *role {
                    Pending::Bound(symbol) => {
                        if plain(symbol) {
                            bindings.insert(symbol, id);
                        } else {
                            escape(&mut functions, id, Escape::Reassigned);
                        }
                    }
                    Pending::Callee { call } => {
                        let record = &self.calls[call as usize];
                        if record.construct {
                            escape(&mut functions, id, Escape::Constructed);
                        }
                        sites.push(Site {
                            from: record.from,
                            to: id,
                            span: record.span,
                            kind: SiteKind::Call,
                            certain: false,
                            props: record.props,
                        });
                    }
                    Pending::Argument {
                        call,
                        index,
                        direct,
                    } => {
                        if direct {
                            literals.push((id, self.calls[call as usize].node, index));
                        }
                        match direct.then(|| runner(call, index, id)).flatten() {
                            Some((role, certain)) => {
                                let record = &self.calls[call as usize];
                                sites.push(Site {
                                    from: record.from,
                                    to: id,
                                    span: functions[id.index()].span,
                                    kind: SiteKind::Callback(role),
                                    certain,
                                    props: record.props,
                                });
                                callbacks.push((id, role, record.node, index));
                                if role.exposed() {
                                    escape(&mut functions, id, Escape::Exposed);
                                }
                            }
                            None => {
                                escape(&mut functions, id, Escape::Passed);
                                let record = &self.calls[call as usize];
                                if direct && index == 0 {
                                    let cleanup =
                                        primitives.get(&record.node).is_some_and(|call| {
                                            call.proven
                                                && call.primitive == SolidPrimitive::OnCleanup
                                        });
                                    if cleanup {
                                        later[id.index()] = Some(Scheduled::Cleanup);
                                    } else if let Some(host) = record.host {
                                        later[id.index()] = Some(host);
                                    }
                                }
                            }
                        }
                    }
                    Pending::Exported => escape(&mut functions, id, Escape::Exported),
                    Pending::Member => escape(&mut functions, id, Escape::Member),
                    Pending::Jsx => escape(&mut functions, id, Escape::Jsx),
                    Pending::Handler => {
                        escape(&mut functions, id, Escape::Jsx);
                        later[id.index()] = Some(Scheduled::Handler);
                    }
                    Pending::Inserted => {
                        escape(&mut functions, id, Escape::Jsx);
                        later[id.index()] = Some(Scheduled::Inserted);
                    }
                }
            }
        }

        // Every use of a binding that holds a function: a site, or an escape. A function whose
        // binding is used only as native elements' event handlers is bound as a listener
        // ([`Scheduled::Handler`]): `handled` and `other` record which uses it has.
        let mut handled = vec![false; functions.len()];
        let mut other = vec![false; functions.len()];
        // How each function is used (`function_use`), classified on the same pass.
        let proven_primitive = |node: NodeId| {
            primitives
                .get(&node)
                .filter(|call| call.proven)
                .map(|call| call.primitive)
        };
        let graph = function_use::Graph {
            source: self.source,
            by_node: &self.by_node,
            primitive: &proven_primitive,
            solid_jsx: host.solid_jsx,
        };
        let mut derive = function_use::Derive::new(&self.recorder, functions.len());
        for (index, raw) in self.uses.iter().enumerate() {
            solid_kernel::work::tick();
            let call = raw.link.map(|link| &self.calls[link as usize]);
            let Some(&id) = bindings.get(&canonical(raw.symbol)) else {
                if derive.is_object(raw.symbol) {
                    derive.object(&graph, raw.symbol, raw.used.kind, raw.used.span, call);
                }
                continue;
            };
            let used = raw.used;
            // A tag naming the function's own binding (not an alias), under Solid's JSX.
            let own_tag = matches!(used.kind, UseKind::Tag { component: true })
                && host.solid_jsx
                && bindings.get(&raw.symbol) == Some(&id)
                && scoping
                    .symbol_flags(raw.symbol)
                    .intersects(SymbolFlags::Function | SymbolFlags::ConstVariable);
            derive.binding(&graph, id, used.kind, used.span, call, own_tag);
            let handler = used.kind == UseKind::JsxAttribute
                && self.handler_uses.binary_search(&(index as u32)).is_ok();
            if handler {
                handled[id.index()] = true;
            } else if !matches!(used.kind, UseKind::Typeof | UseKind::Alias(_)) {
                other[id.index()] = true;
            }
            match used.kind {
                UseKind::Call { .. } => {
                    let record = &self.calls[raw.link.expect("recorded") as usize];
                    if record.construct {
                        escape(&mut functions, id, Escape::Constructed);
                    }
                    sites.push(Site {
                        from: used.from,
                        to: id,
                        span: record.span,
                        kind: SiteKind::Call,
                        certain: false,
                        props: record.props,
                    });
                }
                UseKind::Alias(alias) => {
                    if aliases.get(&alias) != Some(&raw.symbol) {
                        escape(&mut functions, id, Escape::Reassigned);
                    }
                }
                UseKind::Tag { component: true } if own_tag => {
                    sites.push(Site {
                        from: used.from,
                        to: id,
                        span: used.span,
                        kind: SiteKind::Callback(Role::Render),
                        certain: false,
                        props: !self.props_tags.is_empty()
                            && self.props_tags.binary_search(&(index as u32)).is_ok(),
                    });
                    functions[id.index()].rendered = Rendered::Written;
                }
                UseKind::Tag { .. } | UseKind::JsxAttribute => {
                    escape(&mut functions, id, Escape::Jsx);
                }
                // Passed to a function by name: only a literal written in place has a role.
                UseKind::Argument { .. } => escape(&mut functions, id, Escape::Passed),
                UseKind::Typeof => {}
                UseKind::Write => escape(&mut functions, id, Escape::Reassigned),
                UseKind::Export => escape(&mut functions, id, Escape::Exported),
                UseKind::Member { .. } | UseKind::MemberEscape | UseKind::MethodCall => {
                    escape(&mut functions, id, Escape::Member);
                }
                UseKind::Other => escape(&mut functions, id, Escape::Other),
            }
        }
        let function_uses = derive.finish(&graph, opaque);
        for (index, slot) in later.iter_mut().enumerate() {
            if handled[index] && !other[index] && slot.is_none() {
                *slot = Some(Scheduled::Handler);
            }
        }
        if opaque {
            for function in functions.iter_mut().skip(1) {
                solid_kernel::work::tick();
                function.escape.get_or_insert(Escape::Eval);
            }
        }
        // A generator's or `async` function's body runs when its iterator or promise resumes,
        // wherever that is (round 7).
        for function in functions.iter_mut() {
            solid_kernel::work::tick();
            if function.deferred {
                function.escape.get_or_insert(Escape::Deferred);
            }
        }

        // Rendered: unknown in an opaque module; a render site; else escaping; else called; else
        // unused.
        let mut called = vec![false; functions.len()];
        for site in &sites {
            solid_kernel::work::tick();
            called[site.to.index()] = true;
        }
        for (index, function) in functions.iter_mut().enumerate() {
            solid_kernel::work::tick();
            if function.kind != FunctionKind::Function {
                continue;
            }
            if opaque {
                function.rendered = Rendered::Unknown;
                continue;
            }
            if function.rendered == Rendered::Written {
                continue;
            }
            function.rendered = if function.escape.is_some() {
                Rendered::Unknown
            } else if called[index] {
                Rendered::No
            } else {
                Rendered::Unused
            };
        }

        for &(function, _, call, index) in &callbacks {
            solid_kernel::work::tick();
            if let Some(primitive) = primitives.get_mut(&call) {
                primitive.callbacks.push((index, function));
            }
        }
        for &(function, call, index) in &literals {
            if let Some(primitive) = primitives.get_mut(&call) {
                primitive.literals.push((index, function));
            }
        }
        for primitive in primitives.values_mut() {
            solid_kernel::work::tick();
            primitive.callbacks.sort_unstable();
            primitive.literals.sort_unstable();
        }

        // Sites by target and by source: counting sorts, linear.
        let count = functions.len();
        let mut sites_at = vec![0u32; count + 1];
        for site in &sites {
            solid_kernel::work::tick();
            sites_at[site.to.index() + 1] += 1;
        }
        for index in 0..count {
            solid_kernel::work::tick();
            sites_at[index + 1] += sites_at[index];
        }
        let mut fill = sites_at.clone();
        let mut by_target: Vec<Option<Site>> = vec![None; sites.len()];
        for site in sites {
            solid_kernel::work::tick();
            let slot = &mut fill[site.to.index()];
            by_target[*slot as usize] = Some(site);
            *slot += 1;
        }
        let sites: Vec<Site> = by_target.into_iter().flatten().collect();
        let mut out_at = vec![0u32; count + 1];
        for site in &sites {
            solid_kernel::work::tick();
            out_at[site.from.index() + 1] += 1;
        }
        for index in 0..count {
            solid_kernel::work::tick();
            out_at[index + 1] += out_at[index];
        }
        let mut fill = out_at.clone();
        let mut out = vec![0u32; sites.len()];
        for (index, site) in sites.iter().enumerate() {
            solid_kernel::work::tick();
            let slot = &mut fill[site.from.index()];
            out[*slot as usize] = index as u32;
            *slot += 1;
        }

        // When each function runs, relative to the function it is written in, and whether code
        // outside the module can run it (FACTS2 S): one breadth-first pass over the sites from
        // every function that escapes or that a site in a foreign component's props runs.
        let mut outside = vec![false; count];
        let mut queue: Vec<FnId> = Vec::new();
        let own_sites =
            |index: usize| &sites[sites_at[index] as usize..sites_at[index + 1] as usize];
        for (index, function) in functions.iter().enumerate() {
            solid_kernel::work::tick();
            if function.escape.is_some() || own_sites(index).iter().any(|site| site.props) {
                outside[index] = true;
                queue.push(FnId(index as u32));
            }
        }
        while let Some(id) = queue.pop() {
            solid_kernel::work::tick();
            for &site in &out[out_at[id.index()] as usize..out_at[id.index() + 1] as usize] {
                solid_kernel::work::tick();
                let to = sites[site as usize].to;
                if !outside[to.index()] {
                    outside[to.index()] = true;
                    queue.push(to);
                }
            }
        }
        // A synchronous site: it runs its function during the site, and only then.
        let sync = |site: &Site| site.kind.timing() == Timing::Sync;
        // The functions that run only while their holder does by their own sites alone: every
        // site synchronous, in the holder's own code.
        let direct: Vec<bool> = (0..count)
            .map(|index| {
                let own = own_sites(index);
                index != 0
                    && later[index].is_none()
                    && functions[index].escape.is_none()
                    && !own.is_empty()
                    && own.iter().all(|site| {
                        sync(site) && !site.props && Some(site.from) == functions[index].parent
                    })
            })
            .collect();
        let runs: Vec<Runs> = (0..count)
            .map(|index| {
                let own = own_sites(index);
                let parent = functions[index].parent;
                let role = own.iter().find_map(|site| match site.kind {
                    SiteKind::Callback(role) if role.timing() != Timing::Sync => Some(role),
                    _ => None,
                });
                // The first site that does not keep the function to its holder's run.
                let stray = || {
                    own.iter().find(|site| {
                        let from = site.from;
                        !(Some(from) == parent
                            || from.index() == index
                            || (direct[from.index()] && functions[from.index()].parent == parent))
                    })
                };
                let when = if index == 0 {
                    When::Now
                } else if let Some(scheduled) = later[index] {
                    When::Scheduled(scheduled)
                } else if let Some(role) = role {
                    if own.iter().any(|site| site.kind != SiteKind::Callback(role)) {
                        When::Unknown(Unrun::Mixed)
                    } else {
                        When::Scheduled(match role {
                            Role::Effect => Scheduled::Effect,
                            Role::RenderEffect => Scheduled::RenderEffect,
                            Role::Render => Scheduled::Render,
                            _ => Scheduled::Computation,
                        })
                    }
                } else if let Some(escape) = functions[index].escape {
                    When::Unknown(Unrun::Escapes(escape))
                } else if own.iter().any(|site| site.props) {
                    When::Unknown(Unrun::Props)
                } else if own.is_empty() {
                    When::Unknown(Unrun::Unused)
                } else if let Some(site) = stray() {
                    When::Unknown(Unrun::Caller(site.from))
                } else {
                    // Every site is synchronous (a role that is not was answered above).
                    When::Now
                };
                Runs {
                    when,
                    outside: outside[index],
                }
            })
            .collect();

        // Uses by symbol, in walk order within each (a counting sort: linear).
        let symbols = scoping.symbols_len();
        let mut uses_at = vec![0u32; symbols + 1];
        for raw in &self.uses {
            solid_kernel::work::tick();
            uses_at[raw.symbol.index() + 1] += 1;
        }
        for index in 0..symbols {
            solid_kernel::work::tick();
            uses_at[index + 1] += uses_at[index];
        }
        let mut fill = uses_at.clone();
        let mut slots: Vec<Option<(SymbolId, Use)>> = vec![None; self.uses.len()];
        for raw in &self.uses {
            solid_kernel::work::tick();
            let slot = &mut fill[raw.symbol.index()];
            slots[*slot as usize] = Some((raw.symbol, raw.used));
            *slot += 1;
        }
        let uses: Vec<(SymbolId, Use)> = slots.into_iter().flatten().collect();

        // What holds a reactive source: a proven primitive's accessor, memo or store, and the
        // props parameter of a function rendered as a component.
        let mut tracked: FxHashMap<SymbolId, Tracked> = FxHashMap::default();
        if !opaque {
            for call in primitives.values().filter(|call| call.proven) {
                solid_kernel::work::tick();
                use SolidPrimitive::*;
                let (symbol, kind) = match call.primitive {
                    CreateSignal | CreateOptimistic => (call.getter, Tracked::Accessor),
                    CreateStore | CreateOptimisticStore => (call.getter, Tracked::Store),
                    CreateProjection => (call.result, Tracked::Store),
                    CreateMemo | CreateDeferred => (call.result, Tracked::Memo),
                    _ => continue,
                };
                if let Some(symbol) = symbol {
                    tracked.insert(symbol, kind);
                }
            }
            for &(symbol, id) in &self.first_parameters {
                solid_kernel::work::tick();
                if functions[id.index()].rendered == Rendered::Written
                    && scoping
                        .get_resolved_references(symbol)
                        .all(|reference| !reference.is_write())
                {
                    tracked.insert(symbol, Tracked::Props);
                }
            }
        }

        // Closed data: each candidate's uses, once (see the module documentation).
        let uses_of = |symbol: SymbolId| {
            let start = uses_at[symbol.index()] as usize;
            let end = uses_at[symbol.index() + 1] as usize;
            &uses[start..end]
        };

        // What can change ([`Calls::changes`]): a signal or a store whose setter is used (its
        // first use is the [`Writer::Setter`]); then, to a fixed point along the reads, a memo
        // whose function, written in place, calls a changing accessor or memo whenever it runs
        // (that read is the [`Writer::Read`]). And what never does ([`Never::Setterless`]). One
        // pass over the primitives, one over the uses, one over the edges.
        let mut changing: FxHashMap<SymbolId, Writer> = FxHashMap::default();
        let mut setterless: FxHashSet<SymbolId> = FxHashSet::default();
        let mut setters: FxHashMap<SymbolId, SymbolId> = FxHashMap::default();
        // The plain signals [`Never::Inert`] may answer for, and, of those given one
        // primitive literal and no options, each setter's text of it.
        let mut plain_signals: FxHashSet<SymbolId> = FxHashSet::default();
        let mut unchanged: FxHashSet<u32> = FxHashSet::default();
        // The plain signals given a primitive literal first ([`Calls::held`]).
        let mut held: FxHashMap<SymbolId, Range> = FxHashMap::default();
        // The memos given an arrow whose body is one expression ([`Calls::range`]).
        let mut memos: Vec<(SymbolId, Returned)> = Vec::new();
        if !opaque {
            use SolidPrimitive::*;
            let mut computed: FxHashMap<FnId, SymbolId> = FxHashMap::default();
            let source = self.source;
            let text = |span: Span| source.get(span.start as usize..span.end as usize);
            let mut initial_of: FxHashMap<SymbolId, &str> = FxHashMap::default();
            for (node, call) in primitives.iter().filter(|(_, call)| call.proven) {
                solid_kernel::work::tick();
                match call.primitive {
                    CreateSignal | CreateOptimistic | CreateStore | CreateOptimisticStore => {
                        // A plain signal (`createSignal` given a value, never a function) whose
                        // setter nothing can name: not bound (the tuple's pattern binds the
                        // accessor alone: `call.setter` is otherwise `None` only when the
                        // accessor is too), or bound and never used ([`Never::Setterless`]).
                        if call.primitive == CreateSignal
                            && call.value_first
                            && let Some(getter) = call.getter
                        {
                            if call.setter.is_none_or(|setter| uses_of(setter).is_empty()) {
                                setterless.insert(getter);
                            }
                            if let Some(&first) = firsts.get(node) {
                                held.insert(getter, first);
                            }
                        }
                        if let (Some(getter), Some(setter)) = (call.getter, call.setter) {
                            setters.insert(getter, setter);
                            if let Some(first) = uses_of(setter).first() {
                                changing.insert(getter, Writer::Setter(first.1.span));
                                // A plain signal: `createSignal` given a value, never a
                                // function (a derived signal changes with what its function
                                // reads, whatever its setter does: #166 round 3, 1).
                                if call.primitive == CreateSignal && call.value_first {
                                    plain_signals.insert(getter);
                                    if call.arity == Some(1)
                                        && let Some(initial) =
                                            initials.get(node).and_then(|span| text(*span))
                                    {
                                        initial_of.insert(setter, initial);
                                    }
                                }
                            }
                        }
                    }
                    CreateMemo => {
                        if let (Some(result), Some(&returned)) =
                            (call.result, memo_returns.get(node))
                        {
                            memos.push((result, returned));
                        }
                        let function = call
                            .callbacks
                            .iter()
                            .find(|(index, _)| *index == 0)
                            .map(|(_, function)| *function);
                        if let (Some(result), Some(function)) = (call.result, function)
                            && !functions[function.index()].deferred
                        {
                            computed.insert(function, result);
                        }
                    }
                    _ => {}
                }
            }
            let mut readers: FxHashMap<SymbolId, Vec<(SymbolId, Span)>> = FxHashMap::default();
            for (symbol, used) in &uses {
                solid_kernel::work::tick();
                if used.certain
                    && matches!(used.kind, UseKind::Call { .. })
                    && matches!(tracked.get(symbol), Some(Tracked::Accessor | Tracked::Memo))
                    && let Some(reader) = computed.get(&used.from)
                {
                    readers
                        .entry(*symbol)
                        .or_default()
                        .push((*reader, used.span));
                }
            }
            let mut pending: Vec<SymbolId> = changing.keys().copied().collect();
            while let Some(source) = pending.pop() {
                solid_kernel::work::tick();
                for &(reader, read) in readers.get(&source).map_or(&[][..], Vec::as_slice) {
                    solid_kernel::work::tick();
                    if let std::collections::hash_map::Entry::Vacant(entry) = changing.entry(reader)
                    {
                        entry.insert(Writer::Read(read));
                        pending.push(reader);
                    }
                }
            }
            // The setter uses that write the value their plain signal was given
            // ([`Never::Inert`]): a direct call of the setter (its recorded call, by the use's
            // link) given, as its only argument, a literal of the same text as the signal's
            // only argument (Solid's default `equals` is `===`), or another literal that the
            // statements right after it overwrite with that one before any code runs
            // ([`Walk::reverted`]: Solid 2.0.4 stages a write until its flush, reads return the
            // committed value, and a staged write that nets to it commits nothing). One pass
            // over the uses.
            if !initial_of.is_empty() {
                for raw in &self.uses {
                    solid_kernel::work::tick();
                    if let UseKind::Call { .. } = raw.used.kind
                        && let Some(initial) = initial_of.get(&raw.symbol)
                        && let Some(record) = raw.link.map(|link| &self.calls[link as usize])
                        && !record.plain
                        && record.spread.is_none()
                        && let Some(literal) = record.literal
                        && (text(literal) == Some(*initial)
                            || self.reverted.get(&record.node).and_then(|last| text(*last))
                                == Some(*initial))
                    {
                        unchanged.insert(raw.used.span.start);
                    }
                }
            }
        }
        // What may hold a function nothing runs ([`Calls::dormant`]): decided when first
        // asked, not here (#207).
        let dormant = if opaque {
            Dormant::default()
        } else {
            Dormant {
                members: std::mem::take(&mut self.members),
                classes: std::mem::take(&mut self.classes),
                cleared: std::mem::take(&mut self.cleared),
            }
        };
        let depths = &self.depths;
        let keyed_safe = &self.keyed_safe;
        let plain_writes = &self.plain_writes;
        let closed = |symbol: SymbolId, shape: Shape, origin: DataOrigin| {
            let Shape {
                objects,
                frozen,
                functions,
            } = shape;
            // Closure and write evidence are answered independently: every use is seen, and a
            // member write that may change what a chain reads (`Written`) wins over an export or
            // an escape seen before it, then an escape over an export (code of the module may
            // write through what it is given: an alias, a call), so a reader can tell "no
            // write of the module is seen, other modules may write it" (`Exported` alone).
            let mut written: Option<Span> = None;
            let mut escapes: Option<Span> = None;
            let mut exported = false;
            for (_, used) in uses_of(symbol) {
                solid_kernel::work::tick();
                // A value passed on is no object only below the deepest level that may hold
                // one, and a function is an object at any level (its own members, its
                // `prototype`: whoever receives it can define a getter there), frozen or not.
                // Or, per key, one whose static keys lead out of the literal's own objects
                // and functions (into a primitive, or what a primitive or `Object.prototype`
                // gives).
                let deeper = || {
                    !functions && depths.get(&used.span.start).copied().unwrap_or(0) > objects
                        || keyed_safe.contains(&used.span.start)
                };
                match used.kind {
                    UseKind::Member { write: false } | UseKind::Typeof => {}
                    UseKind::Member { write: true } if plain_writes.contains(&used.span.start) => {
                        written.get_or_insert(used.span);
                    }
                    UseKind::MemberEscape | UseKind::MethodCall if deeper() => {}
                    UseKind::Export => exported = true,
                    UseKind::Member { write: true } => {
                        return Data::Unknown(Undecided::Written(used.span));
                    }
                    _ => {
                        escapes.get_or_insert(used.span);
                    }
                }
            }
            if let Some(span) = escapes {
                return Data::Unknown(Undecided::Escapes(span));
            }
            match (exported, written) {
                // Exported and written by the module (with a primitive, from anywhere: a
                // template of a prop is the prop's text): the module's write, never only
                // another module's.
                (true, Some(span)) => return Data::Unknown(Undecided::Written(span)),
                (true, None) => return Data::Unknown(Undecided::Exported),
                (false, _) => {}
            }
            Data::Closed(Closed {
                written: written.is_some(),
                frozen,
                origin,
            })
        };
        let mut data: FxHashMap<SymbolId, Data> = FxHashMap::default();
        if !opaque {
            for (symbol, shape) in candidates {
                solid_kernel::work::tick();
                data.insert(symbol, closed(symbol, shape, DataOrigin::Literal));
            }
            if host.bundled {
                for (symbol, import) in imports.iter() {
                    solid_kernel::work::tick();
                    if import.kind == ImportKind::Stylesheet {
                        let shape = Shape {
                            objects: 0,
                            frozen: false,
                            functions: false,
                        };
                        data.insert(symbol, closed(symbol, shape, DataOrigin::Stylesheet));
                    }
                }
            }
        }

        // The innermost function from each offset on: a sweep over the spans by start (outer
        // first), popping each function where it ends.
        let mut order: Vec<FnId> = (1..functions.len() as u32).map(FnId).collect();
        order.sort_unstable_by_key(|id| {
            let span = functions[id.index()].span;
            (span.start, std::cmp::Reverse(span.end), *id)
        });
        let mut bounds = vec![(0, FnId::MODULE)];
        let mut open = vec![FnId::MODULE];
        let close = |open: &mut Vec<FnId>, bounds: &mut Vec<(u32, FnId)>, before: u32| {
            while open.len() > 1 {
                solid_kernel::work::tick();
                let top = functions[open[open.len() - 1].index()].span.end;
                if top > before {
                    break;
                }
                open.pop();
                bounds.push((top, open[open.len() - 1]));
            }
        };
        for id in order {
            solid_kernel::work::tick();
            let start = functions[id.index()].span.start;
            close(&mut open, &mut bounds, start);
            open.push(id);
            bounds.push((start, id));
        }
        close(&mut open, &mut bounds, u32::MAX);

        Calls {
            functions,
            by_node: self.by_node,
            sites,
            sites_at,
            out,
            out_at,
            bindings,
            data,
            tracked,
            changing,
            setterless,
            plain_signals,
            unchanged,
            dormant,
            held,
            writes: std::mem::take(&mut self.writes),
            memos,
            ranges: std::sync::OnceLock::new(),
            inert: std::sync::OnceLock::new(),
            values: if opaque {
                kinds::Values::default()
            } else {
                std::mem::take(&mut self.values)
            },
            kinds: std::sync::OnceLock::new(),
            setters,
            canonical: canonical_of,
            uses,
            uses_at,
            primitives,
            components: if opaque {
                FxHashMap::default()
            } else {
                self.components
                    .iter()
                    .filter(|(_, _, resolved)| *resolved)
                    .map(|(node, component, _)| (*node, *component))
                    .collect()
            },
            callbacks: callbacks
                .into_iter()
                .map(|(function, role, call, _)| (function, role, call))
                .collect(),
            opaque,
            bounds,
            runs,
            bundled: host.bundled,
            solid_jsx: host.solid_jsx,
            function_uses,
        }
    }
}
