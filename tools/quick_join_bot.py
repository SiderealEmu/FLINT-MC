#!/usr/bin/env python3
"""Joining in fewer trips (src/java/conn/ahead.rs): what a server tells a Java client before the
client has answered, and that it is the same as step by step.

    quick_join_bot.py PORT STEPWISE_PORT

Two servers of the same build and settings (offline mode, no compulsory pack), the second with
quick_join = false.
"""
import socket, struct, sys, time
import javabot
from javabot import rvi, st, vi

INFO = st('de_de') + bytes([6]) + vi(0) + b'\1\x7f' + vi(1) + b'\0\1' + vi(0)
BRAND = st('minecraft:brand') + st('vanilla')
PACKS = vi(1) + st('minecraft') + st('core') + st('26.4.1')
CHUNK, POSITION, LOGIN, KEEP_ALIVE, BATCH_END = 47, 74, 51, 46, 12
TICK_END = 13  # the first word of a game that plays


class Silent(javabot.Client):
    """Notes what it hears and says only what it is told to."""

    def __init__(self, port, name):
        javabot.HOST, javabot.PORT = '127.0.0.1', port
        self.heard = []
        self.over = False
        super().__init__(name, '/tmp/quick_join')

    def on_packet(self, pid, data):
        self.heard.append((self.state, pid, data))
        if self.state == 'login' and pid == 3:
            self.comp_pending = rvi(data, 0)[0]
        elif self.state == 'login' and pid == 2:
            self.state = 'config'
            self.reads = self.comp_pending
        elif self.state == 'config' and pid == 3:
            self.state = 'play'

    reads = -1

    def listen(self, secs, until=None):
        """Reads for so long, or until this (state, packet) came; whether it did."""
        end = time.time() + secs
        said = self.comp
        while time.time() < end and not self.over:
            try:
                d = self.sock.recv(1 << 16)
                self.over = not d
                self.buf += d
            except socket.timeout:
                pass
            except ConnectionError:
                self.over = True
            # What it hears is compressed from the end of the login on, whatever it has said.
            self.comp = self.reads
            for pid, data in self.frames():
                self.on_packet(pid, data)
                self.comp = self.reads
            self.comp = said
            if until and self.has(*until):
                return True
        return bool(until) and self.has(*until)

    def has(self, state, pid=None):
        return any(s == state and pid in (None, p) for s, p, _ in self.heard)

    def packets(self, state):
        return [(p, d) for s, p, d in self.heard if s == state]

    def ack_login(self):
        self.send(3)
        self.comp = self.reads

    def settings(self):
        self.send(2, BRAND)
        self.send(0, INFO)

    def step_by_step(self):
        """As the game answers."""
        assert self.listen(5, ('login', 2)), self.heard
        self.ack_login()
        self.settings()
        assert self.listen(5, ('config', 15)), self.heard
        self.send(7, PACKS)
        assert self.listen(5, ('config', 3)), [p for p, _ in self.packets('config')]
        self.send(3)
        return self


def bye(c, wait=0.7):
    c.sock.close()
    time.sleep(wait)


def check(what, ok):
    print(('ok    ' if ok else 'WRONG ') + what)
    check.bad += not ok


check.bad = 0


def main():
    port, steps = int(sys.argv[1]), int(sys.argv[2])
    who = f'Waits{int(time.time()) % 100000}'  # (a server remembers who was there)
    # Step by step, against the server that waits: nothing comes unasked.
    w = Silent(steps, who)
    w.listen(0.7)
    check('quick_join = false: nothing after the login before the client knows of it', not w.has('config'))
    w.step_by_step()
    check('quick_join = false: in the game', w.listen(8, ('play', CHUNK)))
    w.listen(1)

    # The first visit: all of the configuration at once, the world with the settings.
    q = Silent(port, who)
    check('first visit: the whole configuration comes unasked', q.listen(5, ('config', 3)))
    q.listen(0.5)
    check('first visit: but not the world, before the settings are known', not q.has('play'))
    q.ack_login()
    q.settings()
    check('first visit: the world comes with the settings', q.listen(8, ('play', CHUNK)))
    q.listen(7)
    check('nothing that the game answers on its network thread comes before it is through', not q.has('play', KEEP_ALIVE) and not q.has('play', BATCH_END) and not q.over)
    q.send(7, PACKS)
    q.send(3)
    q.listen(0.5)
    check('nor before its first word in the game', not q.has('play', KEEP_ALIVE) and not q.has('play', BATCH_END))
    q.send(TICK_END)
    check('and comes when it is', q.listen(3, ('play', BATCH_END)) and q.listen(3, ('play', KEEP_ALIVE)))
    q.send(11, struct.pack('>f', 9.0))
    q.listen(1)
    check('it goes on from there', not q.over)
    bye(q)

    check('the configuration is the same, packet by packet', w.packets('config') == q.packets('config') and len(q.packets('config')) > 5)
    first = lambda c: [p for p, _ in c.packets('play')][:[p for p, _ in c.packets('play')].index(CHUNK)]
    # (What the world does meanwhile is not the same twice: compared are the kinds of packets.)
    a, b = first(w), first(q)
    check(f'the world begins with the same packets ({len(set(a))} kinds)', set(a) == set(b))

    # The next visit: everything without a word.
    q = Silent(port, who)
    check('next visit: the world comes unasked', q.listen(5, ('play', CHUNK)) and q.has('play', LOGIN) and q.has('play', POSITION))
    q.ack_login()
    q.settings()
    q.send(7, PACKS)
    q.send(3)
    q.send(TICK_END)
    check('next visit: it goes on from there', q.listen(3, ('play', KEEP_ALIVE)) and not q.over)
    bye(q)

    # A client that has not the same data is told.
    q = Silent(port, who)
    q.listen(5, ('config', 3))
    q.ack_login()
    q.send(7, vi(0))
    q.listen(3)
    check('other game data: the connection ends', q.over)
    bye(q)

    # Another address, where something breaks off early: from then on step by step.
    def elsewhere(*a):
        real, socket.create_connection = socket.create_connection, lambda to: real(to, source_address=('127.0.0.9', 0))
        try:
            return Silent(*a)
        finally:
            socket.create_connection = real
    q = elsewhere(port, 'Breaks')
    q.listen(5, ('config', 3))
    bye(q, 1)
    q = elsewhere(port, 'Breaks')
    q.listen(0.7)
    check('an address where it broke off is asked step by step', q.has('login', 2) and not q.has('config'))
    q.step_by_step()
    check('and gets in like that', q.listen(8, ('play', CHUNK)))
    bye(q)
    bye(w)
    print('all right' if not check.bad else f'{check.bad} wrong')
    sys.exit(bool(check.bad))


main()
