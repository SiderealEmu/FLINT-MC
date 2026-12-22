#!/usr/bin/env python3
# The chat filter service (text-filtering-config): three accounts, one with text filtering on,
# chat, whisper, write signs and books while this script plays the service. Prints what the
# service was asked and what each player and the world got, so that the output from a vanilla
# server and from Flint can be compared with diff.
#
#   tools/fake_services.py <services port> <key file>          (keep it running)
#   tools/chat_filter_bot.py <host:port> <services port> <key file> <rcon port> <rcon password> <filter port>
#
# The server runs in online mode against the stand-in (see tools/signed_chat_bot.py), on a
# flat world without spawn protection, with text-filtering-config
#   {"apiServer":"http://127.0.0.1:<filter port>","apiKey":"secret","serverId":"test"}
# Takes about a minute and a half. (Not compared: vanilla also reads an answer that is not quite
# JSON, as {response:true} without quotes; Flint hides the message then.)
import json, struct, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import signed_chat_bot as sc
import javabot
from javabot import pos_long, st, vi
from vanilla_run import Rcon

HEARD = []
# What the service answers to some words; any other text gets each "bad" in it taken out.
ANSWERS = {
    'awful': (200, '{"response":false}'),
    'no list': (200, '{"response":false,"hashed":"x"}'),
    'no hash': (200, '{"response":false,"hashes":[0,1]}'),
    'null hash': (200, '{"response":false,"hashed":null,"hashes":[0]}'),
    'number hash': (200, '{"response":false,"hashed":5,"hashes":[0]}'),
    'empty list': (200, '{"response":false,"hashed":"x","hashes":[]}'),
    'text yes': (200, '{"response":"true"}'),
    'number yes': (200, '{"response":1}'),
    'null yes': (200, '{"response":null}'),
    'odd place': (200, '{"response":false,"hashed":"x","hashes":["a"]}'),
    'below': (200, '{"response":false,"hashed":"x","hashes":[-1]}'),
    'text place': (200, '{"response":false,"hashed":"x","hashes":["1"]}'),
    'half place': (200, '{"response":false,"hashed":"x","hashes":[1.7]}'),
    'nothing': (204, ''),
    'silence': (200, ''),
    'a list': (200, '[]'),
    'garbage': (200, 'hello'),
    'broken': (500, '{"response":true}'),
    'made': (201, '{"response":true}'),
    'refused': (403, '{"response":true}'),
    'slow': (200, '{"response":true}'),
}

class Service(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_POST(self):
        body = self.rfile.read(int(self.headers.get('Content-Length') or 0)).decode()
        told = {k.lower(): v for k, v in self.headers.items()}
        HEARD.append(f'{self.path} {body} [{told.get("content-type")}, {told.get("accept")}, {told.get("authorization")}, {told.get("user-agent")}]')
        text = json.loads(body).get('text')
        status, answer = 204, ''
        if text is not None:
            if text in ANSWERS: status, answer = ANSWERS[text]
            else:
                units = text.encode('utf-16-le')
                bad = 'bad'.encode('utf-16-le')
                hashes = [i // 2 + k for i in range(0, len(units), 2) if units[i:i + 6] == bad for k in range(3)]
                status, answer = 200, json.dumps({'response': not hashes, 'hashed': 'x', 'hashes': hashes})
            if text == 'slow': time.sleep(3.5)
        data = answer.encode()
        self.send_response(status)
        if status != 204: self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)

def step(what, secs=0.6):
    sc.step(what, secs=secs)
    for h in HEARD: print('  service:', h)
    HEARD.clear()

def click(c, pos):
    c.dig_seq += 1
    c.send(66, vi(0) + pos_long(*pos) + vi(1) + struct.pack('>fff', 0.5, 0.5, 0.5) + b'\x00\x00' + vi(c.dig_seq))

def write(c, pos, lines, front=True):
    click(c, pos)
    c.settle(0.3)
    c.send(62, pos_long(*pos) + b''.join(st(l) for l in lines) + vi(1 if front else 0))

def book(c, pages, title=None):
    c.send(24, vi(0) + vi(len(pages)) + b''.join(st(p) for p in pages) + (b'\x01' + st(title) if title is not None else b'\x00'))

def filtering(c, on):
    # Client information: only the text filtering flag differs from what a client says first.
    c.send(14, st('en_us') + b'\x0a' + vi(0) + b'\x01\x7f' + vi(1) + bytes([on]) + b'\x01' + vi(0))
    c.settle(0.2)

def main():
    server = ThreadingHTTPServer(('127.0.0.1', int(sys.argv[6])), Service)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    javabot.setup(sc.HOST, int(sc.PORT), sc.OUT, {})
    rcon = Rcon(int(sys.argv[4]), sys.argv[5])
    ask = lambda c: print('  >', c, '->', rcon.cmd(c))
    for c in ['difficulty peaceful', 'gamerule respawn_radius 0', 'gamerule advance_time false', 'fill -3 -60 -3 6 -56 6 air', 'team add red', 'team join red Ann', 'team join red Cid']: rcon.cmd(c)
    ann = sc.join('Ann'); bob = sc.join('Bob'); cid = sc.join('Cid')
    rcon.cmd('op Ann'); rcon.cmd('tp @a 1 -60 3')
    step('joined')
    for c in (ann, bob, cid): c.start_session()
    step('chat keys')
    ann.say('so bad, bad'); step('nobody filters')
    filtering(cid, True)
    ann.say('so bad, bad'); step('Cid filters')
    ann.say('\U0001f600bad\u00e9'); step('letters of two units')
    ann.say(''); step('an empty message')
    ann.say('x' * 70 + 'bad'); step('a long message')
    for text in ANSWERS:
        # (The chat is not to count as spam.)
        ann.say(text); step(f'"{text}"', 4.5 if text == 'slow' else 1.1)
    for text in ['slow', 'one', 'bad two']: ann.say(text)
    bob.say('meanwhile'); step('a slow answer holds up the others of that player', 4.5)
    cid.say('my bad'); step('Cid says it: filtered for all others')
    cid.say('awful'); step('and nothing of this')
    ann.command('msg Cid so bad', {'message': 'so bad'}); step('/msg to Cid')
    ann.command('msg @a awful', {'message': 'awful'}); step('/msg to all, all of it hidden')
    ann.command('msg Ann bad', {'message': 'bad'}); step('/msg to herself')
    ann.command('me is bad', {'action': 'is bad'}); step('/me')
    ann.command('teammsg bad team', {'message': 'bad team'}); step('/teammsg')
    ann.command('say bad @s', {'message': 'bad @s'}); step('/say with a selector')
    ann.command('execute as Bob run say bad', {'message': 'bad'}); step('/say as somebody else')
    ann.command('msg Bob bad'); step('/msg without a signature')
    ask('say bad'); step('the console')
    for name, c in [('Bob', bob), ('Cid', cid)]:
        rcon.cmd(f'tp {name} 0.5 -60 1.5')
        rcon.cmd('setblock 0 -60 0 air'); rcon.cmd('setblock 0 -60 0 oak_sign')
        c.settle(0.5)
        write(c, (0, -60, 0), ['so bad', '\u00a7cawful', '', 'good']); step(f'{name} writes a sign')
        ask('data get block 0 -60 0')
        write(c, (0, -60, 0), ['fine', '', '', '']); step('and writes it again')
        ask('data get block 0 -60 0')
        rcon.cmd("""setblock 0 -60 0 oak_sign{front_text:{messages:[{text:a,color:red},'','',''],filtered_messages:[{text:b,color:blue},'','','']}}""")
        c.settle(0.5)
        write(c, (0, -60, 0), ['bad', '', '', '']); step('a sign with colours')
        ask('data get block 0 -60 0')
        rcon.cmd(f'clear {name}'); rcon.cmd(f'item replace entity {name} container.0 with writable_book')
        c.settle(0.3)
        book(c, ['so bad', 'good', '', 'awful']); step(f'{name} writes a book')
        ask(f'data get entity {name} Inventory')
        book(c, ['so bad', 'good'], 'bad book'); step('and signs it')
        ask(f'data get entity {name} Inventory')
    # What is on a sign for those who filter, and what for the others.
    rcon.cmd('setblock 0 -60 0 air')
    rcon.cmd("""setblock 0 -60 0 oak_sign{is_waxed:1b,allow_op_features:1b,front_text:{messages:[{text:a,click_event:{action:run_command,command:'say whole'}},'','',''],filtered_messages:[{text:b,click_event:{action:run_command,command:'say filtered'}},'','','']}}""")
    rcon.cmd('item replace entity Bob container.0 with air'); rcon.cmd('item replace entity Cid container.0 with air')
    click(bob, (0, -60, 0)); step('Bob clicks a sign')
    click(cid, (0, -60, 0)); step('Cid clicks a sign')
    ann.say('slow'); ann.settle(0.2); ann.sock.close(); sc.online.remove(ann)
    step('Ann leaves before the answer', 4.5)
    for c in (bob, cid): c.sock.close()
    sc.online.clear()
    step('all left', 1)

if __name__ == '__main__': main()
