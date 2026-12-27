"""Commands about mobs that turn into others, or fall apart into several, in a game that stands still.

  turned.py SEED COUNT > LIST      then: COMMANDS=LIST NEAR=1 told_fuzz.py ...

Each comes with a lot about it that the new one may or may not take over: effects, gear, names, a lead, riders, a
mount, a team, fire, breath. See mobs.py for why the game stands still.
"""
import random
import sys

R = random.Random()
c = R.choice
b = lambda: f'{R.randint(0, 1)}b'
AGE = lambda: f'Age:{c((-24000, -99, 0, 6000))},ForcedAge:{c((0, 7))}'
BABY = lambda: 'IsBaby:' + b()
PEOPLE = lambda: 'VillagerData:{type:%s,profession:%s,level:%d},Xp:%d' % (c(('plains', 'snow')), c(('none', 'mason', 'cleric')), R.randint(1, 5), c((0, 20)))
WATER = ['setblock ~ ~%d ~ water' % y for y in (0, 1, 2)]
SNOW = ['setblock ~ ~%d ~ powder_snow' % y for y in (0, 1)]
BOLT = 'summon lightning_bolt'
# What it is, what is said of it, what stands there, and what is done to it.
KINDS = [
    ('zombie', lambda: f'DrownedConversionTime:{c((0, 3))},CanBreakDoors:{b()},{BABY()}', WATER, ''),
    ('husk', lambda: f'DrownedConversionTime:{c((0, 3))},{BABY()}', WATER, ''),
    ('skeleton', lambda: f'StrayConversionTime:{c((0, 3))}', SNOW, ''),
    ('hoglin', lambda: f'TimeInOverworld:{c((297, 300))},{AGE()}', [], ''),
    ('piglin', lambda: f'TimeInOverworld:{c((297, 300))},{BABY()},Inventory:[{{id:apple,count:3}}]', [], ''),
    ('piglin_brute', lambda: 'TimeInOverworld:300', [], ''),
    ('zombie_villager', lambda: f'ConversionTime:{c((1, 3))},{BABY()},{PEOPLE()}', [], ''),
    ('tadpole', lambda: f'Age:{c((23998, 23999))},FromBucket:{b()}', [], ''),
    ('villager', lambda: f'{PEOPLE()},{AGE()}', [], BOLT),
    ('pig', AGE, [], BOLT),
    ('mooshroom', lambda: f'Type:{c(("red", "brown"))},{AGE()}', [], BOLT),
    ('slime', lambda: f'Size:{R.randint(0, 3)}', [], 'kill'),
    ('magma_cube', lambda: f'Size:{R.randint(0, 3)}', [], 'kill'),
    ('sulfur_cube', lambda: f'Size:{R.randint(0, 2)}', [], 'kill'),
]
GEAR = ['stone', 'diamond_sword', 'leather_boots', 'diamond_helmet', 'elytra', 'shield', 'bow', 'trident', 'saddle']
SLOTS = ['head', 'chest', 'legs', 'feet', 'mainhand', 'offhand', 'body', 'saddle']
MORE = [lambda: 'Glowing:' + b(), lambda: 'Invulnerable:' + b(), lambda: 'Silent:' + b(), lambda: f'CustomName:"n{R.randint(0, 1)}",CustomNameVisible:{b()}',
        lambda: 'NoGravity:' + b(), lambda: 'HasVisualFire:' + b(), lambda: 'LeftHanded:' + b(), lambda: 'FallFlying:' + b(), lambda: 'CanPickUpLoot:' + b(),
        lambda: f'TicksFrozen:{R.randint(0, 200)}', lambda: f'Air:{R.randint(0, 300)}s', lambda: f'Health:{c((1, 8, 99))}f', lambda: f'Fire:{c((0, 90))}s',
        lambda: 'attributes:[{id:max_absorption,base:8d}],AbsorptionAmount:3f', lambda: f'HurtTime:{c((0, 9))}s', lambda: f'PortalCooldown:{c((0, 99))}',
        lambda: 'active_effects:[%s]' % ','.join('{id:%s,duration:%d,amplifier:%db,show_particles:%s}' % (e, R.randint(200, 9999), R.randint(0, 2), b())
                                                 for e in R.sample(['speed', 'glowing', 'invisibility', 'health_boost', 'absorption', 'slow_falling'], R.randint(1, 3))),
        lambda: 'attributes:[{id:%s,base:%sd}]' % c((('scale', 1.5), ('max_health', 33), ('movement_speed', 0))), lambda: 'data:{x:1}', lambda: 'leash:[I;-9,-60,-9]',
        lambda: 'equipment:{%s}' % ','.join('%s:{id:%s}' % (s, c(GEAR)) for s in R.sample(SLOTS, 3)), lambda: 'drop_chances:{head:1f}',
        lambda: 'Passengers:[{id:%s,NoAI:1b,Tags:[every]}]' % c(('chicken', 'armor_stand', 'zombie'))]


def commands(seed, count):
    """At least `count` commands, one in a line."""
    R.seed('turned' + seed)
    out = ['tick freeze', *('gamerule ' + r for r in ('entity_drops false', 'mob_drops false', 'mob_griefing false', 'spawn_mobs false', 'natural_health_regeneration false')),
           'kill @e[type=!player]', 'team add dt', 'team modify dt color red', 'gamemode creative @a', 'time set 18000', 'setblock -9 -60 -9 oak_fence']
    n = 0
    while len(out) < count:
        out += ['kill @e[tag=every]', 'fill -9 -60 -4 9 -57 6 air'] + ['tick step 10'] * 3 + ['kill @e[type=!player]', 'tick step 1']
        for i in range(8):
            kind, own, there, deed = c(KINDS)
            n += 1
            x, z = i % 4 * 5 - 7, i // 4 * 6 - 2
            at = f'execute positioned {x}.5 -60 {z}.5 run '
            out += [at + s for s in there]
            said = {m().split(':')[0]: m for m in R.sample(MORE, R.randint(2, 7))}
            still = '' if there or not deed else ',NoAI:1b'
            out.append(f'summon {kind} {x}.5 -60 {z}.5 {{UUID:[I;9,8,{n},{i}],Tags:[t{i},every],PersistenceRequired:{b()},Rotation:[{R.randint(0, 359)}f,{R.randint(-90, 90)}f],'
                       f'{own()}{still}{"".join("," + m() for m in said.values())}}}')
            it = f'@e[tag=t{i},limit=1]'
            if R.random() < .3:
                out.append(f'team join dt {it}')
            if R.random() < .2:
                out += [f'summon minecart {x}.5 -60 {z}.5 {{Tags:[every,m{i}]}}', f'ride {it} mount @e[tag=m{i},limit=1]']
            if R.random() < .3:
                out.append(f'damage {it} 0.5 player_attack by Ann')
            if R.random() < .5:
                out.append('tick step 1')
            if deed:
                out.append(f'kill {it}' if deed == 'kill' else f'{deed} {x}.5 -60 {z}.5')
        out += ['tick step 1'] * 5 + ['execute as @e[tag=every] run data merge entity @s {NoAI:1b}'] + ['tick step 6'] * 3
        out += [f'data merge entity @e[tag=t{i},limit=1] {{{c(MORE)()}}}' for i in range(8)] + ['tick step 1']
    return '\n'.join(out)


if __name__ == '__main__':
    print(commands(sys.argv[1], int(sys.argv[2])))
