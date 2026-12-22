# tools-flate design

## What it does

- DEFLATE (RFC 1951) compression and decompression of whole buffers.
- zlib (RFC 1950) and gzip (RFC 1952) wrappers, including multi-member gzip.
- CRC-32 (IEEE 802.3, reflected polynomial `0xEDB88320`) and Adler-32.

## What it does not do

- No streaming API: input and output are whole slices / `Vec<u8>`. Every caller
  in the site (ZIP, PNG, TIFF, PDF) has the whole buffer in memory anyway.
- No preset dictionaries (a zlib stream with FDICT is rejected with a clear
  message).
- No compression strategies (filtered, Huffman-only, RLE) beyond levels 0-9.

## Public API

```text
deflate(data, level) -> Vec<u8>                 raw DEFLATE, level 0..=9 (higher clamps to 9)
inflate(data) -> Result<Vec<u8>, Error>
inflate_with(data, InflateOptions) -> Result<Vec<u8>, Error>
inflate_prefix(data, InflateOptions) -> Result<(Vec<u8>, usize), Error>   also returns input bytes used
zlib_compress(data, level) / zlib_decompress(data) / zlib_decompress_with(data, opts)
gzip_compress(data, level) / gzip_decompress(data) / gzip_decompress_with(data, opts)
crc32(data), Crc32 (incremental, by value: Crc32::new().update(a).update(b).finish())
adler32(data), Adler32 (incremental, same shape)
Error { UnexpectedEof, Corrupt(&'static str), Checksum, TooLarge }
InflateOptions { max_output: Option<usize>, lenient: bool }
```

`InflateOptions::max_output` is checked before every write, so a hostile stream
never allocates more than the limit (plus the up-front reservation, which is
capped at the limit). `lenient` turns truncation and damage into `Ok(prefix)`:
everything decoded before the problem. `TooLarge` is still an error in lenient
mode, because the limit is the caller's safety bound. In lenient mode checksums
and wrapper trailers are not checked, and a zlib stream whose two header bytes
are wrong is retried as raw DEFLATE (some PDF writers omit the header).

Without `max_output` the output is unbounded (DEFLATE can expand ~1032:1);
callers that take untrusted input should set it.

## Modules

| module      | contents |
| ----------- | -------- |
| `checksum`  | CRC-32 slice-by-8, Adler-32 |
| `bits`      | `BitReader` (64-bit buffer) and `BitWriter` |
| `tables`    | length/distance base and extra-bit tables, code-length order (all `const`) |
| `inflate`   | decoder, Huffman lookup tables |
| `huffman`   | length-limited code lengths (package-merge), canonical codes |
| `deflate`   | LZ77 matcher, block cost model, block writer |
| `wrap`      | zlib and gzip headers/trailers |

## Inflate

**Bit reader.** A `u64` bit buffer filled LSB-first. Refill loads 8 bytes at a
time with one little-endian read while at least 8 input bytes remain
(`bitcount |= 56` style: it adds `(63 - bitcount) / 8` whole bytes), and byte
by byte near the end. After a refill there are at least 56 bits unless the
input is exhausted. Every consume checks that enough bits are present; if not,
the stream is truncated (`UnexpectedEof`). The number of input bytes actually
used is `pos - bitcount / 8`, which is how gzip finds the next member.

**Huffman decoding.** Each code (literal/length, distance, code-length) is a
table of `u32` entries indexed by the next `root` bits of input (bit-reversed
canonical codes, so the LSB-first buffer can index directly):

- literal/length root = 10 bits, distance root = 8 bits, code-length root = 7;
- an entry is `value << 16 | kind << 8 | len` with kind leaf / subtable /
  invalid. A leaf's `len` is the full code length. A subtable entry stores the
  subtable offset in `value` and its index width in bits 12..16; the second
  lookup uses the bits after the first `root`.
- Codes no longer than `root` are replicated `2^(root-len)` times. For longer
  codes, a first pass finds, for each `root`-bit prefix, the longest code
  sharing it; that sets the subtable width, so each subtable is exactly as big
  as needed. Unused slots stay *invalid*.

Construction is O(2^root + symbols + subtable sizes). Tables are rebuilt per
dynamic block into reused `Vec`s; the fixed tables are built once per call.

**Code-length validation** (RFC 1951 §3.2.2, matching widely deployed decoders):
counting `left = 1; for len in 1..=15 { left = 2*left - count[len] }`:

- `left < 0` at any length: over-subscribed, rejected.
- `left > 0` at the end (incomplete): accepted only for literal/length and
  distance codes made of exactly one code of length 1 (RFC 1951: "one distance
  code ... encoded using one bit"); the unused slot decodes as invalid.
  Incomplete code-length codes are rejected.
- A distance code with no codes at all is accepted (a block of only literals);
  decoding a distance in such a block is an error.
- The literal/length code must give the end-of-block symbol 256 a length.
- HLIT > 286 or HDIST > 30, repeat code 16 with no previous length, and
  repeats running past HLIT+HDIST are rejected.

**Blocks.** Stored (LEN/NLEN check, copy straight from the input slice), fixed
and dynamic. Symbols 286/287 and distance codes 30/31 are invalid. A distance
greater than the bytes produced so far is "distance too far back". Match copy
uses `extend_from_within` in chunks that double as the periodic pattern grows,
so overlapping copies (distance < length) cost O(length / distance) calls.

Complexity: O(input + output) time, O(output) memory.

## Deflate

**Levels.**

| level | strategy | good | lazy / max insert | nice | chain |
| ----- | -------- | ---- | ----------------- | ---- | ----- |
| 0 | stored blocks only | | | | |
| 1 | greedy | 4 | 4 | 8 | 4 |
| 2 | greedy | 4 | 5 | 16 | 8 |
| 3 | greedy | 4 | 6 | 32 | 32 |
| 4 | lazy | 4 | 4 | 16 | 16 |
| 5 | lazy | 8 | 16 | 32 | 32 |
| 6 | lazy | 8 | 16 | 128 | 128 |
| 7 | lazy | 8 | 32 | 128 | 256 |
| 8 | lazy | 32 | 128 | 258 | 1024 |
| 9 | lazy | 32 | 258 | 258 | 4096 |

*chain* is the most candidates tried per position, quartered once the current
match is at least *good*; the search stops at a match of *nice*. In greedy
levels the positions inside a match are hashed only when the match is at most
*max insert* long. In lazy levels a match is deferred one byte to see whether
the next position gives a longer one, unless it is already *lazy* long. A
3-byte match more than 4096 back is dropped (it costs more than 3 literals).

**Matcher.** The whole input is the window (no copying). `head[hash]` and
`prev[pos & 0x7FFF]` hold `u32` positions (wrapping, so any input size works).
The hash is a multiplicative hash of the next 3 bytes into 15 bits. A chain
walk stops when the distance would exceed 32768 or fails to grow (stale
entries), and every candidate is verified byte by byte (two-byte pre-checks at
the current best length and at the start, then 8 bytes at a time with XOR +
trailing-zero count), so a stale or colliding entry can only cost ratio,
never correctness. Time is O(n · chain) worst case.

**Tokens and blocks.** Tokens are `u32` (`dist << 16 | len`, or a literal with
dist 0) collected with literal/length and distance frequencies. A block is cut
when it has 16384 tokens (levels 1-3) or 32768 tokens (levels 4-9), or at the
end of input. For levels 6-9 a buffer of at least 4096 tokens is then tried
split in half recursively (to depth 3, never below 1024 tokens); a split is
kept when the two halves cost less than the whole, letting statistics adapt to
changing content.

For each block the exact size in bits is computed for:

- stored: per 65535-byte chunk 3 header bits, padding to a byte (exact, from
  the current bit position), 32 bits of LEN/NLEN and the bytes;
- fixed: 3 + Σ freq·fixed length + extra bits;
- dynamic: 3 + 14 + 3·HCLEN + code-length stream + Σ freq·length + extra bits;

and the cheapest is written.

An empty input at levels 1-9 is one fixed block holding only end-of-block
(`03 00`); at level 0 it is one empty stored block.

**Code construction.** Code lengths come from package-merge (boundary-free
version): leaves sorted by (frequency, symbol); L-1 rounds of pairing the
previous list into packages and merging with the leaves; take the first 2n-2
items of the last list and walk back down counting how many leaves each level
contributes. This is optimal for the length limit (15 for literal/length and
distance, 7 for the code-length code) and O(n·L). When fewer than two symbols
are used, symbols are added so that every code has at least two codes (some
decoders reject a single-code tree). Canonical codes are then assigned per RFC
1951 §3.2.2 and bit-reversed for the LSB-first writer.

The code-length sequence is run-length coded with 16 (repeat previous 3-6),
17 (3-10 zeros) and 18 (11-138 zeros); HLIT/HDIST/HCLEN are trimmed to the
minimum (257 / 1 / 4).

## Checksums

CRC-32 uses slice-by-8: eight 256-entry tables built by a `const fn` at compile
time, 8 bytes per step. Adler-32 defers the modulo for NMAX = 5552 bytes, the
largest run for which the sums cannot overflow `u32`.

## Wrappers

- zlib: CMF must be method 8 with CINFO ≤ 7, `(CMF·256 + FLG) % 31 == 0`; FDICT
  is rejected ("needs a preset dictionary"). The Adler-32 trailer is checked.
  Bytes after the trailer are ignored. Output header uses FLEVEL from the level.
- gzip: ID 1f 8b, method 8, reserved flag bits must be zero; FEXTRA, FNAME,
  FCOMMENT skipped; FHCRC checked against the low 16 bits of the header CRC.
  CRC-32 and ISIZE (mod 2^32) trailers are checked. Members repeat until the
  input ends; trailing zero padding is ignored, other trailing bytes are an
  error. Output: no name, MTIME 0, OS 255, XFL 2/4 for levels 9/1.

## Bad input

Every index into the input is bounds-checked through `get`, all sizes use
checked or saturating arithmetic, and the only allocations are the output
(bounded by `max_output`) and fixed-size tables. Malformed streams return
`Err`; nothing loops without consuming input (each iteration consumes at least
one bit or ends), so there is no hang.

## Test plan

- Unit: CRC-32 / Adler-32 known answers ("123456789" → `CBF43926`; Adler of
  "Wikipedia" → `11E60398`), incremental equals one-shot.
- Hand-built streams: stored, fixed, dynamic, empty, one byte; distance 32768;
  the single-code-length-1 distance tree; over-subscribed and incomplete trees
  rejected; HLIT/HDIST too large; invalid symbols 286/287 and distance 30/31.
- Package-merge: Kraft equality/inequality, length limit respected, optimal
  against unlimited Huffman when the limit is not binding.
- Randomized round trips at every level for sizes 0..~1 MB of random,
  repetitive, text-like and mixed data (own xorshift PRNG).
- Corruption: every truncation of a stream returns `Err` (strict) or a prefix
  of the original (lenient); random byte flips never panic.
- `max_output` enforced exactly.
- Interop fixtures made with python3 zlib (raw, zlib, gzip with name/comment/
  extra/hcrc, multi-member) with expected output committed in `tests/data`.
