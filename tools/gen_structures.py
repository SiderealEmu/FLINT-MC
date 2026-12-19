# Packs vanilla's structure templates (data/minecraft/structure/**/*.nbt from the server jar)
# into assets/structures.bin, laid out like datapack.bin: u32 index size, index (u32 count,
# then per file: u16 name length, name without ".nbt", u32 offset, u32 deflated size, u32 raw
# size), then raw-deflate bodies of the uncompressed NBT.
# usage: gen_structures.py <extracted jar data dir, e.g. /tmp/vjar/data/data/minecraft> <assets dir>
import glob, gzip, struct, sys, zlib
SRC, OUT = sys.argv[1], sys.argv[2]
files = []
for f in sorted(glob.glob(SRC + '/structure/**/*.nbt', recursive=True)):
    rel = f[len(SRC) + len('/structure/'):-4]
    files.append((rel, gzip.decompress(open(f, 'rb').read())))
index = bytearray(struct.pack('<I', len(files)))
body = bytearray()
for rel, raw in files:
    c = zlib.compressobj(9, zlib.DEFLATED, -15)
    z = c.compress(raw) + c.flush()
    name = rel.encode()
    index += struct.pack('<H', len(name)) + name + struct.pack('<III', len(body), len(z), len(raw))
    body += z
open(OUT + '/structures.bin', 'wb').write(struct.pack('<I', len(index)) + index + body)
print('structures.bin', len(files), 'templates,', sum(len(r) for _, r in files), 'bytes NBT ->', len(index) + len(body), 'bytes')
