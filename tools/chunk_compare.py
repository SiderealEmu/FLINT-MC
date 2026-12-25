# Compare level_chunk_with_light packets captured from two servers (e.g. vanilla vs Flint)
# for the same world: block states, biomes, heightmaps, block entities and light.
# (Flint with `plain_buried_rock = false`: hidden rock is sent as plain rock otherwise.)
# usage: chunk_compare.py <capture_dir_a> <capture_dir_b>
import sys, os, struct, glob

def rvi(b, i):
    r = s = 0
    while True:
        c = b[i]; i += 1; r |= (c & 0x7f) << s; s += 7
        if not c & 0x80: break
    if r & 0x80000000: r -= 1 << 32
    return r, i

def skip_nbt_payload(b, i, t):
    if t == 1: return i + 1
    if t == 2: return i + 2
    if t in (3, 5): return i + 4
    if t in (4, 6): return i + 8
    if t == 7: n = struct.unpack('>i', b[i:i+4])[0]; return i + 4 + n
    if t == 8: n = struct.unpack('>H', b[i:i+2])[0]; return i + 2 + n
    if t == 9:
        et = b[i]; n = struct.unpack('>i', b[i+1:i+5])[0]; i += 5
        for _ in range(n): i = skip_nbt_payload(b, i, et)
        return i
    if t == 10:
        while True:
            et = b[i]; i += 1
            if et == 0: return i
            n = struct.unpack('>H', b[i:i+2])[0]; i += 2 + n
            i = skip_nbt_payload(b, i, et)
    if t == 11: n = struct.unpack('>i', b[i:i+4])[0]; return i + 4 + 4 * n
    if t == 12: n = struct.unpack('>i', b[i:i+4])[0]; return i + 4 + 8 * n
    raise ValueError(t)

def unpack(b, i, bits, count):
    per = 64 // bits; n = (count + per - 1) // per; vals = []
    mask = (1 << bits) - 1
    for k in range(n):
        v = struct.unpack('>Q', b[i+8*k:i+8*k+8])[0]
        for j in range(per):
            if len(vals) < count: vals.append((v >> (j * bits)) & mask)
    return vals, i + 8 * n

def container(b, i, count, direct_bits, max_indirect, min_bits=1):
    bits = b[i]; i += 1
    if bits == 0:
        v, i = rvi(b, i); return [v] * count, i
    if bits <= max_indirect:
        n, i = rvi(b, i); pal = []
        for _ in range(n): v, i = rvi(b, i); pal.append(v)
        idx, i = unpack(b, i, max(bits, min_bits), count)
        return [pal[x] for x in idx], i
    vals, i = unpack(b, i, bits, count)
    return vals, i

def bitset(b, i):
    n, i = rvi(b, i); v = int.from_bytes(b[i:i+n], 'little'); return v, i + n

def parse(data):
    x, z = struct.unpack('>ii', data[:8]); i = 8
    hm = {}
    n, i = rvi(data, i)
    for _ in range(n):
        t, i = rvi(data, i); ln, i = rvi(data, i)
        vals, i = unpack(data, i, 9, 256); hm[t] = vals
    size, i = rvi(data, i); end = i + size
    secs = []
    for _ in range(24):
        nonair, fluid = struct.unpack('>hh', data[i:i+4]); i += 4
        blocks, i = container(data, i, 4096, 16, 8, 4)
        biomes, i = container(data, i, 4096, 7, 8)
        secs.append((nonair, fluid, blocks, biomes))
    assert i == end, (i, end)
    nbe, i = rvi(data, i); bes = []
    for _ in range(nbe):
        xz = data[i]; y = struct.unpack('>h', data[i+1:i+3])[0]; i += 3
        t, i = rvi(data, i); tt = data[i]; i += 1
        i = skip_nbt_payload(data, i, tt) if tt else i
        bes.append((xz, y, t))
    sky_m, i = bitset(data, i); blk_m, i = bitset(data, i); esky, i = bitset(data, i); eblk, i = bitset(data, i)
    def arrays(mask, i):
        n, i = rvi(data, i); out = {}
        k = [b for b in range(26) if mask >> b & 1]
        for b in k:
            ln, i = rvi(data, i); out[b] = data[i:i+ln]; i += ln
        return out, i
    sky, i = arrays(sky_m, i); blk, i = arrays(blk_m, i)
    return (x, z), dict(hm=hm, secs=secs, bes=sorted(bes), sky=sky, blk=blk, esky=esky, eblk=eblk)

def nib(arr, k): return (arr[k >> 1] >> ((k & 1) * 4)) & 15

def load(d):
    out = {}
    for f in sorted(glob.glob(os.path.join(d, '*_play_2f.bin'))):
        pos, c = parse(open(f, 'rb').read()); out[pos] = c
    return out

def main():
    a, b = load(sys.argv[1]), load(sys.argv[2])
    common = sorted(set(a) & set(b))
    print(f'{len(a)} vs {len(b)} chunks, {len(common)} in common')
    blk_diff = bio_diff = hm_diff = be_diff = cnt_diff = 0
    sky_cells = sky_bad = bl_cells = bl_bad = 0
    for p in common:
        A, B = a[p], b[p]
        for s in range(24):
            if A['secs'][s][2] != B['secs'][s][2]: blk_diff += sum(1 for u, v in zip(A['secs'][s][2], B['secs'][s][2]) if u != v)
            if A['secs'][s][3] != B['secs'][s][3]: bio_diff += 1
            if A['secs'][s][:2] != B['secs'][s][:2]: cnt_diff += 1
        for t in A['hm']:
            if A['hm'][t] != B['hm'].get(t): hm_diff += 1
        if A['bes'] != B['bes']: be_diff += 1
        for kind, ck in (('sky', 0), ('blk', 1)):
            for li in range(26):
                ua = A[kind].get(li); ub = B[kind].get(li)
                if ua is None and ub is None: continue
                za = ua or bytes(2048) if kind == 'blk' else ua; zb = ub or bytes(2048) if kind == 'blk' else ub
                if za is None or zb is None: continue
                for k in range(4096):
                    va, vb = nib(za, k), nib(zb, k)
                    if kind == 'sky': sky_cells += 1; sky_bad += va != vb
                    else: bl_cells += 1; bl_bad += va != vb
    print(f'block state mismatches: {blk_diff} (of {len(common) * 24 * 4096})')
    print(f'biome section mismatches: {bio_diff}, section count mismatches: {cnt_diff}, heightmap mismatches: {hm_diff}, block-entity list mismatches: {be_diff}')
    print(f'sky light cells differing: {sky_bad}/{sky_cells}, block light cells differing: {bl_bad}/{bl_cells}')

if __name__ == '__main__':
    main()
