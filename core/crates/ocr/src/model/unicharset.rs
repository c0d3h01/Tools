//! The character set: the text form of each class the network can output.
//!
//! Text format: a first line with the number of entries, then one line per
//! entry with whitespace-separated fields:
//!
//! ```text
//! unichar props [metrics] script other_case direction mirror normed  # comment
//! ```
//!
//! `props` is hexadecimal (1 alpha, 2 lower, 4 upper, 8 digit, 0x10
//! punctuation). `metrics` is `min_bottom,max_bottom,min_top,max_top` with
//! optionally six more comma-separated numbers; it is absent in old files.
//! Every field after `props` is optional, read in order while present. The
//! entry spelled `NULL` is the space. The first three entries are by
//! convention the space, `Joined` and `|Broken|0|1`.

use super::reader::Reader;
use crate::error::{corrupt, Result};

/// The largest character set accepted.
const MAX_UNICHARS: usize = 1 << 20;

/// Bidirectional class of a character (values as in the Unicode bidi
/// classes used by the file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Direction(pub u8);

impl Direction {
    /// Strong left-to-right.
    pub const LEFT_TO_RIGHT: Direction = Direction(0);
    /// Strong right-to-left (Hebrew and similar).
    pub const RIGHT_TO_LEFT: Direction = Direction(1);
    /// European digits.
    pub const EUROPEAN_NUMBER: Direction = Direction(2);
    /// Arabic-Indic digits.
    pub const ARABIC_NUMBER: Direction = Direction(5);
    /// Strong right-to-left Arabic letters.
    pub const RIGHT_TO_LEFT_ARABIC: Direction = Direction(13);
    /// Non-spacing marks.
    pub const NON_SPACING_MARK: Direction = Direction(17);

    /// Whether this is a strong right-to-left class.
    pub fn is_rtl(self) -> bool {
        self == Self::RIGHT_TO_LEFT || self == Self::RIGHT_TO_LEFT_ARABIC
    }

    /// Whether this is a strong left-to-right class.
    pub fn is_ltr(self) -> bool {
        self == Self::LEFT_TO_RIGHT
    }
}

/// One character set entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Unichar {
    /// The text this class stands for (one or more Unicode characters).
    pub text: String,
    /// Property bits: 1 alpha, 2 lower case, 4 upper case, 8 digit, 0x10 punctuation.
    pub properties: u32,
    /// Script name, such as `Latin` or `Han`.
    pub script: String,
    /// Index of the other-case form (itself when none).
    pub other_case: u32,
    /// Bidirectional class.
    pub direction: Direction,
    /// Index of the mirrored form, such as `)` for `(` (itself when none).
    pub mirror: u32,
    /// Normalised text (the same as `text` when the file gives none).
    pub normed: String,
}

/// The whole character set, indexed by class id.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Unicharset {
    chars: Vec<Unichar>,
}

impl Unicharset {
    /// Parses the text form from the start of `data`; returns the set and
    /// the number of bytes it took (the text can be followed by other data).
    pub fn parse(data: &[u8]) -> Result<(Unicharset, usize)> {
        let mut r = Reader::new(data, false);
        let first = r.line("the character set size")?;
        let count: usize = std::str::from_utf8(first)
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .ok_or_else(|| corrupt("its character set does not start with a size"))?;
        if count > MAX_UNICHARS {
            return Err(corrupt(format!("its character set claims {count} entries")));
        }
        let mut chars = Vec::with_capacity(count.min(data.len() / 2 + 1));
        for _ in 0..count {
            let line = r.line("the character set")?;
            chars.push(parse_line(line, count)?);
        }
        Ok((Unicharset { chars }, r.position()))
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.chars.len()
    }

    /// Whether there are no entries.
    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// The entry for class `id`.
    pub fn get(&self, id: usize) -> Option<&Unichar> {
        self.chars.get(id)
    }

    /// The text of class `id` (empty for an unknown id).
    pub fn text(&self, id: usize) -> &str {
        self.chars.get(id).map_or("", |c| c.text.as_str())
    }

    /// All entries in id order.
    pub fn iter(&self) -> impl Iterator<Item = &Unichar> {
        self.chars.iter()
    }

    /// The id of the first entry whose text is `text`.
    pub fn id_of(&self, text: &str) -> Option<usize> {
        self.chars.iter().position(|c| c.text == text)
    }

    /// Whether the set starts with the three conventional special entries
    /// (space, `Joined`, `|Broken|0|1`).
    pub fn has_special_codes(&self) -> bool {
        self.chars.len() > 2 && self.chars[0].text == " " && self.chars[1].text == "Joined" && self.chars[2].text == "|Broken|0|1"
    }
}

fn parse_line(line: &[u8], count: usize) -> Result<Unichar> {
    let text = String::from_utf8_lossy(line);
    let mut tokens = text.split_ascii_whitespace();
    let unichar = tokens.next().ok_or_else(|| corrupt("its character set has an empty line"))?;
    let properties = tokens
        .next()
        .and_then(|t| u32::from_str_radix(t, 16).ok())
        .ok_or_else(|| corrupt("its character set has an entry without properties"))?;
    let mut rest: Vec<&str> = tokens.collect();
    if rest.first().is_some_and(|t| t.contains(',')) {
        rest.remove(0);
    }
    let mut fields = rest.into_iter();
    let script = fields.next().unwrap_or("NULL").to_string();
    let num = |t: Option<&str>| t.and_then(|t| t.parse::<i64>().ok());
    let other_case = num(fields.next());
    let direction = num(fields.next()).unwrap_or(0);
    let mirror = num(fields.next());
    let normed = fields.next();
    let unichar = if unichar == "NULL" { " " } else { unichar };
    // Out-of-range links point to the entry itself; the id is filled in by
    // the caller's index, so use a marker the set fixes below.
    let link = |v: Option<i64>| match v {
        Some(v) if v >= 0 && (v as u64) < count as u64 => v as u32,
        _ => u32::MAX,
    };
    Ok(Unichar {
        text: unichar.to_string(),
        properties,
        script,
        other_case: link(other_case),
        direction: Direction(direction.clamp(0, 255) as u8),
        mirror: link(mirror),
        normed: normed.map_or_else(|| unichar.to_string(), str::to_string),
    })
}

impl Unicharset {
    /// Replaces the "no link" markers left by parsing with each entry's own id.
    pub(crate) fn fix_links(mut self) -> Self {
        for (i, c) in self.chars.iter_mut().enumerate() {
            if c.other_case == u32::MAX {
                c.other_case = i as u32;
            }
            if c.mirror == u32::MAX {
                c.mirror = i as u32;
            }
        }
        self
    }

    /// A set from entries (for building models in code).
    pub fn from_entries(chars: Vec<Unichar>) -> Unicharset {
        Unicharset { chars }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_line_forms() {
        let text = "6\n\
            NULL 0 Common 0 0 0 NULL\n\
            Joined 7 0,255,0,255,0,0,0,0,0,0 Latin 1 0 1 Joined\t# Joined [4a 6f 69 6e 65 64 ]a\n\
            |Broken|0|1 f 0,255,0,255,0,0,0,0,0,0 Common 2 10 2 |Broken|0|1\t# Broken\n\
            ( 10 0,255,0,255 Common 4 10 5 (\n\
            ) 10 Common 3 10 4\n\
            \u{628} 1 0,255,0,255,0,0,0,0,0,0 Arabic 5 13 5 \u{628}\t# b\n\
            trailing data";
        let (set, used) = Unicharset::parse(text.as_bytes()).unwrap();
        let set = set.fix_links();
        assert_eq!(&text.as_bytes()[used..], b"trailing data");
        assert_eq!(set.len(), 6);
        assert!(set.has_special_codes());
        assert_eq!(set.text(0), " ");
        assert_eq!(set.get(1).unwrap().properties, 7);
        assert_eq!(set.get(2).unwrap().properties, 0xf);
        let open = set.get(3).unwrap();
        assert_eq!(
            (open.script.as_str(), open.other_case, open.direction, open.mirror),
            ("Common", 4, Direction(10), 5)
        );
        let close = set.get(4).unwrap();
        assert_eq!((close.mirror, close.normed.as_str()), (4, ")"));
        let beh = set.get(5).unwrap();
        assert!(beh.direction.is_rtl());
        assert_eq!(set.id_of("\u{628}"), Some(5));
    }

    #[test]
    fn rejects_bad_sets() {
        assert!(Unicharset::parse(b"").is_err());
        assert!(Unicharset::parse(b"x\n").is_err());
        assert!(Unicharset::parse(b"3\na 1 Latin\n").is_err());
        assert!(Unicharset::parse(b"1\na\n").is_err());
        assert!(Unicharset::parse(b"99999999\n").is_err());
    }
}
