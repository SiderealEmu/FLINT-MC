#!/usr/bin/env python3
"""Data on items and chests, vanilla against Flint. Run the same command on each server and
compare the two files (`diff`). Both servers as tools/sweep_bot.py wants them (offline, flat,
bot opped, VANILLA_REPORTS set).

  data_bot.py items HOST PORT out.json   place items that carry data, pick the block (with and
                                         without its data), break it
  data_bot.py loot HOST PORT out.json    fill a barrel from every chest loot table with five
                                         seeds (VANILLA_DATA: the data/minecraft folder)
  data_bot.py diff vanilla.json flint.json
"""
import glob, json, os, sys, tempfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
if sys.argv[1:2] != ['diff']:
    import javabot
    from sweep_bot import *

ITEMS2=['player_head[profile={name:"Flint"},note_block_sound="entity.pig.ambient",custom_name="Bob"]','player_head[lore=["a"]]',
 'chest[custom_name="Loot",container=[{slot:3,item:{id:"diamond",count:2}}],lock={items:"stick"}]','chest[block_entity_data={id:"chest",Items:[{Slot:0b,id:"stone",count:1}]}]',
 'barrel[container_loot={loot_table:"chests/igloo_chest",seed:5}]','furnace[custom_name="Oven",container=[{slot:0,item:{id:"raw_iron",count:2}}]]','hopper[custom_name="H",lore=["x"]]',
 'white_banner[banner_patterns=[{pattern:"cross",color:"red"}],custom_name="Flag",item_name="Std",rarity="rare",lore=["z"]]','beacon[custom_name="B"]','enchanting_table[custom_name="E"]',
 'campfire[container=[{slot:1,item:{id:"beef",count:1}}]]','chiseled_bookshelf[container=[{slot:1,item:{id:"book",count:1}}]]','oak_shelf[container=[{slot:2,item:{id:"apple",count:3}}]]',
 'decorated_pot[pot_decorations={front:"angler_pottery_sherd",back:"brick",left:"brick",right:"brick"},container=[{slot:0,item:{id:"apple",count:3}}]]',
 'bee_nest[bees=[],block_state={honey_level:"3"}]','oak_sign[sign_text_front={messages:["a","b","",""]},waxed={}]','jukebox[custom_name="J"]','copper_golem_statue[custom_name="Gus"]','skeleton_skull[custom_name="S"]',
 'shulker_box[custom_name="SB",container=[{slot:3,item:{id:"diamond",count:2}}],lore=["q"]]','light[block_state={level:"4"}]','stone[custom_name="x"]','spawner[block_entity_data={id:"mob_spawner",SpawnRange:7s}]','dispenser[custom_name="D"]','brewing_stand[custom_name="br"]','ender_chest[custom_name="EC"]','crafter[custom_name="C"]','lectern[custom_name="L"]','creeper_head[custom_name="CH"]']

def tables():
    r = os.environ['VANILLA_DATA'] + '/loot_table/'
    found = [f[len(r):-5] for d in ('chests', 'dispensers', 'pots') for f in glob.glob(f'{r}{d}/**/*.json', recursive=True)]
    return sorted(found) + ['gameplay/fishing', 'gameplay/piglin_bartering', 'archaeology/trail_ruins_rare', 'gameplay/hero_of_the_village/cleric_gift', 'blocks/diamond_ore', 'entities/zombie', 'entities/witch', 'shearing/bogged']

def items(host,port,out):
    javabot.setup(host,int(port),tempfile.mkdtemp(),ITEM)
    b=Sweeper(0); b.start(); b.case('place','stone')
    res={}
    for it in ITEMS2:
        x,z=b.x,b.z
        b.cmds('gamemode survival',f'tp @s {x+0.5} {Y} {z+2.5} 180 60','clear @s',f'fill {b.at(-3,0,-3)} {b.at(3,4,3)} air strict',f'fill {b.at(-3,-1,-3)} {b.at(3,-1,3)} stone strict',f'kill @e[type=item]',f'item replace entity @s weapon.mainhand with {it}')
        if b.window: b.close()
        b.pump(0.1); b.click((x,Y-1,z),1,(0.5,1.0,0.5)); b.pump(0.35)
        if b.window: b.close()
        st1=b.world.get((0,0,0)); b.lines.clear()
        b.cmds(f'data get block {b.at(0,0,0)}'); placed=list(map(tidy,b.lines)); b.lines.clear()
        # pick it with and without data in creative
        picks=[]
        for d in (0,1):
            b.cmds('clear @s','gamemode creative'); b.lines.clear()
            b.send(36,pos_long(x,Y,z)+bytes([d])); b.pump(0.2)
            b.lines.clear(); b.cmds('data get entity @s SelectedItem'); picks.append([tidy(l) for l in b.lines]); b.lines.clear()
        b.cmds('gamemode survival','clear @s','item replace entity @s weapon.mainhand with netherite_pickaxe')
        b.cmds(f'setblock {b.at(0,0,0)} air destroy'); b.pump(0.2); b.lines.clear()
        b.cmds(f'execute as @e[type=item,x={x},y={Y},z={z},distance=..12] run data get entity @s Item'); drop=sorted(tidy(l) for l in b.lines); b.lines.clear()
        res[it]={'state':name(st1) if st1 else None,'placed':placed,'pick':picks[0],'pickdata':picks[1],'drop':drop}
    json.dump(res,open(out,'w'),indent=1)

def loot(host,port,out):
    javabot.setup(host,int(port),tempfile.mkdtemp(),ITEM)
    b=Sweeper(0); b.start(); b.case('place','stone')
    b.cmds('gamemode creative'); res={}
    for t in tables():
        for seed in (1,2,-77,123456789012345,8):
            p=b.at(0,0,0); b.cmds(f'setblock {p} air strict',f'setblock {p} barrel{{LootTable:"{t}",LootTableSeed:{seed}L}} strict',f'execute if items block {p} container.* stick'); b.lines.clear()
            b.cmds(f'data get block {p} Items'); res[f'{t} {seed}']=[tidy(l) for l in b.lines]; b.lines.clear()
    json.dump(res,open(out,'w'),indent=1)

def diff(a, b):
    v, f = (json.load(open(x)) for x in (a, b))
    bad = [k for k in v if v[k] != f.get(k)]
    for k in bad:
        print(k, '\n  vanilla', v[k], '\n  flint  ', f.get(k))
    print(f'{len(v) - len(bad)} of {len(v)} the same')

{'items': items, 'loot': loot, 'diff': diff}[sys.argv[1]](*sys.argv[2:])
