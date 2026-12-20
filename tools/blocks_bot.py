# Java check of the remaining block mechanics against a survival-mode Flint. Scaffolding:
# placed on the ground it stands at distance 0, clicking its side builds on top, clicking
# its top builds outwards with growing distance, and breaking the base brings the whole
# structure down as items. Turtle eggs: mining a block of three leaves two, with the egg
# break sound and no drop.
#
# The server runs in survival, offline mode, on a flat world, with ops.json naming BlockOp:
#   python3 tools/blocks_bot.py ops > <server folder>/ops.json
#   python3 tools/blocks_bot.py host port outdir
import sys, os, json, hashlib, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import st, expect

def offline_uuid(name):
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + name.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    return str(uuid.UUID(bytes=bytes(h)))

def states(name):
    """Vanilla block states by property dict, from the blocks report."""
    path = os.environ.get('VANILLA_BLOCKS', '/tmp/gen/out/reports/blocks.json')
    b = json.load(open(path))['minecraft:' + name]
    return {s['id']: s.get('properties', {}) for s in b['states']}

class Bot(javabot.Client):
    def run(self, cmd, secs=0.3):
        self.send(7, st(cmd))
        self.pump(secs)

    def last_at(self, p):
        u = [e[2] for e in self.events if e[0] == 'block_update' and tuple(e[1]) == tuple(p)]
        return u[-1] if u else None

def main():
    if sys.argv[1] == 'ops':
        print(json.dumps([{'uuid': offline_uuid('BlockOp'), 'name': 'BlockOp', 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, {})
    a = Bot('BlockOp', f'{out}/BlockOp')
    for _ in range(100):
        a.pump(0.05)
        if a.pos and a.id: break
    a.pump(3.2)   # spawn protection
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    X, Z = x + 3, z
    scaf = states('scaffolding')
    props = lambda s: scaf.get(s, {})
    a.run(f'fill {X-2} {y} {Z-2} {X+8} {y+6} {Z+2} air')
    a.run('give BlockOp scaffolding 64', 0.4)
    a.move(X - 1.5, y, Z + 0.5); a.pump(0.2)

    # ---- scaffolding ----
    a.events.clear()
    a.use_on(X, y - 1, Z, 1); a.pump(0.3)
    p0 = props(a.last_at((X, y, Z)))
    expect(p0.get('distance') == '0' and p0.get('bottom') == 'false', f'scaffolding on the ground stands at distance 0 ({p0})')
    a.use_on(X, y, Z, 4); a.pump(0.3)        # west face
    a.use_on(X, y, Z, 4); a.pump(0.3)
    p2 = props(a.last_at((X, y + 2, Z)))
    expect(p2.get('distance') == '0', f'clicking its side builds on top of the column ({p2})')
    a.look(-90, 0); a.pump(0.1)             # facing east, +x
    for _ in range(3):
        a.use_on(X, y + 2, Z, 1); a.pump(0.3)
    arm = [props(a.last_at((X + i, y + 2, Z))).get('distance') for i in (1, 2, 3)]
    expect(arm == ['1', '2', '3'], f'clicking its top builds outwards, one further each time ({arm})')
    a.events.clear()
    a.dig(X, y, Z); a.pump(1.5)
    gone = [a.last_at((X, y + i, Z)) for i in range(3)] + [a.last_at((X + i, y + 2, Z)) for i in (1, 2, 3)]
    items = [e for e in a.events if e[0] == 'add_entity']
    expect(all(g == 0 for g in gone) and len(items) >= 5, f'breaking the base brings it all down as items ({gone}, {len(items)} items)')

    # ---- turtle eggs ----
    eggs = states('turtle_egg')
    E = (X, y, Z + 2)
    a.run(f'setblock {E[0]} {E[1]} {E[2]} turtle_egg[eggs=3]')
    a.move(X - 1.5, y, Z + 2.5); a.pump(0.3)
    a.events.clear()
    a.dig(*E); a.pump(0.9)
    a.dig_seq += 1
    a.send(41, javabot.vi(3) + javabot.pos_long(*E) + bytes([1]) + javabot.vi(a.dig_seq)); a.pump(0.5)
    left = eggs.get(a.last_at(E), {})
    sounds = [e[1] for e in a.events if e[0] == 'sound']
    items = [e for e in a.events if e[0] == 'add_entity']
    expect(left.get('eggs') == '2', f'mining three turtle eggs leaves two ({left})')
    expect('minecraft:block.turtle_egg.break' in sounds and not items, f'with the egg break sound and no drop ({sounds}, {len(items)} items)')
    print('done')

if __name__ == '__main__':
    main()
