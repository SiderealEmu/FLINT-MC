# A Java player in a thread of its own: joins, stands or flies, eats what it is sent.
import os, sys, threading, time, struct, math, random, tempfile
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
import javabot
from javabot import vi

class Bot(javabot.Client):
    def __init__(self, name, port):
        javabot.PORT = port
        super().__init__(name, os.path.join(tempfile.gettempdir(), 'flint_crash_bots'))
        self.gone = None; self.stop = False; self.speed = 0; self.angle = random.random() * 6.3; self.sent = 0
        self.sock.settimeout(0.02)
        threading.Thread(target=self.run, daemon=True).start()
    def run(self):
        try:
            last = 0
            while not self.stop:
                try:
                    d = self.sock.recv(1 << 18)
                    if not d: raise EOFError('closed')
                    self.buf += d
                except TimeoutError: pass
                for pid, data in self.frames():
                    if self.state == 'play' and pid in (47,): continue
                    if pid == 0 and self.state == 'login' or self.state == 'play' and pid == 33: self.kick = data[:300]
                    self.on_packet(pid, data)
                if self.state == 'play' and self.pos and time.time() - last > 0.05:
                    last = time.time()
                    if self.speed:
                        x, y, z = self.pos
                        if random.random() < 0.01: self.angle += random.uniform(-1, 1)
                        self.pos = [x + math.cos(self.angle) * self.speed / 20, y, z + math.sin(self.angle) * self.speed / 20]
                        self.send(30, struct.pack('>dddB', *self.pos, 0))
                    self.send(13)
        except Exception as e:
            self.gone = f'{type(e).__name__} {e}'
        try: self.sock.close()
        except OSError: pass
def names(n): return [f'ct_{i}' for i in range(n)]
