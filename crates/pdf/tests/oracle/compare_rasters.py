#!/usr/bin/env python3
"""Compares rasters of edited files with rasters of their sources.

Development check only; `cargo test` never runs it. Usage:

    TOOLS_PDF_DUMP=/tmp/pdfdump cargo test -p tools-pdf --test dump
    python3 compare_rasters.py /tmp/pdfdump

Needs poppler's pdftoppm and PIL. Every page is rendered at 20 dpi in grey.
For each case in the manifest:

  same:SRC          every page matches SRC's page
  rotate:SRC:DEG    every page matches SRC's page turned clockwise by DEG
  pages:SRC:i,j,..  page k matches SRC's page i_k
  concat:A,B,..     the pages of A, then B, ...
  new               nothing to compare; only rendered and digested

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


def render(path):
    with tempfile.TemporaryDirectory() as tmp:
        r = subprocess.run(["pdftoppm", "-r", DPI, "-gray", path, os.path.join(tmp, "p")], capture_output=True)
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


def main(dump):
    cache = {}

    def src(name):
        if name not in cache:
            cache[name] = render(os.path.join(DATA, name))
        return cache[name]

    failures = 0
    lines = ["# name pages md5 result (written by compare_rasters.py)"]
    for line in open(os.path.join(dump, "manifest.txt")):
        name, check = line.split()
        pages = render(os.path.join(dump, name))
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
        else:
            want = None
        result = "rendered"
        if want is not None:
            if len(want) != len(pages):
                result = f"FAIL page count {len(pages)} != {len(want)}"
            else:
                worst = max((diff(a, b) for a, b in zip(pages, want)), default=0.0)
                result = "ok" if worst < 2.0 else f"FAIL mean diff {worst:.2f}"
        if result.startswith("FAIL"):
            failures += 1
        print(f"{name:32} {len(pages):3} {result}")
        lines.append(f"{name} {len(pages)} {md5} {result.replace(' ', '_')}")
    with open(os.path.join(HERE, "raster_digests.txt"), "w") as f:
        f.write("\n".join(lines) + "\n")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main(sys.argv[1])
