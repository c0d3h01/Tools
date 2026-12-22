# Test fonts

Fonts used by the tests in `crates/font/tests`. Each one is under a licence
that allows redistribution, and each licence (its text, or for Noto Sans
Devanagari a notice naming it) is also in the font's own `name` table (name
ID 13), which the subsets keep. The full licence of Noto Sans Devanagari is
in `OFL-NotoSansDevanagari.txt`.

| File | What | Licence |
| --- | --- | --- |
| `caladea-regular.ttf` | Caladea Regular 1.001, unmodified. TrueType outlines with many composite glyphs, hinting tables, `GSUB` and `GPOS`. | SIL Open Font License 1.1. Copyright 2012 The Caladea Project Authors. No Reserved Font Name. |
| `dejavu-sans-subset.ttf` | A subset of DejaVu Sans 2.37 (367 glyphs: ASCII, Latin-1, Latin Extended-A, some Greek and Cyrillic), glyphs renumbered, hinting removed, `kern` table kept. Made by this crate. | Bitstream Vera Fonts licence with DejaVu changes in the public domain. Modified versions may be shipped if they are not named "Bitstream" or "Vera"; this one keeps the name DejaVu Sans. |
| `inter-subset.otf` | A subset of Inter Regular 4.000 (338 glyphs, same character set as above): name-keyed CFF with subroutines. Made by this crate. | SIL Open Font License 1.1. Copyright 2016 The Inter Project Authors. No Reserved Font Name. |
| `inter-subset-cid.otf` | A subset of Inter Regular 4.000 (26 glyphs for "Hello, world! 0123456789 ÀÉÎõü"): CID-keyed CFF. Made by this crate. | As above. |
| `dejavu-sans-shaping.ttf` | A subset of DejaVu Sans 2.37 for the shaping tests: glyph ids kept (919 of 6116 glyphs keep their outlines: Latin, Cyrillic basics, Arabic and every glyph the shaping cases produce), hinting removed, `kern` kept, `GSUB`, `GPOS` and `GDEF` copied unchanged. Made by this crate. | As `dejavu-sans-subset.ttf`. |
| `noto-sans-devanagari.ttf` | A subset of Noto Sans Devanagari 2.006 Regular (the unhinted static TrueType file `unhinted/ttf/NotoSansDevanagari-Regular.ttf` from the Noto project's 2.006 release) for the shaping tests: glyph ids kept (314 of 845 glyphs keep their outlines: the space, digits and punctuation the font has in ASCII, Devanagari, Vedic Extensions, Devanagari Extended and every glyph the shaping cases produce), `GSUB`, `GPOS` and `GDEF` copied unchanged. The original has no hinting or `kern` table. Made by this crate. | SIL Open Font License 1.1, full text in `OFL-NotoSansDevanagari.txt`. Copyright 2022 The Noto Project Authors. No Reserved Font Name. |

## Reference dumps

Each `*.dump.txt` file was written by `tests/oracle/ftdump.c`, a small
program built against an independent rasterizer library, so the tests
compare this crate's results with another implementation. Lines:

- `F glyphs units_per_em ascender descender postscript_name`
- `B x_min y_min x_max y_max` (from `head`)
- `G gid advance bearing_x cbox_x_min cbox_y_min cbox_x_max cbox_y_max | path`
  where the path is `M x y`, `L x y`, `Q x1 y1 x y` and `C x1 y1 x2 y2 x y`
  in font units
- `K left right value` for nonzero kerning between the glyphs of
  `AVTWYLPFaeoyvw.,`
- `U codepoint gid` for each cmap entry

`caladea-regular.dump.txt` keeps glyphs below 60 and every even glyph, to
stay small.

## Shaping results

`shaping-expected.txt` lists shaping cases, one per line, tab-separated:
the font file, options (`-` for none, or comma-separated `dir=rtl`,
`script=deva`, `lang=mr`, `feat=-liga`), the text (with `\u{XXXX}` escapes
for invisible characters) and the expected glyphs as
`glyph,cluster,x_advance,y_advance,x_offset,y_offset` in font units, in
visual order. The results were recorded from an independent shaping
implementation, run on the fixture fonts themselves, at development time;
for every case they are also identical to that implementation's results on
the full original fonts.

## Regenerating

The subsets come from fonts installed on a development machine:

```sh
cargo test -p tools-font --test make_fixtures -- --ignored
```

Noto Sans Devanagari is read from
`/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf`, or from the
path in `NOTO_SANS_DEVANAGARI`; use the 2.006 file named above, since
another version gives other glyph ids.

The shaping subsets keep every glyph that the cases in
`shaping-expected.txt` produce, so add new cases there (with an empty
result column) before regenerating, then record their results again.

The dumps need the rasterizer's development headers:

```sh
cc -O2 -o /tmp/ftdump tests/oracle/ftdump.c $(pkg-config --cflags --libs freetype2)
/tmp/ftdump tests/data/inter-subset.otf 0 > tests/data/inter-subset.dump.txt
```
