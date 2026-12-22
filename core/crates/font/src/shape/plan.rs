//! The feature plan: which lookups run, in which stage, on which glyphs.
//!
//! Features are requested with flags and grouped into stages by pauses.
//! Compiling picks the font's language system, gives each feature a mask
//! bit, and lists each stage's lookups sorted by index with duplicates
//! merged, so a lookup shared by two features of a stage runs once.

use super::apply::{apply_lookup_to_buffer, Ctx};
use super::buffer::Buffer;
use super::ot::{FeatureSource, Gdef, LookupList};

/// Feature flags.
pub(crate) mod ff {
    pub const GLOBAL: u32 = 1;
    pub const MANUAL_ZWNJ: u32 = 2;
    pub const MANUAL_ZWJ: u32 = 4;
    pub const MANUAL_JOINERS: u32 = MANUAL_ZWNJ | MANUAL_ZWJ;
    pub const PER_SYLLABLE: u32 = 8;
    pub const HAS_FALLBACK: u32 = 16;
}

/// What runs between two stages of `GSUB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pause {
    None,
    IndicSyllables,
    IndicInitial,
    IndicFinal,
    ClearSyllables,
}

#[derive(Clone, Debug)]
struct Request {
    tag: [u8; 4],
    seq: usize,
    max_value: u32,
    flags: u32,
    default_value: u32,
    stage: [usize; 2],
}

/// Collects feature requests and pauses.
#[derive(Debug, Default)]
pub(crate) struct Builder {
    requests: Vec<Request>,
    stage: [usize; 2],
    pauses: [Vec<(usize, Pause)>; 2],
}

impl Builder {
    pub fn add(&mut self, tag: &[u8; 4], flags: u32, value: u32) {
        let seq = self.requests.len() + 1;
        self.requests.push(Request {
            tag: *tag,
            seq,
            max_value: value,
            flags,
            default_value: if flags & ff::GLOBAL != 0 { value } else { 0 },
            stage: self.stage,
        });
    }

    pub fn enable(&mut self, tag: &[u8; 4], flags: u32) {
        self.add(tag, flags | ff::GLOBAL, 1);
    }

    pub fn disable(&mut self, tag: &[u8; 4]) {
        self.add(tag, ff::GLOBAL, 0);
    }

    pub fn gsub_pause(&mut self, p: Pause) {
        self.pauses[0].push((self.stage[0], p));
        self.stage[0] += 1;
    }

    fn gpos_pause(&mut self) {
        self.pauses[1].push((self.stage[1], Pause::None));
        self.stage[1] += 1;
    }
}

#[derive(Clone, Debug)]
pub(crate) struct FeatureMap {
    pub tag: [u8; 4],
    index: [Option<u16>; 2],
    stage: [usize; 2],
    pub mask: u32,
    pub one_mask: u32,
    auto_zwnj: bool,
    auto_zwj: bool,
    per_syllable: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct LookupMap {
    pub index: u16,
    pub mask: u32,
    pub auto_zwnj: bool,
    pub auto_zwj: bool,
    pub per_syllable: bool,
}

#[derive(Clone, Copy, Debug)]
struct StageMap {
    last_lookup: usize,
    pause: Pause,
}

/// The compiled plan.
#[derive(Clone, Debug, Default)]
pub(crate) struct Map {
    pub global_mask: u32,
    pub features: Vec<FeatureMap>,
    lookups: [Vec<LookupMap>; 2],
    stages: [Vec<StageMap>; 2],
    /// The script tag picked in `GSUB` and `GPOS` (zeros when none).
    pub chosen_script: [[u8; 4]; 2],
}

const GLOBAL_SHIFT: u32 = 31;
const GLOBAL_BIT: u32 = 1 << GLOBAL_SHIFT;
/// The first bit features may use (the low bits are kept free, as glyph
/// flags live there in other engines' layouts).
const FIRST_BIT: u32 = 4;

/// The inputs compiling needs from the font.
pub(crate) struct Tables<'a> {
    pub sources: [FeatureSource<'a>; 2],
    pub lookup_counts: [usize; 2],
}

impl Builder {
    /// Compiles the plan for the given script candidates and language tags.
    pub fn compile(mut self, t: &Tables, scripts: &[[u8; 4]], langs: &[[u8; 4]]) -> Map {
        let mut m = Map {
            global_mask: GLOBAL_BIT,
            ..Map::default()
        };
        let mut required: [Option<(u16, [u8; 4])>; 2] = [None, None];
        let mut required_stage = [0usize; 2];
        let mut feature_index: [Vec<([u8; 4], u16)>; 2] = [Vec::new(), Vec::new()];
        for table in 0..2 {
            let src = &t.sources[table];
            let choice = src.select(scripts, langs);
            m.chosen_script[table] = choice.script_tag;
            required[table] = choice.required.and_then(|i| src.feature(i).map(|(tag, _)| (i, tag)));
            // Earlier entries win when a language system lists a tag twice.
            for &fi in &choice.features {
                if let Some((tag, _)) = src.feature(fi) {
                    if !feature_index[table].iter().any(|e| e.0 == tag) {
                        feature_index[table].push((tag, fi));
                    }
                }
            }
        }

        // Sort by tag (then request order) and merge duplicates.
        self.requests
            .sort_by(|a, b| u32::from_be_bytes(a.tag).cmp(&u32::from_be_bytes(b.tag)).then(a.seq.cmp(&b.seq)));
        let mut merged: Vec<Request> = Vec::with_capacity(self.requests.len());
        for r in self.requests.drain(..) {
            match merged.last_mut() {
                Some(j) if j.tag == r.tag => {
                    if r.flags & ff::GLOBAL != 0 {
                        j.flags |= ff::GLOBAL;
                        j.max_value = r.max_value;
                        j.default_value = r.default_value;
                    } else {
                        j.flags &= !ff::GLOBAL;
                        j.max_value = j.max_value.max(r.max_value);
                    }
                    j.flags |= r.flags & ff::HAS_FALLBACK;
                    j.stage[0] = j.stage[0].min(r.stage[0]);
                    j.stage[1] = j.stage[1].min(r.stage[1]);
                }
                _ => merged.push(r),
            }
        }

        let mut next_bit = FIRST_BIT;
        for info in &merged {
            let global_one = info.flags & ff::GLOBAL != 0 && info.max_value == 1;
            let bits_needed = if global_one {
                0
            } else {
                (32 - info.max_value.leading_zeros()).min(8)
            };
            if info.max_value == 0 || next_bit + bits_needed >= GLOBAL_SHIFT {
                continue;
            }
            let mut found = false;
            let mut index = [None, None];
            for table in 0..2 {
                if required[table].is_some_and(|r| r.1 == info.tag) {
                    required_stage[table] = info.stage[table];
                }
                if let Some(e) = feature_index[table].iter().find(|e| e.0 == info.tag) {
                    index[table] = Some(e.1);
                    found = true;
                }
            }
            if !found && info.flags & ff::HAS_FALLBACK == 0 {
                continue;
            }
            let (shift, mask) = if global_one {
                (GLOBAL_SHIFT, GLOBAL_BIT)
            } else {
                let mask = ((1u64 << (next_bit + bits_needed)) - (1u64 << next_bit)) as u32;
                let s = next_bit;
                next_bit += bits_needed;
                m.global_mask |= (info.default_value << s) & mask;
                (s, mask)
            };
            m.features.push(FeatureMap {
                tag: info.tag,
                index,
                stage: info.stage,
                mask,
                one_mask: (1u32 << shift) & mask,
                auto_zwnj: info.flags & ff::MANUAL_ZWNJ == 0,
                auto_zwj: info.flags & ff::MANUAL_ZWJ == 0,
                per_syllable: info.flags & ff::PER_SYLLABLE != 0,
            });
        }

        self.gsub_pause(Pause::None);
        self.gpos_pause();

        for table in 0..2 {
            let lookups = &mut m.lookups[table];
            let mut stage_index = 0;
            let mut last = 0;
            for stage in 0..self.stage[table] {
                let mut add = |fi: Option<u16>, mask: u32, auto_zwnj: bool, auto_zwj: bool, per_syllable: bool| {
                    let Some((_, ls)) = fi.and_then(|i| t.sources[table].feature(i)) else {
                        return;
                    };
                    for l in ls {
                        if (l as usize) < t.lookup_counts[table] {
                            lookups.push(LookupMap {
                                index: l,
                                mask,
                                auto_zwnj,
                                auto_zwj,
                                per_syllable,
                            });
                        }
                    }
                };
                if let Some((ri, _)) = required[table] {
                    if required_stage[table] == stage {
                        add(Some(ri), GLOBAL_BIT, true, true, false);
                    }
                }
                for f in &m.features {
                    if f.stage[table] == stage {
                        add(f.index[table], f.mask, f.auto_zwnj, f.auto_zwj, f.per_syllable);
                    }
                }
                if last + 1 < lookups.len() {
                    lookups[last..].sort_by_key(|l| l.index);
                    let mut j = last;
                    for i in last + 1..lookups.len() {
                        if lookups[i].index != lookups[j].index {
                            j += 1;
                            lookups[j] = lookups[i];
                        } else {
                            let o = lookups[i];
                            let k = &mut lookups[j];
                            k.mask |= o.mask;
                            k.auto_zwnj &= o.auto_zwnj;
                            k.auto_zwj &= o.auto_zwj;
                        }
                    }
                    lookups.truncate(j + 1);
                }
                last = lookups.len();
                if let Some(&(idx, pause)) = self.pauses[table].get(stage_index) {
                    if idx == stage {
                        m.stages[table].push(StageMap { last_lookup: last, pause });
                        stage_index += 1;
                    }
                }
            }
        }
        m
    }
}

impl Map {
    fn feature(&self, tag: &[u8; 4]) -> Option<&FeatureMap> {
        self.features.iter().find(|f| &f.tag == tag)
    }

    /// The mask of a feature (0 when it is not in the plan).
    pub fn mask(&self, tag: &[u8; 4]) -> u32 {
        self.feature(tag).map_or(0, |f| f.mask)
    }

    /// The lowest bit of a feature's mask.
    pub fn one_mask(&self, tag: &[u8; 4]) -> u32 {
        self.feature(tag).map_or(0, |f| f.one_mask)
    }

    /// Whether the font's chosen language system has the feature in table
    /// 0 (`GSUB`) or 1 (`GPOS`).
    pub fn found(&self, table: usize, tag: &[u8; 4]) -> bool {
        self.feature(tag).is_some_and(|f| f.index.get(table).copied().flatten().is_some())
    }

    /// The `GSUB` lookups of the stage the feature is in.
    pub fn stage_lookups(&self, tag: &[u8; 4]) -> &[LookupMap] {
        let Some(f) = self.feature(tag) else { return &[] };
        let stage = f.stage[0];
        let stages = &self.stages[0];
        if stage >= stages.len() {
            return &[];
        }
        let start = if stage == 0 { 0 } else { stages[stage - 1].last_lookup };
        let end = stages[stage].last_lookup;
        self.lookups[0].get(start..end).unwrap_or(&[])
    }

    /// Runs the lookups of table 0 (`GSUB`, calling `pause` between stages)
    /// or 1 (`GPOS`).
    pub fn apply(&self, table: usize, lookups: &LookupList, gdef: &Gdef, buf: &mut Buffer, mut pause: impl FnMut(Pause, &mut Buffer)) {
        let mut i = 0;
        for stage in &self.stages[table] {
            while i < stage.last_lookup {
                let Some(l) = self.lookups[table].get(i) else { break };
                i += 1;
                if !buf.successful {
                    continue;
                }
                let Some(lk) = lookups.get(l.index) else { continue };
                let mut ctx = Ctx::new(lookups, gdef, table == 1, buf);
                ctx.lookup_mask = l.mask;
                ctx.auto_zwj = l.auto_zwj;
                ctx.auto_zwnj = l.auto_zwnj;
                ctx.per_syllable = l.per_syllable;
                apply_lookup_to_buffer(&mut ctx, lk);
            }
            if stage.pause != Pause::None {
                pause(stage.pause, buf);
            }
        }
    }
}
