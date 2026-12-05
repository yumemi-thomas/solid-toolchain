//! Expression evaluation (FACTS2 E): for an expression the compiler places in a tracked
//! position (a JSX attribute value or child it wraps in an effect, a memo's body), when the
//! compiled output runs it, can a reactive source it reads make it run again?
//!
//! Answer: [`Reruns`]: [`Reruns::Yes`] with its [`Evidence`] (the first proven tracked read in
//! evaluation order: an accessor's or a memo's call, a member of a store or of a component's
//! props), [`Reruns::No`] (nothing it evaluates subscribes, with how settled its value is:
//! [`Settled`]), or [`Reruns::Unknown`] with the reason ([`Why`]). Solid 2.0.4 subscribes a
//! computation to a read that runs synchronously inside it, outside `untrack`, of a signal, a
//! memo, a store's property or a props getter; nothing else does.
//!
//! Two layers, kept apart: the **placement** (does the compiler wrap the expression at all: the
//! JSX facts' `Dynamic`, the render facts' `WriteValue::Dynamic { reactive }`, D4's
//! `Evaluation`) is the caller's to ask; this fact is the **subscription**: what the expression
//! itself reads, assuming it runs in a tracked scope. A rule that says "re-runs on every change"
//! reports only on `Yes`; a rule that only needs "it may re-run" is silent on `No`.
//!
//! # The confident core
//!
//! - **`Yes`**: a call of a binding [`Calls::tracked`] proves an accessor or a memo
//!   (`const [x] = createSignal(…)`, `const m = createMemo(…)`; proven primitives under the host,
//!   the standard tuple) and [`Calls::changes`] shows can change (a signal or a store whose
//!   setter is used; a memo whose function, written in place, calls such a source whenever it
//!   runs: a memo over constants, over `untrack`, or a signal nothing writes subscribes the
//!   expression and never notifies it, [`Undecided::Unchanging`]), or the first member read of
//!   a proven store ([`Data::Open`], changing the same way) at a key
//!   that is known (a static name, or a computed key the constants fold) and names nothing the
//!   store's target inherits (the proxy hands out `toString`, an array's `map`, `constructor`
//!   untracked), evaluated whenever the expression is (up to it, as for a call's exception: an
//!   earlier part that always throws is outside the premise), in evaluation order: not inside
//!   a function, an `untrack` callback, nor where the read may never run
//!   ([`Undecided::Conditional`]): on a branch the module's constants ([`Values`]) do not
//!   decide (the right operand of a logical operator or of a logical assignment, a
//!   conditional's branch; a branch they decide is never taken, `false && read()`, is not
//!   evaluated at all), or after a `?.` of its optional chain (a key, the arguments: `a?.[read()]`,
//!   `f?.(read())`, `a?.b.c(read())`, up to the chain's end or a parenthesis). So a write of
//!   the evidence's source re-runs the computation.
//! - **`No`**: every leaf is one of: a literal; a function or arrow literal (evaluating it runs
//!   nothing); a binding read as a whole value (reading a module binding runs no code, whatever
//!   it holds), except where its value is converted (a template's part, an arithmetic or
//!   comparison operand, a computed key, the left of `in`, an array item `.join` prints) and
//!   may be an object whose `toString`, `valueOf` or `@@toPrimitive` is user code: there only
//!   a binding the constants know (a primitive), closed data, or an asset import's URL under a
//!   host that attests its bundler is `No`; a member chain rooted at closed data
//!   ([`Data::Closed`], the stylesheet premise included); a Solid import read; the global
//!   `undefined`, `NaN`, `Infinity`; `typeof` of a binding, or of a global every host defines
//!   itself (`window`, `document`, `process`, …: the environment test). Operators,
//!   conditionals, logical operators, templates, sequences, array literals (spreads of array
//!   literals), object literals (not converted: plain or not; a spread only of an object
//!   literal without accessors; converted: static data keys only, none a conversion method or
//!   `__proto__`, no method, no computed key, no spread), `.join(…)` and `.filter(Boolean)` of
//!   an array literal, `String(…)`, `Boolean(…)` and `Number(…)` of the unshadowed globals,
//!   and a proven `untrack(fn)` (its arguments' own evaluation counts; what `fn` reads does
//!   not; converted, only when `fn` is an arrow whose expression body always yields a
//!   primitive: `untrack` has returned when its result is converted) add nothing.
//! - **`Unknown`**: any other call (a local `f()`, a candidate `untrack` the host does not
//!   prove, an IIFE, a method of anything else), any member read of a root not decided (an
//!   import, a parameter, `this`, a call's result), a member of a rendered component's props
//!   ([`Undecided::Props`]: a getter only where the parent passes an expression the compiler
//!   wraps, which may read nothing reactive; `<Row n={1} />` passes a plain value), a store's
//!   inherited member or unknown key, a global (it may be a getter, under `typeof` too), a
//!   spread of anything else (it runs the source's getters), `in` or `instanceof` over
//!   undecided data, an assignment or update, JSX, `new`, a tagged template, `await`, `yield`,
//!   a class. In an opaque module (`eval`, `with`, a classic script, or a module too deep for
//!   the call graph's walk) only the leaves that need no module fact keep their answer
//!   (literals, function literals, the three globals, `typeof`, Solid imports, the origins'
//!   constants read as whole values); a binding's read is `Unknown` (`with` may resolve it to
//!   a getter), and nothing is closed or tracked.
//!
//! How settled a `No` is ([`Settled`]) is a question about **time**: may a later evaluation of
//! the expression give another value? Three levels, each narrowing the one before:
//!
//! - [`Settled::Invariant`]: every leaf's value is the same whenever the expression is
//!   evaluated, and so is everything that value was computed from (a literal; a binding the
//!   constants know as one value, [`Value::Known`]; a `const` never written whose initializer
//!   is such an expression, [`Origins::constant`], read as a whole value; a Solid import;
//!   closed data no code writes; the three globals; `typeof` of a host's global). A condition
//!   of these decided once is decided for good ([`Reruns::invariant`]).
//! - [`Settled::Fixed`]: every leaf's value is the same whenever the expression is evaluated,
//!   but a leaf is a `const` never written that the constants know only as a choice
//!   ([`Value::OneOf`]: `const ok = !props.user` holds `true` or `false`), made when its
//!   initializer ran, an initializer this fact does not prove invariant (#149). Reading the
//!   binding again gives the same value; evaluating its initializer again may not. This fact
//!   does not follow a binding's initializer (only [`Origins::constant`]'s syntactic proof
//!   makes such a binding `Invariant`), so `Fixed` does not say the source changes
//!   (`const big = CONFIG.n > 1` over closed data is `Fixed`): a caller that needs to know
//!   asks of the initializer itself (`solid/components-return-once` does, with its props,
//!   context and environment premises). A value handed on (a prop, a context's member) never
//!   changes for its reader ([`Reruns::never_changes`]).
//! - [`Settled::Snapshot`]: nothing subscribes, and nothing more is proven: a leaf may hold a
//!   value read once (`const name = props.name`), or be a binding that may be written (a
//!   `let`, a parameter).
//!
//! **No level means a value known when compiling.** `typeof window` and `isServer` are
//! invariant, and differ between the server and the client; a [`Settled::Fixed`] binding is
//! one of several values. A caller that needs the value (a branch decided, a guard known true
//! or false) asks the constants ([`Values::of`]: [`Value::known`], [`Value::truthy`], which
//! agree only when every candidate does), never this fact.
//!
//! The core rests on the realm's built-ins being intact (`Object.prototype`,
//! `Array.prototype.join`, `String`, the hosts' own globals), as [`Calls`] and [`Values`] do.
//! Every answer is held to Solid 2.0.4 by `solid_equiv/tests/evaluation.rs` (an evaluation
//! counter, one source written at a time).
//!
//! # Slots: every leaf, not the first
//!
//! Each part's answer is kept as three independent slots ([`Slots`]), each filled by the
//! leaves of its own class only, so that reclassifying one leaf can change only its own slot,
//! never another leaf's (research 2.9; the first-witness failures of #166, class C1):
//!
//! - [`Slots::certain`]: a proven tracked read of a source that changes, evaluated whenever
//!   the part is (the first in evaluation order);
//! - [`Slots::conditional`]: such a read that may never run (a branch the constants do not
//!   decide, after a `?.`): the earliest in the source;
//! - [`Slots::unknown`]: the first leaf not decided that is not a changing read
//!   ([`Undecided`]: a call, a member, [`Undecided::Unchanging`], …), in evaluation order;
//!
//! and how settled the decided leaves are ([`Slots::settled`]), and whether every leaf never
//! changes ([`Slots::never`]: invariant, or a read of a plain signal [`Calls::never`] proves
//! never changes; the conjunction of every leaf's, so one leaf's proof decides nothing while
//! another leaf may change). [`Reruns`] is a summary of
//! the slots, for the readers whose policy is one of its aggregates ([`Reruns::is_yes`]: a
//! certain read; [`Reruns::is_no`]: no slot filled; [`Reruns::never_changes`]): those answers
//! do not depend on which leaf comes first. Its [`Evidence`] and [`Why`] do (the first certain
//! read; the first of the conditional reads and the unknown leaves, a conditional read as
//! [`Undecided::Conditional`]): a reader whose policy depends on what a leaf is asks the slots,
//! or each leaf, never the summary's witness of a compound expression.
//!
//! # Derived accessors (fact C7)
//!
//! A call `f()` (no argument, no `?.`) of a **derived accessor** evaluates the accessor's body
//! again, there, and nothing else: its reads are the body's. A derived accessor is a binding
//! that is:
//!
//! - a `const` (never reassigned: no alias can write it either) whose initializer, through
//!   parentheses and TypeScript's wrappers, is an arrow with no parameter, not `async`, whose
//!   body is an expression ([`derived_body`], shared with [`crate::snapshots`]' derived
//!   functions) naming no `this`, `arguments`, `new.target` or `super` (an arrow reads its
//!   enclosing function's), and running nothing that may write between its reads: no call
//!   but a proven accessor's or memo's (another accessor's, a setter's, a method's may write
//!   the source it then reads: `() => (setS(1), s())`), no assignment, update, `delete`,
//!   `new`, tagged template, `await`, `yield` or `import()` ([`Plain`]). A getter that writes
//!   while it is read is outside the premise, as everywhere in this fact;
//! - the call graph's function for it ([`Calls::bound`], not an alias), used only by calls: it
//!   does not escape ([`Calls::escapes`]: not exported, passed to any function, `untrack` and
//!   `createMemo` included, read as a member, used as a value) and is not rendered as a tag
//!   ([`Rendered::No`]), in a module that is not opaque;
//! - called after its declarator, in the function that declares it or in functions written
//!   inside it, none of them a function declaration (hoisted: it may run first), so the binding
//!   is initialized whenever the call runs (a call that may still run first, a `case` read from
//!   a later one, only throws: the temporal dead zone reads nothing).
//!
//! The call's answer in the summary slots stays `main`'s (an unknown leaf, [`Undecided::Call`]);
//! the body's certain read fills [`Slots::derived`] for the call, and through it for every part
//! that evaluates the call whenever it is evaluated (not on a branch the constants do not
//! decide, nor after a `?.`). One level only: a body that calls another accessor is no
//! derived accessor's (the call may write), so a cycle of accessors (`a = () => b()`, `b = ()
//! => a()`) answers nothing and ends, and no answer depends on which accessor was asked first
//! (while the table is built, such a call is not followed: [`Part::cut`]). The accessors are found on the first call of a candidate (one walk
//! of the program, each body answered once, the parts holding a candidate's call kept only once
//! the table is built: [`Part::cut`]); a module none of whose evaluated calls is a candidate
//! never pays for it. Readers: `solid/components-return-once` and
//! `solid/prefer-structured-class`.
//!
//! # Cost
//!
//! Each expression node is visited once per position (passed through or converted) and its
//! answer kept by node: one explicit stack, no recursion on the expression's nesting. Every
//! part has its own answer: a member chain's link adds its own read to its object's answer
//! (decided once, at the chain's first link), a call to its callee's and arguments', so an
//! answer never depends on which expression around a part was asked first, and no part is
//! walked from an expression around it again (a chain of `n` links, of `n` `.filter(Boolean)`
//! calls or of `n` optional calls costs `n`, asked from either end). A logical or conditional
//! asks [`Values`] about its left operand or test only (kept by node there). The walk stops at
//! function boundaries. Asking about every expression of a module is linear in the module.

use std::cell::{OnceCell, RefCell};

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use crate::calls::{Calls, Changes, Data, FnId, Held, Range, Rendered, SolidPrimitive, Tracked};
use crate::imports::{ImportKind, Imports};
use crate::origins::Origins;
use crate::values::{Value, Values};

/// Whether an expression in a tracked position can make it run again (see the module
/// documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reruns {
    Yes(Evidence),
    No(Settled),
    Unknown(Why),
}

impl Reruns {
    pub fn is_yes(self) -> bool {
        matches!(self, Reruns::Yes(_))
    }

    pub fn is_no(self) -> bool {
        matches!(self, Reruns::No(_))
    }

    /// `No`, [`Settled::Invariant`]: the value never changes over time, nor does anything it
    /// was computed from, so a condition decided by it once is decided for good. Not a value
    /// known when compiling (`typeof window` is invariant): for the value, ask the constants
    /// ([`Values::of`]).
    pub fn invariant(self) -> bool {
        self == Reruns::No(Settled::Invariant)
    }

    /// `No`, [`Settled::Fixed`] or [`Settled::Invariant`]: a later evaluation gives the same
    /// value, though what chose it may have changed since (`const ok = !props.user`). What a
    /// reader of a value handed on needs (a prop's, a context member's), and what a condition
    /// needs of a binding initialized before it runs; not a value known when compiling.
    pub fn never_changes(self) -> bool {
        matches!(self, Reruns::No(Settled::Fixed | Settled::Invariant))
    }
}

/// The first proven tracked read ([`Reruns::Yes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// The read: the call, or the member read.
    pub span: Span,
    pub kind: Tracked,
    /// The binding read through.
    pub symbol: SymbolId,
}

/// How settled a [`Reruns::No`] value is: over time, not at compile time (see the module
/// documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Settled {
    /// Nothing more is proven: a leaf may hold a value read once (a `const` of a prop's
    /// value), or be a binding that may be written (a `let`, a parameter).
    Snapshot,
    /// The value never changes: every leaf's is the same whenever the expression is
    /// evaluated, but a leaf is a `const` the constants know only as a choice made when its
    /// initializer ran (`const ok = !props.user`: `true` or `false`), an initializer this fact
    /// does not prove invariant (it does not follow one: see the module documentation).
    Fixed,
    /// The value never changes, nor does anything it was computed from. Not a value known
    /// when compiling: `typeof window` and `isServer` are invariant and differ between builds;
    /// for the value, ask the constants ([`Values::of`]).
    Invariant,
}

/// Why [`Reruns::Unknown`]: the first leaf not decided, in evaluation order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Why {
    pub span: Span,
    pub kind: Undecided,
}

/// What a leaf not decided is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undecided {
    /// A call of something not proven: a local function, a method, an unproven primitive.
    Call,
    /// A member read whose root is not decided data.
    Member,
    /// A global (any global may be an accessor of the global object).
    Global,
    /// A value converted to a primitive, where it may be an object whose conversion runs user
    /// code: a binding's, an object literal's that holds, copies or inherits a conversion
    /// method, what a proven `untrack` returns.
    Converted,
    /// A member of a rendered component's props: a getter only where the parent passes an
    /// expression the compiler wraps, which may itself read nothing reactive (a prop given a
    /// literal is a plain value, read once).
    Props,
    /// JSX (the compiler builds it with effects of its own).
    Jsx,
    /// A proven tracked read on a branch the constants do not decide (the right operand of a
    /// logical operator or of a logical assignment, a conditional's branch, a key or an
    /// argument after a `?.` of its optional chain): it may never run.
    Conditional,
    /// A proven tracked read of a source the module does not show can change
    /// ([`Calls::changes`]: [`Changes::NotShown`] or [`Changes::Never`], never told apart
    /// here): a signal or a store whose setter is not bound or never used, a
    /// memo whose function has no proven read of a changing accessor that runs whenever it
    /// does (`createMemo(() => true)`, `createMemo(() => untrack(on))`), a deferred value, a
    /// projection. The expression subscribes, and nothing is seen to notify it.
    Unchanging,
    /// An assignment, an update, `delete`, `new`, a tagged template, `await`, `yield`, `this`,
    /// a class, `in` or `instanceof` over undecided data, a spread of anything but a literal
    /// without accessors.
    Other,
    /// The module is opaque, or too deep for the call graph's walk.
    Opaque,
}

/// A part's answer, slot by slot (see the module documentation, "Slots"): each slot is
/// filled only by leaves of its own class, so a leaf's class moves its own slot alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slots {
    /// The first proven tracked read of a source that changes, evaluated whenever the part
    /// is, in evaluation order ([`Reruns::Yes`]'s evidence).
    pub certain: Option<Evidence>,
    /// A proven tracked read of a source that changes, on a branch the constants do not decide
    /// or after a `?.`: it may never run (the earliest in the source).
    pub conditional: Option<Evidence>,
    /// The first leaf not decided that is not a changing read, in evaluation order.
    pub unknown: Option<Why>,
    /// How settled the decided leaves are: the least settled of them ([`Settled::Invariant`]
    /// when there is none).
    pub settled: Settled,
    /// Every leaf, on any branch, is [`Settled::Invariant`] or a direct read (`a()`: no
    /// argument, no `?.`) of a plain signal's accessor proven never to change
    /// ([`Calls::never`]), whose value, where it is converted, is the primitive literal it holds
    /// ([`Calls::held`]): the part gives the same value whenever it is evaluated, and a
    /// computation that evaluates it is never notified. An aggregate of every leaf (each leaf
    /// can only clear it: no leaf's class moves another's), whatever the other slots say: a
    /// read proven never to change keeps its [`Calls::changes`] answer there (`main`'s; a
    /// [`Changes::Shown`] read stays [`Slots::certain`]), so that a reader whose policy is
    /// one leaf's evidence keeps it, and only a reader of the whole part asks this.
    ///
    /// `Some` holds what is left to prove ([`Unchanging::holds`]): the walk answers in
    /// constant time per leaf and never runs [`Calls::never`]'s pass over the module (#207: it
    /// is asked only by a reader about to report, so a module no rule questions this way never
    /// pays for it). `None`: some leaf may change.
    pub never: Option<Unchanging>,
    /// The first proven tracked read of a source that changes made by a derived accessor's
    /// call, evaluated whenever the part is (fact C7; see the module documentation, "Derived
    /// accessors"): the [`Slots::certain`] read of the accessor's body, which the call evaluates
    /// whenever it runs. Kept apart from the other slots, which stay `main`'s (the call is an
    /// unknown leaf there, [`Undecided::Call`]): a reader whose policy admits a derived
    /// accessor's read asks this slot as well (`certain.or(derived)`). Not filled on a branch
    /// the constants do not decide, nor after a `?.`.
    pub derived: Option<Evidence>,
    /// The first of the conditional reads (as [`Undecided::Conditional`]) and the unknown
    /// leaves, in evaluation order: the summary's [`Why`] ([`Slots::reruns`]).
    first: Option<Why>,
}

/// The plain signals a part's [`Slots::never`] rests on: each read of one with a used setter
/// that [`Calls::never`] may yet prove inert ([`Never::Inert`](crate::calls::Never::Inert),
/// found by a pass over the module's functions), deferred until a reader asks. Every such
/// signal counts, however many: up to [`DEFERRED`] distinct ones wait here, and a part that
/// reads more proves the ones it holds on the spot ([`Unchanging::join`]), so its answer is
/// each leaf's own, as if every leaf were proven at once, at a bounded size per part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unchanging {
    inert: [Option<SymbolId>; DEFERRED],
}

/// How many distinct signals an [`Unchanging`] defers before it proves them.
const DEFERRED: usize = 4;

impl Unchanging {
    /// A read of the plain signal `getter`, inert if [`Calls::never`] says so.
    fn read(getter: SymbolId) -> Unchanging {
        let mut inert = [None; DEFERRED];
        inert[0] = Some(getter);
        Unchanging { inert }
    }

    /// Both parts' signals, each distinct one kept. Past [`DEFERRED`] of them, the ones held
    /// are proven now ([`Unchanging::holds`]: the module's pass, once): proven, they are
    /// settled and leave; any not proven, the whole is not either (`None`). Never a signal
    /// dropped unproven.
    fn join(self, other: Unchanging, calls: &Calls) -> Option<Unchanging> {
        let mut joined = self;
        for getter in other.inert.into_iter().flatten() {
            if joined.inert.contains(&Some(getter)) {
                continue;
            }
            if let Some(slot) = joined.inert.iter_mut().find(|slot| slot.is_none()) {
                *slot = Some(getter);
            } else if joined.holds(calls) {
                joined = Unchanging::read(getter);
            } else {
                return None;
            }
        }
        Some(joined)
    }

    /// Whether every signal the part reads that may change is proven never to
    /// ([`Calls::never`]; the first ask runs its pass over the module, once).
    pub fn holds(&self, calls: &Calls) -> bool {
        self.inert
            .iter()
            .flatten()
            .all(|&getter| calls.never(getter).is_some())
    }
}

impl Slots {
    /// One leaf's slots.
    fn leaf(answer: Reruns) -> Slots {
        let mut slots = Slots {
            certain: None,
            conditional: None,
            unknown: None,
            settled: Settled::Invariant,
            never: matches!(answer, Reruns::No(Settled::Invariant)).then(Unchanging::default),
            derived: None,
            first: None,
        };
        match answer {
            Reruns::Yes(evidence) => slots.certain = Some(evidence),
            Reruns::No(settled) => slots.settled = settled,
            Reruns::Unknown(why) => {
                slots.unknown = Some(why);
                slots.first = Some(why);
            }
        }
        slots
    }

    /// The summary ([`Reruns`]): `Yes` with the first certain read; else `Unknown` with the
    /// first of the conditional reads and the unknown leaves; else `No`, as settled as the
    /// least settled leaf.
    pub fn reruns(&self) -> Reruns {
        match (self.certain, self.first) {
            (Some(evidence), _) => Reruns::Yes(evidence),
            (None, Some(why)) => Reruns::Unknown(why),
            (None, None) => Reruns::No(self.settled),
        }
    }

    /// The part evaluated only on a branch not decided: its certain reads are conditional.
    fn conditional(mut self) -> Slots {
        // A derived accessor's read that may never run is no evidence (and is not moved into
        // [`Slots::conditional`], which stays `main`'s).
        self.derived = None;
        if let Some(evidence) = self.certain.take() {
            // The summary's witness: the first certain read, as a conditional one.
            self.first = Some(Why {
                span: evidence.span,
                kind: Undecided::Conditional,
            });
            self.conditional = Some(match self.conditional {
                Some(other) if other.span.start <= evidence.span.start => other,
                _ => evidence,
            });
        }
        self
    }
}

/// What the fact reads: the module's call graph, constants, origins and imports, all built on
/// the same tree and `scoping`.
#[derive(Clone, Copy)]
pub struct Inputs<'f> {
    pub scoping: &'f Scoping,
    pub calls: &'f Calls,
    pub values: &'f Values,
    pub origins: &'f Origins,
    pub imports: &'f Imports,
    /// The module's program, for the derived accessors' bodies (fact C7, read once, on the
    /// first call of a candidate). `None`: no call is followed ([`Slots::derived`] stays
    /// empty). An [`Evaluation`] is asked with the program always, or never.
    pub program: Option<&'f Program<'f>>,
}

/// One part's answer, on the walk's stack and kept by node.
#[derive(Clone, Copy, Debug)]
struct Part {
    slots: Slots,
    /// A link or a call of an optional chain that a `?.` at or before it may skip: what the
    /// chain evaluates after it (a key, the arguments) may never run. Within the chain only: a
    /// parenthesis or the chain's end clears it.
    short: bool,
    /// A fresh array: an array literal, or `.filter(Boolean)` of one (what `.join` prints with
    /// the built-in conversion only).
    array: bool,
    /// Computed while the derived accessors' table was built, with a derived accessor's call
    /// in it not followed: its [`Slots::derived`] is not the part's own, so it is not kept.
    cut: bool,
}

impl Part {
    fn plain(answer: Reruns) -> Part {
        Part {
            slots: Slots::leaf(answer),
            short: false,
            array: false,
            cut: false,
        }
    }
}

/// A node and its position (its value converted to a primitive or not).
type Key = (NodeId, bool);

/// The answers, kept by node and position (see the module documentation).
#[derive(Debug, Default)]
pub struct Evaluation {
    answers: RefCell<FxHashMap<Key, Part>>,
    /// The derived accessors (fact C7), built on the first call of a candidate.
    derived: OnceCell<Accessors>,
}

/// The module's derived accessors (fact C7), by the binding: each one's body's certain read.
#[derive(Debug, Default)]
struct Accessors {
    by_symbol: FxHashMap<SymbolId, Accessor>,
}

/// A derived accessor (see the module documentation, "Derived accessors").
#[derive(Clone, Copy, Debug)]
struct Accessor {
    /// Its declarator: a call before its end is no call of the initialized binding.
    declared: Span,
    /// The function whose code declares it.
    scope: FnId,
    /// Its body's [`Slots::certain`] read.
    certain: Option<Evidence>,
}

/// How many functions a call of a derived accessor may sit in, inside the function that
/// declares it, before the walk stops looking ([`Walk::initialized`]: not followed).
const ENCLOSING: usize = 32;

/// What a node adds to its parts' answers when they are combined.
#[derive(Clone, Copy)]
enum Finish {
    Plain,
    /// An array literal.
    Array,
    /// A member link or a call. Its first `object` parts are its object or callee; the parts
    /// from there up to `arguments` (a computed key) run only when no `?.` of the object's
    /// chain, nor the link's own (`member`), skips them; the parts from `arguments` on only
    /// when the call's own `?.` (`call`) does not either. `top`: the chain ends here.
    Chain {
        object: usize,
        member: bool,
        arguments: usize,
        call: bool,
        top: bool,
    },
    /// `.join(…)` or `.filter(Boolean)`: decided only when its first part (the receiver) is a
    /// fresh array; `array` when the result is one again.
    OfArray {
        span: Span,
        array: bool,
    },
}

/// A step of the walk.
enum Step<'e, 'a> {
    /// Evaluate an expression, its value converted to a primitive or not.
    Enter(&'e Expression<'a>, bool),
    /// Combine the answers of `children` (on the stack, in evaluation order) with the node's own
    /// contribution, and keep it for the node (as written, and without its wrappers).
    Exit {
        outer: Key,
        inner: Option<Key>,
        children: usize,
        /// The children from this index on run only on a branch the constants do not decide
        /// (a logical operator's right operand, a conditional's branches).
        conditional: usize,
        own: Option<Reruns>,
        /// `own` is a read that never changes, once what is left is proven ([`Slots::never`]).
        never: Option<Unchanging>,
        /// `own` is a derived accessor's call: its body's certain read ([`Slots::derived`]).
        derived: Option<Evidence>,
        /// `own` is a derived accessor's call not followed (the table is being built).
        cut: bool,
        finish: Finish,
    },
}

/// The combination of the parts' slots in evaluation order, slot by slot: the first certain
/// read, the earliest conditional read, the first unknown leaf, the least settled leaf, and
/// whether every leaf never changes (`calls` proves the signals it defers past
/// [`DEFERRED`]). No slot reads another's.
fn combine(parts: impl IntoIterator<Item = Slots>, calls: &Calls) -> Slots {
    let mut combined = Slots::leaf(Reruns::No(Settled::Invariant));
    for part in parts {
        combined.certain = combined.certain.or(part.certain);
        combined.conditional = match (combined.conditional, part.conditional) {
            (Some(first), Some(other)) if other.span.start < first.span.start => Some(other),
            (first, other) => first.or(other),
        };
        combined.unknown = combined.unknown.or(part.unknown);
        combined.first = combined.first.or(part.first);
        combined.settled = combined.settled.min(part.settled);
        combined.never = combined
            .never
            .zip(part.never)
            .and_then(|(left, right)| left.join(right, calls));
        combined.derived = combined.derived.or(part.derived);
    }
    combined
}

fn unknown(span: Span, kind: Undecided) -> Reruns {
    Reruns::Unknown(Why { span, kind })
}

/// `expression` without parentheses and TypeScript wrappers: what the runtime evaluates.
fn strip<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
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

/// `props.a.b`, `user().a.b`: the base a chain of plain static members starts at (an
/// identifier or a call, through nothing else) and the first member's name. `None` when a link
/// is optional or not a static member, or the base is anything else. Iterative: the one walk
/// of such a chain the rules share (`solid/reactivity`, `solid/no-destructure`).
pub fn static_chain<'b, 'a>(
    member: &'b StaticMemberExpression<'a>,
) -> Option<(&'b Expression<'a>, &'b str)> {
    if member.optional {
        return None;
    }
    let mut first = member.property.name.as_str();
    let mut object = &member.object;
    loop {
        match object {
            Expression::StaticMemberExpression(inner) if !inner.optional => {
                first = inner.property.name.as_str();
                object = &inner.object;
            }
            Expression::Identifier(_) | Expression::CallExpression(_) => {
                return Some((object, first));
            }
            _ => return None,
        }
    }
}

/// What `expression` holds whenever it is evaluated, when a plain signal proven never to change
/// decides it ([`Calls::held`]): a call with no argument (not optional, no spread) of the
/// signal's accessor, through `!` (a boolean: never nullish) and TypeScript's wrappers. The
/// grant of [`Changes::Never`] (research 2.2): a reader may let a logical's left operand or a
/// conditional's test decided so select which branch runs, and must then keep the read itself
/// what it is (a read of a source that does not change), and hold what the branch it opens
/// reads to its own grant-tier policy. This fact does not fold by it (its answers stay
/// `main`'s). `None` for anything else. `calls` is asked only for such a call.
pub fn held<'c>(
    scoping: &Scoping,
    calls: impl FnOnce() -> &'c Calls,
    expression: &Expression<'_>,
) -> Option<Held> {
    let mut negated = None;
    let mut node = strip(expression);
    while let Expression::UnaryExpression(unary) = node
        && unary.operator == UnaryOperator::LogicalNot
    {
        solid_kernel::work::tick();
        negated = Some(!negated.unwrap_or(false));
        node = strip(&unary.argument);
    }
    let Expression::CallExpression(call) = node else {
        return None;
    };
    if call.optional || !call.arguments.is_empty() {
        return None;
    }
    let Expression::Identifier(callee) = strip(&call.callee) else {
        return None;
    };
    let symbol = scoping
        .get_reference(callee.reference_id.get()?)
        .symbol_id()?;
    let calls = calls();
    if calls.tracked(symbol) != Some(Tracked::Accessor) {
        return None;
    }
    let held = calls.held(symbol)?;
    Some(match negated {
        None => held,
        Some(odd) => Held {
            truthy: held.truthy != odd,
            nullish: false,
        },
    })
}

/// What every value `expression` can hold shares, when the module knows each one
/// ([`Calls::range`]): a primitive literal written as such, or a call with no argument (not
/// optional, no spread) of a plain signal's or a memo's accessor whose values the module knows,
/// through parentheses and TypeScript's wrappers. A fact about values, not time: the read may
/// change among them, and still subscribes. `None` for anything else. `calls` is asked only for
/// such a call.
pub fn range<'c>(
    scoping: &Scoping,
    calls: impl FnOnce() -> &'c Calls,
    expression: &Expression<'_>,
) -> Option<Range> {
    let node = strip(expression);
    if let Some(range) = Range::literal(node) {
        return Some(range);
    }
    let Expression::CallExpression(call) = node else {
        return None;
    };
    if call.optional || !call.arguments.is_empty() {
        return None;
    }
    let Expression::Identifier(callee) = strip(&call.callee) else {
        return None;
    };
    let symbol = scoping
        .get_reference(callee.reference_id.get()?)
        .symbol_id()?;
    calls().range(symbol)
}

/// Whether `expression` is a member read (a link of a chain), an optional chain's included.
fn is_link(expression: &Expression<'_>) -> bool {
    match expression {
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

/// The globals every host of a Solid module defines itself (or leaves undefined), whose
/// `typeof` is the environment test (`typeof window === "undefined"`). Part of the premise that
/// the realm's built-ins are intact: any other global may be an accessor a module defined on
/// the global object, and `typeof` runs it.
pub(crate) const HOST_GLOBALS: [&str; 40] = [
    "BigInt",
    "Bun",
    "CSS",
    "Deno",
    "HTMLElement",
    "IntersectionObserver",
    "MutationObserver",
    "Proxy",
    "Reflect",
    "ResizeObserver",
    "Symbol",
    "WeakRef",
    "WebSocket",
    "Worker",
    "__dirname",
    "crypto",
    "customElements",
    "document",
    "exports",
    "fetch",
    "global",
    "globalThis",
    "history",
    "importScripts",
    "indexedDB",
    "localStorage",
    "location",
    "matchMedia",
    "module",
    "navigator",
    "performance",
    "process",
    "queueMicrotask",
    "requestAnimationFrame",
    "requestIdleCallback",
    "require",
    "self",
    "sessionStorage",
    "structuredClone",
    "window",
];

/// The members a store's target inherits (`Object.prototype`'s and `Array.prototype`'s, and
/// the keys the proxy answers itself): a read of one is not tracked ([`Walk::own_key`]).
const INHERITED: [&str; 49] = [
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
    "__proto__",
    "at",
    "concat",
    "constructor",
    "copyWithin",
    "entries",
    "every",
    "fill",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flat",
    "flatMap",
    "forEach",
    "hasOwnProperty",
    "includes",
    "indexOf",
    "isPrototypeOf",
    "join",
    "keys",
    "lastIndexOf",
    "map",
    "pop",
    "propertyIsEnumerable",
    "prototype",
    "push",
    "reduce",
    "reduceRight",
    "reverse",
    "shift",
    "slice",
    "some",
    "sort",
    "splice",
    "toLocaleString",
    "toReversed",
    "toSorted",
    "toSpliced",
    "toString",
    "unshift",
    "valueOf",
    "values",
    "with",
];

/// Whether `call`'s first argument is an arrow function whose expression body always yields a
/// primitive: a literal, a template, a unary, binary or update operation, the global
/// `undefined` aside, through conditionals, logical operators and sequences. One pass over the
/// body's branches, iterative; anything else (a call, a binding, a block body) is not proven.
fn yields_primitive(
    call: &CallExpression<'_>,
    global: impl Fn(&IdentifierReference<'_>) -> bool,
) -> bool {
    let Some(Argument::ArrowFunctionExpression(arrow)) = call.arguments.first() else {
        return false;
    };
    let Some(body) = arrow.get_expression() else {
        return false;
    };
    let mut pending = vec![body];
    while let Some(expression) = pending.pop() {
        solid_kernel::work::tick();
        match strip(expression) {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UpdateExpression(_) => {}
            Expression::Identifier(identifier)
                if identifier.name == "undefined" && global(identifier) => {}
            Expression::ConditionalExpression(conditional) => {
                pending.push(&conditional.consequent);
                pending.push(&conditional.alternate);
            }
            Expression::LogicalExpression(logical) => {
                pending.push(&logical.left);
                pending.push(&logical.right);
            }
            Expression::SequenceExpression(sequence) => match sequence.expressions.last() {
                Some(last) => pending.push(last),
                None => return false,
            },
            _ => return false,
        }
    }
    true
}

impl Evaluation {
    pub fn new() -> Evaluation {
        Evaluation::default()
    }

    /// Whether `expression` (of the module the inputs were built on) can make the tracked
    /// computation it is evaluated in run again; its value used as it is (not converted). Kept
    /// by node, with every part's answer: a part's answer is its own, whichever expression
    /// around it was asked first.
    pub fn of(&self, inputs: &Inputs<'_>, expression: &Expression<'_>) -> Reruns {
        self.slots(inputs, expression).reruns()
    }

    /// `expression`'s answer slot by slot ([`Slots`]; see the module documentation), kept by
    /// node as [`Evaluation::of`]'s.
    pub fn slots(&self, inputs: &Inputs<'_>, expression: &Expression<'_>) -> Slots {
        let key = (expression.node_id(), false);
        if let Some(part) = self.answers.borrow().get(&key) {
            return part.slots;
        }
        let mut walk = Walk {
            inputs,
            answers: &mut self.answers.borrow_mut(),
            derived: &self.derived,
            building: false,
        };
        walk.run(expression, false)
    }
}

struct Walk<'w, 'f> {
    inputs: &'w Inputs<'f>,
    answers: &'w mut FxHashMap<Key, Part>,
    derived: &'w OnceCell<Accessors>,
    /// The derived accessors' table is being built: a candidate's call is not followed, and a
    /// part holding one is not kept ([`Part::cut`]).
    building: bool,
}

impl Walk<'_, '_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.inputs
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()
    }

    fn global(&self, identifier: &IdentifierReference<'_>) -> bool {
        identifier.reference_id.get().is_some_and(|reference| {
            self.inputs
                .scoping
                .get_reference(reference)
                .symbol_id()
                .is_none()
        })
    }

    fn value(&self, expression: &Expression<'_>) -> Value {
        self.inputs.values.of(self.inputs.scoping, expression)
    }

    /// Whether `symbol` is closed data no code writes.
    fn closed(&self, symbol: SymbolId) -> Option<bool> {
        match self.inputs.calls.data(symbol) {
            Data::Closed(closed) => Some(!closed.written),
            _ => None,
        }
    }

    fn run<'e, 'a>(&mut self, root: &'e Expression<'a>, converted: bool) -> Slots {
        let mut work: Vec<Step<'e, 'a>> = vec![Step::Enter(root, converted)];
        let mut done: Vec<Part> = Vec::new();
        while let Some(step) = work.pop() {
            match step {
                Step::Enter(expression, converted) => {
                    solid_kernel::work::tick();
                    let key = (expression.node_id(), converted);
                    if let Some(part) = self.answers.get(&key) {
                        done.push(*part);
                        continue;
                    }
                    self.enter(expression, converted, &mut work, &mut done);
                }
                Step::Exit {
                    outer,
                    inner,
                    children,
                    conditional: from,
                    mut own,
                    never,
                    derived,
                    cut,
                    finish,
                } => {
                    let at = done.len() - children;
                    let parts = &mut done[at..];
                    let (mut short, mut array) = (false, false);
                    match finish {
                        Finish::Plain => {}
                        Finish::Array => array = true,
                        Finish::Chain {
                            object,
                            member,
                            arguments,
                            call,
                            top,
                        } => {
                            let key = member || parts[..object].iter().any(|part| part.short);
                            let called = key || call;
                            for (index, part) in parts.iter_mut().enumerate().skip(object) {
                                if called && (key || index >= arguments) {
                                    part.slots = part.slots.conditional();
                                }
                            }
                            short = called && !top;
                        }
                        Finish::OfArray {
                            span,
                            array: result,
                        } => {
                            if parts.first().is_some_and(|receiver| receiver.array) {
                                array = result;
                            } else {
                                own = Some(unknown(span, Undecided::Call));
                            }
                        }
                    }
                    let answers = parts.iter().enumerate().map(|(index, part)| {
                        if index >= from {
                            part.slots.conditional()
                        } else {
                            part.slots
                        }
                    });
                    let own = own.map(|own| {
                        let mut slots = Slots::leaf(own);
                        slots.never = slots.never.or(never);
                        slots.derived = derived;
                        slots
                    });
                    let cut = cut || parts.iter().any(|part| part.cut);
                    let part = Part {
                        slots: combine(answers.chain(own), self.inputs.calls),
                        short,
                        array,
                        cut,
                    };
                    done.truncate(at);
                    if !cut {
                        self.answers.insert(outer, part);
                        if let Some(inner) = inner {
                            self.answers.insert(inner, part);
                        }
                    }
                    done.push(part);
                }
            }
        }
        done.pop().map_or_else(
            || Slots::leaf(unknown(root.span(), Undecided::Other)),
            |part| part.slots,
        )
    }

    /// Schedules `expression`'s parts, or answers a leaf.
    fn enter<'e, 'a>(
        &mut self,
        expression: &'e Expression<'a>,
        converted: bool,
        work: &mut Vec<Step<'e, 'a>>,
        done: &mut Vec<Part>,
    ) {
        let outer = (expression.node_id(), converted);
        let stripped = strip(expression);
        let inner = (!std::ptr::eq(stripped, expression)).then(|| (stripped.node_id(), converted));
        let keep = (outer, inner);
        let span = stripped.span();
        // Children in evaluation order, each with its position.
        let mut children: Vec<(&'e Expression<'a>, bool)> = Vec::new();
        let mut conditional_from = usize::MAX;
        let mut finish = Finish::Plain;
        let mut never = None;
        let (mut derived, mut cut) = (None, false);
        let own: Option<Reruns> = match stripped {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::FunctionExpression(_)
            | Expression::ArrowFunctionExpression(_) => {
                return self.leaf(keep, Reruns::No(Settled::Invariant), done);
            }
            Expression::Identifier(identifier) => {
                let answer = self.identifier(identifier, converted);
                return self.leaf(keep, answer, done);
            }
            Expression::TemplateLiteral(template) => {
                children.extend(template.expressions.iter().map(|part| (part, true)));
                None
            }
            Expression::UnaryExpression(unary) => match unary.operator {
                UnaryOperator::Typeof
                    if matches!(strip(&unary.argument), Expression::Identifier(_)) =>
                {
                    // `typeof x` reads `x` as a whole (no conversion). A global's read runs its
                    // accessor when it is one: only the hosts' own globals are whether they
                    // exist.
                    let Expression::Identifier(identifier) = strip(&unary.argument) else {
                        unreachable!()
                    };
                    let answer = if !self.global(identifier) {
                        self.identifier(identifier, false)
                    } else if HOST_GLOBALS
                        .binary_search(&identifier.name.as_str())
                        .is_ok()
                    {
                        Reruns::No(Settled::Invariant)
                    } else {
                        self.identifier(identifier, false)
                    };
                    return self.leaf(keep, answer, done);
                }
                UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void => {
                    children.push((&unary.argument, false));
                    None
                }
                UnaryOperator::Delete => {
                    children.push((&unary.argument, false));
                    Some(unknown(span, Undecided::Other))
                }
                _ => {
                    children.push((&unary.argument, true));
                    None
                }
            },
            Expression::BinaryExpression(binary) => {
                let null =
                    |side: &Expression<'_>| matches!(strip(side), Expression::NullLiteral(_));
                match binary.operator {
                    BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => {
                        children.push((&binary.left, false));
                        children.push((&binary.right, false));
                        None
                    }
                    BinaryOperator::Equality | BinaryOperator::Inequality
                        if null(&binary.left) || null(&binary.right) =>
                    {
                        children.push((&binary.left, false));
                        children.push((&binary.right, false));
                        None
                    }
                    BinaryOperator::In => {
                        children.push((&binary.left, true));
                        children.push((&binary.right, false));
                        // A `has` trap (a store, props) is a tracked read.
                        let decided = match strip(&binary.right) {
                            Expression::Identifier(identifier) => self
                                .symbol(identifier)
                                .is_some_and(|symbol| self.closed(symbol).is_some()),
                            _ => false,
                        };
                        (!decided).then(|| unknown(span, Undecided::Other))
                    }
                    BinaryOperator::Instanceof => {
                        children.push((&binary.left, false));
                        children.push((&binary.right, false));
                        Some(unknown(span, Undecided::Other))
                    }
                    _ => {
                        children.push((&binary.left, true));
                        children.push((&binary.right, true));
                        None
                    }
                }
            }
            Expression::LogicalExpression(logical) => {
                // The left operand is the result when `&&` finds it falsy (a primitive, never
                // converted with user code), when `||` finds it truthy, when `??` finds it not
                // nullish.
                let left_converted = converted && logical.operator != LogicalOperator::And;
                children.push((&logical.left, left_converted));
                let left = self.value(&logical.left);
                let skipped = match logical.operator {
                    LogicalOperator::And => left.truthy() == Some(false),
                    LogicalOperator::Or => left.truthy() == Some(true),
                    LogicalOperator::Coalesce => left
                        .candidates()
                        .is_some_and(|values| values.iter().all(|value| !value.nullish())),
                };
                if !skipped {
                    // Decided by the left operand at run time: taken only when the constants
                    // say so (`Some(true)` for `&&`).
                    let taken = match logical.operator {
                        LogicalOperator::And => left.truthy() == Some(true),
                        LogicalOperator::Or => left.truthy() == Some(false),
                        LogicalOperator::Coalesce => left
                            .candidates()
                            .is_some_and(|values| values.iter().all(|value| value.nullish())),
                    };
                    if !taken {
                        conditional_from = children.len();
                    }
                    children.push((&logical.right, converted));
                }
                None
            }
            Expression::ConditionalExpression(conditional) => {
                children.push((&conditional.test, false));
                match self.value(&conditional.test).truthy() {
                    Some(true) => children.push((&conditional.consequent, converted)),
                    Some(false) => children.push((&conditional.alternate, converted)),
                    None => {
                        conditional_from = children.len();
                        children.push((&conditional.consequent, converted));
                        children.push((&conditional.alternate, converted));
                    }
                }
                None
            }
            Expression::SequenceExpression(sequence) => {
                let last = sequence.expressions.len().saturating_sub(1);
                for (index, part) in sequence.expressions.iter().enumerate() {
                    children.push((part, converted && index == last));
                }
                None
            }
            Expression::ArrayExpression(array) => {
                finish = Finish::Array;
                for element in &array.elements {
                    match element {
                        ArrayExpressionElement::Elision(_) => {}
                        ArrayExpressionElement::SpreadElement(spread) => {
                            children.push((&spread.argument, converted));
                            if !matches!(strip(&spread.argument), Expression::ArrayExpression(_)) {
                                // The iterator protocol of anything else (a store's is tracked).
                                return self.leaf(
                                    keep,
                                    unknown(spread.span, Undecided::Other),
                                    done,
                                );
                            }
                        }
                        element => {
                            if let Some(element) = element.as_expression() {
                                children.push((element, converted));
                            }
                        }
                    }
                }
                None
            }
            Expression::ObjectExpression(object) => self.object(object, converted, &mut children),
            Expression::StaticMemberExpression(member) => {
                let length = member.property.name == "length"
                    && matches!(self.value(stripped), Value::Known(_) | Value::OneOf(_));
                let link = Link {
                    object: &member.object,
                    name: Some(member.property.name.as_str()),
                    key: None,
                    optional: member.optional,
                    top: false,
                    length,
                    span,
                };
                self.link(link, &mut children, &mut finish)
            }
            Expression::ComputedMemberExpression(member) => {
                let link = Link {
                    object: &member.object,
                    name: None,
                    key: Some(&member.expression),
                    optional: member.optional,
                    top: false,
                    length: false,
                    span,
                };
                self.link(link, &mut children, &mut finish)
            }
            Expression::PrivateFieldExpression(member) => {
                let link = Link {
                    object: &member.object,
                    name: None,
                    key: None,
                    optional: member.optional,
                    top: false,
                    length: false,
                    span,
                };
                self.link(link, &mut children, &mut finish)
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => {
                    self.call(call, converted, true, &mut children, &mut finish)
                }
                ChainElement::StaticMemberExpression(member) => {
                    let link = Link {
                        object: &member.object,
                        name: Some(member.property.name.as_str()),
                        key: None,
                        optional: member.optional,
                        top: true,
                        length: false,
                        span,
                    };
                    self.link(link, &mut children, &mut finish)
                }
                ChainElement::ComputedMemberExpression(member) => {
                    let link = Link {
                        object: &member.object,
                        name: None,
                        key: Some(&member.expression),
                        optional: member.optional,
                        top: true,
                        length: false,
                        span,
                    };
                    self.link(link, &mut children, &mut finish)
                }
                ChainElement::PrivateFieldExpression(member) => {
                    let link = Link {
                        object: &member.object,
                        name: None,
                        key: None,
                        optional: member.optional,
                        top: true,
                        length: false,
                        span,
                    };
                    self.link(link, &mut children, &mut finish)
                }
                ChainElement::TSNonNullExpression(inner) => {
                    // `a?.b!`: the chain ends here.
                    children.push((&inner.expression, converted));
                    finish = Finish::Chain {
                        object: 1,
                        member: false,
                        arguments: 1,
                        call: false,
                        top: true,
                    };
                    None
                }
            },
            Expression::CallExpression(call) => {
                let own = self.call(call, converted, false, &mut children, &mut finish);
                // Only an accessor's read may be one (the cheap test first).
                if matches!(
                    own,
                    Some(
                        Reruns::Yes(Evidence {
                            kind: Tracked::Accessor,
                            ..
                        }) | Reruns::Unknown(Why {
                            kind: Undecided::Unchanging,
                            ..
                        })
                    )
                ) {
                    never = self.never_read(call, converted);
                }
                if matches!(
                    own,
                    Some(Reruns::Unknown(Why {
                        kind: Undecided::Call,
                        ..
                    }))
                ) {
                    match self.derived_call(call) {
                        Followed::Not => {}
                        Followed::Cut => cut = true,
                        Followed::Read(read) => derived = read,
                    }
                }
                own
            }
            Expression::AssignmentExpression(assignment) => {
                if assignment.operator.is_logical() {
                    // `a ||= b`: the right side runs only when the left decides so.
                    conditional_from = 0;
                }
                children.push((&assignment.right, converted));
                Some(unknown(span, Undecided::Other))
            }
            Expression::JSXElement(_) | Expression::JSXFragment(_) => {
                return self.leaf(keep, unknown(span, Undecided::Jsx), done);
            }
            Expression::ClassExpression(_)
            | Expression::UpdateExpression(_)
            | Expression::NewExpression(_)
            | Expression::TaggedTemplateExpression(_)
            | Expression::ImportExpression(_)
            | Expression::AwaitExpression(_)
            | Expression::YieldExpression(_)
            | Expression::ThisExpression(_)
            | Expression::Super(_)
            | Expression::ImportMeta(_)
            | Expression::NewTarget(_)
            | Expression::PrivateInExpression(_)
            | Expression::V8IntrinsicExpression(_) => {
                return self.leaf(keep, unknown(span, Undecided::Other), done);
            }
            Expression::ParenthesizedExpression(_)
            | Expression::TSAsExpression(_)
            | Expression::TSSatisfiesExpression(_)
            | Expression::TSNonNullExpression(_)
            | Expression::TSTypeAssertion(_)
            | Expression::TSInstantiationExpression(_) => unreachable!("stripped"),
        };
        work.push(Step::Exit {
            outer,
            inner,
            children: children.len(),
            conditional: conditional_from,
            own,
            never,
            derived,
            cut,
            finish,
        });
        for (child, converted) in children.into_iter().rev() {
            work.push(Step::Enter(child, converted));
        }
    }

    /// Whether `call` is a direct read of a plain signal's accessor that never changes
    /// ([`Slots::never`]): `a()` (no argument, no `?.`), [`Calls::never`], and, `converted`,
    /// holding a primitive literal ([`Calls::held`]: a conversion of it runs no code). Constant
    /// time: a signal [`Calls::never`] would prove only by its pass over the module
    /// ([`Calls::may_be_inert`]) is left in the answer, for a reader to prove
    /// ([`Unchanging::holds`]).
    fn never_read(&self, call: &CallExpression<'_>, converted: bool) -> Option<Unchanging> {
        if call.optional || !call.arguments.is_empty() {
            return None;
        }
        let Expression::Identifier(callee) = strip(&call.callee) else {
            return None;
        };
        let calls = self.inputs.calls;
        let symbol = self.symbol(callee)?;
        if calls.tracked(symbol) != Some(Tracked::Accessor)
            || (converted && !calls.holds_literal(symbol))
        {
            return None;
        }
        match calls.changes(symbol) {
            Changes::Never(_) => Some(Unchanging::default()),
            _ if calls.may_be_inert(symbol) => Some(Unchanging::read(symbol)),
            _ => None,
        }
    }

    /// Whether `call` (an unknown leaf, [`Undecided::Call`]) is a call of a derived accessor
    /// the walk follows ([`Slots::derived`]): `f()`, no argument, no `?.`, of a candidate
    /// ([`Walk::candidate`]) the table proves (its declarator's shape, its body's names), made
    /// where the binding is initialized ([`Walk::initialized`]). The table is built on the first
    /// candidate's call (one walk of the program, each body's answer once); while it is built,
    /// a candidate's call is not followed ([`Followed::Cut`]).
    fn derived_call(&mut self, call: &CallExpression<'_>) -> Followed {
        if call.optional || !call.arguments.is_empty() {
            return Followed::Not;
        }
        let Expression::Identifier(callee) = strip(&call.callee) else {
            return Followed::Not;
        };
        let Some(symbol) = self.symbol(callee) else {
            return Followed::Not;
        };
        if self.inputs.program.is_none() || !self.candidate(symbol) {
            return Followed::Not;
        }
        if self.building {
            return Followed::Cut;
        }
        let cell = self.derived;
        let accessors = cell.get_or_init(|| self.accessors());
        match accessors.by_symbol.get(&symbol) {
            Some(accessor) if self.initialized(call.span, accessor) => {
                Followed::Read(accessor.certain)
            }
            _ => Followed::Not,
        }
    }

    /// Whether `symbol` may be a derived accessor, by the call graph alone (constant time): a
    /// `const` holding a function written as its initializer (not an alias), used only by
    /// calls (it does not escape: not exported, passed, read as a member, used as a value or a
    /// tag), in a module that is not opaque.
    fn candidate(&self, symbol: SymbolId) -> bool {
        let calls = self.inputs.calls;
        self.inputs.scoping.symbol_flags(symbol).is_const_variable()
            && calls.canonical(symbol) == symbol
            && calls
                .bound(symbol)
                .is_some_and(|id| !calls.escapes(id) && calls.rendered(id) == Rendered::No)
    }

    /// Whether the binding is initialized wherever `call` runs: the call is written after the
    /// accessor's declarator, in the function that declares it or in functions written inside
    /// it, none of them a function declaration (hoisted: it may run before the declarator), at
    /// most [`ENCLOSING`] deep. A call that may still run before (a `case` read from a later
    /// one) only throws (the binding's temporal dead zone), reading nothing.
    fn initialized(&self, call: Span, accessor: &Accessor) -> bool {
        if call.start < accessor.declared.end {
            return false;
        }
        let calls = self.inputs.calls;
        let mut function = calls.enclosing(call.start);
        for _ in 0..ENCLOSING {
            solid_kernel::work::tick();
            if function == accessor.scope {
                return true;
            }
            let info = calls.get(function);
            match info.parent {
                Some(parent) if !info.hoisted => function = parent,
                _ => return false,
            }
        }
        false
    }

    /// The module's derived accessors: one walk of the program (under the depth gate the call
    /// graph's own walk passed: a candidate exists only in a module it read), each body
    /// answered once. A plain body ([`Plain`]) calls no candidate, so no body walk meets one;
    /// should one, it is not followed and the parts holding it are not kept ([`Followed::Cut`]),
    /// so no answer depends on the table being built.
    fn accessors(&mut self) -> Accessors {
        let Some(program) = self.inputs.program else {
            return Accessors::default();
        };
        let mut finder = Finder {
            walk: Walk {
                inputs: self.inputs,
                answers: &mut *self.answers,
                derived: self.derived,
                building: true,
            },
            found: Accessors::default(),
        };
        finder.visit_program(program);
        finder.found
    }

    /// Answers a leaf (and keeps the answer for its node).
    fn leaf(&mut self, keep: (Key, Option<Key>), answer: Reruns, done: &mut Vec<Part>) {
        let part = Part::plain(answer);
        self.answers.insert(keep.0, part);
        if let Some(inner) = keep.1 {
            self.answers.insert(inner, part);
        }
        done.push(part);
    }

    /// A binding (or global) read as a whole value.
    fn identifier(&self, identifier: &IdentifierReference<'_>, converted: bool) -> Reruns {
        let span = identifier.span;
        let Some(reference) = identifier.reference_id.get() else {
            return unknown(span, Undecided::Other);
        };
        let Some(symbol) = self.inputs.scoping.get_reference(reference).symbol_id() else {
            return if matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity") {
                Reruns::No(Settled::Invariant)
            } else {
                unknown(span, Undecided::Global)
            };
        };
        let inputs = self.inputs;
        if inputs.imports.from_solid(symbol) {
            return Reruns::No(Settled::Invariant);
        }
        match inputs.values.binding(symbol) {
            // The one value the constants know it holds, whatever ran before.
            Some(Value::Known(_)) => return Reruns::No(Settled::Invariant),
            // One of several values the constants know (reading or converting it runs no
            // code), chosen when its initializer ran: invariant only when that initializer is
            // (#149: `const ok = !props.user` is `true` or `false`, chosen by the prop).
            Some(Value::OneOf(_)) => {
                return Reruns::No(if inputs.origins.constant(symbol) {
                    Settled::Invariant
                } else {
                    Settled::Fixed
                });
            }
            _ => {}
        }
        // A `const` whose initializer never changes may still hold an object (`{ toString }`):
        // invariant as a whole value, not when converted.
        if !converted && inputs.origins.constant(symbol) {
            return Reruns::No(Settled::Invariant);
        }
        if let Some(unwritten) = self.closed(symbol) {
            return Reruns::No(if unwritten {
                Settled::Invariant
            } else {
                Settled::Snapshot
            });
        }
        if inputs.calls.opaque() {
            // `with` may resolve the name to an object's getter; nothing else is proven.
            return unknown(span, Undecided::Opaque);
        }
        if converted && !self.asset(symbol) {
            // Its value may be an object whose conversion runs user code (a function too:
            // `f.toString = …` anywhere gives it its own).
            return unknown(span, Undecided::Converted);
        }
        if inputs.origins.constant(symbol) {
            return Reruns::No(Settled::Invariant);
        }
        Reruns::No(Settled::Snapshot)
    }

    /// Whether `symbol` is an asset's URL: the default import of an asset specifier with no
    /// query (`?component`, `?raw` change what the bundler hands out), under a host that
    /// attests its bundler ([`Calls::bundled`]): a string by the bundlers' convention.
    fn asset(&self, symbol: SymbolId) -> bool {
        self.inputs.calls.bundled()
            && self.inputs.imports.get(symbol).is_some_and(|import| {
                import.kind == ImportKind::Asset
                    && import.imported == "default"
                    && !import.source.contains(['?', '#'])
            })
    }

    /// An object literal: its computed keys (converted to property keys) and its values, in
    /// order. Evaluating it runs no accessor of its own, but a spread runs its source's getters
    /// (decided only for an object literal without accessors, whose own spreads are its own
    /// answer), and a conversion runs whatever `toString`, `valueOf` or
    /// `@@toPrimitive` it holds or inherits: under conversion only a literal of plain static
    /// data keys is decided (no method, no computed key, which may be the symbol, no spread,
    /// which may copy one, no `__proto__`, which may inherit one).
    fn object<'e, 'a>(
        &self,
        object: &'e ObjectExpression<'a>,
        converted: bool,
        children: &mut Vec<(&'e Expression<'a>, bool)>,
    ) -> Option<Reruns> {
        let mut own = None;
        for property in &object.properties {
            match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    let computed = property.key.as_expression();
                    if let Some(key) = computed {
                        children.push((key, true));
                    }
                    if converted
                        && (computed.is_some()
                            || property.key.static_name().is_none_or(|name| {
                                matches!(
                                    name.as_str(),
                                    Some("toString" | "valueOf" | "__proto__") | None
                                )
                            }))
                    {
                        own.get_or_insert(unknown(property.span, Undecided::Converted));
                    }
                    children.push((&property.value, false));
                }
                ObjectPropertyKind::MethodProperty(method) => {
                    if let Some(key) = method.key.as_expression() {
                        children.push((key, true));
                    }
                    if converted {
                        own.get_or_insert(unknown(method.span, Undecided::Converted));
                    }
                }
                ObjectPropertyKind::SpreadProperty(spread) => {
                    // Copying runs the source's getters (a store's, the props', a literal's
                    // own).
                    // (A binding of closed data is never spread: the copy is a use that
                    // opens it.)
                    let plain = match strip(&spread.argument) {
                        Expression::ObjectExpression(source) => {
                            solid_kernel::work::tick();
                            !source.properties.iter().any(|property| {
                                matches!(property, ObjectPropertyKind::MethodProperty(method)
                                    if method.kind != ObjectMethodKind::Method)
                            })
                        }
                        _ => false,
                    };
                    children.push((&spread.argument, false));
                    if !plain {
                        own.get_or_insert(unknown(spread.span, Undecided::Other));
                    } else if converted {
                        own.get_or_insert(unknown(spread.span, Undecided::Converted));
                    }
                }
            }
        }
        own
    }

    /// One link of a member chain: its object (a root is evaluated first; a link before it is
    /// its own part, with its own answer), its computed key (converted to a property key), the
    /// read itself. The read is decided at the chain's first link, by what its root is; a later
    /// link adds nothing to its object's answer.
    fn link<'e, 'a>(
        &self,
        link: Link<'e, 'a>,
        children: &mut Vec<(&'e Expression<'a>, bool)>,
        finish: &mut Finish,
    ) -> Option<Reruns> {
        let span = link.span;
        let inputs = self.inputs;
        let root = strip(link.object);
        let mut object = 1;
        let own = if let Expression::Identifier(identifier) = root
            && let Some(symbol) = self.symbol(identifier)
        {
            // Reading the binding itself runs nothing.
            object = 0;
            Some(match inputs.calls.data(symbol) {
                Data::Closed(closed) => Reruns::No(if closed.written {
                    Settled::Snapshot
                } else {
                    Settled::Invariant
                }),
                Data::Open(kind @ Tracked::Store) if self.own_key(&link) => {
                    let span = Span::new(identifier.span.start, span.end);
                    // Silence tier: neither a write not shown nor a proof it never changes
                    // grants anything here; both are an unknown leaf.
                    match inputs.calls.changes(symbol) {
                        Changes::Shown(_) => Reruns::Yes(Evidence { span, kind, symbol }),
                        Changes::NotShown(_) | Changes::Never(_) => {
                            unknown(span, Undecided::Unchanging)
                        }
                    }
                }
                // A prop is a getter only where the parent passes an expression the compiler
                // wraps, and that getter may read nothing reactive.
                Data::Open(Tracked::Props) => unknown(span, Undecided::Props),
                // A store's inherited member, or a key not known.
                Data::Open(_) => unknown(span, Undecided::Member),
                Data::Unknown(_) => {
                    if inputs.imports.from_solid(symbol) {
                        // A namespace's member (`S.isServer`) is an export of Solid.
                        Reruns::No(Settled::Invariant)
                    } else if link.length {
                        // A string's `.length` the constants know: as settled as the binding
                        // it is read from (one of several strings is `Fixed`, #149).
                        self.identifier(identifier, false)
                    } else {
                        unknown(span, Undecided::Member)
                    }
                }
            })
        } else {
            children.push((link.object, false));
            if is_link(root) || link.length {
                None
            } else {
                Some(unknown(span, Undecided::Member))
            }
        };
        if let Some(key) = link.key {
            children.push((key, true));
        }
        *finish = Finish::Chain {
            object,
            member: link.optional,
            arguments: children.len(),
            call: false,
            top: link.top,
        };
        own
    }

    /// Whether `link`'s key is known and names no member a store's target inherits: the store's
    /// proxy tracks a read of an own or absent key, and hands out an inherited method
    /// (`toString`, an array's `map`), `constructor`, `__proto__` and `prototype` untracked. A
    /// static name, or a computed key the constants know as one string or number.
    fn own_key(&self, link: &Link<'_, '_>) -> bool {
        let own = |name: &str| INHERITED.binary_search(&name).is_err();
        match (link.name, link.key) {
            (Some(name), _) => own(name),
            (None, Some(key)) => match self.value(key) {
                Value::Known(
                    key @ (crate::values::Const::String(_) | crate::values::Const::Number(_)),
                ) => own(&key.to_js_string()),
                _ => false,
            },
            (None, None) => false,
        }
    }

    /// A call: a tracked accessor's, a proven `untrack`, a conversion of the globals, `.join`
    /// or `.filter(Boolean)` of a fresh array, `.trim()` of a known string; anything else is
    /// not decided. `top`: the call ends an optional chain.
    fn call<'e, 'a>(
        &self,
        call: &'e CallExpression<'a>,
        converted: bool,
        top: bool,
        children: &mut Vec<(&'e Expression<'a>, bool)>,
        finish: &mut Finish,
    ) -> Option<Reruns> {
        let span = call.span;
        let arguments = |children: &mut Vec<(&'e Expression<'a>, bool)>, converted: bool| {
            for argument in &call.arguments {
                match argument {
                    Argument::SpreadElement(spread) => children.push((&spread.argument, false)),
                    argument => {
                        if let Some(argument) = argument.as_expression() {
                            children.push((argument, converted));
                        }
                    }
                }
            }
        };
        let spread = call
            .arguments
            .iter()
            .any(|argument| matches!(argument, Argument::SpreadElement(_)));
        // The callee's own parts come first; `member`: the callee's own `?.`.
        let chain = |object: usize, member: bool, arguments: usize| Finish::Chain {
            object,
            member,
            arguments,
            call: call.optional,
            top,
        };
        match strip(&call.callee) {
            Expression::Identifier(callee) => {
                *finish = chain(0, false, 0);
                let Some(symbol) = self.symbol(callee) else {
                    let conversion = match callee.name.as_str() {
                        "String" | "Number" => Some(true),
                        "Boolean" => Some(false),
                        _ => None,
                    };
                    if let Some(conversion) = conversion
                        && !spread
                        && self.global(callee)
                    {
                        arguments(children, conversion);
                        return None;
                    }
                    arguments(children, false);
                    return Some(unknown(span, Undecided::Call));
                };
                arguments(children, false);
                if let Some(kind @ (Tracked::Accessor | Tracked::Memo)) =
                    self.inputs.calls.tracked(symbol)
                {
                    // Subscribed, but run again only if the source can change. Silence tier:
                    // a write not shown and a proof it never changes are both an unknown leaf,
                    // never `No` (a sibling's answer must not move: #166).
                    return Some(match self.inputs.calls.changes(symbol) {
                        Changes::Shown(_) => Reruns::Yes(Evidence { span, kind, symbol }),
                        Changes::NotShown(_) | Changes::Never(_) => {
                            unknown(span, Undecided::Unchanging)
                        }
                    });
                }
                if self
                    .inputs
                    .calls
                    .primitive(call.node_id())
                    .is_some_and(|primitive| {
                        primitive.proven && primitive.primitive == SolidPrimitive::Untrack
                    })
                {
                    // What the callback reads is untracked; what it returns is read once. The
                    // conversion of that value comes after `untrack` returned: tracked again,
                    // and user code unless the callback yields a primitive.
                    if converted && !yields_primitive(call, |identifier| self.global(identifier)) {
                        return Some(unknown(span, Undecided::Converted));
                    }
                    return Some(Reruns::No(Settled::Snapshot));
                }
                Some(unknown(span, Undecided::Call))
            }
            Expression::StaticMemberExpression(member) => {
                let plain = !member.optional && !call.optional && !spread;
                match member.property.name.as_str() {
                    // `join` converts each item but `null` and `undefined`; its separator too.
                    "join" if plain => {
                        children.push((&member.object, true));
                        arguments(children, true);
                        *finish = Finish::OfArray { span, array: false };
                        None
                    }
                    "filter" if plain && self.boolean_filter(call) => {
                        children.push((&member.object, converted));
                        *finish = Finish::OfArray { span, array: true };
                        None
                    }
                    "trim" | "trimStart" | "trimEnd"
                        if plain
                            && call.arguments.is_empty()
                            && self
                                .value(&member.object)
                                .candidates()
                                .is_some_and(|values| {
                                    values.iter().all(|value| value.as_str().is_some())
                                }) =>
                    {
                        children.push((&member.object, false));
                        None
                    }
                    _ => {
                        children.push((&member.object, false));
                        arguments(children, false);
                        *finish = chain(1, member.optional, 1);
                        Some(unknown(span, Undecided::Call))
                    }
                }
            }
            Expression::ComputedMemberExpression(member) => {
                children.push((&member.object, false));
                children.push((&member.expression, true));
                arguments(children, false);
                *finish = chain(1, member.optional, 2);
                Some(unknown(span, Undecided::Call))
            }
            _ => {
                // The callee's own evaluation comes first.
                children.push((&call.callee, false));
                arguments(children, false);
                *finish = chain(1, false, 1);
                Some(unknown(span, Undecided::Call))
            }
        }
    }

    /// `….filter(Boolean)` with the unshadowed global.
    fn boolean_filter(&self, call: &CallExpression<'_>) -> bool {
        matches!(call.arguments.as_slice(), [Argument::Identifier(boolean)]
            if boolean.name == "Boolean" && self.global(boolean))
    }
}

/// How a call is followed into a derived accessor's body ([`Walk::derived_call`]).
enum Followed {
    /// Not a derived accessor's call (or not one made where its binding is initialized).
    Not,
    /// A candidate's call while the table is built: not followed, and the part not kept.
    Cut,
    /// The accessor's body's certain read.
    Read(Option<Evidence>),
}

/// The body of a derived function: an arrow with no parameter, not `async`, whose body is an
/// expression (`() => s() > 1`). Each call evaluates that expression again, and nothing else.
/// Shared by the evaluation fact's derived accessors and [`crate::snapshots`]'s derived
/// functions.
pub fn derived_body<'b, 'a>(init: &'b Expression<'a>) -> Option<&'b Expression<'a>> {
    let Expression::ArrowFunctionExpression(arrow) = init else {
        return None;
    };
    if arrow.r#async || !arrow.params.items.is_empty() || arrow.params.rest.is_some() {
        return None;
    }
    arrow.get_expression()
}

/// The walk of the program that builds the derived accessors' table ([`Walk::accessors`]).
struct Finder<'w, 'f> {
    walk: Walk<'w, 'f>,
    found: Accessors,
}

impl<'a> Visit<'a> for Finder<'_, '_> {
    fn enter_node(&mut self, _: AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.kind == VariableDeclarationKind::Const {
            for declarator in &declaration.declarations {
                self.declarator(declarator);
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }
}

impl Finder<'_, '_> {
    /// `const f = () => expression`: a derived accessor when the call graph proves the binding
    /// a candidate, the arrow is the function it holds, and the body is plain ([`Plain`]).
    fn declarator(&mut self, declarator: &VariableDeclarator<'_>) {
        let BindingPattern::BindingIdentifier(local) = &declarator.id else {
            return;
        };
        let (Some(symbol), Some(init)) = (local.symbol_id.get(), &declarator.init) else {
            return;
        };
        let Expression::ArrowFunctionExpression(arrow) = strip(init) else {
            return;
        };
        let Some(body) = derived_body(strip(init)) else {
            return;
        };
        let calls = self.walk.inputs.calls;
        if !self.walk.candidate(symbol)
            || calls.bound(symbol) != calls.function(arrow.node_id())
            || !Plain::holds(self.walk.inputs.scoping, calls, body)
        {
            return;
        }
        let slots = self.walk.run(body, false);
        self.found.by_symbol.insert(
            symbol,
            Accessor {
                declared: declarator.span,
                scope: calls.enclosing(declarator.span.start),
                certain: slots.certain,
            },
        );
    }
}

/// Whether an arrow's body is plain enough to be a derived accessor's: it names no `this`,
/// `arguments`, `new.target` or `super` (an arrow reads its enclosing function's), and runs no
/// code that may write between its reads: no call but of a proven accessor or memo
/// ([`Calls::tracked`]: another accessor's call, a setter's, a method's may write the source
/// it then reads, `() => (setS(1), s())`), no assignment, update, `delete`, `new`, tagged
/// template, `await`, `yield` or `import()`. Anywhere in it, a function inside it included:
/// the walk is syntactic.
struct Plain<'p> {
    scoping: &'p Scoping,
    calls: &'p Calls,
    found: bool,
}

impl Plain<'_> {
    fn holds(scoping: &Scoping, calls: &Calls, body: &Expression<'_>) -> bool {
        let mut plain = Plain {
            scoping,
            calls,
            found: false,
        };
        plain.visit_expression(body);
        !plain.found
    }

    /// `call`'s callee is a proven accessor's or memo's binding.
    fn tracked(&self, call: &CallExpression<'_>) -> bool {
        let Expression::Identifier(callee) = strip(&call.callee) else {
            return false;
        };
        callee
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| self.calls.tracked(symbol).is_some())
    }
}

impl<'a> Visit<'a> for Plain<'_> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        solid_kernel::work::tick();
        match kind {
            AstKind::ThisExpression(_)
            | AstKind::Super(_)
            | AstKind::NewTarget(_)
            | AstKind::AssignmentExpression(_)
            | AstKind::UpdateExpression(_)
            | AstKind::NewExpression(_)
            | AstKind::TaggedTemplateExpression(_)
            | AstKind::AwaitExpression(_)
            | AstKind::YieldExpression(_)
            | AstKind::ImportExpression(_) => self.found = true,
            AstKind::UnaryExpression(unary) if unary.operator == UnaryOperator::Delete => {
                self.found = true;
            }
            AstKind::IdentifierReference(identifier) if identifier.name == "arguments" => {
                self.found = true;
            }
            AstKind::CallExpression(call) if !self.tracked(call) => self.found = true,
            _ => {}
        }
    }
}

/// One link of a member chain ([`Walk::link`]).
struct Link<'e, 'a> {
    object: &'e Expression<'a>,
    /// Its static name (none for a private field).
    name: Option<&'e str>,
    /// Its computed key.
    key: Option<&'e Expression<'a>>,
    /// The link's own `?.`.
    optional: bool,
    /// The link ends an optional chain.
    top: bool,
    /// A `.length` the constants know (a string's).
    length: bool,
    span: Span,
}

#[cfg(test)]
mod tests {
    use super::{HOST_GLOBALS, INHERITED};

    /// Both tables are searched by bisection.
    #[test]
    fn the_name_tables_are_sorted() {
        assert!(HOST_GLOBALS.is_sorted());
        assert!(INHERITED.is_sorted());
        assert!(HOST_GLOBALS.binary_search(&"window").is_ok());
        assert!(INHERITED.binary_search(&"toString").is_ok());
    }
}
