#!/usr/bin/env python3
"""Mob spawners, trial spawners and vaults at random, on a vanilla server and on Flint: players come
and go at the edge of their reach, behind walls, sneaking in other game modes and with bad omens; mobs
are killed, settings changed and blocks swapped while they work, keys are put into vaults.

  spawner_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS [rounds] [first seed]

Works like power_fuzz.py (servers, CASES=seed/k, SHOW=1), with a second player for some cases. Compared
after every step: what the block says of itself, its state, the mobs and things lying around, the
effects of the players and what they are told. Mobs come to life at a given place and loot is one thing,
so no dice show. ONLY=spawner, trial or vault.
"""
import os
import random
import re
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import power_fuzz as base
from javabot import pos_long, vi
from machine_fuzz import split
from power_fuzz import LANES, TOP

base.PLAYERS = 2 * LANES
base.STEPS = [1, 19, 20, 5, 35, 20, 40, 60, 100, 21, 160, 39]
base.HEARD = {'block', 'sound', 'sound_entity', 'update_mob_effect', 'remove_mob_effect', 'block_entity_data', 'entity_event', 'level_event', 'block_event', 'block_update', 'container_set_slot', 'award_stats'}
MOBS = ['cow', 'pig', 'zombie', 'skeleton', 'spider', 'silverfish', 'slime', 'chicken', 'armor_stand', 'bee', 'witch', 'creeper']
LOOT = ['blocks/stone_bricks', 'blocks/diamond_block', 'blocks/oak_planks', 'entities/player']
WALLS = ['stone', 'glass', 'air', 'oak_fence', 'tinted_glass', 'copper_grate', 'barrier', 'water', 'oak_leaves', 'iron_bars']
KEYS = ['trial_key', 'ominous_trial_key', 'stick', 'diamond']


def some(r, **fields):
    """Some of the fields, as text."""
    return ','.join(f'{n}:{v}' for n, v in fields.items() if v is not None and r.random() < .8)


def life(r, x, alone=False):
    """The data of what comes to life."""
    mob = r.choice(MOBS)
    at = r.choice([(1, 1), (-1, 2), (2, 0), (-2, -1), (3, 3), (0, 2)])
    y = r.choice([0, 0, 0, 1, -1, -2, 2])
    entity = f'{{id:"minecraft:{mob}",Pos:[{x + at[0] + .5}d,{TOP + y}d,{at[1] + .5}d],NoAI:1b,NoGravity:1b,Silent:1b' + (',Invisible:1b' if mob == 'armor_stand' else '') + (',Size:1' if mob == 'slime' else '') + '}'
    rules = r.choice([None, '{}', '{}', '{}', '{block_light_limit:{min_inclusive:0,max_inclusive:7}}', '{sky_light_limit:{min_inclusive:0,max_inclusive:7}}', '{block_light_limit:0,sky_light_limit:15}'])
    # (Without rules of its own a monster throws dice about the light.)
    if rules is None and mob not in ('cow', 'pig', 'chicken', 'armor_stand'): rules = '{}'
    more = f',custom_spawn_rules:{rules}' if rules else ''
    if r.random() < .15 and mob in ('zombie', 'skeleton'): more += ',equipment:{loot_table:"minecraft:blocks/diamond_block",slot_drop_chances:0f}'
    return f'{{entity:{entity}{more}}}', mob


def spawner(r, x):
    data, mob = life(r, x)
    wait = r.choice([5, 20, 40, 60, 100])
    reach = r.choice([4, 8, 16, 16])
    fields = f'Delay:{r.choice([0, 1, 20, 30, -1])}s,MinSpawnDelay:{wait}s,MaxSpawnDelay:{r.choice([wait, wait, wait - 3])}s,SpawnData:{data},' + some(
        r, SpawnCount=f'{r.choice([0, 1, 2, 4])}s', MaxNearbyEntities=f'{r.choice([1, 3, 6])}s', RequiredPlayerRange=f'{reach}s', SpawnRange=f'{r.choice([1, 2, 4])}s', SpawnPotentials=f'[{{weight:1,data:{data}}}]')
    if 'RequiredPlayerRange' not in fields: reach = 16

    def change():
        return r.choice([
            f'data merge block {x} {TOP} 0 {{Delay:{r.choice([0, 3, 50])}s}}', f'data merge block {x} {TOP} 0 {{RequiredPlayerRange:{r.choice([2, 6, 20])}s}}', f'data merge block {x} {TOP} 0 {{SpawnData:{life(r, x)[0]}}}',
            f'data merge block {x} {TOP} 0 {{SpawnCount:{r.choice([1, 3])}s,MaxNearbyEntities:{r.choice([2, 8])}s}}', f'setblock {x} {TOP} 0 {r.choice(["air", "spawner", "stone"])}'])
    return [f'setblock {x} {TOP} 0 spawner{{{fields}}}'], change, reach, [mob]


def trial(r, x):
    mobs = []

    def config():
        data, mob = life(r, x)
        mobs.append(mob)
        many = r.choice([None, None, f'[{{weight:1,data:{data}}}]'])
        return '{' + some(r, spawn_range=r.choice([1, 4]), total_mobs=f'{r.choice([1, 2, 3, 4.6, 0])}f', simultaneous_mobs=f'{r.choice([1, 2, 3, 1.5])}f', total_mobs_added_per_player=f'{r.choice([0, 1, .5])}f',
                          simultaneous_mobs_added_per_player=f'{r.choice([0, 1])}f', ticks_between_spawn=r.choice([1, 10, 20, 40])) + ',' * 0 + '|' + (f'spawn_potentials:{many or f"[{{weight:1,data:{data}}}]"},' if r.random() < .93 else '') + (
            f'loot_tables_to_eject:[{{weight:1,data:"minecraft:{r.choice(LOOT)}"}}],items_to_drop_when_ominous:"minecraft:{r.choice(LOOT)}"') + '}'
    # (A comma only where both parts have something.)
    tidy = lambda c: re.sub(r'^\{\|', '{', c).replace('|', ',')
    reach = r.choice([5, 8, 14, 14, 20])
    fields = f'normal_config:{tidy(config())},ominous_config:{tidy(config())},required_player_range:{reach},target_cooldown_length:{r.choice([0, 20, 40, 100, 300, 36000])}'
    if r.random() < .15: fields += r.choice([',total_mobs_spawned:2', ',cooldown_ends_at:1L', ',registered_players:[]'])
    state = r.choice(['', '', '', '[ominous=true]', '[trial_spawner_state=active]', '[trial_spawner_state=waiting_for_players]', '[trial_spawner_state=cooldown]', '[trial_spawner_state=waiting_for_reward_ejection]', '[trial_spawner_state=ejecting_reward]'])

    def change():
        return r.choice([f'setblock {x} {TOP} 0 {r.choice(["air", "trial_spawner"])}', f'data merge block {x} {TOP} 0 {{required_player_range:{r.choice([3, 10, 30])}}}', f'data merge block {x} {TOP} 0 {{target_cooldown_length:{r.choice([5, 200])}}}',
                         f'data merge block {x} {TOP} 0 {{normal_config:{tidy(config())}}}', f'setblock {x} {TOP} 0 trial_spawner[ominous={r.choice(["true", "false"])},trial_spawner_state=active]'])
    return [f'setblock {x} {TOP} 0 trial_spawner{state}{{{fields}}}'], change, reach, mobs


def vault(r, x):
    on = r.choice([2, 4, 4, 6])
    off = on + r.choice([0, .5, 3])
    key = r.choice(KEYS)
    fields = f'config:{{loot_table:"minecraft:{r.choice(LOOT[:3])}",activation_range:{on}d,deactivation_range:{off}d,key_item:{{id:"minecraft:{key}",count:{r.choice([1, 1, 2])}}}' + (
        f',override_loot_table_to_display:"minecraft:{r.choice(LOOT)}"' if r.random() < .4 else '') + '}'
    state = r.choice(['', '', '[ominous=true]', '[facing=east]', '[vault_state=active]', '[vault_state=unlocking]', '[vault_state=ejecting]'])

    def change():
        return r.choice([f'setblock {x} {TOP} 0 {r.choice(["air", "vault"])}', f'data merge block {x} {TOP} 0 {{server_data:{{rewarded_players:[]}}}}', f'data merge block {x} {TOP} 0 {{config:{{activation_range:1d}}}}',
                         f'data modify block {x} {TOP} 0 server_data.items_to_eject set value [{{id:"minecraft:apple",count:2}},{{id:"minecraft:stick",count:1}}]'])
    return [f'setblock {x} {TOP} 0 vault{state}{{{fields}}}'], change, on, key


def use(k, who, x, face):
    def go(side):
        b = side.bots[who]
        side.pump(0.15)  # (Clicks are not heard before the client has answered a teleport.)
        b.dig_seq += 1
        b.send(66, vi(0) + pos_long(x, TOP, 0) + vi(face) + struct.pack('>fff', .5, .5, .5) + b'\0\0' + vi(b.dig_seq))
        side.pump(0.1)
    go.__name__ = f'P{who} uses it'
    return go


def case(seed, k):
    r = random.Random(f's{seed}/{k}')
    x = 400 * k
    kind = os.environ.get('ONLY') or r.choice(['spawner', 'trial', 'trial', 'trial', 'vault', 'vault'])
    build, change, reach, extra = {'spawner': spawner, 'trial': trial, 'vault': vault}[kind](r, x)
    build = [f'setblock {x + r.choice([-1, 1])} {TOP} 0 {r.choice(WALLS)}'] * (r.random() < .3) + build

    def place():
        far = r.choice([1, 2, 2, 3, reach - 1, reach - .6, reach, reach + .4, reach + .8, reach + 1.2, reach + 5])
        a, b = r.choice([(1, 0), (-1, 0), (0, 1), (0, -1), (.707, .707)])
        return x + round(a * far, 3) + .5, TOP + r.choice([0, 0, 0, 1, -1]), round(b * far, 3) + .5
    who = [k] + [k + LANES] * (r.random() < .5)
    events = {}
    then = lambda i, *what: events.setdefault(i, []).extend(what)
    modes = ['survival'] * 5 + ['adventure', 'creative', 'spectator']
    omen = lambda p: f'effect give P{p} {r.choice(["bad_omen", "bad_omen", "trial_omen", "raid_omen"])} {r.choice([10, 1000])} {r.choice([0, 0, 1, 4])}'
    if len(who) > 1: then(r.choice([0, 0, 2, 4]), 'gamemode {} P{}'.format(r.choice(modes), who[1]), 'tp P{} {} {} {}'.format(who[1], *place()))
    if kind == 'trial' and r.random() < .4: then(r.choice([0, 0, 1, 4, 7]), omen(r.choice(who)))
    for i in range(1, len(base.STEPS)):
        p = r.choice(who)
        if r.random() < .2: then(i, 'tp P{} {} {} {}'.format(p, *place()))
        if r.random() < .06: then(i, f'gamemode {r.choice(modes)} P{p}')
        if kind == 'trial' and r.random() < .08: then(i, r.choice([omen(p), f'effect clear P{p}']))
        if r.random() < .07: then(i, change())
        if r.random() < .06: then(i, f'setblock {x + r.choice([-1, 1])} {TOP} 0 {r.choice(WALLS)}')
        if kind != 'vault' and r.random() < .5: then(i, f'kill @e[type=!player,type=!item,x={x},y={TOP},z=0,distance=..40{r.choice(["", ",limit=1,sort=nearest"])}]')
        if kind == 'vault' and r.random() < .6:
            key = r.choice([extra, extra, extra, r.choice(KEYS)])
            then(i, f'item replace entity P{p} weapon.mainhand with {key} {r.choice([1, 2, 5])}', use(k, p, x, r.randrange(6)))
    return {'kind': kind, 'x': x, 'build': build, 'at': place(), 'events': events, 'mode': r.choice(modes), 'who': who}


def words(text, now):
    """What a block says of itself, with moments counted from now and those it knows by number only."""
    text = re.sub(r'(cooldown_ends_at|next_mob_spawns_at|state_updating_resumes_at): (\d+)L', lambda m: f'{m[1]}: {"past" if int(m[2]) <= now else int(m[2]) - now}', text)
    ids = r'\[(?:\[I; [-\d, ]+\](?:, )?)*\]'
    text = re.sub(rf'current_mobs: ({ids})', lambda m: f'current_mobs: {m[1].count("I;")}', text)
    return re.sub(rf'(registered_players|connected_players): ({ids})', lambda m: f'{m[1]}: {sorted(re.findall(r"I; [^]]+", m[2]))}', text)


def fields(text, path=''):
    """Every single value in what a block says of itself, with its place."""
    if text.startswith('{'):
        out = [x for f in split(text) for x in fields(f.split(':', 1)[1].strip(), f'{path}.{f.split(":", 1)[0].strip()}')]
    elif text.startswith('[{'):
        out = [x for i, f in enumerate(split(text)) for x in fields(f, f'{path}[{i}]')]
    else: return [f'{path} {text}']
    return out or [f'{path} empty']


class Side(base.Side):
    def guests(self, cases):
        for c in cases.values():
            for p in c['who']: self.cmd(f'item replace entity P{p} weapon.mainhand with air')
        for k in range(LANES):
            p = k + LANES
            for s in (f'gamemode spectator P{p}', f'effect clear P{p}', f'attribute P{p} gravity base set 0', f'tp P{p} {400 * k + 60} {TOP} 0'): self.cmd(s)

    def __init__(self, *a):
        super().__init__(*a)
        self.cmd('gamerule mob_drops false')

    def unchanged(self, bot):
        """Leaves out blocks and what is in them told again as they were."""
        super().unchanged(bot)
        blocks, kept = bot.__dict__.setdefault('blocks', {}), []
        for entry in bot.log:
            if entry[1] in ('block_update', 'section_blocks_update', 'block_entity_data'):
                at, what = entry[2].split(') ', 1)
                # (A new block is told what it is anyway.)
                what = re.sub(r'"next_mob_spawns_at": 0.0(, )?', '', what)
                if what.endswith(' {}') or what.endswith(' {"shared_data": {}}'): continue
                # (Whatever nobody spoke of yet is air.)
                name = entry[1] if entry[1] == 'block_entity_data' else 'block'
                if blocks.get((name, at), '0' if name == 'block' else None) == what: continue
                blocks[name, at] = what
                # (In one packet or in two: Flint answers every command at once.)
                entry = (entry[0], name, entry[2])
            kept.append(entry)
        bot.log[:] = kept

    def look(self, k, c):
        x, now = c['x'], self.now()
        said = words(self.cmd(f'data get block {x} {TOP} 0'), now)
        out = [f'block {f}' for f in fields(said.split('data: ', 1)[-1])] + [self.effects(f'P{p}') for p in c['who']]
        for state, block in (('trial_spawner_state', 'trial_spawner'), ('vault_state', 'vault')):
            if 'passed' in self.cmd(f'execute if block {x} {TOP} 0 {block}'):
                for v in ('inactive waiting_for_players active waiting_for_reward_ejection ejecting_reward cooldown' if 'trial' in block else 'inactive active unlocking ejecting').split():
                    if 'passed' in self.cmd(f'execute if block {x} {TOP} 0 {block}[{state}={v}]'): out.append(f'state {v}')
                if 'passed' in self.cmd(f'execute if block {x} {TOP} 0 {block}[ominous=true]'): out.append('ominous')
        around = f'x={x},y={TOP},z=0,distance=..40'
        for what in MOBS + ['item', 'ominous_item_spawner', 'experience_orb']:
            if n := re.search(r'count: (\d+)', self.cmd(f'execute if entity @e[type={what},{around}]')): out.append(f'{n[1]} {what}')
        lying = {}
        for item in self.cmd(f'execute as @e[type=item,{around}] run data get entity @s Item').split('entity data: ')[1:]:
            n, kind = re.search(r'count: (\d+)', item), re.search(r'id: "([^"]+)"', item)
            lying[kind[1]] = lying.get(kind[1], 0) + int(n[1])
        for p in c['who']: out.append('hand ' + self.cmd(f'data get entity P{p} SelectedItem'))
        return out + [f'lies {n} {i}' for i, n in sorted(lying.items())]


base.case, base.SIDE = case, Side

if __name__ == '__main__':
    base.main()
