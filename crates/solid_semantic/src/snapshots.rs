//! Values read once in a component's body, and when the functions written there run after it
//! (FACTS2 §3 E + S, the base of the `solid/reactivity` stack).
//!
//! Answers, each computed once and kept by symbol, by reference and by [`FnId`]:
//!
//! - **[`Captures::snapshot`]**: does this `const`, written at the top level of a
//!   component-shaped function's body ([`crate::components`]), hold a value read once from a
//!   reactive source, at a path the module shows can change, so that code reading the binding
//!   later reads the value it had when the body ran ([`Snapshot`])? One [`Captures`] per
//!   component. A `const` that reads a source without that proof says why
//!   ([`Captures::unproven`], [`Unproven`]).
//! - **[`Timing::reruns`]**: does this computation (a compute function, a derived signal's or
//!   store's function, a native element's function child) run again later, because its own code
//!   reads, whenever it runs, a source that changes ([`Rerun`])?
//! - **[`Timing::after`]**: can this function run after the code of an enclosing function (its
//!   anchor, [`After::anchor`]) returned, in a later task, flush or event, by a path the module
//!   shows ([`After`])?
//! - **[`Timing::strict`]**: can this function run where a read of a source is not a plain
//!   read (a component's setup, an effect's callback, a caller the module does not show)?
//! - **[`Timing::detached`]**: can this function's code run under an owner the module does not
//!   show to outlive it (`createRoot(d => { …; d(); })`)?
//! - **[`Placements`]** (`placements`): where each reference is read, the module's components
//!   and what function literals return; **[`Stores`]** (`stores`): which paths of a store the
//!   module writes.
//!
//! One [`Timing`] per module, on the module's premise-free answers ([`Settled`]).
//!
//! # Three different claims
//!
//! The fact keeps apart what the first version conflated (review of PR #4, blocker 5):
//!
//! 1. **a read subscribes** (the evaluation fact, [`Calls::tracked`]);
//! 2. **a computation can run again** ([`Timing::reruns`]): its own code reads, whenever it
//!    runs, a value that can change;
//! 3. **the value read at this path can change** (a snapshot's source): a writer of that very
//!    path. A change to an object is not a change to every value read from it: an object keeps
//!    its identity while its members change, and members stay reactive however they are
//!    reached. So only these are sources:
//!    - a signal's accessor, called (`count()`), whose setter is used ([`Calls::changes`]);
//!    - a member of a component's props object (`props.id`: the props premise below), one
//!      member deep, at a key the object does not hide ([`PropsObject::hidden`]);
//!    - a static member chain of a store (`state.user.name`) at a path the module writes
//!      ([`Stores::changes`]: a write at the path or at a prefix of it, not deeper);
//!    - a memo's accessor, called (`total()`), or a derived signal's, when its function re-runs
//!      on a read its returned value is computed from ([`Timing::changes`],
//!      [`Placements::results`]): `createMemo(() => { s(); return "x"; })` re-runs and returns
//!      the same value.
//!
//!    Not sources ([`Unproven`]): a member of a value (`props.user.name`, `user().name`,
//!    `const { a } = user()`: [`Unproven::Field`], the prop or the signal may be replaced while
//!    the member read from it stays the same object); a key `omit` removes or a later argument
//!    of `merge` defines ([`Unproven::Hidden`]); a store path nothing writes
//!    ([`Unproven::Store`]); an array pattern ([`Unproven::Iterated`]: it reads through the
//!    iterator, which no index read repeats).
//!
//! # Premises
//!
//! - **The props premise** (Solid's component contract): a component-shaped function's props
//!   parameter (a plain identifier, never written) and the objects Solid's `merge` and `omit`
//!   derive from it in `const`s at its top level ([`PropsObject`]) hold props whoever renders it
//!   may pass as getters of expressions the compiler wraps. A member of one may change. Not
//!   proven in the module: the evaluation fact answers such a read
//!   [`crate::evaluation::Undecided::Props`], since `<Row n={1} />` passes a plain value. Every
//!   answer that rests on it says so ([`Source::Props`], [`Rerun::premise`]), and a snapshot
//!   made of prop reads only lists them ([`Snapshot::props`]) for a rule to ask the per-prop
//!   constancy fact (`crate::prop_constancy`) whether any can change, through what each props
//!   object is derived from ([`PropsObject::from`], [`Captures::props_constant`]). `merge` is
//!   followed when every argument is a props object or an object literal of plain static keys
//!   (the keys of the literals after the last props object are hidden); `omit` when every key
//!   is a string literal (those keys are hidden). An alias of a props object (a `const` or a
//!   `let` at the top level, never written, whose initializer through TypeScript's wrappers is
//!   a props object's binding: `const p = props`) is the same object, with the same hidden
//!   keys.
//! - **The owner premise**: the owner a component's setup runs under outlives the setup (a
//!   component is not rendered in a root disposed before it returns).
//! - **The read contract**: reading a source again (a prop, an accessor's call, a store's
//!   member) has no effect but the subscription, as Solid itself repeats such reads at will.
//!   [`Inline::Exact`] rests on it; nothing else is ever repeated.
//! - A candidate the type layer decides ([`Source::Accessor`]): a call with no argument of a
//!   stable binding (a `const` or an import never written), or of a member of one or of a props
//!   object, that the origins do not rule out as an accessor
//!   ([`crate::origins::Accessor::No`]); the answer holds only if every
//!   [`Snapshot::candidates`] is proven an accessor.
//!
//! # Snapshots
//!
//! A `const` declarator at the top level of a component-shaped function's body (or a `let`'s,
//! when no reference writes any binding it declares: it holds its initializer's value, as a
//! `const` would; a `let` written anywhere, even later or by the same value, is not followed),
//! whose
//! initializer (through TypeScript's wrappers) is made only of:
//!
//! - **leaves read once**: a source above;
//! - **neutral leaves**: literals, a binding never written (not a props object, not a reactive
//!   source itself: those are no read), a static member chain of one, a global;
//! - **operators**: template literals, unary (not `delete`), binary and logical operators and
//!   conditionals; a product that is `+0` whatever its sources hold (one factor only ever `0`,
//!   the other only ever a finite number at least `+0`: `0 * b()`, `n() * m()` with `m` always
//!   `0`; `Calls::range`, #207) is a neutral leaf, its reads no evidence;
//! - **rendered branches** (research C6, #189): JSX (an element or a fragment, through
//!   parentheses and TypeScript's wrappers) written directly as a conditional's branch or a
//!   logical operator's right operand (`b() ? <i /> : <b />`, `props.on && <Panel />`). The
//!   compiler wraps every expression inside it, and a component it creates runs untracked: it
//!   reads nothing once and proves nothing; only which branch was chosen is read once. Not
//!   walked, and no evidence; the snapshot says so ([`Snapshot::rendered`]),
//!
//! with at least one leaf read once evaluated whenever the initializer is (not the right operand
//! of a logical operator, not a conditional's branch: such a read may never run, and is no
//! evidence; a candidate's call there is not decided at all; nor is a read of a source whose
//! value is not shown to change, [`Unproven`]). The binding holds a value computed
//! from reads made once ([`Snapshot::derived`] when the initializer is more than one read).
//!
//! [`Snapshot::inline`] says whether writing the read where the binding is used runs exactly
//! the same read and nothing else ([`Inline::Exact`]: the initializer is one proven source's
//! read; the caller still checks [`Snapshot::roots`] mean the same names there). A computed
//! initializer ([`Unsafe::Computed`]) would run its other leaves and its operators' conversions
//! again (a getter, `valueOf`); a candidate ([`Unsafe::Typed`]) is an accessor by its type only,
//! and a type proves nothing of what a call runs.
//!
//! A destructuring `const` of a store or of a static member chain of one, with plain bindings
//! at static keys (`const { a, 'b-c': b } = state.user`): each local is a snapshot of that
//! member ([`Snapshot::member`]), read as the member read would. Destructuring the props object
//! or a prop's value is `solid/no-destructure`'s.
//!
//! **Derived functions** ([`Snapshot::through`]): a `const` at the top level of the
//! component's body, declared before the statement that calls it, whose initializer (through
//! TypeScript's wrappers) is an arrow with no parameter, not `async`, whose body is an
//! expression (`const full = () => props.first + props.last`). Each call evaluates that
//! expression again, and nothing else. So a top-level `const` whose initializer is a call of one
//! with no argument (`const label = full()`) holds what `const label = <the body>` would hold,
//! read once when the call ran: it is a snapshot exactly when that `const` would be one, with
//! the body's source, derivation, inlining, candidates and pending memos. Its read is the call,
//! its only root the callee (a binding never written): writing `full()` where the local is used
//! evaluates the body again, which is the body's read alone when the body is
//! [`Inline::Exact`]. A body is decided once per component, however many `const`s call it, and
//! is not followed into another derived function's call (no leaf the walk decides): nothing
//! recurses. Not followed: a function declaration or expression, a block body, a parameter, a
//! function declared at the module's top level or elsewhere, a call with an argument, a call
//! inside a larger initializer (`full() + "!"`), a destructuring (`const { a } = full()`).
//!
//! **Functions called in place** at the top level of the component's body: a call whose callee
//! (through parentheses and TypeScript's wrappers) is an arrow with a block body or a
//! `function` expression, neither `async` nor a generator, not an optional call, not a named
//! `function` expression whose body refers to its name (it can call itself again later), any
//! parameters and arguments (an IIFE; a `.tsrx` code block in setup lowers to one), written as
//! a declarator's initializer (any kind), an expression statement or the `return`'s value. It
//! runs once, when that statement does, so its block's statements are read as the body's are:
//! its top-level `const`s are snapshots on the same terms, and the functions it calls in place
//! the same way are followed, through a worklist (nothing recurses). Not one written in JSX, in
//! a closure, on a branch or in a larger expression: it runs when that does. And a top-level
//! `const` whose initializer is `(() => expression)()` (an arrow with no parameter, not
//! `async`, whose body is an expression, called with no argument) holds what `const x =
//! expression` would: it evaluates `expression` once, and nothing else.
//!
//! [`Snapshot::intended`]: a snapshot spelled as one on purpose (eslint-plugin-solid's
//! convention): the local, or the prop's key, named `initial*`, `default*` or `static[A-Z]*`,
//! or `props.children` (resolved once on purpose, as `children()` does); for a derived
//! function's call, the function's name too.
//!
//! # Re-runs
//!
//! A function in the [`Scheduled::Computation`] or [`Scheduled::Inserted`] role re-runs when its
//! own code (not a function it holds: an `untrack` callback is another function) reads, at a use
//! evaluated whenever it runs ([`crate::calls::Use::certain`]): a call of an accessor or a memo
//! that changes, a member chain of a store whose path the module writes ([`Stores::read`]; not
//! a method call: an inherited method is handed out untracked), or a member of a props object
//! (premise). Not an `async` function or a generator: a read after its first `await` or `yield`
//! subscribes nothing. One worklist over the uses of the sources, to a fixed point through
//! memos: each source's uses are visited once.
//!
//! # After
//!
//! [`After`] holds when a path the module shows runs the function after its anchor's
//! synchronous code returned, and names the first role on it:
//!
//! - [`Scheduled::Handler`] (dispatched later; not under a universal renderer, which binds
//!   event props its own way), [`Scheduled::Timer`], [`Scheduled::Observer`]: anchored at the
//!   holder;
//! - [`Scheduled::Cleanup`], a computation or a function child that re-runs (its untracked code
//!   runs again later), an effect half (`createEffect`, `createRenderEffect`) whose compute
//!   function re-runs: anchored at the holder, when the holder is not [`Timing::detached`];
//! - inherited, with the anchor kept: by a function written in one that is [`When::Now`] or
//!   scheduled in any role (it is created by a run of that function, so it runs after it
//!   started), by the function literal a proven `untrack` call there runs at once, and by every
//!   function a synchronous site there calls (a helper a handler calls).
//!
//! Not [`After`]: [`Scheduled::Microtask`] (it runs in the task that queued it, before the
//! flush Solid schedules for a write made after the body; only code that calls `flush()` itself
//! in that task commits a write first: `solid_equiv/tests/stale_captures.rs` shows both),
//! [`Scheduled::Render`], a computation that does not re-run (it runs once, when
//! created), an effect half whose compute does not re-run (once, at the first flush), and any
//! function whose runs the module does not show ([`When::Unknown`] without a synchronous site
//! from a function that is [`After`]).
//!
//! # Detached and strict
//!
//! Both are closures over the same three edges as `After` (a function written in another and
//! run while it runs, a proven `untrack` literal, a synchronous call site), from their seeds:
//!
//! - **detached** (the owner current when the function's code runs may be disposed at any
//!   time, or is none): a `createRoot` or `runWithOwner` callback; a function whose runs the
//!   module does not show (it escapes, a foreign component's props run it, two roles); a
//!   handler, a timer's, a microtask's or an observer's callback, a cleanup, an effect half.
//!   Never a component-shaped function (the owner premise). So a cleanup or a computation
//!   registered by a helper that a `createRoot` callback calls is detached, however the helper
//!   is written; [`Timing::detached`] also covers a computation created there (its children
//!   inherit it).
//! - **strict** (Solid 2.0.4's development build warns `STRICT_READ_UNTRACKED` on a read of a
//!   source there, and throws `PENDING_ASYNC_UNTRACKED_READ` when the source is pending): a
//!   component-shaped function's own setup, an effect half, a function whose runs the module
//!   does not show. A use in such a function is still stale; reading the source there is not
//!   the fix.
//!
//! In a module that may be opaque ([`may_be_opaque`]: a classic script, sloppy code, an `eval`
//! anywhere: any name may be rebound) nothing is a snapshot.
//!
//! # Shapes changed since the first version (for the consumers stacked on this fact)
//!
//! - [`Snapshot::member`] is the destructured key (`Option<String>`): the `Member` enum and its
//!   array index are gone (an array pattern is [`Unproven::Iterated`]).
//! - [`Snapshot::inline`] is new; a fix is offered only on [`Inline::Exact`].
//! - [`Captures::props`] lists [`PropsObject`]s (with their hidden keys), not symbols.
//! - [`Timing`] is the module's, not a component's: [`Timing::after`] answers for any function,
//!   and the caller checks the anchor is inside its component ([`Settled::within`]).
//! - [`Sources`] gained `written`, `stores` and `solid` (each kept by the host).
//! - [`Snapshot::through`] is new (derived functions, above).
//! - A [`Captures`] also holds the snapshots of the functions its component calls in place
//!   (above): a snapshot's binding may be declared in such a block, not only in the body.
//! - A snapshot's binding may be a `let` no reference writes; [`PropsObject`]s include the
//!   aliases of props objects, and [`PropsObject::hidden`] is shared (`Arc<[String]>`).
//! - A choice's JSX branch is no obstacle (research C6): [`Snapshot::rendered`] marks such a
//!   snapshot, which a reader that follows uses of the binding may decline; and
//!   [`Captures::derived`] holds what a call of a derived function whose body is a choice reads,
//!   called or not.
//!
//! # Cost
//!
//! Whether a `let` is written, like any binding, is the host's answer kept by symbol. An alias
//! shares its object's hidden keys: n aliases of an object hiding k keys cost n + k.
//!
//! Each input is built only when an answer needs it ([`Sources`]): [`Captures::find`] reads a
//! component's own top-level statements, scoping and imports; the call graph, the origins and
//! the evaluation fact (with the constants) only for a leaf that is a call with no argument or
//! a member chain on a binding other than a props object, in a module that imports one of
//! Solid's sources (or for a candidate the type layer would decide). Whether a binding is
//! written is asked of the host, which keeps the answer by symbol ([`Sources::written`]): n
//! leaves on one binding scan its references once. Leaves are found with an explicit stack, so
//! an initializer's nesting costs no stack. [`Placements`] and [`Stores`] are one walk of the
//! module each (the second only when a store's setter is bound). [`Settled`] is one pass over
//! the module's sources' uses (to a fixed point through memos, each use visited once);
//! [`Timing`] one pass over the module's functions, their sites and the props objects' uses,
//! whatever the nesting of its components. A derived function's body is decided once
//! ([`Snapshot::through`]); each call's snapshot holds one root (the callee) and shares the
//! body's [`Snapshot::candidates`], so k calls of a body of n leaves cost n + k, not n × k.
//! Linear in the module.

pub mod placements;
pub mod stores;

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_str::CompactStr;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

pub use self::placements::{Placement, Placements, Read};
pub use self::stores::{Stores, Unwritten};
use crate::calls::{
    Calls, Changes, FnId, Role, Scheduled, SiteKind, SolidPrimitive, Tracked, Unrun, UseKind, When,
};
use crate::evaluation::{Reruns, Slots, Unchanging, Undecided};
use crate::imports::Imports;
use crate::origins::{Accessor, Holds, Origins};

/// What the fact reads, each built only when an answer needs it (a host keeps them in slots
/// built on first use: `solid_check`'s `CheckCx`).
pub trait Sources {
    fn scoping(&self) -> &Scoping;
    fn imports(&self) -> &Imports;
    /// The value origins (`crate::origins`): asked only about a candidate for the type layer.
    fn origins(&self) -> &Origins;
    /// The call graph (`crate::calls`), built with the module's host.
    fn calls(&self) -> &Calls;
    /// The evaluation fact's answer for `expression` slot by slot (`crate::evaluation`), kept
    /// by node.
    fn slots(&self, expression: &Expression<'_>) -> Slots;
    /// The evaluation fact's summary for `expression` ([`Slots::reruns`]).
    fn reruns(&self, expression: &Expression<'_>) -> Reruns {
        self.slots(expression).reruns()
    }
    /// Whether any reference writes `symbol`, kept by symbol ([`written`] computes the scopes'
    /// answer; a host adds the writes they see as reads: `solid_check`'s, a JSX `ref` the compiler
    /// assigns).
    fn written(&self, symbol: SymbolId) -> bool;
    /// The store write paths (`stores`), built on first use.
    fn stores(&self) -> &Stores;
    /// Which of Solid's names the module imports ([`Imported::of`]), kept.
    fn solid(&self) -> Imported;
}

/// Whether any reference writes `symbol`: one scan of its references (a host keeps the answer,
/// [`Sources::written`]).
pub fn written(scoping: &Scoping, symbol: SymbolId) -> bool {
    scoping.get_resolved_references(symbol).any(|reference| {
        solid_kernel::work::tick();
        reference.is_write()
    })
}

/// Which of Solid's names the module imports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// A signal's, a memo's or a store's primitive: only then can the call graph prove a
    /// source ([`Calls::tracked`] needs a proven import).
    pub sources: bool,
    /// `merge` or `omit`: only then can a props object be derived.
    pub derives: bool,
}

impl Imported {
    pub fn of(imports: &Imports) -> Imported {
        Imported {
            sources: imports.imports_solid(&[
                "createSignal",
                "createOptimistic",
                "createStore",
                "createOptimisticStore",
                "createProjection",
                "createMemo",
                "createDeferred",
            ]),
            derives: imports.imports_solid(&["merge", "omit"]),
        }
    }
}

/// Whether `program` may be opaque to the facts (a cheap superset of [`Calls::opaque`], which
/// needs the call graph): a possible classic script (no `import`, no `export`:
/// [`crate::script::is_script`]), sloppy code, or a name `eval` anywhere (bound or not: any
/// call of it may be a direct eval). `with` is a syntax error in a strict module.
pub fn may_be_opaque(program: &Program<'_>, scoping: &Scoping) -> bool {
    crate::script::is_script(program)
        || !scoping
            .scope_flags(scoping.root_scope_id())
            .is_strict_mode()
        || scoping.root_unresolved_references().contains_key("eval")
        || scoping.symbol_names().any(|name| name == "eval")
}

/// What a snapshot was read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A signal's accessor, called.
    Signal,
    /// A memo's accessor, called.
    Memo,
    /// A store's member.
    Store,
    /// A member of a component's props (the props premise).
    Props,
    /// A call the type layer is asked to prove an accessor's ([`Snapshot::candidates`]).
    Accessor,
}

/// A call the type layer is asked to prove an accessor's ([`Source::Accessor`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// The token asked about: the callee's name, or the last member's property.
    pub span: Span,
    /// The binding the callee is, or is a member of.
    pub symbol: SymbolId,
    /// `ns.member()` with `symbol` a namespace import: the member's name.
    pub property: Option<String>,
}

/// Whether writing a snapshot's read where the binding is used runs exactly the read the
/// binding made, and nothing else ([`Snapshot::inline`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inline {
    /// The initializer is one proven source's read (the read contract of the module
    /// documentation): a prop, an accessor's or a memo's call, a store's member chain.
    Exact,
    /// Not proven, and why.
    Unproven(Unsafe),
}

/// The static type of the read against the binding's ([`Snapshot::typed`]): what a rule that
/// writes the read where the binding is used must write for TypeScript to accept it there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    /// The initializer is the read, parentheses aside: the binding has the read's type.
    Same,
    /// TypeScript's wrappers sit between the initializer and the read (`props.text!`,
    /// `props.text as string`, `satisfies`, `<T>x`, an instantiation, in the expression a
    /// function called in place returns too): the outermost one's span, the expression whose
    /// type the binding has. None of them runs code.
    Wrapped(Span),
    /// A type is written on the binding (`const t: T = …`): the binding's type may be another
    /// than the read's.
    Annotated,
}

/// Why a snapshot's read is not proven safe to repeat ([`Inline::Unproven`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsafe {
    /// Computed from more than one read: its other leaves (a member of an object that may hold
    /// a getter, a call) and its operators' conversions (`valueOf`, `toString`) would run again.
    Computed,
    /// A candidate: an accessor by its type only, which proves nothing of what a call runs.
    Typed,
}

/// Why a `const` that reads a reactive source is not a snapshot ([`Captures::unproven`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unproven {
    /// A member of a value: of a prop's (`props.user.name`), of what an accessor returns
    /// (`user().name`, `const { name } = user()`). The source may be replaced while the member
    /// read from it stays the same object, whose own members are read live.
    Field,
    /// A key the props object hides: `omit`'s, or one a later argument of `merge` defines.
    Hidden,
    /// A store's path the module does not show written.
    Store(Unwritten),
    /// An array pattern: it reads through the value's iterator, which no member read repeats.
    Iterated,
}

/// A `const` holding a value read once ([`Captures::snapshot`]). A copy is charged its roots
/// to the work counter ([`Clone`]).
#[derive(Debug)]
pub struct Snapshot {
    /// The read as written: the initializer, without TypeScript's wrappers.
    pub read: Span,
    /// The read's static type against the binding's ([`Typed`]).
    pub typed: Typed,
    /// A destructured local: the key of the read it holds.
    pub member: Option<String>,
    /// The first source read once, in evaluation order.
    pub source: Source,
    /// Computed from more than one leaf (`count() * 2`).
    pub derived: bool,
    /// Whether the read can be written where the binding is used.
    pub inline: Inline,
    /// The identifiers the read refers to (their spans) and their bindings (none: a global):
    /// each must mean the same where the read is inlined.
    pub roots: Vec<(Span, Option<SymbolId>)>,
    /// The calls the type layer must prove accessors for the binding to be a snapshot. Shared:
    /// every call of one derived function holds its body's list ([`Snapshot::through`]), which
    /// a rule asks about once for all of them.
    pub candidates: Arc<[Candidate]>,
    /// Spelled as a snapshot on purpose (see the module documentation).
    pub intended: bool,
    /// The computed sources (memos, derived signals) the read waits on, when it reads no other
    /// source once: every one read whenever the initializer is, in evaluation order (each leaf
    /// in its own slot, research 2.9: not only the first). Empty when a proven source is read
    /// once ([`Snapshot::source`]). A snapshot only if [`Timing::changes`] says one of them
    /// changes: a reader states which it asks ([`Snapshot::waits_on_a_change`]: the first,
    /// `main`'s). Shared, as [`Snapshot::candidates`].
    pub pending: Arc<[SymbolId]>,
    /// The read is a call of this derived function (see the module documentation): `read` is
    /// the call (`full()`), `roots` its callee, and the other fields are its body's.
    pub through: Option<SymbolId>,
    /// A snapshot only because a plain signal proven never to change selects a branch of its
    /// initializer (`crate::evaluation::held`, the grant of `Never`: `a() || b()`, `a` holding
    /// `false`): `main`'s walk, which keeps every such branch conditional, finds none. Built by
    /// a stricter walk: its only source is a props member (the props premise); a signal, a
    /// memo, a derived signal or a store decides nothing there, and a call the type layer
    /// would be asked about declines it. What it holds changes value; a reader that asks more
    /// (a test's truthiness) declines it.
    pub folded: bool,
    /// When `main`'s walk found a snapshot of computed sources alone ([`Snapshot::pending`])
    /// and a held signal selects a branch of the initializer: whether the stricter walk of
    /// [`Snapshot::folded`] found a source read once. The grant beside `main`'s answer, which
    /// the other fields keep: [`Snapshot::waits_on_a_change`] holds then, a reader of the
    /// first pending source alone does not ask it.
    pub granted: bool,
    /// When every read the initializer makes (on a branch that may not run too) is a member of
    /// one of the component's props objects ([`Source::Props`]): each one, the object and the
    /// key (inline: no allocation for a key of up to 24 bytes). `None` when anything else is read (a signal,
    /// a memo, a store, a candidate, a read declined with a reason). A rule may then ask whether
    /// those props ever change ([`Captures::props_constant`]): if none does, nothing the
    /// snapshot holds can go stale. Shared, as [`Snapshot::candidates`].
    pub props: Option<Arc<[(SymbolId, CompactStr)]>>,
    /// A branch of a choice in the initializer is JSX (`b() ? <i /> : <b />`: rendered branches
    /// in the module documentation, research C6): the binding holds the nodes of the branch
    /// chosen when the body ran. Its source is read in a test (a conditional's, a logical's
    /// left operand), never in a branch, which is no evidence. Shared through a derived
    /// function's call ([`Snapshot::through`]).
    pub rendered: bool,
    /// A plain binding's initializer (`const x = a() && b()`, no member, no derived function)
    /// whose every leaf never changes ([`crate::evaluation::Slots::never`]: invariant, or a read
    /// of a plain signal proven never to change): it gives the same value whenever it is
    /// evaluated, so the binding holds what the read in place would, once what is left is
    /// proven ([`crate::evaluation::Unchanging::holds`], asked by the reader that would report
    /// the snapshot: #207). `None` anywhere else.
    pub never: Option<Unchanging>,
}

impl Snapshot {
    /// Whether the read waits on no computed source, or on a first one `changes` says changes
    /// (`main`'s policy: [`Snapshot::pending`] lists them all, but that another memo changes
    /// proves nothing of the value read, which arithmetic, a comparison or a conversion may
    /// absorb: `m() * n()` with `m` always `0`); or, when the reader `grants` (the props
    /// premise decides: the component may be rendered by a caller the module does not see),
    /// the stricter walk found a source read once ([`Snapshot::granted`]).
    pub fn waits_on_a_change(&self, grants: bool, changes: impl FnOnce(SymbolId) -> bool) -> bool {
        self.pending
            .first()
            .is_none_or(|&computed| changes(computed))
            || (grants && self.granted)
    }
}

/// Copying a snapshot copies its roots, as many as its read's leaves: one `memmove`, which
/// the scaling gate's counters and allocations do not see, so its bytes are charged here (as a
/// scan inside the standard library is charged per byte). A copy per derived function's call
/// was calls × body (opus-pr6 B1); the `stale-derived-call-roots` shape fails on it.
impl Clone for Snapshot {
    fn clone(&self) -> Self {
        solid_kernel::work::add(std::mem::size_of_val(&self.roots[..]));
        Self {
            read: self.read,
            typed: self.typed,
            member: self.member.clone(),
            source: self.source,
            derived: self.derived,
            inline: self.inline,
            roots: self.roots.clone(),
            candidates: Arc::clone(&self.candidates),
            intended: self.intended,
            pending: Arc::clone(&self.pending),
            through: self.through,
            folded: self.folded,
            granted: self.granted,
            props: self.props.clone(),
            rendered: self.rendered,
            never: self.never,
        }
    }
}

/// A computation that runs again later ([`Timing::reruns`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rerun {
    /// The first read found that makes it re-run.
    pub span: Span,
    /// Proven by the props premise only.
    pub premise: bool,
}

/// A function that can run after its anchor's synchronous code returned ([`Timing::after`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct After {
    /// The first role on the path: [`Scheduled::Handler`], [`Scheduled::Timer`],
    /// [`Scheduled::Observer`], [`Scheduled::Cleanup`], [`Scheduled::Computation`] or
    /// [`Scheduled::Inserted`] (re-run), [`Scheduled::Effect`] (either effect half).
    pub role: Scheduled,
    /// The function whose run the path starts after: the function runs after code of the
    /// anchor ran, in a later task, flush or event.
    pub anchor: FnId,
}

/// What the module's premises are (see the module documentation).
#[derive(Clone, Copy, Debug, Default)]
pub struct Premises {
    /// The module is compiled for a universal renderer, which binds event props its own way:
    /// no handler is [`After`].
    pub universal: bool,
}

/// A props object of a component (the props premise): the props parameter, what `merge` or
/// `omit` derives from one, or an alias of one (`const p = props`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropsObject {
    pub symbol: SymbolId,
    /// The keys whose value is not a prop's: `omit`'s keys, the keys of the object literals
    /// after the last props object given to `merge`. Sorted. Shared with the object's aliases,
    /// never copied per alias.
    pub hidden: Arc<[String]>,
    /// What the object is derived from: what a member read of it reads
    /// ([`Captures::props_constant`]).
    pub from: Derived,
}

/// The props objects [`Captures::props_constant`] follows for one answer, at most.
pub const PROPS_STEPS: usize = 16;

/// What a props object is derived from ([`PropsObject::from`]): an alias (`const p = props`)
/// is derived as its object is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Derived {
    /// The component's props parameter itself.
    Parameter,
    /// `omit(props, …keys)`: the object's members but its hidden keys, which it lacks.
    Omit(SymbolId),
    /// `merge(…)`: each key read from the last argument that has it, in argument order.
    Merge(Arc<Merged>),
}

/// The arguments of a `merge` that derives a props object ([`Derived::Merge`]), indexed once
/// for every read of it (opus-pr121 B2: a scan per read was n reads × n keys).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    /// The props objects among the arguments, each once, in first-seen order.
    pub props: Box<[SymbolId]>,
    /// The keys the object literals among the arguments hold, each with whether every value
    /// written at it is a literal (a string, number, boolean, `null` or bigint literal, a
    /// template without parts, a sign or `!` of a literal), which a plain object no other code
    /// holds keeps.
    pub literals: FxHashMap<CompactStr, bool>,
}

/// One component's props objects and snapshots ([`Captures::find`]).
#[derive(Debug, Default)]
pub struct Captures {
    /// The props objects (the premise), sorted by symbol.
    props: Vec<PropsObject>,
    /// The snapshots, in source order.
    snapshots: Vec<(SymbolId, Snapshot)>,
    /// Each snapshot's index in `snapshots`, by symbol.
    index: FxHashMap<SymbolId, usize>,
    /// The top-level `const`s that read a source without a proof it changes, and why.
    unproven: FxHashMap<SymbolId, Unproven>,
    /// [`Captures::derived`]: what a call of each derived function whose body is a choice
    /// holds, by the function's symbol.
    derived: FxHashMap<SymbolId, Snapshot>,
    /// [`Captures::props_constant`]'s answers, by object and key.
    constant: RefCell<FxHashMap<(SymbolId, CompactStr), bool>>,
}

impl Captures {
    /// The props objects and snapshots of the component-shaped function whose parameters and
    /// body statements these are (see the module documentation). `opaque`: the module may be
    /// opaque ([`may_be_opaque`]): nothing is decided.
    pub fn find<'a>(
        params: &FormalParameters<'a>,
        statements: &[Statement<'a>],
        sources: &dyn Sources,
        opaque: bool,
    ) -> Captures {
        if opaque {
            return Captures::default();
        }
        let mut walk = Walk {
            sources,
            props: props_objects(params, statements, sources),
            found: Vec::new(),
            unproven: FxHashMap::default(),
            derived: FxHashMap::default(),
            why: Cell::new(None),
            accessor_read: Cell::new(false),
        };
        walk.component(statements);
        let index = walk
            .found
            .iter()
            .enumerate()
            .map(|(at, (symbol, _))| (*symbol, at))
            .collect();
        Captures {
            props: walk.props,
            snapshots: walk.found,
            index,
            unproven: walk.unproven,
            derived: walk.derived,
            constant: RefCell::default(),
        }
    }

    /// The snapshot `symbol` holds, if it is one of this component's. Constant time.
    pub fn snapshot(&self, symbol: SymbolId) -> Option<&Snapshot> {
        self.index.get(&symbol).map(|&at| &self.snapshots[at].1)
    }

    /// Why `symbol`, a top-level `const` of this component that reads a reactive source, is no
    /// snapshot. `None` for a snapshot and for a `const` that reads no source. Constant time.
    pub fn unproven(&self, symbol: SymbolId) -> Option<Unproven> {
        self.unproven.get(&symbol).copied()
    }

    /// What a call of the derived function `symbol` holds (a snapshot of its body, read once
    /// where the call runs: [`Snapshot::through`]'s answer for `const x = symbol()`), when its
    /// body is a choice (a conditional or a logical operator, through parentheses and
    /// TypeScript's wrappers: research C6, `return pick()` in #189). The call must come after
    /// the declaration, which the caller checks. Constant time.
    pub fn derived(&self, symbol: SymbolId) -> Option<&Snapshot> {
        self.derived.get(&symbol)
    }

    /// The snapshots, in source order.
    pub fn iter(&self) -> impl Iterator<Item = (SymbolId, &Snapshot)> + '_ {
        self.snapshots
            .iter()
            .map(|(symbol, snapshot)| (*symbol, snapshot))
    }

    pub fn is_empty(&self) -> bool {
        self.snapshots.is_empty()
    }

    /// Whether a member of a props object at `key` never changes, by what the object is
    /// derived from ([`PropsObject::from`]), down to the props parameter, where `parameter`
    /// answers for the key (`crate::prop_constancy`, over the component's render sites):
    /// an alias reads its object; `omit` its object, or nothing at a key it hides (absent:
    /// `undefined`); `merge` every argument that may hold the key, each of which must be
    /// constant there: a literal's value a literal ([`Merged::literals`]), a props object's
    /// member by the same rule. An alias is derived as its object is. `false` for an object
    /// that is not one of this component's, and past [`PROPS_STEPS`] objects (a chain of
    /// `omit`s or `merge`s that long, or a `merge` of more distinct props objects, is not
    /// followed: the premise stays). Constant time: each object visited does a lookup and
    /// pushes at most [`PROPS_STEPS`] others, and each (object, key) is answered once, then
    /// kept (opus-pr121 B2).
    pub fn props_constant(
        &self,
        object: SymbolId,
        key: &str,
        parameter: &mut dyn FnMut(&str) -> bool,
    ) -> bool {
        solid_kernel::work::tick();
        let asked = (object, CompactStr::from(key));
        if let Some(&answer) = self.constant.borrow().get(&asked) {
            return answer;
        }
        let answer = self.follow(object, key, parameter);
        self.constant.borrow_mut().insert(asked, answer);
        answer
    }

    /// [`Captures::props_constant`]'s walk, for one (object, key).
    fn follow(&self, object: SymbolId, key: &str, parameter: &mut dyn FnMut(&str) -> bool) -> bool {
        let mut seen: Vec<SymbolId> = Vec::new();
        let mut work = vec![object];
        let mut asked = false;
        while let Some(symbol) = work.pop() {
            solid_kernel::work::tick();
            if seen.contains(&symbol) {
                continue;
            }
            if seen.len() == PROPS_STEPS {
                return false;
            }
            seen.push(symbol);
            let Ok(at) = self
                .props
                .binary_search_by_key(&symbol, |object| object.symbol)
            else {
                return false;
            };
            let object = &self.props[at];
            match &object.from {
                Derived::Parameter => {
                    if !asked {
                        if !parameter(key) {
                            return false;
                        }
                        asked = true;
                    }
                }
                Derived::Omit(of) => {
                    if object
                        .hidden
                        .binary_search_by(|hidden| hidden.as_str().cmp(key))
                        .is_err()
                    {
                        work.push(*of);
                    }
                }
                Derived::Merge(merged) => {
                    if merged.literals.get(key) == Some(&false) || merged.props.len() > PROPS_STEPS
                    {
                        return false;
                    }
                    for &of in merged.props.iter() {
                        solid_kernel::work::tick();
                        work.push(of);
                    }
                }
            }
        }
        true
    }

    /// The component's props objects (the props premise), sorted by symbol.
    pub fn props(&self) -> &[PropsObject] {
        &self.props
    }
}

/// The module's premise-free answers ([`Settled::find`]): which functions' own code is a tracked
/// position, which computations re-run on a source the module proves changes, which computed
/// sources change.
#[derive(Debug, Default)]
pub struct Settled {
    tracking: Vec<Option<Scheduled>>,
    /// Each function a primitive computes a source with (a memo's, a derived signal's or
    /// store's), and that source.
    computes: FxHashMap<FnId, SymbolId>,
    reruns: Vec<Option<Rerun>>,
    /// The computed sources whose function re-runs on a read its result is computed from.
    changing: FxHashSet<SymbolId>,
    /// An effect half's compute function.
    compute_of: FxHashMap<FnId, FnId>,
    /// Each proven `untrack` call's literal, by the function holding the call (sorted).
    untracked: Vec<(FnId, FnId)>,
    /// Whether a function is a proven `untrack` call's literal.
    untrack_literal: Vec<bool>,
    /// The functions written in each function (`children_at` indexes `children`).
    children: Vec<FnId>,
    children_at: Vec<u32>,
    /// Past the last function written in each function (they follow it: the walk numbers
    /// functions in pre-order).
    ends: Vec<u32>,
}

impl Settled {
    /// The premise-free answers of the module `calls` describes, with its store write paths
    /// and its use index (what function literals return).
    pub fn find(calls: &Calls, stores: &Stores, placements: &Placements) -> Settled {
        let (tracking, computes) = tracking(calls);
        let count = calls.functions().len();
        let mut settled = Settled {
            reruns: vec![None; tracking.len()],
            untrack_literal: vec![false; count],
            tracking,
            computes,
            ..Settled::default()
        };
        let mut seeds = Vec::new();
        for (_, call) in calls.primitive_calls() {
            if !call.proven {
                continue;
            }
            // A memo is no seed: it changes when its function re-runs on a read its result is
            // computed from, which the worklist finds from the signals and the stores.
            let symbol = match call.primitive {
                SolidPrimitive::CreateSignal
                | SolidPrimitive::CreateOptimistic
                | SolidPrimitive::CreateStore
                | SolidPrimitive::CreateOptimisticStore => call.getter,
                SolidPrimitive::CreateEffect | SolidPrimitive::CreateRenderEffect => {
                    if let [(0, compute), (1, effect), ..] = call.callbacks.as_slice() {
                        settled.compute_of.insert(*effect, *compute);
                    }
                    None
                }
                SolidPrimitive::Untrack => {
                    if let Some(&(0, function)) = call.literals.first() {
                        settled.untracked.push((call.from, function));
                        settled.untrack_literal[function.index()] = true;
                    }
                    None
                }
                _ => None,
            };
            // Only a write seen seeds: a write not shown and a proof it never changes both
            // leave the source out (silence: what reads only it is not shown to change).
            if let Some(symbol) = symbol
                && let Changes::Shown(_) = calls.changes(symbol)
            {
                seeds.push(symbol);
            }
        }
        seeds.sort_unstable();
        settled.untracked.sort_unstable();
        let mut added = Added::default();
        propagate(
            calls,
            stores,
            placements,
            &settled,
            &mut added,
            seeds.into_iter().map(|symbol| (symbol, false)),
            &[],
        );
        for (id, rerun) in added.reruns {
            settled.reruns[id.index()] = Some(rerun);
        }
        settled.changing = added.changing;
        // The functions written in each (counting sort by holder), and where each one's end.
        let mut children_at = vec![0u32; count + 1];
        for function in calls.functions() {
            if let Some(parent) = function.parent {
                children_at[parent.index() + 1] += 1;
            }
        }
        for index in 0..count {
            children_at[index + 1] += children_at[index];
        }
        let mut fill = children_at.clone();
        let mut children = vec![FnId::MODULE; children_at[count] as usize];
        let mut ends: Vec<u32> = (1..=count as u32).collect();
        for id in calls.ids() {
            if let Some(parent) = calls.get(id).parent {
                let slot = &mut fill[parent.index()];
                children[*slot as usize] = id;
                *slot += 1;
            }
        }
        for index in (0..count).rev() {
            if let Some(parent) = calls.functions()[index].parent {
                ends[parent.index()] = ends[parent.index()].max(ends[index]);
            }
        }
        settled.children = children;
        settled.children_at = children_at;
        settled.ends = ends;
        settled
    }

    fn children(&self, id: FnId) -> &[FnId] {
        &self.children
            [self.children_at[id.index()] as usize..self.children_at[id.index() + 1] as usize]
    }

    /// Whether the own code of `id` is a tracked position, and the role: a compute function, a
    /// derived signal's or store's function ([`Scheduled::Computation`]), a native element's
    /// function child ([`Scheduled::Inserted`]). A read of a source there subscribes the
    /// computation (outside `untrack`, which is another function). Constant time.
    pub fn tracking(&self, id: FnId) -> Option<Scheduled> {
        self.tracking.get(id.index()).copied().flatten()
    }

    /// Whether `id` is `holder` or a function written in it, at any depth. Constant time.
    pub fn within(&self, holder: FnId, id: FnId) -> bool {
        holder.index() <= id.index()
            && self
                .ends
                .get(holder.index())
                .is_some_and(|&end| id.index() < end as usize)
    }
}

/// The re-runs a worklist of sources causes (see the module documentation, "Re-runs"): each
/// source's certain reads in a tracked function's own code; a computed source whose function
/// re-runs on a read its result is computed from changes, and joins the worklist. `premise`: the
/// props objects (their members are read through getters that may change). Answers already in
/// `settled` stand.
fn propagate(
    calls: &Calls,
    stores: &Stores,
    placements: &Placements,
    settled: &Settled,
    added: &mut Added,
    seeds: impl IntoIterator<Item = (SymbolId, bool)>,
    premise: &[SymbolId],
) {
    let mut queue: Vec<(SymbolId, bool)> = seeds.into_iter().collect();
    // Visit premise-free sources first, so a re-run's evidence prefers a proven one.
    queue.reverse();
    while let Some((symbol, premised)) = queue.pop() {
        let tracked = if premise.binary_search(&symbol).is_ok() {
            Some(Tracked::Props)
        } else {
            calls.tracked(symbol)
        };
        for (_, used) in calls.uses(symbol) {
            solid_kernel::work::tick();
            if !used.certain {
                continue;
            }
            let member = matches!(
                used.kind,
                UseKind::Member { write: false } | UseKind::MemberEscape
            );
            let reads = match tracked {
                Some(Tracked::Accessor | Tracked::Memo) => {
                    matches!(used.kind, UseKind::Call { .. })
                }
                Some(Tracked::Props) => member,
                // The path read, not the store: a write elsewhere runs nothing again.
                Some(Tracked::Store) => member && stores.read_changes(used.span.start),
                None => false,
            };
            let from = used.from;
            // A read after an `await` or a `yield` subscribes nothing.
            if !reads || settled.tracking[from.index()].is_none() || calls.get(from).deferred {
                continue;
            }
            if settled.reruns[from.index()].is_none() {
                added.reruns.entry(from).or_insert(Rerun {
                    span: used.span,
                    premise: premised,
                });
            }
            if let Some(&computed) = settled.computes.get(&from)
                && !settled.changing.contains(&computed)
                && !added.changing.contains(&computed)
                && calls
                    .get(from)
                    .node
                    .and_then(|node| placements.results(node))
                    .is_some_and(|results| inside(results, used.span))
            {
                added.changing.insert(computed);
                queue.push((computed, premised));
            }
        }
    }
}

/// Whether `span` is inside one of `results` (disjoint, in source order).
fn inside(results: &[Span], span: Span) -> bool {
    let at = results.partition_point(|result| result.end < span.end);
    results
        .get(at)
        .is_some_and(|result| result.start <= span.start && span.end <= result.end)
}

/// What a worklist adds to [`Settled`]'s answers.
#[derive(Debug, Default)]
struct Added {
    reruns: FxHashMap<FnId, Rerun>,
    changing: FxHashSet<SymbolId>,
}

/// The module's re-runs under the props premise, and its `After`, strict and detached answers
/// ([`Timing::find`]).
#[derive(Debug)]
pub struct Timing {
    /// Re-runs the props premise adds, by function.
    reruns: FxHashMap<FnId, Rerun>,
    /// The computed sources whose function re-runs on a prop its result is computed from.
    changing: FxHashSet<SymbolId>,
    /// By function.
    after: Vec<Option<After>>,
    strict: Vec<bool>,
    detached: Vec<bool>,
}

impl Timing {
    /// The module's answers (see the module documentation), with its components' props objects
    /// as the premise ([`Placements::components`]).
    pub fn find(
        calls: &Calls,
        stores: &Stores,
        placements: &Placements,
        settled: &Settled,
        premises: Premises,
    ) -> Timing {
        let count = calls.functions().len();
        // The components, their uses deciding first (`Component::is_component`).
        let components: Vec<&placements::Component> = placements
            .components()
            .iter()
            .filter(|found| found.is_component(calls))
            .collect();
        let premise = placements::premise(components.iter().copied());
        let mut component = vec![false; count];
        for found in components {
            if let Some(id) = calls.function(found.node) {
                component[id.index()] = true;
            }
        }
        // The props premise: computations that read a component's props re-run.
        let mut added = Added::default();
        propagate(
            calls,
            stores,
            placements,
            settled,
            &mut added,
            premise.iter().map(|&symbol| (symbol, true)),
            &premise,
        );
        // Detached and strict: their seeds, closed over the edges a function's code runs
        // another's along.
        let mut detached = vec![false; count];
        let mut strict = vec![false; count];
        for id in calls.ids().skip(1) {
            solid_kernel::work::tick();
            let index = id.index();
            let literal = settled.untrack_literal[index];
            let when = calls.runs(id).when;
            // A derived signal's or store's function is passed on, and a computation.
            let unshown = !literal
                && settled.tracking[index].is_none()
                && matches!(
                    when,
                    When::Unknown(Unrun::Escapes(_) | Unrun::Props | Unrun::Mixed)
                );
            let rooted = calls
                .sites(id)
                .iter()
                .any(|site| matches!(site.kind, SiteKind::Callback(Role::Root | Role::WithOwner)));
            detached[index] = !component[index]
                && (unshown
                    || rooted
                    || matches!(
                        when,
                        When::Scheduled(
                            Scheduled::Handler
                                | Scheduled::Timer
                                | Scheduled::Microtask
                                | Scheduled::Observer
                                | Scheduled::Cleanup
                                | Scheduled::Effect
                                | Scheduled::RenderEffect
                        )
                    ));
            strict[index] = component[index]
                || unshown
                || matches!(
                    when,
                    When::Scheduled(
                        Scheduled::Effect | Scheduled::RenderEffect | Scheduled::Render
                    )
                );
        }
        // Created by a run of the function, under the owner current then.
        close(calls, settled, &mut detached, |child| {
            settled.tracking[child.index()].is_some()
                || matches!(
                    calls.runs(child).when,
                    When::Now | When::Scheduled(Scheduled::Render)
                )
        });
        // Run while the function runs.
        close(calls, settled, &mut strict, |child| {
            calls.runs(child).when == When::Now
        });
        let after = after(calls, settled, &added.reruns, &detached, premises);
        Timing {
            reruns: added.reruns,
            changing: added.changing,
            after,
            strict,
            detached,
        }
    }

    /// Whether the computation or function child `id` runs again later (see the module
    /// documentation).
    pub fn reruns(&self, settled: &Settled, id: FnId) -> Option<Rerun> {
        settled
            .reruns
            .get(id.index())
            .copied()
            .flatten()
            .or_else(|| self.reruns.get(&id).copied())
    }

    /// Whether the value of the computed source `symbol` (a memo, a derived signal) changes:
    /// its function re-runs on a read its result is computed from ([`Snapshot::pending`]).
    pub fn changes(&self, settled: &Settled, symbol: SymbolId) -> bool {
        settled.changing.contains(&symbol) || self.changing.contains(&symbol)
    }

    /// Whether `id` can run after its anchor's code returned (see the module documentation).
    /// The caller checks the anchor is where it reasons from ([`Settled::within`]).
    pub fn after(&self, id: FnId) -> Option<After> {
        self.after.get(id.index()).copied().flatten()
    }

    /// Whether `id` may run where a read of a source is not a plain read (see the module
    /// documentation, "Detached and strict"). `true` for a function the fact does not know.
    pub fn strict(&self, id: FnId) -> bool {
        self.strict.get(id.index()).copied().unwrap_or(true)
    }

    /// Whether the owner current when `id`'s code runs may be disposed at any time (see the
    /// module documentation, "Detached and strict"). `true` for a function the fact does not
    /// know.
    pub fn detached(&self, id: FnId) -> bool {
        self.detached.get(id.index()).copied().unwrap_or(true)
    }
}

/// Closes `marked` over the edges one function's code runs another's along: a function written
/// in it that `inherits`, a proven `untrack` literal, a synchronous call site. Each function is queued once.
fn close(calls: &Calls, settled: &Settled, marked: &mut [bool], inherits: impl Fn(FnId) -> bool) {
    let mut queue: Vec<FnId> = calls.ids().filter(|id| marked[id.index()]).collect();
    while let Some(id) = queue.pop() {
        solid_kernel::work::tick();
        let mut reach = |to: FnId, queue: &mut Vec<FnId>| {
            if !marked[to.index()] {
                marked[to.index()] = true;
                queue.push(to);
            }
        };
        for &child in settled.children(id) {
            if settled.untrack_literal[child.index()] || inherits(child) {
                reach(child, &mut queue);
            }
        }
        for site in calls.sites_from(id) {
            if site.kind == SiteKind::Call {
                reach(site.to, &mut queue);
            }
        }
    }
}

struct Walk<'s> {
    sources: &'s dyn Sources,
    /// The component's props objects, sorted by symbol.
    props: Vec<PropsObject>,
    found: Vec<(SymbolId, Snapshot)>,
    unproven: FxHashMap<SymbolId, Unproven>,
    /// [`Captures::derived`].
    derived: FxHashMap<SymbolId, Snapshot>,
    /// Why the last read declined is not proven, when it reads a source.
    why: Cell<Option<Unproven>>,
    /// The initializer [`Walk::declarator`] classifies read a plain accessor's call (a
    /// leaf the call graph answered: [`Snapshot::never`] is asked only then, so a snapshot of
    /// props alone never builds the call graph for it: #207).
    accessor_read: Cell<bool>,
}

/// JSX written as a choice's branch (rendered branches in the module documentation):
/// an element or a fragment, through parentheses and TypeScript's wrappers.
fn rendered_branch(branch: &Expression<'_>) -> bool {
    matches!(
        strip(branch),
        Expression::JSXElement(_) | Expression::JSXFragment(_)
    )
}

/// The body of a derived function (see the module documentation): an arrow with no parameter,
/// not `async`, whose body is an expression.
fn derived_body<'b, 'a>(init: &'b Expression<'a>) -> Option<&'b Expression<'a>> {
    let Expression::ArrowFunctionExpression(arrow) = init else {
        return None;
    };
    if arrow.r#async || !arrow.params.items.is_empty() || arrow.params.rest.is_some() {
        return None;
    }
    arrow.get_expression()
}

/// A function called in place (`(() => { … })()`, `(function () { … })()`, a `.tsrx` code
/// block in setup): its block's statements, which run once, when the call does. Not `async`
/// (code after an `await` runs later), not a generator (its body runs on `next()`), not an
/// optional call; any parameters and arguments. Not a named `function` expression whose body
/// calls it again through its name (`(function tick() { … setTimeout(() => tick(), 20); })()`):
/// its block runs again later.
fn in_place<'b, 'a>(
    scoping: &Scoping,
    expression: &'b Expression<'a>,
) -> Option<&'b [Statement<'a>]> {
    let Expression::CallExpression(call) = strip(expression) else {
        return None;
    };
    if call.optional {
        return None;
    }
    match strip(&call.callee) {
        Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => Some(&body.statements),
            _ => None,
        },
        Expression::FunctionExpression(function) if !function.r#async && !function.generator => {
            let recursive = function
                .id
                .as_ref()
                .and_then(|id| id.symbol_id.get())
                .is_some_and(|symbol| scoping.get_resolved_references(symbol).next().is_some());
            if recursive {
                return None;
            }
            function.body.as_ref().map(|body| &body.statements[..])
        }
        _ => None,
    }
}

/// `(() => expression)()`: an arrow with no parameter, not `async`, whose body is an
/// expression, called in place with no argument. It evaluates `expression` once, and nothing
/// else.
fn called_in_place<'b, 'a>(init: &'b Expression<'a>) -> Option<&'b Expression<'a>> {
    let Expression::CallExpression(call) = init else {
        return None;
    };
    if call.optional || !call.arguments.is_empty() {
        return None;
    }
    derived_body(strip(&call.callee))
}

/// `expression` without parentheses and TypeScript's wrappers (none of them runs code).
pub(crate) fn strip<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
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

/// The outermost of TypeScript's wrappers between an initializer and the read it holds
/// ([`Typed::Wrapped`]): through parentheses, the wrappers, and a function called in place
/// (`(() => expression)()`).
fn wrapped(init: &Expression<'_>) -> Option<Span> {
    let mut expression = init;
    loop {
        solid_kernel::work::tick();
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(_)
            | Expression::TSSatisfiesExpression(_)
            | Expression::TSNonNullExpression(_)
            | Expression::TSTypeAssertion(_)
            | Expression::TSInstantiationExpression(_) => return Some(expression.span()),
            _ => called_in_place(expression)?,
        };
    }
}

/// Spelled as a one-time read on purpose: `initial*`, `default*`, `static[A-Z]*`.
pub fn intended_name(name: &str) -> bool {
    name.starts_with("initial")
        || name.starts_with("default")
        || name
            .strip_prefix("static")
            .is_some_and(|rest| rest.starts_with(|first: char| first.is_ascii_uppercase()))
}

/// The base of a static member chain (no `?.`, no computed member) and its first member's name.
fn chain<'b, 'a>(expression: &'b Expression<'a>) -> Option<(&'b Expression<'a>, &'b str)> {
    let Expression::StaticMemberExpression(member) = expression else {
        return None;
    };
    crate::evaluation::static_chain(member)
}

/// The members of a static member chain (as [`chain`] accepts), from its base; `None` past
/// [`stores::MAX_PATH`].
fn path<'b>(expression: &'b Expression<'_>) -> Option<Vec<&'b str>> {
    let mut names = Vec::new();
    let mut current = expression;
    while let Expression::StaticMemberExpression(member) = current {
        if names.len() == stores::MAX_PATH {
            return None;
        }
        names.push(member.property.name.as_str());
        current = &member.object;
    }
    names.reverse();
    Some(names)
}

/// A static key of a destructuring property.
fn static_key<'b>(key: &'b PropertyKey<'_>) -> Option<&'b str> {
    match key {
        PropertyKey::StaticIdentifier(key) => Some(key.name.as_str()),
        PropertyKey::StaticStringLiteral(key) | PropertyKey::StringLiteral(key) => {
            key.value.as_str()
        }
        _ => None,
    }
}

fn symbol_of(scoping: &Scoping, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
    scoping
        .get_reference(identifier.reference_id.get()?)
        .symbol_id()
}

/// The props objects of the component-shaped function whose parameters and body statements
/// these are (the props premise of the module documentation), sorted by symbol: its props
/// parameter (a plain identifier, never written), and the `const`s and `let`s at its top level,
/// never written, that Solid's `merge` or `omit` derives from one or that alias one (`const p =
/// props`: the same object, so the same getters and the same hidden keys, shared).
pub fn props_objects(
    params: &FormalParameters<'_>,
    statements: &[Statement<'_>],
    sources: &dyn Sources,
) -> Vec<PropsObject> {
    let scoping = sources.scoping();
    let mut props: Vec<PropsObject> = Vec::new();
    let [parameter] = params.items.as_slice() else {
        return props;
    };
    if params.rest.is_some() {
        return props;
    }
    let BindingPattern::BindingIdentifier(id) = &parameter.pattern else {
        return props;
    };
    let Some(symbol) = id.symbol_id.get() else {
        return props;
    };
    if sources.written(symbol) {
        return props;
    }
    let derives = sources.solid().derives;
    let imports = sources.imports();
    // The objects found so far, by symbol, with their hidden keys (a derived one may be derived
    // from, or aliased, again).
    type Known = FxHashMap<SymbolId, (Arc<[String]>, Derived)>;
    let mut known: Known = FxHashMap::default();
    known.insert(symbol, (Arc::from([]), Derived::Parameter));
    // The props object `expression` names, through TypeScript's wrappers.
    let object_of = |expression: &Expression<'_>, known: &Known| {
        let Expression::Identifier(identifier) = strip(expression) else {
            return None;
        };
        symbol_of(scoping, identifier).filter(|symbol| known.contains_key(symbol))
    };
    for statement in statements {
        let Statement::VariableDeclaration(declaration) = statement else {
            continue;
        };
        if !matches!(
            declaration.kind,
            VariableDeclarationKind::Const | VariableDeclarationKind::Let
        ) {
            continue;
        }
        for declarator in &declaration.declarations {
            solid_kernel::work::tick();
            let (BindingPattern::BindingIdentifier(id), Some(init)) =
                (&declarator.id, declarator.init.as_ref())
            else {
                continue;
            };
            let Some(derived) = id.symbol_id.get() else {
                continue;
            };
            let hidden: Option<(Arc<[String]>, Derived)> = if let Some(object) =
                object_of(init, &known)
            {
                // An alias: the same object, derived from the same parts (so that a chain of
                // aliases is one step).
                let (hidden, from) = &known[&object];
                Some((Arc::clone(hidden), from.clone()))
            } else if let (true, Expression::CallExpression(call)) = (derives, strip(init)) {
                let Expression::Identifier(callee) = strip(&call.callee) else {
                    continue;
                };
                let Some(callee) = symbol_of(scoping, callee) else {
                    continue;
                };
                let is_props = |argument: &Argument<'_>| {
                    argument
                        .as_expression()
                        .and_then(|argument| object_of(argument, &known))
                        .is_some()
                };
                let derived = if imports.is_solid(callee, "merge") {
                    merged(&call.arguments, is_props).map(|hidden| {
                        // Indexed once: each props object once, each literal key once (two
                        // literals at one key: constant only when both values are).
                        let mut props: Vec<SymbolId> = Vec::new();
                        let mut literals: FxHashMap<CompactStr, bool> = FxHashMap::default();
                        for argument in &call.arguments {
                            solid_kernel::work::tick();
                            let Some(argument) = argument.as_expression() else {
                                continue;
                            };
                            if let Some(object) = object_of(argument, &known) {
                                // Few distinct objects: past the step bound the answer is no
                                // anyway, so the list stays short and the test cheap.
                                if props.len() <= PROPS_STEPS && !props.contains(&object) {
                                    props.push(object);
                                }
                                continue;
                            }
                            let Expression::ObjectExpression(literal) = strip(argument) else {
                                continue;
                            };
                            for property in &literal.properties {
                                solid_kernel::work::tick();
                                let ObjectPropertyKind::ObjectProperty(property) = property else {
                                    continue;
                                };
                                let Some(key) = static_key(&property.key) else {
                                    continue;
                                };
                                let fixed = fixed_literal(&property.value);
                                literals
                                    .entry(CompactStr::from(key))
                                    .and_modify(|all| *all &= fixed)
                                    .or_insert(fixed);
                            }
                        }
                        let merged = Merged {
                            props: props.into(),
                            literals,
                        };
                        (hidden, Derived::Merge(Arc::new(merged)))
                    })
                } else if imports.is_solid(callee, "omit") {
                    omitted(&call.arguments, is_props).and_then(|hidden| {
                        let first = call.arguments.first()?.as_expression()?;
                        Some((hidden, Derived::Omit(object_of(first, &known)?)))
                    })
                } else {
                    None
                };
                derived.map(|(mut hidden, from)| {
                    hidden.sort_unstable();
                    hidden.dedup();
                    (Arc::from(hidden), from)
                })
            } else {
                None
            };
            let Some(hidden) = hidden else {
                continue;
            };
            if sources.written(derived) {
                continue;
            }
            known.insert(derived, hidden);
        }
    }
    props.extend(
        known
            .into_iter()
            .map(|(symbol, (hidden, from))| PropsObject {
                symbol,
                hidden,
                from,
            }),
    );
    props.sort_unstable_by_key(|object| object.symbol);
    props
}

/// `merge(…)`'s hidden keys, when it derives a props object: every argument is a props object
/// or an object literal of plain static keys, and at least one is a props object. The keys of
/// the literals after the last props object win over every prop.
fn merged(
    arguments: &[Argument<'_>],
    is_props: impl Fn(&Argument<'_>) -> bool,
) -> Option<Vec<String>> {
    let mut hidden: Vec<String> = Vec::new();
    let mut any = false;
    for argument in arguments {
        solid_kernel::work::tick();
        if is_props(argument) {
            any = true;
            hidden.clear();
            continue;
        }
        let Expression::ObjectExpression(literal) = strip(argument.as_expression()?) else {
            return None;
        };
        for property in &literal.properties {
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                return None;
            };
            hidden.push(static_key(&property.key)?.to_owned());
        }
    }
    any.then_some(hidden)
}

/// A literal whose value is the same whenever it is evaluated: a string, number, boolean,
/// `null` or bigint literal, a template without parts, a sign or `!` of one.
fn fixed_literal(expression: &Expression<'_>) -> bool {
    match strip(expression) {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        Expression::UnaryExpression(unary) => {
            matches!(
                unary.operator,
                UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus | UnaryOperator::LogicalNot
            ) && matches!(
                strip(&unary.argument),
                Expression::NumericLiteral(_)
                    | Expression::BooleanLiteral(_)
                    | Expression::BigIntLiteral(_)
            )
        }
        _ => false,
    }
}

/// `omit(props, …keys)`'s hidden keys, when it derives a props object: its first argument is
/// one and every key is a string literal.
fn omitted(
    arguments: &[Argument<'_>],
    is_props: impl Fn(&Argument<'_>) -> bool,
) -> Option<Vec<String>> {
    let (first, keys) = arguments.split_first()?;
    if !is_props(first) {
        return None;
    }
    keys.iter()
        .map(|key| match strip(key.as_expression()?) {
            Expression::StringLiteral(key) => key.value.as_str().map(str::to_owned),
            _ => None,
        })
        .collect()
}

/// What one leaf of an initializer is.
enum Leaf {
    /// Read once from a source.
    Source(Source),
    /// A read of a computed source (a memo, a derived signal): read once only if its value
    /// changes ([`Timing::changes`]).
    Pending(SymbolId, Source),
    /// A call the type layer is asked about.
    Candidate(Candidate),
    /// Reads nothing reactive and means the same where it is inlined.
    Neutral,
}

impl Walk<'_> {
    fn scoping(&self) -> &Scoping {
        self.sources.scoping()
    }

    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        symbol_of(self.scoping(), identifier)
    }

    fn props(&self, symbol: SymbolId) -> Option<&PropsObject> {
        self.props
            .binary_search_by_key(&symbol, |object| object.symbol)
            .ok()
            .map(|at| &self.props[at])
    }

    /// A `const` or an import never written: a call of it calls the same function wherever it
    /// is inlined.
    fn stable(&self, symbol: SymbolId) -> bool {
        let flags = self.scoping().symbol_flags(symbol);
        (flags.is_const_variable() || flags.is_import()) && !self.sources.written(symbol)
    }

    /// Whether no reference writes any binding `pattern` declares: a plain binding, or an
    /// object pattern of plain bindings (the only patterns a snapshot is read from).
    fn unwritten(&self, pattern: &BindingPattern<'_>) -> bool {
        let binding = |id: &BindingIdentifier<'_>| {
            id.symbol_id
                .get()
                .is_some_and(|symbol| !self.sources.written(symbol))
        };
        match pattern {
            BindingPattern::BindingIdentifier(id) => binding(id),
            BindingPattern::ObjectPattern(pattern) => {
                pattern.rest.is_none()
                    && pattern.properties.iter().all(|property| {
                        matches!(&property.value, BindingPattern::BindingIdentifier(id) if binding(id))
                    })
            }
            _ => false,
        }
    }

    /// Declines a read of a source, with the reason.
    fn decline<T>(&self, why: Unproven) -> Option<T> {
        self.why.set(Some(why));
        None
    }

    /// The component's snapshots, and those of the functions it calls in place at the top level
    /// of its body (see the module documentation). A worklist of statement lists, in source
    /// order: a block's statements are read where the call is, and nothing recurses.
    fn component<'b, 'a>(&mut self, statements: &'b [Statement<'a>]) {
        // The derived functions declared so far, by symbol: their bodies, and what a call of
        // each holds (decided on its first call, once).
        let mut bodies: FxHashMap<SymbolId, &'b Expression<'a>> = FxHashMap::default();
        let mut decided: FxHashMap<SymbolId, (Option<Snapshot>, Option<Unproven>)> =
            FxHashMap::default();
        let mut lists: Vec<std::slice::Iter<'b, Statement<'a>>> = vec![statements.iter()];
        while let Some(list) = lists.last_mut() {
            let Some(statement) = list.next() else {
                lists.pop();
                continue;
            };
            solid_kernel::work::tick();
            let declaration = match statement {
                Statement::VariableDeclaration(declaration) => declaration,
                Statement::ExpressionStatement(statement) => {
                    if let Some(block) = in_place(self.scoping(), &statement.expression) {
                        lists.push(block.iter());
                    }
                    continue;
                }
                Statement::ReturnStatement(statement) => {
                    if let Some(block) = statement
                        .argument
                        .as_ref()
                        .and_then(|argument| in_place(self.scoping(), argument))
                    {
                        lists.push(block.iter());
                    }
                    continue;
                }
                _ => continue,
            };
            let kind = declaration.kind;
            // A block called in place in an initializer runs once, there; after this
            // statement's other declarators in the list, which only read their own scopes.
            let mut blocks = Vec::new();
            for declarator in &declaration.declarations {
                let Some(init) = &declarator.init else {
                    continue;
                };
                if let Some(block) = in_place(self.scoping(), init) {
                    blocks.push(block);
                }
                // A `let` no reference writes holds its initializer's value, as a `const` would.
                if !(kind == VariableDeclarationKind::Const
                    || kind == VariableDeclarationKind::Let && self.unwritten(&declarator.id))
                {
                    continue;
                }
                let typed = if declarator.type_annotation.is_some() {
                    Typed::Annotated
                } else {
                    wrapped(init).map_or(Typed::Same, Typed::Wrapped)
                };
                let before = self.found.len();
                // `(() => expression)()` holds what `expression` holds, read once, there.
                let init = strip(init);
                let init = called_in_place(init).unwrap_or(init);
                if let BindingPattern::BindingIdentifier(local) = &declarator.id
                    && let Some(symbol) = local.symbol_id.get()
                {
                    if let Some(body) = derived_body(init) {
                        bodies.insert(symbol, body);
                        continue;
                    }
                    if self.through(local, symbol, init, &bodies, &mut decided) {
                        self.typed(before, typed);
                        continue;
                    }
                }
                self.declarator(&declarator.id, init);
                self.typed(before, typed);
            }
            lists.extend(blocks.into_iter().rev().map(<[Statement<'a>]>::iter));
        }
        // What a call of each derived function whose body is a choice holds
        // ([`Captures::derived`]): each body decided once, here or by a `const` that calls it.
        for (&function, &body) in &bodies {
            solid_kernel::work::tick();
            if !matches!(
                strip(body),
                Expression::ConditionalExpression(_) | Expression::LogicalExpression(_)
            ) || !self.stable(function)
            {
                continue;
            }
            let snapshot = match decided.remove(&function) {
                Some((snapshot, _)) => snapshot,
                None => {
                    self.why.set(None);
                    let snapshot = self.whole(body);
                    self.why.set(None);
                    snapshot
                }
            };
            if let Some(snapshot) = snapshot {
                self.derived.insert(function, snapshot);
            }
        }
    }

    /// The snapshots found since `before` (one declarator's) take its [`Typed`].
    fn typed(&mut self, before: usize, typed: Typed) {
        if typed != Typed::Same {
            for (_, snapshot) in &mut self.found[before..] {
                snapshot.typed = typed;
            }
        }
    }

    /// `const local = full()`, a call of a derived function declared above: a snapshot when
    /// `const local = <its body>` would be one (see the module documentation). Whether `init`
    /// is such a call.
    fn through<'a>(
        &mut self,
        local: &BindingIdentifier<'a>,
        symbol: SymbolId,
        init: &Expression<'a>,
        bodies: &FxHashMap<SymbolId, &Expression<'a>>,
        decided: &mut FxHashMap<SymbolId, (Option<Snapshot>, Option<Unproven>)>,
    ) -> bool {
        let Expression::CallExpression(call) = init else {
            return false;
        };
        if !call.arguments.is_empty() || call.optional {
            return false;
        }
        let Expression::Identifier(callee) = strip(&call.callee) else {
            return false;
        };
        let Some(function) = self.symbol(callee) else {
            return false;
        };
        let Some(&body) = bodies.get(&function) else {
            return false;
        };
        if !self.stable(function) {
            return false;
        }
        let (snapshot, why) = decided.entry(function).or_insert_with(|| {
            self.why.set(None);
            let snapshot = self.whole(body);
            (snapshot, self.why.take())
        });
        let Some(snapshot) = snapshot else {
            if let Some(why) = why {
                self.unproven.insert(symbol, *why);
            }
            return true;
        };
        let intended =
            snapshot.intended || intended_name(&local.name) || intended_name(&callee.name);
        // Field by field: the body's own `roots` (as many as its leaves) are not the call's,
        // and copying them for every call would cost calls × body (opus-pr6 B1). The
        // candidates are shared, not copied.
        self.found.push((
            symbol,
            Snapshot {
                read: init.span(),
                typed: Typed::Same,
                member: None,
                source: snapshot.source,
                derived: snapshot.derived,
                inline: snapshot.inline,
                roots: vec![(callee.span, Some(function))],
                candidates: Arc::clone(&snapshot.candidates),
                intended,
                pending: Arc::clone(&snapshot.pending),
                through: Some(function),
                folded: snapshot.folded,
                granted: snapshot.granted,
                props: snapshot.props.clone(),
                rendered: snapshot.rendered,
                never: None,
            },
        ));
        true
    }

    fn declarator<'a>(&mut self, pattern: &BindingPattern<'a>, init: &Expression<'a>) {
        self.why.set(None);
        match pattern {
            BindingPattern::BindingIdentifier(local) => {
                let Some(symbol) = local.symbol_id.get() else {
                    return;
                };
                self.accessor_read.set(false);
                let Some(snapshot) = self.whole(init) else {
                    if let Some(why) = self.why.take() {
                        self.unproven.insert(symbol, why);
                    }
                    return;
                };
                let intended = snapshot.intended || intended_name(&local.name);
                // Asked only of a read of an accessor, whose leaf the call graph and the
                // evaluation fact already answered (no fact is built for it, #207): a whole
                // value that never changes, once what is left is proven.
                let never = if self.accessor_read.get() && snapshot.through.is_none() {
                    let calls = self.sources.calls();
                    let accessor = snapshot.roots.iter().any(|&(_, root)| {
                        root.is_some_and(|root| calls.tracked(root) == Some(Tracked::Accessor))
                    });
                    accessor.then(|| self.sources.slots(init).never).flatten()
                } else {
                    None
                };
                self.found.push((
                    symbol,
                    Snapshot {
                        intended,
                        never,
                        ..snapshot
                    },
                ));
            }
            BindingPattern::ObjectPattern(pattern) => {
                let members: Vec<_> = pattern
                    .properties
                    .iter()
                    .filter_map(|property| {
                        let BindingPattern::BindingIdentifier(local) = &property.value else {
                            return None;
                        };
                        Some((&**local, static_key(&property.key)?))
                    })
                    .collect();
                self.destructured(init, members);
            }
            BindingPattern::ArrayPattern(pattern) => {
                // Read through the iterator: what a local holds is no member read.
                if self.reads_source(init) {
                    for element in pattern.elements.iter().flatten() {
                        if let BindingPattern::BindingIdentifier(local) = element
                            && let Some(symbol) = local.symbol_id.get()
                        {
                            self.unproven.insert(symbol, Unproven::Iterated);
                        }
                    }
                }
            }
            BindingPattern::AssignmentPattern(_) => {}
        }
    }

    /// Whether `init` is a read the fact would decide or decline with a reason (not a props
    /// object's or a prop's value: those are `solid/no-destructure`'s).
    fn reads_source(&self, init: &Expression<'_>) -> bool {
        if !matches!(
            init,
            Expression::CallExpression(_) | Expression::StaticMemberExpression(_)
        ) {
            return false;
        }
        if let Some((Expression::Identifier(base), _)) = chain(init)
            && self
                .symbol(base)
                .is_some_and(|symbol| self.props(symbol).is_some())
        {
            return false;
        }
        let mut roots = Vec::new();
        let found = self.read(init, &mut roots);
        let why = self.why.take();
        matches!(found, Some((Leaf::Source(_) | Leaf::Pending(..), _))) || why.is_some()
    }

    /// A destructuring of a store, or of a static member chain of one: each local holds that
    /// member read once. Of an accessor's call, each local holds a member of a value
    /// ([`Unproven::Field`]).
    fn destructured<'a>(
        &mut self,
        init: &Expression<'a>,
        members: Vec<(&BindingIdentifier<'a>, &str)>,
    ) {
        if members.is_empty() {
            return;
        }
        let decline = |walk: &mut Self, why: Unproven| {
            for (local, _) in &members {
                if let Some(symbol) = local.symbol_id.get() {
                    walk.unproven.insert(symbol, why);
                }
            }
        };
        // The store and the path destructured.
        let (root, base) = match init {
            Expression::Identifier(identifier) => (&**identifier, Vec::new()),
            Expression::StaticMemberExpression(_) => {
                let Some((Expression::Identifier(root), _)) = chain(init) else {
                    if self.reads_source(init) {
                        decline(self, Unproven::Field);
                    }
                    return;
                };
                let Some(base) = path(init) else {
                    return;
                };
                (&**root, base)
            }
            Expression::CallExpression(_) => {
                if self.reads_source(init) {
                    decline(self, Unproven::Field);
                }
                return;
            }
            _ => return,
        };
        let Some(symbol) = self.symbol(root) else {
            return;
        };
        // Destructuring the props object or a prop's value is `solid/no-destructure`'s.
        if self.props(symbol).is_some() || !self.sources.solid().sources {
            return;
        }
        let calls = self.sources.calls();
        if calls.tracked(symbol) != Some(Tracked::Store) {
            return;
        }
        let stores = self.sources.stores();
        for (local, key) in members {
            let Some(local_symbol) = local.symbol_id.get() else {
                continue;
            };
            let mut path = base.clone();
            path.push(key);
            match stores.changes(symbol, &path) {
                stores::Changes::Yes => self.found.push((
                    local_symbol,
                    Snapshot {
                        read: init.span(),
                        typed: Typed::Same,
                        member: Some(key.to_owned()),
                        source: Source::Store,
                        derived: false,
                        inline: Inline::Exact,
                        roots: vec![(root.span, Some(symbol))],
                        candidates: Arc::default(),
                        intended: intended_name(key) || intended_name(&local.name),
                        pending: Arc::default(),
                        through: None,
                        folded: false,
                        granted: false,
                        props: None,
                        rendered: false,
                        never: None,
                    },
                )),
                stores::Changes::Unknown(why) => {
                    self.unproven.insert(local_symbol, Unproven::Store(why));
                }
            }
        }
    }

    /// A call or a static member chain read once: `Some((leaf, intended))`, `None` when it is
    /// not a read the fact decides (it is no snapshot, nor a neutral leaf; [`Walk::why`] says
    /// why when it reads a source).
    fn read<'a>(
        &self,
        expression: &Expression<'a>,
        roots: &mut Vec<(Span, Option<SymbolId>)>,
    ) -> Option<(Leaf, bool)> {
        // The call a chain starts at, or the expression itself.
        let (base, first) = match expression {
            Expression::StaticMemberExpression(_) => {
                let (base, first) = chain(expression)?;
                (base, Some(first))
            }
            Expression::CallExpression(_) => (expression, None),
            _ => return None,
        };
        // A call read once is an accessor's: no argument, no `?.`, a callee that is a binding
        // or a static member chain of one (a method of a value, `value().get()`, is no read).
        if let Expression::CallExpression(call) = base {
            if !call.arguments.is_empty() || call.optional {
                return None;
            }
            match strip(&call.callee) {
                Expression::Identifier(_) => {}
                callee @ Expression::StaticMemberExpression(_)
                    if matches!(chain(callee), Some((Expression::Identifier(_), _))) => {}
                _ => return None,
            }
        }
        if let Expression::Identifier(identifier) = base {
            let symbol = self.symbol(identifier);
            roots.push((identifier.span, symbol));
            let first = first?;
            if let Some(object) = symbol.and_then(|symbol| self.props(symbol)) {
                // The props premise: the prop itself, one member deep.
                let Expression::StaticMemberExpression(member) = expression else {
                    return None;
                };
                if !matches!(member.object, Expression::Identifier(_)) {
                    return self.decline(Unproven::Field);
                }
                if object
                    .hidden
                    .binary_search_by(|key| key.as_str().cmp(first))
                    .is_ok()
                {
                    return self.decline(Unproven::Hidden);
                }
                let intended = first == "children" || intended_name(first);
                return Some((Leaf::Source(Source::Props), intended));
            }
        }
        // Past the props premise only the call graph proves a source, and only of a `const` of
        // the module's own (`Calls::tracked`: the binding of a proven primitive's result) when
        // the module imports one of Solid's sources. Anything else (an import, a parameter, a
        // function, a global) is no source: a call of it is a candidate the type layer may
        // decide, a chain on it a neutral leaf.
        let callee: Option<&IdentifierReference<'_>> = match base {
            Expression::CallExpression(call) => match strip(&call.callee) {
                Expression::Identifier(callee) => Some(callee),
                _ => None,
            },
            _ => None,
        };
        let root: Option<&IdentifierReference<'_>> = match base {
            Expression::Identifier(identifier) => Some(identifier),
            Expression::CallExpression(call) => match strip(&call.callee) {
                Expression::Identifier(callee) => Some(callee),
                callee => match chain(callee) {
                    Some((Expression::Identifier(root), _)) => Some(root),
                    _ => None,
                },
            },
            _ => None,
        };
        // A `const` the origins know holds a function, an array or a plain value is no
        // primitive's result (its initializer is that literal, not a call): no source either.
        let imported = self.sources.solid().sources;
        let local_const = root
            .and_then(|root| self.symbol(root))
            .is_some_and(|symbol| {
                let flags = self.scoping().symbol_flags(symbol);
                flags.is_const_variable()
                    && !flags.is_import()
                    && !matches!(
                        self.sources.origins().holds(symbol),
                        Some(Holds::Function | Holds::Array | Holds::Value)
                    )
            });
        // The call graph opaque (an `eval`, a module past the depth gate): a local `const` may be
        // any source, and nothing proves which.
        if local_const && imported && self.sources.calls().opaque() {
            return None;
        }
        if !(local_const && imported) {
            return match base {
                Expression::CallExpression(call) => {
                    // A member of what the call returns is a member of a value.
                    let candidate = self.candidate(call, roots)?;
                    if first.is_some() {
                        return None;
                    }
                    Some((Leaf::Candidate(candidate), false))
                }
                Expression::Identifier(identifier) => match self.symbol(identifier) {
                    Some(symbol) if self.sources.written(symbol) => None,
                    _ => Some((Leaf::Neutral, false)),
                },
                _ => None,
            };
        }
        let calls = self.sources.calls();
        // A store's member chain: a source at a path the module writes.
        if let Expression::Identifier(identifier) = base
            && let Some(symbol) = self.symbol(identifier)
            && calls.tracked(symbol) == Some(Tracked::Store)
        {
            let Some(path) = path(expression) else {
                return self.decline(Unproven::Store(Unwritten::Deep));
            };
            return match self.sources.stores().changes(symbol, &path) {
                stores::Changes::Yes => Some((Leaf::Source(Source::Store), false)),
                stores::Changes::Unknown(why) => self.decline(Unproven::Store(why)),
            };
        }
        // An accessor's or a memo's call.
        if let Some(callee) = callee
            && let Some(symbol) = self.symbol(callee)
            && let Some(tracked @ (Tracked::Accessor | Tracked::Memo)) = calls.tracked(symbol)
        {
            let Expression::CallExpression(_) = expression else {
                // A member of what it returns.
                return self.decline(Unproven::Field);
            };
            roots.push((callee.span, Some(symbol)));
            if tracked == Tracked::Accessor {
                self.accessor_read.set(true);
            }
            if tracked == Tracked::Memo {
                return Some((Leaf::Pending(symbol, Source::Memo), false));
            }
            return match self.sources.reruns(expression) {
                Reruns::Yes(_) => Some((Leaf::Source(Source::Signal), false)),
                // A derived signal nothing sets: a source if its value changes.
                Reruns::Unknown(why) if why.kind == Undecided::Unchanging => {
                    Some((Leaf::Pending(symbol, Source::Signal), false))
                }
                _ => None,
            };
        }
        if let Expression::CallExpression(call) = base {
            let candidate = self.candidate(call, roots)?;
            if first.is_some() {
                return None;
            }
            return Some((Leaf::Candidate(candidate), false));
        }
        // A static member chain of a binding never written, which is no source itself: a
        // constant's member (`SIZES.md`), a global's.
        let Expression::Identifier(identifier) = base else {
            return None;
        };
        match self.symbol(identifier) {
            Some(symbol) if self.sources.written(symbol) || calls.tracked(symbol).is_some() => None,
            _ => Some((Leaf::Neutral, false)),
        }
    }

    /// A call with no argument the type layer is asked to prove an accessor's: of a stable
    /// binding the origins do not rule out, or of a static member chain on a stable binding or
    /// a props object (a namespace import's member: not Solid's).
    fn candidate(
        &self,
        call: &CallExpression<'_>,
        roots: &mut Vec<(Span, Option<SymbolId>)>,
    ) -> Option<Candidate> {
        if !call.arguments.is_empty() || call.optional {
            return None;
        }
        let sources = self.sources;
        match &call.callee {
            Expression::Identifier(callee) => {
                let symbol = self.symbol(callee)?;
                let flags = self.scoping().symbol_flags(symbol);
                if !self.stable(symbol)
                    || (flags.is_const_variable()
                        && !flags.is_import()
                        && sources.solid().sources
                        && sources.calls().tracked(symbol).is_some())
                    || sources.origins().accessor(symbol, sources.imports()) == Accessor::No
                {
                    return None;
                }
                roots.push((callee.span, Some(symbol)));
                Some(Candidate {
                    span: callee.span,
                    symbol,
                    property: None,
                })
            }
            Expression::StaticMemberExpression(member) if !member.optional => {
                let (Expression::Identifier(root), _) = crate::evaluation::static_chain(member)?
                else {
                    return None;
                };
                let symbol = self.symbol(root)?;
                if !(self.stable(symbol) || self.props(symbol).is_some()) {
                    return None;
                }
                let namespace = sources
                    .imports()
                    .get(symbol)
                    .filter(|import| import.is_namespace());
                let property = match (namespace, &member.object) {
                    (Some(namespace), Expression::Identifier(_)) => {
                        if crate::imports::is_solid_module(&namespace.source) {
                            return None;
                        }
                        Some(member.property.name.to_string())
                    }
                    (Some(_), _) => return None,
                    _ => None,
                };
                roots.push((root.span, Some(symbol)));
                Some(Candidate {
                    span: member.property.span,
                    symbol,
                    property,
                })
            }
            _ => None,
        }
    }

    /// What `test` (a logical's left operand, a conditional's test) holds whenever it runs,
    /// when a plain signal proven never to change decides it (`crate::evaluation::held`, the
    /// grant of `Never`): asked of the call graph only for a call, in a module that imports
    /// one of Solid's sources.
    fn held(&self, test: &Expression<'_>) -> Option<crate::calls::Held> {
        if !self.sources.solid().sources {
            return None;
        }
        crate::evaluation::held(self.scoping(), || self.sources.calls(), test)
    }

    /// Whether `binary` is a product whose value is `+0` whatever the sources it reads hold
    /// (`crate::evaluation::range`, `Calls::range`): one operand is always `+0` and the other
    /// always a finite number at least `+0` (`0 * b()`, `b` only ever given `1` or `2`; `n() *
    /// m()`, `m` always `0`). Never `NaN` (`0 * Infinity`) nor `-0` (`0 * -1`, which `Object.is`
    /// and `1 / x` tell apart): every value is a literal written as such, never negative. Each
    /// operand is a literal or a call with no argument of an accessor, so evaluating it again
    /// runs nothing else; when it is, the callee's root is recorded in `roots`. Asked of the
    /// call graph only for a `*` in a module that imports one of Solid's sources.
    fn absorbed(
        &self,
        binary: &BinaryExpression<'_>,
        roots: &mut Vec<(Span, Option<SymbolId>)>,
    ) -> bool {
        if binary.operator != BinaryOperator::Multiplication || !self.sources.solid().sources {
            return false;
        }
        let range =
            |operand| crate::evaluation::range(self.scoping(), || self.sources.calls(), operand);
        let (Some(left), Some(right)) = (range(&binary.left), range(&binary.right)) else {
            return false;
        };
        if !((left.zero && right.finite) || (right.zero && left.finite)) {
            return false;
        }
        for operand in [&binary.left, &binary.right] {
            if let Expression::CallExpression(call) = strip(operand)
                && let Expression::Identifier(callee) = strip(&call.callee)
            {
                roots.push((callee.span, self.symbol(callee)));
            }
        }
        true
    }

    /// An initializer computed from reads made once (see the module documentation), as a
    /// snapshot, and the memos it waits on. `main`'s walk first, where every branch is one that
    /// may not run; when it finds none and a plain signal that never changes selects a branch
    /// it met ([`Walk::held`]), the stricter walk of [`Snapshot::folded`].
    fn whole(&self, init: &Expression<'_>) -> Option<Snapshot> {
        let foldable = std::cell::Cell::new(false);
        let found = self.whole_with(init, false, &foldable);
        if !foldable.get() {
            return found;
        }
        match found {
            // A proven source read once: nothing to grant.
            Some(snapshot) if snapshot.pending.is_empty() => Some(snapshot),
            Some(snapshot) => {
                let why = self.why.take();
                let granted = self.whole_with(init, true, &foldable).is_some();
                self.why.set(why);
                Some(Snapshot {
                    granted,
                    ..snapshot
                })
            }
            None => {
                let why = self.why.take();
                let folded = self.whole_with(init, true, &foldable);
                if folded.is_none() {
                    self.why.set(why);
                }
                folded
            }
        }
    }

    /// [`Walk::whole`]'s walk: `folded`, the stricter one of [`Snapshot::folded`]; `foldable`
    /// set when a held signal decides a branch it meets.
    fn whole_with(
        &self,
        init: &Expression<'_>,
        folded: bool,
        foldable: &std::cell::Cell<bool>,
    ) -> Option<Snapshot> {
        let mut roots = Vec::new();
        let mut candidates = Vec::new();
        let mut source: Option<Source> = None;
        // Every computed source read whenever the initializer is, in evaluation order.
        let mut memos: Vec<(SymbolId, Source)> = Vec::new();
        let mut intended = false;
        // The first read declined with a reason: the binding's, when nothing else is read.
        let mut declined: Option<Unproven> = None;
        // Every read a member of a props object, on any branch: each one, object and key.
        let mut props: Option<Vec<(SymbolId, CompactStr)>> = Some(Vec::new());
        // A choice's branch is JSX ([`Snapshot::rendered`]).
        let mut rendered = false;
        // (expression, evaluated only on a branch that may not run)
        let mut stack: Vec<(&Expression<'_>, bool)> = vec![(init, false)];
        while let Some((expression, conditional)) = stack.pop() {
            solid_kernel::work::tick();
            let expression = strip(expression);
            match expression {
                Expression::StringLiteral(_)
                | Expression::NumericLiteral(_)
                | Expression::BooleanLiteral(_)
                | Expression::NullLiteral(_)
                | Expression::BigIntLiteral(_) => {}
                Expression::TemplateLiteral(template) => {
                    for part in template.expressions.iter().rev() {
                        stack.push((part, conditional));
                    }
                }
                Expression::UnaryExpression(unary) if unary.operator != UnaryOperator::Delete => {
                    stack.push((&unary.argument, conditional));
                }
                Expression::BinaryExpression(binary) => {
                    // A product that is `+0` whatever its sources hold reads nothing that
                    // changes its value ([`Walk::absorbed`]): its reads' roots only.
                    if self.absorbed(binary, &mut roots) {
                        continue;
                    }
                    stack.push((&binary.right, conditional));
                    stack.push((&binary.left, conditional));
                }
                Expression::LogicalExpression(logical) => {
                    // The right operand runs whenever the left does when a plain signal that
                    // never changes decides it so ([`Walk::held`]): in the stricter walk only.
                    let runs =
                        self.held(&logical.left)
                            .is_some_and(|held| match logical.operator {
                                LogicalOperator::And => held.truthy,
                                LogicalOperator::Or => !held.truthy,
                                LogicalOperator::Coalesce => held.nullish,
                            });
                    foldable.set(foldable.get() || runs);
                    // A rendered branch reads nothing once: not walked.
                    if rendered_branch(&logical.right) {
                        rendered = true;
                    } else {
                        stack.push((&logical.right, conditional || !(folded && runs)));
                    }
                    stack.push((&logical.left, conditional));
                }
                Expression::ConditionalExpression(choice) => {
                    // The branch a plain signal that never changes selects runs whenever the
                    // test does, in the stricter walk; the other stays a branch that may not
                    // run (it never does).
                    let held = self.held(&choice.test).map(|held| held.truthy);
                    foldable.set(foldable.get() || held.is_some());
                    let held = held.filter(|_| folded);
                    for (branch, selected) in [
                        (&choice.alternate, Some(false)),
                        (&choice.consequent, Some(true)),
                    ] {
                        if rendered_branch(branch) {
                            rendered = true;
                        } else {
                            stack.push((branch, conditional || held != selected));
                        }
                    }
                    stack.push((&choice.test, conditional));
                }
                Expression::Identifier(identifier) => {
                    let symbol = self.symbol(identifier);
                    // The props object itself is no read (and a source's binding read whole, an
                    // accessor or a store, reads nothing either: inlined, it means the same).
                    if let Some(symbol) = symbol
                        && (self.props(symbol).is_some() || self.sources.written(symbol))
                    {
                        return None;
                    }
                    roots.push((identifier.span, symbol));
                }
                Expression::StaticMemberExpression(_) | Expression::CallExpression(_) => {
                    self.why.set(None);
                    let Some((leaf, chosen)) = self.read(expression, &mut roots) else {
                        // A read of a source whose value is not shown to change (a member of
                        // a value, a hidden key, a store path nothing writes) is no evidence,
                        // and no obstacle: the value computed is stale by its other reads.
                        if let Some(why) = self.why.take() {
                            declined.get_or_insert(why);
                            props = None;
                            continue;
                        }
                        return None;
                    };
                    intended |= chosen;
                    // The stricter walk: a call the type layer would be asked about declines
                    // it; its only source is a props member (the props premise). A signal, a
                    // computed source or a store decides nothing there: their changes are
                    // `main`'s (a write shown, which may run before the read, or never).
                    let leaf = match leaf {
                        Leaf::Candidate(_) if folded => return None,
                        Leaf::Source(Source::Props) => leaf,
                        Leaf::Source(_) | Leaf::Pending(..) if folded => {
                            props = None;
                            continue;
                        }
                        leaf => leaf,
                    };
                    match (&leaf, expression, props.as_mut()) {
                        (Leaf::Neutral, ..) | (_, _, None) => {}
                        (
                            Leaf::Source(Source::Props),
                            Expression::StaticMemberExpression(member),
                            Some(reads),
                        ) => match &member.object {
                            Expression::Identifier(object) => match self.symbol(object) {
                                Some(object) => {
                                    reads.push((object, member.property.name.to_compact_str()));
                                }
                                None => props = None,
                            },
                            _ => props = None,
                        },
                        _ => props = None,
                    }
                    if conditional {
                        // A read on a branch that may not run is no evidence; a candidate's
                        // call there is not decided at all.
                        if matches!(leaf, Leaf::Candidate(_)) {
                            return None;
                        }
                        continue;
                    }
                    match leaf {
                        Leaf::Source(found) => {
                            source.get_or_insert(found);
                        }
                        Leaf::Pending(symbol, found) => {
                            if source.is_none() {
                                memos.push((symbol, found));
                            }
                        }
                        Leaf::Candidate(candidate) => {
                            candidates.push(candidate);
                        }
                        Leaf::Neutral => {}
                    }
                }
                _ => return None,
            }
        }
        // A proven source wins over memos that may not change; candidates count only when
        // nothing else is read once.
        let (source, memos): (Source, Arc<[SymbolId]>) = match (source, memos.first()) {
            (Some(source), _) => (source, Arc::default()),
            (None, Some(&(_, found))) => {
                (found, memos.iter().map(|&(computed, _)| computed).collect())
            }
            (None, None) if !candidates.is_empty() => (Source::Accessor, Arc::default()),
            (None, None) => {
                self.why.set(declined);
                return None;
            }
        };
        if source != Source::Accessor {
            candidates.clear();
        }
        let derived = !matches!(
            init,
            Expression::StaticMemberExpression(_) | Expression::CallExpression(_)
        );
        let inline = if derived {
            Inline::Unproven(Unsafe::Computed)
        } else if source == Source::Accessor {
            Inline::Unproven(Unsafe::Typed)
        } else {
            Inline::Exact
        };
        Some(Snapshot {
            read: init.span(),
            typed: Typed::Same,
            member: None,
            source,
            derived,
            inline,
            roots,
            candidates: candidates.into(),
            intended,
            pending: memos,
            through: None,
            folded,
            granted: false,
            props: props.map(Arc::from),
            rendered,
            never: None,
        })
    }
}

/// The functions whose own code is a tracked position, and the role ([`Settled::tracking`]):
/// the compute functions and function children [`Calls::runs`] names, and the function a
/// proven `createSignal`, `createOptimistic`, `createStore`, `createOptimisticStore` or
/// `createProjection` is given in place as its first argument (a derived signal or store, which
/// Solid 2.0.4 computes as a memo does: [`Scheduled::Computation`]). With, for those that
/// compute a source read by a call, the source (a memo's, a derived signal's binding).
fn tracking(calls: &Calls) -> (Vec<Option<Scheduled>>, FxHashMap<FnId, SymbolId>) {
    let mut tracking: Vec<Option<Scheduled>> = calls
        .ids()
        .map(|id| match calls.runs(id).when {
            When::Scheduled(role @ (Scheduled::Computation | Scheduled::Inserted)) => Some(role),
            _ => None,
        })
        .collect();
    let mut computes: FxHashMap<FnId, SymbolId> = FxHashMap::default();
    for (_, call) in calls.primitive_calls() {
        if !call.proven {
            continue;
        }
        match call.primitive {
            SolidPrimitive::CreateMemo => {
                if let (Some(result), Some(&(0, function))) = (call.result, call.callbacks.first())
                {
                    computes.insert(function, result);
                }
            }
            SolidPrimitive::CreateSignal
            | SolidPrimitive::CreateOptimistic
            | SolidPrimitive::CreateStore
            | SolidPrimitive::CreateOptimisticStore
            | SolidPrimitive::CreateProjection => {
                let Some(&(0, function)) = call.literals.first() else {
                    continue;
                };
                tracking[function.index()] = Some(Scheduled::Computation);
                // A derived store writes its own draft: no value a call reads.
                if matches!(
                    call.primitive,
                    SolidPrimitive::CreateSignal | SolidPrimitive::CreateOptimistic
                ) && let Some(source) = call.getter
                {
                    computes.insert(function, source);
                }
            }
            _ => {}
        }
    }
    (tracking, computes)
}

/// Which of the module's functions can run after their anchor (see the module documentation):
/// seeded by the roles, then one breadth-first pass along nesting, `untrack` callbacks and
/// synchronous sites.
fn after(
    calls: &Calls,
    settled: &Settled,
    added: &FxHashMap<FnId, Rerun>,
    detached: &[bool],
    premises: Premises,
) -> Vec<Option<After>> {
    let mut after: Vec<Option<After>> = vec![None; calls.functions().len()];
    let rerun = |id: FnId| settled.reruns[id.index()].is_some() || added.contains_key(&id);
    let mut queue: Vec<FnId> = Vec::new();
    for id in calls.ids().skip(1) {
        solid_kernel::work::tick();
        let index = id.index();
        let Some(holder) = calls.get(id).parent else {
            continue;
        };
        let role = match (calls.runs(id).when, settled.tracking[index]) {
            (When::Scheduled(role), _) => role,
            // A derived signal's or store's function.
            (_, Some(role)) => role,
            _ => continue,
        };
        // Owned by whatever owner the holder's code runs under: later only if that owner
        // outlives the holder's run.
        let owned = !detached[holder.index()];
        let role = match role {
            Scheduled::Handler if premises.universal => continue,
            Scheduled::Handler | Scheduled::Timer | Scheduled::Observer => role,
            Scheduled::Cleanup if owned => role,
            Scheduled::Computation | Scheduled::Inserted if owned && rerun(id) => role,
            Scheduled::Effect | Scheduled::RenderEffect
                if owned
                    && settled
                        .compute_of
                        .get(&id)
                        .is_some_and(|&compute| rerun(compute)) =>
            {
                Scheduled::Effect
            }
            _ => continue,
        };
        after[index] = Some(After {
            role,
            anchor: holder,
        });
        queue.push(id);
    }
    let mut head = 0;
    while head < queue.len() {
        solid_kernel::work::tick();
        let id = queue[head];
        head += 1;
        let Some(found) = after[id.index()] else {
            continue;
        };
        let mut reach = |to: FnId, queue: &mut Vec<FnId>| {
            if after[to.index()].is_none() {
                after[to.index()] = Some(found);
                queue.push(to);
            }
        };
        for &child in settled.children(id) {
            if matches!(calls.runs(child).when, When::Now | When::Scheduled(_))
                || settled.tracking[child.index()].is_some()
            {
                reach(child, &mut queue);
            }
        }
        let first = settled.untracked.partition_point(|&(from, _)| from < id);
        for &(from, function) in &settled.untracked[first..] {
            if from != id {
                break;
            }
            reach(function, &mut queue);
        }
        for site in calls.sites_from(id) {
            if site.kind == SiteKind::Call {
                reach(site.to, &mut queue);
            }
        }
    }
    after
}
