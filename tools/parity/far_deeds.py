#!/usr/bin/env python3
"""Who gets the credit for a deed when they are far away? Vanilla and Flint side by side.

An arrow, a wolf, an ender pearl or lit TNT belongs to a player who has long gone on: to the other end of the land or to
another dimension, or lies dead. What happens then to Near, beside it, and to Far, whose it is, is the same on both servers: every packet, all
scores and statistics, advancements, what is left of the things. Each scene is played with Far beside it, far off in the same dimension,
in the Nether, before the death screen, and when Far has left the server. In three more places the game is frozen while the scene is
set: then Far goes to the Nether (`moved`), or leaves and joins again (`back`), or both go so far away that the land with all that is
on it is put away and read again when they come back (`stored`), and it goes on.

    python3 tools/parity/far_deeds.py VANILLA_PORT:RCON FLINT_PORT:RCON PASSWORD REPORTS [part of a scene's name ...]

Both servers: fresh superflat worlds of one seed, offline mode, spawn protection off. AT=beside,off,nether,dead,left,moved,back,stored: only there. SHOW=1: the answers, too. ALL=1: also what is chance. WIDE=n: more of each packet.
About three minutes for each place.
"""
import hashlib
import json
import os
import re
import struct
import sys
import threading
import time
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import javabot
from java_diff import Bot, Session, harmless, heard

FAR = struct.unpack('>4i', (lambda h: h[:6] + bytes([h[6] & 15 | 48, h[7], h[8] & 63 | 128]) + h[9:])(hashlib.md5(b'OfflinePlayer:Far').digest()))
U = '[I;%d,%d,%d,%d]' % FAR
PLACES = {'beside': 'execute in overworld run tp Far 6.5 -60 6.5 0 0', 'off': 'execute in overworld run tp Far 3000.5 -60 0.5 0 0',
          'nether': 'execute in the_nether run tp Far 0.5 100 0.5 0 0'}
PLACES |= {p: PLACES['beside'] for p in ('dead', 'left', 'moved', 'back', 'stored')}
PIG = 'summon pig 3.5 -60 3.5 {Health:1f,NoAI:1b,Tags:[t]}'
HARMING = 'potion_contents:{potion:"strong_harming"}'
# name: commands, seconds, questions
SCENES = {
    'arrow kills a pig': ([PIG, 'summon arrow 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d],damage:5d}'], 1),
    'spectral arrow kills a zombie': (['summon zombie 3.5 -60 3.5 {Health:1f,NoAI:1b}', 'summon spectral_arrow 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d],damage:5d}'], 1),
    'trident kills a pig': ([PIG, 'summon trident 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1),
    'TNT kills a pig': ([PIG, 'summon tnt 3.5 -60 5.5 {owner:U,fuse:3s}'], 1),
    'TNT breaks a block': (['setblock 4 -60 4 oak_planks', 'summon tnt 3.5 -60 5.5 {owner:U,fuse:3s}'], 1),
    'fireball': ([PIG, 'summon fireball 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1),
    'small fireball': ([PIG, 'summon small_fireball 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1),
    'wither skull': ([PIG, 'summon wither_skull 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1),
    'dragon fireball': ([PIG, 'summon dragon_fireball 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 2),
    'wind charge': ([PIG, 'setblock 4 -60 3 lever[face=floor]', 'summon wind_charge 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1),
    'snowball at a blaze': (['summon blaze 3.5 -60 3.5 {Health:1f,NoAI:1b}', 'summon snowball 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1),
    'splash potion': ([PIG, 'summon splash_potion 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d],Item:{id:"splash_potion",components:{H}}}'], 1),
    'lingering potion': ([PIG, 'summon lingering_potion 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d],Item:{id:"lingering_potion",components:{H}}}'], 2.5),
    'cloud': ([PIG, 'summon area_effect_cloud 3.5 -60 3.5 {Owner:U,Radius:2f,Duration:40,WaitTime:0,H}'], 1.5),
    'firework': ([PIG, 'summon firework_rocket 3.5 -59.5 3.5 {Owner:U,LifeTime:2,FireworksItem:{id:"firework_rocket",components:{fireworks:{explosions:[{shape:"large_ball",colors:[1]}]}}}}'], 1),
    'fangs': ([PIG, 'summon evoker_fangs 3.5 -60 3.5 {Owner:U,Warmup:0}'], 2),
    'llama spit': ([PIG, 'summon llama_spit 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1),
    'shulker bullet': ([PIG, 'summon shulker_bullet 3.5 -59 3.5 {Owner:U}'], 1),
    'Near dies by an arrow': (['gamemode survival Near', 'summon arrow 0.5 -56 0.5 {Owner:U,Motion:[0d,-1d,0d],damage:50d}'], 1.5),
    'Near dies by TNT': (['gamemode survival Near', 'summon tnt 0.5 -60 1.5 {owner:U,fuse:2s}'], 1.5),
    'Near dies by a potion': (['gamemode survival Near', 'damage Near 15 generic', 'summon splash_potion 0.5 -57 0.5 {Owner:U,Motion:[0d,-1d,0d],Item:{id:"splash_potion",components:{H}}}'], 1.5),
    'Near dies soon after a blow': (['gamemode survival Near', 'damage Near 1 player_attack by Far', 'WAIT', 'damage Near 100 fall'], 1.5),
    'a pig dies soon after a blow': ([PIG.replace('1f', '10f'), 'damage @e[tag=t,limit=1] 1 player_attack by Far', 'WAIT', 'damage @e[tag=t,limit=1] 100 fall'], 1.5),
    'a pig is hurt by an arrow, then falls': ([PIG.replace('1f', '10f'), 'summon arrow 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d],damage:1d}', 'WAIT', 'WAIT', 'damage @e[tag=t,limit=1] 100 fall'], 1.5),
    'target': (['setblock 3 -60 3 target', 'summon arrow 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1),
    'pearl': (['summon ender_pearl 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 2),
    'pearl of who sleeps on': (['execute at Far run damage Far 100 generic', 'summon ender_pearl 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1.5),
    'wolf dies': (['summon wolf 3.5 -60 3.5 {Owner:U,Sitting:1b,Tags:[t],CustomName:"Rex"}', 'WAIT', 'damage @e[tag=t,limit=1] 100 fall'], 1.5),
    'cat dies': (['summon cat 3.5 -60 3.5 {Owner:U,Sitting:1b,Tags:[t]}', 'WAIT', 'kill @e[tag=t]'], 1.5),
    'parrot dies': (['summon parrot 3.5 -60 3.5 {Owner:U,Sitting:1b,Tags:[t]}', 'WAIT', 'kill @e[tag=t]'], 1.5),
    'horse dies': (['summon horse 3.5 -60 3.5 {Owner:U,Tame:1b,Tags:[t]}', 'WAIT', 'kill @e[tag=t]'], 1.5),
    'wolf follows': (['summon wolf 3.5 -60 3.5 {Owner:U,Sitting:0b,Tags:[t]}'], 3),
    'a wolf sees its owner struck': (['summon wolf 3.5 -60 3.5 {Owner:U,Sitting:1b,Tags:[t]}', 'summon pig 4.5 -60 3.5 {NoAI:1b,Tags:[p]}', 'WAIT', 'execute at Far run damage Far 1 mob_attack by @e[tag=p,limit=1]'], 1),
    'cured villager': (['summon zombie_villager 3.5 -60 3.5 {NoAI:0b,ConversionTime:5,ConversionPlayer:U,Tags:[t],VillagerData:{type:"plains",profession:"farmer",level:1}}'], 1.5),
    'calves': (['summon cow 3.5 -60 3.5 {InLove:600,LoveCause:U}', 'summon cow 4.5 -60 3.5 {InLove:600,LoveCause:U}'], 5),
    'lead': (['summon pig 3.5 -60 3.5 {NoAI:1b,Tags:[t],leash:{UUID:U}}'], 1.5),
    'angry piglin': (['summon zombified_piglin 3.5 -60 3.5 {angry_at:U,Tags:[t]}'], 1.5),
    'bee': (['summon bee 3.5 -60 3.5 {angry_at:U,Tags:[t]}'], 1.5),
    'thrown item': (['gamemode survival Near', 'summon item 0.5 -59 0.5 {Item:{id:"diamond",count:1},Thrower:U}'], 1),
    'item of its owner': (['gamemode survival Near', 'summon item 0.5 -59 0.5 {Item:{id:"diamond",count:1},Owner:U,Tags:[t]}'], 1),
    'loyal trident': (['summon trident 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d],Tags:[t],item:{id:"trident",components:{enchantments:{loyalty:3}}}}'], 2),
    'allay': (['summon allay 3.5 -60 3.5 {Tags:[t],Brain:{memories:{"minecraft:liked_player":{value:U}}}}'], 1),
    'interaction': (['summon interaction 3.5 -60 3.5 {Tags:[t],attack:{player:U,timestamp:0L},interaction:{player:U,timestamp:0L}}', 'execute as @e[tag=t] on attacker run say hit it',
                     'execute as @e[tag=t] on target run say used it'], .5),
    'on owner': (['summon wolf 3.5 -60 3.5 {Owner:U,Sitting:1b,Tags:[t]}', 'summon arrow 5.5 -50 3.5 {Owner:U,NoGravity:1b,Tags:[a]}', 'execute as @e[tag=t] on owner run say mine',
                  'execute as @e[tag=a] on origin run say shot it', 'execute as @e[tag=t] on owner at @s run setblock ~ ~3 ~ stone'], .5),
    'bell': (['setblock 3 -60 3 bell[attachment=floor]', 'summon arrow 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1),
    'pot': (['setblock 3 -60 3 decorated_pot', 'summon arrow 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1),
    'burning arrow at TNT': (['setblock 3 -60 3 tnt', 'summon arrow 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d],Fire:100s}', 'WAIT', 'WAIT', 'data get entity @e[type=tnt,limit=1] owner'], .5),
    'burning arrow at a candle': (['setblock 3 -60 3 campfire[lit=false]', 'summon arrow 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d],Fire:100s}'], 1),
    'crystal': (['summon end_crystal 3.5 -60 6.5', PIG, 'summon arrow 3.5 -57 6.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1),
    'creeper by a player': ([PIG, 'summon creeper 3.5 -60 5.5 {ignited:1b,Fuse:3s}', 'damage @e[type=creeper,limit=1] 1 player_attack by Far'], 1),
    'boat': (['summon oak_boat 3.5 -60 3.5', 'summon arrow 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d],damage:50d}'], 1),
    'minecart with TNT': ([PIG, 'effect give Far resistance 5 3 true', 'summon tnt_minecart 3.5 -60 5.5', 'summon arrow 3.5 -57 5.5 {Owner:U,Motion:[0d,-1d,0d],Fire:100s}'], 1.5),
    'armor stand': (['summon armor_stand 3.5 -60 3.5', 'summon arrow 3.5 -57 3.5 {Owner:U,Motion:[0d,-1d,0d]}'], 1),
    'frame': (['setblock 3 -60 2 stone', 'summon item_frame 3 -60 3 {Facing:3b,Item:{id:"diamond",count:1}}', 'summon arrow 3.5 -59.5 6.5 {Owner:U,Motion:[0d,0d,-1.5d]}'], 1),
}
SCORES = '''custom:mob_kills custom:player_kills custom:deaths custom:damage_dealt custom:damage_taken custom:animals_bred custom:target_hit custom:damage_dealt_absorbed
killed:pig killed:zombie killed:player killed:blaze killed:cow killed_by:player killed_by:pig custom:talked_to_villager picked_up:diamond'''.split()
CRITERIA = 'totalKillCount playerKillCount deathCount health teamkill.red killedByTeam.blue'.split()
ASK = ['scoreboard players list Far', 'scoreboard players list Near', 'execute if entity @e[type=pig]', 'data get entity Far Health', 'data get entity Near Health',
       'data get entity Far Pos', 'data get entity Far Dimension', 'data get entity @e[tag=t,limit=1] Pos', 'data get entity @e[tag=t,limit=1] angry_at', 'data get entity @e[tag=t,limit=1] leash',
       'data get entity @e[tag=t,limit=1] Owner', 'data get entity @e[tag=t,limit=1] Item', 'data get entity @e[tag=t,limit=1] Motion', 'execute as @e[type=item] run data get entity @s Item',
       'execute if entity @e[type=cow]', 'execute if entity @e[type=villager]']
ASK += [f'execute if entity @a[advancements={{{a}=true}}]' for a in ('adventure/kill_a_mob', 'adventure/shoot_arrow', 'adventure/throw_trident', 'husbandry/breed_an_animal', 'story/cure_zombie_villager',
                                                                     'husbandry/tame_an_animal', 'adventure/whos_the_pillager_now', 'nether/return_to_sender')]


class Nobody:
    """In the place of a player who has left."""

    def __init__(self, of):
        of.sock.close()
        self.log, self.step = of.log, 'between'

    def pump(self, secs):
        time.sleep(secs)

    def send(self, *packet):
        pass


def back(s):
    """Far joins again, if they are not there."""
    if isinstance(s.b, Nobody):
        log, s.b = s.b.log, s.join('Far')
        s.b.log[:] = log
        s.b.step = 'between'


def play(s, wanted, places):
    try:
        s.cmd(*(f'gamerule {r}' for r in ('advance_time false', 'advance_weather false', 'spawn_mobs false', 'random_tick_speed 0', 'respawn_radius 0', 'natural_health_regeneration false', 'immediate_respawn true')),
              'time set 18000', 'setworldspawn 0 -60 0', 'forceload add 0 0', 'execute in the_nether run forceload add 0 0', 'execute in the_nether run fill -3 99 -3 3 103 3 air',
              'execute in the_nether run fill -3 99 -3 3 99 3 stone', 'team add red', 'team add blue', 'team modify red color red', 'team modify blue color blue')
        for i, c in enumerate(['minecraft.' + x.replace(':', ':minecraft.') for x in SCORES] + CRITERIA): s.cmd(f'scoreboard objectives add o{i} {c}')
        s.a, s.b = s.join('Near'), s.join('Far')
        # (Each has seen the other once: a client of the tests never forgets who that was.)
        s.cmd('team join red Near', 'team join blue Far', 'tp Near 0.5 -60 0.5 0 0', PLACES['beside'])
        s.wait(1.5)
        for place in places:
            for name, (lines, secs) in SCENES.items():
                if wanted and not any(w in name for w in wanted): continue
                back(s)
                for c in (s.a, s.b):
                    c.step = 'between'
                    # (Back to life, whoever is dead.)
                    c.send(12, javabot.vi(0))
                s.wait(.2)
                s.cmd('gamemode creative Near', 'gamemode survival Far', 'effect clear @a', 'effect give @a instant_health 1 9 true', 'kill @e[type=!player]', PLACES[place], 'tp Near 0.5 -60 0.5 0 0',
                      'fill -8 -60 -8 8 -55 8 air strict', 'fill -8 -61 -8 8 -61 8 bedrock strict', 'clear @a', 'recipe take @a *', 'advancement revoke @a everything', 'xp set @a 0 points', 'xp set @a 0 levels',
                      'execute as Far at @s run fill ~ ~3 ~ ~ ~3 ~ air')
                s.wait(1)
                s.cmd('kill @e[type=!player]')
                s.wait(.3)
                if place == 'dead':
                    s.cmd('damage Far 100 generic')
                    s.wait(1.3)
                if place == 'left':
                    s.b = Nobody(s.b)
                    s.wait(.3)
                frozen = place in ('moved', 'back', 'stored')
                if frozen: s.cmd('tick freeze')
                s.cmd('scoreboard players reset *')
                for c in (s.a, s.b): c.step = f'{name}, {place}'
                for c in lines:
                    if c == 'WAIT':
                        if not frozen: s.wait(.7)
                    else: s.cmd(c.replace('H}', HARMING + '}').replace(':U', ':' + U))
                if frozen:
                    for c in (s.a, s.b): c.step = 'between'
                    s.wait(.3)
                    if place == 'back':
                        s.b = Nobody(s.b)
                        s.wait(.5)
                        back(s)
                    elif place == 'stored':
                        s.cmd('forceload remove 0 0', 'tp @a 5000.5 -60 5000.5')
                        for _ in range(40):
                            s.wait(.5)
                            if 'passed' not in s.rc.cmd('execute if loaded 0 -60 0'): break
                        else: s.said.setdefault(f'{name}, {place}', []).append(('is the land put away', 'no'))
                        s.wait(1)
                        s.cmd('tp Near 0.5 -60 0.5 0 0', PLACES[place], 'forceload add 0 0')
                        s.wait(1)
                    else: s.cmd(PLACES['nether'])
                    s.wait(1)
                    if place != 'moved':
                        # (Vanilla shows who comes to a place what is read there only once they have moved to another section.)
                        for z in 20, -20:
                            s.cmd(f'execute as @a at @s run tp @s ~ ~ ~{z}')
                            s.wait(.3)
                    for c in (s.a, s.b): c.step = f'{name}, {place}'
                    s.cmd('tick unfreeze')
                s.wait(secs)
                s.cmd(*ASK)
    except Exception:
        s.error = traceback.format_exc()


# What hangs on chance: how much experience there is and who picks it up when, where drops fly and mobs stroll, which blocks break.
WIDE = int(os.environ.get('WIDE', 260))
CHANCE = re.compile(r'''set_experience|update_advancements|take_item_entity|explode|remove_entities|level_particles|block_update|set_health|set_chunk_cache_radius|set_simulation_distance
\S+ experience_orb|add_entity item|sound|waypoint|ping|player_combat_end|entity_event \S+ 60
set_entity_data (me|player) (18|9|10|11)=|set_entity_data \S+ (0|1)=|set_entity_data (item|pig|zombie|wolf|cow|bee|cat|parrot|horse|allay|villager) 
(add_entity|set_entity_data) endermite |set_entity_data (tnt|area_effect_cloud) 8=|set_entity_data creeper 16=|update_attributes \S+ minecraft:movement_speed='''.replace('\n', '|'))


# The same of single scenes: packets, and questions (where mobs that stroll about went, how much a mob dropped).
ROAMING, DROPS = 'data get entity @e[tag=t,limit=1] Pos', 'execute as @e[type=item] run data get entity @s Item'
CHANCES = {n: ['-', {ROAMING}] for n in ('angry piglin', 'bee', 'allay', 'loyal trident', 'cured villager', 'wolf follows', 'a wolf sees its owner struck')}
CHANCES |= {n: ['-', {DROPS}] for n in SCENES if re.search('kills|dies|calves|fire|skull|potion|cloud|fangs|spit|bullet|a pig|crystal|snowball|creeper|cart|charge', n)}
CHANCES['minecart with TNT'][0], CHANCES['wolf follows'][0] = 'add_entity_motion me', 'add_entity wolf'
CHANCES['minecart with TNT'][1] |= {'scoreboard players list Far', 'data get entity Far Health'}
CHANCES['cured villager'][0] = 'damage_event zombie|set_entity_data zombie'
# (Out of a frozen game: in which tick a thing is told, and which cow or goal has the first turn, goes by their numbers.)
for n in SCENES:
    if re.search('fireball|skull', n): CHANCES.setdefault(n, ['-', set()])[0] = 'projectile_power'
CHANCES['calves'][0] = 'add_entity cow'
CHANCES['burning arrow at TNT'] = ['set_entity_data arrow 10', set()]
CHANCES['bee'][1] |= {'data get entity @e[tag=t,limit=1] Motion'}
# What Flint does its own way: a mob there does not walk to where its enemy in another dimension would be, and a blow by
# `/damage .. by` somebody in another dimension is nobody's fight. A lead that snaps as it is put on is not shown first.
# (An angry piglin out of a frozen game finds its enemy sooner or later, or forgives them: chance on both servers.)
OWN = {'lead, off', 'angry piglin, nether', 'angry piglin, moved', 'angry piglin, back', 'angry piglin, stored', 'a wolf sees its owner struck, nether'}


def alike(text):
    """An answer without what is chance in it (small parts of positions, the order of scores)."""
    if '{id: ' in text or 'id: "' in text: return ' '.join(sorted(text.split(' has the following')))
    if ' has ' in text and ' score' in text: return ' '.join(sorted(re.findall(r'\[[^]]*\]: -?\d+', text)))
    return re.sub(r'-?\d+\.\d+', lambda m: str(round(float(m.group()))), text)


def told(name, x):
    # (The parts of a text stand in any order.)
    if name == 'disguised_chat': x = ''.join(sorted(re.findall('..', x)))
    if name in ('system_chat', 'player_combat_kill'): x = re.sub(r'"uuid": \{[^}]*\}|"insertion": "[0-9a-f-]{36}"', '"uuid"', x)
    return name, x


def main():
    vanilla, flint, password, reports, *wanted = sys.argv[1:]
    places = os.environ.get('AT', 'beside,off,nether,dead,left,moved,back,stored').split(',')
    packets = json.load(open(f'{reports}/packets.json'))
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['play']['clientbound'].items()}
    for r, v in json.load(open(f'{reports}/registries.json')).items():
        Bot.kinds[r.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    javabot.HOST = '127.0.0.1'
    javabot.ITEM.update({n: i for i, n in Bot.kinds['item'].items()})
    pair = [Session(vanilla, password), Session(flint, password)]
    started = time.time()
    threads = [threading.Thread(target=play, args=(s, wanted, places)) for s in pair]
    for t in threads: t.start()
    for t in threads: t.join()
    for s, n in zip(pair, ('vanilla', 'Flint')):
        if s.error: print(f'{n} stopped at {s.a.step if s.a else "?"}:\n{s.error}')
    differ = same = 0
    for step in [f'{n}, {p}' for p in places for n in SCENES]:
        lines = []
        packets_too, asked_too = CHANCES.get(step.rsplit(', ', 1)[0], ('-', ())) if 'ALL' not in os.environ else ('-', ())
        for (c, x), (_, y) in zip(*(s.said.get(step, []) for s in pair)):
            if 'SHOW' in os.environ: print(step, '|', c[:80], '|', x[:200])
            if c in asked_too: continue
            if alike(x) != alike(y): lines.append(f'  /{c}\n     vanilla: {x[:300]}\n     Flint:   {y[:300]}')
            else: same += 1
        for who, called in (('a', 'Near'), ('b', 'Far')):
            v, f = ({told(n, x) for n, x in heard(getattr(s, who).log, step)} if getattr(s, who) else set() for s in pair)
            same += len(v & f)
            for n, x in sorted(v ^ f):
                if (n, x) in f and harmless(n, x) or 'ALL' not in os.environ and (CHANCE.match(f'{n} {x}') or re.match(packets_too, f'{n} {x}')): continue
                lines.append(f'  {called}: only {"vanilla" if (n, x) in v else "Flint  "} {n} {x[:WIDE]}')
        if lines and step in OWN and 'ALL' not in os.environ: print(f'== {step}: differs, on purpose')
        elif lines:
            differ += 1
            print(f'== {step}', *lines, sep='\n')
    print(f'{same} things the same, {differ} scenes differ, {time.time() - started:.0f} seconds')
    sys.exit(bool(differ))


if __name__ == '__main__':
    main()
