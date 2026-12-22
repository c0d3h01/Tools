//! Script, feature and lookup lists of `GSUB` and `GPOS` (no shaping yet).

use crate::error::Result;
use crate::reader::{u16_at, Reader};
use crate::sfnt::Tag;

/// A language system: the features that apply to one script and language.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LangSys {
    /// Index of a feature that must always apply, if any.
    pub required_feature: Option<u16>,
    /// Indexes into [`LayoutTable::features`].
    pub features: Vec<u16>,
}

/// A script and its language systems.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    /// Script tag such as `latn`, `arab`, `dev2` or `DFLT`.
    pub tag: Tag,
    /// The default language system.
    pub default_lang: Option<LangSys>,
    /// Language systems by language tag.
    pub langs: Vec<(Tag, LangSys)>,
}

/// A feature and the lookups it uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feature {
    /// Feature tag such as `liga`, `kern` or `init`.
    pub tag: Tag,
    /// Indexes into [`LayoutTable::lookups`].
    pub lookups: Vec<u16>,
}

/// A lookup's type and flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lookup {
    /// Lookup type with extension lookups resolved to the type they wrap
    /// (GSUB 1 to 8, GPOS 1 to 8).
    pub kind: u16,
    /// Lookup flags (right-to-left, ignore marks and so on).
    pub flag: u16,
    /// Number of subtables.
    pub subtables: u16,
}

/// The lists of a `GSUB` or `GPOS` table.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LayoutTable {
    /// Scripts in table order.
    pub scripts: Vec<Script>,
    /// Features in table order.
    pub features: Vec<Feature>,
    /// Lookups in table order.
    pub lookups: Vec<Lookup>,
}

/// `GSUB` and `GPOS` summaries.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LayoutInfo {
    /// Glyph substitution, if the font has a readable `GSUB`.
    pub gsub: Option<LayoutTable>,
    /// Glyph positioning, if the font has a readable `GPOS`.
    pub gpos: Option<LayoutTable>,
}

impl LayoutTable {
    /// Script tags in table order.
    pub fn script_tags(&self) -> Vec<Tag> {
        self.scripts.iter().map(|s| s.tag).collect()
    }

    /// Distinct feature tags, sorted.
    pub fn feature_tags(&self) -> Vec<Tag> {
        let mut v: Vec<Tag> = self.features.iter().map(|f| f.tag).collect();
        v.sort();
        v.dedup();
        v
    }

    /// Feature tags enabled for a script and language (the default
    /// language system when `lang` is `None` or not found).
    pub fn features_for(&self, script: Tag, lang: Option<Tag>) -> Vec<Tag> {
        let Some(s) = self.scripts.iter().find(|s| s.tag == script) else {
            return Vec::new();
        };
        let ls = lang
            .and_then(|l| s.langs.iter().find(|(t, _)| *t == l).map(|(_, ls)| ls))
            .or(s.default_lang.as_ref());
        let Some(ls) = ls else { return Vec::new() };
        let mut out: Vec<Tag> = ls
            .required_feature
            .iter()
            .chain(ls.features.iter())
            .filter_map(|&i| self.features.get(i as usize).map(|f| f.tag))
            .collect();
        out.dedup();
        out
    }

    /// Parses a `GSUB` or `GPOS` table. `extension_type` is 7 for GSUB, 9 for GPOS.
    pub(crate) fn parse(data: &[u8], extension_type: u16) -> Result<LayoutTable> {
        let mut r = Reader::new(data, "layout table");
        let _major = r.u16()?;
        let _minor = r.u16()?;
        let script_off = r.u16()? as usize;
        let feature_off = r.u16()? as usize;
        let lookup_off = r.u16()? as usize;
        let mut t = LayoutTable::default();
        if script_off != 0 {
            let sl = data.get(script_off..).unwrap_or(&[]);
            let mut r = Reader::new(sl, "script list");
            let n = r.u16()?;
            for _ in 0..n {
                let tag = Tag(r.tag()?);
                let off = r.u16()? as usize;
                let sd = sl.get(off..).unwrap_or(&[]);
                let mut sr = Reader::new(sd, "script table");
                let def = sr.u16()? as usize;
                let default_lang = if def != 0 {
                    Some(parse_langsys(sd.get(def..).unwrap_or(&[]))?)
                } else {
                    None
                };
                let ln = sr.u16()?;
                let mut langs = Vec::new();
                for _ in 0..ln {
                    let ltag = Tag(sr.tag()?);
                    let loff = sr.u16()? as usize;
                    langs.push((ltag, parse_langsys(sd.get(loff..).unwrap_or(&[]))?));
                }
                t.scripts.push(Script { tag, default_lang, langs });
            }
        }
        if feature_off != 0 {
            let fl = data.get(feature_off..).unwrap_or(&[]);
            let mut r = Reader::new(fl, "feature list");
            let n = r.u16()?;
            for _ in 0..n {
                let tag = Tag(r.tag()?);
                let off = r.u16()? as usize;
                let fd = fl.get(off..).unwrap_or(&[]);
                let mut fr = Reader::new(fd, "feature table");
                let _params = fr.u16()?;
                let count = fr.u16()?;
                let mut lookups = Vec::new();
                for _ in 0..count {
                    lookups.push(fr.u16()?);
                }
                t.features.push(Feature { tag, lookups });
            }
        }
        if lookup_off != 0 {
            let ll = data.get(lookup_off..).unwrap_or(&[]);
            let mut r = Reader::new(ll, "lookup list");
            let n = r.u16()?;
            for _ in 0..n {
                let off = r.u16()? as usize;
                let ld = ll.get(off..).unwrap_or(&[]);
                let mut lr = Reader::new(ld, "lookup table");
                let mut kind = lr.u16()?;
                let flag = lr.u16()?;
                let subtables = lr.u16()?;
                if kind == extension_type && subtables > 0 {
                    let sub = lr.u16()? as usize;
                    if let Ok(k) = u16_at(ld, sub + 2) {
                        kind = k;
                    }
                }
                t.lookups.push(Lookup { kind, flag, subtables });
            }
        }
        Ok(t)
    }
}

fn parse_langsys(d: &[u8]) -> Result<LangSys> {
    let mut r = Reader::new(d, "language system");
    let _order = r.u16()?;
    let req = r.u16()?;
    let n = r.u16()?;
    let mut features = Vec::new();
    for _ in 0..n {
        features.push(r.u16()?);
    }
    Ok(LangSys {
        required_feature: if req == 0xFFFF { None } else { Some(req) },
        features,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_made_gsub() {
        let mut d = Vec::new();
        // header: version 1.0, script list at 10, feature list at 30, lookup list at 44
        for v in [1u16, 0, 10, 30, 44] {
            d.extend_from_slice(&v.to_be_bytes());
        }
        // script list @10: 1 script 'latn' at offset 8 (relative)
        d.extend_from_slice(&1u16.to_be_bytes());
        d.extend_from_slice(b"latn");
        d.extend_from_slice(&8u16.to_be_bytes());
        // script table @18: default langsys at 4, 0 langs
        d.extend_from_slice(&4u16.to_be_bytes());
        d.extend_from_slice(&0u16.to_be_bytes());
        // langsys @22: order 0, required 0xFFFF, 1 feature: 0
        for v in [0u16, 0xFFFF, 1, 0] {
            d.extend_from_slice(&v.to_be_bytes());
        }
        assert_eq!(d.len(), 30);
        // feature list @30: 1 feature 'liga' at offset 8
        d.extend_from_slice(&1u16.to_be_bytes());
        d.extend_from_slice(b"liga");
        d.extend_from_slice(&8u16.to_be_bytes());
        // feature @38: params 0, 1 lookup: 0
        for v in [0u16, 1, 0] {
            d.extend_from_slice(&v.to_be_bytes());
        }
        assert_eq!(d.len(), 44);
        // lookup list @44: 1 lookup at offset 4
        for v in [1u16, 4] {
            d.extend_from_slice(&v.to_be_bytes());
        }
        // lookup @48: type 7 (extension), flag 0, 1 subtable at 8
        for v in [7u16, 0, 1, 8] {
            d.extend_from_slice(&v.to_be_bytes());
        }
        // extension subtable @56: format 1, type 4
        for v in [1u16, 4, 0, 0] {
            d.extend_from_slice(&v.to_be_bytes());
        }
        let t = LayoutTable::parse(&d, 7).unwrap();
        assert_eq!(t.script_tags(), vec![Tag::new(b"latn")]);
        assert_eq!(t.feature_tags(), vec![Tag::new(b"liga")]);
        assert_eq!(t.lookups[0].kind, 4);
        assert_eq!(t.features_for(Tag::new(b"latn"), None), vec![Tag::new(b"liga")]);
        assert!(t.features_for(Tag::new(b"arab"), None).is_empty());
        for cut in 0..d.len() {
            let _ = LayoutTable::parse(&d[..cut], 7);
        }
    }
}
