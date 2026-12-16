//! Integration tests on the fixtures in tests/data: outlines, metrics,
//! character mapping and kerning against reference dumps, and subsetting
//! round trips.

mod common;

use common::{check_against_dump, parse_dump};
use tools_font::{checksum, collection_len, pdf_flags, subset, CffOutput, Error, Font, Hinting, OutlineKind, Subset, SubsetOptions, Tag};

const CALADEA: &[u8] = include_bytes!("data/caladea-regular.ttf");
const DEJAVU: &[u8] = include_bytes!("data/dejavu-sans-subset.ttf");
const INTER: &[u8] = include_bytes!("data/inter-subset.otf");
const INTER_CID: &[u8] = include_bytes!("data/inter-subset-cid.otf");

fn dump(name: &str) -> common::Dump {
    let path = format!("{}/tests/data/{name}.dump.txt", env!("CARGO_MANIFEST_DIR"));
    parse_dump(&std::fs::read_to_string(path).unwrap())
}

#[test]
fn caladea_matches_reference() {
    let font = Font::parse(CALADEA).unwrap();
    assert_eq!(font.kind(), OutlineKind::TrueType);
    let n = check_against_dump(&font, &dump("caladea-regular"), 1.0);
    assert!(n > 250);
}

#[test]
fn dejavu_subset_matches_reference() {
    let font = Font::parse(DEJAVU).unwrap();
    let n = check_against_dump(&font, &dump("dejavu-sans-subset"), 1.0);
    assert_eq!(n, 367);
}

#[test]
fn inter_subset_matches_reference() {
    let font = Font::parse(INTER).unwrap();
    assert_eq!(font.kind(), OutlineKind::Cff);
    assert!(!font.is_cid_keyed());
    let n = check_against_dump(&font, &dump("inter-subset"), 1.0);
    assert_eq!(n, 338);
}

#[test]
fn inter_cid_subset_matches_reference() {
    let font = Font::parse(INTER_CID).unwrap();
    assert!(font.is_cid_keyed());
    let n = check_against_dump(&font, &dump("inter-subset-cid"), 1.0);
    assert_eq!(n, 26);
}

#[test]
fn header_values_match_reference() {
    for (data, name) in [
        (CALADEA, "caladea-regular"),
        (DEJAVU, "dejavu-sans-subset"),
        (INTER, "inter-subset"),
        (INTER_CID, "inter-subset-cid"),
    ] {
        let font = Font::parse(data).unwrap();
        let d = dump(name);
        let h = font.head();
        assert_eq!([h.x_min as i64, h.y_min as i64, h.x_max as i64, h.y_max as i64], d.bbox, "{name}");
        assert_eq!(font.hhea().ascender as i64, d.ascender, "{name}");
        assert_eq!(font.hhea().descender as i64, d.descender, "{name}");
        assert_eq!(font.names().postscript_name.as_deref(), Some(d.ps_name.as_str()), "{name}");
        assert!(font.table_checksums().iter().all(|c| c.matches()), "{name}");
    }
}

#[test]
fn kerning_matches_reference() {
    let font = Font::parse(DEJAVU).unwrap();
    assert!(font.has_kerning());
    let d = dump("dejavu-sans-subset");
    assert_eq!(d.kern.len(), 61);
    for &(l, r, v) in &d.kern {
        assert_eq!(font.kerning(l, r) as i64, v, "pair {l} {r}");
    }
    // Every other pair among the characters the reference looked at is 0.
    let chars = "AVTWYLPFaeoyvw.,";
    let ids: Vec<u16> = chars.chars().map(|c| font.glyph_index(c).unwrap()).collect();
    for &l in &ids {
        for &r in &ids {
            if !d.kern.iter().any(|k| k.0 == l && k.1 == r) {
                assert_eq!(font.kerning(l, r), 0, "pair {l} {r}");
            }
        }
    }
    assert!(!Font::parse(CALADEA).unwrap().has_kerning());
}

#[test]
fn text_mapping_and_width() {
    let font = Font::parse(DEJAVU).unwrap();
    let a = font.glyph_index('A').unwrap();
    let v = font.glyph_index('V').unwrap();
    let placed = font.map_text("AV\u{4e00}");
    assert_eq!(placed.len(), 3);
    assert_eq!((placed[0].ch, placed[0].glyph), ('A', a));
    assert_eq!(placed[0].kern, font.kerning(a, v));
    assert!(placed[0].kern < 0);
    assert_eq!(placed[2].glyph, 0, "a missing character maps to .notdef");
    let units: i32 = placed.iter().map(|g| g.advance as i32 + g.kern as i32).sum();
    let width = font.text_width("AV\u{4e00}", 10.0);
    assert!((width - units as f32 * 10.0 / 2048.0).abs() < 1e-3);
    assert_eq!(font.text_width("", 10.0), 0.0);
}

#[test]
fn names_and_pdf_metrics() {
    let font = Font::parse(CALADEA).unwrap();
    let names = font.names();
    assert_eq!(names.family.as_deref(), Some("Caladea"));
    assert_eq!(names.subfamily.as_deref(), Some("Regular"));
    let m = font.pdf_metrics();
    assert_eq!(m.postscript_name, "Caladea-Regular");
    assert_eq!(m.units_per_em, 1000);
    assert_eq!((m.ascent, m.descent, m.line_gap), (900.0, -250.0, 0.0));
    assert_eq!((m.cap_height, m.x_height), (667.0, 467.0));
    assert_eq!(m.bbox, [-313.0, -222.0, 1199.0, 936.0]);
    assert_eq!(m.italic_angle, 0.0);
    assert_eq!(m.flags, pdf_flags::SERIF | pdf_flags::NONSYMBOLIC);
    assert_eq!(m.weight, 400);
    assert_eq!(m.missing_width, font.advance_width(0) as f32);
    assert!((50.0..150.0).contains(&m.stem_v), "stem {}", m.stem_v);

    // DejaVu Sans: no typo metrics flag, OS/2 version 1 (no x-height).
    let font = Font::parse(DEJAVU).unwrap();
    let m = font.pdf_metrics();
    assert_eq!(m.postscript_name, "DejaVuSans");
    assert!((m.ascent - 1901.0 * 1000.0 / 2048.0).abs() < 1e-3);
    assert!((m.descent + 483.0 * 1000.0 / 2048.0).abs() < 1e-3);
    let x = font.glyph_bbox(font.glyph_index('x').unwrap()).unwrap().unwrap();
    assert!((m.x_height - x.y_max * 1000.0 / 2048.0).abs() < 1e-3);
    assert_eq!(m.flags, pdf_flags::NONSYMBOLIC);
    assert!((60.0..200.0).contains(&m.stem_v), "stem {}", m.stem_v);

    // Inter: typo metrics are preferred, StemV from the CFF Private DICT
    // or the measured stem.
    let font = Font::parse(INTER).unwrap();
    let m = font.pdf_metrics();
    assert_eq!(m.postscript_name, "Inter-Regular");
    assert!((m.ascent - 968.75).abs() < 1e-3);
    assert!((m.cap_height - 1490.0 * 1000.0 / 2048.0).abs() < 1e-3);
    assert_eq!(m.flags, pdf_flags::NONSYMBOLIC);
    assert!((50.0..200.0).contains(&m.stem_v), "stem {}", m.stem_v);

    // The CID subset lacks most letters, so it counts as symbolic.
    let m = Font::parse(INTER_CID).unwrap().pdf_metrics();
    assert_eq!(m.flags, pdf_flags::SYMBOLIC);
}

#[test]
fn layout_tables_list_scripts_and_features() {
    let font = Font::parse(CALADEA).unwrap();
    let info = font.layout_tables();
    let gsub = info.gsub.as_ref().unwrap();
    let gpos = info.gpos.as_ref().unwrap();
    let names = |tags: Vec<Tag>| tags.iter().map(|t| t.as_string()).collect::<Vec<_>>();
    assert_eq!(names(gsub.script_tags()), ["DFLT", "latn"]);
    assert_eq!(names(gpos.script_tags()), ["DFLT", "latn"]);
    let features = names(gsub.feature_tags());
    for f in ["aalt", "case", "ccmp", "frac", "locl", "ordn", "sups", "tnum"] {
        assert!(features.iter().any(|x| x == f), "{f} missing from {features:?}");
    }
    let latn = names(gpos.features_for(Tag::new(b"latn"), None));
    assert!(latn.iter().any(|x| x == "kern"), "{latn:?}");
    assert!(!gpos.lookups.is_empty());
    let none = Font::parse(DEJAVU).unwrap().layout_tables();
    assert!(none.gsub.is_none() && none.gpos.is_none());
}

/// Builds a font collection from single fonts.
fn make_ttc(fonts: &[&[u8]]) -> Vec<u8> {
    let be16 = |d: &[u8], o: usize| u16::from_be_bytes([d[o], d[o + 1]]) as usize;
    let be32 = |d: &[u8], o: usize| u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]) as usize;
    let mut out = b"ttcf".to_vec();
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&(fonts.len() as u32).to_be_bytes());
    let header = 12 + 4 * fonts.len();
    let dir_sizes: Vec<usize> = fonts.iter().map(|f| 12 + 16 * be16(f, 4)).collect();
    let mut dir_off = header;
    let mut data_off = header + dir_sizes.iter().sum::<usize>();
    let mut dirs = Vec::new();
    let mut tables = Vec::new();
    for (f, size) in fonts.iter().zip(&dir_sizes) {
        out.extend_from_slice(&(dir_off as u32).to_be_bytes());
        dir_off += size;
        let mut dir = f[..*size].to_vec();
        for i in 0..be16(f, 4) {
            let rec = 12 + 16 * i;
            let (off, len) = (be32(f, rec + 8), be32(f, rec + 12));
            dir[rec + 8..rec + 12].copy_from_slice(&(data_off as u32).to_be_bytes());
            let mut t = f[off..off + len].to_vec();
            t.resize((len + 3) & !3, 0);
            data_off += t.len();
            tables.extend_from_slice(&t);
        }
        dirs.extend_from_slice(&dir);
    }
    out.extend_from_slice(&dirs);
    out.extend_from_slice(&tables);
    out
}

#[test]
fn collections_by_index() {
    let ttc = make_ttc(&[CALADEA, INTER]);
    assert_eq!(collection_len(&ttc).unwrap(), 2);
    assert_eq!(collection_len(CALADEA).unwrap(), 1);
    let a = Font::parse_index(&ttc, 0).unwrap();
    let b = Font::parse_index(&ttc, 1).unwrap();
    assert_eq!(a.names().postscript_name.as_deref(), Some("Caladea-Regular"));
    assert_eq!(b.names().postscript_name.as_deref(), Some("Inter-Regular"));
    assert_eq!(Font::parse(&ttc).unwrap().glyph_count(), a.glyph_count());
    let original = Font::parse(INTER).unwrap();
    for g in 0..b.glyph_count() {
        assert_eq!(b.glyph_outline(g).unwrap(), original.glyph_outline(g).unwrap());
    }
    assert!(matches!(
        Font::parse_index(&ttc, 2),
        Err(Error::FontIndexOutOfRange { index: 2, count: 2 })
    ));
    assert!(matches!(Font::parse_index(CALADEA, 1), Err(Error::FontIndexOutOfRange { .. })));
    // Subsetting a font from a collection gives a single font.
    let s = subset(&b, &SubsetOptions::new(&[5, 6])).unwrap();
    assert_eq!(collection_len(&s.font).unwrap(), 1);
}

fn glyphs_for(font: &Font, text: &str) -> Vec<u16> {
    text.chars().filter_map(|c| font.glyph_index(c)).collect()
}

/// Checks a subset against its source: every kept glyph has the same
/// outline and advance, the cmap points at the new ids, table checksums
/// and the whole-file checksum are right.
fn check_subset(orig: &Font, s: &Subset) -> usize {
    let sub = Font::parse(&s.font).unwrap();
    assert_eq!(sub.units_per_em(), orig.units_per_em());
    assert!(sub.table_checksums().iter().all(|c| c.matches()));
    assert_eq!(checksum(&s.font), 0xB1B0_AFBA, "whole-file checksum");
    assert_eq!(s.glyph_map.new_id(0), Some(0));
    for (old, new) in s.glyph_map.iter() {
        assert_eq!(
            sub.glyph_outline(new).unwrap(),
            orig.glyph_outline(old).unwrap(),
            "glyph {old} -> {new}"
        );
        assert_eq!(sub.advance_width(new), orig.advance_width(old), "advance of {old}");
        assert_eq!(sub.glyph_bbox(new).unwrap(), orig.glyph_bbox(old).unwrap(), "bbox of {old}");
        if orig.kind() == OutlineKind::TrueType {
            assert_eq!(sub.left_side_bearing(new), orig.left_side_bearing(old));
        }
        if s.keep_glyph_ids {
            assert_eq!(s.cid(old), Some(old));
        } else {
            assert_eq!(s.cid(old), Some(new));
        }
    }
    if orig.kind() == OutlineKind::TrueType && s.keep_glyph_ids {
        let max = s.glyph_map.iter().map(|p| p.0).max().unwrap();
        assert_eq!(sub.glyph_count(), max + 1);
        for g in 0..=max {
            if s.glyph_map.new_id(g).is_none() {
                assert!(sub.glyph_outline(g).unwrap().is_empty());
                assert_eq!(sub.advance_width(g), 0);
            }
        }
    } else {
        assert_eq!(sub.glyph_count() as usize, s.glyph_map.len());
    }
    let orig_map = orig.cmap().unwrap().mappings();
    let mut expected: Vec<(char, u16)> = orig_map.iter().filter_map(|&(c, g)| Some((c, s.glyph_map.new_id(g)?))).collect();
    expected.sort_unstable();
    assert_eq!(sub.cmap().unwrap().mappings(), expected);
    assert_eq!(sub.names().postscript_name, orig.names().postscript_name);
    s.glyph_map.len()
}

#[test]
fn truetype_subsets_round_trip() {
    let font = Font::parse(CALADEA).unwrap();
    // Accented letters are composites in this font.
    let glyphs = glyphs_for(&font, "Hello ÀÉÎÕÜ àéîõü Ŵŷ ﬁ 123");
    for keep_ids in [true, false] {
        for hinting in [Hinting::Keep, Hinting::Drop] {
            let mut opts = SubsetOptions::new(&glyphs);
            opts.keep_glyph_ids = keep_ids;
            opts.hinting = hinting;
            let s = subset(&font, &opts).unwrap();
            assert!(s.cff.is_none());
            let kept = check_subset(&font, &s);
            assert!(kept > glyphs.len(), "composite parts are added");
            let sub = Font::parse(&s.font).unwrap();
            let has = |t: &[u8; 4]| sub.table(Tag::new(t)).is_some();
            assert_eq!(has(b"fpgm"), hinting == Hinting::Keep);
            assert_eq!(has(b"prep"), hinting == Hinting::Keep);
            assert_eq!(has(b"cvt "), hinting == Hinting::Keep);
            assert!(!has(b"GSUB") && !has(b"GPOS") && !has(b"DSIG"));
            assert_eq!(sub.post().unwrap().version, 0x0003_0000);
            assert!(s.font.len() < CALADEA.len() / 2);
        }
    }
    // Dropping hints makes glyphs smaller.
    let mut opts = SubsetOptions::new(&glyphs);
    let keep = subset(&font, &opts).unwrap();
    opts.hinting = Hinting::Drop;
    let drop = subset(&font, &opts).unwrap();
    let glyf_len = |s: &Subset| Font::parse(&s.font).unwrap().table(Tag::new(b"glyf")).unwrap().len();
    assert!(glyf_len(&drop) < glyf_len(&keep));
}

#[test]
fn truetype_subset_of_every_glyph() {
    let font = Font::parse(CALADEA).unwrap();
    let all: Vec<u16> = (0..font.glyph_count()).collect();
    let mut opts = SubsetOptions::new(&all);
    opts.keep_glyph_ids = false;
    let s = subset(&font, &opts).unwrap();
    assert_eq!(check_subset(&font, &s), all.len());
    // Long loca appears only when needed; this font fits short offsets.
    assert_eq!(Font::parse(&s.font).unwrap().head().index_to_loc_format, 0);
}

#[test]
fn kerning_survives_subsetting() {
    let font = Font::parse(DEJAVU).unwrap();
    let d = dump("dejavu-sans-subset");
    let glyphs = glyphs_for(&font, "AVTWYaey.,");
    for keep_kern in [true, false] {
        let mut opts = SubsetOptions::new(&glyphs);
        opts.keep_glyph_ids = false;
        opts.keep_kern = keep_kern;
        let s = subset(&font, &opts).unwrap();
        check_subset(&font, &s);
        let sub = Font::parse(&s.font).unwrap();
        assert_eq!(sub.has_kerning(), keep_kern);
        let mut checked = 0;
        for &(l, r, v) in &d.kern {
            if let (Some(nl), Some(nr)) = (s.glyph_map.new_id(l), s.glyph_map.new_id(r)) {
                assert_eq!(sub.kerning(nl, nr) as i64, if keep_kern { v } else { 0 });
                checked += 1;
            }
        }
        assert!(checked > 10);
    }
}

#[test]
fn cff_subsets_round_trip() {
    for data in [INTER, INTER_CID] {
        let font = Font::parse(data).unwrap();
        let glyphs = glyphs_for(&font, "Hello, world 012 ÀÉ");
        for output in [CffOutput::CidKeyed, CffOutput::NameKeyed] {
            for keep_ids in [true, false] {
                for desubroutinize in [false, true] {
                    let mut opts = SubsetOptions::new(&glyphs);
                    opts.cff_output = output;
                    opts.keep_glyph_ids = keep_ids;
                    opts.desubroutinize = desubroutinize;
                    let s = match subset(&font, &opts) {
                        Err(Error::Unsupported(_)) => {
                            assert!(font.is_cid_keyed() && output == CffOutput::NameKeyed);
                            continue;
                        }
                        r => r.unwrap(),
                    };
                    check_subset(&font, &s);
                    let sub = Font::parse(&s.font).unwrap();
                    assert_eq!(sub.kind(), OutlineKind::Cff);
                    assert_eq!(sub.is_cid_keyed(), output == CffOutput::CidKeyed);
                    // The bare CFF is the font's CFF table.
                    assert_eq!(s.cff.as_deref(), sub.table(Tag::new(b"CFF ")));
                    assert!(s.font.len() < data.len());
                    // StemV and widths survive.
                    assert_eq!(sub.pdf_metrics().stem_v, font.pdf_metrics().stem_v);
                    for (old, new) in s.glyph_map.iter() {
                        assert_eq!(sub.cff_width(new).unwrap(), font.cff_width(old).unwrap());
                    }
                }
            }
        }
    }
}

#[test]
fn subsets_of_subsets() {
    // A subset is a normal font: subset it again, both kinds.
    let font = Font::parse(INTER).unwrap();
    let first = subset(&font, &SubsetOptions::new(&glyphs_for(&font, "abcdef"))).unwrap();
    let mid = Font::parse(&first.font).unwrap();
    let mut opts = SubsetOptions::new(&glyphs_for(&mid, "ace"));
    opts.keep_glyph_ids = false;
    let second = subset(&mid, &opts).unwrap();
    check_subset(&mid, &second);

    let font = Font::parse(CALADEA).unwrap();
    let first = subset(&font, &SubsetOptions::new(&glyphs_for(&font, "Ééa"))).unwrap();
    let mid = Font::parse(&first.font).unwrap();
    let mut opts = SubsetOptions::new(&glyphs_for(&mid, "é"));
    opts.keep_glyph_ids = false;
    let second = subset(&mid, &opts).unwrap();
    check_subset(&mid, &second);
}

#[test]
fn subset_rejects_unknown_glyphs() {
    let font = Font::parse(CALADEA).unwrap();
    let r = subset(&font, &SubsetOptions::new(&[1, 5000]));
    assert!(matches!(r, Err(Error::GlyphOutOfRange(5000))));
    // An empty request still yields a font with .notdef.
    let s = subset(&font, &SubsetOptions::new(&[])).unwrap();
    assert_eq!(check_subset(&font, &s), 1);
}

#[test]
fn reverse_map_for_to_unicode() {
    let font = Font::parse(DEJAVU).unwrap();
    let rev = font.cmap().unwrap().reverse_map();
    assert_eq!(rev.len(), font.glyph_count() as usize);
    let a = font.glyph_index('A').unwrap();
    assert_eq!(rev[a as usize], Some('A'));
    assert_eq!(rev[0], None);
}
