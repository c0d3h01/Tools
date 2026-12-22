//! The recoder: the sequence of network output codes that spells each
//! character.
//!
//! Languages with large character sets do not give every character its own
//! output. Each character is a short code sequence instead (for Han, a
//! radical, a stroke count and an index; for Hangul, its jamo), so the
//! network needs far fewer outputs. Small alphabets use one code per
//! character.
//!
//! Serialized form (inside the network component or as its own component):
//!
//! ```text
//! u32 count                    one entry per character set entry, in id order
//! entry: i8 self_normalized    1 if this entry is the canonical one for its code
//!        i32 length            1..=9
//!        i32 code[length]
//! ```

use super::reader::Reader;
use crate::error::{corrupt, Error, Result};

/// The longest code sequence allowed by the format.
pub const MAX_CODE_LEN: usize = 9;

/// The largest code value accepted (well above any real model's outputs).
const MAX_CODE: i32 = 1 << 20;

/// The code sequence of one character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeSeq {
    /// Whether this is the canonical character for its code sequence when
    /// several characters share one.
    pub self_normalized: bool,
    /// The codes, in output order.
    pub codes: Vec<u32>,
}

/// One node of the decoding trie.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrieNode {
    /// `(code, child node)` pairs, sorted by code.
    pub children: Vec<(u32, u32)>,
    /// The character whose code sequence ends here.
    pub unichar: Option<u32>,
}

impl TrieNode {
    /// The child reached by `code`.
    pub fn child(&self, code: u32) -> Option<u32> {
        self.children
            .binary_search_by_key(&code, |&(c, _)| c)
            .ok()
            .map(|i| self.children[i].1)
    }
}

/// Maps characters to code sequences and back.
#[derive(Debug, Clone, PartialEq)]
pub struct Recoder {
    encoder: Vec<CodeSeq>,
    code_range: usize,
    trie: Vec<TrieNode>,
}

impl Recoder {
    /// Reads the serialized form; returns the recoder and the bytes it took.
    pub fn parse(data: &[u8], swap: bool) -> Result<(Recoder, usize)> {
        let mut r = Reader::new(data, swap);
        let n = r.count(50_000_000, "the character code table")?;
        let mut encoder = Vec::with_capacity(n.min(data.len() / 5 + 1));
        for _ in 0..n {
            let self_normalized = r.i8("the character code table")? != 0;
            let len = r.i32("the character code table")?;
            if !(1..=MAX_CODE_LEN as i32).contains(&len) {
                return Err(corrupt(format!("a character has a code sequence of length {len}")));
            }
            let mut codes = Vec::with_capacity(len as usize);
            for _ in 0..len {
                let c = r.i32("the character code table")?;
                if !(0..MAX_CODE).contains(&c) {
                    return Err(corrupt(format!("a character has the code {c}")));
                }
                codes.push(c as u32);
            }
            encoder.push(CodeSeq { self_normalized, codes });
        }
        let used = r.position();
        Ok((Recoder::from_codes(encoder)?, used))
    }

    /// One code per character: character `i` is code `i`.
    pub fn pass_through(size: usize) -> Recoder {
        let encoder = (0..size as u32)
            .map(|i| CodeSeq {
                self_normalized: true,
                codes: vec![i],
            })
            .collect();
        // Cannot fail: every code is distinct and short.
        Recoder::from_codes(encoder).unwrap_or(Recoder {
            encoder: Vec::new(),
            code_range: 0,
            trie: vec![TrieNode::default()],
        })
    }

    /// Builds the decoding trie from per-character code sequences.
    pub fn from_codes(encoder: Vec<CodeSeq>) -> Result<Recoder> {
        let mut code_range = 0usize;
        let mut trie = vec![TrieNode::default()];
        for (id, seq) in encoder.iter().enumerate() {
            if seq.codes.is_empty() || seq.codes.len() > MAX_CODE_LEN {
                return Err(corrupt("a character has an empty code sequence"));
            }
            let mut node = 0usize;
            for &c in &seq.codes {
                code_range = code_range.max(c as usize + 1);
                node = match trie[node].child(c) {
                    Some(n) => n as usize,
                    None => {
                        let new = trie.len() as u32;
                        let children = &mut trie[node].children;
                        let at = children.partition_point(|&(k, _)| k < c);
                        children.insert(at, (c, new));
                        trie.push(TrieNode::default());
                        new as usize
                    }
                };
            }
            // The canonical entry wins; otherwise the first one stays.
            if seq.self_normalized || trie[node].unichar.is_none() {
                trie[node].unichar = Some(id as u32);
            }
        }
        Ok(Recoder { encoder, code_range, trie })
    }

    /// One more than the largest code used.
    pub fn code_range(&self) -> usize {
        self.code_range
    }

    /// Number of characters.
    pub fn len(&self) -> usize {
        self.encoder.len()
    }

    /// Whether there are no characters.
    pub fn is_empty(&self) -> bool {
        self.encoder.is_empty()
    }

    /// The code sequence of character `id`.
    pub fn encode(&self, id: usize) -> Option<&CodeSeq> {
        self.encoder.get(id)
    }

    /// The character spelled by exactly `codes`.
    pub fn decode(&self, codes: &[u32]) -> Option<u32> {
        let mut node = 0usize;
        for &c in codes {
            node = self.trie[node].child(c)? as usize;
        }
        self.trie[node].unichar
    }

    /// The decoding trie; node 0 is the root.
    pub fn trie(&self) -> &[TrieNode] {
        &self.trie
    }

    /// Checks the space (character 0) is the single code 0, as the network
    /// expects.
    pub(crate) fn check_space(&self) -> Result<()> {
        match self.encoder.first() {
            Some(seq) if seq.codes.first() == Some(&0) => Ok(()),
            Some(_) => Err(corrupt("its character codes are garbled (the space has the wrong code)")),
            None => Err(Error::Corrupt("its character code table is empty".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(entries: &[(i8, &[i32])]) -> Vec<u8> {
        let mut b = (entries.len() as u32).to_le_bytes().to_vec();
        for (sn, codes) in entries {
            b.push(*sn as u8);
            b.extend((codes.len() as i32).to_le_bytes());
            for c in *codes {
                b.extend(c.to_le_bytes());
            }
        }
        b
    }

    #[test]
    fn multi_code_characters_decode() {
        let data = bytes(&[(1, &[0]), (1, &[1, 5, 7]), (1, &[1, 5, 8]), (0, &[2]), (1, &[2]), (1, &[1, 6])]);
        let (rec, used) = Recoder::parse(&data, false).unwrap();
        assert_eq!(used, data.len());
        assert_eq!(rec.code_range(), 9);
        assert_eq!(rec.decode(&[1, 5, 7]), Some(1));
        assert_eq!(rec.decode(&[1, 5, 8]), Some(2));
        assert_eq!(rec.decode(&[1, 5]), None);
        assert_eq!(rec.decode(&[1, 6]), Some(5));
        // Two characters share [2]: the self-normalized one decodes.
        assert_eq!(rec.decode(&[2]), Some(4));
        assert_eq!(rec.encode(1).unwrap().codes, vec![1, 5, 7]);
        rec.check_space().unwrap();
        assert_eq!(rec.trie()[0].children.len(), 3);
    }

    #[test]
    fn rejects_bad_tables() {
        assert!(Recoder::parse(&bytes(&[(1, &[])]), false).is_err());
        assert!(Recoder::parse(&bytes(&[(1, &[1; 10])]), false).is_err());
        assert!(Recoder::parse(&bytes(&[(1, &[-3])]), false).is_err());
        let data = bytes(&[(1, &[0, 1])]);
        assert!(Recoder::parse(&data[..data.len() - 1], false).is_err());
        let (rec, _) = Recoder::parse(&bytes(&[(1, &[3])]), false).unwrap();
        assert!(rec.check_space().is_err());
    }

    #[test]
    fn pass_through_is_identity() {
        let rec = Recoder::pass_through(4);
        assert_eq!(rec.code_range(), 4);
        assert_eq!(rec.decode(&[3]), Some(3));
    }
}
