//! Development check against fonts installed on the machine and reference
//! dumps in /tmp/fontwork/dumps (see tests/oracle). Ignored by default
//! because it needs files outside the repository.

mod common;

use tools_font::Font;

const FONTS: &[(&str, u32, &str)] = &[
    ("truetype/crosextra/Caladea-Regular.ttf", 0, "Caladea-Regular.ttf"),
    ("truetype/dejavu/DejaVuSans.ttf", 0, "DejaVuSans.ttf"),
    ("truetype/dejavu/DejaVuSansMono.ttf", 0, "DejaVuSansMono.ttf"),
    ("truetype/dejavu/DejaVuSerif-Bold.ttf", 0, "DejaVuSerif-Bold.ttf"),
    ("truetype/liberation/LiberationSans-Regular.ttf", 0, "LiberationSans-Regular.ttf"),
    ("truetype/liberation/LiberationSerif-Italic.ttf", 0, "LiberationSerif-Italic.ttf"),
    ("truetype/freefont/FreeSans.ttf", 0, "FreeSans.ttf"),
    ("truetype/freefont/FreeSerif.ttf", 0, "FreeSerif.ttf"),
    ("truetype/crosextra/Carlito-Regular.ttf", 0, "Carlito-Regular.ttf"),
    ("truetype/libreoffice/opens___.ttf", 0, "opens___.ttf"),
    ("opentype/inter/Inter-Regular.otf", 0, "Inter-Regular.otf"),
    ("opentype/inter/Inter-BoldItalic.otf", 0, "Inter-BoldItalic.otf"),
    ("opentype/tlwg/Loma.otf", 0, "Loma.otf"),
    ("opentype/unifont/unifont.otf", 0, "unifont.otf"),
    ("opentype/ipafont-gothic/ipag.ttf", 0, "ipag.ttf"),
    ("truetype/wqy/wqy-zenhei.ttc", 1, "wqy1"),
];

#[test]
#[ignore]
fn system_fonts_match_reference() {
    let mut problems = Vec::new();
    for (path, index, dump) in FONTS {
        let Ok(data) = std::fs::read(format!("/usr/share/fonts/{path}")) else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(format!("/tmp/fontwork/dumps/{dump}.txt")) else {
            continue;
        };
        let d = common::parse_dump(&text);
        let font = match Font::parse_index(&data, *index) {
            Ok(f) => f,
            Err(e) => {
                problems.push(format!("{path}: {e}"));
                continue;
            }
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| common::check_against_dump(&font, &d, 2.0)));
        match r {
            Ok(n) => eprintln!("{path}: {n} glyphs match"),
            Err(e) => {
                let msg = e.downcast_ref::<String>().cloned().unwrap_or_default();
                problems.push(format!("{path}: {msg}"));
            }
        }
    }
    if !problems.is_empty() {
        panic!("{}", problems.join("\n\n"));
    }
}

/// Subsets every installed font listed above in several ways and checks
/// that each kept glyph keeps its outline and advance. Writes the subsets
/// to /tmp/fontwork/subsets for checks with other tools.
#[test]
#[ignore]
fn system_fonts_subset_round_trip() {
    use tools_font::{subset, CffOutput, Hinting, SubsetOptions};
    let out_dir = "/tmp/fontwork/subsets";
    let _ = std::fs::create_dir_all(out_dir);
    let mut problems = Vec::new();
    for (path, index, dump) in FONTS {
        let Ok(data) = std::fs::read(format!("/usr/share/fonts/{path}")) else {
            continue;
        };
        let font = Font::parse_index(&data, *index).unwrap();
        let n = font.glyph_count();
        // Every 7th glyph plus a text sample (pulls in composites).
        let mut glyphs: Vec<u16> = (0..n).step_by(7).collect();
        glyphs.extend("Hello, AVATAR Ŵŷ àéîõü ΑΒΓ Жж 0123".chars().filter_map(|c| font.glyph_index(c)));
        let variants = [
            (true, Hinting::Keep, CffOutput::CidKeyed, false),
            (false, Hinting::Drop, CffOutput::NameKeyed, true),
        ];
        for (k, (keep, hinting, cff_output, desub)) in variants.into_iter().enumerate() {
            let mut opts = SubsetOptions::new(&glyphs);
            opts.keep_glyph_ids = keep;
            opts.hinting = hinting;
            opts.cff_output = cff_output;
            opts.desubroutinize = desub;
            opts.keep_kern = true;
            let s = match subset(&font, &opts) {
                Ok(s) => s,
                Err(tools_font::Error::Unsupported(_)) if font.is_cid_keyed() => continue,
                Err(e) => {
                    problems.push(format!("{path} variant {k}: {e}"));
                    continue;
                }
            };
            let sub = Font::parse(&s.font).unwrap();
            let mut bad = 0;
            for (old, new) in s.glyph_map.iter() {
                let same = sub.glyph_outline(new).ok() == font.glyph_outline(old).ok() && sub.advance_width(new) == font.advance_width(old);
                if !same {
                    bad += 1;
                }
            }
            if bad > 0 {
                problems.push(format!("{path} variant {k}: {bad} glyphs differ"));
            }
            let ext = if font.kind() == tools_font::OutlineKind::Cff {
                "otf"
            } else {
                "ttf"
            };
            let _ = std::fs::write(format!("{out_dir}/{dump}-{k}.{ext}"), &s.font);
            eprintln!(
                "{path} variant {k}: {} glyphs, {} -> {} bytes",
                s.glyph_map.len(),
                data.len(),
                s.font.len()
            );
        }
    }
    if !problems.is_empty() {
        panic!("{}", problems.join("\n"));
    }
}
