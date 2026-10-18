"""Draws the port's app icon: a snowy mountain and a snowboard on a blue tile.

Our own drawing (no EA or SSX trademark, no game art). Writes
`crates/ssx3-game/icon/ssx3-port.ico` (PNG images at 16-256 px, which
Windows Vista and later read) and `ssx3-port.svg` beside it, the same shapes
as a vector. Pure Python, no packages:

    python -I tools/make_icon.py
"""
import math
import pathlib
import struct
import zlib

OUT = pathlib.Path(__file__).resolve().parent.parent / "crates" / "ssx3-game" / "icon"
SIZES = [16, 24, 32, 48, 64, 128, 256]
SS = 4  # samples per pixel along each axis

# The shapes on a 256-unit square, back to front: (kind, data, rgba).
TILE = (0x1e, 0x4f, 0x8f, 255)
FAR = [(18, 196), (92, 70), (166, 196)]
NEAR = [(70, 214), (158, 52), (246, 214)]
CAP_FAR = [(92, 70), (113, 106), (100, 98), (88, 112), (72, 104)]
CAP_NEAR = [(158, 52), (188, 107), (170, 96), (156, 116), (140, 98), (128, 107)]
BOARD = ((44, 222), (212, 176), 13)  # a capsule: two ends and its radius
SHAPES = [
    ("poly", FAR, (0x8f, 0xb4, 0xdc, 255)),
    ("poly", NEAR, (0xd8, 0xe6, 0xf4, 255)),
    ("poly", CAP_FAR, (255, 255, 255, 255)),
    ("poly", CAP_NEAR, (255, 255, 255, 255)),
    ("capsule", BOARD, (0xf2, 0x8c, 0x28, 255)),
]
RADIUS = 44  # the tile's rounded corners


def in_poly(x, y, pts):
    inside = False
    j = len(pts) - 1
    for i, (xi, yi) in enumerate(pts):
        xj, yj = pts[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            inside = not inside
        j = i
    return inside


def in_capsule(x, y, cap):
    (ax, ay), (bx, by), r = cap
    dx, dy = bx - ax, by - ay
    t = max(0.0, min(1.0, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)))
    return math.hypot(x - ax - t * dx, y - ay - t * dy) <= r


def in_tile(x, y):
    cx = min(max(x, RADIUS), 256 - RADIUS)
    cy = min(max(y, RADIUS), 256 - RADIUS)
    return math.hypot(x - cx, y - cy) <= RADIUS


def colour_at(x, y):
    if not in_tile(x, y):
        return None
    c = TILE
    for kind, data, rgba in SHAPES:
        if (in_poly if kind == "poly" else in_capsule)(x, y, data):
            c = rgba
    return c


def render(size):
    rows = []
    scale = 256 / size
    for py in range(size):
        row = bytearray([0])
        for px in range(size):
            acc = [0, 0, 0, 0]
            for sy in range(SS):
                for sx in range(SS):
                    c = colour_at((px + (sx + 0.5) / SS) * scale, (py + (sy + 0.5) / SS) * scale)
                    if c:
                        for k in range(3):
                            acc[k] += c[k] * c[3]
                        acc[3] += c[3]
            a = acc[3]
            if a:
                row += bytes([round(acc[0] / a), round(acc[1] / a), round(acc[2] / a), round(a / (SS * SS))])
            else:
                row += bytes(4)
        rows.append(bytes(row))
    raw = b"".join(rows)

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def svg():
    def poly(pts, rgba):
        return f'  <polygon points="{" ".join(f"{x},{y}" for x, y in pts)}" fill="#{rgba[0]:02x}{rgba[1]:02x}{rgba[2]:02x}"/>'
    (ax, ay), (bx, by), r = BOARD
    lines = ['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">',
             f'  <rect width="256" height="256" rx="{RADIUS}" fill="#{TILE[0]:02x}{TILE[1]:02x}{TILE[2]:02x}"/>']
    for kind, data, rgba in SHAPES:
        if kind == "poly":
            lines.append(poly(data, rgba))
    lines.append(f'  <line x1="{ax}" y1="{ay}" x2="{bx}" y2="{by}" stroke="#f28c28" stroke-width="{2 * r}" stroke-linecap="round"/>')
    lines.append("</svg>")
    return "\n".join(lines) + "\n"


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    pngs = [render(s) for s in SIZES]
    head = struct.pack("<HHH", 0, 1, len(pngs))
    offset = 6 + 16 * len(pngs)
    entries = b""
    for s, png in zip(SIZES, pngs):
        entries += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(png), offset)
        offset += len(png)
    (OUT / "ssx3-port.ico").write_bytes(head + entries + b"".join(pngs))
    (OUT / "ssx3-port.svg").write_text(svg(), encoding="utf-8")
    print(f"wrote {OUT / 'ssx3-port.ico'} ({offset} bytes)")


if __name__ == "__main__":
    main()
