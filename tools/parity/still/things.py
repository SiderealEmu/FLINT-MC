"""Commands about items, orbs, shots, carts, boats, clouds, crystals in a game that stands still.

  things.py SEED COUNT > LIST        then: COMMANDS=LIST NEAR=1 told_fuzz.py ...

The game is frozen and only goes on by the `tick step`s in the list. So chance goes away, and what is still told by
only one server is real.
"""
import random
import sys

R = random.Random()
f = lambda a, b, d=2: round(R.uniform(a, b), d)
I = ['stone', 'diamond_sword', 'apple', 'arrow', 'firework_rocket', 'splash_potion[potion_contents={potion:swiftness}]', 'elytra', 'tnt', 'ender_pearl']
it = lambda: R.choice(('{id:stone,count:%d}' % R.randint(1, 64), '{id:diamond_sword,components:{damage:%d}}' % R.randint(0, 99), '{id:apple,count:2,components:{custom_name:"x"}}', '{id:tipped_arrow,components:{potion_contents:{potion:poison}}}'))
B = ['stone', 'sand', 'oak_log', 'chest', 'tnt', 'water']
# kind: what it is summoned with, what is written later
K = {
 'item': (lambda: f'Item:{it()},PickupDelay:32767s,Age:-32768s,NoGravity:1b', lambda: R.choice((f'Item:{it()}', 'Health:3s', 'PickupDelay:%ds' % R.randint(3000, 9999), 'Age:%ds' % R.randint(0, 5000)))),
 'experience_orb': (lambda: f'Value:{R.randint(1, 3000)}s,Age:-32768s,NoGravity:1b', lambda: R.choice(('Value:%ds' % R.randint(1, 3000), 'Count:%d' % R.randint(1, 9), 'Age:5s'))),
 'tnt': (lambda: f'fuse:{R.randint(3000, 9000)}s,NoGravity:1b', lambda: R.choice(('fuse:%ds' % R.randint(3000, 9000), 'block_state:{Name:%s}' % R.choice(B), 'explosion_power:0f'))),
 'falling_block': (lambda: f'BlockState:{{Name:{R.choice(B)}}},Time:-9999,NoGravity:1b,DropItem:0b', lambda: R.choice(('BlockState:{Name:%s}' % R.choice(B), 'Time:%d' % R.randint(-9999, -999), 'HurtEntities:1b'))),
 'arrow': (lambda: f'pickup:{R.randint(0, 2)}b,NoGravity:1b,inGround:{R.randint(0, 1)}b' + R.choice(('', ',item:{id:tipped_arrow,components:{potion_contents:{potion:poison}}}', ',crit:1b')), lambda: R.choice(('crit:%db' % R.randint(0, 1), 'pickup:2b', 'PierceLevel:%db' % R.randint(0, 5), 'life:%ds' % R.randint(0, 900), 'inGround:0b', 'item:{id:tipped_arrow,components:{potion_contents:{custom_color:%d}}}' % R.randint(0, 99999)))),
 'spectral_arrow': (lambda: 'NoGravity:1b', lambda: R.choice(('Duration:30', 'crit:1b', 'shake:4b'))),
 'trident': (lambda: 'NoGravity:1b,item:{id:trident%s}' % R.choice(('', ',components:{enchantments:{loyalty:2}}', ',components:{enchantment_glint_override:true}')), lambda: R.choice(('DealtDamage:1b', 'item:{id:trident,components:{enchantments:{loyalty:1}}}', 'crit:1b'))),
 'snowball': (lambda: 'NoGravity:1b' + R.choice(('', f',Item:{it()}')), lambda: R.choice((f'Item:{it()}', 'HasBeenShot:1b', 'LeftOwner:1b'))),
 'splash_potion': (lambda: f'NoGravity:1b,Item:{it()}', lambda: f'Item:{it()}'),
 'fireball': (lambda: f'NoGravity:1b,acceleration_power:{R.choice((0, 0, 0.1))}d,ExplosionPower:0b', lambda: R.choice((f'Item:{it()}', 'acceleration_power:%sd' % R.choice((0, .05)), 'Motion:[0d,%sd,0d]' % f(0, .1)))),
 'small_fireball': (lambda: 'acceleration_power:0d', lambda: f'Item:{it()}'),
 'wither_skull': (lambda: 'acceleration_power:0d', lambda: 'dangerous:%db' % R.randint(0, 1)),
 'shulker_bullet': (lambda: 'Steps:0', lambda: 'Dir:%d' % R.randint(0, 5)),
 'area_effect_cloud': (lambda: f'Radius:{f(.5, 3)}f,Duration:{R.randint(900, 9999)},WaitTime:{R.choice((0, 5, 999))}', lambda: R.choice(('Radius:%sf' % f(.5, 5), 'custom_particle:{type:%s}' % R.choice(('flame', 'heart')), 'WaitTime:%d' % R.randint(0, 99), 'potion_contents:{potion:%s}' % R.choice(('poison', 'healing')), 'potion_contents:{custom_color:%d}' % R.randint(0, 9999), 'Duration:%d' % R.randint(1, 900)))),
 'end_crystal': (lambda: 'ShowBottom:%db' % R.randint(0, 1), lambda: R.choice(('ShowBottom:%db' % R.randint(0, 1), 'beam_target:[I;%d,-50,3]' % R.randint(0, 9)))),
 'minecart': (lambda: 'NoGravity:1b', lambda: R.choice(('DisplayState:{Name:%s}' % R.choice(B), 'DisplayOffset:%d' % R.randint(-6, 12), 'FlippedRotation:1b'))),
 'chest_minecart': (lambda: 'NoGravity:1b,Items:[{Slot:3b,id:stone}]', lambda: R.choice(('Items:[{Slot:1b,id:apple}]', 'LootTable:"chests/igloo_chest"', 'DisplayOffset:3'))),
 'furnace_minecart': (lambda: 'NoGravity:1b,Fuel:%ds' % R.choice((0, 900)), lambda: R.choice(('Fuel:%ds' % R.choice((0, 5, 900)), 'PushX:0.1d'))),
 'command_block_minecart': (lambda: 'NoGravity:1b,Command:"say hi"', lambda: R.choice(('Command:"say %d"' % R.randint(0, 9), 'LastOutput:"x"', 'TrackOutput:0b'))),
 'tnt_minecart': (lambda: 'NoGravity:1b', lambda: 'fuse:%d' % R.choice((-1, 4000))),
 'oak_boat': (lambda: 'NoGravity:1b', lambda: R.choice(('Rotation:[%df,0f]' % R.randint(0, 360), 'Motion:[0.1d,0d,0d]'))),
 'birch_chest_boat': (lambda: 'NoGravity:1b,Items:[{Slot:3b,id:stone}]', lambda: 'Items:[{Slot:1b,id:apple}]'),
 'firework_rocket': (lambda: 'LifeTime:9999,NoGravity:1b' + R.choice(('', ',FireworksItem:{id:firework_rocket,components:{fireworks:{explosions:[{shape:star,colors:[I;255]}]}}}')), lambda: R.choice(('ShotAtAngle:1b', f'FireworksItem:{it()}', 'LifeTime:%d' % R.randint(500, 9999)))),
 'eye_of_ender': (lambda: 'NoGravity:1b' , lambda: f'Item:{it()}'),
 'ominous_item_spawner': (lambda: f'spawn_item_after_ticks:99999L,item:{it()}', lambda: f'item:{it()}'),
 'evoker_fangs': (lambda: 'Warmup:9999', lambda: 'Warmup:%d' % R.randint(1000, 9999)),
 'armor_stand': (lambda: 'NoGravity:1b', lambda: R.choice(('Small:1b', 'ShowArms:1b', 'DisabledSlots:3'))),
}


def commands(seed, count):
    """`count` commands, one in a line."""
    R.seed('things' + seed)
    out = ['tick freeze', 'gamerule entity_drops false', 'gamerule block_drops false', 'gamerule fire_damage false', 'gamerule mob_griefing false', 'fill -10 -60 8 10 -54 8 stone', 'kill @e[type=!player]', 'team add dt', 'gamemode creative @a', 'setblock 6 -60 -5 rail', 'setblock 5 -60 -5 rail[shape=east_west]']
    KIND = list(K); R.shuffle(KIND); KIND = KIND[:16] + ['minecart', 'oak_boat']
    n = 0
    def summon(i):
        nonlocal n
        n += 1; k = KIND[i]
        return f'summon {k} {i % 9 * 1.5 - 6} {R.choice((-60, -59, -58.5))} {-5 + i // 9 * 7}.5 {{UUID:[I;9,8,{n},{i}],Tags:[d{i},every],{K[k][0]()}}}'
    for i in range(len(KIND)): out.append(summon(i))
    def who(but=()): return f'@e[tag=d{R.choice([i for i in range(len(KIND)) if KIND[i] not in but])},limit=1]'
    FL = ['Glowing:1b', 'Glowing:0b', 'Invulnerable:1b', 'Silent:1b', 'CustomName:"n%d"', 'CustomNameVisible:1b', 'NoGravity:0b', 'NoGravity:1b', 'Fire:%ds', 'HasVisualFire:1b', 'HasVisualFire:0b', 'TicksFrozen:%d', 'Air:%ds', 'PortalCooldown:%d', 'Tags:[every]', 'fall_distance:%d.5d']
    def cmd():
        k = R.randrange(26)
        if k < 6:
            i = R.randrange(len(KIND)); return f'data merge entity @e[tag=d{i},limit=1] {{{K[KIND[i]][1]()}}}'
        if k < 8:
            x = R.choice(FL); return f'data merge entity {who()} {{{x % R.randint(0, 200) if "%" in x else x}}}'
        if k == 8: return f'data modify entity {who()} Motion set value [{f(-.3, .3)}d,{R.choice((0, .2))}d,{f(-.3, .3)}d]'
        if k == 9: return f'data modify entity {who()} Rotation set value [{R.randint(-180, 180)}f,{R.randint(-90, 90)}f]'
        if k == 10: return f'data modify entity {who()} Pos[{R.randint(0, 2)}] set value {f(-6, 6)}d'
        if k in (11, 12): return f'tp {who()} ~{R.choice(("", ".5", "1", "-.01", "3", "9"))} ~{R.choice(("", ".25", "1"))} ~{R.choice(("", ".5", "-1", ".001"))}'
        if k == 13: return f'rotate {who()} {R.randint(-180, 180)} {R.randint(-90, 90)}'
        if k == 14: return f'team {R.choice(("join dt", "leave"))} {who()}'
        if k == 15: return f'damage {who(("end_crystal", "tnt_minecart", "tnt", "chest_minecart", "birch_chest_boat"))} {R.choice((0.5, 1, 4, 50))} {R.choice(("generic", "player_attack by Ann", "arrow", "explosion", "in_fire", "cactus"))}'
        if k == 16: return f'kill {who()}'
        if k in (17, 18): return summon(R.randrange(len(KIND)))
        if k == 19: return f'ride {who()} mount {who()}'
        if k == 20: return f'ride {who()} dismount'
        if k == 21: return f'item replace entity {who()} {R.choice(("container.0", "container.2", "contents", "weapon.mainhand", "armor.head"))} with {R.choice(I)}'
        if k == 22: return f'execute as {who()} on {R.choice(("passengers", "vehicle", "owner", "origin"))} run {R.choice(("tp @s ~ ~1 ~", "tag @s add w", "rotate @s 10 10"))}'
        if k == 23: return f'data modify entity {who()} Owner set from entity {R.choice(("Ann", "Bob"))} UUID'
        if k == 24: return '\n'.join(['tick step 3'] * R.choice((3, 5, 12)))
        return f'effect give {who()} glowing 3'
    while len(out) < count:
        out.append(cmd())
        if R.random() < .4: out.append(f'tick step {R.randint(1, 3)}')
    return '\n'.join(out)


if __name__ == '__main__':
    print(commands(sys.argv[1], int(sys.argv[2])))
