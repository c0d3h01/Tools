//! CCITT fax coding: ITU-T T.4 (Group 3, 1-D modified Huffman and 2-D
//! modified READ) and T.6 (Group 4, MMR).
//!
//! [`decode`] takes the parameters of the PDF `CCITTFaxDecode` filter
//! (ISO 32000-1, table 11) and is also what the TIFF reader uses for
//! compression 2, 3 and 4. [`encode_g4`] writes T.6 data.
//!
//! ```
//! use tools_tiff::ccitt::{decode, encode_g4, Bilevel, CcittParams};
//!
//! // A 16x2 image: left half black on the first row.
//! let img = Bilevel::from_rows(16, 2, vec![0xFF, 0x00, 0x00, 0x00], true).unwrap();
//! let g4 = encode_g4(&img);
//! let params = CcittParams { k: -1, columns: 16, rows: 2, black_is_1: true, ..CcittParams::default() };
//! assert_eq!(decode(&g4, &params).unwrap().data, img.data);
//! ```

mod tables;

use tables::{tables, Mode, RunCode, RUN_BITS};

use crate::error::{corrupt, Error, Result};

/// Decoding parameters, named after the PDF `CCITTFaxDecode` parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CcittParams {
    /// Coding scheme: negative for pure 2-D (T.6), 0 for 1-D (T.4 modified
    /// Huffman), positive for mixed 1-D/2-D T.4 (a tag bit follows each EOL
    /// and says which coding the next row uses).
    pub k: i32,
    /// True if end-of-line codes are present (`EndOfLine`). Damaged rows can
    /// only be skipped when they are.
    pub end_of_line: bool,
    /// True if rows (K < 0 or no EOLs) or EOLs (K >= 0) are byte aligned
    /// (`EncodedByteAlign`).
    pub encoded_byte_align: bool,
    /// Image width in pixels (`Columns`, default 1728).
    pub columns: u32,
    /// Image height in pixels; 0 when unknown (`Rows`).
    pub rows: u32,
    /// True if the data ends with RTC or EOFB (`EndOfBlock`, default true).
    pub end_of_block: bool,
    /// True if black pixels become 1 bits (`BlackIs1`, default false).
    pub black_is_1: bool,
    /// Damaged rows to accept (replaced by the previous row) before giving
    /// up (`DamagedRowsBeforeError`).
    pub damaged_rows_before_error: u32,
    /// Not a PDF parameter: on an error that cannot be recovered from, return
    /// the rows decoded so far (the rest white) instead of an error. Viewers
    /// usually want this.
    pub lenient: bool,
    /// Not a PDF parameter: the largest output allowed, in bytes.
    pub max_output_bytes: usize,
}

impl Default for CcittParams {
    fn default() -> Self {
        CcittParams {
            k: 0,
            end_of_line: false,
            encoded_byte_align: false,
            columns: 1728,
            rows: 0,
            end_of_block: true,
            black_is_1: false,
            damaged_rows_before_error: 0,
            lenient: false,
            max_output_bytes: 1 << 28,
        }
    }
}

/// A 1-bit image: rows packed most significant bit first, each row padded
/// to a whole byte (padding bits are 0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bilevel {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Bytes per row, `(width + 7) / 8`.
    pub row_bytes: usize,
    /// The packed rows.
    pub data: Vec<u8>,
    /// True if a 1 bit is black, false if a 1 bit is white.
    pub black_is_1: bool,
}

impl Bilevel {
    /// Wraps packed rows; fails if `data` is shorter than the image needs.
    pub fn from_rows(width: u32, height: u32, data: Vec<u8>, black_is_1: bool) -> Result<Bilevel> {
        let row_bytes = (width as usize).div_ceil(8);
        let need = row_bytes
            .checked_mul(height as usize)
            .ok_or_else(|| Error::InvalidInput("the image is too large".into()))?;
        if data.len() < need {
            return Err(Error::InvalidInput(format!(
                "a {width}x{height} bilevel image needs {need} bytes, got {}",
                data.len()
            )));
        }
        let mut data = data;
        data.truncate(need);
        Ok(Bilevel {
            width,
            height,
            row_bytes,
            data,
            black_is_1,
        })
    }

    /// True if the pixel at (x, y) is black. Out-of-range pixels are white.
    pub fn is_black(&self, x: u32, y: u32) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let i = y as usize * self.row_bytes + x as usize / 8;
        let bit = self.data.get(i).map_or(0, |b| (b >> (7 - x % 8)) & 1);
        (bit == 1) == self.black_is_1
    }

    /// Expands to 8-bit gray: 0 for black, 255 for white.
    pub fn to_gray8(&self) -> Vec<u8> {
        let w = self.width as usize;
        let mut out = Vec::with_capacity(w * self.height as usize);
        let one = if self.black_is_1 { 0u8 } else { 255 };
        let zero = 255 - one;
        for row in self.data.chunks(self.row_bytes.max(1)).take(self.height as usize) {
            for x in 0..w {
                let bit = (row[x / 8] >> (7 - x % 8)) & 1;
                out.push(if bit == 1 { one } else { zero });
            }
        }
        out
    }
}

/// MSB-first bit reader; reads past the end yield zero bits.
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    end: usize,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Bits {
            data,
            pos: 0,
            end: data.len().saturating_mul(8),
        }
    }

    fn remaining(&self) -> usize {
        self.end.saturating_sub(self.pos)
    }

    /// The next `n` (at most 25) bits, zero-padded past the end.
    fn peek(&self, n: u32) -> u32 {
        let byte = self.pos / 8;
        let mut v = 0u32;
        for i in 0..4 {
            v = (v << 8) | u32::from(self.data.get(byte + i).copied().unwrap_or(0));
        }
        let shift = (self.pos % 8) as u32;
        (v << shift) >> (32 - n)
    }

    fn skip(&mut self, n: usize) {
        self.pos = self.pos.saturating_add(n).min(self.end);
    }

    fn align(&mut self) {
        self.pos = self.pos.div_ceil(8) * 8;
        self.pos = self.pos.min(self.end);
    }

    /// Counts zero bits from the current position up to the next 1 bit.
    /// `None` if the data ends first.
    fn zeros_before_one(&self) -> Option<usize> {
        let mut p = self.pos;
        let mut count = 0;
        while p < self.end {
            let byte = self.data.get(p / 8).copied().unwrap_or(0);
            let bits_left_in_byte = 8 - p % 8;
            let b = (byte << (p % 8)) as u32;
            if b == 0 {
                count += bits_left_in_byte;
                p += bits_left_in_byte;
                continue;
            }
            let lz = b.leading_zeros() as usize - 24;
            if p + lz >= self.end {
                return None;
            }
            return Some(count + lz);
        }
        None
    }
}

/// Why a row could not be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowError {
    /// The data ended inside the row.
    Eof,
    /// An invalid code, a run past the row's end, or a premature EOL.
    Damaged,
}

/// Builds a row's changing elements, merging zero-length runs.
struct Painter<'a> {
    changes: &'a mut Vec<u32>,
    painted: u32,
    black: bool,
    columns: u32,
}

impl Painter<'_> {
    /// Paints pixels from the current end up to `end` (exclusive).
    fn paint(&mut self, end: u32, black: bool) -> std::result::Result<(), RowError> {
        if end > self.columns {
            return Err(RowError::Damaged);
        }
        if end <= self.painted {
            return Ok(());
        }
        if black != self.black {
            self.changes.push(self.painted);
            self.black = black;
        }
        self.painted = end;
        Ok(())
    }
}

/// Reads one run (makeup codes plus a terminating code) of the given colour.
fn read_run(bits: &mut Bits<'_>, black: bool, columns: u32) -> std::result::Result<u32, RowError> {
    let t = tables();
    let table = if black { &t.black } else { &t.white };
    let mut total = 0u32;
    loop {
        if bits.remaining() == 0 {
            return Err(RowError::Eof);
        }
        let e = table[bits.peek(RUN_BITS) as usize];
        if usize::from(e.len) > bits.remaining() {
            return Err(RowError::Eof);
        }
        match e.code {
            RunCode::Term(r) => {
                bits.skip(usize::from(e.len));
                total += u32::from(r);
                return if total > columns { Err(RowError::Damaged) } else { Ok(total) };
            }
            RunCode::Makeup(r) => {
                bits.skip(usize::from(e.len));
                total += u32::from(r);
                if total > columns {
                    return Err(RowError::Damaged);
                }
            }
            RunCode::Eol | RunCode::Invalid => return Err(RowError::Damaged),
        }
    }
}

/// Decodes one 1-D (modified Huffman) row into `cur`.
fn decode_1d(bits: &mut Bits<'_>, cur: &mut Vec<u32>, columns: u32) -> std::result::Result<(), RowError> {
    cur.clear();
    let mut p = Painter {
        changes: cur,
        painted: 0,
        black: false,
        columns,
    };
    let mut black = false;
    while p.painted < columns {
        let run = read_run(bits, black, columns)?;
        let end = p.painted + run;
        p.paint(end, black)?;
        black = !black;
    }
    Ok(())
}

/// Finds b1 (and b2) on the reference line: the first changing element
/// right of `a0` whose colour is opposite to `black`. `ext` is the reference
/// line's changes followed by three `columns` sentinels; `bi` remembers the
/// previous b1 index.
fn find_b1(ext: &[u32], bi: &mut usize, a0: i64, black: bool, columns: u32) -> (u32, u32) {
    // Change i turns the line black when i is even.
    let want_even = !black;
    let mut j = bi.saturating_sub(1);
    while j < ext.len() {
        let v = ext[j];
        if j.is_multiple_of(2) == want_even && i64::from(v) > a0 {
            break;
        }
        j += 1;
    }
    *bi = j;
    let b1 = ext.get(j).copied().unwrap_or(columns);
    let b2 = ext.get(j + 1).copied().unwrap_or(columns);
    (b1, b2)
}

/// Decodes one 2-D row into `cur` using the reference line `ext`.
fn decode_2d(bits: &mut Bits<'_>, ext: &[u32], cur: &mut Vec<u32>, columns: u32) -> std::result::Result<(), RowError> {
    let t = tables();
    cur.clear();
    let mut p = Painter {
        changes: cur,
        painted: 0,
        black: false,
        columns,
    };
    let mut a0: i64 = -1;
    let mut black = false;
    let mut bi = 0usize;
    let cols = i64::from(columns);
    while a0 < cols {
        let (b1, b2) = find_b1(ext, &mut bi, a0, black, columns);
        if bits.remaining() == 0 {
            return Err(RowError::Eof);
        }
        let e = t.modes[bits.peek(7) as usize];
        if usize::from(e.len) > bits.remaining() {
            return Err(RowError::Eof);
        }
        match e.mode {
            Mode::Pass => {
                bits.skip(usize::from(e.len));
                p.paint(b2, black)?;
                a0 = i64::from(b2);
            }
            Mode::Horizontal => {
                bits.skip(usize::from(e.len));
                let start = a0.max(0) as u32;
                let r1 = read_run(bits, black, columns)?;
                let r2 = read_run(bits, !black, columns)?;
                let a1 = start.checked_add(r1).ok_or(RowError::Damaged)?;
                let a2 = a1.checked_add(r2).ok_or(RowError::Damaged)?;
                p.paint(a1, black)?;
                p.paint(a2, !black)?;
                a0 = i64::from(a2);
            }
            Mode::Vertical(d) => {
                bits.skip(usize::from(e.len));
                let a1 = i64::from(b1) + i64::from(d);
                if a1 < a0.max(0) || a1 > cols {
                    return Err(RowError::Damaged);
                }
                p.paint(a1 as u32, black)?;
                a0 = a1;
                black = !black;
            }
            Mode::Extension | Mode::Zeros => return Err(RowError::Damaged),
        }
    }
    Ok(())
}

/// Sets bits [s, e) of a packed row to 1.
fn set_span(row: &mut [u8], s: usize, e: usize) {
    if s >= e {
        return;
    }
    let (sb, eb) = (s / 8, (e - 1) / 8);
    let first_mask = 0xFFu8 >> (s % 8);
    let last_mask = 0xFFu8 << (7 - (e - 1) % 8);
    if sb == eb {
        if let Some(b) = row.get_mut(sb) {
            *b |= first_mask & last_mask;
        }
        return;
    }
    if let Some(b) = row.get_mut(sb) {
        *b |= first_mask;
    }
    for b in row.iter_mut().take(eb).skip(sb + 1) {
        *b = 0xFF;
    }
    if let Some(b) = row.get_mut(eb) {
        *b |= last_mask;
    }
}

/// Renders a row's changing elements as packed bits.
fn render(changes: &[u32], columns: u32, black_is_1: bool, out: &mut Vec<u8>) {
    let row_bytes = (columns as usize).div_ceil(8);
    let start = out.len();
    out.resize(start + row_bytes, 0);
    let row = &mut out[start..];
    // Spans of the colour written as 1 bits.
    let cols = columns as usize;
    if black_is_1 {
        for pair in changes.chunks(2) {
            let s = pair[0] as usize;
            let e = pair.get(1).map_or(cols, |&v| v as usize);
            set_span(row, s, e);
        }
    } else {
        let mut prev = 0usize;
        for pair in changes.chunks(2) {
            set_span(row, prev, pair[0] as usize);
            prev = pair.get(1).map_or(cols, |&v| v as usize);
        }
        set_span(row, prev, cols);
    }
}

/// Outcome of looking at the start of a row.
enum RowStart {
    /// Decode a row; `true` for 1-D coding.
    Row(bool),
    /// The data is finished (end of data, RTC or EOFB).
    End,
    /// Unexpected zero bits: the row is damaged.
    Damaged,
}

fn row_start(bits: &mut Bits<'_>, params: &CcittParams) -> RowStart {
    if params.encoded_byte_align && (params.k < 0 || !params.end_of_line) {
        bits.align();
    }
    let mut saw_eol = false;
    let mut tag: Option<bool> = None;
    loop {
        if bits.remaining() == 0 {
            return RowStart::End;
        }
        if bits.peek(8) != 0 {
            break;
        }
        match bits.zeros_before_one() {
            None => return RowStart::End,
            Some(z) if z >= 11 => {
                bits.skip(z + 1);
                if saw_eol {
                    // Two EOLs in a row: RTC (T.4) or EOFB (T.6).
                    return RowStart::End;
                }
                saw_eol = true;
                if params.k > 0 {
                    if bits.remaining() == 0 {
                        return RowStart::End;
                    }
                    tag = Some(bits.peek(1) == 1);
                    bits.skip(1);
                }
            }
            Some(_) => return RowStart::Damaged,
        }
    }
    let one_d = match params.k {
        k if k < 0 => false,
        0 => true,
        _ => match tag {
            Some(t) => t,
            None => {
                let t = bits.peek(1) == 1;
                bits.skip(1);
                t
            }
        },
    };
    RowStart::Row(one_d)
}

/// Moves to the next EOL (not consuming it). False if there is none.
fn seek_eol(bits: &mut Bits<'_>) -> bool {
    loop {
        match bits.zeros_before_one() {
            None => return false,
            Some(z) if z >= 11 => {
                bits.skip(z - 11);
                return true;
            }
            Some(z) => bits.skip(z + 1),
        }
    }
}

/// Decodes CCITT data into a [`Bilevel`] image.
///
/// With `rows` set, exactly that many rows come back (missing rows are
/// white); with `rows` 0 the image ends at RTC/EOFB or the end of the data.
pub fn decode(data: &[u8], params: &CcittParams) -> Result<Bilevel> {
    let columns = params.columns;
    if columns == 0 || columns > 1 << 24 {
        return Err(corrupt(format!("fax data has an invalid width of {columns} pixels")));
    }
    let row_bytes = (columns as usize).div_ceil(8);
    let max_rows = params.max_output_bytes / row_bytes;
    if params.rows as usize > max_rows {
        return Err(Error::LimitExceeded("fax image size"));
    }
    let mut bits = Bits::new(data);
    let mut out: Vec<u8> = Vec::with_capacity(row_bytes * (params.rows as usize).min(4096));
    let mut reference: Vec<u32> = Vec::new();
    let mut ext: Vec<u32> = Vec::new();
    let mut cur: Vec<u32> = Vec::new();
    let mut rows = 0usize;
    let mut damaged = 0u32;
    let known = params.rows > 0;
    let can_resync = params.end_of_line && params.k >= 0;
    loop {
        if known && rows >= params.rows as usize {
            break;
        }
        if rows >= max_rows {
            return Err(Error::LimitExceeded("fax image size"));
        }
        let result = match row_start(&mut bits, params) {
            RowStart::End => break,
            RowStart::Damaged => Err(RowError::Damaged),
            RowStart::Row(true) => decode_1d(&mut bits, &mut cur, columns),
            RowStart::Row(false) => {
                ext.clear();
                ext.extend_from_slice(&reference);
                ext.extend_from_slice(&[columns; 3]);
                decode_2d(&mut bits, &ext, &mut cur, columns)
            }
        };
        match result {
            Ok(()) => {
                render(&cur, columns, params.black_is_1, &mut out);
                std::mem::swap(&mut reference, &mut cur);
                rows += 1;
            }
            Err(RowError::Eof) => {
                // Keep the part of the row that was decoded when the height
                // is known; otherwise it is most likely padding.
                if known {
                    render(&cur, columns, params.black_is_1, &mut out);
                    rows += 1;
                }
                break;
            }
            Err(RowError::Damaged) => {
                damaged += 1;
                if damaged > params.damaged_rows_before_error || !can_resync {
                    if params.lenient {
                        break;
                    }
                    return Err(corrupt(format!("the fax data is damaged at row {}", rows + 1)));
                }
                // Repeat the previous row and continue at the next EOL.
                render(&reference, columns, params.black_is_1, &mut out);
                rows += 1;
                if !seek_eol(&mut bits) {
                    break;
                }
            }
        }
    }
    if known {
        let want = params.rows as usize;
        rows = rows.min(want);
        out.truncate(rows * row_bytes);
        while rows < want {
            render(&[], columns, params.black_is_1, &mut out);
            rows += 1;
        }
    }
    Ok(Bilevel {
        width: columns,
        height: rows as u32,
        row_bytes,
        data: out,
        black_is_1: params.black_is_1,
    })
}

/// MSB-first bit writer.
struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    nbits: u32,
}

impl BitWriter {
    fn put(&mut self, code: u32, len: u8) {
        self.acc = (self.acc << len) | u64::from(code);
        self.nbits += u32::from(len);
        while self.nbits >= 8 {
            self.nbits -= 8;
            self.out.push((self.acc >> self.nbits) as u8);
        }
        self.acc &= (1u64 << self.nbits) - 1;
    }

    fn put_run(&mut self, black: bool, mut run: usize) {
        while run > 2560 {
            let (c, l) = tables::makeup_code(black, 2560);
            self.put(c, l);
            run -= 2560;
        }
        if run >= 64 {
            let (c, l) = tables::makeup_code(black, run / 64 * 64);
            self.put(c, l);
            run %= 64;
        }
        let (c, l) = tables::term_code(black, run);
        self.put(c, l);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            self.out.push((self.acc << (8 - self.nbits)) as u8);
        }
        self.out
    }
}

/// Changing elements of a packed row (positions where the colour differs
/// from the pixel before; the pixel before the row is white).
fn row_changes(row: &[u8], width: usize, black_is_1: bool, out: &mut Vec<u32>) {
    out.clear();
    let mut prev_black = false;
    let mut x = 0;
    while x < width {
        let byte = row.get(x / 8).copied().unwrap_or(0);
        let byte = if black_is_1 { byte } else { !byte };
        // Fast path: whole byte of the current colour.
        if x % 8 == 0 && x + 8 <= width && byte == if prev_black { 0xFF } else { 0x00 } {
            x += 8;
            continue;
        }
        let black = (byte >> (7 - x % 8)) & 1 == 1;
        if black != prev_black {
            out.push(x as u32);
            prev_black = black;
        }
        x += 1;
    }
}

/// Encodes a bilevel image as T.6 (Group 4) data ending with EOFB.
pub fn encode_g4(img: &Bilevel) -> Vec<u8> {
    let width = img.width as usize;
    let columns = img.width;
    let mut w = BitWriter {
        out: Vec::new(),
        acc: 0,
        nbits: 0,
    };
    let mut ext: Vec<u32> = vec![columns; 3];
    let mut cur: Vec<u32> = Vec::new();
    let rb = img.row_bytes.max(1);
    for y in 0..img.height as usize {
        let row = img.data.get(y * rb..(y + 1) * rb).unwrap_or(&[]);
        row_changes(row, width, img.black_is_1, &mut cur);
        let mut a0: i64 = -1;
        let mut black = false;
        let mut ai = 0usize; // index in `cur` of a1
        let mut bi = 0usize;
        let cols = i64::from(columns);
        while a0 < cols {
            let a1 = cur.get(ai).copied().unwrap_or(columns);
            let (b1, b2) = find_b1(&ext, &mut bi, a0, black, columns);
            if b2 < a1 {
                w.put(0b0001, 4);
                a0 = i64::from(b2);
            } else {
                let d = i64::from(a1) - i64::from(b1);
                if (-3..=3).contains(&d) {
                    let (c, l) = match d {
                        0 => (0b1, 1),
                        1 => (0b011, 3),
                        2 => (0b000011, 6),
                        3 => (0b0000011, 7),
                        -1 => (0b010, 3),
                        -2 => (0b000010, 6),
                        _ => (0b0000010, 7),
                    };
                    w.put(c, l);
                    a0 = i64::from(a1);
                    black = !black;
                    ai += 1;
                } else {
                    let a2 = cur.get(ai + 1).copied().unwrap_or(columns);
                    let start = a0.max(0) as usize;
                    w.put(0b001, 3);
                    w.put_run(black, a1 as usize - start);
                    w.put_run(!black, (a2 - a1) as usize);
                    a0 = i64::from(a2);
                    ai += 2;
                }
            }
        }
        ext.clear();
        ext.extend_from_slice(&cur);
        ext.extend_from_slice(&[columns; 3]);
    }
    // EOFB.
    w.put(1, 12);
    w.put(1, 12);
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    /// A random image made of horizontal runs, like a scan.
    fn random_image(s: &mut u64, width: u32, height: u32) -> Bilevel {
        let rb = (width as usize).div_ceil(8);
        let mut data = vec![0u8; rb * height as usize];
        let mut prev: Vec<bool> = vec![false; width as usize];
        for y in 0..height as usize {
            let mut x = 0usize;
            let mut row = vec![false; width as usize];
            while x < width as usize {
                let len = 1 + (rng(s) % 40) as usize;
                let black = rng(s).is_multiple_of(3);
                for px in row.iter_mut().skip(x).take(len) {
                    *px = black;
                }
                x += len;
            }
            // Mostly copy the previous row so 2-D modes get used.
            if rng(s).is_multiple_of(2) {
                for (i, px) in row.iter_mut().enumerate() {
                    let shift = (rng(s) % 3) as usize;
                    *px = prev.get(i + shift).copied().unwrap_or(*px);
                }
            }
            for (x, &b) in row.iter().enumerate() {
                if b {
                    data[y * rb + x / 8] |= 0x80 >> (x % 8);
                }
            }
            prev = row;
        }
        Bilevel {
            width,
            height,
            row_bytes: rb,
            data,
            black_is_1: true,
        }
    }

    #[test]
    fn g4_round_trip_random() {
        let mut s = 0x1234_5678u64;
        for &(w, h) in &[(1u32, 1u32), (7, 3), (8, 8), (13, 20), (64, 5), (100, 50), (1728, 30), (3000, 4)] {
            let img = random_image(&mut s, w, h);
            let enc = encode_g4(&img);
            let params = CcittParams {
                k: -1,
                columns: w,
                rows: h,
                black_is_1: true,
                ..CcittParams::default()
            };
            let dec = decode(&enc, &params).unwrap();
            assert_eq!(dec.data, img.data, "{w}x{h}");
            // Without a row count the EOFB ends the image.
            let params = CcittParams { rows: 0, ..params };
            let dec = decode(&enc, &params).unwrap();
            assert_eq!(dec.height, h);
            assert_eq!(dec.data, img.data);
        }
    }

    #[test]
    fn long_runs_use_extended_makeup() {
        let w = 6000u32;
        let rb = 750;
        let mut data = vec![0u8; rb * 3];
        // Row 1 all black, row 2 black from 2600.
        for b in &mut data[rb..2 * rb] {
            *b = 0xFF;
        }
        for x in 2600..6000usize {
            data[2 * rb + x / 8] |= 0x80 >> (x % 8);
        }
        let img = Bilevel {
            width: w,
            height: 3,
            row_bytes: rb,
            data,
            black_is_1: true,
        };
        let enc = encode_g4(&img);
        let params = CcittParams {
            k: -1,
            columns: w,
            rows: 3,
            black_is_1: true,
            ..CcittParams::default()
        };
        assert_eq!(decode(&enc, &params).unwrap().data, img.data);
    }

    /// Writes a row in 1-D modified Huffman.
    fn mh_row(w: &mut BitWriter, row: &[bool]) {
        let mut x = 0;
        let mut black = false;
        while x < row.len() || (x == 0 && row.is_empty()) {
            let mut n = 0;
            while x + n < row.len() && row[x + n] == black {
                n += 1;
            }
            w.put_run(black, n);
            x += n;
            black = !black;
            if row.is_empty() {
                break;
            }
        }
    }

    #[test]
    fn modified_huffman_with_eols_and_rtc() {
        let rows: Vec<Vec<bool>> = vec![
            (0..20).map(|i| (5..9).contains(&i)).collect(),
            (0..20).map(|i| i < 3).collect(),
            vec![false; 20],
            vec![true; 20],
        ];
        let mut w = BitWriter {
            out: Vec::new(),
            acc: 0,
            nbits: 0,
        };
        for r in &rows {
            w.put(1, 12);
            mh_row(&mut w, r);
        }
        for _ in 0..6 {
            w.put(1, 12);
        }
        let enc = w.finish();
        let params = CcittParams {
            k: 0,
            columns: 20,
            end_of_line: true,
            black_is_1: true,
            ..CcittParams::default()
        };
        let dec = decode(&enc, &params).unwrap();
        assert_eq!(dec.height, 4);
        for (y, r) in rows.iter().enumerate() {
            for (x, &b) in r.iter().enumerate() {
                assert_eq!(dec.is_black(x as u32, y as u32), b, "({x},{y})");
            }
        }
    }

    #[test]
    fn mixed_mode_without_eols_reads_a_tag_bit_per_row() {
        let rows: Vec<Vec<bool>> = vec![(0..12).map(|i| i % 4 == 0).collect(), (0..12).map(|i| i > 6).collect()];
        let mut w = BitWriter {
            out: Vec::new(),
            acc: 0,
            nbits: 0,
        };
        for r in &rows {
            w.put(1, 1); // tag: 1-D
            mh_row(&mut w, r);
        }
        let enc = w.finish();
        let params = CcittParams {
            k: 2,
            columns: 12,
            rows: 2,
            black_is_1: true,
            ..CcittParams::default()
        };
        let dec = decode(&enc, &params).unwrap();
        for (y, r) in rows.iter().enumerate() {
            for (x, &b) in r.iter().enumerate() {
                assert_eq!(dec.is_black(x as u32, y as u32), b);
            }
        }
    }

    #[test]
    fn byte_aligned_rows() {
        // Modified Huffman, each row starting on a byte boundary, no EOLs.
        let rows: Vec<Vec<bool>> = vec![(0..10).map(|i| i < 2).collect(), (0..10).map(|i| i >= 5).collect()];
        let mut w = BitWriter {
            out: Vec::new(),
            acc: 0,
            nbits: 0,
        };
        for r in &rows {
            mh_row(&mut w, r);
            if w.nbits > 0 {
                let pad = 8 - w.nbits as u8;
                w.put(0, pad);
            }
        }
        let enc = w.finish();
        let params = CcittParams {
            k: 0,
            columns: 10,
            encoded_byte_align: true,
            black_is_1: true,
            ..CcittParams::default()
        };
        let dec = decode(&enc, &params).unwrap();
        assert_eq!(dec.height, 2);
        assert_eq!(dec.data, vec![0b1100_0000, 0, 0b0000_0111, 0b1100_0000]);
    }

    #[test]
    fn damaged_row_is_replaced_and_counted() {
        let mut w = BitWriter {
            out: Vec::new(),
            acc: 0,
            nbits: 0,
        };
        let good: Vec<bool> = (0..16).map(|i| i >= 8).collect();
        w.put(1, 12);
        mh_row(&mut w, &good);
        w.put(1, 12);
        // A white run of 7, then eight zeros and a one: not a valid code.
        w.put(0b1111, 4);
        w.put(0b00_0000_0011, 10);
        w.put(1, 12);
        mh_row(&mut w, &good);
        let enc = w.finish();
        let base = CcittParams {
            k: 0,
            columns: 16,
            rows: 3,
            end_of_line: true,
            black_is_1: true,
            ..CcittParams::default()
        };
        assert!(decode(&enc, &base).is_err());
        let p = CcittParams {
            damaged_rows_before_error: 1,
            ..base
        };
        let dec = decode(&enc, &p).unwrap();
        assert_eq!(dec.data, vec![0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF]);
        let p = CcittParams { lenient: true, ..base };
        let dec = decode(&enc, &p).unwrap();
        assert_eq!(dec.data, vec![0x00, 0xFF, 0x00, 0x00, 0x00, 0x00]);
    }

    #[test]
    fn black_is_0_output_and_gray() {
        let img = Bilevel {
            width: 10,
            height: 1,
            row_bytes: 2,
            data: vec![0b1100_0000, 0b0100_0000],
            black_is_1: true,
        };
        let enc = encode_g4(&img);
        let p = CcittParams {
            k: -1,
            columns: 10,
            rows: 1,
            ..CcittParams::default()
        };
        let dec = decode(&enc, &p).unwrap();
        assert_eq!(dec.data, vec![0b0011_1111, 0b1000_0000]);
        assert_eq!(dec.to_gray8(), vec![0, 0, 255, 255, 255, 255, 255, 255, 255, 0]);
        assert_eq!(img.to_gray8(), dec.to_gray8());
    }

    #[test]
    fn hostile_input_never_hangs() {
        let mut s = 99u64;
        for i in 0..400 {
            let len = (rng(&mut s) % 200) as usize;
            let v: Vec<u8> = (0..len).map(|_| rng(&mut s) as u8).collect();
            for k in [-1, 0, 1] {
                let p = CcittParams {
                    k,
                    columns: 1 + (i % 300) as u32,
                    rows: if i % 2 == 0 { 0 } else { 50 },
                    end_of_line: i % 3 == 0,
                    encoded_byte_align: i % 5 == 0,
                    damaged_rows_before_error: 1000,
                    lenient: i % 7 == 0,
                    ..CcittParams::default()
                };
                let _ = decode(&v, &p);
            }
        }
        // All-zero and all-one data.
        for v in [vec![0u8; 10_000], vec![0xFFu8; 10_000]] {
            for k in [-1, 0, 1] {
                let p = CcittParams {
                    k,
                    columns: 100,
                    ..CcittParams::default()
                };
                let _ = decode(&v, &p);
            }
        }
        // V0 codes forever with unknown rows produce many white rows but stop
        // at the output limit.
        let p = CcittParams {
            k: -1,
            columns: 8,
            max_output_bytes: 1000,
            ..CcittParams::default()
        };
        assert!(decode(&vec![0xFFu8; 10_000], &p).is_err());
    }
}
