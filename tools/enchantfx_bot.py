#!/usr/bin/env python3
"""What the enchantments of a data pack do, played by one Java client on Flint and on a vanilla
server. Prints what happened, line by line, so that the two can be compared with `diff`.

    enchantfx_bot.py pack <world folder>                         writes the data pack
    enchantfx_bot.py <host> <port> <out-dir> <rcon-port> [part of a scenario's name...]

The pack's enchantments (namespace `e`) use every effect component there is. Most of their
effects run a function that notes in storage which effect it was, on whom and where. Vanilla's
own enchantments are played along with `e:mark`, which does nothing: an item that carries one
of a pack's enchantments does everything through the tables read from the files.

The servers: a flat survival world made with the pack, RCON (password "parity"),
online_mode = false, pause when empty off.
"""
import json, os, re, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'parity'))
import javabot
from javabot import vi, rvi, st, pos_long

TYPES = ['player', 'zombie', 'husk', 'drowned', 'skeleton', 'pillager', 'spider', 'pig', 'armor_stand', 'arrow', 'spectral_arrow', 'trident', 'snowball', 'egg', 'fishing_bobber', 'firework_rocket', 'wind_charge', 'small_fireball', 'splash_potion', 'item']

# ---------- the pack ----------

def lin(base, more=None):
    return {'type': 'minecraft:linear', 'base': base, 'per_level_above_first': base if more is None else more}

def val(kind, **k):
    return dict(type=f'minecraft:{kind}', **k)

def fx(effect, when=None):
    return {'effect': effect, **({'requirements': when} if when else {})}

def note(tag):
    NOTES.add(tag)
    return {'type': 'minecraft:run_function', 'function': f'e:l/{tag}'}

NOTES = set()

def is_type(of, *types):
    return {'type': 'minecraft:entity_properties', 'entity': of, 'predicate': {'minecraft:entity_type': list(types) if len(types) > 1 else types[0]}}

def strike(who, whom, effect, when=None):
    return {'enchanted': who, 'affected': whom, **fx(effect, when)}

def enchantments():
    sides = [('attacker', 'victim'), ('attacker', 'attacker'), ('attacker', 'damaging_entity'), ('victim', 'victim'), ('victim', 'attacker'), ('victim', 'damaging_entity')]
    chance = {'type': 'minecraft:random_chance', 'chance': {'type': 'minecraft:enchantment_level', 'amount': lin(0.25)}}
    return {
        'mark': {},
        'dmg': {'damage': [fx(val('add', value=lin(1.0, 0.5)), is_type('this', 'minecraft:zombie')), fx(val('multiply', factor=1.5)),
                           fx(val('all_of', effects=[val('add', value=1.0), val('exponential', base=1.1, exponent=lin(1.0))]))]},
        'fall': {'smash_damage_per_fallen_block': [fx(val('add', value=lin(1.0)))]},
        'knock': {'knockback': [fx(val('add', value=lin(1.0)))]},
        'pierce_armor': {'armor_effectiveness': [fx(val('add', value=lin(-0.25)))]},
        'prot': {'damage_protection': [fx(val('add', value=lin(3.0)), {'type': 'minecraft:damage_source_properties', 'predicate': {'tags': [{"id": "#minecraft:bypasses_invulnerability", "expected": False}]}})]},
        'immune': {'damage_immunity': [fx({}, {'type': 'minecraft:damage_source_properties', 'predicate': {'tags': [{"id": "#minecraft:is_fire", "expected": True}]}})]},
        'strike': {'post_attack': [strike(a, b, note(f'{a}_{b}')) for a, b in sides]},
        'direct': {'post_attack': [strike('attacker', 'victim', note('direct'), {'type': 'minecraft:damage_source_properties', 'predicate': {'is_direct': True}}),
                                   strike('attacker', 'victim', note('by_arrow'), is_type('direct_attacker', '#minecraft:arrows')),
                                   strike('attacker', 'victim', note('sure'), chance)]},
        'spike': {'post_attack': [strike('victim', 'attacker', val('all_of', effects=[val('damage_entity', min_damage=2.0, max_damage=2.0, damage_type='minecraft:thorns'), val('change_item_damage', amount=2.0)]))]},
        'kick': {'post_attack': [strike('attacker', 'victim', val('all_of', effects=[
            val('apply_mob_effect', to_apply='minecraft:slowness', min_duration=5.0, max_duration=5.0, min_amplifier=lin(1.0), max_amplifier=lin(1.0)),
            val('ignite', duration=lin(4.0)), val('spawn_particles', particle={'type': 'minecraft:crit'}, horizontal_position={'type': 'in_bounding_box'}, vertical_position={'type': 'entity_position', 'offset': 0.5}, horizontal_velocity={}, vertical_velocity={}),
            val('play_sound', sound='minecraft:block.note_block.bell', volume=1.0, pitch=2.0), val('change_item_damage', amount=lin(3.0))]))]},
        'boom': {'post_attack': [strike('attacker', 'victim', val('explode', attribute_to_user=True, radius=2.0, block_interaction='none', small_particle={'type': 'minecraft:explosion'}, large_particle={'type': 'minecraft:explosion_emitter'}, sound='minecraft:entity.generic.explode', damage_type='minecraft:explosion'))]},
        'call': {'post_attack': [strike('attacker', 'victim', val('summon_entity', entity='minecraft:pig', join_team=True))]},
        'thrust': {'post_piercing_attack': [fx(note('thrust')), fx(val('apply_exhaustion', amount=1.0)), fx(val('apply_impulse', direction=[0.0, 0.0, 1.0], coordinate_scale=[1.0, 0.0, 1.0], magnitude=lin(0.5)))]},
        'dig': {'hit_block': [fx(note('dig')), fx(note('dig_stone'), {'type': 'minecraft:location_check', 'predicate': {'block': {'blocks': 'minecraft:stone'}}}), fx(val('replace_block', block_state={"id": "minecraft:gold_block"}, offset=[0, 1, 0], predicate={'type': 'minecraft:matching_blocks', 'blocks': 'minecraft:air'}))]},
        'shot': {'projectile_spawned': [fx(note('shot')), fx(val('ignite', duration=30.0))]},
        'quiver': {'ammo_use': [fx(val('set', value=0.0), {'type': 'minecraft:match_tool', 'predicate': {'items': 'minecraft:arrow'}})]},
        'greedy': {'ammo_use': [fx(val('add', value=lin(1.0)))]},
        'fan': {'projectile_count': [fx(val('add', value=lin(2.0)))], 'projectile_spread': [fx(val('add', value=lin(20.0)))]},
        'drill': {'projectile_piercing': [fx(val('add', value=lin(2.0)))]},
        'back': {'trident_return_acceleration': [fx(val('add', value=lin(2.0)))]},
        'spin': {'trident_spin_attack_strength': val('add', value=lin(1.0)), 'trident_sound': ['minecraft:block.anvil.land']},
        'quick': {'crossbow_charge_time': val('multiply', factor=0.5), 'crossbow_charging_sounds': [{'start': 'minecraft:block.anvil.use', 'end': 'minecraft:block.anvil.land'}]},
        'tick': {'tick': [fx(note('tick'), {'type': 'minecraft:entity_properties', 'entity': 'this', 'predicate': {'minecraft:periodic_tick': 20}})]},
        'place': {'location_changed': [fx(note('place')), fx(val('attribute', id='e:place', attribute='minecraft:armor', amount=lin(3.0), operation='add_value'), {'type': 'minecraft:entity_properties', 'entity': 'this', 'predicate': {'minecraft:stepping_on': {'block': {'blocks': 'minecraft:stone'}}}}),
                                       fx(val('replace_disk', radius=lin(1.0), height=1.0, offset=[0, -1, 0], block_state={"id": "minecraft:moss_block"}, predicate={'type': 'minecraft:matching_blocks', 'blocks': 'minecraft:grass_block'}), {'type': 'minecraft:entity_properties', 'entity': 'this', 'predicate': {'minecraft:flags': {'is_on_ground': True}}})]},
        'big': {'attributes': [{'id': 'e:big', 'attribute': 'minecraft:max_health', 'amount': lin(4.0), 'operation': 'add_value'}, {'id': 'e:big2', 'attribute': 'minecraft:armor', 'amount': lin(0.5), 'operation': 'add_multiplied_total'}]},
        'frugal': {'item_damage': [fx(val('remove_binomial', chance=1.0))]},
        'wasteful': {'item_damage': [fx(val('multiply', factor=lin(3.0)))]},
        'mendy': {'repair_with_xp': [fx(val('multiply', factor=lin(4.0)))]},
        'xp': {'block_experience': [fx(val('set', value=lin(20.0)))], 'mob_experience': [fx(val('add', value=lin(30.0)))]},
        'drops': {'equipment_drops': [strike('attacker', 'victim', val('set', value=1.0))]},
        'nodrops': {'equipment_drops': [strike('victim', 'victim', val('set', value=0.0))]},
        'vanish': {'prevent_equipment_drop': {}, 'prevent_armor_change': {}},
        'angler': {'fishing_time_reduction': [fx(val('add', value=lin(4.0)))], 'fishing_luck_bonus': [fx(val('add', value=lin(3.0)))]},
    }

def write_pack(world):
    root = os.path.join(world, 'datapacks', 'enchantfx')
    def put(path, text):
        p = os.path.join(root, path)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, 'w').write(text if isinstance(text, str) else json.dumps(text, indent=1))
    put('pack.mcmeta', {'pack': {'min_format': 129, 'max_format': 129, 'description': 'Enchantment effects'}})
    for name, effects in enchantments().items():
        for k, v in effects.items():
            # (`attacker` has no `affected` in equipment drops.)
            if k == 'equipment_drops':
                for e in v: e.pop('affected')
        put(f'data/e/enchantment/{name}.json', {
            'description': name, 'supported_items': '#minecraft:enchantable/durability', 'weight': 1, 'max_level': 5, 'min_cost': {'base': 1, 'per_level_above_first': 1},
            'max_cost': {'base': 50, 'per_level_above_first': 1}, 'anvil_cost': 1, 'slots': ['any'], 'effects': {f'minecraft:{k}': v for k, v in effects.items()}})
    for tag in sorted(NOTES):
        lines = [f'data modify storage e:log l append value {{n:"{tag}"}}']
        lines += [f'execute if entity @s[type={t}] run data modify storage e:log l[-1].t set value "{t}"' for t in TYPES]
        put(f'data/e/function/l/{tag}.mcfunction', '\n'.join(lines + ['execute summon marker run function e:where', '']))
    put('data/e/function/where.mcfunction', 'data modify storage e:log l[-1].p set from entity @s Pos\nkill @s\n')

# ---------- the client ----------

SHOTS = ('arrow', 'trident', 'snowball', 'egg', 'wind_charge')
ATTACK, PUNCH, MOVE_POS_ROT, HOTBAR = 1, 46, 31, 54
NAME = 'Fxer'

class Bot(javabot.Client):
    def __init__(self, out):
        super().__init__(NAME, out)
        self.ids, self.pushes = {}, []

    def on_packet(self, pid, data):
        if self.state == 'play' and pid == 1:
            eid, j = rvi(data, 0)
            self.ids[data[j:j+16]] = eid
        super().on_packet(pid, data)

    def stand(self, x, y, z, yaw=0.0, pitch=0.0, ground=1):
        self.pos, self.rot = [x, y, z], [yaw, pitch]
        self.send(MOVE_POS_ROT, struct.pack('>dddffB', x, y, z, yaw, pitch, ground))
        self.send(13)

    def ticks(self, n):
        for _ in range(n):
            self.pump(0.045); self.send(13)

    def release(self):
        self.send(41, vi(6) + pos_long(0, 0, 0) + bytes([0]) + vi(0))

class Stage:
    """The place the scenarios are played: the bot at (0.5, -60, 0.5) looking south."""
    def __init__(self, bot, rcon):
        self.b, self.r, self.scene = bot, rcon, 0

    def do(self, *cmds):
        out = [self.r.cmd(c) for c in cmds]
        return out[-1] if out else ''

    def say(self, what, got):
        # (In which order an item's enchantments come is chance on vanilla, start by start.)
        in_order = lambda m: m[1] + ', '.join(sorted(m[2].split(', '))) + '}'
        print(re.sub(r'("minecraft:enchantments": \{)([^{}]*)\}', in_order, f'  {what}: {got}'), flush=True)

    def clean(self, mode='survival', at=(0.5, -60, 0.5), yaw=0.0, pitch=0.0):
        self.scene += 1   # (the last scene's mobs keep their UUIDs while they fall over)
        self.do(f'gamemode creative {NAME}', 'kill @e[type=!player]', 'kill @e[type=item]', 'kill @e[type=experience_orb]', f'clear {NAME}', f'effect clear {NAME}',
                'fill -8 -61 -8 12 -61 14 grass_block', 'fill -8 -60 -8 12 -52 14 air', f'xp set {NAME} 0 levels', f'xp set {NAME} 0 points', 'data remove storage e:log l',
                f'effect give {NAME} instant_health 1 10 true', f'effect give {NAME} saturation 1 10 true', f'tp {NAME} {at[0]} {at[1]} {at[2]} {yaw} {pitch}')
        self.b.ticks(4)
        self.b.stand(*at, yaw, pitch)
        self.do(f'gamemode {mode} {NAME}')
        self.b.ticks(2)
        self.b.sounds.clear()

    def hold(self, item, slot='weapon.mainhand', who=NAME):
        self.do(f'item replace entity {who} {slot} with {item}')
        self.b.ticks(2)

    def mob(self, ty='zombie', n=1, at='0.5 -60 2.5', health=400, still=True, extra=''):
        """A mob that stays where it is put. Its number is the last part of its UUID."""
        attrs = [f'{{id:"max_health",base:{health}}}', '{id:"armor",base:0}'] + (['{id:"movement_speed",base:0}', '{id:"follow_range",base:0}'] if still else [])
        got = self.do(f'summon {ty} {at} {{UUID:[I;0,0,{self.scene},{n}],PersistenceRequired:1b,Silent:1b,Health:{health}f,attributes:[{",".join(attrs)}],equipment:{{}}{"," + extra if extra else ""}}}')
        self.b.ticks(3)
        return got

    def who(self, n):
        return f'00000000-0000-0000-{self.scene >> 16:04x}-{self.scene & 0xffff:04x}{n:08x}'

    def hit(self, n=1, wait=30):
        self.b.ticks(wait)   # recharged
        self.attack(n)
        self.b.ticks(4)

    def attack(self, n=1):
        self.b.send(ATTACK, vi(self.b.ids.get(struct.pack('>iiii', 0, 0, self.scene, n), 0))); self.b.send(PUNCH)

    # ----- what happened

    def get(self, what, path=''):
        t = self.do(f'data get {what} {path}'.strip())
        return t.split(': ', 1)[-1] if ': ' in t else t

    def log(self, most=40, where=True):
        t = self.do('data get storage e:log l')
        if '[' not in t:
            self.say('log', 'empty'); return
        for e in re.findall(r'\{[^{}]*\}', t)[:most]:
            tag = re.search(r'n: "(\w+)"', e); ty = re.search(r't: "(\w+)"', e); p = re.search(r'p: \[([^\]]*)\]', e)
            at = ' '.join('%.1f' % (float(v.strip().rstrip('d')) + 0.0) for v in p.group(1).split(',')) if p else '-'
            what = ty.group(1) if ty else '?'
            # (Where a shot is when it hits something is a matter of chance.)
            self.say('log', f'{tag.group(1)} on {what}' + ('' if what in SHOTS or not where else f' at {at}'))
        self.do('data remove storage e:log l')

    def mob_state(self, n=1, *paths):
        for p in ('Health',) + paths:
            self.say(p, self.get(f'entity {self.who(n)}', p))

    def burning(self, n=1):
        t = self.get(f'entity {self.who(n)}', 'Fire').rstrip('s')
        self.say('burning', t.lstrip('-').isdigit() and int(t) > 0)

    def held(self):
        self.say('held', self.get(f'entity {NAME}', 'SelectedItem'))

    def shots(self, ty='arrow', *paths):
        t = [self.do(f'execute as @e[type={ty},limit=1,sort=random] run data get entity @s')]
        out = []
        for u in re.findall(r'has the following entity data: ', self.do(f'execute as @e[type={ty}] run data get entity @s')): out.append(u)
        self.say(f'{ty}s', len(out))
        for p in paths:
            t = self.do(f'execute as @e[type={ty}] run data get entity @s {p}')
            self.say(p, sorted(re.findall(r'has the following entity data: (.*?)(?=(?:Arrow|Trident|Spectral Arrow|Firework Rocket) has|$)', t)))

    def heard(self, *names):
        self.say('heard', [n for n in dict.fromkeys(s[0].replace('minecraft:', '') for s in self.b.sounds) if n in names])

SCENARIOS = []
def scenario(f):
    SCENARIOS.append(f); return f

def e(**levels):
    """The enchantments component; `e_x` is the pack's x, others are vanilla's."""
    return 'enchantments={' + ','.join(f'"{"e:" + k[2:] if k.startswith("e_") else "minecraft:" + k}":{v}' for k, v in levels.items()) + '}'

# ---------- blows of players ----------

@scenario
def sword_numbers(s):
    for what in (e(e_dmg=1), e(e_dmg=3), e(e_mark=1, sharpness=5), e(e_mark=1, smite=4), e(e_mark=1, bane_of_arthropods=3)):
        for ty in ('zombie', 'spider'):
            s.clean(); s.hold(f'iron_sword[{what}]'); s.mob(ty)
            s.hit()
            s.say(f'{what} on {ty}', s.get(f'entity {s.who(1)}', 'Health'))

@scenario
def sword_effects(s):
    s.clean(); s.hold(f'iron_sword[{e(e_strike=1, e_direct=4)}]'); s.mob()
    s.hold(f'iron_boots[{e(e_strike=1)}]', 'armor.feet', s.who(1)); s.hold(f'iron_helmet[{e(e_strike=1)}]', 'armor.head', s.who(1))
    s.hit(); s.log(); s.mob_state(); s.held()

@scenario
def sword_kick(s):
    s.clean(); s.hold(f'iron_sword[{e(e_kick=1)}]'); s.mob()
    s.hit(); s.mob_state(1, 'active_effects[0].id', 'active_effects[0].amplifier'); s.burning(); s.held(); s.heard('block.note_block.bell')

@scenario
def sword_boom(s):
    s.clean(); s.hold(f'iron_sword[{e(e_boom=1)}]'); s.mob(); s.mob('husk', 2, '1.5 -60 3.5')
    s.hit(); s.mob_state(); s.mob_state(2); s.say('me', s.get(f'entity {NAME}', 'Health'))

@scenario
def sword_summons(s):
    s.clean(); s.do('team add red', f'team join red {NAME}'); s.hold(f'iron_sword[{e(e_call=1)}]'); s.mob()
    s.hit(); s.say('pigs', s.do('execute if entity @e[type=pig]')); s.say('of my team', s.do('execute if entity @e[type=pig,team=red]')); s.do('team remove red')

@scenario
def spikes(s):
    s.clean(); s.hold('iron_sword'); s.mob()
    s.hold(f'iron_chestplate[{e(e_spike=1)}]', 'armor.chest', s.who(1))
    s.hit(); s.mob_state(1, 'equipment.chest'); s.say('me', s.get(f'entity {NAME}', 'Health'))
    s.clean(); s.hold('iron_sword'); s.mob()
    s.hold(f'iron_chestplate[{e(e_mark=1, thorns=7)}]', 'armor.chest', s.who(1))
    s.hit(); s.mob_state(1, 'equipment.chest.components."minecraft:enchantments"'); s.say('I am hurt', float(s.get(f'entity {NAME}', 'Health').rstrip('f')) < 20)

@scenario
def sweeping(s):
    for what in (e(e_strike=1, e_dmg=1), e(e_mark=1, sweeping_edge=3), e(e_mark=1, sharpness=4, knockback=1, fire_aspect=1)):
        s.clean(); s.hold(f'iron_sword[{what}]'); s.mob(); s.mob('husk', 2, '1.4 -60 2.5')
        s.hit(); s.say('with', what); s.mob_state(); s.mob_state(2); s.burning(); s.burning(2); s.log()

@scenario
def knocked_away(s):
    for what in (e(e_knock=1), e(e_knock=3), e(e_mark=1, knockback=2), e(e_knock=1, knockback=1)):
        s.clean(); s.hold(f'iron_sword[{what}]'); s.mob()
        s.hit(); s.b.ticks(25)
        p = [float(v.strip().rstrip('d')) for v in s.get(f'entity {s.who(1)}', 'Pos').strip('[]').split(',')]
        s.say(what, '%.2f %.2f %.2f' % tuple(p))

@scenario
def through_armour(s):
    for what in (e(e_mark=1), e(e_pierce_armor=1), e(e_pierce_armor=3), e(e_mark=1, breach=3)):
        s.clean(); s.hold(f'iron_sword[{what}]'); s.mob()
        for slot, item in (('head', 'helmet'), ('chest', 'chestplate'), ('legs', 'leggings'), ('feet', 'boots')): s.hold(f'diamond_{item}', f'armor.{slot}', s.who(1))
        s.hit(); s.say(what, s.get(f'entity {s.who(1)}', 'Health'))

@scenario
def smashes(s):
    for what in (e(e_fall=1), e(e_fall=2, e_dmg=1, density=2), e(e_mark=1, density=5), e(e_mark=1, wind_burst=1, breach=2), e(e_strike=1)):
        s.clean(at=(0.5, -56, 0.5)); s.hold(f'mace[{what}]'); s.mob(); s.b.ticks(30)
        # Four blocks down, in steps a client would make.
        y = -56.0
        for y in (-56.1, -56.4, -56.9, -57.5, -58.2, -59.0, -59.4): s.b.stand(0.5, y, 0.5, 0.0, 30.0, 0); s.b.pump(0.045)
        s.attack(); s.b.ticks(3)
        s.say(what, s.get(f'entity {s.who(1)}', 'Health')); s.log()

@scenario
def thrusts(s):
    for what in (e(e_thrust=1), e(e_thrust=2, e_strike=1, e_dmg=1), e(e_mark=1, lunge=2)):
        s.clean(); s.hold(f'iron_spear[{what}]'); s.mob(at='0.5 -60 3.5'); s.b.ticks(30)
        s.b.look(0.0, 10.0); s.b.ticks(1)
        s.b.send(41, vi(7) + pos_long(0, 0, 0) + bytes([0]) + vi(0)); s.b.send(PUNCH); s.b.ticks(5)
        s.say(what, s.get(f'entity {s.who(1)}', 'Health')); s.log(); s.held()

# ---------- armour ----------

HURTS = ['10 minecraft:mob_attack', '10 minecraft:arrow', '10 minecraft:fall', '10 minecraft:in_fire', '10 minecraft:explosion', '10 minecraft:magic', '10 minecraft:out_of_world', '10 minecraft:freeze']

@scenario
def protected(s):
    for what in (e(e_prot=2), e(e_immune=1), e(e_mark=1, protection=4), e(e_prot=1, fire_protection=2, blast_protection=1, projectile_protection=1), e(e_mark=1, feather_falling=4)):
        got = []
        for h in HURTS:
            s.clean(); s.mob(); s.hold(f'iron_boots[{what}]', 'armor.feet', s.who(1)); s.hold('iron_helmet[enchantments={"minecraft:protection":2}]', 'armor.head', s.who(1))
            s.do(f'damage {s.who(1)} {h}'); s.b.ticks(1)
            got.append(s.get(f'entity {s.who(1)}', 'Health'))
        s.say(what, ' '.join(got))

@scenario
def protected_player(s):
    for what in (e(e_prot=2), e(e_immune=1), e(e_mark=1, protection=4), e(e_mark=1, feather_falling=4)):
        got = []
        for h in HURTS:
            s.clean(); s.hold(f'iron_boots[{what}]', 'armor.feet')
            s.do(f'damage {NAME} {h}'); s.b.ticks(1)
            got.append(s.get(f'entity {NAME}', 'Health'))
        s.say(what, ' '.join(got))

@scenario
def worn_attributes(s):
    s.clean(); s.mob('zombie', 1, health=100)
    for what in (e(e_big=1), e(e_big=3), e(e_big=1, blast_protection=2), e(e_mark=1, respiration=2, aqua_affinity=1)):
        s.hold(f'iron_helmet[{what}]', 'armor.head', s.who(1)); s.hold(f'iron_helmet[{what}]', 'armor.head'); s.b.ticks(2)
        for who in (s.who(1), NAME):
            s.say(what, ' '.join(s.do(f'attribute {who} {a} get').rsplit(' ', 1)[-1] for a in ('max_health', 'armor', 'explosion_knockback_resistance', 'oxygen_bonus')))
    s.hold('air', 'armor.head', s.who(1)); s.hold('air', 'armor.head'); s.b.ticks(2)
    for who in (s.who(1), NAME): s.say('off', ' '.join(s.do(f'attribute {who} {a} get').rsplit(' ', 1)[-1] for a in ('max_health', 'armor')))

@scenario
def where_one_stands(s):
    for who in ('mob', 'player'):
        s.clean(at=(0.5, -60, 0.5 if who == 'player' else -5.5)); s.do('fill 3 -61 0 4 -61 0 stone')
        t = s.who(1) if who == 'mob' else NAME
        if who == 'mob': s.mob(at='0.5 -60 0.5')
        s.hold(f'iron_boots[{e(e_place=1)}]', 'armor.feet', t); s.b.ticks(2); s.say(who, 'puts them on'); s.log()
        for x in (1.5, 3.5, 4.5, 5.5):
            if who == 'mob': s.do(f'tp {t} {x} -60 0.5')
            else: s.b.move(x, -60, 0.5)
            s.b.ticks(4)
            s.say(f'at {x}', s.do(f'attribute {t} armor get').rsplit(' ', 1)[-1]); s.log()
        s.say('moss', s.do('execute if blocks -8 -61 -8 12 -61 14 -8 -61 -8 masked'))
        s.say('moss', s.do('fill -8 -61 -8 12 -61 14 dirt replace moss_block'))
        s.hold('air', 'armor.feet', t); s.b.ticks(3); s.say('off', s.do(f'attribute {t} armor get').rsplit(' ', 1)[-1]); s.log()

@scenario
def walks_on_water(s):
    for t in ('mob', 'player'):
        s.clean(at=(0.5, -60, 0.5)); s.do('fill 2 -61 -4 8 -61 4 water')
        who = s.who(1) if t == 'mob' else NAME
        if t == 'mob': s.mob(at='0.5 -60 0.5')
        s.hold(f'iron_boots[{e(e_mark=1, frost_walker=2)}]', 'armor.feet', who)
        if t == 'mob': s.do(f'tp {who} 1.5 -60 0.5')
        else: s.b.move(1.5, -60, 0.5)
        s.b.ticks(3)
        s.say(t, s.do('fill 2 -61 -4 8 -61 4 stone replace frosted_ice'))

@scenario
def every_second(s):
    s.clean(); s.mob()
    s.hold(f'iron_boots[{e(e_tick=1)}]', 'armor.feet', s.who(1)); s.b.ticks(45); s.hold('air', 'armor.feet', s.who(1))
    n = len(re.findall('n: ', s.do('data get storage e:log l'))); s.say('ticks', 'two or three' if n in (2, 3) else n)
    s.do('data remove storage e:log l'); s.b.ticks(25); s.log()

# ---------- wear and experience ----------

@scenario
def wear_of_items(s):
    for what in (e(e_frugal=1), e(e_wasteful=1), e(e_wasteful=2), e(e_mark=1)):
        s.clean(); s.hold(f'iron_sword[{what}]'); s.mob(); s.hit(); s.hit(); s.say('sword', what); s.held()
        s.clean(); s.hold(f'iron_boots[{what}]', 'armor.feet'); s.do(f'damage {NAME} 12 minecraft:mob_attack'); s.b.ticks(1)
        s.say('boots', s.get(f'entity {NAME}', 'equipment.feet'))

@scenario
def mended(s):
    for what in (e(e_mendy=1), e(e_mark=1, mending=1)):
        for damage in (100, 10):
            s.clean(); s.hold(f'iron_sword[damage={damage},{what}]')
            s.do('summon experience_orb 0.5 -60 0.5 {Value:10}'); s.b.ticks(12)
            s.say(what, s.get(f'entity {NAME}', 'SelectedItem') + ' ' + s.do(f'xp query {NAME} points'))

@scenario
def experience(s):
    for what in (e(e_xp=1), e(e_xp=2, fortune=1), e(e_mark=1, silk_touch=1)):
        s.clean(); s.do('setblock 0 -60 2 coal_ore', 'gamerule block_drops true'); s.hold(f'diamond_pickaxe[{what},tool={{default_mining_speed:1000,rules:[]}}]')
        s.b.dig_seq += 1; s.b.send(41, vi(0) + pos_long(0, -60, 2) + bytes([1]) + vi(s.b.dig_seq)); s.b.ticks(12)
        got = s.do(f'xp query {NAME} points'), s.do(f'xp query {NAME} levels')
        s.say(what, got if 'e_' in what or '"e:xp"' in what else 'none' if '0' in got[0] else got)
        s.clean(); s.hold(f'iron_sword[{what}]'); s.mob('zombie', 1, health=1); s.hit(); s.b.ticks(90)
        s.say('zombie', (s.do(f'xp query {NAME} points'), s.do(f'xp query {NAME} levels')))

# ---------- drops ----------

@scenario
def drops(s):
    for weapon, helmet, chance in ((e(e_drops=1), e(e_mark=1), 0.001), (e(e_drops=1), e(e_nodrops=1), 0.001), (e(e_drops=1), e(e_vanish=1), 0.001), (e(e_mark=1), e(e_nodrops=1), 1.0), (e(e_mark=1, looting=200), e(e_mark=1), 0.001)):
        s.clean(); s.do('gamerule mob_drops true'); s.hold(f'iron_sword[{weapon}]')
        s.mob('zombie', 1, health=1, extra=f'drop_chances:{{head:{chance}f}}'); s.hold(f'iron_helmet[{helmet}]', 'armor.head', s.who(1))
        s.hit(); s.b.ticks(3)
        s.say(f'{weapon} {helmet}', s.do('execute if entity @e[type=item,nbt={Item:{id:"minecraft:iron_helmet"}}]'))

@scenario
def kept_on(s):
    s.clean(); s.hold(f'iron_helmet[{e(e_vanish=1)}]', 'armor.head'); s.hold(f'iron_sword[{e(e_vanish=1)}]'); s.do('gamerule keep_inventory false')
    s.b.click(5, 0, 0); s.b.ticks(3); s.say('helmet', s.get(f'entity {NAME}', 'equipment.head.id')); s.b.close()
    s.do(f'item replace entity {NAME} hotbar.3 with stone')
    s.do(f'kill {NAME}'); s.b.ticks(5)
    s.say('dropped', sorted(re.findall(r'"minecraft:\w+"', s.do('execute as @e[type=item] run data get entity @s Item.id'))))
    s.b.send(12, vi(0)); s.b.ticks(20)

# ---------- digging ----------

@scenario
def digging(s):
    s.clean(); s.do('setblock 0 -60 2 stone', 'setblock 1 -60 2 dirt'); s.hold(f'iron_pickaxe[{e(e_dig=1)}]')
    for x in (0, 1):
        s.b.dig_seq += 1; s.b.send(41, vi(0) + pos_long(x, -60, 2) + bytes([1]) + vi(s.b.dig_seq)); s.b.ticks(2)
        s.b.send(41, vi(1) + pos_long(x, -60, 2) + bytes([1]) + vi(s.b.dig_seq)); s.b.ticks(2)
        s.log(); s.say('gold above', s.do(f'execute if block {x} -59 2 gold_block'))

# ---------- shots ----------

def shoot(s, secs=1.25, yaw=0.0, pitch=-60.0):
    s.b.look(yaw, pitch); s.b.ticks(1); s.b.use_item(yaw, pitch); s.b.ticks(int(secs * 20) + 3); s.b.release(); s.b.ticks(3)

@scenario
def bows(s):
    for what in (e(e_mark=1), e(e_shot=1), e(e_fan=1, e_shot=1), e(e_mark=1, multishot=1), e(e_quiver=1), e(e_greedy=1), e(e_drill=2), e(e_mark=1, flame=1, infinity=1, power=3, punch=1, piercing=2)):
        s.clean(); s.hold(f'bow[{what}]'); s.hold('arrow 16', 'hotbar.4'); shoot(s)
        s.say('with', what); s.shots('arrow', 'PierceLevel', 'pickup', 'item', 'crit', 'weapon', 'damage')
        yaws = sorted(5 * round(float(v) / 5) for v in re.findall(r'data: \[(-?[\d.]+)f, ', s.do('execute as @e[type=arrow] run data get entity @s Rotation')))
        s.say('yaws', yaws); s.say('burning', len(re.findall(r'data: [1-9]\d*s', s.do('execute as @e[type=arrow] run data get entity @s Fire'))))
        s.say('left', s.get(f'entity {NAME}', 'Inventory[{Slot:4b}].count')); s.held(); s.log()

@scenario
def too_few_arrows(s):
    s.clean(); s.hold(f'bow[{e(e_greedy=2)}]'); s.hold('arrow 2', 'hotbar.4'); shoot(s)
    s.shots(); s.say('left', s.get(f'entity {NAME}', 'Inventory[{Slot:4b}].count')); s.held()

@scenario
def crossbows(s):
    for what in (e(e_fan=1, e_shot=1), e(e_quick=1), e(e_mark=1, multishot=1, quick_charge=3, piercing=1), e(e_quiver=1, e_drill=1)):
        s.clean(); s.hold(f'crossbow[{what}]'); s.hold('arrow 16', 'hotbar.4')
        s.b.look(0.0, -60.0); s.b.ticks(1); s.b.use_item(0.0, -60.0)
        n = 0
        while n < 40 and 'charged_projectiles": [{' not in s.get(f'entity {NAME}', 'SelectedItem'): s.b.ticks(1); n += 1
        s.b.release(); s.b.ticks(2)
        s.say('with', what); s.held(); s.heard('block.anvil.use', 'block.anvil.land', 'item.crossbow.loading_start', 'item.crossbow.loading_middle', 'item.crossbow.loading_end', 'item.crossbow.quick_charge_3')
        s.b.use_item(0.0, -60.0); s.b.ticks(3)
        s.shots('arrow', 'PierceLevel', 'pickup', 'item', 'weapon', 'damage'); s.held(); s.log()
        s.say('yaws', sorted(5 * round(float(v) / 5) for v in re.findall(r'data: \[(-?[\d.]+)f, ', s.do('execute as @e[type=arrow] run data get entity @s Rotation'))))
        s.say('left', s.get(f'entity {NAME}', 'Inventory[{Slot:4b}].count'))

def owner():
    import uuid
    a = struct.unpack('>iiii', uuid.uuid3(type('N', (), {'bytes': b'OfflinePlayer:'}), NAME).bytes)
    return 'Owner:[I;%d,%d,%d,%d]' % a

@scenario
def arrow_hits(s):
    for own in ('', owner() + ','):
        for what in (e(e_dmg=1), e(e_mark=1, power=5), e(e_knock=2), e(e_mark=1, punch=2), e(e_strike=1, e_direct=4), e(e_kick=1), e(e_pierce_armor=4), e(e_mark=1, breach=4)):
            s.clean(at=(6.5, -60, 0.5)); s.mob(); s.hold('iron_chestplate', 'armor.chest', s.who(1))
            s.do(f'summon arrow 0.5 -59 0.5 {{{own}Motion:[0d,0d,1.2d],damage:3d,weapon:{{id:"minecraft:bow",count:1,components:{{{comp(what)}}}}}}}'); s.b.ticks(25)
            p = [float(v.strip().rstrip('d')) for v in s.get(f'entity {s.who(1)}', 'Pos').strip('[]').split(',')]
            s.say(('mine ' if own else '') + what, s.get(f'entity {s.who(1)}', 'Health') + ' at %.1f %.1f %.1f' % tuple(p)); s.burning(); s.log()

def comp(what):
    return '"minecraft:enchantments":' + what.split('=', 1)[1]

@scenario
def arrow_on_player(s):
    for what in (e(e_strike=1), e(e_dmg=2), e(e_pierce_armor=4), e(e_mark=1, breach=4)):
        s.clean(); s.hold(f'iron_chestplate[{e(e_strike=1)}]', 'armor.chest'); s.hold(f'iron_sword[{e(e_strike=1)}]')
        s.do(f'summon arrow 0.5 -59 -3.5 {{Motion:[0d,0d,1.2d],damage:3d,weapon:{{id:"minecraft:bow",count:1,components:{{{comp(what)}}}}}}}'); s.b.ticks(14)
        s.say(what, s.get(f'entity {NAME}', 'Health')); s.log()

@scenario
def arrow_in_block(s):
    for ty, item in (('arrow', 'weapon:{id:"minecraft:bow",count:1,components:{%s}}'), ('trident', 'item:{id:"minecraft:trident",count:1,components:{%s}}')):
        for what in (e(e_dig=1), e(e_kick=1, e_dig=1)):
            s.clean(at=(6.5, -60, 0.5)); s.do('setblock 0 -60 4 stone')
            s.do(f'summon {ty} 0.5 -59.5 0.5 {{Motion:[0d,0d,1.2d],{item % comp(what)}}}'); s.b.ticks(12)
            s.say(f'{ty} {what}', s.do('execute if block 0 -59 4 gold_block')); s.log()

@scenario
def tridents(s):
    for own in ('', owner() + ','):
        for what in (e(e_dmg=1), e(e_dmg=1, impaling=3), e(e_strike=1, e_direct=4), e(e_kick=1), e(e_knock=2), e(e_back=1)):
            for ty in ('zombie', 'drowned'):
                s.clean(at=(6.5, -60, 0.5)); s.mob(ty)
                s.do(f'summon trident 0.5 -59 0.5 {{{own}Motion:[0d,0d,1.2d],item:{{id:"minecraft:trident",count:1,components:{{{comp(what)}}}}}}}'); s.b.ticks(8)
                s.say(('mine ' if own else '') + what + ' on ' + ty, s.get(f'entity {s.who(1)}', 'Health')); s.burning(); s.log()
                t = s.do('execute as @e[type=trident] run data get entity @s item'); s.say('trident', t.split('data: ')[-1])

@scenario
def thrown_tridents(s):
    for what in (e(e_shot=1), e(e_back=1, e_strike=1), e(e_mark=1, loyalty=3), e(e_wasteful=2)):
        s.clean(); s.mob(at='0.5 -60 5.5'); s.hold(f'trident[{what}]')
        shoot(s, 0.6, 0.0, 2.0); s.b.ticks(5); s.log(); s.b.ticks(45)
        s.say(what, s.get(f'entity {s.who(1)}', 'Health')); s.held()

@scenario
def spins(s):
    for what in (e(e_spin=1), e(e_spin=1, e_dmg=1, e_strike=1), e(e_mark=1, riptide=2, sharpness=5)):
        s.clean(); s.do('setblock 0 -60 0 water'); s.hold(f'trident[{what}]'); s.b.ticks(3)
        s.b.look(0.0, 0.0); s.b.ticks(1); s.b.use_item(0.0, 0.0); s.b.ticks(14); s.mob(at='0.5 -60 0.9'); s.b.release(); s.b.ticks(26)
        s.say(what, s.get(f'entity {s.who(1)}', 'Health')); s.held(); s.log(where=False); s.heard('block.anvil.land', 'item.trident.riptide_2', 'item.trident.throw')

@scenario
def thrown_things(s):
    for item, ty in (('snowball', 'zombie'), ('snowball', 'blaze'), ('egg', 'zombie'), ('wind_charge', 'zombie'), ('splash_potion', 'zombie')):
        s.clean(); s.mob(ty, at='0.5 -60 4.5'); s.hold(f'{item}[{e(e_shot=1, e_strike=1)}] 4'); s.b.look(0.0, 5.0); s.b.ticks(1)
        s.b.use_item(0.0, 5.0); s.b.ticks(12); s.say('with', f'{item} at a {ty}'); s.log(); s.mob_state(); s.held()
    s.clean(); s.hold(f'fishing_rod[{e(e_shot=1, e_angler=1)}]'); s.b.use_item(0.0, -20.0); s.b.ticks(3); s.log(); s.b.use_item(0.0, -20.0); s.b.ticks(3); s.held()
    s.clean(); s.do('setblock 0 -61 2 stone'); s.hold(f'firework_rocket[{e(e_shot=1)}] 3'); s.b.use_on(0, -61, 2); s.b.ticks(3); s.log(); s.held()

@scenario
def dispensed(s):
    for item in ('arrow', 'snowball', 'fire_charge', 'wind_charge', 'firework_rocket'):
        s.clean(at=(6.5, -60, 0.5)); s.do(f'setblock 0 -60 0 dispenser[facing=south]{{Items:[{{Slot:0b,id:"minecraft:{item}",count:3,components:{{{comp(e(e_shot=1))}}}}}]}}', 'setblock 0 -59 0 redstone_block')
        s.b.ticks(8); s.say('with', item); s.log()

# ---------- what mobs do ----------

@scenario
def mobs_strike(s):
    for ty, item, extra in (('zombie', f'iron_sword[{e(e_strike=1, e_dmg=2)}]', ''), ('skeleton', f'bow[{e(e_shot=1, e_strike=1)}]', ''), ('pillager', f'crossbow[{e(e_fan=1, e_shot=1, e_quick=1)}]', ''), ('drowned', f'trident[{e(e_shot=1, e_strike=1)}]', '')):
        s.clean(at=(0.5, -60, 0.5)); s.hold(f'iron_chestplate[{e(e_strike=1, protection=5)}]', 'armor.chest')
        z = {'zombie': 2.0}.get(ty, 5.5)
        s.do(f'summon {ty} 0.5 -60 {z} {{UUID:[I;0,0,{s.scene},1],PersistenceRequired:1b,equipment:{{}}}}'); s.hold(item, 'weapon.mainhand', s.who(1))
        t = ''
        for _ in range(110):
            s.b.ticks(2)
            t = s.do('data get storage e:log l')
            if 'victim_victim' in t or ty == 'pillager' and 'shot' in t: break
        s.b.ticks(1); s.do(f'gamemode creative {NAME}', f'kill {s.who(1)}')
        t = s.do('data get storage e:log l'); s.say('with', ty)
        got = [(re.search(r'n: "(\w+)"', x)[1], re.search(r't: "(\w+)"', x)) for x in re.findall(r'\{[^{}]*\}', t)]
        # (How many arrows are off, and which hit already, depends on the moment.)
        s.say('log', sorted({f'{n} on {w[1] if w else "?"}' for n, w in got if ty != 'pillager' or n == 'shot'}))

@scenario
def lightning(s):
    s.do('weather thunder'); time.sleep(1)
    s.b.ticks(130)
    s.clean(at=(9.5, -60, 9.5)); s.do('setblock 0 -60 4 lightning_rod')
    t = comp(e(e_mark=1, channeling=1))
    s.do(f'summon trident 0.5 -59.5 0.5 {{Motion:[0d,0d,1.2d],item:{{id:"minecraft:trident",count:1,components:{{{t}}}}}}}'); s.b.ticks(9)
    s.say('rod', 'item.trident.thunder' in [x[0].replace('minecraft:', '') for x in s.b.sounds])
    s.clean(at=(9.5, -60, 9.5)); s.mob()
    s.do(f'summon trident 0.5 -59 0.5 {{Motion:[0d,0d,1.2d],item:{{id:"minecraft:trident",count:1,components:{{{t}}}}}}}'); s.b.ticks(9)
    s.say('zombie', 'item.trident.thunder' in [x[0].replace('minecraft:', '') for x in s.b.sounds])
    s.do('weather clear'); s.b.ticks(5)

def main():
    if sys.argv[1] == 'pack':
        return write_pack(sys.argv[2])
    from vanilla_run import Rcon
    host, port, out, rport = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
    regs = os.environ.get('REGISTRIES')
    if regs:
        for n, v in json.load(open(regs))['minecraft:sound_event']['entries'].items(): javabot.SOUNDS[v['protocol_id']] = n
    javabot.setup(host, port, out, {})
    r = Rcon(rport, 'parity')
    for c in ['gamerule respawn_radius 0', 'gamerule spawn_mobs false', 'gamerule natural_health_regeneration false', 'gamerule advance_time false', 'gamerule advance_weather false', 'time set 18000', 'difficulty normal', 'weather clear', 'setworldspawn 0 -60 0', 'gamerule mob_griefing true']: r.cmd(c)
    b = Bot(f'{out}/{NAME}')
    for _ in range(100):
        b.pump(0.05)
        if b.pos and b.id: break
    b.ticks(70)
    s = Stage(b, r)
    want = sys.argv[5:]
    for f in SCENARIOS:
        if want and not any(w in f.__name__ for w in want): continue
        print('==', f.__name__, flush=True)
        try:
            f(s)
        except Exception as x:
            print('  FAILED', repr(x), flush=True)
            if isinstance(x, (EOFError, OSError)): raise

if __name__ == '__main__':
    main()
