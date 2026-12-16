#!/usr/bin/env python3
"""Compares rasters of edited files with rasters of their sources.

Development check only; `cargo test` never runs it. Usage:

    TOOLS_PDF_DUMP=/tmp/pdfdump cargo test -p tools-pdf --test dump
    python3 compare_rasters.py /tmp/pdfdump

Needs poppler's pdftoppm and PIL. Every page is rendered at 20 dpi in grey.
For each case in the manifest:

  same:SRC          every page matches SRC's page (SRC is a fixture, or a
                    file in the dump directory)
  rotate:SRC:DEG    every page matches SRC's page turned clockwise by DEG
  pages:SRC:i,j,..  page k matches SRC's page i_k
  concat:A,B,..     the pages of A, then B, ...
  new               nothing to compare; only rendered and digested

  text:FONT:INDEX    one line of text (size 24 at x 10, baseline 16 points
                    above the bottom), compared at 72 dpi with the same line
                    drawn by PIL from FONT (a path relative to the crate, or
                    std:NAME, drawn with the metric-compatible Liberation
                    font) with its basic layout; t=HEX gives the text

Any check may add `t=HEX` (UTF-8 in hex): pdftotext must find that text
(whitespace ignored).

A check may be followed by `upw=HEX opw=HEX` (UTF-8 passwords in hex). The
file is then rendered with the user password (none when it is empty), must
render the same with the owner password, and must be refused with a wrong
password unless the user password is empty.

Pages match when the mean absolute difference (after a blur of two pixels, best
of one-pixel shifts) is under 2 grey levels. The
script writes raster_digests.txt next to itself: name, page count, the MD5
of the rendered pages and the result. Exits non-zero on any mismatch.
"""
import hashlib
import os
import subprocess
import sys
import tempfile

from PIL import Image, ImageChops, ImageFilter

HERE = os.path.dirname(os.path.abspath(__file__))
DATA = os.path.join(HERE, "..", "data")
DPI = "20"


def render(path, *args, dpi=DPI):
    with tempfile.TemporaryDirectory() as tmp:
        r = subprocess.run(["pdftoppm", "-r", dpi, "-gray", *args, path, os.path.join(tmp, "p")], capture_output=True)
        if r.returncode != 0:
            raise RuntimeError(f"{path}: {r.stderr.decode(errors='replace')}")
        files = sorted(os.listdir(tmp), key=lambda f: int(f.rsplit("-", 1)[1].split(".")[0]))
        return [Image.open(os.path.join(tmp, f)).copy() for f in files]


def diff(a, b):
    """Mean grey-level difference, after a slight blur and allowing a shift
    of one pixel: a page rendered turned and a rendering turned afterwards
    differ in anti-aliasing and rounding, not in content."""
    if abs(a.size[0] - b.size[0]) > 1 or abs(a.size[1] - b.size[1]) > 1:
        return 999.0
    a = a.filter(ImageFilter.GaussianBlur(2))
    b = b.filter(ImageFilter.GaussianBlur(2))
    best = 999.0
    for dx in (-1, 0, 1):
        for dy in (-1, 0, 1):
            moved = ImageChops.offset(b, dx, dy).crop((0, 0) + a.size)
            h = ImageChops.difference(a, moved).histogram()
            best = min(best, sum(i * n for i, n in enumerate(h)) / (a.size[0] * a.size[1]))
    return best


# Mean grey difference allowed for a line of text (see text_diff).
TEXT_LIMIT = 12.0
CRATE = os.path.join(HERE, "..", "..")
LIBERATION = {
    "Helvetica": "Liberation Sans",
    "Helvetica-Bold": "Liberation Sans:bold",
    "Times-Roman": "Liberation Serif",
    "Courier": "Liberation Mono",
    "Courier-Bold": "Liberation Mono:bold",
}


def pil_text(spec, size_px, text):
    """The line drawn by PIL: each character at its exact position, from
    FreeType's advances and pair kerning read at 1000 pixels per em (none
    for the standard fonts, which have no kerning in PDF), drawn
    at four times the size and scaled down (PIL rounds positions to whole
    pixels)."""
    from PIL import ImageDraw, ImageFont
    font, index = spec.rsplit(":", 1)
    if font.startswith("std:"):
        path = subprocess.run(["fc-match", "-f", "%{file}", LIBERATION[font[4:]]], capture_output=True, text=True).stdout
    else:
        path = os.path.join(CRATE, font)
    k = 4
    metric = ImageFont.truetype(path, 1000, index=int(index), layout_engine=ImageFont.Layout.BASIC)
    kern = ImageFont.truetype(path, 1000, index=int(index), layout_engine=ImageFont.Layout.RAQM)
    draw_font = ImageFont.truetype(path, 24 * k, index=int(index), layout_engine=ImageFont.Layout.BASIC)
    img = Image.new("L", (size_px[0] * k, size_px[1] * k), 255)
    d = ImageDraw.Draw(img)
    x = 10.0
    for i, ch in enumerate(text):
        d.text((round(x * k), (size_px[1] - 16) * k), ch, font=draw_font, fill=0, anchor="ls")
        adv = metric.getlength(ch)
        if i + 1 < len(text) and font.startswith("std:") is False and max(ch, text[i + 1]) < "\u0590":
            # Pair kerning, from the shaper PIL has (alphabetic scripts only,
            # where shaping a pair changes nothing else).
            nxt = text[i + 1]
            adv += kern.getlength(ch + nxt) - kern.getlength(ch) - kern.getlength(nxt)
        x += adv * 24 / 1000
    return [img.resize(size_px, Image.LANCZOS)]


def text_diff(a, b):
    """For a line of text: the mean difference inside the box that holds
    the ink of either image (so the blank margin does not dilute it), after
    a slight blur, best of one-pixel shifts. Two rasterizers hint and
    anti-alias differently, so this stays above zero for the same text; a
    missing, extra or misplaced glyph moves it far more."""
    if a.size != b.size:
        return 999.0
    box = ImageChops.invert(ImageChops.darker(a, b)).getbbox()
    if box is None:
        return 0.0
    a = a.filter(ImageFilter.GaussianBlur(1)).crop(box)
    b = b.filter(ImageFilter.GaussianBlur(1))
    best = 999.0
    for dx in (-1, 0, 1):
        for dy in (-1, 0, 1):
            moved = ImageChops.offset(b, dx, dy).crop(box)
            h = ImageChops.difference(a, moved).histogram()
            best = min(best, sum(i * n for i, n in enumerate(h)) / (a.size[0] * a.size[1]))
    return best


def extracted(path, upw):
    args = ["pdftotext", "-enc", "UTF-8"] + (["-upw", upw] if upw else []) + [path, "-"]
    out = subprocess.run(args, capture_output=True).stdout.decode("utf-8", "replace")
    return "".join(out.split())


def main(dump):
    cache = {}

    def src(name):
        # A file the dump wrote itself (listed earlier) or a fixture.
        if name not in cache:
            here = os.path.join(dump, name)
            cache[name] = render(here if os.path.exists(here) else os.path.join(DATA, name))
        return cache[name]

    failures = 0
    lines = ["# name pages md5 result (written by compare_rasters.py)"]
    for line in open(os.path.join(dump, "manifest.txt")):
        name, check, *extra = line.split()
        extra = dict(e.split("=", 1) for e in extra)
        path = os.path.join(dump, name)
        pw_problem = None
        if "upw" in extra:
            upw = bytes.fromhex(extra["upw"]).decode()
            opw = bytes.fromhex(extra["opw"]).decode()
            pages = render(path, *(("-upw", upw) if upw else ()))
            as_owner = render(path, "-opw", opw)
            if [p.tobytes() for p in as_owner] != [p.tobytes() for p in pages]:
                pw_problem = "FAIL owner password renders differently"
            try:
                render(path, "-upw", "wrong", "-opw", "wrong")
                if upw:
                    pw_problem = "FAIL opens with a wrong password"
            except RuntimeError:
                pass
            try:
                render(path)
                if upw:
                    pw_problem = "FAIL opens without a password"
            except RuntimeError:
                pass
        elif check.startswith("text:"):
            pages = render(path, dpi="72")
        else:
            pages = render(path)
        md5 = hashlib.md5(b"".join(p.tobytes() for p in pages)).hexdigest()
        kind, _, arg = check.partition(":")
        if kind == "same":
            want = src(arg)
        elif kind == "rotate":
            s, deg = arg.split(":")
            want = [p.rotate(-int(deg), expand=True) for p in src(s)]
        elif kind == "pages":
            s, idx = arg.split(":")
            want = [src(s)[int(i)] for i in idx.split(",")]
        elif kind == "concat":
            want = [p for s in arg.split(",") for p in src(s)]
        elif kind == "text":
            want = pil_text(arg, pages[0].size, bytes.fromhex(extra["t"]).decode())
        else:
            want = None
        result = "rendered"
        if want is not None:
            if len(want) != len(pages):
                result = f"FAIL page count {len(pages)} != {len(want)}"
            else:
                measure, limit = (text_diff, TEXT_LIMIT) if kind == "text" else (diff, 2.0)
                worst = max((measure(a, b) for a, b in zip(pages, want)), default=0.0)
                result = "ok" if worst < limit else f"FAIL mean diff {worst:.2f}"
        if pw_problem:
            result = pw_problem
        if "t" in extra:
            upw = bytes.fromhex(extra["upw"]).decode() if "upw" in extra else ""
            want_text = "".join(bytes.fromhex(extra["t"]).decode().split())
            got = extracted(path, upw)
            if want_text not in got:
                result = "FAIL extracted text " + repr(got)[:80].replace(" ", "_")
        if result.startswith("FAIL"):
            failures += 1
        print(f"{name:32} {len(pages):3} {result}")
        lines.append(f"{name} {len(pages)} {md5} {result.replace(' ', '_')}")
    with open(os.path.join(HERE, "raster_digests.txt"), "w") as f:
        f.write("\n".join(lines) + "\n")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main(sys.argv[1])
