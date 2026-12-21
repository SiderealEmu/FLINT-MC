#!/usr/bin/env python3
# Java online mode check (26.4 login): a stand-in for Mojang's session server plus a scripted
# client that does the X25519 / HKDF-SHA256 key exchange, switches on AES-CFB8 after
# apply_options and then joins like javabot.
# Start Flint with online_mode = true and [java] session_server = "http://127.0.0.1:<session
# port>", then: tools/online_bot.py <session port> <flint port> <name> [good|badsig|wrongid]
#   good     joins and reaches play with the account's UUID
#   badsig   sends a wrong signature: Flint must close before asking the session server
#   wrongid  the session server refuses the id: Flint must say "Failed to verify username!"
# Needs the Python `cryptography` package.
import sys, os, json, struct, threading, uuid, hmac, hashlib, http.server, urllib.parse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from cryptography.hazmat.primitives.asymmetric.x25519 import X25519PrivateKey, X25519PublicKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms
try:
    from cryptography.hazmat.decrepit.ciphers.modes import CFB8
except ImportError:
    from cryptography.hazmat.primitives.ciphers.modes import CFB8

SESSION_PORT, MC_PORT, NAME = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
MODE = sys.argv[4] if len(sys.argv) > 4 else 'good'
ACCOUNT = uuid.UUID('069a79f4-44e9-4726-a5be-fca90e38aaf5')
expected = {}
hits = []

class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        q = urllib.parse.parse_qs(urllib.parse.urlparse(self.path).query)
        hits.append(q)
        ok = q.get('serverId', [''])[0] == expected.get('sid') and q.get('username', [''])[0] == NAME
        if ok:
            body = json.dumps({'id': ACCOUNT.hex, 'name': NAME, 'properties': [{'name': 'textures', 'value': 'e30=', 'signature': 'c2ln'}]}).encode()
            self.send_response(200); self.send_header('Content-Length', str(len(body))); self.end_headers(); self.wfile.write(body)
        else:
            self.send_response(204); self.end_headers()
    def log_message(self, *a): pass
srv = http.server.HTTPServer(('127.0.0.1', SESSION_PORT), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()

SALT = b''.join(struct.pack('>q', v) for v in (3195254534265565831, 8302438179253405948, 6794457759077931664))
def hk(ikm, salt, info, n): return HKDF(hashes.SHA256(), n, salt, info.encode()).derive(ikm)
def b32(d):
    A = '0123456789ABCDEFGHIJKLMNOPQRSTUV'; o = ''
    for i in range(0, len(d) - len(d) % 5, 5):
        g = int.from_bytes(d[i:i+5], 'big'); o += ''.join(A[(g >> s) & 31] for s in range(35, -1, -5))
    return o
def jhash(b):
    h = 1
    for v in b: h = (31 * h + (v - 256 if v > 127 else v)) & 0xffffffff
    return h - (1 << 32) if h & 0x80000000 else h
def jrand_bytes(seed, n):
    s = (seed & 0xffffffffffffffff ^ 0x5DEECE66D) & ((1 << 48) - 1); o = b''
    while len(o) < n:
        s = (s * 0x5DEECE66D + 0xB) & ((1 << 48) - 1); r = s >> 16
        for _ in range(min(4, n - len(o))): o += bytes([r & 0xff]); r >>= 8
    return o

class EncSock:
    def __init__(self, sock, s2c_key, s2c_iv, c2s_key, c2s_iv):
        self.sock = sock
        self.enc = Cipher(algorithms.AES(c2s_key), CFB8(c2s_iv)).encryptor()
        self.dec = Cipher(algorithms.AES(s2c_key), CFB8(s2c_iv)).decryptor()
    def sendall(self, d): self.sock.sendall(self.enc.update(d))
    def recv(self, n):
        d = self.sock.recv(n)
        return self.dec.update(d) if d else d
    def settimeout(self, t): self.sock.settimeout(t)
    def close(self): self.sock.close()

class Online(javabot.Client):
    def on_packet(self, pid, data):
        if self.state == 'login' and pid == 1:   # clientbound key
            salt = struct.unpack('>q', data[:8])[0]; i = 8
            ln, i = javabot.rvi(data, i); server_name = data[i:i+ln].decode(); i += ln
            ln, i = javabot.rvi(data, i); server_pub = data[i:i+ln]; i += ln
            auth = data[i] == 1
            assert len(server_pub) == 44 and server_pub[:12].hex() == '302a300506032b656e032100', server_pub.hex()
            priv = X25519PrivateKey.generate()
            client_pub = priv.public_key().public_bytes(Encoding.DER, PublicFormat.SubjectPublicKeyInfo)
            shared = priv.exchange(X25519PublicKey.from_public_bytes(server_pub[12:]))
            hs = struct.pack('>q', salt) + SALT
            cp = f'a={server_name};b={NAME};protocol={javabot.PROTO}'; ap = f'a={server_name};b={NAME}'
            s2c = hk(shared, hs, 'a_to_b;' + cp, 16); c2s = hk(shared, hs, 'b_to_a;' + cp, 16)
            ak = hk(shared, hs, 'authenticate;' + ap, 32); ik = hk(shared, hs, 'verify;' + ap, 32)
            t = struct.pack('>i', javabot.PROTO) + b'+' + struct.pack('>q', salt) + b'+' + bytes([1 if auth else 2]) + b'+' + server_name.encode() + b'+' + server_pub + b'+' + NAME.encode() + b'+' + client_pub
            dig = hmac.new(ik, t, hashlib.sha256).digest()
            expected['sid'] = b32(hmac.new(ak, server_pub + b'+' + client_pub, hashlib.sha256).digest()[:25])
            if MODE == 'wrongid': expected['sid'] = 'nope'
            ivs = jrand_bytes(jhash(dig), 32)
            self.keys = (s2c, ivs[:16], c2s, ivs[16:])
            print('key packet: server_name=%r auth=%s salt=%d serverId=%s' % (server_name, auth, salt, expected['sid']))
            sig = dig if MODE != 'badsig' else bytes(32)
            self.send(1, javabot.vi(len(client_pub)) + client_pub + sig)
        elif self.state == 'login' and pid == 6:  # apply_options
            print('apply_options flags=%d' % data[0])
            assert data[0] & 1
            self.send(5)  # options_applied, the last plain packet
            self.sock = EncSock(self.sock, *self.keys)
        elif self.state == 'login' and pid == 2:
            u = uuid.UUID(bytes=data[:16]); ln, j = javabot.rvi(data, 16)
            print('login_finished uuid=%s name=%s' % (u, data[j:j+ln].decode()))
            assert u == ACCOUNT
            super().on_packet(pid, data)
        else:
            super().on_packet(pid, data)

OUT = os.environ.get('OUT', '/tmp/cap')
javabot.setup('127.0.0.1', MC_PORT, OUT, {})
joined = False
try:
    c = Online(NAME, os.path.join(OUT, NAME))
    for _ in range(100):
        c.pump(0.05)
        if c.pos and c.id: break
    joined = bool(c.pos and c.id)
    print('joined=%s state=%s entity=%s pos=%s' % (joined, c.state, c.id, c.pos))
except (EOFError, ConnectionError, OSError) as e:
    print('disconnected: %r' % e)
want = {'good': (True, 1), 'badsig': (False, 0), 'wrongid': (False, 1)}[MODE]
ok = (joined, len(hits)) == want
print('%s %s: joined=%s, session server asked %d time(s)' % ('PASS' if ok else 'FAIL', MODE, joined, len(hits)))
sys.exit(0 if ok else 1)
