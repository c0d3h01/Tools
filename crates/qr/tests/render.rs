//! SVG and pixel output.

mod support;

use tools_qr::{Color, EcLevel, Error, Options, PixelFormat, QrCode, RenderOptions, SvgOptions};

fn code(text: &str, min_version: u8) -> QrCode {
    QrCode::encode_text(
        text,
        &Options {
            min_version,
            ec_level: EcLevel::Q,
            ..Options::default()
        },
    )
    .unwrap()
}

/// Parses the path data back into a grid of covered cells, failing on overlap.
fn path_cells(d: &str, full: usize) -> Vec<Vec<bool>> {
    let mut grid = vec![vec![false; full]; full];
    let mut tokens: Vec<(char, i64)> = Vec::new();
    let mut cmd = ' ';
    let mut num = String::new();
    let flush = |num: &mut String, cmd: char, tokens: &mut Vec<(char, i64)>| {
        if !num.is_empty() {
            tokens.push((cmd, num.parse().unwrap()));
            num.clear();
        }
    };
    for c in d.chars() {
        match c {
            'M' | 'm' | 'h' | 'v' | 'z' => {
                flush(&mut num, cmd, &mut tokens);
                cmd = c;
                if c == 'z' {
                    tokens.push(('z', 0));
                }
            }
            ' ' => flush(&mut num, cmd, &mut tokens),
            '-' | '0'..='9' => num.push(c),
            _ => panic!("unexpected {c:?} in path"),
        }
    }
    flush(&mut num, cmd, &mut tokens);
    // Walk: each rectangle is M/m x y, h w, v h, h -w, z.
    let mut i = 0;
    let mut start = (0i64, 0i64);
    while i < tokens.len() {
        let (c, x) = tokens[i];
        let (c2, y) = tokens[i + 1];
        assert_eq!(c, c2);
        let (x0, y0) = match c {
            'M' => (x, y),
            'm' => (start.0 + x, start.1 + y),
            _ => panic!("expected a move, got {c}"),
        };
        let (ch, w) = tokens[i + 2];
        let (cv, h) = tokens[i + 3];
        let (cb, back) = tokens[i + 4];
        let (cz, _) = tokens[i + 5];
        assert_eq!((ch, cv, cb, cz), ('h', 'v', 'h', 'z'));
        assert!(w > 0 && h > 0);
        assert_eq!(back, -w);
        for yy in y0..y0 + h {
            for xx in x0..x0 + w {
                let cell = &mut grid[yy as usize][xx as usize];
                assert!(!*cell, "overlap at {xx},{yy}");
                *cell = true;
            }
        }
        start = (x0, y0);
        i += 6;
    }
    grid
}

#[test]
fn svg_path_covers_exactly_the_dark_modules() {
    for (text, v) in [("https://example.com", 1u8), ("A", 7), ("ÄÖÜ 漢字", 25), ("x", 40)] {
        let qr = code(text, v);
        for margin in [0u32, 4, 7] {
            let svg = qr.to_svg(&SvgOptions {
                margin,
                ..SvgOptions::default()
            });
            assert_eq!(svg.matches("<path").count(), 1);
            let full = qr.size() + 2 * margin as usize;
            assert!(svg.contains(&format!("viewBox=\"0 0 {full} {full}\"")));
            assert!(svg.contains(&format!("width=\"{}\"", full * 10)));
            let d_start = svg.find(" d=\"").unwrap() + 4;
            let d_end = svg[d_start..].find('"').unwrap() + d_start;
            let cells = path_cells(&svg[d_start..d_end], full);
            assert_eq!(cells, qr.to_matrix(margin as usize), "{text} m{margin}");
            // And the reader agrees with the picture drawn from the path.
            assert_eq!(support::read(&cells).unwrap().bytes, text.as_bytes());
        }
    }
}

#[test]
fn svg_is_compact() {
    let qr = code("https://example.com/some/longer/path?with=query&and=more", 1);
    let svg = qr.to_svg(&SvgOptions::default());
    // A naive "one square per dark module" path would use ~12 bytes a module.
    let dark = qr.modules().iter().filter(|&&m| m).count();
    assert!(svg.len() < dark * 6, "{} bytes for {dark} dark modules", svg.len());
}

#[test]
fn svg_colours_and_options() {
    let qr = code("colours", 1);
    let svg = qr.to_svg(&SvgOptions {
        margin: 2,
        module_size: 0,
        dark: Color::from_hex("#123456").unwrap(),
        light: Color::from_hex("#fedcba80").unwrap(),
    });
    let open_tag = &svg[..svg.find('>').unwrap()];
    assert!(!open_tag.contains(" width="));
    assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 25 25\" shape-rendering"));
    assert!(svg.contains("<rect width=\"25\" height=\"25\" fill=\"#fedcba\" fill-opacity=\"0.502\"/>"));
    assert!(svg.contains("<path fill=\"#123456\" d=\"M2 2h7v1h-7z"));
    assert!(svg.ends_with("</svg>\n"));
    let clear = qr.to_svg(&SvgOptions {
        light: Color::TRANSPARENT,
        ..SvgOptions::default()
    });
    assert!(!clear.contains("<rect"));
    // Huge margins are capped instead of producing absurd numbers.
    let big = qr.to_svg(&SvgOptions {
        margin: u32::MAX,
        ..SvgOptions::default()
    });
    assert!(big.contains("viewBox=\"0 0 149 149\""));
}

#[test]
fn gray_pixels() {
    let qr = code("pixels", 3);
    let opts = RenderOptions {
        scale: 3,
        margin: 2,
        format: PixelFormat::Gray { dark: 10, light: 240 },
    };
    let bmp = qr.render(&opts).unwrap();
    let full = qr.size() + 4;
    assert_eq!((bmp.width, bmp.height, bmp.channels), (full as u32 * 3, full as u32 * 3, 1));
    assert_eq!(bmp.pixels.len(), (bmp.width * bmp.height) as usize);
    let m = qr.to_matrix(2);
    for y in 0..bmp.height as usize {
        for x in 0..bmp.width as usize {
            let want = if m[y / 3][x / 3] { 10 } else { 240 };
            assert_eq!(bmp.pixels[y * bmp.width as usize + x], want, "{x},{y}");
        }
    }
}

#[test]
fn rgba_pixels() {
    let qr = code("rgba", 1);
    let dark = Color::rgb(200, 0, 50);
    let light = Color::TRANSPARENT;
    let bmp = qr
        .render(&RenderOptions {
            scale: 2,
            margin: 0,
            format: PixelFormat::Rgba { dark, light },
        })
        .unwrap();
    assert_eq!(bmp.channels, 4);
    assert_eq!(bmp.width, 42);
    let px = |x: usize, y: usize| &bmp.pixels[(y * 42 + x) * 4..(y * 42 + x) * 4 + 4];
    assert_eq!(px(0, 0), [200, 0, 50, 255]); // finder corner
    assert_eq!(px(3, 3), [0, 0, 0, 0]); // finder's light ring
    assert_eq!(px(41, 41), if qr.get(20, 20) { [200, 0, 50, 255] } else { [0, 0, 0, 0] });
    // Read back through a threshold.
    let rows: Vec<Vec<bool>> = (0..21)
        .map(|y| (0..21).map(|x| px(x * 2 + 1, y * 2 + 1)[3] == 255).collect())
        .collect();
    assert_eq!(support::read(&rows).unwrap().bytes, b"rgba");
}

#[test]
fn render_limits() {
    let qr = code("x", 40);
    let r = |scale, margin| {
        qr.render(&RenderOptions {
            scale,
            margin,
            ..RenderOptions::default()
        })
    };
    assert!(matches!(r(0, 4), Err(Error::InvalidOption(_))));
    assert!(matches!(r(257, 4), Err(Error::InvalidOption(_))));
    assert!(matches!(r(4, 65), Err(Error::InvalidOption(_))));
    assert!(matches!(r(256, 64), Err(Error::ImageTooLarge)));
    assert!(r(4, 4).is_ok());
    // 185 * 88 = 16280 px a side is within the side limit, but as RGBA the
    // buffer would pass 256 MiB.
    let rgba = qr.render(&RenderOptions {
        scale: 88,
        margin: 4,
        format: PixelFormat::Rgba {
            dark: Color::BLACK,
            light: Color::WHITE,
        },
    });
    assert_eq!(rgba, Err(Error::ImageTooLarge));
}

#[test]
fn scale_for_target_size() {
    let qr = code("https://example.com", 1); // size 21 at Q? check below
    let n = qr.size() as u32 + 8;
    assert_eq!(qr.scale_for(1024, 4), 1024 / n);
    assert_eq!(qr.scale_for(1, 4), 1);
    assert_eq!(qr.scale_for(0, 0), 1);
}
