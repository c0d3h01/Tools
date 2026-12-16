use super::*;
use crate::model::writer::{container, lstm_component, unicharset_text, Rng};
use crate::model::{CodeSeq, Recoder};

const BLANK: usize = 0;

/// Frames over `classes` outputs: each entry puts `p` on a code and the rest
/// on the blank (code 0 here).
fn frames(classes: usize, seq: &[(usize, f32)]) -> Vec<f32> {
    let mut v = vec![0.0; classes * seq.len()];
    for (t, &(c, p)) in seq.iter().enumerate() {
        v[t * classes + c] += p;
        v[t * classes + BLANK] += 1.0 - p;
    }
    v
}

fn recoder(codes: &[&[u32]]) -> Recoder {
    Recoder::from_codes(
        codes
            .iter()
            .map(|c| CodeSeq {
                self_normalized: true,
                codes: c.to_vec(),
            })
            .collect(),
    )
    .unwrap()
}

fn ids(chars: &[DecodedChar]) -> Vec<u32> {
    chars.iter().map(|c| c.unichar).collect()
}

#[test]
fn blanks_and_repeats() {
    let rec = Recoder::pass_through(4);
    let opts = DecodeOptions::default();
    // a a _ a b b  ->  a a b
    let p = frames(4, &[(1, 0.9), (1, 0.9), (0, 1.0), (1, 0.8), (2, 0.95), (2, 0.9)]);
    let chars = decode_with(&rec, BLANK, &p, 4, &opts);
    assert_eq!(ids(&chars), [1, 1, 2]);
    assert_eq!(chars.iter().map(|c| (c.start, c.end)).collect::<Vec<_>>(), [(0, 2), (3, 4), (4, 6)]);
    assert!((chars[1].prob - 0.8).abs() < 1e-6);
    // A run without a blank is one character.
    let p = frames(4, &[(3, 0.9), (3, 0.9), (3, 0.9)]);
    assert_eq!(ids(&decode_with(&rec, BLANK, &p, 4, &opts)), [3]);
    // Nothing but blanks.
    assert!(decode_with(&rec, BLANK, &frames(4, &[(0, 1.0); 5]), 4, &opts).is_empty());
    assert!(decode_with(&rec, BLANK, &[], 4, &opts).is_empty());
}

#[test]
fn beam_sums_alignments() {
    // Each frame alone prefers the blank (0.6), but "a" has total
    // probability 0.64 against 0.36 for nothing.
    let rec = Recoder::pass_through(2);
    let p = frames(2, &[(1, 0.4), (1, 0.4)]);
    let chars = decode_with(&rec, BLANK, &p, 2, &DecodeOptions::default());
    assert_eq!(ids(&chars), [1]);
    // Two hypotheses are enough to keep "a" alive through the first frame;
    // one is not.
    let narrow = DecodeOptions {
        beam_width: 2,
        top_codes: 1,
        min_prob: 0.0,
    };
    assert_eq!(ids(&decode_with(&rec, BLANK, &p, 2, &narrow)), [1]);
    let single = DecodeOptions { beam_width: 1, ..narrow };
    assert!(decode_with(&rec, BLANK, &p, 2, &single).is_empty());
}

#[test]
fn multi_code_characters() {
    // 0 blank/space, 1 = [3], 2 = [3, 4], 3 = [3, 5], 4 = [6, 6] (needs a
    // blank between its codes), 5 = [7]
    let rec = recoder(&[&[0], &[3], &[3, 4], &[3, 5], &[6, 6], &[7]]);
    let opts = DecodeOptions::default();
    let p = frames(
        8,
        &[
            (3, 0.9),
            (3, 0.9),
            (5, 0.9),
            (0, 1.0),
            (3, 0.9),
            (0, 1.0),
            (3, 0.9),
            (4, 0.9),
            (4, 0.9),
        ],
    );
    let chars = decode_with(&rec, 0, &p, 8, &opts);
    assert_eq!(ids(&chars), [3, 1, 2]);
    assert_eq!((chars[0].start, chars[0].end), (0, 3));
    assert_eq!((chars[2].start, chars[2].end), (6, 9));
    let p = frames(8, &[(6, 0.9), (0, 1.0), (6, 0.9), (7, 0.9)]);
    assert_eq!(ids(&decode_with(&rec, 0, &p, 8, &opts)), [4, 5]);
    // A code that starts no character is ignored; a dangling start is dropped.
    let p = frames(8, &[(5, 0.9), (7, 0.9), (0, 1.0), (6, 0.95)]);
    assert_eq!(ids(&decode_with(&rec, 0, &p, 8, &opts)), [5]);
}

#[test]
fn confidence_scale() {
    assert_eq!(confidence(1.0), 100.0);
    assert!((confidence(0.5) - (100.0 + 35.0 * 0.5f32.ln())).abs() < 1e-4);
    assert_eq!(confidence(0.0), 0.0);
}

fn model(chars: &[(&str, u32, &str, u32)]) -> Model {
    let mut rng = Rng(1);
    let net = crate::model::tests::small_net(&mut rng, true, chars.len());
    let lstm = lstm_component(&net, "s", 1, 2, Some((&unicharset_text(chars), None)));
    Model::load(&container(&[(17, lstm)])).unwrap()
}

fn ch(unichar: u32, start: usize) -> DecodedChar {
    DecodedChar {
        unichar,
        start,
        end: start + 1,
        prob: 0.9,
    }
}

const BEH: &str = "\u{628}";
const LAM: &str = "\u{644}";

fn arabic_model() -> Model {
    model(&[
        (" ", 0, "Common", 10),
        ("Joined", 7, "Latin", 0),
        ("|Broken|0|1", 15, "Common", 0),
        ("a", 3, "Latin", 0),
        ("b", 3, "Latin", 0),
        ("1", 8, "Common", 2),
        (BEH, 1, "Arabic", 13),
        (LAM, 1, "Arabic", 13),
        ("\u{661}", 8, "Arabic", 5),
    ])
}

#[test]
fn words_split_at_spaces() {
    let m = arabic_model();
    // "ab 1" with the special entries and repeated spaces dropped.
    let chars = [ch(0, 0), ch(3, 1), ch(1, 2), ch(4, 3), ch(0, 4), ch(0, 5), ch(5, 6), ch(0, 7)];
    let (w, rtl) = words(&m, &chars);
    assert!(!rtl);
    assert_eq!(w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["ab", "1"]);
    assert_eq!((w[0].start, w[0].end, w[1].start), (1, 4, 6));
    assert!((w[0].confidence - confidence(0.9)).abs() < 1e-4);
}

#[test]
fn right_to_left_lines_come_out_in_logical_order() {
    let m = arabic_model();
    // Visual, left to right: "ab", BEH LAM, LAM BEH BEH.
    let chars = [
        ch(3, 0),
        ch(4, 1),
        ch(0, 2),
        ch(6, 3),
        ch(7, 4),
        ch(0, 5),
        ch(7, 6),
        ch(6, 7),
        ch(6, 8),
    ];
    let (w, rtl) = words(&m, &chars);
    assert!(rtl);
    let texts: Vec<String> = w.iter().map(|w| w.text.clone()).collect();
    assert_eq!(texts, [format!("{BEH}{BEH}{LAM}"), format!("{LAM}{BEH}"), "ab".to_string()]);
    assert!(w[0].rtl && !w[2].rtl);
    // Positions stay visual.
    assert_eq!((w[0].start, w[0].end), (6, 9));
    // Digits inside a right-to-left word keep their order.
    let chars = [ch(5, 0), ch(8, 1), ch(6, 2), ch(7, 3)];
    let (w, _) = words(&m, &chars);
    assert_eq!(w[0].text, format!("{LAM}{BEH}1\u{661}"));
    // Two left-to-right words in a right-to-left line keep their order.
    let chars = [
        ch(3, 0),
        ch(0, 1),
        ch(4, 2),
        ch(0, 3),
        ch(6, 4),
        ch(7, 5),
        ch(6, 6),
        ch(7, 7),
        ch(6, 8),
    ];
    let (w, rtl) = words(&m, &chars);
    assert!(rtl);
    assert_eq!(
        w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(),
        [format!("{BEH}{LAM}{BEH}{LAM}{BEH}").as_str(), "a", "b"]
    );
    // A right-to-left word inside a left-to-right line is reversed alone.
    let chars = [ch(3, 0), ch(0, 1), ch(6, 2), ch(7, 3), ch(0, 4), ch(4, 5)];
    let (w, rtl) = words(&m, &chars);
    assert!(!rtl);
    assert_eq!(
        w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(),
        ["a", format!("{LAM}{BEH}").as_str(), "b"]
    );
}
