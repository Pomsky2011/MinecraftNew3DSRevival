#!/usr/bin/env python3
"""Prints where a Java world's player is and its spawn, from level.dat, as chunk coordinates too.

Usage: python3 -I tools/level_spawn.py "<world folder>"
For writing the 3DS client's view.txt ("cx cz radius") round the place a test world was built.
"""
import gzip
import struct
import sys


def read(data, pos, kind):
    """One NBT payload of `kind` at `pos`; returns (value, new pos)."""
    if kind == 1:
        return struct.unpack_from(">b", data, pos)[0], pos + 1
    if kind == 2:
        return struct.unpack_from(">h", data, pos)[0], pos + 2
    if kind == 3:
        return struct.unpack_from(">i", data, pos)[0], pos + 4
    if kind == 4:
        return struct.unpack_from(">q", data, pos)[0], pos + 8
    if kind == 5:
        return struct.unpack_from(">f", data, pos)[0], pos + 4
    if kind == 6:
        return struct.unpack_from(">d", data, pos)[0], pos + 8
    if kind in (7, 11, 12):
        n = struct.unpack_from(">i", data, pos)[0]
        size = {7: 1, 11: 4, 12: 8}[kind]
        return None, pos + 4 + n * size
    if kind == 8:
        n = struct.unpack_from(">H", data, pos)[0]
        return data[pos + 2:pos + 2 + n].decode("utf-8", "replace"), pos + 2 + n
    if kind == 9:
        inner, n = struct.unpack_from(">bi", data, pos)
        pos += 5
        out = []
        for _ in range(n):
            v, pos = read(data, pos, inner)
            out.append(v)
        return out, pos
    if kind == 10:
        out = {}
        while True:
            tag = data[pos]
            pos += 1
            if tag == 0:
                return out, pos
            n = struct.unpack_from(">H", data, pos)[0]
            name = data[pos + 2:pos + 2 + n].decode("utf-8", "replace")
            pos += 2 + n
            out[name], pos = read(data, pos, tag)
    raise ValueError(f"tag {kind}")


def main():
    data = gzip.open(f"{sys.argv[1]}/level.dat").read()
    root, _ = read(data, 3 + struct.unpack_from(">H", data, 1)[0], 10)
    level = root.get("Data", root)
    player = level.get("Player", {})
    pos = player.get("Pos")
    if pos:
        print("player %.2f %.2f %.2f  chunk %d %d" % (pos[0], pos[1], pos[2], int(pos[0]) >> 4, int(pos[2]) >> 4))
    spawn = level.get("spawn")
    if isinstance(spawn, dict) and "pos" in spawn:
        print("spawn", spawn["pos"])
    for key in ("SpawnX", "SpawnY", "SpawnZ"):
        if key in level:
            print(key, level[key])


if __name__ == "__main__":
    main()
