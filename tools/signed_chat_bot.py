#!/usr/bin/env python3
# Signed chat (enforce-secure-profile): three scripted accounts send chat keys, sign what
# they say, break the rules in every way the server has an answer for, and check every
# message they get like the real client does (signatures, chain order, last seen messages,
# the signature cache). Prints what each of them saw, one line each, so that the output
# from a vanilla server and from Flint can be compared with diff; a line with BAD is a
# message a real client would not accept.
#
#   tools/fake_services.py <services port> <key file>          (keep it running)
#   tools/signed_chat_bot.py <host:port> <services port> <key file> <rcon port> <rcon password>
#   ... upgrade   instead: signed chat goes on over a live update, to the server's own binary
#                 or the one in `[upgrade] binary` (Flint only)
#
# The server runs in online mode against the stand-in (see tools/fake_services.py), on a flat
# world, with enforce-secure-profile (enforce_secure_profile) on or off: the bot reads which
# from the login packet and runs the steps for it.
import os, socket, struct, sys, time, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'parity'))
import fake_services, javabot, online_client
import command_bot as cb
from javabot import rvi, st, vi
from vanilla_run import Rcon
from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import padding

HOST, PORT = sys.argv[1].rsplit(':', 1)
SERVICES_PORT, KEY_FILE = int(sys.argv[2]), sys.argv[3]
SERVICES = fake_services.services_key(KEY_FILE)
OUT = os.environ.get('OUT', '/tmp/cap_signed')
HOUR = 3600_000
START = int(time.time() * 1000)
CHAT_KINDS = ['chat', 'emote', 'msg in', 'msg out', 'say', 'team in', 'team out']

def link(sender, session, index): return sender.bytes + session.bytes + struct.pack('>i', index)

def signed_bytes(sender, session, index, salt, stamp, content, seen):
    text = content.encode()
    return struct.pack('>i', 1) + link(sender, session, index) + struct.pack('>qqi', salt, stamp // 1000, len(text)) + text + struct.pack('>i', len(seen)) + b''.join(seen)

def jint(n): return (n + (1 << 31)) % (1 << 32) - (1 << 31)
def array_hash(b):
    h = 1
    for v in b: h = jint(31 * h + (v - 256 if v > 127 else v))
    return h
def checksum(seen):
    h = 1
    for s in seen: h = jint(31 * h + array_hash(s))
    return (h & 0xff) or 1

class Cache:
    """The client's `MessageSignatureCache`."""
    def __init__(self): self.entries = [None] * 128
    def push(self, seen, signature):
        queue = list(seen) + ([signature] if signature else [])
        new = set(queue); i = 0
        while queue and i < len(self.entries):
            old = self.entries[i]
            self.entries[i] = queue.pop()
            if old is not None and old not in new: queue.insert(0, old)
            i += 1

class Session:
    def __init__(self, player, expires=None, forged=False):
        self.id = uuid.uuid4()
        self.key = fake_services.new_key(2048)
        self.public = fake_services.spki(self.key)
        self.expires = expires if expires is not None else START + 24 * HOUR
        signer = fake_services.new_key(4096) if forged else SERVICES
        self.certificate = fake_services.certify(signer, player, self.expires, self.public)
        self.index = 0
    def packet(self):
        return self.id.bytes + struct.pack('>q', self.expires) + vi(len(self.public)) + self.public + vi(len(self.certificate)) + self.certificate

class Chatter(online_client.Online):
    def __init__(self, name):
        account = uuid.uuid5(uuid.NAMESPACE_DNS, name + '.signed-chat.test')
        self.cache = Cache(); self.tracked = [None] * 20; self.offset = 0; self.last = None
        self.session = None; self.sessions = {}; self.chains = {}; self.lines = []; self.next = 0
        self.secure = None; self.kicked = None; self.stamp = START
        super().__init__(name, account, f'{OUT}/{name}', online_client.allow_at(SERVICES_PORT))
        for _ in range(200):
            self.pump(0.05)
            if self.pos and self.id or self.kicked: break
        self.settle(0.6)

    def settle(self, secs=0.35):
        try: self.pump(secs)
        except (EOFError, ConnectionError, OSError): self.kicked = self.kicked or 'closed'

    # ---- what the client sends ----
    def start_session(self, **how):
        self.session = Session(self.account, **how)
        self.send(10, self.session.packet())
        self.settle(0.2)  # vanilla may handle chat before a chat key sent just before it
    def update(self, offset=None, acked=None, check=None):
        """`LastSeenMessagesTracker.generateAndApplyUpdate`, or a wrong one."""
        off, self.offset = self.offset, 0
        seen = [s for s in self.tracked if s]
        bits = sum(1 << i for i, s in enumerate(self.tracked) if s)
        if acked is not None: bits = acked
        data = vi(off if offset is None else offset) + bits.to_bytes(3, 'little') + bytes([checksum(seen) if check is None else check])
        return seen, data
    def sign(self, content, salt, stamp, seen, index=None):
        s = self.session
        i = s.index if index is None else index
        s.index = i + 1
        return s.key.sign(signed_bytes(self.account, s.id, i, salt, stamp, content, seen), padding.PKCS1v15(), hashes.SHA256())
    def tick(self): self.stamp += 1000; return self.stamp
    def say(self, content, signed=True, stamp=None, garble=False, index=None, **seen_how):
        stamp, salt = stamp or self.tick(), 77 + len(content)
        seen, update = self.update(**seen_how)
        sig = self.sign(content, salt, stamp, seen, index) if signed else None
        if garble: sig = bytes([sig[0] ^ 1]) + sig[1:]
        self.send(9, st(content) + struct.pack('>qq', stamp, salt) + (b'\x01' + sig if sig else b'\x00') + update)
    def command(self, line, args=None, plain=False):
        """`args`: name -> text to sign; None: the packet for commands without messages."""
        if plain: return self.send(7, st(line))
        stamp, salt = self.tick(), 5
        seen, update = self.update()
        sigs = [(n, self.sign(v, salt, stamp, seen)) for n, v in (args or {}).items()]
        self.send(8, st(line) + struct.pack('>qq', stamp, salt) + vi(len(sigs)) + b''.join(st(n) + s for n, s in sigs) + update)

    # ---- what the client gets ----
    def on_packet(self, pid, data):
        if self.state == 'login' and pid == 0:
            self.kicked = 'at login: ' + repr(data); raise EOFError
        if self.state == 'play':
            if pid == 51: self.secure = data[-1] == 1
            elif pid == 72: self.player_info(data)
            elif pid == 67: self.player_chat(data)
            elif pid == 34:
                content, i = cb.text(data, 0)
                kind, _ = rvi(data, i)
                self.lines.append(f'disguised {CHAT_KINDS[kind - 1]}: {cb.decorated(data, i, content)}')
            elif pid == 125:
                v, i = cb.nbt(data, 1, data[0])
                colour = v.get('color', '') if isinstance(v, dict) else ''
                self.lines.append(f'system{" " + colour if colour else ""}: {cb.render(v)}')
            elif pid == 33:
                self.kicked = cb.text(data, 0)[0]
        super().on_packet(pid, data)

    def player_info(self, b):
        actions, i = b[0], 1
        n, i = rvi(b, i)
        for _ in range(n):
            who = uuid.UUID(bytes=b[i:i + 16]); i += 16
            if actions & 1:
                ln, i = rvi(b, i); NAMES[who] = b[i:i + ln].decode(); i += ln
                props, i = rvi(b, i)
                for _ in range(props):
                    for _ in range(2): ln, i = rvi(b, i); i += ln
                    if b[i]: ln, i = rvi(b, i + 1); i += ln
                    else: i += 1
            if actions & 2:
                has = b[i]; i += 1
                if has:
                    sid = uuid.UUID(bytes=b[i:i + 16]); expires = struct.unpack('>q', b[i + 16:i + 24])[0]; i += 24
                    ln, i = rvi(b, i); public = b[i:i + ln]; i += ln
                    ln, i = rvi(b, i); cert = b[i:i + ln]; i += ln
                    self.sessions[who] = (sid, serialization.load_der_public_key(public)); self.chains[who] = -1
                    try: SERVICES.public_key().verify(cert, who.bytes + struct.pack('>q', expires) + public, padding.PKCS1v15(), hashes.SHA1()); good = 'certified'
                    except InvalidSignature: good = 'BAD certificate'
                    self.lines.append(f'chat key of {NAMES.get(who)}: {good}, runs out {(expires - START) / HOUR:.1f} h after the start')
                elif not actions & 1: self.lines.append(f'chat key of {NAMES.get(who)}: none')
            if actions & 4: _, i = rvi(b, i)
            if actions & 8: i += 1
            if actions & 16: _, i = rvi(b, i)
            if actions & 32:
                has = b[i]; i += 1
                if has: _, i = cb.text(b, i)
            if actions & 64: _, i = rvi(b, i)
            if actions & 128: i += 1

    def player_chat(self, b):
        number, i = rvi(b, 0)
        who = uuid.UUID(bytes=b[i:i + 16]); index, i = rvi(b, i + 16)
        sig = None
        if b[i]: sig = b[i + 1:i + 257]; i += 257
        else: i += 1
        ln, i = rvi(b, i); content = b[i:i + ln].decode(); i += ln
        stamp, salt = struct.unpack('>qq', b[i:i + 16]); i += 16
        n, i = rvi(b, i)
        seen, how, notes = [], '', []
        for _ in range(n):
            ref, i = rvi(b, i)
            if ref == 0: seen.append(b[i:i + 256]); i += 256; how += 'F'
            else: seen.append(self.cache.entries[ref - 1]); how += f'[{ref - 1}]'
        if None in seen: notes.append('BAD: a last seen message is not in the cache')
        shown = None
        if b[i]: shown, i = cb.text(b, i + 1)
        else: i += 1
        mask, i = rvi(b, i)
        if mask == 2:
            ln, i = rvi(b, i)
            bits = int.from_bytes(b[i:i + ln], 'little'); i += ln
            mask = f'of {ln} bytes, without ' + ','.join(str(k) for k in range(8 * ln) if bits >> k & 1)
        kind, _ = rvi(b, i)
        if number != self.next: notes.append(f'BAD: message number {number}, expected {self.next}')
        self.next = number + 1
        if sig:
            if None not in seen: self.cache.push(seen, sig)
            sid, key = self.sessions.get(who, (None, None))
            if key is None: notes.append('BAD: signed, but its sender has no chat key')
            else:
                try: key.verify(sig, signed_bytes(who, sid, index, salt, stamp, content, seen), padding.PKCS1v15(), hashes.SHA256())
                except (InvalidSignature, TypeError): notes.append('BAD signature')
                if index <= self.chains[who] and sig != self.last: notes.append(f'BAD: out of order, {index} after {self.chains[who]}')
                self.chains[who] = index
            if sig != self.last:
                self.last = sig; self.tracked = self.tracked[1:] + [sig]; self.offset += 1
        elif self.secure: notes.append('BAD: unsigned while secure chat is on')
        when = f'{(stamp - START) // 1000} s' if sig else 'now' if abs(stamp - time.time() * 1000) < 20000 else f'BAD time {stamp}'
        self.lines.append(f'{CHAT_KINDS[kind - 1]} {"signed" if sig else "unsigned"} #{index} at {when}, salt {salt}, seen {n}{" " + how if how else ""}: '
                          + cb.decorated(b, i, content) + (f' (shown as: {shown})' if shown is not None else '') + (f' mask {mask}' if mask else '')
                          + ''.join(' ' + x for x in notes))

NAMES = {}
online = []

def step(what, *who, secs=0.35):
    """Let everything arrive, then print what each account saw."""
    print('== ' + what)
    for c in who or list(online):
        c.settle(secs)
    for c in who or list(online):
        for l in c.lines: print(f'  {c.name}: {l}')
        c.lines = []
        if c.kicked:
            print(f'  {c.name}: disconnected: {c.kicked}')
            c.sock.close()
            if c in online: online.remove(c)
    sys.stdout.flush()

def join(name):
    c = Chatter(name); online.append(c)
    return c

def rejoin(name):
    c = join(name)
    c.lines = []
    for o in online: o.settle(0.2); o.lines = []
    return c

def status():
    s = socket.create_connection((HOST, int(PORT))); s.settimeout(3)
    hello = vi(0) + vi(javabot.PROTO) + st(HOST) + struct.pack('>H', int(PORT)) + vi(1)
    s.sendall(vi(len(hello)) + hello + b'\x01\x00')
    buf = b''
    while True:
        buf += s.recv(65536)
        try: ln, i = rvi(buf, 0)
        except IndexError: continue
        if len(buf) - i >= ln: break
    s.close()
    import json
    return json.loads(buf[buf.index(b'{'):i + ln])

def main():
    javabot.setup(HOST, int(PORT), OUT, {})
    rcon = Rcon(int(sys.argv[4]), sys.argv[5])
    rcon.cmd('difficulty peaceful')
    print('status says enforcesSecureChat:', status().get('enforcesSecureChat'))
    ann = join('Ann'); bob = join('Bob')
    secure = ann.secure
    print('login says secure chat is enforced:', secure)
    rcon.cmd('op Ann'); step('joined and opped')
    ann.say('no key yet', signed=False); step('chat without a chat key')
    ann.command('me waves', None); step('/me from the signed command packet, unsigned, without a key')
    ann.command('me waves again', plain=True); step('/me from the plain command packet')
    ann.command('list', plain=True); step('/list from the plain command packet')
    ann.command('list'); step('/list from the signed command packet')
    ann.say('signed, but the server has no key', signed=False); step('unsigned again')
    ann.start_session(forged=True); step('a chat key somebody else signed')
    ann = rejoin('Ann')
    ann.start_session(); step("Ann's chat key")
    ann.send(10, ann.session.packet()); step('the same key again')
    ann.say('hello, signed'); step('signed chat')
    bob.start_session(); step("Bob's chat key")
    bob.say('hi Ann'); step('Bob answers')
    ann.say('one'); ann.say('two'); step('two at once')
    bob.say('three'); step('Bob again')
    ann.say('unsigned now', signed=False); step('unsigned chat with a key')
    ann.command('me jumps', {'action': 'jumps'}); step('/me signed')
    ann.command('say hello all', {'message': 'hello all'}); step('/say signed')
    ann.command('say hello @a[name=Bob]!', {'message': 'hello @a[name=Bob]!'}); step('/say with a selector, signed')
    ann.command('msg Bob psst', {'message': 'psst'}); step('/msg signed')
    ann.command('tell Bob psst 2', {'message': 'psst 2'}); step('/tell signed')
    ann.command('msg @a to @s', {'message': 'to @s'}); step('/msg to everybody, with a selector, signed')
    ann.command('execute as Bob run say as Bob', plain=True); step('/execute as Bob run say: nothing to sign')
    ann.command('execute as @a run say each'); step('/execute as everybody run say, from the signed packet')
    rcon.cmd('team add red'); rcon.cmd('team join red Ann'); rcon.cmd('team join red Bob')
    step('teams')
    ann.command('teammsg go', {'message': 'go'}); step('/teammsg signed')
    ann.command('say plain', plain=True); step('/say from the plain packet')
    ann.command('say no signature'); step('/say from the signed packet without a signature')
    rcon.cmd('say from the console'); step('/say from the console')
    rcon.cmd('execute as Bob run say as Bob from the console'); step('/execute as Bob run say from the console')
    cid = join('Cid'); step('a third player joins')
    ann.say('hello Cid'); step('chat after a join')
    bob.say('welcome'); ann.say('and more'); step('two more')
    for i in range(25): ann.say(f'many {i}')
    step('25 in a row', secs=1.0)
    bob.say('seen them all'); step('Bob has seen the last 20')
    ann.command('execute as Bob run say no', {'message': 'no'}); step('a signature inside /execute')
    ann.start_session(expires=START + 24 * HOUR + 60_000); step('a newer key')
    ann.command('say wrong name', {'massage': 'wrong name'}); step('a signature for an argument that is not there')
    ann.say('after the mismatch'); step('chat after it')
    ann.start_session(expires=START + 25 * HOUR); step('a newer key')
    ann.say('fresh'); step('chat with it')
    ann.say('late', stamp=START - 5000); step('a time before the last message')
    ann.say('after late'); step('chat after it')
    ann.start_session(expires=START + 26 * HOUR); ann.say('garbled', garble=True); step('a wrong signature')
    ann.say('after garbled'); step('chat after it')
    ann.start_session(expires=START + 27 * HOUR); ann.say('skips', index=3); step('a skipped index')
    ann.start_session(expires=START + 28 * HOUR); ann.say('all good again'); step('a new key again')
    ann.start_session(expires=START + 2 * HOUR); step('a key that runs out sooner than the last')
    ann = rejoin('Ann')
    ann.start_session(expires=START - HOUR); ann.say('old key'); step('a key that has run out')
    ann.start_session(); ann.say('valid key'); step('a valid key after it')
    ann.say('emoji \U0001f600 and \u00e9'); step('text outside ASCII')
    ann.say(''); step('nothing at all')
    ann.say('  spaces  '); step('spaces around it')
    ann.command('kick Cid go away', plain=True); step('/kick with a reason from the plain packet')
    ann.command('kick Cid go away', {'reason': 'go away'}); step('/kick with a signed reason')
    cid = rejoin('Cid')
    ann.start_session(expires=START + 29 * HOUR); ann.say('old', stamp=START - 10 * 60_000); step('a message from ten minutes ago')
    ann.say('new'); step('and one from now')
    ann.say('wrong count', offset=40); step('acknowledged more messages than there are')
    ann = rejoin('Ann'); ann.start_session(); bob.say('for Ann'); step('Ann is back')
    ann.say('wrong check', check=(checksum([s for s in ann.tracked if s]) + 1) % 256 or 2); step('a wrong checksum')
    ann = rejoin('Ann'); ann.start_session(); bob.say('for Ann 2'); step('Ann is back')
    ann.say('no check', check=0); step('no checksum')
    ann.say('acknowledges nothing', acked=0); step('takes back what was acknowledged')
    ann = rejoin('Ann'); ann.start_session(); bob.say('for Ann 3'); step('Ann is back')
    ann.say('unknown message', acked=0xfffff); step('acknowledges messages that never were')
    bob.send(6, vi(bob.offset)); bob.offset = 0; step('Bob acknowledges by packet')
    bob.say('still fine'); step('and says something')
    bob.send(6, vi(3)); step('Bob acknowledges three that are not there')
    cid.say('nobody else is left', signed=False); step('Cid, without a key')

def upgrade():
    javabot.setup(HOST, int(PORT), OUT, {})
    ann = join('Ann'); bob = join('Bob')
    ann.start_session(); bob.start_session(); step('joined, with chat keys')
    ann.say('one'); bob.settle(); bob.say('two'); ann.settle(); ann.say('three'); step('three messages')
    Rcon(int(sys.argv[4]), sys.argv[5]).cmd('upgrade')
    step('the update', secs=4)
    ann.say('four'); step('Ann goes on')
    bob.say('five'); step('Bob goes on')
    ann.command('msg Bob six', {'message': 'six'}); step('/msg')
    join('Cid'); step('a new player')
    ann.say('seven'); step('chat after the join')
    ann.say('eight', signed=False); step('unsigned')

if __name__ == '__main__':
    upgrade() if sys.argv[6:7] == ['upgrade'] else main()
