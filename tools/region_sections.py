#!/usr/bin/env python3
"""Reports chunk sections in a region file that lack `biomes` or `block_states`, and what keys
those sections do have, for diagnosing worlds the 3DS client refuses.

Usage: python3 -I tools/region_sections.py <r.X.Z.mca> [chunk-x chunk-z]
"""
import struct
import sys
import zlib

sys.path.insert(0, sys.path[0])
from level_spawn import read  # noqa: E402  (the NBT reader)


def chunks(path):
    data = open(path, "rb").read()
    for i in range(1024):
        offset = struct.unpack_from(">I", data, i * 4)[0]
        sector, count = offset >> 8, offset & 0xFF
        if count == 0:
            continue
        length, kind = struct.unpack_from(">IB", data, sector * 4096)
        raw = data[sector * 4096 + 5:sector * 4096 + 4 + length]
        body = zlib.decompress(raw) if kind == 2 else raw
        root, _ = read(body, 3 + struct.unpack_from(">H", body, 1)[0], 10)
        yield root


def main():
    want = tuple(int(v) for v in sys.argv[2:4]) if len(sys.argv) > 3 else None
    bad = 0
    for root in chunks(sys.argv[1]):
        at = (root.get("xPos"), root.get("zPos"))
        if want and at != want:
            continue
        for section in root.get("sections", []):
            missing = [k for k in ("biomes", "block_states") if k not in section]
            if missing:
                bad += 1
                if bad <= 10:
                    print(at, "Y", section.get("Y"), "lacks", missing, "has", sorted(section))
        if want:
            print(at, "status", root.get("Status"), "sections", len(root.get("sections", [])))
    print(bad, "sections lacking something")


if __name__ == "__main__":
    main()
