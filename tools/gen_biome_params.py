#!/usr/bin/env python3
"""Packs the vanilla multi-noise biome parameter lists into src/assets/biome_params.bin.

Input: the output of `java GenDump biomes 0 <file>` (tools/validator/GenDump.java), one line
per entry in registry order: "p <preset> <biome> tmin tmax hmin hmax cmin cmax emin emax
dmin dmax wmin wmax offset" (quantized longs, all within i16).
Output (zlib): u8 preset count; per preset: name, u8 biome count, biome names, u16 entry
count, entries of u8 biome index + 13 x i16 LE. Strings are u8 length + UTF-8.
"""
import struct, sys, zlib

src = sys.argv[1] if len(sys.argv) > 1 else '/tmp/gd/biomes.txt'
dst = sys.argv[2] if len(sys.argv) > 2 else 'src/assets/biome_params.bin'
presets = {}
for line in open(src):
    f = line.split()
    if not f or f[0] != 'p':
        continue
    presets.setdefault(f[1], []).append((f[2], [int(v) for v in f[3:16]]))

def s(x):
    b = x.encode()
    return bytes([len(b)]) + b

out = bytearray([len(presets)])
for name, entries in presets.items():
    names = list(dict.fromkeys(b for b, _ in entries))
    out += s(name) + bytes([len(names)]) + b''.join(s(n) for n in names)
    out += struct.pack('<H', len(entries))
    for b, vals in entries:
        out += bytes([names.index(b)]) + struct.pack('<13h', *vals)
open(dst, 'wb').write(zlib.compress(bytes(out), 9))
print(dst, len(out), '->', len(zlib.compress(bytes(out), 9)))
