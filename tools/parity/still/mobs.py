"""Commands about 60 kinds of mobs without a mind of their own (NoAI) in a game that stands still.

  mobs.py SEED COUNT > LIST        then: COMMANDS=LIST NEAR=1 told_fuzz.py ...

The game is frozen and only goes on by the `tick step`s in the list. So chance goes away, and what is still told by
only one server is real.
"""
import random
import sys

R = random.Random()
f = lambda a, b, d=2: round(R.uniform(a, b), d)
b = lambda: f'{R.randint(0, 1)}b'
c = R.choice
W = ['overworld', 'the_nether']
pick = lambda *a: lambda: c(a)() if callable(c(a)) else c(a)
def one(*a):
    def g():
        x = c(a)
        return x() if callable(x) else x
    return g
I = ['stone', 'diamond_sword', 'apple', 'leather_boots', 'diamond_helmet', 'elytra', 'shield', 'bow', 'saddle', 'iron_horse_armor', 'wolf_armor', 'white_carpet', 'carved_pumpkin', 'trident', 'crossbow']
age = lambda: f'Age:{c((-24000, -99, 0, 6000))}'
own = lambda: c(('Owner:[I;1,2,3,4]', 'Sitting:' + b(), 'Tame:' + b()))
K = {
 'cow': one(age, lambda: 'variant:' + c(('cold', 'warm', 'temperate')), 'InLove:400'), 'pig': one(age, lambda: 'variant:' + c(('cold', 'warm'))), 'chicken': one(age, 'EggLayTime:9999', lambda: 'variant:' + c(('cold', 'warm')), 'IsChickenJockey:1b'),
 'sheep': one(age, lambda: f'Color:{R.randint(0, 15)}b', lambda: 'Sheared:' + b()), 'mooshroom': one(age, lambda: 'Type:' + c(('red', 'brown'))),
 'cat': one(age, own, lambda: f'CollarColor:{R.randint(0, 15)}b', lambda: 'variant:' + c(('black', 'tabby', 'jellie'))), 'wolf': one(age, own, lambda: f'CollarColor:{R.randint(0, 15)}b', lambda: 'variant:' + c(('snowy', 'pale', 'woods'))),
 'parrot': one(own, lambda: f'Variant:{R.randint(-1, 6)}'), 'fox': one(age, lambda: 'Type:' + c(('red', 'snow')), lambda: 'Sleeping:' + b(), lambda: 'Sitting:' + b(), lambda: 'Crouching:' + b()),
 'horse': one(age, lambda: f'Variant:{c((0, 1, 256, 515, 1030))}', lambda: 'Tame:' + b(), lambda: 'EatingHaystack:' + b(), 'Temper:50', lambda: 'Bred:' + b()), 'donkey': one(lambda: 'ChestedHorse:' + b(), lambda: 'Tame:' + b()),
 'llama': one(lambda: f'Strength:{R.randint(0, 6)}', lambda: f'Variant:{R.randint(0, 4)}', lambda: 'ChestedHorse:' + b()), 'camel': one(lambda: f'LastPoseTick:{c((-5, 0, 5, 99999))}L', age),
 'villager': one(age, lambda: 'VillagerData:{type:%s,profession:%s,level:%d}' % (c(('plains', 'snow', 'desert')), c(('none', 'farmer', 'cleric', 'nitwit')), R.randint(1, 5)), 'Xp:20', 'FoodLevel:5b'),
 'zombie_villager': one(lambda: 'IsBaby:' + b(), lambda: 'VillagerData:{type:%s,profession:%s,level:%d}' % (c(('plains', 'snow')), c(('none', 'mason')), R.randint(1, 5)), lambda: f'ConversionTime:{c((-1, 9000))}'),
 'zombie': one(lambda: 'IsBaby:' + b(), lambda: 'CanBreakDoors:' + b(), lambda: f'DrownedConversionTime:{c((-1, 500))}', 'InWaterTime:5'), 'husk': one(lambda: 'IsBaby:' + b()), 'drowned': one(lambda: 'IsBaby:' + b()),
 'zombified_piglin': one(lambda: 'IsBaby:' + b(), 'anger_end_time:9999999L'), 'skeleton': one(lambda: f'StrayConversionTime:{c((-1, 900))}'), 'creeper': one(lambda: 'powered:' + b(), lambda: f'Fuse:{R.randint(20, 90)}s', 'ExplosionRadius:0b'),
 'enderman': one(lambda: 'carriedBlockState:{Name:%s}' % c(('stone', 'air', 'grass_block', 'oak_stairs'))), 'slime': one(lambda: f'Size:{R.randint(0, 5)}', lambda: 'wasOnGround:' + b()), 'magma_cube': one(lambda: f'Size:{R.randint(0, 3)}'),
 'shulker': one(lambda: f'Color:{R.randint(0, 16)}b', lambda: f'Peek:{c((0, 30, 100))}b', lambda: f'AttachFace:{R.randint(0, 5)}b'), 'ghast': one(lambda: f'ExplosionPower:{R.randint(0, 5)}b'), 'phantom': one(lambda: f'size:{R.randint(0, 9)}'),
 'bee': one(age, lambda: 'HasNectar:' + b(), lambda: 'HasStung:0b', 'CannotEnterHiveTicks:5', 'anger_end_time:9999999L'), 'panda': one(age, lambda: f'MainGene:{c(("normal", "lazy", "aggressive", "brown"))}', lambda: f'HiddenGene:{c(("weak", "brown", "playful"))}'),
 'rabbit': one(age, lambda: f'RabbitType:{c((0, 1, 2, 3, 4, 5, 99))}', 'MoreCarrotTicks:9'), 'polar_bear': one(age, 'anger_end_time:9999999L'), 'goat': one(age, lambda: 'HasLeftHorn:' + b(), lambda: 'HasRightHorn:' + b(), lambda: 'IsScreamingGoat:' + b()),
 'axolotl': one(age, lambda: f'Variant:{R.randint(0, 5)}'), 'frog': one(lambda: 'variant:' + c(('cold', 'warm', 'temperate'))), 'tropical_fish': one(lambda: f'Variant:{R.randint(0, 99999999)}', lambda: 'FromBucket:' + b()), 'pufferfish': one(lambda: f'PuffState:{R.randint(0, 3)}'),
 'salmon': one(lambda: 'type:' + c(('small', 'medium', 'large'))), 'iron_golem': one(lambda: 'PlayerCreated:' + b()), 'snow_golem': one(lambda: 'Pumpkin:' + b()), 'copper_golem': one(lambda: 'weather_state:' + c(('unaffected', 'exposed', 'oxidized')), 'next_weather_age:99999999L'),
 'bat': one(lambda: 'BatFlags:' + b()), 'vex': one('life_ticks:9999', 'bound_pos:[I;1,-60,1]'), 'piglin': one(lambda: 'IsBaby:' + b(), lambda: 'IsImmuneToZombification:' + b(), lambda: 'CannotHunt:' + b(), 'TimeInOverworld:1'), 'hoglin': one(age, 'IsImmuneToZombification:1b'),
 'armadillo': one(age, lambda: 'state:' + c(('idle', 'rolling', 'scared')), 'scute_time:9999'), 'pillager': one(lambda: 'PatrolLeader:' + b(), 'CanJoinRaid:1b', 'Wave:2'), 'vindicator': one(lambda: 'Johnny:' + b()), 'evoker': one('SpellTicks:0', 'SpellTicks:40'), 'ravager': one('AttackTick:5', 'StunTick:20', 'RoarTick:9'),
 'strider': one(age), 'turtle': one(age, lambda: 'has_egg:' + b()), 'dolphin': one(lambda: 'GotFish:' + b(), 'Moistness:900'), 'allay': one('DuplicationCooldown:99L'), 'happy_ghast': one(age, 'still_timeout:5'), 'tadpole': one('Age:50'), 'wither': one('Invul:0', 'Invul:30'), 'sniffer': one(age), 'mannequin': one('pose:crouching', 'pose:standing', 'immovable:1b'),
}


def commands(seed, count):
    """`count` commands, one in a line."""
    R.seed('mobs' + seed)
    out = ['tick freeze', 'gamerule entity_drops false', 'gamerule block_drops false', 'gamerule mob_drops false', 'gamerule mob_griefing false', 'kill @e[type=!player]', 'team add dt', 'gamemode creative @a', 'gamerule spawn_mobs false', 'time set 18000']
    KIND = list(K); R.shuffle(KIND); KIND = KIND[:22]
    out.append('say ' + ' '.join(KIND))
    n = 0
    def summon(i):
        nonlocal n
        n += 1; k = KIND[i]
        more = ',' + K[k]() if R.random() < .6 else ''
        calm = ',IsImmuneToZombification:1b' if k in ('piglin', 'hoglin') and 'Immune' not in more else ''
        return f'summon {k} {i % 6 * 3 - 7.5} {c((-60, -60, -58.5))} {-8 + i // 6 * 5}.5 {{UUID:[I;9,7,{n},{i}],Tags:[d{i},every],NoAI:1b,PersistenceRequired:1b,Rotation:[{R.randint(0, 359)}f,0f]{more}{calm}}}'
    for i in range(len(KIND)): out.append(summon(i))
    who = lambda: f'@e[tag=d{R.randrange(len(KIND))},limit=1]'
    FL = ['Glowing:%db', 'Invulnerable:%db', 'Silent:%db', 'CustomName:"n%d"', 'CustomNameVisible:%db', 'NoGravity:%db', 'HasVisualFire:%db', 'LeftHanded:%db', 'FallFlying:%db']
    G = [lambda: f'TicksFrozen:{R.randint(0, 200)}', lambda: f'Air:{R.randint(0, 300)}s', lambda: f'Health:{c((1, 3, 8, 99))}f', lambda: f'AbsorptionAmount:{c((0, 4))}f', lambda: f'HurtTime:{c((0, 9))}s', lambda: 'Brain:{}', lambda: 'Fire:0s',
         lambda: 'active_effects:[%s]' % ','.join('{id:%s,duration:%d,amplifier:%db,show_particles:%s}' % (e, R.randint(200, 9999), R.randint(0, 2), b()) for e in R.sample(['speed', 'poison', 'glowing', 'invisibility', 'health_boost', 'absorption', 'slow_falling'], R.randint(0, 3))),
         lambda: 'attributes:[{id:%s,base:%sd}]' % c((('scale', f(.3, 2)), ('max_health', R.randint(1, 60)), ('movement_speed', f(0, 1)), ('max_absorption', 8))), lambda: 'equipment:{%s:{id:%s}}' % (c(('head', 'chest', 'legs', 'feet', 'mainhand', 'offhand', 'body', 'saddle')), c(I)),
         lambda: 'sleeping_pos:[I;0,-60,0]', lambda: 'leash:[I;%d,-60,3]' % R.randint(-3, 3), lambda: 'home_pos:[I;0,-60,0],home_radius:5', lambda: 'drop_chances:{head:1f}', lambda: 'data:{x:%d}' % R.randint(0, 9)]
    def cmd():
        k = R.randrange(30)
        if k < 7:
            i = R.randrange(len(KIND)); return f'data merge entity @e[tag=d{i},limit=1] {{{K[KIND[i]]()}}}'
        if k < 9: return f'data merge entity {who()} {{{c(FL) % R.randint(0, 1)}}}'
        if k < 13: return f'data merge entity {who()} {{{c(G)()}}}'
        if k == 13: return f'data modify entity {who()} Motion set value [{f(-.3, .3)}d,{c((0, .2))}d,{f(-.3, .3)}d]'
        if k == 14: return f'data modify entity {who()} Rotation set value [{R.randint(-180, 180)}f,{R.randint(-90, 90)}f]'
        if k == 15: return f'tp {who()} ~{c(("", ".5", "1", "-.01", "3"))} ~{c(("", ".25", "1"))} ~{c(("", ".5", "-1", ".001"))}'
        if k == 16: return f'rotate {who()} {R.randint(-180, 180)} {R.randint(-90, 90)}'
        if k == 17: return f'team {c(("join dt", "leave"))} {who()}'
        if k == 18: return f'damage {who()} {c((0.5, 1, 4))} {c(("generic", "player_attack by Ann", "arrow", "in_fire", "cactus"))}'
        if k == 19: return f'kill {who()}'
        if k in (20, 21): return summon(R.randrange(len(KIND)))
        if k == 22: return f'ride {who()} mount {who()}'
        if k == 23: return f'ride {who()} dismount'
        if k == 24: return f'item replace entity {who()} {c(("weapon.mainhand", "weapon.offhand", "armor.head", "armor.chest", "armor.body", "saddle", "container.0", "horse.0", "horse.chest"))} with {c(I + ["air", "chest"])}'
        if k == 25: return f'attribute {who()} {c(("scale", "max_health", "movement_speed", "armor", "step_height"))} {c(("base set %s" % f(.4, 3), "base reset", "modifier add a:%d %s add_value" % (R.randint(0, 2), f(-.2, .5)), "modifier remove a:%d" % R.randint(0, 2)))}'
        if k == 26: return f'effect {c(("give %s %s %d %d" % (who(), c(("glowing", "invisibility", "speed", "poison", "slowness", "levitation", "health_boost", "regeneration")), R.randint(1, 30), R.randint(0, 2)), "clear " + who()))}'
        if k == 27: return f'data remove entity {who()} {c(("CustomName", "equipment", "active_effects", "attributes", "Tags", "leash", "sleeping_pos"))}'
        if k == 28: return f'execute as {who()} on {c(("passengers", "vehicle", "attacker"))} run {c(("tp @s ~ ~1 ~", "tag @s add w", "rotate @s 10 10"))}'
        return '\n'.join(['tick step 3'] * c((3, 5, 12)))
    while len(out) < count:
        out.append(cmd())
        if R.random() < .4: out.append(f'tick step {R.randint(1, 3)}')
    return '\n'.join(out)


if __name__ == '__main__':
    print(commands(sys.argv[1], int(sys.argv[2])))
