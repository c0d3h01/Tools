# tools-zip design

## What it does

Reads and writes ZIP archives (PKWARE APPNOTE 6.3.x) held in memory, on top of
`tools-flate`. It covers what the site needs: opening DOCX/XLSX/PPTX packages,
writing them, bundling several outputs into one ZIP, and the zip/unzip tools.

- Reader: methods 0 (stored) and 8 (deflate); ZIP64; data descriptors; UTF-8
  and CP437 names; CRC-32 checks; limits; damage detection.
- Writer: stored or deflated files, directories, deterministic or given DOS
  timestamps, UTF-8 names, automatic ZIP64, "store if deflate doesn't help",
  archive comment.

## What it does not do

- No encryption (traditional or AES): encrypted entries are listed and
  reported as [`Error::Encrypted`] when read.
- No methods other than 0 and 8 (deflate64, bzip2, LZMA, zstd, xz, PPMd are
  listed and reported as [`Error::Unsupported`] with the method's name).
- No split or spanned archives (multi-disk), no streaming, no in-place update.

## Public API

```text
ZipArchive::new(&[u8]) -> Result<ZipArchive>
ZipArchive::with_limits(&[u8], Limits) -> Result<ZipArchive>
  .entries() -> &[Entry]          .len() / .is_empty()
  .by_name(&str) -> Option<&Entry>
  .read(&Entry) -> Result<Vec<u8>>        decompress + size + CRC check
  .read_by_name(&str) -> Result<Vec<u8>>  Error::NotFound if absent
  .raw(&Entry) -> Result<&[u8]>           the compressed bytes
  .comment() -> &[u8]
Entry { name, raw_name, size, compressed_size, method: Method, crc32, is_dir,
        encrypted, modified: DateTime, unix_mode, comment }
  .safe_path() -> Option<String>
safe_path(&str) -> Option<String>
Limits { max_entries, max_total_size }          defaults 100 000 / 4 GiB
ZipWriter::new() .add_file(name, data, FileOptions) .add_dir(name)
          .set_comment(bytes) .finish() -> Vec<u8>
FileOptions { method, level, modified, store_if_larger, unix_mode, force_zip64 }
DateTime { year, month, day, hour, minute, second }  (DOS precision: 2 s)
Method { Stored, Deflate, Other(u16) }
Error { NotZip, Malformed, Unsupported, Encrypted, Checksum, LimitExceeded,
        Compressed(tools_flate::Error), NotFound, InvalidName, DuplicateName }
```

## Reading

1. **End of central directory.** Scan backwards from `len - 22` over at most
   65535 bytes of comment for the signature `PK\5\6`. A record whose comment
   length reaches exactly the end of the data wins; otherwise the last record
   whose comment fits is used (trailing junk is tolerated). Multi-disk numbers
   are rejected as unsupported.
2. **ZIP64.** If a ZIP64 locator (`PK\6\7`) sits right before the EOCD, the
   ZIP64 record it points to (`PK\6\6`) supplies the entry count, directory
   size and offset.
3. **Prefixed archives.** If the central directory is not at its stated offset
   but is right before the EOCD (data was prepended, e.g. a self-extractor
   stub), every offset is shifted by the difference.
4. **Central directory walk.** Each 46-byte header is parsed with bounds
   checks; ZIP64 extra fields (`0x0001`) replace sizes/offset that read
   `0xFFFFFFFF`, in the order the standard gives. Without ZIP64 the count in
   the EOCD may have wrapped past 65535, so entries are read until the
   directory region ends and the count is compared modulo 65536.
   The vector is pre-sized to at most `dir_size / 46`, so a huge count cannot
   force a huge allocation. Cost: O(directory size).
5. **Names.** Bit 11 set: UTF-8. Otherwise an Info-ZIP Unicode Path extra
   field (`0x7075`) is used if its CRC matches the raw name; otherwise
   ASCII-only names stay as they are, valid UTF-8 is taken as UTF-8 (many
   tools write UTF-8 without setting the flag; real CP437 names are almost
   never valid UTF-8), and anything else is decoded with a CP437 table.
6. **Local header cross-check.** Each entry's local header must carry the
   signature, the same name bytes and the same method; the data range
   `[offset, data_start + compressed_size)` must end before the central
   directory. Ranges are sorted and must not overlap (overlapping entries are
   the "zip bomb" trick and never occur in honest archives).
7. **Plausibility and limits.** Stored entries must have equal sizes; deflated
   entries cannot expand more than 1032:1, the most DEFLATE can express. The
   entry count and the sum of declared sizes are checked against [`Limits`]
   before anything is decompressed.

`read` inflates with `max_output` set to the declared size, then checks the
exact size and the CRC-32, so actual memory use never exceeds what the limits
allowed. Data descriptors (bit 3) need no special handling because sizes and
CRC come from the central directory.

## Writing

The writer appends local headers and data to one `Vec<u8>` and keeps the
central records; `finish` appends the central directory, ZIP64 records when
needed, and the EOCD.

- Names: must be non-empty, at most 65535 bytes, no NUL; `\` is not rewritten.
  Duplicate names are refused. Bit 11 is set when the name is not ASCII.
- Directories: the name gets a trailing `/`, stored, size 0, external
  attributes `0x10` plus Unix mode `040755`.
- Files: default deflate level 6; with `store_if_larger` (default on) the data
  is stored when deflating does not make it smaller. Unix mode defaults to
  `0100644`; version made by is Unix (3).
- Timestamps: default 1980-01-01 00:00:00, so the same input always gives the
  same bytes.
- ZIP64: an entry gets a ZIP64 extra field when its size, compressed size or
  offset reaches `0xFFFFFFFF` (or `force_zip64`); the local header then holds
  `0xFFFFFFFF` in both sizes and an extra field with both. The ZIP64 end
  records are written when the count reaches 65535 or the directory size or
  offset reaches `0xFFFFFFFF`, or any entry used ZIP64. Version needed is 45
  for ZIP64 entries, 20 for deflate and directories, 10 otherwise.

## Bad input

All reads go through bounds-checked little-endian helpers that return
`Err(Malformed)`; all offset arithmetic is checked. No recursion. Allocation is
bounded by the input size (directory) and by [`Limits`] (data).

## Test plan

- Round trips: random files, every level, stored/deflate, directories, UTF-8
  names, comments, timestamps, empty archive, empty files, `force_zip64`, and
  more than 65535 entries (ZIP64 end records).
- Fixtures made with python3 `zipfile`: deflate+stored, ZIP64 (made with the
  ZIP64 thresholds lowered), UTF-8 names, CP437 names, a data-descriptor
  archive, and an archive with a prepended stub; expected listings checked.
- The DOCX and PPTX samples from the site open and list their parts.
- Malformed: every truncation, bad offsets, overlapping entries, absurd sizes,
  wrong CRC, unsupported method, encryption flag, huge entry counts, random
  byte flips: all `Err`, never a panic.
- `safe_path` cases: absolute, drive letters, `..`, `.`, backslashes, empty.
