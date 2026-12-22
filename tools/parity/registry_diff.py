#!/usr/bin/env python3
"""What two Java servers tell a joining client of their registries and tags: vanilla and
Flint with the same data packs. Prints every difference.
usage: registry_diff.py <port A> <port B>"""
import os, socket, struct, sys, time, uuid, zlib
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
from javabot import vi, rvi, st, PROTO


def nbt(d, i, t):
    """One network NBT payload as (value, next offset); numbers are all floats."""
    n = {1: ('>b', 1), 2: ('>h', 2), 3: ('>i', 4), 4: ('>q', 8), 5: ('>f', 4), 6: ('>d', 8)}.get(t)
    if n:
        v = struct.unpack_from(n[0], d, i)[0]
        return (float('%.6g' % v) if t in (5, 6) else float(v)), i + n[1]
    if t == 8:
        n = struct.unpack_from('>H', d, i)[0]
        return d[i + 2:i + 2 + n].decode('utf8', 'replace'), i + 2 + n
    if t in (7, 11, 12):
        n = struct.unpack_from('>i', d, i)[0]; i += 4; w = {7: 1, 11: 4, 12: 8}[t]
        return [d[i + k * w:i + k * w + w].hex() for k in range(n)], i + n * w
    if t == 9:
        et, n = struct.unpack_from('>bi', d, i); i += 5; out = []
        for _ in range(n):
            v, i = nbt(d, i, et)
            out.append(v[''] if isinstance(v, dict) and list(v) == [''] else v)
        return out, i
    if t == 10:
        out = {}
        while d[i]:
            et = d[i]; n = struct.unpack_from('>H', d, i + 1)[0]
            k = d[i + 3:i + 3 + n].decode(); v, i = nbt(d, i + 3 + n, et); out[k] = v
        return out, i + 1
    raise Exception('tag type %d' % t)


def rstr(d, j):
    n, j = rvi(d, j)
    return d[j:j + n].decode(), j + n


def join(port):
    """The configuration phase's registries {name: [(id, data or None)]} and tags."""
    s = socket.create_connection(('127.0.0.1', port)); s.settimeout(20)
    comp, buf, state = -1, b'', 'login'
    regs, tags = {}, {}

    def send(pid, data=b''):
        body = vi(pid) + data
        if comp >= 0:
            body = (vi(len(body)) + zlib.compress(body)) if len(body) >= comp else vi(0) + body
        s.sendall(vi(len(body)) + body)
    send(0, vi(PROTO) + st('127.0.0.1') + struct.pack('>H', port) + vi(2))
    send(0, st('RegDiff') + uuid.uuid3(uuid.NAMESPACE_DNS, 'RegDiff').bytes)
    while True:
        try:
            ln, i = rvi(buf, 0)
            if len(buf) - i < ln: raise IndexError
        except IndexError:
            d = s.recv(1 << 16)
            if not d: raise SystemExit('port %d closed the connection' % port)
            buf += d
            continue
        f, buf = buf[i:i + ln], buf[i + ln:]
        if comp >= 0:
            dl, j = rvi(f, 0); f = f[j:]
            if dl: f = zlib.decompress(f)
        pid, j = rvi(f, 0); d = f[j:]
        if state == 'login':
            if pid == 3: pending, _ = rvi(d, 0)
            elif pid == 2:
                send(3); state = 'config'
                if d[-1] & 2: comp = pending
                send(0, st('en_us') + bytes([8]) + vi(0) + b'\x01' + b'\x7f' + vi(1) + b'\x00' + b'\x01' + vi(0))
            elif pid == 0: raise SystemExit('refused: %r' % d)
        elif pid == 15: send(7, d)
        elif pid == 4: send(4, d)
        elif pid == 7:
            name, i = rstr(d, 0); n, i = rvi(d, i); out = []
            for _ in range(n):
                k, i = rstr(d, i); has = d[i]; i += 1; v = None
                if has: v, i = nbt(d, i + 1, d[i])
                out.append((k, v))
            regs[name] = out
        elif pid == 14:
            n, i = rvi(d, 0)
            for _ in range(n):
                name, i = rstr(d, i); m, i = rvi(d, i)
                for _ in range(m):
                    t, i = rstr(d, i); c, i = rvi(d, i); ids = []
                    for _ in range(c):
                        v, i = rvi(d, i); ids.append(v)
                    tags[(name, t)] = ids
        elif pid == 3:
            s.close()
            return regs, tags
        elif pid == 2: raise SystemExit('kicked: %r' % d)


def differences(a, b, at=''):
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a: yield '%s.%s only in B: %r' % (at, k, b[k])
            elif k not in b: yield '%s.%s only in A: %r' % (at, k, a[k])
            else: yield from differences(a[k], b[k], '%s.%s' % (at, k))
    elif isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
        for i, (x, y) in enumerate(zip(a, b)): yield from differences(x, y, '%s[%d]' % (at, i))
    elif a != b: yield '%s: %r | %r' % (at, a, b)


def main():
    (ra, ta), (rb, tb) = join(int(sys.argv[1])), join(int(sys.argv[2]))
    bad = 0
    for name in sorted(set(ra) | set(rb)):
        a, b = ra.get(name), rb.get(name)
        if a is None or b is None:
            print(name, 'only in', 'B' if a is None else 'A'); bad += 1; continue
        if [k for k, _ in a] != [k for k, _ in b]:
            print(name, 'ids differ:', [k for k, _ in a], [k for k, _ in b]); bad += 1; continue
        for (k, x), (_, y) in zip(a, b):
            for d in differences(x, y, '%s %s' % (name, k)): print(d[:400]); bad += 1
    own = sum(v is not None for l in ra.values() for _, v in l)
    for k in sorted(set(ta) | set(tb)):
        if sorted(ta.get(k, ['none'])) != sorted(tb.get(k, ['none'])):
            print('tag', k, ta.get(k), tb.get(k)); bad += 1
    print('%d registries, %d entries spelled out, %d tags; %d differences' % (len(ra), own, len(ta), bad))


if __name__ == '__main__':
    main()
