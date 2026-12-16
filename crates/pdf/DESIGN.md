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
| Embed JPEG (`embedJpg`) | images.ts, raster.ts, stamp.ts, office.ts | Covered: `embed_jpeg` (DCTDecode pass-through, SOF read here) |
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
| LZWDecode (`LZW`) | 9 to 12-bit codes, `/EarlyChange` 0 or 1 | no |
| ASCIIHexDecode (`AHx`) | yes, odd final digit padded, junk skipped | yes |
| ASCII85Decode (`A85`) | yes, `z`, partial final group, `~>` optional | yes |
| RunLengthDecode (`RL`) | yes | no |
| Predictors | PNG 10 to 15 (per-row tag), TIFF 2 (1/2/4/8/16 bits) with `/Colors /BitsPerComponent /Columns` | PNG Up |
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

* `embed_jpeg` reads SOFn (width, height, components, precision) and the Adobe
  APP14 marker itself, then stores the bytes unchanged with `DCTDecode`. Adobe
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

## Next stages

* **Encryption**: `Slot` loading has one place where a freshly parsed object
  leaves the parser (`Document::load_slot`). A `SecurityHandler` stored on the
  document will decrypt strings and stream data there with the object's number
  and generation; the writer gets an encrypt hook at the same place where it
  serialises each object. `Error::Encrypted` is what callers see until then.
* **Fonts and text**: needs `add_resource(page, Font, ...)` (present),
  `Stream::flate` (present) and the content serializer (present); the font
  crate will supply font programs and widths.
* **Outlines, named destinations and forms**: the object model, dictionary
  editing and the importer's reference map (`Importer::map`) are what remapping
  outline destinations and field trees needs.
* **Rendering**: needs `pages`, `PageInfo`, `decode_stream`, `content::parse` and
  `resolve`.

## Tests

* Unit tests per module: lexer edge cases (odd numbers, string escapes, names),
  every filter against known answers (ISO 32000 LZW example, ASCII85), predictor
  round trips, text-string encodings.
* Fixtures (`tests/data`, 136 KB in all) come from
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
  concatenated). All 40 comparable cases matched; 4 (drawn images, n-up and
the looping tree) were only rendered and checked by eye. The script wrote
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
