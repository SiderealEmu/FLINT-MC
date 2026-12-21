# Java check of conduits against Flint (or a vanilla server: the checks pass on both). A
# conduit standing in water with a ring of sixteen prismarine blocks wakes up within two
# seconds, hums, and gives a player in the rain Conduit Power; with the whole frame of
# forty-two it hunts a monster in the rain within eight blocks (its target is sent with the
# block entity, the mob is hurt every two seconds); a frame missing a block lets the target
# go, and a conduit out of water goes to sleep.
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming Diver:
#   python3 tools/conduit_bot.py ops > <server folder>/ops.json
#   python3 tools/conduit_bot.py host port outdir
import sys, os, struct, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, rvi
from interactbot import Bot, ITEM, ENTITY, ops_json

CONDUIT_POWER = 28      # mob_effect registry id

class Diver(Bot):
    """Also reads effects given to the player, damage done to entities and the UUIDs of
    entities that appear."""
    def __init__(self, name, out):
        self.uuids = {}
        super().__init__(name, out)

    def extra(self, pid, data):
        super().extra(pid, data)
        if pid == 136:
            eid, j = rvi(data, 0); eff, j = rvi(data, j); amp, j = rvi(data, j); dur, j = rvi(data, j)
            self.events.append(('effect', eid, eff, amp, dur, data[j]))
        elif pid == 26:
            eid, j = rvi(data, 0)
            self.events.append(('damage', eid))
        elif pid == 1:
            eid, j = rvi(data, 0)
            self.uuids[eid] = uuid.UUID(bytes=data[j:j + 16])

def main():
    if sys.argv[1] == 'ops':
        print(ops_json('Diver'))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, ITEM)
    a = Diver('Diver', f'{out}/Diver').join()
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    cx, cy, cz = x + 6, y + 2, z      # the conduit: water rests on a floor of glass at y
    a.run('weather clear')
    a.run(f'fill {x-4} {y} {z-8} {x+14} {y+6} {z+8} air')
    a.run('kill @e[type=!player]')
    a.run('difficulty easy')
    a.move(x + 0.5, y, z + 0.5); a.pump(0.3)

    def put(dx, dy, dz, block):
        a.run(f'setblock {cx+dx} {cy+dy} {cz+dz} {block}', 0.05)

    def ring(plane, block):
        for p in range(-2, 3):
            for q in range(-2, 3):
                if abs(p) == 2 or abs(q) == 2:
                    put(*(plane(p, q)), block)

    a.run(f'fill {cx-2} {cy-2} {cz-2} {cx+2} {cy+1} {cz+2} glass')
    a.run(f'fill {cx-1} {cy-1} {cz-1} {cx+1} {cy+1} {cz+1} water')
    ring(lambda p, q: (p, 0, q), 'prismarine')
    a.pump(0.3)

    def heard(name, secs):
        return a.wait(lambda: a.heard(name), secs)

    def effects():
        return [e for e in a.events if e[0] == 'effect' and e[1] == a.id and e[2] == CONDUIT_POWER]

    def conduit_entity():
        return a.entity((cx, cy, cz))

    # =================== waking up ===================
    a.fresh()
    put(0, 0, 0, 'conduit[waterlogged=true]')
    a.pump(0.3)
    got = conduit_entity()
    expect(got is not None and got[0] == 'conduit' and got[1] == {}, f'a new conduit is sent with its (empty) block entity: {got}')
    woke = heard('block.conduit.activate', 2.6)
    expect(woke, 'within two seconds the conduit in water with a ring of sixteen wakes up, and is heard')
    expect(heard('block.conduit.ambient.short', 0.3), '  the short hum starts with it')
    expect(heard('block.conduit.ambient', 4.2), '  and the long hum comes every four seconds')
    expect(not effects(), f'a player out of the water and the rain gets no power: {effects()}')

    # =================== the power ===================
    a.fresh()
    a.run('weather rain')
    got = a.wait(effects, 3.0)
    e = got[0] if got else None
    expect(e is not None and e[3:5] == (0, 260), f'a player in the rain gets Conduit Power for thirteen seconds: {e}')
    expect(e is not None and e[5] & 7 == 7, f'  ambient, with particles and its icon: {e and e[5]}')
    a.fresh()
    a.wait(effects, 2.5)
    expect(len(effects()) == 1, f'  renewed every two seconds: {len(effects())}')

    # =================== the hunt ===================
    ring(lambda p, q: (0, p, q), 'dark_prismarine')
    ring(lambda p, q: (p, q, 0), 'sea_lantern')
    a.fresh()
    a.run(f'summon zombie {cx+4}.5 {y} {cz+3}.5 {{NoAI:1b,PersistenceRequired:1b}}', 0.4)
    zombie = next((e[1] for e in a.events if e[0] == 'add_entity' and e[2] == ENTITY['zombie']), None)
    expect(zombie is not None, 'a zombie stands in the rain five blocks from the conduit')

    def target_sent():
        got = conduit_entity()
        return got and got[1].get('Target')

    t = a.wait(target_sent, 2.6)
    want = a.uuids.get(zombie)
    ints = list(struct.unpack('>iiii', want.bytes)) if want else None
    expect(t is not None and list(t) == ints, f'with the whole frame it hunts the zombie: its UUID goes out with the block entity: {t} {ints}')
    expect(a.heard('block.conduit.attack.target'), '  the attack is heard')
    expect(any(e[0] == 'damage' and e[1] == zombie for e in a.events), '  and the zombie is hurt')
    a.fresh()
    hit = a.wait(lambda: any(e[0] == 'damage' and e[1] == zombie for e in a.events), 2.5)
    expect(hit and conduit_entity() is None, '  again two seconds later, the target unchanged (nothing new is sent)')
    a.run(f'data get entity @e[type=zombie,limit=1] Health', 0.3)
    hp = [c for c in a.chat if 'commands.data.entity.query' in c]
    hp = float(hp[-1].split()[-1].rstrip('f')) if hp else None
    expect(hp is not None and hp <= 12.0, f'  four health a hit: {hp}')
    a.fresh()
    put(0, 2, 0, 'glass')       # forty-one: still awake, but it no longer hunts
    gone = a.wait(lambda: (lambda g: g is not None and 'Target' not in g[1])(conduit_entity()), 2.6)
    expect(gone, f'with a frame block missing it lets the zombie go: {conduit_entity()}')
    expect(not a.heard('block.conduit.deactivate'), '  but stays awake')

    # =================== falling asleep ===================
    a.fresh()
    put(1, 1, 1, 'glass')
    expect(heard('block.conduit.deactivate', 2.6), 'with a block of its water gone it goes to sleep, and is heard')
    a.run('weather clear')
    a.run('kill @e[type=zombie]')
    print('done')

if __name__ == "__main__":
    main()
