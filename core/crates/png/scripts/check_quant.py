#!/usr/bin/env python3
"""Development comparison (not run by cargo test): quantizer error and lossy
PNG size against Pillow's quantize(). Usage:
    python3 -I scripts/check_quant.py PNGTOOL [--write-floors]
PSNR is over all four RGBA channels (peak 255)."""
import io, os, subprocess, sys, tempfile
import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
IMAGES = os.path.join(HERE, "..", "tests", "data", "images")
tool = sys.argv[1]
tmp = tempfile.mkdtemp()


def psnr(a, b):
    mse = np.mean((a.astype(float) - b.astype(float)) ** 2)
    return mse, (99.0 if mse == 0 else 10 * np.log10(255 * 255 / mse))


rows = []
print("%-13s %4s | %9s %7s | %9s %7s %7s | %8s %8s %8s" % ("image", "n", "pil mse", "psnr", "ours mse", "psnr", "dith", "pil KB", "ours KB", "dith KB"))
for name in sorted(os.listdir(IMAGES)):
    path = os.path.join(IMAGES, name)
    im = Image.open(path)
    rgba = np.asarray(im.convert("RGBA"))
    for n in (256, 64, 16):
        q = im.quantize(n) if im.mode != "RGBA" else im.quantize(n, method=Image.Quantize.FASTOCTREE)
        pil_rgba = np.asarray(q.convert("RGBA"))
        pm, pp = psnr(rgba, pil_rgba)
        b = io.BytesIO(); q.save(b, "PNG", optimize=True); pil_size = len(b.getvalue())
        res = {}
        for d in ("0", "0.5"):
            raw = os.path.join(tmp, "q.rgba")
            subprocess.run([tool, "quant", path, str(n), d, raw], check=True, capture_output=True)
            ours = np.frombuffer(open(raw, "rb").read(), np.uint8).reshape(rgba.shape)
            out = os.path.join(tmp, "l.png")
            r = subprocess.run([tool, "lossy", path, str(n), d, out], check=True, capture_output=True)
            back = np.asarray(Image.open(out).convert("RGBA"))
            assert (back == ours).all() or (back == rgba).all(), "lossy PNG pixels differ"
            res[d] = psnr(rgba, ours) + (os.path.getsize(out),)
        om, op, osz = res["0"]
        dm, dp, dsz = res["0.5"]
        print("%-13s %4d | %9.2f %7.2f | %9.2f %7.2f %7.2f | %8.1f %8.1f %8.1f" % (name[:-4], n, pm, pp, om, op, dp, pil_size / 1024, osz / 1024, dsz / 1024))
        rows.append((name, n, pp, op, dp))
if "--write-floors" in sys.argv:
    with open(os.path.join(IMAGES, "..", "quant_floors.txt"), "w") as f:
        f.write("# image colours pillow_psnr ours_psnr_no_dither ours_psnr_dither_0.5 (dB, RGBA)\n")
        for r in rows:
            f.write("%s %d %.2f %.2f %.2f\n" % r)
