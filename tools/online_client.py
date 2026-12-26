# A scripted Java client that joins servers in online mode (26.4 login: the X25519 /
# HKDF-SHA256 key exchange, AES-CFB8 after apply_options) against tools/fake_services.py.
#
# Use: import javabot, online_client; javabot.setup(host, port, out, {});
#      c = online_client.Online(name, account uuid, out, allow)
# where allow(name, uuid, server id) tells the stand-in about the login (`Services.allow`,
# or `allow_at(port)` for one that runs as its own program).
import hashlib, hmac, struct, urllib.parse, urllib.request, uuid
import javabot
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric.x25519 import X25519PrivateKey, X25519PublicKey
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat
try:
    from cryptography.hazmat.decrepit.ciphers.modes import CFB8
except ImportError:
    from cryptography.hazmat.primitives.ciphers.modes import CFB8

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

def allow_at(port):
    def allow(name, player, server_id):
        q = urllib.parse.urlencode({'name': name, 'uuid': player.hex, 'serverId': server_id})
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        opener.open(f'http://127.0.0.1:{port}/allow?{q}').read()
    return allow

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
    def gettimeout(self): return self.sock.gettimeout()
    def close(self): self.sock.close()

class Online(javabot.Client):
    quiet = True
    bad_signature = False   # send a wrong signature in the key packet
    def __init__(self, name, account, out, allow):
        self.account, self.allow = account, allow
        super().__init__(name, out)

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
            cp = f'a={server_name};b={self.name};protocol={javabot.PROTO}'; ap = f'a={server_name};b={self.name}'
            s2c = hk(shared, hs, 'a_to_b;' + cp, 16); c2s = hk(shared, hs, 'b_to_a;' + cp, 16)
            ak = hk(shared, hs, 'authenticate;' + ap, 32); ik = hk(shared, hs, 'verify;' + ap, 32)
            t = struct.pack('>i', javabot.PROTO) + b'+' + struct.pack('>q', salt) + b'+' + bytes([1 if auth else 2]) + b'+' + server_name.encode() + b'+' + server_pub + b'+' + self.name.encode() + b'+' + client_pub
            dig = hmac.new(ik, t, hashlib.sha256).digest()
            server_id = b32(hmac.new(ak, server_pub + b'+' + client_pub, hashlib.sha256).digest()[:25])
            self.allow(self.name, self.account, server_id)
            ivs = jrand_bytes(jhash(dig), 32)
            self.keys = (s2c, ivs[:16], c2s, ivs[16:])
            if not self.quiet: print('key packet: server_name=%r auth=%s salt=%d serverId=%s' % (server_name, auth, salt, server_id))
            self.send(1, javabot.vi(len(client_pub)) + client_pub + (bytes(32) if self.bad_signature else dig))
        elif self.state == 'login' and pid == 6:  # apply_options
            if not self.quiet: print('apply_options flags=%d' % data[0])
            assert data[0] & 1
            self.send(5)  # options_applied, the last plain packet
            self.sock = EncSock(self.sock, *self.keys)
        elif self.state == 'login' and pid == 2:
            u = uuid.UUID(bytes=data[:16]); ln, j = javabot.rvi(data, 16)
            if not self.quiet: print('login_finished uuid=%s name=%s' % (u, data[j:j+ln].decode()))
            assert u == self.account
            super().on_packet(pid, data)
        else:
            super().on_packet(pid, data)
