//! The `.traineddata` container: a table of components.
//!
//! Layout (all integers in the writer's byte order, little-endian in
//! practice):
//!
//! ```text
//! u32 n                  number of offset slots (24 in current files)
//! i64 offset[n]          absolute byte offset of each component, -1 if absent
//! component bytes ...    each runs from its offset to the next present
//!                        offset, the last one to the end of the file
//! ```
//!
//! Components are read in table order, one after another, exactly as the
//! format's own reader does; a component's size is the gap to the next present
//! offset. A count over 1000 means the file was written big-endian, and every
//! field is then byte-swapped.

use super::reader::Reader;
use crate::error::{corrupt, Error, Result};

/// The count above which the component count is taken to be byte-swapped.
const MAX_ENTRIES: u32 = 1000;

/// The components a language file can hold, numbered as in the file's
/// offset table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ComponentType {
    /// Text: parameter settings for the language.
    LangConfig = 0,
    /// Text: the character set of the older classifier.
    Unicharset = 1,
    /// Text: ambiguity rules of the older classifier.
    Ambigs = 2,
    /// Shape templates of the older classifier.
    IntTemp = 3,
    /// Feature counts of the older classifier.
    PffmTable = 4,
    /// Normalisation prototypes of the older classifier.
    NormProto = 5,
    /// Punctuation word graph of the older classifier.
    PuncDawg = 6,
    /// Word list graph of the older classifier.
    SystemDawg = 7,
    /// Number pattern graph of the older classifier.
    NumberDawg = 8,
    /// Frequent word graph of the older classifier.
    FreqDawg = 9,
    /// Unused (kept for numbering).
    FixedLengthDawgs = 10,
    /// Unused (kept for numbering).
    CubeUnicharset = 11,
    /// Unused (kept for numbering).
    CubeSystemDawg = 12,
    /// Shape table of the older classifier.
    ShapeTable = 13,
    /// Bigram graph of the older classifier.
    BigramDawg = 14,
    /// Unambiguous word graph of the older classifier.
    UnambigDawg = 15,
    /// Parameter model of the older classifier.
    ParamsModel = 16,
    /// The line recognition network (with its settings).
    Lstm = 17,
    /// Punctuation word graph for the network.
    LstmPuncDawg = 18,
    /// Word list graph for the network.
    LstmSystemDawg = 19,
    /// Number pattern graph for the network.
    LstmNumberDawg = 20,
    /// Text: the network's character set.
    LstmUnicharset = 21,
    /// The network's character-to-code table.
    LstmRecoder = 22,
    /// Text: a version string.
    Version = 23,
}

/// Number of component types known.
pub const COMPONENT_TYPES: usize = 24;

impl ComponentType {
    /// Every component type, in table order.
    pub const ALL: [ComponentType; COMPONENT_TYPES] = [
        ComponentType::LangConfig,
        ComponentType::Unicharset,
        ComponentType::Ambigs,
        ComponentType::IntTemp,
        ComponentType::PffmTable,
        ComponentType::NormProto,
        ComponentType::PuncDawg,
        ComponentType::SystemDawg,
        ComponentType::NumberDawg,
        ComponentType::FreqDawg,
        ComponentType::FixedLengthDawgs,
        ComponentType::CubeUnicharset,
        ComponentType::CubeSystemDawg,
        ComponentType::ShapeTable,
        ComponentType::BigramDawg,
        ComponentType::UnambigDawg,
        ComponentType::ParamsModel,
        ComponentType::Lstm,
        ComponentType::LstmPuncDawg,
        ComponentType::LstmSystemDawg,
        ComponentType::LstmNumberDawg,
        ComponentType::LstmUnicharset,
        ComponentType::LstmRecoder,
        ComponentType::Version,
    ];
}

/// A parsed container: a view of each present component's bytes.
#[derive(Debug, Clone)]
pub struct TrainedData<'a> {
    entries: [Option<&'a [u8]>; COMPONENT_TYPES],
    swap: bool,
}

impl<'a> TrainedData<'a> {
    /// Splits an uncompressed `.traineddata` file into its components.
    pub fn parse(data: &'a [u8]) -> Result<TrainedData<'a>> {
        let mut r = Reader::new(data, false);
        let raw = r.u32("the component count")?;
        let swap = raw > MAX_ENTRIES;
        let n = if swap { raw.swap_bytes() } else { raw };
        if n > MAX_ENTRIES {
            return Err(corrupt("this is not a language file (its component table is impossible)"));
        }
        let mut r = Reader::new(data, swap);
        r.skip(4, "the component count")?;
        let n = n as usize;
        let mut offsets = Vec::with_capacity(n);
        for _ in 0..n {
            offsets.push(r.i64("the component table")?);
        }
        let mut entries = [None; COMPONENT_TYPES];
        for i in 0..n.min(COMPONENT_TYPES) {
            let start = offsets[i];
            if start < 0 {
                continue;
            }
            let end = offsets[i + 1..].iter().copied().find(|&o| o != -1).unwrap_or(data.len() as i64);
            let size = end - start;
            if size < 0 {
                return Err(corrupt("its component table is out of order"));
            }
            let size = usize::try_from(size).map_err(|_| corrupt("a component is too large"))?;
            entries[i] = Some(r.bytes(size, "a component")?);
        }
        if entries.iter().all(Option::is_none) {
            return Err(corrupt("it holds no components"));
        }
        Ok(TrainedData { entries, swap })
    }

    /// The bytes of a component, if present.
    pub fn component(&self, t: ComponentType) -> Option<&'a [u8]> {
        self.entries[t as usize]
    }

    /// Whether the file was written big-endian.
    pub fn is_byte_swapped(&self) -> bool {
        self.swap
    }

    /// The version string, or `"Pre-4.0.0"` when the file has none.
    pub fn version(&self) -> String {
        match self.component(ComponentType::Version) {
            Some(v) => String::from_utf8_lossy(v).trim_end_matches('\0').to_string(),
            None => "Pre-4.0.0".to_string(),
        }
    }
}

/// Checks that bytes are not empty and returns them, for a required component.
pub(crate) fn required<'a>(td: &TrainedData<'a>, t: ComponentType, what: &'static str) -> Result<&'a [u8]> {
    match td.component(t) {
        Some(b) if !b.is_empty() => Ok(b),
        _ => Err(Error::Unsupported(format!(
            "it has no {what} (only files for the line recognition network are supported)"
        ))),
    }
}
