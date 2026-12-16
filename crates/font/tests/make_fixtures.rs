//! Regenerates the subset fixtures in tests/data from fonts installed on
//! the development machine. Ignored by default; run with
//! `cargo test -p tools-font --test make_fixtures -- --ignored`.

use tools_font::{subset, CffOutput, Font, Hinting, SubsetOptions};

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
