/* Development oracle: dumps every glyph of a Type 1 font (name, advance,
 * control box and outline in font units) using an independent rasterizer
 * library, in the format read by tests/type1.rs. Not used by `cargo test`;
 * build with
 *   cc t1dump.c $(pkg-config --cflags --libs freetype2) -o t1dump
 * and run `t1dump font.pfb [paths: 0 or 1] > dump.txt`. */
#include <ft2build.h>
#include FT_FREETYPE_H
#include FT_OUTLINE_H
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
  int paths = argc > 2 ? atoi(argv[2]) : 1;
  if (FT_Init_FreeType(&lib) || FT_New_Face(lib, argv[1], 0, &face)) return 1;
  printf("F %ld %d %s\n", face->num_glyphs, face->units_per_EM, FT_Get_Postscript_Name(face));
  FT_Outline_Funcs f = { move_to, line_to, conic_to, cubic_to, 0, 0 };
  for (long g = 0; g < face->num_glyphs; g++) {
    char name[128];
    FT_Get_Glyph_Name(face, g, name, sizeof name);
    if (FT_Load_Glyph(face, g, FT_LOAD_NO_SCALE | FT_LOAD_NO_HINTING | FT_LOAD_NO_BITMAP)) {
      printf("G %s ERR\n", name); continue;
    }
    FT_GlyphSlot s = face->glyph;
    FT_BBox cb; FT_Outline_Get_CBox(&s->outline, &cb);
    printf("G %s %ld %ld %ld %ld %ld |", name, s->metrics.horiAdvance, cb.xMin, cb.yMin, cb.xMax, cb.yMax);
    if (paths) FT_Outline_Decompose(&s->outline, &f, 0);
    printf("\n");
  }
  return 0;
}
