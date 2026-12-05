//! The effects oracle (research C5): what code can run, and whether evaluation can stop,
//! between two points. One model of "evaluating this runs no user code and completes
//! normally", in place of a private prefix walk per rule.
//!
//! **Question.** Evaluate a function body from its first statement, a range of statements, or
//! an expression, in one build (or in every build). Which evaluation is the first one that may
//! run code the module does not show in that place (a call, a getter, a conversion, an
//! iterator, a thenable's `then`, ...), throw, never settle, or leave the range?
//!
//! **Answer.** [`Effect::Pure`]: every evaluation in it runs no user code and completes
//! normally, so the end is reached whenever the start is, with nothing run in between;
//! [`Effect::Runs`] otherwise, with the first such evaluation ([`Runs::span`]) and its
//! [`Kind`]. Everything evaluated before that step (the parts of its node the walk followed
//! first included: `o` and `v` in `o.k = v`) is pure in the same sense. The answer is a
//! function of the range, the build and the [`Oracle`]'s settings: it never depends on what
//! was asked before.
//!
//! # The confident core
//!
//! Evaluation order follows ECMA-262. A piece of code is pure here only when it is one of
//! these, with every part it evaluates pure in turn (each run in Node, in a realm whose
//! built-ins, prototypes and global object record every access: `crates/solid_equiv/tests/
//! effects.rs`, with `runner/effects.cjs`):
//!
//! - **Statements**: an empty statement; an erased TypeScript declaration (a type alias, an
//!   interface, anything `declare`d); a function declaration (hoisted: nothing runs where it is
//!   written); an expression statement; a block; a `var`, `let` or `const` declaration whose
//!   declarators bind a plain identifier (a pattern reads properties or iterates); an `if`
//!   whose test is pure and each branch either proven never to run in the build (the mode
//!   facts, [`crate::modes`]: a test they fold) or run (`Run::Runs`) and pure.
//! - **Expressions**: a primitive literal or a regular expression literal; a function or arrow
//!   expression (created, not run); a template literal whose substitutions are primitive
//!   literals (each is converted to a string as it is reached); `typeof` of a binding;
//!   `void` and `!` of a pure operand; `===` and `!==` of pure operands (no conversion); `&&`,
//!   `||`, `??` and `?:` (`ToBoolean` runs no code), whose conditional part is either never
//!   run in the build or runs and is pure, as an `if`'s branch; a sequence; an array literal
//!   without spread (its elements are defined, not set: no setter of `Array.prototype` runs);
//!   an object literal without spread whose computed keys are primitive literals (methods,
//!   getters and setters are only defined, `__proto__: v` sets the prototype without running
//!   the `__proto__` accessor or a proxy's trap); `await` of a primitive literal (it resumes,
//!   but see [`Oracle::suspends`]); a parenthesized or TypeScript wrapper (`as`, `satisfies`,
//!   `!`, `<T>`, instantiation), which does not run.
//! - **Identifiers**: a read of a binding initialized wherever the range runs: a `var`, a
//!   parameter, a catch binding, a function (declared or a function expression's own name);
//!   a `let` or `const` whose plain declarator this walk ran earlier in the range; a binding
//!   the caller vouches for ([`Oracle::ready`]); `undefined`, `NaN` and `Infinity` with no
//!   binding (non-writable, non-configurable own data properties of the global object).
//!
//! Everything else is not pure, and is the answer's first span. Within it, the parts evaluated
//! before the step that runs code are still followed in order (a member read's object, a
//! call's callee and arguments, an assignment's target object and its value), so the first
//! such evaluation is found wherever it sits: `document.title` stops at `document`, `f(x.y)`
//! at `x.y` when `f` is a binding read. Anything this list does not name stops the walk
//! ([`Kind::Unlisted`]): a miss loses an answer, never grants one.
//!
//! What runs user code, by kind: a call ([`Kind::Call`]), `new`, a tagged template, a member
//! read (a getter, a proxy's `get`, a `null` object), an assignment (a setter, a `const`, a
//! binding not yet initialized), an update, `delete` (a proxy's `deleteProperty`), any other
//! operator (a conversion runs `valueOf`, `toString` or `Symbol.toPrimitive`; `instanceof`
//! runs `Symbol.hasInstance`; `in` converts its key and runs a proxy's `has`), a template
//! substitution that is not a primitive literal, an array pattern or a spread (an iterator),
//! an object pattern (getters), `await` of anything but a primitive literal (a thenable's
//! `then`; a rejection throws; it may never settle), `yield`, a class (its keys, `extends`
//! and static parts run), JSX (the renderer decides when it runs: a component, a member tag
//! called as a method, an event handler or a handler object, a `ref`), `import()`.
//!
//! # What the module itself can change
//!
//! - **A classic script** (a file with no `import` and no `export`, [`crate::script`]): its
//!   top-level `var`s are properties of the global object, where an accessor defined before
//!   the script ran stays in place (`var name` in a browser is `window.name`). A read of one is
//!   a [`Kind::Getter`], a top-level `var` initializer a [`Kind::Setter`]; a read of a
//!   top-level function too (a Node `vm` context's global forwards to its sandbox, whose
//!   accessor its declaration does not replace in V8). A function declared
//!   in a block of a script's sloppy code (or as an `if` branch, B.3.3) outside every function
//!   is copied to the global object's property of its name when the declaration is evaluated
//!   (Annex B.3.2): a [`Kind::Setter`] where it is written, and a read of its name outside
//!   that block a [`Kind::Getter`] ([`Context::annex`]). Inside a function the copy goes to
//!   the function's own declarative variable, where nothing runs, unless a lexical binding of
//!   the name between the block and the function makes it skipped (B.3.2.1): a read outside
//!   the block then resolves past the function, to the global. Such a read is
//!   [`Kind::Uninitialized`] wherever the copy may be skipped ([`Context::nested`]).
//! - **`with`** (sloppy code only): a name inside its body may resolve to a property of its
//!   object, through a getter or a proxy's `has` and `get`. In a module with a `with` anywhere
//!   every identifier read, every `var` initializer and every assignment to a name is a
//!   [`Kind::ProxyTrap`] (a `var` hoisted out of a `with` body still assigns through it).
//! - **Parameters not yet bound**: while a parameter list with a default, a pattern or a rest
//!   (or a catch clause's pattern) is evaluated, a parameter later in it is uninitialized, and
//!   so is it to a function created there and called before the list ends. A reference inside
//!   such a list to one of its own scope's bindings is a [`Kind::Uninitialized`].
//! - **The built-ins** (`Array.prototype.map`, `globalThis.*`, `Object.entries`) can be
//!   replaced: a member read or a global lookup is never pure, whatever it names.
//!
//! # Cost
//!
//! One walk of the asked range, in evaluation order, that stops at the first evaluation not
//! pure: each node visited at most once, one hash-set lookup per identifier. It descends only
//! along evaluated expressions and statements, never past [`crate::modes::MAX_DEPTH`] levels
//! (deeper is [`Kind::Unlisted`]), so it does not recurse without bound. [`Context::of`],
//! once per module (lazily, on the first question), walks the whole program once (the
//! parameter lists, the block functions of a script) and reads every scope's flags.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_str::CompactStr;
use oxc_syntax::{
    operator::{AssignmentOperator, BinaryOperator, LogicalOperator, UnaryOperator},
    scope::{ScopeFlags, ScopeId},
    symbol::{SymbolFlags, SymbolId},
};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::modes::{MAX_DEPTH, Run};

/// What evaluating a range does (module documentation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Every evaluation in the range runs no user code and completes normally.
    Pure,
    /// The first evaluation that may run user code, throw, never settle or leave the range.
    Runs(Runs),
}

impl Effect {
    /// Whether the range runs no user code and completes normally.
    pub fn is_pure(&self) -> bool {
        matches!(self, Effect::Pure)
    }
}

/// The first evaluation of a range that is not pure ([`Effect::Runs`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runs {
    /// Where it is: the node whose own step may run code (a call, a member read, an operator),
    /// or the statement the walk does not follow.
    pub span: Span,
    pub kind: Kind,
}

/// What a [`Runs`] step may do (module documentation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A call: its callee runs.
    Call,
    /// `new`: the constructor runs.
    New,
    /// A tagged template: its tag runs.
    TaggedTemplate,
    /// A member read (a getter, a proxy's `get`, a `null` or `undefined` object throws); a
    /// read of a classic script's top-level `var` (the global object's property); `typeof` of
    /// a name no binding declares (the global object's accessor).
    Getter,
    /// An assignment to a member (a setter, a proxy's `set`, a frozen object throws); a
    /// classic script's top-level `var` initializer.
    Setter,
    /// A conversion: `valueOf`, `toString` or `Symbol.toPrimitive` of an operand of an
    /// arithmetic, comparison, `in` or update operator, or of a template substitution.
    Conversion,
    /// An iterator: an array pattern, a spread.
    Iterator,
    /// `await` of something not proven primitive: a thenable's `then` runs, a rejection
    /// throws, it may never settle.
    Thenable,
    /// A suspension that resumes by itself (`await` of a primitive literal), counted only when
    /// [`Oracle::suspends`] asks: other jobs run while it waits; `yield` always (the caller
    /// decides when, and whether, it resumes).
    Suspends,
    /// A direct call of `eval`: the code it runs is not in the module.
    Eval,
    /// A `with` statement.
    With,
    /// An identifier read in a module with a `with`: the object's getter, a proxy's `has` or
    /// `get`.
    ProxyTrap,
    /// `delete`: a proxy's `deleteProperty`, a non-configurable property throws.
    Delete,
    /// The read of a name no binding declares, `name`: a lookup on the global object, which
    /// throws a `ReferenceError` where the global is missing, or runs its accessor.
    Global(CompactStr),
    /// The read of a binding not proven initialized where the range runs (a `let`, `const`,
    /// class or import read before this walk ran its declaration: it may throw), or of an
    /// ambient one (`declare`: no runtime value).
    Uninitialized,
    /// An assignment to a binding: a `const` or a binding not yet initialized throws, a name no
    /// binding declares sets the global object's property (a setter).
    Write,
    /// `return` or `throw`: evaluation leaves the range.
    Leaves,
    /// A statement whose control the walk does not follow: a loop, `try`, `switch` (past its
    /// first test), a label, `break`, `continue`.
    Control,
    /// A class: its computed keys, `extends`, static fields and blocks run. Like
    /// [`Kind::Jsx`], [`Kind::Control`], [`Kind::With`] and [`Kind::Unlisted`], it names a
    /// construct the walk does not follow, at its start: one of its parts may be what runs
    /// first. Every other kind names the step itself, after its parts were found pure.
    Class,
    /// JSX: the renderer decides when and how its parts run (a component call, a member tag
    /// called as a method on the server, an event handler or handler object, a `ref`).
    Jsx,
    /// `import()`: its specifier is converted, and the module it loads runs.
    Import,
    /// Anything the confident core does not list, or a range deeper than the walk follows:
    /// the safe default.
    Unlisted,
}

/// The builds a range is asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Builds {
    Client,
    Server,
    /// Every build: a branch is followed only where every build runs it, skipped only where
    /// none does.
    Every,
}

/// What a range is asked about: the builds, and whether a suspension counts
/// ([`Oracle::suspends`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ask {
    pub builds: Builds,
    pub suspends: bool,
}

/// What the module lets the oracle assume, read once per module ([`Context::of`]).
#[derive(Clone, Debug, Default)]
pub struct Context {
    /// The file may be a classic script ([`crate::script::is_script`]).
    pub script: bool,
    /// The module has a `with` statement.
    pub with: bool,
    /// The parameter lists that are not simple (a default, a pattern), and a `catch` clause's
    /// pattern, by the scope their bindings belong to: while one is evaluated, the bindings of
    /// that scope (its parameters, and the body's names a reference there may resolve to) are
    /// not all initialized.
    pub parameters: FxHashMap<ScopeId, Span>,
    /// In a classic script, the functions declared in a block (or as an `if` branch, B.3.3)
    /// outside every function, by symbol, with the span of the block that holds their lexical
    /// binding: evaluating one copies it to the global object's property of its name (Annex
    /// B.3.2.2), and a read of its name outside that block is a read of that property, which
    /// an accessor defined before the script ran answers (or a `ReferenceError` where the
    /// global object could not take it). oxc resolves such a read to the function's symbol.
    pub annex: FxHashMap<SymbolId, Span>,
    /// In a classic script, the functions declared in a block (or as an `if` branch) inside a
    /// function, by symbol, with the span of that block. Annex B copies one to the function's
    /// variable, unless a lexical binding of its name in between (a `let`, `const`, `class`, a
    /// destructured `catch` parameter, a `for (let ...)` head, another `case`'s `let`) skips
    /// the copy; oxc resolves a read outside the block to the function's symbol either way. A
    /// read outside the block is not judged: [`Kind::Uninitialized`] (no binding, or the
    /// global's).
    pub nested: FxHashMap<SymbolId, Span>,
    /// Nothing is known (a module past the depth gate, which the walk behind [`Context::of`]
    /// must not enter): every answer is [`Kind::Unlisted`].
    pub opaque: bool,
}

impl Context {
    /// The module's context: whether it may be a classic script, whether it has a `with`, and
    /// where its parameter lists are. One walk of the program: callers keep it under the depth
    /// gate ([`crate::depth`]), and use [`Context::opaque`] past it.
    pub fn of(program: &Program<'_>, scoping: &Scoping) -> Self {
        let script = crate::script::is_script(program);
        let mut scan = Scan {
            parameters: FxHashMap::default(),
            annex: FxHashMap::default(),
            nested: FxHashMap::default(),
            script,
            block: None,
            functions: 0,
        };
        scan.visit_program(program);
        Self {
            script,
            with: scoping.scope_descendants_from_root().any(|scope| {
                solid_kernel::work::tick();
                scoping.scope_flags(scope).contains(ScopeFlags::With)
            }),
            parameters: scan.parameters,
            annex: scan.annex,
            nested: scan.nested,
            opaque: false,
        }
    }

    /// The context of a module the oracle must not walk: every answer is [`Kind::Unlisted`].
    pub fn opaque() -> Self {
        Self {
            opaque: true,
            ..Self::default()
        }
    }
}

/// The walk behind [`Context::parameters`], [`Context::annex`] and [`Context::nested`].
struct Scan {
    parameters: FxHashMap<ScopeId, Span>,
    annex: FxHashMap<SymbolId, Span>,
    nested: FxHashMap<SymbolId, Span>,
    script: bool,
    /// The block whose statement list the walk is in, `None` directly in the program or a
    /// function body (where a function declaration is hoisted, not copied).
    block: Option<Span>,
    /// The functions (and static blocks) the walk is in: an Annex B copy inside one goes to
    /// its declarative variable, where nothing runs.
    functions: u32,
}

impl Scan {
    /// Walks `inner` in `block` (`None`: a new variable scope, one function deeper).
    fn within(&mut self, block: Option<Span>, inner: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.block, block);
        let deeper = u32::from(block.is_none());
        self.functions += deeper;
        inner(self);
        self.functions -= deeper;
        self.block = outer;
    }

    /// A statement that is an `if` branch: a function declaration there is evaluated as if it
    /// were alone in a block (B.3.3).
    fn branch(&mut self, statement: &Statement<'_>) {
        if matches!(statement, Statement::FunctionDeclaration(_)) {
            let outer = self.block.replace(statement.span());
            self.visit_statement(statement);
            self.block = outer;
        } else {
            self.visit_statement(statement);
        }
    }
}

impl Scan {
    fn list(&mut self, scope: Option<ScopeId>, parameters: &FormalParameters<'_>) {
        if let Some(scope) = scope
            && (parameters.rest.is_some()
                || parameters.items.iter().any(|parameter| {
                    parameter.initializer.is_some() || !parameter.pattern.is_binding_identifier()
                }))
        {
            self.parameters.insert(scope, parameters.span);
        }
    }
}

impl<'a> Visit<'a> for Scan {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if self.script
            && function.is_declaration()
            && let (Some(block), Some(symbol)) = (
                self.block,
                function.id.as_ref().and_then(|id| id.symbol_id.get()),
            )
        {
            if self.functions == 0 {
                self.annex.insert(symbol, block);
            } else {
                self.nested.insert(symbol, block);
            }
        }
        self.list(function.scope_id.get(), &function.params);
        self.within(None, |scan| walk::walk_function(scan, function, flags));
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.list(arrow.scope_id.get(), &arrow.params);
        self.within(None, |scan| {
            walk::walk_arrow_function_expression(scan, arrow)
        });
    }

    fn visit_static_block(&mut self, block: &StaticBlock<'a>) {
        self.within(None, |scan| walk::walk_static_block(scan, block));
    }

    fn visit_block_statement(&mut self, block: &BlockStatement<'a>) {
        self.within(Some(block.span), |scan| {
            walk::walk_block_statement(scan, block)
        });
    }

    // The case block holds the lexical bindings; the discriminant is outside it.
    fn visit_switch_statement(&mut self, statement: &SwitchStatement<'a>) {
        self.visit_expression(&statement.discriminant);
        let Some(first) = statement.cases.first() else {
            return;
        };
        self.within(
            Some(Span::new(first.span.start, statement.span.end)),
            |scan| {
                for case in &statement.cases {
                    scan.visit_switch_case(case);
                }
            },
        );
    }

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.visit_expression(&statement.test);
        self.branch(&statement.consequent);
        if let Some(alternate) = &statement.alternate {
            self.branch(alternate);
        }
    }

    fn visit_catch_clause(&mut self, clause: &CatchClause<'a>) {
        if let (Some(scope), Some(parameter)) = (clause.scope_id.get(), &clause.param)
            && !matches!(parameter.pattern, BindingPattern::BindingIdentifier(_))
        {
            self.parameters.insert(scope, parameter.span);
        }
        walk::walk_catch_clause(self, clause);
    }
}

/// The steps a caller accepts ([`Oracle::allow`]): the step's kind and its expression.
pub type Allow<'c> = dyn Fn(&Kind, &Expression<'_>) -> bool + 'c;

/// The effects oracle over one module (module documentation).
pub struct Oracle<'s> {
    pub scoping: &'s Scoping,
    pub context: &'s Context,
    /// The mode facts in the asked build ([`crate::modes::Reach`]), asked for the node at a
    /// span when a branch needs them: one never run is skipped, one that runs is followed, any
    /// other is [`Kind::Control`].
    pub reach: &'s dyn Fn(Span) -> Run,
    /// The bindings the caller proves initialized wherever the range runs (an import of a
    /// module that cannot be in a cycle with this one).
    pub ready: &'s dyn Fn(SymbolId) -> bool,
    /// Whether an `await` of a primitive literal counts ([`Kind::Suspends`]): it completes
    /// and runs no code of its own, but other jobs run while it waits. Off for a question
    /// about this evaluation alone (does the body reach this read?), on for one about what can
    /// happen in between (can a value change?).
    pub suspends: bool,
    /// The steps the caller accepts, and the walk goes on past: a call, `new` or tagged
    /// template ([`Kind::Call`], [`Kind::New`], [`Kind::TaggedTemplate`], with the whole
    /// expression, or the optional chain holding it), a member read ([`Kind::Getter`]) or its
    /// key's conversion ([`Kind::Conversion`], with the member expression, or the optional
    /// chain holding it). Asked only once every part the step evaluates first (its object,
    /// key, callee, arguments) is pure: accepting a step accepts that step alone. An identifier
    /// read as an expression that is a global's lookup ([`Kind::Global`]) or a binding not
    /// proven initialized ([`Kind::Uninitialized`]) is asked too, with the identifier (a
    /// `typeof` operand, an update's or an assignment's target never is). After an accepted
    /// step of an optional chain, what follows in the chain runs only where it did not
    /// short-circuit. What the caller accepts is its own claim: the answer is then "the first
    /// step not accepted". `None` accepts nothing.
    pub allow: Option<&'s Allow<'s>>,
}

/// A step that may stop the walk: `Err` holds the first evaluation not pure.
type Step = Result<(), Runs>;

fn stop(span: Span, kind: Kind) -> Step {
    Err(Runs { span, kind })
}

impl<'s> Oracle<'s> {
    /// Evaluating `body` from its first statement (its directives run nothing).
    pub fn body(&self, body: &FunctionBody<'_>) -> Effect {
        self.answer(body.span, |walk| walk.statements(&body.statements))
    }

    /// Evaluating `statements` in order, from the first.
    pub fn statements(&self, statements: &[Statement<'_>]) -> Effect {
        let span = match (statements.first(), statements.last()) {
            (Some(first), Some(last)) => Span::new(first.span().start, last.span().end),
            _ => Span::default(),
        };
        self.answer(span, |walk| walk.statements(statements))
    }

    /// Evaluating `expression`.
    pub fn expression(&self, expression: &Expression<'_>) -> Effect {
        self.answer(expression.span(), |walk| walk.expression(expression))
    }

    fn answer(&self, span: Span, run: impl FnOnce(&mut Walk<'_, 's>) -> Step) -> Effect {
        if self.context.opaque {
            return Effect::Runs(Runs {
                span,
                kind: Kind::Unlisted,
            });
        }
        let mut walk = Walk {
            oracle: self,
            initialized: FxHashSet::default(),
            depth: 0,
        };
        match run(&mut walk) {
            Ok(()) => Effect::Pure,
            Err(runs) => Effect::Runs(runs),
        }
    }
}

struct Walk<'o, 's> {
    oracle: &'o Oracle<'s>,
    /// The `let` and `const` bindings whose declarators ran.
    initialized: FxHashSet<SymbolId>,
    depth: usize,
}

impl Walk<'_, '_> {
    /// Runs `step` one level deeper, [`Kind::Unlisted`] past the depth bound.
    fn nested(&mut self, span: Span, step: impl FnOnce(&mut Self) -> Step) -> Step {
        solid_kernel::work::tick();
        if self.depth >= MAX_DEPTH {
            return stop(span, Kind::Unlisted);
        }
        self.depth += 1;
        let result = step(self);
        self.depth -= 1;
        result
    }

    /// Stops at `span` with `kind` unless the caller accepts the step `expression` is.
    fn unless_allowed(&self, kind: Kind, expression: &Expression<'_>) -> Step {
        match self.oracle.allow {
            Some(allow) if allow(&kind, expression) => Ok(()),
            _ => stop(expression.span(), kind),
        }
    }

    /// Whether `step` completes with nothing not pure, for a part that runs only on some
    /// condition the walk does not decide: its first step is not reported as certain.
    fn pure(&mut self, step: impl FnOnce(&mut Self) -> Step) -> bool {
        step(self).is_ok()
    }

    fn statements(&mut self, statements: &[Statement<'_>]) -> Step {
        for statement in statements {
            self.statement(statement)?;
        }
        Ok(())
    }

    /// A part run only on some condition: skipped where the build never runs it, followed
    /// where it always does, [`Kind::Control`] otherwise.
    fn branch(&mut self, span: Span, step: impl FnOnce(&mut Self) -> Step) -> Step {
        match (self.oracle.reach)(span) {
            Run::Never => Ok(()),
            Run::Runs => step(self),
            Run::Unknown(_) => stop(span, Kind::Control),
        }
    }

    fn statement(&mut self, statement: &Statement<'_>) -> Step {
        let span = statement.span();
        self.nested(span, |walk| match statement {
            Statement::EmptyStatement(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_) => Ok(()),
            // Hoisted: nothing runs where it is written. In a block of a classic script's
            // sloppy code, reaching it copies the function to the variable of the same name
            // (Annex B.3.2), which outside every function is the global object's property: a
            // setter ([`Context::annex`]). Inside a function the variable is declarative.
            Statement::FunctionDeclaration(function) => {
                if function
                    .id
                    .as_ref()
                    .and_then(|id| id.symbol_id.get())
                    .is_some_and(|symbol| walk.oracle.context.annex.contains_key(&symbol))
                {
                    stop(span, Kind::Setter)
                } else {
                    Ok(())
                }
            }
            Statement::ClassDeclaration(class) if class.declare => Ok(()),
            Statement::TSEnumDeclaration(declaration) if declaration.declare => Ok(()),
            Statement::ExpressionStatement(statement) => walk.expression(&statement.expression),
            Statement::BlockStatement(block) => walk.statements(&block.body),
            Statement::VariableDeclaration(declaration) => walk.declaration(declaration),
            Statement::IfStatement(statement) => {
                walk.expression(&statement.test)?;
                walk.branch(statement.consequent.span(), |walk| {
                    walk.statement(&statement.consequent)
                })?;
                if let Some(alternate) = &statement.alternate {
                    walk.branch(alternate.span(), |walk| walk.statement(alternate))?;
                }
                Ok(())
            }
            Statement::ReturnStatement(statement) => {
                if let Some(argument) = &statement.argument {
                    walk.expression(argument)?;
                }
                stop(span, Kind::Leaves)
            }
            Statement::ThrowStatement(statement) => {
                walk.expression(&statement.argument)?;
                stop(span, Kind::Leaves)
            }
            // The discriminant, then the case tests in order until one matches: the first test
            // always runs.
            Statement::SwitchStatement(statement) => {
                walk.expression(&statement.discriminant)?;
                if let Some(test) = statement.cases.iter().find_map(|case| case.test.as_ref()) {
                    walk.expression(test)?;
                }
                stop(span, Kind::Control)
            }
            Statement::WithStatement(_) => stop(span, Kind::With),
            Statement::ClassDeclaration(_) => stop(span, Kind::Class),
            Statement::ForStatement(_)
            | Statement::ForInStatement(_)
            | Statement::ForOfStatement(_)
            | Statement::WhileStatement(_)
            | Statement::DoWhileStatement(_)
            | Statement::TryStatement(_)
            | Statement::LabeledStatement(_)
            | Statement::BreakStatement(_)
            | Statement::ContinueStatement(_) => stop(span, Kind::Control),
            _ => stop(span, Kind::Unlisted),
        })
    }

    fn declaration(&mut self, declaration: &VariableDeclaration<'_>) -> Step {
        if declaration.declare {
            return Ok(());
        }
        if !matches!(
            declaration.kind,
            VariableDeclarationKind::Var
                | VariableDeclarationKind::Let
                | VariableDeclarationKind::Const
        ) {
            // `using`: its dispose method runs when the block ends.
            return stop(declaration.span, Kind::Unlisted);
        }
        for declarator in &declaration.declarations {
            // A `var` initializer resolves its name first, through a `with` object's `has`,
            // and assigns through its setter.
            if declarator.init.is_some()
                && declaration.kind == VariableDeclarationKind::Var
                && self.oracle.context.with
            {
                return stop(declarator.span, Kind::ProxyTrap);
            }
            if let Some(init) = &declarator.init {
                self.expression(init)?;
            }
            let binding = match &declarator.id {
                BindingPattern::BindingIdentifier(binding) => binding,
                BindingPattern::ArrayPattern(_) => return stop(declarator.span, Kind::Iterator),
                BindingPattern::ObjectPattern(_) => return stop(declarator.span, Kind::Getter),
                BindingPattern::AssignmentPattern(_) => {
                    return stop(declarator.span, Kind::Unlisted);
                }
            };
            if let Some(symbol) = binding.symbol_id.get() {
                // A classic script's top-level `var` is the global object's property: its
                // initializer sets it, through an accessor defined before the script ran.
                if declarator.init.is_some() && self.global_var(symbol) {
                    return stop(declarator.span, Kind::Setter);
                }
                self.initialized.insert(symbol);
            }
        }
        Ok(())
    }

    /// Whether `symbol` is a classic script's top-level `var` or function: a property of the
    /// global object. A function's is an own data property once the script is instantiated
    /// (CreateGlobalFunctionBinding), except where the global object forwards to another
    /// object (a Node `vm` context's sandbox, V8): declaring it runs that object's setter and
    /// leaves its accessor in place, and a read runs the getter.
    fn global_var(&self, symbol: SymbolId) -> bool {
        let scoping = self.oracle.scoping;
        self.oracle.context.script
            && scoping
                .symbol_flags(symbol)
                .intersects(SymbolFlags::FunctionScopedVariable | SymbolFlags::Function)
            && scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
    }

    /// Whether reading `identifier` is pure, or the step it is.
    fn identifier(&self, identifier: &IdentifierReference<'_>) -> Step {
        let span = identifier.span;
        if self.oracle.context.with {
            return stop(span, Kind::ProxyTrap);
        }
        let scoping = self.oracle.scoping;
        let Some(reference) = identifier.reference_id.get() else {
            return stop(span, Kind::Unlisted);
        };
        let Some(symbol) = scoping.get_reference(reference).symbol_id() else {
            return match identifier.name.as_str() {
                "undefined" | "NaN" | "Infinity" => Ok(()),
                name => stop(span, Kind::Global(CompactStr::from(name))),
            };
        };
        let flags = scoping.symbol_flags(symbol);
        if flags.contains(SymbolFlags::Ambient) {
            return stop(span, Kind::Uninitialized);
        }
        // Read inside the parameter list of the function its binding belongs to (directly, or
        // in a function created there): that list may still be being evaluated.
        if self
            .oracle
            .context
            .parameters
            .get(&scoping.symbol_scope_id(symbol))
            .is_some_and(|list| list.start <= span.start && span.end <= list.end)
        {
            return stop(span, Kind::Uninitialized);
        }
        // A classic script's block function (oxc places its symbol in the variable scope):
        // read outside its block, the global's property (outside every function) or a binding
        // Annex B may not have made (inside one); inside, the block's own binding.
        let outside = |block: &Span| !(block.start <= span.start && span.end <= block.end);
        if let Some(block) = self.oracle.context.annex.get(&symbol) {
            if outside(block) {
                return stop(span, Kind::Getter);
            }
        } else if let Some(block) = self.oracle.context.nested.get(&symbol) {
            if outside(block) {
                return stop(span, Kind::Uninitialized);
            }
        } else if self.global_var(symbol) {
            return stop(span, Kind::Getter);
        }
        if self.initialized.contains(&symbol)
            || (self.oracle.ready)(symbol)
            || (flags.intersects(
                SymbolFlags::FunctionScopedVariable
                    | SymbolFlags::Function
                    | SymbolFlags::FunctionExpression
                    | SymbolFlags::CatchVariable,
            ) && !flags.intersects(
                SymbolFlags::BlockScopedVariable
                    | SymbolFlags::Class
                    | SymbolFlags::Import
                    | SymbolFlags::Enum,
            ))
        {
            Ok(())
        } else {
            stop(span, Kind::Uninitialized)
        }
    }

    fn expression(&mut self, expression: &Expression<'_>) -> Step {
        self.nested(expression.span(), |walk| walk.expression_here(expression))
    }

    fn expression_here(&mut self, expression: &Expression<'_>) -> Step {
        let span = expression.span();
        match expression {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::FunctionExpression(_)
            | Expression::ArrowFunctionExpression(_) => Ok(()),
            Expression::TemplateLiteral(template) => {
                for substitution in &template.expressions {
                    self.expression(substitution)?;
                    // Converted to a string as it is reached.
                    if !primitive(substitution) {
                        return stop(substitution.span(), Kind::Conversion);
                    }
                }
                Ok(())
            }
            // A read the walk does not prove pure: a global's lookup, a binding not proven
            // initialized. The caller may accept it (`Oracle::allow`); any other kind stops.
            Expression::Identifier(identifier) => match self.identifier(identifier) {
                Err(Runs {
                    kind: kind @ (Kind::Global(_) | Kind::Uninitialized),
                    ..
                }) => self.unless_allowed(kind, expression),
                step => step,
            },
            Expression::ParenthesizedExpression(inner) => self.expression(&inner.expression),
            Expression::TSAsExpression(inner) => self.expression(&inner.expression),
            Expression::TSSatisfiesExpression(inner) => self.expression(&inner.expression),
            Expression::TSNonNullExpression(inner) => self.expression(&inner.expression),
            Expression::TSTypeAssertion(inner) => self.expression(&inner.expression),
            Expression::TSInstantiationExpression(inner) => self.expression(&inner.expression),
            Expression::SequenceExpression(sequence) => {
                for expression in &sequence.expressions {
                    self.expression(expression)?;
                }
                Ok(())
            }
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    match element {
                        // The argument, then its iterator.
                        ArrayExpressionElement::SpreadElement(spread) => {
                            self.expression(&spread.argument)?;
                            return stop(spread.span, Kind::Iterator);
                        }
                        ArrayExpressionElement::Elision(_) => {}
                        element => self.expression(element.to_expression())?,
                    }
                }
                Ok(())
            }
            Expression::ObjectExpression(object) => {
                for property in &object.properties {
                    match property {
                        // The argument, then a copy of its own enumerable properties:
                        // getters, a proxy's `ownKeys` and `get`.
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            self.expression(&spread.argument)?;
                            return stop(spread.span, Kind::Getter);
                        }
                        ObjectPropertyKind::ObjectProperty(property) => {
                            self.key(&property.key)?;
                            self.expression(&property.value)?;
                        }
                        ObjectPropertyKind::MethodProperty(method) => self.key(&method.key)?,
                    }
                }
                Ok(())
            }
            Expression::UnaryExpression(unary) => match unary.operator {
                // `typeof` of a binding: the read, then no conversion. Of a name no binding
                // declares it throws nothing where the global is missing, but where it exists
                // it may be an accessor the global object runs. Any other operand
                // (`typeof document.title`) is not followed: the walk stops at the `typeof`
                // (completion.rs's answer, kept for its rule, sol-batch5 B1).
                UnaryOperator::Typeof => match unary.argument.get_inner_expression() {
                    Expression::Identifier(identifier) => match self.identifier(identifier) {
                        Err(Runs {
                            span,
                            kind: Kind::Global(_),
                        }) => stop(span, Kind::Getter),
                        step => step,
                    },
                    _ => stop(span, Kind::Unlisted),
                },
                UnaryOperator::Void | UnaryOperator::LogicalNot => self.expression(&unary.argument),
                // `delete`: where its operand's parts are pure the deletion is the step; any
                // other operand is not judged, as `typeof` of a member is not.
                UnaryOperator::Delete => match unary.argument.get_inner_expression() {
                    Expression::Identifier(_) => stop(span, Kind::Delete),
                    argument => match argument.as_member_expression() {
                        Some(member)
                            if !member.optional() && self.pure(|walk| walk.target(member)) =>
                        {
                            Self::accessed(member, span, Kind::Delete)
                        }
                        _ => stop(span, Kind::Unlisted),
                    },
                },
                _ => {
                    self.expression(&unary.argument)?;
                    stop(span, Kind::Conversion)
                }
            },
            Expression::BinaryExpression(binary) => {
                self.expression(&binary.left)?;
                self.expression(&binary.right)?;
                match binary.operator {
                    BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => Ok(()),
                    BinaryOperator::Instanceof => stop(span, Kind::Call),
                    _ => stop(span, Kind::Conversion),
                }
            }
            Expression::LogicalExpression(logical) => {
                self.expression(&logical.left)?;
                debug_assert!(matches!(
                    logical.operator,
                    LogicalOperator::And | LogicalOperator::Or | LogicalOperator::Coalesce
                ));
                self.branch(logical.right.span(), |walk| walk.expression(&logical.right))
            }
            Expression::ConditionalExpression(conditional) => {
                self.expression(&conditional.test)?;
                self.branch(conditional.consequent.span(), |walk| {
                    walk.expression(&conditional.consequent)
                })?;
                self.branch(conditional.alternate.span(), |walk| {
                    walk.expression(&conditional.alternate)
                })
            }
            Expression::AwaitExpression(expression) => {
                self.expression(&expression.argument)?;
                if !primitive(&expression.argument) {
                    stop(span, Kind::Thenable)
                } else if self.oracle.suspends {
                    stop(span, Kind::Suspends)
                } else {
                    Ok(())
                }
            }
            // The argument, then (delegated) its iterator, or the suspension.
            Expression::YieldExpression(expression) => {
                if let Some(argument) = &expression.argument {
                    self.expression(argument)?;
                }
                stop(
                    span,
                    if expression.delegate {
                        Kind::Iterator
                    } else {
                        Kind::Suspends
                    },
                )
            }
            Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_) => match expression.as_member_expression() {
                Some(member) => self.member(expression, member),
                None => stop(span, Kind::Unlisted),
            },
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => self.call(
                    expression,
                    &call.callee,
                    &call.arguments,
                    call.optional,
                    Kind::Call,
                ),
                ChainElement::TSNonNullExpression(inner) => self.expression(&inner.expression),
                element => match element.as_member_expression() {
                    Some(member) => self.member(expression, member),
                    None => stop(span, Kind::Unlisted),
                },
            },
            Expression::CallExpression(call) => {
                // A direct `eval`: the code it runs is not in the module.
                if let Expression::Identifier(callee) = &call.callee
                    && callee.name == "eval"
                    && callee.reference_id.get().is_some_and(|reference| {
                        self.oracle
                            .scoping
                            .get_reference(reference)
                            .symbol_id()
                            .is_none()
                    })
                {
                    return stop(span, Kind::Eval);
                }
                self.call(
                    expression,
                    &call.callee,
                    &call.arguments,
                    call.optional,
                    Kind::Call,
                )
            }
            Expression::NewExpression(call) => {
                self.call(expression, &call.callee, &call.arguments, false, Kind::New)
            }
            Expression::TaggedTemplateExpression(tagged) => {
                self.expression(&tagged.tag)?;
                for substitution in &tagged.quasi.expressions {
                    self.expression(substitution)?;
                }
                self.unless_allowed(Kind::TaggedTemplate, expression)
            }
            Expression::AssignmentExpression(assignment) => self.assignment(assignment),
            // The operand is read (a member's object and key first), then converted.
            Expression::UpdateExpression(update) => {
                if let SimpleAssignmentTarget::AssignmentTargetIdentifier(target) = &update.argument
                {
                    self.identifier(target)?;
                } else if let Some(member) = update.argument.as_member_expression() {
                    self.target(member)?;
                    return Self::accessed(member, span, Kind::Getter);
                }
                stop(span, Kind::Conversion)
            }
            Expression::ClassExpression(_) => stop(span, Kind::Class),
            Expression::JSXElement(_) | Expression::JSXFragment(_) => stop(span, Kind::Jsx),
            // The specifier and the options, then the import, which converts the specifier.
            Expression::ImportExpression(import) => {
                self.expression(&import.source)?;
                if let Some(options) = &import.options {
                    self.expression(options)?;
                }
                stop(span, Kind::Import)
            }
            _ => stop(span, Kind::Unlisted),
        }
    }

    /// A member read: the object, then (computed) the key, then the key's conversion (a
    /// primitive literal's runs nothing) and the read, which may run a getter or throw. An
    /// optional member's key (or a member's whose object short-circuits an optional chain,
    /// `o?.a[k]`) runs only where nothing before is nullish: where it is not pure, the member
    /// is a [`Kind::Control`] step, its key's first step not reported as certain.
    fn member(&mut self, expression: &Expression<'_>, member: &MemberExpression<'_>) -> Step {
        self.expression(member.object())?;
        if let MemberExpression::ComputedMemberExpression(computed) = member {
            if computed.optional || short_circuits(member.object()) {
                if !self.pure(|walk| walk.expression(&computed.expression)) {
                    return stop(expression.span(), Kind::Control);
                }
            } else {
                self.expression(&computed.expression)?;
            }
            if !primitive(&computed.expression) {
                self.unless_allowed(Kind::Conversion, expression)?;
            }
        }
        self.unless_allowed(Kind::Getter, expression)
    }

    /// An assignment or update target's member: its object, then (computed) its key.
    fn target(&mut self, member: &MemberExpression<'_>) -> Step {
        self.expression(member.object())?;
        if let MemberExpression::ComputedMemberExpression(member) = member {
            self.expression(&member.expression)?;
        }
        Ok(())
    }

    /// The step that reads or writes a target `member` at `span`: its key's conversion first
    /// where the key is not a primitive literal, else `kind`.
    fn accessed(member: &MemberExpression<'_>, span: Span, kind: Kind) -> Step {
        match member {
            MemberExpression::ComputedMemberExpression(member)
                if !primitive(&member.expression) =>
            {
                stop(span, Kind::Conversion)
            }
            _ => stop(span, kind),
        }
    }

    /// In ECMA-262 order: a plain `=` resolves its target (a member's object and key, or a
    /// name, which a `with` object answers), evaluates the value, then writes (a pattern is
    /// destructured after the value). A compound assignment reads its target first (a
    /// member's getter, a name's read), then the value, then converts; a logical one reads
    /// its target and assigns the value only on a condition the walk does not decide.
    fn assignment(&mut self, assignment: &AssignmentExpression<'_>) -> Step {
        let span = assignment.span;
        let logical = matches!(
            assignment.operator,
            AssignmentOperator::LogicalAnd
                | AssignmentOperator::LogicalOr
                | AssignmentOperator::LogicalNullish
        );
        let assign = assignment.operator.is_assign();
        match &assignment.left {
            AssignmentTarget::AssignmentTargetIdentifier(target) => {
                if assign {
                    if self.oracle.context.with {
                        return stop(span, Kind::ProxyTrap);
                    }
                    self.expression(&assignment.right)?;
                    return stop(span, Kind::Write);
                }
                self.identifier(target)?;
                if logical {
                    return stop(span, Kind::Control);
                }
                self.expression(&assignment.right)?;
                stop(span, Kind::Conversion)
            }
            AssignmentTarget::ArrayAssignmentTarget(_) => {
                self.expression(&assignment.right)?;
                stop(span, Kind::Iterator)
            }
            AssignmentTarget::ObjectAssignmentTarget(_) => {
                self.expression(&assignment.right)?;
                stop(span, Kind::Getter)
            }
            target => {
                let Some(member) = target.as_member_expression() else {
                    return stop(span, Kind::Unlisted);
                };
                self.target(member)?;
                if assign {
                    // The value, then the key's conversion and the setter.
                    self.expression(&assignment.right)?;
                    Self::accessed(member, span, Kind::Setter)
                } else {
                    // The key's conversion and the target's getter run first.
                    Self::accessed(member, span, Kind::Getter)
                }
            }
        }
    }

    /// A call's or `new`'s callee, then its arguments in order; the call itself is the step.
    /// An optional call's arguments (or a call's whose callee short-circuits an optional
    /// chain, `o?.f(x)`) run only when nothing before is nullish: where they are not pure, the
    /// call is a [`Kind::Control`] step, their first step not reported as certain.
    fn call(
        &mut self,
        expression: &Expression<'_>,
        callee: &Expression<'_>,
        arguments: &[Argument<'_>],
        optional: bool,
        kind: Kind,
    ) -> Step {
        self.expression(callee)?;
        if optional || short_circuits(callee) {
            if !self.pure(|walk| walk.arguments(arguments)) {
                return stop(expression.span(), Kind::Control);
            }
        } else {
            self.arguments(arguments)?;
        }
        self.unless_allowed(kind, expression)
    }

    /// The arguments in order: a spread's argument, then its iterator.
    fn arguments(&mut self, arguments: &[Argument<'_>]) -> Step {
        for argument in arguments {
            match argument {
                Argument::SpreadElement(spread) => {
                    self.expression(&spread.argument)?;
                    return stop(spread.span, Kind::Iterator);
                }
                argument => self.expression(argument.to_expression())?,
            }
        }
        Ok(())
    }

    /// An object literal's key: a computed one is evaluated, then converted to a key, which
    /// runs no code only for a primitive literal.
    fn key(&mut self, key: &PropertyKey<'_>) -> Step {
        match key.as_expression() {
            Some(expression) => {
                self.expression(expression)?;
                if primitive(expression) {
                    Ok(())
                } else {
                    stop(expression.span(), Kind::Conversion)
                }
            }
            None => Ok(()),
        }
    }
}

/// Whether evaluating `expression`, a part of an optional chain, may stop the chain early
/// (an optional member or call in it): what the chain evaluates after it then runs only on
/// a condition the walk does not decide. A parenthesized chain is whole: `(o?.a)[k]` always
/// evaluates `k`.
fn short_circuits(expression: &Expression<'_>) -> bool {
    match expression {
        Expression::CallExpression(call) => call.optional || short_circuits(&call.callee),
        Expression::TSNonNullExpression(inner) => short_circuits(&inner.expression),
        expression => expression
            .as_member_expression()
            .is_some_and(|member| member.optional() || short_circuits(member.object())),
    }
}

/// A primitive literal (through parentheses): converting it runs no code, awaiting it resumes.
fn primitive(expression: &Expression<'_>) -> bool {
    matches!(
        expression.without_parentheses(),
        Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_)
    )
}
