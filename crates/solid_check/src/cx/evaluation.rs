//! Expression evaluation (FACTS2 E, `solid_semantic::evaluation`): [`CheckCx::evaluation`],
//! [`CheckCx::reruns`] and [`CheckCx::slots`].
//!
//! Question: can an expression in a tracked position make it run again? Answer:
//! `Reruns::{Yes(evidence), No(settled), Unknown(why)}`. Confident core: the module
//! documentation of `solid_semantic::evaluation` (`Yes` only from a proven accessor's or memo's
//! call, or a proven store's read at an own or absent key, that runs whenever the expression
//! does; `No` only when every leaf is a literal, a binding read as a whole, closed data, a
//! Solid import or the realm's constants, and nothing it converts or spreads can run user
//! code). An answer is one typed slot per node, the same whichever expression was asked first,
//! kept as three independent slots (a certain changing read, a conditional one, the first
//! unknown leaf: `solid_semantic::evaluation::Slots`), of which `Reruns` is a summary. It reads the call graph ([`CheckCx::calls`], closed data included), the
//! constants ([`CheckCx::values`]), the origins and the imports; above the depth gate the call
//! graph is opaque and every answer is `Unknown`.

use std::cell::OnceCell;

use oxc_ast::ast::Expression;
use solid_semantic::evaluation::{Evaluation, Inputs, Reruns, Slots};

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Evaluation>;

impl CheckCx<'_, '_> {
    /// The evaluation fact's answers, kept by node, built on first use.
    pub fn evaluation(&self) -> &Evaluation {
        self.reads_identity();
        self.shared.evaluation.get_or_init(Evaluation::new)
    }

    /// Whether `expression`, in a tracked position, can make it run again
    /// ([`solid_semantic::evaluation::Reruns`]), kept by node.
    pub fn reruns(&self, expression: &Expression<'_>) -> Reruns {
        self.slots(expression).reruns()
    }

    /// `expression`'s answer slot by slot ([`solid_semantic::evaluation::Slots`]: a certain
    /// changing read, a conditional one, the first unknown leaf), kept by node. For a reader
    /// whose policy depends on what a leaf is, not on which leaf comes first.
    pub fn slots(&self, expression: &Expression<'_>) -> Slots {
        self.reads_identity();
        let inputs = Inputs {
            scoping: &self.facts.scoping,
            calls: self.calls(),
            values: self.values(),
            origins: self.origins(),
            imports: self.imports(),
            program: Some(&self.module.program),
        };
        self.evaluation().slots(&inputs, expression)
    }
}
