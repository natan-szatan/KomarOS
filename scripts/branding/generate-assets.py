#!/usr/bin/env python3
"""Generate the KomarOS visual identity from one geometry source.

The reference artwork is a circuit-board mosquito: a chip-shaped thorax, two
pairs of traced wings, antennae and six segmented legs, in mint/cyan line art on
graphite. This script reconstructs it as reproducible vector primitives, then
renders PNG/ICO variants with Pillow. No third-party design file is required.

Usage:
    python scripts/branding/generate-assets.py [--out assets/branding]

Requires Pillow (pip install pillow). Text is rendered with Segoe UI when
available, otherwise DejaVu Sans/Arial; the raster output never embeds a font.
"""

from __future__ import annotations

import argparse
import math
import os
import random
import struct
import sys
from pathlib import Path

try:
    from PIL import Image, ImageDraw, ImageFilter, ImageFont
except ImportError:
    sys.exit("Pillow is required: pip install pillow")

# ---------------------------------------------------------------- palette

BG = (9, 11, 16, 255)
SURFACE = (21, 25, 35, 255)
SURFACE_LIGHT = (28, 35, 48, 255)
GREEN = (66, 217, 165, 255)
GREEN_BRIGHT = (80, 230, 181, 255)
CYAN = (98, 201, 197, 255)
WHITE = (244, 247, 250, 255)
MUTED = (146, 155, 170, 255)
BORDER = (40, 49, 60, 255)
WARNING = (232, 183, 90, 255)
DANGER = (255, 82, 104, 255)

SS = 4  # supersampling for icons and logos

FONT_BOLD_CANDIDATES = [
    r"C:\Windows\Fonts\segoeuib.ttf",
    r"C:\Windows\Fonts\arialbd.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
]
FONT_REGULAR_CANDIDATES = [
    r"C:\Windows\Fonts\segoeui.ttf",
    r"C:\Windows\Fonts\arial.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
]


def load_font(candidates, size):
    for path in candidates:
        if os.path.exists(path):
            try:
                return ImageFont.truetype(path, size)
            except OSError:
                continue
    return ImageFont.load_default()


# ---------------------------------------------------------------- primitives

# An op is one of:
#   ("line", [(x, y), ...], colour, width)
#   ("poly", [(x, y), ...], colour, width, filled)
#   ("ellipse", (x, y, rx, ry), colour, width, filled)
#   ("circle", (x, y, r), colour, width, filled)
# Coordinates are normalised to roughly [-1, 1] with y pointing down.


def circle(x, y, r, color=GREEN, width=0.012, filled=False):
    return ("circle", (x, y, r), color, width, filled)


def ellipse(x, y, rx, ry, color=GREEN, width=0.012, filled=False):
    return ("ellipse", (x, y, rx, ry), color, width, filled)


def line(points, color=GREEN, width=0.012):
    return ("line", points, color, width)


def poly(points, color=GREEN, width=0.012, filled=False):
    return ("poly", points, color, width, filled)


def mirrored(ops):
    """Mirror ops across x=0, preserving order."""
    flipped = []
    for op in ops:
        kind = op[0]
        if kind == "line":
            _, points, color, width = op
            flipped.append(("line", [(-x, y) for x, y in points], color, width))
        elif kind == "poly":
            _, points, color, width, filled = op
            flipped.append(("poly", [(-x, y) for x, y in points], color, width, filled))
        elif kind == "ellipse":
            _, (x, y, rx, ry), color, width, filled = op
            flipped.append((kind, (-x, y, rx, ry), color, width, filled))
        elif kind == "circle":
            _, (x, y, r), color, width, filled = op
            flipped.append((kind, (-x, y, r), color, width, filled))
    return flipped


def mascot_ops():
    ops = []
    # wings: upper and lower pairs, traced with circuit lines
    upper_left = [(-0.18, -0.17), (-0.52, -0.33), (-0.9, -0.42), (-1.02, -0.25),
                  (-0.86, -0.06), (-0.45, 0.0), (-0.2, -0.03)]
    lower_left = [(-0.2, 0.1), (-0.55, 0.22), (-0.8, 0.42), (-0.72, 0.56),
                  (-0.42, 0.48), (-0.2, 0.28)]
    for wing in (upper_left, lower_left):
        ops.append(poly(wing, GREEN, 0.012))
    # wing traces
    ops += [
        line([(-0.28, -0.19), (-0.55, -0.28), (-0.78, -0.33)], CYAN, 0.007),
        line([(-0.55, -0.28), (-0.6, -0.15), (-0.8, -0.12)], CYAN, 0.006),
        line([(-0.72, -0.31), (-0.76, -0.22)], CYAN, 0.006),
        circle(-0.8, -0.12, 0.018, GREEN_BRIGHT, 0.006),
        circle(-0.78, -0.33, 0.015, GREEN_BRIGHT, 0.006),
        line([(-0.3, 0.18), (-0.55, 0.28), (-0.65, 0.4)], CYAN, 0.006),
        line([(-0.55, 0.28), (-0.45, 0.18)], CYAN, 0.005),
        circle(-0.66, 0.42, 0.015, GREEN_BRIGHT, 0.006),
    ]
    left_wing = ops
    wings = left_wing + mirrored(left_wing)

    # legs: three pairs, two segments each, node at the end
    legs = []
    for start, joint, end in [
        ((-0.12, 0.22), (-0.36, 0.3), (-0.58, 0.24)),
        ((-0.1, 0.34), (-0.42, 0.52), (-0.56, 0.72)),
        ((-0.02, 0.44), (-0.22, 0.72), (-0.34, 0.95)),
    ]:
        legs.append(line([start, joint], GREEN, 0.012))
        legs.append(line([joint, end], GREEN, 0.012))
        legs.append(circle(end[0], end[1], 0.024, GREEN_BRIGHT, 0.007))
        legs.append(circle(joint[0], joint[1], 0.016, CYAN, 0.005))
    legs = legs + mirrored(legs)

    # abdomen / thorax
    body = []
    body.append(poly([(-0.11, 0.4), (0.11, 0.4), (0.15, 0.6), (0, 0.86), (-0.15, 0.6)],
                     GREEN, 0.013))
    body.append(line([(-0.1, 0.52), (0.1, 0.52)], CYAN, 0.006))
    body.append(line([(-0.08, 0.63), (0.08, 0.63)], CYAN, 0.006))
    body.append(line([(0, 0.86), (0, 0.98)], GREEN, 0.012))
    # chip
    body.append(poly([(-0.17, -0.15), (0.17, -0.15), (0.2, -0.1), (0.2, 0.26),
                      (0.15, 0.32), (-0.15, 0.32), (-0.2, 0.26), (-0.2, -0.1)],
                     GREEN, 0.014))
    # chip pins
    for y in (-0.08, 0.02, 0.12):
        body.append(line([(-0.2, y), (-0.26, y)], CYAN, 0.008))
        body.append(line([(0.2, y), (0.26, y)], CYAN, 0.008))
    body.append(circle(0, 0.08, 0.045, GREEN_BRIGHT, 0.01, filled=True))

    # head
    head = [
        ellipse(0, -0.3, 0.17, 0.14, GREEN, 0.013),
        circle(-0.07, -0.32, 0.033, GREEN, 0.009),
        circle(0.07, -0.32, 0.033, GREEN, 0.009),
        # antennae
        line([(-0.07, -0.42), (-0.14, -0.58), (-0.24, -0.76)], CYAN, 0.008),
        line([(0.07, -0.42), (0.14, -0.58), (0.24, -0.76)], CYAN, 0.008),
        circle(-0.24, -0.76, 0.022, GREEN_BRIGHT, 0.007),
        circle(0.24, -0.76, 0.022, GREEN_BRIGHT, 0.007),
    ]
    return wings + legs + body + head


def module_ops(name):
    """Simple line-art module icons in the same visual language."""
    ops = []
    if name == "ai-models":
        ops += [poly([(-0.55, -0.1), (-0.35, -0.35), (0, -0.42), (0.35, -0.35), (0.55, -0.1),
                      (0.45, 0.25), (0.2, 0.45), (0, 0.3), (-0.2, 0.45), (-0.45, 0.25)], GREEN, 0.05)]
        for x, y in [(-0.25, -0.15), (0, -0.25), (0.25, -0.15), (0, 0.08)]:
            ops.append(circle(x, y, 0.055, GREEN_BRIGHT, 0.03, True))
        ops += [line([(-0.25, -0.15), (0, -0.25), (0.25, -0.15)], CYAN, 0.03),
                line([(-0.25, -0.15), (0, 0.08), (0.25, -0.15)], CYAN, 0.03)]
    elif name == "agents":
        for x, y in [(-0.45, 0.2), (0.45, 0.2), (0, -0.4)]:
            ops.append(circle(x, y, 0.16, GREEN, 0.05))
            ops.append(circle(x, y - 0.04, 0.03, GREEN_BRIGHT, 0.02, True))
        ops += [line([(-0.29, 0.08), (-0.16, -0.24)], CYAN, 0.035),
                line([(0.29, 0.08), (0.16, -0.24)], CYAN, 0.035),
                line([(-0.3, 0.28), (0.3, 0.28)], CYAN, 0.035)]
    elif name == "code":
        ops += [poly([(-0.55, -0.35), (0.55, -0.35), (0.65, -0.2), (0.65, 0.3), (0.5, 0.45),
                      (-0.5, 0.45), (-0.65, 0.3), (-0.65, -0.2)], GREEN, 0.05)]
        ops += [line([(-0.28, -0.12), (-0.42, 0.02), (-0.28, 0.16)], CYAN, 0.05),
                line([(0.28, -0.12), (0.42, 0.02), (0.28, 0.16)], CYAN, 0.05),
                line([(0.08, -0.2), (-0.08, 0.24)], GREEN_BRIGHT, 0.045)]
    elif name == "terminal":
        ops += [poly([(-0.62, -0.4), (0.62, -0.4), (0.7, -0.3), (0.7, 0.32), (0.6, 0.42),
                      (-0.6, 0.42), (-0.7, 0.32), (-0.7, -0.3)], GREEN, 0.05)]
        ops += [line([(-0.42, -0.15), (-0.2, 0.05), (-0.42, 0.24)], CYAN, 0.055),
                line([(-0.05, 0.24), (0.36, 0.24)], GREEN_BRIGHT, 0.05)]
    elif name == "hardware":
        ops += [poly([(-0.4, -0.4), (0.4, -0.4), (0.4, 0.4), (-0.4, 0.4)], GREEN, 0.05)]
        ops.append(poly([(-0.18, -0.18), (0.18, -0.18), (0.18, 0.18), (-0.18, 0.18)], CYAN, 0.04))
        for d in (-0.25, 0, 0.25):
            ops.append(line([(-0.4, d), (-0.58, d)], GREEN_BRIGHT, 0.04))
            ops.append(line([(0.4, d), (0.58, d)], GREEN_BRIGHT, 0.04))
            ops.append(line([(d, -0.4), (d, -0.58)], GREEN_BRIGHT, 0.04))
            ops.append(line([(d, 0.4), (d, 0.58)], GREEN_BRIGHT, 0.04))
    elif name == "security":
        ops += [poly([(0, -0.55), (0.45, -0.35), (0.4, 0.15), (0, 0.55), (-0.4, 0.15), (-0.45, -0.35)],
                     GREEN, 0.05)]
        ops += [circle(0, -0.05, 0.1, CYAN, 0.045),
                line([(0, 0.05), (0, 0.3)], CYAN, 0.045)]
    elif name == "network":
        ops.append(circle(0, 0, 0.11, GREEN_BRIGHT, 0.04, True))
        for angle in range(0, 360, 60):
            rad = math.radians(angle)
            x, y = 0.48 * math.cos(rad), 0.48 * math.sin(rad)
            ops.append(line([(0.11 * math.cos(rad), 0.11 * math.sin(rad)), (x, y)], CYAN, 0.035))
            ops.append(circle(x, y, 0.08, GREEN, 0.04))
    elif name == "storage":
        for i, y in enumerate((-0.32, 0.0, 0.32)):
            ops.append(poly([(-0.5, y - 0.13), (0.5, y - 0.13), (0.55, y - 0.03),
                             (0.55, y + 0.13), (-0.5, y + 0.13)], GREEN, 0.045))
            ops.append(circle(0.36, y, 0.035, GREEN_BRIGHT, 0.02, True))
            ops.append(line([(-0.42, y), (-0.15, y)], CYAN, 0.025))
    elif name == "power":
        ops += [poly([(-0.4, -0.3), (0.4, -0.3), (0.5, -0.2), (0.5, 0.35), (0.4, 0.45),
                      (-0.4, 0.45), (-0.5, 0.35), (-0.5, -0.2)], GREEN, 0.05),
                line([(-0.15, -0.3), (-0.15, -0.45)], GREEN, 0.05),
                line([(0.15, -0.3), (0.15, -0.45)], GREEN, 0.05),
                poly([(0.02, -0.12), (-0.16, 0.12), (0.0, 0.12), (-0.08, 0.34), (0.18, 0.02),
                      (0.02, 0.02)], GREEN_BRIGHT, 0.03, True)]
    elif name == "settings":
        ops.append(circle(0, 0, 0.2, GREEN, 0.05))
        ops.append(circle(0, 0, 0.07, CYAN, 0.04))
        for angle in range(0, 360, 45):
            rad = math.radians(angle)
            ops.append(line([(0.26 * math.cos(rad), 0.26 * math.sin(rad)),
                             (0.46 * math.cos(rad), 0.46 * math.sin(rad))], GREEN, 0.07))
    elif name == "plugins":
        ops += [poly([(-0.45, -0.4), (0.05, -0.4), (0.05, -0.22), (0.2, -0.22), (0.25, -0.1),
                      (0.45, -0.1), (0.45, 0.42), (-0.45, 0.42)], GREEN, 0.05)]
        ops.append(circle(0.45, 0.16, 0.14, CYAN, 0.045))
    elif name == "installer":
        ops += [line([(0, -0.5), (0, 0.08)], GREEN, 0.055),
                line([(-0.2, -0.12), (0, 0.1), (0.2, -0.12)], GREEN_BRIGHT, 0.055),
                poly([(-0.5, 0.22), (0.5, 0.22), (0.5, 0.42), (-0.5, 0.42)], CYAN, 0.045),
                line([(-0.28, 0.32), (0.28, 0.32)], GREEN, 0.035)]
    else:
        ops.append(circle(0, 0, 0.4, GREEN, 0.05))
    return ops


# ---------------------------------------------------------------- rasteriser


def render_ops(size, ops, background=None, padding=0.12, stroke_scale=1.0, glow=True):
    """Render primitives to an RGBA image with supersampling."""
    hi = size * SS
    image = Image.new("RGBA", (hi, hi), background or (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    scale = (hi * (1 - 2 * padding)) / 2.0
    cx = cy = hi / 2.0

    def px(point):
        return (cx + point[0] * scale, cy + point[1] * scale)

    def width(value):
        return max(1, int(value * scale * stroke_scale))

    if glow:
        glow_layer = Image.new("RGBA", (hi, hi), (0, 0, 0, 0))
        gdraw = ImageDraw.Draw(glow_layer)
        for op in ops:
            draw_op(gdraw, op, px, lambda w: width(w) * 4, glow=True)
        glow_layer = glow_layer.filter(ImageFilter.GaussianBlur(max(2, hi // 80)))
        image = Image.alpha_composite(image, glow_layer)
        draw = ImageDraw.Draw(image)

    for op in ops:
        draw_op(draw, op, px, width)
    return image.resize((size, size), Image.LANCZOS)


def draw_op(draw, op, px, width, glow=False):
    kind = op[0]
    if kind == "line":
        _, points, color, w = op
        mapped = [px(p) for p in points]
        draw.line(mapped, fill=tint(color, glow), width=width(w), joint="curve")
        for p in (mapped[0], mapped[-1]):
            r = width(w) / 2
            draw.ellipse([p[0] - r, p[1] - r, p[0] + r, p[1] + r], fill=tint(color, glow))
    elif kind == "poly":
        _, points, color, w, filled = op
        mapped = [px(p) for p in points]
        if filled:
            draw.polygon(mapped, fill=tint(color, glow))
        else:
            draw.line(mapped + [mapped[0]], fill=tint(color, glow), width=width(w), joint="curve")
    elif kind == "ellipse":
        _, (x, y, rx, ry), color, w, filled = op
        x0, y0 = px((x - rx, y - ry))
        x1, y1 = px((x + rx, y + ry))
        if filled:
            draw.ellipse([x0, y0, x1, y1], fill=tint(color, glow))
        else:
            draw.ellipse([x0, y0, x1, y1], outline=tint(color, glow), width=width(w))
    elif kind == "circle":
        _, (x, y, r), color, w, filled = op
        x0, y0 = px((x - r, y - r))
        x1, y1 = px((x + r, y + r))
        if filled:
            draw.ellipse([x0, y0, x1, y1], fill=tint(color, glow))
        else:
            draw.ellipse([x0, y0, x1, y1], outline=tint(color, glow), width=width(w))


def tint(color, glow):
    if not glow:
        return color
    return (color[0], color[1], color[2], 110)


def alpha_composite_over(color, background):
    fg = Image.new("RGBA", (2, 2), color)
    bg = Image.new("RGBA", (2, 2), background)
    return Image.alpha_composite(bg, fg).getpixel((0, 0))


def rounded(size, radius_ratio=0.22, fill=SURFACE, border=BORDER):
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    r = int(size * radius_ratio)
    draw.rounded_rectangle([0, 0, size - 1, size - 1], radius=r, fill=fill, outline=border, width=max(1, size // 256))
    return img


def draw_spaced(draw, xy, text, font, fill, spacing=0):
    x, y = xy
    for ch in text:
        draw.text((x, y), ch, font=font, fill=fill)
        x += draw.textlength(ch, font=font) + spacing


def text_width(draw, text, font, spacing=0):
    return sum(draw.textlength(ch, font=font) + spacing for ch in text) - (spacing if text else 0)


def wordmark(size_w, size_h, with_mascot=True, subtitle=True, transparent=True):
    img = Image.new("RGBA", (size_w, size_h), (0, 0, 0, 0) if transparent else BG)
    draw = ImageDraw.Draw(img)
    bold = load_font(FONT_BOLD_CANDIDATES, int(size_h * 0.34))
    small = load_font(FONT_REGULAR_CANDIDATES, int(size_h * 0.062))
    text_x = size_h * 1.02 if with_mascot else size_w * 0.06
    baseline = size_h * 0.4
    draw.text((text_x, baseline), "Komar", font=bold, fill=WHITE)
    komar_w = draw.textlength("Komar", font=bold)
    draw.text((text_x + komar_w, baseline), "OS", font=bold, fill=GREEN)
    if subtitle:
        spaced = "LOCAL AI  \u2022  OFFLINE FIRST"
        draw_spaced(draw, (text_x + size_h * 0.012, baseline + size_h * 0.34), spaced, small, MUTED, size_h * 0.009)
    if with_mascot:
        msize = int(size_h * 0.94)
        mascot = render_ops(msize, mascot_ops(), padding=0.16)
        img.alpha_composite(mascot, (int(size_h * 0.01), int(size_h * 0.03)))
    return img


def render_logo_horizontal(width=2400, height=640, transparent=True):
    return wordmark(width, height, True, True, transparent)


def render_logo_full(width=1600, height=1000):
    img = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    msize = int(height * 0.52)
    mascot = render_ops(msize, mascot_ops())
    img.alpha_composite(mascot, ((width - msize) // 2, int(height * 0.06)))
    draw = ImageDraw.Draw(img)
    bold = load_font(FONT_BOLD_CANDIDATES, int(height * 0.16))
    small = load_font(FONT_REGULAR_CANDIDATES, int(height * 0.037))
    text = "KomarOS"
    tw = draw.textlength("Komar", font=bold) + draw.textlength("OS", font=bold)
    x = (width - tw) / 2
    y = int(height * 0.62)
    draw.text((x, y), "Komar", font=bold, fill=WHITE)
    draw.text((x + draw.textlength("Komar", font=bold), y), "OS", font=bold, fill=GREEN)
    sub = "LINUX OPERATING SYSTEM"
    sub_w = text_width(draw, sub, small, height * 0.008)
    draw_spaced(draw, ((width - sub_w) / 2, y + height * 0.19), sub, small, MUTED, height * 0.008)
    return img


# ---------------------------------------------------------------- backgrounds


def gradient_bg(width, height):
    img = Image.new("RGBA", (width, height), BG)
    draw = ImageDraw.Draw(img)
    for y in range(height):
        t = y / max(1, height - 1)
        r = int(9 + 10 * t)
        g = int(11 + 14 * t)
        b = int(16 + 20 * t)
        draw.line([(0, y), (width, y)], fill=(r, g, b, 255))
    return img


def circuit_layer(width, height, seed=7, density=1.0):
    layer = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)
    rng = random.Random(seed)
    count = int(70 * density)
    for _ in range(count):
        x = rng.randrange(0, width)
        y = rng.randrange(0, height)
        horizontal = rng.random() < 0.5
        length = rng.randrange(width // 30, width // 6)
        colour = (36, 58, 66, rng.randrange(40, 110))
        if horizontal:
            pts = [(x, y), (min(width, x + length), y)]
        else:
            pts = [(x, y), (x, min(height, y + length))]
        draw.line(pts, fill=colour, width=max(1, width // 1600))
        if rng.random() < 0.6:
            draw.ellipse([pts[-1][0] - 3, pts[-1][1] - 3, pts[-1][0] + 3, pts[-1][1] + 3],
                         outline=(66, 217, 165, 80), width=1)
    return layer


def vignette(width, height, strength=170):
    layer = Image.new("L", (width, height), 0)
    draw = ImageDraw.Draw(layer)
    steps = 120
    for i in range(steps):
        t = i / steps
        inset_x = int(width * 0.5 * t)
        inset_y = int(height * 0.5 * t)
        value = int(strength * (1 - t) ** 2)
        draw.rectangle([inset_x, inset_y, width - inset_x, height - inset_y],
                       outline=value, width=max(2, width // 300))
    layer = layer.filter(ImageFilter.GaussianBlur(width // 30))
    black = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    black.putalpha(layer)
    return black


def wallpaper(width, height, mode="default", watermark=0.16):
    img = gradient_bg(width, height).convert("RGBA")
    img = Image.alpha_composite(img, circuit_layer(width, height, seed=width + height))
    if mode == "default":
        size = int(height * 0.55)
        mascot = render_ops(size, mascot_ops(), padding=0.18)
        mascot.putalpha(mascot.getchannel("A").point(lambda a: int(a * watermark)))
        img.alpha_composite(mascot, (int(width * 0.58), int(height * 0.2)))
        draw = ImageDraw.Draw(img)
        bold = load_font(FONT_BOLD_CANDIDATES, int(height * 0.05))
        small = load_font(FONT_REGULAR_CANDIDATES, int(height * 0.013))
        draw.text((int(width * 0.07), int(height * 0.44)), "Komar", font=bold, fill=(244, 247, 250, 210))
        draw.text((int(width * 0.07) + draw.textlength("Komar", font=bold), int(height * 0.44)),
                  "OS", font=bold, fill=(66, 217, 165, 225))
        draw_spaced(draw, (int(width * 0.072), int(height * 0.53)), "LOCAL AI  \u2022  OFFLINE FIRST",
                    small, (146, 155, 170, 190), height * 0.006)
        draw.line([(int(width * 0.07), int(height * 0.49)), (int(width * 0.07) + int(width * 0.08), int(height * 0.49))],
                  fill=(66, 217, 165, 200), width=max(2, height // 500))
    else:
        size = int(height * 0.3)
        mascot = render_ops(size, mascot_ops())
        mascot.putalpha(mascot.getchannel("A").point(lambda a: int(a * 0.22)))
        img.alpha_composite(mascot, (int(width * 0.5 - size / 2), int(height * 0.62)))
    img = Image.alpha_composite(img, vignette(width, height, 120))
    return img.convert("RGB")


def boot_splash(width=1920, height=1080):
    img = gradient_bg(width, height).convert("RGBA")
    img = Image.alpha_composite(img, circuit_layer(width, height, seed=3, density=0.7))
    size = int(height * 0.34)
    mascot = render_ops(size, mascot_ops())
    img.alpha_composite(mascot, ((width - size) // 2, int(height * 0.2)))
    draw = ImageDraw.Draw(img)
    bold = load_font(FONT_BOLD_CANDIDATES, int(height * 0.06))
    small = load_font(FONT_REGULAR_CANDIDATES, int(height * 0.016))
    text = "KomarOS"
    tw = draw.textlength("Komar", font=bold) + draw.textlength("OS", font=bold)
    x = (width - tw) / 2
    y = int(height * 0.6)
    draw.text((x, y), "Komar", font=bold, fill=WHITE)
    draw.text((x + draw.textlength("Komar", font=bold), y), "OS", font=bold, fill=GREEN)
    sub = "LINUX OPERATING SYSTEM"
    sw = text_width(draw, sub, small, height * 0.007)
    draw_spaced(draw, ((width - sw) / 2, y + height * 0.1), sub, small, MUTED, height * 0.007)
    # progress track
    bar_w, bar_h = int(width * 0.26), max(4, height // 240)
    bx, by = (width - bar_w) // 2, int(height * 0.82)
    draw.rounded_rectangle([bx, by, bx + bar_w, by + bar_h], radius=bar_h // 2, outline=BORDER, width=2)
    draw.rounded_rectangle([bx + 2, by + 2, bx + int(bar_w * 0.42), by + bar_h - 2],
                           radius=bar_h // 2, fill=GREEN)
    return img.convert("RGB")


def installer_background(width=1920, height=1080):
    img = gradient_bg(width, height).convert("RGBA")
    img = Image.alpha_composite(img, circuit_layer(width, height, seed=11, density=1.2))
    size = int(height * 0.78)
    mascot = render_ops(size, mascot_ops())
    mask = Image.new("L", mascot.size, 0)
    mask.paste(mascot.getchannel("A"), (0, 0))
    mascot.putalpha(mask.point(lambda a: int(a * 0.9)))
    img.alpha_composite(mascot, (int(width * 0.47), int(height * 0.1)))
    draw = ImageDraw.Draw(img)
    bold = load_font(FONT_BOLD_CANDIDATES, int(height * 0.045))
    small = load_font(FONT_REGULAR_CANDIDATES, int(height * 0.014))
    draw.text((int(width * 0.06), int(height * 0.1)), "Komar", font=bold, fill=WHITE)
    draw.text((int(width * 0.06) + draw.textlength("Komar", font=bold), int(height * 0.1)), "OS",
              font=bold, fill=GREEN)
    draw.text((int(width * 0.06), int(height * 0.17)), "Installation", font=bold, fill=WHITE)
    draw_spaced(draw, (int(width * 0.062), int(height * 0.25)), "LOCAL AI  \u2022  OFFLINE FIRST",
                small, MUTED, height * 0.006)
    img = Image.alpha_composite(img, vignette(width, height, 100))
    return img.convert("RGB")


def login_background(width=1920, height=1080):
    base = wallpaper(width, height, "minimal", 0.0).convert("RGBA")
    size = int(height * 0.68)
    mascot = render_ops(size, mascot_ops())
    mascot.putalpha(mascot.getchannel("A").point(lambda a: int(a * 0.35)))
    base.alpha_composite(mascot, (int(width * 0.55), int(height * 0.16)))
    base = Image.alpha_composite(base, vignette(width, height, 210))
    return base.convert("RGB")


# ---------------------------------------------------------------- svg export


def svg_symbol(size=1024):
    body = []
    for op in mascot_ops():
        kind = op[0]
        if kind == "line":
            _, pts, color, w = op
            d = "M " + " L ".join(f"{x:.4f} {y:.4f}" for x, y in pts)
            body.append(f'<path d="{d}" stroke="{hex_color(color)}" stroke-width="{w}" fill="none"/>')
        elif kind == "poly":
            _, pts, color, w, filled = op
            d = "M " + " L ".join(f"{x:.4f} {y:.4f}" for x, y in pts) + " Z"
            fill = hex_color(color) if filled else "none"
            body.append(f'<path d="{d}" stroke="{hex_color(color)}" stroke-width="{w}" fill="{fill}"/>')
        elif kind == "ellipse":
            _, (x, y, rx, ry), color, w, filled = op
            fill = hex_color(color) if filled else "none"
            body.append(f'<ellipse cx="{x:.4f}" cy="{y:.4f}" rx="{rx:.4f}" ry="{ry:.4f}" '
                        f'stroke="{hex_color(color)}" stroke-width="{w}" fill="{fill}"/>')
        elif kind == "circle":
            _, (x, y, r), color, w, filled = op
            fill = hex_color(color) if filled else "none"
            body.append(f'<circle cx="{x:.4f}" cy="{y:.4f}" r="{r:.4f}" '
                        f'stroke="{hex_color(color)}" stroke-width="{w}" fill="{fill}"/>')
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="-1.2 -1.2 2.4 2.4" width="{size}" height="{size}" role="img" aria-label="KomarOS symbol">
<defs>
  <filter id="glow" x="-30%" y="-30%" width="160%" height="160%">
    <feGaussianBlur stdDeviation="0.055" result="b"/>
    <feMerge><feMergeNode in="b"/><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge>
  </filter>
</defs>
<g filter="url(#glow)" stroke-linecap="round" stroke-linejoin="round">
{''.join(body)}
</g>
</svg>'''


def hex_color(color):
    return "#%02X%02X%02X" % (color[0], color[1], color[2])


def svg_horizontal(width=1200, height=320):
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 320" width="{width}" height="{height}" role="img" aria-label="KomarOS">
<defs><style>
  .word {{ font-family: "Segoe UI", Inter, system-ui, sans-serif; font-weight: 700; font-size: 132px; }}
  .sub {{ font-family: "Segoe UI", Inter, system-ui, sans-serif; font-size: 27px; letter-spacing: 7px; }}
</style></defs>
<g transform="translate(20,30) scale(108)">
{svg_symbol_inner()}
</g>
<text class="word" x="300" y="150" fill="#F4F7FA">Komar<tspan fill="#42D9A5">OS</tspan></text>
<text class="sub" x="304" y="205" fill="#929BAA">LOCAL AI  \u2022  OFFLINE FIRST</text>
</svg>'''


def svg_symbol_inner():
    body = []
    for op in mascot_ops():
        kind = op[0]
        if kind == "line":
            _, pts, color, w = op
            d = "M " + " L ".join(f"{x:.4f} {y:.4f}" for x, y in pts)
            body.append(f'<path d="{d}" stroke="{hex_color(color)}" stroke-width="{w}" fill="none"/>')
        elif kind == "poly":
            _, pts, color, w, filled = op
            d = "M " + " L ".join(f"{x:.4f} {y:.4f}" for x, y in pts) + " Z"
            fill = hex_color(color) if filled else "none"
            body.append(f'<path d="{d}" stroke="{hex_color(color)}" stroke-width="{w}" fill="{fill}"/>')
        elif kind == "ellipse":
            _, (x, y, rx, ry), color, w, filled = op
            fill = hex_color(color) if filled else "none"
            body.append(f'<ellipse cx="{x:.4f}" cy="{y:.4f}" rx="{rx:.4f}" ry="{ry:.4f}" stroke="{hex_color(color)}" stroke-width="{w}" fill="{fill}"/>')
        elif kind == "circle":
            _, (x, y, r), color, w, filled = op
            fill = hex_color(color) if filled else "none"
            body.append(f'<circle cx="{x:.4f}" cy="{y:.4f}" r="{r:.4f}" stroke="{hex_color(color)}" stroke-width="{w}" fill="{fill}"/>')
    return "".join(body)


def svg_module(name):
    ops = module_ops(name)
    body = []
    for op in ops:
        kind = op[0]
        if kind == "line":
            _, pts, color, w = op
            d = "M " + " L ".join(f"{x:.4f} {y:.4f}" for x, y in pts)
            body.append(f'<path d="{d}" stroke="{hex_color(color)}" stroke-width="{w}" fill="none"/>')
        elif kind == "poly":
            _, pts, color, w, filled = op
            d = "M " + " L ".join(f"{x:.4f} {y:.4f}" for x, y in pts) + " Z"
            fill = hex_color(color) if filled else "none"
            body.append(f'<path d="{d}" stroke="{hex_color(color)}" stroke-width="{w}" fill="{fill}"/>')
        elif kind == "ellipse":
            _, (x, y, rx, ry), color, w, filled = op
            fill = hex_color(color) if filled else "none"
            body.append(f'<ellipse cx="{x:.4f}" cy="{y:.4f}" rx="{rx:.4f}" ry="{ry:.4f}" stroke="{hex_color(color)}" stroke-width="{w}" fill="{fill}"/>')
        elif kind == "circle":
            _, (x, y, r), color, w, filled = op
            fill = hex_color(color) if filled else "none"
            body.append(f'<circle cx="{x:.4f}" cy="{y:.4f}" r="{r:.4f}" stroke="{hex_color(color)}" stroke-width="{w}" fill="{fill}"/>')
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="-1.2 -1.2 2.4 2.4" width="512" height="512">
<g fill="none" stroke-linecap="round" stroke-linejoin="round">{''.join(body)}</g></svg>'''


# ---------------------------------------------------------------- output


def ensure(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    return path


def save_png(img, path):
    ensure(path)
    img.save(path, "PNG", optimize=True)


def save_ico(img, path, sizes):
    ensure(path)
    img.save(path, "ICO", sizes=[(s, s) for s in sizes])


def app_icon(size):
    base = rounded(size * SS, 0.225, SURFACE, BORDER)
    mascot = render_ops(int(size * SS * 0.9), mascot_ops(), padding=0.14)
    offset = (base.size[0] - mascot.size[0]) // 2
    base.alpha_composite(mascot, (offset, offset))
    return base.resize((size, size), Image.LANCZOS)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", default="assets/branding")
    parser.add_argument("--only", default=None)
    args = parser.parse_args()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)

    # source reference board: keep a copy of the generated full logo for provenance
    save_png(render_logo_full(1600, 1000), out / "source" / "generated-assets" / "komaros-full.png")

    symbol = render_ops(1024, mascot_ops())
    save_png(symbol, out / "logo" / "komaros-symbol.png")
    save_png(render_logo_horizontal(2400, 640, True), out / "logo" / "komaros-horizontal.png")
    save_png(render_logo_full(1600, 1000), out / "logo" / "komaros-full.png")
    save_png(wordmark(1800, 420, True, False, True), out / "logo" / "komaros-transparent.png")
    save_png(wordmark(1800, 420, False, False, True), out / "logo" / "komaros-wordmark.png")
    (ensure(out / "logo" / "komaros-symbol.svg")).write_text(svg_symbol(1024), encoding="utf-8")
    (ensure(out / "logo" / "komaros-horizontal.svg")).write_text(svg_horizontal(1200, 320), encoding="utf-8")
    (ensure(out / "logo" / "komaros-full.svg")).write_text(
        svg_horizontal(1200, 320).replace('viewBox="0 0 1200 320"', 'viewBox="0 0 1200 760"')
        .replace('<text class="word" x="300" y="150"', '<text class="word" x="300" y="590"')
        .replace('<text class="sub" x="304" y="205"', '<text class="sub" x="304" y="650"')
        .replace('width="1200" height="320"', 'width="1200" height="760"'),
        encoding="utf-8",
    )
    (ensure(out / "logo" / "komaros.svg")).write_text(svg_symbol(1024), encoding="utf-8")

    for size in (16, 32, 48, 64, 128, 256, 512):
        save_png(app_icon(size), out / "icons" / "app" / f"{size}.png")
    save_png(app_icon(1024), out / "icons" / "app" / "1024.png")
    save_ico(app_icon(256), out / "icons" / "app" / "komaros.ico", [16, 24, 32, 48, 64, 128, 256])
    (ensure(out / "icons" / "app" / "komaros.svg")).write_text(
        svg_symbol(512).replace(
            '<g fill="none"',
            '<rect x="-1.18" y="-1.18" width="2.36" height="2.36" rx="0.44" fill="#151923" stroke="#28313C" stroke-width="0.02"/>\n<g fill="none"',
        ),
        encoding="utf-8",
    )

    modules = ["ai-models", "agents", "code", "terminal", "hardware", "security",
               "network", "storage", "power", "settings", "plugins", "installer"]
    for name in modules:
        icon = render_ops(512, module_ops(name), padding=0.16)
        save_png(icon, out / "icons" / "modules" / name / "icon.png")
        save_png(icon.resize((96, 96), Image.LANCZOS), out / "icons" / "modules" / name / "icon-96.png")
        (ensure(out / "icons" / "modules" / name / "icon.svg")).write_text(svg_module(name), encoding="utf-8")

    save_png(wallpaper(3840, 2160, "default", 0.14), out / "desktop" / "wallpaper-default.png", )
    save_png(wallpaper(3840, 2160, "default", 0.14), out / "desktop" / "wallpaper-4k.png")
    save_png(wallpaper(2560, 1440, "minimal", 0.0), out / "desktop" / "wallpaper-minimal.png")
    save_png(wallpaper(1920, 1080, "default", 0.16), out / "desktop" / "wallpaper-1920.png")

    save_png(boot_splash(1920, 1080), out / "boot" / "boot-background.png")
    save_png(symbol, out / "boot" / "boot-logo.png")
    (ensure(out / "boot" / "plymouth")).mkdir(parents=True, exist_ok=True)
    save_png(symbol.resize((512, 512), Image.LANCZOS), out / "boot" / "plymouth" / "logo.png")
    progress_bg = Image.new("RGBA", (600, 8), (0, 0, 0, 0))
    pdraw = ImageDraw.Draw(progress_bg)
    pdraw.rounded_rectangle([0, 0, 599, 7], radius=4, fill=(21, 25, 35, 255), outline=(40, 49, 60, 255))
    save_png(progress_bg, out / "boot" / "plymouth" / "progress-bg.png")
    progress_fill = Image.new("RGBA", (600, 8), (0, 0, 0, 0))
    pdraw = ImageDraw.Draw(progress_fill)
    pdraw.rounded_rectangle([0, 0, 599, 7], radius=4, fill=GREEN)
    save_png(progress_fill, out / "boot" / "plymouth" / "progress-fill.png")

    save_png(installer_background(1920, 1080), out / "installer" / "installer-background.png")
    save_png(symbol.resize((512, 512), Image.LANCZOS), out / "installer" / "installer-logo.png")
    save_png(render_logo_full(1600, 1000), out / "installer" / "installer-welcome.png")

    save_png(login_background(1920, 1080), out / "login" / "login-background.png")

    hero = Image.new("RGBA", (1600, 500), (0, 0, 0, 0))
    m = render_ops(460, mascot_ops())
    m.putalpha(m.getchannel("A").point(lambda a: int(a * 0.5)))
    hero.alpha_composite(m, (1100, 20))
    save_png(hero, out / "ui" / "dashboard" / "hero.png")

    for name, ops in {
        "no-model": [poly([(-0.4, -0.3), (0.4, -0.3), (0.45, -0.2), (0.45, 0.3), (-0.45, 0.3)], GREEN, 0.03),
                     circle(0, 0, 0.12, CYAN, 0.03), line([(-0.55, 0.45), (0.55, 0.45)], MUTED, 0.02)],
        "no-results": [circle(-0.05, -0.05, 0.24, GREEN, 0.03), line([(0.15, 0.15), (0.45, 0.45)], CYAN, 0.05)],
        "empty": [poly([(-0.3, -0.45), (0.2, -0.45), (0.4, -0.25), (0.4, 0.45), (-0.4, 0.45)], GREEN, 0.03),
                  line([(-0.2, -0.1), (0.25, -0.1)], CYAN, 0.02),
                  line([(-0.2, 0.05), (0.25, 0.05)], CYAN, 0.02),
                  line([(-0.2, 0.2), (0.1, 0.2)], CYAN, 0.02)],
    }.items():
        save_png(render_ops(400, ops, padding=0.2), out / "ui" / "empty-states" / f"{name}.png")

    save_png(symbol.resize((256, 256), Image.LANCZOS), out / "ui" / "loading" / "loader.png")

    print(f"branding assets written to {out.resolve()}")


if __name__ == "__main__":
    main()
