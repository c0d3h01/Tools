//! The Indic syllable patterns and the compiler that turns them into the
//! state machine in `indic_machine.rs`. Test-only: the machine is generated
//! once and committed, and a test checks that it is current. To regenerate,
//! run `cargo test -p tools-font write_indic_machine -- --ignored`.

use super::indic::{cat, syl, CATEGORIES, DEAD, NO_ACCEPT};
use super::indic_machine::{SYLLABLE_ACCEPT, SYLLABLE_NEXT};

fn flag(k: u8) -> u32 {
    1 << k
}

/// A tiny regular expression over categories.
enum Re {
    Cat(u32),
    Seq(Vec<Re>),
    Alt(Vec<Re>),
    Opt(Box<Re>),
    Star(Box<Re>),
}

fn c(cats: &[u8]) -> Re {
    Re::Cat(cats.iter().fold(0, |m, &k| m | flag(k)))
}
fn seq(v: Vec<Re>) -> Re {
    Re::Seq(v)
}
fn alt(v: Vec<Re>) -> Re {
    Re::Alt(v)
}
fn opt(r: Re) -> Re {
    Re::Opt(Box::new(r))
}
fn star(r: Re) -> Re {
    Re::Star(Box::new(r))
}

/// Bound on DFA states; the patterns need far fewer.
const MAX_DFA_STATES: usize = 1024;

/// An NFA (Thompson construction): category edges and empty edges.
#[derive(Default)]
struct Nfa {
    edges: Vec<Vec<(u32, usize)>>,
    empty: Vec<Vec<usize>>,
    accept: Vec<Option<u8>>,
}

impl Nfa {
    fn state(&mut self) -> usize {
        self.edges.push(Vec::new());
        self.empty.push(Vec::new());
        self.accept.push(None);
        self.edges.len() - 1
    }

    fn link(&mut self, from: usize, to: usize) {
        if let Some(e) = self.empty.get_mut(from) {
            e.push(to);
        }
    }

    /// Adds `re` starting at state `from`; returns its end state.
    fn compile(&mut self, re: &Re, from: usize) -> usize {
        match re {
            Re::Cat(mask) => {
                let to = self.state();
                if let Some(e) = self.edges.get_mut(from) {
                    e.push((*mask, to));
                }
                to
            }
            Re::Seq(v) => v.iter().fold(from, |s, r| self.compile(r, s)),
            Re::Alt(v) => {
                let end = self.state();
                for r in v {
                    let s = self.state();
                    self.link(from, s);
                    let e = self.compile(r, s);
                    self.link(e, end);
                }
                end
            }
            Re::Opt(r) => {
                let end = self.state();
                let s = self.state();
                self.link(from, s);
                self.link(from, end);
                let e = self.compile(r, s);
                self.link(e, end);
                end
            }
            Re::Star(r) => {
                let head = self.state();
                self.link(from, head);
                let s = self.state();
                self.link(head, s);
                let e = self.compile(r, s);
                self.link(e, head);
                head
            }
        }
    }

    /// The states reachable from `set` by empty edges, sorted.
    fn closure(&self, set: Vec<usize>) -> Vec<usize> {
        let mut seen = vec![false; self.edges.len()];
        let mut stack = set;
        let mut out = Vec::new();
        while let Some(s) = stack.pop() {
            if seen.get(s).copied().unwrap_or(true) {
                continue;
            }
            seen[s] = true;
            out.push(s);
            stack.extend(self.empty.get(s).into_iter().flatten().copied());
        }
        out.sort_unstable();
        out
    }
}

/// The syllable patterns as one DFA over categories: per state, the next
/// state for each category and the syllable kind it accepts (the earliest
/// pattern when several end there).
struct Dfa {
    next: Vec<[u16; CATEGORIES]>,
    accept: Vec<Option<u8>>,
}

fn build_dfa() -> Dfa {
    let mut nfa = Nfa::default();
    let start = nfa.state();
    for (kind, re) in patterns() {
        let s = nfa.state();
        nfa.link(start, s);
        let end = nfa.compile(&re, s);
        if let Some(a) = nfa.accept.get_mut(end) {
            *a = Some(kind);
        }
    }
    let mut dfa = Dfa {
        next: Vec::new(),
        accept: Vec::new(),
    };
    let mut sets: Vec<Vec<usize>> = Vec::new();
    let mut ids: std::collections::BTreeMap<Vec<usize>, u16> = std::collections::BTreeMap::new();
    let first = nfa.closure(vec![start]);
    ids.insert(first.clone(), 0);
    sets.push(first);
    let mut i = 0;
    while i < sets.len() {
        let set = sets[i].clone();
        let accept = set.iter().filter_map(|&s| nfa.accept.get(s).copied().flatten()).min();
        let mut row = [DEAD; CATEGORIES];
        for (k, slot) in row.iter_mut().enumerate() {
            let moved: Vec<usize> = set
                .iter()
                .flat_map(|&s| nfa.edges.get(s).into_iter().flatten())
                .filter(|(mask, _)| mask & flag(k as u8) != 0)
                .map(|&(_, to)| to)
                .collect();
            if moved.is_empty() {
                continue;
            }
            let target = nfa.closure(moved);
            *slot = match ids.get(&target) {
                Some(&id) => id,
                None if sets.len() < MAX_DFA_STATES => {
                    let id = sets.len() as u16;
                    ids.insert(target.clone(), id);
                    sets.push(target);
                    id
                }
                None => DEAD,
            };
        }
        dfa.next.push(row);
        dfa.accept.push(accept);
        i += 1;
    }
    dfa
}

/// The syllable patterns, in priority order (ties go to the earlier one).
fn patterns() -> Vec<(u8, Re)> {
    use cat::*;
    let cc = || c(&[C, RA]);
    let n = || {
        seq(vec![
            opt(seq(vec![opt(c(&[ZWNJ])), c(&[RS])])),
            opt(seq(vec![c(&[N]), opt(c(&[N]))])),
        ])
    };
    let z = || c(&[ZWJ, ZWNJ]);
    let reph = || alt(vec![seq(vec![c(&[RA]), c(&[H])]), c(&[REPHA])]);
    let cn = || seq(vec![cc(), opt(c(&[ZWJ])), opt(n())]);
    let symbol = || seq(vec![c(&[SYMBOL]), opt(c(&[N]))]);
    // No Devanagari character has the post-base matra category, so
    // `SM? MPst` never matches and is left out.
    let matra_group = || seq(vec![star(z()), c(&[M]), opt(c(&[N])), opt(c(&[H]))]);
    let syllable_tail = || {
        seq(vec![
            opt(seq(vec![opt(z()), c(&[SM]), opt(c(&[SM])), opt(c(&[ZWNJ]))])),
            star(c(&[A])),
        ])
    };
    let halant_group = || seq(vec![opt(z()), c(&[H]), opt(seq(vec![c(&[ZWJ]), opt(c(&[N]))]))]);
    let final_halant_group = || alt(vec![halant_group(), seq(vec![c(&[H]), c(&[ZWNJ])])]);
    let medial_group = || opt(c(&[CM]));
    let halant_or_matra_group = || alt(vec![final_halant_group(), star(matra_group())]);
    let complex_syllable_tail = || {
        seq(vec![
            star(seq(vec![halant_group(), cn()])),
            medial_group(),
            halant_or_matra_group(),
            syllable_tail(),
        ])
    };
    let consonant_syllable = seq(vec![opt(c(&[REPHA, CS])), cn(), complex_syllable_tail()]);
    let vowel_syllable = seq(vec![opt(reph()), c(&[V]), opt(n()), alt(vec![c(&[ZWJ]), complex_syllable_tail()])]);
    let standalone_cluster = seq(vec![
        alt(vec![
            seq(vec![opt(c(&[REPHA, CS])), c(&[PLACEHOLDER])]),
            seq(vec![opt(reph()), c(&[DOTTEDCIRCLE])]),
        ]),
        opt(n()),
        complex_syllable_tail(),
    ]);
    let symbol_cluster = seq(vec![symbol(), syllable_tail()]);
    let broken_cluster = seq(vec![opt(reph()), opt(n()), complex_syllable_tail()]);
    vec![
        (syl::CONSONANT, consonant_syllable),
        (syl::VOWEL, vowel_syllable),
        (syl::STANDALONE, standalone_cluster),
        (syl::SYMBOL, symbol_cluster),
        (syl::BROKEN, broken_cluster),
    ]
}

fn machine_source(dfa: &Dfa) -> String {
    let mut out = String::from(
        "//! The Indic syllable machine: a DFA over Indic categories, generated by\n\
         //! `indic_patterns.rs` from the syllable patterns. Do not edit.\n\n\
         /// Next state for each state and category; `u16::MAX` stops the scan.\n",
    );
    out.push_str(&format!(
        "pub(crate) static SYLLABLE_NEXT: [[u16; {CATEGORIES}]; {}] = [\n",
        dfa.next.len()
    ));
    for row in &dfa.next {
        let cells: Vec<String> = row
            .iter()
            .map(|&v| if v == DEAD { "X".to_string() } else { v.to_string() })
            .collect();
        out.push_str(&format!("    [{}],\n", cells.join(", ")));
    }
    out.push_str("];\n\n/// The syllable kind each state accepts; `u8::MAX` for none.\n");
    out.push_str(&format!("pub(crate) static SYLLABLE_ACCEPT: [u8; {}] = [\n", dfa.accept.len()));
    for chunk in dfa.accept.chunks(20) {
        let cells: Vec<String> = chunk.iter().map(|a| a.map_or("N".to_string(), |k| k.to_string())).collect();
        out.push_str(&format!("    {},\n", cells.join(", ")));
    }
    out.push_str("];\n\nconst X: u16 = u16::MAX;\nconst N: u8 = u8::MAX;\n");
    out
}

#[test]
fn machine_is_current() {
    let dfa = build_dfa();
    assert!(dfa.next.len() < MAX_DFA_STATES);
    let next: Vec<[u16; CATEGORIES]> = SYLLABLE_NEXT.to_vec();
    let accept: Vec<u8> = dfa.accept.iter().map(|a| a.unwrap_or(NO_ACCEPT)).collect();
    assert!(
        next == dfa.next && accept == SYLLABLE_ACCEPT,
        "indic_machine.rs is out of date: run `cargo test -p tools-font write_indic_machine -- --ignored`"
    );
}

#[test]
#[ignore]
fn write_indic_machine() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/shape/indic_machine.rs");
    std::fs::write(path, machine_source(&build_dfa())).unwrap();
}
