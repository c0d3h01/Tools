//! Lower-level steps of encoding, public for testing and tooling: data
//! codewords, Reed-Solomon, block layout and interleaving.

use crate::segment::{total_bits, BitBuffer, Segment};
use crate::{gf, tables, EcLevel, Error, MAX_VERSION, MIN_VERSION};

/// How the codewords of one version and level are split into blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockLayout {
    /// Data plus ECC codewords in the symbol.
    pub total_codewords: usize,
    /// Data codewords in the symbol.
    pub data_codewords: usize,
    /// ECC codewords in each block.
    pub ecc_per_block: usize,
    /// Number of blocks with `short_block_data` data codewords.
    pub short_blocks: usize,
    /// Number of blocks with one more data codeword.
    pub long_blocks: usize,
    /// Data codewords in each short block.
    pub short_block_data: usize,
    /// Bits left over after the last codeword (0..=7), placed as light modules.
    pub remainder_bits: usize,
}

fn check_version(version: u8) -> Result<usize, Error> {
    if (MIN_VERSION..=MAX_VERSION).contains(&version) {
        Ok(version as usize)
    } else {
        Err(Error::InvalidOption("The QR version must be between 1 and 40."))
    }
}

/// Block structure for a version (1..=40) and level.
pub fn block_layout(version: u8, level: EcLevel) -> Result<BlockLayout, Error> {
    let v = check_version(version)?;
    let l = level.index();
    let blocks = tables::NUM_BLOCKS[l][v] as usize;
    let ecc = tables::ECC_PER_BLOCK[l][v] as usize;
    let total = tables::total_codewords(v);
    let long_blocks = total % blocks;
    Ok(BlockLayout {
        total_codewords: total,
        data_codewords: tables::data_codewords(v, l),
        ecc_per_block: ecc,
        short_blocks: blocks - long_blocks,
        long_blocks,
        short_block_data: total / blocks - ecc,
        remainder_bits: tables::raw_data_modules(v) % 8,
    })
}

/// Reed-Solomon ECC codewords (the remainder of data(x) * x^n divided by the
/// generator polynomial of degree n with roots a^0 .. a^(n-1)).
pub fn reed_solomon(data: &[u8], ecc_len: usize) -> Vec<u8> {
    gf::ecc(data, ecc_len)
}

/// The data codewords for segments in a version and level: segment bits, a
/// terminator of up to four zero bits, zero bits to a byte boundary, then the
/// pad bytes 0xEC and 0x11 in turn.
pub fn data_codewords(segments: &[Segment], version: u8, level: EcLevel) -> Result<Vec<u8>, Error> {
    let v = check_version(version)?;
    for s in segments {
        s.validate()?;
    }
    let capacity_bytes = tables::data_codewords(v, level.index());
    let capacity = capacity_bytes * 8;
    let too_long = Error::DataTooLong {
        ec_level: level,
        max_version: version,
    };
    let bits = total_bits(segments, version).ok_or(too_long.clone())?;
    if bits > capacity {
        return Err(too_long);
    }
    let mut buf = BitBuffer::default();
    for s in segments {
        s.write(version, &mut buf);
    }
    let term = (capacity - buf.len).min(4);
    buf.push(0, term);
    while buf.len % 8 != 0 {
        buf.push_bit(false);
    }
    let mut out = buf.bytes;
    let mut pad = 0xEC;
    while out.len() < capacity_bytes {
        out.push(pad);
        pad ^= 0xEC ^ 0x11;
    }
    Ok(out)
}

/// Splits data codewords into blocks, adds each block's ECC, and interleaves
/// them into the final codeword sequence.
pub fn interleave(data: &[u8], version: u8, level: EcLevel) -> Result<Vec<u8>, Error> {
    let layout = block_layout(version, level)?;
    if data.len() != layout.data_codewords {
        return Err(Error::InvalidOption(
            "The data codewords do not match the version and error correction level.",
        ));
    }
    let gen = gf::generator(layout.ecc_per_block);
    let blocks = layout.short_blocks + layout.long_blocks;
    let mut data_blocks: Vec<&[u8]> = Vec::with_capacity(blocks);
    let mut ecc_blocks: Vec<Vec<u8>> = Vec::with_capacity(blocks);
    let mut pos = 0;
    for b in 0..blocks {
        let len = layout.short_block_data + usize::from(b >= layout.short_blocks);
        let block = data.get(pos..pos + len).unwrap_or(&[]);
        pos += len;
        ecc_blocks.push(gf::ecc_with(block, &gen));
        data_blocks.push(block);
    }
    let mut out = Vec::with_capacity(layout.total_codewords);
    for i in 0..=layout.short_block_data {
        for block in &data_blocks {
            if let Some(&c) = block.get(i) {
                out.push(c);
            }
        }
    }
    for i in 0..layout.ecc_per_block {
        for block in &ecc_blocks {
            if let Some(&c) = block.get(i) {
                out.push(c);
            }
        }
    }
    Ok(out)
}
