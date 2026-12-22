#!/usr/bin/env python3
"""What the damage types and damage type tags of data packs do, played by one Java client on
Flint and on a vanilla server. Prints what happened, line by line, so that the two can be
compared with `diff`.

    damage_bot.py pack <world folder>                         writes the data packs
    damage_bot.py <host> <port> <out-dir> <rcon-port> [part of a scenario's name...]

Two packs: `damage` has damage types of its own (namespace `d`) and changes a vanilla one,
`damagetags` puts these and vanilla's into tags; it is switched off and on again on the way.
The servers: as for enchantfx_bot.py, with both packs enabled from the start.
"""
import json, os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import enchantfx_bot as base
from enchantfx_bot import NAME, e
from javabot import vi, rvi

def kind(message, scaling='when_caused_by_living_non_player', exhaustion=0.1, **more):
    return dict(message_id=message, scaling=scaling, exhaustion=exhaustion, **more)

TYPES = {
    'd:plain': kind('d.plain', 'never', 0.0),
    'd:frost': kind('d.frost', 'always', 2.5, effects='freezing'),
    'd:trip': kind('d.trip', exhaustion=0.5, effects='poking', death_message_type='fall_variants'),
    'd:burn': kind('d.burn', effects='burning'),
    'd:pierce': kind('d.pierce'),
    'd:quiet': kind('d.quiet'),
    'd:blast': kind('d.blast', 'always'),
    'd:thorny': kind('d.thorny', effects='thorns'),
    'd:design': kind('badRespawnPoint', death_message_type='intentional_game_design'),
    'd:deep/water': kind('d.water', effects='drowning', death_message_type='default'),
    'minecraft:cactus': kind('d.cactus', exhaustion=1.5, effects='drowning'),
}
TAGS = {
    'always_hurts_ender_dragons': ['d:plain'], 'always_kills_armor_stands': ['d:pierce'], 'always_most_significant_fall': ['d:trip'],
    'always_triggers_silverfish': ['d:quiet'], 'avoids_guardian_thorns': ['minecraft:player_attack'], 'burn_from_stepping': ['minecraft:cactus', 'd:burn'],
    'burns_armor_stands': ['d:burn'], 'bypasses_armor': ['d:pierce', 'minecraft:mob_attack'], 'bypasses_cooldown': ['d:frost'], 'bypasses_effects': ['d:blast'],
    'bypasses_enchantments': ['d:frost'], 'bypasses_invulnerability': ['d:design'], 'bypasses_resistance': ['d:plain'], 'bypasses_shield': ['d:pierce'],
    'bypasses_wolf_armor': ['d:pierce'], 'can_break_armor_stand': ['d:thorny'], 'cannot_hurt_perching_ender_dragon': ['d:blast'], 'damages_helmet': ['d:plain'],
    'ignites_armor_stands': ['d:frost'], 'is_drowning': ['d:deep/water'], 'is_explosion': ['d:blast'], 'is_fall': ['d:trip'], 'is_fire': ['d:burn', 'minecraft:magic'],
    'is_freezing': ['d:frost'], 'is_projectile': ['d:thorny'], 'no_anger': ['d:quiet'], 'no_hurt_sound': ['d:quiet'], 'no_impact': ['d:quiet'], 'no_knockback': ['d:quiet', 'd:pierce'],
    'panic_causes': ['d:plain'], 'panic_environmental_causes': ['d:burn'], 'sulfur_cube_with_block_immune_to': ['d:plain'], 'witch_resistant_to': ['d:frost'], 'wither_immune_to': ['d:frost'],
}
ALL = list(TYPES)

def write_pack(world):
    def put(pack, path, j):
        p = os.path.join(world, 'datapacks', pack, path)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        json.dump(j, open(p, 'w'), indent=1)
    for pack in ('damage', 'damagetags'): put(pack, 'pack.mcmeta', {'pack': {'min_format': 129, 'max_format': 129, 'description': pack}})
    for name, j in TYPES.items():
        ns, path = name.split(':'); put('damage', f'data/{ns}/damage_type/{path}.json', j)
    put('damage', 'data/d/tags/damage_type/mine.json', {'values': ['d:frost', '#minecraft:is_drowning', {'id': 'd:not_there', 'required': False}]})
    for tag, more in TAGS.items(): put('damagetags', f'data/minecraft/tags/damage_type/{tag}.json', {'values': more})

DAMAGE_EVENT, SYSTEM_CHAT, COMBAT_KILL, CLIENT_COMMAND = 26, 125, 70, 12

class Bot(base.Bot):
    def __init__(self, out):
        super().__init__(out); self.harm, self.texts = [], []

    def on_packet(self, pid, data):
        if self.state == 'play' and pid == DAMAGE_EVENT:
            who, j = rvi(data, 0); ty, j = rvi(data, j); cause, j = rvi(data, j); direct, j = rvi(data, j)
            self.harm.append(('me' if who == self.id else 'other', ty, cause > 0, direct > 0, data[j]))
        elif self.state == 'play' and pid == COMBAT_KILL:
            # Which message, and with whom and what.
            self.texts.append(sorted({t.decode().lstrip(' !"#$%') for t in re.findall(rb'[ -~]{3,}', data) if t.decode().startswith(('Zed', 'Bonk')) or b'death.' in t}))
        super().on_packet(pid, data)

class Stage(base.Stage):
    spent = 0.0

    def clean(self, *a, **k):
        if self.get(f'entity {NAME}', 'Health') == '0.0f':
            self.b.send(CLIENT_COMMAND, vi(0)); self.b.ticks(12)
        super().clean(*a, **k)
        self.b.ticks(10)   # (a blow within ten ticks of the last one counts only for what it is more)
        self.b.sounds.clear()

    def harm(self, amount, kind, who=NAME, more=''):
        got = self.do(f'damage {who} {amount} {kind} {more}'.strip()); self.b.ticks(3)
        return got

    def player(self, *what):
        """How the player is, and what was heard of it."""
        out = [self.get(f'entity {NAME}', 'Health')]
        spent = float(self.get(f'entity {NAME}', 'foodExhaustionLevel').rstrip('f'))
        # (It goes on from scene to scene; each 4 cost a point of saturation.)
        out += [round((spent - self.spent) % 4, 2)] + [self.get(f'entity {NAME}', p) for p in what]; self.spent = spent
        out += [sorted(set(x[1:] for x in self.b.harm if x[0] == 'me'))]
        self.b.harm.clear()
        return out

    def noises(self):
        got = sorted({s[0].replace('minecraft:', '') for s in self.b.sounds if 'step' not in s[0]}); self.b.sounds.clear()
        return got

    def loud(self, ty='zombie', n=1, at='0.5 -60 2.5', health=100, extra=''):
        """A mob that is not silent."""
        self.do(f'summon {ty} {at} {{UUID:[I;0,0,{self.scene},{n}],PersistenceRequired:1b,Health:{health}f,attributes:[{{id:"max_health",base:{health}}},{{id:"movement_speed",base:0}},{{id:"follow_range",base:0}}],equipment:{{}}{"," + extra if extra else ""}}}')
        self.b.ticks(3); self.b.sounds.clear(); self.b.harm.clear()

SCENARIOS = []
def scenario(f):
    SCENARIOS.append(f); return f

HURTS = ('entity.zombie.hurt', 'enchant.thorns.hit')

@scenario
def players_hurt(s):
    for k in ALL:
        s.clean(); s.b.harm.clear(); s.harm(4, k); s.say(k, s.player())
    s.say('unknown', s.do(f'damage {NAME} 1 d:nothing'))

@scenario
def players_armoured(s):
    for k in ALL:
        s.clean(); s.hold('iron_chestplate', 'armor.chest'); s.hold('iron_helmet', 'armor.head'); s.b.harm.clear(); s.harm(9, k); s.say(k, s.player()[0])
        s.say('worn', [re.sub(r'.*?(damage": \d+|no elements.*|components.*)', r'\1', s.get(f'entity {NAME}', f'equipment.{p}')) for p in ('head', 'chest')])

@scenario
def players_helped(s):
    for k in ALL:
        s.clean(); s.do(f'effect give {NAME} resistance 60 1 true'); s.hold(f'leather_leggings[{e(protection=4)}]', 'armor.legs'); s.b.ticks(2); s.harm(10, k); s.say(k, s.player()[0])
        s.do(f'effect give {NAME} fire_resistance 60 0 true'); s.b.ticks(12); s.harm(10, k); s.say('fire', s.player()[0])

@scenario
def quick_hits(s):
    for k in ALL:
        s.clean(); s.harm(3, k); s.harm(5, k); s.say(k, s.player()[0])

@scenario
def difficulties(s):
    for level in ('peaceful', 'easy', 'hard'):
        s.do(f'difficulty {level}')
        for k in ('d:plain', 'd:frost', 'd:trip', 'd:blast'):
            s.clean(); s.harm(6, k); s.say(f'{level} {k}', s.player()[0])
            if level != 'peaceful':
                s.clean(); s.mob(); s.harm(6, k, more=f'by {s.who(1)}'); s.say('by a mob', s.player()[0])
    s.do('difficulty normal')

@scenario
def rules(s):
    for rule in ('fire_damage', 'fall_damage', 'freeze_damage', 'drowning_damage'):
        s.do(f'gamerule {rule} false')
        for k in ('d:burn', 'd:trip', 'd:frost', 'd:deep/water'):
            s.clean(); s.harm(4, k); s.say(f'{rule} {k}', s.player()[0])
        s.do(f'gamerule {rule} true')

@scenario
def creative(s):
    for k in ('d:plain', 'd:design'):
        s.clean(); s.do(f'gamemode creative {NAME}'); s.harm(4, k); s.say(k, s.player()[0])

def dies(s, what):
    s.b.ticks(4); s.say(what, s.b.texts); s.b.texts.clear()
    s.b.send(CLIENT_COMMAND, vi(0)); s.b.ticks(12)

@scenario
def deaths(s):
    for k in ALL:
        s.clean(); s.b.texts.clear(); s.harm(100, k); dies(s, k)
        s.clean(); s.mob(extra='CustomName:"Zed"'); s.hold('stick[custom_name="Bonk"]', who=s.who(1)); s.harm(100, k, more=f'by {s.who(1)}'); dies(s, f'{k} by a mob')
    for k in ('d:trip', 'd:plain'):
        s.clean(); s.mob(extra='CustomName:"Zed"'); s.harm(1, 'mob_attack', more=f'by {s.who(1)}'); s.b.ticks(12); s.harm(100, k); dies(s, f'{k} after a fight')

@scenario
def mobs_hurt(s):
    for k in ALL:
        s.clean(); s.loud(); s.harm(9, k, s.who(1)); s.say(k, s.get(f'entity {s.who(1)}', 'Health')); s.say('heard', [n for n in s.noises() if n in HURTS]); s.say('told', s.b.harm)
        s.clean(); s.loud(extra='attributes:[{id:"armor",base:15},{id:"max_health",base:100}],active_effects:[{id:"minecraft:resistance",amplifier:1b,duration:900}]'); s.hold(f'leather_leggings[{e(protection=4)}]', 'armor.legs', s.who(1))
        s.harm(9, k, s.who(1)); s.harm(12, k, s.who(1)); s.say('protected', s.get(f'entity {s.who(1)}', 'Health'))

@scenario
def particular_mobs(s):
    for ty in ('witch', 'wither', 'blaze', 'iron_golem', 'snow_golem', 'strider'):
        for k in ('d:frost', 'd:burn', 'd:trip', 'd:quiet'):
            s.clean(); s.loud(ty, extra='NoAI:1b'); s.harm(8, k, s.who(1)); s.say(f'{ty} {k}', s.get(f'entity {s.who(1)}', 'Health'))
    for k in ALL:
        s.clean(); s.loud('wolf', extra='NoAI:1b,equipment:{body:{id:"minecraft:wolf_armor",count:1}}'); s.harm(8, k, s.who(1))
        s.say(f'wolf {k}', [s.get(f'entity {s.who(1)}', 'Health'), 'damage' in s.get(f'entity {s.who(1)}', 'equipment.body')])
    for k in ALL:
        s.clean(); s.loud('sulfur_cube', extra='NoAI:1b,equipment:{body:{id:"minecraft:stone",count:1}}'); s.harm(8, k, s.who(1)); s.say(f'cube {k}', s.get(f'entity {s.who(1)}', 'Health'))

@scenario
def invulnerable_things(s):
    for k in ('d:plain', 'd:design', 'd:burn'):
        s.clean(); s.loud(extra='Invulnerable:1b'); s.harm(8, k, s.who(1)); s.say(k, s.get(f'entity {s.who(1)}', 'Health'))
        s.clean(); s.do('summon item 3.5 -60 3.5 {Item:{id:"minecraft:netherite_ingot",count:1}}', 'summon item 3.5 -60 5.5 {Item:{id:"minecraft:stick",count:1}}'); s.b.ticks(3)
        s.do(f'execute as @e[type=item] run damage @s 2 {k}'); s.b.ticks(2); s.say('items', sorted(re.findall(r'data: (\S+)', s.do('execute as @e[type=item] run data get entity @s Health'))))

@scenario
def stands(s):
    for k in ALL + ['arrow', 'player_attack']:
        s.clean(); s.do(f'summon armor_stand 0.5 -60 2.5 {{UUID:[I;0,0,{s.scene},1]}}'); s.b.ticks(3); s.harm(3, k, s.who(1))
        s.say(k, [s.get(f'entity {s.who(1)}', 'Health'), s.get(f'entity {s.who(1)}', 'Fire')]); s.harm(3, k, s.who(1)); s.say('again', s.get(f'entity {s.who(1)}', 'Health'))

@scenario
def boots(s):
    for k in ALL + ['hot_floor', 'campfire']:
        s.clean(); s.hold(f'iron_boots[{e(frost_walker=1)}]', 'armor.feet'); s.harm(4, k); s.say(k, s.player()[0])
        s.clean(); s.mob(health=100); s.hold(f'iron_boots[{e(frost_walker=1)}]', 'armor.feet', s.who(1)); s.harm(4, k, s.who(1)); s.say('on a mob', s.get(f'entity {s.who(1)}', 'Health'))

@scenario
def weapons(s):
    for k in ALL + ['lightning_bolt', 'arrow', 'generic_kill']:
        for item in ('stick', 'iron_sword'):
            s.clean(); s.loud(at='0.5 -60 2.5'); s.hold(f'{item}[damage_type="{k}"]'); s.hit()
            s.say(f'{item} {k}', [s.get(f'entity {s.who(1)}', 'Health'), [x[1:] for x in s.b.harm]]); s.say('heard', [n for n in s.noises() if n in HURTS])
    s.clean(); s.loud(); s.hold('iron_spear[!damage_type]'); s.hit(); s.say('spear without', [x[1:] for x in s.b.harm])
    s.say('kept', s.do(f'item replace entity {NAME} weapon.offhand with stick[damage_type="d:nothing"]'))

@scenario
def weapons_of_mobs(s):
    for k in ('d:frost', 'd:pierce', 'd:design', 'd:quiet'):
        s.clean(); s.hold('iron_chestplate', 'armor.chest'); s.b.harm.clear(); s.mob(still=False, at='0.5 -60 1.7'); s.hold(f'iron_sword[damage_type="{k}"]', who=s.who(1))
        for _ in range(60):
            s.b.ticks(1)
            if s.b.harm: break
        s.do(f'kill {s.who(1)}'); s.b.ticks(1); s.say(k, [x[1:] for x in s.b.harm][:1])
        s.do(f'effect give {NAME} instant_health 1 10 true')

@scenario
def spikes(s):
    for k in ('d:frost', 'player_attack', 'arrow'):
        s.clean(); s.mob(); s.hold(f'iron_chestplate[{e(thorns=3)}]', 'armor.chest', s.who(1)); s.hold(f'stick[damage_type="{k}"]')
        hurt = 0
        for _ in range(25):
            s.b.harm.clear(); s.hit(wait=11); hurt += any(x[0] == 'me' for x in s.b.harm)
            s.do(f'effect give {NAME} instant_health 1 10 true')
        s.say(k, 'pricks' if hurt else 'nothing')

@scenario
def resistant_items(s):
    for item in ('iron_chestplate[damage_resistant={types:"d:frost"}]', 'iron_chestplate[damage_resistant={types:"#d:mine"}]', 'iron_chestplate[damage_resistant={types:["d:burn","d:blast"]}]'):
        for k in ('d:frost', 'd:deep/water', 'd:blast'):
            s.clean(); s.hold(item, 'armor.chest'); s.harm(9, k); s.say(f'{item} {k}', re.findall(r'damage": (\d+)', s.get(f'entity {NAME}', 'equipment.chest')))

@scenario
def tags_off_and_on(s):
    for pack in ('disable', 'enable'):
        s.do(f'datapack {pack} "file/damagetags"'); s.b.ticks(40)
        for k in ('d:burn', 'd:pierce', 'd:frost', 'd:quiet'):
            s.clean(); s.hold('iron_chestplate', 'armor.chest'); s.do(f'effect give {NAME} fire_resistance 60 0 true'); s.b.ticks(2); s.harm(8, k); s.harm(9, k); s.say(f'{pack} {k}', s.player()[0])
        s.clean(); s.mob(); s.harm(5, 'd:pierce', s.who(1)); s.say('mob', s.get(f'entity {s.who(1)}', 'Health'))

def main():
    if sys.argv[1] == 'pack':
        return write_pack(sys.argv[2])
    base.Bot, base.Stage, base.SCENARIOS = Bot, Stage, SCENARIOS
    base.main()

if __name__ == '__main__':
    main()
