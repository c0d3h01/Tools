//! Regenerates the subset fixtures in tests/data from fonts installed on
//! the development machine. Ignored by default; run with
//! `cargo test -p tools-font --test make_fixtures -- --ignored`.

mod common;

use tools_font::{checksum, subset, CffOutput, Font, Hinting, SubsetOptions, Tag};

fn glyphs_for(font: &Font, text: &str) -> Vec<u16> {
    let mut g: Vec<u16> = text.chars().filter_map(|c| font.glyph_index(c)).collect();
    g.sort_unstable();
    g.dedup();
    g
}

fn sample_text() -> String {
    let mut s: String = (0x20u8..0x7f).map(|b| b as char).collect();
    s.extend((0xa0u32..0x180).filter_map(char::from_u32));
    s.push_str("ΑΒΓΔαβγδЖжЯя€‘’“”–—…ﬁﬂ");
    s
}

#[test]
#[ignore]
fn make_fixtures() {
    let out = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");
    let text = sample_text();

    let data = std::fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf").unwrap();
    let font = Font::parse(&data).unwrap();
    let mut opts = SubsetOptions::new(&glyphs_for(&font, &text));
    opts.keep_glyph_ids = false;
    opts.keep_kern = true;
    opts.hinting = Hinting::Drop;
    let s = subset(&font, &opts).unwrap();
    std::fs::write(format!("{out}/dejavu-sans-subset.ttf"), &s.font).unwrap();

    let data = std::fs::read("/usr/share/fonts/opentype/inter/Inter-Regular.otf").unwrap();
    let font = Font::parse(&data).unwrap();
    let mut opts = SubsetOptions::new(&glyphs_for(&font, &text));
    opts.keep_glyph_ids = false;
    opts.cff_output = CffOutput::NameKeyed;
    let s = subset(&font, &opts).unwrap();
    std::fs::write(format!("{out}/inter-subset.otf"), &s.font).unwrap();
    opts.cff_output = CffOutput::CidKeyed;
    opts.glyphs = glyphs_for(&font, "Hello, world! 0123456789 ÀÉÎõü");
    let s = subset(&font, &opts).unwrap();
    std::fs::write(format!("{out}/inter-subset-cid.otf"), &s.font).unwrap();
}

/// Writes an sfnt from whole tables, with fresh checksums.
fn write_sfnt(version: u32, mut tables: Vec<(Tag, Vec<u8>)>) -> Vec<u8> {
    tables.sort_by_key(|t| t.0);
    let n = tables.len() as u16;
    let entry_selector = 15 - n.leading_zeros() as u16;
    let search_range = 16u16 << entry_selector;
    let mut out = Vec::new();
    out.extend(version.to_be_bytes());
    for v in [n, search_range, entry_selector, n * 16 - search_range] {
        out.extend(v.to_be_bytes());
    }
    let mut offset = 12 + 16 * tables.len();
    let mut body = Vec::new();
    let mut head_at = None;
    for (tag, data) in &tables {
        out.extend(tag.0);
        out.extend(checksum(data).to_be_bytes());
        out.extend((offset as u32).to_be_bytes());
        out.extend((data.len() as u32).to_be_bytes());
        if *tag == Tag::new(b"head") {
            head_at = Some(offset);
        }
        body.extend(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        offset = 12 + 16 * tables.len() + body.len();
    }
    out.extend(body);
    if let Some(h) = head_at {
        let adjust = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
        out[h + 8..h + 12].copy_from_slice(&adjust.to_be_bytes());
    }
    out
}

/// A subset that keeps glyph ids and the layout tables of the original, for
/// the shaping tests: every glyph the cases produce and every glyph mapped
/// from `ranges` is kept.
fn layout_subset(path: &str, fixture: &str, ranges: &[(u32, u32)], keep_kern: bool) -> Vec<u8> {
    let data = std::fs::read(path).unwrap();
    let font = Font::parse(&data).unwrap();
    let cases = common::parse_shaping_cases(
        &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/shaping-expected.txt")).unwrap(),
    );
    let mut glyphs: Vec<u16> = Vec::new();
    for &(a, b) in ranges {
        glyphs.extend((a..=b).filter_map(char::from_u32).filter_map(|c| font.glyph_index(c)));
    }
    for case in cases.iter().filter(|c| c.font == fixture) {
        let o = common::parse_options(&case.options);
        glyphs.extend(font.shape(&case.text, &o.options()).unwrap().iter().map(|g| g.glyph));
    }
    glyphs.sort_unstable();
    glyphs.dedup();
    let mut opts = SubsetOptions::new(&glyphs);
    opts.keep_glyph_ids = true;
    opts.keep_kern = keep_kern;
    opts.hinting = Hinting::Drop;
    let s = subset(&font, &opts).unwrap();
    let sub = Font::parse(&s.font).unwrap();
    let mut tables: Vec<(Tag, Vec<u8>)> = sub
        .table_records()
        .iter()
        .map(|r| (r.tag, sub.table(r.tag).unwrap().to_vec()))
        .collect();
    for tag in [b"GSUB", b"GPOS", b"GDEF"] {
        if let Some(t) = font.table(Tag::new(tag)) {
            tables.push((Tag::new(tag), t.to_vec()));
        }
    }
    let version = u32::from_be_bytes([s.font[0], s.font[1], s.font[2], s.font[3]]);
    write_sfnt(version, tables)
}

/// Regenerates the shaping fixtures. The expected results in
/// `shaping-expected.txt` were then written by an independent shaping
/// implementation run on these files.
#[test]
#[ignore]
fn make_shaping_fixtures() {
    let out = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");
    let latin = [
        (0x20, 0x7e),
        (0xa0, 0x17f),
        (0x300, 0x36f),
        (0x2000, 0x206f),
        (0x20ac, 0x20ac),
        (0x410, 0x44f),
        (0xfb00, 0xfb06),
    ];
    let mut arabic = latin.to_vec();
    arabic.extend([(0x600, 0x6ff), (0xfe70, 0xfeff)]);
    let dejavu = layout_subset(
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "dejavu-sans-shaping.ttf",
        &arabic,
        true,
    );
    std::fs::write(format!("{out}/dejavu-sans-shaping.ttf"), dejavu).unwrap();
    let deva = [
        (0x20, 0x7e),
        (0xa0, 0xa0),
        (0x900, 0x97f),
        (0x1cd0, 0x1cff),
        (0xa8e0, 0xa8ff),
        (0x200c, 0x200d),
        (0x25cc, 0x25cc),
    ];
    // Noto Sans Devanagari 2.006, the unhinted static Regular; set
    // NOTO_SANS_DEVANAGARI to its path if it is not installed there.
    let noto = std::env::var("NOTO_SANS_DEVANAGARI")
        .unwrap_or_else(|_| "/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf".to_string());
    let noto_subset = layout_subset(&noto, "noto-sans-devanagari.ttf", &deva, false);
    std::fs::write(format!("{out}/noto-sans-devanagari.ttf"), noto_subset).unwrap();
}
