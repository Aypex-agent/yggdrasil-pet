"""Hand-authored corvid silhouette for ControlNet (black on white).

Coordinates are raven units (feet at the origin, y up negative, facing right),
drawn 16x with the feet at pixel (512, 900). Features: heavy hooked beak, flat
crown, shaggy throat hackles, long wedge tail, long fingered primaries.
"""
from __future__ import annotations

from pathlib import Path

from PIL import Image, ImageDraw

SCALE = 16
FEET = (512, 900)
SIZE = 1024

JOINTS = {"neck": (11, -22), "shoulder": (-4, -17), "hip": (-12, -6), "feet": (0, 0)}
BEAK_TIP = (29, -25)

# Body, neck, head with flat crown and shaggy throat hackles.
BODY = [
    (7.5, -26), (8, -29.5), (11, -32), (15, -32.3), (18.2, -31.5), (19.6, -28.5), (19.2, -25.5),
    (19.6, -23.5), (16.6, -20.8), (19.2, -20.2), (16.4, -17.8), (18.4, -16.4), (15.6, -14.2),
    (12, -9.5), (6, -6.2), (-2, -5.2), (-12, -4.5), (-13, -12), (-8, -17), (-1, -21), (3, -23.5),
]
# Heavy beak with a hooked tip at (29, -25).
BEAK = [
    (17, -30.8), (21, -31.6), (25.5, -30), (28.6, -27), (29, -25), (27.6, -25.8), (25.6, -26.4),
    (22.5, -26), (19.5, -24.5), (17.5, -26.5),
]
# Long wedge tail; centre feathers longest.
TAIL = [(-10, -11.5), (-26, -8.8), (-40, -5.2), (-48, -1.6), (-41, -1.0), (-28, -2.2), (-12, -3.5)]
# Folded wing; long primaries fan out as fingers above the tail.
WING = [
    (-4, -19.5), (3, -19), (8, -15), (8.5, -11), (3, -8.5), (-6, -7.5), (-14, -7.8),
    (-22, -7), (-31, -8.5), (-23, -9.4), (-33, -11.4), (-24, -11.4), (-32, -14), (-23, -13.4),
    (-28, -16.2), (-17, -14.2), (-12, -15.5), (-8, -17.5),
]
# Legs and feet; toes spread along the ground at y = 0.
LEGS = [
    (-1.3, -8), (2.0, -8), (1.6, -2.4), (5.8, -0.2), (5.6, 0.9), (-4.2, 0.9), (-4.0, -0.2),
    (-0.4, -2.4),
]


def squash(poly, knee, k):
    """Shorten a part's rear reach so the whole bird fits the 1024 px canvas."""
    return [((x if x > knee else knee + (x - knee) * k), y) for x, y in poly]


def px(p: tuple[float, float]) -> tuple[float, float]:
    return FEET[0] + p[0] * SCALE, FEET[1] + p[1] * SCALE


def silhouette() -> Image.Image:
    img = Image.new("L", (SIZE, SIZE), 255)
    d = ImageDraw.Draw(img)
    for poly in (squash(TAIL, -10, 0.55), LEGS, BODY, BEAK, squash(WING, -8, 0.65)):
        d.polygon([px(p) for p in poly], fill=0)
    return img


def control(out: str | Path) -> None:
    silhouette().convert("RGB").save(out)
