//! Hostile input: byte flips, truncations, splices and pathological files
//! must give errors or best-effort documents, never a panic or a hang.
//!
//! The mutation run has a time budget (default 4 seconds; set
//! `TOOLS_PDF_FUZZ_SECS` for longer runs). Cases are deterministic: a failure
//! prints the seed, which reproduces it.

mod common;

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use common::*;
use tools_pdf::{content, Document, Encryption, EncryptionAlgorithm, Limits, LoadOptions, SaveOptions};

/// Everything a tool might do with a file it was handed.
fn exercise(data: Vec<u8>) {
    let opts = LoadOptions {
        limits: Limits {
            max_decoded: 4 << 20,
            ..Limits::default()
        },
        ..Default::default()
    };
    let Ok(mut doc) = Document::load_with(data, &opts) else {
        return;
    };
    let _ = doc.warnings();
    let _ = doc.info("Title");
    let _ = doc.id();
    let n = doc.page_count().unwrap_or(0).min(50);
    if let Ok(infos) = doc.page_infos() {
        for p in infos.iter().take(50) {
            let _ = p.display_size();
            let _ = p.display_matrix();
        }
    }
    for i in 0..n {
        if let Ok(c) = doc.page_content(i) {
            if let Ok(ops) = content::parse(&c) {
                let _ = content::serialize(&ops);
            }
        }
    }
    let all: Vec<usize> = (0..n).collect();
    let _ = doc.images_on_pages(&all);
    if n > 0 {
        let _ = Document::merge(&[&doc, &doc]);
        if let Ok(mut copy) = doc.extract_pages(&[n - 1, 0]) {
            let _ = copy.page_as_form(0);
            let _ = copy.rotate_pages(&[0], 90);
            let _ = copy.duplicate_page(0);
            let _ = copy.delete_pages(&[1]);
            let _ = copy.add_content(0, b"0 0 1 rg 0 0 5 5 re f", true);
            let _ = copy.save(&SaveOptions::default());
        }
        let _ = doc.set_page_order(&[0, 0]);
        let _ = doc.add_content(0, b"q Q", false);
    }
    if let Ok(items) = doc.outline() {
        let _ = tools_pdf::remap_outline(&items, |p| Some(p + 1));
        let _ = doc.set_outline(&items);
    }
    let _ = doc.form_fields();
    let _ = doc.flatten_form();
    if n > 0 {
        if let Ok(f) = doc.add_standard_font(tools_pdf::StandardFont::Helvetica) {
            if let Ok(g) = doc.layout_text(f, "Fuzz") {
                let _ = doc.draw_text(0, &tools_pdf::TextRun::new(f, 12.0, g, 10.0, 10.0));
            }
        }
    }
    let _ = doc.dedupe_streams();
    for opts in [SaveOptions::default(), SaveOptions::plain(), SaveOptions::repair()] {
        if let Ok(out) = doc.save(&opts) {
            let back = Document::load(out).expect("our own output must load");
            let _ = back.page_count();
        }
    }
    let enc = Encryption {
        algorithm: EncryptionAlgorithm::Aes128,
        ..Encryption::aes256("", "owner", &[5; 32])
    };
    let opts = SaveOptions {
        encryption: Some(enc),
        ..Default::default()
    };
    if let Ok(out) = doc.save(&opts) {
        let back = Document::load(out).expect("our own encrypted output must load");
        let _ = back.page_count();
    }
}

fn mutate(rng: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut d = src.to_vec();
    const TOKENS: &[&[u8]] = &[
        b"<<",
        b">>",
        b"[",
        b"]",
        b"(",
        b")",
        b"<",
        b"R",
        b" 0 R",
        b"obj",
        b"endobj",
        b"stream\n",
        b"endstream",
        b"xref",
        b"trailer",
        b"startxref",
        b"99999999999999999999",
        b"-1",
        b"/Length 0 R",
        b"%%EOF",
        b"\\",
        b"/Kids [1 0 R]",
        b"/Filter /FlateDecode",
        b"/Type /Pages",
        b"1e308",
        b"0.",
    ];
    let rounds = 1 + rng.below(4);
    for _ in 0..rounds {
        if d.is_empty() {
            break;
        }
        let at = rng.below(d.len());
        match rng.below(6) {
            0 => d[at] = rng.next() as u8,
            1 => d[at] ^= 1 << rng.below(8),
            2 => d.truncate(at),
            3 => {
                let len = rng.below(64).min(d.len() - at);
                d.drain(at..at + len);
            }
            4 => {
                let t = TOKENS[rng.below(TOKENS.len())];
                d.splice(at..at, t.iter().copied());
            }
            _ => {
                let from = rng.below(d.len());
                let len = rng.below(200).min(d.len() - from);
                let chunk = d[from..from + len].to_vec();
                d.splice(at..at, chunk);
            }
        }
    }
    d
}

/// Runs cases on a worker thread; fails on a panic or on a case that takes
/// longer than `per_case`.
fn run_cases(label: &str, cases: Box<dyn FnMut() -> Option<(String, Vec<u8>)> + Send>, per_case: Duration) -> usize {
    let (tx, rx) = mpsc::channel::<String>();
    let mut cases = cases;
    let worker = thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let mut count = 0;
            while let Some((name, data)) = cases() {
                if tx.send(name).is_err() {
                    break;
                }
                exercise(data);
                count += 1;
            }
            count
        })
        .unwrap();
    let mut last = String::from("(none)");
    loop {
        match rx.recv_timeout(per_case) {
            Ok(name) => last = name,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                panic!("{label}: case {last} took longer than {per_case:?}")
            }
        }
    }
    match worker.join() {
        Ok(n) => n,
        Err(_) => panic!("{label}: case {last} panicked"),
    }
}

fn budget() -> Duration {
    let secs = std::env::var("TOOLS_PDF_FUZZ_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4.0);
    Duration::from_secs_f64(secs)
}

#[test]
fn mutations() {
    // Encrypted files with an empty user password open without one.
    let files: Vec<(&str, Vec<u8>)> = LOADABLE
        .iter()
        .chain(&["enc_owner_only_rc4.pdf", "enc_owner_only.pdf", "outline.pdf"])
        .map(|n| (*n, fixture(n)))
        .collect();
    let deadline = Instant::now() + budget();
    let mut seed = 0u64;
    let cases = Box::new(move || {
        if Instant::now() > deadline {
            return None;
        }
        seed += 1;
        let (name, src) = &files[(seed as usize) % files.len()];
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        Some((format!("{name} seed {seed}"), mutate(&mut rng, src)))
    });
    let n = run_cases("mutations", cases, Duration::from_secs(20));
    assert!(n > 0);
    eprintln!("fuzz: {n} mutated files");
}

#[test]
fn every_truncation_of_small_files() {
    let files: Vec<(&str, Vec<u8>)> = ["xrefstream.pdf", "hybrid.pdf", "tree_cycle.pdf"]
        .iter()
        .map(|n| (*n, fixture(n)))
        .collect();
    let mut fi = 0;
    let mut len = 0;
    let cases = Box::new(move || loop {
        let (name, d) = files.get(fi)?;
        if len > d.len() {
            fi += 1;
            len = 0;
            continue;
        }
        let case = (format!("{name} cut at {len}"), d[..len].to_vec());
        len += 7;
        return Some(case);
    });
    run_cases("truncations", cases, Duration::from_secs(20));
}

fn wrap(body: &[u8]) -> Vec<u8> {
    let mut d = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n3 0 obj\n".to_vec();
    d.extend_from_slice(body);
    d.extend_from_slice(b"\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n");
    d
}

#[test]
fn pathological_files() {
    let mut list: Vec<(String, Vec<u8>)> = Vec::new();
    // Deep nesting.
    for open in [&b"["[..], b"<< /A ", b"<< /Kids [", b"[<< /A ["] {
        let body: Vec<u8> = open.iter().copied().cycle().take(open.len() * 200_000).collect();
        list.push((format!("nesting {}", String::from_utf8_lossy(open)), wrap(&body)));
    }
    // A decompression bomb (64 MB of zeros) against a 4 MB limit.
    let bomb = tools_pdf::filters::flate_encode(&vec![0u8; 64 << 20], 9);
    let mut body = format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] /Contents 4 0 R >>\nendobj\n4 0 obj\n<< /Filter [/FlateDecode /FlateDecode] /Length {} >>\nstream\n", bomb.len()).into_bytes();
    body.extend_from_slice(&tools_pdf::filters::flate_encode(&bomb, 9));
    body.extend_from_slice(b"\nendstream");
    list.push(("bomb".into(), wrap(&body)));
    // References that loop: lengths, page tree, resources, contents.
    list.push((
        "ref loop".into(),
        wrap(b"<< /Type /Page /Parent 3 0 R /Resources 3 0 R /Contents 3 0 R /MediaBox 3 0 R >>"),
    ));
    list.push((
        "length loop".into(),
        wrap(b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>\nendobj\n4 0 obj\n<< /Length 5 0 R >>\nstream\nq Q\nendstream\nendobj\n5 0 obj\n4 0 R"),
    ));
    // A /Prev chain that loops and an xref stream that points at itself.
    let mut d = wrap(b"<< /Type /Page /Parent 2 0 R >>");
    let x = d.len();
    d.extend_from_slice(
        format!("xref\n0 1\n0000000000 65535 f \ntrailer\n<< /Size 4 /Root 1 0 R /Prev {x} >>\nstartxref\n{x}\n%%EOF\n").as_bytes(),
    );
    list.push(("prev loop".into(), d));
    list.push((
        "objstm self".into(),
        wrap(b"<< /Type /Page /Parent 2 0 R >>\nendobj\n9 0 obj\n<< /Type /ObjStm /N 1000000 /First 4 /Length 8 >>\nstream\n9 0 9 0\nendstream"),
    ));
    // Huge counts and sizes.
    list.push((
        "huge xref".into(),
        b"%PDF-1.4\nxref\n0 4000000000\ntrailer\n<< /Size 4000000000 >>\nstartxref\n9\n%%EOF".to_vec(),
    ));
    list.push((
        "huge image".into(),
        wrap(b"<< /Type /Page /Parent 2 0 R /Resources << /XObject << /I 4 0 R >> >> >>\nendobj\n4 0 obj\n<< /Subtype /Image /Width 4000000000 /Height 4000000000 /Length 0 >>\nstream\n\nendstream"),
    ));
    list.push(("only header".into(), b"%PDF-".to_vec()));
    list.push((
        "garbage".into(),
        (0..100_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect(),
    ));
    list.push(("many objects".into(), {
        let mut d = b"%PDF-1.4\n".to_vec();
        for i in 1..200_000 {
            d.extend_from_slice(format!("{i} 0 obj {i} 0 R endobj\n").as_bytes());
        }
        d
    }));
    let mut it = list.into_iter();
    let started = Instant::now();
    run_cases("pathological", Box::new(move || it.next()), Duration::from_secs(60));
    assert!(started.elapsed() < Duration::from_secs(120));
}
