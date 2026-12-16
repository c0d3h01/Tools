//! Shadings and patterns (ISO 32000-1 §8.7). Not drawn yet.

use tools_raster::IRect;

use crate::error::Result;
use crate::render::{Frame, Interp, OwnedPaint};
use crate::state::{GState, PatternRef};

/// What identifies a rendered pattern cell.
pub(crate) type TileKey = (usize, [u64; 6], [u32; 3]);

/// One rendered pattern cell.
pub(crate) struct Tile;

impl<'a> Interp<'a> {
    /// The paint of a pattern colour over a device area.
    pub(crate) fn pattern_paint(&mut self, _p: PatternRef<'a>, _rgb: [f32; 3], _area: IRect) -> Option<OwnedPaint> {
        self.warn("Patterns are not drawn yet.");
        None
    }

    /// The `sh` operator.
    pub(crate) fn shade(&mut self, _name: &[u8], _gs: &GState<'a>, _frame: &Frame<'a>) -> Result<()> {
        self.warn("Shadings are not drawn yet.");
        Ok(())
    }
}
