//! The module's reactive sources that code outside it may read, or be subscribed to through a
//! memo (`solid_semantic::Calls::escaped_sources`): [`CheckCx::escaped`], [`CheckCx::feeds`].
//!
//! Question: may code this module does not see (an import's, a global's) read this source
//! synchronously, when it runs? Answer: whether the source, or a function whose code reads it,
//! leaves the module (passed, stored, returned, exported, handed to a component's props; for a
//! store, a member passed on, which may be a nested proxy). And: may such code, reading a memo
//! or a component's props, be subscribed to it? Answer: whether a memo's function (other than
//! the asking computation's) or a component's props read it. One linear pass on first use, kept
//! for the module: the same whichever rule asks first. An opaque module tracks no source, so
//! nothing is asked of it.

use std::cell::OnceCell;

use oxc_semantic::SymbolId;
use solid_semantic::{Escapes, FnId};

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Escapes>;

impl CheckCx<'_, '_> {
    fn escapes(&self) -> &Escapes {
        self.reads_identity();
        self.shared
            .escapes
            .get_or_init(|| self.calls().escaped_sources(&self.facts.scoping))
    }

    /// Whether the reactive source `symbol` ([`solid_semantic::Calls::tracked`], or a plain
    /// alias of one) escapes the module ([`solid_semantic::Calls::escaped_sources`]).
    pub fn escaped(&self, symbol: SymbolId) -> bool {
        self.escapes().escaped(self.calls().canonical(symbol))
    }

    /// Whether a memo's function other than `except`, or a component's props, read the
    /// reactive source `symbol` (or a plain alias of one) ([`Escapes::feeds`]): code that reads
    /// that memo or those props may be subscribed to it.
    pub fn feeds(&self, symbol: SymbolId, except: Option<FnId>) -> bool {
        self.escapes().feeds(self.calls().canonical(symbol), except)
    }
}
