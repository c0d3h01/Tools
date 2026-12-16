#!/usr/bin/env python3
"""Generates the PDF fixtures in tests/data.

Run from anywhere: python3 make_fixtures.py <output dir>

Needs only the Python standard library, plus PIL and ImageMagick `convert`
for the two image-made fixtures (skipped when missing). The output is
committed; `cargo test` never runs this script.

Every encoder here (LZW, PNG and TIFF predictors, run-length) is written
independently of the Rust code so the two check each other.
"""
import base64
import os
import shutil
import subprocess
import sys
import zlib

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "..", "data")


# ------------------------------------------------------------------ encoders

def lzw_encode(data, early=1):
    """LZW as in ISO 32000-1 7.4.4, MSB-first codes, 9..12 bits."""
    acc = 0
    nbits = 0
    out = bytearray()

    def emit(code, width):
        nonlocal acc, nbits
        acc = (acc << width) | code
        nbits += width
        while nbits >= 8:
            out.append((acc >> (nbits - 8)) & 0xFF)
            nbits -= 8
            acc &= (1 << nbits) - 1

    table = {bytes([i]): i for i in range(256)}
    nxt = 258
    width = 9
    emit(256, width)
    w = b""
    for b in data:
        wc = w + bytes([b])
        if wc in table:
            w = wc
            continue
        emit(table[w], width)
        table[wc] = nxt
        nxt += 1
        # The decoder lags one entry behind, so widen one code later than it.
        if nxt + early > (1 << width) and width < 12:
            width += 1
        if nxt >= 4094:
            emit(256, width)
            table = {bytes([i]): i for i in range(256)}
            nxt = 258
            width = 9
        w = bytes([b])
    if w:
        emit(table[w], width)
        nxt += 1
        if nxt + early > (1 << width) and width < 12:
            width += 1
    emit(257, width)
    if nbits:
        out.append((acc << (8 - nbits)) & 0xFF)
    return bytes(out)


def paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def png_predict(data, row_bytes, bpp, tag_for_row):
    out = bytearray()
    prev = bytes(row_bytes)
    for r in range(0, len(data), row_bytes):
        row = data[r:r + row_bytes]
        tag = tag_for_row(r // row_bytes)
        out.append(tag)
        for i, x in enumerate(row):
            a = row[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            pred = [0, a, b, (a + b) // 2, paeth(a, b, c)][tag]
            out.append((x - pred) & 0xFF)
        prev = row + bytes(row_bytes - len(row))
    return bytes(out)


def tiff_predict8(data, row_bytes, colors):
    out = bytearray(data)
    for r in range(0, len(data), row_bytes):
        for i in range(r + row_bytes - 1, r + colors - 1, -1):
            if i < len(data):
                out[i] = (data[i] - data[i - colors]) & 0xFF
    return bytes(out)


def rl_encode(data):
    out = bytearray()
    i = 0
    while i < len(data):
        j = i
        while j < len(data) and j - i < 128 and data[j] == data[i]:
            j += 1
        if j - i >= 2:
            out += bytes([257 - (j - i), data[i]])
            i = j
            continue
        j = i
        while j < len(data) and j - i < 128 and not (j + 1 < len(data) and data[j] == data[j + 1]):
            j += 1
        if j == i:
            j += 1
        out.append(j - i - 1)
        out += data[i:j]
        i = j
    out.append(128)
    return bytes(out)


def a85(data):
    return base64.a85encode(data, adobe=False) + b"~>"


# --------------------------------------------------------------- PDF writer

class Pdf:
    def __init__(self, version="1.4"):
        self.version = version
        self.objs = {}

    def add(self, num, body):
        self.objs[num] = body if isinstance(body, bytes) else body.encode("latin-1")

    def stream(self, num, dict_body, data, length=None):
        L = len(data) if length is None else length
        self.add(num, b"<<" + dict_body.encode("latin-1") + b" /Length " + str(L).encode() + b">>\nstream\n" + data + b"\nendstream")

    def body(self, nums=None):
        out = bytearray(b"%PDF-" + self.version.encode() + b"\n%\xe2\xe3\xcf\xd3\n")
        offsets = {}
        for n in sorted(self.objs) if nums is None else nums:
            offsets[n] = len(out)
            out += str(n).encode() + b" 0 obj\n" + self.objs[n] + b"\nendobj\n"
        return out, offsets

    def classic(self, trailer, shift=0, first=0):
        out, offsets = self.body()
        size = max(offsets) + 1
        xref = len(out)
        out += b"xref\n" + f"{first} {size}\n".encode()
        out += b"0000000000 65535 f \n"
        for n in range(1, size):
            if n in offsets:
                out += f"{offsets[n] + shift:010d} 00000 n \n".encode()
            else:
                out += b"0000000000 65535 f \n"
        out += b"trailer\n<< /Size " + str(size).encode() + b" " + trailer.encode() + b" >>\nstartxref\n" + str(xref).encode() + b"\n%%EOF\n"
        return bytes(out)


def xref_stream_obj(entries, size, extra, num, offset, w=(1, 4, 2)):
    """entries: dict num -> (type, f2, f3)."""
    raw = bytearray()
    for n in range(size):
        t, f2, f3 = entries.get(n, (0, 0, 65535 if n == 0 else 0))
        raw += bytes([t]) + f2.to_bytes(w[1], "big") + f3.to_bytes(w[2], "big")
    row = sum(w)
    pred = png_predict(bytes(raw), row, 1, lambda r: 2)
    data = zlib.compress(pred)
    d = f"<< /Type /XRef /Size {size} /W [{w[0]} {w[1]} {w[2]}] {extra} /Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns {row} >> /Length {len(data)} >>"
    return f"{num} 0 obj\n".encode() + d.encode() + b"\nstream\n" + data + b"\nendstream\nendobj\n"


def page_content(i, n=30):
    lines = [f"%page {i}", "0 0 0.5 rg"]
    for k in range(n):
        x = (k * 7 + i * 13) % 500
        y = (k * 11 + i * 5) % 700
        lines.append(f"{x} {y} 20 20 re f")
    return ("\n".join(lines) + "\n").encode()


def write(name, data):
    with open(os.path.join(OUT, name), "wb") as f:
        f.write(data)
    print(f"{name}: {len(data)} bytes")


# ----------------------------------------------------------------- fixtures

def classic():
    p = Pdf("1.4")
    p.add(1, "<< /Type /Catalog /Pages 2 0 R >>")
    p.add(2, "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 300 400] >>")
    p.add(3, "<< /Type /Page /Parent 2 0 R /Contents 5 0 R /Resources << >> >>")
    p.add(4, "<< /Type /Page /Parent 2 0 R /Contents 6 0 R /Resources << >> /MediaBox [0 0 400 300] /Rotate 90 >>")
    p.stream(5, "", page_content(0))
    p.stream(6, "", page_content(1))
    p.add(7, "<< /Title (Classic \\(fixture\\)) /Author <FEFF00C9006C00E8006E0065> >>")
    write("classic.pdf", p.classic("/Root 1 0 R /Info 7 0 R"))


def xref_stream_with_objstm():
    # Objects 1-4 live in object stream 10; 5, 6 are streams; xref stream 11.
    members = {
        1: b"<< /Type /Catalog /Pages 2 0 R >>",
        2: b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
        3: b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 5 0 R >>",
        4: b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 250 250] /Contents 6 0 R >>",
    }
    header = b""
    body = b""
    for n, b in members.items():
        header += f"{n} {len(body)} ".encode()
        body += b + b"\n"
    first = len(header)
    objstm = zlib.compress(header + body)
    out = bytearray(b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n")
    offs = {}
    for n, data in [(5, zlib.compress(page_content(2))), (6, zlib.compress(page_content(3)))]:
        offs[n] = len(out)
        out += f"{n} 0 obj\n<< /Filter /FlateDecode /Length {len(data)} >>\nstream\n".encode() + data + b"\nendstream\nendobj\n"
    offs[10] = len(out)
    out += f"10 0 obj\n<< /Type /ObjStm /N 4 /First {first} /Filter /FlateDecode /Length {len(objstm)} >>\nstream\n".encode() + objstm + b"\nendstream\nendobj\n"
    entries = {n: (2, 10, i) for i, n in enumerate(members)}
    entries[5] = (1, offs[5], 0)
    entries[6] = (1, offs[6], 0)
    entries[10] = (1, offs[10], 0)
    xoff = len(out)
    entries[11] = (1, xoff, 0)
    out += xref_stream_obj(entries, 12, "/Root 1 0 R", 11, xoff)
    out += f"startxref\n{xoff}\n%%EOF\n".encode()
    write("xrefstream.pdf", bytes(out))


def incremental():
    p = Pdf("1.4")
    p.add(1, "<< /Type /Catalog /Pages 2 0 R >>")
    p.add(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>")
    p.add(3, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] /Contents 4 0 R >>")
    p.stream(4, "", page_content(4))
    p.add(5, "<< /Note (to be deleted) >>")
    base = p.classic("/Root 1 0 R")
    first_xref = int(base.rsplit(b"startxref\n", 1)[1].split(b"\n")[0])
    out = bytearray(base)
    # Update: new content for page 1, a second page, object 5 freed.
    upd = {}
    upd[4] = len(out)
    c = page_content(5)
    out += f"4 0 obj\n<< /Length {len(c)} >>\nstream\n".encode() + c + b"\nendstream\nendobj\n"
    upd[6] = len(out)
    out += b"6 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] /Contents 7 0 R >>\nendobj\n"
    upd[7] = len(out)
    c = page_content(6)
    out += f"7 0 obj\n<< /Length {len(c)} >>\nstream\n".encode() + c + b"\nendstream\nendobj\n"
    upd[2] = len(out)
    out += b"2 0 obj\n<< /Type /Pages /Kids [3 0 R 6 0 R] /Count 2 >>\nendobj\n"
    xref = len(out)
    out += b"xref\n0 1\n0000000005 65535 f \n2 1\n" + f"{upd[2]:010d} 00000 n \n".encode()
    out += b"4 1\n" + f"{upd[4]:010d} 00000 n \n".encode()
    out += b"5 3\n0000000000 00001 f \n" + f"{upd[6]:010d} 00000 n \n{upd[7]:010d} 00000 n \n".encode()
    out += f"trailer\n<< /Size 8 /Root 1 0 R /Prev {first_xref} >>\nstartxref\n{xref}\n%%EOF\n".encode()
    write("incremental.pdf", bytes(out))


def hybrid():
    # Classic table lists 1, 2, 5; objects 3 and 4 are only in the xref stream.
    members = {
        3: b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 210 297] /Contents 5 0 R >>",
        4: b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 297 210] /Contents 5 0 R >>",
    }
    header = b""
    body = b""
    for n, b in members.items():
        header += f"{n} {len(body)} ".encode()
        body += b + b"\n"
    objstm = zlib.compress(header + body)
    out = bytearray(b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n")
    offs = {}
    offs[1] = len(out)
    out += b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n"
    offs[2] = len(out)
    out += b"2 0 obj\n<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>\nendobj\n"
    offs[5] = len(out)
    c = page_content(7)
    out += f"5 0 obj\n<< /Length {len(c)} >>\nstream\n".encode() + c + b"\nendstream\nendobj\n"
    offs[6] = len(out)
    out += f"6 0 obj\n<< /Type /ObjStm /N 2 /First {len(header)} /Filter /FlateDecode /Length {len(objstm)} >>\nstream\n".encode() + objstm + b"\nendstream\nendobj\n"
    xs_off = len(out)
    entries = {3: (2, 6, 0), 4: (2, 6, 1), 6: (1, offs[6], 0), 7: (1, xs_off, 0)}
    out += xref_stream_obj(entries, 8, "", 7, xs_off)
    body = bytes(out)
    for name, absent in [("hybrid.pdf", True), ("hybrid_free.pdf", False)]:
        # Objects 3 and 4 are missing from the table (or listed as free); only
        # the stream named by /XRefStm says where they are.
        out = bytearray(body)
        xref = len(out)
        rows = {0: b"0000000000 65535 f \n"}
        for n in range(1, 8):
            if n in (1, 2, 5, 6):
                rows[n] = f"{offs[n]:010d} 00000 n \n".encode()
            elif n == 7:
                rows[n] = f"{xs_off:010d} 00000 n \n".encode()
            elif not absent:
                rows[n] = b"0000000000 00000 f \n"
        out += b"xref\n"
        n = 0
        while n < 8:
            if n not in rows:
                n += 1
                continue
            m = n
            while m < 8 and m in rows:
                m += 1
            out += f"{n} {m - n}\n".encode() + b"".join(rows[k] for k in range(n, m))
            n = m
        out += f"trailer\n<< /Size 8 /Root 1 0 R /XRefStm {xs_off} >>\nstartxref\n{xref}\n%%EOF\n".encode()
        write(name, bytes(out))


def broken():
    p = Pdf("1.4")
    p.add(1, "<< /Type /Catalog /Pages 2 0 R >>")
    p.add(2, "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>")
    for i, n in enumerate([3, 4, 5]):
        p.add(n, f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {300 + 10 * i} 300] /Contents {6 + i} 0 R >>")
        p.stream(6 + i, "", page_content(8 + i))
    good = p.classic("/Root 1 0 R")
    # The intact file, as the reference the repaired ones should look like.
    write("repair_reference.pdf", good)
    # 1. Every offset off by 7 bytes: objects are found by scanning.
    write("bad_offsets.pdf", p.classic("/Root 1 0 R", shift=7))
    # 2. No xref at all and a bogus startxref.
    cut = good[: good.index(b"xref\n")] + b"startxref\n999999\n%%EOF\n"
    write("no_xref.pdf", cut)
    # 3. Table starting at 1 instead of 0 (off-by-one writer).
    write("xref_from_one.pdf", p.classic("/Root 1 0 R", first=1))
    # 4. Garbage before the header (offsets relative to %PDF).
    write("leading_garbage.pdf", b"JUNK\r\n" * 20 + good)
    # 5. Catalog missing from the trailer and the page tree root lost.
    p2 = Pdf("1.4")
    for n in [3, 4, 5]:
        p2.add(n, p.objs[n].replace(b"/Parent 2 0 R ", b""))
    for n in [6, 7, 8]:
        p2.add(n, p.objs[n])
    out, offs = p2.body()
    write("loose_pages.pdf", bytes(out) + b"%%EOF\n")


def wrong_length():
    p = Pdf("1.4")
    p.add(1, "<< /Type /Catalog /Pages 2 0 R >>")
    p.add(2, "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 /MediaBox [0 0 300 300] >>")
    p.add(3, "<< /Type /Page /Parent 2 0 R /Contents 6 0 R >>")
    p.add(4, "<< /Type /Page /Parent 2 0 R /Contents 7 0 R >>")
    p.add(5, "<< /Type /Page /Parent 2 0 R /Contents 8 0 R >>")
    p.stream(6, "", page_content(11), length=99999)
    p.stream(7, "", page_content(12), length=10)
    c = page_content(13)
    p.add(8, b"<< /Length 9 0 R >>\nstream\n" + c + b"\nendstream")
    p.add(9, "12")  # wrong indirect length
    write("wrong_length.pdf", p.classic("/Root 1 0 R"))
    for n, i in [(6, 11), (7, 12), (8, 13)]:
        p.stream(n, "", page_content(i))
    write("wrong_length_reference.pdf", p.classic("/Root 1 0 R"))


def filter_pages():
    """One page per filter combination; page i's decoded content is page_content(100 + i)."""
    combos = []

    def add(desc, enc):
        combos.append((desc, enc))

    cols = 8
    add("", lambda d: (d, ""))
    add("/Filter /ASCIIHexDecode", lambda d: (d.hex().encode() + b">", ""))
    add("/Filter /AHx", lambda d: (d.hex().upper().encode() + b">", ""))
    add("/Filter /ASCII85Decode", lambda d: (a85(d), ""))
    add("/Filter /RunLengthDecode", lambda d: (rl_encode(d), ""))
    add("/Filter /FlateDecode", lambda d: (zlib.compress(d), ""))
    add("/Filter /LZWDecode", lambda d: (lzw_encode(d), ""))
    add("/Filter /LZWDecode /DecodeParms << /EarlyChange 0 >>", lambda d: (lzw_encode(d, early=0), ""))
    for tag in range(5):
        add(
            f"/Filter /FlateDecode /DecodeParms << /Predictor {10 + tag} /Columns {cols} >>",
            lambda d, tag=tag: (zlib.compress(png_predict(d, cols, 1, lambda r: tag)), ""),
        )
    add(
        f"/Filter /FlateDecode /DecodeParms << /Predictor 15 /Columns {cols} >>",
        lambda d: (zlib.compress(png_predict(d, cols, 1, lambda r: r % 5)), ""),
    )
    add(
        f"/Filter /FlateDecode /DecodeParms << /Predictor 2 /Colors 1 /Columns {cols} >>",
        lambda d: (zlib.compress(tiff_predict8(d, cols, 1)), ""),
    )
    add(
        f"/Filter /LZWDecode /DecodeParms << /Predictor 12 /Columns {cols} >>",
        lambda d: (lzw_encode(png_predict(d, cols, 1, lambda r: 2)), ""),
    )
    add("/Filter [/ASCII85Decode /FlateDecode]", lambda d: (a85(zlib.compress(d)), ""))
    add(
        f"/Filter [/AHx /Fl] /DecodeParms [null << /Predictor 12 /Columns {cols} >>]",
        lambda d: (zlib.compress(png_predict(d, cols, 1, lambda r: 2)).hex().encode() + b">", ""),
    )
    add("/Filter /FlateDecode /DecodeParms 999 0 R", lambda d: (zlib.compress(d), ""))

    p = Pdf("1.4")
    n_pages = len(combos)
    page_nums = [10 + 2 * i for i in range(n_pages)]
    kids = " ".join(f"{n} 0 R" for n in page_nums)
    p.add(1, "<< /Type /Catalog /Pages 2 0 R >>")
    # An RGB image with PNG predictor 15 and one with TIFF predictor 2.
    w, h = 16, 12
    px = bytes(((x * 16) & 255, (y * 20) & 255, ((x + y) * 9) & 255)[c] for y in range(h) for x in range(w) for c in range(3))
    img_png = zlib.compress(png_predict(px, w * 3, 3, lambda r: r % 5))
    img_tiff = zlib.compress(tiff_predict8(px, w * 3, 3))
    p.add(2, f"<< /Type /Pages /Kids [{kids}] /Count {n_pages} /MediaBox [0 0 600 800] /Resources << /XObject << /A 3 0 R /B 4 0 R >> >> >>")
    p.stream(3, f"/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors 3 /Columns {w} >>", img_png)
    p.stream(4, f"/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /DecodeParms << /Predictor 2 /Colors 3 /Columns {w} >>", img_tiff)
    for i, (desc, enc) in enumerate(combos):
        content = page_content(100 + i) + b"q 160 0 0 120 400 600 cm /A Do Q q 160 0 0 120 400 450 cm /B Do Q\n"
        # Whole predictor rows, so no decoder has to guess about a short last row.
        content += b" " * (-len(content) % cols)
        data, _ = enc(content)
        p.add(page_nums[i], f"<< /Type /Page /Parent 2 0 R /Contents {page_nums[i] + 1} 0 R >>")
        p.stream(page_nums[i] + 1, desc, data)
    with open(os.path.join(OUT, "filters.txt"), "w") as f:
        f.write(f"{n_pages}\n")
    write("filters.pdf", p.classic("/Root 1 0 R"))


def inherit():
    p = Pdf("1.4")
    p.add(1, "<< /Type /Catalog /Pages 2 0 R >>")
    p.add(2, "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 4 /MediaBox [0 0 500 700] /Resources << /XObject << /A 9 0 R >> >> >>")
    p.add(3, "<< /Type /Pages /Parent 2 0 R /Kids [5 0 R 6 0 R] /Count 2 /Rotate 90 /CropBox [700 600 50 50] >>")
    p.add(4, "<< /Type /Pages /Parent 2 0 R /Kids [7 0 R 8 0 R] /Count 2 /MediaBox [0 0 300 300] >>")
    p.add(5, "<< /Type /Page /Parent 3 0 R /Contents 10 0 R >>")
    p.add(6, "<< /Type /Page /Parent 3 0 R /Contents 10 0 R /Rotate -90 /CropBox [10 20 210 320] >>")
    p.add(7, "<< /Type /Page /Parent 4 0 R /Contents 10 0 R >>")
    p.add(8, "<< /Type /Page /Parent 4 0 R /Contents 10 0 R /MediaBox [0 0 100 150] /Rotate 180 >>")
    w, h = 4, 4
    px = bytes((x * 60 + y * 10) & 255 for y in range(h) for x in range(w) for _ in range(3))
    p.stream(9, f"/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8", px)
    p.stream(10, "", b"q 0 0 1 rg 20 20 100 100 re f Q q 50 0 0 50 150 150 cm /A Do Q\n")
    write("inherit.pdf", p.classic("/Root 1 0 R"))


def tree_cycle():
    p = Pdf("1.4")
    p.add(1, "<< /Type /Catalog /Pages 2 0 R >>")
    p.add(2, "<< /Type /Pages /Kids [3 0 R 4 0 R 3 0 R] /Count 3 /MediaBox [0 0 100 100] >>")
    p.add(3, "<< /Type /Page /Parent 2 0 R /Contents 5 0 R >>")
    p.add(4, "<< /Type /Pages /Parent 2 0 R /Kids [2 0 R 4 0 R] /Count 0 >>")
    p.stream(5, "", b"0 0 1 rg 10 10 50 50 re f\n")
    p.add(6, "<< /Length 6 0 R >>")  # refers to itself
    write("tree_cycle.pdf", p.classic("/Root 1 0 R /Info 6 0 R"))


def encrypted():
    p = Pdf("1.4")
    p.add(1, "<< /Type /Catalog /Pages 2 0 R >>")
    p.add(2, "<< /Type /Pages /Kids [] /Count 0 >>")
    p.add(3, "<< /Filter /Standard /V 1 /R 2 /O <00> /U <00> /P -4 >>")
    write("encrypted.pdf", p.classic("/Root 1 0 R /Encrypt 3 0 R /ID [<00><00>]"))


def from_images():
    try:
        from PIL import Image
    except ImportError:
        return
    imgs = []
    for k in range(3):
        im = Image.new("RGB", (120 + 20 * k, 90), (40 * k, 100, 200 - 50 * k))
        for x in range(0, 120, 10):
            for y in range(0, 90, 10):
                if (x // 10 + y // 10 + k) % 2 == 0:
                    im.putpixel((x, y), (255, 255, 255))
        imgs.append(im)
    imgs[1].save(os.path.join(OUT, "rgb.jpg"), quality=70)
    imgs[0].convert("L").save(os.path.join(OUT, "gray.jpg"), quality=70)
    imgs[2].convert("CMYK").save(os.path.join(OUT, "cmyk.jpg"), quality=70)
    path = os.path.join(OUT, "pil.pdf")
    imgs[0].save(path, save_all=True, append_images=imgs[1:], resolution=72, quality=80)
    print("pil.pdf", os.path.getsize(path))
    if shutil.which("convert"):
        tmp = os.path.join(OUT, "_tmp.png")
        Image.new("RGBA", (64, 48), (200, 30, 30, 128)).save(tmp)
        subprocess.run(["convert", tmp, "-compress", "Zip", os.path.join(OUT, "magick.pdf")], check=True)
        os.remove(tmp)
        print("magick.pdf", os.path.getsize(os.path.join(OUT, "magick.pdf")))


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    classic()
    xref_stream_with_objstm()
    incremental()
    hybrid()
    broken()
    wrong_length()
    filter_pages()
    inherit()
    tree_cycle()
    encrypted()
    from_images()
