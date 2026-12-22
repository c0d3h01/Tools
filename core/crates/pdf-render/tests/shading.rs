//! Shadings and patterns.

mod common;

use common::*;
use tools_pdf::Document;

const GRAY_RAMP: &str = "<< /FunctionType 2 /Domain [0 1] /C0 [0] /C1 [1] /N 1 >>";

fn gray(p: [u8; 4]) -> u8 {
    assert!(p[0] == p[1] && p[1] == p[2], "{p:?} is not grey");
    p[0]
}

#[test]
fn axial_shading_with_sh() {
    let res = format!("<< /Shading << /Sh << /ShadingType 2 /ColorSpace /DeviceGray /Coords [0 0 100 0] /Function {GRAY_RAMP} /Extend [true true] >> >> >>");
    let doc = page(100.0, 100.0, &res, b"/Sh sh");
    let img = draw(&doc);
    save_png(&img, "axial.png");
    let (a, b, c) = (gray(at(&img, 5, 50)), gray(at(&img, 50, 50)), gray(at(&img, 95, 50)));
    assert!(a < 20 && (120..=136).contains(&b) && c > 235, "{a} {b} {c}");
    // Constant across the axis.
    assert_eq!(at(&img, 50, 5), at(&img, 50, 95));
    // sh respects the clip.
    let doc = page(100.0, 100.0, &res, b"0 0 50 100 re W n /Sh sh");
    let img = draw(&doc);
    assert_eq!(at(&img, 75, 50), WHITE);
    assert!(gray(at(&img, 25, 50)) < 80);
}

#[test]
fn axial_shading_without_extend_and_with_domain() {
    let res = format!(
        "<< /Shading << /Sh << /ShadingType 2 /ColorSpace /DeviceGray /Coords [25 0 75 0] /Domain [0.5 1] /Function {GRAY_RAMP} >> >> >>"
    );
    let doc = page(100.0, 10.0, &res, b"0 0 1 rg 0 0 100 10 re f /Sh sh");
    let img = draw(&doc);
    // Outside the axis nothing is painted.
    assert_eq!(at(&img, 10, 5), BLUE);
    assert_eq!(at(&img, 90, 5), BLUE);
    // t runs over the domain 0.5..1.
    let g = gray(at(&img, 26, 5));
    assert!((122..=136).contains(&g), "{g}");
}

#[test]
fn radial_shading_and_shading_pattern() {
    let sh = "<< /ShadingType 3 /ColorSpace /DeviceRGB /Coords [50 50 0 50 50 50]
              /Function << /FunctionType 2 /Domain [0 1] /C0 [1 0 0] /C1 [0 0 1] /N 1 >> >>";
    let res = format!("<< /Pattern << /P << /PatternType 2 /Shading {sh} >> >> >>");
    let doc = page(100.0, 100.0, &res, b"/Pattern cs /P scn 0 0 100 100 re f");
    let img = draw(&doc);
    save_png(&img, "radial.png");
    assert_near(at(&img, 50, 50), RED, 8);
    let edge = at(&img, 50, 97);
    assert!(edge[2] > 200 && edge[0] < 50, "{edge:?}");
    // Past the last circle without Extend: nothing.
    assert_eq!(at(&img, 2, 2), WHITE);
}

#[test]
fn pattern_matrix_is_relative_to_the_page() {
    // The pattern ignores the cm in force when the fill happens.
    let sh = format!("<< /ShadingType 2 /ColorSpace /DeviceGray /Coords [0 0 100 0] /Function {GRAY_RAMP} >>");
    let res = format!("<< /Pattern << /P << /PatternType 2 /Shading {sh} >> >> >>");
    let doc = page(100.0, 100.0, &res, b"/Pattern cs /P scn 0.5 0 0 0.5 0 0 cm 0 0 200 200 re f");
    let img = draw(&doc);
    let g = gray(at(&img, 50, 50));
    assert!((120..=136).contains(&g), "{g}");
}

#[test]
fn function_shading() {
    let mut doc = Document::new();
    let f = stream(&mut doc, "<< /FunctionType 4 /Domain [0 1 0 1] /Range [0 1] >>", b"{ pop }");
    let res = format!(
        "<< /Shading << /Sh << /ShadingType 1 /ColorSpace /DeviceGray /Domain [0 1 0 1] /Matrix [100 0 0 100 0 0] /Function {} >> >> >>",
        r(f)
    );
    add_page(&mut doc, 100.0, 100.0, &res, b"/Sh sh");
    let img = draw(&doc);
    let g = gray(at(&img, 25, 50));
    assert!((58..=70).contains(&g), "{g}");
    let g = gray(at(&img, 75, 10));
    assert!((185..=197).contains(&g), "{g}");
}

/// Mesh data: 16-bit coordinates over 0..100 and 8-bit colours.
fn coord(v: f64) -> [u8; 2] {
    ((v / 100.0 * 65535.0).round() as u16).to_be_bytes()
}

const MESH: &str = "/ColorSpace /DeviceRGB /BitsPerCoordinate 16 /BitsPerComponent 8 /Decode [0 100 0 100 0 1 0 1 0 1]";

#[test]
fn free_form_triangle_mesh() {
    let mut data = Vec::new();
    for (x, y, c) in [(0.0, 0.0, [255, 0, 0]), (100.0, 0.0, [0, 255, 0]), (0.0, 100.0, [0, 0, 255])] {
        data.push(0);
        data.extend(coord(x));
        data.extend(coord(y));
        data.extend(c);
    }
    // A second triangle sharing the last edge (flag 1): (100, 0), (0, 100), (100, 100).
    data.push(1);
    data.extend(coord(100.0));
    data.extend(coord(100.0));
    data.extend([255, 255, 255]);
    let mut doc = Document::new();
    let sh = stream(&mut doc, &format!("<< /ShadingType 4 {MESH} /BitsPerFlag 8 >>"), &data);
    add_page(&mut doc, 100.0, 100.0, &format!("<< /Shading << /Sh {} >> >>", r(sh)), b"/Sh sh");
    let img = draw(&doc);
    save_png(&img, "mesh-triangles.png");
    let p = at(&img, 3, 3);
    assert!(p[0] > 230 && p[1] < 20 && p[2] < 20, "{p:?}");
    let p = at(&img, 96, 3);
    assert!(p[1] > 220, "{p:?}");
    assert_near(at(&img, 97, 97), WHITE, 16);
}

#[test]
fn lattice_mesh() {
    let mut data = Vec::new();
    for (x, y, c) in [
        (0.0, 0.0, [0, 0, 0]),
        (100.0, 0.0, [0, 0, 0]),
        (0.0, 100.0, [255, 0, 0]),
        (100.0, 100.0, [255, 0, 0]),
    ] {
        data.extend(coord(x));
        data.extend(coord(y));
        data.extend(c);
    }
    let mut doc = Document::new();
    let sh = stream(&mut doc, &format!("<< /ShadingType 5 {MESH} /VerticesPerRow 2 >>"), &data);
    add_page(&mut doc, 100.0, 100.0, &format!("<< /Shading << /Sh {} >> >>", r(sh)), b"/Sh sh");
    let img = draw(&doc);
    let p = at(&img, 50, 50);
    assert!((120..=136).contains(&p[0]) && p[1] == 0 && p[2] == 0, "{p:?}");
    assert!(at(&img, 50, 98)[0] > 245);
}

#[test]
fn coons_patch_mesh() {
    // A square patch with straight edges, in stream order around the edge.
    let order = [
        (0, 0),
        (0, 1),
        (0, 2),
        (0, 3),
        (1, 3),
        (2, 3),
        (3, 3),
        (3, 2),
        (3, 1),
        (3, 0),
        (2, 0),
        (1, 0),
    ];
    let mut data = vec![0u8];
    for (i, j) in order {
        data.extend(coord(i as f64 * 100.0 / 3.0));
        data.extend(coord(j as f64 * 100.0 / 3.0));
    }
    // Corner colours: (0,0) red, (0,100) green, (100,100) blue, (100,0) white.
    for c in [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]] {
        data.extend(c);
    }
    let mut doc = Document::new();
    let sh = stream(&mut doc, &format!("<< /ShadingType 6 {MESH} /BitsPerFlag 8 >>"), &data);
    add_page(&mut doc, 100.0, 100.0, &format!("<< /Shading << /Sh {} >> >>", r(sh)), b"/Sh sh");
    let img = draw(&doc);
    save_png(&img, "mesh-coons.png");
    for ((x, y), want) in [((2, 2), RED), ((2, 97), GREEN), ((97, 97), BLUE), ((97, 2), WHITE)] {
        assert_near(at(&img, x, y), want, 16);
    }
    // The middle is the average of the four corners.
    assert_near(at(&img, 50, 50), [128, 128, 128, 255], 8);
    // Smooth throughout: no gaps between the small triangles.
    for y in 0..100 {
        for x in 1..100 {
            let (a, b) = (img.pixel(x - 1, y), img.pixel(x, y));
            let d = a.iter().zip(b).map(|(p, q)| p.abs_diff(q)).max().unwrap();
            assert!(d <= 8, "jump at {x},{y}: {a:?} {b:?}");
        }
    }
}

#[test]
fn mesh_with_a_function() {
    let mut data = Vec::new();
    for (x, y, t) in [(0.0, 0.0, 0u8), (100.0, 0.0, 255), (0.0, 100.0, 0), (100.0, 100.0, 255)] {
        data.extend(coord(x));
        data.extend(coord(y));
        data.push(t);
    }
    let mut doc = Document::new();
    let sh = stream(
        &mut doc,
        &format!(
            "<< /ShadingType 5 /ColorSpace /DeviceGray /BitsPerCoordinate 16 /BitsPerComponent 8 /Decode [0 100 0 100 0 1]
               /VerticesPerRow 2 /Function {GRAY_RAMP} >>"
        ),
        &data,
    );
    add_page(&mut doc, 100.0, 100.0, &format!("<< /Shading << /Sh {} >> >>", r(sh)), b"/Sh sh");
    let img = draw(&doc);
    let g = gray(at(&img, 50, 30));
    assert!((120..=136).contains(&g), "{g}");
}

#[test]
fn coloured_tiling_pattern() {
    let mut doc = Document::new();
    let p = stream(
        &mut doc,
        "<< /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 10 10] /XStep 10 /YStep 10 /Resources << >> >>",
        b"1 0 0 rg 0 0 5 5 re f",
    );
    add_page(
        &mut doc,
        100.0,
        100.0,
        &format!("<< /Pattern << /P {} >> >>", r(p)),
        b"/Pattern cs /P scn 0 0 100 100 re f",
    );
    let img = draw(&doc);
    save_png(&img, "tiling.png");
    for (x, y) in [(2, 2), (12, 2), (52, 52), (92, 82)] {
        assert_eq!(at(&img, x, y), RED, "{x},{y}");
    }
    for (x, y) in [(7, 7), (57, 52), (2, 97)] {
        assert_eq!(at(&img, x, y), WHITE, "{x},{y}");
    }
}

#[test]
fn uncoloured_and_scaled_tiling_patterns() {
    let mut doc = Document::new();
    let p = stream(
        &mut doc,
        "<< /PatternType 1 /PaintType 2 /TilingType 1 /BBox [0 0 10 10] /XStep 10 /YStep 10 /Matrix [2 0 0 2 0 0] /Resources << >> >>",
        b"1 0 0 rg 0 0 5 5 re f",
    );
    add_page(
        &mut doc,
        100.0,
        100.0,
        &format!("<< /Pattern << /P {} >> /ColorSpace << /CS [/Pattern /DeviceRGB] >> >>", r(p)),
        b"/CS cs 0 0 1 /P scn 0 0 100 100 re f",
    );
    let img = draw(&doc);
    // Cells are 20 wide; the colour comes from scn, not the pattern.
    assert_eq!(at(&img, 8, 8), BLUE);
    assert_eq!(at(&img, 12, 8), WHITE);
    assert_eq!(at(&img, 28, 8), BLUE);
}

#[test]
fn broken_shadings_are_skipped() {
    let mut doc = Document::new();
    let truncated = stream(&mut doc, &format!("<< /ShadingType 4 {MESH} /BitsPerFlag 8 >>"), &[0, 1, 2]);
    let res = format!(
        "<< /Shading << /A {} /B << /ShadingType 2 /ColorSpace /DeviceGray /Coords [0 0] >> /C << /ShadingType 9 >> /D << /ShadingType 2 /ColorSpace /Nope /Coords [0 0 1 0] /Function {GRAY_RAMP} >> >>
            /Pattern << /P << /PatternType 1 /XStep 0 >> >> >>",
        r(truncated)
    );
    add_page(
        &mut doc,
        10.0,
        10.0,
        &res,
        b"/A sh /B sh /C sh /D sh /E sh /Pattern cs /P scn 0 0 10 10 re f 1 0 0 rg 0 0 2 2 re f",
    );
    let (img, warnings) = draw_warn(&doc, Default::default());
    assert_eq!(at(&img, 1, 1), RED);
    assert!(!warnings.is_empty());
}
