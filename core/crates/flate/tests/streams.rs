//! Hand-built DEFLATE streams: each block type, edge cases from RFC 1951, and
//! invalid streams that must be rejected.

use tools_flate::*;

/// LSB-first bit writer for building streams by hand.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    n: usize,
}

impl Bits {
    /// Plain value, LSB first (header fields, extra bits).
    fn val(&mut self, v: u32, bits: u32) -> &mut Self {
        for i in 0..bits {
            self.bit((v >> i) & 1);
        }
        self
    }
    /// Huffman code, MSB first.
    fn code(&mut self, c: u32, len: u32) -> &mut Self {
        for i in (0..len).rev() {
            self.bit((c >> i) & 1);
        }
        self
    }
    fn bit(&mut self, b: u32) {
        if self.n.is_multiple_of(8) {
            self.out.push(0);
        }
        let last = self.out.len() - 1;
        self.out[last] |= (b as u8) << (self.n % 8);
        self.n += 1;
    }
    fn bytes(&self) -> Vec<u8> {
        self.out.clone()
    }
}

/// Fixed-code literal/length code for a symbol.
fn fixed_lit(b: &mut Bits, sym: u32) {
    match sym {
        0..=143 => b.code(0x30 + sym, 8),
        144..=255 => b.code(0x190 + sym - 144, 9),
        256..=279 => b.code(sym - 256, 7),
        _ => b.code(0xC0 + sym - 280, 8),
    };
}

/// Canonical codes from lengths (MSB-first values).
fn canonical(lens: &[u8]) -> Vec<u32> {
    let mut count = [0u32; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut next = [0u32; 16];
    let mut code = 0;
    for len in 1..16 {
        code = (code + count[len - 1]) << 1;
        next[len] = code;
    }
    lens.iter()
        .map(|&l| {
            let c = next[l as usize];
            next[l as usize] += 1;
            c
        })
        .collect()
}

const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// Writes a dynamic block header (lengths sent one by one, no repeat codes
/// except 18 for zero runs) and returns the lit/len and distance codes.
fn dynamic_header(b: &mut Bits, last: bool, lit: &[u8], dist: &[u8]) -> (Vec<u32>, Vec<u32>) {
    b.val(last as u32, 1).val(2, 2);
    b.val(lit.len() as u32 - 257, 5).val(dist.len() as u32 - 1, 5).val(19 - 4, 4);
    // Code-length code: 0..=15 and 18 get length 4 or 5 (complete: 15*1/16 + 2/32).
    let mut cl = [0u8; 19];
    for (i, l) in cl.iter_mut().enumerate() {
        *l = match i {
            0..=14 => 4,
            15 | 18 => 5,
            _ => 0,
        };
    }
    for &i in &ORDER {
        b.val(cl[i] as u32, 3);
    }
    let cc = canonical(&cl);
    let all: Vec<u8> = lit.iter().chain(dist).copied().collect();
    let mut i = 0;
    while i < all.len() {
        let run = all[i..].iter().take_while(|&&x| x == 0).count();
        if run >= 11 {
            let r = run.min(138);
            b.code(cc[18], cl[18] as u32).val((r - 11) as u32, 7);
            i += r;
        } else {
            let l = all[i] as usize;
            b.code(cc[l], cl[l] as u32);
            i += 1;
        }
    }
    (canonical(lit), canonical(dist))
}

#[test]
fn empty_fixed_block() {
    assert_eq!(inflate(&[0x03, 0x00]).unwrap(), b"");
}

#[test]
fn empty_stored_block() {
    assert_eq!(inflate(&[0x01, 0x00, 0x00, 0xFF, 0xFF]).unwrap(), b"");
}

#[test]
fn stored_block() {
    let s = [0x01, 0x05, 0x00, 0xFA, 0xFF, b'h', b'e', b'l', b'l', b'o'];
    assert_eq!(inflate(&s).unwrap(), b"hello");
    // NLEN mismatch.
    let mut bad = s;
    bad[3] = 0xFB;
    assert!(matches!(inflate(&bad), Err(Error::Corrupt(_))));
    // Short.
    assert_eq!(inflate(&s[..8]), Err(Error::UnexpectedEof));
}

#[test]
fn one_byte_fixed() {
    // "a" as compressed by common encoders.
    assert_eq!(inflate(&[0x4B, 0x04, 0x00]).unwrap(), b"a");
    let mut b = Bits::default();
    b.val(1, 1).val(1, 2);
    fixed_lit(&mut b, b'z' as u32);
    fixed_lit(&mut b, 256);
    assert_eq!(inflate(&b.bytes()).unwrap(), b"z");
}

#[test]
fn fixed_block_with_overlapping_match() {
    // "ab" then length 10 distance 2 -> "abababababab".
    let mut b = Bits::default();
    b.val(1, 1).val(1, 2);
    fixed_lit(&mut b, b'a' as u32);
    fixed_lit(&mut b, b'b' as u32);
    fixed_lit(&mut b, 264); // length 10
    b.code(1, 5); // distance code 1 = distance 2
    fixed_lit(&mut b, 256);
    assert_eq!(inflate(&b.bytes()).unwrap(), b"abababababab");
}

#[test]
fn multiple_blocks_stored_then_fixed() {
    let mut b = Bits::default();
    b.val(0, 1).val(0, 2);
    // Stored block: pad to byte, then LEN/NLEN.
    while b.n % 8 != 0 {
        b.bit(0);
    }
    b.val(3, 16).val(!3u32 & 0xFFFF, 16);
    for &c in b"xyz" {
        b.val(c as u32, 8);
    }
    b.val(1, 1).val(1, 2);
    fixed_lit(&mut b, 257); // length 3
    b.code(2, 5); // distance 3
    fixed_lit(&mut b, 256);
    assert_eq!(inflate(&b.bytes()).unwrap(), b"xyzxyz");
}

#[test]
fn dynamic_block_single_distance_code() {
    // lit/len: 'a' = 2 bits, 256 = 2 bits, 257 (length 3) = 1 bit.
    let mut lit = vec![0u8; 258];
    lit[b'a' as usize] = 2;
    lit[256] = 2;
    lit[257] = 1;
    // Distance: only code 0 (distance 1), one bit: the RFC's incomplete case.
    let dist = vec![1u8];
    let mut b = Bits::default();
    let (lc, dc) = dynamic_header(&mut b, true, &lit, &dist);
    b.code(lc[b'a' as usize], 2);
    b.code(lc[257], 1);
    b.code(dc[0], 1);
    b.code(lc[257], 1);
    b.code(dc[0], 1);
    b.code(lc[256], 2);
    assert_eq!(inflate(&b.bytes()).unwrap(), b"aaaaaaa");
}

#[test]
fn dynamic_block_no_distance_codes() {
    let mut lit = vec![0u8; 257];
    lit[b'q' as usize] = 1;
    lit[256] = 1;
    let dist = vec![0u8];
    let mut b = Bits::default();
    let (lc, _) = dynamic_header(&mut b, true, &lit, &dist);
    for _ in 0..5 {
        b.code(lc[b'q' as usize], 1);
    }
    b.code(lc[256], 1);
    assert_eq!(inflate(&b.bytes()).unwrap(), b"qqqqq");
}

#[test]
fn dynamic_rejects_bad_trees() {
    // Over-subscribed literal code.
    let mut lit = vec![0u8; 257];
    lit[0] = 1;
    lit[1] = 1;
    lit[256] = 1;
    let mut b = Bits::default();
    dynamic_header(&mut b, true, &lit, &[1]);
    b.val(0, 16);
    assert!(matches!(inflate(&b.bytes()), Err(Error::Corrupt(_))));

    // Incomplete literal code with more than one code.
    let mut lit = vec![0u8; 257];
    lit[0] = 2;
    lit[256] = 2;
    let mut b = Bits::default();
    dynamic_header(&mut b, true, &lit, &[1]);
    b.val(0, 16);
    assert!(matches!(inflate(&b.bytes()), Err(Error::Corrupt(_))));

    // Missing end-of-block code.
    let mut lit = vec![0u8; 257];
    lit[0] = 1;
    lit[1] = 1;
    let mut b = Bits::default();
    dynamic_header(&mut b, true, &lit, &[1]);
    b.val(0, 16);
    assert!(matches!(inflate(&b.bytes()), Err(Error::Corrupt(_))));
}

#[test]
fn dynamic_rejects_too_many_codes() {
    // HLIT field 30 means 287 codes.
    let mut b = Bits::default();
    b.val(1, 1).val(2, 2).val(30, 5).val(0, 5).val(0, 4).val(0, 32);
    assert!(matches!(inflate(&b.bytes()), Err(Error::Corrupt(_))));
    // HDIST field 30 means 31 codes.
    let mut b = Bits::default();
    b.val(1, 1).val(2, 2).val(0, 5).val(30, 5).val(0, 4).val(0, 32);
    assert!(matches!(inflate(&b.bytes()), Err(Error::Corrupt(_))));
}

#[test]
fn repeat_without_previous_rejected() {
    let mut b = Bits::default();
    b.val(1, 1).val(2, 2).val(0, 5).val(0, 5).val(0, 4);
    // Code-length code: 16 and 18 get 1 bit each; first four in ORDER are 16,17,18,0.
    b.val(1, 3).val(0, 3).val(1, 3).val(0, 3);
    // Symbol 16 (code 0) first.
    b.code(0, 1).val(0, 2).val(0, 16);
    assert!(matches!(inflate(&b.bytes()), Err(Error::Corrupt(_))));
}

#[test]
fn invalid_fixed_symbols() {
    // Literal/length 286.
    let mut b = Bits::default();
    b.val(1, 1).val(1, 2);
    fixed_lit(&mut b, 286);
    b.val(0, 16);
    assert!(matches!(inflate(&b.bytes()), Err(Error::Corrupt(_))));
    // Distance code 30.
    let mut b = Bits::default();
    b.val(1, 1).val(1, 2);
    fixed_lit(&mut b, b'a' as u32);
    fixed_lit(&mut b, 257);
    b.code(30, 5);
    b.val(0, 16);
    assert!(matches!(inflate(&b.bytes()), Err(Error::Corrupt(_))));
}

#[test]
fn reserved_block_type() {
    assert!(matches!(inflate(&[0x07, 0x00]), Err(Error::Corrupt(_))));
}

#[test]
fn distance_too_far() {
    let mut b = Bits::default();
    b.val(1, 1).val(1, 2);
    fixed_lit(&mut b, b'a' as u32);
    fixed_lit(&mut b, 257);
    b.code(1, 5); // distance 2 with one byte of output
    fixed_lit(&mut b, 256);
    assert!(matches!(inflate(&b.bytes()), Err(Error::Corrupt(_))));
}

#[test]
fn distance_32768() {
    // 32768 stored bytes, then a fixed block copying 258 bytes from 32768 back.
    let data: Vec<u8> = (0..32768u32).map(|i| (i * 7 + i / 300) as u8).collect();
    let mut b = Bits::default();
    b.val(0, 1).val(0, 2);
    while b.n % 8 != 0 {
        b.bit(0);
    }
    b.val(32768, 16).val(!32768u32 & 0xFFFF, 16);
    for &c in &data {
        b.val(c as u32, 8);
    }
    b.val(1, 1).val(1, 2);
    fixed_lit(&mut b, 285); // length 258
    b.code(29, 5).val(32768 - 24577, 13);
    fixed_lit(&mut b, 256);
    let out = inflate(&b.bytes()).unwrap();
    assert_eq!(out.len(), 32768 + 258);
    assert_eq!(&out[32768..], &data[..258]);
}

#[test]
fn length_284_with_31_extra_is_258() {
    // Accepted by common decoders; RFC 1951 lists 284 as 227..=257 but the
    // extra bits can express 258.
    let mut b = Bits::default();
    b.val(1, 1).val(1, 2);
    fixed_lit(&mut b, b'x' as u32);
    fixed_lit(&mut b, 284);
    b.val(31, 5);
    b.code(0, 5);
    fixed_lit(&mut b, 256);
    assert_eq!(inflate(&b.bytes()).unwrap(), vec![b'x'; 259]);
}

#[test]
fn trailing_bytes_after_final_block() {
    let mut s = deflate(b"payload payload payload", 6);
    let n = s.len();
    s.extend_from_slice(b"garbage");
    assert_eq!(inflate(&s).unwrap(), b"payload payload payload");
    assert_eq!(inflate_prefix(&s, Default::default()).unwrap().1, n);
}

#[test]
fn zlib_header_errors() {
    assert_eq!(zlib_decompress(&[]), Err(Error::UnexpectedEof));
    assert_eq!(zlib_decompress(&[0x78]), Err(Error::UnexpectedEof));
    assert!(matches!(zlib_decompress(&[0x78, 0x9D, 3, 0]), Err(Error::Corrupt(_))));
    assert!(matches!(zlib_decompress(&[0x77, 0x9C, 3, 0]), Err(Error::Corrupt(_))));
    // CINFO 8 (window 64 KiB) is not allowed.
    let cmf = 0x88u8;
    let flg = (31 - ((cmf as u16) << 8) % 31) as u8;
    assert!(matches!(zlib_decompress(&[cmf, flg, 3, 0]), Err(Error::Corrupt(_))));
    // Preset dictionary.
    let e = zlib_decompress(&[0x78, 0xBB, 0, 0, 0, 0, 3, 0]).unwrap_err();
    assert!(e.to_string().contains("preset dictionary"), "{e}");
    // Missing Adler-32 trailer.
    let mut z = zlib_compress(b"abc", 6);
    z.truncate(z.len() - 1);
    assert_eq!(zlib_decompress(&z), Err(Error::UnexpectedEof));
}

#[test]
fn lenient_zlib_without_header() {
    let raw = deflate(b"headerless stream from a careless writer", 6);
    let lenient = InflateOptions {
        lenient: true,
        ..Default::default()
    };
    assert!(zlib_decompress(&raw).is_err());
    assert_eq!(
        zlib_decompress_with(&raw, lenient).unwrap(),
        b"headerless stream from a careless writer"
    );
}

#[test]
fn gzip_header_errors() {
    assert!(gzip_decompress(&[]).is_err());
    assert!(matches!(
        gzip_decompress(&[0x1F, 0x8C, 8, 0, 0, 0, 0, 0, 0, 0]),
        Err(Error::Corrupt(_))
    ));
    assert!(matches!(
        gzip_decompress(&[0x1F, 0x8B, 7, 0, 0, 0, 0, 0, 0, 0]),
        Err(Error::Corrupt(_))
    ));
    assert!(matches!(
        gzip_decompress(&[0x1F, 0x8B, 8, 0x20, 0, 0, 0, 0, 0, 0]),
        Err(Error::Corrupt(_))
    ));
    // FNAME without its terminator.
    assert_eq!(
        gzip_decompress(&[0x1F, 0x8B, 8, 0x08, 0, 0, 0, 0, 0, 0, b'a']),
        Err(Error::UnexpectedEof)
    );
    // FEXTRA longer than the data.
    assert_eq!(
        gzip_decompress(&[0x1F, 0x8B, 8, 0x04, 0, 0, 0, 0, 0, 0, 9, 0, 1]),
        Err(Error::UnexpectedEof)
    );
}
