#!/usr/bin/env python3
"""What a player is told on joining, on vanilla and on Flint, after somebody changed the world's settings.

  join_fuzz.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS [rounds] [first seed]

A round gives both servers the same random commands, some while the player is there (effects, attributes,
experience, a hidden recipe ...) and some while they are away (rules, difficulty, the border, scoreboards,
teams, boss bars, frozen time ...). Then the player joins, and all the packets of the first second are compared
as a set. WAY=die: the player dies and is born again instead (what was done while away happens while dead).
WAY=the_nether (or another world): the player goes there. SEED=n SHOW=1 prints everything of one round. 3 s a round.
"""
import json
import os
import random
import sys
import time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import java_diff
import javabot
from java_diff import Bot, heard
from javabot import rvi
from vanilla_run import Rcon

ME = 'Newcomer'
WAY = os.environ.get('WAY', '')
BOOLS = '''advance_time advance_weather block_drops command_block_output drowning_damage elytra_movement_check fall_damage immediate_respawn keep_inventory limited_crafting locator_bar
natural_health_regeneration pvp reduced_debug_info send_command_feedback show_advancement_messages show_death_messages spectators_generate_chunks'''.split()
COLORS = 'red gold blue aqua reset dark_purple'.split()
EFFECTS = 'speed slowness haste strength jump_boost night_vision invisibility glowing health_boost absorption hunger darkness luck'.split()
ATTRS = 'max_health movement_speed scale step_height block_interaction_range gravity armor luck camera_distance jump_strength waypoint_receive_range'.split()
CLEAN = ['gamerule spawn_mobs false', 'kill @e[type=!player]', 'tick unfreeze', 'tick rate 20', 'difficulty easy', 'defaultgamemode survival', 'weather clear 1000000', 'time set 6000', 'worldborder center 0 0', 'worldborder set 59999968', 'worldborder warning distance 5',
         'worldborder warning time 15', 'setworldspawn 0 -60 0', 'gamerule respawn_radius 0', 'time resume'] + [f'gamerule {b} {str(b not in ("immediate_respawn", "keep_inventory", "limited_crafting", "reduced_debug_info", "advance_time")).lower()}' for b in BOOLS]


def away(r):
    """A change to the world, and how it is taken back."""
    n = r.choice('abc')
    kind = r.randrange(13)
    if kind < 3:
        return [f'gamerule {r.choice(BOOLS)} {r.choice(["true", "false"])}'], []
    if kind == 3: return [f'difficulty {r.choice(["peaceful", "normal", "hard"])}'], []
    if kind == 4: return [r.choice(['tick freeze', 'tick rate 40', 'tick rate 7.5'])], []
    if kind == 5: return [r.choice(['weather rain', 'weather thunder', 'time set 13000', 'time set midnight', 'defaultgamemode creative', 'defaultgamemode adventure'])], []
    if kind == 6:
        return [r.choice(['worldborder center 10.5 -3', 'worldborder set 200', 'worldborder warning distance 20', 'worldborder warning time 40'])], []
    if kind == 7: return [f'setworldspawn {r.randint(-9, 9)} -60 {r.randint(-9, 9)} {r.choice(["", "90", "-45 10"])}'.strip()], []
    if kind == 8:
        c = [f'bossbar add x:{n} {{text:"Bar {n}"}}', f'bossbar set x:{n} players {ME}']
        for what in r.sample([f'color {r.choice(["red", "blue", "white"])}', f'style {r.choice(["notched_6", "progress"])}', 'max 30', f'value {r.randint(1, 90)}', 'visible false'], r.randint(0, 3)): c.append(f'bossbar set x:{n} {what}')
        return c, [f'bossbar remove x:{n}']
    if kind in (9, 10):
        c = [f'scoreboard objectives add o{n} {r.choice(["dummy", "dummy", "deathCount", "health", "level", "minecraft.custom:minecraft.jump"])} {r.choice(["", "[{text:" + chr(34) + "Points" + chr(34) + ",color:red}]"])}'.strip()]
        for what in r.sample([f'scoreboard objectives setdisplay {r.choice(["sidebar", "list", "below_name", "sidebar.team.red"])} o{n}', f'scoreboard players set {ME} o{n} {r.randint(-5, 50)}', f'scoreboard players set Nobody o{n} 3',
                              f'scoreboard objectives modify o{n} rendertype hearts', f'scoreboard objectives modify o{n} numberformat {r.choice(["blank", "fixed {text:hi}", "styled {bold:1b}"])}',
                              f'scoreboard players display name {ME} o{n} {{text:Shown}}', f'scoreboard players display numberformat Nobody o{n} fixed 7'], r.randint(1, 4)): c.append(what)
        return c, [f'scoreboard objectives remove o{n}']
    if kind == 11:
        c = [f'team add t{n} {{text:"Team {n}"}}', f'team join t{n} {ME} Nobody']
        for what in r.sample([f'color {r.choice(COLORS)}', 'friendlyFire false', 'seeFriendlyInvisibles false', f'nametagVisibility {r.choice(["never", "hideForOwnTeam"])}', f'collisionRule {r.choice(["never", "pushOwnTeam"])}',
                              'prefix {text:"[P] "}', 'suffix {text:"!",bold:1b}', f'deathMessageVisibility {r.choice(["never", "hideForOtherTeams"])}'], r.randint(0, 4)): c.append(f'team modify t{n} {what}')
        return c, [f'team remove t{n}']
    return [f'time {r.choice(["pause", "resume"])}' if r.random() < 0.5 else 'gamerule advance_time true'], ['time resume']


def there(r):
    """A change to the player, who is born anew each round."""
    kind = r.randrange(10)
    if kind < 2: return [f'effect give {ME} {r.choice(EFFECTS)} {r.choice(["1000", "infinite"])} {r.randint(0, 3)} {r.choice(["", "true"])}'.strip()]
    if kind == 2: return [f'gamemode {r.choice(["creative", "adventure", "spectator"])} {ME}']
    if kind == 3: return [f'xp {r.choice(["set", "add"])} {ME} {r.randint(1, 40)} {r.choice(["levels", "points"])}']
    if kind == 4: return [f'attribute {ME} {r.choice(ATTRS)} base set {r.choice([0.5, 1, 3, 30])}']
    if kind == 5: return [f'attribute {ME} {r.choice(ATTRS)} modifier add x:m {r.choice([0.5, 1, 2])} {r.choice(["add_value", "add_multiplied_total"])}']
    if kind == 6: return [f'recipe give {ME} {r.choice(["stick", "furnace", "bread", "chest"])}', f'recipe take {ME} {r.choice(["stick", "chest"])}']
    if kind == 7: return [f'item replace entity {ME} {r.choice(["hotbar.0", "armor.head", "weapon.offhand", "container.20", "armor.chest"])} with {r.choice(["stone 5", "iron_helmet[damage=5]", "elytra", "shield", "diamond_sword[enchantments={sharpness:3}]"])}']
    if kind == 8: return [f'spawnpoint {ME} {r.randint(-5, 5)} -60 {r.randint(-5, 5)}']
    return [r.choice([f'advancement grant {ME} only story/mine_stone', f'tag {ME} add x', f'damage {ME} 5', f'op {ME}', f'ride {ME} dismount', f'waypoint modify {ME} color red'])]


class Side:
    def __init__(self, ports, password):
        self.port, rcon = map(int, ports.split(':'))
        self.cmd = Rcon(rcon, password).cmd

    def join(self, name):
        self.name = name
        javabot.HOST, javabot.PORT = '127.0.0.1', self.port
        self.bot = Bot(name)
        self.bot.sock.settimeout(0.01)
        if WAY: self.bot.step = 'before'

    def arrive(self, name):
        """What is looked at: a join, a rebirth or another world."""
        if not WAY: return self.join(name)
        self.bot.pump(0.2)
        self.bot.step = 'join'
        if WAY == 'die': self.bot.send(Bot.sends['client_command'], b'\0')
        else: self.cmd(f'execute in {WAY} run tp {name} 0.5 100 0.5')

    def leave(self):
        self.bot.sock.close()
        while self.name in self.cmd('list'): time.sleep(0.02)

    def play(self, online, offline, back):
        self.bot.pump(0.6)
        said = [self.cmd(c.replace(ME, self.name)) for c in online]
        self.bot.pump(0.3)
        if WAY == 'die':
            self.cmd(f'kill {self.name}')
            self.bot.pump(0.3)
        elif not WAY: self.leave()
        said += [self.cmd(c.replace(ME, self.name)) for c in offline]
        # (It rains once the sky is a fifth dark.)
        if any('weather' in c for c in offline): time.sleep(1.3)
        return said, back


def text(d, j):
    n, j = rvi(d, j)
    return d[j:j + n].decode(), j + n


def spawn(d, j, out):
    """`CommonPlayerSpawnInfo`: the world somebody comes to."""
    out['type'], j = rvi(d, j)
    out['level'], j = text(d, j)
    # (The mode before counts from one; nought is none.)
    out['mode'], out['mode before'], out['flat'], died = d[j:j + 4]
    j += 4
    if died:
        out['died in'], j = text(d, j)
        out['died at'] = d[j:j + 8].hex()
        j += 8
    out['portal'], j = rvi(d, j)
    out['sea'], j = rvi(d, j)
    out['rest'] = d[j:].hex()


def fields(name, d):
    """The fields of the packets `login` and `respawn`. (Vanilla lists its dimensions in any order.)"""
    d = bytes.fromhex(d)
    out = {}
    if name == 'respawn': spawn(d, 0, out)
    else:
        out['hardcore'] = d[0]
        n, j = rvi(d, 1)
        levels = []
        for _ in range(n):
            x, j = text(d, j)
            levels.append(x)
        out['levels'] = sorted(levels)
        for what in ('max players', 'view', 'simulation'): out[what], j = rvi(d, j)
        out['reduced debug'], out['death screen'], out['limited crafting'] = d[j:j + 3]
        spawn(d, j + 3, out)
    return {(name, f'{k}: {v}') for k, v in out.items()}


def alike(n, x):
    """A packet without what is chance: vanilla's order of recipes and of a text's fields, when an
    advancement was made, a tick more or less of an effect."""
    if n in ('recipe_book_add', 'set_objective'): return f'{len(x)} digits, sum {sum(bytes.fromhex(x))}'
    if n == 'update_advancements': return x.split(',')[0]
    if n == 'update_mob_effect':
        d = bytes.fromhex(x.split()[1])
        kind, j = rvi(d, 0)
        level, j = rvi(d, j)
        time, j = rvi(d, j)
        return f'{x.split()[0]} {kind} level {level} for {"ever" if time > 1 << 31 else round(time / 50)} {d[j:].hex()}'
    return x


def settle(side, back):
    """After the join: what was heard, and everything taken back."""
    side.bot.pump(1.0)
    out = {x for x in heard(side.bot.log, 'join') if not WAY or x[0] != 'block_update'}
    for c in CLEAN + [f'deop {side.name}'] + back: side.cmd(c)
    out = {(n, alike(n, x.replace(side.name, ME))) for n, x in out if n not in ('login', 'respawn')} | {y for n, x in out if n in ('login', 'respawn') for y in fields(n, x)}
    return out


def main():
    vanilla, flint, password, reports, *rest = sys.argv[1:]
    rounds, first = int(rest[0]) if rest else 15, int(rest[1]) if len(rest) > 1 else 1
    if 'SEED' in os.environ: rounds, first = 1, int(os.environ['SEED'])
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in json.load(open(f'{reports}/packets.json'))['play']['clientbound'].items()}
    Bot.sends = {k.removeprefix('minecraft:'): v['protocol_id'] for k, v in json.load(open(f'{reports}/packets.json'))['play']['serverbound'].items()}
    for reg, v in json.load(open(f'{reports}/registries.json')).items():
        Bot.kinds[reg.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    sides = [Side(vanilla, password), Side(flint, password)]
    bad, usual = 0, None
    for s in sides:
        for c in CLEAN: s.cmd(c)
    with ThreadPoolExecutor(2) as pool:
        for seed in [None, *range(first, first + rounds)]:
            r = random.Random(seed)
            online = [c for _ in range(r.randint(0, 5)) for c in there(r)]
            offline, back = [], []
            for _ in range(r.randint(1, 6)):
                a, b = away(r)
                offline += a
                back += b
            if seed is None: online, offline, back = [], [], []
            # A player nobody has seen before.
            name = f'New{time.time_ns() // 10 ** 8 % 10 ** 9}'
            for s in sides: s.join(name)
            said = list(pool.map(lambda s: s.play(online, offline, back)[0], sides))
            for s in sides: s.arrive(name)
            got = list(pool.map(lambda s: settle(s, back), sides))
            for s in sides: s.leave()
            for c, a, b in zip(online + offline, *said):
                if a.strip() != b.strip() and 'SHOW' in os.environ: print(f'  {c}: {a!r} / {b!r}')
            only = [got[0] - got[1], got[1] - got[0]]
            # What differs when nothing was changed is told once.
            if usual is None:
                usual = only
                for who, some in zip(('vanilla', 'flint  '), only):
                    for n, x in sorted(some): print(f'always {who} {n}: {x[:200]}')
                continue
            only = [sorted(a - b) for a, b in zip(only, usual)]
            if 'SHOW' in os.environ: print('\n'.join(f'{n} {x[:200]}' for n, x in sorted(got[0])))
            if any(only):
                bad += 1
                print(f'== {seed}: ' + '; '.join(online + ['LEAVES'] + offline))
                for who, list_ in zip(('vanilla', 'flint  '), only):
                    for n, x in list_[:12]: print(f'   {who} {n}: {x[:260]}')
            sys.stdout.flush()
    print(f'{rounds} joins, {bad} differ')


if __name__ == '__main__':
    main()
