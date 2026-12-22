#!/usr/bin/env python3
"""Writes the PDF fixtures in tests/data that come from a separate PDF writer.

Needs the Python PDF library imported below and, for the Type 1 font, the Bitstream
Charter AFM and PFB files (shipped with X11's Type 1 fonts). Run from the
crate directory:

    python3 tests/oracle/gen_pdfs.py /usr/share/fonts/X11/Type1

Then refresh the expected texts with a separate PDF reader:

    for f in tests/data/*.pdf; do pdftotext -enc UTF-8 "$f" "${f%.pdf}.txt"; done
"""

import os
import sys

from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.cidfonts import UnicodeCIDFont
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.pdfgen import canvas

DATA = os.path.join(os.path.dirname(__file__), "..", "data")
T1_DIR = sys.argv[1] if len(sys.argv) > 1 else "/usr/share/fonts/X11/Type1"


def out(name):
    c = canvas.Canvas(os.path.join(DATA, name), pagesize=(400, 300), invariant=1, pageCompression=1)
    return c


# Embedded Type 1 (Bitstream Charter), accents drawn with seac.
face = pdfmetrics.EmbeddedType1Face(os.path.join(T1_DIR, "c0648bt_.afm"), os.path.join(T1_DIR, "c0648bt_.pfb"))
pdfmetrics.registerTypeFace(face)
pdfmetrics.registerFont(pdfmetrics.Font("Charter", face.name, "WinAnsiEncoding"))
c = out("gen-type1.pdf")
c.setFont("Charter", 14)
c.drawString(20, 250, "Charter: Résumé, naïve café.")
c.drawString(20, 220, "Quick brown fox, 1234567890!")
c.showPage()
c.save()

# The standard fonts, not embedded. (Symbol and ZapfDingbats are tested with
# PDFs the tests build, because this writer substitutes fonts for them.)
c = out("gen-standard.pdf")
y = 270
for font, text in [
    ("Helvetica", "Helvetica plain text"),
    ("Helvetica-Bold", "Helvetica bold text"),
    ("Times-Italic", "Times italic text"),
    ("Courier", "Courier fixed text"),
]:
    c.setFont(font, 12)
    c.drawString(20, y, text)
    y -= 20
c.showPage()
c.save()

# A TrueType subset (DejaVu Sans), with Latin, Greek and Cyrillic.
pdfmetrics.registerFont(TTFont("DejaVu", os.path.join(DATA, "dejavu-sans-subset.ttf")))
c = out("gen-truetype.pdf")
c.setFont("DejaVu", 12)
c.drawString(20, 250, "TrueType: Ångström, ΑΒΓ αβγ.")
c.saveState()
c.translate(200, 150)
c.rotate(90)
c.drawString(0, 0, "Rotated line")
c.restoreState()
c.showPage()
c.save()

# A predefined CJK CMap font, not embedded.
pdfmetrics.registerFont(UnicodeCIDFont("HeiseiMin-W3"))
c = out("gen-cjk.pdf")
c.setFont("HeiseiMin-W3", 16)
c.drawString(20, 250, "日本語のテキスト")
c.drawString(20, 220, "ABC 123")
c.showPage()
c.save()
