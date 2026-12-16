# Test fonts

Fonts used by the tests in `crates/font/tests`. Each one is under a licence
that allows redistribution, and each licence text is also in the font's own
`name` table (name ID 13), which the subsets keep.

| File | What | Licence |
| --- | --- | --- |
| `caladea-regular.ttf` | Caladea Regular 1.001, unmodified. TrueType outlines with many composite glyphs, hinting tables, `GSUB` and `GPOS`. | SIL Open Font License 1.1. Copyright 2012 The Caladea Project Authors. No Reserved Font Name. |
| `dejavu-sans-subset.ttf` | A subset of DejaVu Sans 2.37 (367 glyphs: ASCII, Latin-1, Latin Extended-A, some Greek and Cyrillic), glyphs renumbered, hinting removed, `kern` table kept. Made by this crate. | Bitstream Vera Fonts licence with DejaVu changes in the public domain. Modified versions may be shipped if they are not named "Bitstream" or "Vera"; this one keeps the name DejaVu Sans. |
| `inter-subset.otf` | A subset of Inter Regular 4.000 (338 glyphs, same character set as above): name-keyed CFF with subroutines. Made by this crate. | SIL Open Font License 1.1. Copyright 2016 The Inter Project Authors. No Reserved Font Name. |
| `inter-subset-cid.otf` | A subset of Inter Regular 4.000 (26 glyphs for "Hello, world! 0123456789 ÀÉÎõü"): CID-keyed CFF. Made by this crate. | As above. |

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

## Regenerating

The subsets come from fonts installed on a development machine:

```sh
cargo test -p tools-font --test make_fixtures -- --ignored
```

The dumps need the rasterizer's development headers:

```sh
cc -O2 -o /tmp/ftdump tests/oracle/ftdump.c $(pkg-config --cflags --libs freetype2)
/tmp/ftdump tests/data/inter-subset.otf 0 > tests/data/inter-subset.dump.txt
```
