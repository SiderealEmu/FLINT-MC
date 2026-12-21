# Joins a Java server and prints its configuration phase: server links, the code of conduct
# and the resource pack push, then how the server reacts to the client's answers. Run it
# against vanilla and Flint with the same settings (resource-pack*, bug-report-link,
# enable-code-of-conduct plus a codeofconduct/ folder) and compare the output.
# usage: config_bot.py port name lang pack_actions accept_code_of_conduct
#   pack_actions: comma list of resource pack answers (0 loaded, 1 declined, 2 failed
#   download, 3 accepted, 4 downloaded, ...) or "none"; accept_code_of_conduct: 1 or 0
import sys, os, socket, struct, zlib, time, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from javabot import vi, rvi, st, PROTO
port, name, lang, act, coc = int(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5] == '1'
s = socket.create_connection(('127.0.0.1', port)); s.settimeout(0.05)
comp = -1; buf = b''
def send(pid, data=b''):
    body = vi(pid) + data
    if comp >= 0:
        body = (vi(len(body)) + zlib.compress(body)) if len(body) >= comp else vi(0) + body
    s.sendall(vi(len(body)) + body)
def rstr(d, j):
    n, j = rvi(d, j); return d[j:j+n].decode(), j + n
send(0, vi(PROTO) + st('127.0.0.1') + struct.pack('>H', port) + vi(2))
send(0, st(name) + uuid.uuid3(uuid.NAMESPACE_DNS, name).bytes)
state = 'login'; t0 = time.time(); log = []
def out(*a):
    print(f'{time.time()-t0:6.2f}', *a, flush=True)
end = time.time() + 40
while time.time() < end:
    try:
        d = s.recv(1 << 16)
        if not d: out('CLOSED'); break
        buf += d
    except socket.timeout: pass
    except ConnectionResetError: out('RESET'); break
    while True:
        try: ln, i = rvi(buf, 0)
        except IndexError: break
        if len(buf) - i < ln: break
        f = buf[i:i+ln]; buf = buf[i+ln:]
        if comp >= 0:
            dl, j = rvi(f, 0); f = f[j:]
            if dl:
                try: f = zlib.decompress(f)
                except Exception: print("BAD", state, dl, ln, f[:12].hex()); raise
        pid, j = rvi(f, 0); data = f[j:]
        if state == 'login':
            if pid == 3: pending, _ = rvi(data, 0)
            elif pid == 2:
                send(3); state = 'config'
                if data[-1] & 2: comp = pending
                # client information (locale), then brand, like the vanilla client
                send(0, st(lang) + bytes([8]) + vi(0) + b'\x01' + b'\x7f' + vi(1) + b'\x00' + b'\x01' + vi(0))
            elif pid == 0: out('LOGIN DISCONNECT', data); end = 0
            continue
        if state == 'config':
            if pid == 15: out('select_known_packs'); send(7, data)
            elif pid == 4: out('keep_alive'); send(4, data)
            elif pid == 3: out('finish_configuration'); send(3); state = 'play'
            elif pid == 2: out('DISCONNECT', data[:300]); end = 0
            elif pid == 17:
                n, j = rvi(data, 0); links = []
                for _ in range(n):
                    known = data[j]; j += 1
                    if known: k, j = rvi(data, j)
                    else: k = data[j:j+40]; j = len(data)
                    url, j = rstr(data, j); links.append((known, k, url))
                out('server_links', links)
            elif pid == 20:
                txt, j = rstr(data, 0); out('code_of_conduct', repr(txt))
                if coc: send(9); out('-> accepted code of conduct')
            elif pid == 9:
                u = uuid.UUID(bytes=data[:16]); url, j = rstr(data, 16); h, j = rstr(data, j)
                req = data[j]; j += 1; has = data[j]; j += 1
                out('resource_pack_push', u, url, h, 'required' if req else 'optional', 'prompt' if has else 'no prompt', data[j:].hex()[:80])
                if act != 'none':
                    for a in act.split(','):
                        send(6, data[:16] + vi(int(a))); out('-> pack action', a)
            elif pid in (12, 13, 1, 7, 14): pass  # features, registries, brand, tags, ...
            else: out('config packet', pid, len(data))
        else:
            if pid == 0x2b or pid == 51: out('PLAY login'); end = time.time() + 0.5
            elif pid == 0x1d or pid == 32: pass
