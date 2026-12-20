# Java check of TNT and explosions against a survival-mode Flint: flint and steel on TNT
# makes a primed tnt entity (fuse 80 in its entity data, the primed sound), it explodes 80
# ticks later with a well-formed explode packet (every byte read: centre, radius 4, block
# count, explosion_emitter, entity.generic.explode, the poof and smoke block particles),
# the crater arrives as block updates, the player nearby is hurt and knocked back with
# add_entity_motion, a redstone block lights TNT, TNT in the blast lights with a short fuse,
# and with tnt_explodes off the TNT stays and the disabled notice shows.
#
# The server runs in survival, offline mode, on a flat world, with ops.json naming TntOp:
#   python3 tools/tnt_bot.py ops > <server folder>/ops.json
#   python3 tools/tnt_bot.py host port outdir
import sys, os, json, struct, hashlib, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import rvi, st, expect

ADD_ENTITY, ADD_ENTITY_MOTION, EXPLODE, SET_ENTITY_DATA, SYSTEM_CHAT = 1, 2, 37, 102, 125
TNT_TYPE = 138
EXPLOSION, EXPLOSION_EMITTER, POOF, SMOKE = 30, 29, 69, 72

def offline_uuid(name):
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + name.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    return str(uuid.UUID(bytes=bytes(h)))

def parse_explode(d):
    """ClientboundExplodePacket, field by field; None when a byte is left over or missing."""
    try:
        cx, cy, cz, r = struct.unpack('>dddf', d[:28]); j = 28
        n = struct.unpack('>i', d[j:j+4])[0]; j += 4
        particle = None
        if d[j]:
            particle, j = rvi(d, j + 1)   # explosion particles carry no options
        else:
            j += 1
        sound = None
        if d[j]:
            h, j = rvi(d, j + 1)
            if h == 0:
                k, j = rvi(d, j); sound = d[j:j+k].decode(); j += k
                if d[j]: j += 5
                else: j += 1
            else:
                sound = h - 1
        else:
            j += 1
        count, j = rvi(d, j); parts = []
        for _ in range(count):
            p, j = rvi(d, j)
            scale, speed = struct.unpack('>ff', d[j:j+8]); j += 8
            w, j = rvi(d, j)
            parts.append((p, scale, speed, w))
        if j != len(d):
            return None
        return dict(center=(cx, cy, cz), radius=r, blocks=n, particle=particle, sound=sound, parts=parts)
    except (IndexError, struct.error):
        return None

class Bot(javabot.Client):
    def __init__(self, name, out):
        super().__init__(name, out)
        self.tnt = []        # (id, x, y, z)
        self.fuses = {}      # entity id -> fuse from entity data
        self.explosions = []
        self.motion = []     # add_entity_motion for this player: (id, raw bytes)
        self.overlays = []

    def on_packet(self, pid, data):
        if self.state == 'play':
            if pid == ADD_ENTITY:
                eid, j = rvi(data, 0); j += 16; ty, j = rvi(data, j)
                if ty == TNT_TYPE:
                    x, y, z = struct.unpack('>ddd', data[j:j+24])
                    self.tnt.append((eid, x, y, z))
            elif pid == SET_ENTITY_DATA:
                eid, j = rvi(data, 0)
                while data[j] != 0xff:
                    idx = data[j]; ty, j = rvi(data, j + 1)
                    if ty in (1, 14):   # VarInt, block state
                        v, j = rvi(data, j)
                        if idx == 8 and ty == 1: self.fuses[eid] = v
                    else:
                        break
            elif pid == EXPLODE:
                self.explosions.append(parse_explode(data))
            elif pid == ADD_ENTITY_MOTION:
                eid, j = rvi(data, 0)
                self.motion.append((eid, data[j:]))
            elif pid == SYSTEM_CHAT:
                if data[-1] == 1 and b'block.minecraft.tnt.disabled' in data:
                    self.overlays.append(data)
        super().on_packet(pid, data)

    def run(self, cmd, secs=0.3):
        self.send(7, st(cmd))
        self.pump(secs)

    def updates_at(self, p):
        return [e[2] for e in self.events if e[0] == 'block_update' and tuple(e[1]) == tuple(p)]

    def removed(self):
        return [i for e in self.events if e[0] == 'remove' for i in e[1]]

    def sound_names(self):
        return [e[1] for e in self.events if e[0] == 'sound']

def main():
    if sys.argv[1] == 'ops':
        print(json.dumps([{'uuid': offline_uuid('TntOp'), 'name': 'TntOp', 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, {})
    a = Bot('TntOp', f'{out}/TntOp')
    for _ in range(100):
        a.pump(0.05)
        if a.pos and a.id: break
    a.pump(3.2)   # spawn protection
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    X, Z = x + 6, z
    a.run('gamerule natural_health_regeneration false')
    a.run('difficulty normal')
    a.run(f'fill {X-6} {y} {Z-6} {X+16} {y+6} {Z+6} air')

    # ---- flint and steel lights TNT ----
    a.run(f'setblock {X} {y} {Z} tnt')
    a.run('give TntOp flint_and_steel', 0.4)
    a.move(X - 4.5, y, Z + 0.5); a.pump(0.2)
    a.events.clear(); a.tnt.clear(); a.fuses.clear(); a.explosions.clear(); a.motion.clear()
    a.use_on(X, y, Z, 1); a.pump(0.4)
    expect(a.updates_at((X, y, Z))[-1:] == [0], f'flint and steel turns the TNT block into air ({a.updates_at((X, y, Z))})')
    t = [e for e in a.tnt if abs(e[1] - (X + 0.5)) < 0.01 and abs(e[2] - y) < 0.01]
    expect(t and a.fuses.get(t[0][0]) == 80, f'a primed tnt entity spawns with an 80 tick fuse ({a.tnt}, fuses {a.fuses})')
    expect('minecraft:entity.tnt.primed' in a.sound_names(), f'with the primed sound ({a.sound_names()})')
    hp0 = a.health
    a.pump(4.3)
    ex = [e for e in a.explosions if e]
    expect(len(a.explosions) == 1 and ex, f'one explode packet, every byte read ({len(a.explosions)} packets, parsed {ex})')
    if ex:
        e = ex[0]
        c = e['center']
        expect(abs(c[0] - (X + 0.5)) < 0.3 and abs(c[2] - (Z + 0.5)) < 0.3 and y - 0.1 < c[1] < y + 1.0 and e['radius'] == 4.0,
               f'at the TNT with radius 4 ({c}, {e["radius"]})')
        expect(e['particle'] == EXPLOSION_EMITTER and e['sound'] == 'minecraft:entity.generic.explode', f'emitter particle and explode sound ({e["particle"]}, {e["sound"]})')
        expect([(p[0], p[1], p[3]) for p in e['parts']] == [(POOF, 0.5, 1), (SMOKE, 1.0, 1)], f'poof and smoke block particles ({e["parts"]})')
        broken = [ev for ev in a.events if ev[0] == 'block_update' and ev[2] == 0]
        expect(e['blocks'] > 0 and len(broken) >= 10, f'the crater comes as block updates ({e["blocks"]} blocks hit, {len(broken)} turned to air)')
    expect(t and t[0][0] in a.removed(), 'the tnt entity goes')
    expect(a.health is not None and hp0 is not None and 0 < a.health < hp0, f'the player 5 blocks away is hurt (and lives) ({hp0} -> {a.health})')
    mine = [m for m in a.motion if m[0] == a.id]
    expect(mine and mine[0][1][0] != 0, f'and knocked back with add_entity_motion ({a.motion})')

    # ---- redstone lights TNT; TNT in the blast gets a short fuse ----
    R = X + 10
    a.run(f'fill {R-3} {y-1} {Z-3} {R+3} {y-1} {Z+3} obsidian')
    a.run(f'setblock {R} {y} {Z} tnt')
    a.run(f'setblock {R+2} {y} {Z} tnt')
    a.move(R - 7.5, y, Z + 0.5); a.pump(0.2)
    a.events.clear(); a.tnt.clear(); a.fuses.clear(); a.explosions.clear()
    a.run(f'setblock {R-1} {y} {Z} redstone_block', 0.4)
    first = [e for e in a.tnt if abs(e[1] - (R + 0.5)) < 0.01]
    expect(first and a.updates_at((R, y, Z))[-1:] == [0], f'a redstone block lights the TNT next to it ({a.tnt})')
    a.pump(4.3)
    second = [e for e in a.tnt if abs(e[1] - (R + 2.5)) < 0.01]
    fuse = a.fuses.get(second[0][0]) if second else None
    expect(second and fuse is not None and 10 <= fuse <= 29, f'the TNT in the blast lights with a short fuse ({fuse})')
    a.pump(1.8)
    expect(len([e for e in a.explosions if e]) == 2, f'and goes off too ({len(a.explosions)} explosions)')

    # ---- tnt_explodes off ----
    a.run('gamerule tnt_explodes false')
    a.run(f'setblock {X} {y} {Z+4} tnt')
    a.move(X - 4.5, y, Z + 4.5); a.pump(0.2)
    a.events.clear(); a.tnt.clear(); a.overlays.clear()
    a.use_on(X, y, Z + 4, 1); a.pump(0.5)
    # Vanilla resends the clicked block after every click: an update is fine, air is not.
    expect(not a.tnt and 0 not in a.updates_at((X, y, Z + 4)), 'with tnt_explodes off the TNT stays a block')
    expect(a.overlays, 'and the "TNT explosions are disabled" notice shows above the hotbar')
    a.run('gamerule tnt_explodes true')
    a.run(f'setblock {X} {y+1} {Z+4} air')
    a.run('gamerule natural_health_regeneration true')
    a.run('difficulty easy')
    print('done')

if __name__ == '__main__':
    main()
