# Reads a world's folder as it lies on the disk and tells of everything that is not whole.
import gzip, json, os, struct, sqlite3, sys, zlib

class R:
    def __init__(s, b): s.b, s.i = b, 0
    def u(s, f):
        n = struct.calcsize(f); v = struct.unpack_from(f, s.b, s.i)[0]; s.i += n; return v
    def raw(s, n):
        if s.i + n > len(s.b): raise ValueError('ends early')
        v = s.b[s.i:s.i + n]; s.i += n; return v
    def st(s): return s.raw(s.u('>H')).decode('utf-8', 'surrogatepass')
    def tag(s, t):
        if t == 1: return s.u('>b')
        if t == 2: return s.u('>h')
        if t == 3: return s.u('>i')
        if t == 4: return s.u('>q')
        if t == 5: return s.u('>f')
        if t == 6: return s.u('>d')
        if t == 7: return s.raw(s.u('>i'))
        if t == 8: return s.raw(s.u('>H'))
        if t == 9:
            t = s.u('>b'); n = s.u('>i'); return [s.tag(t) for _ in range(n)]
        if t == 10:
            o = {}
            while True:
                t = s.u('>b')
                if t == 0: return o
                k = s.st(); o[k] = s.tag(t)
        if t == 11: n = s.u('>i'); return s.raw(4 * n)
        if t == 12: n = s.u('>i'); return s.raw(8 * n)
        raise ValueError(f'tag {t}')

def nbt(b):
    r = R(b)
    if r.u('>b') != 10: raise ValueError('no compound')
    r.st(); v = r.tag(10)
    if r.i != len(b): raise ValueError('something behind the end')
    return v

def region(path, bad, parse=True):
    """{(x, z): nbt} of a region file."""
    out = {}
    b = open(path, 'rb').read()
    name = os.path.relpath(path)
    if not b: return out
    if len(b) < 8192: bad.append(f'{name}: header of {len(b)} bytes'); return out
    _, rx, rz, _ = os.path.basename(path).split('.')
    owner = {}
    for i in range(1024):
        v = struct.unpack_from('>I', b, i * 4)[0]
        if not v: continue
        off, n = v >> 8, v & 255
        x, z = int(rx) * 32 + i % 32, int(rz) * 32 + i // 32
        for s in range(off, off + n):
            if s in owner: bad.append(f'{name}: chunk {x} {z} shares sector {s} with {owner[s]}')
            owner[s] = (x, z)
        try:
            if off < 2: raise ValueError('in the header')
            ln, kind = struct.unpack_from('>IB', b, off * 4096)
            if kind & 128: d = open(os.path.join(os.path.dirname(path), f'c.{x}.{z}.mcc'), 'rb').read()
            else:
                d = b[off * 4096 + 5:off * 4096 + 4 + ln]
                if len(d) != ln - 1 or ln + 4 > n * 4096: raise ValueError(f'length {ln} in {n} sectors')
            z_ = zlib.decompressobj(); u = z_.decompress(d)
            if not z_.eof: raise ValueError('zlib stream has no end')
            out[x, z] = c = nbt(u) if parse else None
            if parse:
                at = (c['xPos'], c['zPos']) if 'xPos' in c else struct.unpack('>ii', c['Position']) if 'Position' in c else (x, z)
                if at != (x, z): raise ValueError(f'is chunk {at}')
        except Exception as e:
            bad.append(f'{name}: chunk {x} {z}: {type(e).__name__} {e}')
    return out

def check(world, plugins=None):
    """(what is wrong, the places of the chunks by folder, players by uuid)"""
    bad, chunks, players = [], {}, {}
    for d, ds, fs in os.walk(world):
        rel = os.path.relpath(d, world)
        # What a restore had not put together yet is thrown away at the next start.
        if rel == '.flint-restore' and not {'ready', 'moving'} & set(fs): ds.clear(); continue
        for f in fs:
            p = os.path.join(d, f)
            if f.endswith(('.dat_tmp', '.dat_new', '.json.tmp', '.tmp')): continue
            # Not on the disk yet when the power failed: the one before it is still there, and is used.
            if f + '.before' in fs and not open(p, 'rb').read(1).strip(b'\0'): p += '.before'
            try:
                if f.endswith('.mca'): chunks.setdefault(rel, {}).update(dict.fromkeys(region(p, bad)))
                elif f.endswith('.dat'):
                    c = nbt(gzip.decompress(open(p, 'rb').read()))
                    if rel == 'players/data': players[f[:-4]] = c
                elif f.endswith('.json'): json.load(open(p))
            except Exception as e: bad.append(f'{os.path.relpath(p)}: {type(e).__name__} {e}')
    for d, _, fs in os.walk(plugins) if plugins else ():
        for f in fs:
            p = os.path.join(d, f)
            try:
                if f == 'storage.json': json.load(open(p))
            except Exception as e: bad.append(f'{p}: {type(e).__name__} {e}')
    return bad, chunks, players

if __name__ == '__main__':
    bad, chunks, players = check(sys.argv[1])
    print('\n'.join(bad) or 'whole'); print({k: len(v) for k, v in chunks.items()}, list(players))
