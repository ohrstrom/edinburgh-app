# /// script
# dependencies = ["pillow"]
# ///
"""Placeholder for the icon of the app: level meters on a rounded square.

uv run devsupport/icon/icon.py
"""

from pathlib import Path

from PIL import Image, ImageDraw

SCALE = 4  # for smooth edges
SIZE = 1024 * SCALE
# the grid of macOS: 824 of 1024 points, the rest is transparent
MARGIN = 100 * SCALE
BACKGROUND, BRAND, LIVE, AMBER = "#11131f", "#8b6ce8", "#19c08f", "#f0b44c"

image = Image.new("RGBA", (SIZE, SIZE))
draw = ImageDraw.Draw(image)
draw.rounded_rectangle((MARGIN, MARGIN, SIZE - MARGIN, SIZE - MARGIN), 185 * SCALE, BACKGROUND)

BARS = [(3, BRAND), (6, BRAND), (8, LIVE), (5, LIVE), (7, BRAND), (4, BRAND)]
WIDTH, GAP, STEP, HEIGHT = 72 * SCALE, 28 * SCALE, 64 * SCALE, 48 * SCALE
left = (SIZE - len(BARS) * WIDTH - (len(BARS) - 1) * GAP) // 2
bottom = SIZE // 2 + 4 * STEP
for n, (level, color) in enumerate(BARS):
    x = left + n * (WIDTH + GAP)
    for step in range(level):
        y = bottom - step * STEP
        fill = AMBER if step == 7 else color
        draw.rounded_rectangle((x, y - HEIGHT, x + WIDTH, y), 10 * SCALE, fill)

path = Path(__file__).parents[2] / "assets" / "icon.png"
image.resize((1024, 1024), Image.LANCZOS).save(path, optimize=True)
