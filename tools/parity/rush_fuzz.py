#!/usr/bin/env python3
"""Several things done at once, or too late, as games on slow connections do them.

  rush_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY SEED BATCHES REPORTS

Built on told_fuzz.py (its settings work here too): vanilla, a second vanilla and Flint side by side. Ann and Bob send two to six
packets in one go, so that all of them come in within one tick: they open a chest twice, click in a screen that has just closed, or
in one whose block is being broken, throw things away while they change what they hold, close a screen they do not have, and answer to teleports late. All that
three players are told must be the same, and so must what is in the containers and what they carry.
WITH=mobs: the same around a trader, a donkey with a chest, and carts and boats with chests.
"""
import os
import random
import struct
import time

import command_fuzz as cz
import told_fuzz as tf
from decor_fuzz import lp_vec3
from javabot import pos_long, vi

SEED, LENGTH = tf.SEED, tf.LENGTH
STUFF = 'Items:[{Slot:0b,id:"stone",count:5},{Slot:1b,id:"coal",count:3},{Slot:2b,id:"stick",count:9}]'
BLOCKS = {(3, -60, 3): (f'chest{{{STUFF}}}', 27), (3, -60, 4): ('ender_chest', 27), (-3, -60, 3): (f'dispenser[facing=up]{{{STUFF}}}', 9), (4, -60, 1): (f'furnace{{{STUFF.replace("stone", "beef")}}}', 3), (-4, -60, 1): (f'hopper[facing=up]{{{STUFF}}}', 5),
          (4, -60, -1): (f'brewing_stand{{{STUFF}}}', 5), (2, -60, -3): ('crafting_table', 10), (-2, -60, -3): (f'crafter{{{STUFF}}}', 10), (0, -60, -4): ('anvil', 3), (-3, -60, -2): (f'shulker_box{{{STUFF}}}', 27), (1, -60, 4): ('stonecutter', 2),
          (4, -60, 0): (f'barrel{{{STUFF}}}', 27), (-1, -60, 4): ('lectern[has_book=true]{Book:{id:"written_book",components:{written_book_content:{title:"t",author:"a",pages:["1","2","3"]}}}}', 1), (3, -60, -2): ('grindstone[face=floor]', 3)}
PLAIN = {'0 -61 1': 1, '1 -61 -1': 1, '2 -61 2': 1}
HAVE = 'stone stick coal oak_planks cobblestone apple bread iron_sword bow arrow shield snowball ender_pearl water_bucket bucket torch oak_boat chest iron_helmet paper diamond_pickaxe lapis_lazuli iron_ingot'.split()
KINDS = 'player cow villager'.split()
MOBS = os.environ.get('WITH') == 'mobs'
STILL = 'NoAI:1b,Silent:1b,PersistenceRequired:1b,Health:60f,attributes:[{id:max_health,base:60},{id:knockback_resistance,base:1}]'
OFFERS = ','.join(f'{{buy:{{id:"{a}",count:{n}}},sell:{{id:"{b}",count:{k}}},maxUses:{m},rewardExp:0b}}' for a, n, b, k, m in (('stick', 2, 'emerald', 1, 3), ('coal', 1, 'bread', 3, 99), ('stone', 5, 'iron_sword', 1, 2)))
# Whose screen it is, where they stand, their data, and how many slots the screen has.
OWNERS = {
    'villager': ('-1.5 -60 1.5', f'{STILL},VillagerData:{{profession:"farmer",level:5,type:"plains"}},Offers:{{Recipes:[{OFFERS}]}}', 3),
    'donkey': ('0.5 -60 3', f'{STILL},Tame:1b,ChestedHorse:1b,Items:[{{Slot:0b,id:"stone",count:5}},{{Slot:3b,id:"coal",count:3}}],equipment:{{saddle:{{id:"saddle"}}}}', 17),
    'chest_minecart': ('3 -60 0.5', STUFF, 27),
    'hopper_minecart': ('-1.5 -60 -1.5', f'Enabled:0b,{STUFF}', 5),
    'oak_chest_boat': ('0.5 -60 -2.5', STUFF, 27),
}
if MOBS: KINDS = ['player', *OWNERS]


class Maker:
    def __init__(self, r):
        self.r, self.last, self.owner = r, next(iter(BLOCKS)), 'villager'

    def act(self):
        r = self.r
        of = lambda *a: r.choice(a)
        if r.random() < 0.25: self.last = of(*BLOCKS)
        if r.random() < 0.25: self.owner = of(*OWNERS)
        at = ','.join(map(str, self.last))
        size = OWNERS[self.owner][2] if MOBS else BLOCKS[self.last][1]
        slot = of(0, 1, 2, size - 1, size, size + 1, size + 27, size + 27, size + 28, size + 29, size + 35, -999, 36, 37, 45)
        click = f'click,{slot},{of("0,0", "0,0", "1,0", "0,1", "0,1", "0,2", "3,2", "40,2", "0,4", "1,4", "0,6") if slot != -999 else of("0,0", "1,0")}'
        ground = of('0,-61,1', '1,-61,-1', '2,-61,2')
        who = KINDS.index(self.owner)
        if MOBS and r.random() < 0.7:
            return of(f'touch,{who}', f'touch,{who}', f'touch,{who}', click, click, click, click, click, 'close', 'close', f'trade,{of(0, 1, 2, 2, 3)}', f'trade,{of(0, 1, 2)}', f'hit,{who}', 'own', 'own', 'input,32', 'input,0', f'use,{at}',
                      f'late,{of(1, 2)},{slot},{of("0,0", "0,1", "1,4") if slot != -999 else "0,0"}', f'shut,{of(0, 1, 2)}')
        return of(f'use,{at}', f'use,{at}', f'use,{at}', click, click, click, click, click, f'late,{of(1, 2)},{slot},{of("0,0", "0,1", "1,4") if slot != -999 else "0,0"}', 'close', 'close', f'shut,{of(0, 1, 2)}', f'hold,{r.randrange(9)}', 'swap', f'drop,{of(3, 4)}',
                  f'dig,{of(at, ground)}', f'dug,{of(at, ground)}', f'stop,{at}', 'throw,0', 'throw,1', 'let', f'use,{ground}', f'off,{of(at, ground)}', f'hit,{r.randrange(3)}', f'touch,{r.randrange(3)}', 'swing', f'input,{of(0, 32)}', f'button,{r.randrange(4)}',
                  f'name,{of("x", "y")}', 'fill', 'late', 'late', 'here', 'here')

    def step(self):
        r = self.r
        of = lambda *a: r.choice(a)
        w = of('Ann', 'Ann', 'Ann', 'Bob')
        at = ' '.join(map(str, self.last))
        k = r.random()
        e = f'@e[type={self.owner},limit=1]'
        if MOBS and k > 0.8 and r.random() < 0.7:
            return of(f'data get entity {e} {of("Items", "Offers", "Inventory", "Passengers")}', f'data get entity {e} Items', f'kill {e}', f'damage {e} {of(1, 5, 100)}', f'tp {e} {OWNERS[self.owner][0]}', f'tp {e} {of("0.5 -60 7", "0.5 -60 5.5")}',
                      f'ride {w} mount {e}', f'ride {w} dismount', f'data merge entity {e} {{{of("ChestedHorse:0b", "Tame:0b", "Items:[]", "Tame:1b,ChestedHorse:1b", "Offers:{Recipes:[]}")}}}', f'item replace entity {e} {of("container.0", "horse.0", "saddle")} with {of("coal", "stick", "saddle")} 2',
                      f'summon {self.owner} {OWNERS[self.owner][0]} {{{OWNERS[self.owner][1]}}}', f'give {w} {of("stick", "coal", "stone")} 9')
        if k < 0.68: return f'!{w} ' + ' '.join(self.act() for _ in range(of(1, 2, 2, 3, 3, 4, 6)))
        if k < 0.80: return f'item replace entity {w} {of("hotbar.0", "hotbar.1", "hotbar.8", "weapon.mainhand", "weapon.offhand", "inventory.0", "player.cursor")} with {of(*HAVE)} {of(1, 1, 3)}'
        if k < 0.90: return of(f'data get block {at} Items', f'data get entity {w} Inventory', f'data get entity {w} EnderItems', f'data get entity {w} equipment')
        return of(f'setblock {at} {of("air", BLOCKS[self.last][0], BLOCKS[self.last][0])} {of("replace", "destroy")}', f'tp {w} {of("0.5 -60 0.5", "0.5 -60 9.5", "1.5 -60 1.5")}', f'gamemode {of("survival", "survival", "creative", "spectator", "adventure")} {w}', f'clear {w} {of(*HAVE)}', f'damage {w} {of(1, 30)}',
                  f'item replace block {at} container.0 with {of(*HAVE)} 2', f'xp add {w} 5 levels', 'kill @e[type=item]')


def steps(n):
    m = Maker(random.Random(SEED * 100000 + n))
    return [m.step() for _ in range(LENGTH)]


class Gather:
    """Stands in for a socket while packets are gathered."""
    def __init__(self, sock): self.sock, self.all = sock, b''
    def sendall(self, d): self.all += d
    def __getattr__(self, k): return getattr(self.sock, k)


class Side(tf.Side):
    def begin(self):
        s = self.server
        for c in ('gamerule block_drops true', 'gamerule spawn_monsters false', 'gamerule fire_spread_radius_around_player 0', 'gamerule natural_health_regeneration false', 'gamerule immediate_respawn true', 'gamerule keep_inventory true', 'gamerule random_tick_speed 0',
                  'difficulty normal', 'time set noon', 'setworldspawn 0 -60 0', 'gamemode survival @a', 'effect clear @a', 'clear @a', 'xp set @a 0 levels', 'xp set @a 0 points', 'effect give @a instant_health 1 5', 'effect give @a saturation 1 20',
                  'execute in overworld run tp Ann 0.5 -60 0.5 0 0', 'execute in overworld run tp Bob 1.5 -60 1.5 180 0', 'fill -8 -60 -8 8 -52 8 air', 'fill -8 -61 -8 8 -61 8 stone'): s.cmd(c)
        for b in self.bots[:2]:
            self.here(b)
            b.close()
            b.send(43, b'\0')
            b.send(54, struct.pack('>h', 0))
        time.sleep(0.3)
        for _ in range(2): s.cmd('kill @e[type=!player]')
        s.cmd('clear @a')
        for w in ('Ann', 'Bob'):
            for i in range(27): s.cmd(f'item replace entity {w} enderchest.{i} with air')
        for p, (b, _) in BLOCKS.items(): s.cmd(f'setblock {" ".join(map(str, p))} {b}')
        for kind, (place, data, _) in OWNERS.items() if MOBS else (): s.cmd(f'summon {kind} {place} {{{data}}}')
        for i, kind in enumerate([] if MOBS else KINDS[1:]): s.cmd(f'summon {kind} {(-1.5, 0.5)[i]} -60 {(1.5, 2.5)[i]} {{NoAI:1b,Silent:1b,PersistenceRequired:1b,Health:60f,attributes:[{{id:max_health,base:60}},{{id:knockback_resistance,base:1}}],VillagerData:{{profession:farmer,level:1,type:plains}},Xp:1}}')
        super().begin()

    def here(self, bot):
        """The answers to teleports that were kept back go out."""
        if not hasattr(bot, 'kept'):
            say = bot.send

            def send(pid, data=b''):
                if pid == 0 and bot.kept is not None: bot.kept.append((pid, data))
                else: say(pid, data)
            bot.kept, bot.send = None, send
        kept, bot.kept = bot.kept, None
        for x in kept or []: bot.send(*x)

    def cmd(self, c):
        if not c.startswith('!'): return super().cmd(c)
        who, *acts = c[1:].split(' ')
        bot = next(b for b in self.bots if b.name == who)
        sock = bot.sock
        bot.sock = g = Gather(sock)
        window, state = bot.window, bot.state_id
        try:
            for a in acts: self.act(bot, window, state, *a.split(','))
        finally: bot.sock = sock
        sock.sendall(g.all)
        time.sleep(3 / tf.RATE)
        return ''

    def act(self, bot, window, state, what, *more):
        n = [int(v) for v in more if v.lstrip('-').isdigit()]
        block = lambda: pos_long(*n[:3])
        if what in ('use', 'off', 'throw', 'dig', 'dug', 'stop'): bot.dig_seq += 1
        if what in ('use', 'off'): bot.send(66, vi(int(what == 'off')) + block() + vi(1) + struct.pack('>fff', 0.5, 1.0, 0.5) + b'\0\0' + vi(bot.dig_seq))
        elif what == 'throw': bot.send(67, vi(n[0]) + vi(bot.dig_seq) + struct.pack('>ff', 180.0 if bot.name == 'Bob' else 0.0, 0.0))
        elif what == 'click': bot.send(18, vi(window) + vi(state) + struct.pack('>h', n[0]) + bytes([n[1]]) + vi(n[2]) + vi(0) + b'\0')
        elif what == 'late' and more: bot.send(18, vi(max(window - n[0], 0)) + vi(state) + struct.pack('>h', n[1]) + bytes([n[2]]) + vi(n[3]) + vi(0) + b'\0')
        elif what == 'close': bot.send(19, vi(window))
        elif what == 'shut': bot.send(19, vi(max(window - n[0], 0)))
        elif what in ('dig', 'dug', 'stop'): bot.send(41, vi({'dig': 0, 'stop': 2, 'dug': 3}[what]) + block() + b'\1' + vi(bot.dig_seq))
        elif what in ('drop', 'swap', 'let'): bot.send(41, vi({'swap': 8, 'let': 6}.get(what) or n[0] + 1) + pos_long(0, 0, 0) + b'\0' + vi(0))
        elif what == 'hold': bot.send(54, struct.pack('>h', n[0]))
        elif what == 'input': bot.send(43, bytes([n[0]]))
        elif what == 'swing': bot.send(46)
        elif what == 'here': self.here(bot)
        elif what == 'late' and not more: bot.kept = bot.kept or []
        elif what == 'own': bot.send(42, vi(bot.id) + vi(5) + vi(0))
        elif what == 'trade': bot.send(52, vi(n[0]))
        elif what == 'button': bot.send(17, vi(window) + vi(n[0]))
        elif what == 'name': bot.send(49, vi(1) + more[0].encode())
        elif what == 'fill': bot.send(39, vi(window) + vi(3) + b'\0')
        elif what in ('hit', 'touch'):
            near = sorted((KINDS.index(bot.ent(i)), *(round(v / 4096, 1) for v in s.at), i) for i, s in list(bot.stands.items()) if bot.ent(i) in KINDS)
            if near:
                e = next((x[-1] for x in near if x[0] == n[0]), None) if MOBS else near[n[0] % len(near)][-1]
                if e is None: return
                bot.send(1, vi(e)) if what == 'hit' else bot.send(26, vi(e) + vi(0) + lp_vec3(0.0, 0.5, 0.0) + b'\0')


if __name__ == '__main__':
    tf.main(Side, steps)
