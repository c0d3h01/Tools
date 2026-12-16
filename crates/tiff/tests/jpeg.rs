//! JPEG-compressed TIFFs (compression 7, and old-style compression 6),
//! built in code: pixels are encoded with `tools-jpeg`, then a TIFF is
//! assembled around the JPEG data.

#![allow(clippy::too_many_arguments)]

use tools_jpeg::{meta, ColorSpace, DecodeOptions, EncodeOptions, PixelFormat, RawImage as JpegRaw, Subsampling};
use tools_tiff::{decode_rgba8_pages, lzw, Decoder, Error, Limits, Photometric};

// ---------------------------------------------------------------- TIFF builder

const SHORT: u16 = 3;
const LONG: u16 = 4;
const UNDEFINED: u16 = 7;

#[derive(Clone)]
enum V {
    S(Vec<u16>),
    L(Vec<u32>),
    U(Vec<u8>),
}

impl V {
    fn kind(&self) -> (u16, u32) {
        match self {
            V::S(v) => (SHORT, v.len() as u32),
            V::L(v) => (LONG, v.len() as u32),
            V::U(v) => (UNDEFINED, v.len() as u32),
        }
    }

    fn bytes(&self) -> Vec<u8> {
        match self {
            V::S(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
            V::L(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
            V::U(v) => v.clone(),
        }
    }
}

/// A little-endian classic TIFF: blobs first, then one IFD per page.
struct Tiff {
    data: Vec<u8>,
    pages: Vec<Vec<(u16, V)>>,
}

impl Tiff {
    fn new() -> Self {
        Tiff {
            data: b"II*\0\0\0\0\0".to_vec(),
            pages: Vec::new(),
        }
    }

    fn align(&mut self) {
        if self.data.len() % 2 == 1 {
            self.data.push(0);
        }
    }

    /// Stores bytes in the file and returns their offset.
    fn blob(&mut self, b: &[u8]) -> u32 {
        self.align();
        let off = self.data.len() as u32;
        self.data.extend_from_slice(b);
        off
    }

    fn page(&mut self, entries: Vec<(u16, V)>) {
        self.pages.push(entries);
    }

    fn finish(mut self) -> Vec<u8> {
        let mut link_at = 4usize;
        for mut entries in std::mem::take(&mut self.pages) {
            entries.sort_by_key(|e| e.0);
            self.align();
            let ifd = self.data.len();
            self.data[link_at..link_at + 4].copy_from_slice(&(ifd as u32).to_le_bytes());
            let mut external = ifd + 2 + 12 * entries.len() + 4;
            let mut tail = Vec::new();
            self.data.extend_from_slice(&(entries.len() as u16).to_le_bytes());
            for (tag, v) in &entries {
                let (ty, count) = v.kind();
                let bytes = v.bytes();
                self.data.extend_from_slice(&tag.to_le_bytes());
                self.data.extend_from_slice(&ty.to_le_bytes());
                self.data.extend_from_slice(&count.to_le_bytes());
                if bytes.len() <= 4 {
                    let mut inline = [0u8; 4];
                    inline[..bytes.len()].copy_from_slice(&bytes);
                    self.data.extend_from_slice(&inline);
                } else {
                    self.data.extend_from_slice(&(external as u32).to_le_bytes());
                    tail.extend_from_slice(&bytes);
                    external += bytes.len();
                    if bytes.len() % 2 == 1 {
                        tail.push(0);
                        external += 1;
                    }
                }
            }
            link_at = self.data.len();
            self.data.extend_from_slice(&[0, 0, 0, 0]);
            self.data.extend_from_slice(&tail);
        }
        self.data
    }
}

// ---------------------------------------------------------------- pixels

/// A smooth RGB test picture (JPEG-friendly) with a little texture.
fn source_rgb(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let fx = f64::from(x) / f64::from(w.max(2) - 1);
            let fy = f64::from(y) / f64::from(h.max(2) - 1);
            let r = 40.0 + 180.0 * fx;
            let g = 30.0 + 190.0 * fy;
            let b = 128.0 + 90.0 * ((fx * 3.0).sin() * (fy * 2.0).cos());
            out.extend_from_slice(&[r as u8, g as u8, b as u8]);
        }
    }
    out
}

fn source_gray(w: u32, h: u32) -> Vec<u8> {
    source_rgb(w, h)
        .chunks(3)
        .map(|p| ((u32::from(p[0]) + u32::from(p[1]) * 2 + u32::from(p[2])) / 4) as u8)
        .collect()
}

/// Cuts a `cw` x `ch` region at (x0, y0) out of an image with `n` bytes per
/// pixel, repeating the edge pixels past the image (as a tile is padded).
fn region(src: &[u8], w: u32, h: u32, n: usize, x0: u32, y0: u32, cw: u32, ch: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((cw * ch) as usize * n);
    for y in y0..y0 + ch {
        for x in x0..x0 + cw {
            let (sx, sy) = (x.min(w - 1) as usize, y.min(h - 1) as usize);
            let i = (sy * w as usize + sx) * n;
            out.extend_from_slice(&src[i..i + n]);
        }
    }
    out
}

fn encode(pixels: &[u8], w: u32, h: u32, format: PixelFormat, subsampling: Subsampling) -> Vec<u8> {
    let img = JpegRaw {
        pixels,
        width: w,
        height: h,
        format,
    };
    let opts = EncodeOptions {
        quality: 95,
        subsampling,
        ..EncodeOptions::default()
    };
    tools_jpeg::encode(&img, &opts).unwrap()
}

/// Splits a JPEG into a tables-only stream (SOI, DQT, DHT, EOI) for tag 347
/// and an abbreviated stream without those tables.
fn split_tables(jpeg: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let layout = meta::segments(jpeg).unwrap();
    let mut tables = vec![0xFF, 0xD8];
    let mut rest = vec![0xFF, 0xD8];
    for s in &layout.segments {
        let bytes = &jpeg[s.offset..s.offset + s.len];
        if matches!(s.marker, 0xDB | 0xC4) {
            tables.extend_from_slice(bytes);
        } else {
            rest.extend_from_slice(bytes);
        }
    }
    tables.extend_from_slice(&[0xFF, 0xD9]);
    rest.extend_from_slice(&jpeg[layout.scan_offset..]);
    (tables, rest)
}

/// Removes every segment with this marker (before the first scan).
fn drop_segments(jpeg: &[u8], marker: u8) -> Vec<u8> {
    let layout = meta::segments(jpeg).unwrap();
    let mut out = vec![0xFF, 0xD8];
    for s in layout.segments.iter().filter(|s| s.marker != marker) {
        out.extend_from_slice(&jpeg[s.offset..s.offset + s.len]);
    }
    out.extend_from_slice(&jpeg[layout.scan_offset..]);
    out
}

/// What `tools-jpeg` itself makes of one chunk.
fn direct(jpeg: &[u8], transform: Option<bool>) -> tools_jpeg::Image {
    let opts = DecodeOptions {
        color_transform: transform,
        ..DecodeOptions::default()
    };
    tools_jpeg::decode_with(jpeg, &opts).unwrap()
}

/// Copies a decoded chunk into the expected page, cropping at the edges.
fn put(page: &mut [u8], w: u32, h: u32, n: usize, chunk: &[u8], cw: u32, ch: u32, x0: u32, y0: u32) {
    for y in 0..ch.min(h.saturating_sub(y0)) {
        for x in 0..cw.min(w.saturating_sub(x0)) {
            let s = ((y * cw + x) as usize) * n;
            let d = (((y0 + y) * w + x0 + x) as usize) * n;
            page[d..d + n].copy_from_slice(&chunk[s..s + n]);
        }
    }
}

/// Mean and largest difference between RGBA output and RGB or gray source.
fn diff(rgba: &[u8], src: &[u8], n: usize) -> (f64, u8) {
    let mut sum = 0u64;
    let mut max = 0u8;
    let mut count = 0u64;
    for (p, s) in rgba.chunks(4).zip(src.chunks(n)) {
        assert_eq!(p[3], 255);
        for c in 0..3 {
            let want = s[if n == 1 { 0 } else { c }];
            let d = p[c].abs_diff(want);
            sum += u64::from(d);
            max = max.max(d);
            count += 1;
        }
    }
    (sum as f64 / count as f64, max)
}

fn assert_close(rgba: &[u8], src: &[u8], n: usize) {
    let (mean, max) = diff(rgba, src, n);
    assert!(mean < 3.0 && max < 48, "mean difference {mean:.2}, largest {max}");
}

// ---------------------------------------------------------------- page setup

#[derive(Clone, Copy)]
enum Kind {
    /// YCbCr JPEG from RGB pixels, with this subsampling.
    YCbCr(Subsampling),
    /// One-component JPEG, photometric BlackIsZero.
    Gray,
}

impl Kind {
    fn n(self) -> usize {
        match self {
            Kind::YCbCr(_) => 3,
            Kind::Gray => 1,
        }
    }

    fn sub_tag(self) -> Vec<u16> {
        match self {
            Kind::YCbCr(Subsampling::S444) => vec![1, 1],
            Kind::YCbCr(Subsampling::S422) => vec![2, 1],
            _ => vec![2, 2],
        }
    }
}

struct Built {
    file: Vec<u8>,
    /// What tools-jpeg gives for the chunks, stitched together.
    expected: Vec<u8>,
    /// The source pixels.
    source: Vec<u8>,
}

/// Common tags for an 8-bit JPEG page.
fn base_entries(w: u32, h: u32, kind: Kind, compression: u16) -> Vec<(u16, V)> {
    let mut e = vec![
        (256, V::L(vec![w])),
        (257, V::L(vec![h])),
        (259, V::S(vec![compression])),
        (277, V::S(vec![kind.n() as u16])),
        (258, V::S(vec![8; kind.n()])),
    ];
    match kind {
        Kind::YCbCr(_) => {
            e.push((262, V::S(vec![6])));
            e.push((530, V::S(kind.sub_tag())));
        }
        Kind::Gray => e.push((262, V::S(vec![1]))),
    }
    e
}

/// Encodes a strip or tile of the source.
fn encode_chunk(src: &[u8], w: u32, h: u32, kind: Kind, x0: u32, y0: u32, cw: u32, ch: u32) -> Vec<u8> {
    let px = region(src, w, h, kind.n(), x0, y0, cw, ch);
    match kind {
        Kind::YCbCr(s) => encode(&px, cw, ch, PixelFormat::Rgb, s),
        Kind::Gray => encode(&px, cw, ch, PixelFormat::Gray, Subsampling::S444),
    }
}

/// A stripped page. `full_last` encodes the last strip at the full
/// RowsPerStrip height, as some writers do.
fn strips(w: u32, h: u32, rps: u32, kind: Kind, tables: bool, full_last: bool) -> Built {
    let source = match kind {
        Kind::Gray => source_gray(w, h),
        _ => source_rgb(w, h),
    };
    let n = kind.n();
    let mut expected = vec![0u8; (w * h) as usize * n];
    let mut t = Tiff::new();
    let mut offsets = Vec::new();
    let mut counts = Vec::new();
    let mut shared = None;
    for y0 in (0..h).step_by(rps as usize) {
        let rows = if full_last { rps } else { rps.min(h - y0) };
        let jpeg = encode_chunk(&source, w, h, kind, 0, y0, w, rows);
        let d = direct(&jpeg, None);
        put(&mut expected, w, h, n, &d.pixels, w, rows, 0, y0);
        let stored = if tables {
            let (tb, rest) = split_tables(&jpeg);
            shared = Some(tb);
            rest
        } else {
            jpeg
        };
        offsets.push(t.blob(&stored));
        counts.push(stored.len() as u32);
    }
    let mut e = base_entries(w, h, kind, 7);
    e.push((278, V::L(vec![rps])));
    e.push((273, V::L(offsets)));
    e.push((279, V::L(counts)));
    if let Some(tb) = shared {
        e.push((347, V::U(tb)));
    }
    t.page(e);
    Built {
        file: t.finish(),
        expected,
        source,
    }
}

/// A tiled page; tiles past the right and bottom edges are padded.
fn tiles(w: u32, h: u32, tw: u32, th: u32, kind: Kind, tables: bool) -> Built {
    let source = source_rgb(w, h);
    let n = kind.n();
    let mut expected = vec![0u8; (w * h) as usize * n];
    let mut t = Tiff::new();
    let mut offsets = Vec::new();
    let mut counts = Vec::new();
    let mut shared = None;
    for y0 in (0..h).step_by(th as usize) {
        for x0 in (0..w).step_by(tw as usize) {
            let jpeg = encode_chunk(&source, w, h, kind, x0, y0, tw, th);
            let d = direct(&jpeg, None);
            put(&mut expected, w, h, n, &d.pixels, tw, th, x0, y0);
            let stored = if tables {
                let (tb, rest) = split_tables(&jpeg);
                shared = Some(tb);
                rest
            } else {
                jpeg
            };
            offsets.push(t.blob(&stored));
            counts.push(stored.len() as u32);
        }
    }
    let mut e = base_entries(w, h, kind, 7);
    e.push((322, V::L(vec![tw])));
    e.push((323, V::L(vec![th])));
    e.push((324, V::L(offsets)));
    e.push((325, V::L(counts)));
    if let Some(tb) = shared {
        e.push((347, V::U(tb)));
    }
    t.page(e);
    Built {
        file: t.finish(),
        expected,
        source,
    }
}

/// Decodes page 0 and checks it against tools-jpeg (exactly) and the source
/// (within JPEG tolerance).
fn check(b: &Built, n: usize) {
    let d = Decoder::new(&b.file).unwrap();
    let raw = d.decode_raw(0).unwrap();
    assert_eq!(raw.bits_per_sample, 8);
    assert_eq!(usize::from(raw.samples_per_pixel), n);
    assert_eq!(raw.photometric, if n == 3 { Photometric::Rgb } else { Photometric::BlackIsZero });
    assert_eq!(raw.row_bytes, raw.width as usize * n);
    assert!(raw.data == b.expected, "decoded samples differ from tools-jpeg's");
    let rgba = d.decode_rgba8(0).unwrap();
    assert_close(&rgba.data, &b.source, n);
}

// ---------------------------------------------------------------- compression 7

#[test]
fn ycbcr_420_single_strip() {
    let b = strips(45, 29, 29, Kind::YCbCr(Subsampling::S420), false, false);
    check(&b, 3);
}

#[test]
fn ycbcr_444_single_strip_with_tables() {
    let b = strips(32, 24, 24, Kind::YCbCr(Subsampling::S444), true, false);
    check(&b, 3);
}

#[test]
fn ycbcr_420_strips_last_strip_shorter() {
    for tables in [false, true] {
        let b = strips(50, 37, 16, Kind::YCbCr(Subsampling::S420), tables, false);
        check(&b, 3);
    }
}

#[test]
fn ycbcr_422_strips_with_tables() {
    let b = strips(33, 40, 8, Kind::YCbCr(Subsampling::S422), true, false);
    check(&b, 3);
}

#[test]
fn last_strip_coded_at_full_height() {
    let b = strips(24, 21, 16, Kind::YCbCr(Subsampling::S420), true, true);
    check(&b, 3);
}

#[test]
fn gray_strips() {
    for tables in [false, true] {
        let b = strips(31, 35, 16, Kind::Gray, tables, false);
        check(&b, 1);
    }
}

#[test]
fn tiles_with_edge_padding() {
    for (kind, tables) in [
        (Kind::YCbCr(Subsampling::S420), true),
        (Kind::YCbCr(Subsampling::S444), false),
        (Kind::YCbCr(Subsampling::S420), false),
    ] {
        let b = tiles(40, 30, 16, 16, kind, tables);
        check(&b, 3);
    }
    let b = tiles(19, 33, 16, 32, Kind::YCbCr(Subsampling::S420), true);
    check(&b, 3);
}

#[test]
fn subsampling_tag_does_not_override_the_jpeg() {
    // The tag says 2x2 (also the default when absent) but the JPEG is 4:4:4.
    let mut b = strips(16, 16, 16, Kind::YCbCr(Subsampling::S444), false, false);
    let d = Decoder::new(&b.file).unwrap();
    assert_eq!(d.page_info(0).unwrap().ycbcr_subsampling, (1, 1));
    // Rewrite the tag value in place: entries are inline SHORT pairs.
    let ifd = u32::from_le_bytes(b.file[4..8].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes([b.file[ifd], b.file[ifd + 1]]) as usize;
    for i in 0..count {
        let e = ifd + 2 + 12 * i;
        if u16::from_le_bytes([b.file[e], b.file[e + 1]]) == 530 {
            b.file[e + 8..e + 12].copy_from_slice(&[2, 0, 2, 0]);
        }
    }
    check(&b, 3);
}

#[test]
fn rgb_photometric_keeps_components() {
    // A three-component JPEG in a TIFF that says RGB: no colour transform,
    // whatever markers the JPEG has.
    let (w, h) = (24, 16);
    let src = source_rgb(w, h);
    let jpeg = encode(&src, w, h, PixelFormat::Rgb, Subsampling::S444);
    let mut t = Tiff::new();
    let off = t.blob(&jpeg);
    let mut e = base_entries(w, h, Kind::YCbCr(Subsampling::S444), 7);
    e.retain(|(tag, _)| *tag != 262 && *tag != 530);
    e.push((262, V::S(vec![2])));
    e.push((273, V::L(vec![off])));
    e.push((279, V::L(vec![jpeg.len() as u32])));
    t.page(e);
    let file = t.finish();
    let raw = Decoder::new(&file).unwrap().decode_raw(0).unwrap();
    assert_eq!(raw.photometric, Photometric::Rgb);
    assert_eq!(raw.data, direct(&jpeg, Some(false)).pixels);
}

#[test]
fn planar_rgb_one_jpeg_per_plane() {
    let (w, h) = (20, 18);
    let src = source_rgb(w, h);
    let mut t = Tiff::new();
    let mut offsets = Vec::new();
    let mut counts = Vec::new();
    let mut expected = vec![0u8; (w * h * 3) as usize];
    for c in 0..3 {
        let plane: Vec<u8> = src.chunks(3).map(|p| p[c]).collect();
        let jpeg = encode(&plane, w, h, PixelFormat::Gray, Subsampling::S444);
        for (i, v) in direct(&jpeg, None).pixels.iter().enumerate() {
            expected[i * 3 + c] = *v;
        }
        offsets.push(t.blob(&jpeg));
        counts.push(jpeg.len() as u32);
    }
    t.page(vec![
        (256, V::L(vec![w])),
        (257, V::L(vec![h])),
        (258, V::S(vec![8, 8, 8])),
        (259, V::S(vec![7])),
        (262, V::S(vec![2])),
        (273, V::L(offsets)),
        (277, V::S(vec![3])),
        (279, V::L(counts)),
        (284, V::S(vec![2])),
    ]);
    let file = t.finish();
    let d = Decoder::new(&file).unwrap();
    let raw = d.decode_raw(0).unwrap();
    assert_eq!(raw.data, expected);
    assert_close(&d.decode_rgba8(0).unwrap().data, &src, 3);
}

/// Wraps a whole JPEG as a one-strip Separated page.
fn cmyk_page(jpeg: &[u8]) -> Vec<u8> {
    let h = tools_jpeg::read_header(jpeg).unwrap();
    let mut t = Tiff::new();
    let off = t.blob(jpeg);
    t.page(vec![
        (256, V::L(vec![h.width])),
        (257, V::L(vec![h.height])),
        (258, V::S(vec![8, 8, 8, 8])),
        (259, V::S(vec![7])),
        (262, V::S(vec![5])),
        (273, V::L(vec![off])),
        (277, V::S(vec![4])),
        (279, V::L(vec![jpeg.len() as u32])),
    ]);
    t.finish()
}

#[test]
fn cmyk_and_ycck() {
    let files: [&[u8]; 3] = [
        include_bytes!("../../jpeg/tests/data/cmyk.jpg"),
        include_bytes!("../../jpeg/tests/data/cmyk_im.jpg"),
        include_bytes!("../../jpeg/tests/data/ycck.jpg"),
    ];
    for jpeg in files {
        let img = direct(jpeg, None);
        assert_eq!(img.color, ColorSpace::Cmyk);
        let file = cmyk_page(jpeg);
        let d = Decoder::new(&file).unwrap();
        let raw = d.decode_raw(0).unwrap();
        assert_eq!(raw.photometric, Photometric::Separated);
        // TIFF stores ink amounts (0 = none); Adobe JPEGs store them inverted.
        let want: Vec<u8> = if img.cmyk_inverted() {
            img.pixels.iter().map(|v| 255 - v).collect()
        } else {
            img.pixels.clone()
        };
        assert_eq!(raw.data, want);
        let rgba = d.decode_rgba8(0).unwrap();
        let (mean, max) = diff(&rgba.data, &img.to_rgb(), 3);
        assert!(mean < 0.5 && max <= 1, "{mean} {max}");
    }
    // Without the Adobe marker the samples are taken as stored.
    let plain = drop_segments(include_bytes!("../../jpeg/tests/data/cmyk.jpg"), 0xEE);
    let img = direct(&plain, None);
    assert!(!img.cmyk_inverted());
    let raw = Decoder::new(&cmyk_page(&plain)).unwrap().decode_raw(0).unwrap();
    assert_eq!(raw.data, img.pixels);
}

#[test]
fn multipage_jpeg_and_lzw() {
    let jp = strips(30, 20, 8, Kind::YCbCr(Subsampling::S420), true, false);
    // Rebuild with a second, LZW page appended.
    let (w2, h2) = (11u32, 7u32);
    let src2 = source_rgb(w2, h2);
    let packed = lzw::encode(&src2);
    let mut t = Tiff::new();
    // Copy page 0's data verbatim by rebuilding it from the first file.
    let d0 = Decoder::new(&jp.file).unwrap();
    let info = d0.page_info(0).unwrap();
    let mut offsets = Vec::new();
    let mut counts = Vec::new();
    for i in 0..info.chunks.len() {
        let c = d0.raw_chunk(&info, i).unwrap();
        offsets.push(t.blob(c));
        counts.push(c.len() as u32);
    }
    let mut e = base_entries(30, 20, Kind::YCbCr(Subsampling::S420), 7);
    e.push((278, V::L(vec![8])));
    e.push((273, V::L(offsets)));
    e.push((279, V::L(counts)));
    e.push((347, V::U(info.jpeg_tables.clone().unwrap())));
    t.page(e);
    let off = t.blob(&packed);
    t.page(vec![
        (256, V::L(vec![w2])),
        (257, V::L(vec![h2])),
        (258, V::S(vec![8, 8, 8])),
        (259, V::S(vec![5])),
        (262, V::S(vec![2])),
        (273, V::L(vec![off])),
        (277, V::S(vec![3])),
        (279, V::L(vec![packed.len() as u32])),
    ]);
    let file = t.finish();
    let pages = decode_rgba8_pages(&file).unwrap();
    assert_eq!(pages.len(), 2);
    assert_eq!(Decoder::new(&file).unwrap().decode_raw(0).unwrap().data, jp.expected);
    assert_close(&pages[0].data, &jp.source, 3);
    let rgb2: Vec<u8> = pages[1].data.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    assert_eq!(rgb2, src2);
}

// ---------------------------------------------------------------- bad input

/// Builds a one-strip page around arbitrary strip bytes and tables.
fn one_strip(w: u32, h: u32, strip: &[u8], tables: Option<&[u8]>) -> Vec<u8> {
    let mut t = Tiff::new();
    let off = t.blob(strip);
    let mut e = base_entries(w, h, Kind::YCbCr(Subsampling::S420), 7);
    e.push((273, V::L(vec![off])));
    e.push((279, V::L(vec![strip.len() as u32])));
    if let Some(tb) = tables {
        e.push((347, V::U(tb.to_vec())));
    }
    t.page(e);
    t.finish()
}

#[test]
fn truncated_and_corrupt_data() {
    let (w, h) = (32, 32);
    let src = source_rgb(w, h);
    let jpeg = encode(&src, w, h, PixelFormat::Rgb, Subsampling::S420);
    let (tables, rest) = split_tables(&jpeg);
    let scan = meta::segments(&jpeg).unwrap().scan_offset;

    // Cut inside the headers: no image data at all is an error. (A strip
    // with a byte count of 0 is skipped, as with every compression.)
    for cut in [1, 2, 5, 20, scan] {
        let file = one_strip(w, h, &jpeg[..cut], None);
        assert!(Decoder::new(&file).unwrap().decode_rgba8(0).is_err(), "cut at {cut}");
    }
    // Cut inside the scan: decoded as far as it goes, like other codecs.
    let file = one_strip(w, h, &jpeg[..scan + (jpeg.len() - scan) / 2], None);
    let img = Decoder::new(&file).unwrap().decode_rgba8(0).unwrap();
    assert_eq!((img.width, img.height), (w, h));

    // An abbreviated strip without its tables.
    let file = one_strip(w, h, &rest, None);
    assert!(matches!(Decoder::new(&file).unwrap().decode_raw(0), Err(Error::Corrupt(_))));
    // Tables that are not a JPEG stream, or a strip that is not one.
    let file = one_strip(w, h, &rest, Some(&tables[2..]));
    assert!(matches!(Decoder::new(&file).unwrap().decode_raw(0), Err(Error::Corrupt(_))));
    let file = one_strip(w, h, &rest[2..], Some(&tables));
    assert!(matches!(Decoder::new(&file).unwrap().decode_raw(0), Err(Error::Corrupt(_))));
    // Garbage instead of JPEG data.
    let file = one_strip(w, h, &[0x55; 300], None);
    assert!(matches!(Decoder::new(&file).unwrap().decode_raw(0), Err(Error::Corrupt(_))));

    // A strip whose JPEG frame is bigger than the strip.
    let file = one_strip(w, h - 8, &jpeg, None);
    assert!(matches!(Decoder::new(&file).unwrap().decode_raw(0), Err(Error::Corrupt(_))));
    // A gray JPEG in a three-sample page.
    let gray = encode(&source_gray(w, h), w, h, PixelFormat::Gray, Subsampling::S444);
    let file = one_strip(w, h, &gray, None);
    assert!(matches!(Decoder::new(&file).unwrap().decode_raw(0), Err(Error::Corrupt(_))));

    // Random damage to the whole file, with and without tables: an error or
    // an image, never a panic.
    let files = [
        one_strip(w, h, &jpeg, None),
        one_strip(w, h, &rest, Some(&tables)),
        tiles(40, 30, 16, 16, Kind::YCbCr(Subsampling::S420), true).file,
    ];
    let mut s = 0x1234_5678_9ABC_DEF0u64;
    let mut rng = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    for round in 0..1500 {
        let mut d = files[round % files.len()].clone();
        for _ in 0..1 + rng() % 6 {
            let i = rng() as usize % d.len();
            d[i] = rng() as u8;
        }
        // Small limits keep damaged sizes from allocating gigabytes.
        let limits = Limits {
            max_pixels: 1 << 20,
            max_bytes: 1 << 24,
            ..Limits::default()
        };
        if let Ok(dec) = Decoder::with_limits(&d, limits) {
            let _ = dec.decode_rgba8(0);
        }
        let cut = rng() as usize % d.len();
        if let Ok(dec) = Decoder::with_limits(&d[..cut], limits) {
            let _ = dec.decode_rgba8(0);
        }
    }
}

#[test]
fn unsupported_depths() {
    let jpeg = encode(&source_gray(8, 8), 8, 8, PixelFormat::Gray, Subsampling::S444);
    let mut t = Tiff::new();
    let off = t.blob(&jpeg);
    t.page(vec![
        (256, V::L(vec![8])),
        (257, V::L(vec![8])),
        (258, V::S(vec![12])),
        (259, V::S(vec![7])),
        (262, V::S(vec![1])),
        (273, V::L(vec![off])),
        (279, V::L(vec![jpeg.len() as u32])),
    ]);
    let file = t.finish();
    assert!(matches!(Decoder::new(&file).unwrap().decode_raw(0), Err(Error::Unsupported(_))));
}

#[test]
fn limits_are_honoured() {
    let b = strips(64, 64, 16, Kind::YCbCr(Subsampling::S420), true, false);
    let limits = Limits {
        max_bytes: 64 * 64 * 3 - 1,
        ..Limits::default()
    };
    assert!(matches!(
        Decoder::with_limits(&b.file, limits).unwrap().decode_raw(0),
        Err(Error::LimitExceeded(_))
    ));
    let limits = Limits {
        max_pixels: 64 * 16 - 1,
        ..Limits::default()
    };
    // The page itself is too big for this limit.
    assert!(Decoder::with_limits(&b.file, limits).unwrap().page_info(0).is_err());
}

#[test]
fn overlapping_strips_hit_the_budget() {
    // One small strip padded with 1 MB of comment segments; 200 one-row
    // strips all point at it. Each decodes, but together they would read
    // 200 MB from a 1 MB file.
    let w = 16;
    let one_row = encode(&source_rgb(w, 1), w, 1, PixelFormat::Rgb, Subsampling::S444);
    let mut padded = vec![0xFF, 0xD8];
    let com = [0xFF, 0xFE, 0xFF, 0xFF];
    for _ in 0..16 {
        padded.extend_from_slice(&com);
        padded.extend(std::iter::repeat_n(b'x', 0xFFFF - 2));
    }
    padded.extend_from_slice(&one_row[2..]);
    let h = 200;
    let mut t = Tiff::new();
    let off = t.blob(&padded);
    let mut e = base_entries(w, h, Kind::YCbCr(Subsampling::S444), 7);
    e.push((278, V::L(vec![1])));
    e.push((273, V::L(vec![off; h as usize])));
    e.push((279, V::L(vec![padded.len() as u32; h as usize])));
    t.page(e);
    let file = t.finish();
    assert!(matches!(Decoder::new(&file).unwrap().decode_raw(0), Err(Error::LimitExceeded(_))));
}

// ---------------------------------------------------------------- compression 6

/// Tags for an old-style JPEG page.
fn old_entries(w: u32, h: u32, photometric: u16) -> Vec<(u16, V)> {
    vec![
        (256, V::L(vec![w])),
        (257, V::L(vec![h])),
        (258, V::S(vec![8, 8, 8])),
        (259, V::S(vec![6])),
        (262, V::S(vec![photometric])),
        (277, V::S(vec![3])),
    ]
}

fn old_raw(file: &[u8]) -> tools_tiff::Result<tools_tiff::RawImage> {
    Decoder::new(file)?.decode_raw(0)
}

/// The SOS marker and the start of the entropy-coded data after it.
fn scan_parts(jpeg: &[u8]) -> (usize, usize) {
    let sos = meta::segments(jpeg).unwrap().scan_offset;
    let len = usize::from(jpeg[sos + 2]) << 8 | usize::from(jpeg[sos + 3]);
    (sos, sos + 2 + len)
}

#[test]
fn old_jpeg_interchange_format_whole_stream() {
    let (w, h) = (37, 26);
    let src = source_rgb(w, h);
    let jpeg = encode(&src, w, h, PixelFormat::Rgb, Subsampling::S420);
    let want = direct(&jpeg, None).pixels;
    let (sos, _) = scan_parts(&jpeg);
    // Strips point into the stream, as most writers did; also labelled RGB
    // (the JPEG's markers then decide), and with no strips or length at all.
    for (photometric, strips, length) in [(6, true, true), (2, true, true), (6, false, false)] {
        let mut t = Tiff::new();
        let off = t.blob(&jpeg);
        let mut e = old_entries(w, h, photometric);
        e.push((513, V::L(vec![off])));
        if length {
            e.push((514, V::L(vec![jpeg.len() as u32])));
        }
        if strips {
            e.push((273, V::L(vec![off + sos as u32])));
            e.push((279, V::L(vec![(jpeg.len() - sos) as u32])));
            e.push((278, V::L(vec![h])));
        }
        t.page(e);
        let file = t.finish();
        let raw = old_raw(&file).unwrap();
        assert_eq!(raw.photometric, Photometric::Rgb);
        assert_eq!(raw.data, want, "photometric {photometric}, strips {strips}");
        assert_close(&Decoder::new(&file).unwrap().decode_rgba8(0).unwrap().data, &src, 3);
    }
}

#[test]
fn old_jpeg_headers_in_tag_513_and_data_in_strips() {
    let (w, h) = (40, 32);
    let src = source_rgb(w, h);
    let jpeg = encode(&src, w, h, PixelFormat::Rgb, Subsampling::S420);
    let want = direct(&jpeg, None).pixels;
    let (sos, data) = scan_parts(&jpeg);
    // The headers end before the scan header, or just after it; the rest is
    // split over two strips stored apart from the headers.
    for head_end in [sos, data] {
        let rest = &jpeg[head_end..];
        let mid = rest.len() / 2;
        let mut t = Tiff::new();
        let s1 = t.blob(&rest[..mid]);
        let s2 = t.blob(&rest[mid..]);
        let off = t.blob(&jpeg[..head_end]);
        let mut e = old_entries(w, h, 6);
        e.push((513, V::L(vec![off])));
        e.push((514, V::L(vec![head_end as u32])));
        e.push((273, V::L(vec![s1, s2])));
        e.push((279, V::L(vec![mid as u32, (rest.len() - mid) as u32])));
        e.push((278, V::L(vec![h / 2])));
        t.page(e);
        let raw = old_raw(&t.finish()).unwrap();
        assert_eq!(raw.data, want, "headers end at {head_end}");
    }
}

#[test]
fn old_jpeg_strips_are_complete_streams() {
    let (w, h, rps) = (30, 21, 8);
    let src = source_rgb(w, h);
    let mut want = vec![0u8; (w * h * 3) as usize];
    let mut t = Tiff::new();
    let mut offsets = Vec::new();
    let mut counts = Vec::new();
    for y0 in (0..h).step_by(rps as usize) {
        let rows = rps.min(h - y0);
        let jpeg = encode(&region(&src, w, h, 3, 0, y0, w, rows), w, rows, PixelFormat::Rgb, Subsampling::S420);
        put(&mut want, w, h, 3, &direct(&jpeg, None).pixels, w, rows, 0, y0);
        offsets.push(t.blob(&jpeg));
        counts.push(jpeg.len() as u32);
    }
    let mut e = old_entries(w, h, 6);
    e.push((273, V::L(offsets)));
    e.push((279, V::L(counts)));
    e.push((278, V::L(vec![rps])));
    t.page(e);
    let file = t.finish();
    assert_eq!(old_raw(&file).unwrap().data, want);
    assert_close(&Decoder::new(&file).unwrap().decode_rgba8(0).unwrap().data, &src, 3);
}

#[test]
fn old_jpeg_other_layouts_and_damage() {
    let (w, h) = (24, 16);
    let src = source_rgb(w, h);
    let jpeg = encode(&src, w, h, PixelFormat::Rgb, Subsampling::S420);
    let (_, data) = scan_parts(&jpeg);

    // Raw scan data in the strips with the tables elsewhere: not supported.
    let mut t = Tiff::new();
    let off = t.blob(&jpeg[data..]);
    let mut e = old_entries(w, h, 6);
    e.push((273, V::L(vec![off])));
    e.push((279, V::L(vec![(jpeg.len() - data) as u32])));
    t.page(e);
    assert!(matches!(old_raw(&t.finish()), Err(Error::Unsupported(_))));

    // A complete stream cut short inside its scan: decoded as far as it goes.
    let cut = data + (jpeg.len() - data) / 2;
    let mut t = Tiff::new();
    let off = t.blob(&jpeg[..cut]);
    let mut e = old_entries(w, h, 6);
    e.push((513, V::L(vec![off])));
    e.push((514, V::L(vec![cut as u32])));
    t.page(e);
    let raw = old_raw(&t.finish()).unwrap();
    assert_eq!(raw.data.len(), (w * h * 3) as usize);

    // Tag 513 pointing at garbage, or past the end of the file.
    let mut t = Tiff::new();
    let off = t.blob(&[0x42; 200]);
    let mut e = old_entries(w, h, 6);
    e.push((513, V::L(vec![off])));
    e.push((514, V::L(vec![200])));
    t.page(e);
    assert!(matches!(old_raw(&t.finish()), Err(Error::Corrupt(_))));
    let mut t = Tiff::new();
    let mut e = old_entries(w, h, 6);
    e.push((513, V::L(vec![1 << 20])));
    t.page(e);
    assert!(old_raw(&t.finish()).is_err());

    // Random damage: an error or an image, never a panic.
    let mut t = Tiff::new();
    let off = t.blob(&jpeg);
    let mut e = old_entries(w, h, 6);
    e.push((513, V::L(vec![off])));
    e.push((514, V::L(vec![jpeg.len() as u32])));
    e.push((273, V::L(vec![off + data as u32])));
    e.push((279, V::L(vec![(jpeg.len() - data) as u32])));
    t.page(e);
    let file = t.finish();
    let mut s = 0x0BAD_5EEDu64;
    for _ in 0..600 {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let mut d = file.clone();
        let i = s as usize % d.len();
        d[i] = (s >> 32) as u8;
        let limits = Limits {
            max_pixels: 1 << 20,
            max_bytes: 1 << 24,
            ..Limits::default()
        };
        if let Ok(dec) = Decoder::with_limits(&d[..d.len() - (s >> 40) as usize % 64], limits) {
            let _ = dec.decode_rgba8(0);
        }
    }
}
