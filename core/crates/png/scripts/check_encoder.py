#!/usr/bin/env python3
"""Development cross-check (not run by cargo test): encodes test images with
the encoder (through examples/pngtool), checks that Pillow decodes every
output to exactly the input pixels, and compares file sizes with Pillow's
optimize=True. Usage: python3 -I scripts/check_encoder.py PNGTOOL"""
import io, os, subprocess, sys, tempfile
import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
IMAGES = os.path.join(HERE, "..", "tests", "data", "images")
tool = sys.argv[1]
tmp = tempfile.mkdtemp()


def synthetic():
    yy, xx = np.mgrid[0:120, 0:200]
    g = Image.fromarray(((xx + yy) * 255 // 318).astype(np.uint8), "L")
    bw = Image.fromarray(((xx // 7 + yy // 5) % 2 * 255).astype(np.uint8), "L")
    pal = Image.fromarray(((xx // 13 + yy // 11) % 16).astype(np.uint8), "P")
    pal.putpalette([v for i in range(16) for v in (i * 16, 255 - i * 16, (i * 77) % 256)])
    key = Image.fromarray(np.dstack([xx % 256, yy * 2 % 256, (xx * yy) % 256, np.where((xx // 20 + yy // 20) % 3 == 0, 0, 255)]).astype(np.uint8), "RGBA")
    arr = np.asarray(key).copy(); arr[arr[..., 3] == 0] = [9, 8, 7, 0]
    key = Image.fromarray(arr, "RGBA")
    return {"gradient-gray": g, "checker-1bit": bw, "palette-16": pal, "rgba-key": key}


def load():
    out = {}
    for n in sorted(os.listdir(IMAGES)):
        out[n[:-4]] = Image.open(os.path.join(IMAGES, n))
    out.update(synthetic())
    return out


fails = 0
print("%-15s %9s %9s %9s %9s %9s" % ("image", "pil-opt", "auto", "brute", "brute/pil", "interlace"))
for name, im in load().items():
    rgba = im.convert("RGBA")
    raw = os.path.join(tmp, name + ".rgba")
    open(raw, "wb").write(rgba.tobytes())
    buf = io.BytesIO(); im.save(buf, "PNG", optimize=True)
    pil = len(buf.getvalue())
    sizes = {}
    for strat in ["auto", "brute", "none", "sub", "up", "avg", "paeth", "msad", "entropy"]:
        for il in ([False, True] if strat == "auto" else [False]):
            outp = os.path.join(tmp, "%s-%s-%d.png" % (name, strat, il))
            args = [tool, "encode", raw, str(im.width), str(im.height), outp, strat] + (["interlace"] if il else [])
            subprocess.run(args, check=True, capture_output=True)
            back = Image.open(outp).convert("RGBA").tobytes()
            if back != rgba.tobytes():
                print("PIXEL MISMATCH", name, strat, il); fails += 1
            sizes[(strat, il)] = os.path.getsize(outp)
    print("%-15s %9d %9d %9d %9.3f %9d" % (name, pil, sizes[("auto", False)], sizes[("brute", False)], sizes[("brute", False)] / pil, sizes[("auto", True)]))
print("failures:", fails)
sys.exit(1 if fails else 0)
