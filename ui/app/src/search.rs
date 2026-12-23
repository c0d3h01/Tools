//! Tool search. Pure, so it is tested without a browser.
use crate::registry::{Tool, TOOLS};

/// Words that say nothing about which tool is meant.
const FILLER: [&str; 12] = ["a", "an", "the", "my", "to", "into", "make", "how", "do", "i", "of", "for"];

/// What people type, and the word the registry uses for it.
const SAME: [(&str, &str); 9] = [
    ("smaller", "shrink"),
    ("reduce", "shrink"),
    ("photo", "image"),
    ("picture", "image"),
    ("jpeg", "jpg"),
    ("doc", "word"),
    ("xls", "excel"),
    ("erase", "remove"),
    ("scan", "ocr"),
];

fn starts(text: &str, word: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w.starts_with(word))
}

/// How well one word fits a tool: lower is better.
fn word_score(tool: &Tool, name: &str, word: &str) -> Option<u32> {
    let one = |w: &str| {
        if name.starts_with(w) {
            Some(0)
        } else if starts(name, w) {
            Some(1)
        } else if starts(tool.keywords, w) {
            Some(3)
        } else if w.len() > 2 && (starts(&tool.line.to_ascii_lowercase(), w) || starts(&tool.category.name().to_ascii_lowercase(), w)) {
            Some(6)
        } else {
            None
        }
    };
    let singular = word.strip_suffix('s').filter(|w| w.len() > 2);
    let same = SAME.iter().find(|(from, _)| *from == word).map(|(_, to)| *to);
    one(word).or_else(|| singular.and_then(one)).or_else(|| same.and_then(one))
}

/// The best matches first. An empty query returns every tool. If no tool has
/// all the words, tools with some of them are better than an empty list.
pub fn search(query: &str) -> Vec<&'static Tool> {
    let query = query.trim().to_ascii_lowercase();
    let words: Vec<&str> = query
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty() && !FILLER.contains(w))
        .collect();
    if words.is_empty() {
        return TOOLS.iter().collect();
    }
    let run = |partial: bool| {
        let mut hits: Vec<(u32, &Tool)> = TOOLS
            .iter()
            .filter_map(|tool| {
                let name = tool.name.to_ascii_lowercase();
                let scores: Vec<Option<u32>> = words.iter().map(|w| word_score(tool, &name, w)).collect();
                let found = scores.iter().flatten().count();
                if found == 0 || (!partial && found < words.len()) {
                    return None;
                }
                // The whole phrase beats the same words in another order.
                let phrase = if name.contains(&query) || tool.keywords.contains(&query) {
                    0
                } else {
                    10
                };
                Some((phrase + scores.iter().map(|s| s.unwrap_or(20)).sum::<u32>(), tool))
            })
            .collect();
        hits.sort_by_key(|(score, _)| *score);
        hits.into_iter().map(|(_, t)| t).collect::<Vec<_>>()
    };
    let all = run(false);
    if all.is_empty() {
        run(true)
    } else {
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyday_words_find_the_tool() {
        for (query, id) in [
            ("shrink pdf", "compress"),
            ("make pdf smaller", "compress"),
            ("reduce size", "compress"),
            ("join pdfs", "merge"),
            ("combine pdf", "merge"),
            ("hide text", "redact"),
            ("black out", "redact"),
            ("image to text", "ocr"),
            ("pdf to word", "pdf-to-word"),
            ("word to pdf", "word-to-pdf"),
            ("remove password", "unlock"),
            ("photo to pdf", "jpg-to-pdf"),
            ("delete page", "remove-pages"),
            ("format json", "format-json"),
            ("zip", "zip-files"),
        ] {
            assert_eq!(search(query).first().map(|t| t.id), Some(id), "{query}");
        }
    }

    #[test]
    fn nonsense_finds_nothing_and_blank_finds_everything() {
        assert!(search("qwxyz").is_empty());
        assert_eq!(search("  ").len(), TOOLS.len());
    }

    #[test]
    fn ids_are_unique() {
        let mut ids: Vec<_> = TOOLS.iter().map(|t| t.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), TOOLS.len());
    }
}
