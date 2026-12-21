#!/usr/bin/env python3
# Scripted Java 26.4.1 test of minecarts against a creative-mode server on a flat world
# (Flint, or vanilla for comparison): a minecart item sets a cart on the rail it is used on
# and nowhere else; right-clicking gets in (SET_PASSENGERS), holding the forward key rolls
# the cart the way the rider looks, sneaking gets out; a player standing in a cart shoves
# it away; a creative hit removes the cart, survival hits break it into its item; a chest
# cart opens three rows of slots, keeps what is put in and spills it when broken; a hopper
# cart opens a hopper's five slots; a furnace cart takes coal and drives away from whoever
# fed it; a TNT cart set on a live activator rail lights its fuse and blows up; a cart on
# a detector rail switches it on; a dispenser sets its cart on the rail in front of it; an
# operator gives a command block cart its command; a spawner cart makes mobs around itself.
#
# The server needs RCON (the bot sets up blocks and reads entity data through it):
#   python3 tools/minecart_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import os, re, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi, st

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Carter'
ITEM = {'minecart': 989, 'chest_minecart': 990, 'furnace_minecart': 991, 'tnt_minecart': 992, 'hopper_minecart': 993,
        'command_block_minecart': 1439, 'coal': 1033, 'diamond': 1035}
MINECART, CHEST_CART, FURNACE_CART, TNT_CART, HOPPER_CART, COMMAND_CART, ITEM_ENTITY = 88, 25, 58, 139, 67, 29, 74
SPAWNER_CART, PIG = 127, 103
ENTITY_EVENT = 35
SET_PASSENGERS, POSITION_SYNC = 110, 36
SB_INTERACT, SB_ATTACK, SB_PLAYER_INPUT, SB_SET_COMMAND_MINECART = 26, 1, 43, 56
MENU_9X3, MENU_HOPPER = 2, 17
javabot.setup(HOST, PORT, OUT, ITEM)


class Rcon:
    def __init__(self, port, password):
        self.s = socket.create_connection((HOST, port)); self.id = 0
        self.cmd(password, kind=3)

    def cmd(self, text, kind=2):
        self.id += 1
        body = text.encode() + b'\0\0'
        self.s.sendall(struct.pack('<iii', len(body) + 8, self.id, kind) + body)
        n = struct.unpack('<i', self._read(4))[0]
        return self._read(n)[8:-2].decode(errors='replace')

    def _read(self, n):
        b = b''
        while len(b) < n:
            c = self.s.recv(n - len(b))
            if not c: raise EOFError
            b += c
        return b


rcon = Rcon(RPORT, RPASS)
born = {}        # entity id -> the position it appeared at
kinds = {}       # entity id -> entity type
rides = []       # (vehicle, [passengers]) in arrival order
orig = javabot.Client.on_packet


def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; ty, j = javabot.rvi(d, j)
            born[eid] = list(struct.unpack('>ddd', d[j:j+24])); kinds[eid] = ty
        elif pid == SET_PASSENGERS:
            v, j = javabot.rvi(d, 0); n, j = javabot.rvi(d, j); ps = []
            for _ in range(n):
                p, j = javabot.rvi(d, j); ps.append(p)
            rides.append((v, ps))
        elif pid == ENTITY_EVENT:
            self.events.append(('entity_event', struct.unpack('>i', d[:4])[0], d[4]))
    orig(self, pid, d)


javabot.Client.on_packet = on_packet
a = join(NAME)
rcon.cmd(f'op {NAME}')
rcon.cmd(f'gamemode creative {NAME}')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
rcon.cmd(f'fill {x - 2} {y} {z - 12} {x + 40} {y + 6} {z + 12} air')
rcon.cmd(f'fill {x - 2} {y - 1} {z - 12} {x + 40} {y - 1} {z + 12} grass_block')
# No wandering mobs (they push carts and leave drops).
rcon.cmd('gamerule spawn_mobs false')
rcon.cmd('kill @e[type=!player]')
a.pump(0.3)
rcon.cmd('kill @e[type=item]')
rcon.cmd(f'fill {x + 2} {y} {z} {x + 20} {y} {z} rail[shape=east_west]')
a.pump(0.5)
ok = True


def data(sel, path):
    out = rcon.cmd(f'data get entity {sel} {path}')
    return out.split('entity data: ', 1)[1] if 'entity data: ' in out else None


def nums(text):
    return [float(v) for v in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', text or '')]


def of_type(ty, since=0):
    return [e[1] for e in a.events[since:] if e[0] == 'add_entity' and e[2] == ty]


def gone(eid):
    return any(e[0] == 'remove' and eid in e[1] for e in a.events)


def stand(px, pz):
    a.move(px, y, pz); a.pump(0.15)


def interact(eid, sneaking=False):
    a.send(SB_INTERACT, vi(eid) + vi(0) + b'\x00' + (b'\x01' if sneaking else b'\x00')); a.pump(0.4)


def near(p, q, eps=0.02):
    return p is not None and len(p) >= 3 and all(abs(p[i] - q[i]) < eps for i in range(3))


def put_cart(item, ty, bx, bz):
    """Use a cart item on the block at (bx, y, bz); returns the carts that appeared."""
    a.creative(36, item, 1); a.pump(0.2)
    mark = len(a.events)
    a.use_on(bx, y, bz, 1); a.pump(0.5)
    return of_type(ty, mark)


def block_is(bx, by, bz, what):
    return 'passed' in rcon.cmd(f'execute if block {bx} {by} {bz} {what}')


# ---- Placing.
stand(x + 0.5, z + 0.5)
carts = put_cart('minecart', MINECART, x + 3, z)
ok &= expect(len(carts) == 1 and near(born.get(carts[0]), [x + 3.5, y + 0.0625, z + 0.5], 1e-6), f'a minecart item sets a cart on the rail: {[born.get(c) for c in carts]}')
cart = carts[0] if carts else -1
mark = len(a.events)
a.use_on(x + 3, y - 1, z + 2, 1); a.pump(0.5)
ok &= expect(of_type(MINECART, mark) == [], 'no cart where there is no rail')

# ---- Getting in, rolling, getting out.
stand(x + 2.0, z + 0.5)
interact(cart)
ok &= expect((cart, [a.id]) in rides, f'right-clicking the cart seats the player: {rides}')
ppos = nums(data(NAME, 'Pos'))
ok &= expect(near(ppos, [x + 3.5, y + 0.0625 + 0.1875 - 0.6, z + 0.5], 1e-3), f'the player sits low in the cart: {ppos}')
a.look(-90.0, 0.0); a.send(13); a.pump(0.2)
a.send(SB_PLAYER_INPUT, bytes([0x01])); a.send(13)
a.pump(3.0)
a.send(SB_PLAYER_INPUT, bytes([0x00])); a.send(13); a.pump(0.2)
cpos = nums(data('@e[type=minecart,limit=1]', 'Pos'))
ok &= expect(len(cpos) == 3 and x + 3.8 < cpos[0] < x + 12 and abs(cpos[2] - (z + 0.5)) < 1e-6, f'holding forward rolls the cart the way the rider looks: {cpos}')
a.pos = None
a.sneak(True); a.send(13); a.pump(0.5)
a.sneak(False); a.send(13); a.pump(0.3)
ok &= expect(rides[-1] == (cart, []), f'sneaking gets the player out: {rides[-1]}')
ok &= expect(a.pos is not None and abs(a.pos[1] - y) < 0.6, f'the player is set down beside the cart: {a.pos}')

# ---- A player standing in a cart shoves it away.
rcon.cmd('kill @e[type=minecart]'); a.pump(0.3)
rcon.cmd(f'summon minecart {x + 5.5} {y} {z + 0.5}'); a.pump(0.4)
stand(x + 5.2, z + 0.5)
a.pump(1.5)
cpos = nums(data('@e[type=minecart,limit=1]', 'Pos'))
ok &= expect(len(cpos) == 3 and cpos[0] > x + 5.7, f'a player standing in a cart shoves it away: {cpos}')

# ---- Breaking: a creative hit removes it, survival hits break it into its item.
rcon.cmd('kill @e[type=minecart]'); a.pump(0.3)
stand(x + 0.5, z + 0.5)
carts = put_cart('minecart', MINECART, x + 3, z)
cart = carts[0] if carts else -1
mark = len(a.events)
stand(x + 2.0, z + 0.5)
a.send(SB_ATTACK, vi(cart)); a.pump(0.6)
ok &= expect(gone(cart) and of_type(ITEM_ENTITY, mark) == [], 'a creative hit removes the cart and leaves no item')
carts = put_cart('minecart', MINECART, x + 3, z)
cart = carts[0] if carts else -1
rcon.cmd(f'gamemode survival {NAME}'); a.pump(0.3)
# From three blocks away, so the dropped item is not picked up.
stand(x + 0.5, z + 0.5)
hits = 0
while hits < 30 and not gone(cart):
    a.send(SB_ATTACK, vi(cart)); hits += 1; a.pump(0.3)
a.pump(0.3)
drop = data('@e[type=item,limit=1]', 'Item.id')
ok &= expect(gone(cart) and 3 <= hits <= 12 and drop is not None and 'minecraft:minecart' in drop, f'survival hits break the cart into its item: {hits} hits, {drop}')
rcon.cmd(f'gamemode creative {NAME}'); rcon.cmd('kill @e[type=item]'); a.pump(0.4)

# ---- A chest cart: its slots, spilling.
stand(x + 0.5, z + 0.5)
chests = put_cart('chest_minecart', CHEST_CART, x + 3, z)
ok &= expect(len(chests) == 1, f'a chest cart item sets a chest cart: {chests}')
cc = chests[0] if chests else -1
stand(x + 2.0, z + 0.5)
a.creative(36, 'diamond', 3); a.pump(0.2)
n = len(a.opened())
interact(cc)
opened = a.opened()[n:]
ok &= expect(len(opened) == 1 and opened[0][2] == MENU_9X3, f'clicking a chest cart opens three rows: {opened}')
a.click(54); a.pump(0.2); a.click(5); a.pump(0.3)
a.close(); a.pump(0.3)
items = data('@e[type=chest_minecart,limit=1]', 'Items')
ok &= expect(items is not None and 'diamond' in items and 'Slot: 5b' in items and nums(items.split('count:')[1])[0] == 3, f'the chest keeps what is put in: {items}')
# From a few steps back, so the diamonds are not picked up as they fall out.
stand(x + 0.3, z + 0.5)
mark = len(a.events)
a.send(SB_ATTACK, vi(cc)); a.pump(0.6)
spilled = data('@e[type=item,limit=1]', 'Item.id')
ok &= expect(gone(cc) and len(of_type(ITEM_ENTITY, mark)) == 1 and spilled is not None and 'diamond' in spilled, f'a broken chest cart spills its chest: {spilled}')
rcon.cmd('kill @e[type=item]'); a.pump(0.3)

# ---- A hopper cart shows a hopper's slots.
hoppers = put_cart('hopper_minecart', HOPPER_CART, x + 3, z)
hc = hoppers[0] if hoppers else -1
n = len(a.opened())
interact(hc)
opened = a.opened()[n:]
ok &= expect(len(hoppers) == 1 and len(opened) == 1 and opened[0][2] == MENU_HOPPER, f'clicking a hopper cart opens a hopper screen: {opened}')
a.close(); a.pump(0.2)
rcon.cmd('kill @e[type=hopper_minecart]'); a.pump(0.3); rcon.cmd('kill @e[type=item]'); a.pump(0.2)

# ---- A furnace cart burns coal and drives away from whoever fed it.
furnaces = put_cart('furnace_minecart', FURNACE_CART, x + 3, z)
fc = furnaces[0] if furnaces else -1
stand(x + 2.0, z + 0.5)
a.creative(36, 'coal', 1); a.pump(0.2)
interact(fc)
fuel = nums(data('@e[type=furnace_minecart,limit=1]', 'Fuel'))
ok &= expect(len(furnaces) == 1 and len(fuel) == 1 and 3500 < fuel[0] <= 3600, f'coal fuels a furnace cart for three minutes: {fuel}')
a.pump(1.5)
fpos = nums(data('@e[type=furnace_minecart,limit=1]', 'Pos'))
ok &= expect(len(fpos) == 3 and fpos[0] > x + 6, f'the furnace cart drives away from the player: {fpos}')
rcon.cmd('kill @e[type=furnace_minecart]'); a.pump(0.3); rcon.cmd('kill @e[type=item]'); a.pump(0.2)

# ---- A detector rail feels a cart.
rcon.cmd(f'fill {x + 2} {y} {z + 3} {x + 6} {y} {z + 3} rail[shape=east_west]')
rcon.cmd(f'setblock {x + 4} {y} {z + 3} detector_rail[shape=east_west]'); a.pump(0.3)
ok &= expect(block_is(x + 4, y, z + 3, 'detector_rail[powered=false]'), 'an empty detector rail is off')
stand(x + 3.0, z + 2.0)
carts = put_cart('minecart', MINECART, x + 4, z + 3)
ok &= expect(len(carts) == 1 and block_is(x + 4, y, z + 3, 'detector_rail[powered=true]'), 'a cart on a detector rail switches it on')
rcon.cmd('kill @e[type=minecart]'); a.pump(1.5)
ok &= expect(block_is(x + 4, y, z + 3, 'detector_rail[powered=false]'), 'the detector rail goes off again a second after the cart is gone')

# ---- A dispenser sets its cart on the rail in front of it.
mark = len(a.events)
rcon.cmd(f'fill {x + 4} {y} {z + 6} {x + 8} {y} {z + 6} rail[shape=east_west]')
rcon.cmd(f'setblock {x + 3} {y} {z + 6} dispenser[facing=east]{{Items:[{{Slot:0b,id:"minecraft:minecart",count:1}}]}}')
rcon.cmd(f'setblock {x + 3} {y + 1} {z + 6} redstone_block'); a.pump(0.8)
shot = of_type(MINECART, mark)
want = [x + 3.5 + 1.125, y + 0.1, z + 6.5]
ok &= expect(len(shot) == 1 and near(born[shot[0]], want, 1e-6), f'a dispenser sets its cart on the rail in front: {[born.get(b) for b in shot]} vs {want}')
left = rcon.cmd(f'data get block {x + 3} {y} {z + 6} Items')
ok &= expect('minecart' not in left, f'the dispenser used up its cart: {left}')
rcon.cmd('kill @e[type=minecart]'); a.pump(0.3)

# ---- An operator gives a command block cart its command.
rcon.cmd(f'summon command_block_minecart {x + 5.5} {y} {z + 0.5}'); a.pump(0.5)
cmds = [e for e, t in kinds.items() if t == COMMAND_CART]
stand(x + 4.0, z + 0.5)
if cmds:
    a.send(SB_SET_COMMAND_MINECART, vi(cmds[-1]) + st('say rolling') + b'\x01'); a.pump(0.5)
command = data('@e[type=command_block_minecart,limit=1]', 'Command')
ok &= expect(len(cmds) == 1 and command is not None and 'say rolling' in command, f'an operator sets a command block cart\'s command: {command}')
rcon.cmd('kill @e[type=command_block_minecart]'); a.pump(0.3)

# ---- A TNT cart on a live activator rail lights its fuse and blows up.
bx, bz = x + 30, z + 6
rcon.cmd(f'fill {bx - 2} {y} {bz} {bx + 2} {y} {bz} rail[shape=east_west]')
rcon.cmd(f'setblock {bx} {y - 1} {bz} redstone_block')
rcon.cmd(f'setblock {bx} {y} {bz} activator_rail[shape=east_west,powered=true]'); a.pump(0.3)
rcon.cmd(f'summon tnt_minecart {bx + 0.5} {y} {bz + 0.5}'); a.pump(1.0)
tnts = [e for e, t in kinds.items() if t == TNT_CART]
fuse = nums(data('@e[type=tnt_minecart,limit=1]', 'fuse'))
ok &= expect(len(tnts) == 1 and len(fuse) == 1 and 40 < fuse[0] < 80, f'a live activator rail lights a TNT cart\'s fuse: {fuse}')
a.pump(4.0)
ok &= expect(len(tnts) == 1 and gone(tnts[0]) and block_is(bx, y - 1, bz + 1, 'air'), 'the TNT cart blows up and takes the ground with it')
ok &= expect(block_is(bx - 2, y, bz, 'rail'), 'the rails it stood on survive the blast')

# ---- A spawner cart works like a spawner block (MinecartSpawner.tick: BaseSpawner.serverTick
# at the cart's block): it waits out its delay, makes pigs around itself with flames (level
# event 2004 at its block) and restarts clients' countdown with entity event 1, not a block
# event.
sx, sz = x + 10, z - 8
stand(sx - 3.5, sz + 0.5)
rcon.cmd('kill @e[type=pig]'); a.pump(0.3)
mark = len(a.events)
rcon.cmd(f'summon spawner_minecart {sx + 0.5} {y} {sz + 0.5} {{Delay:30s,MinSpawnDelay:400s,MaxSpawnDelay:400s,'
         f'SpawnData:{{entity:{{id:"minecraft:pig",NoAI:1b}}}}}}')
for _ in range(40):
    a.pump(0.25)
    if of_type(PIG, mark): break
a.pump(0.5)
spawners = of_type(SPAWNER_CART, mark)
pigs = of_type(PIG, mark)
ok &= expect(len(spawners) == 1 and 1 <= len(pigs) <= 4, f'a spawner cart makes a round of pigs after its delay: {len(pigs)}')
ok &= expect(all(abs(born[p][0] - (sx + 0.5)) <= 4.0 and abs(born[p][2] - (sz + 0.5)) <= 4.0 for p in pigs), 'around the cart')
flames = [e for e in a.events[mark:] if e[0] == 'level_event' and e[1] == 2004 and tuple(e[2]) == (sx, y, sz)]
ok &= expect(len(flames) == len(pigs), f'flames at the cart\'s block for each pig (level event 2004): {len(flames)}')
restart = [e for e in a.events[mark:] if e[0] == 'entity_event' and spawners and e[1] == spawners[0] and e[2] == 1]
ok &= expect(len(restart) == 1, f'entity event 1 restarts the countdown clients show: {len(restart)}')
ok &= expect(not [e for e in a.events[mark:] if e[0] == 'block_event' and tuple(e[1]) == (sx, y, sz)], 'and no block event')
delay = nums(data('@e[type=spawner_minecart,limit=1]', 'Delay'))
ok &= expect(len(delay) == 1 and 380 < delay[0] <= 400, f'the new countdown is kept in the cart: {delay}')
rcon.cmd('kill @e[type=spawner_minecart]'); rcon.cmd('kill @e[type=pig]'); a.pump(0.3)

# ---- Clean up.
rcon.cmd(f'fill {x - 2} {y - 6} {z - 12} {x + 40} {y - 2} {z + 12} dirt')
rcon.cmd(f'fill {x - 2} {y - 1} {z - 12} {x + 40} {y - 1} {z + 12} grass_block')
rcon.cmd(f'fill {x - 2} {y} {z - 12} {x + 40} {y + 6} {z + 12} air')
rcon.cmd('kill @e[type=!player]')
a.pump(0.3)
rcon.cmd('kill @e[type=item]')
rcon.cmd('gamerule spawn_mobs true')
print('RESULT', 'ok' if ok else 'FAILED')
sys.exit(0 if ok else 1)
