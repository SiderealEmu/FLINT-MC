# Scripted Java 26.4.1 test of maps against a creative-mode Flint.
#
# Phase 1 (fresh world): using an empty map makes map 0 (the empty map stays in creative)
# with the cartography sound; holding it brings map_item_data with the drawn terrain and
# the player's marker; using the map on a banner marks it; the cartography table (menu 24)
# copies a map with an empty map, locks one with a glass pane (a new, locked map), zooms one
# out with paper (a new map, scale 1), refuses to lock or zoom a locked map, and hands its
# inputs back on close; in a crafting table eight paper around a map zoom it out again
# (scale 2) and empty maps copy it.
#
#   python3 tools/map_bot.py <host> <port> <out-dir> 1
#   (stop the server with SIGINT, start it again on the same world)
#   python3 tools/map_bot.py <host> <port> <out-dir> 2
#
# Phase 2: the saved maps come back: the terrain and banner marker of map 0, map 1 locked,
# maps 2 and 3 at scales 1 and 2.
import sys, os, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi, rvi

HOST, PORT, OUT, PHASE = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
ITEM = {'map': 1407, 'filled_map': 1262, 'paper': 1169, 'glass_pane': 498, 'cartography_table': 1535,
        'white_banner': 1442, 'crafting_table': 417, 'stone': 1}
javabot.setup(HOST, PORT, OUT, ITEM)
MAP_ID, POST = 49, 51
CARTO_MENU, CRAFT_MENU = 24, 13
PLAYER, BANNER_WHITE = 0, 10
FILLED, EMPTY, PAPER, GLASS = ITEM['filled_map'], ITEM['map'], ITEM['paper'], ITEM['glass_pane']

maps = []   # (id, scale, locked, decorations [(type, x, y, rot)], patch (w, h, x, y, data) or None)

def comps_of(data, j):
    """Read a stack's component patch, keeping map_id and map_post_processing."""
    out = {}
    add, j = rvi(data, j); rem, j = rvi(data, j)
    for _ in range(add):
        t, j = rvi(data, j)
        if t in (MAP_ID, POST):
            v, j = rvi(data, j); out[t] = v
        else:
            out['other'] = t
            return out, None
    for _ in range(rem):
        t, j = rvi(data, j)
    return out, j

orig = javabot.Client.on_packet

def on_packet(self, pid, data):
    if self.state == 'play' and pid == 53:
        mid, j = rvi(data, 0); scale = data[j]; locked = data[j + 1] != 0; j += 2
        decos = None
        if data[j]:
            j += 1; n, j = rvi(data, j); decos = []
            for _ in range(n):
                t, j = rvi(data, j); dx, dy, rot = struct.unpack('>bbB', data[j:j + 3]); j += 3
                named = data[j]; j += 1
                decos.append((t, dx, dy, rot))
                if named:
                    break   # a named marker (network NBT): not used by this test
        else:
            j += 1
        patch = None
        try:
            w = data[j]; j += 1
            if w:
                h, px, py = data[j], data[j + 1], data[j + 2]; j += 3
                ln, j = rvi(data, j); patch = (w, h, px, py, data[j:j + ln])
        except IndexError:
            pass
        maps.append((mid, scale, locked, decos, patch))
        return
    if self.state == 'play' and pid == 21:
        win, j = rvi(data, 0); sid, j = rvi(data, j); slot = struct.unpack('>h', data[j:j + 2])[0]; j += 2
        cnt, j = rvi(data, j)
        c = {}
        if cnt:
            item, j = rvi(data, j); c, _ = comps_of(data, j)
        else:
            item = 0
        self.state_id = sid
        self.slots[(win, slot)] = (item, cnt)
        self.mcomps[(win, slot)] = c
        self.events.append(('set_slot', win, slot, item, cnt))
        return
    if self.state == 'play' and pid == 19:
        win, j = rvi(data, 0); sid, j = rvi(data, j); n, j = rvi(data, j)
        self.state_id = sid
        for k in range(n):
            self.slots[(win, k)] = (0, 0); self.mcomps[(win, k)] = {}
        for k in range(n):
            cnt, j = rvi(data, j)
            if not cnt:
                continue
            item, j = rvi(data, j); c, j = comps_of(data, j)
            self.slots[(win, k)] = (item, cnt); self.mcomps[(win, k)] = c
            if j is None:
                break
        self.events.append(('set_content', win, n))
        return
    orig(self, pid, data)

javabot.Client.on_packet = on_packet
orig_init = javabot.Client.__init__

def init(self, *args):
    self.mcomps = {}
    orig_init(self, *args)

javabot.Client.__init__ = init

a = join('Carto')
if PHASE == '1':
    SPAWN = [int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)]
    open(f'{OUT}/spawn', 'w').write(' '.join(map(str, SPAWN)))
else:
    SPAWN = list(map(int, open(f'{OUT}/spawn').read().split()))
x, y, z = SPAWN
a.move(x + 0.5, y, z + 0.5); a.pump(0.3)
a.sneak(True)   # place blocks against the tables without opening them

def hold(hot):
    a.send(54, struct.pack('>h', hot)); a.pump(0.1)

def comp(slot, win=None):
    return a.mcomps.get((a.window if win is None else win, slot), {})

def map_packets(mid, since=0):
    return [m for m in maps[since:] if m[0] == mid]

def find_map(mid=None, win=0, lo=9, hi=45):
    """Slots of window `win` holding filled maps (with map id `mid`, if given)."""
    return [s for s in range(lo, hi) if a.slots.get((win, s), (0, 0))[0] == FILLED and (mid is None or comp(s, win).get(MAP_ID) == mid)]

def open_at(pos, menu, what):
    a.sneak(False); a.pump(0.1)
    n = len(a.events)
    a.use_on(*pos); a.pump(0.4)
    a.sneak(True)
    o = [e for e in a.events[n:] if e[0] == 'open_screen']
    expect(bool(o) and o[-1][2] == menu, f'{what} opens (menu {menu}): {[e[2] for e in o]}')

def put_from(src, dst, button=0):
    a.click(src); a.pump(0.12)
    a.click(dst, button); a.pump(0.15)

def sounds(n):
    return [e[1].removeprefix('minecraft:') for e in a.events[n:] if e[0] == 'sound']

def show(mid, hot=1, secs=0.8):
    """Hold a creative copy of map `mid`; its map_item_data packets since joining."""
    a.creative(36 + hot, 'filled_map', 1, [(MAP_ID, vi(mid))]); a.pump(0.15)
    hold(hot)
    a.pump(secs)
    return map_packets(mid)

def painted(p):
    return sum(sum(1 for b in m[4][4] if b) for m in p if m[4])

if PHASE == '1':
    # ---- using an empty map ----
    hold(0)
    a.creative(36, 'map', 1); a.pump(0.15)
    n = len(a.events); m0 = len(maps)
    a.send(67, vi(0) + vi(1) + struct.pack('>ff', 0.0, 0.0)); a.pump(0.5)
    got = find_map()
    expect(len(got) == 1 and comp(got[0], 0).get(MAP_ID) == 0, f'using an empty map gives filled map 0: {[(s, comp(s, 0)) for s in got]}')
    expect(a.slots.get((0, 36)) == (EMPTY, 1), f'creative keeps the empty map: {a.slots.get((0, 36))}')
    expect('ui.cartography_table.take_result' in sounds(n), f'the cartography sound plays: {sounds(n)}')
    M0_SLOT = got[0] if got else 37
    # ---- holding it draws the terrain and shows the player ----
    hold(M0_SLOT - 36); a.pump(1.0)
    p = map_packets(0, m0)
    patches = [m[4] for m in p if m[4]]
    drawn = sum(sum(1 for b in pt[4] if b) for pt in patches)
    players = [d for m in p if m[3] for d in m[3] if d[0] == PLAYER]
    expect(bool(p) and p[0][1] == 0 and not p[0][2], f'map 0 updates arrive (scale 0, unlocked): {len(p)} packets')
    expect(drawn > 1000, f'held map 0 draws the terrain: {drawn} pixels in {len(patches)} patches')
    expect(bool(players), f'map 0 shows the player marker: {players[:1]}')
    # ---- marking a banner ----
    hold(0)
    a.place('white_banner', x + 1, y, z + 1)
    hold(M0_SLOT - 36)
    m0 = len(maps)
    a.use_on(x + 1, y, z + 1); a.pump(0.8)
    banners = [d for m in map_packets(0, m0) if m[3] for d in m[3] if d[0] == BANNER_WHITE]
    expect(bool(banners), f'using map 0 on a white banner marks it: {banners[:1]}')
    # ---- cartography table ----
    T = (x + 2, y, z - 1)
    hold(0)
    a.place('cartography_table', *T)
    open_at(T, CARTO_MENU, 'the cartography table')
    N = 3
    inv = lambda s: s - 9 + N            # player inventory slot (9-44) -> screen slot
    hot = lambda i: N + 27 + i
    # copy: map 0 plus two empty maps
    put_from(inv(M0_SLOT), 0)
    a.creative(38, 'map', 2); a.pump(0.2)   # hotbar 2
    put_from(hot(2), 1)
    expect(a.slot(2)[0] == FILLED and a.slot(2)[1] == 2 and comp(2).get(MAP_ID) == 0 and POST not in comp(2),
           f'map + empty map shows two copies of map 0: {a.slot(2)} {comp(2)}')
    n = len(a.events)
    a.click(2, 0, 1); a.pump(0.4)   # shift-click the result
    copies = find_map(0, a.window, N, N + 36)
    expect(sum(a.slot(s)[1] for s in copies) == 2 and a.slot(0) == (0, 0) and a.slot(1) == (EMPTY, 1),
           f'shift-click takes both copies and uses up one of each input: {[(s, a.slot(s)) for s in copies]} in0={a.slot(0)} in1={a.slot(1)}')
    expect('ui.cartography_table.take_result' in sounds(n), f'taking plays the cartography sound: {sounds(n)}')
    # lock: one copy plus a glass pane
    put_from(1, inv(20))                 # the leftover empty map back to the inventory
    put_from(copies[0], 0, 1)            # right-click: one copy into the map slot
    a.click(copies[0]); a.pump(0.12)     # put the rest back
    a.creative(38, 'glass_pane', 4); a.pump(0.2)
    put_from(hot(2), 1)
    expect(a.slot(2)[0] == FILLED and a.slot(2)[1] == 1 and comp(2).get(MAP_ID) == 0 and comp(2).get(POST) == 0,
           f'map + glass pane shows map 0 marked to lock: {a.slot(2)} {comp(2)}')
    a.click(2); a.pump(0.2)              # take it onto the cursor
    a.click(inv(21)); a.pump(0.3)
    expect(comp(inv(21)).get(MAP_ID) == 1 and POST not in comp(inv(21)), f'the locked map taken is a new map (1): {comp(inv(21))}')
    expect(a.slot(0) == (0, 0) and a.slot(1) == (GLASS, 3), f'locking used one map and one glass pane: {a.slot(0)} {a.slot(1)}')
    # a locked map can be neither locked again nor zoomed out
    put_from(inv(21), 0)
    expect(a.slot(2) == (0, 0), f'a locked map + glass pane gives nothing: {a.slot(2)}')
    put_from(1, inv(22))
    a.creative(38, 'paper', 3); a.pump(0.2)
    put_from(hot(2), 1)
    expect(a.slot(2) == (0, 0), f'a locked map + paper gives nothing: {a.slot(2)}')
    put_from(0, inv(21))
    # zoom out: the other copy plus paper
    put_from(copies[0], 0)
    expect(a.slot(2)[0] == FILLED and comp(2).get(MAP_ID) == 0 and comp(2).get(POST) == 1,
           f'map + paper shows map 0 marked to zoom out: {a.slot(2)} {comp(2)}')
    a.click(2, 0, 1); a.pump(0.4)
    zoomed = [s for s in find_map(None, a.window, N, N + 36) if comp(s).get(MAP_ID) == 2]
    expect(len(zoomed) == 1 and a.slot(1) == (PAPER, 2), f'shift-click takes a new zoomed-out map (2): {zoomed} paper={a.slot(1)}')
    # the leftover paper comes back on close
    a.close(); a.pump(0.4)
    expect(any(a.slots.get((0, s), (0, 0)) == (PAPER, 2) for s in range(9, 45)), 'closing hands the paper back')
    # ---- the new maps' own data ----
    p = show(1, 3)
    expect(bool(p) and p[-1][2], f'map 1 is locked: {[(m[1], m[2]) for m in p[-1:]]}')
    p = show(2, 3, 1.2)
    expect(bool(p) and p[-1][1] == 1 and painted(p) > 1000, f'map 2 has scale 1 and draws when held: {[(m[1], m[2]) for m in p[-1:]]} {painted(p)} pixels')
    # ---- crafting table: eight paper around map 2 zooms it out again ----
    W = (x - 2, y, z - 1)
    hold(0)
    a.place('crafting_table', *W)
    open_at(W, CRAFT_MENU, 'the crafting table')
    N = 10
    inv = lambda s: s - 9 + N
    hot = lambda i: N + 27 + i
    a.creative(38, 'paper', 8); a.pump(0.2)
    a.click(hot(2)); a.pump(0.12)
    for g in [1, 2, 3, 4, 6, 7, 8, 9]:
        a.click(g, 1); a.pump(0.06)
    a.pump(0.2)
    src = find_map(2, a.window, N, N + 36)
    put_from(src[0], 5)
    expect(a.slot(0)[0] == FILLED and comp(0).get(MAP_ID) == 2 and comp(0).get(POST) == 1,
           f'paper around map 2 shows it marked to zoom out: {a.slot(0)} {comp(0)}')
    a.click(0, 0, 1); a.pump(0.4)
    got = find_map(3, a.window, N, N + 36)
    expect(len(got) == 1 and all(a.slot(g) == (0, 0) for g in range(1, 10)), f'taking it gives a new map (3) and uses the grid up: {got}')
    # copying: map 3 and empty maps in two slots (each slot is one copy, whatever its count)
    put_from(got[0], 1)
    a.creative(38, 'map', 2); a.pump(0.2)
    a.click(hot(2)); a.pump(0.12)
    a.click(2, 1); a.pump(0.1)
    a.click(3, 1); a.pump(0.2)
    expect(a.slot(0)[0] == FILLED and a.slot(0)[1] == 3 and comp(0).get(MAP_ID) == 3 and POST not in comp(0),
           f'map 3 + two empty maps makes three copies: {a.slot(0)} {comp(0)}')
    a.click(0, 0, 1); a.pump(0.4)
    copies = sum(a.slot(s)[1] for s in find_map(3, a.window, N, N + 36))
    expect(copies == 3, f'the three copies of map 3 are in the inventory: {copies}')
    a.close(); a.pump(0.3)
    p = show(3, 4, 1.2)
    expect(bool(p) and p[-1][1] == 2 and painted(p) > 1000, f'map 3 has scale 2 and draws when held: {[(m[1], m[2]) for m in p[-1:]]} {painted(p)} pixels')
    a.pump(0.5)
else:
    # ---- phase 2: the saved maps (sent in full when the player joins holding them) ----
    p = show(0)
    banners = [d for m in p if m[3] for d in m[3] if d[0] == BANNER_WHITE]
    expect(painted(p) > 1000, f'map 0 keeps its terrain: {painted(p)} pixels')
    expect(bool(banners), f'map 0 keeps its banner marker: {banners[:1]}')
    p = show(1, 2)
    expect(bool(p) and p[-1][2], f'map 1 is still locked: {[(m[1], m[2]) for m in p[-1:]]}')
    p = show(2, 3)
    expect(bool(p) and p[-1][1] == 1, f'map 2 still has scale 1: {[(m[1], m[2]) for m in p[-1:]]}')
    p = show(3, 4)
    expect(bool(p) and p[-1][1] == 2, f'map 3 still has scale 2: {[(m[1], m[2]) for m in p[-1:]]}')
    # a new map takes the next id
    hold(0)
    a.creative(36, 'map', 1); a.pump(0.15)
    a.send(67, vi(0) + vi(1) + struct.pack('>ff', 0.0, 0.0)); a.pump(0.5)
    expect(bool(find_map(4)), f'the next new map is map 4: {[(s, comp(s, 0)) for s in find_map()]}')
a.pump(0.3)
