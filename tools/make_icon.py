"""Draws the Tokari icon (a receipt on a green tile) into assets/.

Run from the repository root: python tools/make_icon.py
"""
import pathlib
import struct
import zlib

GREEN = (15, 107, 70)
WHITE = (255, 255, 255)
SAMPLES = 4  # per axis, for smooth edges


def inside_tile(x, y, radius=0.22):
    dx = max(radius - x, 0, x - (1 - radius))
    dy = max(radius - y, 0, y - (1 - radius))
    return dx * dx + dy * dy <= radius * radius


def colour(x, y):
    """Colour at a point of the unit square, or None outside the tile."""
    if not inside_tile(x, y):
        return None
    left, right, top, bottom = 0.26, 0.74, 0.17, 0.80
    if left <= x <= right and y >= top:
        tooth = (x - left) / ((right - left) / 4) % 1
        if y <= bottom + 0.07 * (1 - abs(2 * tooth - 1)):
            for line_y, line_right in ((0.31, 0.66), (0.45, 0.66), (0.59, 0.52)):
                if 0.34 <= x <= line_right and line_y <= y <= line_y + 0.065:
                    return GREEN
            return WHITE
    return GREEN


def png(size):
    rows = bytearray()
    for py in range(size):
        rows.append(0)
        for px in range(size):
            hits = []
            for sy in range(SAMPLES):
                for sx in range(SAMPLES):
                    c = colour((px + (sx + 0.5) / SAMPLES) / size, (py + (sy + 0.5) / SAMPLES) / size)
                    if c:
                        hits.append(c)
            alpha = round(255 * len(hits) / SAMPLES**2)
            rgb = [round(sum(c[i] for c in hits) / len(hits)) if hits else 0 for i in range(3)]
            rows.extend((*rgb, alpha))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(bytes(rows), 9)) + chunk(b"IEND", b"")


def ico(images):
    offset = 6 + 16 * len(images)
    entries, body = b"", b""
    for size, data in images:
        entries += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
        body += data
    return struct.pack("<HHH", 0, 1, len(images)) + entries + body


assets = pathlib.Path("assets")
assets.mkdir(exist_ok=True)
images = [(size, png(size)) for size in (16, 24, 32, 48, 64, 256)]
(assets / "tokari.ico").write_bytes(ico(images))
(assets / "tokari.png").write_bytes(images[-1][1])
