# Java check of falling blocks and dripstone against a survival-mode Flint: sand set in the
# air falls as a falling_block entity (spawn data = the sand's block state) and lands as a
# block, sand breaks on a torch into an item, concrete powder sets in water, an anvil hurts
# the player it lands on (with its landing sound), a stalactite whose ceiling goes falls and
# shatters with the dripstone landing sound, and water dripping through dripstone fills a
# cauldron.
#
# The server runs in survival, offline mode, on a flat world, with ops.json naming FallOp:
#   python3 tools/falling_bot.py ops > <server folder>/ops.json
#   python3 tools/falling_bot.py host port outdir
import sys, os, json, struct, hashlib, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import rvi, st, expect

ADD_ENTITY = 1

def offline_uuid(name):
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + name.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    return str(uuid.UUID(bytes=bytes(h)))

class Bot(javabot.Client):
    def __init__(self, name, out):
        super().__init__(name, out)
        self.spawns = []   # (entity id, type, x, y, z, spawn data) for zero-velocity spawns

    def on_packet(self, pid, data):
        if self.state == 'play' and pid == ADD_ENTITY:
            eid, j = rvi(data, 0); j += 16; ty, j = rvi(data, j)
            x, y, z = struct.unpack('>ddd', data[j:j+24]); j += 24
            if data[j] == 0:        # LpVec3 zero: one byte
                j += 1 + 3
                d, _ = rvi(data, j)
                self.spawns.append((eid, ty, x, y, z, d))
        super().on_packet(pid, data)

    def run(self, cmd, secs=0.3):
        self.send(7, st(cmd))
        self.pump(secs)

    def updates_at(self, p):
        return [e[2] for e in self.events if e[0] == 'block_update' and tuple(e[1]) == tuple(p)]

    def removed(self):
        return [i for e in self.events if e[0] == 'remove' for i in e[1]]

    def level_events(self, ev):
        return [e for e in self.events if e[0] == 'level_event' and e[1] == ev]

def main():
    if sys.argv[1] == 'ops':
        print(json.dumps([{'uuid': offline_uuid('FallOp'), 'name': 'FallOp', 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, {})
    a = Bot('FallOp', f'{out}/FallOp')
    for _ in range(100):
        a.pump(0.05)
        if a.pos and a.id: break
    a.pump(3.2)   # spawn protection
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    X, Z = x + 4, z + 4
    a.run('gamerule natural_health_regeneration false')
    a.run(f'fill {X-1} {y} {Z-1} {X+8} {y+12} {Z+1} air')

    # ---- sand falls and lands ----
    a.events.clear(); a.spawns.clear()
    a.run(f'setblock {X} {y+8} {Z} sand', 0.4)
    sand = a.updates_at((X, y + 8, Z))
    falls = [s for s in a.spawns if abs(s[2] - (X + 0.5)) < 0.01 and abs(s[3] - (y + 8)) < 0.01]
    expect(sand and falls and falls[0][5] == sand[0], f'sand in the air falls as an entity showing it (spawn data {[f[5] for f in falls]}, sand {sand})')
    expect(a.updates_at((X, y + 8, Z))[-1:] == [0], f'and leaves air behind ({a.updates_at((X, y + 8, Z))})')
    a.pump(1.6)
    expect(sand and a.updates_at((X, y, Z)) == sand[:1], f'it lands on the ground as sand ({a.updates_at((X, y, Z))})')
    expect(falls and falls[0][0] in a.removed(), 'and the falling entity goes')

    # ---- sand breaks on a torch ----
    a.run(f'setblock {X+2} {y} {Z} torch')
    a.events.clear(); a.spawns.clear()
    a.run(f'setblock {X+2} {y+5} {Z} sand', 2.0)
    items = [e for e in a.events if e[0] == 'add_entity' and e[1] not in [s[0] for s in a.spawns if s[2] == X + 2.5]]
    expect(not a.updates_at((X + 2, y, Z)) and items, f'sand breaks on a torch and drops an item ({len(items)} new entities)')

    # ---- concrete powder in water ----
    a.run(f'setblock {X+4} {y-1} {Z} water')
    a.events.clear()
    a.run(f'setblock {X+4} {y+5} {Z} red_concrete_powder', 0.3)
    powder = a.updates_at((X + 4, y + 5, Z))[:1]
    a.pump(1.5)
    got = a.updates_at((X + 4, y - 1, Z))
    expect(got and powder and got[-1] != powder[0], f'concrete powder sets in the water it lands in ({got}, powder {powder})')

    # ---- an anvil hurts the player under it ----
    a.move(X + 6.5, y, Z + 0.5); a.pump(0.3)
    a.events.clear()
    a.run(f'setblock {X+6} {y+5} {Z} anvil', 2.0)
    hp = [e[1] for e in a.events if e[0] == 'health']
    expect(hp and min(hp) <= 12, f'a falling anvil hurts the player it lands on: health {hp}')
    expect(a.level_events(1031), 'with the anvil landing sound')
    a.move(X - 2.5, y, Z + 0.5); a.pump(0.3)

    # ---- a stalactite falls and shatters ----
    S = X + 8
    a.run(f'setblock {S} {y+6} {Z} stone')
    a.run(f'setblock {S} {y+5} {Z} pointed_dripstone[vertical_direction=down,thickness=frustum]')
    a.run(f'setblock {S} {y+4} {Z} pointed_dripstone[vertical_direction=down,thickness=tip]')
    a.events.clear()
    a.run(f'setblock {S} {y+6} {Z} air', 1.5)
    expect(a.level_events(1045), f'a falling stalactite shatters with the dripstone landing sound ({[e[1] for e in a.events if e[0] == "level_event"]})')
    expect(not a.updates_at((S, y, Z)), 'and does not stand on the floor')

    # ---- water drips through dripstone into a cauldron ----
    C = X + 2; CZ = Z + 3
    a.run(f'fill {C-1} {y} {CZ-1} {C+1} {y+8} {CZ+1} air')
    a.run(f'setblock {C} {y+7} {CZ} water')
    for d in ((1, 0), (-1, 0), (0, 1), (0, -1)):
        a.run(f'setblock {C+d[0]} {y+7} {CZ+d[1]} stone', 0.05)
    a.run(f'setblock {C} {y+6} {CZ} dripstone_block')
    a.run(f'setblock {C} {y+5} {CZ} pointed_dripstone[vertical_direction=down,thickness=tip]')
    a.run(f'setblock {C} {y} {CZ} cauldron')
    a.events.clear()
    a.run('gamerule random_tick_speed 400', 0.1)
    for _ in range(40):
        a.pump(0.5)
        if a.updates_at((C, y, CZ)):
            break
    a.run('gamerule random_tick_speed 3')
    expect(a.updates_at((C, y, CZ)) and a.level_events(1047), f'water drips into the cauldron below ({a.updates_at((C, y, CZ))})')
    a.run('gamerule natural_health_regeneration true')
    print('done')

if __name__ == '__main__':
    main()
