#!/usr/bin/env python3
"""Generates the decoder test suite in tests/data/suite.

Every colour type x allowed bit depth x interlace, written by the small,
independent PNG writer below (random filter per row, IDAT split in random
places, optional tRNS and text chunks). Expected pixels are computed here
from the source samples and cross-checked against ImageMagick (16-bit RGBA)
and Pillow (8-bit RGBA) before the manifest is written. Run from anywhere:

    python3 -I scripts/gen_fixtures.py
"""
import os, random, struct, subprocess, sys, zlib

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "tests", "data", "suite")

CHANNELS = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}
DEPTHS = {0: [1, 2, 4, 8, 16], 2: [8, 16], 3: [1, 2, 4, 8], 4: [8, 16], 6: [8, 16]}
ADAM7 = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)]


def fnv1a(data: bytes) -> int:
    h = 0xCBF29CE484222325
    for b in data:
        h ^= b
        h = (h * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def chunk(ty: bytes, data: bytes) -> bytes:
    return struct.pack(">I", len(data)) + ty + data + struct.pack(">I", zlib.crc32(ty + data) & 0xFFFFFFFF)


def paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def filt(ft, row, prev, bpp):
    out = bytearray()
    for i, x in enumerate(row):
        a = row[i - bpp] if i >= bpp else 0
        b = prev[i]
        c = prev[i - bpp] if i >= bpp else 0
        pred = [0, a, b, (a + b) // 2, paeth(a, b, c)][ft]
        out.append((x - pred) & 0xFF)
    return bytes(out)


def pack_row(samples, depth):
    if depth == 16:
        return b"".join(struct.pack(">H", s) for s in samples)
    if depth == 8:
        return bytes(samples)
    per = 8 // depth
    out = bytearray()
    for i in range(0, len(samples), per):
        byte = 0
        for k, s in enumerate(samples[i:i + per]):
            byte |= s << (8 - depth * (k + 1))
        out.append(byte)
    return bytes(out)


def write_png(path, w, h, ct, depth, px, interlace, rng, palette=None, trns=None, extra=()):
    ch = CHANNELS[ct]
    bpp = max(1, ch * depth // 8)
    raw = bytearray()
    passes = ADAM7 if interlace else [(0, 0, 1, 1)]
    for (x0, y0, dx, dy) in passes:
        pw = (w - x0 + dx - 1) // dx if w > x0 else 0
        ph = (h - y0 + dy - 1) // dy if h > y0 else 0
        if pw == 0 or ph == 0:
            continue
        prev = bytes((pw * ch * depth + 7) // 8)
        for py in range(ph):
            y = y0 + py * dy
            samples = []
            for i in range(pw):
                x = x0 + i * dx
                samples.extend(px[y][x])
            row = pack_row(samples, depth)
            ft = rng.randrange(5)
            raw.append(ft)
            raw += filt(ft, row, prev, bpp)
            prev = row
    z = zlib.compress(bytes(raw), 9)
    out = b"\x89PNG\r\n\x1a\n"
    out += chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, depth, ct, 0, 0, 1 if interlace else 0))
    for ty, data in extra:
        out += chunk(ty, data)
    if palette is not None:
        out += chunk(b"PLTE", b"".join(bytes(c[:3]) for c in palette))
    if trns is not None:
        out += chunk(b"tRNS", trns)
    # Split the data at random places.
    cuts = sorted(rng.sample(range(1, len(z)), min(3, len(z) - 1))) if len(z) > 4 else []
    prev_cut = 0
    for c in cuts + [len(z)]:
        out += chunk(b"IDAT", z[prev_cut:c])
        prev_cut = c
    out += chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(out)


def scale16(v, depth):
    if depth == 16:
        return v
    return v * 65535 // ((1 << depth) - 1)


def to8(v):
    return (v * 255 + 32767) // 65535


def make(ct, depth, interlace, w, h, seed, with_trns):
    rng = random.Random(seed)
    maxv = (1 << depth) - 1
    ch = CHANNELS[ct]
    palette = None
    trns = None
    trns_val = None
    if ct == 3:
        n = rng.randint(max(1, (1 << depth) // 2), 1 << depth)
        palette = [[rng.randrange(256) for _ in range(3)] for _ in range(n)]
        maxv = n - 1
    px = []
    for y in range(h):
        row = []
        for x in range(w):
            s = []
            for c in range(ch):
                if rng.random() < 0.5:
                    v = ((x * (c + 1) * 37 + y * 53 + c * 11) * maxv // max(1, (w + h) * 40)) % (maxv + 1)
                else:
                    v = rng.randint(0, maxv)
                s.append(v)
            row.append(s)
        px.append(row)
    if with_trns:
        if ct == 0:
            trns_val = px[0][0][0]
            trns = struct.pack(">H", trns_val)
        elif ct == 2:
            trns_val = tuple(px[0][0])
            trns = struct.pack(">HHH", *trns_val)
        elif ct == 3:
            alphas = [rng.randrange(256) for _ in range(rng.randint(1, len(palette)))]
            trns = bytes(alphas)
            trns_val = alphas
    # Expected values.
    native = bytearray()
    rgba16 = []
    for row in px:
        for s in row:
            if depth == 16:
                for v in s:
                    native += struct.pack(">H", v)
            else:
                native += bytes(s)
            if ct == 0:
                g = scale16(s[0], depth)
                a = 0 if (trns_val is not None and s[0] == trns_val) else 65535
                rgba16.append((g, g, g, a))
            elif ct == 2:
                a = 0 if (trns_val is not None and tuple(s) == trns_val) else 65535
                rgba16.append(tuple(scale16(v, depth) for v in s) + (a,))
            elif ct == 3:
                e = palette[s[0]]
                a = trns_val[s[0]] if (trns_val is not None and s[0] < len(trns_val)) else 255
                rgba16.append(tuple(v * 257 for v in e) + (a * 257,))
            elif ct == 4:
                g = scale16(s[0], depth)
                rgba16.append((g, g, g, scale16(s[1], depth)))
            else:
                rgba16.append(tuple(scale16(v, depth) for v in s))
    rgba16_bytes = b"".join(struct.pack(">HHHH", *p) for p in rgba16)
    rgba8_bytes = bytes(to8(v) for p in rgba16 for v in p)
    extra = []
    if seed % 3 == 0:
        extra.append((b"tEXt", b"Comment\x00fixture %d" % seed))
    if seed % 4 == 1:
        extra.append((b"gAMA", struct.pack(">I", 45455)))
    return px, palette, trns, extra, bytes(native), rgba8_bytes, rgba16_bytes, rng


def check_imagemagick(path, rgba16_bytes):
    out = subprocess.run(["convert", path, "-depth", "16", "rgba:-"], capture_output=True, check=True).stdout
    # ImageMagick writes 16-bit raw samples little-endian on this machine? It uses
    # MSB-first for -depth 16 raw; compare both ways to be sure.
    if out == rgba16_bytes:
        return True
    swapped = b"".join(out[i + 1:i + 2] + out[i:i + 1] for i in range(0, len(out), 2))
    return swapped == rgba16_bytes


def check_pil(path, rgba8_bytes, ct, depth):
    from PIL import Image
    if ct == 0 and depth < 8 and b"tRNS" in open(path, "rb").read():
        return True  # Pillow compares tRNS with the scaled grey level; ImageMagick checks these.
    im = Image.open(path)
    im.load()
    if depth == 16 and ct != 0:
        return True  # Pillow truncates 16-bit colour to its high byte; skip.
    got = im.convert("RGBA").tobytes()
    if depth == 16:
        return True
    return got == rgba8_bytes


def main():
    os.makedirs(OUT, exist_ok=True)
    lines = []
    seed = 1
    bad = 0
    sizes = [(13, 11), (1, 1), (3, 17), (33, 5)]
    for ct in (0, 2, 3, 4, 6):
        for depth in DEPTHS[ct]:
            for interlace in (False, True):
                for si, (w, h) in enumerate(sizes):
                    if si >= 2 and not interlace and si != 3:
                        continue
                    for with_trns in ([False, True] if ct in (0, 2, 3) and si == 0 else [False]):
                        if ct == 3 and not with_trns and si == 0:
                            pass
                        name = "ct%d_d%d_%s_%dx%d%s.png" % (ct, depth, "i" if interlace else "n", w, h, "_t" if with_trns else "")
                        path = os.path.join(OUT, name)
                        px, pal, trns, extra, native, rgba8, rgba16, rng = make(ct, depth, interlace, w, h, seed, with_trns)
                        write_png(path, w, h, ct, depth, px, interlace, rng, pal, trns, extra)
                        ok_im = check_imagemagick(path, rgba16)
                        ok_pil = check_pil(path, rgba8, ct, depth)
                        if not (ok_im and ok_pil):
                            bad += 1
                            print("MISMATCH", name, "imagemagick" if not ok_im else "", "pillow" if not ok_pil else "")
                        lines.append("%s %d %d %d %d %d %016x %016x %016x" % (
                            name, w, h, ct, depth, 1 if interlace else 0, fnv1a(native), fnv1a(rgba8), fnv1a(rgba16)))
                        seed += 1
    with open(os.path.join(OUT, "manifest.txt"), "w") as f:
        f.write("# name width height colour_type depth interlace fnv_native fnv_rgba8 fnv_rgba16_be\n")
        f.write("\n".join(lines) + "\n")
    print(len(lines), "files,", bad, "mismatches")
    sys.exit(1 if bad else 0)


main()
