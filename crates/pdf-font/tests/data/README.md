# Test data

Fixtures used by the tests in `crates/pdf-font/tests`. Each one may be
redistributed under the licence given here.

| File | What | Licence |
| --- | --- | --- |
| `charter-regular.pfb` | Bitstream Charter Regular, a Type 1 font in PFB segments, unmodified (from the X11 Type 1 font set). | Bitstream licence, below. |
| `charter-regular.dump.txt` | Outlines of every glyph of the font above, written by `tests/oracle/t1dump.c` (see Reference dumps). | Data derived from the font. |
| `dejavu-sans-subset.ttf` | Copied from `crates/font/tests/data` (a subset of DejaVu Sans 2.37). | Bitstream Vera Fonts licence with the DejaVu changes in the public domain; see `crates/font/tests/data/README.md`. |
| `inter-subset.otf` | Copied from `crates/font/tests/data` (a subset of Inter Regular 4.000, name-keyed CFF). | SIL Open Font License 1.1. Copyright 2016 The Inter Project Authors. |
| `inter-subset-cid.otf` | Copied from `crates/font/tests/data` (CID-keyed CFF subset of Inter). | As above. |
| `gen-type1.pdf` | Text in Bitstream Charter, embedded as a Type 1 program with a WinAnsi encoding (accented letters are `seac` composites). | The embedded font: Bitstream licence. The rest: made for these tests, Apache-2.0. |
| `gen-standard.pdf` | Helvetica, Helvetica-Bold, Times-Italic and Courier, not embedded. | Made for these tests, Apache-2.0. |
| `gen-truetype.pdf` | Latin and Greek text in a TrueType subset of `dejavu-sans-subset.ttf`, one line rotated by 90 degrees. | Embedded font as for `dejavu-sans-subset.ttf`; the rest Apache-2.0. |
| `gen-cjk.pdf` | Japanese text in the non-embedded `HeiseiMin-W3` font with the predefined `UniJIS-UCS2-H` CMap. | Made for these tests, Apache-2.0. |
| `site-sample.pdf`, `site-form.pdf` | The site's own test documents (`testdata/sample.pdf` and `testdata/form.pdf`), standard fonts with WinAnsi encoding. | Part of this project, Apache-2.0. |
| `*.txt` | The text a separate PDF reader extracted from the PDF of the same name (see Regenerating). `gen-cjk.pdf` has none: that reader needs the Adobe-Japan1 data to read it; the test states the expected text instead. | Data derived from the PDFs. |

## Bitstream licence

The notice that comes with Bitstream Charter, kept intact as it asks:

> (c) Copyright 1989-1992, Bitstream Inc., Cambridge, MA.
>
> You are hereby granted permission under all Bitstream propriety rights
> to use, copy, modify, sublicense, sell, and redistribute the 4 Bitstream
> Charter (r) Type 1 outline fonts and the 4 Courier Type 1 outline fonts
> for any purpose and without restriction; provided, that this notice is
> left intact on all copies of such fonts and that Bitstream's trademark is
> acknowledged as shown below on all unmodified copies of the 4 Charter
> Type 1 fonts.
>
> BITSTREAM CHARTER is a registered trademark of Bitstream Inc.

## Reference dumps

`charter-regular.dump.txt` was written by `tests/oracle/t1dump.c`, a small
program built against an independent rasterizer library, unscaled and
unhinted. Lines:

- `F glyphs units_per_em postscript_name`
- `G name advance x_min y_min x_max y_max | path`, the path as `M x y`,
  `L x y`, `Q x1 y1 x y` and `C x1 y1 x2 y2 x y` in font units, each
  contour closed by a line back to its start.

During development the same program was run over every Type 1 font on the
machine (26 fonts, including fonts with flex, hint replacement, `seac`,
zero-length segments and two multiple-master fonts); the ignored test
`system_fonts_match_reference_outlines` in `tests/type1.rs` repeats that
comparison for a directory given in `TOOLS_T1_DIR`. All glyphs matched
within one unit, apart from one glyph of one multiple-master font that
differs by the rounding of blended coordinates.

The 258 standard Macintosh glyph names used for `post` tables (in
`src/data/names.rs`) were checked the same way against a TrueType font
with a version 2 `post` table: every standard name maps to the glyph that
the font's Unicode `cmap` gives for that name.

## Regenerating

The generated tables in `src/data` (glyph list, encodings, standard-14
widths, CFF standard strings):

```sh
python3 tests/oracle/gen_tables.py
```

The PDFs and their texts (needs the Python packages the script imports, the
Bitstream Charter `.afm` and `.pfb` files, and a command-line PDF text
extractor):

```sh
python3 tests/oracle/gen_pdfs.py /usr/share/fonts/X11/Type1
for f in tests/data/gen-type1 tests/data/gen-standard tests/data/gen-truetype tests/data/site-sample tests/data/site-form; do
  pdftotext -enc UTF-8 "$f.pdf" "$f.txt"
done
```

The Type 1 dump:

```sh
cc -O2 -o /tmp/t1dump tests/oracle/t1dump.c $(pkg-config --cflags --libs freetype2)
/tmp/t1dump tests/data/charter-regular.pfb > tests/data/charter-regular.dump.txt
```
