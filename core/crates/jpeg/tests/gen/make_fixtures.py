#!/usr/bin/env python3
"""Generates the JPEG fixtures in ../data with PIL and ImageMagick.

Run from anywhere: python3 make_fixtures.py
Needs python3 with PIL and numpy, and ImageMagick's `convert`. The output is
committed so `cargo test` never needs these tools.

For every fixture NAME.jpg it writes NAME.ref (the pixels PIL decodes, raw,
row by row; CMYK as PIL returns it, i.e. not inverted) and a line in
manifest.txt: name width height channels.
Encoder reference numbers go to encoder.txt.
"""
import io
import os
import struct
import subprocess
import sys
import tempfile

import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "data")
os.makedirs(OUT, exist_ok=True)


def photo(w, h, seed):
    """A procedural photo-like picture: smooth 1/f fields, soft and hard
    edges, and fine noise."""
    rng = np.random.default_rng(seed)
    y, x = np.mgrid[0:h, 0:w].astype(np.float64)
    chans = []
    base = np.zeros((h, w))
    for octave in range(1, 7):
        for _ in range(3):
            fx, fy = rng.normal(size=2) * octave * 0.02
            ph = rng.uniform(0, 2 * np.pi)
            base += np.sin(x * fx * 6 + y * fy * 6 + ph) / octave
    for c in range(3):
        f = base * 40 + 128
        for _ in range(4):
            fx, fy = rng.normal(size=2) * 0.05
            f += 20 * np.sin(x * fx + y * fy + rng.uniform(0, 6))
        chans.append(f)
    img = np.stack(chans, axis=-1)
    # Soft discs.
    for _ in range(4):
        cx, cy, r = rng.uniform(0, w), rng.uniform(0, h), rng.uniform(5, max(6, min(w, h) / 3))
        d = np.sqrt((x - cx) ** 2 + (y - cy) ** 2)
        a = np.clip((r - d) / 2.0, 0, 1)[..., None]
        img = img * (1 - a) + a * rng.uniform(0, 255, size=3)
    # A hard-edged bar and fine detail.
    x0, y0 = int(w * 0.6), int(h * 0.2)
    img[y0 : y0 + max(1, h // 5), x0 : x0 + max(1, w // 4)] = rng.uniform(0, 255, size=3)
    img[:, :: max(2, w // 13)] *= 0.85
    img += rng.normal(0, 4, size=img.shape)
    return Image.fromarray(np.clip(img, 0, 255).round().astype(np.uint8), "RGB")


manifest = []


def ref(name, im):
    """Writes PIL's decode of NAME.jpg."""
    im.load()
    data = im.tobytes()
    with open(os.path.join(OUT, name + ".ref"), "wb") as f:
        f.write(data)
    manifest.append(f"{name} {im.width} {im.height} {len(im.getbands())}")


def save_pil(name, im, **kw):
    path = os.path.join(OUT, name + ".jpg")
    im.save(path, "JPEG", **kw)
    ref(name, Image.open(path))
    return path


def save_im(name, src, *args):
    with tempfile.TemporaryDirectory() as d:
        png = os.path.join(d, "src.png")
        src.save(png)
        path = os.path.join(OUT, name + ".jpg")
        subprocess.run(["convert", png, *args, path], check=True)
    ref(name, Image.open(path))
    return path


src = photo(100, 75, 1)
src.save(os.path.join(HERE, "src_100x75.png"))

save_pil("b420", src, quality=85, subsampling=2)
save_pil("b444", src, quality=90, subsampling=0)
save_pil("b422", src, quality=80, subsampling=1)
save_pil("q20", src, quality=20, subsampling=2)
save_pil("q100", src, quality=100, subsampling=0)
save_pil("opt420", src, quality=75, subsampling=2, optimize=True)
save_im("b440", src, "-quality", "85", "-sampling-factor", "1x2,1x1,1x1")
save_im("s411", src, "-quality", "85", "-sampling-factor", "4x1,1x1,1x1")
save_im("s31", src, "-quality", "85", "-sampling-factor", "3x1,1x1,1x1")
save_im("s32", src, "-quality", "85", "-sampling-factor", "3x2,1x1,1x1")
save_im("s_mixed", src, "-quality", "85", "-sampling-factor", "2x2,1x2,2x1")
save_pil("gray", src.convert("L"), quality=85)
save_pil("prog420", src, quality=85, subsampling=2, progressive=True)
save_pil("prog444", src, quality=90, subsampling=0, progressive=True)
save_pil("prog_gray", src.convert("L"), quality=80, progressive=True)
save_pil("prog_q20", src, quality=20, subsampling=2, progressive=True)
save_im("prog_im", src, "-quality", "80", "-interlace", "JPEG", "-sampling-factor", "2x1,1x1,1x1")
save_pil("rst420", src, quality=85, subsampling=2, restart_marker_blocks=1)
save_pil("rst_rows", src, quality=85, subsampling=0, restart_marker_rows=1)
save_pil("prog_rst", src, quality=85, subsampling=2, progressive=True, restart_marker_blocks=2)
save_pil("tiny1x1", photo(1, 1, 3), quality=90)
save_pil("odd17x9", photo(17, 9, 4), quality=90, subsampling=2)
save_pil("odd17x9p", photo(17, 9, 4), quality=90, subsampling=2, progressive=True)
save_pil("odd1001x3", photo(1001, 3, 5), quality=85, subsampling=2)
save_pil("odd3x1001", photo(3, 1001, 6), quality=85, subsampling=1)
save_pil("odd2x2", photo(2, 2, 7), quality=85, subsampling=2)

# 16-bit quantisation tables (extended sequential, SOF1).
qt16 = [[min(65535, 300 + 7 * i) for i in range(64)], [min(65535, 2000 + 50 * i) for i in range(64)]]
qt16[0][0] = 2
qt16[1][0] = 3
try:
    save_pil("qt16", src, qtables=qt16, subsampling=2)
except Exception as e:  # noqa: BLE001
    print("PIL refused 16-bit tables:", e, file=sys.stderr)

# The same file with its 8-bit tables rewritten as 16-bit ones (Pq = 1).
def widen_dqt(data):
    out = bytearray()
    i = 2
    out += data[:2]
    while i < len(data):
        assert data[i] == 0xFF
        m = data[i + 1]
        if m == 0xDA:
            out += data[i:]
            break
        n = struct.unpack(">H", data[i + 2 : i + 4])[0]
        seg = data[i + 4 : i + 2 + n]
        if m == 0xDB:
            body = bytearray()
            j = 0
            while j < len(seg):
                pq, tq = seg[j] >> 4, seg[j] & 15
                assert pq == 0
                body.append(0x10 | tq)
                for v in seg[j + 1 : j + 65]:
                    body += struct.pack(">H", v)
                j += 65
            out += b"\xff\xdb" + struct.pack(">H", len(body) + 2) + body
        else:
            out += data[i : i + 2 + n]
        i += 2 + n
    return bytes(out)


with open(os.path.join(OUT, "b444.jpg"), "rb") as f:
    wide = widen_dqt(f.read())
with open(os.path.join(OUT, "qt16w.jpg"), "wb") as f:
    f.write(wide)
ref("qt16w", Image.open(io.BytesIO(wide)))

# CMYK (Adobe marker, transform 0, inverted storage).
cmyk = src.convert("CMYK")
save_pil("cmyk", cmyk, quality=90)
save_im("cmyk_im", src, "-colorspace", "CMYK", "-quality", "90")


# YCCK: PIL writes 4-channel data as given (after its own inversion), so
# store inverted Y, Cb, Cr, K and patch the Adobe transform byte to 2.
def rgb_to_ycc(r, g, b):
    y = 0.299 * r + 0.587 * g + 0.114 * b
    cb = -0.168736 * r - 0.331264 * g + 0.5 * b + 128
    cr = 0.5 * r - 0.418688 * g - 0.081312 * b + 128
    return y, cb, cr


c = np.asarray(cmyk).astype(np.float64)
# Stored (Adobe) CMYK is 255 - ink. YCCK holds the YCbCr of R = 255 - C_stored,
# G = 255 - M_stored, B = 255 - Y_stored, with K stored as is.
stored = 255 - c
y, cb, cr = rgb_to_ycc(255 - stored[..., 0], 255 - stored[..., 1], 255 - stored[..., 2])
ycck_stored = np.stack([y, cb, cr, stored[..., 3]], axis=-1)
# PIL inverts CMYK on save, so pre-invert.
to_save = Image.fromarray(np.clip(255 - ycck_stored, 0, 255).round().astype(np.uint8), "CMYK")
buf = io.BytesIO()
to_save.save(buf, "JPEG", quality=92)
data = bytearray(buf.getvalue())
k = data.find(b"Adobe")
assert k > 0
assert data[k + 11] == 0, data[k + 11]
data[k + 11] = 2
with open(os.path.join(OUT, "ycck.jpg"), "wb") as f:
    f.write(data)
ref("ycck", Image.open(io.BytesIO(bytes(data))))

# EXIF orientations, plus GPS on one of them.
small = photo(16, 8, 9)
for o in range(1, 9):
    ex = Image.Exif()
    ex[0x0112] = o
    ex[0x010F] = "Maker"
    save_pil(f"exif{o}", small, quality=80, exif=ex.tobytes())

# ICC profile, big enough to need two APP2 chunks.
icc = bytes((i * 7 + 3) % 256 for i in range(70000))
save_pil("icc", small, quality=80, icc_profile=icc)

# Comment and JFIF density.
save_pil("dpi", small, quality=80, dpi=(300, 150), comment=b"hello comment")

# Truncated files.
with open(os.path.join(OUT, "b420.jpg"), "rb") as f:
    full = f.read()
with open(os.path.join(OUT, "trunc420.jpg"), "wb") as f:
    f.write(full[: int(len(full) * 0.6)])
with open(os.path.join(OUT, "prog420.jpg"), "rb") as f:
    full = f.read()
with open(os.path.join(OUT, "trunc_prog.jpg"), "wb") as f:
    f.write(full[: int(len(full) * 0.5)])

# Damaged restart file: corrupt a run of bytes in the middle of the scan.
with open(os.path.join(OUT, "rst420.jpg"), "rb") as f:
    d = bytearray(f.read())
sos = d.find(b"\xff\xda")
mid = sos + (len(d) - sos) // 2
for i in range(mid, mid + 40):
    if d[i] != 0xFF and d[i - 1] != 0xFF:
        d[i] = (d[i] * 31 + 17) & 0xFF
        if d[i] == 0xFF:
            d[i] = 0xFE
with open(os.path.join(OUT, "rst_damaged.jpg"), "wb") as f:
    f.write(d)

with open(os.path.join(OUT, "manifest.txt"), "w") as f:
    f.write("\n".join(manifest) + "\n")

# Encoder references: a larger source and PIL's sizes and PSNR.
enc = photo(256, 192, 11)
with open(os.path.join(OUT, "enc_src.rgb"), "wb") as f:
    f.write(enc.tobytes())
a = np.asarray(enc).astype(np.float64)
lines = []
for q in (50, 75, 90):
    for sub, name in ((2, "420"), (1, "422"), (0, "444")):
        for opt in (False, True):
            b = io.BytesIO()
            enc.save(b, "JPEG", quality=q, subsampling=sub, optimize=opt)
            dec = np.asarray(Image.open(io.BytesIO(b.getvalue())).convert("RGB")).astype(np.float64)
            mse = ((dec - a) ** 2).mean()
            psnr = 10 * np.log10(255 * 255 / mse)
            lines.append(f"{q} {name} {int(opt)} {len(b.getvalue())} {psnr:.3f}")
with open(os.path.join(OUT, "encoder.txt"), "w") as f:
    f.write("# quality subsampling optimized pil_bytes pil_psnr\n" + "\n".join(lines) + "\n")
print("ok", len(manifest), "fixtures")
