#!/usr/bin/env python3
"""Generates the TIFF fixtures in tests/data and their expected results.

Run from anywhere: python3 -I tests/gen/generate.py. Needs PIL, numpy,
libtiff (through ctypes) and ImageMagick `convert`. `cargo test` only reads
the committed outputs.

expected.txt lines: <file> <page> <kind> <width> <height> <fnv1a64 hex | tol:N>
  kind rgba: the page as 8-bit RGBA (oracle: PIL, or libtiff's RGBA reader)
  kind raw:  the decoded samples in the crate's canonical layout (chunky,
             rows padded to a byte, multi-byte samples big-endian)
  tol:N:     compare with <file>.<page>.rgba allowing N per channel
"""
import ctypes, os, struct, subprocess, sys, zlib
import numpy as np
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "data")
os.makedirs(OUT, exist_ok=True)

lib = ctypes.CDLL("libtiff.so.6")
lib.TIFFOpen.restype = ctypes.c_void_p
lib.TIFFOpen.argtypes = [ctypes.c_char_p, ctypes.c_char_p]
for name in ["TIFFClose", "TIFFWriteDirectory", "TIFFNumberOfStrips", "TIFFStripSize"]:
    getattr(lib, name).argtypes = [ctypes.c_void_p]
lib.TIFFWriteEncodedStrip.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_ssize_t]
lib.TIFFWriteEncodedTile.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_ssize_t]
lib.TIFFReadEncodedStrip.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_ssize_t]
lib.TIFFReadEncodedStrip.restype = ctypes.c_ssize_t
lib.TIFFStripSize.restype = ctypes.c_ssize_t
lib.TIFFSetDirectory.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
lib.TIFFReadRGBAImageOriented.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_uint32,
                                          ctypes.c_void_p, ctypes.c_int, ctypes.c_int]

U16, U32, F64 = ctypes.c_int, ctypes.c_uint32, ctypes.c_double

expected = []


def fnv(data: bytes) -> str:
    h = 0xcbf29ce484222325
    for b in data:
        h ^= b
        h = (h * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return "%016x" % h


def path(name):
    return os.path.join(OUT, name)


def lt_write(name, mode, pages):
    """pages: list of dicts with 'fields' [(tag, *ctypes args)], 'chunks' [bytes], 'tiles' bool."""
    t = ctypes.c_void_p(lib.TIFFOpen(path(name).encode(), mode.encode()))
    assert t.value, name
    for p in pages:
        for f in p["fields"]:
            assert lib.TIFFSetField(t, ctypes.c_uint32(f[0]), *f[1:]) == 1, (name, f[0])
        for i, c in enumerate(p["chunks"]):
            fn = lib.TIFFWriteEncodedTile if p.get("tiles") else lib.TIFFWriteEncodedStrip
            r = fn(t, i, c, len(c))
            assert r >= 0, (name, i)
        lib.TIFFWriteDirectory(t)
    lib.TIFFClose(t)


def lt_rgba(name, page=0):
    t = ctypes.c_void_p(lib.TIFFOpen(path(name).encode(), b"r"))
    lib.TIFFSetDirectory(t, page)
    w, h = ctypes.c_uint32(), ctypes.c_uint32()
    lib.TIFFGetField(t, ctypes.c_uint32(256), ctypes.byref(w))
    lib.TIFFGetField(t, ctypes.c_uint32(257), ctypes.byref(h))
    buf = (ctypes.c_uint32 * (w.value * h.value))()
    assert lib.TIFFReadRGBAImageOriented(t, w.value, h.value, buf, 1, 0) == 1, name
    lib.TIFFClose(t)
    return w.value, h.value, bytes(buf)  # little-endian ABGR = R,G,B,A bytes


def lt_raw_strips(name, page, row_bytes, height, sample_bytes):
    """Decoded strips (host order) concatenated, swapped to big-endian."""
    t = ctypes.c_void_p(lib.TIFFOpen(path(name).encode(), b"r"))
    lib.TIFFSetDirectory(t, page)
    n = lib.TIFFNumberOfStrips(t)
    size = lib.TIFFStripSize(t)
    out = b""
    for s in range(n):
        buf = ctypes.create_string_buffer(size)
        r = lib.TIFFReadEncodedStrip(t, s, buf, size)
        assert r >= 0
        out += buf.raw[:r]
    lib.TIFFClose(t)
    out = out[: row_bytes * height]
    if sample_bytes > 1:
        a = np.frombuffer(out, dtype=np.uint8).reshape(-1, sample_bytes)[:, ::-1]
        out = a.tobytes()
    return out


def add(name, kind, w, h, data, page=0, tol=None):
    if tol is not None:
        with open(path(f"{name}.{page}.rgba"), "wb") as f:
            f.write(data)
        expected.append(f"{name} {page} {kind} {w} {h} tol:{tol}")
    else:
        expected.append(f"{name} {page} {kind} {w} {h} {fnv(data)}")


def pil_rgba(name, page=0):
    im = Image.open(path(name))
    im.seek(page)
    im = im.convert("RGBA")
    return im.width, im.height, im.tobytes()


def check_pil(name, page=0):
    w, h, d = pil_rgba(name, page)
    add(name, "rgba", w, h, d, page)


# ---------------------------------------------------------------- sources
W, H = 37, 23
yy, xx = np.mgrid[0:H, 0:W]
rng = np.random.default_rng(1)
rgb = np.stack([(xx * 7) % 256, (yy * 11) % 256, (xx * yy) % 256], axis=-1).astype(np.uint8)
rgb[5:9, 3:30] = rng.integers(0, 256, size=(4, 27, 3), dtype=np.uint8)
gray = ((xx * 5 + yy * 3) % 256).astype(np.uint8)
alpha = ((xx * 9 + yy * 2) % 256).astype(np.uint8)

bw_img = Image.new("1", (203, 61), 1)
d = ImageDraw.Draw(bw_img)
d.text((4, 4), "Fax scan 0123456789", fill=0)
d.text((4, 20), "The quick brown fox jumps", fill=0)
d.rectangle((150, 35, 200, 58), outline=0)
d.line((0, 60, 202, 40), fill=0, width=3)
d.ellipse((10, 38, 60, 58), fill=0)
bw = np.array(bw_img, dtype=np.uint8)  # 1 = white
# Packed with 1 = black (WhiteIsZero).
bw_black = np.packbits(1 - bw, axis=1)
BW_W, BW_H = 203, 61


def strips(arr_bytes_rows, rows_per_strip):
    rows = arr_bytes_rows
    return [b"".join(rows[i:i + rows_per_strip]) for i in range(0, len(rows), rows_per_strip)]


def rows_of(a):
    return [a[i].tobytes() for i in range(a.shape[0])]


def base(w, h, bps, spp, photometric, comp, rps, extra=()):
    f = [(256, U32(w)), (257, U32(h)), (258, U16(bps)), (277, U16(spp)), (262, U16(photometric)),
         (259, U16(comp)), (284, U16(1))]
    if rps:
        f.append((278, U32(rps)))
    return f + list(extra)


def tiles_of(a, tw, th):
    """Cuts an HxWxC uint8 array (or HxW) into full tiles, zero-padded."""
    h, w = a.shape[:2]
    out = []
    for ty in range(0, h, th):
        for tx in range(0, w, tw):
            t = np.zeros((th, tw) + a.shape[2:], dtype=a.dtype)
            part = a[ty:ty + th, tx:tx + tw]
            t[:part.shape[0], :part.shape[1]] = part
            out.append(t.tobytes())
    return out


# ---------------------------------------------------------------- RGB
def rgb_file(name, mode, comp, rps=8, extra=(), check=True):
    lt_write(name, mode, [{"fields": base(W, H, 8, 3, 2, comp, rps, extra), "chunks": strips(rows_of(rgb), rps)}])
    if check:
        check_pil(name)


rgb_file("rgb_none.tif", "w", 1)
rgb_file("rgb_packbits.tif", "w", 32773)
rgb_file("rgb_lzw.tif", "w", 5)
rgb_file("rgb_lzw_pred.tif", "w", 5, extra=[(317, U16(2))])
rgb_file("rgb_zip_pred.tif", "w", 8, rps=5, extra=[(317, U16(2))])
rgb_file("rgb_adobe_zip.tif", "w", 32946)
rgb_file("rgb_be_lzw.tif", "wb", 5, rps=5, extra=[(317, U16(2))])
rgb_file("rgb_bigtiff_lzw.tif", "w8", 5, check=False)
add("rgb_bigtiff_lzw.tif", "rgba", W, H, Image.fromarray(rgb).convert("RGBA").tobytes())
rgb_file("rgb_bigtiff_be.tif", "w8b", 32773, check=False)
add("rgb_bigtiff_be.tif", "rgba", W, H, Image.fromarray(rgb).convert("RGBA").tobytes())

# Tiles, cropped at the edges.
lt_write("rgb_tiles_lzw.tif", "w", [{"fields": base(W, H, 8, 3, 2, 5, 0, [(322, U32(16)), (323, U32(16))]),
                                     "chunks": tiles_of(rgb, 16, 16), "tiles": True}])
check_pil("rgb_tiles_lzw.tif")
lt_write("rgb_tiles_be_zip.tif", "wb", [{"fields": base(W, H, 8, 3, 2, 8, 0, [(322, U32(32)), (323, U32(16)), (317, U16(2))]),
                                         "chunks": tiles_of(rgb, 32, 16), "tiles": True}])
check_pil("rgb_tiles_be_zip.tif")

# Planar configuration 2.
rps = 7
planes = []
for c in range(3):
    planes += strips(rows_of(rgb[:, :, c]), rps)
f = base(W, H, 8, 3, 2, 8, rps)
f = [x for x in f if x[0] != 284] + [(284, U16(2))]
lt_write("rgb_planar_zip.tif", "w", [{"fields": f, "chunks": planes}])
check_pil("rgb_planar_zip.tif")

# 16-bit RGB.
rgb16 = (rgb.astype(np.uint16) * 257 + xx[..., None].astype(np.uint16)).astype(np.uint16)
for name, mode, comp, pred, order in [("rgb16_lzw_pred.tif", "w", 5, 2, "<"), ("rgb16_be.tif", "wb", 1, 1, ">")]:
    data = rgb16.astype("<u2")  # libtiff takes host order and swaps itself
    ex_pred = [(317, U16(pred))] if pred != 1 else []
    lt_write(name, mode, [{"fields": base(W, H, 16, 3, 2, comp, 6, ex_pred),
                           "chunks": strips(rows_of(data), 6)}])
    add(name, "raw", W, H, rgb16.astype(">u2").tobytes())
    add(name, "rgba", W, H, np.dstack([(rgb16.astype(np.uint32) * 255 + 32767) // 65535,
                                       np.full((H, W), 255)]).astype(np.uint8).tobytes())

# ---------------------------------------------------------------- RGBA
rgba = np.dstack([rgb, alpha])
ex = ctypes.c_uint16 * 1
lt_write("rgba_lzw.tif", "w", [{"fields": base(W, H, 8, 4, 2, 5, 8, [(338, U16(1), ex(2))]),
                                "chunks": strips(rows_of(rgba), 8)}])
check_pil("rgba_lzw.tif")
prem = rgba.copy()
for c in range(3):
    prem[:, :, c] = (rgba[:, :, c].astype(np.uint32) * alpha // 255).astype(np.uint8)
lt_write("rgba_assoc.tif", "w", [{"fields": base(W, H, 8, 4, 2, 1, 0, [(338, U16(1), ex(1))]),
                                  "chunks": strips(rows_of(prem), H)}])
check_pil("rgba_assoc.tif")

# ---------------------------------------------------------------- gray
def gray_file(name, mode, comp, bps, photometric, data_rows, rps, extra=(), tiles=None):
    f = base(W, H, bps, 1, photometric, comp, 0 if tiles else rps, extra)
    lt_write(name, mode, [{"fields": f, "chunks": data_rows, "tiles": bool(tiles)}])


gray_file("gray8_none.tif", "w", 1, 8, 1, strips(rows_of(gray), 10), 10)
check_pil("gray8_none.tif")
gray_file("gray8_minwhite.tif", "w", 32773, 8, 0, strips(rows_of(gray), 10), 10)
check_pil("gray8_minwhite.tif")
gray_file("gray8_tiles_packbits.tif", "w", 32773, 8, 1, tiles_of(gray, 16, 16), 0,
          [(322, U32(16)), (323, U32(16))], tiles=True)
check_pil("gray8_tiles_packbits.tif")
for bps in (2, 4):
    g = (gray >> (8 - bps)).astype(np.uint8)
    rows = []
    for r in g:
        bits = np.unpackbits(r[:, None], axis=1)[:, 8 - bps:].reshape(-1)
        rows.append(np.packbits(bits).tobytes())
    name = f"gray{bps}_lzw.tif"
    gray_file(name, "w", 5, bps, 1, strips(rows, 9), 9)
    check_pil(name)
    expected_rgba = np.repeat(((g.astype(np.uint32) * 65535 // ((1 << bps) - 1)) * 255 + 32767) // 65535, 1)
gray16 = (gray.astype(np.uint16) * 251 + yy.astype(np.uint16) * 3).astype(np.uint16)
gray_file("gray16_zip_pred.tif", "w", 8, 16, 1, strips(rows_of(gray16.astype("<u2")), 4), 4, [(317, U16(2))])
add("gray16_zip_pred.tif", "raw", W, H, gray16.astype(">u2").tobytes())
gray_file("gray16_be.tif", "wb", 1, 16, 1, strips(rows_of(gray16.astype("<u2")), 4), 4)
add("gray16_be.tif", "raw", W, H, gray16.astype(">u2").tobytes())
gray32 = (gray.astype(np.uint32) * 16843009 + xx.astype(np.uint32) * 7).astype(np.uint32)
gray_file("gray32u_lzw_pred.tif", "w", 5, 32, 1, strips(rows_of(gray32.astype("<u4")), 6), 6, [(317, U16(2))])
add("gray32u_lzw_pred.tif", "raw", W, H, gray32.astype(">u4").tobytes())
add("gray32u_lzw_pred.tif", "rgba", W, H, Image.fromarray((((gray32 >> 16) * 255 + 32767) // 65535).astype(np.uint8)).convert("RGBA").tobytes())
# Floats.
grayf = (xx / (W - 1) * 1.2 - 0.1 + yy * 0.001).astype(np.float32)
gray_file("gray32f_zip_pred3.tif", "w", 8, 32, 1, strips(rows_of(grayf.astype("<f4")), 5), 5,
          [(339, U16(3)), (317, U16(3))])
add("gray32f_zip_pred3.tif", "raw", W, H, grayf.astype(">f4").tobytes())
_v = np.round(np.clip(grayf.astype(np.float64), 0, 1) * 65535).astype(np.int64)
add("gray32f_zip_pred3.tif", "rgba", W, H, Image.fromarray(((_v * 255 + 32767) // 65535).astype(np.uint8)).convert("RGBA").tobytes())
grayh = grayf.astype(np.float16)
gray_file("gray16f_be.tif", "wb", 1, 16, 1, strips(rows_of(grayh.astype("<f2")), 23), 23, [(339, U16(3))])
add("gray16f_be.tif", "raw", W, H, grayh.astype(">f2").tobytes())
grays = (gray.astype(np.int16) - 128).astype(np.int8)
gray_file("gray8s_lzw.tif", "w", 5, 8, 1, strips(rows_of(grays), 23), 23, [(339, U16(2))])
add("gray8s_lzw.tif", "raw", W, H, grays.tobytes())
add("gray8s_lzw.tif", "rgba", W, H, Image.fromarray(gray).convert("RGBA").tobytes())

# ---------------------------------------------------------------- palette
pal = Image.fromarray(rgb).quantize(64)
idx = np.array(pal, dtype=np.uint8)
p = pal.getpalette()[:192] + [0] * (768 - 192)
cmap = [(ctypes.c_uint16 * 256)(*[p[i * 3 + c] * 257 for i in range(256)]) for c in range(3)]
lt_write("pal8_lzw.tif", "w", [{"fields": base(W, H, 8, 1, 3, 5, 8, [(320, *cmap)]), "chunks": strips(rows_of(idx), 8)}])
check_pil("pal8_lzw.tif")
pal4 = Image.fromarray(rgb).quantize(16)
idx4 = np.array(pal4, dtype=np.uint8)
p4 = pal4.getpalette()[:48]
cmap4 = [(ctypes.c_uint16 * 16)(*[p4[i * 3 + c] * 257 for i in range(16)]) for c in range(3)]
rows4 = [np.packbits(np.unpackbits(r[:, None], axis=1)[:, 4:].reshape(-1)).tobytes() for r in idx4]
lt_write("pal4_none.tif", "wb", [{"fields": base(W, H, 4, 1, 3, 1, 23, [(320, *cmap4)]), "chunks": strips(rows4, 23)}])
check_pil("pal4_none.tif")

# ---------------------------------------------------------------- CMYK
cmyk = np.dstack([rgb[:, :, 0], rgb[:, :, 1], rgb[:, :, 2], gray]).astype(np.uint8)
for name, comp in [("cmyk_none.tif", 1), ("cmyk_lzw.tif", 5)]:
    lt_write(name, "w", [{"fields": base(W, H, 8, 4, 5, comp, 8, [(332, U16(1))]), "chunks": strips(rows_of(cmyk), 8)}])
    check_pil(name)

# ---------------------------------------------------------------- YCbCr (hand subsampled)
def ycbcr_file(name, sh, sv, comp=1):
    r, g, b = [rgb[:, :, c].astype(np.float64) for c in range(3)]
    Y = 0.299 * r + 0.587 * g + 0.114 * b
    Cb = (b - Y) / 1.772 + 128
    Cr = (r - Y) / 1.402 + 128
    rps = sv * 4
    out = []
    for y0 in range(0, H, rps):
        chunk = bytearray()
        for by in range(y0, min(y0 + rps, H), sv):
            for bx in range(0, W, sh):
                ys = []
                cbs, crs = [], []
                for dy in range(sv):
                    for dx in range(sh):
                        y, x = min(by + dy, H - 1), min(bx + dx, W - 1)
                        ys.append(int(round(Y[y, x])))
                        cbs.append(Cb[y, x])
                        crs.append(Cr[y, x])
                chunk += bytes(ys) + bytes([int(round(np.mean(cbs))), int(round(np.mean(crs)))])
        out.append(bytes(chunk))
    rbw = (ctypes.c_float * 6)(0, 255, 128, 255, 128, 255)
    f = base(W, H, 8, 3, 6, comp, rps, [(530, U16(sh), U16(sv)), (532, rbw)])
    lt_write(name, "w", [{"fields": f, "chunks": out}])
    w, h, d = lt_rgba(name)
    add(name, "rgba", w, h, d, tol=2)


ycbcr_file("ycbcr22.tif", 2, 2)
ycbcr_file("ycbcr21_lzw.tif", 2, 1, 5)
ycbcr_file("ycbcr42.tif", 4, 2)

# ---------------------------------------------------------------- L*a*b*
L = (gray.astype(np.float64)).astype(np.uint8)
lab = np.dstack([L, (xx * 3 - 50).astype(np.int8).view(np.uint8), (yy * 4 - 40).astype(np.int8).view(np.uint8)])
lt_write("lab8.tif", "w", [{"fields": base(W, H, 8, 3, 8, 1, 23), "chunks": strips(rows_of(lab), 23)}])
# The TIFF library's own L*a*b* conversion is approximate; the colour
# management module (unoptimised transform) is the reference here.
from PIL import ImageCms
_t = ImageCms.buildTransform(ImageCms.createProfile("LAB"), ImageCms.createProfile("sRGB"), "LAB", "RGB",
                             flags=ImageCms.Flags.NOOPTIMIZE)
_o = ImageCms.applyTransform(Image.open(path("lab8.tif")), _t).convert("RGBA")
add("lab8.tif", "rgba", W, H, _o.tobytes(), tol=1)

# ---------------------------------------------------------------- bilevel
def bw_file(name, mode, comp, extra=(), rps=BW_H, photometric=0, fill=1, tiles=None):
    rows = rows_of(bw_black if photometric == 0 else np.packbits(bw, axis=1))
    if tiles:
        tw, th = tiles
        a = np.zeros((BW_H, (BW_W + tw - 1) // tw * tw), dtype=np.uint8)
        a[:, :BW_W] = 1 - bw if photometric == 0 else bw
        chunks = []
        for ty in range(0, BW_H, th):
            for tx in range(0, a.shape[1], tw):
                t = np.zeros((th, tw), dtype=np.uint8)
                part = a[ty:ty + th, tx:tx + tw]
                t[:part.shape[0], :part.shape[1]] = part
                chunks.append(np.packbits(t, axis=1).tobytes())
        f = base(BW_W, BW_H, 1, 1, photometric, comp, 0, list(extra) + [(322, U32(tw)), (323, U32(th))])
    else:
        chunks = strips(rows, rps)
        f = base(BW_W, BW_H, 1, 1, photometric, comp, rps, extra)
    if fill != 1:
        f.append((266, U16(fill)))
    lt_write(name, mode, [{"fields": f, "chunks": chunks, "tiles": bool(tiles)}])
    check_pil(name)
    add(name, "raw", BW_W, BW_H, (bw_black if photometric == 0 else np.packbits(bw, axis=1)).tobytes())


bw_file("bw_none.tif", "w", 1)
bw_file("bw_packbits.tif", "w", 32773, rps=16)
bw_file("bw_lzw.tif", "w", 5)
bw_file("bw_rle.tif", "w", 2)
bw_file("bw_g3_1d.tif", "w", 3, [(292, U32(0))])
bw_file("bw_g3_2d.tif", "w", 3, [(292, U32(1))], rps=20)
bw_file("bw_g3_2d_fill.tif", "w", 3, [(292, U32(5))])
bw_file("bw_g3_fill2.tif", "w", 3, [(292, U32(1))], fill=2)
bw_file("bw_g4.tif", "w", 4)
bw_file("bw_g4_strips.tif", "wb", 4, rps=13)
bw_file("bw_g4_fill2.tif", "w", 4, fill=2)
bw_file("bw_g4_minblack.tif", "w", 4, photometric=1)
bw_file("bw_g4_tiles.tif", "w", 4, tiles=(64, 32))
bw_file("bw_rle_fill2.tif", "w", 2, fill=2)

# ---------------------------------------------------------------- multipage
pages = [
    {"fields": base(W, H, 8, 1, 1, 5, 8, [(254, U32(2))]), "chunks": strips(rows_of(gray), 8)},
    {"fields": base(W, H, 8, 3, 2, 8, 8, [(254, U32(2))]), "chunks": strips(rows_of(rgb), 8)},
    {"fields": base(BW_W, BW_H, 1, 1, 0, 4, BW_H, [(254, U32(2)), (282, F64(200.0)), (283, F64(100.0)),
                                                       (296, U16(2)), (274, U16(6))]),
     "chunks": [bw_black.tobytes()]},
]
lt_write("multi3.tif", "w", pages)
for i in range(2):
    check_pil("multi3.tif", i)
# Page 3 has orientation 6; PIL hands it back upright.
w, h, d = pil_rgba("multi3.tif", 2)
add("multi3.tif", "oriented", w, h, d, 2)
add("multi3.tif", "rgba", BW_W, BW_H, Image.fromarray(bw * 255).convert("RGBA").tobytes(), 2)

# ---------------------------------------------------------------- hand-built files
def old_lzw(data):
    out, acc, nbits = bytearray(), 0, 0
    def put(code, width):
        nonlocal acc, nbits
        acc |= code << nbits
        nbits += width
        while nbits >= 8:
            out.append(acc & 0xFF)
            acc >>= 8
            nbits -= 8
    table, nxt, width = {}, 258, 9
    put(256, width)
    cur = None
    for b in data:
        if cur is None:
            cur = b
            continue
        if (cur, b) in table:
            cur = table[(cur, b)]
            continue
        put(cur, width)
        table[(cur, b)] = nxt
        nxt += 1
        if nxt > (1 << width) and width < 12:
            width += 1
        if nxt >= 4094:
            put(256, width)
            table, nxt, width = {}, 258, 9
        cur = b
    put(cur, width)
    nxt += 1
    if nxt > (1 << width) and width < 12:
        width += 1
    put(257, width)
    if nbits:
        out.append(acc & 0xFF)
    return bytes(out)


def hand_tiff(name, w, h, fields, strip_list):
    """Minimal little-endian classic TIFF; fields: (tag, type, [values])."""
    body = bytearray(b"II*\0\0\0\0\0")
    offs, counts = [], []
    for s in strip_list:
        offs.append(len(body))
        counts.append(len(s))
        body += s
        if len(body) % 2:
            body += b"\0"
    fields = list(fields) + [(273, 4, offs), (279, 4, counts), (256, 4, [w]), (257, 4, [h])]
    fields.sort()
    ifd = len(body)
    struct.pack_into("<I", body, 4, ifd)
    extra_at = ifd + 2 + 12 * len(fields) + 4
    table, extra = struct.pack("<H", len(fields)), b""
    for tag, ty, vals in fields:
        fmt = {3: "H", 4: "I"}[ty]
        raw = struct.pack("<%d%s" % (len(vals), fmt), *vals)
        if len(raw) <= 4:
            table += struct.pack("<HHI", tag, ty, len(vals)) + raw.ljust(4, b"\0")
        else:
            table += struct.pack("<HHII", tag, ty, len(vals), extra_at + len(extra))
            extra += raw
    body += table + b"\0\0\0\0" + extra
    with open(path(name), "wb") as f:
        f.write(body)


big = np.tile(gray, (8, 8))  # 296x184, big enough for the table to fill
hand_tiff("gray8_oldlzw.tif", big.shape[1], big.shape[0],
          [(258, 3, [8]), (259, 3, [5]), (262, 3, [1]), (277, 3, [1]), (278, 4, [big.shape[0]])],
          [old_lzw(big.tobytes())])
add("gray8_oldlzw.tif", "raw", big.shape[1], big.shape[0], big.tobytes())

# ---------------------------------------------------------------- ImageMagick
Image.fromarray(rgb).save("/tmp/tiffgen_rgb.png")
bw_img.save("/tmp/tiffgen_bw.png")
subprocess.run(["convert", "/tmp/tiffgen_rgb.png", "-compress", "Zip", "-define", "tiff:endian=msb",
                path("im_rgb_zip_msb.tif")], check=True)
check_pil("im_rgb_zip_msb.tif")
subprocess.run(["convert", "/tmp/tiffgen_bw.png", "-compress", "Group4", path("im_g4.tif")], check=True)
check_pil("im_g4.tif")
subprocess.run(["convert", "/tmp/tiffgen_bw.png", "-compress", "Fax", "-define", "tiff:fill-order=lsb",
                path("im_fax_lsb.tif")], check=True)
check_pil("im_fax_lsb.tif")
subprocess.run(["convert", "/tmp/tiffgen_rgb.png", "/tmp/tiffgen_bw.png", "/tmp/tiffgen_rgb.png",
                "-compress", "LZW", path("im_multi.tif")], check=True)
for i in range(3):
    check_pil("im_multi.tif", i)

with open(path("expected.txt"), "w") as f:
    f.write("\n".join(expected) + "\n")
total = sum(os.path.getsize(path(n)) for n in os.listdir(OUT))
print(len(expected), "expectations;", len(os.listdir(OUT)), "files;", total, "bytes")
