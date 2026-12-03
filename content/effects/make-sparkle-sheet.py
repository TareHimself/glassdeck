"""Draws Sparkle's sprite sheet: a soft glow, an expanding ring and eight four-point stars flying out
and fading, in 4x4 cells of 96x96 with straight alpha. Needs numpy and Pillow.

    python content/effects/make-sparkle-sheet.py content/effects/sparkle/assets/keyboard/sparkle.png
"""
import sys
import numpy as np
from PIL import Image

CELL, COLS, ROWS = 96, 4, 4
FRAMES = COLS * ROWS
GOLD = np.array([255, 214, 140], dtype=np.float32)
WHITE = np.array([255, 255, 255], dtype=np.float32)

ys, xs = np.mgrid[0:CELL, 0:CELL].astype(np.float32) + 0.5
cx = cy = CELL / 2


def star(px, py, size):
    dx, dy = xs - px, ys - py
    core = np.exp(-(dx * dx + dy * dy) / (0.35 * size) ** 2)
    arms = np.exp(-(dx * dx) / (0.12 * size) ** 2 - (dy * dy) / (1.1 * size) ** 2)
    arms += np.exp(-(dy * dy) / (0.12 * size) ** 2 - (dx * dx) / (1.1 * size) ** 2)
    return np.clip(core + 0.8 * arms, 0, 1)


def frame(t):
    fade = (1 - t) ** 1.4
    r = np.hypot(xs - cx, ys - cy)
    glow = np.exp(-(r / (8 + 8 * t)) ** 2) * 0.6 * (1 - t) ** 4
    ring_r = 12 + 34 * t
    ring = np.exp(-((r - ring_r) / (1.6 + 1.2 * t)) ** 2) * 0.7 * (1 - t) ** 1.6
    sparks = np.zeros_like(xs)
    for i in range(8):
        angle = i * np.pi / 4 + 0.35 * t
        dist = 10 + 33 * (1 - (1 - t) ** 2)
        size = (7.5 if i % 2 == 0 else 5.0) * (1 - 0.55 * t)
        sparks = np.maximum(sparks, star(cx + dist * np.cos(angle), cy + dist * np.sin(angle), size) * fade)
    alpha = np.clip(glow + ring + sparks, 0, 1)
    whiteness = np.clip(sparks * 1.2, 0, 1)[..., None]
    rgb = GOLD * (1 - whiteness) + WHITE * whiteness
    return np.dstack([rgb, alpha * 255]).astype(np.uint8)


sheet = np.zeros((ROWS * CELL, COLS * CELL, 4), dtype=np.uint8)
for n in range(FRAMES):
    row, col = divmod(n, COLS)
    sheet[row * CELL:(row + 1) * CELL, col * CELL:(col + 1) * CELL] = frame(n / FRAMES)
Image.fromarray(sheet, "RGBA").save(sys.argv[1], optimize=True)
print("wrote", sys.argv[1], sheet.shape)
