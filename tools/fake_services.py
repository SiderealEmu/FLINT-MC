#!/usr/bin/env python3
# A local stand-in for Mojang's services, so that online mode and signed chat can be tested
# without any account: service discovery, the session check of a login ("hasJoined") and the
# public keys that player chat keys are signed with. It also issues players' chat keys the
# way Mojang's service does. Nothing here talks to the network beyond 127.0.0.1.
#
# As a program:  tools/fake_services.py <port> [key file]
#   vanilla: java -Dminecraft.api.discovery.host=http://127.0.0.1:<port>/discovery -jar server.jar
#   Flint:   [java] session_server = "http://127.0.0.1:<port>", services_server = the same
# A bot allows a login through /allow?name=..&uuid=..&serverId=.. (tools/online_client.py).
# A real game logs in through it by itself: start it with the access token <name>,<uuid> and
#   -Dminecraft.api.discovery.host=http://127.0.0.1:<port>/discovery  (26.4 and later)
#   -Dminecraft.api.{session,services,profiles,auth,account}.host=http://127.0.0.1:<port>  (before)
# The key file keeps the services key across runs, so bots can sign with it.
# Needs the Python `cryptography` package.
import base64, http.server, json, os, struct, sys, threading, time, urllib.parse, uuid
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import padding, rsa

def new_key(bits): return rsa.generate_private_key(public_exponent=65537, key_size=bits)

def spki(key): return key.public_key().public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)

def services_key(path):
    """The key of the stand-in's chat certificates: read from `path`, or made there."""
    if path and os.path.exists(path):
        return serialization.load_pem_private_key(open(path, 'rb').read(), None)
    key = new_key(4096)
    if path:
        pem = key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption())
        with open(path, 'wb') as f: f.write(pem)
    return key

def certify(services, player, expires_ms, public):
    """Mojang's signature over a player's chat key (`ProfilePublicKey.Data.signedPayload`)."""
    return services.sign(player.bytes + struct.pack('>q', expires_ms) + public, padding.PKCS1v15(), hashes.SHA1())

class Services:
    def __init__(self, port, key):
        self.port, self.key = port, key
        self.logins = {}   # server id -> (name, uuid)
        self.asked = []    # session checks, as (name, server id)
        self.keys_down = False
        outer = self
        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self): outer.get(self)
            def do_POST(self): outer.post(self, self.rfile.read(int(self.headers.get('Content-Length') or 0)))
            def log_message(self, *a): pass
        self.http = http.server.ThreadingHTTPServer(('127.0.0.1', port), Handler)
        threading.Thread(target=self.http.serve_forever, daemon=True).start()

    def reply(self, h, status, body):
        data = b'' if body is None else json.dumps(body).encode()
        h.send_response(status)
        h.send_header('Content-Type', 'application/json')
        h.send_header('Content-Length', str(len(data)))
        h.end_headers()
        h.wfile.write(data)

    def allow(self, name, player, server_id): self.logins[server_id] = (name, player)

    def discovery(self):
        base = f'http://127.0.0.1:{self.port}'
        ends = lambda **k: {'endpoints': {n: {'uri': base + p} for n, p in k.items()}}
        return {'environment': 'test', 'product': 'minecraft', 'discovery': {
            'product': 'minecraft',
            'authentication': ends(getPublicKeys='/publickeys'),
            'session': ends(join='/session/minecraft/join', verify='/session/minecraft/hasJoined', getProfileById='/session/minecraft/profile/{profileId}'),
            'player': ends(getCertificates='/player/certificates', getAttributes='/player/attributes'), 'telemetry': ends(), 'signaling': ends(),
            'profiles': ends(getManyByName='/profiles/minecraft', getByName='/users/profiles/minecraft/{name}', getTexture='/texture/{textureId}')}}

    def post(self, h, body):
        path = urllib.parse.urlparse(h.path).path
        if __name__ == '__main__': print('POST', path, flush=True)
        if path == '/session/minecraft/join':
            j = json.loads(body)
            name, player = j['accessToken'].split(',')
            self.allow(name, uuid.UUID(player), j['serverId'])
            return self.reply(h, 204, None)
        if path == '/player/certificates':
            player = uuid.UUID(h.headers['Authorization'].split(',')[1])
            key, end = new_key(2048), int(time.time() + 86400) * 1000
            pem = lambda kind, der: f'-----BEGIN RSA {kind} KEY-----\n' + base64.encodebytes(der).decode() + f'-----END RSA {kind} KEY-----\n'
            private = key.private_bytes(serialization.Encoding.DER, serialization.PrivateFormat.PKCS8, serialization.NoEncryption())
            day = lambda ms: time.strftime('%Y-%m-%dT%H:%M:%S.000000Z', time.gmtime(ms / 1000))
            proof = base64.b64encode(certify(self.key, player, end, spki(key))).decode()
            return self.reply(h, 200, {'keyPair': {'privateKey': pem('PRIVATE', private), 'publicKey': pem('PUBLIC', spki(key))},
                'publicKeySignature': proof, 'publicKeySignatureV2': proof, 'expiresAt': day(end), 'refreshedAfter': day(end - 3600000)})
        self.reply(h, 200, [])

    def get(self, h):
        url = urllib.parse.urlparse(h.path)
        q = {k: v[0] for k, v in urllib.parse.parse_qs(url.query).items()}
        if url.path == '/discovery': return self.reply(h, 200, self.discovery())
        if url.path == '/publickeys':
            if self.keys_down: return self.reply(h, 503, {})
            key = [{'publicKey': base64.b64encode(spki(self.key)).decode()}]
            return self.reply(h, 200, {'profilePropertyKeys': key, 'playerCertificateKeys': key})
        if url.path == '/player/attributes':
            on, off = {'enabled': True}, {'enabled': False}
            return self.reply(h, 200, {'privileges': {'onlineChat': on, 'multiplayerServer': on, 'multiplayerRealms': off, 'telemetry': off, 'optionalTelemetry': off},
                'profanityFilterPreferences': {'profanityFilterOn': False}, 'banStatus': {'bannedScopes': {}}})
        if url.path == '/allow':
            self.allow(q['name'], uuid.UUID(q['uuid']), q['serverId'])
            return self.reply(h, 200, {})
        if url.path == '/session/minecraft/hasJoined':
            name, sid = q.get('username', ''), q.get('serverId', '')
            self.asked.append((name, sid))
            known = self.logins.get(sid)
            if not known or known[0] != name: return self.reply(h, 204, None)
            value = base64.b64encode(b'{}')
            sig = self.key.sign(value, padding.PKCS1v15(), hashes.SHA1())
            return self.reply(h, 200, {'id': known[1].hex, 'name': name, 'properties': [
                {'name': 'textures', 'value': value.decode(), 'signature': base64.b64encode(sig).decode()}]})
        self.reply(h, 404, {})

if __name__ == '__main__':
    s = Services(int(sys.argv[1]), services_key(sys.argv[2] if len(sys.argv) > 2 else None))
    print(f'services stand-in on 127.0.0.1:{s.port}', flush=True)
    threading.Event().wait()
