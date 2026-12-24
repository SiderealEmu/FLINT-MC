"""Things that fly at mobs, at things and at blocks (for course_watch.py, ONLY=shots) and at players (for walk_watch.py, SHOTS=1)."""
import math

import course_fuzz as cf

AIMED = '''zombie skeleton cow pig sheep creeper villager iron_golem enderman blaze wither_skeleton wolf slime armor_stand item_frame oak_boat minecart end_crystal shulker
breeze snow_golem witch piglin warden cat chicken turtle armadillo strider guardian phantom spider copper_golem mannequin interaction painting drowned'''.split()
WORN = ['', '', '', 'equipment:{head:{id:iron_helmet},chest:{id:diamond_chestplate}}', 'equipment:{chest:{id:leather_chestplate,components:{enchantments:{projectile_protection:3}}}}',
        'equipment:{chest:{id:netherite_chestplate},legs:{id:netherite_leggings}}', 'active_effects:[{id:resistance,duration:900}]', 'active_effects:[{id:fire_resistance,duration:900}]',
        'Health:1f', 'AbsorptionAmount:4f', 'Invulnerable:1b', 'Glowing:1b', 'Fire:90s']
FLYING = '''arrow damage:2d
arrow damage:3d,PierceLevel:2b
arrow Fire:200s,pickup:1b
arrow item:{id:tipped_arrow,components:{potion_contents:{potion:poison}}}
arrow weapon:{id:bow,components:{enchantments:{punch:2,flame:1,power:3}}}
spectral_arrow Duration:60
trident item:{id:trident,components:{enchantments:{impaling:3}}}
snowball
ender_pearl
fireball ExplosionPower:1b
small_fireball
small_fireball
dragon_fireball
wither_skull
wither_skull dangerous:1b
wind_charge
wind_charge
breeze_wind_charge
shulker_bullet
llama_spit
firework_rocket LifeTime:12,ShotAtAngle:1b,FireworksItem:{id:firework_rocket,components:{fireworks:{explosions:[{shape:star,colors:[I;255],has_trail:1b}]}}}
firework_rocket LifeTime:30,ShotAtAngle:1b'''.split('\n')
FLYING += [f'{k}_potion Item:{{id:{k}_potion,components:{{potion_contents:{{potion:{w}}}}}}}' for k in ('splash', 'lingering')
           for w in 'swiftness harming healing poison water awkward fire_resistance slow_falling'.split()]
STRUCK = '''target bell[attachment=floor] decorated_pot chorus_flower pointed_dripstone campfire[lit=false] candle[lit=false] oak_button[face=floor] stone_button[face=floor] oak_pressure_plate tripwire cobweb
water slime_block honey_block glass white_wool amethyst_block amethyst_cluster copper_bulb lever[face=floor] oak_trapdoor oak_door sculk_sensor redstone_ore big_dripleaf powder_snow scaffolding ladder
note_block candle_cake[lit=false] white_shulker_box soul_campfire[lit=false] sweet_berry_bush bamboo oak_fence oak_stairs iron_bars turtle_egg frogspawn respawn_anchor end_rod lightning_rod
daylight_detector'''.split()


def aimed(start, end, speed):
    way = [b - a for a, b in zip(start, end)]
    fast = speed / math.sqrt(sum(v * v for v in way))
    return '[' + ','.join(f'{v * fast:.4f}d' for v in way) + ']'


def scene(r, n):
    """Three without a will, blocks between them and behind, and something that flies at them every few ticks."""
    x, y, z = n % 8 * cf.APART + 1, cf.BASE, n // 8 * cf.APART + 1
    blocks = [((a, 0, b), 'stone') for a in range(cf.W) for b in range(cf.W)]
    blocks += [((a, b, 1), r.choice(STRUCK) if r.random() < 0.4 else 'stone') for a in range(1, 13) for b in range(1, 5)]
    blocks += [((r.randrange(1, 13), r.choice((1, 1, 1, 2, 3)), r.randrange(4, 9)), r.choice(STRUCK)) for _ in range(6)]
    things, clock = [], []
    for k in range(3):
        kind, more = r.choice(AIMED), r.choice(WORN)
        hangs = kind in ('item_frame', 'painting')
        name, line = cf.thing(r, f't{n}x{k}', kind, (2.5 + 4 * k, 1 + 1.5 * hangs, 2.5), (0, 0, 0))
        if hangs: more = 'Facing:3b,Fixed:0b' + ',Item:{id:clock}' * (kind == 'item_frame')
        things.append((name, line.replace(',Silent:1b,Invulnerable:1b', ',' * bool(more) + more)))
    for i, t in enumerate(range(6, 100, 6)):
        what, _, more = r.choice(FLYING).partition(' ')
        start = r.uniform(1, 13), r.uniform(1.5, 4), 12.5
        end = (2.5 + 4 * r.randrange(3), r.uniform(1.1, 2.6), 2.5) if r.random() < 0.7 else (r.uniform(1, 13), r.uniform(1, 4), r.uniform(1, 9))
        motion = aimed(start, end, r.choice((0.6, 1.2, 2, 3)))
        owner = f',Owner:[I;{n},{r.randrange(3)},0,7]' if r.random() < 0.4 else ''
        at = ' '.join(f'{a + b:.4f}' for a, b in zip((x, y, z), start))
        clock.append((t, None, f'summon {what} {at} {{UUID:[I;{n},{10 + i},0,7],Tags:[t],Motion:{motion}{owner}{"," * bool(more)}{more}}}'))
    return blocks, things, clock
