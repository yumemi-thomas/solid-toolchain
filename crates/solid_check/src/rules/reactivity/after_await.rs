//! The after-`await` kind of `solid/reactivity`: a reactive source read after an `await` in an
//! async computation. Solid 2.0.4 tracks what a computation reads while its function's call
//! runs; an `async` function returns at its first `await`, and the rest of its body runs later,
//! from a microtask, where nothing is tracking. A read there subscribes nothing: the
//! computation does not run again when that source changes (the development build warns
//! `UNTRACKED_READ_AFTER_AWAIT` at run time).
//!
//! Reported, narrowly, from the facts:
//!
//! - **The computation**: the first argument, written in place, of a proven `createMemo`, or of
//!   a proven `createEffect`/`createRenderEffect` given its effect function too (the compute
//!   function): an `async` arrow or function expression, not a generator, whose parameters
//!   are plain names (a default or a pattern runs in the tracked part, and only on some runs)
//!   ([`Calls::primitive`](solid_semantic::Calls::primitive), `PrimitiveCall::proven`).
//! - **After an `await`**: the read is in a top-level statement of the function's body that
//!   follows a top-level statement that awaits whenever it completes (`await x;`, or one
//!   declarator `const v = await x;`). A later statement runs only after that one completed, so
//!   after the `await` resumed.
//! - **The read**: in that statement's own code (not in a function, class or JSX written there:
//!   a callback runs when its callee decides, and the compiler wraps JSX expressions in their
//!   own computations), not assigned, updated or deleted:
//!   - a call of a signal's accessor whose setter is used, or of a memo that changes
//!     ([`Calls::changes`](solid_semantic::Calls::changes), `Timing::changes`);
//!   - a member of a store at a path the module writes (`Stores::read_changes`);
//!   - a member of a rendered component's props parameter (the props premise), not called,
//!     unless its key is a prop constant at every render site
//!     ([`CheckCx::parameter_member_constant`]: every render site a tag of this module, each
//!     passing a constant or a value the compiler writes plain, or a direct call or a row
//!     callback over constant data; the parameter the component's only props object, never
//!     written nor handed on; asked last, of a read about to be reported).
//! - **Not read before**: Solid tracks the source, not the name, and a computation that reads a
//!   source runs again when anything computed from it changes: so the code before the `await`
//!   (the statements before it and the awaited statement, up to the `await`) must not possibly
//!   read the source, under any name, nor a source the read is computed from. The effects
//!   oracle ([`CheckCx::effects`], every build, a resuming `await` not counted) answers what
//!   that code runs; it accepts only these steps (`Oracle::allow`), and anything else it stops
//!   at silences the whole computation:
//!   - the read of a binding it does not prove initialized (`Kind::Uninitialized`: it throws,
//!     or reads the binding, which runs nothing): the binding is named, with the binding it
//!     plainly aliases ([`Calls::canonical`](solid_semantic::Calls::canonical)), and a read
//!     rooted at either is silent. An ambient one (`declare`) is a global's lookup, below;
//!   - a call of a plain signal's accessor, by name or through a plain alias
//!     ([`Calls::plain`](solid_semantic::Calls::plain)): it reads that signal and no other
//!     source, named as above. A memo's, a derived or optimistic signal's, run code the
//!     module wrote;
//!   - code the module does not see: a global's lookup (`Kind::Global`: its accessor, if
//!     any), and a call, `new`, tagged template or member read whose callee, tag or object is
//!     rooted through members (never through a call's value: `f()()`, `createMemo(fn).call()`)
//!     at a global or an import; never a call of a Solid primitive given a function in a role
//!     but `runWithOwner`'s (`createMemo(fn)`, `createRoot(fn)`: Solid runs that function
//!     without handing it out, so no escape shows its reads, and the memo made may be read
//!     there: `createMemo(() => s())()` tracks `s`);
//!   - the `await` itself, of such code's value (`await fetch(url)`, `await api.get()`):
//!     resolving it reads its `then` (or a promise's `constructor`) at once, a getter of that
//!     code's; its `then` runs later, from a microtask, untracked. An `await` of a primitive
//!     literal runs nothing (the oracle's `Pure`); of anything else (a local object, an
//!     accessor's value), a getter the module wrote may run: silent.
//!
//!   When that code calls an accessor or may run code the module does not see, it may track a
//!   source, so only a plain signal's call after the `await` may still be reported: a memo's,
//!   a derived signal's, a prop's (its render site's getter) or a store member's read may be
//!   computed from the source it tracked (`const a = s(); await null; mm()` with `mm` a memo
//!   over `s` is fresh).
//!
//!   When code the module does not see may run, the plain signal must not be reachable from
//!   it: not escaped ([`CheckCx::escaped`], `Calls::escaped_sources`: neither it nor a function
//!   whose code reads it is passed, stored, returned, exported or handed to a component's
//!   props), and read by no memo such code may reach ([`CheckCx::feeds`]: a memo made in place
//!   with no binding kept, or whose binding escapes, made in a function handed out, or read by
//!   a memo or a component's props), but the computation's own function. Code the module does
//!   not see reaches a source of it only through such an escape or such a memo. `await
//!   fetch(url)` with nothing escaped is still reported.
//!
//!   The oracle walks the code before the `await` once, in evaluation order, and stops at its
//!   first step not accepted; the escaped sources are one linear pass per module, asked only
//!   for a computation whose code before the `await` runs foreign code.
//!
//! The message states only what is always true: this read, after an `await`, does not make
//! the computation run again. No fix: moving a read before the `await` changes when it, and
//! its getter, runs, which is not provably the same program but for the freshness.

use std::cell::{Cell, RefCell};

use oxc_ast::ast::{
    ArrowFunctionBody, ArrowFunctionExpression, AssignmentTarget, AwaitExpression, CallExpression,
    ChainElement, Class, Expression, FormalParameters, Function, IdentifierReference, JSXElement,
    JSXFragment, MemberExpression, SimpleAssignmentTarget, Statement, UnaryExpression,
    UnaryOperator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{SymbolFlags, SymbolId};
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashSet;
use solid_kernel::Span;
use solid_semantic::calls::{Changes, SolidPrimitive, Tracked};
use solid_semantic::effects::{Ask, Builds, Effect, Kind, Runs};

use crate::CheckCx;

/// What the code before the `await` is asked: its own evaluation, in every build; an `await`
/// that resumes (of a primitive literal) runs nothing there.
const ASK: Ask = Ask {
    builds: Builds::Every,
    suspends: false,
};

/// The after-`await` kind (see the module documentation) for the call `call`.
pub(super) fn after_await(cx: &mut CheckCx<'_, '_>, call: &CallExpression<'_>) {
    // Cheap first: an async function written in place, whose body awaits in a top-level
    // statement that has a statement after it.
    let Some(argument) = call
        .arguments
        .first()
        .and_then(|argument| argument.as_expression())
    else {
        return;
    };
    let (parameters, statements) = match argument.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) if arrow.r#async => match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => (&arrow.params, &body.statements),
            _ => return,
        },
        Expression::FunctionExpression(function) if function.r#async && !function.generator => {
            let Some(body) = &function.body else {
                return;
            };
            (&function.params, &body.statements)
        }
        _ => return,
    };
    let Some(at) = statements
        .iter()
        .position(|statement| awaited(statement).is_some())
    else {
        return;
    };
    if at + 1 == statements.len() || !plain(parameters) {
        return;
    }
    let (what, own) = {
        let Some(primitive) = cx.calls().primitive(call.node_id()) else {
            return;
        };
        if !primitive.proven {
            return;
        }
        // The computation's own function: its own reads are the question.
        let own = primitive
            .callbacks
            .iter()
            .find(|(index, _)| *index == 0)
            .map(|(_, id)| *id);
        let what = match primitive.primitive {
            SolidPrimitive::CreateMemo => "memo",
            SolidPrimitive::CreateEffect | SolidPrimitive::CreateRenderEffect
                if !primitive.spread && primitive.arity >= Some(2) =>
            {
                "effect"
            }
            _ => return,
        };
        (what, own)
    };
    // The walks below recurse on the tree: only under the depth gate.
    if cx.depth().is_err() {
        return;
    }
    // What the code before the `await` may read a source through.
    let Some(Prefix {
        named,
        subscribes,
        foreign,
    }) = prefix(cx, &statements[..=at])
    else {
        return;
    };
    // The reads after it.
    let mut reads = Reads {
        cx,
        found: Vec::new(),
    };
    for statement in &statements[at + 1..] {
        reads.visit_statement(statement);
    }
    let found = reads.found;
    let mut reports = Vec::new();
    for read in found {
        let root = cx.calls().canonical(read.root);
        // A plain signal's accessor reads that signal alone; any other read (a memo's, a
        // derived signal's, a prop's getter, a store's member) may be computed from a source
        // the code before the `await` read, which the computation then tracks.
        let plain = read.tracked == Tracked::Accessor && cx.calls().plain(root);
        if named.contains(&read.root)
            || named.contains(&root)
            || (subscribes && !plain)
            || (foreign && (cx.escaped(read.root) || cx.feeds(read.root, own)))
            || !changes(cx, &read)
        {
            continue;
        }
        let text = &cx.module.program.source_text[read.span.start as usize..read.span.end as usize];
        let quoted = if text.len() <= 80 {
            text.to_owned()
        } else {
            let mut end = 79;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            format!("{}…", &text[..end])
        };
        reports.push((
            read.span,
            format!(
                "`{quoted}` is read after an `await`: Solid tracks an async {what}'s reads only until its first `await`, so this read does not make the {what} run again when it changes. Read it before the first `await` (or wrap it in `untrack()` if a one-time value is meant)"
            ),
        ));
    }
    for (span, message) in reports {
        cx.report(span, message, Vec::new());
    }
}

/// The `await` a top-level statement of an async function's body ends with whenever it
/// completes: `await x;`, or a declaration of one declarator `… = await x`.
fn awaited<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s AwaitExpression<'a>> {
    let expression = match statement {
        Statement::ExpressionStatement(statement) => &statement.expression,
        Statement::VariableDeclaration(declaration) => match declaration.declarations.as_slice() {
            [declarator] => declarator.init.as_ref()?,
            _ => return None,
        },
        _ => return None,
    };
    match expression.without_parentheses() {
        Expression::AwaitExpression(expression) => Some(expression),
        _ => None,
    }
}

/// Whether every parameter is a plain name: no default, no pattern, no rest.
fn plain(parameters: &FormalParameters<'_>) -> bool {
    parameters.rest.is_none()
        && parameters.items.iter().all(|parameter| {
            parameter.initializer.is_none() && parameter.pattern.is_binding_identifier()
        })
}

/// What the code before the `await` may read a source through (see the module documentation).
struct Prefix {
    /// The bindings it reads that the oracle does not prove initialized, and the plain signals
    /// it calls, each with the binding it aliases.
    named: FxHashSet<SymbolId>,
    /// It may read a source: it calls a plain signal's accessor, or may run code the module
    /// does not see.
    subscribes: bool,
    /// It may run code the module does not see.
    foreign: bool,
}

/// The effects oracle's answer for `statements` (the code before the `await`, the awaiting
/// statement last), with the steps the module documentation lists accepted: `None` when it
/// stops at any other.
fn prefix(cx: &CheckCx<'_, '_>, statements: &[Statement<'_>]) -> Option<Prefix> {
    let named = RefCell::new(FxHashSet::default());
    let read = Cell::new(false);
    let foreign = Cell::new(false);
    let name = |symbol: SymbolId| {
        let mut named = named.borrow_mut();
        named.insert(symbol);
        named.insert(cx.calls().canonical(symbol));
    };
    let allow = |kind: &Kind, expression: &Expression<'_>| match kind {
        Kind::Global(_) => {
            foreign.set(true);
            true
        }
        Kind::Uninitialized => {
            let Expression::Identifier(identifier) = expression else {
                return false;
            };
            let Some(symbol) = symbol(cx, identifier) else {
                return false;
            };
            if cx
                .facts
                .scoping
                .symbol_flags(symbol)
                .contains(SymbolFlags::Ambient)
            {
                foreign.set(true);
            } else {
                name(symbol);
            }
            true
        }
        Kind::Call | Kind::New | Kind::TaggedTemplate | Kind::Getter => {
            if *kind == Kind::Call
                && let Some(accessor) = accessor(cx, expression)
            {
                name(accessor);
                read.set(true);
                true
            } else if foreign_root(cx, expression) && !computes(cx, expression) {
                foreign.set(true);
                true
            } else {
                false
            }
        }
        _ => false,
    };
    let effect = cx
        .effects()
        .allowing(ASK, &allow, |oracle| oracle.statements(statements));
    match effect {
        Effect::Pure => {}
        // The `await` itself, of code's value the module does not see.
        Effect::Runs(Runs {
            span,
            kind: Kind::Thenable,
        }) if statements
            .last()
            .and_then(awaited)
            .is_some_and(|awaited| awaited.span == span && foreign_root(cx, &awaited.argument)) =>
        {
            foreign.set(true);
        }
        Effect::Runs(_) => return None,
    }
    Some(Prefix {
        named: named.into_inner(),
        subscribes: read.get() || foreign.get(),
        foreign: foreign.get(),
    })
}

/// The binding `identifier` resolves to; `None` for a global.
fn symbol(cx: &CheckCx<'_, '_>, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
    cx.facts
        .scoping
        .get_reference(identifier.reference_id.get()?)
        .symbol_id()
}

/// The binding `call` (a call, or the optional chain holding one) calls, when its callee is a
/// plain signal's accessor by name or through a plain alias ([`Calls::plain`]
/// (solid_semantic::Calls::plain)).
fn accessor(cx: &CheckCx<'_, '_>, call: &Expression<'_>) -> Option<SymbolId> {
    let callee = match call {
        Expression::CallExpression(call) => &call.callee,
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => &call.callee,
            _ => return None,
        },
        _ => return None,
    };
    let Expression::Identifier(identifier) = callee.get_inner_expression() else {
        return None;
    };
    let symbol = symbol(cx, identifier)?;
    cx.calls()
        .plain(cx.calls().canonical(symbol))
        .then_some(symbol)
}

/// Whether `expression` (a step: a call, `new`, tagged template or member read) is rooted,
/// through members' objects, at a name that is a global or an import: what its step runs is
/// code the module does not see. Not `arguments`, which no binding declares: inside a function
/// it is that function's arguments (the computation's previous value, which the module made).
/// Not through a call, `new` or tagged template below the step itself (`f(…)()`,
/// `createMemo(fn).call()`): its value may be a source the module's code computes
/// (`createMemo(() => s())()` reads the memo it creates, and so tracks `s`).
fn foreign_root(cx: &CheckCx<'_, '_>, mut expression: &Expression<'_>) -> bool {
    let mut top = true;
    loop {
        expression = expression.get_inner_expression();
        if !top
            && matches!(
                expression,
                Expression::CallExpression(_)
                    | Expression::NewExpression(_)
                    | Expression::TaggedTemplateExpression(_)
                    | Expression::ChainExpression(_)
            )
        {
            return false;
        }
        top = false;
        expression = match expression {
            Expression::Identifier(identifier) => {
                return match symbol(cx, identifier) {
                    None => identifier.name != "arguments",
                    Some(symbol) => cx
                        .facts
                        .scoping
                        .symbol_flags(symbol)
                        .contains(SymbolFlags::Import),
                };
            }
            Expression::CallExpression(call) => &call.callee,
            Expression::NewExpression(new) => &new.callee,
            Expression::TaggedTemplateExpression(tagged) => &tagged.tag,
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => &call.callee,
                element => match element.as_member_expression() {
                    Some(member) => member.object(),
                    None => return false,
                },
            },
            expression => match expression.as_member_expression() {
                Some(member) => member.object(),
                None => return false,
            },
        };
    }
}

/// Whether the step `expression` is a call of a Solid primitive given a function literal in a
/// role ([`SolidPrimitive::role`](solid_semantic::SolidPrimitive::role)) other than
/// `runWithOwner`'s (run at once, untracked): a memo's or an effect's function, or a root's,
/// which Solid runs without handing it out (so no escape shows its reads). A memo it creates
/// may be read by whoever its value reaches (`api.use(createMemo(() => s()))`).
fn computes(cx: &CheckCx<'_, '_>, expression: &Expression<'_>) -> bool {
    let call = match expression {
        Expression::CallExpression(call) => call,
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => call,
            _ => return false,
        },
        _ => return false,
    };
    cx.calls()
        .primitive(call.node_id())
        .is_some_and(|primitive| {
            primitive.callbacks.iter().any(|&(index, _)| {
                primitive.primitive.role(index) != Some(solid_semantic::Role::WithOwner)
            })
        })
}

/// A source's read after the `await`, and what proves it changes.
struct Read {
    span: Span,
    /// The binding the read is rooted at: the accessor, the store, the props parameter.
    root: SymbolId,
    tracked: Tracked,
    /// A props member's key, when static (`props.a`, `props["a"]`).
    key: Option<oxc_str::CompactStr>,
}

/// Whether the module shows the read's source can change (see the module documentation).
fn changes(cx: &CheckCx<'_, '_>, read: &Read) -> bool {
    match read.tracked {
        // Not a prop constant at every render site (`CheckCx::parameter_member_constant`:
        // every render site a tag of this module passing a constant or a value the compiler
        // writes plain, the props never written nor handed on), asked last.
        Tracked::Props => !read
            .key
            .as_deref()
            .is_some_and(|key| cx.parameter_member_constant(read.root, key)),
        Tracked::Store => cx.stores().read_changes(read.span.start),
        // The read is of the source itself: a write not shown silences it, as a proof it never
        // changes does (neither grants anything else).
        Tracked::Accessor => matches!(cx.calls().changes(read.root), Changes::Shown(_)),
        Tracked::Memo => {
            matches!(cx.calls().changes(read.root), Changes::Shown(_))
                || cx
                    .timing()
                    .is_some_and(|timing| timing.changes(cx.settled(), read.root))
        }
    }
}

/// The source reads in the own code of the statements after the `await`.
struct Reads<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    found: Vec<Read>,
}

impl Reads<'_, '_, '_> {
    /// What `expression` (an identifier) is, when it is a tracked source.
    fn tracked(&self, expression: &Expression<'_>) -> Option<(SymbolId, Tracked)> {
        let Expression::Identifier(identifier) = expression else {
            return None;
        };
        let symbol = self
            .cx
            .facts
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()?;
        Some((symbol, self.cx.calls().tracked(symbol)?))
    }
}

impl<'a> Visit<'a> for Reads<'_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    // Not the function's own code: they run when something else decides.
    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}

    // The compiler reads JSX expressions in their own computations.
    fn visit_jsx_element(&mut self, _: &JSXElement<'a>) {}

    fn visit_jsx_fragment(&mut self, _: &JSXFragment<'a>) {}

    // Written, not read.
    fn visit_assignment_target(&mut self, _: &AssignmentTarget<'a>) {}

    fn visit_simple_assignment_target(&mut self, _: &SimpleAssignmentTarget<'a>) {}

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator != UnaryOperator::Delete {
            walk::walk_unary_expression(self, unary);
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let callee = call.callee.without_parentheses();
        if let Some((root, tracked @ (Tracked::Accessor | Tracked::Memo))) = self.tracked(callee) {
            self.found.push(Read {
                span: call.span,
                root,
                tracked,
                key: None,
            });
        }
        // A member called (`props.onPick()`) is a handler's call, not a value read: its
        // object's reads below it still count.
        if let Some(member) = callee.as_member_expression() {
            self.visit_expression(member.object());
            if let MemberExpression::ComputedMemberExpression(computed) = member {
                self.visit_expression(&computed.expression);
            }
        } else {
            self.visit_expression(&call.callee);
        }
        for argument in &call.arguments {
            self.visit_argument(argument);
        }
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
        if let Some((root, tracked @ (Tracked::Store | Tracked::Props))) =
            self.tracked(member.object())
            && !matches!(member, MemberExpression::PrivateFieldExpression(_))
        {
            let key = match member {
                MemberExpression::StaticMemberExpression(member) => {
                    Some(member.property.name.as_str().into())
                }
                MemberExpression::ComputedMemberExpression(member) => {
                    match member.expression.without_parentheses() {
                        Expression::StringLiteral(key) => key.value.as_str().map(Into::into),
                        _ => None,
                    }
                }
                MemberExpression::PrivateFieldExpression(_) => None,
            };
            self.found.push(Read {
                span: member.span(),
                root,
                tracked,
                key: (tracked == Tracked::Props).then_some(key).flatten(),
            });
        }
        walk::walk_member_expression(self, member);
    }
}
