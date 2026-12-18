#!/usr/bin/env python3
"""Generate the placeholder pixel-art sprites and sound effects for Tanks.

Everything here is deterministic and uses only the Python standard library.
Run ``python3 tools/generate_assets.py`` to (re)write all assets, and
``python3 tools/generate_assets.py --check`` to validate the generated files.
"""

import argparse
import math
import os
import struct
import wave
import zlib

# ---------------------------------------------------------------------------
# Paths and constants
# ---------------------------------------------------------------------------

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SPRITES_DIR = os.path.join(ROOT, "assets", "sprites")
AUDIO_DIR = os.path.join(ROOT, "assets", "audio")
FONTS_DIR = os.path.join(ROOT, "assets", "fonts")

PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
TRANSPARENT = (0, 0, 0, 0)

SAMPLE_RATE = 22050
AUDIO_PEAK = 0.82

# ---------------------------------------------------------------------------
# Pixel canvas and PNG writer
# ---------------------------------------------------------------------------


class Canvas:
    """A tiny RGBA raster canvas with hard-edged pixel primitives."""

    def __init__(self, width, height, fill=TRANSPARENT):
        self.width = width
        self.height = height
        self.pixels = bytearray(fill) * (width * height)

    def set(self, x, y, color):
        if 0 <= x < self.width and 0 <= y < self.height:
            index = (y * self.width + x) * 4
            self.pixels[index:index + 4] = bytes(color)

    def get(self, x, y):
        index = (y * self.width + x) * 4
        return tuple(self.pixels[index:index + 4])

    def fill_rect(self, x, y, width, height, color):
        x0 = max(0, x)
        y0 = max(0, y)
        x1 = min(self.width, x + width)
        y1 = min(self.height, y + height)
        if x1 <= x0 or y1 <= y0:
            return
        row = bytes(color) * (x1 - x0)
        for py in range(y0, y1):
            start = (py * self.width + x0) * 4
            self.pixels[start:start + len(row)] = row

    def hline(self, x, y, width, color):
        self.fill_rect(x, y, width, 1, color)

    def vline(self, x, y, height, color):
        self.fill_rect(x, y, 1, height, color)

    def disc(self, cx, cy, radius, color):
        radius_sq = radius * radius
        for y in range(cy - radius, cy + radius + 1):
            dy = y - cy
            for x in range(cx - radius, cx + radius + 1):
                dx = x - cx
                if dx * dx + dy * dy <= radius_sq:
                    self.set(x, y, color)

    def line(self, x0, y0, x1, y1, color):
        """Integer Bresenham line; no anti-aliasing."""
        dx = abs(x1 - x0)
        sx = 1 if x0 < x1 else -1
        dy = -abs(y1 - y0)
        sy = 1 if y0 < y1 else -1
        err = dx + dy
        while True:
            self.set(x0, y0, color)
            if x0 == x1 and y0 == y1:
                break
            err2 = err * 2
            if err2 >= dy:
                err += dy
                x0 += sx
            if err2 <= dx:
                err += dx
                y0 += sy

    def blit(self, source, x, y):
        for py in range(source.height):
            for px in range(source.width):
                color = source.get(px, py)
                if color[3] != 0:
                    self.set(x + px, y + py, color)


def png_bytes(canvas):
    """Encode a Canvas as an 8-bit RGBA PNG with filter type 0."""
    raw = bytearray()
    stride = canvas.width * 4
    for y in range(canvas.height):
        raw.append(0)
        start = y * stride
        raw.extend(canvas.pixels[start:start + stride])

    compressed = zlib.compress(bytes(raw), 9)

    def chunk(kind, data):
        return (
            struct.pack(">I", len(data))
            + kind
            + data
            + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack(">IIBBBBB", canvas.width, canvas.height, 8, 6, 0, 0, 0)
    return (
        PNG_SIGNATURE
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", compressed)
        + chunk(b"IEND", b"")
    )


def write_png(filename, canvas, directory=SPRITES_DIR):
    path = os.path.join(directory, filename)
    with open(path, "wb") as handle:
        handle.write(png_bytes(canvas))


# ---------------------------------------------------------------------------
# Mask helpers
# ---------------------------------------------------------------------------


def draw_mask(canvas, rows, x, y, colors):
    width = len(rows[0])
    for row_index, row in enumerate(rows):
        if len(row) != width:
            raise ValueError("ragged mask row %d" % row_index)
        for column, character in enumerate(row):
            if character == ".":
                continue
            if character not in colors:
                raise ValueError("unknown mask color %r" % character)
            canvas.set(x + column, y + row_index, colors[character])


def draw_mask_outlined(canvas, rows, x, y, colors, outline):
    """Draw a mask, then add a crisp 1px outline outside its silhouette."""
    height = len(rows)
    width = len(rows[0])
    filled = set()
    for row_index, row in enumerate(rows):
        if len(row) != width:
            raise ValueError("ragged mask row %d" % row_index)
        for column, character in enumerate(row):
            if character != ".":
                if character not in colors:
                    raise ValueError("unknown mask color %r" % character)
                canvas.set(x + column, y + row_index, colors[character])
                filled.add((column, row_index))

    for column, row_index in filled:
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                if dx == 0 and dy == 0:
                    continue
                neighbor = (column + dx, row_index + dy)
                if neighbor not in filled:
                    canvas.set(x + neighbor[0], y + neighbor[1], outline)


# ---------------------------------------------------------------------------
# Terrain tiles
# ---------------------------------------------------------------------------


def make_brick():
    canvas = Canvas(16, 16)
    outline = (35, 14, 9, 255)
    mortar = (82, 35, 22, 255)
    brick_a = (178, 67, 40, 255)
    brick_b = (148, 51, 31, 255)
    highlight = (214, 101, 62, 255)
    shadow = (108, 35, 21, 255)

    canvas.fill_rect(0, 0, 16, 16, outline)
    canvas.fill_rect(1, 1, 14, 14, mortar)

    row_specs = [
        (1, 4, (5, 10)),
        (6, 9, (3, 7, 11)),
        (11, 14, (5, 10)),
    ]
    for row_index, (y0, y1, joints) in enumerate(row_specs):
        left = 1
        segments = []
        for joint in joints:
            if joint > left:
                segments.append((left, joint - 1))
            left = joint + 1
        if left <= 14:
            segments.append((left, 14))

        for column_index, (x0, x1) in enumerate(segments):
            color = brick_a if (row_index + column_index) % 2 == 0 else brick_b
            canvas.fill_rect(x0, y0, x1 - x0 + 1, y1 - y0 + 1, color)
            canvas.hline(x0, y0, x1 - x0 + 1, highlight)
            canvas.hline(x0, y1, x1 - x0 + 1, shadow)

    # A few deterministic chips and speckles so repeated bricks have texture.
    canvas.set(12, 2, shadow)
    canvas.set(4, 7, shadow)
    canvas.set(10, 13, shadow)
    canvas.set(2, 12, shadow)
    canvas.set(9, 3, highlight)
    canvas.set(13, 10, highlight)
    return canvas


def make_steel():
    canvas = Canvas(16, 16)
    outline = (17, 21, 26, 255)
    shadow = (46, 54, 62, 255)
    base = (103, 113, 123, 255)
    light = (172, 183, 193, 255)
    rivet = (226, 184, 84, 255)

    canvas.fill_rect(0, 0, 16, 16, outline)
    canvas.fill_rect(1, 1, 14, 14, shadow)
    canvas.hline(1, 1, 14, light)
    canvas.vline(1, 1, 14, light)
    canvas.hline(1, 14, 14, outline)
    canvas.vline(14, 1, 14, outline)

    for plate_y in (2, 9):
        for plate_x in (2, 9):
            canvas.fill_rect(plate_x, plate_y, 5, 5, base)
            canvas.hline(plate_x, plate_y, 5, light)
            canvas.vline(plate_x, plate_y, 5, light)
            canvas.hline(plate_x, plate_y + 4, 5, shadow)
            canvas.vline(plate_x + 4, plate_y, 5, shadow)
            canvas.set(plate_x + 1, plate_y + 1, rivet)
            canvas.set(plate_x + 3, plate_y + 3, rivet)

    # Central bolt where the four plates meet.
    canvas.set(7, 7, rivet)
    canvas.set(8, 8, outline)
    return canvas


def make_water():
    canvas = Canvas(16, 16)
    outline = (8, 31, 47, 255)
    base = (20, 92, 130, 255)
    deep = (11, 55, 83, 255)
    mid = (44, 148, 180, 255)
    foam = (126, 211, 231, 255)

    canvas.fill_rect(0, 0, 16, 16, outline)
    canvas.fill_rect(1, 1, 14, 14, base)
    canvas.fill_rect(1, 11, 14, 4, deep)

    bands = [(3.0, 0.0), (7.0, 2.1), (11.0, 4.2)]
    for center, phase in bands:
        for x in range(1, 15):
            wave = math.sin((x / 14.0) * math.pi * 4.0 + phase)
            y = int(round(center + wave * 1.2))
            if 1 <= y <= 14:
                canvas.set(x, y, mid)
                if y + 1 <= 14:
                    canvas.set(x, y + 1, deep)
            if wave > 0.55 and 2 <= y < 14:
                canvas.set(x, y - 1, foam)

    for x, y in ((3, 2), (11, 6), (5, 10), (13, 13)):
        canvas.set(x, y, foam)
    return canvas


def make_forest():
    canvas = Canvas(16, 16)
    outline = (8, 29, 15, 255)
    base = (24, 61, 32, 255)
    dark = (38, 82, 42, 255)
    mid = (62, 120, 60, 255)
    light = (113, 168, 88, 255)

    canvas.fill_rect(0, 0, 16, 16, outline)
    canvas.fill_rect(1, 1, 14, 14, base)

    clusters = [
        (4, 4, 4),
        (11, 5, 4),
        (8, 10, 5),
        (3, 12, 3),
        (13, 12, 3),
    ]
    for cx, cy, radius in clusters:
        canvas.disc(cx, cy, radius + 1, outline)
    for cx, cy, radius in clusters:
        canvas.disc(cx, cy, radius, dark)
        canvas.disc(cx - 1, cy - 1, max(1, radius - 2), mid)

    for x, y in ((3, 3), (10, 4), (7, 8), (12, 9), (4, 12)):
        canvas.set(x, y, light)
    for x, y in ((5, 6), (12, 6), (8, 12), (2, 9), (14, 9)):
        canvas.set(x, y, outline)
    return canvas


def make_ice():
    canvas = Canvas(16, 16)
    outline = (24, 58, 72, 255)
    base = (181, 226, 238, 255)
    shadow = (118, 184, 204, 255)
    highlight = (235, 252, 255, 255)
    crack = (69, 134, 155, 255)

    canvas.fill_rect(0, 0, 16, 16, outline)
    canvas.fill_rect(1, 1, 14, 14, base)
    canvas.hline(1, 1, 14, highlight)
    canvas.vline(1, 1, 14, highlight)
    canvas.hline(1, 14, 14, shadow)
    canvas.vline(14, 1, 14, shadow)

    canvas.line(2, 13, 6, 8, crack)
    canvas.line(6, 8, 10, 10, crack)
    canvas.line(10, 10, 13, 4, crack)
    canvas.line(4, 5, 7, 2, crack)
    canvas.line(6, 12, 9, 8, shadow)
    canvas.line(3, 3, 5, 2, highlight)
    canvas.line(11, 12, 13, 10, highlight)

    for x, y in ((7, 6), (12, 2), (5, 10), (9, 13)):
        canvas.set(x, y, highlight)
    return canvas


def make_empty():
    canvas = Canvas(16, 16)
    outline = (26, 31, 37, 255)
    base = (39, 45, 52, 255)
    line_color = (34, 39, 46, 255)
    speck = (48, 55, 63, 255)

    canvas.fill_rect(0, 0, 16, 16, outline)
    canvas.fill_rect(1, 1, 14, 14, base)
    canvas.hline(4, 7, 8, line_color)
    canvas.vline(8, 4, 8, line_color)
    for x, y in ((3, 3), (12, 5), (5, 12), (11, 11), (13, 8)):
        canvas.set(x, y, speck)
    return canvas


def make_eagle():
    canvas = Canvas(32, 32)
    frame_outline = (43, 26, 15, 255)
    frame_dark = (78, 56, 31, 255)
    frame = (142, 108, 58, 255)
    frame_light = (201, 166, 96, 255)
    panel = (23, 19, 22, 255)
    stone_outline = (38, 27, 18, 255)
    stone_dark = (68, 62, 53, 255)
    stone = (121, 110, 91, 255)
    stone_light = (183, 168, 136, 255)

    # Rounded plaque.
    canvas.fill_rect(1, 1, 30, 30, frame_outline)
    for x, y in ((1, 1), (30, 1), (1, 30), (30, 30)):
        canvas.set(x, y, TRANSPARENT)
    canvas.fill_rect(2, 2, 28, 28, frame_dark)
    canvas.hline(2, 2, 28, frame_light)
    canvas.vline(2, 2, 28, frame_light)
    canvas.hline(2, 29, 28, frame_dark)
    canvas.vline(29, 2, 28, frame_dark)
    canvas.fill_rect(3, 3, 26, 26, panel)
    canvas.hline(3, 28, 26, frame_dark)
    canvas.vline(28, 3, 26, frame_dark)

    # Pedestal.
    canvas.fill_rect(5, 23, 22, 3, stone_outline)
    canvas.fill_rect(6, 24, 20, 2, stone)
    canvas.hline(6, 24, 20, stone_light)
    canvas.fill_rect(3, 26, 26, 4, stone_outline)
    canvas.fill_rect(4, 27, 24, 3, stone_dark)
    canvas.hline(4, 27, 24, stone)
    canvas.fill_rect(13, 28, 6, 1, frame_light)
    canvas.set(15, 27, frame)
    canvas.set(16, 27, frame)

    # Stylised eagle with spread wings. The outline is added automatically.
    eagle_mask = [
        "..........wwww..........",
        ".........wwwwww.........",
        ".........wdwwdw.........",
        "........wwggggww........",
        "........wggggggw........",
        ".......wggggggggw.......",
        "..gggggggggggggggggggg..",
        ".gggggggggggggggggggggg.",
        "gggggggggggggggggggggggg",
        "gggglllgggggggggggglllgg",
        ".ggggllllggggggggllllggg",
        "..ggggllllggggggllllggg.",
        "...gggglllgggggglllggg..",
        "....ggggllggggggllgggg..",
        ".....ggggggggggggggg....",
        "......gggggggggggggg....",
        ".......gggggggggggg.....",
        "........dddddddddd......",
        ".........dddddddd.......",
        "..........dddddd........",
    ]
    eagle_colors = {
        "w": (255, 246, 214, 255),
        "g": (201, 148, 52, 255),
        "l": (242, 202, 112, 255),
        "d": (139, 94, 30, 255),
    }
    draw_mask_outlined(
        canvas, eagle_mask, 4, 3, eagle_colors, (58, 36, 16, 255)
    )

    # Gold corner studs on the plaque.
    for x, y in ((3, 3), (28, 3), (3, 28), (28, 28)):
        canvas.set(x, y, frame_light)
    return canvas


# ---------------------------------------------------------------------------
# Tanks
# ---------------------------------------------------------------------------

GENERIC_TRACKS = {
    "track_dark": (29, 32, 33, 255),
    "track_mid": (58, 63, 61, 255),
    "tread": (105, 111, 105, 255),
}

TANK_PALETTES = [
    (
        "tank_p1.png",
        (8, 24, 12, 255),
        (28, 85, 40, 255),
        (62, 148, 72, 255),
        (128, 208, 118, 255),
        (238, 242, 154, 255),
    ),
    (
        "tank_p2.png",
        (38, 20, 6, 255),
        (112, 62, 10, 255),
        (219, 133, 32, 255),
        (255, 204, 92, 255),
        (255, 248, 196, 255),
    ),
    (
        "tank_enemy_basic.png",
        (18, 20, 24, 255),
        (55, 60, 68, 255),
        (124, 132, 142, 255),
        (190, 198, 206, 255),
        (240, 242, 230, 255),
    ),
    (
        "tank_enemy_fast.png",
        (10, 26, 38, 255),
        (26, 84, 110, 255),
        (65, 166, 198, 255),
        (156, 227, 240, 255),
        (240, 252, 255, 255),
    ),
    (
        "tank_enemy_power.png",
        (26, 12, 40, 255),
        (68, 32, 98, 255),
        (138, 68, 184, 255),
        (204, 150, 238, 255),
        (255, 230, 150, 255),
    ),
    (
        "tank_enemy_armor.png",
        (30, 8, 10, 255),
        (88, 18, 20, 255),
        (160, 42, 42, 255),
        (214, 88, 88, 255),
        (255, 206, 140, 255),
    ),
    # Third and fourth local-player variants. Together with p1/p2 they give
    # four distinct bodies for four-player free-for-all matches.
    (
        "tank_p3.png",
        (5, 18, 32, 255),
        (11, 58, 96, 255),
        (0, 114, 178, 255),
        (86, 180, 233, 255),
        (240, 228, 66, 255),
    ),
    (
        "tank_p4.png",
        (34, 10, 28, 255),
        (88, 30, 66, 255),
        (204, 121, 167, 255),
        (238, 184, 212, 255),
        (240, 228, 66, 255),
    ),
]

TANK_EMBLEMS = {
    "tank_p1.png": "chevron",
    "tank_p2.png": "square",
    "tank_p3.png": "triangle",
    "tank_p4.png": "cross",
    "tank_enemy_basic.png": "bar",
    "tank_enemy_fast.png": "diamond",
    "tank_enemy_power.png": "square",
    "tank_enemy_armor.png": "cross",
}

TRACK_FRAME_COUNT = 3


def draw_hull_emblem(canvas, emblem, accent):
    """Small rear-deck marking; distinct silhouettes back up the palette."""
    pixels = {
        "chevron": ((1, 0), (0, 1), (2, 1)),
        "square": ((0, 0), (1, 0), (2, 0), (0, 1), (2, 1), (0, 2), (2, 2)),
        "triangle": ((1, 0), (0, 1), (2, 1), (0, 2), (2, 2)),
        "cross": ((1, 0), (0, 1), (1, 1), (2, 1), (1, 2)),
        "diamond": ((1, 0), (0, 1), (2, 1), (1, 2)),
        "bar": ((0, 1), (1, 1), (2, 1)),
    }[emblem]
    for dx, dy in pixels:
        canvas.set(9 + dx, 23 + dy, accent)


def draw_turret_emblem(canvas, emblem, accent, body_light):
    pixels = {
        "chevron": ((1, 0), (0, 1), (2, 1)),
        "square": ((0, 0), (1, 0), (2, 0), (0, 1), (2, 1), (0, 2), (2, 2)),
        "triangle": ((1, 0), (0, 1), (2, 1), (0, 2), (2, 2)),
        "cross": ((1, 0), (0, 1), (1, 1), (2, 1), (1, 2)),
        "diamond": ((1, 0), (0, 1), (2, 1), (1, 2)),
        "bar": ((0, 1), (1, 1), (2, 1)),
    }[emblem]
    for dx, dy in pixels:
        canvas.set(15 + dx, 17 + dy, accent)
    canvas.set(15, 17, body_light)


def make_tank_hull(outline, body_dark, body, body_light, accent, phase, emblem):
    canvas = Canvas(32, 32)
    track_dark = GENERIC_TRACKS["track_dark"]
    track_mid = GENERIC_TRACKS["track_mid"]
    tread = GENERIC_TRACKS["tread"]
    shift = (phase * 2) % 8

    # Two visible tread bands, drawn as a dark casing with striped treads. The
    # stripe phase moves the tread pattern for the track-animation strip.
    for track_x in (1, 25):
        canvas.fill_rect(track_x, 4, 6, 26, outline)
        canvas.fill_rect(track_x + 1, 5, 4, 24, track_dark)
        for offset in range(24):
            y = 5 + offset
            shifted = (offset + shift) % 8
            if shifted % 4 in (1, 2):
                canvas.fill_rect(track_x + 1, y, 4, 1, track_mid)
            if shifted == 0:
                canvas.fill_rect(track_x + 1, y, 4, 1, tread)
        canvas.fill_rect(track_x + 1, 5, 4, 1, tread)
        canvas.fill_rect(track_x + 1, 28, 4, 1, track_mid)

    # Hull.
    canvas.fill_rect(7, 8, 18, 21, outline)
    canvas.fill_rect(8, 9, 16, 19, body_dark)
    canvas.fill_rect(9, 10, 14, 17, body)
    canvas.hline(9, 10, 14, body_light)
    canvas.vline(9, 10, 17, body_light)
    canvas.hline(9, 26, 14, body_dark)
    canvas.vline(22, 10, 17, body_dark)

    # Front headlights and rear vents.
    canvas.fill_rect(9, 10, 2, 1, accent)
    canvas.fill_rect(21, 10, 2, 1, accent)
    canvas.set(10, 13, body_light)
    canvas.set(21, 13, body_light)
    canvas.hline(11, 27, 4, outline)
    canvas.hline(17, 27, 4, outline)
    draw_hull_emblem(canvas, emblem, accent)
    return canvas


def make_tank_hull_strip(outline, body_dark, body, body_light, accent, emblem):
    strip = Canvas(32 * TRACK_FRAME_COUNT, 32)
    for phase in range(TRACK_FRAME_COUNT):
        strip.blit(
            make_tank_hull(
                outline, body_dark, body, body_light, accent, phase, emblem
            ),
            phase * 32,
            0,
        )
    return strip


def make_tank_turret(outline, body_dark, body, body_light, accent, emblem):
    canvas = Canvas(32, 32)

    # Barrel, pointing up. The plain hull sits underneath this overlay so the
    # renderer can rotate the turret independently in the future.
    canvas.fill_rect(14, 0, 4, 16, outline)
    canvas.fill_rect(15, 1, 2, 14, body)
    canvas.vline(15, 2, 12, body_light)
    canvas.hline(15, 1, 2, outline)
    canvas.set(15, 7, body_dark)
    canvas.set(16, 7, body_dark)

    # Turret.
    canvas.disc(16, 18, 7, outline)
    canvas.disc(16, 18, 6, body_dark)
    canvas.disc(16, 18, 5, body)
    for x, y in ((12, 15), (12, 16), (13, 14), (14, 13), (15, 13), (17, 13),
                 (18, 14), (19, 15), (20, 16), (20, 17)):
        canvas.set(x, y, body_light)

    # Hatch and variant emblem.
    canvas.disc(16, 18, 3, outline)
    canvas.disc(16, 18, 2, body_dark)
    draw_turret_emblem(canvas, emblem, accent, body_light)
    return canvas


def make_tank(outline, body_dark, body, body_light, accent, emblem):
    canvas = Canvas(32, 32)
    canvas.blit(
        make_tank_hull(
            outline, body_dark, body, body_light, accent, 0, emblem
        ),
        0,
        0,
    )
    canvas.blit(
        make_tank_turret(
            outline, body_dark, body, body_light, accent, emblem
        ),
        0,
        0,
    )
    return canvas


# ---------------------------------------------------------------------------
# Projectile, power-ups, and explosions
# ---------------------------------------------------------------------------


def make_projectile():
    canvas = Canvas(8, 8)
    outline = (48, 29, 7, 255)
    orange = (239, 126, 28, 255)
    yellow = (255, 209, 58, 255)
    white = (255, 248, 203, 255)

    canvas.fill_rect(2, 1, 4, 7, outline)
    canvas.set(3, 0, outline)
    canvas.set(4, 0, outline)
    canvas.set(3, 1, white)
    canvas.set(4, 1, white)
    canvas.fill_rect(3, 2, 2, 3, white)
    canvas.fill_rect(3, 5, 2, 1, yellow)
    canvas.fill_rect(3, 6, 2, 1, orange)
    canvas.set(3, 7, outline)
    canvas.set(4, 7, outline)
    return canvas


POWERUP_ICONS = {
    "star": [
        "....##....",
        "....##....",
        ".##++++##.",
        "##++++++##",
        ".##++++##.",
        "..##++##..",
        "...####...",
        "..##..##..",
        ".##....##.",
        "..........",
    ],
    "helmet": [
        "...####...",
        "..##++##..",
        ".##++++##.",
        ".##oooo##.",
        ".##oooo##.",
        ".########.",
        "..######..",
        "...####...",
        "..........",
        "..........",
    ],
    "grenade": [
        ".....o....",
        "....##o...",
        "...####...",
        "..######..",
        ".########.",
        ".##o##o##.",
        ".########.",
        ".##o##o##.",
        "..######..",
        "...####...",
    ],
    "shovel": [
        "..######..",
        "....##....",
        "....##....",
        "....##....",
        "....##....",
        "...####...",
        "..######..",
        ".########.",
        ".########.",
        "..######..",
    ],
    "tank": [
        "....##....",
        "....##....",
        "..######..",
        ".#o####o#.",
        ".#o####o#.",
        ".#o####o#.",
        ".#o####o#.",
        ".########.",
        "..######..",
        "..........",
    ],
    "clock": [
        "...####...",
        "..#oooo#..",
        ".#oo##oo#.",
        ".#oo#ooo#.",
        ".#oo###o#.",
        ".#oooooo#.",
        "..#oooo#..",
        "...####...",
        "..........",
        "..........",
    ],
    "shield": [
        ".########.",
        ".##oooo##.",
        ".##o##o##.",
        ".##oooo##.",
        ".##oooo##.",
        "..######..",
        "...####...",
        "....##....",
        "..........",
        "..........",
    ],
    "speed": [
        ".....####.",
        "....####..",
        "...####...",
        "..######..",
        ".######...",
        "....####..",
        "...####...",
        "..####....",
        ".####.....",
        "..........",
    ],
}

POWERUP_SPECS = [
    (
        "powerup_star.png",
        ((53, 33, 8, 255), (94, 62, 12, 255), (178, 124, 24, 255),
         (243, 200, 85, 255)),
        "star",
    ),
    (
        "powerup_helmet.png",
        ((8, 42, 45, 255), (17, 75, 78, 255), (40, 133, 133, 255),
         (117, 212, 198, 255)),
        "helmet",
    ),
    (
        "powerup_grenade.png",
        ((48, 12, 12, 255), (91, 23, 23, 255), (158, 48, 42, 255),
         (232, 106, 78, 255)),
        "grenade",
    ),
    (
        "powerup_shovel.png",
        ((43, 30, 14, 255), (84, 58, 24, 255), (144, 102, 44, 255),
         (209, 165, 90, 255)),
        "shovel",
    ),
    (
        "powerup_tank.png",
        ((12, 38, 15, 255), (29, 72, 33, 255), (63, 129, 58, 255),
         (133, 201, 103, 255)),
        "tank",
    ),
    (
        "powerup_clock.png",
        ((20, 29, 43, 255), (39, 58, 82, 255), (72, 101, 132, 255),
         (141, 175, 205, 255)),
        "clock",
    ),
    (
        "powerup_shield.png",
        ((15, 28, 53, 255), (27, 57, 107, 255), (50, 98, 168, 255),
         (108, 164, 222, 255)),
        "shield",
    ),
    (
        "powerup_speed.png",
        ((54, 24, 7, 255), (106, 49, 12, 255), (192, 92, 26, 255),
         (252, 158, 64, 255)),
        "speed",
    ),
]

ICON_COLORS = {
    "#": (255, 239, 190, 255),
    "+": (255, 255, 244, 255),
    "o": (37, 30, 25, 255),
}


def make_powerup(palette, icon_name):
    canvas = Canvas(16, 16)
    outline, frame_dark, frame, frame_light = palette

    # Badge with a rounded outer silhouette.
    canvas.fill_rect(1, 1, 14, 14, outline)
    for x, y in ((1, 1), (14, 1), (1, 14), (14, 14)):
        canvas.set(x, y, TRANSPARENT)
    canvas.fill_rect(2, 2, 12, 12, frame_dark)
    canvas.hline(2, 2, 12, frame_light)
    canvas.vline(2, 2, 12, frame_light)
    canvas.hline(2, 13, 12, frame)
    canvas.vline(13, 2, 12, frame)
    canvas.fill_rect(3, 3, 10, 10, frame)
    canvas.hline(3, 3, 10, frame_light)
    canvas.vline(3, 3, 10, frame_light)
    canvas.hline(3, 12, 10, frame_dark)
    canvas.vline(12, 3, 10, frame_dark)

    draw_mask(canvas, POWERUP_ICONS[icon_name], 3, 3, ICON_COLORS)
    return canvas


def star_points(cx, cy, points, outer_radius, inner_radius, phase):
    coordinates = []
    for index in range(points * 2):
        angle = phase + index * math.pi / points
        radius = outer_radius if index % 2 == 0 else inner_radius
        coordinates.append(
            (cx + math.cos(angle) * radius, cy + math.sin(angle) * radius)
        )
    return coordinates


def fill_polygon(canvas, points, color):
    if not points:
        return
    y_min = max(0, int(math.floor(min(point[1] for point in points))))
    y_max = min(canvas.height - 1,
                int(math.ceil(max(point[1] for point in points))))
    count = len(points)

    for y in range(y_min, y_max + 1):
        sample_y = y + 0.5
        crossings = []
        for index in range(count):
            x1, y1 = points[index]
            x2, y2 = points[(index + 1) % count]
            if (y1 <= sample_y < y2) or (y2 <= sample_y < y1):
                amount = (sample_y - y1) / (y2 - y1)
                crossings.append(x1 + amount * (x2 - x1))
        crossings.sort()
        for index in range(0, len(crossings) - 1, 2):
            first = max(0, int(math.ceil(crossings[index] - 0.5)))
            last = min(
                canvas.width - 1,
                int(math.floor(crossings[index + 1] - 0.5)),
            )
            for x in range(first, last + 1):
                canvas.set(x, y, color)


def make_explosion():
    outline = (70, 22, 8, 255)
    dark_orange = (160, 48, 13, 255)
    orange = (232, 82, 19, 255)
    bright_orange = (255, 132, 27, 255)
    yellow = (255, 204, 60, 255)
    white = (255, 249, 211, 255)
    smoke_brown = (95, 50, 28, 255)

    # Frame 0: compact flash with a white-hot core.
    frame0 = Canvas(32, 32)
    fill_polygon(
        frame0,
        star_points(16, 16, 8, 13.5, 5.5, math.pi / 8),
        outline,
    )
    fill_polygon(
        frame0,
        star_points(16, 16, 8, 12.0, 4.7, math.pi / 8),
        orange,
    )
    frame0.disc(16, 16, 6, bright_orange)
    frame0.disc(16, 16, 4, yellow)
    frame0.disc(16, 16, 2, white)
    for x, y in ((3, 7), (28, 6), (4, 25), (27, 26), (15, 1), (16, 30)):
        frame0.set(x, y, yellow)

    # Frame 1: larger, more fragmented blast with a wide orange ring.
    frame1 = Canvas(32, 32)
    fill_polygon(
        frame1,
        star_points(16, 16, 14, 14.2, 7.7, 0.0),
        outline,
    )
    fill_polygon(
        frame1,
        star_points(16, 16, 14, 12.5, 6.4, 0.0),
        dark_orange,
    )
    fill_polygon(
        frame1,
        star_points(16, 16, 9, 9.8, 4.7, 0.22),
        orange,
    )
    frame1.disc(16, 16, 5, bright_orange)
    frame1.disc(16, 16, 3, yellow)
    frame1.disc(16, 16, 1, white)
    for x, y in ((1, 15), (30, 16), (15, 1), (16, 30), (4, 4),
                 (27, 4), (4, 27), (27, 27), (6, 15), (25, 15)):
        frame1.set(x, y, bright_orange if (x + y) % 2 else yellow)

    # Frame 2: dissipating cloud of embers and smoke.
    frame2 = Canvas(32, 32)
    puffs = [
        (16, 16, 6),
        (10, 9, 4),
        (22, 10, 4),
        (8, 20, 4),
        (24, 21, 3),
        (16, 6, 3),
        (15, 26, 3),
    ]
    for cx, cy, radius in puffs:
        frame2.disc(cx, cy, radius + 1, outline)
    for cx, cy, radius in puffs:
        frame2.disc(cx, cy, radius, smoke_brown)
    inner_puffs = [
        (16, 16, 3),
        (12, 11, 2),
        (20, 12, 2),
        (11, 19, 2),
        (22, 19, 2),
        (16, 9, 2),
        (16, 23, 2),
    ]
    for cx, cy, radius in inner_puffs:
        frame2.disc(cx, cy, radius, dark_orange)
    frame2.disc(16, 16, 2, orange)
    frame2.set(16, 16, yellow)
    for x, y in ((3, 12), (28, 11), (5, 27), (26, 25), (12, 2),
                 (20, 30), (15, 14)):
        frame2.set(x, y, yellow if (x + y) % 3 else orange)
    for x, y in ((7, 14), (23, 8), (10, 24), (25, 16)):
        frame2.set(x, y, bright_orange)

    strip = Canvas(96, 32)
    strip.blit(frame0, 0, 0)
    strip.blit(frame1, 32, 0)
    strip.blit(frame2, 64, 0)
    return strip


def draw_ring(canvas, cx, cy, outer, inner, color):
    outer_sq = outer * outer
    inner_sq = inner * inner
    for y in range(cy - outer, cy + outer + 1):
        for x in range(cx - outer, cx + outer + 1):
            distance_sq = (x - cx) ** 2 + (y - cy) ** 2
            if inner_sq < distance_sq <= outer_sq:
                canvas.set(x, y, color)


def make_pickup_effect():
    """Three-frame pickup flash used for a collected power-up."""
    white = (255, 255, 244, 255)
    yellow = (240, 228, 66, 255)
    green = (0, 158, 115, 255)
    cyan = (86, 180, 233, 255)
    outline = (16, 42, 34, 255)

    frame0 = Canvas(32, 32)
    draw_ring(frame0, 16, 16, 6, 3, outline)
    draw_ring(frame0, 16, 16, 5, 3, green)
    frame0.disc(16, 16, 2, white)
    for x, y in ((16, 8), (16, 24), (8, 16), (24, 16)):
        frame0.set(x, y, yellow)

    frame1 = Canvas(32, 32)
    draw_ring(frame1, 16, 16, 11, 7, outline)
    draw_ring(frame1, 16, 16, 10, 8, green)
    for x, y in ((16, 4), (16, 28), (4, 16), (28, 16),
                 (8, 8), (24, 8), (8, 24), (24, 24)):
        frame1.set(x, y, cyan if (x + y) % 2 else yellow)
    frame1.disc(16, 16, 3, white)

    frame2 = Canvas(32, 32)
    for x, y in ((16, 2), (16, 30), (2, 16), (30, 16),
                 (5, 5), (27, 5), (5, 27), (27, 27)):
        frame2.set(x, y, green)
    for x, y in ((16, 8), (16, 24), (8, 16), (24, 16)):
        frame2.set(x, y, cyan)
    frame2.set(16, 16, white)

    strip = Canvas(96, 32)
    strip.blit(frame0, 0, 0)
    strip.blit(frame1, 32, 0)
    strip.blit(frame2, 64, 0)
    return strip


# ---------------------------------------------------------------------------
# Team icons and pixel font
# ---------------------------------------------------------------------------

TEAM_ICON_SPECS = [
    (
        "team_p1.png",
        "diamond",
        (128, 208, 118, 255),
    ),
    (
        "team_p2.png",
        "square",
        (255, 204, 92, 255),
    ),
    (
        "team_p3.png",
        "triangle",
        (86, 180, 233, 255),
    ),
    (
        "team_p4.png",
        "cross",
        (238, 184, 212, 255),
    ),
    (
        "team_enemy.png",
        "skull",
        (213, 94, 0, 255),
    ),
    (
        "team_defender.png",
        "shield",
        (0, 158, 115, 255),
    ),
]

TEAM_ICON_MASKS = {
    "diamond": [
        "....##....",
        "...####...",
        "..######..",
        ".########.",
        "##########",
        ".########.",
        "..######..",
        "...####...",
        "....##....",
        "..........",
    ],
    "square": [
        "..........",
        ".########.",
        ".########.",
        ".########.",
        ".########.",
        ".########.",
        ".########.",
        ".########.",
        ".########.",
        "..........",
    ],
    "triangle": [
        "....##....",
        "...####...",
        "..######..",
        ".########.",
        "##########",
        "..........",
        "..........",
        "..........",
        "..........",
        "..........",
    ],
    "cross": [
        "...####...",
        "...####...",
        "...####...",
        "##########",
        "##########",
        "##########",
        "##########",
        "...####...",
        "...####...",
        "..........",
    ],
    "skull": [
        "..######..",
        ".########.",
        "##########",
        "##..##..##",
        "##..##..##",
        "##########",
        ".########.",
        "..#.##.#..",
        "..........",
        "..........",
    ],
    "shield": [
        ".########.",
        ".########.",
        ".########.",
        ".########.",
        ".########.",
        "..######..",
        "..######..",
        "...####...",
        "....##....",
        "..........",
    ],
}


def make_team_icon(shape, color):
    canvas = Canvas(16, 16)
    outline = (13, 17, 23, 255)
    highlight = (255, 255, 244, 255)
    draw_mask_outlined(
        canvas,
        TEAM_ICON_MASKS[shape],
        3,
        3,
        {"#": color},
        outline,
    )
    # A tiny shared highlight keeps icons legible on dark panels.
    canvas.set(7, 6, highlight)
    return canvas


PIXEL_FONT_GLYPHS = (
    "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 -:!?./+*"
)

PIXEL_FONT_PATTERNS = {
    "A": ("01110", "10001", "10001", "11111", "10001", "10001", "10001"),
    "B": ("11110", "10001", "10001", "11110", "10001", "10001", "11110"),
    "C": ("01111", "10000", "10000", "10000", "10000", "10000", "01111"),
    "D": ("11110", "10001", "10001", "10001", "10001", "10001", "11110"),
    "E": ("11111", "10000", "10000", "11110", "10000", "10000", "11111"),
    "F": ("11111", "10000", "10000", "11110", "10000", "10000", "10000"),
    "G": ("01111", "10000", "10000", "10111", "10001", "10001", "01111"),
    "H": ("10001", "10001", "10001", "11111", "10001", "10001", "10001"),
    "I": ("11111", "00100", "00100", "00100", "00100", "00100", "11111"),
    "J": ("00111", "00010", "00010", "00010", "10010", "10010", "01100"),
    "K": ("10001", "10010", "10100", "11000", "10100", "10010", "10001"),
    "L": ("10000", "10000", "10000", "10000", "10000", "10000", "11111"),
    "M": ("10001", "11011", "10101", "10101", "10001", "10001", "10001"),
    "N": ("10001", "11001", "10101", "10011", "10001", "10001", "10001"),
    "O": ("01110", "10001", "10001", "10001", "10001", "10001", "01110"),
    "P": ("11110", "10001", "10001", "11110", "10000", "10000", "10000"),
    "Q": ("01110", "10001", "10001", "10001", "10101", "10010", "01101"),
    "R": ("11110", "10001", "10001", "11110", "10100", "10010", "10001"),
    "S": ("01111", "10000", "10000", "01110", "00001", "00001", "11110"),
    "T": ("11111", "00100", "00100", "00100", "00100", "00100", "00100"),
    "U": ("10001", "10001", "10001", "10001", "10001", "10001", "01110"),
    "V": ("10001", "10001", "10001", "10001", "10001", "01010", "00100"),
    "W": ("10001", "10001", "10001", "10101", "10101", "11011", "10001"),
    "X": ("10001", "10001", "01010", "00100", "01010", "10001", "10001"),
    "Y": ("10001", "10001", "01010", "00100", "00100", "00100", "00100"),
    "Z": ("11111", "00001", "00010", "00100", "01000", "10000", "11111"),
    "0": ("01110", "10001", "10011", "10101", "11001", "10001", "01110"),
    "1": ("00100", "01100", "00100", "00100", "00100", "00100", "01110"),
    "2": ("01110", "10001", "00001", "00010", "00100", "01000", "11111"),
    "3": ("11110", "00001", "00001", "01110", "00001", "00001", "11110"),
    "4": ("00010", "00110", "01010", "10010", "11111", "00010", "00010"),
    "5": ("11111", "10000", "10000", "11110", "00001", "00001", "11110"),
    "6": ("01110", "10000", "10000", "11110", "10001", "10001", "01110"),
    "7": ("11111", "00001", "00010", "00100", "01000", "01000", "01000"),
    "8": ("01110", "10001", "10001", "01110", "10001", "10001", "01110"),
    "9": ("01110", "10001", "10001", "01111", "00001", "00001", "01110"),
    " ": ("00000", "00000", "00000", "00000", "00000", "00000", "00000"),
    "-": ("00000", "00000", "00000", "11111", "00000", "00000", "00000"),
    ":": ("00000", "00100", "00100", "00000", "00100", "00100", "00000"),
    "!": ("00100", "00100", "00100", "00100", "00100", "00000", "00100"),
    "?": ("01110", "10001", "00001", "00010", "00100", "00000", "00100"),
    ".": ("00000", "00000", "00000", "00000", "00000", "00100", "00100"),
    "/": ("00001", "00010", "00010", "00100", "01000", "01000", "10000"),
    "+": ("00000", "00100", "00100", "11111", "00100", "00100", "00000"),
    "*": ("00000", "10101", "01110", "11111", "01110", "10101", "00000"),
}


def make_pixel_font():
    cell = 8
    columns = 16
    rows = 4
    canvas = Canvas(cell * columns, cell * rows)
    ink = (255, 255, 255, 255)
    for index, character in enumerate(PIXEL_FONT_GLYPHS):
        pattern = PIXEL_FONT_PATTERNS[character]
        if len(pattern) != 7 or any(len(row) != 5 for row in pattern):
            raise ValueError("bad pixel glyph %r" % character)
        column = index % columns
        row = index // columns
        for y, line in enumerate(pattern):
            for x, pixel in enumerate(line):
                if pixel == "1":
                    canvas.set(column * cell + x + 1, row * cell + y, ink)
    return canvas


def pixel_font_ron():
    return (
        "(\n"
        '  image: "pixel_font.png",\n'
        "  cell_width: 8,\n"
        "  cell_height: 8,\n"
        "  columns: 16,\n"
        '  glyphs: "%s",\n'
        ")\n" % PIXEL_FONT_GLYPHS
    )


# ---------------------------------------------------------------------------
# Audio synthesis
# ---------------------------------------------------------------------------


class Noise:
    """Deterministic white noise from a 32-bit LCG."""

    def __init__(self, seed):
        self.state = seed & 0xFFFFFFFF

    def sample(self):
        self.state = (1664525 * self.state + 1013904223) & 0xFFFFFFFF
        return ((self.state >> 8) / 8388607.5) - 1.0


def new_track(duration):
    return [0.0] * max(1, int(round(SAMPLE_RATE * duration)))


def add_tone(
    buffer,
    start,
    duration,
    frequency_start,
    frequency_end,
    amplitude,
    shape="square",
    attack=0.004,
    decay=0.0,
    release=0.012,
    duty=0.5,
):
    """Add a hard-edged waveform with an AD envelope (no anti-aliasing)."""
    start_index = int(round(start * SAMPLE_RATE))
    sample_count = int(round(duration * SAMPLE_RATE))
    if sample_count <= 0:
        return
    phase = 0.0
    tau = 2.0 * math.pi
    for index in range(sample_count):
        output_index = start_index + index
        if output_index >= len(buffer):
            break
        if output_index < 0:
            continue
        time = index / SAMPLE_RATE
        progress = index / (sample_count - 1) if sample_count > 1 else 0.0
        frequency = frequency_start + (
            frequency_end - frequency_start
        ) * progress
        phase = (phase + tau * frequency / SAMPLE_RATE) % tau
        if shape == "square":
            value = 1.0 if phase < tau * duty else -1.0
        elif shape == "triangle":
            value = 4.0 * abs(phase / tau - 0.5) - 1.0
        else:
            value = math.sin(phase)

        envelope = 1.0
        if attack > 0.0 and time < attack:
            envelope *= time / attack
        if decay > 0.0:
            envelope *= math.exp(-decay * time)
        if release > 0.0 and time > duration - release:
            envelope *= max(0.0, (duration - time) / release)
        buffer[output_index] += amplitude * envelope * value


def finalize(buffer, peak=AUDIO_PEAK):
    """Remove DC, normalize, add a tiny tail fade, and quantize to int16."""
    if not buffer:
        return []
    mean = sum(buffer) / len(buffer)
    centered = [sample - mean for sample in buffer]
    maximum = max(abs(sample) for sample in centered)
    if maximum < 1e-9:
        maximum = 1.0
    scale = peak * 32767.0 / maximum
    total = len(centered)
    fade = max(1, int(0.0025 * SAMPLE_RATE))
    result = []
    for index, sample in enumerate(centered):
        if index >= total - fade:
            sample *= (total - index) / fade
        value = int(round(sample * scale))
        result.append(max(-32768, min(32767, value)))
    return result


def make_fire():
    duration = 0.19
    buffer = new_track(duration)
    add_tone(buffer, 0.0, duration, 780.0, 180.0, 0.55, "square",
             attack=0.002, decay=14.0, release=0.02, duty=0.35)
    add_tone(buffer, 0.0, 0.06, 1500.0, 620.0, 0.25, "square",
             attack=0.001, decay=40.0, release=0.01, duty=0.2)
    noise = Noise(0x51F1)
    for index in range(int(0.06 * SAMPLE_RATE)):
        time = index / SAMPLE_RATE
        buffer[index] += noise.sample() * 0.35 * math.exp(-50.0 * time)
    return finalize(buffer)


def make_explosion_sfx():
    duration = 0.9
    buffer = new_track(duration)
    noise = Noise(0xB00B)
    low_pass = 0.0
    low_pass_2 = 0.0
    for index in range(len(buffer)):
        time = index / SAMPLE_RATE
        sample = noise.sample()
        low_pass += 0.18 * (sample - low_pass)
        low_pass_2 += 0.04 * (sample - low_pass_2)
        attack = min(1.0, time / 0.006)
        decay = math.exp(-3.2 * time)
        thump = math.sin(
            2.0 * math.pi * (72.0 - 28.0 * (time / duration)) * time
        )
        thump *= math.exp(-5.5 * time) * min(1.0, time / 0.004)
        crack = sample * math.exp(-20.0 * time)
        buffer[index] = (
            (0.9 * low_pass + 1.1 * low_pass_2) * decay * attack
            + 0.55 * thump
            + 0.35 * crack
        )

    noise_2 = Noise(0xBAD5EED)
    start = int(0.12 * SAMPLE_RATE)
    for index in range(int(0.22 * SAMPLE_RATE)):
        offset = start + index
        if offset >= len(buffer):
            break
        time = index / SAMPLE_RATE
        buffer[offset] += noise_2.sample() * 0.18 * math.exp(-9.0 * time)
    return finalize(buffer)


def make_pickup():
    buffer = new_track(0.52)
    notes = [
        (0.00, 659.25, 0.16),
        (0.11, 830.61, 0.16),
        (0.22, 987.77, 0.16),
        (0.33, 1318.51, 0.18),
    ]
    for start, frequency, duration in notes:
        add_tone(buffer, start, duration, frequency, frequency * 1.002, 0.30,
                 "sine", attack=0.004, decay=6.0, release=0.04)
        add_tone(buffer, start, duration, frequency * 2.0, frequency * 2.0,
                 0.10, "sine", attack=0.004, decay=9.0, release=0.04)
    return finalize(buffer)


def make_base_hit():
    duration = 0.62
    buffer = new_track(duration)
    add_tone(buffer, 0.0, 0.55, 120.0, 42.0, 0.65, "sine",
             attack=0.003, decay=4.5, release=0.06)
    add_tone(buffer, 0.0, 0.40, 64.0, 32.0, 0.35, "sine",
             attack=0.003, decay=5.0, release=0.05)
    add_tone(buffer, 0.0, 0.18, 240.0, 140.0, 0.28, "square",
             attack=0.001, decay=22.0, release=0.03, duty=0.4)

    noise = Noise(0xD15A)
    low_pass = 0.0
    for index in range(int(0.35 * SAMPLE_RATE)):
        time = index / SAMPLE_RATE
        low_pass += 0.10 * (noise.sample() - low_pass)
        buffer[index] += low_pass * 0.8 * math.exp(-12.0 * time)
    return finalize(buffer)


def make_stage_start():
    duration = 1.4
    buffer = new_track(duration)
    melody = [
        (0.00, 0.16, 392.00),
        (0.16, 0.16, 523.25),
        (0.32, 0.16, 659.25),
        (0.48, 0.30, 783.99),
    ]
    for start, note_duration, frequency in melody:
        add_tone(buffer, start, note_duration, frequency, frequency, 0.16,
                 "square", attack=0.005, decay=1.2, release=0.03, duty=0.3)
        add_tone(buffer, start, note_duration, frequency, frequency, 0.12,
                 "sine", attack=0.005, decay=1.0, release=0.03)

    chord_start = 0.78
    chord_duration = 0.55
    for frequency in (523.25, 659.25, 783.99, 1046.50):
        add_tone(buffer, chord_start, chord_duration, frequency, frequency,
                 0.09, "square", attack=0.006, decay=1.5, release=0.05,
                 duty=0.3)
        add_tone(buffer, chord_start, chord_duration, frequency, frequency,
                 0.06, "sine", attack=0.006, decay=1.4, release=0.05)
    add_tone(buffer, chord_start, chord_duration, 130.81, 130.81, 0.22,
             "sine", attack=0.006, decay=1.2, release=0.06)
    return finalize(buffer)


def make_ui_click():
    buffer = new_track(0.11)
    add_tone(buffer, 0.0, 0.06, 1600.0, 900.0, 0.40, "square",
             attack=0.001, decay=55.0, release=0.01)
    add_tone(buffer, 0.0, 0.09, 420.0, 250.0, 0.18, "sine",
             attack=0.001, decay=40.0, release=0.02)
    noise = Noise(0xC11C)
    for index in range(int(0.025 * SAMPLE_RATE)):
        time = index / SAMPLE_RATE
        buffer[index] += noise.sample() * 0.25 * math.exp(-90.0 * time)
    return finalize(buffer)


def write_wav(filename, samples):
    path = os.path.join(AUDIO_DIR, filename)
    frames = struct.pack("<%dh" % len(samples), *samples)
    with wave.open(path, "wb") as handle:
        handle.setnchannels(1)
        handle.setsampwidth(2)
        handle.setframerate(SAMPLE_RATE)
        handle.writeframes(frames)


# ---------------------------------------------------------------------------
# Asset manifest
# ---------------------------------------------------------------------------

PNG_SPECS = [
    ("brick.png", 16, 16),
    ("steel.png", 16, 16),
    ("water.png", 16, 16),
    ("forest.png", 16, 16),
    ("ice.png", 16, 16),
    ("empty.png", 16, 16),
    ("eagle.png", 32, 32),
    ("tank_p1.png", 32, 32),
    ("tank_p2.png", 32, 32),
    ("tank_enemy_basic.png", 32, 32),
    ("tank_enemy_fast.png", 32, 32),
    ("tank_enemy_power.png", 32, 32),
    ("tank_enemy_armor.png", 32, 32),
    ("tank_p3.png", 32, 32),
    ("tank_p4.png", 32, 32),
    ("projectile.png", 8, 8),
    ("powerup_star.png", 16, 16),
    ("powerup_helmet.png", 16, 16),
    ("powerup_grenade.png", 16, 16),
    ("powerup_shovel.png", 16, 16),
    ("powerup_tank.png", 16, 16),
    ("powerup_clock.png", 16, 16),
    ("powerup_shield.png", 16, 16),
    ("powerup_speed.png", 16, 16),
    ("explosion.png", 96, 32),
    ("tank_p1_hull.png", 96, 32),
    ("tank_p2_hull.png", 96, 32),
    ("tank_enemy_basic_hull.png", 96, 32),
    ("tank_enemy_fast_hull.png", 96, 32),
    ("tank_enemy_power_hull.png", 96, 32),
    ("tank_enemy_armor_hull.png", 96, 32),
    ("tank_p3_hull.png", 96, 32),
    ("tank_p4_hull.png", 96, 32),
    ("tank_p1_turret.png", 32, 32),
    ("tank_p2_turret.png", 32, 32),
    ("tank_enemy_basic_turret.png", 32, 32),
    ("tank_enemy_fast_turret.png", 32, 32),
    ("tank_enemy_power_turret.png", 32, 32),
    ("tank_enemy_armor_turret.png", 32, 32),
    ("tank_p3_turret.png", 32, 32),
    ("tank_p4_turret.png", 32, 32),
    ("pickup_effect.png", 96, 32),
    ("team_p1.png", 16, 16),
    ("team_p2.png", 16, 16),
    ("team_p3.png", 16, 16),
    ("team_p4.png", 16, 16),
    ("team_enemy.png", 16, 16),
    ("team_defender.png", 16, 16),
]

FONT_PNG_SPECS = [
    ("pixel_font.png", 128, 32),
]

WAV_SPECS = [
    "fire.wav",
    "explosion.wav",
    "pickup.wav",
    "base_hit.wav",
    "stage_start.wav",
    "ui_click.wav",
]


# ---------------------------------------------------------------------------
# Generation
# ---------------------------------------------------------------------------


def generate_sprites():
    sprites = [
        ("brick.png", make_brick()),
        ("steel.png", make_steel()),
        ("water.png", make_water()),
        ("forest.png", make_forest()),
        ("ice.png", make_ice()),
        ("empty.png", make_empty()),
        ("eagle.png", make_eagle()),
    ]
    for filename, outline, body_dark, body, body_light, accent in TANK_PALETTES:
        emblem = TANK_EMBLEMS[filename]
        sprites.append(
            (
                filename,
                make_tank(
                    outline, body_dark, body, body_light, accent, emblem
                ),
            )
        )
    sprites.append(("projectile.png", make_projectile()))
    for filename, palette, icon_name in POWERUP_SPECS:
        sprites.append((filename, make_powerup(palette, icon_name)))
    sprites.append(("explosion.png", make_explosion()))

    # Animated hull strips keep the tread pattern moving without loading a
    # separate image per animation frame at runtime.
    for filename, outline, body_dark, body, body_light, accent in TANK_PALETTES:
        base = filename.rsplit(".", 1)[0]
        emblem = TANK_EMBLEMS[filename]
        sprites.append(
            (
                "%s_hull.png" % base,
                make_tank_hull_strip(
                    outline, body_dark, body, body_light, accent, emblem
                ),
            )
        )
    for filename, outline, body_dark, body, body_light, accent in TANK_PALETTES:
        base = filename.rsplit(".", 1)[0]
        emblem = TANK_EMBLEMS[filename]
        sprites.append(
            (
                "%s_turret.png" % base,
                make_tank_turret(
                    outline, body_dark, body, body_light, accent, emblem
                ),
            )
        )
    sprites.append(("pickup_effect.png", make_pickup_effect()))
    for filename, shape, color in TEAM_ICON_SPECS:
        sprites.append((filename, make_team_icon(shape, color)))

    expected = [name for name, _, _ in PNG_SPECS]
    actual = [name for name, _ in sprites]
    if actual != expected:
        raise RuntimeError("sprite manifest order does not match PNG_SPECS")

    os.makedirs(SPRITES_DIR, exist_ok=True)
    for filename, canvas in sprites:
        write_png(filename, canvas)
    return len(sprites)


def generate_fonts():
    os.makedirs(FONTS_DIR, exist_ok=True)
    fonts = [("pixel_font.png", make_pixel_font())]
    if [name for name, _ in fonts] != [name for name, _, _ in FONT_PNG_SPECS]:
        raise RuntimeError("font manifest order does not match FONT_PNG_SPECS")
    for filename, canvas in fonts:
        write_png(filename, canvas, FONTS_DIR)
    with open(os.path.join(FONTS_DIR, "pixel_font.ron"), "w") as handle:
        handle.write(pixel_font_ron())
    return len(fonts)


def generate_audio():
    sounds = [
        ("fire.wav", make_fire()),
        ("explosion.wav", make_explosion_sfx()),
        ("pickup.wav", make_pickup()),
        ("base_hit.wav", make_base_hit()),
        ("stage_start.wav", make_stage_start()),
        ("ui_click.wav", make_ui_click()),
    ]
    if [name for name, _ in sounds] != WAV_SPECS:
        raise RuntimeError("audio manifest order does not match WAV_SPECS")

    os.makedirs(AUDIO_DIR, exist_ok=True)
    for filename, samples in sounds:
        write_wav(filename, samples)
    return len(sounds)


# ---------------------------------------------------------------------------
# Verification
# ---------------------------------------------------------------------------


def verify_png(path, expected_width, expected_height):
    with open(path, "rb") as handle:
        data = handle.read()
    if not data.startswith(PNG_SIGNATURE):
        raise ValueError("bad PNG signature")

    position = len(PNG_SIGNATURE)
    width = None
    height = None
    color_type = None
    bit_depth = None
    idat = bytearray()
    seen_ihdr = False
    seen_iend = False

    while position < len(data):
        if position + 8 > len(data):
            raise ValueError("truncated PNG chunk header")
        length = struct.unpack(">I", data[position:position + 4])[0]
        chunk_type = data[position + 4:position + 8]
        chunk_start = position + 8
        chunk_end = chunk_start + length
        if chunk_end + 4 > len(data):
            raise ValueError("truncated PNG chunk")
        chunk_data = data[chunk_start:chunk_end]
        stored_crc = struct.unpack(">I", data[chunk_end:chunk_end + 4])[0]
        computed_crc = zlib.crc32(chunk_type + chunk_data) & 0xFFFFFFFF
        if stored_crc != computed_crc:
            raise ValueError("bad CRC in %s" % chunk_type.decode("ascii", "replace"))

        if chunk_type == b"IHDR":
            if seen_ihdr:
                raise ValueError("duplicate IHDR")
            if length != 13:
                raise ValueError("bad IHDR length")
            (width, height, bit_depth, color_type, compression, filter_method,
             interlace) = struct.unpack(">IIBBBBB", chunk_data)
            if compression != 0 or filter_method != 0 or interlace != 0:
                raise ValueError("unsupported PNG encoding")
            seen_ihdr = True
        elif chunk_type == b"IDAT":
            idat.extend(chunk_data)
        elif chunk_type == b"IEND":
            seen_iend = True
            break
        position = chunk_end + 4

    if not seen_ihdr or not seen_iend:
        raise ValueError("missing IHDR or IEND")
    if bit_depth != 8 or color_type != 6:
        raise ValueError("expected 8-bit RGBA PNG")
    if width != expected_width or height != expected_height:
        raise ValueError(
            "expected %dx%d, found %dx%d"
            % (expected_width, expected_height, width, height)
        )
    if not idat:
        raise ValueError("missing IDAT")

    raw = zlib.decompress(bytes(idat))
    stride = 1 + width * 4
    if len(raw) != height * stride:
        raise ValueError("unexpected decompressed image size")
    for row in range(height):
        if raw[row * stride] != 0:
            raise ValueError("expected filter type 0 on row %d" % row)
    return width, height


def verify_wav(path):
    with open(path, "rb") as handle:
        header = handle.read(12)
    if len(header) < 12 or header[:4] != b"RIFF" or header[8:12] != b"WAVE":
        raise ValueError("bad RIFF/WAVE signature")

    with wave.open(path, "rb") as handle:
        channels = handle.getnchannels()
        sample_width = handle.getsampwidth()
        frame_rate = handle.getframerate()
        frame_count = handle.getnframes()
        compression = handle.getcomptype()
        frames = handle.readframes(frame_count)

    if channels != 1:
        raise ValueError("expected mono, found %d channels" % channels)
    if sample_width != 2:
        raise ValueError("expected 16-bit samples, found %d bytes" % sample_width)
    if frame_rate != SAMPLE_RATE:
        raise ValueError("expected %d Hz, found %d Hz" % (SAMPLE_RATE, frame_rate))
    if compression != "NONE":
        raise ValueError("expected uncompressed PCM")
    if frame_count <= 0:
        raise ValueError("no audio frames")

    duration = frame_count / float(frame_rate)
    if not 0.1 <= duration <= 1.5:
        raise ValueError("duration %.3f s is outside 0.1-1.5 s" % duration)

    samples = struct.unpack("<%dh" % frame_count, frames)
    peak = max(max(samples), -min(samples))
    if peak < 1000:
        raise ValueError("audio is effectively silent")
    if peak > 32000:
        raise ValueError("audio peak is too close to clipping")
    return duration, frame_count, peak


def check_assets():
    errors = []
    checked = 0

    for filename, width, height in PNG_SPECS:
        relative = os.path.join("assets", "sprites", filename)
        path = os.path.join(SPRITES_DIR, filename)
        if not os.path.isfile(path):
            errors.append("%s: missing" % relative)
            continue
        try:
            actual_width, actual_height = verify_png(path, width, height)
        except Exception as error:  # noqa: BLE001 - report every bad asset
            errors.append("%s: %s" % (relative, error))
            continue
        print("OK  %-46s %2dx%-2d RGBA PNG" % (relative, actual_width,
                                               actual_height))
        checked += 1

    for filename in WAV_SPECS:
        relative = os.path.join("assets", "audio", filename)
        path = os.path.join(AUDIO_DIR, filename)
        if not os.path.isfile(path):
            errors.append("%s: missing" % relative)
            continue
        try:
            duration, frame_count, peak = verify_wav(path)
        except Exception as error:  # noqa: BLE001 - report every bad asset
            errors.append("%s: %s" % (relative, error))
            continue
        print(
            "OK  %-46s %5d Hz mono 16-bit %.2f s (%d frames, peak %d)"
            % (relative, SAMPLE_RATE, duration, frame_count, peak)
        )
        checked += 1

    for filename, width, height in FONT_PNG_SPECS:
        relative = os.path.join("assets", "fonts", filename)
        path = os.path.join(FONTS_DIR, filename)
        if not os.path.isfile(path):
            errors.append("%s: missing" % relative)
            continue
        try:
            actual_width, actual_height = verify_png(path, width, height)
        except Exception as error:  # noqa: BLE001 - report every bad asset
            errors.append("%s: %s" % (relative, error))
            continue
        print("OK  %-46s %2dx%-2d RGBA PNG" % (relative, actual_width,
                                               actual_height))
        checked += 1

    font_metadata = os.path.join(FONTS_DIR, "pixel_font.ron")
    if not os.path.isfile(font_metadata):
        errors.append("assets/fonts/pixel_font.ron: missing")
    else:
        with open(font_metadata, encoding="utf-8") as handle:
            if PIXEL_FONT_GLYPHS not in handle.read():
                errors.append("assets/fonts/pixel_font.ron: glyph order mismatch")
            else:
                print("OK  %-46s glyph metadata" % "assets/fonts/pixel_font.ron")
                checked += 1

    expected = len(PNG_SPECS) + len(FONT_PNG_SPECS) + len(WAV_SPECS) + 1
    if errors:
        for error in errors:
            print("FAIL " + error)
        print("\n%d of %d assets failed validation." % (len(errors), expected))
        raise SystemExit(1)
    print("\nAll %d assets passed validation." % checked)


# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------


def main():
    parser = argparse.ArgumentParser(
        description="Generate deterministic placeholder sprites and SFX."
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="verify existing assets instead of writing them",
    )
    args = parser.parse_args()

    if args.check:
        check_assets()
        return

    sprite_count = generate_sprites()
    font_count = generate_fonts()
    audio_count = generate_audio()
    print(
        "Generated %d sprites in %s, %d font atlas in %s, and %d sounds in %s."
        % (
            sprite_count,
            SPRITES_DIR,
            font_count,
            FONTS_DIR,
            audio_count,
            AUDIO_DIR,
        )
    )
    print("Run 'python3 tools/generate_assets.py --check' to validate them.")


if __name__ == "__main__":
    main()
