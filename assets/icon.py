"""Draws echo.ico: a dot and its echoes, as in the top bar of the window. Needs Pillow: python assets/icon.py"""
from pathlib import Path
from PIL import Image, ImageColor, ImageDraw

INK, LAVENDER = (ImageColor.getrgb(c) for c in ("#1a1a1a", "#f0d7ff"))
SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]


def draw(size):
    big = max(8, 1024 // size) * size  # drawn large, then scaled down, for smooth edges
    unit = big / 28  # the mark is laid out in a 28 x 28 box
    image = Image.new("RGBA", (big, big), LAVENDER + (0,))
    d = ImageDraw.Draw(image)
    d.rounded_rectangle((0, 0, big - 1, big - 1), 7 * unit, LAVENDER)

    def dot(x, y, r, color=INK):
        d.ellipse([v * unit for v in (x - r, y - r, x + r, y + r)], fill=color)

    small = size <= 24  # fewer and heavier lines
    cx, cy, width = 7.5, 14, 3 if small else 2.2
    for radius, strength in [(7, 1), (13, 0.7)] if small else [(5.8, 1), (10.3, 0.75), (14.8, 0.5)]:
        color = tuple(round(m + (i - m) * strength) for i, m in zip(INK, LAVENDER))
        outer = radius + width / 2
        d.arc([v * unit for v in (cx - outer, cy - outer, cx + outer, cy + outer)], -40, 40, color, round(width * unit))
        for side in (-1, 1):  # round ends
            dot(cx + radius * 0.766, cy + side * radius * 0.643, width / 2, color)
    dot(cx, cy, 2.9 if small else 2.5)
    return image.resize((size, size), Image.LANCZOS)


if __name__ == "__main__":
    images = [draw(s) for s in SIZES]
    images[-1].save(Path(__file__).with_name("echo.ico"), sizes=[(s, s) for s in SIZES], append_images=images[:-1], bitmap_format="bmp")
