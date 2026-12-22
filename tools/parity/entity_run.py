#!/usr/bin/env python3
"""Run an entity parity scenario over RCON and record, tick by tick, what its probes print.

usage: entity_run.py SCENARIO OUT_TXT [rcon_port] [rcon_password]

The same driver runs against a vanilla server and against Flint (both speak RCON and know
`tick freeze` / `tick step`), so the two outputs can be compared with entity_diff.py. The
server needs a flat world, RCON on, and no pause when empty.

Scenario lines (`#` starts a comment):
  area X0 Z0 X1 Z1     blocks kept loaded and ticking (forceload) while the scenario runs
  cmd COMMAND          run a command now
  probe NAME COMMAND   a command whose answer is recorded after every stepped tick
  step N               run N game ticks, one at a time
  wait SECONDS         let the server work (load or generate chunks) between two ticks
Probe answers are recorded as `TICK NAME ANSWER`, the answer cut down to what follows
"entity data: " (or "block data: ") when the command is a `data get`.
"""
import socket, struct, sys, time


class Rcon:
    def __init__(self, port, password):
        self.s = socket.create_connection(("127.0.0.1", port))
        self.id = 0
        self.cmd(password, kind=3)

    def cmd(self, text, kind=2):
        self.id += 1
        body = text.encode() + b"\0\0"
        self.s.sendall(struct.pack("<iii", len(body) + 8, self.id, kind) + body)
        n = struct.unpack("<i", self._read(4))[0]
        data = self._read(n)
        if struct.unpack("<i", data[:4])[0] == -1:
            raise RuntimeError("rcon auth failed")
        return data[8:-2].decode(errors="replace")

    def _read(self, n):
        b = b""
        while len(b) < n:
            c = self.s.recv(n - len(b))
            if not c:
                raise RuntimeError("rcon closed")
            b += c
        return b


def answer(text):
    for mark in ("entity data: ", "block data: "):
        if mark in text:
            return text.split(mark, 1)[1]
    return text


def main():
    scen, out = sys.argv[1], sys.argv[2]
    port = int(sys.argv[3]) if len(sys.argv) > 3 else 25575
    pw = sys.argv[4] if len(sys.argv) > 4 else "parity"
    r = Rcon(port, pw)

    def gametime():
        return int(next(w for w in r.cmd("time query gametime").split() if w.isdigit()))

    r.cmd("tick freeze")
    r.cmd("gamerule random_tick_speed 0")
    probes, lines, tick, areas = [], [], 0, []
    for line in open(scen):
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        w = line.split(None, 1)
        if w[0] == "area":
            a = w[1].split()
            areas.append(" ".join(a))
            r.cmd("forceload add " + " ".join(a))
            time.sleep(1.0)
        elif w[0] == "cmd":
            res = r.cmd(w[1])
            lines.append("%d > %s" % (tick, res.strip()))
        elif w[0] == "probe":
            name, command = w[1].split(None, 1)
            probes.append((name, command))
        elif w[0] == "wait":
            time.sleep(float(w[1]))
        elif w[0] == "step":
            for _ in range(int(w[1])):
                before = gametime()
                r.cmd("tick step 1")
                for _ in range(200):
                    time.sleep(0.02)
                    if gametime() > before:
                        break
                # The step is over once the game time moved; give the tick its tail.
                time.sleep(0.03)
                tick += 1
                for name, command in probes:
                    lines.append("%d %s %s" % (tick, name, answer(r.cmd(command)).strip()))
        else:
            raise ValueError(line)
    for a in areas:
        r.cmd("forceload remove " + a)
    r.cmd("tick unfreeze")
    with open(out, "w") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
