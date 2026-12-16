//! TIFF reading and writing, and CCITT fax coding, written from scratch.
//!
//! The reader handles classic TIFF and BigTIFF in either byte order, multipage
//! files, strips and tiles, chunky and planar data, 1- to 64-bit samples
//! (integer and floating point), and the compressions none, CCITT RLE,
//! Group 3, Group 4, LZW, Deflate, PackBits, JPEG and the common forms of
//! old-style JPEG (through `tools-jpeg`). Pages come back as
//! [`RawImage`] (decoded samples) or [`RgbaImage`] (8-bit RGBA).
//!
//! The writer produces single or multipage files from RGBA, RGB, gray or
//! bilevel pixels. The [`ccitt`] module is public so a PDF reader can use it
//! for the `CCITTFaxDecode` filter; [`lzw`] and [`packbits`] serve
//! `LZWDecode` and `RunLengthDecode`, and [`predictor`] the TIFF predictor.
//!
//! ```
//! use tools_tiff::{write_tiff, Decoder, PageToWrite, PixelData, WriteCompression, WriteOptions};
//!
//! let gray = [0u8, 64, 128, 255];
//! let page = PageToWrite { width: 2, height: 2, pixels: PixelData::Gray8(&gray), resolution: None };
//! let opts = WriteOptions { compression: WriteCompression::PackBits, ..WriteOptions::default() };
//! let file = write_tiff(&[page], &opts).unwrap();
//!
//! let decoder = Decoder::new(&file).unwrap();
//! assert_eq!(decoder.page_count(), 1);
//! let rgba = decoder.decode_rgba8(0).unwrap();
//! assert_eq!(&rgba.data[4..8], &[64, 64, 64, 255]);
//! ```

pub mod ccitt;
mod color;
mod decode;
mod error;
mod ifd;
mod jpeg;
pub mod lzw;
pub mod packbits;
mod page;
pub mod predictor;
pub mod tags;
mod write;

pub use color::{cmyk_to_rgb, RgbaImage};
pub use decode::RawImage;
pub use error::{Error, Result};
pub use ifd::{ByteOrder, Entry, FieldType, Header, Ifd, Value};
pub use page::{Compression, ExtraSample, Layout, PageInfo, Photometric, Resolution, ResolutionUnit, SampleFormat};
pub use write::{write_tiff, PageToWrite, PixelData, WriteCompression, WriteOptions};

use ifd::Reader;

/// Limits that keep a hostile file from using too much memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most pages (IFDs) read from a file.
    pub max_pages: usize,
    /// Most directory entries over all pages.
    pub max_directory_entries: usize,
    /// Most pixels in one page (or one tile).
    pub max_pixels: u64,
    /// Largest decoded buffer, in bytes.
    pub max_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_pages: 10_000,
            max_directory_entries: 1_000_000,
            max_pixels: 1 << 28,
            max_bytes: 1 << 30,
        }
    }
}

/// True if the bytes start with a TIFF or BigTIFF header.
pub fn is_tiff(data: &[u8]) -> bool {
    ifd::parse_header(data).is_ok()
}

/// A parsed TIFF file. Parsing reads the header and the IFD chain; pages
/// are decoded on request.
#[derive(Debug, Clone)]
pub struct Decoder<'a> {
    data: &'a [u8],
    header: Header,
    ifds: Vec<Ifd>,
    limits: Limits,
}

impl<'a> Decoder<'a> {
    /// Parses the header and IFD chain with the default [`Limits`].
    pub fn new(data: &'a [u8]) -> Result<Self> {
        Self::with_limits(data, Limits::default())
    }

    /// Parses the header and IFD chain with the given limits.
    pub fn with_limits(data: &'a [u8], limits: Limits) -> Result<Self> {
        let header = ifd::parse_header(data)?;
        let ifds = ifd::parse_chain(data, &header, &limits)?;
        Ok(Decoder {
            data,
            header,
            ifds,
            limits,
        })
    }

    fn reader(&self) -> Reader<'a> {
        Reader {
            data: self.data,
            order: self.header.byte_order,
        }
    }

    /// The file header.
    pub fn header(&self) -> Header {
        self.header
    }

    /// Number of pages (IFDs in the main chain), thumbnails included.
    pub fn page_count(&self) -> usize {
        self.ifds.len()
    }

    /// The raw directory of a page.
    pub fn ifd(&self, page: usize) -> Option<&Ifd> {
        self.ifds.get(page)
    }

    /// Reads an entry's values.
    pub fn value(&self, entry: &Entry) -> Result<Value> {
        ifd::read_value(&self.reader(), entry)
    }

    /// Reads and checks a page's description.
    pub fn page_info(&self, page: usize) -> Result<PageInfo> {
        let ifd = self.ifds.get(page).ok_or(Error::PageOutOfRange)?;
        page::page_info(&self.reader(), ifd, &self.limits)
    }

    /// The stored (still compressed) bytes of strip or tile `index` of a
    /// page, cut at the end of the file. Useful to copy Group 4 data into a
    /// PDF without decoding it.
    pub fn raw_chunk(&self, info: &PageInfo, index: usize) -> Result<&'a [u8]> {
        let &(off, count) = info.chunks.get(index).ok_or(Error::PageOutOfRange)?;
        let len = self.data.len() as u64;
        if off > len {
            return Err(Error::Truncated("image data"));
        }
        let end = off.saturating_add(count).min(len);
        Ok(&self.data[off as usize..end as usize])
    }

    /// Decodes a page's samples.
    pub fn decode_raw(&self, page: usize) -> Result<RawImage> {
        let info = self.page_info(page)?;
        decode::decode_page(self.data, self.header.byte_order == ByteOrder::Little, &info, &self.limits)
    }

    /// Decodes a page to 8-bit RGBA (stored orientation; see
    /// [`RgbaImage::oriented`]).
    pub fn decode_rgba8(&self, page: usize) -> Result<RgbaImage> {
        self.decode_raw(page)?.to_rgba8()
    }
}

/// Decodes every page that is not marked as a reduced-resolution copy to
/// 8-bit RGBA.
pub fn decode_rgba8_pages(data: &[u8]) -> Result<Vec<RgbaImage>> {
    let d = Decoder::new(data)?;
    let mut pages = Vec::new();
    for i in 0..d.page_count() {
        let info = d.page_info(i)?;
        if info.subfile_type & 1 != 0 && d.page_count() > 1 {
            continue;
        }
        pages.push(d.decode_rgba8(i)?);
    }
    Ok(pages)
}
