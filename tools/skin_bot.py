#!/usr/bin/env python3
# Skins across editions, end to end: Java bots and Bedrock bots on one Flint, with stand-ins
# for every outside service (Mojang's name lookup, session server and texture server, and
# MineSkin), so nothing leaves the machine.
#
#   Java skin for Bedrock viewers: slim 64x64 with a cape, an old 64x32 one, a player without
#     a skin; ready at the Bedrock player's join, and arriving late (player list sent again).
#   Bedrock skin for Java viewers: a classic skin is uploaded once to "MineSkin" and comes
#     back signed (tab entry and body sent again), a skin change while playing, a skin with
#     its own model on a 128x128 image flattened to the Java layout, nothing uploaded while
#     no Java player is online, nothing uploaded twice.
#   Phase 2, after a restart with the same cache folder: no download and no upload at all.
#
# Setup (offline mode, flat world):
#   python3 tools/skin_bot.py config <mock port> >> <server folder>/flint.toml
#   (cd tools/nethernet_bot && go build -o nethernet_bot .)
#   python3 tools/skin_bot.py <host> <java port> <bedrock port> <mock port> <outdir> <nethernet_bot> [1|2]
import sys, os, json, struct, zlib, base64, hashlib, threading, subprocess, time, uuid, http.server, urllib.parse
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, rvi

CONFIG = '''
[skins]
offline_lookup = true
mineskin_key = "test-key"
texture_hosts = ["127.0.0.1:{port}"]
mineskin_url = "http://127.0.0.1:{port}/mineskin"
profile_api = "http://127.0.0.1:{port}/mojang"
cache = "skin-cache"
'''
# Also needed in the file's top part: online_mode = false, and under [java]
#   session_server = "http://127.0.0.1:<mock port>"

# ---------- images ----------

def png_encode(w, h, rgba):
    def chunk(t, d): return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
    raw = b''.join(b'\0' + bytes(rgba[y * w * 4:(y + 1) * w * 4]) for y in range(h))
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b'')

def png_decode(data):
    assert data[:8] == b'\x89PNG\r\n\x1a\n'
    i, idat, w, h = 8, b'', 0, 0
    while i < len(data):
        n, t = struct.unpack('>I4s', data[i:i + 8]); d = data[i + 8:i + 8 + n]; i += 12 + n
        if t == b'IHDR':
            w, h, depth, colour = struct.unpack('>IIBB', d[:10]); assert (depth, colour) == (8, 6), 'RGBA PNG expected'
        elif t == b'IDAT': idat += d
    raw, out, prev, bpp, stride = zlib.decompress(idat), bytearray(), bytearray(w * 4), 4, w * 4
    for y in range(h):
        f = raw[y * (stride + 1)]; row = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for x in range(stride):
            a = row[x - bpp] if x >= bpp else 0; b = prev[x]; c = prev[x - bpp] if x >= bpp else 0
            if f == 1: row[x] = (row[x] + a) & 255
            elif f == 2: row[x] = (row[x] + b) & 255
            elif f == 3: row[x] = (row[x] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c; pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                row[x] = (row[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        out += row; prev = row
    return w, h, bytes(out)

def picture(w, h, salt, alpha=255):
    """A picture whose every pixel differs from its neighbours."""
    out = bytearray()
    for y in range(h):
        for x in range(w):
            out += bytes(((x * 3 + salt) & 255, (y * 5 + salt * 7) & 255, (x ^ y ^ salt) & 255, alpha))
    return out

def java_skin(w, h, rgba):
    """What the vanilla Java client makes of a skin file: 64x64, old skins get left limbs,
    the base layer is opaque (written independently of Flint's version)."""
    assert w == 64 and h in (32, 64)
    img = bytearray(rgba) + (bytearray(64 * 32 * 4) if h == 32 else b'')
    def get(x, y): return bytes(img[(y * 64 + x) * 4:(y * 64 + x) * 4 + 4])
    def put(x, y, p): img[(y * 64 + x) * 4:(y * 64 + x) * 4 + 4] = p
    if h == 32:
        for sx, sy, dx, dy, cw, ch in [(4, 16, 16, 32, 4, 4), (8, 16, 16, 32, 4, 4), (0, 20, 24, 32, 4, 12), (4, 20, 16, 32, 4, 12), (8, 20, 8, 32, 4, 12), (12, 20, 16, 32, 4, 12),
                                       (44, 16, -8, 32, 4, 4), (48, 16, -8, 32, 4, 4), (40, 20, 0, 32, 4, 12), (44, 20, -8, 32, 4, 12), (48, 20, -16, 32, 4, 12), (52, 20, -8, 32, 4, 12)]:
            for j in range(ch):
                for i in range(cw):
                    put(sx + dx + cw - 1 - i, sy + dy + j, get(sx + i, sy + j))
    def opaque(x0, y0, x1, y1):
        for y in range(y0, y1):
            for x in range(x0, x1): img[(y * 64 + x) * 4 + 3] = 255
    opaque(0, 0, 32, 16)
    if h == 32 and all(get(x, y)[3] >= 128 for y in range(32) for x in range(32, 64)):
        for y in range(32):
            for x in range(32, 64): put(x, y, b'\0\0\0\0')
    opaque(0, 16, 64, 32); opaque(16, 48, 48, 64)
    return bytes(img)

def pixel_sum(w, h, rgba): return f'{w}x{h}:{hashlib.sha256(bytes(rgba)).hexdigest()}'

# The skins of the test. Java: Alex (slim, with a cape), Steve (old 64x32 format).
ALEX, ALEX_CAPE, STEVE = picture(64, 64, 11), picture(64, 32, 23), picture(64, 32, 37, alpha=200)
# Bedrock: a classic skin, the one it changes to, and a 128x128 one with its own model.
CLASSIC, CHANGED, PERSONA = picture(64, 64, 51), picture(64, 64, 63), picture(128, 128, 77)
PERSONA_GEOMETRY = {'format_version': '1.14.0', 'minecraft:geometry': [{
    'description': {'identifier': 'geometry.flint.test', 'texture_width': 128, 'texture_height': 128},
    'bones': [
        {'name': 'head', 'cubes': [{'origin': [-4, 24, -4], 'size': [8, 8, 8], 'uv': [64, 64]}]},
        {'name': 'body', 'cubes': [{'origin': [-4, 12, -2], 'size': [8, 12, 4], 'uv': [0, 96]}]},
        {'name': 'rightArm', 'cubes': [{'origin': [-7, 12, -2], 'size': [3, 12, 4], 'uv': [32, 100]}]},
        {'name': 'wings', 'cubes': [{'origin': [0, 0, 0], 'size': [20, 20, 1], 'uv': [80, 0]}]},
    ]}]}
ACCOUNTS = {  # name -> (account id, skin key, slim, cape key)
    'SkinAlex': ('11111111111141118111111111111111', 'alex', True, 'alexcape'),
    'SkinSteve': ('22222222222242228222222222222222', 'steve', False, None),
}
TEXTURES = {'alex': png_encode(64, 64, ALEX), 'alexcape': png_encode(64, 32, ALEX_CAPE), 'steve': png_encode(64, 32, STEVE)}

# ---------- the stand-in services ----------

class Mock:
    def __init__(self, port):
        self.port, self.lock = port, threading.Lock()
        self.texture_hits, self.name_hits, self.uploads, self.jobs, self.bad = {}, [], [], {}, []
        mock = self
        class H(http.server.BaseHTTPRequestHandler):
            protocol_version = 'HTTP/1.1'
            def log_message(self, *a): pass
            def reply(self, code, body, ctype='application/json'):
                if not isinstance(body, bytes): body = json.dumps(body).encode()
                self.send_response(code); self.send_header('Content-Type', ctype); self.send_header('Content-Length', str(len(body))); self.end_headers(); self.wfile.write(body)
            def do_GET(self):
                path = urllib.parse.urlparse(self.path).path
                with mock.lock:
                    if not self.headers.get('User-Agent', '').startswith('Flint-MC/'): mock.bad.append(f'user agent on {path}')
                    if path.startswith('/texture/'):
                        key = path.split('/')[-1]; mock.texture_hits[key] = mock.texture_hits.get(key, 0) + 1
                        return self.reply(200, TEXTURES[key], 'image/png') if key in TEXTURES else self.reply(404, b'')
                    if path.startswith('/mojang/users/profiles/minecraft/'):
                        name = path.split('/')[-1]; mock.name_hits.append(name)
                        return self.reply(200, {'id': ACCOUNTS[name][0], 'name': name}) if name in ACCOUNTS else self.reply(404, {'errorMessage': 'not found'})
                    if path.startswith('/session/minecraft/profile/'):
                        acct = path.split('/')[-1]
                        for name, (aid, skin, slim, cape) in ACCOUNTS.items():
                            if aid == acct: return self.reply(200, {'id': aid, 'name': name, 'properties': [mock.textures(name)]})
                        return self.reply(204, b'')
                    if path.startswith('/mineskin/v2/queue/'):
                        if self.headers.get('Authorization') != 'Bearer test-key': return self.reply(401, {'success': False, 'errors': [{'code': 'invalid_api_key', 'message': 'bad key'}]})
                        job = mock.jobs.get(path.split('/')[-1])
                        if job is None: return self.reply(404, {'success': False, 'errors': [{'message': 'no such job'}]})
                        job['asked'] += 1
                        if job['asked'] < 2: return self.reply(200, {'success': True, 'job': {'id': job['id'], 'status': 'processing'}})
                        return self.reply(200, {'success': True, 'job': {'id': job['id'], 'status': 'completed', 'result': 'skin' + job['id']},
                                                'skin': {'uuid': 'skin' + job['id'], 'texture': {'data': {'value': job['value'], 'signature': job['signature']}}}})
                    self.reply(404, b'')
            def do_POST(self):
                body = self.rfile.read(int(self.headers.get('Content-Length', 0)))
                with mock.lock:
                    if self.path != '/mineskin/v2/queue': return self.reply(404, b'')
                    if self.headers.get('Authorization') != 'Bearer test-key': return self.reply(401, {'success': False, 'errors': [{'code': 'invalid_api_key', 'message': 'bad key'}]})
                    if not self.headers.get('User-Agent', '').startswith('Flint-MC/'): mock.bad.append('user agent on upload')
                    boundary = self.headers['Content-Type'].split('boundary=')[1].encode()
                    fields = {}
                    for part in body.split(b'--' + boundary)[1:-1]:
                        head, _, value = part.partition(b'\r\n\r\n')
                        name = head.split(b'name="')[1].split(b'"')[0].decode()
                        fields[name] = value[:-2]
                    n = len(mock.uploads) + 1
                    w, h, rgba = png_decode(fields['file'])
                    value = base64.b64encode(json.dumps({'timestamp': n, 'profileId': '33333333333343338333333333333333', 'profileName': 'mock', 'textures': {'SKIN': {'url': f'http://textures.minecraft.net/texture/{hashlib.sha256(rgba).hexdigest()}'}}}).encode()).decode()
                    job = {'id': f'job{n}', 'asked': 0, 'value': value, 'signature': base64.b64encode(f'signature {n}'.encode()).decode()}
                    mock.jobs[job['id']] = job
                    mock.uploads.append({'variant': fields.get('variant', b'').decode(), 'visibility': fields.get('visibility', b'').decode(), 'size': (w, h), 'rgba': rgba, 'value': value, 'signature': job['signature'], 'at': time.time()})
                    self.reply(200, {'success': True, 'job': {'id': job['id'], 'status': 'waiting'}, 'rateLimit': {'next': {'relative': 300}}})
        self.server = http.server.ThreadingHTTPServer(('127.0.0.1', port), H)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def textures(self, name):
        aid, skin, slim, cape = ACCOUNTS[name]
        t = {'SKIN': {'url': f'http://127.0.0.1:{self.port}/texture/{skin}'}}
        if slim: t['SKIN']['metadata'] = {'model': 'slim'}
        if cape: t['CAPE'] = {'url': f'http://127.0.0.1:{self.port}/texture/{cape}'}
        value = base64.b64encode(json.dumps({'timestamp': int(time.time() * 1000), 'profileId': aid, 'profileName': name, 'textures': t}).encode()).decode()
        return {'name': 'textures', 'value': value, 'signature': base64.b64encode(b'mojang signature of ' + name.encode()).decode()}

# ---------- a Java client that watches the tab list and player bodies ----------

def read_str(d, j):
    n, j = rvi(d, j); return d[j:j + n].decode(), j + n

def read_props(d, j):
    n, j = rvi(d, j); props = []
    for _ in range(n):
        name, j = read_str(d, j); value, j = read_str(d, j); sig = None
        if d[j]: sig, j = read_str(d, j + 1)
        else: j += 1
        props.append((name, value, sig))
    return props, j

class Watcher(javabot.Client):
    @staticmethod
    def information(parts):   # ClientInformation: which layers of its skin the player shows
        return b'\x05en_us' + bytes([8, 0, 1, parts, 1, 0, 1, 0])

    def __init__(self, name, out):
        self.log, self.login_props, self.names = [], None, {}
        super().__init__(name, out)

    def on_packet(self, pid, data):
        if self.state == 'login' and pid == 2:
            name, j = read_str(data, 16); self.login_props, _ = read_props(data, j)
        elif self.state == 'play':
            if pid == 72 and data[0] == 0xff:      # player_info_update, every action
                n, j = rvi(data, 1)
                for _ in range(n):
                    uid = uuid.UUID(bytes=data[j:j + 16]); name, j = read_str(data, j + 16); props, j = read_props(data, j)
                    assert data[j] == 0, 'no chat session expected'; j += 1
                    _, j = rvi(data, j); j += 1; _, j = rvi(data, j)
                    assert data[j] == 0, 'no display name expected'; j += 1
                    _, j = rvi(data, j); j += 1
                    self.names[uid] = name; self.log.append(('info', name, props))
                assert j == len(data), 'player_info_update read whole'
            elif pid == 71:
                n, j = rvi(data, 0)
                for i in range(n): self.log.append(('info_remove', self.names.get(uuid.UUID(bytes=data[j + 16 * i:j + 16 * i + 16]), '?')))
            elif pid == 1:
                eid, j = rvi(data, 0); uid = uuid.UUID(bytes=data[j:j + 16])
                if uid in self.names: self.log.append(('body', self.names[uid], eid))
            elif pid == 79:
                n, j = rvi(data, 0)
                for _ in range(n):
                    eid, j = rvi(data, j); self.log.append(('body_remove', eid))
        before = self.state
        super().on_packet(pid, data)
        if (before, self.state) == ('login', 'config'): self.send(0, self.information(0x7f))

    def of(self, name, kind='info'): return [e for e in self.log if e[0] == kind and e[1] == name]

def textures_of(props): return next(((v, s) for n, v, s in props if n == 'textures'), None)

# ---------- Bedrock bots ----------

class Bedrock:
    def __init__(self, tool, port, out, name, secs, skin=None, slim=False, geometry=None, change=None, change_after=3000, persona=False):
        os.makedirs(out, exist_ok=True)
        env = dict(os.environ, SKIN_NAME=name)
        def png(tag, w, h, rgba):
            path = f'{out}/{name}-{tag}.png'; open(path, 'wb').write(png_encode(w, h, rgba)); return path
        if skin: env['SKIN_PNG'] = png('skin', *skin)
        if slim: env['SKIN_SLIM'] = '1'
        if persona: env['SKIN_PERSONA'] = '1'
        if geometry:
            path = f'{out}/{name}-geometry.json'; open(path, 'w').write(json.dumps(geometry[1])); env.update(SKIN_GEOMETRY=path, SKIN_GEOMETRY_NAME=geometry[0])
        if change: env.update(SKIN_CHANGE_PNG=png('change', *change), SKIN_CHANGE_AFTER=str(change_after))
        self.name, self.path = name, f'{out}/{name}.log'
        self.proc = subprocess.Popen([tool, 'skins', f'raknet:127.0.0.1:{port}', str(secs)], env=env, stdout=open(self.path, 'w'), stderr=subprocess.STDOUT)

    def running(self): return self.proc.poll() is None

    def lines(self, kind=None, name=None):
        out = []
        for line in open(self.path).read().splitlines():
            parts = line.split()
            if not parts or (kind and parts[0] != kind): continue
            f = dict(p.split('=', 1) for p in parts[1:] if '=' in p)
            if name is None or f.get('name') == name: out.append(f)
        return out

    def passed(self): return 'PASS skins' in open(self.path).read()

def run(bedrock, javas, extra=0.0, until=None):
    """Keep the Java bots reading while a Bedrock bot plays (or until `until` is true)."""
    end = None
    while True:
        for c in javas: c.pump(0.05)
        if until and until(): return
        if not bedrock.running():
            end = end or time.time() + extra
            if time.time() >= end: return

def main():
    if sys.argv[1] == 'config':
        print(CONFIG.format(port=sys.argv[2])); return
    host, jport, bport, mport, out, tool = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], os.path.abspath(sys.argv[6])
    phase = sys.argv[7] if len(sys.argv) > 7 else '1'
    mock = Mock(mport)
    javabot.setup(host, jport, out, {})
    ok = True
    alex_sum, steve_sum, cape_sum = pixel_sum(64, 64, java_skin(64, 64, ALEX)), pixel_sum(64, 64, java_skin(64, 32, STEVE)), pixel_sum(64, 32, ALEX_CAPE)

    if phase == '2':
        # After a restart on the same cache folder: everything is at hand.
        a = Watcher('SkinAlex', f'{out}/SkinAlex2'); javabot_wait(a)
        b = Bedrock(tool, bport, out + '/p2', 'BedClassic', 6, skin=(64, 64, CLASSIC))
        run(b, [a], 0.5)
        mine = b.lines('LIST', 'SkinAlex')
        ok &= expect(b.passed() and mine and mine[0]['skin'] == alex_sum and mine[0]['cape'] == cape_sum, f'restart: the Java skin and cape are shown from the cache at once ({mine[:1]})')
        ok &= expect(mock.texture_hits == {}, f'restart: no texture is downloaded again ({mock.texture_hits})')
        infos = a.of('BedClassic')
        ok &= expect(len(infos) == 1 and textures_of(infos[0][2]) is not None, f'restart: the Bedrock skin is in the first tab entry, signed ({len(infos)} entries)')
        ok &= expect(mock.uploads == [], f'restart: nothing is uploaded again ({len(mock.uploads)} uploads)')
        ok &= expect(not mock.bad, f'every request names Flint as its user agent ({mock.bad})')
        print('ALL PASS' if ok else 'SOME FAILED'); sys.exit(0 if ok else 1)

    # --- nobody on Java: a Bedrock skin is not uploaded for nobody to see ---
    b = Bedrock(tool, bport, out + '/alone', 'BedAlone', 4, skin=(64, 64, picture(64, 64, 99)))
    run(b, [], 0.2)
    ok &= expect(b.passed() and mock.uploads == [], f'with no Java player online a Bedrock skin is not uploaded ({len(mock.uploads)} uploads)')

    # --- Java players join: their own profile, by name lookup ---
    a = Watcher('SkinAlex', f'{out}/SkinAlex'); javabot_wait(a)
    t = textures_of(a.login_props or [])
    ok &= expect(bool(t and t[1]), f'offline lookup: a Java player logs in with the signed profile of the account by that name')
    n = Watcher('NoSkin', f'{out}/NoSkin'); javabot_wait(n)
    ok &= expect(n.login_props == [], 'a name without an account logs in without a skin')
    for _ in range(20): a.pump(0.05); n.pump(0.05)   # the skin download finishes

    # --- a Bedrock player with a classic skin, who changes it later ---
    b = Bedrock(tool, bport, out, 'BedClassic', 18, skin=(64, 64, CLASSIC), change=(64, 64, CHANGED), change_after=9000)
    late, bared = [], []
    def third_player():
        # A second Java player joins while the Bedrock one is on: its skin arrives late.
        if not late and time.time() - t0 > 5.5:
            s = Watcher('SkinSteve', f'{out}/SkinSteve'); javabot_wait(s, others=[a, n]); late.append(s)
        # Then the first one takes off its cape, its hat and one sleeve.
        if late and not bared and time.time() - t0 > 8.5: a.send(14, a.information(0x7f & ~1 & ~4 & ~64)); bared.append(1)
        return False
    t0 = time.time()
    while b.running():
        for c in [a, n] + late: c.pump(0.05)
        third_player()
    for _ in range(10):
        for c in [a, n] + late: c.pump(0.05)
    s = late[0] if late else None
    ok &= expect(b.passed(), f'the Bedrock bot played to the end with strict packet decoding ({open(b.path).read().splitlines()[-1:]})')

    # What the Bedrock player was shown.
    mine = b.lines('LIST', 'SkinAlex')
    ok &= expect(len(mine) == 2 and mine[0]['skin'] == alex_sum and mine[0]['slim'] == 'true' and mine[0]['patch'] == 'geometry.humanoid.customSlim',
                 f'Bedrock sees the Java skin on the slim model, in its first player list ({[(m["skin"][:14], m["slim"], m["patch"]) for m in mine]})')
    bare = bytearray(java_skin(64, 64, ALEX))
    for x0, y0, w, h in [(32, 0, 32, 16), (48, 48, 16, 16)]:
        for y in range(y0, y0 + h): bare[(y * 64 + x0) * 4:(y * 64 + x0 + w) * 4] = bytes(w * 4)
    ok &= expect(len(mine) == 2 and mine[1]['skin'] == pixel_sum(64, 64, bare) and mine[1]['cape'] == 'none', f'a cape, a hat and a sleeve taken off are gone for Bedrock players too ({[(m["skin"][:14], m["cape"][:14]) for m in mine]})')
    ok &= expect(mine and mine[0]['cape'] == cape_sum, f'Bedrock sees the Java cape ({mine and mine[0]["cape"][:20]})')
    ok &= expect(mine and mine[0]['id'].startswith('flint-java-') and int(mine[0]['geometry']) > 1000 and mine[0]['premium'] == 'true', 'the skin comes with the standard player models')
    none = b.lines('LIST', 'NoSkin')
    # Read from Mojang's client jar; Flint's own plain one where that cannot be reached.
    ok &= expect(none and (none[-1]['id'].startswith('flint-java-') or [m['id'] for m in none] == ['flint-default-skin']), f'a Java player without a skin is shown with one of the game\'s own ({[m["id"] for m in none]})')
    steve = b.lines('LIST', 'SkinSteve')
    ok &= expect(len(steve) == 2 and steve[0]['id'] == 'flint-default-skin' and steve[1]['skin'] == steve_sum and steve[1]['slim'] == 'false' and steve[1]['patch'] == 'geometry.humanoid.custom',
                 f'a Java skin that arrives after the join is sent in a second player list entry, an old 64x32 skin brought to 64x64 ({[(m["id"][:18], m["skin"][:14]) for m in steve]})')
    ok &= expect(steve and steve[-1]['cape'] == 'none', 'a player without a cape has none')
    ok &= expect(len(b.lines('BODY', 'SkinAlex')) == 1 and len(b.lines('BODY', 'SkinSteve')) == 1, 'each Java player has one body on Bedrock')
    ok &= expect(mock.texture_hits == {'alex': 1, 'alexcape': 1, 'steve': 1}, f'each texture is downloaded once ({mock.texture_hits})')

    # What the Java players were shown.
    infos = a.of('BedClassic')
    ok &= expect(len(infos) == 3 and textures_of(infos[0][2]) is None, f'Java first lists the Bedrock player without a skin ({len(infos)} tab entries)')
    # Uploads are told apart by the image: a Bedrock bot of an earlier step may still count
    # as online (the bot's library does not always get its goodbye out), and its skin is
    # then rightly signed too once a Java player is there.
    def uploads_of(rgba): return [u for u in mock.uploads if u['rgba'] == rgba]
    first, second = uploads_of(java_skin(64, 64, CLASSIC)), uploads_of(java_skin(64, 64, CHANGED))
    ok &= expect(len(first) == 1 and len(second) == 1, f'the skin and the one changed to are uploaded in the Java layout, once each ({len(first)} and {len(second)} of {len(mock.uploads)} uploads)')
    u1 = first[0] if first else None
    if first and second and len(infos) >= 3:
        u2 = second[0]
        ok &= expect(u1['size'] == (64, 64), 'the uploaded image is 64x64')
        ok &= expect(u1['variant'] == 'classic' and u1['visibility'] == 'unlisted', f'it is uploaded as a wide-armed, unlisted skin ({u1["variant"]}, {u1["visibility"]})')
        ok &= expect(textures_of(infos[1][2]) == (u1['value'], u1['signature']), 'Java gets the signed property back: the tab entry is sent again with it')
        ok &= expect(textures_of(infos[2][2]) == (u2['value'], u2['signature']), 'a skin change while playing reaches Java players the same way')
    ok &= expect(len(a.of('BedClassic', 'info_remove')) >= 2, f'the old tab entry is removed each time ({len(a.of("BedClassic", "info_remove"))} removals)')
    bodies = a.of('BedClassic', 'body')
    ok &= expect(len(bodies) == 3 and len({e[2] for e in bodies}) == 1, f'the Bedrock player\'s body is spawned again with each new skin, as the same entity ({len(bodies)} spawns)')
    if s:
        first = s.of('BedClassic')
        seen = s.of('BedClassic')
        ok &= expect(bool(seen and u1) and textures_of(seen[0][2]) == (u1['value'], u1['signature']), 'a Java player who joins later gets the signed skin in the first tab entry')
        ok &= expect(textures_of((s.of('SkinAlex') or [(0, 0, [])])[0][2]) is not None, 'Java players see each other\'s looked-up skins')
    ok &= expect(not mock.bad, f'every request names Flint as its user agent ({mock.bad})')

    # --- the same skin again: nothing new is uploaded ---
    b = Bedrock(tool, bport, out + '/again', 'BedTwin', 5, skin=(64, 64, CLASSIC))
    run(b, [a, n] + late, 0.5)
    twin = a.of('BedTwin')
    ok &= expect(b.passed() and len(twin) == 1 and bool(u1) and textures_of(twin[0][2]) == (u1['value'], u1['signature']) and len(uploads_of(java_skin(64, 64, CLASSIC))) == 1,
                 f'another player with the same skin gets the stored signature, without an upload ({len(twin)} tab entries)')

    # --- a character creator skin (own model, larger image, pieces), watched by another
    # Bedrock player ---
    w = Bedrock(tool, bport, out, 'BedWatch', 11, skin=(64, 64, CLASSIC))
    run(w, [a, n] + late, until=lambda: bool(w.lines('LIST', 'BedWatch')) or not w.running())
    b = Bedrock(tool, bport, out, 'BedPersona', 6, skin=(128, 128, PERSONA), geometry=('geometry.flint.test', PERSONA_GEOMETRY), persona=True)
    run(b, [a, n] + late, 0.5)
    run(w, [a, n] + late)
    persona_sum = pixel_sum(128, 128, PERSONA)
    own, seen = b.lines('LIST', 'BedPersona'), w.lines('LIST', 'BedPersona')
    ok &= expect(w.passed() and len(own) == 1 and own[0]['skin'] == persona_sum and own[0]['override'] == 'false',
                 f'a Bedrock player gets their own skin back marked not to replace the one their game has equipped ({[(o["skin"] == persona_sum, o["override"]) for o in own]})')
    ok &= expect((w.lines('LIST', 'BedWatch') or [{}])[0].get('override') == 'false', 'the same goes for a classic skin')
    ok &= expect(len(seen) == 1 and seen[0]['skin'] == persona_sum and seen[0]['override'] == 'true' and seen[0]['trusted'] == 'true' and seen[0]['persona'] == 'true' and seen[0]['patch'] == 'geometry.flint.test',
                 f'another Bedrock player is told to draw it, as a character creator skin ({seen[:1]})')
    pieces = (seen or [{}])[0].get('pieces', '').split(',')
    ok &= expect([p.split(':')[0:2] for p in pieces] == [['3', 'true'], ['13', 'false'], ['11', 'true']] and pieces[1].split(':')[2:] == ['a2c4a9d6-bd88-4a67-9d5c-6f0a3d3d5d0b', '0948e089-6f9c-40c1-886b-cd37add03f69', '3d0ae4bb-6b62-46e9-a4b0-7dc2e9e0e3a1'],
                 f'its pieces are passed on: skin, eyes and facial hair, with their ids ({pieces})')
    ok &= expect((seen or [{}])[0].get('tints') == 'persona_eyes:ffa12722:ff2f1f0f:ff3aafd9:00000000,persona_facial_hair:ff2f1f0f:00000000:00000000:00000000',
                 f'and so are the colours of its pieces ({(seen or [{}])[0].get("tints")})')
    others = [l for l in b.lines('LIST') if l.get('name') != 'BedPersona']
    ok &= expect(bool(others) and all(l['override'] == 'true' for l in others), f'every other player\'s skin is to be drawn as sent ({[(l["name"], l["override"]) for l in others]})')
    known = [java_skin(64, 64, CLASSIC), java_skin(64, 64, CHANGED), java_skin(64, 64, picture(64, 64, 99))]
    custom = [u for u in mock.uploads if u['rgba'] not in known]
    ok &= expect(b.passed() and len(custom) == 1, f'a skin with its own model is uploaded too ({len(custom)} such uploads)')
    if len(custom) == 1:
        u = custom[0]
        def src(x, y): return bytes(PERSONA[(y * 128 + x) * 4:(y * 128 + x) * 4 + 3])
        def dst(x, y): return bytes(u['rgba'][(y * 64 + x) * 4:(y * 64 + x) * 4 + 3])
        # head: box at (64, 64) -> Java (0, 0); body: (0, 96) -> (16, 16); right arm, 3 wide: (32, 100) -> (40, 16)
        checks = [((8, 8), (72, 72)), ((15, 15), (79, 79)), ((8, 0), (72, 64)), ((20, 20), (4, 100)), ((27, 31), (11, 111)), ((44, 20), (36, 104)), ((51, 20), (43, 104))]
        ok &= expect(u['size'] == (64, 64) and all(dst(*d) == src(*s_) for d, s_ in checks), f'its head, body and arm are copied to where the Java layout has them ({[d for d, s_ in checks if dst(*d) != src(*s_)]} wrong)')
        ok &= expect(u['variant'] == 'slim', f'three wide arms make it a slim skin ({u["variant"]})')
        persona = a.of('BedPersona')
        ok &= expect(len(persona) == 2 and textures_of(persona[1][2]) == (u['value'], u['signature']), 'Java players get it signed')
    print('ALL PASS' if ok else 'SOME FAILED'); sys.exit(0 if ok else 1)

def javabot_wait(c, others=()):
    for _ in range(100):
        c.pump(0.05)
        for o in others: o.pump(0.01)
        if c.pos and c.id: break
    c.pump(0.4)

if __name__ == '__main__':
    main()
