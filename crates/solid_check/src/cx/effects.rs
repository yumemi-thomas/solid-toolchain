//! The effects oracle (research C5, `solid_semantic::effects`): [`CheckCx::effects`].
//!
//! Question: evaluating a function body, a range of statements or an expression, in a build
//! (or in every build), does it run no user code and complete normally (`Effect::Pure`), or
//! which evaluation first may run code, throw or leave (`Effect::Runs`, with its span and
//! kind)? Confident core: the module documentation of `solid_semantic::effects` (anything it
//! does not list stops the walk). The module's context (a classic script, a `with`) is read
//! once per module (opaque past the depth gate, [`CheckCx::depth`]); each asked range is
//! walked once, on first ask, and its answer kept, keyed by the question and the range's own
//! nodes: the body's, the expression's, every statement's of the slice (never by spans: two
//! slices may share their ends). A branch asks the mode facts
//! ([`CheckCx::reach`]) only when the walk reaches it. Bindings proven initialized wherever a
//! range runs: an import of Solid's own packages (they cannot be in a cycle with this module)
//! where the module names Solid and no redirect of it may apply ([`CheckCx::solid_host`]).

use std::cell::{OnceCell, RefCell};

use oxc_ast::ast::{Expression, FunctionBody, Statement};
use oxc_span::Span;
use oxc_syntax::node::{GetNodeId, NodeId};
use rustc_hash::FxHashMap;
use solid_semantic::effects::{Allow, Ask, Builds, Context, Effect, Oracle};
use solid_semantic::modes::{Run, Why};

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    context: OnceCell<Context>,
    /// The source names one of Solid's packages.
    solid_names: OnceCell<bool>,
    answers: RefCell<FxHashMap<(Range, Ask), Effect>>,
}

/// The range an answer is kept for, by its nodes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Range {
    Body(NodeId),
    Statements(Vec<NodeId>),
    Expression(NodeId),
}

impl Range {
    /// Whether every node has its id (a tree the semantic pass numbered): otherwise the answer
    /// is not kept.
    fn numbered(&self) -> bool {
        match self {
            Range::Body(node) | Range::Expression(node) => *node != NodeId::DUMMY,
            Range::Statements(nodes) => nodes.iter().all(|node| *node != NodeId::DUMMY),
        }
    }
}

/// The effects oracle over the module ([`CheckCx::effects`]).
pub struct Effects<'r, 'c, 'a> {
    cx: &'r CheckCx<'c, 'a>,
    /// Imports of Solid's own packages are proven initialized.
    solid_proven: bool,
}

impl<'c, 'a> CheckCx<'c, 'a> {
    /// The effects oracle (module documentation): asks Solid's identity
    /// ([`CheckCx::solid_host`]) where the module names Solid.
    pub fn effects(&self) -> Effects<'_, 'c, 'a> {
        let solid_names = *self.shared.effects.solid_names.get_or_init(|| {
            self.source().contains("@solidjs/web") || self.source().contains("solid-js")
        });
        Effects {
            cx: self,
            solid_proven: solid_names && self.solid_host().unproven.is_none(),
        }
    }
}

impl Effects<'_, '_, '_> {
    /// Evaluating `body` from its first statement.
    pub fn body(&self, ask: Ask, body: &FunctionBody<'_>) -> Effect {
        self.kept(Range::Body(body.node_id()), ask, |oracle| oracle.body(body))
    }

    /// Evaluating `statements` in order, from the first.
    pub fn statements(&self, ask: Ask, statements: &[Statement<'_>]) -> Effect {
        if statements.is_empty() {
            return Effect::Pure;
        }
        let range = Range::Statements(statements.iter().map(GetNodeId::node_id).collect());
        self.kept(range, ask, |oracle| oracle.statements(statements))
    }

    /// Evaluating `expression`.
    pub fn expression(&self, ask: Ask, expression: &Expression<'_>) -> Effect {
        self.kept(Range::Expression(expression.node_id()), ask, |oracle| {
            oracle.expression(expression)
        })
    }

    /// The oracle for `ask`, with the steps the caller accepts (`Oracle::allow`), handed to
    /// `run`: its answers are the caller's own, never kept.
    pub fn allowing<R>(
        &self,
        ask: Ask,
        allow: &Allow<'_>,
        run: impl FnOnce(&Oracle<'_>) -> R,
    ) -> R {
        self.with(ask, Some(allow), run)
    }

    fn kept(&self, range: Range, ask: Ask, walk: impl FnOnce(&Oracle<'_>) -> Effect) -> Effect {
        if !range.numbered() {
            return self.with(ask, None, walk);
        }
        let key = (range, ask);
        let answers = &self.cx.shared.effects.answers;
        if let Some(answer) = answers.borrow().get(&key) {
            return answer.clone();
        }
        let answer = self.with(ask, None, walk);
        answers.borrow_mut().insert(key, answer.clone());
        answer
    }

    fn with<R>(
        &self,
        ask: Ask,
        allow: Option<&Allow<'_>>,
        run: impl FnOnce(&Oracle<'_>) -> R,
    ) -> R {
        let cx = self.cx;
        let context = cx.shared.effects.context.get_or_init(|| {
            if cx.depth().is_err() {
                Context::opaque()
            } else {
                Context::of(&cx.module.program, &cx.facts.scoping)
            }
        });
        let reach = |span| {
            let reach = cx.reach(span);
            match ask.builds {
                Builds::Client => reach.client,
                Builds::Server => reach.server,
                Builds::Every => every(reach.client, reach.server, span),
            }
        };
        let solid_proven = self.solid_proven;
        let ready = |symbol| {
            solid_proven
                && cx
                    .imports()
                    .get(symbol)
                    .is_some_and(|import| solid_semantic::is_solid_module(&import.source))
        };
        let oracle = Oracle {
            scoping: &cx.facts.scoping,
            context,
            reach: &reach,
            ready: &ready,
            suspends: ask.suspends,
            allow,
        };
        run(&oracle)
    }
}

/// Whether a branch at `span` runs in every build, from each build's answer: followed only
/// where both run it, skipped only where neither does; one running it and the other not is
/// the environment's choice.
fn every(client: Run, server: Run, span: Span) -> Run {
    match (client, server) {
        (Run::Runs, Run::Runs) => Run::Runs,
        (Run::Never, Run::Never) => Run::Never,
        (Run::Unknown(why), _) | (_, Run::Unknown(why)) => Run::Unknown(why),
        _ => Run::Unknown(Why::Environment(span)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_build_runs_or_skips_alike() {
        let span = Span::new(1, 2);
        let data = Run::Unknown(Why::Data(span));
        assert_eq!(every(Run::Runs, Run::Runs, span), Run::Runs);
        assert_eq!(every(Run::Never, Run::Never, span), Run::Never);
        assert_eq!(
            every(Run::Runs, Run::Never, span),
            Run::Unknown(Why::Environment(span))
        );
        assert_eq!(
            every(Run::Never, Run::Runs, span),
            Run::Unknown(Why::Environment(span))
        );
        assert_eq!(every(data, Run::Runs, span), data);
        assert_eq!(every(Run::Never, data, span), data);
    }
}
