/* Development oracle: dumps glyph metrics, outlines and the cmap of a font
 * using an independent rasterizer library, in the text format read by
 * tests/common/mod.rs. Not used by `cargo test`; build with
 *   cc ftdump.c $(pkg-config --cflags --libs freetype2) -o ftdump
 * and run `ftdump font.ttf [face-index] > dump.txt`. */
#include <ft2build.h>
#include FT_FREETYPE_H
#include FT_OUTLINE_H
#include FT_SFNT_NAMES_H
#include <stdio.h>
#include <stdlib.h>

static int move_to(const FT_Vector *to, void *u) { printf(" M %ld %ld", to->x, to->y); return 0; }
static int line_to(const FT_Vector *to, void *u) { printf(" L %ld %ld", to->x, to->y); return 0; }
static int conic_to(const FT_Vector *c, const FT_Vector *to, void *u) {
  printf(" Q %ld %ld %ld %ld", c->x, c->y, to->x, to->y); return 0; }
static int cubic_to(const FT_Vector *c1, const FT_Vector *c2, const FT_Vector *to, void *u) {
  printf(" C %ld %ld %ld %ld %ld %ld", c1->x, c1->y, c2->x, c2->y, to->x, to->y); return 0; }

int main(int argc, char **argv) {
  FT_Library lib; FT_Face face;
  if (argc < 2) return 2;
  long index = argc > 2 ? atol(argv[2]) : 0;
  if (FT_Init_FreeType(&lib) || FT_New_Face(lib, argv[1], index, &face)) return 1;
  printf("F %ld %d %d %d %s\n", face->num_glyphs, face->units_per_EM, face->ascender, face->descender,
         FT_Get_Postscript_Name(face) ? FT_Get_Postscript_Name(face) : "-");
  printf("B %ld %ld %ld %ld\n", face->bbox.xMin, face->bbox.yMin, face->bbox.xMax, face->bbox.yMax);
  FT_Outline_Funcs f = { move_to, line_to, conic_to, cubic_to, 0, 0 };
  for (long g = 0; g < face->num_glyphs; g++) {
    if (FT_Load_Glyph(face, g, FT_LOAD_NO_SCALE | FT_LOAD_NO_HINTING | FT_LOAD_NO_BITMAP)) {
      printf("G %ld ERR\n", g); continue;
    }
    FT_GlyphSlot s = face->glyph;
    FT_BBox cb; FT_Outline_Get_CBox(&s->outline, &cb);
    printf("G %ld %ld %ld %ld %ld %ld %ld |", g, s->metrics.horiAdvance, s->metrics.horiBearingX,
           cb.xMin, cb.yMin, cb.xMax, cb.yMax);
    if (s->format == FT_GLYPH_FORMAT_OUTLINE) FT_Outline_Decompose(&s->outline, &f, 0);
    printf("\n");
  }
  const char *kc = "AVTWYLPFaeoyvw.,";
  for (const char *l = kc; *l; l++) for (const char *r = kc; *r; r++) {
    FT_UInt a = FT_Get_Char_Index(face, *l), b = FT_Get_Char_Index(face, *r);
    FT_Vector k;
    if (a && b && !FT_Get_Kerning(face, a, b, FT_KERNING_UNSCALED, &k) && k.x)
      printf("K %u %u %ld\n", a, b, k.x);
  }
  FT_UInt gi; FT_ULong c = FT_Get_First_Char(face, &gi);
  while (gi != 0) { printf("U %lu %u\n", c, gi); c = FT_Get_Next_Char(face, c, &gi); }
  return 0;
}
