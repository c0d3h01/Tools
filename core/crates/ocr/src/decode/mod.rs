//! Turning the network's per-timestep probabilities into text.
//!
//! The network gives, at each timestep, a probability for every output code
//! and for the blank (the model's "null char"). A character is a sequence of
//! codes (one for small alphabets, several for Han or Hangul, see
//! [`Recoder`]); in the output each code may repeat over several timesteps,
//! and two equal codes in a row must be separated by a blank (CTC).
//!
//! [`decode`] runs a prefix beam search: each hypothesis is a path in a
//! tree of code sequences, kept only while it spells valid prefixes of
//! characters, and scored by the total probability of all frame alignments
//! that produce it (split into "ends in a blank" and "ends in its last
//! code"). The best complete hypothesis is then aligned to the frames once
//! more (Viterbi) to find where each character starts and ends and how sure
//! the network was of it.
//!
//! [`words`] splits the characters at spaces and puts them in reading
//! order. The network reads the line image left to right, so right-to-left
//! text comes out in visual order; it is reversed into logical order the way
//! the language files were trained (character by character, without
//! mirroring brackets).
//!
//! Word lists (the DAWG components) are not used. They mostly help on
//! degraded text and would need a separate graph reader and a second search
//! constraint; the network alone gives the bulk of the accuracy.

use crate::model::{Direction, Model, Recoder};
use std::collections::HashMap;

/// Tuning of the beam search.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecodeOptions {
    /// Hypotheses kept after each timestep.
    pub beam_width: usize,
    /// Codes tried per timestep when starting a character (the most likely
    /// ones).
    pub top_codes: usize,
    /// Codes below this probability are not tried.
    pub min_prob: f32,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        DecodeOptions {
            beam_width: 12,
            top_codes: 8,
            min_prob: 1e-4,
        }
    }
}

/// One recognised character, in the order the network read it.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedChar {
    /// Character set id.
    pub unichar: u32,
    /// First timestep of the character.
    pub start: usize,
    /// One past its last timestep.
    pub end: usize,
    /// The lowest peak probability among its codes.
    pub prob: f32,
}

#[derive(Clone, Copy)]
struct Node {
    parent: u32,
    code: u32,
    /// Recoder trie node after this code (0 when a character just ended).
    trie: u32,
}

struct Tree {
    nodes: Vec<Node>,
    index: HashMap<(u32, u32, u32), u32>,
}

impl Tree {
    fn child(&mut self, parent: u32, code: u32, trie: u32) -> u32 {
        let next = self.nodes.len() as u32;
        *self.index.entry((parent, code, trie)).or_insert_with(|| {
            self.nodes.push(Node { parent, code, trie });
            next
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Score {
    blank: f64,
    last: f64,
}

/// Decodes `probs` (`timesteps x classes`, row-major) into characters.
pub fn decode(model: &Model, probs: &[f32], classes: usize, opts: &DecodeOptions) -> Vec<DecodedChar> {
    decode_with(model.recoder(), model.null_char(), probs, classes, opts)
}

/// [`decode`] with an explicit recoder and blank.
pub fn decode_with(recoder: &Recoder, null: usize, probs: &[f32], classes: usize, opts: &DecodeOptions) -> Vec<DecodedChar> {
    if classes == 0 || null >= classes {
        return Vec::new();
    }
    let steps = probs.len() / classes;
    let trie = recoder.trie();
    let mut tree = Tree {
        nodes: vec![Node {
            parent: 0,
            code: u32::MAX,
            trie: 0,
        }],
        index: HashMap::new(),
    };
    let mut beams: Vec<(u32, Score)> = vec![(0, Score { blank: 1.0, last: 0.0 })];
    let mut next: HashMap<u32, Score> = HashMap::new();
    let mut top: Vec<(u32, f32)> = Vec::new();
    let width = opts.beam_width.max(1);
    for t in 0..steps {
        let p = &probs[t * classes..(t + 1) * classes];
        let blank = p[null] as f64;
        top.clear();
        top.extend(
            p.iter()
                .enumerate()
                .filter(|&(c, &v)| c != null && v >= opts.min_prob)
                .map(|(c, &v)| (c as u32, v)),
        );
        top.sort_by(|a, b| b.1.total_cmp(&a.1));
        top.truncate(opts.top_codes.max(1));
        next.clear();
        for &(id, s) in &beams {
            let node = tree.nodes[id as usize];
            let total = s.blank + s.last;
            let e = next.entry(id).or_default();
            e.blank += total * blank;
            if id != 0 {
                e.last += s.last * p[node.code as usize] as f64;
            }
            let extend = |tree: &mut Tree, next: &mut HashMap<u32, Score>, code: u32, child: u32| {
                let pc = p[code as usize] as f64;
                let gain = if id != 0 && code == node.code { s.blank * pc } else { total * pc };
                if gain <= 0.0 {
                    return;
                }
                let tn = &trie[child as usize];
                if tn.unichar.is_some() {
                    let n = tree.child(id, code, 0);
                    next.entry(n).or_default().last += gain;
                }
                if !tn.children.is_empty() {
                    let n = tree.child(id, code, child);
                    next.entry(n).or_default().last += gain;
                }
            };
            let state = &trie[node.trie as usize];
            if node.trie == 0 {
                for &(code, _) in &top {
                    if let Some(child) = state.child(code) {
                        extend(&mut tree, &mut next, code, child);
                    }
                }
            } else {
                for &(code, child) in &state.children {
                    if (code as usize) < classes && p[code as usize] >= opts.min_prob {
                        extend(&mut tree, &mut next, code, child);
                    }
                }
            }
        }
        beams.clear();
        beams.extend(next.iter().map(|(&k, &v)| (k, v)));
        beams.sort_by(|a, b| (b.1.blank + b.1.last).total_cmp(&(a.1.blank + a.1.last)).then(a.0.cmp(&b.0)));
        beams.truncate(width);
        // Keep the scores in range over long lines.
        let best = beams.first().map_or(0.0, |b| b.1.blank + b.1.last);
        if best > 0.0 && best < 1e-100 {
            for b in &mut beams {
                b.1.blank /= best;
                b.1.last /= best;
            }
        }
    }
    // The best hypothesis that ends on a whole character; drop a trailing
    // partial character otherwise.
    let best = beams
        .iter()
        .find(|b| tree.nodes[b.0 as usize].trie == 0)
        .or(beams.first())
        .map_or(0, |b| b.0);
    let mut path = Vec::new();
    let mut id = best;
    while id != 0 {
        let n = tree.nodes[id as usize];
        path.push(n);
        id = n.parent;
    }
    path.reverse();
    while path.last().is_some_and(|n| n.trie != 0) {
        path.pop();
    }
    let codes: Vec<u32> = path.iter().map(|n| n.code).collect();
    let spans = align(probs, classes, null, &codes);
    let mut chars = Vec::new();
    let mut first = 0;
    let mut seq = Vec::new();
    for (k, n) in path.iter().enumerate() {
        seq.push(n.code);
        if n.trie == 0 {
            if let Some(unichar) = recoder.decode(&seq) {
                let part = &spans[first..=k];
                chars.push(DecodedChar {
                    unichar,
                    start: part[0].0,
                    end: part[part.len() - 1].1,
                    prob: part.iter().map(|s| s.2).fold(1.0, f32::min),
                });
            }
            seq.clear();
            first = k + 1;
        }
    }
    chars
}

/// Viterbi alignment of a code sequence to the frames: for each code, its
/// first frame, one past its last frame, and its highest probability there.
fn align(probs: &[f32], classes: usize, null: usize, codes: &[u32]) -> Vec<(usize, usize, f32)> {
    let steps = probs.len() / classes;
    let n = codes.len();
    if n == 0 || steps == 0 {
        return Vec::new();
    }
    let states = 2 * n + 1;
    let label = |s: usize| if s.is_multiple_of(2) { null } else { codes[s / 2] as usize };
    let lp = |t: usize, s: usize| (probs[t * classes + label(s)].max(1e-30) as f64).ln();
    let mut score = vec![f64::NEG_INFINITY; states];
    let mut back = vec![0u8; steps * states];
    score[0] = lp(0, 0);
    if states > 1 {
        score[1] = lp(0, 1);
    }
    let mut prev = score.clone();
    for t in 1..steps {
        std::mem::swap(&mut prev, &mut score);
        for s in 0..states {
            let mut best = prev[s];
            let mut step = 0u8;
            if s >= 1 && prev[s - 1] > best {
                best = prev[s - 1];
                step = 1;
            }
            if s >= 2 && s % 2 == 1 && codes[s / 2] != codes[s / 2 - 1] && prev[s - 2] > best {
                best = prev[s - 2];
                step = 2;
            }
            score[s] = if best == f64::NEG_INFINITY { best } else { best + lp(t, s) };
            back[t * states + s] = step;
        }
    }
    let mut s = if states >= 2 && score[states - 2] > score[states - 1] {
        states - 2
    } else {
        states - 1
    };
    let mut spans = vec![(usize::MAX, 0usize, 0.0f32); n];
    for t in (0..steps).rev() {
        if s % 2 == 1 {
            let k = s / 2;
            let sp = &mut spans[k];
            sp.0 = t;
            if sp.1 == 0 {
                sp.1 = t + 1;
            }
            sp.2 = sp.2.max(probs[t * classes + codes[k] as usize]);
        }
        if t > 0 {
            s -= back[t * states + s] as usize;
        }
    }
    // A code the alignment could not place (more codes than frames) takes
    // its neighbour's position.
    let mut last = 0;
    for sp in &mut spans {
        if sp.0 == usize::MAX {
            *sp = (last, last, 0.0);
        }
        last = sp.1;
    }
    spans
}

/// Confidence from 0 to 100 for a probability, on the scale the site
/// already shows: `100 + 35 ln p`, clipped.
pub fn confidence(prob: f32) -> f32 {
    (100.0 + 35.0 * prob.max(1e-30).ln()).clamp(0.0, 100.0)
}

/// One word of a line: text in logical order, frame span in visual order.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedWord {
    /// The text, in logical order.
    pub text: String,
    /// First timestep.
    pub start: usize,
    /// One past the last timestep.
    pub end: usize,
    /// 0 to 100, from the least certain character.
    pub confidence: f32,
    /// Whether the word reads right to left.
    pub rtl: bool,
    /// Its characters, in visual order.
    pub chars: Vec<DecodedChar>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Ltr,
    Rtl,
    Number,
    Neutral,
}

fn class(model_dir: Direction) -> Class {
    match model_dir.0 {
        0 => Class::Ltr,
        1 | 13 => Class::Rtl,
        2 | 5 => Class::Number,
        _ => Class::Neutral,
    }
}

/// Splits decoded characters into words at spaces and orders them for
/// reading. Returns the words in logical order and whether the line reads
/// right to left.
pub fn words(model: &Model, chars: &[DecodedChar]) -> (Vec<DecodedWord>, bool) {
    let set = model.unicharset();
    let text_of = |c: &DecodedChar| {
        let id = c.unichar as usize;
        // The two special entries after the space never print.
        if set.has_special_codes() && (id == 1 || id == 2) {
            ""
        } else {
            set.text(id)
        }
    };
    let dir_of = |c: &DecodedChar| class(set.get(c.unichar as usize).map_or(Direction(10), |u| u.direction));
    let mut groups: Vec<Vec<DecodedChar>> = Vec::new();
    let mut cur: Vec<DecodedChar> = Vec::new();
    for c in chars {
        let t = text_of(c);
        if t.is_empty() {
            continue;
        }
        if t.trim().is_empty() {
            if !cur.is_empty() {
                groups.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(c.clone());
        }
    }
    if !cur.is_empty() {
        groups.push(cur);
    }
    let (mut rtl, mut ltr) = (0, 0);
    for c in chars {
        match dir_of(c) {
            Class::Rtl => rtl += 1,
            Class::Ltr => ltr += 1,
            _ => {}
        }
    }
    let line_rtl = rtl > ltr;
    let mut out: Vec<DecodedWord> = groups
        .into_iter()
        .map(|g| {
            let word_rtl = g.iter().any(|c| dir_of(c) == Class::Rtl);
            let text = if word_rtl {
                logical_rtl(&g, &dir_of).iter().map(|c| text_of(c)).collect()
            } else {
                g.iter().map(text_of).collect::<String>()
            };
            DecodedWord {
                text,
                start: g[0].start,
                end: g[g.len() - 1].end,
                confidence: confidence(g.iter().map(|c| c.prob).fold(1.0, f32::min)),
                rtl: word_rtl,
                chars: g,
            }
        })
        .collect();
    reorder_words(&mut out, line_rtl);
    (out, line_rtl)
}

/// Visual-order characters of a right-to-left word in logical order: runs
/// of left-to-right characters and digits keep their order, everything else
/// is reversed.
fn logical_rtl<'a>(chars: &'a [DecodedChar], dir_of: &dyn Fn(&DecodedChar) -> Class) -> Vec<&'a DecodedChar> {
    let mut runs: Vec<(bool, Vec<&DecodedChar>)> = Vec::new();
    for c in chars {
        let keep = matches!(dir_of(c), Class::Ltr | Class::Number);
        match runs.last_mut() {
            Some((k, run)) if *k == keep => run.push(c),
            _ => runs.push((keep, vec![c])),
        }
    }
    let mut out = Vec::with_capacity(chars.len());
    for (keep, mut run) in runs.into_iter().rev() {
        if !keep {
            run.reverse();
        }
        out.extend(run);
    }
    out
}

/// Puts words (given in visual order) into logical order: in a
/// right-to-left line, runs of left-to-right words keep their order and the
/// runs are reversed; in a left-to-right line, runs of right-to-left words
/// are reversed in place.
fn reorder_words(words: &mut Vec<DecodedWord>, line_rtl: bool) {
    let mut runs: Vec<(bool, Vec<DecodedWord>)> = Vec::new();
    for w in words.drain(..) {
        let minority = if line_rtl {
            !w.rtl && w.text.chars().any(char::is_alphabetic)
        } else {
            w.rtl
        };
        match runs.last_mut() {
            Some((m, run)) if *m == minority && minority => run.push(w),
            _ => runs.push((minority, vec![w])),
        }
    }
    if line_rtl {
        for (_, run) in runs.into_iter().rev() {
            words.extend(run);
        }
    } else {
        for (minority, mut run) in runs {
            if minority {
                run.reverse();
            }
            words.extend(run);
        }
    }
}

#[cfg(test)]
mod tests;
