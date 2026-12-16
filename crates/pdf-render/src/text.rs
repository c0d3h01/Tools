//! Text (ISO 32000-1 §9). Not drawn yet: text operators are accepted and
//! skipped.

use tools_pdf::content::Operation;

use crate::error::Result;
use crate::render::{Frame, Interp};
use crate::state::GState;

impl<'a> Interp<'a> {
    /// Text state and positioning operators.
    pub(crate) fn text_op(&mut self, _op: &Operation, _gs: &mut GState<'a>, _frame: &mut Frame<'a>) {}

    /// Text showing operators.
    pub(crate) fn show_op(&mut self, _op: &Operation, _gs: &mut GState<'a>, _frame: &mut Frame<'a>) -> Result<()> {
        self.warn("Text is not drawn yet.");
        Ok(())
    }

    /// `ET`.
    pub(crate) fn end_text(&mut self, _gs: &mut GState<'a>, frame: &mut Frame<'a>) {
        frame.text_clip = None;
    }
}
