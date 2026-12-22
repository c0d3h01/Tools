#!/usr/bin/env python3
"""Opens every encoder output written by `cargo run --example dump -- DIR`
with PIL and prints the PSNR against its source. Development aid only."""
import glob
import os
import sys

import numpy as np
from PIL import Image

d = sys.argv[1]
bad = 0
for jpg in sorted(glob.glob(os.path.join(d, "*.jpg"))):
    base = jpg[:-4]
    w, h = map(int, open(base + ".size").read().split())
    src = np.frombuffer(open(base + ".rgb", "rb").read(), np.uint8).reshape(h, w, 3).astype(float)
    try:
        im = Image.open(jpg)
        im.load()
    except Exception as e:  # noqa: BLE001
        print(f"{os.path.basename(jpg)}: PIL failed: {e}")
        bad += 1
        continue
    dec = np.asarray(im.convert("RGB")).astype(float)
    mse = ((dec - src) ** 2).mean()
    psnr = float("inf") if mse == 0 else 10 * np.log10(255 * 255 / mse)
    print(f"{os.path.basename(jpg):<16} {im.mode:<4} {os.path.getsize(jpg):>7} bytes  PSNR {psnr:6.2f}")
sys.exit(1 if bad else 0)
