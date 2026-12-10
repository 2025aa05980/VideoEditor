"""Draws Framelark's original artwork: the app icon and the bundled stickers.

Run from the repository root: python3 scripts/make_art.py
Everything here is original work under the app's own licence.
"""
from PIL import Image, ImageDraw, ImageFont
import math, os, sys

MIDNIGHT = (0x1F, 0x2A, 0x44)
SUNBEAM = (0xFF, 0xC9, 0x3C)
CORAL = (0xFF, 0x6B, 0x57)
MINT = (0x3D, 0xD9, 0xB0)
PAPER = (0xF6, 0xF3, 0xEE)


def icon(size=1024):
    s = 4  # supersample
    W = size * s
    im = Image.new("RGBA", (W, W), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    pad = int(W * 0.06)
    d.rounded_rectangle([pad, pad, W - pad, W - pad], radius=int(W * 0.22), fill=MIDNIGHT)
    # Yellow play triangle with soft corners.
    cx, cy, r = W * 0.52, W * 0.42, W * 0.22
    pts = [(cx - r * 0.75, cy - r), (cx - r * 0.75, cy + r), (cx + r * 1.0, cy)]
    d.polygon(pts, fill=SUNBEAM)
    # Coral caption bar.
    bw, bh = W * 0.56, W * 0.1
    d.rounded_rectangle([W / 2 - bw / 2, W * 0.72, W / 2 + bw / 2, W * 0.72 + bh], radius=int(bh / 2), fill=CORAL)
    return im.resize((size, size), Image.LANCZOS)


def font(size):
    for f in ["/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", "/Library/Fonts/Arial Bold.ttf", "C:/Windows/Fonts/arialbd.ttf"]:
        if os.path.exists(f):
            return ImageFont.truetype(f, size)
    return ImageFont.load_default()


def badge(text, fill, fg, shape="burst", size=512):
    s = 2
    W = size * s
    im = Image.new("RGBA", (W, W), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    c = W / 2
    if shape == "burst":
        pts = []
        for i in range(32):
            a = math.pi * 2 * i / 32
            r = W * (0.48 if i % 2 == 0 else 0.36)
            pts.append((c + r * math.cos(a), c + r * math.sin(a)))
        d.polygon(pts, fill=MIDNIGHT)
        pts2 = [(c + (x - c) * 0.88, c + (y - c) * 0.88) for x, y in pts]
        d.polygon(pts2, fill=fill)
    elif shape == "bubble":
        d.rounded_rectangle([W * 0.06, W * 0.14, W * 0.94, W * 0.7], radius=int(W * 0.12), fill=MIDNIGHT)
        d.polygon([(W * 0.25, W * 0.66), (W * 0.2, W * 0.9), (W * 0.45, W * 0.66)], fill=MIDNIGHT)
        d.rounded_rectangle([W * 0.09, W * 0.17, W * 0.91, W * 0.67], radius=int(W * 0.1), fill=fill)
        d.polygon([(W * 0.28, W * 0.64), (W * 0.24, W * 0.84), (W * 0.42, W * 0.64)], fill=fill)
        c = W * 0.42
    elif shape == "circle":
        d.ellipse([W * 0.04, W * 0.04, W * 0.96, W * 0.96], fill=MIDNIGHT)
        d.ellipse([W * 0.09, W * 0.09, W * 0.91, W * 0.91], fill=fill)
    f = font(int(W * (0.22 if len(text) <= 4 else 0.15)))
    bbox = d.textbbox((0, 0), text, font=f, stroke_width=int(W * 0.015))
    tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
    d.text((W / 2 - tw / 2 - bbox[0], c - th / 2 - bbox[1]), text, font=f, fill=fg, stroke_width=int(W * 0.015), stroke_fill=MIDNIGHT)
    return im.resize((size, size), Image.LANCZOS)


def heart(size=512):
    s = 2
    W = size * s
    im = Image.new("RGBA", (W, W), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    pts = []
    for i in range(200):
        t = math.pi * 2 * i / 200
        x = 16 * math.sin(t) ** 3
        y = 13 * math.cos(t) - 5 * math.cos(2 * t) - 2 * math.cos(3 * t) - math.cos(4 * t)
        pts.append((W / 2 + x * W / 36, W / 2 - y * W / 36))
    d.polygon(pts, fill=MIDNIGHT)
    d.polygon([(W / 2 + (x - W / 2) * 0.88, W / 2 + (y - W / 2) * 0.88) for x, y in pts], fill=CORAL)
    return im.resize((size, size), Image.LANCZOS)


def shades(size=512):
    s = 2
    W = size * s
    im = Image.new("RGBA", (W, W), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    y = W * 0.4
    d.rectangle([W * 0.04, y, W * 0.96, y + W * 0.06], fill=(10, 10, 10))
    for x0 in (W * 0.08, W * 0.54):
        d.rectangle([x0, y, x0 + W * 0.38, y + W * 0.18], fill=(10, 10, 10))
        for k in range(3):
            d.rectangle([x0 + W * 0.04 * k, y + W * 0.18 + W * 0.04 * k, x0 + W * 0.38 - W * 0.04 * k, y + W * 0.22 + W * 0.04 * k], fill=(10, 10, 10))
        d.rectangle([x0 + W * 0.04, y + W * 0.03, x0 + W * 0.1, y + W * 0.07], fill=(255, 255, 255))
    return im.resize((size, size), Image.LANCZOS)


def arrow(size=512):
    s = 2
    W = size * s
    im = Image.new("RGBA", (W, W), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    pts = [(W * 0.08, W * 0.4), (W * 0.58, W * 0.4), (W * 0.58, W * 0.2), (W * 0.94, W * 0.5), (W * 0.58, W * 0.8), (W * 0.58, W * 0.6), (W * 0.08, W * 0.6)]
    d.polygon(pts, fill=MIDNIGHT)
    d.polygon([(W / 2 + (x - W / 2) * 0.88, W / 2 + (y - W / 2) * 0.82) for x, y in pts], fill=CORAL)
    return im.resize((size, size), Image.LANCZOS)


if __name__ == "__main__":
    root = sys.argv[1] if len(sys.argv) > 1 else "."
    icon().save(os.path.join(root, "src-tauri/icons/app-icon.png"))
    st = os.path.join(root, "media/stickers")
    os.makedirs(st, exist_ok=True)
    badge("WOW", SUNBEAM, PAPER, "burst").save(os.path.join(st, "wow.png"))
    badge("LOL", MINT, PAPER, "circle").save(os.path.join(st, "lol.png"))
    badge("BRUH", CORAL, PAPER, "bubble").save(os.path.join(st, "bruh.png"))
    badge("100", CORAL, PAPER, "circle").save(os.path.join(st, "one-hundred.png"))
    badge("OMG", MINT, PAPER, "burst").save(os.path.join(st, "omg.png"))
    badge("NOPE", SUNBEAM, PAPER, "bubble").save(os.path.join(st, "nope.png"))
    heart().save(os.path.join(st, "heart.png"))
    shades().save(os.path.join(st, "deal-with-it-shades.png"))
    arrow().save(os.path.join(st, "arrow.png"))
    print("art written")
