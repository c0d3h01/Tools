//! The decoder: marker parsing (T.81 Annex B), sequential and progressive
//! Huffman decoding (Annex F and G), restart handling and resync.

use crate::bits::BitReader;
use crate::color;
use crate::dct::idct_block;
use crate::error::{invalid, Error};
use crate::huffman::Decoder as Huffman;
use crate::meta::exif_orientation;
use crate::tables::ZIGZAG;

/// How the image data is coded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coding {
    /// SOF0: baseline sequential DCT, Huffman.
    Baseline,
    /// SOF1: extended sequential DCT, Huffman (8-bit here).
    ExtendedSequential,
    /// SOF2: progressive DCT, Huffman.
    Progressive,
}

/// The colour space of decoded pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSpace {
    /// One channel.
    Gray,
    /// Three channels, red, green, blue.
    Rgb,
    /// Four channels, cyan, magenta, yellow, black, as stored in the file.
    /// Files with an Adobe marker store CMYK inverted (255 = no ink); see
    /// [`Image::cmyk_inverted`] and [`crate::cmyk_to_rgb`].
    Cmyk,
}

impl ColorSpace {
    /// Number of bytes per pixel.
    pub fn channels(self) -> usize {
        match self {
            ColorSpace::Gray => 1,
            ColorSpace::Rgb => 3,
            ColorSpace::Cmyk => 4,
        }
    }
}

/// The JFIF APP0 header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Jfif {
    /// Major and minor version, e.g. (1, 1).
    pub version: (u8, u8),
    /// Density units: 0 = aspect ratio only, 1 = dots per inch, 2 = dots per cm.
    pub units: u8,
    /// Horizontal density.
    pub x_density: u16,
    /// Vertical density.
    pub y_density: u16,
}

/// The Adobe APP14 header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Adobe {
    /// DCTEncode version.
    pub version: u16,
    /// Flags0 field.
    pub flags0: u16,
    /// Flags1 field.
    pub flags1: u16,
    /// Colour transform: 0 = none (RGB or CMYK), 1 = YCbCr, 2 = YCCK.
    pub transform: u8,
}

/// Metadata found in the file's marker segments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    /// JFIF header, if present.
    pub jfif: Option<Jfif>,
    /// The EXIF TIFF structure (APP1 payload after `Exif\0\0`), if present.
    pub exif: Option<Vec<u8>>,
    /// EXIF orientation (1 to 8), if the EXIF block has a valid one.
    pub orientation: Option<u16>,
    /// The ICC profile reassembled from its APP2 chunks, if present.
    pub icc_profile: Option<Vec<u8>>,
    /// Adobe APP14 header, if present.
    pub adobe: Option<Adobe>,
    /// COM segment contents in file order.
    pub comments: Vec<Vec<u8>>,
}

/// Frame information read without decoding the image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Number of components (1, 3 or 4).
    pub components: u8,
    /// Sample precision in bits (8 for every file this crate decodes).
    pub precision: u8,
    /// How the data is coded.
    pub coding: Coding,
    /// Horizontal and vertical sampling factor of each component.
    pub sampling: Vec<(u8, u8)>,
    /// The colour space `decode` will return.
    pub color: ColorSpace,
    /// Metadata seen before the first scan.
    pub metadata: Metadata,
}

/// Decoder settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeOptions {
    /// Largest `width * height` accepted. Default 2^27 (about 134 million).
    pub max_pixels: u64,
    /// Return [`Error::Damaged`] for damaged image data instead of a
    /// best-effort image with warnings.
    pub strict: bool,
    /// Override the colour transform: `Some(true)` treats 3 components as
    /// YCbCr and 4 as YCCK, `Some(false)` treats them as RGB and CMYK.
    /// `None` follows the Adobe and JFIF markers (PDF's `/ColorTransform`
    /// maps directly onto this).
    pub color_transform: Option<bool>,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        DecodeOptions {
            max_pixels: 1 << 27,
            strict: false,
            color_transform: None,
        }
    }
}

/// A decoded image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Colour space of `pixels`.
    pub color: ColorSpace,
    /// Interleaved samples, row by row, `width * height * channels` bytes.
    pub pixels: Vec<u8>,
    /// How the file was coded.
    pub coding: Coding,
    /// Metadata from the file.
    pub metadata: Metadata,
    /// Damage that was worked around; empty for a clean file.
    pub warnings: Vec<String>,
}

impl Image {
    /// Number of bytes per pixel (1, 3 or 4).
    pub fn components(&self) -> usize {
        self.color.channels()
    }

    /// True when the pixels are CMYK stored with Adobe's inverted
    /// convention (255 means no ink).
    pub fn cmyk_inverted(&self) -> bool {
        self.color == ColorSpace::Cmyk && self.metadata.adobe.is_some()
    }

    /// The pixels as RGB: gray is expanded, CMYK goes through
    /// [`crate::cmyk_to_rgb`].
    pub fn to_rgb(&self) -> Vec<u8> {
        match self.color {
            ColorSpace::Rgb => self.pixels.clone(),
            ColorSpace::Gray => self.pixels.iter().flat_map(|&g| [g, g, g]).collect(),
            ColorSpace::Cmyk => color::cmyk_to_rgb(&self.pixels, self.cmyk_inverted()),
        }
    }
}

/// How the components are turned into output pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Transform {
    Gray,
    Rgb,
    YCbCr,
    Cmyk,
    Ycck,
}

pub(crate) struct Component {
    pub id: u8,
    pub h: usize,
    pub v: usize,
    tq: usize,
    /// Blocks per row and column in the padded plane (whole MCUs).
    pub bw: usize,
    pub bh: usize,
    /// True size of the component in samples.
    pub cw: usize,
    pub ch: usize,
    /// Samples, `bw * 8` wide and `bh * 8` high.
    pub plane: Vec<u8>,
    /// Progressive only: coefficients, 64 per block, natural order.
    coefs: Vec<i16>,
    /// The quantisation table latched at the component's first scan.
    quant: Option<[u16; 64]>,
    pred: i32,
}

struct Frame {
    width: usize,
    height: usize,
    coding: Coding,
    hmax: usize,
    vmax: usize,
    mcux: usize,
    mcuy: usize,
    comps: Vec<Component>,
}

#[derive(Default)]
struct MetaCollector {
    meta: Metadata,
    icc_chunks: Vec<(u8, Vec<u8>)>,
}

impl MetaCollector {
    fn app(&mut self, marker: u8, p: &[u8]) {
        match marker {
            0xE0 if p.starts_with(b"JFIF\0") && p.len() >= 12 => {
                self.meta.jfif = Some(Jfif {
                    version: (p[5], p[6]),
                    units: p[7],
                    x_density: u16::from_be_bytes([p[8], p[9]]),
                    y_density: u16::from_be_bytes([p[10], p[11]]),
                });
            }
            0xE1 if p.starts_with(b"Exif\0") && self.meta.exif.is_none() => {
                let t = p.get(6..).unwrap_or(&[]);
                self.meta.orientation = exif_orientation(t);
                self.meta.exif = Some(t.to_vec());
            }
            0xE2 if p.starts_with(b"ICC_PROFILE\0") && p.len() >= 14 => {
                if self.icc_chunks.len() < 256 {
                    self.icc_chunks.push((p[12], p[14..].to_vec()));
                }
            }
            0xEE if p.starts_with(b"Adobe") && p.len() >= 12 => {
                self.meta.adobe = Some(Adobe {
                    version: u16::from_be_bytes([p[5], p[6]]),
                    flags0: u16::from_be_bytes([p[7], p[8]]),
                    flags1: u16::from_be_bytes([p[9], p[10]]),
                    transform: p[11],
                });
            }
            _ => {}
        }
    }

    fn finish(mut self) -> Metadata {
        if !self.icc_chunks.is_empty() {
            self.icc_chunks.sort_by_key(|c| c.0);
            let mut icc = Vec::new();
            for (_, c) in &self.icc_chunks {
                icc.extend_from_slice(c);
            }
            self.meta.icc_profile = Some(icc);
        }
        self.meta
    }
}

/// The most scans a file may contain; real files have about ten.
const MAX_SCANS: usize = 512;

struct Parser<'a> {
    data: &'a [u8],
    pos: usize,
    opts: DecodeOptions,
    qt: [Option<[u16; 64]>; 4],
    dc: [Option<Huffman>; 4],
    ac: [Option<Huffman>; 4],
    restart: usize,
    frame: Option<Frame>,
    meta: MetaCollector,
    warnings: Vec<String>,
    scans: usize,
    /// Stop after the frame header (for `read_header`).
    header_only: bool,
}

fn be16(p: &[u8], at: usize) -> Result<usize, Error> {
    match p.get(at..at + 2) {
        Some(b) => Ok(usize::from(b[0]) << 8 | usize::from(b[1])),
        None => Err(Error::Truncated("the end of a marker segment")),
    }
}

impl<'a> Parser<'a> {
    fn new(data: &'a [u8], opts: &DecodeOptions, header_only: bool) -> Result<Self, Error> {
        if data.get(..2) != Some(&[0xFF, 0xD8]) {
            return Err(Error::NotJpeg);
        }
        Ok(Parser {
            data,
            pos: 2,
            opts: opts.clone(),
            qt: [None; 4],
            dc: [None, None, None, None],
            ac: [None, None, None, None],
            restart: 0,
            frame: None,
            meta: MetaCollector::default(),
            warnings: Vec::new(),
            scans: 0,
            header_only,
        })
    }

    fn warn(&mut self, msg: &str) -> Result<(), Error> {
        if self.opts.strict {
            return Err(Error::Damaged(msg.to_string()));
        }
        if self.warnings.len() < 64 && !self.warnings.iter().any(|w| w == msg) {
            self.warnings.push(msg.to_string());
        }
        Ok(())
    }

    /// Finds the next marker from `pos`, skipping fill bytes and (with a
    /// warning) stray data. Leaves `pos` after the marker code.
    fn next_marker(&mut self) -> Result<Option<u8>, Error> {
        let mut skipped = false;
        loop {
            let Some(&b) = self.data.get(self.pos) else {
                return Ok(None);
            };
            if b != 0xFF {
                skipped = true;
                self.pos += 1;
                continue;
            }
            match self.data.get(self.pos + 1) {
                None => return Ok(None),
                Some(0xFF) => self.pos += 1,
                Some(0x00) => {
                    skipped = true;
                    self.pos += 2;
                }
                Some(&m) => {
                    self.pos += 2;
                    if skipped {
                        self.warn("there are stray bytes between segments")?;
                    }
                    return Ok(Some(m));
                }
            }
        }
    }

    /// Reads a segment's payload and moves past it.
    fn segment(&mut self) -> Result<&'a [u8], Error> {
        let len = be16(self.data, self.pos)?;
        if len < 2 {
            return Err(invalid("a marker segment has an impossible length"));
        }
        let p = self
            .data
            .get(self.pos + 2..self.pos + len)
            .ok_or(Error::Truncated("the end of a marker segment"))?;
        self.pos += len;
        Ok(p)
    }

    fn parse(&mut self) -> Result<(), Error> {
        match self.parse_segments() {
            // Once some image data is decoded, damaged or missing headers
            // further on end the decode with a warning instead of an error.
            Err(Error::Truncated(_)) | Err(Error::Invalid(_)) if self.scans > 0 && !self.header_only => {
                self.warn("the file is damaged after the first scan")?;
                Ok(())
            }
            r => r,
        }
    }

    fn parse_segments(&mut self) -> Result<(), Error> {
        loop {
            let Some(m) = self.next_marker()? else {
                if self.frame.is_none() || self.scans == 0 {
                    return Err(Error::Truncated("its first image scan"));
                }
                self.warn("the file ends without an end-of-image marker")?;
                return Ok(());
            };
            match m {
                0xD8 => self.warn("there is a second start-of-image marker")?,
                0xD9 => {
                    if self.frame.is_none() || self.scans == 0 {
                        return Err(Error::Truncated("its first image scan"));
                    }
                    return Ok(());
                }
                0xD0..=0xD7 | 0x01 => {}
                0xC0..=0xC2 => {
                    let p = self.segment()?;
                    if self.frame.is_some() {
                        self.warn("there is a second frame header")?;
                        continue;
                    }
                    self.frame_header(m, p)?;
                    if self.header_only {
                        return Ok(());
                    }
                }
                0xC3 => return Err(Error::Unsupported("lossless coding".into())),
                0xC5..=0xC7 => return Err(Error::Unsupported("hierarchical coding".into())),
                0xC9..=0xCB | 0xCD..=0xCF => return Err(Error::Unsupported("arithmetic coding".into())),
                0xC4 => {
                    let p = self.segment()?;
                    self.huffman_tables(p)?;
                }
                0xDB => {
                    let p = self.segment()?;
                    self.quant_tables(p)?;
                }
                0xDD => {
                    let p = self.segment()?;
                    self.restart = be16(p, 0)?;
                }
                0xDA => {
                    let p = self.segment()?;
                    if self.frame.is_none() {
                        return Err(invalid("an image scan comes before the frame header"));
                    }
                    if self.header_only {
                        return Ok(());
                    }
                    if self.scans >= MAX_SCANS {
                        self.warn("there are too many scans; the rest were ignored")?;
                        return Ok(());
                    }
                    self.scans += 1;
                    self.scan(p)?;
                }
                0xE0..=0xEF => {
                    let p = self.segment()?;
                    self.meta.app(m, p);
                }
                0xFE => {
                    let p = self.segment()?;
                    if self.meta.meta.comments.len() < 256 {
                        self.meta.meta.comments.push(p.to_vec());
                    }
                }
                _ => {
                    // DAC, DNL, JPG extensions, reserved: skip by length.
                    self.segment()?;
                }
            }
        }
    }

    fn quant_tables(&mut self, mut p: &[u8]) -> Result<(), Error> {
        while let Some((&pq_tq, rest)) = p.split_first() {
            let pq = pq_tq >> 4;
            let tq = usize::from(pq_tq & 15);
            if tq > 3 || pq > 1 {
                return Err(invalid("a quantisation table header is out of range"));
            }
            let n = if pq == 0 { 64 } else { 128 };
            let body = rest.get(..n).ok_or(Error::Truncated("a quantisation table"))?;
            let mut t = [0u16; 64];
            for (k, &z) in ZIGZAG.iter().enumerate() {
                let v = if pq == 0 {
                    u16::from(body[k])
                } else {
                    u16::from_be_bytes([body[2 * k], body[2 * k + 1]])
                };
                t[z] = v.max(1);
            }
            self.qt[tq] = Some(t);
            p = &rest[n..];
        }
        Ok(())
    }

    fn huffman_tables(&mut self, mut p: &[u8]) -> Result<(), Error> {
        while let Some((&tc_th, rest)) = p.split_first() {
            let tc = tc_th >> 4;
            let th = usize::from(tc_th & 15);
            if tc > 1 || th > 3 {
                return Err(invalid("a Huffman table header is out of range"));
            }
            let counts = rest.get(..16).ok_or(Error::Truncated("a Huffman table"))?;
            let mut bits = [0u8; 16];
            bits.copy_from_slice(counts);
            let total: usize = bits.iter().map(|&b| usize::from(b)).sum();
            let values = rest.get(16..16 + total).ok_or(Error::Truncated("a Huffman table"))?;
            let table = Huffman::new(&bits, values)?;
            if tc == 0 {
                self.dc[th] = Some(table);
            } else {
                self.ac[th] = Some(table);
            }
            p = &rest[16 + total..];
        }
        Ok(())
    }

    fn frame_header(&mut self, marker: u8, p: &[u8]) -> Result<(), Error> {
        let precision = *p.first().ok_or(Error::Truncated("the frame header"))?;
        let height = be16(p, 1)?;
        let width = be16(p, 3)?;
        let nf = usize::from(*p.get(5).ok_or(Error::Truncated("the frame header"))?);
        if precision != 8 {
            return Err(Error::Unsupported(format!("{precision}-bit samples")));
        }
        if height == 0 {
            return Err(Error::Unsupported("a height defined after the image data (DNL)".into()));
        }
        if width == 0 {
            return Err(invalid("the image width is zero"));
        }
        if !matches!(nf, 1 | 3 | 4) {
            return Err(Error::Unsupported(format!("{nf} colour components")));
        }
        let pixels = (width as u64) * (height as u64);
        if !self.header_only && pixels > self.opts.max_pixels {
            return Err(Error::TooLarge(format!(
                "{width} by {height} pixels is more than the limit of {} pixels",
                self.opts.max_pixels
            )));
        }
        let spec = p.get(6..6 + 3 * nf).ok_or(Error::Truncated("the frame header"))?;
        let mut comps = Vec::with_capacity(nf);
        for c in spec.chunks_exact(3) {
            let (h, v, tq) = (usize::from(c[1] >> 4), usize::from(c[1] & 15), usize::from(c[2]));
            if !(1..=4).contains(&h) || !(1..=4).contains(&v) {
                return Err(invalid("a sampling factor is out of range"));
            }
            if tq > 3 {
                return Err(invalid("a component uses a quantisation table that can't exist"));
            }
            if comps.iter().any(|x: &Component| x.id == c[0]) {
                return Err(invalid("two components have the same id"));
            }
            comps.push(Component {
                id: c[0],
                h,
                v,
                tq,
                bw: 0,
                bh: 0,
                cw: 0,
                ch: 0,
                plane: Vec::new(),
                coefs: Vec::new(),
                quant: None,
                pred: 0,
            });
        }
        let hmax = comps.iter().map(|c| c.h).max().unwrap_or(1);
        let vmax = comps.iter().map(|c| c.v).max().unwrap_or(1);
        let mcux = width.div_ceil(8 * hmax);
        let mcuy = height.div_ceil(8 * vmax);
        let mut blocks: u64 = 0;
        for c in comps.iter_mut() {
            c.bw = mcux * c.h;
            c.bh = mcuy * c.v;
            c.cw = (width * c.h).div_ceil(hmax);
            c.ch = (height * c.v).div_ceil(vmax);
            blocks += (c.bw as u64) * (c.bh as u64);
        }
        // A real file spends at least one bit per block; allow lots of
        // slack for truncated files but refuse absurd claims before
        // allocating anything.
        let remaining = self.data.len().saturating_sub(self.pos) as u64;
        if !self.header_only && blocks > (remaining + 64) * 64 {
            return Err(Error::TooLarge(format!(
                "a {width} by {height} image can't fit in a file of {} bytes",
                self.data.len()
            )));
        }
        let coding = match marker {
            0xC0 => Coding::Baseline,
            0xC1 => Coding::ExtendedSequential,
            _ => Coding::Progressive,
        };
        if !self.header_only {
            for c in comps.iter_mut() {
                let samples = c.bw * c.bh * 64;
                if coding == Coding::Progressive {
                    c.coefs = vec![0i16; samples];
                } else {
                    c.plane = vec![128u8; samples];
                }
            }
        }
        self.frame = Some(Frame {
            width,
            height,
            coding,
            hmax,
            vmax,
            mcux,
            mcuy,
            comps,
        });
        Ok(())
    }

    /// Parses a scan header and decodes the scan's data.
    fn scan(&mut self, p: &[u8]) -> Result<(), Error> {
        let ns = usize::from(*p.first().ok_or(Error::Truncated("a scan header"))?);
        let spec = p.get(1..1 + 2 * ns).ok_or(Error::Truncated("a scan header"))?;
        let tail = p.get(1 + 2 * ns..4 + 2 * ns).ok_or(Error::Truncated("a scan header"))?;
        let (ss, se, ah, al) = (tail[0], tail[1], tail[2] >> 4, tail[2] & 15);
        let Some(frame) = self.frame.as_mut() else {
            return Err(invalid("an image scan comes before the frame header"));
        };
        let progressive = frame.coding == Coding::Progressive;
        let mut sel = Vec::with_capacity(ns);
        let mut bad = None;
        if ns == 0 || ns > 4 {
            bad = Some("a scan has an impossible number of components");
        }
        for c in spec.chunks_exact(2) {
            match frame.comps.iter().position(|x| x.id == c[0]) {
                Some(i) if !sel.iter().any(|s: &(usize, usize, usize)| s.0 == i) => {
                    sel.push((i, usize::from(c[1] >> 4), usize::from(c[1] & 15)));
                }
                _ => bad = Some("a scan names a component that isn't in the frame"),
            }
        }
        if ns > 1 && sel.iter().map(|s| frame.comps[s.0].h * frame.comps[s.0].v).sum::<usize>() > 10 {
            bad = Some("an interleaved scan has more than 10 blocks per unit");
        }
        let kind = if !progressive {
            ScanKind::Sequential
        } else if se > 63 || ss > se || al > 13 || (ss == 0 && se != 0) || (ss > 0 && ns != 1) {
            bad = bad.or(Some("a progressive scan has invalid parameters"));
            ScanKind::Sequential
        } else if ss == 0 {
            if ah == 0 {
                ScanKind::DcFirst { al }
            } else {
                ScanKind::DcRefine { al }
            }
        } else if ah == 0 {
            ScanKind::AcFirst { ss, se, al }
        } else {
            ScanKind::AcRefine { ss, se, al }
        };
        // Tables the scan needs.
        let mut dc = Vec::with_capacity(sel.len());
        let mut ac = Vec::with_capacity(sel.len());
        for &(ci, td, ta) in &sel {
            let need_dc = matches!(kind, ScanKind::Sequential | ScanKind::DcFirst { .. });
            let need_ac = matches!(kind, ScanKind::Sequential | ScanKind::AcFirst { .. } | ScanKind::AcRefine { .. });
            let d = self.dc.get(td).and_then(|t| t.clone());
            let a = self.ac.get(ta).and_then(|t| t.clone());
            if (need_dc && d.is_none()) || (need_ac && a.is_none()) {
                bad = bad.or(Some("a scan uses a Huffman table that was never defined"));
            }
            dc.push(d);
            ac.push(a);
            let comp = &mut frame.comps[ci];
            if comp.quant.is_none() {
                match self.qt[comp.tq] {
                    Some(q) => comp.quant = Some(q),
                    None => bad = bad.or(Some("a component uses a quantisation table that was never defined")),
                }
            }
        }
        if let Some(msg) = bad {
            self.warn(msg)?;
            // Skip the scan's data.
            let mut r = BitReader::new(self.data, self.pos);
            while let Some(0xD0..=0xD7) = r.next_marker() {
                r.skip_marker();
            }
            self.pos = r.position();
            return Ok(());
        }
        let single = sel.len() == 1;
        let (mcus_x, mcus_y) = if single {
            let c = &frame.comps[sel[0].0];
            (c.cw.div_ceil(8), c.ch.div_ceil(8))
        } else {
            (frame.mcux, frame.mcuy)
        };
        let mut st = ScanState {
            frame,
            sel: sel.iter().map(|s| s.0).collect(),
            dc,
            ac,
            kind,
            eobrun: 0,
            mcus_x,
            single,
            blk: [0; 64],
        };
        let mut r = BitReader::new(self.data, self.pos);
        let outcome = run_scan(&mut r, &mut st, mcus_x * mcus_y, self.restart);
        // Find where the scan's data ends.
        while let Some(0xD0..=0xD7) = r.next_marker() {
            r.skip_marker();
        }
        self.pos = r.position();
        for w in outcome {
            self.warn(w)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum ScanKind {
    Sequential,
    DcFirst { al: u8 },
    DcRefine { al: u8 },
    AcFirst { ss: u8, se: u8, al: u8 },
    AcRefine { ss: u8, se: u8, al: u8 },
}

struct ScanState<'f> {
    frame: &'f mut Frame,
    /// Frame component index of each scan component.
    sel: Vec<usize>,
    dc: Vec<Option<Huffman>>,
    ac: Vec<Option<Huffman>>,
    kind: ScanKind,
    eobrun: u32,
    mcus_x: usize,
    single: bool,
    blk: [i32; 64],
}

/// Marks damage inside a restart interval.
struct Bad;

#[inline]
fn sat16(v: i32) -> i16 {
    v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

impl ScanState<'_> {
    fn reset(&mut self) {
        self.eobrun = 0;
        for &ci in &self.sel {
            self.frame.comps[ci].pred = 0;
        }
    }

    fn mcu(&mut self, r: &mut BitReader, idx: usize) -> Result<(), Bad> {
        let mx = idx % self.mcus_x;
        let my = idx / self.mcus_x;
        if self.single {
            return self.block(r, 0, mx, my);
        }
        for s in 0..self.sel.len() {
            let c = &self.frame.comps[self.sel[s]];
            let (h, v) = (c.h, c.v);
            for by in 0..v {
                for bx in 0..h {
                    self.block(r, s, mx * h + bx, my * v + by)?;
                }
            }
        }
        Ok(())
    }

    fn block(&mut self, r: &mut BitReader, s: usize, bx: usize, by: usize) -> Result<(), Bad> {
        let ci = self.sel[s];
        match self.kind {
            ScanKind::Sequential => {
                let (Some(dc), Some(ac)) = (self.dc[s].as_ref(), self.ac[s].as_ref()) else {
                    return Err(Bad);
                };
                let comp = &mut self.frame.comps[ci];
                let q = comp.quant.unwrap_or([1; 64]);
                let blk = &mut self.blk;
                *blk = [0; 64];
                let t = u32::from(dc.decode(r).ok_or(Bad)?);
                if t > 16 {
                    return Err(Bad);
                }
                comp.pred = comp.pred.wrapping_add(r.receive_extend(t));
                blk[0] = (i64::from(comp.pred) * i64::from(q[0])).clamp(i32::MIN.into(), i32::MAX.into()) as i32;
                let mut k = 1usize;
                while k < 64 {
                    let rs = dc_ac(ac.decode(r))?;
                    let (run, size) = (usize::from(rs >> 4), u32::from(rs & 15));
                    if size == 0 {
                        if run == 15 {
                            k += 16;
                            continue;
                        }
                        break;
                    }
                    k += run;
                    let z = *ZIGZAG.get(k).ok_or(Bad)?;
                    blk[z] = r.receive_extend(size) * i32::from(q[z]);
                    k += 1;
                }
                let stride = comp.bw * 8;
                let at = by * 8 * stride + bx * 8;
                if let Some(out) = comp.plane.get_mut(at..) {
                    idct_block(blk, out, stride);
                }
                Ok(())
            }
            ScanKind::DcFirst { al } => {
                let dc = self.dc[s].as_ref().ok_or(Bad)?;
                let comp = &mut self.frame.comps[ci];
                let t = u32::from(dc.decode(r).ok_or(Bad)?);
                if t > 16 {
                    return Err(Bad);
                }
                comp.pred = comp.pred.wrapping_add(r.receive_extend(t));
                let at = (by * comp.bw + bx) * 64;
                let v = comp.pred.clamp(-(1 << 16), 1 << 16) << al;
                if let Some(c) = comp.coefs.get_mut(at) {
                    *c = sat16(v);
                }
                Ok(())
            }
            ScanKind::DcRefine { al } => {
                let comp = &mut self.frame.comps[ci];
                let at = (by * comp.bw + bx) * 64;
                if r.bit() {
                    if let Some(c) = comp.coefs.get_mut(at) {
                        *c |= 1 << al;
                    }
                }
                Ok(())
            }
            ScanKind::AcFirst { ss, se, al } => {
                if self.eobrun > 0 {
                    self.eobrun -= 1;
                    return Ok(());
                }
                let ac = self.ac[s].as_ref().ok_or(Bad)?;
                let comp = &mut self.frame.comps[ci];
                let at = (by * comp.bw + bx) * 64;
                let blk = comp.coefs.get_mut(at..at + 64).ok_or(Bad)?;
                let mut k = usize::from(ss);
                let se = usize::from(se);
                while k <= se {
                    let rs = dc_ac(ac.decode(r))?;
                    let (run, size) = (u32::from(rs >> 4), u32::from(rs & 15));
                    if size == 0 {
                        if run < 15 {
                            self.eobrun = (1u32 << run) - 1;
                            if run > 0 {
                                self.eobrun += r.bits(run);
                            }
                            break;
                        }
                        k += 16;
                        continue;
                    }
                    k += run as usize;
                    if k > se {
                        return Err(Bad);
                    }
                    let z = ZIGZAG[k];
                    blk[z] = sat16(r.receive_extend(size) << al);
                    k += 1;
                }
                Ok(())
            }
            ScanKind::AcRefine { ss, se, al } => {
                let ac = self.ac[s].as_ref().ok_or(Bad)?;
                let comp = &mut self.frame.comps[ci];
                let at = (by * comp.bw + bx) * 64;
                let blk = comp.coefs.get_mut(at..at + 64).ok_or(Bad)?;
                ac_refine(r, ac, blk, usize::from(ss), usize::from(se), al, &mut self.eobrun)
            }
        }
    }
}

#[inline]
fn dc_ac(sym: Option<u8>) -> Result<u8, Bad> {
    sym.ok_or(Bad)
}

/// Refines one already non-zero coefficient by a correction bit (G.1.2.3).
#[inline]
fn refine(r: &mut BitReader, c: &mut i16, p1: i16) {
    if r.bit() && (*c & p1) == 0 {
        *c = if *c >= 0 { c.saturating_add(p1) } else { c.saturating_sub(p1) };
    }
}

/// AC successive-approximation refinement of one block (G.1.2.3).
fn ac_refine(r: &mut BitReader, ac: &Huffman, blk: &mut [i16], ss: usize, se: usize, al: u8, eobrun: &mut u32) -> Result<(), Bad> {
    let p1: i16 = 1 << al;
    let mut k = ss;
    if *eobrun == 0 {
        while k <= se {
            let rs = ac.decode(r).ok_or(Bad)?;
            let mut run = i32::from(rs >> 4);
            let size = rs & 15;
            let mut value: i16 = 0;
            if size == 0 {
                if run < 15 {
                    *eobrun = 1u32 << run;
                    if run > 0 {
                        *eobrun += r.bits(run as u32);
                    }
                    break;
                }
                // ZRL: skip 16 zero-history coefficients.
            } else {
                // `size` must be 1 here; anything else is treated as 1.
                value = if r.bit() { p1 } else { -p1 };
            }
            while k <= se {
                let z = ZIGZAG[k];
                let c = blk.get_mut(z).ok_or(Bad)?;
                if *c != 0 {
                    refine(r, c, p1);
                } else {
                    if run == 0 {
                        if value != 0 {
                            *c = value;
                        }
                        k += 1;
                        break;
                    }
                    run -= 1;
                }
                k += 1;
            }
        }
    }
    if *eobrun > 0 {
        while k <= se {
            let z = ZIGZAG[k];
            let c = blk.get_mut(z).ok_or(Bad)?;
            if *c != 0 {
                refine(r, c, p1);
            }
            k += 1;
        }
        *eobrun -= 1;
    }
    Ok(())
}

/// Decodes every MCU of a scan, handling restart intervals. Returns the
/// warnings to report.
fn run_scan(r: &mut BitReader, st: &mut ScanState, total: usize, ri: usize) -> Vec<&'static str> {
    let mut warnings = Vec::new();
    let mut mcu = 0usize;
    let mut expected: u8 = 0;
    while mcu < total {
        let start = mcu;
        let end = if ri > 0 { (start + ri).min(total) } else { total };
        st.reset();
        let mut ok = true;
        while mcu < end {
            if st.mcu(r, mcu).is_err() {
                ok = false;
                warnings.push("some image data is corrupt");
                break;
            }
            if r.overrun() {
                ok = false;
                if r.at_eof() {
                    warnings.push("the image data is cut short");
                } else {
                    warnings.push("some image data is missing");
                }
                break;
            }
            mcu += 1;
        }
        if end >= total && ok {
            break;
        }
        if ri == 0 {
            break;
        }
        // Expect RSTn; find the next marker and see where it puts us.
        match r.next_marker() {
            Some(m @ 0xD0..=0xD7) => {
                let n = m - 0xD0;
                let lost = usize::from((n + 8 - expected) % 8);
                if lost != 0 {
                    warnings.push("some restart intervals are missing");
                }
                r.skip_marker();
                expected = (n + 1) % 8;
                mcu = start.saturating_add(ri.saturating_mul(1 + lost));
            }
            _ => {
                if ok {
                    warnings.push("the image data is cut short");
                }
                break;
            }
        }
    }
    warnings
}

/// The output colour transform for a frame.
fn transform(frame: &Frame, meta: &Metadata, over: Option<bool>) -> Transform {
    match frame.comps.len() {
        1 => Transform::Gray,
        3 => {
            let ycc = match (over, meta.adobe) {
                (Some(t), _) => t,
                (None, Some(a)) => a.transform != 0,
                (None, None) => {
                    let ids: Vec<u8> = frame.comps.iter().map(|c| c.id).collect();
                    meta.jfif.is_some() || ids != b"RGB"
                }
            };
            if ycc {
                Transform::YCbCr
            } else {
                Transform::Rgb
            }
        }
        _ => {
            let ycck = match (over, meta.adobe) {
                (Some(t), _) => t,
                (None, Some(a)) => a.transform == 2,
                (None, None) => false,
            };
            if ycck {
                Transform::Ycck
            } else {
                Transform::Cmyk
            }
        }
    }
}

fn output_space(t: Transform) -> ColorSpace {
    match t {
        Transform::Gray => ColorSpace::Gray,
        Transform::Rgb | Transform::YCbCr => ColorSpace::Rgb,
        Transform::Cmyk | Transform::Ycck => ColorSpace::Cmyk,
    }
}

/// Runs the IDCT over a progressive frame's coefficients.
fn finish_progressive(frame: &mut Frame) {
    let mut blk = [0i32; 64];
    for c in frame.comps.iter_mut() {
        c.plane = vec![128u8; c.bw * c.bh * 64];
        let q = c.quant.unwrap_or([1; 64]);
        let stride = c.bw * 8;
        for by in 0..c.bh {
            for bx in 0..c.bw {
                let at = (by * c.bw + bx) * 64;
                let Some(src) = c.coefs.get(at..at + 64) else {
                    continue;
                };
                for ((b, &s), &qv) in blk.iter_mut().zip(src.iter()).zip(q.iter()) {
                    *b = i32::from(s) * i32::from(qv);
                }
                if let Some(out) = c.plane.get_mut(by * 8 * stride + bx * 8..) {
                    idct_block(&blk, out, stride);
                }
            }
        }
        c.coefs = Vec::new();
    }
}

/// Reads the frame header and the metadata before the first scan.
pub fn read_header(data: &[u8]) -> Result<Header, Error> {
    header(data, false)
}

/// Like [`read_header`], but once the frame header has been read, a marker
/// segment that is cut short by the end of the data, or has an impossible
/// length, ends the metadata instead of failing. For callers that only need
/// the frame, such as a PDF writer that stores the JPEG as it is.
pub fn read_header_lenient(data: &[u8]) -> Result<Header, Error> {
    header(data, true)
}

fn header(data: &[u8], lenient: bool) -> Result<Header, Error> {
    let mut p = Parser::new(data, &DecodeOptions::default(), true)?;
    p.parse()?;
    // Keep reading segments up to the first scan for metadata after SOF.
    loop {
        match p.next_marker()? {
            Some(0xDA) | Some(0xD9) | None => break,
            Some(0xD0..=0xD8) | Some(0x01) => {}
            Some(m) => {
                let seg = match p.segment() {
                    Ok(seg) => seg,
                    Err(_) if lenient => break,
                    Err(e) => return Err(e),
                };
                match m {
                    0xE0..=0xEF => p.meta.app(m, seg),
                    0xFE => p.meta.meta.comments.push(seg.to_vec()),
                    _ => {}
                }
            }
        }
    }
    let frame = p.frame.take().ok_or(Error::Truncated("its frame header"))?;
    let meta = std::mem::take(&mut p.meta).finish();
    let t = transform(&frame, &meta, None);
    Ok(Header {
        width: frame.width as u32,
        height: frame.height as u32,
        components: frame.comps.len() as u8,
        precision: 8,
        coding: frame.coding,
        sampling: frame.comps.iter().map(|c| (c.h as u8, c.v as u8)).collect(),
        color: output_space(t),
        metadata: meta,
    })
}

/// Decodes a JPEG with the given options.
pub fn decode_with(data: &[u8], opts: &DecodeOptions) -> Result<Image, Error> {
    let mut p = Parser::new(data, opts, false)?;
    p.parse()?;
    let mut frame = p.frame.take().ok_or(Error::Truncated("its frame header"))?;
    let meta = std::mem::take(&mut p.meta).finish();
    if frame.coding == Coding::Progressive {
        finish_progressive(&mut frame);
    }
    let t = transform(&frame, &meta, opts.color_transform);
    let space = output_space(t);
    let pixels = color::convert(&frame.comps, frame.width, frame.height, frame.hmax, frame.vmax, t)?;
    Ok(Image {
        width: frame.width as u32,
        height: frame.height as u32,
        color: space,
        pixels,
        coding: frame.coding,
        metadata: meta,
        warnings: p.warnings,
    })
}

/// Decodes a JPEG with default options.
pub fn decode(data: &[u8]) -> Result<Image, Error> {
    decode_with(data, &DecodeOptions::default())
}
