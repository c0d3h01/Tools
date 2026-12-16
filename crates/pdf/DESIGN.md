# tools-pdf design

Reading, editing and writing PDF files (ISO 32000-1:2008 and ISO 32000-2:2020),
written from scratch. This crate takes over the jobs Tools gives to two outside
libraries today: an object-level PDF editor (open, copy pages, embed images,
save) and a structural rewriter (repair, object streams, recompression).

Stage 1 (this crate as it stands) covers file structure, filters, the document
and page model, page-level editing, image embedding and a full-rewrite writer.
Encryption, font embedding and text drawing, outlines and forms, and page
rendering come later; the model below leaves room for them (see "Next stages").

## What the Tools engine needs

Gathered from `src/engine/pdf/*.ts` and `src/engine/tools/{organize,document,images,stamp,raster,recognize}.ts`.
"Covered" means stage 1 implements it; "later" means a named later stage.

| Capability used today | Where | Stage 1 |
| --- | --- | --- |
| Open a PDF, tolerant of damaged objects | open.ts `PDFDocument.load` (`throwOnInvalidObject: false`) | Covered: lenient parser, lazy loading, xref repair |
| Detect "not a PDF" (`%PDF-` in the first 1 KB) | open.ts `isPdf` | Covered: `Error::NotPdf` |
| Open encrypted files with a password, decrypt, drop `/Encrypt` | open.ts | Detection only: `Error::Encrypted`. Decryption later (crypto stage) |
| Encrypt with AES-256 (R6) and permissions | document.ts `protect` | Later (crypto stage) |
| Save with object streams; `addDefaultPage: false` | open.ts `savePdf` | Covered: `SaveOptions { object_streams: Generate }` |
| Set Producer, ModDate, Title, Author, Subject, Creator, Keywords | open.ts, document.ts | Covered: `info`, `set_info` (text-string encoding). Dates are passed in by the caller (no clock in WebAssembly) |
| Read Info fields and header version | document.ts `readMetadata` | Covered: `info`, `version` |
| Strip Info and the XMP `/Metadata` packet | document.ts `metadata` (strip) | Covered: `clear_info`, `catalog_mut().remove(b"Metadata")` |
| Page count, page list | everywhere | Covered: `pages`, `page_count` |
| Copy pages between documents (`copyPages`) with shared resources | organize.ts `subset`, `merge` | Covered: `Importer`, `import_pages`, `merge`, `extract_pages` |
| Avoid pulling stray page copies through `/P` and link destinations | carry.ts comment | Covered: the importer never follows references to pages outside the copied set |
| Remove, extract, reorder, duplicate pages | organize.ts | Covered: `set_page_order`, `delete_pages`, `duplicate_page`, `extract_pages` |
| Get/set page rotation (`/Rotate`, inherited) | organize.ts `rotate`, geometry.ts | Covered: `page_info().rotate`, `rotate_pages`, `set_rotation` |
| Get crop box, media box (inherited, normalised) | geometry.ts, organize.ts `crop` | Covered: `PageInfo`, `Rect` |
| Set crop box, delete TrimBox/ArtBox | organize.ts `crop` | Covered: `set_page_box`, `remove_page_box` |
| Display size and display-space matrix (rotation + crop) | geometry.ts | Covered: `PageInfo::display_size`, `PageInfo::display_matrix` |
| New empty document, add page of a given size | organize.ts n-up/booklet, images.ts | Covered: `Document::new`, `add_page` |
| Embed another document's page as a Form XObject (`embedPages`) and draw it with a matrix | organize.ts `nUp`, `booklet` | Covered: `Importer::page_as_form`, `Document::page_as_form`, `content::xobject_op` |
| Push raw operators onto a page (`pushOperators`, `q`/`cm`/`Do`/`Q`) | geometry.ts, raster.ts | Covered: `add_content` with q/Q safety wrap, `content` serializer |
| Add an XObject to page resources under a fresh name | raster.ts `newXObject` | Covered: `add_resource` |
| Embed JPEG (`embedJpg`) | images.ts, raster.ts, stamp.ts, office.ts | Covered: `embed_jpeg` (DCTDecode pass-through, SOF read with tools-jpeg) |
| Embed PNG (`embedPng`) | images.ts, stamp.ts, office.ts | Covered for decoded pixels: `embed_pixels` (Flate + `/SMask`); PNG decoding itself is the png crate's job |
| `drawImage` with opacity and blend mode | stamp.ts watermark | Placement covered (`content::image_op`); opacity/blend need an ExtGState, which callers can add with `add_resource` |
| `drawText`, `embedFont`, text widths, `drawRectangle`, `drawLine` | stamp.ts, organize.ts, office.ts | Later (fonts/text stage). Raw path operators can already be written with `add_content` |
| ViewerPreferences / PageMode in the catalog | organize.ts `booklet`, outline.ts | Covered: `catalog_mut()` gives the catalog dictionary |
| Read and write outlines (bookmarks), named destinations | outline.ts, carry.ts | Later (outlines/forms stage) |
| AcroForm: read fields, fill, appearances, flatten, carry fields through copies | document.ts, carry.ts, raster.ts | Later (outlines/forms stage); the object model and importer already copy widget annotations |
| Enumerate all indirect objects, delete an object, assign a new stream to an existing reference | images.ts, recognize.ts | Covered: `object_numbers`, `delete`, `set` |
| Decode a stream (`decodePDFRawStream`) | content.ts, images.ts, recognize.ts | Covered: `decode_stream`, `decode_stream_partial` (DCT/JPX/CCITT/JBIG2 left encoded) |
| Content-stream tokens incl. inline images | content.ts | Covered: `content::parse`, `content::serialize` |
| Find images on pages (resources incl. nested forms) | images.ts `findImages` | Covered: `images_on_pages` |
| Garbage collection of unreachable objects | images.ts `collectGarbage` | Covered: the writer only writes objects reachable from the trailer |
| Fold byte-identical streams | images.ts `dedupeStreams` | Covered: `dedupe_streams` |
| Replace an image XObject in place (`context.assign`) | images.ts `compress` | Covered: `set` |
| Flate-compressed new content (`flateStream`) | raster.ts, recognize.ts | Covered: `Stream::flate` |
| Text strings (PDFDocEncoding, UTF-16BE) | carry.ts, outline.ts, recognize.ts | Covered: `text::decode_text`, `text::encode_text` |
| Repair step: generate object streams | images.ts `repair` | Covered: `ObjectStreams::Generate` (also `Preserve`, `Disable`) |
| Repair step: compress unfiltered streams | images.ts `repair` | Covered: `compress_streams` |
| Repair step: decode generalized filters (LZW, ASCII, run-length, Flate) | images.ts `repair` | Covered: `DecodeLevel::Generalized` |
| Repair step: recompress Flate streams | images.ts `repair` | Covered: `recompress_flate` |
| Repair step: decrypt with a password | images.ts `repair` | Later (crypto stage) |
| Repair of damaged files, reporting "fixed with warnings" | images.ts `repair` | Covered: repair scan; `Document::warnings`, `was_repaired` |
| Linearization | not used | Out of scope: never written; linearized input is read as an ordinary file |

## Object model

```text
Object = Null | Bool | Int(i64) | Real(f64) | String(PdfString) | Name(Name)
       | Array(Vec<Object>) | Dict(Dict) | Stream(Stream) | Ref(ObjRef)
```

* `ObjRef { num: u32, gen: u16 }`.
* `Name` holds the decoded bytes (after `#xx`), `PdfString { bytes, hex }` keeps
  whether the source used hex form so rewrites look like the input.
* `Dict` is an insertion-ordered `Vec<(Name, Object)>`. Most dictionaries hold
  under 20 keys, where a linear scan beats hashing; order is kept so output is
  stable and diffable. Duplicate keys in the file: the last one wins.
* `Stream { dict, data: Bytes }` keeps the encoded bytes exactly as stored.
  `Bytes` is an `Arc<Vec<u8>>` plus a range, so a stream read from the file
  shares the file buffer instead of copying it, and cloning an object is cheap.
  `Arc` (not `Rc`) keeps `Object: Send + Sync`, which a shared `static NULL`
  needs.

Objects are owned values. The lexer is zero-copy (tokens borrow the input);
parsing produces owned objects because every editing tool needs to change them.

## Document, ownership and lazy loading

`Document` owns the file bytes (`Bytes`), a `BTreeMap<u32, Slot>` cross-reference
map, the trailer dictionary and the header version.

```text
Slot { gen, loc: Offset(usize) | InStream { container, index } | Free | New,
       obj: OnceCell<Result<Object, Error>>, busy: Cell<bool>,
       objstm: OnceCell<Option<Arc<ObjStmIndex>>> }
```

* `get(&self, r) -> Result<&Object>` parses on first use and caches in the
  `OnceCell`, so reading needs only `&self` and returns plain references.
  Failures are cached too, so a broken object costs one parse, not one per
  reference.
* Re-entrancy (an object whose `/Length` points at itself, an object stream that
  claims to live inside itself) is caught by `busy` and reported as
  `Error::Cycle` instead of recursing; a depth counter caps nested loads.
* Object streams are decoded once; the decoded bytes and offset table sit in the
  container's `objstm` cell (`Arc`, shared by every member).
* Mutation needs `&mut self`: `set`, `get_mut`, `add`, `delete`. `set` replaces
  the slot (location `New`). New objects take numbers after the highest seen.
* Generation numbers: a reference whose generation differs from the slot's is
  still resolved (damaged files often get this wrong). The writer renumbers
  everything to generation 0.
* `resolve(&obj)` follows a reference to its target (or returns the object
  itself); unknown or broken references resolve to `Null`, as ISO 32000 says.

The model is single-threaded by design (`Cell`/`OnceCell`), matching
WebAssembly's single thread.

## References and cycles

Every graph walk (page tree, garbage collection, importer, dedupe, image search,
inheritance) keeps a visited set of object numbers and uses an explicit work
list, never recursion over references. Recursion only follows *direct* nesting,
which the parser caps at `Limits::max_depth` (default 256), so a long chain of
references (100 000 outline items, a cyclic `/Parent`) cannot overflow the
stack.

## File structure reading

1. Header: `%PDF-x.y` anywhere in the first 1024 bytes; bytes before it shift
   every offset (`header_offset`), which is tried when an offset misses.
2. `startxref` is searched backwards in the last 4 KB.
3. A section at the offset is either a classic table (`xref`, subsections,
   `trailer`) or an indirect object that is an xref stream (`/Type /XRef`, `/W`,
   `/Index`, `/Size`, decoded with the normal filter code incl. predictors).
   Classic entries are read as tokens, not fixed 20-byte records, so wrong line
   endings do not matter. A table whose only subsection starts at 1 but whose
   first entry is the `65535 f` head of the free list is shifted to 0 (a common
   writer bug).
4. Hybrid files: a classic trailer's `/XRefStm` stream is read with the table;
   its entries fill numbers the table lists as free or not at all.
5. `/Prev` chains are followed newest first; the first section that mentions a
   number wins, free entries included (so deleted objects stay deleted). Visited
   offsets stop loops; at most `Limits::max_xref_sections` sections.
6. Entries are checked lazily: when an object's header (`n g obj`) does not
   match, the repair scan table (built once, on demand) is consulted.

## Repair

Repair runs when the header is fine but the xref chain cannot be read, has no
`/Root`, or the root is not a dictionary with `/Pages` usable:

* Scan the whole file once for `n g obj` headers (later definitions win, as
  incremental updates append) and for `trailer` dictionaries and xref-stream
  dictionaries (the last one with `/Root` supplies `/Root`, `/Info`, `/ID`).
* Register members of every object stream found, for numbers no plain object
  defines.
* No usable `/Root`: pick the last object with `/Type /Catalog`. No catalog:
  build one around the last `/Type /Pages` object.
* Page list fallback: if the page tree yields no pages, every `/Type /Page`
  object is collected in object-number order and a fresh tree is built.

All repairs add a plain-words entry to `Document::warnings`;
`was_repaired()` tells callers to report "fixed structural damage".

## Filters

| Filter | Decode | Encode |
| --- | --- | --- |
| FlateDecode (`Fl`) | zlib via tools-flate, lenient (keeps output decoded before damage); falls back to raw DEFLATE when the zlib header is missing | zlib, optional PNG Up predictor |
| LZWDecode (`LZW`) | tools-tiff's LZW decoder: 9 to 12-bit codes, `/EarlyChange` 0 or 1, damaged data decoded as far as it goes | no |
| ASCIIHexDecode (`AHx`) | yes, odd final digit padded, junk skipped | yes |
| ASCII85Decode (`A85`) | yes, `z`, partial final group, `~>` optional | yes |
| RunLengthDecode (`RL`) | tools-tiff's PackBits decoder, 128 ends the data | no |
| Predictors | PNG 10 to 15 (per-row tag, row filters from tools-png), TIFF 2 (1/2/4/8/16 bits, from tools-tiff) with `/Colors /BitsPerComponent /Columns` | PNG Up |
| DCTDecode, JPXDecode, CCITTFaxDecode, JBIG2Decode | left encoded: decoding stops before them and reports what remains | n/a |
| Crypt | `Error::Encrypted` (later stage) | n/a |

`/Filter` and `/DecodeParms` may be a name or an array, direct or indirect. Every
decoder checks `Limits::max_decoded` (default 256 MiB) as it writes, so a
"zip bomb" stream fails with `Error::TooLarge` instead of exhausting memory.

## Pages

`pages()` walks the tree from `/Root /Pages` with an explicit stack, carrying
the inheritable attributes (`Resources`, `MediaBox`, `CropBox`, `Rotate`) down.
Intermediate nodes are recognised by `/Kids` (or `/Type /Pages`); a node seen
twice is skipped (cycle), a page seen twice is listed twice.

Loading checks the tree once. When it loops, lists a page twice, holds an entry
that is not a page or a node, or its root `/Count` disagrees with the pages
found, it is normalised (below) straight away and a warning is recorded, so a
saved file shows every reader the same pages.

`PageInfo` gives the effective boxes (corners normalised, crop box clipped to
the media box, US Letter when no media box exists anywhere), `/Rotate`
normalised to 0/90/180/270, `/UserUnit`, and display size and matrix.

Editing first *normalises* the tree once: inherited attributes are pushed into
each page, every page's `/Parent` becomes the root `/Pages` node, which gets a
flat `/Kids` and `/Count`, and a page listed twice is copied so every entry is a
distinct object. Afterwards reorder, delete, duplicate and insert are plain
vector operations on `/Kids`. Intermediate nodes become unreachable and the
writer drops them.

## Copying between documents (`Importer`)

`Importer` borrows a source document and keeps a source-to-destination
reference map, so every page copied through the same importer shares fonts,
images and other resources (one copy per source object). It walks with a work
list. Rules:

* `/Parent` of copied pages is dropped; inherited attributes are made direct.
* A reference to a page (or page-tree node) that is not being copied becomes
  `null`, and dictionary entries that become `null` are dropped. This keeps
  link destinations, annotation `/P` and article beads from dragging in the
  rest of the source.
* `page_as_form` turns a page into a Form XObject (`/BBox` = crop box, page
  resources and `/Group` copied; a single content stream is copied as is,
  several are decoded, joined with newlines and re-compressed).

## Content streams

`content::parse` yields `Operation { operator, operands }`. Inline images become
one operation with operator `BI` and operands `[dict, string(data)]`. The end of
inline data is found by, in order: an exact size from the image dictionary when
the data is unfiltered, `/L` or `/Length`, then a search for `EI` that is
preceded by white space, followed by white space or end of data, and followed by
bytes that look like operators (ASCII only for the next tokens). `serialize`
writes operations back, one per line.

`add_content` wraps existing content as `[q] old... [Q] new` the first time a
page is stamped, so an unbalanced `q` or a leftover matrix in the original
cannot move the stamp. The `q` and `Q` are small streams of their own; a page
whose contents start with that `q` stream and later hold the `Q` stream was
wrapped by an earlier call and is not wrapped again. Content added below
goes in as `[q] new [Q] old...`. Added content itself is not wrapped;
`content::xobject_op` and `image_op` bring their own `q`/`Q`.

`page_content` joins a page's streams with a newline between them, since a
stream boundary may fall inside a token.

## Images

* `embed_jpeg` reads the frame header (width, height, components, precision)
  and the Adobe APP14 marker with tools-jpeg's `read_header_lenient`, then
  stores the bytes unchanged with `DCTDecode`. JPEGs that tools-jpeg cannot
  decode (12-bit, lossless, hierarchical or arithmetic coded) are refused. Adobe
  CMYK JPEGs get `/Decode [1 0 1 0 1 0 1 0]`, as Adobe writes them inverted.
* `embed_pixels` takes 8-bit gray, gray+alpha, RGB or RGBA pixels and stores
  them Flate-compressed with the PNG Up predictor; alpha becomes an `/SMask`
  image, and is dropped when every pixel is opaque.

## Writer

A full rewrite (no incremental updates):

1. Walk from the trailer's `/Root` and `/Info` breadth first, in dictionary
   order; this visit order is the new numbering (1, 2, 3...). Objects that are
   not reached are not written (garbage collection). References to missing or
   broken objects are written as `null`.
2. Streams: `/Length` becomes direct and exact. Optional transformations, each
   falling back to the original bytes if decoding fails:
   `compress_streams` (Flate for unfiltered streams, except XMP metadata),
   `decode_level = Generalized` (undo LZW/ASCII/RunLength/Flate+predictor and
   store as Flate), `recompress_flate` (re-deflate Flate streams; kept only when
   smaller).
3. Object streams: `Disable` writes every object plainly with a classic table;
   `Generate` packs every non-stream object (100 per stream) and writes an xref
   stream; `Preserve` packs objects that were in object streams in the source,
   grouped as they were.
4. Header `%PDF-x.y` plus a binary marker comment; the version is raised to 1.5
   when object or xref streams are written.
5. Trailer: `/Size`, `/Root`, `/Info`, `/ID`. The ID's first half is kept from
   the source; the second is a 128-bit hash of the written body, so the same
   input and options always give the same bytes. No dates are added.

Linearization ("fast web view") is out of scope and never written.

## Bad input

* No panics: all input-derived indexing uses `get`, sizes use checked
  arithmetic, parse depth is capped, references are followed with visited sets.
* Limits (`Limits`): parse depth, decoded stream size, object count, xref
  sections, image dimensions. Each failure is an `Error` with a plain-words
  message; damaged parts of an otherwise readable file become warnings.
* Huge or wrong `/Length` (negative, past EOF, indirect to a missing object):
  the stream end is found by searching for `endstream`.
* Offsets past end of file, negative numbers, xref streams with zero-width
  entries, object streams with bogus `/N` or `/First`: rejected or skipped.

## Complexity

Opening is O(size of xref) plus, in repair mode, one O(n) scan of the file.
Each object is parsed at most once. Page listing is O(pages + tree nodes).
Writing is O(total object size) plus compression cost. The importer is
O(objects copied).

## Stage 2: encryption, text, outlines, forms

### Encryption, reading (`crypt.rs`)

The standard security handler (ISO 32000-1 7.6.3, ISO 32000-2 7.6.4):

| `/V` | `/R` | Method | Key |
| --- | --- | --- | --- |
| 1 | 2 | RC4, 40-bit | Algorithm 2 (MD5 of padded password, `/O`, `/P`, ID) |
| 2 | 3 | RC4, 40 to 128-bit | Algorithm 2 with 50 extra MD5 rounds |
| 4 | 4 | crypt filters: `/StdCF` with `/CFM` `/V2` (RC4), `/AESV2` (AES-128-CBC) or `/None`; `/Identity` | as R3 (plus `FFFFFFFF` when `/EncryptMetadata false`) |
| 5 | 5 | `/AESV3` (AES-256-CBC), a deprecated pre-standard revision | SHA-256 of password and salts, key unwrapped from `/UE` or `/OE` |
| 5 | 6 | `/AESV3` | Algorithm 2.A/2.B (`tools_crypto::pdf_r6_hash`), key unwrapped from `/UE`/`/OE` |

* `SecurityHandler::open(encrypt_dict, first_id, password)` checks the
  password as user (Algorithm 4/5/6, 2.A) and as owner (Algorithm 7, 2.A
  owner branch), computes the file key, and resolves `/StmF`, `/StrF`,
  `/EFF` and every named crypt filter in `/CF` to a `CryptMethod`
  (`Identity`, `Rc4`, `AesV2`, `AesV3`). Unknown `/Filter` (not
  `/Standard`), unknown `/V`, `/R` or `/CFM`, or `/O`/`/U` of the wrong
  length give `Error::Encrypted` ("encrypted in a way this reader cannot
  open"). A password that matches neither gives the new
  `Error::NeedsPassword { wrong }` (`wrong` is true when one was given), so
  the site can ask for one.
* Passwords. R2 to R4 use PDFDocEncoding bytes, padded with the 32-byte
  string of Algorithm 2; a password with characters outside PDFDocEncoding
  is also tried as Latin-1 and UTF-8 bytes (writers differ). R5/R6 use
  UTF-8 with the SASLprep mapping steps only: non-ASCII spaces become
  U+0020 and the "mapped to nothing" characters (RFC 3454 B.1) are removed.
  NFKC normalisation and the prohibited-character and bidi checks are
  skipped (no Unicode tables in the crate), so a password that differs from
  its NFKC form (compatibility characters, unnormalised accents) may not
  match a file written by a writer that normalises. The raw UTF-8 is tried
  too. The UTF-8 is cut to 127 bytes, as the standard says, byte-wise.
* No password given: the empty password is tried (most "protected" files
  only restrict permissions). A password given is tried as owner first,
  then as user; if both fail but the empty password works the file opens
  anyway, with a warning, and `EncryptionInfo::opened_with` says
  `Empty`. R6 owner checks also verify `/Perms` (a mismatch is a warning;
  `/P` is used).
* Decryption is lazy and happens in `Document::load_slot`: an object read
  at a file offset (not one inside an object stream, whose container was
  decrypted already) has every string decrypted with the string method and,
  for a stream, its data decrypted with the stream method, using the object
  number and generation from its own `n g obj` header. Exceptions: the
  `/Encrypt` dictionary, cross-reference streams, `/Contents` of signature
  dictionaries, and `/Type /Metadata` streams when `/EncryptMetadata` is
  false. A stream whose own filter chain starts with `/Crypt` uses the named
  crypt filter (`/Identity` when unnamed) and the `/Crypt` step is removed.
  Every object loaded while the handler was being set up is dropped from
  the cache once it is installed. Damaged ciphertext (AES data that is not
  whole blocks or has bad padding) keeps what could be decrypted and adds a
  warning; it never fails the load.
* Permissions: `/P` bits as `Permissions` (print, modify, copy, annotate,
  fill forms, accessibility, assemble, high-quality print), readable
  through `Document::encryption() -> Option<&EncryptionInfo>` with
  revision, method, key length, `encrypt_metadata` and how it was opened
  (`Empty`, `User`, `Owner`). The crate reports them; enforcing them is
  the caller's decision.
* Saving a document that was opened encrypted writes it unencrypted (the
  writer never copies `/Encrypt`), which is the "unlock" tool; to keep it
  locked the caller passes `SaveOptions::encryption`.

### Encryption, writing

`SaveOptions::encryption: Option<Encryption>` with `algorithm`
(`Aes256`, revision 6, the default; or `Aes128`, V4 R4 `/AESV2`), user and
owner passwords, `Permissions`, `encrypt_metadata` and `random: Vec<u8>`
(at least 32 bytes from the caller, e.g. `crypto.getRandomValues`; the crate
has no RNG). RC4 is never written. The random bytes seed an AES-256-CTR
generator (key = SHA-256 of the bytes), which supplies the file key, the
R6 salts and one IV per string and stream, so the same document, options
and random bytes always give the same file.

* R6: Algorithms 8, 9 and 10 of ISO 32000-2 (`/U`, `/UE`, `/O`, `/OE`,
  `/Perms`); header raised to 2.0. R4: Algorithms 3 and 5 with an
  `/AESV2` `/StdCF`; header raised to 1.6. An empty owner password means
  "same as the user password" (Algorithm 3), but callers should pass a
  random one.
* The writer encrypts strings of every plain object and the data of every
  stream with the object's new number, after the stream transformations.
  Objects inside object streams are written plain, and the object stream
  is encrypted as a whole. Never encrypted: the `/Encrypt` dictionary
  (written as a plain object and named in the trailer), the
  cross-reference stream, and metadata streams when `encrypt_metadata` is
  false. The trailer always has an `/ID`; when the source had none its
  first half comes from the generator (R4 keys depend on it).

### Text with embedded fonts (`font.rs`, `stdfont.rs`)

```text
Document::add_font(bytes: Vec<u8>) -> Result<FontHandle>          // TrueType or CFF OpenType
Document::add_font_index(bytes, collection_index) -> Result<FontHandle>
Document::add_standard_font(StandardFont) -> Result<FontHandle>    // 12 Latin standard fonts, WinAnsi
Document::layout_text(font, &str) -> Result<Vec<Glyph>>            // cmap + kern now, shaping later
Document::text_ops(page, &TextRun) -> Result<Vec<u8>>              // operators; font added to resources
Document::draw_text(page, &TextRun) -> Result<()>                  // text_ops + add_content (over)
Document::text_width(font, &[Glyph], size) -> Result<f64>
Document::font_metrics(font) -> Result<FontMetrics>                // units per em, ascent, descent, cap height
Document::finish_fonts() -> Result<()>                             // optional: write fonts into objects now
Glyph { id: u16, advance: f32, x_offset: f32, y_offset: f32, text: String }   // font units
TextRun { font, size, glyphs, x, y, matrix: Option<Matrix>, fill: Option<Color>,
          stroke: Option<Color>, line_width, render_mode: RenderMode,
          horizontal_scaling, opacity }                            // TextRun::new for defaults
```

* Runs are already positioned glyphs, so a shaper can feed them directly;
  `layout_text` is the one function that builds runs (today with
  `Font::map_text`: cmap and `kern` pairs, each glyph carrying its
  character as cluster text). It will switch to `Font::shape` without
  changing callers.
* A font added with `add_font` gets reserved object numbers (the Type0
  font, the CIDFont, the descriptor, the font file, `ToUnicode` and
  `CIDToGIDMap`). A `FontHandle` belongs to the document that made it
  (each document has a process-wide number); using it with another
  document is an error. Text operations record which glyphs were used and
  their text. The font objects are generated when the document is saved
  (or by `finish_fonts`), from the glyphs used so far: a subset of only
  those glyphs (`tools_font::subset` with its default options), named
  `TAG+PostScriptName` with `subset_tag`. If subsetting fails the whole
  font is embedded instead. The `Importer` (so `extract_pages`, `merge`
  and `import_pages`) reads these generated objects in place of the
  placeholders, so text drawn and not yet saved travels with its pages.
  * TrueType outlines: `/CIDFontType2` with `/FontFile2`; content uses the
    original glyph id as CID, and `/CIDToGIDMap` is a Flate stream from
    CID to the subset's glyph id. Keeping CIDs equal to the original ids
    means content written before the glyph set is final never changes,
    while the font itself stays dense (no empty slots up to the highest id).
  * CFF outlines: `/CIDFontType0` with `/FontFile3 /Subtype
    /CIDFontType0C`; the subset is CID-keyed with CID = original glyph id
    (the font crate's keep-ids mode for CFF packs glyphs anyway).
  * `/Encoding /Identity-H`, `/CIDSystemInfo (Adobe) (Identity) 0`,
    `/W` in its compact form (runs of three or more equal widths as
    `first last w`, other consecutive CIDs as `first [w ...]`), `/DW` the
    most common integral width (table 117 makes `/DW` an integer and a
    common renderer ignores a real there, falling back to 1000), `FontDescriptor` from `pdf_metrics` (the Symbolic
    flag set, Nonsymbolic cleared, as glyphs are reached by CID).
  * `/ToUnicode`: a CMap with `bfchar` entries CID to UTF-16BE of the
    glyph's cluster text. A ligature glyph maps to all of its characters;
    the second and later glyphs of a cluster map to nothing. When a glyph
    is used with two different texts (the same glyph in two clusters), the
    first mapping stays and the later run is wrapped in
    `/Span << /ActualText ... >> BDC ... EMC`, so extraction still gives the
    right text.
* Content: `BT`, `/Fn size Tf`, `Tm` (the run's matrix with the origin),
  render mode `Tr` (3 = invisible, for OCR layers), colours `rg`/`RG`
  (`g`/`G`, `k`/`K`), opacity through an `ExtGState` (`/ca`, `/CA`), then
  `TJ` arrays of 2-byte CIDs where a number appears only where the run's
  advance (plus x offset) differs from the width in `/W`; a y offset
  switches the text rise (`Ts`). Widths are rounded to 1/1000 of a unit and
  the same rounded value is used in `/W` and in the adjustments, so the
  pen never drifts.
* Standard 14 fonts (`stdfont.rs`): the 12 Latin ones (Helvetica, Times,
  Courier, each in four styles) as simple `/Type1` fonts with
  `/WinAnsiEncoding`, `/FirstChar 32 /LastChar 255 /Widths` (PDF 2.0
  requires widths for them). The width tables were generated offline from
  the freely distributable core-font metrics (glyph widths in 1/1000 em,
  mapped through the WinAnsi encoding) and cross-checked against
  metric-compatible TrueType fonts; they are a generated Rust table, not
  read at run time. Text that WinAnsi cannot encode fails with a message
  that says to embed a font. Symbol and ZapfDingbats are not offered.

### Outlines (`outline.rs`)

```text
OutlineItem { title, page: Option<usize>, view: Vec<Object>, uri: Option<String>,
              children: Vec<OutlineItem>, open: bool, color: Option<[f32; 3]>,
              bold, italic }
Document::outline() -> Result<Vec<OutlineItem>>
Document::set_outline(&[OutlineItem]) -> Result<()>       // empty list removes it
remap_outline(items, |old| -> Option<new>) -> Vec<OutlineItem>
```

* Reading walks `/First` and `/Next` with a visited set and a depth limit
  (64 levels, 100 000 items); titles are text strings. Destinations: `/Dest`
  or a `/GoTo` action's `/D`, either an explicit array (page reference or,
  for remote-style files, a page number) or a name or string looked up in
  the catalog's `/Dests` dictionary and the `/Names /Dests` name tree
  (visited set, depth 32; a destination dictionary's `/D` is followed).
  The view part of the array (`/XYZ left top zoom`, `/Fit`, ...) is kept
  with references removed. `/URI` actions are kept as `uri`. `/Count`
  sign gives open or closed; `/C` and `/F` give colour and style.
* Writing builds a fresh tree (`/Parent`, `/Prev`, `/Next`, `/First`,
  `/Last`, `/Count` = visible descendants for open items and minus the
  count for closed ones), sets `/PageMode /UseOutlines` and points each
  item at its page with the kept view (default `/XYZ null null null`).
* `extract_pages` and `merge` carry outlines: items are remapped to the
  new page indexes (the first copy of a page repeated in an extract),
  items whose page is gone are dropped unless they have kept children, in
  which case the item stays and points at its first kept child's page.
  `merge` concatenates each source's outline, shifted by the pages before.

### Forms (`form.rs`)

```text
FormField { name, kind: FieldKind, value: Option<String>, flags: u32,
            widgets: Vec<(Option<usize>, Rect)> }
FieldKind { Text, Button, Choice, Signature, Other }
Document::form_fields() -> Result<Vec<FormField>>
Document::flatten_form() -> Result<usize>                 // widgets drawn
```

* Listing walks `/AcroForm /Fields` and `/Kids` (visited set, depth 32,
  100 000 fields). A kid with a `/T` is a child field; kids without one are
  widgets. Terminal fields get their full dotted name and the inherited
  `/FT`, `/Ff` and `/V`; the value is text, a state name, or the first
  string of an array. Widgets give their page (the page whose `/Annots`
  lists them) and `/Rect`.
* Flattening draws, for every widget on a page that is not hidden
  (`/F` bits 2 and 6), its normal appearance (`/AP /N`, or `/N /<AS>` for
  a widget with states) as a Form XObject: the `/BBox` transformed by the
  form's `/Matrix` is fitted to `/Rect` (ISO 32000-1 12.5.5), then
  `q matrix cm /FXn Do Q` goes on top of the page. Widgets (drawn or not)
  leave `/Annots`; other annotations stay; `/AcroForm` is removed.
  Appearances are used as stored: a form with `/NeedAppearances true`
  whose appearances are stale is drawn stale. Filling values and
  generating appearances are not done here.

### Tests for this stage

* `tests/oracle/make_encrypted.py` writes encrypted fixtures with its own
  implementation of the standard security handler (its own RC4; AES from
  the Python `cryptography` package): RC4 40-bit (R2), RC4 128-bit (R3), V4
  RC4 and `/AESV2` (R4), `/AESV2` with `/EncryptMetadata false`, AES-256 R5
  and R6, Unicode passwords (R6), owner-password-only files (R6 and R3,
  empty user password), `/StmF /Identity`, a stream with its own `/Crypt`
  filter, and an AES-256 file with object and cross-reference streams.
  `--check` renders each with the renderer: user and owner passwords
  render like the plain file and a wrong one is refused (the renderer does
  not support the `/StmF /Identity` variant and ignores its encryption, so
  only this crate checks that one's passwords).
* `tests/encrypt.rs`: every fixture with user, owner, empty and wrong
  passwords (`NeedsPassword { wrong }`), permissions, reported methods,
  decoded content, Info strings, an annotation string and metadata, graph
  equal to the plain file; unlock by saving; AES-256 and AES-128 output in
  three save modes reopened with each password and refused with wrong ones,
  with no plain content, string or metadata left in the bytes; empty user
  passwords, Unicode passwords, plain metadata, re-encryption after edits,
  merge of encrypted sources, determinism, too few random bytes, passwords
  hidden from `Debug`; and byte flips in `/O`, `/U`, `/OE`, `/UE`, `/Perms`
  and ciphertext plus truncations, which never panic.
* `tests/text.rs`: each sample line (DejaVu Sans and Caladea TrueType,
  Inter CFF and CID-keyed CFF, Devanagari and CJK subsets, three standard
  fonts) is read back by a decoder in the test: `ToUnicode` gives the
  original text and `/W` plus the `TJ` numbers put every glyph where the
  layout put it (within 0.01/1000 em). Subsets re-parse, keep each used
  glyph's advance through `/CIDToGIDMap`, carry a valid tag and Symbolic
  flags; ligatures, empty-text cluster glyphs and `ActualText`; run options
  in the content; errors for bad fonts, sizes, glyph ids, pages and handles
  from other documents; fonts carried by extract, merge and encrypted
  saves; damaged fonts never panic.
* `tests/outline.rs`: `outline.pdf` (from `tests/oracle/make_outline.py`)
  names destinations every way: explicit arrays, catalog `/Dests`, a name
  tree with `/Limits`, a destination dictionary, `/GoTo` and `/URI`
  actions, plus a dangling page and a loop. The renderer's outline dump
  reads the same tree (it leaves two of the indirect names unresolved).
  Writing round trips, `/Count` values, removal, Unicode titles, odd view
  values, depth limits, remap rules, extract and merge carrying (the
  written outlines were also read by the renderer), and damaged trees.
* `tests/form.rs`: field listing for the stage 1 form fixture and a built
  form (parent field, check box, radio group, rotated appearance, hidden
  widget, link); flattening places appearances by the 12.5.5 rule, keeps
  other annotations and removes the form; damaged field trees.
* `tests/dump.rs` adds 22 cases for `compare_rasters.py`: written
  encrypted files (opened with `-upw` and `-opw`, refused without or with a
  wrong password unless the user password is empty, rendered like their
  source), unlocked fixtures, text lines compared with PIL drawing the same
  characters at the same positions (advances and pair kerning from the
  image library's font engine) and with the renderer's text extraction, a text-features page (ligature, ActualText,
  render modes, colours, opacity, rotation, rise), flattened forms rendered
  like the unflattened forms, and an extract with an outline.
* `tests/fuzz.rs` also mutates the two encrypted fixtures that open
  without a password and the outline fixture, and exercises outlines,
  forms, standard-font text and AES-128 saving on every case (90 seconds in
  release ran clean).

### Known gaps

* No complex-script shaping yet: `layout_text` maps characters one to one
  (Devanagari reordering and conjuncts, Arabic joining and the like need
  `Font::shape`, which will slot into `simple_layout`).
* SASLprep is partial (no NFKC or prohibited-character checks).
* Only the standard security handler; public-key handlers give
  `Error::Encrypted`. RC4 and R5 are read but never written.
* Standard fonts: Symbol and ZapfDingbats are not offered.
* Forms: no filling or appearance generation, only listing and flattening
  of stored appearances.
* Outlines: actions other than `/GoTo` and `/URI` (`/GoToR`, JavaScript,
  named actions) are read as items with no target and are not written
  back.

## Tests

* Unit tests per module: lexer edge cases (odd numbers, string escapes, names),
  every filter against known answers (ISO 32000 LZW example, ASCII85), predictor
  round trips, text-string encodings.
* Fixtures (`tests/data`, 212 KB in all with the stage 2 files) come from
  `tests/oracle/make_fixtures.py`, which has its own LZW, PNG/TIFF predictor and
  run-length encoders, plus PIL and ImageMagick for image-made files and JPEGs.
  They cover a classic table, an xref stream with an object stream, an
  incremental update (replaced and freed objects), hybrid files (stream-only
  objects absent from the table, or listed as free), wrong offsets, no xref,
  a table numbered from 1, junk before the header, pages with no tree, three
  kinds of wrong `/Length`, one page per filter and predictor combination (19)
  plus RGB images with PNG 15 and TIFF 2 predictors, a nested tree with every
  inheritable attribute, a looping tree, an encrypted file, and two real files
  from the Tools test data. Every page's content is a formula, so tests compare
  decoded content byte for byte.
* Stage 2 fixtures: `enc_*.pdf` (`make_encrypted.py`), `outline.pdf`
  (`make_outline.py`), and two font subsets made by the ignored test
  `make_text_fonts` in `tests/text.rs` from fonts on a development machine:
  `noto-sans-devanagari-subset.ttf` (Noto Sans Devanagari 2.006 Regular,
  unhinted: SIL Open Font License 1.1, copyright 2022 The Noto Project
  Authors, full text in `OFL-NotoSansDevanagari.txt`) and
  `wqy-zenhei-subset.ttf` (WenQuanYi Zen Hei: GPL 2 with the font embedding
  exception). The other text tests use the font
  crate's fixtures (`crates/font/tests/data`, licences in its README).
* `tests/load.rs`: loading, boxes, rotation, repair modes, filters, inheritance.
* `tests/roundtrip.rs`: every fixture in five save modes; reload must not need
  repair, the object graph must be isomorphic (raw stream bytes in plain mode,
  decoded bytes otherwise), output is byte-deterministic and a second save of
  the reloaded file gives the same bytes.
* `tests/edit.rs`: reorder, delete, duplicate, move, rotate, boxes, merge,
  extract, links to dropped pages, `add_content`, JPEG and pixel images with
  soft masks, n-up with Form XObjects, Info, blank pages, stream dedupe.
* `tests/dump.rs` with `TOOLS_PDF_DUMP=dir` writes round trips and edits;
  `tests/oracle/compare_rasters.py dir` renders them and their sources at
  20 dpi and compares them (same pages, pages turned, reordered or
  concatenated). All 60 comparable cases matched; 6 (drawn images, n-up,
  the looping tree, the text-features page and the unflattened form) were
  only rendered and checked by eye. The script wrote
  `tests/oracle/raster_digests.txt` (page counts and raster digests), whose
  page counts `cargo test` checks. Files the renderer could not read itself
  are compared with intact equivalents (`repair_reference.pdf`,
  `wrong_length_reference.pdf`).
* `tests/fuzz.rs`: random flips, truncations, deletions, splices and token
  insertions of every fixture (4 seconds by default, `TOOLS_PDF_FUZZ_SECS` for
  more; 250,000 files ran clean in a 150-second release run), every truncation
  of three small files, and pathological files (200,000-deep nesting, a
  double-Flate bomb against a 4 MB limit, reference loops, a looping `/Prev`,
  a self-referencing object stream, huge xref sections and images, 200,000
  objects). Each case loads, reads every page, parses content, edits, merges
  and saves in three modes; a panic or a case over 20 seconds fails.
