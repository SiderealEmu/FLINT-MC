#!/usr/bin/env python3
"""How fast data packs run: the same functions on vanilla and on Flint, timed by `/stopwatch`.

  python3 command_speed.py pack <world folder>...     write the pack (before the servers start,
                                                      or /reload after it)
  python3 command_speed.py <vanilla rcon> <flint rcon> [-r rounds] [-c case,...] [-x 8]

Both servers: flat world, RCON password `parity`, `pause_when_empty_seconds` 0. A case is a
function of a few lines that runs many times in a row; a round runs each case once, and the
fastest round counts (Java compiles while it runs, so give it 12 or more). `-x 8` runs everything
eight times in a round and divides: the stopwatch counts whole milliseconds.
"""
import json, os, sys, time

NS = 'speed'

# name: (lines of the function, how often it runs in a round / 100)
CASES = {
    'scores_add': (['scoreboard players add #a speed 1', 'scoreboard players remove #b speed 1', 'scoreboard players set #c speed 7',
                    'scoreboard players operation #a speed += #c speed', 'scoreboard players operation #d speed = #a speed',
                    'scoreboard players operation #d speed %= #c speed'], 50),
    'if_score': (['execute if score #c speed matches 1.. run scoreboard players add #e speed 1',
                  'execute if score #c speed matches 9.. run scoreboard players add #e speed 1',
                  'execute unless score #c speed = #a speed run scoreboard players set #f speed 1',
                  'execute if score #c speed > #b speed if score #d speed matches 0..10 run scoreboard players set #f speed 2'], 50),
    'store': (['execute store result score #g speed run scoreboard players get #c speed',
               'execute store result storage speed:a out.value int 2 run scoreboard players get #c speed',
               'execute store result score #g speed run data get storage speed:a out.value'], 50),
    'storage': (['data modify storage speed:a list append value {id:"x",n:3}', 'data modify storage speed:a copy set from storage speed:a list[-1]',
                 'data modify storage speed:a copy.n set value 5', 'data remove storage speed:a list[0]',
                 'execute if data storage speed:a copy{n:5} run data modify storage speed:a hit set value 1b'], 50),
    'as_tagged': (['execute as @e[tag=speed_m] run scoreboard players add @s speed 1'], 5),
    'as_type': (['execute as @e[type=pig] run scoreboard players add @s speed 1'], 5),
    'one_tagged': (['execute as @e[tag=speed_one,limit=1] run scoreboard players add @s speed 1', 'execute as @e[type=marker,tag=speed_one] at @s if entity @e[tag=speed_two,distance=..20] run scoreboard players add #n speed 1'], 10),
    'nearest': (['execute positioned 8 -60 8 as @e[type=marker,distance=..6,limit=1,sort=nearest] run scoreboard players add #n speed 1',
                 'execute positioned 8 -60 8 if entity @e[type=pig,distance=..3] run scoreboard players add #n speed 1'], 10),
    'scored': (['execute as @e[scores={speed=1..},tag=speed_m] run scoreboard players set @s speed 1'], 5),
    # (Most lines that packs run every tick are for somebody who is not there.)
    'idle_scores': (['execute as @e[scores={speed_t=5000..}] run scoreboard players add #x speed 1', 'execute as @a[scores={speed_t=5000..}] run scoreboard players add #x speed 1',
                     'execute at @e[type=pig,scores={speed_t=5000..}] run scoreboard players add #x speed 1', 'execute if entity @e[tag=speed_m,scores={speed_t=5000..}] run scoreboard players add #x speed 1'], 5),
    'idle_tags': (['execute as @e[tag=speed_none] run scoreboard players add #x speed 1', 'execute as @a[tag=speed_none] at @s run scoreboard players add #x speed 1',
                   'execute if entity @e[type=marker,tag=speed_none,distance=..5] run scoreboard players add #x speed 1'], 5),
    'timers': (['scoreboard players add @e[tag=speed_m] speed_t 1', 'execute as @e[scores={speed_t=100..}] run scoreboard players set @s speed_t 0'], 2),
    'nbt': (['execute as @e[type=pig,nbt={NoAI:1b}] run scoreboard players add @s speed 1'], 1),
    'entity_data': (['execute as @e[type=marker,limit=20] run data modify entity @s data.n set value 3',
                     'execute as @e[type=marker,limit=20] store result score @s speed run data get entity @s data.n'], 2),
    'move': (['execute as @e[type=marker,limit=50] at @s run tp @s ~ ~ ~ ~5 ~'], 5),
    'tags': (['tag @e[type=pig] add speed_t', 'tag @e[type=pig,tag=speed_t] remove speed_t'], 5),
    'ray': (['execute positioned 4 -58 4 rotated 30 0 run function speed:ray_step'], 5),
    'blocks': (['setblock 2 -58 2 stone', 'execute if block 2 -58 2 stone run setblock 2 -58 2 air', 'execute if block 3 -61 3 #minecraft:dirt run scoreboard players add #k speed 1'], 20),
    'fill': (['fill 0 -57 0 15 -54 15 glass', 'fill 0 -57 0 15 -54 15 air'], 1),
    'macro': (['function speed:macro_step with storage speed:m'], 50),
    'macro_many': (['execute store result storage speed:m n int 1 run scoreboard players add #m speed 1', 'function speed:macro_step with storage speed:m'], 50),
    # (As packs reach into lists and worlds with macros: other arguments at every call.)
    'macro_path': (['execute store result storage speed:m i int 1 run scoreboard players add #i speed 1', 'execute if score #i speed matches 96.. run scoreboard players set #i speed -1',
                    'function speed:macro_row with storage speed:m'], 20),
    'macro_place': (['execute store result storage speed:m i int 1 run scoreboard players add #i speed 1', 'execute if score #i speed matches 14.. run scoreboard players set #i speed -14',
                     'execute store result storage speed:m n int 1 run scoreboard players add #m speed 1', 'function speed:macro_at with storage speed:m'], 20),
    'summon': (['summon marker 1 -60 1 {Tags:["speed_new"],data:{a:1}}', 'kill @e[tag=speed_new]'], 5),
    'summon_mob': (['summon pig 1 -60 1 {Tags:["speed_new"],NoAI:1b}', 'tp @e[tag=speed_new] 0 -200 0', 'kill @e[tag=speed_new]'], 2),
    'items': (['item replace block 5 -60 5 container.0 with diamond_sword[damage=5]', 'data get block 5 -60 5 Items[0].id', 'item replace block 5 -60 5 container.0 with air'], 10),
    'loot_block': (['loot replace block 5 -60 5 container.0 2 mine 12 -60 12 diamond_pickaxe[enchantments={fortune:3}]',
                    'loot replace block 5 -60 5 container.0 2 mine 13 -60 12 shears',
                    'loot replace block 5 -60 5 container.0 2 mine 3 -61 3 wooden_shovel'], 10),
    'loot_mob': (['loot replace block 5 -60 5 container.0 5 kill @e[tag=speed_two,limit=1]'], 10),
    'loot_chest': (['loot replace block 5 -60 5 container.0 27 loot minecraft:chests/simple_dungeon'], 5),
    'predicate': (['execute as @e[type=pig,limit=20,predicate=speed:grounded] run scoreboard players add #p speed 1', 'execute if predicate speed:chance run scoreboard players add #p speed 1'], 5),
    'summon_as': (['execute summon marker run tag @s add speed_new', 'kill @e[tag=speed_new]'], 5),
    'effects': (['effect give @e[tag=speed_two] speed 10 1 true', 'effect give @e[tag=speed_two] strength infinite 0 true', 'effect clear @e[tag=speed_two]'], 10),
    'attributes': (['attribute @e[tag=speed_two,limit=1] max_health modifier add speed:m 2 add_value', 'attribute @e[tag=speed_two,limit=1] max_health modifier remove speed:m',
                    'execute store result score #at speed run attribute @e[tag=speed_two,limit=1] movement_speed get 1000'], 10),
    'merge_mob': (['data merge entity @e[tag=speed_two,limit=1] {CustomName:"a",Fire:0s}', 'data modify entity @e[tag=speed_two,limit=1] NoAI set value 1b'], 5),
    'mob_items': (['item replace entity @e[tag=speed_two,limit=1] weapon.mainhand with iron_sword[custom_data={a:1}]',
                   'execute as @e[tag=speed_two] if items entity @s weapon.mainhand iron_sword[custom_data~{a:1}] run scoreboard players add #it speed 1',
                   'item replace entity @e[tag=speed_two,limit=1] weapon.mainhand with air'], 5),
    'modify': (['item replace block 5 -60 5 container.1 with diamond_sword', 'item modify block 5 -60 5 container.1 speed:named', 'item modify block 5 -60 5 container.1 {type:"set_count",count:1}'], 5),
    'chests': (['setblock 9 -60 5 chest{Items:[{Slot:0b,id:"stone",count:3},{Slot:1b,id:"diamond_sword",components:{damage:4}}]}', 'data modify block 9 -60 5 Items[0].count set value 5',
                'execute if data block 9 -60 5 Items[{Slot:1b}] run setblock 9 -60 5 air'], 10),
    'clone': (['clone 0 -61 0 15 -58 15 0 -52 0', 'fill 0 -52 0 15 -49 15 air'], 1),
    'clone_few': (['clone 0 -61 0 3 -60 3 8 -52 8', 'fill 8 -52 8 11 -51 11 air'], 10),
    'riders': (['ride @e[tag=speed_one,limit=1] mount @e[tag=speed_two,limit=1]', 'execute as @e[tag=speed_two] on passengers run scoreboard players add @s speed 1', 'ride @e[tag=speed_one,limit=1] dismount'], 5),
    'hurt': (['damage @e[tag=speed_two,limit=1] 1 generic', 'data modify entity @e[tag=speed_two,limit=1] Health set value 10f'], 5),
    'teams': (['team join speed @e[tag=speed_two]', 'execute if entity @e[team=speed] run scoreboard players add #te speed 1', 'team leave @e[tag=speed_two]'], 10),
    'texts': (['data modify entity @e[type=text_display,limit=1] text set value [{text:"a "},{score:{name:"#c",objective:"speed"},color:"red"}]', 'bossbar set speed:bar value 5', 'bossbar set speed:bar value 6'], 10),
    'heads': (['execute as @e[tag=speed_two] at @s anchored eyes facing 3 -60 9 run rotate @s ~ ~', 'execute as @e[tag=speed_two] at @s rotated as @s positioned ^ ^ ^1 run scoreboard players add #he speed 1'], 10),
    'by_uuid': (['data modify entity 0-0-0-0-77 data.n set value 3', 'execute as 0-0-0-0-77 at @s run scoreboard players add @s speed 1'], 20),
    'as_at_if': (['execute as @e[tag=speed_m] at @s if block ~ ~-1 ~ dirt run scoreboard players add @s speed 1'], 5),
    'as_at_tp': (['execute as @e[type=pig] at @s run tp @s ~ ~ ~ ~5 0'], 5),
    'near_each': (['execute as @e[type=pig] at @s if entity @e[type=marker,distance=..2] run scoreboard players add @s speed 1'], 1),
    'in_box': (['execute as @e[type=marker,x=0,y=-61,z=0,dx=7,dy=3,dz=7] run scoreboard players add @s speed 1'], 5),
    'sorted': (['execute as @e[type=marker,sort=random,limit=5] run scoreboard players add @s speed 1', 'execute positioned 3 -60 3 as @e[type=marker,sort=furthest,limit=5] run scoreboard players add @s speed 1'], 5),
    'schedule': (['schedule function speed:yes 100000t', 'schedule clear speed:yes'], 20),
    'random': (['execute store result score #r speed run random value 1..100', 'execute store result score #r speed run time query gametime', 'execute store result score #r speed run gamerule spawn_mobs'], 20),
    'if_items': (['execute if items block 5 -60 5 container.* #minecraft:swords run scoreboard players add #i2 speed 1', 'execute if items entity @e[tag=speed_two,limit=1] weapon.mainhand * run scoreboard players add #i2 speed 1'], 20),
    'strings': (['data modify storage speed:a s set string storage speed:a rows[5].name 0 3', 'data modify storage speed:a s set value "x"', 'execute store success score #r speed run data modify storage speed:a s set from storage speed:a rows[7].name'], 20),
    'store_entity': (['execute store result entity @e[tag=speed_one,limit=1] data.v int 1 run scoreboard players get #c speed', 'execute store result storage speed:a out.v double 0.1 run scoreboard players get #c speed'], 20),
    'where': (['execute if biome 3 -60 3 plains run scoreboard players add #w speed 1', 'execute if loaded 3 -60 3 if dimension overworld run scoreboard players add #w speed 1', 'execute in the_nether run scoreboard players add #w speed 1',
               'execute positioned 3 -60 3 positioned over motion_blocking run scoreboard players add #w speed 1', 'execute align xz facing 0 0 0 run scoreboard players add #w speed 1'], 20),
    'if_blocks': (['execute if blocks 0 -61 0 15 -58 15 0 -61 0 all run scoreboard players add #w speed 1'], 1),
    'whole_mob': (['data modify storage speed:a e set from entity @e[tag=speed_two,limit=1]', 'data modify storage speed:a b set from block 5 -60 5 Items'], 10),
    'if_data': (['execute if data entity @e[tag=speed_two,limit=1] {NoAI:1b} run scoreboard players add #w speed 1', 'execute if data block 5 -60 5 Items[{id:"minecraft:stone"}] run scoreboard players add #w speed 1',
                 'execute if data storage speed:a rows[{v:90}] run scoreboard players add #w speed 1'], 10),
    'spread': (['spreadplayers 8 8 1 7 false @e[tag=speed_two]'], 10),
    'display': (['data merge entity @e[type=text_display,limit=1] {transformation:{left_rotation:[0f,0f,0f,1f],right_rotation:[0f,0f,0f,1f],translation:[0f,1f,0f],scale:[1f,1f,1f]},start_interpolation:0,interpolation_duration:5}'], 10),
    'bossbar': (['bossbar set speed:bar value 5', 'execute store result bossbar speed:bar value run scoreboard players get #c speed', 'execute store result score #r speed run bossbar get speed:bar max'], 20),
    'by_players': (['execute as @a run scoreboard players add @s speed 1', 'execute as @p at @s run scoreboard players add @s speed 1', 'execute if entity @a[tag=speed_two] run scoreboard players add #w speed 1'], 20),
    'returns': (['execute if function speed:yes run scoreboard players add #r speed 1', 'execute store result score #r speed run function speed:seven'], 50),
}

SETUP = ['scoreboard objectives add speed dummy', 'scoreboard players set #a speed 0', 'scoreboard players set #b speed 0', 'scoreboard players set #c speed 7',
         'scoreboard players set #d speed 0', 'scoreboard players set #m speed 0', 'data merge storage speed:a {list:[{id:"y",n:1}],out:{}}',
         'data merge storage speed:m {n:1,name:"#q",i:0}', 'scoreboard players set #i speed -1',
         'data modify storage speed:a rows set value [' + ','.join(f'{{name:"row {i}",v:{i}}}' for i in range(97)) + ']', 'setblock 5 -60 5 chest', 'setblock 12 -60 12 diamond_ore', 'setblock 13 -60 12 oak_leaves[persistent=true]', 'stopwatch create speed:w'] + \
        [f'summon marker {x} -60 {z} {{Tags:["speed_m"],data:{{n:1}}}}' for x in range(0, 16) for z in range(0, 16)] + \
        [f'summon pig {x} -60 {z} {{NoAI:1b,Tags:["speed_p"],Silent:1b}}' for x in range(1, 16, 2) for z in range(1, 16, 2)] + \
        ['summon marker 3 -60 3 {Tags:["speed_m","speed_one"]}', 'summon pig 6 -60 6 {NoAI:1b,Tags:["speed_p","speed_two"],Silent:1b}',
         'summon marker 7 -60 7 {UUID:[I;0,0,0,119],Tags:["speed_m"]}', 'summon text_display 8 -60 9 {Tags:["speed_m"],text:"x"}', 'team add speed', 'bossbar add speed:bar "bar"',
         'scoreboard objectives add speed_t dummy', 'execute as @e[tag=speed_m] store result score @s speed_t run random value 1..99']


def write(world):
    base = os.path.join(world, 'datapacks', 'speed')
    files = {'pack.mcmeta': json.dumps({'pack': {'description': 'speed', 'min_format': [100, 0], 'max_format': [200, 0]}})}
    fn = lambda name, lines: files.__setitem__(f'data/{NS}/function/{name}.mcfunction', '\n'.join(lines) + '\n')
    fn('setup', SETUP)
    fn('ray_step', ['scoreboard players add #ray speed 1', 'execute if score #ray speed matches ..40 if block ~ ~ ~ air positioned ^ ^ ^0.25 run function speed:ray_step'])
    CASES['ray'][0].insert(0, 'scoreboard players set #ray speed 0') if len(CASES['ray'][0]) == 1 else None
    fn('macro_step', ['$scoreboard players set $(name) speed $(n)', '$scoreboard players add #z speed $(n)'])
    fn('macro_row', ['$data modify storage speed:a picked set from storage speed:a rows[$(i)].name', '$execute store result score #v speed run data get storage speed:a rows[$(i)].v',
                     '$execute if data storage speed:a rows[$(i)]{v:5} run scoreboard players add #z speed 1'])
    fn('macro_at', ['$execute positioned $(i) -60 $(i) if block ~ ~-1 ~ minecraft:dirt run scoreboard players set #z speed $(n)',
                    '$data modify storage speed:a last set value {at:[$(i),-60,$(i)],name:"place $(i)",count:$(n)}', '$tag @e[type=marker,tag=speed_two,x=$(i),y=-60,z=$(i),distance=..1,limit=1] add speed_at'])
    fn('yes', ['return 1'])
    fn('seven', ['scoreboard players add #y speed 1', 'return run scoreboard players get #c speed'])
    for name, (lines, times) in CASES.items():
        fn(f'{name}/body', lines)
        fn(f'{name}/hundred', [f'function {NS}:{name}/body'] * 100)
        for more, suffix in ((1, ''), (8, '8')):
            fn(f'{name}/run{suffix}', ['stopwatch restart speed:w'] + [f'function {NS}:{name}/hundred'] * times * more + ['return run stopwatch query speed:w 1000'])
    files[f'data/{NS}/predicate/grounded.json'] = json.dumps({'type': 'minecraft:entity_properties', 'entity': 'this', 'predicate': {'flags': {'is_on_ground': False}}})
    files[f'data/{NS}/predicate/chance.json'] = json.dumps({'type': 'minecraft:random_chance', 'chance': 0.5})
    files[f'data/{NS}/item_modifier/named.json'] = json.dumps({'type': 'minecraft:sequence', 'functions': [
        {'type': 'minecraft:set_name', 'name': {'text': 'named'}}, {'type': 'minecraft:set_damage', 'damage': 0.5}]})
    for path, text in files.items():
        path = os.path.join(base, path)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        open(path, 'w').write(text)


def main():
    if sys.argv[1] == 'pack':
        for w in sys.argv[2:]:
            write(w)
        return
    from command_fuzz import Rcon
    ports = [int(sys.argv[1]), int(sys.argv[2])]
    opts = dict(zip(sys.argv[3::2], sys.argv[4::2]))
    rounds = int(opts.get('-r', 12))
    more = 8 if opts.get('-x') == '8' else 1
    cases = opts['-c'].split(',') if '-c' in opts else list(CASES)
    import re
    out = []
    for port in ports:
        r = Rcon(port)
        for c in ('gamerule max_command_sequence_length 100000000', 'gamerule max_command_forks 1000000', 'gamerule spawn_mobs false', 'forceload add 0 0 15 15', 'gamerule random_tick_speed 0',
                  'kill @e[tag=speed_m]', 'kill @e[tag=speed_p]', 'stopwatch remove speed:w'):
            r.cmd(c)
        said = r.cmd('function speed:setup')
        # (Vanilla finds entities of land that is only just kept a moment later.)
        while '259' not in r.cmd('execute if entity @e[tag=speed_m]'):
            time.sleep(0.2)
        best = {}
        for _ in range(rounds):
            for c in cases:
                said = r.cmd(f'execute store result score #time speed run function speed:{c}/run{more if more > 1 else ""}')
                got = re.search(r'has (-?\d+)', r.cmd('scoreboard players get #time speed'))
                if not got:
                    sys.exit(f'{port} {c}: {said}')
                best[c] = min(best.get(c, 1 << 30), int(got[1]))
        out.append(best)
    print(f'{"case":12} {"commands":>9} {"vanilla ms":>11} {"flint ms":>9}  flint/vanilla')
    for c in cases:
        a, b = (o[c] / more for o in out)
        n = (len(CASES[c][0]) + 1) * CASES[c][1] * 100
        print(f'{c:12} {n:9} {a:11.1f} {b:9.1f}  {b / max(a, 1 / more):.2f}')


main()
