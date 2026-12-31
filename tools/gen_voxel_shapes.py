#!/usr/bin/env python3
"""Build src/assets/bedrock_voxel_shapes.bin, the body of Bedrock's VoxelShapes packet.

Bedrock Dedicated Server sends the block collision shapes before StartGame; blocks whose
shape the game lacks lose their collision. The shapes are vanilla's, captured from Bedrock
Dedicated Server 1.26.70 and stored as network NBT by Dragonfly (MIT):
server/world/voxel_shapes.nbt in github.com/df-mc/dragonfly. The 1.26.71.1 server sends
the same 23,178 bytes.

Usage: tools/gen_voxel_shapes.py <voxel_shapes.nbt> [src/assets/bedrock_voxel_shapes.bin]

The output is the packet body as gophertunnel writes it: shapes (varuint count; per shape
three u8 sizes, varuint-prefixed u8 storage, three varuint-prefixed f32 LE axis lists),
the name map (varuint count; varuint-prefixed name, u16 LE id) and a u16 LE custom shape
count.
"""

import struct
import sys


class Nbt:
    """Network (varint) little-endian NBT, as Bedrock sends it."""

    def __init__(self, data):
        self.d = data
        self.i = 0

    def u8(self):
        v = self.d[self.i]
        self.i += 1
        return v

    def uvar(self):
        v = shift = 0
        while True:
            b = self.u8()
            v |= (b & 0x7F) << shift
            if b < 0x80:
                return v
            shift += 7

    def zz(self):
        v = self.uvar()
        return (v >> 1) ^ -(v & 1)

    def take(self, n):
        v = self.d[self.i:self.i + n]
        if len(v) != n:
            raise ValueError("truncated NBT")
        self.i += n
        return v

    def string(self):
        return self.take(self.uvar()).decode()

    def payload(self, tag):
        if tag == 1:
            return struct.unpack("<b", self.take(1))[0]
        if tag == 2:
            return struct.unpack("<h", self.take(2))[0]
        if tag == 3 or tag == 4:
            return self.zz()
        if tag == 5:
            return struct.unpack("<f", self.take(4))[0]
        if tag == 6:
            return struct.unpack("<d", self.take(8))[0]
        if tag == 7:
            return list(self.take(self.zz()))
        if tag == 8:
            return self.string()
        if tag == 9:
            inner = self.u8()
            return [self.payload(inner) for _ in range(self.zz())]
        if tag == 10:
            out = {}
            while True:
                t = self.u8()
                if t == 0:
                    return out
                name = self.string()
                out[name] = self.payload(t)
        if tag == 11 or tag == 12:
            return [self.zz() for _ in range(self.zz())]
        raise ValueError(f"unknown NBT tag {tag}")

    def root(self):
        tag = self.u8()
        self.string()
        return self.payload(tag)


def uvar(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def floats(xs):
    return uvar(len(xs)) + b"".join(struct.pack("<f", x) for x in xs)


def main():
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    src = open(sys.argv[1], "rb").read()
    r = Nbt(src)
    root = r.root()
    if r.i != len(src):
        sys.exit(f"{len(src) - r.i} bytes left over after the NBT")
    out = bytearray(uvar(len(root["shapes"])))
    for s in root["shapes"]:
        c = s["cells"]
        storage = bytes(v & 0xFF for v in c["storage"])
        out += bytes([c["x_size"] & 0xFF, c["y_size"] & 0xFF, c["z_size"] & 0xFF])
        out += uvar(len(storage)) + storage
        out += floats(s["x_coordinates"]) + floats(s["y_coordinates"]) + floats(s["z_coordinates"])
    out += uvar(len(root["name_map"]))
    for e in root["name_map"]:
        name = e["name"].encode()
        out += uvar(len(name)) + name + struct.pack("<H", e["id"] & 0xFFFF)
    out += struct.pack("<H", root["custom_shape_count"] & 0xFFFF)
    dst = sys.argv[2] if len(sys.argv) == 3 else "src/assets/bedrock_voxel_shapes.bin"
    open(dst, "wb").write(out)
    print(f"{dst}: {len(root['shapes'])} shapes, {len(root['name_map'])} names, "
          f"{root['custom_shape_count']} custom, {len(out)} bytes")


if __name__ == "__main__":
    main()
