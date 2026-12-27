"""Commands about item frames, paintings, displays and stands in a game that stands still.

  decor.py SEED COUNT > LIST        then: COMMANDS=LIST NEAR=1 told_fuzz.py ...

The game is frozen and only goes on by the `tick step`s in the list. So chance goes away, and what is still told by
only one server is real.
"""
import random
import sys

R = random.Random()


def commands(seed, count):
    """`count` commands, one in a line."""
    R.seed(int(seed))
    out = ['tick freeze', 'gamerule entity_drops false', 'gamerule block_drops false', 'fill -10 -60 8 10 -54 8 stone', 'fill -10 -60 -9 10 -54 -9 oak_planks', 'kill @e[type=!player]', 'team add dt']
    KINDS = ['item_frame', 'item_frame', 'item_frame', 'glow_item_frame', 'painting', 'painting', 'text_display', 'item_display', 'block_display', 'text_display', 'armor_stand', 'armor_stand', 'interaction', 'marker', 'item_frame', 'block_display', 'mannequin', 'cushion', 'mannequin', 'interaction']
    n = [0]
    f = lambda a, b, d=2: round(R.uniform(a, b), d)
    ITEMS = ['stone', 'diamond_sword', 'map', 'clock', 'apple', 'air', 'compass', 'player_head']
    def summon(k, i, at=None):
        n[0] += 1
        u = f'UUID:[I;9,9,{n[0]},{i}]'
        more = {'item_frame': lambda: f'Facing:{R.choice((2, 2, 3))}b,Item:{{id:{R.choice(ITEMS[:5])},count:1}},ItemRotation:{R.randint(0, 7)}b' + R.choice(('', ',Fixed:1b', ',Invisible:1b')),
                'painting': lambda: f'facing:2b,variant:{R.choice(("kebab", "aztec", "wanderer", "skull_and_roses"))}',
                'text_display': lambda: f'text:"t{i}",billboard:{R.choice(("fixed", "center", "vertical"))}', 'item_display': lambda: 'item:{id:stone,count:1}', 'block_display': lambda: 'block_state:{Name:oak_log}',
                'armor_stand': lambda: R.choice(('NoGravity:1b', 'Small:1b', 'ShowArms:1b,Marker:1b')), 'interaction': lambda: 'width:2f,height:1f'}.get(k.replace('glow_', ''), lambda: 'Silent:1b')()
        if 'frame' in k: x, y, z = (i - 7, -58 + i % 3, 7) if 'Facing:2' in more else (i - 7, -58 + i % 3, -8)
        elif k == 'painting': x, y, z = i * 2 - 9, -56, 7
        else: x, y, z = i % 16 - 7.5, -60 + (i % 2), R.choice((-4, 3.5))
        if at: x, y, z = at
        return f'summon {k} {x} {y} {z} {{{u},Tags:[d{i},every],{more}}}'
    for i, k in enumerate(KINDS): out.append(summon(k, i))
    one = lambda: f'@e[tag=d{R.randrange(len(KINDS))},limit=1]'
    of = lambda *ks: f'@e[tag=d{R.choice([i for i, k in enumerate(KINDS) if k in ks])},limit=1]'
    fr = lambda: of('item_frame', 'glow_item_frame'); di = lambda: of('text_display', 'item_display', 'block_display'); st = lambda: of('armor_stand', 'armor_stand', 'mannequin')
    any_ = lambda: R.choice((one, one, fr, di, st))()
    def cmd():
        k = R.randrange(34)
        if k == 28 and R.random() < .4: k = 1
        if k == 0: return f'data merge entity {fr()} {{ItemRotation:{R.randint(0, 9)}b}}'
        if k == 1: return f'data merge entity {fr()} {{Item:{{id:{R.choice(ITEMS)},count:{R.randint(1, 3)}}}}}'
        if k == 2: return f'item replace entity {fr()} container.0 with {R.choice(ITEMS)}'
        if k == 3: return f'data merge entity {fr()} {{{R.choice(("Invisible", "Fixed", "Glowing", "Invulnerable"))}:{R.randint(0, 1)}b}}'
        if k == 4: return f'data merge entity {any_()} {{CustomName:"n{R.randint(0, 9)}",CustomNameVisible:{R.randint(0, 1)}b}}'
        if k == 5: return f'data merge entity {di()} {{transformation:{{translation:[{f(-1, 1)}f,{f(-1, 1)}f,0f],scale:[{f(.2, 2)}f,1f,1f],left_rotation:[0f,0f,0f,1f],right_rotation:[0f,0f,0f,1f]}},interpolation_duration:{R.randint(0, 9)},start_interpolation:{R.randint(-1, 3)}}}'
        if k == 6: return f'data merge entity {di()} {{{R.choice(("teleport_duration:%d" % R.randint(0, 9), "view_range:%sf" % f(.1, 2), "shadow_radius:%sf" % f(0, 2), "brightness:{sky:%d,block:3}" % R.randint(0, 15), "billboard:%s" % R.choice(("center", "fixed")), "width:1f,height:2f"))}}}'
        if k == 7: return f'data merge entity {of("text_display")} {{text:"x{R.randint(0, 99)}",background:{R.randint(0, 9999)},line_width:{R.randint(20, 200)}}}'
        if k == 8: return f'data modify entity {any_()} Rotation set value [{R.randint(-180, 180)}f,{R.randint(-90, 90)}f]'
        if k == 9: return f'data modify entity {any_()} Pos[{R.randint(0, 2)}] set value {f(-6, 6)}d' if R.random() < .3 else f'data modify entity {any_()} Motion set value [{f(-.3, .3)}d,0d,{f(-.3, .3)}d]'
        if k in (10, 11): return f'tp {any_()} ~{R.choice(("", ".5", "1", "-.01", "3"))} ~{R.choice(("", ".25", "1"))} ~{R.choice(("", ".5", "-1", ".001"))}'
        if k == 12: return f'execute as {any_()} at @s run tp @s ^{R.choice(("", ".5", "-.1"))} ^ ^{R.choice(("", ".1", "1"))} ~{R.choice((0, 15, 90))} ~{R.choice((0, 10))}'
        if k == 13: return f'rotate {any_()} {R.randint(-180, 180)} {R.randint(-90, 90)}'
        if k == 14: return f'tag {any_()} {R.choice(("add", "remove"))} q{R.randint(0, 2)}'
        if k == 15: return f'team {R.choice(("join dt", "leave"))} {any_()}'
        if k == 16: return f'team modify dt {R.choice(("color red", "color blue", "seeFriendlyInvisibles false", "nametagVisibility never", "nametagVisibility always"))}'
        if k == 17: return f'damage {any_()} {R.choice((0.5, 1, 4))} {R.choice(("generic", "player_attack by Ann", "arrow", "explosion", "in_fire"))}'
        if k == 18: return f'kill {any_()}'
        if k in (19, 20, 21):
            i = R.randrange(len(KINDS)); return summon(KINDS[i], i)
        if k == 22: return f'ride {any_()} mount {any_()}'
        if k == 23: return f'ride {any_()} dismount'
        if k == 24: return f'setblock {R.randint(-8, 8)} {R.randint(-59, -55)} {R.choice((8, -9))} {R.choice(("air", "air", "stone", "glass", "oak_fence"))}'
        if k == 25: return f'setblock {R.randint(-8, 8)} {R.randint(-59, -55)} {R.choice((7, -8))} {R.choice(("air", "stone", "water", "torch"))}'
        if k == 26: return 'fill -10 -60 8 10 -54 8 stone'
        if k == 27: return 'fill -10 -59 7 10 -54 7 air'
        if k == 28: return '\n'.join(['tick step 3'] * R.choice((5, 5, 34)))
        if k == 29: return f'effect give {any_()} {R.choice(("glowing", "invisibility", "speed"))} 3'
        if k == 30: return f'data merge entity {st()} {{{R.choice(("Small:%db" % R.randint(0, 1), "NoGravity:%db" % R.randint(0, 1), "Invisible:%db" % R.randint(0, 1), "Marker:%db" % R.randint(0, 1), "Pose:{Head:[%df,0f,0f]}" % R.randint(0, 90), "equipment:{head:{id:stone,count:1}}", "Fire:40s"))}}}'
        if k == 31 and R.random() < .5: return f'data merge entity {of("mannequin", "interaction", "cushion")} {{{R.choice(("pose:crouching", "pose:standing", "pose:sleeping", "immovable:%db" % R.randint(0, 1), "hide_description:%db" % R.randint(0, 1), "description:x%d" % R.randint(0, 9), "main_hand:left", "hidden_layers:[cape]", "response:1b", "width:3f", "height:0.5f", "Health:%df" % R.randint(1, 20), "active_effects:[{id:glowing,duration:200}]", "equipment:{chest:{id:diamond_chestplate,count:1}}"))}}}'
        if k == 31: return f'execute as {any_()} on {R.choice(("passengers", "vehicle"))} run {R.choice(("tp @s ~ ~1 ~", "tag @s add w", "kill @s", "rotate @s 10 10"))}'
        if k == 32: return f'data remove entity {any_()} {R.choice(("CustomName", "Item", "Tags", "text", "transformation", "Glowing"))}'
        return f'execute if entity @e[type={R.choice(("item_frame", "painting", "text_display", "armor_stand"))},distance=..{R.randint(3, 9)}] run scoreboard players add #n s1 1'
    out.append('tick freeze')
    while len(out) < count:
        out.append(cmd())
        if R.random() < .4: out.append(f'tick step {R.randint(1, 3)}')
    return '\n'.join(out)


if __name__ == '__main__':
    print(commands(sys.argv[1], int(sys.argv[2])))
