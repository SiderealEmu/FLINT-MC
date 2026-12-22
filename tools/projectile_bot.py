# Java check of projectiles against a survival-mode Flint: a fully drawn bow shoots a crit
# arrow (add_entity with the shooter's id as its data, the shoot sound, one arrow used), the
# arrow sticks in a wall (in_ground entity data, the hit sound), walking up to it picks it up
# (take_item_entity and the arrow back in the slot), an arrow hurts a cow (damage_event), a
# snowball flies and breaks, an ender pearl starts a cooldown, can't be thrown again while
# it lasts, and takes the thrower to where it lands for 5 damage, and a crossbow loads (its
# three sounds, one arrow) and fires a crit arrow when used again, and a lingering potion
# leaves an area effect cloud that waits, shrinks, carries the potion's colour and gives the
# thrower a quarter of the potion's effect, and a wind charge (its add_entity, the half
# second cooldown) bursts on the wall with a gust and the wind burst sound (no block
# particles) and pushes the thrower with add_entity_motion, and an arrow rings a bell
# (block_event 1 with the face it struck, the bell sound), and a powered dispenser shoots
# an arrow with the launch sound, and a fire charge as a small fireball (the blaze shoot
# sound) that lights the space in front of the wall it hits, and hitting a fireball sends it
# back the way the bot looks (set_entity_motion, the no-damage sound) into the wall, where it
# explodes, and a raised shield stops a dispenser's arrow (the shield block sound, no
# damage_event) while the next arrow, with the shield lowered, hurts, and a summoned lightning
# bolt (add_entity) lights the block it strikes and goes away, and a riptide trident used in
# water sets the thrower's spin attack flag (living entity flags 4) for a second, and a
# firework rocket set off from the ground launches (its sound) and bursts (entity event 17),
# a powered dispenser shoots one (the firework shoot sound), a crossbow loads one from the off
# hand and fires it, and with an elytra on, start_fall_flying in the air sets the gliding
# flag (shared flags 0x80), a rocket used while gliding goes off at the bot, and landing
# clears the flag, and a fishing rod casts a bobber (add_entity naming the angler, the throw
# sound) into a pond, where a fish bites (biting entity data, the splash sound) and reeling
# in lands the catch (an item and an orb fly out, the retrieve sound), and a bobber cast at
# a cow catches on it (hooked entity data) and reeling in pulls it (entity event 31).
#
# The server runs in survival, offline mode, on a flat world, with ops.json naming ProjOp:
#   python3 tools/projectile_bot.py ops > <server folder>/ops.json
#   python3 tools/projectile_bot.py host port outdir
import sys, os, json, struct, hashlib, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import rvi, vi, st, expect, pos_long
from tnt_bot import parse_explode

ADD_ENTITY, SET_ENTITY_DATA, TAKE_ITEM_ENTITY, COOLDOWN, DAMAGE_EVENT, UPDATE_MOB_EFFECT = 1, 102, 128, 23, 26, 136
ADD_ENTITY_MOTION, EXPLODE, SET_ENTITY_MOTION, BLOCK_UPDATE = 2, 37, 104, 8
ARROW, SNOWBALL, ENDER_PEARL, COW, AREA_EFFECT_CLOUD, WIND_CHARGE = 6, 125, 45, 30, 3, 149
FIREBALL, SMALL_FIREBALL, LIGHTNING_BOLT, FIREWORK_ROCKET = 53, 123, 80, 54
ENTITY_EVENT, PLAYER_COMMAND = 35, 42
FISHING_BOBBER, ITEM, EXPERIENCE_ORB = 162, 74, 50
LLAMA_SPIT, SHULKER_BULLET = 82, 118
GUST_EMITTER_SMALL = 35
ITEM_ARROW, ITEM_SNOWBALL, ITEM_PEARL = 1032, 1155, 1289

def offline_uuid(name):
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + name.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    return str(uuid.UUID(bytes=bytes(h)))

def skip_lp_vec3(d, j):
    """Step over a 26.x LpVec3 (one zero byte, or six bytes and maybe a VarInt scale)."""
    if d[j] == 0:
        return j + 1
    big = d[j] & 4
    j += 6
    if big:
        _, j = rvi(d, j)
    return j

class Bot(javabot.Client):
    def __init__(self, name, out):
        super().__init__(name, out)
        self.spawned = []    # (id, type, x, y, z, data)
        self.data = {}       # entity id -> {index: value} (bytes, ints, booleans)
        self.first = {}      # entity id -> {index: first value seen}
        self.taken = []      # (item entity, collector)
        self.cooldowns = []  # (group, ticks)
        self.damaged = []
        self.hist = {}       # entity id -> {index: [values in order]}
        self.effects = []    # (effect id, amplifier, duration) on this player
        self.explosions = [] # parsed explode packets
        self.motion = []     # add_entity_motion: (id, raw bytes)
        self.velocities = [] # set_entity_motion: entity ids
        self.entity_events = []  # (entity id, event)

    def on_packet(self, pid, data):
        if self.state == 'play':
            if pid == ADD_ENTITY:
                eid, j = rvi(data, 0); j += 16; ty, j = rvi(data, j)
                x, y, z = struct.unpack('>ddd', data[j:j+24]); j += 24
                j = skip_lp_vec3(data, j); j += 3
                d, j = rvi(data, j)
                self.spawned.append((eid, ty, x, y, z, d))
            elif pid == SET_ENTITY_DATA:
                eid, j = rvi(data, 0)
                vals = self.data.setdefault(eid, {})
                first = self.first.setdefault(eid, {})
                while data[j] != 0xff:
                    idx = data[j]; ty, j = rvi(data, j + 1)
                    if ty in (0, 8):     # byte, boolean
                        vals[idx] = data[j]; j += 1
                    elif ty == 1:        # VarInt
                        vals[idx], j = rvi(data, j)
                    elif ty == 3:        # float
                        vals[idx] = struct.unpack('>f', data[j:j+4])[0]; j += 4
                    elif ty == 16:       # particle: type, and entity_effect's colour
                        pt, j = rvi(data, j); col = None
                        if pt == 28:
                            col = struct.unpack('>i', data[j:j+4])[0]; j += 4
                        vals[idx] = (pt, col)
                    else:
                        break
                    first.setdefault(idx, vals[idx])
                    self.hist.setdefault(eid, {}).setdefault(idx, []).append(vals[idx])
            elif pid == TAKE_ITEM_ENTITY:
                item, j = rvi(data, 0); collector, j = rvi(data, j)
                self.taken.append((item, collector))
            elif pid == COOLDOWN:
                n, j = rvi(data, 0); group = data[j:j+n].decode(); j += n
                ticks, _ = rvi(data, j)
                self.cooldowns.append((group, ticks))
            elif pid == EXPLODE:
                self.explosions.append(parse_explode(data))
            elif pid == ADD_ENTITY_MOTION:
                eid, j = rvi(data, 0)
                self.motion.append((eid, data[j:]))
            elif pid == SET_ENTITY_MOTION:
                eid, j = rvi(data, 0)
                self.velocities.append(eid)
            elif pid == UPDATE_MOB_EFFECT:
                eid, j = rvi(data, 0); eff, j = rvi(data, j); amp, j = rvi(data, j); dur, j = rvi(data, j)
                if eid == self.id:
                    self.effects.append((eff, amp, dur))
            elif pid == DAMAGE_EVENT:
                eid, _ = rvi(data, 0)
                self.damaged.append(eid)
            elif pid == ENTITY_EVENT:
                eid = struct.unpack('>i', data[:4])[0]
                self.entity_events.append((eid, data[4]))
        super().on_packet(pid, data)

    def run(self, cmd, secs=0.3):
        self.send(7, st(cmd))
        self.pump(secs)

    def release(self):
        """Let go of the use button (player action RELEASE_USE_ITEM)."""
        self.send(41, vi(6) + pos_long(0, 0, 0) + bytes([0]) + vi(0))

    def hold(self, slot):
        self.send(54, struct.pack('>h', slot))

    def walk(self, tx, tz):
        """Walk in steps of under a block, so the moves look ordinary."""
        x, y, z = self.pos
        while abs(tx - x) > 0.01 or abs(tz - z) > 0.01:
            x += max(-0.8, min(0.8, tx - x)); z += max(-0.8, min(0.8, tz - z))
            self.move(x, y, z); self.pump(0.05)

    def of(self, ty):
        return [s for s in self.spawned if s[1] == ty]

    def removed(self):
        return [i for e in self.events if e[0] == 'remove' for i in e[1]]

    def sound_names(self):
        return [e[1] for e in self.events if e[0] == 'sound']

def main():
    if sys.argv[1] == 'ops':
        print(json.dumps([{'uuid': offline_uuid(n), 'name': n, 'level': 4, 'bypassesPlayerLimit': False} for n in ('ProjOp', 'BedProj')], indent=2))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, {})
    a = Bot('ProjOp', f'{out}/ProjOp')
    for _ in range(100):
        a.pump(0.05)
        if a.pos and a.id: break
    a.pump(3.2)   # spawn protection
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    a.run('gamerule spawn_mobs false')   # slimes would kill the shooter
    a.run('kill @e[type=!player]')
    a.run('gamerule natural_health_regeneration false')
    a.run('difficulty normal')
    a.run(f'fill {x-4} {y} {z-2} {x+4} {y+5} {z+16} air')
    a.run(f'fill {x-3} {y} {z+12} {x+3} {y+4} {z+12} stone')
    a.run('clear ProjOp')
    a.run('give ProjOp bow')
    a.run('give ProjOp arrow 3', 0.4)
    a.hold(0)
    a.move(x + 0.5, y, z + 0.5); a.look(0, 0); a.pump(0.3)

    # ---- a full draw: a crit arrow into the wall ----
    a.events.clear(); a.spawned.clear()
    a.use_item(0, 0); a.pump(1.3)
    a.release(); a.pump(0.4)
    arrows = [s for s in a.of(ARROW) if s[5] == a.id]
    expect(len(arrows) == 1, f'the bow shoots one arrow, its data naming the shooter ({a.spawned}, me {a.id})')
    expect('minecraft:entity.arrow.shoot' in a.sound_names(), f'with the shoot sound ({a.sound_names()})')
    expect(a.slot(37, 0) == (ITEM_ARROW, 2), f'one arrow used ({a.slot(37, 0)})')
    if arrows:
        aid = arrows[0][0]
        expect(abs(arrows[0][3] - (y + 1.52)) < 0.01, f'from the eyes, 0.1 lower ({arrows[0]})')
        expect(a.first.get(aid, {}).get(8, 0) & 1 == 1, f'a full draw is a crit ({a.first.get(aid)})')
        expect(a.data.get(aid, {}).get(8, 1) & 1 == 0, f'which ends when it hits the wall ({a.data.get(aid)})')
        a.pump(1.0)
        expect(a.data.get(aid, {}).get(10) == 1, f'it sticks in the wall (in_ground data, {a.data.get(aid)})')
        expect('minecraft:entity.arrow.hit' in a.sound_names(), f'with the hit sound ({a.sound_names()})')

        # ---- walking up picks it up ----
        a.taken.clear()
        a.walk(x + 0.5, z + 10.5); a.pump(0.6)
        expect((aid, a.id) in a.taken, f'take_item_entity for the arrow ({a.taken})')
        expect(a.slot(37, 0) == (ITEM_ARROW, 3), f'and the arrow is back ({a.slot(37, 0)})')
        expect(aid in a.removed(), 'then it is removed')

    # ---- an arrow hurts a cow ----
    a.walk(x + 0.5, z + 0.5); a.pump(0.2)
    a.spawned.clear()
    a.run(f'summon cow {x + 0.5} {y} {z + 6.5} {{NoAI:1b}}', 0.5)
    cows = a.of(COW)
    expect(len(cows) == 1, f'a cow ({a.spawned})')
    if cows:
        yaw, pitch = a.look_at(x + 0.5, y + 0.7, z + 6.5); a.pump(0.2)
        a.damaged.clear(); a.events.clear()
        a.use_item(yaw, pitch); a.pump(1.3)
        a.release(); a.pump(0.8)
        expect(cows[0][0] in a.damaged, f'the arrow hurts the cow ({a.damaged})')
        expect({'minecraft:entity.cow.hurt', 'minecraft:entity.cow.death'} & set(a.sound_names()), f'it moos in pain, or dies ({a.sound_names()})')
        a.run(f'kill @e[type=cow]')

    # ---- snowballs ----
    a.run('give ProjOp snowball 4', 0.4)
    a.hold(2); a.pump(0.2)
    a.events.clear(); a.spawned.clear()
    a.use_item(0, -20); a.pump(0.4)
    balls = [s for s in a.of(SNOWBALL) if s[5] == a.id]
    expect(len(balls) == 1, f'a snowball is thrown ({a.spawned})')
    expect('minecraft:entity.snowball.throw' in a.sound_names(), f'with the throw sound ({a.sound_names()})')
    expect(a.slot(38, 0) == (ITEM_SNOWBALL, 3), f'one used ({a.slot(38, 0)})')
    a.pump(2.5)
    expect(balls and balls[0][0] in a.removed(), 'it breaks')

    # ---- ender pearls ----
    a.run('give ProjOp ender_pearl 2', 0.4)
    a.hold(3); a.pump(0.2)
    a.events.clear(); a.spawned.clear(); a.cooldowns.clear()
    hp0 = a.health
    a.use_item(0, 0); a.pump(0.1)
    a.use_item(0, 0); a.pump(0.1)
    pearls = [s for s in a.of(ENDER_PEARL) if s[5] == a.id]
    expect(len(pearls) == 1, f'one pearl, the second blocked by the cooldown ({a.spawned})')
    expect(('minecraft:ender_pearl', 20) in a.cooldowns, f'a one second cooldown ({a.cooldowns})')
    expect(a.slot(39, 0) == (ITEM_PEARL, 1), f'one pearl used ({a.slot(39, 0)})')
    for _ in range(40):
        a.pump(0.05)
        if a.pos[2] > z + 9: break
    expect(a.pos[2] > z + 9 and a.pos[2] < z + 12, f'teleported to the wall ({a.pos})')
    # Where the pearl was at the start of its last tick can be against the wall: a real
    # client pushes itself out of the blocks, so step back as it would.
    a.move(a.pos[0], a.pos[1], min(a.pos[2], z + 11.6)); a.pump(0.6)
    expect(hp0 - a.health == 5, f'for 5 damage ({hp0} -> {a.health})')
    expect('minecraft:entity.player.teleport' in a.sound_names(), f'with the teleport sound ({a.sound_names()})')

    # ---- crossbows: load for 1.25 s, then fire ----
    a.run('give ProjOp crossbow', 0.4)
    a.hold(4); a.look(180, 0); a.pump(0.2)
    arrows0 = a.slot(37, 0)
    a.events.clear(); a.spawned.clear()
    a.use_item(180, 0); a.pump(1.6)
    a.release(); a.pump(0.3)
    heard = a.sound_names()
    expect(all(f'minecraft:item.crossbow.loading_{k}' in heard for k in ('start', 'middle', 'end')), f'the loading sounds ({heard})')
    expect(a.slot(37, 0) == (ITEM_ARROW, arrows0[1] - 1), f'one arrow goes in ({arrows0} -> {a.slot(37, 0)})')
    expect(not a.of(ARROW), f'nothing fired while loading ({a.spawned})')
    a.events.clear(); a.spawned.clear()
    a.use_item(180, 0); a.pump(0.4)
    shot = [s for s in a.of(ARROW) if s[5] == a.id]
    expect(len(shot) == 1, f'using it again fires the arrow ({a.spawned})')
    expect('minecraft:item.crossbow.shoot' in a.sound_names(), f'with the crossbow sound ({a.sound_names()})')
    if shot:
        expect(a.first.get(shot[0][0], {}).get(8, 0) & 1 == 1, f'a crit ({a.first.get(shot[0][0])})')

    # ---- lingering potions: a cloud that waits, shrinks and gives its effect ----
    a.run('give ProjOp lingering_potion[potion_contents={potion:"minecraft:regeneration"}]', 0.4)
    # Back on the ground: the pearl left the bot where it hit the wall (a client would fall).
    a.move(a.pos[0], y, a.pos[2]); a.hold(5); a.pump(0.3)
    a.events.clear(); a.spawned.clear(); a.effects.clear()
    a.use_item(0, 90); a.pump(2.0)
    clouds = a.of(AREA_EFFECT_CLOUD)
    expect(len(clouds) == 1, f'a lingering potion leaves a cloud ({a.spawned})')
    if clouds:
        h = a.hist.get(clouds[0][0], {})
        expect(1 in h.get(9, []) and h[9][-1] == 0, f'it waits, then stops waiting ({h.get(9)})')
        r = h.get(8, [])
        expect(r and abs(max(r) - 3.0) < 0.01 and r[-1] < 2.5, f'radius 3, shrinking (half a block for the thrower) ({r[:3]}..{r[-1:]})')
        expect(h.get(10, [None])[-1] == (28, 0xFFCD5CAB - (1 << 32)), f'regeneration-coloured particles ({h.get(10)})')
    expect((9, 0, 225) in a.effects, f'a quarter of regeneration for the thrower ({a.effects})')

    # ---- wind charges: thrown at the wall in front, a gust that pushes the thrower ----
    a.run('give ProjOp wind_charge 2', 0.4)   # into the slot the potion left
    a.walk(a.pos[0], z + 7.5); a.hold(5); a.pump(0.3)
    a.events.clear(); a.spawned.clear(); a.cooldowns.clear(); a.explosions.clear(); a.motion.clear()
    a.use_item(0, 0); a.pump(0.1)
    a.use_item(0, 0); a.pump(0.6)
    charges = [s for s in a.of(WIND_CHARGE) if s[5] == a.id]
    expect(len(charges) == 1, f'one wind charge, the second blocked by the cooldown ({a.spawned})')
    expect(('minecraft:wind_charge', 10) in a.cooldowns, f'a half second cooldown ({a.cooldowns})')
    ex = [e for e in a.explosions if e]
    expect(len(a.explosions) == 1 and ex, f'one explode packet, every byte read ({a.explosions})')
    if ex:
        e = ex[0]
        expect(e['particle'] == GUST_EMITTER_SMALL and e['sound'] == 'minecraft:entity.wind_charge.wind_burst' and e['parts'] == [],
               f'a small gust, the wind burst sound, no block particles ({e})')
        expect(abs(e['radius'] - 1.2) < 1e-6, f'radius 1.2 ({e["radius"]})')
    # The second charge, at the bot's own feet once the cooldown is over: a wind jump.
    a.pump(0.3); a.motion.clear()
    a.use_item(0, 90); a.pump(0.5)
    mine = [m for m in a.motion if m[0] == a.id]
    expect(mine, f'a charge at the feet pushes the thrower with add_entity_motion ({a.motion})')

    # ---- an arrow rings a bell, swung from the side it struck ----
    bell = (x, y + 1, z + 10)
    a.run(f'setblock {x} {y + 2} {z + 10} stone')
    a.run(f'setblock {x} {y + 1} {z + 10} bell[attachment=ceiling,facing=north]', 0.4)
    a.run('give ProjOp arrow 2', 0.4)
    a.walk(x + 0.5, z + 7.5); a.hold(0); a.look(0, 0); a.pump(0.3)
    a.events.clear()
    a.use_item(0, 0); a.pump(1.3)
    a.release(); a.pump(0.6)
    rings = [e for e in a.events if e[0] == 'block_event' and e[1] == bell]
    expect(len(rings) == 1 and rings[0][2:] == (1, 2), f'block_event 1 swings the bell from the north ({rings})')
    expect('minecraft:block.bell.use' in a.sound_names(), f'with the bell sound ({a.sound_names()})')

    # ---- a powered dispenser shoots an arrow ----
    a.run(f'setblock {x - 2} {y} {z + 6} dispenser[facing=west]{{Items:[{{Slot:0b,id:"minecraft:arrow",count:2}}]}}', 0.4)
    a.spawned.clear(); a.events.clear()
    a.run(f'setblock {x - 2} {y + 1} {z + 6} redstone_block', 0.6)
    shot = a.of(ARROW)
    expect(len(shot) == 1 and shot[0][5] == 0, f'one arrow, owned by no one ({a.spawned})')
    expect('minecraft:block.dispenser.launch' in a.sound_names(), f'with the dispenser launch sound ({a.sound_names()})')

    # ---- a fire charge from a dispenser: a small fireball that lights the wall's face ----
    a.run(f'setblock {x + 2} {y} {z + 8} dispenser[facing=south]{{Items:[{{Slot:0b,id:"minecraft:fire_charge",count:1}}]}}', 0.4)
    a.spawned.clear(); a.events.clear()
    a.run(f'setblock {x + 2} {y + 1} {z + 8} redstone_block', 1.5)
    small = a.of(SMALL_FIREBALL)
    expect(len(small) == 1 and small[0][5] == 0, f'a small fireball, owned by no one ({a.spawned})')
    expect('minecraft:entity.blaze.shoot' in a.sound_names(), f'with the blaze shoot sound ({a.sound_names()})')
    lit = [e for e in a.events if e[0] == 'block_update' and e[1] == (x + 2, y, z + 11)]
    expect(lit and lit[-1][2] != 0, f'it lit the space in front of the wall ({lit})')

    # ---- hitting a fireball sends it back the way the bot looks ----
    a.walk(x - 1.5, z + 5.5); a.look(0, 0); a.pump(0.3)
    a.spawned.clear(); a.events.clear(); a.velocities.clear(); a.explosions.clear()
    a.run(f'summon fireball {x - 1.5} {y + 1} {z + 7.5} {{Motion:[0.0d,0.0d,0.0d],acceleration_power:0.0d}}', 0.6)
    balls = a.of(FIREBALL)
    expect(len(balls) == 1, f'a fireball ({a.spawned})')
    if balls:
        a.send(1, vi(balls[0][0])); a.pump(1.5)
        expect(balls[0][0] in a.velocities, f'set_entity_motion for the fireball ({a.velocities})')
        expect('minecraft:entity.player.attack.nodamage' in a.sound_names(), f'with the no-damage sound ({a.sound_names()})')
        expect(len(a.explosions) == 1, f'it flew into the wall and exploded ({len(a.explosions)} explosions)')
        expect(balls[0][0] in a.removed(), 'and is gone')

    # ---- a raised shield stops a dispenser's arrow; lowered, the next one hurts ----
    a.run('clear ProjOp')
    a.run('give ProjOp shield', 0.4)
    a.hold(0)
    a.run(f'setblock {x + 3} {y} {z + 2} dispenser[facing=west]{{Items:[{{Slot:0b,id:"minecraft:arrow",count:2}}]}}', 0.4)
    a.walk(x + 0.5, z + 2.5); a.look(-90, 0); a.pump(0.3)
    a.use_item(-90, 0); a.pump(0.5)   # past the shield's quarter second delay
    a.damaged.clear(); a.events.clear()
    a.run(f'setblock {x + 3} {y + 1} {z + 2} redstone_block', 0.8)
    expect('minecraft:item.shield.block' in a.sound_names(), f'the shield block sound ({a.sound_names()})')
    expect(a.id not in a.damaged, f'and no damage ({a.damaged})')
    a.release(); a.pump(1.2)          # lowered, and past the blocked hit's invulnerability
    a.run(f'setblock {x + 3} {y + 1} {z + 2} air', 0.3)
    a.damaged.clear(); a.events.clear()
    a.run(f'setblock {x + 3} {y + 1} {z + 2} redstone_block', 0.8)
    expect(a.id in a.damaged, f'lowered, the second arrow hurts ({a.damaged})')
    expect('minecraft:item.shield.block' not in a.sound_names(), f'without the block sound ({a.sound_names()})')

    # ---- a summoned lightning bolt sets the grass alight and is gone after its flashes ----
    a.spawned.clear(); a.events.clear()
    a.run(f'summon lightning_bolt {x - 3} {y} {z + 3}', 1.5)
    bolts = a.of(LIGHTNING_BOLT)
    expect(len(bolts) == 1, f'add_entity for the bolt ({a.spawned})')
    fire = [e for e in a.events if e[0] == 'block_update' and e[1] == (x - 3, y, z + 3)]
    expect(fire and fire[0][2] != 0, f'it lit the block it struck ({fire})')
    expect(bolts and bolts[0][0] in a.removed(), 'and is gone')

    # ---- riptide in water: the spin attack flag (living entity flags 4), then off again ----
    a.run(f'setblock {x} {y} {z + 2} water')
    a.run(f'setblock {x} {y + 1} {z + 2} water')
    a.run('clear ProjOp')
    a.run('give ProjOp trident[enchantments={riptide:1}]', 0.4)
    a.hold(0); a.pump(0.2)
    a.hist.get(a.id, {}).pop(8, None); a.events.clear()
    a.use_item(-90, 0); a.pump(0.7)
    a.release(); a.pump(0.3)
    flags = a.hist.get(a.id, {}).get(8, [])
    expect(4 in flags, f'the spin attack flag for the thrower ({flags})')
    expect('minecraft:item.trident.riptide_1' in a.sound_names(), f'with the riptide sound ({a.sound_names()})')
    a.pump(1.2)
    flags = a.hist.get(a.id, {}).get(8, [])
    expect(flags and flags[-1] == 0, f'off again after a second ({flags})')

    # ---- a rocket set off from the ground: launched, burst (entity event 17), gone ----
    a.run('clear ProjOp')
    a.run('give ProjOp firework_rocket[fireworks={flight_duration:1}] 3', 0.4)
    a.hold(0); a.pump(0.2)
    a.spawned.clear(); a.events.clear(); a.entity_events.clear()
    a.use_on(x + 2, y - 1, z - 2, 1); a.pump(2.2)
    rockets = a.of(FIREWORK_ROCKET)
    expect(len(rockets) == 1, f'add_entity for the rocket ({a.spawned})')
    expect(rockets and abs(rockets[0][3] - (y + 0.15)) < 1e-6, f'0.15 above the clicked face ({rockets})')
    expect('minecraft:entity.firework_rocket.launch' in a.sound_names(), f'the launch sound ({a.sound_names()})')
    expect(rockets and (rockets[0][0], 17) in a.entity_events, f'it bursts: entity event 17 ({a.entity_events})')
    expect(rockets and rockets[0][0] in a.removed(), 'and is gone')

    # ---- a powered dispenser shoots one ----
    a.spawned.clear(); a.events.clear()
    a.run(f'setblock {x - 2} {y} {z - 2} dispenser[facing=up]{{Items:[{{Slot:0b,id:"minecraft:firework_rocket",count:1}}]}}', 0.4)
    a.run(f'setblock {x - 3} {y} {z - 2} redstone_block', 0.8)
    expect(len(a.of(FIREWORK_ROCKET)) == 1, f'the dispenser shot a rocket ({a.spawned})')
    expect('minecraft:entity.firework_rocket.shoot' in a.sound_names(), f'with the firework shoot sound ({a.sound_names()})')

    # ---- a crossbow loads a rocket from the off hand and fires it ----
    a.run('clear ProjOp')
    a.run('give ProjOp crossbow', 0.3)
    a.run('item replace entity ProjOp weapon.offhand with firework_rocket', 0.4)
    a.hold(0); a.pump(0.2)
    a.use_item(180, 0); a.pump(1.5)
    a.release(); a.pump(0.3)
    a.spawned.clear(); a.events.clear()
    a.use_item(180, 0); a.pump(0.4)
    expect(len(a.of(FIREWORK_ROCKET)) == 1, f'the crossbow fired a rocket ({a.spawned})')
    expect('minecraft:item.crossbow.shoot' in a.sound_names(), f'with the crossbow sound ({a.sound_names()})')

    # ---- gliding: start_fall_flying in the air, a rocket boost, landing ----
    a.run('clear ProjOp')
    a.run('item replace entity ProjOp armor.chest with elytra', 0.3)
    a.run('give ProjOp firework_rocket 2', 0.4)
    a.hold(0)
    gx, gz = x + 0.5, z - 3.5
    a.walk(gx, gz)
    a.move(gx, y + 6, gz, ground=False); a.pump(0.3)
    a.hist.get(a.id, {}).pop(0, None)
    a.send(PLAYER_COMMAND, vi(a.id) + vi(6) + vi(0)); a.pump(0.4)
    flags = a.hist.get(a.id, {}).get(0, [])
    expect(any(f & 0x80 for f in flags), f'the gliding flag for the glider ({flags})')
    a.spawned.clear()
    a.use_item(0, 0); a.pump(0.4)
    boost = a.of(FIREWORK_ROCKET)
    expect(len(boost) == 1 and abs(boost[0][3] - (y + 6)) < 0.01, f'a rocket goes off at the glider ({boost})')
    a.move(gx, y, gz, ground=True); a.pump(0.4)
    flags = a.hist.get(a.id, {}).get(0, [])
    expect(flags and not flags[-1] & 0x80, f'landing ends the glide ({flags})')

    # ---- fishing: a bobber bobs in a pond, a fish bites, reeling in lands the catch ----
    # (lure 5 takes up to 25 s off the wait; above 5 no fish would ever come, as in vanilla)
    a.run('clear ProjOp')
    a.run(f'fill {x-8} {y} {z-6} {x+8} {y+2} {z+11} air')   # the riptide test's water has spread
    a.run(f'fill {x-3} {y-3} {z+3} {x+3} {y-1} {z+9} water', 0.4)
    a.run('give ProjOp fishing_rod[enchantments={lure:5}]', 0.4)
    a.hold(0)
    a.walk(x + 0.5, z + 0.5); a.look(0, 0); a.pump(0.3)
    a.spawned.clear(); a.events.clear()
    a.use_item(0, 0); a.pump(0.5)
    bobbers = a.of(FISHING_BOBBER)
    expect(len(bobbers) == 1 and bobbers[0][5] == a.id, f'add_entity for the bobber, its data naming the angler ({bobbers}, me {a.id})')
    expect('minecraft:entity.fishing_bobber.throw' in a.sound_names(), f'the throw sound ({a.sound_names()})')
    if bobbers:
        bid = bobbers[0][0]
        for _ in range(150):
            a.pump(0.1)
            if a.data.get(bid, {}).get(9) == 1:
                break
        expect(a.data.get(bid, {}).get(9) == 1, f'a fish bites (biting entity data, {a.data.get(bid)})')
        expect('minecraft:entity.fishing_bobber.splash' in a.sound_names(), f'with a splash ({a.sound_names()})')
        a.spawned.clear(); a.events.clear()
        a.use_item(0, 0); a.pump(0.5)
        expect(bid in a.removed(), 'reeling in takes the bobber away')
        expect(len(a.of(ITEM)) >= 1, f'the catch flies out ({a.spawned})')
        expect(len(a.of(EXPERIENCE_ORB)) >= 1, f'with experience ({a.spawned})')
        expect('minecraft:entity.fishing_bobber.retrieve' in a.sound_names(), f'the retrieve sound ({a.sound_names()})')

    # ---- a bobber catches on a cow, and reeling in pulls it (entity event 31) ----
    a.spawned.clear(); a.events.clear(); a.entity_events.clear()
    a.run(f'summon cow {x + 0.5} {y} {z - 3.5} {{NoAI:1b}}', 0.4)
    cows = a.of(COW)
    a.use_item(180, 10); a.pump(0.8)
    bobbers = a.of(FISHING_BOBBER)
    expect(len(cows) == 1 and len(bobbers) == 1, f'a cow and a bobber ({a.spawned})')
    if cows and bobbers:
        bid, cid = bobbers[0][0], cows[0][0]
        expect(a.data.get(bid, {}).get(8) == cid + 1, f'it caught on the cow (hooked entity data, {a.data.get(bid)}, cow {cid})')
        a.use_item(180, 10); a.pump(0.4)
        expect((bid, 31) in a.entity_events, f'entity event 31 pulls the cow in ({a.entity_events})')

    # ---- llama spit flies and is gone where it lands; a shulker bullet breaks when hit ----
    a.spawned.clear(); a.events.clear()
    a.run(f'summon llama_spit {x + 3.5} {y + 3} {z + 0.5} {{Motion:[0.5d,0.0d,0.0d]}}', 1.5)
    spit = a.of(LLAMA_SPIT)
    expect(len(spit) == 1, f'add_entity for llama spit ({a.spawned})')
    if spit:
        expect(spit[0][0] in a.removed(), 'the spit is gone once it lands')
    a.spawned.clear(); a.events.clear()
    a.run(f'summon shulker_bullet {x + 0.5} {y + 1} {z + 2.5} {{NoGravity:1b}}', 0.4)
    bullets = a.of(SHULKER_BULLET)
    expect(len(bullets) == 1, f'add_entity for a shulker bullet ({a.spawned})')
    if bullets:
        a.send(1, vi(bullets[0][0])); a.pump(0.4)
        expect(bullets[0][0] in a.removed(), 'hitting a shulker bullet breaks it')
        expect('minecraft:entity.shulker_bullet.hurt' in a.sound_names(), f'with its hurt sound ({a.sound_names()})')

    # ---- the twelfth eye of ender in a ring of end portal frames opens the portal ----
    x0, z0 = x + 4, z - 4
    ring = [((x0 + i, z0 - 1), 'south') for i in range(3)] + [((x0 + i, z0 + 3), 'north') for i in range(3)] \
        + [((x0 - 1, z0 + i), 'east') for i in range(3)] + [((x0 + 3, z0 + i), 'west') for i in range(3)]
    last = (x0 + 1, z0 + 3)
    for (fx, fz), facing in ring:
        a.run(f'setblock {fx} {y} {fz} end_portal_frame[facing={facing},eye={str((fx, fz) != last).lower()}]', 0.1)
    a.run('clear ProjOp')   # the fishing catch took slot 1
    a.run('give ProjOp ender_eye 2', 0.4)
    a.hold(0)
    a.walk(x0 + 1.5, z0 + 5.5); a.pump(0.3)
    a.events.clear()
    a.use_on(last[0], y, last[1]); a.pump(0.6)
    ups = {e[1]: e[2] for e in a.events if e[0] == 'block_update'}
    lev = [(e[1], e[2]) for e in a.events if e[0] == 'level_event']
    expect((last[0], y, last[1]) in ups, f'the frame takes the eye ({sorted(ups)})')
    expect((1503, (last[0], y, last[1])) in lev, f'level event 1503 at the frame ({lev})')
    inner = [ups.get((x0 + i, y, z0 + k)) for i in range(3) for k in range(3)]
    expect(all(v is not None and v == inner[0] and v != 0 for v in inner), f'end portal blocks fill the middle ({inner})')
    expect(any(e == 1038 for e, _ in lev), f'with the portal sound (level event 1038, {lev})')
    print('done')

if __name__ == '__main__':
    main()
