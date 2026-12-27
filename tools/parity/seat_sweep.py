#!/usr/bin/env python3
"""Where riders sit: every kind of entity with one on its back, grown and young, turned and made larger or smaller,
vanilla and Flint side by side over RCON. Takes a few seconds; both servers need a flat world with nobody near.

  seat_sweep.py VANILLA_RCON FLINT_RCON [KIND...]
"""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE]
import data_sweep as ds

BODIES = '''allay armadillo axolotl bat bee blaze bogged breeze camel camel_husk cat cave_spider chicken cod copper_golem cow creaking creeper dolphin
donkey drowned elder_guardian enderman endermite evoker fox frog frostbite ghast glow_squid goat guardian happy_ghast hoglin horse husk illusioner
iron_golem llama magma_cube mooshroom mule nautilus ocelot panda parched parrot phantom pig piglin piglin_brute pillager polar_bear pufferfish rabbit
ravager salmon sheep shulker silverfish skeleton skeleton_horse slime sniffer snow_golem spider squid stray strider sulfur_cube tadpole trader_llama
tropical_fish turtle vex villager vindicator wandering_trader warden witch wither wither_skeleton wolf zoglin zombie zombie_horse zombie_nautilus
zombie_villager zombified_piglin armor_stand mannequin'''.split()
THINGS = 'minecart chest_minecart oak_boat oak_chest_boat bamboo_raft'.split()
LOOKS = [('grown', 0, 1, 0), ('young', -20000, 1, 37), ('large', 0, 1.3, 120), ('young and small', -20000, .7, -77), ('young and large', -20000, 1.7, 10)]
RIDERS = ['item_display', 'zombie', 'pig']


def main():
    s = ds.Sweep([int(x) for x in sys.argv[1:3]], 1)
    kinds = sys.argv[3:] or BODIES + THINGS
    for c in ('tick freeze', 'gamerule spawn_mobs false', 'forceload add -48 -48 47 47', 'tick step 2'):
        s.ask(c)
    ds.time.sleep(1)
    while any('Killed' in a for a in s.ask('kill @e[type=!player]')):  # (What falls apart dies later.)
        s.ask('tick step 25')
        ds.time.sleep(1.4)
    made = []
    for kind in kinds:
        for look, age, scale, yaw in LOOKS:
            if kind in THINGS and look != 'grown' or kind == 'wandering_trader' and age:  # (never young)
                continue
            n = len(made)
            # (Far enough apart that nobody pushes anybody.)
            at = f'{n % 15 * 6 - 42}.5 {-55 + n // 225 * 30} {n // 15 % 15 * 6 - 42}.5'
            size = f',attributes:[{{id:scale,base:{scale}}}]' if scale != 1 else ''
            still = 'NoGravity:1b,NoAI:1b,Invulnerable:1b'
            rider = f'{{id:{RIDERS[n % len(RIDERS)]},{still},Tags:[r{n}]}}'
            c = f'summon {kind} {at} {{Age:{age},IsBaby:{int(age < 0)}b,{still},Rotation:[{yaw}f,0f]{size},Passengers:[{rider}]}}'
            made.append((kind, look, c))
            s.ask(c)
    s.ask('tick step 2')
    ds.time.sleep(.6)
    found = other = 0
    for n, (kind, look, c) in enumerate(made):
        a, b = (re.search(r'\[.*\]', x) for x in s.ask(f'data get entity @e[tag=r{n},limit=1] Pos'))
        found += bool(a)
        if (a and a[0]) != (b and b[0]):
            other += 1
            print(f'# {kind}, {look}: {c}\n   V {a and a[0]}\n   F {b and b[0]}')
    print(len(made), 'summoned,', found, 'riders found on vanilla,', other, 'sit elsewhere on Flint')


main()
