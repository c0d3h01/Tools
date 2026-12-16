//! Images (ISO 32000-1 §8.9). Not drawn yet.

use tools_pdf::{Dict, Object, Stream};

use crate::error::Result;
use crate::render::{Frame, Interp};
use crate::state::GState;

/// A decoded image.
pub(crate) struct Decoded;

impl<'a> Interp<'a> {
    /// Draws an image XObject.
    pub(crate) fn image_xobject(&mut self, _entry: &'a Object, _stream: &'a Stream, _gs: &GState<'a>, _frame: &Frame<'a>) -> Result<()> {
        self.warn("Images are not drawn yet.");
        Ok(())
    }

    /// Draws an inline image.
    pub(crate) fn inline_image(&mut self, _dict: &Dict, _data: &[u8], _gs: &GState<'a>, _frame: &Frame<'a>) -> Result<()> {
        self.warn("Images are not drawn yet.");
        Ok(())
    }
}
