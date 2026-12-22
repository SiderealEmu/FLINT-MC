#!/usr/bin/env python3
"""Random hardships for players on a vanilla server and on Flint: damage of every kind, armour,
enchantments, effects, attributes, hunger, things to stand in. What a player's data says of
health, hunger, effects, armour and so on is compared after every event, to the tick.

  player_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS VANILLA_WORLD FLINT_WORLD [rounds] [first seed]

Both servers: a fresh superflat world, offline mode, spawn protection off. Eight players stand in
places of their own; every one starts each round newly born and has a chain of functions (written
into both worlds as a data pack) run for it. A round is the same for the same seed. Enchantments
that roll dice (unbreaking, thorns, respiration) are left out, and what goes by a player's age
(peaceful's healing, endless poison). How long somebody burns after standing in fire is a throw of
dice too: only whether they burn is compared.
"""
import json
import os
import random
import re
import shutil
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import javabot
from javabot import vi
from java_diff import Bot
from machine_fuzz import split
from vanilla_run import Rcon

N = 8
FIELDS = ['Health', 'AbsorptionAmount', 'foodLevel', 'foodSaturationLevel', 'foodExhaustionLevel', 'foodTickTimer', 'active_effects', 'equipment', 'HurtTime', 'DeathTime', 'Fire', 'Air', 'TicksFrozen']
KINDS = '''arrow bad_respawn_point cactus campfire cramming dragon_breath drown dry_out ender_pearl explosion fall falling_anvil falling_block falling_stalactite fireball fireworks fly_into_wall freeze generic generic_kill
hot_floor in_fire in_wall indirect_magic lava lightning_bolt mace_smash magic mob_attack mob_attack_no_aggro mob_projectile on_fire out_of_world outside_border player_attack player_explosion sonic_boom spear spit stalagmite starve
sting sweet_berry_bush thorns thrown trident unattributed_fireball wind_charge wither wither_skull'''.split()
EFFECTS = '''absorption bad_omen blindness darkness fire_resistance glowing haste health_boost hunger instant_damage instant_health invisibility jump_boost levitation luck mining_fatigue nausea night_vision poison regeneration resistance
saturation slow_falling slowness speed strength unluck water_breathing weakness wither'''.split()
ARMOUR = {'head': ['iron_helmet', 'golden_helmet', 'diamond_helmet', 'netherite_helmet', 'turtle_helmet', 'leather_helmet', 'carved_pumpkin'], 'chest': ['iron_chestplate', 'golden_chestplate', 'diamond_chestplate', 'netherite_chestplate', 'elytra', 'copper_chestplate'],
          'legs': ['iron_leggings', 'chainmail_leggings', 'diamond_leggings', 'netherite_leggings', 'leather_leggings'], 'feet': ['iron_boots', 'golden_boots', 'diamond_boots', 'netherite_boots', 'leather_boots']}
ENCHANTS = ['protection', 'fire_protection', 'blast_protection', 'projectile_protection']
ATTRIBUTES = {'max_health': [4, 10, 20, 40, 100], 'armor': [0, 5, 20], 'armor_toughness': [0, 8], 'max_absorption': [0, 6, 20], 'burning_time': [0, 0.5, 2], 'luck': [0, 1], 'oxygen_bonus': [0, 1]}
FEET = ['water', 'lava', 'fire', 'soul_fire', 'powder_snow', 'campfire', 'wither_rose', 'cobweb', 'sweet_berry_bush[age=3]', 'cactus']


def event(r, me):
    """One thing that happens, as commands."""
    what = r.random()
    if what < 0.38:
        kind = r.choice(KINDS)
        s = f'damage {me} {r.choice([0, 0.4, 1, 2, 3.5, 5, 8, 12, 19, 30])} minecraft:{kind}'
        return [s + r.choice(['', '', '', f' at ~ ~ ~{r.choice([-2, 2])}', ' by @e[tag=pig,limit=1]', ' by @e[tag=pig,limit=1]'])]
    if what < 0.68:
        e = r.choice(EFFECTS)
        if r.random() < 0.15: return [f'effect clear {me} ' + r.choice(['', e])]
        return [f'effect give {me} {e} {r.choice([1, 2, 5, 12, 30, 1000])} {r.choice([0, 0, 1, 2, 4, 9, 40])}' + r.choice(['', ' true'])]
    if what < 0.8:
        slot = r.choice(list(ARMOUR))
        if r.random() < 0.15: return [f'item replace entity {me} armor.{slot} with air']
        item = r.choice(ARMOUR[slot])
        extra = []
        if r.random() < 0.6 and item != 'carved_pumpkin':
            some = r.sample(ENCHANTS, r.choice([1, 1, 2, 4]))
            extra.append('enchantments={' + ','.join(f'{e}:{r.randint(1, 4)}' for e in some) + '}')
        if r.random() < 0.3 and item != 'carved_pumpkin':
            extra.append(f'max_damage={r.choice([3, 20])}')
        return [f'item replace entity {me} armor.{slot} with {item}' + (f'[{",".join(extra)}]' if extra else '')]
    if what < 0.88:
        a = r.choice(list(ATTRIBUTES))
        return [f'attribute {me} {a} base set {r.choice(ATTRIBUTES[a])}']
    if what < 0.97:
        feet = r.choice(FEET)
        if r.random() < 0.25: return ['setblock ~ ~ ~ air', 'setblock ~ ~1 ~ stone', ]
        more = ['setblock ~ ~1 ~ ' + feet] if feet in ('water', 'lava', 'powder_snow') and r.random() < 0.7 else []
        return ['setblock ~ ~1 ~ air', 'setblock ~ ~ ~ ' + feet] + more
    return ['setblock ~ ~1 ~ air', 'setblock ~ ~ ~ air', f'experience add {me} {r.choice([3, 50])}']


class Case:
    """A player's round: [(ticks to wait, commands)]."""
    def __init__(self, r, k):
        me = f'P{k}'
        self.steps = [(80, [f'gamemode survival {me}'])]
        for _ in range(r.randint(7, 11)):
            cmds = []
            for _ in range(r.choice([1, 1, 1, 2, 3])): cmds += event(r, me)
            self.steps.append((r.choice([1, 2, 5, 9, 10, 11, 15, 20, 20, 40, 80, 170]), cmds))
        self.steps.append((r.choice([10, 60, 100]), []))

    def files(self, seed, k):
        me, at = f'P{k}', place(k)
        for i, (_, cmds) in enumerate(self.steps):
            lines = [f'execute positioned {at} run {c}' for c in cmds]
            for when in ('b', 'a') if cmds else 'b':
                note = [f'data modify storage f:p{k} s append value {{}}'] + [f'data modify storage f:p{k} s[-1].{x} set from entity {me} {x}' for x in FIELDS]
                lines = note + lines if when == 'b' else lines + note
            if i + 1 < len(self.steps): lines.append(f'schedule function f:s{seed}_{k}_{i + 1} {self.steps[i + 1][0]}t')
            else: lines.append(f'scoreboard players add done f 1')
            yield f's{seed}_{k}_{i}', lines


def place(k):
    return f'{k % 4 * 6 + 0.5} -60 {k // 4 * 6 + 0.5}'


class Player(Bot):
    """Is born again only when asked."""
    dead = False

    def on_packet(self, pid, data):
        super().on_packet(pid, data)
        if self.state == 'play' and self.names.get(pid) == 'player_combat_kill': self.dead = True

    def again(self):
        self.dead = False
        self.send(12, vi(0))
        self.send(44, b'')


class Side:
    def __init__(self, ports, password, world, functions):
        port, rcon = ports.split(':')
        self.rcon = Rcon(int(rcon), password)
        pack = os.path.join(world, 'datapacks', 'player_fuzz')
        shutil.rmtree(pack, ignore_errors=True)
        os.makedirs(pack + '/data/f/function')
        json.dump({'pack': {'description': 'player_fuzz', 'min_format': 129, 'max_format': 129}}, open(pack + '/pack.mcmeta', 'w'))
        for name, lines in functions: open(f'{pack}/data/f/function/{name}.mcfunction', 'w').write('\n'.join(lines) + '\n')
        c = self.rcon.cmd
        for x in ('reload', 'datapack enable "file/player_fuzz"', 'tick unfreeze', 'gamerule respawn_radius 0', 'gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'gamerule advance_weather false', 'gamerule show_death_messages false', 'gamerule block_drops false',
                  'gamerule send_command_feedback false', 'gamerule fire_spread_radius_around_player 0', 'time set 1000', 'gamerule advance_time false', 'scoreboard objectives add f dummy', 'kill @e[type=!player]', 'fill -8 -60 -8 40 -55 40 air',
                  'summon pig -4 -60 -4 {NoAI:1b,Tags:["pig"],Invulnerable:1b}'):
            c(x)
        self.bots = []
        for k in range(N):
            javabot.PORT = int(port)
            b = Player(f'P{k}')
            self.bots.append(b)
            b.pump(0.5)
            b.sock.settimeout(0.002)
        self.on = True
        self.lock = threading.Lock()
        self.hand = threading.Thread(target=self.pump, daemon=True)
        self.hand.start()

    def pump(self):
        while self.on:
            for b in self.bots:
                if self.on: b.pump(0.004); b.log.clear()

    def until(self, what, secs=30):
        end = time.time() + secs
        while not what():
            if time.time() > end: return False
            time.sleep(0.02)
        return True

    def play(self, seed, rules):
        c = self.rcon.cmd
        c('tick rate 100')
        for x in rules: c(x)
        c('scoreboard players set done f 0')
        # (Flames, lava and cobblestone of the round before.)
        c('fill -8 -60 -8 40 -55 40 air')
        c('fill -8 -61 -8 40 -61 40 grass_block')
        for k in range(N):
            c(f'data modify storage f:p{k} s set value []')
        time.sleep(0.2)
        c('gamemode survival @a')
        for b in self.bots: b.again()
        time.sleep(0.3)
        for b in self.bots: b.dead = False
        for k in range(N):
            for x in ATTRIBUTES: c(f'attribute P{k} {x} base reset')
        c('kill @a')
        if not self.until(lambda: all(b.dead for b in self.bots), 10): return 'somebody would not die'
        for b in self.bots: b.again()
        if not self.until(lambda: all('20.0f' in c(f'data get entity P{k} Health') for k in range(N)), 10): return 'nobody came back ' + str([c(f'data get entity P{k} Health')[-40:] for k in range(N)])
        for k in range(N): c(f'tp P{k} {place(k)} 0 0')
        c('kill @e[type=!player,type=!pig]')
        c('tick rate 1000')
        c(f'function f:go{seed}')
        if not self.until(lambda: re.search(rf'\b{N}\b', c('scoreboard players get done f')), 60): return 'not done'
        return [split(re.sub(r'^.*?contents: ', '', c(f'data get storage f:p{k} s'), flags=re.S)) for k in range(N)]


def tidy(said):
    out = {}
    for f in split(said):
        k, _, v = f.partition(': ')
        out[k] = ', '.join(sorted(split(v))) if k in ('active_effects', 'equipment') else v
    if not out.get('equipment'): out.pop('equipment', None)
    out['Fire'] = 'burns' if int(out.get('Fire', '0s')[:-1]) > 0 else 'no'
    return out


def main():
    a = sys.argv
    reports = a[4]
    javabot.HOST = '127.0.0.1'
    packets = json.load(open(os.path.join(reports, 'packets.json')))
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['play']['clientbound'].items()}
    for reg, v in json.load(open(os.path.join(reports, 'registries.json'))).items():
        Bot.kinds[reg.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    rounds, first = int(a[7]) if len(a) > 7 else 1, int(a[8]) if len(a) > 8 else 1
    cases, rules, functions = {}, {}, []
    for seed in range(first, first + rounds):
        r = random.Random(seed)
        yes = lambda p: str(r.random() < p).lower()
        rules[seed] = [f'difficulty {r.choice(["easy", "normal", "hard"])}', f'gamerule natural_health_regeneration {yes(0.7)}', f'gamerule fire_damage {yes(0.9)}', f'gamerule drowning_damage {yes(0.9)}',
                       f'gamerule fall_damage {yes(0.8)}', f'gamerule freeze_damage {yes(0.6)}', f'gamerule pvp {yes(0.8)}']
        # When frost bites goes by the player's age: no powder snow where it bites.
        FEET[:] = [x for x in FEET if x != 'powder_snow'] + ['powder_snow'] * ('freeze_damage false' in rules[seed][5])
        cases[seed] = [Case(r, k) for k in range(N)]
        for k, case in enumerate(cases[seed]): functions += case.files(seed, k)
        # (All in the same tick: water reaches the neighbours.)
        functions.append((f'go{seed}', [f'schedule function f:s{seed}_{k}_0 100t' for k in range(N)]))
    sides = [Side(a[1 + i], a[3], a[5 + i], functions) for i in (0, 1)]
    bad = looks = 0
    t0 = time.time()
    for seed in range(first, first + rounds):
        got = [None, None]
        def go(i):
            try: got[i] = sides[i].play(seed, rules[seed])
            except Exception as e: got[i] = f'{type(e).__name__}: {e}'
        ts = [threading.Thread(target=go, args=(i,)) for i in (0, 1)]
        for t in ts: t.start()
        for t in ts: t.join()
        if isinstance(got[0], str) or isinstance(got[1], str):
            print(f'seed {seed}: vanilla {str(got[0])[:200]} / flint {str(got[1])[:200]}')
            bad += 1
            continue
        for k in range(N):
            v, f = got[0][k], got[1][k]
            looks += len(v)
            for i, (x, y) in enumerate(zip(v, f)):
                x, y = tidy(x), tidy(y)
                # (What becomes of the dead is nobody's business.)
                if x.get('Health') == y.get('Health') == '0.0f': break
                if x != y:
                    bad += 1
                    diff = {q: (x.get(q), y.get(q)) for q in FIELDS if x.get(q) != y.get(q)}
                    steps = cases[seed][k].steps
                    print(f'seed {seed} P{k} look {i} ({"before" if i % 2 == 0 else "after"} step {i // 2}): {diff}\n   rules {rules[seed]}\n   steps {steps[:i // 2 + 1]}\n   last alike {tidy(v[i - 1]) if i else ""}')
                    break
            else:
                if len(v) != len(f): print(f'seed {seed} P{k}: {len(v)} looks on vanilla, {len(f)} on Flint'); bad += 1
    for s in sides:
        s.on = False
        s.hand.join()
        s.rcon.cmd('tick rate 20')
    print(f'{rounds} rounds, {rounds * N} lives, {looks} looks in {time.time() - t0:.0f} s: {bad} differ')


if __name__ == '__main__':
    main()
