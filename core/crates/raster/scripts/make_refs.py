#!/usr/bin/env python3
"""Developer tool: turn tests/data/scenes.txt into PDF files and render them
with a reference PDF rasterizer (pdftoppm, 72 dpi, anti-aliased) into
tests/data/<scene>.png. The PNGs are committed; cargo test never runs this.

Usage: python3 scripts/make_refs.py [output-dir-for-pdfs]
"""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
DATA = os.path.join(HERE, "..", "tests", "data")


def image_bytes(name):
    """The built-in test images; tests/golden.rs makes the same pixels."""
    if name == "checker":
        out = bytearray()
        for y in range(8):
            for x in range(8):
                out += bytes((230, 40, 40)) if (x + y) % 2 == 0 else bytes((30, 60, 200))
        return 8, 8, out, None
    if name in ("ramp", "smasked"):
        out = bytearray()
        mask = bytearray()
        for y in range(48):
            for x in range(64):
                out += bytes((x * 4, y * 5, 128))
                mask.append(x * 4)
        return 64, 48, out, (mask if name == "smasked" else None)
    raise ValueError(name)


def glyph_bits():
    rows = bytearray()
    for y in range(16):
        bits = 0
        for x in range(16):
            inside = (x - 7.5) ** 2 + (y - 7.5) ** 2 < 49 and not (5 <= x <= 10 and 5 <= y <= 10)
            bit = 0 if inside else 1
            bits = (bits << 1) | bit
        rows += bits.to_bytes(2, "big")
    return 16, 16, rows


def tokenize(text):
    toks = []
    for line in text.splitlines():
        line = line.split("%", 1)[0]
        line = line.replace("[", " [ ").replace("]", " ] ")
        toks += line.split()
    return toks


def parse_scenes(path):
    scenes = []
    cur = None
    with open(path) as f:
        for line in f:
            if line.startswith("==="):
                parts = line.split()
                cur = [parts[1], int(parts[2]), int(parts[3]), ""]
                scenes.append(cur)
            elif cur is not None:
                cur[3] += line
    return scenes


class Pdf:
    def __init__(self):
        self.objs = []
        self.res = {"ExtGState": {}, "Shading": {}, "XObject": {}}

    def add(self, body):
        self.objs.append(body)
        return len(self.objs)

    def stream(self, dict_body, data):
        if isinstance(data, str):
            data = data.encode("latin-1")
        return self.add(b"<< " + dict_body.encode() + b" /Length %d >>\nstream\n" % len(data) + data + b"\nendstream")

    def name(self, kind, prefix, obj):
        n = "%s%d" % (prefix, len(self.res[kind]))
        self.res[kind][n] = obj
        return n


def compile_tokens(pdf, toks, w, h):
    out = []
    ops = []
    i = 0
    while i < len(toks):
        t = toks[i]
        i += 1
        if t in ("begingroup", "beginsmask"):
            depth = 1
            j = i
            while depth:
                if toks[j] in ("begingroup", "beginsmask"):
                    depth += 1
                elif toks[j] in ("endgroup", "endsmask"):
                    depth -= 1
                j += 1
            inner = compile_tokens(pdf, toks[i:j - 1], w, h)
            i = j
            if t == "begingroup":
                iso, ko = ops[-2], ops[-1]
                ops = ops[:-2]
                out += ops
                ops = []
                grp = "/Group << /S /Transparency /I %s /K %s >>" % (
                    "true" if iso == "1" else "false", "true" if ko == "1" else "false")
                fm = pdf.stream("/Type /XObject /Subtype /Form /BBox [0 0 %d %d] %s /Resources 1 0 R" % (w, h, grp), inner)
                out.append("/%s Do" % pdf.name("XObject", "Fm", fm))
            else:
                r, g, b = ops[-3:]
                ops = ops[:-3]
                out += ops
                ops = []
                grp = "/Group << /S /Transparency /CS /DeviceRGB >>"
                fm = pdf.stream("/Type /XObject /Subtype /Form /BBox [0 0 %d %d] %s /Resources 1 0 R" % (w, h, grp), inner)
                gs = pdf.add(("<< /Type /ExtGState /SMask << /S /Luminosity /G %d 0 R /BC [%s %s %s] >> >>" % (fm, r, g, b)).encode())
                out.append("/%s gs" % pdf.name("ExtGState", "GS", gs))
            continue
        if t in ("ca", "CA", "BM"):
            v = ops.pop()
            out += ops
            ops = []
            gs = pdf.add(("<< /Type /ExtGState /%s %s >>" % (t, v)).encode())
            out.append("/%s gs" % pdf.name("ExtGState", "GS", gs))
            continue
        if t in ("axial", "radial"):
            n = 12 if t == "axial" else 14
            a = ops[-n:]
            ops = ops[:-n]
            out += ops
            ops = []
            if t == "axial":
                coords, c0, c1, ext = a[0:4], a[4:7], a[7:10], a[10:12]
                typ = 2
            else:
                coords, c0, c1, ext = a[0:6], a[6:9], a[9:12], a[12:14]
                typ = 3
            ext = ["true" if e == "1" else "false" for e in ext]
            sh = pdf.add(("<< /ShadingType %d /ColorSpace /DeviceRGB /Coords [%s] /Extend [%s] "
                          "/Function << /FunctionType 2 /Domain [0 1] /C0 [%s] /C1 [%s] /N 1 >> >>"
                          % (typ, " ".join(coords), " ".join(ext), " ".join(c0), " ".join(c1))).encode())
            out.append("/%s sh" % pdf.name("Shading", "Sh", sh))
            continue
        if t == "img":
            nm = ops.pop()[1:]
            out += ops
            ops = []
            iw, ih, data, mask = image_bytes(nm)
            extra = ""
            if mask is not None:
                sm = pdf.stream("/Type /XObject /Subtype /Image /Width %d /Height %d /ColorSpace /DeviceGray /BitsPerComponent 8" % (iw, ih), bytes(mask))
                extra = " /SMask %d 0 R" % sm
            im = pdf.stream("/Type /XObject /Subtype /Image /Width %d /Height %d /ColorSpace /DeviceRGB /BitsPerComponent 8%s" % (iw, ih, extra), bytes(data))
            out.append("/%s Do" % pdf.name("XObject", "Im", im))
            continue
        if t == "imgmask":
            ops.pop()
            out += ops
            ops = []
            iw, ih, data = glyph_bits()
            im = pdf.stream("/Type /XObject /Subtype /Image /Width %d /Height %d /ImageMask true /BitsPerComponent 1" % (iw, ih), bytes(data))
            out.append("/%s Do" % pdf.name("XObject", "Im", im))
            continue
        ops.append(t)
        if not (t[0].isdigit() or t[0] in "-./[]"):
            out += ops
            ops = []
    out += ops
    return " ".join(out)


def build_pdf(w, h, content):
    pdf = Pdf()
    pdf.add(b"")  # 1: resources, filled in last
    body = compile_tokens(pdf, tokenize(content), w, h)
    cs = pdf.stream("", body)
    page = pdf.add(("<< /Type /Page /Parent %d 0 R /MediaBox [0 0 %d %d] /Contents %d 0 R /Resources 1 0 R >>" % (len(pdf.objs) + 2, w, h, cs)).encode())
    pages = pdf.add(("<< /Type /Pages /Kids [%d 0 R] /Count 1 >>" % page).encode())
    cat = pdf.add(("<< /Type /Catalog /Pages %d 0 R >>" % pages).encode())
    res = "<< "
    for kind, d in pdf.res.items():
        if d:
            res += "/%s << %s >> " % (kind, " ".join("/%s %d 0 R" % (k, v) for k, v in d.items()))
    res += ">>"
    pdf.objs[0] = res.encode()
    out = bytearray(b"%PDF-1.7\n")
    offs = []
    for n, o in enumerate(pdf.objs, 1):
        offs.append(len(out))
        out += b"%d 0 obj\n" % n + o + b"\nendobj\n"
    x = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(pdf.objs) + 1)
    for o in offs:
        out += b"%010d 00000 n \n" % o
    out += b"trailer\n<< /Size %d /Root %d 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(pdf.objs) + 1, cat, x)
    return bytes(out)


def main():
    pdf_dir = sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp()
    os.makedirs(pdf_dir, exist_ok=True)
    for name, w, h, content in parse_scenes(os.path.join(DATA, "scenes.txt")):
        path = os.path.join(pdf_dir, name + ".pdf")
        with open(path, "wb") as f:
            f.write(build_pdf(w, h, content))
        base = os.path.join(pdf_dir, name)
        subprocess.run(["pdftoppm", "-r", "72", "-png", "-singlefile", path, base], check=True)
        subprocess.run(["convert", base + ".png", "-strip", "-define", "png:color-type=2", os.path.join(DATA, name + ".png")], check=True)
        print(name, w, h)


if __name__ == "__main__":
    main()
