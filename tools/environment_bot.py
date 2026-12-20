# Java check of what the world does to players, against a survival-mode Flint: lava burns
# and sets the player alight (entity data bit 0 on fire), burning goes on out of the lava,
# water puts it out, breath runs down under water (entity data 1) and comes back, powder
# snow freezes (entity data 7), cactus pricks and a block at head height suffocates.
#
# The server runs in survival, offline mode, on a flat world, with ops.json naming EnvOp:
#   python3 tools/environment_bot.py ops > <server folder>/ops.json
#   python3 tools/environment_bot.py host port outdir
import sys, os, json, struct, hashlib, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import rvi, st, expect

def offline_uuid(name):
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + name.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    return str(uuid.UUID(bytes=bytes(h)))

SET_ENTITY_DATA = 102

class Bot(javabot.Client):
    def __init__(self, name, out):
        super().__init__(name, out)
        self.meta = []   # (index, value) for the player's own entity, in order

    def on_packet(self, pid, data):
        if self.state == 'play' and pid == SET_ENTITY_DATA and self.id is not None:
            eid, j = rvi(data, 0)
            if eid == self.id:
                while j < len(data) and data[j] != 0xff:
                    idx = data[j]; ty, j = rvi(data, j + 1)
                    if ty == 0:      # byte
                        self.meta.append((idx, data[j])); j += 1
                    elif ty == 1:    # varint
                        v, j = rvi(data, j); self.meta.append((idx, v))
                    elif ty == 3:    # float
                        self.meta.append((idx, struct.unpack('>f', data[j:j+4])[0])); j += 4
                    elif ty == 8:    # boolean
                        self.meta.append((idx, data[j])); j += 1
                    else:
                        break        # particles and the rest: not needed here
        super().on_packet(pid, data)

    def run(self, cmd, secs=0.3):
        self.send(7, st(cmd))
        self.pump(secs)

    def values(self, idx):
        return [v for i, v in self.meta if i == idx]

def main():
    if sys.argv[1] == 'ops':
        print(json.dumps([{'uuid': offline_uuid('EnvOp'), 'name': 'EnvOp', 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, {})
    a = Bot('EnvOp', f'{out}/EnvOp')
    for _ in range(100):
        a.pump(0.05)
        if a.pos and a.id: break
    a.pump(3.2)   # spawn protection
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    X, Z = x + 3, z + 3     # the test cell
    a.run('gamerule natural_health_regeneration false')
    a.run(f'fill {X-1} {y} {Z-1} {X+1} {y+3} {Z+1} air')

    # ---- lava ----
    a.run(f'setblock {X} {y} {Z} lava')
    a.meta.clear(); a.events.clear()
    a.move(X + 0.5, y, Z + 0.5); a.pump(0.4)
    hp = [e[1] for e in a.events if e[0] == 'health']
    flags = a.values(0)
    expect(hp and min(hp) <= 16, f'lava hurts (4 damage): health {hp[:5]}')
    expect(any(f & 1 for f in flags), f'the player is shown burning (flags {flags[:5]})')
    a.run(f'setblock {X} {y} {Z} air')
    a.move(X + 0.5, y, Z + 0.5)
    start = a.health; a.events.clear()
    a.pump(2.2)
    hp = [start] + [e[1] for e in a.events if e[0] == 'health']
    drops = sum(1 for i in range(1, len(hp)) if hp[i] < hp[i - 1])
    expect(drops >= 2, f'out of the lava the player keeps burning, about once a second: health {hp}')

    # ---- water puts the fire out ----
    a.meta.clear()
    a.run(f'setblock {X} {y} {Z} water', 0.4)
    flags = a.values(0)
    expect(flags and not flags[-1] & 1, f'water puts the fire out (flags {flags})')

    # ---- breath under water ----
    a.run(f'fill {X} {y} {Z} {X} {y+2} {Z} water')
    a.meta.clear()
    a.pump(2.0)
    air = a.values(1)
    expect(air and min(air) < 270 and air == sorted(air, reverse=True), f'breath runs down under water: {air[:3]}..{air[-3:]}')
    a.run(f'fill {X} {y} {Z} {X} {y+2} {Z} air')
    a.meta.clear()
    a.pump(1.0)
    air = a.values(1)
    expect(air and air[-1] == 300, f'breath comes back in the air: {air[-3:]}')

    # ---- powder snow ----
    a.run(f'fill {X} {y} {Z} {X} {y+1} {Z} powder_snow')
    a.meta.clear()
    a.pump(1.5)
    frozen = a.values(7)
    expect(frozen and max(frozen) >= 20, f'powder snow freezes the player: {frozen[-3:]}')
    a.run(f'fill {X} {y} {Z} {X} {y+1} {Z} air')
    a.meta.clear()
    a.pump(1.0)
    frozen = a.values(7)
    expect(frozen and frozen[-1] == 0, f'and the player thaws out of it: {frozen[-3:]}')

    # ---- cactus ----
    a.run(f'setblock {X} {y-1} {Z} sand')
    a.events.clear()
    a.run(f'setblock {X} {y} {Z} cactus', 0.5)
    hp = [e[1] for e in a.events if e[0] == 'health']
    expect(len(hp) >= 1, f'cactus pricks: health {hp}')
    a.run(f'setblock {X} {y} {Z} air')
    a.run(f'setblock {X} {y-1} {Z} grass_block')

    # ---- suffocation ----
    a.events.clear()
    a.run(f'setblock {X} {y+1} {Z} stone', 0.5)
    hp = [e[1] for e in a.events if e[0] == 'health']
    expect(len(hp) >= 1, f'a block at head height suffocates: health {hp}')
    a.run(f'setblock {X} {y+1} {Z} air')
    a.run('gamerule natural_health_regeneration true')
    print('done')

if __name__ == '__main__':
    main()
