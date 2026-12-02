#!/usr/bin/env python3
"""Decodes one mip level of an N3TX atlas page (lcer-build's romfs/atlases/<name>-<n>.bin) to a PNG,
optionally cropped, to see what the 3DS is given at levels the previews don't show.

    python3 -I tools/page_level.py <page.bin> <level> <out.png> [x y w h]   # crop in level-0 texels

Needs ImageMagick (`magick`) to write the PNG.
"""
import struct
import subprocess
import sys


def morton(x, y):
    return (x & 1) | (y & 1) << 1 | (x & 2) << 1 | (y & 2) << 2 | (x & 4) << 2 | (y & 4) << 3


def decode(texel, fmt):
    if fmt == 0:  # RGB565
        r, g, b, a = texel >> 11 & 31, texel >> 5 & 63, texel & 31, 255
        return r * 255 // 31, g * 255 // 63, b * 255 // 31, a
    if fmt == 1:  # RGBA4
        return tuple((texel >> s & 15) * 17 for s in (12, 8, 4, 0))
    r, g, b, a = texel >> 11 & 31, texel >> 6 & 31, texel >> 1 & 31, texel & 1  # RGBA5551
    return r * 255 // 31, g * 255 // 31, b * 255 // 31, a * 255


def main():
    path, level, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    data = open(path, "rb").read()
    assert data[:4] == b"N3TX", "not an N3TX page"
    fmt, levels = data[4], data[5]
    width, height = struct.unpack("<HH", data[6:10])
    offset = 10
    for l in range(level):
        offset += (width >> l) * (height >> l) * 2
    w, h = width >> level, height >> level
    x0, y0, cw, ch = 0, 0, w, h
    if len(sys.argv) == 8:
        x0, y0, cw, ch = (int(v) >> level for v in sys.argv[4:8])
    pixels = bytearray()
    for y in range(y0, y0 + ch):
        for x in range(x0, x0 + cw):
            at = offset + (((y // 8) * (w // 8) + x // 8) * 64 + morton(x % 8, y % 8)) * 2
            pixels += bytes(decode(struct.unpack("<H", data[at:at + 2])[0], fmt))
    subprocess.run(["magick", "-size", f"{cw}x{ch}", "-depth", "8", "rgba:-", out], input=bytes(pixels), check=True)
    print(f"{path}: format {fmt}, {levels} levels, {width}x{height}; level {level} ({cw}x{ch}) -> {out}")


if __name__ == "__main__":
    main()
