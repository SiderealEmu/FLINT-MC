#!/usr/bin/env python3
"""A world made by an older version of the game, opened by today's vanilla and by Flint: is it the same?

  old_worlds.py WORK_DIR SERVERS_DIR VANILLA_DIR FLINT_BINARY REPORTS VERSION

SERVERS_DIR/VERSION/server.jar is that version's own server; the rest is as for world_swap.py. The old server makes
a normal world with some of its structures, two of every mob and thing, blocks that keep data, old items in chests,
rules, scores, teams and the like, and gets files of a player as that version wrote them. Then vanilla and Flint each
open a copy, tell what `/data` and the other commands say, and save. Told is where they differ.
KEEP=1 uses the old world again, KEEP=2 vanilla's answers too. JAVA and OLD_JAVA name the java to use.
"""
import atexit
import gzip
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import threading
import time
import uuid

import world_swap as ws
from java_diff import Bot
from vanilla_run import Rcon

OLD_JAVA = os.environ.get('OLD_JAVA', 'java')
BASE = int(os.environ.get('BASE', 28430))
ws.PORTS.update({'vanilla': (BASE, BASE + 1), 'flint': (BASE + 2, BASE + 3)})
HIGH = 250  # a floor above every mountain


# ---------------------------------------------------------------- old files

class N(tuple):
    """A number of a kind: N('b', 1)."""


def write(v):
    """(type, bytes) of a value: dicts, lists, texts, ints, bytes, tuples of ints and N."""
    if isinstance(v, N): return {'b': 1, 'h': 2, 'q': 4, 'f': 5, 'd': 6}[v[0]], struct.pack('>' + v[0], v[1])
    if isinstance(v, int): return 3, struct.pack('>i', v)
    if isinstance(v, str): return 8, struct.pack('>H', len(v.encode())) + v.encode()
    if isinstance(v, bytes): return 7, struct.pack('>i', len(v)) + v
    if isinstance(v, tuple): return 11, struct.pack(f'>{len(v) + 1}i', len(v), *v)
    if isinstance(v, list):
        all_ = [write(e) for e in v]
        return 9, struct.pack('>bi', all_[0][0] if all_ else 0, len(all_)) + b''.join(b for _, b in all_)
    out = b''
    for k, e in v.items():
        t, b = write(e)
        out += bytes([t]) + write(k)[1] + b
    return 10, out + b'\0'


def save(path, v):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with gzip.open(path, 'wb') as f: f.write(b'\x0a\0\0' + write(v)[1])


def b(v): return N(('b', v))
def d(v): return N(('d', v))
def f(v): return N(('f', v))


def stack(slot, name, count=1, tag=None, components=None, new=False):
    out = {'Slot': b(slot), 'id': f'minecraft:{name}', **({'count': count} if new else {'Count': b(count)})}
    if new and components: out['components'] = components
    if not new and tag: out['tag'] = tag
    return out


def player(version):
    """A player's file as that version wrote it."""
    new, attr = version >= 3818, 'generic.' if version < 4055 else ''
    text = (lambda t: t) if version >= 4290 else json.dumps
    out = {
        'DataVersion': version, 'Pos': [d(8.5), d(HIGH + 0.0), d(8.5)], 'Motion': [d(0.0)] * 3, 'Rotation': [f(90.0), f(10.0)], 'OnGround': b(1), 'Air': N(('h', 300)), 'Fire': N(('h', -20)),
        'FallDistance' if version < 4303 else 'fall_distance': f(0.0) if version < 4303 else d(0.0), 'Health': f(13.0), 'foodLevel': 15, 'foodSaturationLevel': f(2.5), 'foodExhaustionLevel': f(1.0), 'foodTickTimer': 3, 'XpLevel': 12, 'XpP': f(0.5), 'XpTotal': 300, 'XpSeed': 77, 'Score': 9,
        'Dimension': 'minecraft:overworld', 'playerGameType': 0, 'previousPlayerGameType': 1, 'SelectedItemSlot': 3, 'AbsorptionAmount': f(0.0), 'seenCredits': b(1), 'HurtTime': N(('h', 0)), 'DeathTime': N(('h', 0)), 'PortalCooldown': 0, 'Invulnerable': b(0),
        'abilities': {'walkSpeed': f(0.1), 'flySpeed': f(0.05), 'mayfly': b(0), 'flying': b(0), 'invulnerable': b(0), 'mayBuild': b(1), 'instabuild': b(0)}, 'enteredNetherPosition' if version < 4314 else 'entered_nether_pos': {'x': d(1.0), 'y': d(64.0), 'z': d(2.0)} if version < 4314 else [d(1.0), d(64.0), d(2.0)],
        'recipeBook': {'recipes': ['minecraft:stick', 'minecraft:chest', 'minecraft:quartz_slab_from_stonecutting'], 'toBeDisplayed': ['minecraft:chest'], 'isGuiOpen': b(1), 'isFilteringCraftable': b(0), 'isFurnaceGuiOpen': b(0), 'isFurnaceFilteringCraftable': b(1)}, 'warden_spawn_tracker': {'warning_level': 1, 'ticks_since_last_warning': 50, 'cooldown_ticks': 0},
        'Inventory': [
            stack(0, 'iron_sword', 1, {'Damage': 7, 'Enchantments': [{'id': 'minecraft:sweeping', 'lvl': N(('h', 2))}, {'id': 'minecraft:sharpness', 'lvl': N(('h', 3))}], 'display': {'Name': '{"text":"Blade","color":"red"}', 'Lore': ['"one"', '{"text":"two"}']}, 'RepairCost': 3, 'HideFlags': 1},
                  {'minecraft:damage': 7, 'minecraft:custom_name': text('Blade'), 'minecraft:enchantments': {'levels': {'minecraft:sharpness': 3}} if version < 4307 else {'minecraft:sharpness': 3}}, new),
            stack(1, 'potion', 1, {'Potion': 'minecraft:poison', 'CustomPotionEffects': [{'Id': b(1), 'Amplifier': b(2), 'Duration': 900}] if version < 3568 else []}, {'minecraft:potion_contents': {'potion': 'minecraft:poison'}}, new),
            stack(2, 'grass' if version < 3692 else 'short_grass', 5, new=new), stack(3, 'scute' if version < 3800 else 'turtle_scute', 2, new=new), stack(4, 'chain' if version < 4541 else 'iron_chain', 9, new=new),
            stack(5, 'white_shulker_box', 1, {'BlockEntityTag': {'id': 'minecraft:shulker_box', 'Items': [stack(3, 'apple', 5), stack(4, 'shield', 1, {'BlockEntityTag': {'Base': 3, 'Patterns': [{'Pattern': 'cre', 'Color': 5}]}})]}}, {'minecraft:container': [{'slot': 3, 'item': {'id': 'minecraft:apple', 'count': 5}}]}, new),
            stack(6, 'written_book', 1, {'title': 't', 'author': 'a', 'pages': ['{"text":"p"}', '"q"'], 'resolved': b(1)}, {'minecraft:written_book_content': {'title': {'raw': 't'}, 'author': 'a', 'pages': [{'raw': text('p')}], 'resolved': b(1)}}, new),
            stack(7, 'filled_map', 1, {'map': 0}, {'minecraft:map_id': 0}, new), stack(8, 'compass', 1, {'LodestonePos': {'X': 1, 'Y': 2, 'Z': 3}, 'LodestoneDimension': 'minecraft:overworld', 'LodestoneTracked': b(0)}, {'minecraft:lodestone_tracker': {'target': {'pos': (1, 2, 3), 'dimension': 'minecraft:overworld'}, 'tracked': b(0)}}, new),
            stack(9, 'crossbow', 1, {'Charged': b(1), 'ChargedProjectiles': [{'id': 'minecraft:arrow', 'Count': b(1)}]}, {'minecraft:charged_projectiles': [{'id': 'minecraft:arrow', 'count': 1}]}, new),
            stack(10, 'leather_boots', 1, {'display': {'color': 255}, 'AttributeModifiers': [{'AttributeName': 'generic.armor', 'Name': 'x', 'Amount': d(3.0), 'Operation': 0, 'UUID': (1, 2, 3, 4), 'Slot': 'feet'}]}, {'minecraft:dyed_color': {'rgb': 255} if version < 4307 else 255}, new),
            stack(11, 'firework_rocket', 3, {'Fireworks': {'Flight': b(2), 'Explosions': [{'Type': b(1), 'Colors': (255, 77), 'Trail': b(1)}]}}, {'minecraft:fireworks': {'flight_duration': b(2), 'explosions': [{'shape': 'star', 'colors': (255, 77)}]}}, new),
            stack(12, 'player_head', 1, {'SkullOwner': 'Steve'}, {'minecraft:profile': {'name': 'Steve'}}, new), stack(13, 'enchanted_book', 1, {'StoredEnchantments': [{'id': 'minecraft:mending', 'lvl': N(('h', 1))}]}, None, new),
            *([stack(100, 'iron_boots', new=new), stack(102, 'elytra', 1, {'Damage': 50}, {'minecraft:damage': 50}, new), stack(-106, 'shield', new=new)] if version < 4312 else []),
        ],
        'EnderItems': [stack(5, 'diamond', 7, new=new), stack(6, 'axolotl_bucket', 1, {'Variant': 3, 'Health': f(5.0)}, None, new)],
        'Attributes' if version < 3945 else 'attributes': [{'Name' if version < 3945 else 'id': f'minecraft:{attr}max_health', 'Base' if version < 3945 else 'base': d(26.0)}, {'Name' if version < 3945 else 'id': f'minecraft:{attr}luck', 'Base' if version < 3945 else 'base': d(1.0)},
                                                                 {'Name': 'minecraft:generic.movement_speed', 'Base': d(0.1), 'Modifiers': [{'Name': 'effect.minecraft.speed 3', 'Amount': d(0.8), 'Operation': 2, 'UUID': (-1855018922, 929778840, -1822740609, 1745323573)}]} if version < 3945 else
                                                                 {'id': f'minecraft:{attr}movement_speed', 'base': d(0.1), 'modifiers': [{'id': 'minecraft:effect.speed', 'amount': d(0.8), 'operation': 'add_multiplied_total'}]}],
    }
    if version >= 4312: out['equipment'] = {'feet': stack(0, 'iron_boots', new=True), 'offhand': stack(0, 'shield', new=True)}
    if version < 3568: out['ActiveEffects'] = [{'Id': b(1) if version < 3097 else 1, 'Amplifier': b(3), 'Duration': 9999, 'Ambient': b(0), 'ShowParticles': b(1), 'ShowIcon': b(1)}, {'Id': b(16) if version < 3097 else 16, 'Amplifier': b(0), 'Duration': 9000, 'Ambient': b(1), 'ShowParticles': b(0), 'ShowIcon': b(1)}]
    else: out['active_effects'] = [{'id': 'minecraft:speed', 'amplifier': b(3), 'duration': 9999, 'show_icon': b(1)}]
    if version < 4325: out.update({'SpawnX': 3, 'SpawnY': 70, 'SpawnZ': -4, 'SpawnAngle': f(45.0), 'SpawnDimension': 'minecraft:overworld', 'SpawnForced': b(1)})
    elif version < 4548: out['respawn'] = {'pos': (3, 70, -4), 'angle': f(45.0), 'dimension': 'minecraft:overworld', 'forced': b(1)}
    return out


def files_of_a_player(world, version, name):
    save(f'{world}/playerdata/{name}.dat', player(version))
    save(f'{world}/data/map_0.dat', {'DataVersion': version, 'data': {'scale': b(1), 'dimension': 'minecraft:overworld', 'trackingPosition': b(1), 'unlimitedTracking': b(0), 'locked': b(0), 'xCenter': 0, 'zCenter': 0, 'colors': bytes(i % 200 for i in range(16384)), 'banners': [], 'frames': []}})
    save(f'{world}/data/idcounts.dat', {'DataVersion': version, 'data': {'map': 0}})
    json_file = lambda p, v: (os.makedirs(os.path.dirname(p), exist_ok=True), json.dump({**v, 'DataVersion': version}, open(p, 'w')))
    grass, chain = 'grass' if version < 3692 else 'short_grass', 'chain' if version < 4541 else 'iron_chain'
    json_file(f'{world}/stats/{name}.json', {'stats': {'minecraft:mined': {f'minecraft:{grass}': 5, f'minecraft:{chain}': 2, 'minecraft:stone': 9}, 'minecraft:used': {f'minecraft:{grass}': 1, 'minecraft:stick': 2}, 'minecraft:custom': {'minecraft:jump': 44, 'minecraft:play_time': 5000}, 'minecraft:killed': {'minecraft:pig': 3}}})
    cats = [f'textures/entity/cat/{c}.png' for c in ('tabby', 'british_shorthair')] if version < 3086 else ['minecraft:tabby']
    json_file(f'{world}/advancements/{name}.json', {'minecraft:story/root': {'criteria': {'crafting_table': '2022-01-02 03:04:05 +0000'}, 'done': True}, 'minecraft:husbandry/complete_catalogue': {'criteria': {c: '2022-01-02 03:04:05 +0000' for c in cats}, 'done': False},
                                                    'minecraft:recipes/misc/stick': {'criteria': {'has_planks': '2022-01-02 03:04:05 +0000'}, 'done': True}})


# ---------------------------------------------------------------- the old world

# Things in the words of all versions at once: each reads its own and passes over the rest.
SWORD = 'id:"minecraft:iron_sword",Count:1b,tag:{Damage:7,Enchantments:[{id:"minecraft:sharpness",lvl:3s}],display:{Name:\'{"text":"Blade"}\'}},count:1,components:{"minecraft:damage":7}'
BOX = 'id:"minecraft:shulker_box",Count:1b,tag:{BlockEntityTag:{Items:[{Slot:3b,id:"minecraft:apple",Count:5b}]}},count:1,components:{"minecraft:container":[{slot:3,item:{id:"minecraft:apple",count:5}}]}'
ONE = 'Count:1b,count:1'
ITEMS = f'Items:[{{Slot:0b,{SWORD}}},{{Slot:1b,{BOX}}},{{Slot:2b,id:"minecraft:grass",{ONE}}},{{Slot:3b,id:"minecraft:chain",{ONE}}},{{Slot:4b,id:"minecraft:potion",{ONE},tag:{{Potion:"minecraft:swiftness"}},components:{{"minecraft:potion_contents":{{potion:"minecraft:swiftness"}}}}}}]'
NAME = 'CustomName:\'{"text":"Bob","bold":true}\''
RICH = ('Tags:["one"],Glowing:1b,Silent:1b,TicksFrozen:50,Air:250s,PortalCooldown:50,FallDistance:1.5f,fall_distance:1.5d,CustomNameVisible:1b,' + NAME +
        ',NoAI:1b,PersistenceRequired:1b,CanPickUpLoot:1b,Health:3f,AbsorptionAmount:2f,LeftHanded:1b,ActiveEffects:[{Id:1b,Duration:5000,Amplifier:2b},{Id:33b,Duration:900,FactorCalculationData:{padding_duration:5}}],active_effects:[{id:"minecraft:speed",duration:5000,amplifier:2b}],'
        'Attributes:[{Name:"minecraft:generic.max_health",Base:33d,Modifiers:[{Name:"m",Amount:2.5d,Operation:0,UUID:[I;1,2,3,4]}]}],attributes:[{id:"minecraft:generic.max_health",base:33d},{id:"minecraft:max_health",base:33d}],'
        f'HandItems:[{{{SWORD}}},{{id:"minecraft:shield",{ONE}}}],ArmorItems:[{{id:"minecraft:iron_boots",{ONE}}},{{}},{{}},{{id:"minecraft:leather_helmet",{ONE},tag:{{display:{{color:255}}}}}}],HandDropChances:[2f,0.085f],ArmorDropChances:[0.085f,0.085f,0.085f,0.5f],'
        f'equipment:{{mainhand:{{{SWORD}}},offhand:{{id:"minecraft:shield",{ONE}}},feet:{{id:"minecraft:iron_boots",{ONE}}}}},drop_chances:{{mainhand:2f,head:0.5f}},DeathLootTable:"minecraft:entities/pig",DeathLootTableSeed:55L,Age:-6000,Owner:[I;1,2,3,4],Tame:1b,Sitting:1b')
SPECIAL = {
    'item': f'Item:{{{SWORD}}},Age:50s,PickupDelay:100s', 'falling_block': 'BlockState:{Name:"minecraft:chest"},Time:-900,NoGravity:1b,TileEntityData:{' + ITEMS + '}', 'tnt': 'Fuse:900s,fuse:900s', 'item_frame': 'Facing:1b,Fixed:1b,Item:{' + SWORD + '},ItemRotation:3b', 'glow_item_frame': 'Facing:1b,Fixed:1b',
    'painting': 'Facing:0b,facing:0b,Motive:"minecraft:kebab",variant:"minecraft:kebab"', 'area_effect_cloud': 'Duration:9000,Radius:2f,Potion:"minecraft:poison",potion_contents:{potion:"minecraft:poison"},Effects:[{Id:1b,Duration:55}],Particle:"minecraft:flame"', 'experience_orb': 'Value:7s,Count:3',
    'arrow': 'pickup:1b,Potion:"minecraft:poison",CustomPotionEffects:[{Id:1b,Duration:55}],NoGravity:1b', 'spectral_arrow': 'NoGravity:1b,Duration:55', 'trident': f'Trident:{{id:"minecraft:trident",{ONE},tag:{{Damage:5}}}},item:{{id:"minecraft:trident",{ONE}}},NoGravity:1b,DealtDamage:1b', 'potion': f'NoGravity:1b,Item:{{id:"minecraft:lingering_potion",{ONE},tag:{{Potion:"minecraft:luck"}}}}',
    'text_display': 'text:\'{"text":"hello","color":"red"}\',line_width:77', 'item_display': f'item:{{{SWORD}}}', 'block_display': 'block_state:{Name:"minecraft:chain",Properties:{axis:"x"}}', 'chest_minecart': ITEMS, 'hopper_minecart': ITEMS + ',Enabled:0b', 'tnt_minecart': 'TNTFuse:-1,fuse:-1', 'minecart': 'CustomDisplayTile:1b,DisplayState:{Name:"minecraft:grass"},DisplayOffset:7',
    'spawner_minecart': 'Delay:999s,SpawnData:{entity:{id:"minecraft:pig",Saddle:1b}},SpawnPotentials:[]', 'command_block_minecart': 'Command:"say hi",LastOutput:\'{"text":"o"}\'', 'boat': 'Type:"birch"', 'chest_boat': 'Type:"jungle",' + ITEMS,
    'villager': f'VillagerData:{{type:"minecraft:desert",profession:"minecraft:farmer",level:3}},Xp:70,Inventory:[{{id:"minecraft:bread",Count:3b,count:3}}],Gossips:[{{Type:"trading",Target:[I;1,2,3,4],Value:7}}],Offers:{{Recipes:[{{buy:{{id:"minecraft:emerald",{ONE}}},buyB:{{id:"minecraft:air",Count:0b}},sell:{{id:"minecraft:grass",{ONE}}},uses:1,maxUses:12,xp:2,priceMultiplier:0.05f}}]}}',
    'horse': f'Variant:513,Temper:7,SaddleItem:{{id:"minecraft:saddle",{ONE}}},ArmorItem:{{id:"minecraft:golden_horse_armor",{ONE}}},body_armor_item:{{id:"minecraft:golden_horse_armor",{ONE}}}', 'donkey': f'ChestedHorse:1b,Items:[{{Slot:2b,id:"minecraft:stone",{ONE}}}],SaddleItem:{{id:"minecraft:saddle",{ONE}}}', 'llama': f'Strength:4,Variant:2,ChestedHorse:1b,Items:[{{Slot:3b,id:"minecraft:stone",{ONE}}}],DecorItem:{{id:"minecraft:red_carpet",{ONE}}}',
    'pig': 'Saddle:1b', 'strider': 'Saddle:1b', 'cat': 'CatType:4,variant:"minecraft:siamese",CollarColor:5b', 'frog': 'variant:"minecraft:cold"', 'goat': 'IsScreamingGoat:1b', 'axolotl': 'Variant:3', 'bee': 'HasNectar:1b,FlowerPos:{X:1,Y:2,Z:3},HivePos:{X:1,Y:2,Z:3},flower_pos:[I;1,2,3]', 'fox': 'Type:"snow"', 'enderman': 'carriedBlockState:{Name:"minecraft:grass"}', 'wolf': 'CollarColor:5b,Health:8f',
    'turtle': 'HomePosX:1,HomePosY:2,HomePosZ:3,HasEgg:1b', 'phantom': 'Size:3,AX:1,AY:2,AZ:3', 'vex': 'LifeTicks:900,BoundX:1,BoundY:2,BoundZ:3', 'mooshroom': 'Type:"brown",EffectId:19b,EffectDuration:60,stew_effects:[{id:"minecraft:speed",duration:60}]', 'salmon': 'type:"small"', 'end_crystal': 'BeamTarget:{X:1,Y:2,Z:3}', 'wandering_trader': 'WanderTarget:{X:1,Y:2,Z:3},DespawnDelay:900',
    'cow': 'Leash:{X:4,Y:251,Z:4},Passengers:[{id:"minecraft:zombie",Tags:["rider"],NoAI:1b,PersistenceRequired:1b,Passengers:[{id:"minecraft:chicken",NoAI:1b}]}]', 'pillager': f'PatrolTarget:{{X:1,Y:2,Z:3}},Inventory:[{{id:"minecraft:arrow",{ONE}}}]', 'zombie_villager': 'ConversionTime:900,VillagerData:{type:"minecraft:snow",profession:"minecraft:cleric",level:2}', 'copper_golem': 'weather_state:2', 'allay': f'Inventory:[{{id:"minecraft:stone",{ONE}}}]',
}
SIGN = 'Text1:\'{"text":"a","color":"red"}\',Text2:\'"b"\',Text3:\'{"text":"c","clickEvent":{"action":"run_command","value":"/say x"},"hoverEvent":{"action":"show_text","contents":"h"}}\',Color:"blue",GlowingText:1b,front_text:{messages:[\'{"text":"a"}\',\'"b"\',\'"c"\',\'""\'],color:"blue"}'
BLOCKS = [
    ('chest', ITEMS + ',' + NAME + ',Lock:"key"'), ('chest', 'LootTable:"minecraft:chests/simple_dungeon",LootTableSeed:99L'), ('barrel[facing=up]', ITEMS), ('red_shulker_box[facing=up]', ITEMS), ('dispenser', ITEMS), ('hopper[enabled=false]', ITEMS), ('oak_sign', SIGN), ('oak_wall_sign[facing=south]', SIGN), ('oak_hanging_sign', SIGN),
    ('furnace', f'Items:[{{Slot:0b,id:"minecraft:beef",Count:9b,count:9}}],BurnTime:900s,CookTime:30s,CookTimeTotal:200s,lit_time_remaining:900,RecipesUsed:{{"minecraft:cooked_beef":4,"minecraft:stick":1}}'), ('brewing_stand', f'Items:[{{Slot:0b,id:"minecraft:potion",{ONE},tag:{{Potion:"minecraft:water"}}}}],Fuel:7b'), ('ender_chest', ''),
    ('campfire[lit=false]', f'Items:[{{Slot:0b,id:"minecraft:beef",{ONE}}}],CookingTimes:[I;5,0,0,0],CookingTotalTimes:[I;600,0,0,0]'), ('lectern[has_book=true]', f'Book:{{id:"minecraft:written_book",{ONE},tag:{{title:"t",author:"a",pages:[\'"p"\',\'"q"\']}}}},Page:1'), ('jukebox[has_record=true]', f'RecordItem:{{id:"minecraft:music_disc_cat",{ONE}}},IsPlaying:1b,TickCount:50L,RecordStartTick:7L'),
    ('decorated_pot', 'shards:["minecraft:brick","minecraft:pottery_shard_archer"],sherds:["minecraft:brick","minecraft:archer_pottery_sherd"]'), ('suspicious_sand', 'loot_table:"minecraft:archaeology/desert_well",LootTable:"minecraft:archaeology/desert_well"'), ('beehive[honey_level=3]', 'Bees:[{EntityData:{id:"minecraft:bee",HasNectar:1b},TicksInHive:5,MinOccupationTicks:600}],FlowerPos:{X:1,Y:2,Z:3}'),
    ('white_banner', 'Patterns:[{Pattern:"cre",Color:14},{Pattern:"ts",Color:11}],CustomName:\'{"color":"gold","translate":"block.minecraft.ominous_banner"}\',patterns:[{pattern:"minecraft:creeper",color:"red"}]'), ('player_head', 'SkullOwner:{Name:"Steve"},profile:{name:"Steve"}'), ('spawner', 'Delay:77,SpawnData:{entity:{id:"minecraft:pig",Saddle:1b}},SpawnPotentials:[{weight:3,data:{entity:{id:"minecraft:cow"}}}]'),
    ('beacon', 'Primary:1,Secondary:10,primary_effect:"minecraft:speed"'), ('conduit', ''), ('enchanting_table', NAME), ('bell', ''), ('comparator', 'OutputSignal:7'), ('command_block', 'Command:"say hi",LastOutput:\'{"text":"o"}\',SuccessCount:3'), ('structure_block', 'name:"a:b",mode:"SAVE",sizeX:4'), ('jigsaw', 'final_state:"minecraft:chain[axis=x]",name:"a:b"'), ('sculk_sensor', ''), ('sculk_catalyst', ''), ('sculk_shrieker', ''),
    ('red_bed', ''), ('grass', ''), ('short_grass', ''), ('chain', ''), ('water', ''), ('sand', ''), ('chiseled_bookshelf', f'Items:[{{Slot:1b,id:"minecraft:book",{ONE}}}]'), ('trial_spawner', ''), ('vault', ''), ('crafter', ITEMS), ('creaking_heart[creaking=active]', ''), ('creaking_heart', ''), ('test_block', 'message:"m"'),
]
LEVEL = [
    'scoreboard objectives add plain dummy', 'scoreboard objectives add kills minecraft.killed:minecraft.pig {"text":"Pigs","color":"red"}', 'scoreboard objectives setdisplay sidebar plain', 'scoreboard objectives setdisplay list kills', 'scoreboard objectives setdisplay sidebar.team.red kills', 'scoreboard objectives setdisplay belowName plain',
    'scoreboard players set Ann plain 5', 'scoreboard players set P0 plain 9', 'team add red "Reds"', 'team modify red color red', 'team modify red prefix "[R]"', 'team modify red friendlyFire false', 'team join red Ann', 'team add blue', 'team join blue P0', 'bossbar add a:b "Boss"', 'bossbar set a:b value 33', 'bossbar set a:b color red',
    'data merge storage a:b {x:1b,y:[1.5f,2f]}', 'data merge storage c:d {list:[L;1l,2l]}', 'worldborder set 5000', 'worldborder center 16 24', 'worldborder damage amount 0.7', 'worldborder warning distance 12', 'worldborder warning time 33', 'time set 7000', 'weather thunder 5000', 'difficulty hard', 'setworldspawn 12 100 13 90',
    'forceload add 5000 5000', 'execute in the_nether run forceload add 500 500', *(f'gamerule {g}' for g in ('keepInventory true', 'randomTickSpeed 7', 'doFireTick false', 'doDaylightCycle false', 'doMobSpawning false', 'spawnRadius 3', 'maxEntityCramming 11', 'disableRaids true', 'playersSleepingPercentage 50', 'snowAccumulationHeight 4', 'doInsomnia false', 'announceAdvancements false')),
]


def reports(java, home):
    """What blocks, items and mobs that version has."""
    out = f'{home}/generated/reports'
    if not os.path.exists(f'{out}/blocks.json'):
        subprocess.run([java, '-Xmx1G', '-DbundlerMainClass=net.minecraft.data.Main', '-jar', 'server.jar', '--reports'], cwd=home, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    return json.load(open(f'{out}/registries.json'))


def make(first, home, name):
    has = reports(OLD_JAVA, home)
    mobs = [n.removeprefix('minecraft:') for n in sorted(has['minecraft:entity_type']['entries'])]
    mobs = [n for n in mobs if n not in ('player', 'fishing_bobber', 'lightning_bolt', 'ender_dragon', 'warden', 'leash_knot', 'eye_of_ender', 'evoker_fangs')]
    # (Too long for a console: each is a function of its own.)
    long = [f'setblock {i % 40 * 3 + 2} {HIGH} {-8 - i // 40 * 4} {n}{{{data}}}' for i, (n, data) in enumerate(BLOCKS)]
    for i, n in enumerate(m for m in mobs for _ in range(2)):
        extra = ',' + SPECIAL[n] if n in SPECIAL else ''
        long.append('summon minecraft:{} {} {} {} {}'.format(n, ws.spot(i)[0], HIGH, ws.spot(i)[1], '{' + (RICH if i % 2 else 'NoAI:1b,PersistenceRequired:1b,Tags:["plain"]') + extra + '}'))
    pack = f'{first}/world/datapacks/old'
    for d_ in ('function', 'functions'):
        os.makedirs(f'{pack}/data/old/{d_}')
        for i, c in enumerate(long): open(f'{pack}/data/old/{d_}/c{i}.mcfunction', 'w').write(c)
    json.dump({'pack': {'description': 'x', **({'min_format': 90, 'max_format': 999} if tuple(map(int, os.path.basename(home).split('.')[1:])) >= (21, 9) else {'pack_format': 10})}}, open(f'{pack}/pack.mcmeta', 'w'))
    port, rcon = ws.PORTS['vanilla']
    open(f'{first}/eula.txt', 'w').write('eula=true')
    open(f'{first}/server.properties', 'w').write(f'server-port={port}\nserver-ip=127.0.0.1\nenable-rcon=true\nrcon.port={rcon}\nrcon.password=parity\nonline-mode=false\nlevel-seed=12345\nspawn-protection=0\nenable-command-block=true\nview-distance=5\nmax-tick-time=-1\nsync-chunk-writes=false\npause-when-empty-seconds=0\n')
    run = subprocess.Popen([OLD_JAVA, '-Xmx1500M', '-jar', os.path.abspath(f'{home}/server.jar'), '--nogui'], cwd=first, stdout=open(f'{first}/server.log', 'w'), stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    atexit.register(run.kill)
    for _ in range(480):
        time.sleep(0.25)
        try: cmd = Rcon(rcon, 'parity').cmd
        except OSError:
            if run.poll() is not None: sys.exit(f'the old server does not start: see {first}/server.log')
        else: break
    refused = []

    def do(c):
        said = cmd(c)
        if '<--[HERE]' in said or 'rror' in said or said.startswith(('Unable', 'No ', 'Unknown', 'Invalid', 'Could not', 'Expected')): refused.append((c[:110], said[-110:]))
        return said
    x, z = ws.area(2 * len(mobs))
    do(f'forceload add 0 -16 {x * 16 - 1} {z * 16 - 1}')
    do(f'fill 0 {HIGH - 1} -16 {x * 16 - 1} {HIGH - 1} {z * 16 - 1} glass')
    # Some of the structures of that version, as they were made then.
    for dim, what in (('overworld', ('#village', 'village')), ('overworld', ('mineshaft', 'mineshaft')), ('overworld', ('#ocean_ruin', 'ocean_ruin')), ('overworld', ('#ruined_portal', 'ruined_portal')), ('overworld', ('#shipwreck', 'shipwreck')), ('the_nether', ('fortress', 'fortress')), ('the_nether', ('bastion_remnant', 'bastion_remnant')), ('the_end', ('end_city', 'endcity'))):
        for c in (f'locate structure {what[0]}', f'locate {what[0]}', f'locate {what[1]}'):
            if at := re.search(r'\[(-?\d+), ~, (-?\d+)\]', cmd(f'execute in {dim} run {c}')):
                sx, sz = int(at[1]), int(at[2])
                do(f'execute in {dim} run forceload add {sx - 24} {sz - 24} {sx + 24} {sz + 24}')
                break
    for d_ in ('the_nether', 'the_end'): do(f'execute in {d_} run forceload add -32 -32 31 31')
    for c in LEVEL: do(c)
    for i, c in enumerate(long):
        if 'Unknown' in cmd(f'function old:c{i}'): refused.append((c[:110], 'not understood'))
    time.sleep(3)
    do('forceload remove all')
    do('forceload add 5000 5000')
    do('execute in the_nether run forceload remove all')
    do('execute in the_nether run forceload add 500 500')
    do('execute in the_end run forceload remove all')
    cmd('save-all flush')
    try: cmd('stop')
    except (OSError, RuntimeError): pass
    run.wait(60)
    shutil.rmtree(pack)
    level = ws.nbt(gzip.open(f'{first}/world/level.dat').read())['Data']
    files_of_a_player(f'{first}/world', int(level['DataVersion']), name)
    print(f'{level["Version"]["Name"]}: {len(mobs)} mobs and things; not understood there: {len(refused)}')
    if os.environ.get('SHOW'):
        for c, why in refused: print('  ', c, '->', why)
    json.dump({'mobs': len(mobs)}, open(f'{first}/made.json', 'w'))


def look(s, count, rules):
    x, z = ws.area(2 * count)
    s.cmd(f'forceload add 0 -16 {x * 16 - 1} {z * 16 - 1}')
    for d_ in ('the_nether', 'the_end'): s.cmd(f'execute in {d_} run forceload add -32 -32 31 31')
    before = None
    for _ in range(60):
        time.sleep(0.25)
        who = re.findall(r'\[I; (-?\d+, -?\d+, -?\d+, -?\d+)\]', s.cmd('execute as @e[type=!player] run data get entity @s UUID'))
        if who and sorted(who) == before: break
        before = sorted(who)
    out = {}
    for u in before:
        h = ''.join(f'{int(v) & 0xffffffff:08x}' for v in u.split(', '))
        out[f'entity {u}'] = s.cmd(f'data get entity {h[:8]}-{h[8:12]}-{h[12:16]}-{h[16:20]}-{h[20:]}')
    for i, (n, _) in enumerate(BLOCKS): out[f'block {n} #{i}'] = s.cmd(f'data get block {i % 40 * 3 + 2} {HIGH} {-8 - i // 40 * 4}')
    s.join()
    for _ in range(80):  # (its chunks may be slow to load)
        if 'entity data' in s.cmd('data get entity P0 Pos'): break
        s.pump(0.25)
    out['player'] = s.cmd('data get entity P0')
    for a in ws.ASK: out[a] = s.cmd(a)
    for g in rules: out[f'gamerule {g}'] = s.cmd(f'gamerule {g}')
    for a in ('execute as P0 run trigger x', 'advancement revoke P0 only minecraft:story/root', 'recipe take P0 minecraft:stick'): out[a] = s.cmd(a)
    s.cmd('kick P0')
    for i in range(x * (z + 1)): s.cmd(f'setblock {i % x * 16 + 7} 300 {i // x * 16 - 9} glass')
    s.cmd('save-all flush')
    return out


def main():
    work, servers, vanilla, flint, reports_, version = sys.argv[1:]
    work = f'{work}/{version}'
    packets = json.load(open(f'{reports_}/packets.json'))['play']
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['clientbound'].items()}
    registries = json.load(open(f'{reports_}/registries.json'))
    for reg, v in registries.items(): Bot.kinds[reg.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    rules = sorted(n.removeprefix('minecraft:') for n in registries['minecraft:game_rule']['entries'])
    first, keep = f'{work}/first', int(os.environ.get('KEEP', 0))
    if not keep:
        shutil.rmtree(first, ignore_errors=True)
        make(first, f'{servers}/{version}', offline('P0'))
    count = json.load(open(f'{first}/made.json'))['mobs']

    def visit(kind, name, where):
        shutil.rmtree(f'{work}/{name}', ignore_errors=True)
        os.makedirs(f'{work}/{name}')
        shutil.copytree(f'{first}/world', f'{work}/{name}/world', ignore=shutil.ignore_patterns('session.lock'))
        s = ws.Server(kind, f'{work}/{name}', where, 'normal')
        said = look(s, count, rules)
        s.stop()
        json.dump(said, open(f'{work}/{name}.json', 'w'))

    flints = threading.Thread(target=visit, args=('flint', 'flint', flint))
    flints.start()
    if keep < 2: visit('vanilla', 'own', vanilla)
    flints.join()
    own, ours = (json.load(open(f'{work}/{n}.json')) for n in ('own', 'flint'))
    ws.compare(own, ours, f'a world of {version} in vanilla / in Flint')
    files(f'{work}/own', f'{work}/flint')


# Written by one of them and not the other, of no matter: what is as it always is, times of day, files that did not change.
FINE = ws.LIGHT + ('.Y', '.DataVersion', '_WG', '.time_since_rest', '.total_world_time', '.play_time', '.time_since_death', 'version_history', '.InhabitedTime')


def files(own, flint):
    """The files both saved, of the chunks those that are whole."""
    own, flint = ws.saved(own), ws.saved(flint)

    def chunk(key): return key.split(' ')[0] in ('region', 'entities', 'poi')

    def now(read):
        c = read()
        return c.get('DataVersion') == '5141' and c.get('status', 'minecraft:full') == 'minecraft:full'
    old = {k for all_ in (own, flint) for k, read in all_.items() if chunk(k) and not now(read)}
    lost = [k for k in old if k in own and k in flint and k.startswith('region') and now(own[k]) != now(flint[k])]
    own, flint = ({k: read for k, read in all_.items() if k not in old} for all_ in (own, flint))
    print(f'chunks read by one only: {len(lost)}: {lost[:5]}')
    for name in ('poi', 'entities'):  # only where both looked
        own, flint = ({k: r for k, r in all_.items() if not k.startswith(name + ' ') or k in own and k in flint} for all_ in (own, flint))
    ws.compare_files(own, flint, 'saved by vanilla / by Flint', FINE)


def offline(name):
    """The id a server that asks nobody gives a player."""
    import hashlib
    return uuid.UUID(bytes=hashlib.md5(f'OfflinePlayer:{name}'.encode()).digest(), version=3)


if __name__ == '__main__':
    main()
