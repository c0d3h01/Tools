#!/usr/bin/env python3
"""Generates the quantizer and encoder test images in tests/data/images:

- photo.png: a synthetic landscape (multi-octave noise terrain, sky
  gradient, grain), with the colour statistics of a photograph;
- screenshot.png: a user interface with text, flat panels, a gradient and
  an inset picture;
- icon.png: an RGBA badge with soft edges and a translucent shadow.

sample-image.png is copied from the Tools repository's testdata.
"""
import os, shutil
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "tests", "data", "images")
rng = np.random.default_rng(20261216)


def value_noise(h, w, octaves=6):
    total = np.zeros((h, w))
    amp = 1.0
    for o in range(octaves):
        gh, gw = 2 + (h >> (octaves - o)), 2 + (w >> (octaves - o))
        grid = rng.random((gh, gw))
        img = Image.fromarray((grid * 255).astype(np.uint8)).resize((w, h), Image.BICUBIC)
        total += amp * (np.asarray(img, dtype=float) / 255.0)
        amp *= 0.5
    return (total - total.min()) / (total.max() - total.min())


def photo(w=240, h=160):
    y = np.linspace(0, 1, h)[:, None]
    x = np.linspace(0, 1, w)[None, :]
    sky = np.stack([120 + 80 * y + 0 * x, 160 + 60 * y + 0 * x, 230 - 20 * y + 0 * x], -1)
    terrain = value_noise(h, w)
    ridge = 0.45 + 0.25 * value_noise(1, w, 4)[0][None, :]
    land_mask = np.clip((y - ridge + 0.03 * terrain) * 25, 0, 1)[..., None]
    t = value_noise(h, w)[..., None]
    land = np.concatenate([40 + 90 * t, 70 + 110 * t, 30 + 50 * t], -1)
    light = 0.7 + 0.5 * value_noise(h, w, 3)[..., None]
    img = sky * (1 - land_mask) + land * light * land_mask
    clouds = np.clip(value_noise(h, w, 5) - 0.55, 0, 1)[..., None] * 3 * (1 - land_mask)
    img = img * (1 - clouds) + 245 * clouds
    img += rng.normal(0, 4, img.shape)
    im = Image.fromarray(np.clip(img, 0, 255).astype(np.uint8), "RGB")
    return im.filter(ImageFilter.GaussianBlur(0.6))


def screenshot(inset, w=320, h=200):
    im = Image.new("RGB", (w, h), (248, 249, 251))
    d = ImageDraw.Draw(im)
    d.rectangle([0, 0, w, 24], fill=(32, 41, 64))
    try:
        font = ImageFont.load_default(12)
        big = ImageFont.load_default(16)
    except TypeError:
        font = big = ImageFont.load_default()
    d.text((8, 5), "Compress image - Tools", fill=(255, 255, 255), font=font)
    for i in range(3):
        d.ellipse([w - 20 - 16 * i, 7, w - 10 - 16 * i, 17], fill=[(237, 85, 59), (246, 189, 64), (92, 184, 92)][i])
    d.rectangle([0, 24, 70, h], fill=(236, 239, 244))
    for i, label in enumerate(["Merge", "Split", "Compress", "Resize", "Convert", "Crop"]):
        if i == 2:
            d.rectangle([4, 32 + i * 22, 66, 50 + i * 22], fill=(210, 224, 250))
        d.text((10, 35 + i * 22), label, fill=(40, 44, 52), font=font)
    d.text((82, 32), "Make images smaller", fill=(20, 24, 32), font=big)
    d.text((82, 54), "Files never leave your device.", fill=(90, 96, 110), font=font)
    for x in range(82, 310):
        c = int(70 + (x - 82) * 0.6)
        d.line([x, 74, x, 84], fill=(c, 120, 220 - c // 3))
    im.paste(inset.resize((110, 74), Image.LANCZOS), (82, 96))
    d.rounded_rectangle([204, 96, 310, 120], radius=6, fill=(37, 99, 235))
    d.text((216, 101), "Compress image", fill=(255, 255, 255), font=font)
    d.rounded_rectangle([204, 128, 310, 152], radius=6, outline=(160, 168, 180), width=1, fill=(255, 255, 255))
    d.text((216, 133), "Quality 75%", fill=(40, 44, 52), font=font)
    d.text((82, 178), "Before 1.2 MB  After 310 KB  -74%", fill=(22, 128, 61), font=font)
    return im


def icon(s=128):
    yy, xx = np.mgrid[0:s, 0:s].astype(float)
    cx = cy = s / 2 - 4
    r = np.hypot(xx - cx, yy - cy)
    rad = s * 0.38
    body_a = np.clip(rad - r + 0.5, 0, 1)
    sr = np.hypot(xx - cx - 6, yy - cy - 8)
    shadow_a = np.clip((rad + 6 - sr) / 14, 0, 1) * 0.45
    t = np.clip((xx + yy) / (2 * s), 0, 1)
    col = np.stack([255 * (1 - t) + 40 * t, 90 + 100 * t, 60 + 180 * t], -1)
    hl = np.clip(1 - np.hypot(xx - cx + 15, yy - cy + 15) / 30, 0, 1)[..., None]
    col = col * (1 - hl * 0.6) + 255 * hl * 0.6
    a = body_a + shadow_a * (1 - body_a)
    rgb = (col * body_a[..., None]) / np.maximum(a[..., None], 1e-6)
    rgba = np.concatenate([np.clip(rgb, 0, 255), (a * 255)[..., None]], -1)
    rgba[a == 0] = 0
    return Image.fromarray(np.round(rgba).astype(np.uint8), "RGBA")


os.makedirs(OUT, exist_ok=True)
p = photo()
p.save(os.path.join(OUT, "photo.png"))
screenshot(p).save(os.path.join(OUT, "screenshot.png"))
icon().save(os.path.join(OUT, "icon.png"))
shutil.copy("/home/user/tools/testdata/sample-image.png", os.path.join(OUT, "sample-image.png"))
for n in sorted(os.listdir(OUT)):
    print(n, os.path.getsize(os.path.join(OUT, n)))
