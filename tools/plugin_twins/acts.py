"""What both players do: a name, console lines beforehand, and the steps (orders of `Java.order` and of tools/bedrock_diff/deeds.go). The
player stands at 8.5 -60 8.5 on grass, looks along +z, has nothing and plays in survival. AT is the place in front, two blocks away."""
ME = 'Twin'
AT, UNDER = [8, -60, 10], [8, -61, 10]


def do(what, **o): return what, o
def wait(ticks): return do('wait', ticks=ticks)
def hold(item, slot=0): return f'item replace entity {ME} hotbar.{slot} with {item}'
def put(block, at=AT): return f'setblock {" ".join(map(str, at))} {block}'
def click(at=AT, **o): return do('click', at=at, **o)
def dig(ticks, at=AT): return do('dig', at=at, ticks=ticks)
def summon(kind, more='', z=10.5): return f'summon {kind} 8.5 -60 {z} {{NoAI:1b,Rotation:[180f,0f]{more}}}'
def take(box, slot): return do('move', **{'from': box, 'slot': slot, 'to': 'cursor', 'into': 0, 'count': 1, 'ticks': 3})
def lay(box, slot): return do('move', **{'from': 'cursor', 'slot': 0, 'to': box, 'into': slot, 'count': 1, 'ticks': 3})
def screen(name): return do('screen', text=name)


ACTS = [
    # Moving about.
    ('stands still', [], [wait(20)]),
    ('walks', [], [do('keys', forward=1, ticks=10), do('keys')]),
    ('sneaks', [], [do('keys', sneak=True, ticks=6), do('keys', ticks=6)]),
    ('jumps', [], [do('keys', jump=True), do('keys', ticks=16)]),
    ('sprints', [], [do('keys', forward=1, sprint=True, ticks=8), do('keys', ticks=5)]),
    ('falls 8 blocks', [f'tp {ME} 8.5 -52 8.5'], [wait(40)]),
    ('is teleported', [], [do('command', text=f'tp {ME} 4.5 -60 4.5'), wait(10)]),
    ('flies in creative', [f'gamemode creative {ME}'], [do('keys', jump=True), do('fly', ticks=10), do('stop flying'), do('keys', ticks=10)]),
    ('glides', [f'item replace entity {ME} armor.chest with elytra', f'tp {ME} 8.5 -40 8.5'], [do('glide', ticks=10), wait(60)]),
    # (The Bedrock player's own physics take a plate for a whole block, so it comes to them.)
    ('stands on a pressure plate', [], [do('command', text='setblock 8 -60 8 stone_pressure_plate'), wait(5)]),
    # Blocks.
    ('breaks dirt by hand', [put('dirt')], [dig(15)]),
    ('breaks stone', [put('stone'), hold('iron_pickaxe')], [dig(8)]),
    ('breaks grass', [put('short_grass')], [dig(0)]),
    ('breaks in creative', [f'gamemode creative {ME}', put('stone')], [dig(0)]),
    ('breaks a chest with things in it', [put('chest{Items:[{Slot:0b,id:"stick",count:3}]}'), hold('diamond_axe')], [dig(10), wait(5)]),
    ('breaks a tool', [put('stone'), hold('iron_pickaxe[damage=249]')], [dig(8)]),
    ('gives up digging', [put('stone')], [do('hit', at=AT)]),
    ('puts a block down', [hold('stone 3')], [click(UNDER)]),
    ('puts a torch on a wall', [put('stone'), hold('torch')], [click(AT, face=2, spot=[0.5, 0.5, 0])]),
    ('puts a door down', [hold('oak_door')], [click(UNDER)]),
    ('puts a bed down', [hold('red_bed')], [click(UNDER)]),
    ('puts a block where they stand', [hold('stone')], [click([8, -61, 8], passes=True, item=True)]),
    ('clicks stone with nothing', [put('stone')], [click(passes=True)]),
    ('clicks stone with a stick', [put('stone'), hold('stick')], [click(passes=True, item=True)]),
    ('opens a door', [put('oak_door[half=lower]'), put('oak_door[half=upper]', [8, -59, 10])], [click()]),
    ('pulls a lever', [put('stone'), put('lever[face=wall,facing=north]', [8, -60, 9])], [click([8, -60, 9], face=2), wait(5)]),
    ('pushes a button', [put('stone'), put('stone_button[face=wall,facing=north]', [8, -60, 9])], [click([8, -60, 9], face=2), wait(30)]),
    ('tunes a note block', [put('note_block')], [click()]),
    ('plays a note block', [put('note_block')], [do('hit', at=AT)]),
    ('rings a bell', [put('bell[attachment=floor,facing=north]')], [click(face=2, spot=[0.5, 0.5, 0.2])]),
    ('eats cake', [put('cake'), f'effect give {ME} hunger 3 255 true'], [wait(40), click(), wait(3)]),
    ('fills a composter', [put('composter'), hold('pumpkin_pie 2')], [click()]),
    ('hoes grass', [hold('iron_hoe')], [click(UNDER)]),
    ('makes a path', [hold('iron_shovel')], [click(UNDER)]),
    ('strips a log', [put('oak_log'), hold('iron_axe')], [click(face=2, spot=[0.5, 0.5, 0])]),
    ('spreads bone meal', [put('sweet_berry_bush[age=1]'), hold('bone_meal 3')], [click()]),
    ('lights TNT', [put('tnt'), hold('flint_and_steel')], [click(), wait(5)]),
    ('lights a fire', [hold('flint_and_steel')], [click(UNDER), wait(3)]),
    ('empties a bucket', [hold('water_bucket')], [do('look', yaw=0, pitch=45), do('use'), wait(3)]),
    ('fills a bucket', [put('water', UNDER), hold('bucket')], [do('look', yaw=0, pitch=45), do('use'), wait(3)]),
    ('writes a sign', [hold('oak_sign')], [click(UNDER), wait(5), do('sign', at=AT, text='Hello\nthere')]),
    ('hangs up an item frame', [put('stone'), hold('item_frame')], [click(face=2, spot=[0.5, 0.5, 0])]),
    ('puts a boat down', [hold('oak_boat')], [do('look', yaw=0, pitch=45), do('use'), wait(3)]),
    ('puts a minecart down', [put('rail'), hold('minecart')], [click(spot=[0.5, 0.1, 0.5])]),
    ('puts an armor stand down', [hold('armor_stand')], [click(UNDER)]),
    ('uses a spawn egg', [hold('cow_spawn_egg 2')], [click(UNDER)]),
    ('picks a block', [f'gamemode creative {ME}', put('stone')], [do('pick', at=AT)]),
    # Items.
    ('eats bread', [hold('bread 2'), f'effect give {ME} hunger 3 255 true'], [wait(60), do('eat'), wait(4)]),
    ('drinks a potion', [hold('potion[potion_contents="swiftness"]')], [do('eat'), wait(4)]),
    ('drinks milk', [hold('milk_bucket'), f'effect give {ME} speed 100'], [do('eat'), wait(4)]),
    ('shoots a bow', [hold('bow'), hold('arrow 4', 1)], [do('hold', ticks=22), do('release', ticks=25)]),
    ('throws a snowball', [hold('snowball 3')], [do('look', yaw=0, pitch=30), do('use', ticks=20)]),
    ('throws a splash potion', [hold('splash_potion[potion_contents="swiftness"]')], [do('look', yaw=0, pitch=60), do('use', ticks=20)]),
    ('throws an ender pearl', [hold('ender_pearl 2')], [do('look', yaw=0, pitch=20), do('use', ticks=30)]),
    ('puts a helmet on', [hold('iron_helmet')], [do('use', ticks=3)]),
    ('drops one', [hold('stone 5')], [do('drop', count=1)]),
    ('drops them all', [hold('stone 5')], [do('drop', count=5)]),
    ('picks up', [f'summon item 8.5 -59.5 10.5 {{Item:{{id:"stick",count:3}}}}'], [do('keys', forward=1, ticks=6), do('keys', ticks=8)]),
    ('selects a slot', [], [do('select', slot=3), wait(2), do('select', slot=0)]),
    ('swings in the air', [], [do('miss')]),
    ('blocks an arrow', [hold('shield')], [do('raise shield', ticks=8), do('command', text='summon arrow 8.5 -59 13 {Motion:[0.0,0.1,-1.5],damage:2.0}'), wait(12), do('lower shield')]),
    ('fishes', [hold('fishing_rod')], [do('look', yaw=0, pitch=20), do('use', ticks=45), do('use')]),
    ('gathers experience', ['summon experience_orb 8.5 -60 9.5 {Value:7}'], [wait(40)]),
    # Mobs.
    ('hits a cow', [summon('cow')], [do('attack', who='cow'), wait(12), do('attack', who='cow')]),
    ('kills a chicken', [summon('chicken', ',DeathLootTable:"empty"'), hold('diamond_sword')], [wait(12), do('attack', who='chicken'), wait(25)]),
    ('feeds a cow', [summon('cow'), hold('wheat 2')], [do('interact', who='cow')]),
    ('milks a cow', [summon('cow'), hold('bucket')], [do('interact', who='cow')]),
    ('shears a sheep', [summon('sheep', z=11.2), hold('shears')], [do('interact', who='sheep')]),
    ('leashes a cow', [summon('cow'), hold('lead')], [do('interact', who='cow'), wait(5), do('interact', who='cow')]),
    ('names a cow', [summon('cow'), hold('name_tag[custom_name="Bess"]')], [do('interact', who='cow')]),
    ('clicks a cow with nothing', [summon('cow')], [do('interact', who='cow', passes=True)]),
    ('rides a pig', [summon('pig', ',equipment:{saddle:{id:"saddle"}}')], [do('interact', who='pig', ticks=10), do('leave', ticks=10)]),
    ('rides a minecart', [put('rail'), 'summon minecart 8.5 -60 10.5'], [do('interact', who='minecart', ticks=10), do('leave', ticks=10)]),
    ('dresses an armor stand', ['summon armor_stand 8.5 -60 10.5', hold('iron_helmet')], [do('interact', who='armor_stand')]),
    # Screens.
    ('opens a chest', [put('chest[facing=north]')], [click(), wait(5), do('close')]),
    ('puts things into a chest', [put('chest[facing=north]'), hold('stone')], [click(), screen('chest'), wait(8), take('hotbar', 0), lay('chest', 4), do('close')]),
    ('takes things out of a chest', [put('chest[facing=north]{Items:[{Slot:0b,id:"stick",count:1}]}')], [click(), screen('chest'), wait(8), take('chest', 0), lay('hotbar', 2), do('close')]),
    ('puts a helmet on in the inventory', [hold('iron_helmet')], [do('inventory'), wait(5), take('hotbar', 0), lay('helmet', 0), do('close')]),
    ('crafts planks', [hold('oak_log')], [do('inventory'), wait(5), take('hotbar', 0), lay('grid', 28), wait(3), do('close')]),
    ('smelts', [put('furnace[facing=north]'), hold('raw_iron'), hold('coal', 1)],
     [click(), screen('furnace'), wait(8), take('hotbar', 0), lay('smelts', 0), take('hotbar', 1), lay('fuel', 1), wait(5), do('close')]),
    # Words, sleep, death.
    ('chats', [], [do('chat', text='Hello there')]),
    ('types a command', [], [do('command', text='seed')]),
    ('types a command that is none', [], [do('command', text='nonsense at all')]),
    ('changes to creative', [], [do('command', text='gamemode creative')]),
    ('sleeps and gets up', [put('red_bed[part=foot,facing=south]'), put('red_bed[part=head,facing=south]', [8, -60, 11]), 'time set midnight'], [click(), wait(20), do('get up'), wait(5)]),
    ('is hurt', [], [do('command', text=f'damage {ME} 3 generic')]),
    ('dies and comes back', [hold('stone 5'), f'xp add {ME} 5 levels'], [do('command', text=f'kill {ME}'), wait(25), do('respawn', ticks=20)]),
    ('is saved by a totem', [f'item replace entity {ME} weapon.offhand with totem_of_undying'], [do('command', text=f'damage {ME} 100 generic'), wait(5)]),
]
