r"""Functions that bring something into the world and do things with it in the same tick.

  together.py SEED COUNT PACK_FOLDER > LIST     then: PACKS=PACK_FOLDER COMMANDS=LIST NEAR=1 SKIP=... told_fuzz.py ...

Vanilla tells clients of something new at once and then of each thing that happens to it; Flint tells of it at the
end of the tick as it is by then. What clients show and play must come out the same: hits, sounds, particles, riders,
what is written on the screen. So leave out what is only about the way there:

  SKIP='add_entity|remove_entities|set_entity_data|update_attributes|stands|passengers \w+: *\??$|mount.onboard|set_equipment player slot \d: 00'
"""
import json
import os
import random
import shutil
import sys

R = random.Random()
KINDS = ('zombie pig cow creeper villager horse wolf bee armor_stand item_frame oak_boat minecart chest_minecart item_display text_display interaction item '
         'experience_orb tnt falling_block arrow snowball firework_rocket lightning_bolt area_effect_cloud evoker_fangs end_crystal shulker slime iron_golem allay wither '
         'splash_potion fireball wind_charge marker painting goat warden enderman blaze phantom guardian vex squid cod mannequin breeze camel happy_ghast strider').split()
MORE = {'item': 'Item:{id:apple,count:2}', 'creeper': 'Fuse:1s', 'tnt': 'fuse:2s', 'firework_rocket': 'LifeTime:1', 'falling_block': 'BlockState:{Name:"sand"}',
        'splash_potion': 'Item:{id:splash_potion,components:{potion_contents:{potion:harming}}}', 'text_display': 'text:"a"', 'item_display': 'item:{id:stone}',
        'item_frame': 'Facing:1b,Fixed:1b', 'painting': 'facing:2b'}


def after(new):
    """Something done with `new`."""
    k = R.randrange(30)
    hit = f'{R.choice((0, 1, 1, 3, 100))} {R.choice(("generic", "player_attack by Ann", "in_fire", "arrow", "magic", "explosion", "freeze", "drown"))}'
    if k < 4: return f'damage {new} {hit}'
    if k == 4: return f'kill {new}'
    if k == 5: return f'effect give {new} {R.choice(("instant_damage", "instant_health", "speed 5", "poison 5", "glowing 9", "levitation 2"))}'
    if k == 6: return f'tp {new} ~{R.choice(("", "2", "-1"))} ~{R.choice(("", "1"))} ~'
    if k == 7: return f'data merge entity {new} {{{R.choice(("Fire:40s", "Health:1f", "NoAI:1b", "Silent:1b", "Invulnerable:1b", "Air:0s", "HasVisualFire:1b", "Age:-100", "AbsorptionAmount:4f"))}}}'
    if k == 8: return f'ride Ann mount {new}'
    if k == 9: return f'ride {new} mount Bob'
    if k == 10: return f'ride {new} mount @n[tag=old]'
    if k == 11: return R.choice(('ride Ann dismount', f'ride {new} dismount'))
    if k == 12: return f'swing {new} {R.choice(("mainhand", "offhand"))}'
    if k == 13: return f'execute as {new} at @s run playsound entity.pig.ambient neutral @a ~ ~ ~'
    if k == 14: return f'execute at {new} run particle flame ~ ~ ~'
    if k == 15: return f'title Ann actionbar "n{R.randint(0, 99)}"'
    if k == 16: return f'item replace entity {new} {R.choice(("armor.head", "weapon.mainhand", "armor.chest"))} with {R.choice(("diamond_helmet", "iron_sword", "elytra", "shield", "stone"))}'
    if k == 17: return f'execute as {new} run say here'
    if k == 18: return f'team join t{R.randint(0, 1)} {new}'
    if k == 19: return f'attribute {new} max_health base set {R.choice((1, 5, 40))}'
    if k == 20: return f'damage {R.choice(("Ann", "Bob"))} 1 {R.choice(("mob_attack", "player_attack", "explosion"))} by {new}'
    if k == 21: return f'execute as {new} at @s run summon {R.choice(("snowball", "lightning_bolt", "experience_bottle", "small_fireball"))} ~ ~1 ~'
    if k == 22: return f'data modify entity {new} {R.choice(("Motion set value [0d,0.5d,0d]", "Motion set value [0.2d,0d,0d]", "Rotation set value [90f,0f]", "Rotation set value [10f,40f]"))}'
    if k == 23: return f'execute as {new} at @s run setblock ~ ~ ~ {R.choice(("water", "fire", "air", "stone", "lava"))}'
    if k == 24: return f'tellraw @a [{{selector:"{new}"}}]'
    if k == 25: return f'loot spawn 0 -59 2 kill {new}'
    if k == 26: return f'execute at {new} run playsound minecraft:block.note_block.bell master @a ~ ~ ~'
    if k == 27: return f'tp Ann {new}'
    if k == 28: return f'data merge entity {new} {{leash:{{UUID:[I;7,7,7,7]}}}}'
    return f'kill {new}'


def commands(seed, count, folder):
    R.seed(int(seed))
    name = os.path.basename(folder.rstrip('/'))
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(f'{folder}/data/same/function')
    json.dump({'pack': {'description': name, 'min_format': [100, 0], 'max_format': [200, 0]}}, open(f'{folder}/pack.mcmeta', 'w'))
    out = ['team add t0', 'team add t1', 'gamerule show_death_messages true', 'gamerule mob_griefing false', 'gamemode creative Bob', 'effect give Ann resistance infinite 4 true', 'tick freeze',
           'kill @e[type=!player]', 'tick step 25']
    for i in range(count):
        kind = R.choice(KINDS)
        x, z = R.randint(-4, 4), R.randint(2, 5)
        lines = [f'summon {kind} {x} -59 {z} {{Tags:[new]{"," + MORE[kind] if kind in MORE else ""}}}'] + [after('@n[tag=new]') for _ in range(R.randint(1, 4))]
        if R.random() < .3: lines.insert(0, f'summon {R.choice(("pig", "minecart", "armor_stand"))} {-x} -59 {z} {{Tags:[old]}}')
        if R.random() < .3: lines.append('kill @e[tag=new]')
        open(f'{folder}/data/same/function/g{i}.mcfunction', 'w').write('\n'.join(lines) + '\n')
        out += [f'function same:g{i}', 'tick step 1', 'tick step 3', 'ride Ann dismount', 'ride Bob dismount', 'tp @e[type=!player] 0 -200 0', 'kill @e[type=!player]', 'tick step 21',
                'fill -8 -60 -2 8 -56 8 air', 'effect clear Ann', 'effect give Ann resistance infinite 4 true', 'tp Ann 0 -60 0 0 0', 'tp Bob 2 -60 0 0 0', 'tick step 2']
    return out


if __name__ == '__main__':
    print('\n'.join(commands(sys.argv[1], int(sys.argv[2]), sys.argv[3])))
