# Minimal Java 26.4.1 protocol client: logs in offline, records every packet to a directory.
import socket, struct, zlib, sys, uuid, os, time
HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
PROTO = int(sys.argv[4]) if len(sys.argv) > 4 else 779
DUR = float(sys.argv[5]) if len(sys.argv) > 5 else 6
def vi(n):
    n &= 0xffffffff; o = b''
    while True:
        b = n & 0x7f; n >>= 7
        if n: o += bytes([b | 0x80])
        else: return o + bytes([b])
def rvi(b, i):
    r = 0; s = 0
    while True:
        c = b[i]; i += 1; r |= (c & 0x7f) << s; s += 7
        if not c & 0x80: break
    if r & 0x80000000: r -= 1 << 32
    return r, i
def st(s): s = s.encode(); return vi(len(s)) + s
sock = socket.create_connection((HOST, PORT)); sock.settimeout(DUR)
buf = b''; comp = -1
def send(pid, data=b''):
    body = vi(pid) + data
    if comp >= 0:
        if len(body) >= comp: c = zlib.compress(body); body = vi(len(body)) + c
        else: body = vi(0) + body
    sock.sendall(vi(len(body)) + body)
def recv():
    global buf
    while True:
        try:
            ln, i = rvi(buf, 0)
            if len(buf) - i >= ln:
                f = buf[i:i+ln]; buf = buf[i+ln:]
                if comp >= 0:
                    dl, j = rvi(f, 0); f = f[j:]
                    if dl: f = zlib.decompress(f)
                pid, j = rvi(f, 0); return pid, f[j:]
        except IndexError: pass
        d = sock.recv(65536)
        if not d: raise EOFError
        buf += d
os.makedirs(OUT, exist_ok=True)
seq = 0
def save(state, pid, data):
    global seq; seq += 1
    open(f'{OUT}/{seq:04d}_{state}_{pid:02x}.bin', 'wb').write(data)
name = 'CapBot'; uid = uuid.uuid3(uuid.NAMESPACE_DNS, name).bytes
send(0, vi(PROTO) + st(HOST) + struct.pack('>H', PORT) + vi(2))
send(0, st(name) + uid)
state = 'login'
t0 = time.time()
try:
    while time.time() - t0 < DUR:
        pid, data = recv(); save(state, pid, data)
        if state == 'login':
            if pid == 3: comp_pending, _ = rvi(data, 0)
            elif pid == 2:
                send(3)  # login_acknowledged (uncompressed)
                if data[-1] & 2: comp = comp_pending
                state = 'config'
            elif pid == 0: print('DISCONNECT', data); break
        elif state == 'config':
            if pid == 15: send(7, data)  # echo known packs
            elif pid == 4: send(4, data)
            elif pid == 5: send(5, data)
            elif pid == 3: send(3); state = 'play'
            elif pid == 2: print('CFG DISCONNECT', data); break
        else:
            if pid == 46: send(28, data)
            elif pid == 74:
                tid, j = rvi(data, 0); x,y,z = struct.unpack('>ddd', data[j:j+24]); yaw,pitch = struct.unpack('>ff', data[j+48:j+56])
                send(0, vi(tid) + struct.pack('>dddff', x,y,z,yaw,pitch)); send(44)
            elif pid == 63: send(45, data)
            elif pid == 12: send(11, struct.pack('>f', 9.0))
except (socket.timeout, EOFError) as e: print('end', type(e).__name__)
print('packets', seq)
