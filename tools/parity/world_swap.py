#!/usr/bin/env python3
"""A world goes from vanilla to Flint and back: is everything in it still what it was?

  world_swap.py WORK_DIR VANILLA_DIR FLINT_BINARY REPORTS

VANILLA_DIR holds server.jar's unpacked `libraries` and `versions` (a server that ran once). A vanilla server
makes a flat world with two of every mob and thing (one plain, one with a lot of data), every block that keeps
data, every block state, blocks about to tick, rules, scores, teams, boss bars, stored data and a player, lets it
live for a moment and stops the clock. Then vanilla and Flint each open a copy, change a block in every chunk, tell
what `/data` and the other commands say, and save; vanilla opens what Flint saved. Told is where Flint's answers and
files are not like vanilla's own after the same. KEEP=1 uses the first world again, KEEP=2 vanilla's answers too, KEEP=3 all.
Under a minute. LIVED=1500 lets the first world go on for that
many ticks, with a village raided and a dragon met. FIRST=flint has Flint make the first world.
"""
import collections
import gzip
import io
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import threading
import time
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import javabot
from java_diff import Bot
from mob_sweep import snbt
from vanilla_run import Rcon

JAVA = os.environ.get('JAVA', 'java')
PORTS = {'vanilla': (28450, 28451), 'flint': (28455, 28456)}  # game, console
APART, SIDE = 12, 18
SWORD = '{id:"minecraft:iron_sword",count:1,components:{"minecraft:enchantments":{"minecraft:sharpness":3},"minecraft:damage":7,"minecraft:custom_name":{text:"Blade",color:"red"}}}'
BOX = '{id:"minecraft:shulker_box",count:1,components:{"minecraft:container":[{slot:3,item:{id:"minecraft:apple",count:5}}]}}'
ITEMS = f'Items:[{{Slot:0b,id:"minecraft:stone",count:3}},{{Slot:2b,{SWORD[1:]},{{Slot:4b,{BOX[1:]}]'
RICH = ('CustomName:{text:"Bob",bold:true},CustomNameVisible:1b,Glowing:1b,Silent:1b,Tags:["one","two"],Fire:3000s,TicksFrozen:50,Air:250s,PortalCooldown:50,fall_distance:1.5d,Invulnerable:1b,data:{a:1b,b:[I;1,2],c:"x"}')
LIVING = (',PersistenceRequired:1b,CanPickUpLoot:1b,Health:3f,AbsorptionAmount:2f,LeftHanded:1b,active_effects:[{id:"minecraft:speed",duration:5000,amplifier:2b},{id:"minecraft:water_breathing",duration:-1,show_particles:0b}],'
          'attributes:[{id:"minecraft:max_health",base:33d,modifiers:[{id:"a:b",amount:2.5d,operation:"add_value"}]},{id:"minecraft:scale",base:0.8d}],'
          f'equipment:{{mainhand:{SWORD},head:{{id:"minecraft:leather_helmet",count:1,components:{{"minecraft:dyed_color":255}}}},offhand:{{id:"minecraft:shield",count:1}}}},drop_chances:{{mainhand:2f,head:0.5f}},'
          'home_pos:[I;3,-60,3],home_radius:9,DeathLootTable:"minecraft:entities/pig",DeathLootTableSeed:55L,Age:-6000,InLove:100,Owner:[I;1,2,3,4],Tame:1b,Sitting:1b,AngerTime:100,IsBaby:1b')
# Blocks that keep data, with some of it.
BLOCKS = [
    ('chest', ITEMS + ',CustomName:"Box",lock:{items:"minecraft:stick"}'), ('chest', 'LootTable:"minecraft:chests/simple_dungeon",LootTableSeed:99L'), ('trapped_chest[facing=east]', ITEMS), ('barrel[facing=up]', ITEMS),
    ('copper_chest', ITEMS), ('red_shulker_box[facing=up]', ITEMS + ',CustomName:{text:"S",italic:true}'), ('ender_chest', ''), ('dispenser[facing=up]', ITEMS), ('dropper', ITEMS), ('hopper', ITEMS + ',TransferCooldown:5'),
    ('furnace', 'Items:[{Slot:0b,id:"minecraft:beef",count:9},{Slot:1b,id:"minecraft:coal",count:3}],RecipesUsed:{"minecraft:cooked_beef":4}'), ('smoker', 'Items:[{Slot:0b,id:"minecraft:beef",count:9},{Slot:1b,id:"minecraft:coal",count:3}]'),
    ('blast_furnace', 'Items:[{Slot:0b,id:"minecraft:raw_iron",count:9},{Slot:1b,id:"minecraft:lava_bucket",count:1}]'), ('brewing_stand', 'Items:[{Slot:0b,id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:water"}}},{Slot:3b,id:"minecraft:nether_wart",count:4}],Fuel:7b'),
    ('crafter', 'Items:[{Slot:0b,id:"minecraft:stone",count:3}],disabled_slots:[I;3,5],triggered:1'), ('campfire', 'Items:[{Slot:0b,id:"minecraft:beef",count:1},{Slot:2b,id:"minecraft:kelp",count:1}],CookingTimes:[I;5,0,7,0],CookingTotalTimes:[I;600,0,600,0]'),
    ('lectern[has_book=true]', 'Book:{id:"minecraft:written_book",count:1,components:{"minecraft:written_book_content":{title:"t",author:"a",pages:["1","2","3"]}}},Page:2'), ('jukebox[has_record=true]', 'RecordItem:{id:"minecraft:music_disc_cat",count:1},ticks_since_song_started:50L'),
    ('chiseled_bookshelf[slot_1_occupied=true]', 'Items:[{Slot:1b,id:"minecraft:book",count:1}],last_interacted_slot:1'), ('oak_shelf', 'Items:[{Slot:1b,id:"minecraft:book",count:7}],align_items_to_bottom:1b'),
    ('decorated_pot', 'item:{id:"minecraft:stick",count:9},sherds:{front:"minecraft:angler_pottery_sherd",left:{id:"minecraft:arms_up_pottery_sherd"}}'), ('decorated_pot', 'LootTable:"minecraft:pots/trial_chambers/corridor",LootTableSeed:7L'),
    ('suspicious_sand', 'LootTable:"minecraft:archaeology/desert_well",LootTableSeed:7L'), ('suspicious_gravel', 'item:{id:"minecraft:diamond",count:1}'), ('beehive[honey_level=3]', 'bees:[{entity_data:{id:"minecraft:bee",HasNectar:1b},min_ticks_in_hive:600,ticks_in_hive:5}],flower_pos:[I;3,-60,3]'),
    ('oak_sign', 'front_text:{messages:["a",{text:"b",color:"red"},"",""],color:"blue",has_glowing_text:1b},back_text:{messages:["","","x",""]},is_waxed:1b'), ('oak_hanging_sign', 'front_text:{messages:["a","","",""],filtered_messages:["b","","",""]}'),
    ('white_banner', 'patterns:[{pattern:"minecraft:creeper",color:"red"},{pattern:"minecraft:stripe_top",color:"blue"}],CustomName:"Flag"'), ('player_head', 'profile:{name:"Steve"},note_block_sound:"minecraft:block.bell.use",custom_name:"Head"'), ('zombie_head', ''),
    ('spawner', 'Delay:77,MinSpawnDelay:300,MaxSpawnDelay:900,SpawnCount:3,MaxNearbyEntities:5,RequiredPlayerRange:9,SpawnRange:3,SpawnData:{entity:{id:"minecraft:pig"},custom_spawn_rules:{block_light_limit:[I;0,3]}},SpawnPotentials:[{weight:3,data:{entity:{id:"minecraft:cow"}}},{weight:1,data:{entity:{id:"minecraft:pig"}}}]'),
    ('trial_spawner', 'normal_config:{spawn_range:5,total_mobs:7f,spawn_potentials:[{weight:1,data:{entity:{id:"minecraft:zombie"}}}]},required_player_range:20,target_cooldown_length:900'), ('trial_spawner[ominous=true]', 'normal_config:"minecraft:trial_chamber/breeze/normal",ominous_config:"minecraft:trial_chamber/breeze/ominous"'),
    ('vault', 'config:{loot_table:"minecraft:chests/simple_dungeon",key_item:{id:"minecraft:stick",count:2}},server_data:{rewarded_players:[[I;1,2,3,4]],state_updating_resumes_at:55L}'),
    ('beacon', 'primary_effect:"minecraft:speed",secondary_effect:"minecraft:regeneration",CustomName:"Light"'), ('conduit', 'Target:[I;1,2,3,4]'), ('enchanting_table', 'CustomName:"Magic"'), ('bell', ''), ('daylight_detector', ''), ('comparator', 'OutputSignal:7'),
    ('command_block', 'Command:"say hi",CustomName:"Cmd",auto:0b,TrackOutput:0b,powered:0b,SuccessCount:3'), ('chain_command_block', 'Command:"say x",auto:1b,UpdateLastExecution:0b'), ('structure_block', 'name:"a:b",author:"me",mode:"SAVE",posX:1,posY:2,posZ:3,sizeX:4,sizeY:5,sizeZ:6,rotation:"CLOCKWISE_90",mirror:"LEFT_RIGHT",ignoreEntities:0b,integrity:0.5f,seed:7L,metadata:"m",showboundingbox:0b'),
    ('jigsaw', 'name:"a:b",target:"c:d",pool:"minecraft:empty",final_state:"minecraft:stone",joint:"aligned",placement_priority:3,selection_priority:4'), ('sculk_sensor', 'last_vibration_frequency:5'), ('calibrated_sculk_sensor', ''), ('sculk_shrieker', 'warning_level:2'),
    ('sculk_catalyst', 'cursors:[{pos:[I;1,-60,1],charge:9,decay_delay:2,update_delay:3,facings:["up"]}]'), ('creaking_heart[natural=true]', ''), ('end_gateway', 'Age:900L,ExactTeleport:1b,exit_portal:[I;5,60,5]'), ('end_portal', ''), ('copper_golem_statue', 'components:{"minecraft:custom_name":"Golem"}'), ('potent_sulfur', ''),
    ('test_block[mode=log]', 'message:"m",mode:"log"'), ('test_instance_block', 'data:{size:[I;3,3,3],rotation:"none",ignore_entities:0b,status:"cleared"}'), ('moving_piston[facing=up]', 'blockState:{Name:"minecraft:stone"},facing:1,progress:0f,extending:1b,source:0b'),
    ('chest', 'components:{"minecraft:custom_data":{a:1b},"minecraft:rarity":"epic"}'), ('chest', 'CustomName:{translate:"block.minecraft.stone",color:"#ff0000",hover_event:{action:"show_text",value:"h"}}'),
]
LEVEL = [
    'scoreboard objectives add kills minecraft.killed:minecraft.pig {"text":"Pigs","color":"red"}', 'scoreboard objectives add plain dummy', 'scoreboard objectives add hp health', 'scoreboard objectives modify hp rendertype hearts', 'scoreboard objectives setdisplay sidebar plain', 'scoreboard objectives setdisplay sidebar.team.red kills',
    'scoreboard objectives modify plain numberformat fixed "x"', 'scoreboard players set Ann plain 5', 'scoreboard players set Ben plain -7', 'scoreboard players display name Ann plain {"text":"A","bold":true}', 'scoreboard objectives add trig trigger', 'scoreboard players enable Ann trig',
    'team add red "Reds"', 'team modify red color red', 'team modify red friendlyFire false', 'team modify red nametagVisibility never', 'team modify red collisionRule pushOwnTeam', 'team modify red prefix "[R]"', 'team join red Ann', 'team add blue',
    'bossbar add a:b "Boss"', 'bossbar set a:b value 33', 'bossbar set a:b max 77', 'bossbar set a:b color red', 'bossbar set a:b style notched_10', 'bossbar set a:b visible false',
    'data merge storage a:b {x:1b,y:[1.5f,2f],z:{t:"u"}}', 'data merge storage c:d {list:[L;1l,2l]}', 'worldborder set 5000', 'worldborder center 10 20', 'worldborder damage amount 0.7', 'worldborder damage buffer 9', 'worldborder warning distance 12', 'worldborder warning time 33',
    'time set 7000', 'weather thunder 5000s', 'difficulty hard', 'defaultgamemode adventure', 'setworldspawn 12 -60 13 90 0', 'random value 0..1000 a:seq', 'random value 0..1000 minecraft:entities/pig', 'gamerule keep_inventory true', 'gamerule random_tick_speed 7', 'gamerule respawn_radius 3', 'gamerule max_entity_cramming 11',
    'forceload add 5000 5000', 'attribute P0 max_health base set 30', 'tag P0 add friend', 'recipe give P0 minecraft:stick', 'advancement grant P0 only minecraft:story/root', 'effect give P0 speed 9999 3', 'effect give P0 night_vision infinite 0 true', 'xp set P0 77 points', 'xp set P0 12 levels',
    f'item replace entity P0 hotbar.3 with {"iron_sword[damage=7,enchantments={sharpness:3}]"}', 'item replace entity P0 armor.chest with elytra', 'item replace entity P0 weapon.offhand with shield', 'item replace entity P0 enderchest.5 with diamond 7', 'item replace entity P0 inventory.9 with bundle[bundle_contents=[{id:stone,count:3}]]',
    'spawnpoint P0 3 -60 3 45 0', 'damage P0 3', 'team join blue P0', 'scoreboard players set P0 plain 9', 'waypoint modify P0 color red',
]
ASK = ['scoreboard objectives list', 'scoreboard players list', 'scoreboard players list Ann', 'scoreboard players list P0', 'team list', 'team list red', 'team list blue', 'bossbar list', *(f'bossbar get a:b {x}' for x in ('value', 'max', 'visible', 'players')), 'data get storage a:b', 'data get storage c:d', 'worldborder get',
       'time query day', 'time query gametime', 'time query daytime', 'difficulty', 'random value 0..1000 a:seq', 'random value 0..1000 minecraft:entities/pig', 'random value 0..1000 minecraft:entities/cow', 'forceload query', 'weather query', 'seed', 'attribute P0 max_health base get', 'spawnpoint', 'waypoint list', 'tag P0 list', 'defaultgamemode']


# Blocks that will do something in a moment: it is saved with the chunk.
SOON = ['water', 'lava', 'sand', 'fire', 'repeater[powered=true]', 'stone_button[powered=true]', 'oak_leaves[distance=3]', 'scaffolding[distance=3]', 'observer', 'redstone_torch[lit=false]', 'dripstone_block', 'kelp', 'frosted_ice', 'bubble_column', 'sculk_sensor[sculk_sensor_phase=active]', 'copper_bulb', 'target[power=5]', 'anvil', 'redstone_wire', 'cactus', 'bamboo', 'daylight_detector', 'tripwire', 'dispenser[triggered=true]']


# A village about to be raided, and journeys that leave something behind.
VILLAGE = [*(f'setblock {x} -60 -52 {b}' for x, b in zip(range(100, 200, 4), ('composter', 'lectern', 'barrel', 'smoker', 'blast_furnace', 'loom', 'stonecutter', 'grindstone', 'bell', 'beehive', 'lodestone', 'lightning_rod'))),
           *(f'setblock {x} -60 {-50 + z} red_bed[facing=south,part={p}]' for x in range(100, 160, 4) for z, p in ((0, 'foot'), (1, 'head'))), *(f'summon villager {x} -60 -47' for x in range(100, 160, 4)), 'summon iron_golem 120 -60 -44', *['summon cat 122 -60 -44', 'summon bee 136 -59 -50'] * 3,
           'summon wandering_trader 130 -60 -44', 'summon wolf 125 -60 -40 {Owner:[I;1,2,3,4]}', 'summon warden 200 -60 -60', 'summon wither 210 -60 210', 'summon sheep 150 -60 -40', 'summon sniffer 160 -60 -40', 'fill 150 -61 -45 170 -61 -30 grass_block', 'setblock 180 -60 -40 sculk_catalyst', 'fill 175 -61 -45 185 -61 -35 sculk']
TRIPS = ['gamemode creative P0', 'execute in the_nether run tp P0 0 100 0', 'execute in the_nether run summon ghast 5 100 5', 'execute in the_nether run setblock 0 90 0 nether_portal', 'execute in the_end run tp P0 0 100 0', 'execute in the_end run tp P0 60 100 0', 'execute in overworld run tp P0 125 -55 -45', 'gamemode survival P0', 'effect give P0 resistance infinite 5', 'effect give P0 raid_omen 1 1',
         'give P0 filled_map[map_id=0]', 'summon ender_pearl 100 -20 -40 {Owner:[I;1767596560,-2106509298,-2080369622,-1250538209]}', 'execute at P0 run summon horse ~ ~ ~ {Tame:1b,equipment:{saddle:{id:"minecraft:saddle"}},Tags:["steed"]}', 'ride P0 mount @e[tag=steed,limit=1]']


def spot(n): return n % SIDE * APART + 8.5, n // SIDE * APART + 8.5


def entities(reports):
    names = [n.removeprefix('minecraft:') for n in json.load(open(f'{reports}/registries.json'))['minecraft:entity_type']['entries']]
    names = [n for n in sorted(names) if n not in ('player', 'fishing_bobber', 'lightning_bolt', 'ender_dragon')]
    living = {n.removesuffix('_spawn_egg').removeprefix('minecraft:') for n in json.load(open(f'{reports}/registries.json'))['minecraft:item']['entries'] if n.endswith('_spawn_egg')} | {'armor_stand', 'mannequin', 'giant', 'illusioner', 'wither'}
    out = []
    for n in names:
        extra = ',' + SPECIAL[n] if n in SPECIAL else ''
        out.append((n, f'{{Tags:["plain","is_{n}"]' + extra + '}'))
        out.append((n, '{' + RICH.replace('"two"', f'"two","is_{n}"') + (LIVING if n in living else '') + extra + '}'))
    return out


SPECIAL = {
    'item': f'Item:{SWORD},Age:50s,PickupDelay:100s,Owner:[I;1,2,3,4],Thrower:[I;1,2,3,5]', 'falling_block': 'BlockState:{Name:"minecraft:anvil"},Time:-900,NoGravity:1b', 'tnt': 'fuse:9000s,explosion_power:1f', 'item_frame': 'Facing:1b,Item:' + SWORD + ',ItemRotation:3b,ItemDropChance:0.5f,Fixed:1b', 'glow_item_frame': 'Facing:1b,Fixed:1b',
    'painting': 'facing:0b,variant:"minecraft:kebab"', 'area_effect_cloud': 'Duration:9000,Radius:2f,potion_contents:{potion:"minecraft:poison",custom_color:77}', 'experience_orb': 'Value:7s,Count:3,Age:9s', 'splash_potion': 'NoGravity:1b', 'lingering_potion': 'NoGravity:1b', 'block_display': 'block_state:{Name:"minecraft:oak_stairs",Properties:{facing:"east"}},glow_color_override:77,brightness:{sky:3,block:5},billboard:"center",transformation:{translation:[1f,2f,3f],scale:[1f,2f,1f],left_rotation:[0f,0f,0f,1f],right_rotation:[0f,0f,0f,1f]}',
    'text_display': 'text:{text:"hello",color:"red"},line_width:77,background:55,text_opacity:9b,shadow:1b,see_through:1b,alignment:"left",interpolation_duration:7', 'item_display': f'item:{SWORD},item_display:"head",view_range:0.5f', 'interaction': 'width:2f,height:3f,response:1b', 'marker': 'data:{x:1b}', 'end_crystal': 'beam_target:[I;1,2,3],ShowBottom:0b',
    'chest_minecart': ITEMS, 'hopper_minecart': ITEMS + ',Enabled:0b', 'furnace_minecart': 'Fuel:900s,PushX:0.5d', 'tnt_minecart': 'fuse:-1', 'spawner_minecart': 'Delay:9999s,SpawnData:{entity:{id:"minecraft:pig"}}', 'command_block_minecart': 'Command:"say hi",TrackOutput:0b', 'oak_chest_boat': ITEMS, 'minecart': 'DisplayState:{Name:"minecraft:stone"},DisplayOffset:7',
    'villager': 'VillagerData:{type:"minecraft:desert",profession:"minecraft:farmer",level:3},Xp:70,FoodLevel:9b,Inventory:[{id:"minecraft:bread",count:3}],Gossips:[{Type:"trading",Target:[I;1,2,3,4],Value:7}],RestocksToday:1,LastRestock:55L', 'wandering_trader': 'DespawnDelay:900', 'zombie_villager': 'ConversionTime:900,VillagerData:{type:"minecraft:snow",profession:"minecraft:cleric",level:2}',
    'horse': 'Variant:513,Temper:7,EatingHaystack:0b', 'donkey': 'ChestedHorse:1b,Items:[{Slot:1b,id:"minecraft:stone",count:3}]', 'llama': 'Strength:4,ChestedHorse:1b,Items:[{Slot:1b,id:"minecraft:stone",count:3}]', 'sheep': 'Sheared:1b,Color:5b', 'creeper': 'powered:1b,Fuse:900s,ExplosionRadius:1b', 'slime': 'Size:2', 'magma_cube': 'Size:1', 'enderman': 'carriedBlockState:{Name:"minecraft:tnt"}',
    'bee': 'HasNectar:1b,flower_pos:[I;1,2,3],CropsGrownSincePollination:3,TicksSincePollination:55', 'fox': 'Type:"snow",Trusted:[[I;1,2,3,4]],Sleeping:0b', 'panda': 'MainGene:"lazy",HiddenGene:"brown"', 'axolotl': 'Variant:3', 'tropical_fish': 'Variant:65537', 'shulker': 'Color:5b,Peek:30b,AttachFace:0b', 'goat': 'HasLeftHorn:0b,IsScreamingGoat:1b', 'allay': 'Inventory:[{id:"minecraft:stone",count:3}],DuplicationCooldown:55L', 'warden': 'anger:{suspects:[{uuid:[I;1,2,3,4],anger:44}]}',
    'armor_stand': 'ShowArms:1b,Small:1b,Marker:0b,NoBasePlate:1b,DisabledSlots:7,Pose:{Head:[10f,20f,30f]}', 'mannequin': 'profile:{name:"Steve"},immovable:1b,hidden_layers:["cape"],description:"d"', 'phantom': 'size:3,anchor_pos:[I;1,2,3]', 'vex': 'life_ticks:9000,bound_pos:[I;1,2,3]', 'cat': 'variant:"minecraft:siamese",CollarColor:5b', 'wolf': 'variant:"minecraft:ashen",CollarColor:5b,sound_variant:"minecraft:big"', 'parrot': 'Variant:3', 'rabbit': 'RabbitType:3,MoreCarrotTicks:7',
    'frog': 'variant:"minecraft:cold"', 'turtle': 'has_egg:1b', 'pufferfish': 'PuffState:1', 'snow_golem': 'Pumpkin:0b', 'iron_golem': 'PlayerCreated:1b', 'piglin': 'CannotHunt:1b,Inventory:[{id:"minecraft:gold_ingot",count:3}],TimeInOverworld:-9000,IsImmuneToZombification:1b', 'hoglin': 'IsImmuneToZombification:1b', 'zoglin': '', 'strider': '', 'arrow': 'pickup:1b,inGround:1b,life:5s', 'trident': 'DealtDamage:1b', 'eye_of_ender': '', 'ominous_item_spawner': 'item:{id:"minecraft:stone",count:1},spawn_item_after_ticks:9000L', 'leash_knot': '', 'evoker_fangs': 'Warmup:9000',
    'pig': 'variant:"minecraft:warm",leash:[I;4,-60,4],equipment:{saddle:{id:"minecraft:saddle",count:1}}', 'cow': 'variant:"minecraft:cold",Passengers:[{id:"minecraft:zombie",Tags:["rider"],Passengers:[{id:"minecraft:chicken"}]}]', 'chicken': 'EggLayTime:99999,IsChickenJockey:1b', 'sniffer': '', 'camel': 'LastPoseTick:-50L', 'happy_ghast': '', 'copper_golem': 'weather_state:"exposed",next_weather_age:-2L',
}


class Server:
    def __init__(self, kind, folder, where, terrain='flat', structures='false', far=8, ticks=None, packs='vanilla'):
        self.kind, self.folder = kind, folder
        port, rcon = PORTS[kind]
        if kind != 'flint':
            open(f'{folder}/eula.txt', 'w').write('eula=true')
            open(f'{folder}/server.properties', 'w').write(f'server-port={port}\nserver-ip=127.0.0.1\nallow-flight=true\nenable-rcon=true\nrcon.port={rcon}\nrcon.password=parity\nonline-mode=false\nwhite-list=false\nenforce-whitelist=false\nlevel-type={terrain}\nlevel-seed=12345\nspawn-protection=0\nenable-command-block=true\nview-distance={far}\nsimulation-distance={ticks or far}\npause-when-empty-seconds=0\nmax-tick-time=-1\ngenerate-structures={structures}\nsync-chunk-writes=false\ninitial-enabled-packs={packs}\n')
            jars = [os.path.join(d, f) for top in ('libraries', 'versions') for d, _, fs in os.walk(f'{where}/{top}', followlinks=True) for f in fs if f.endswith('.jar')]
            run = [JAVA, '-Xmx1500M', '-cp', ':'.join(jars), 'net.minecraft.server.Main', '--nogui']
        else:
            open(f'{folder}/flint.toml', 'w').write(f'online_mode = false\ninitial_enabled_packs = "{packs}"\nlevel_type = "{terrain}"\nseed = "12345"\nview_distance = {far}\nsimulation_distance = {ticks or far}\nspawn_protection = 0\nallow_flight = true\ngenerate_structures = {structures}\npause_when_empty_seconds = 0\n[java]\nbind = "127.0.0.1:{port}"\n[bedrock]\nenabled = false\n[rcon]\nenabled = true\nbind = "127.0.0.1:{rcon}"\npassword = "parity"\n[tuning]\nenabled = false\n[anticheat]\nenabled = false\n')
            run = [os.path.abspath(where)]
        self.log = open(f'{folder}/server.log', 'w')
        self.run = subprocess.Popen(run, cwd=folder, stdout=self.log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
        for _ in range(240):
            time.sleep(0.25)
            try: self.cmd = Rcon(rcon, 'parity').cmd
            except (OSError, RuntimeError):
                if self.run.poll() is not None: sys.exit(f'{kind} does not start: see {folder}/server.log')
            else: break
        self.cmd('tick freeze')

    def stop(self):
        try: self.cmd('stop')
        except (OSError, RuntimeError): pass
        self.run.wait(60)

    def join(self):
        with JOIN:
            javabot.HOST, javabot.PORT = '127.0.0.1', PORTS[self.kind][0]
            self.bot = Bot('P0')
        self.pump(1)

    def pump(self, secs):
        end = time.time() + secs
        while time.time() < end: self.bot.pump(0.02)


JOIN = threading.Lock()


def area(n): return SIDE * APART // 16 + 1, (n // SIDE + 1) * APART // 16 + 1


def data(said): return said.split(' data: ', 1)[1] if ' data: ' in said else said


def look(s, count, rules):
    """What a server says of all that is in the world."""
    x, z = area(count)
    s.cmd(f'forceload add 0 0 {x * 16 - 1} {z * 16 - 1}')
    s.cmd(f'forceload add 0 -64 {x * 16 - 1} -1')
    for d in ('the_nether', 'the_end'): s.cmd(f'execute in {d} run forceload add -64 -64 63 63')
    who, before = [], None
    for _ in range(40):
        time.sleep(0.25)
        who = re.findall(r'UUID: \[I; (-?\d+, -?\d+, -?\d+, -?\d+)\]|\[I; (-?\d+, -?\d+, -?\d+, -?\d+)\]', s.cmd('execute as @e[type=!player] run data get entity @s UUID'))
        who = sorted({a or b for a, b in who})
        if who and who == before: break
        before = who
    out = {}
    for u in who:
        h = ''.join(f'{int(v) & 0xffffffff:08x}' for v in u.split(', '))
        name = f'{h[:8]}-{h[8:12]}-{h[12:16]}-{h[16:20]}-{h[20:]}'
        said = s.cmd(f'data get entity {name}')
        out[f'entity {u}'] = said
    for i, (b, _) in enumerate(BLOCKS): out[f'block {b} #{i}'] = s.cmd(f'data get block {i % 40 * 3 + 2} -60 {-8 - i // 40 * 8}')
    s.join()
    out['player'] = s.cmd('data get entity P0')
    for a in ASK: out[a] = s.cmd(a)
    for g in rules: out[f'gamerule {g}'] = s.cmd(f'gamerule {g}')
    s.cmd('kick P0')
    for i in range(x * z): s.cmd(f'setblock {i % x * 16 + 7} 90 {i // x * 16 + 7} glass')
    for i in range(x * 4): s.cmd(f'setblock {i % x * 16 + 7} 90 {i // x * 16 - 57} glass')
    s.cmd('save-all flush')
    return out


# ---------------------------------------------------------------- the files

NUM = {1: ('>b', 'b'), 2: ('>h', 's'), 3: ('>i', ''), 4: ('>q', 'L'), 5: ('>f', 'f'), 6: ('>d', 'd')}


def tag(f, t):
    if t in NUM:
        how, end = NUM[t]
        return f'{struct.unpack(how, f.read(struct.calcsize(how)))[0]}{end}'
    if t == 8: return f.read(struct.unpack('>H', f.read(2))[0]).decode('utf8', 'replace')
    if t == 9:
        of, n = struct.unpack('>bi', f.read(5))
        return [tag(f, of) for _ in range(n)]
    if t == 10:
        out = {}
        while t := f.read(1)[0]:
            name = tag(f, 8)
            out[name] = tag(f, t)
        return out
    n = struct.unpack('>i', f.read(4))[0]
    return (t, struct.unpack(f'>{n}{"b" if t == 7 else "i" if t == 11 else "q"}', f.read(n * (1 if t == 7 else 4 if t == 11 else 8))))


def nbt(raw):
    f = io.BytesIO(raw)
    f.read(1)
    tag(f, 8)
    return tag(f, 10)


def chunks(path):
    """Where each chunk of a region file is: {its place: how to read it}"""
    d = open(path, 'rb').read(4096)

    def read(at):
        with open(path, 'rb') as f:
            f.seek(at * 4096)
            n, how = struct.unpack('>IB', f.read(5))
            raw = f.read(n - 1)
        c = nbt(zlib.decompress(raw) if how == 2 else gzip.decompress(raw) if how == 1 else raw)
        for sec in c['sections'] if isinstance(c.get('sections'), list) else ():
            for k, count, least in (('block_states', 4096, 4), ('biomes', 64, 1)):
                if k in sec: sec[k] = (k, tuple(cells(sec[k], count, least)))
        return c
    places = struct.unpack('>1024I', d) if d else ()
    return {i: (lambda at=at >> 8: read(at)) for i, at in enumerate(places) if at}


def cells(c, count, least):
    """What stands in each place of a section: the order of its palette is of no matter."""
    names = [e if isinstance(e, str) else e.get('', None) or (e.get('id') or e['Name']) + ''.join(f' {k}={v}' for k, v in sorted((e.get('properties') or e.get('Properties', {})).items())) for e in c['palette']]
    if len(names) == 1: return names * count
    bits = max(least, (len(names) - 1).bit_length())
    per, mask = 64 // bits, (1 << bits) - 1
    return [names[(c['data'][1][i // per] >> (i % per * bits)) & mask] for i in range(count)]


def saved(folder):
    """All that is in a saved world: {file and chunk: how to read it}"""
    out = {}
    for d, _, files in os.walk(f'{folder}/world'):
        for f in files:
            path, name = f'{d}/{f}', os.path.relpath(f'{d}/{f}', f'{folder}/world')
            if f.endswith('.dat'): out[name] = lambda p=path: nbt(gzip.open(p).read())
            elif f.endswith('.json') and 'datapacks' not in d: out[name] = lambda p=path: json.load(open(p))
            elif f.endswith('.mca'):
                for i, read in chunks(path).items(): out[f'{os.path.basename(d)} {os.path.basename(os.path.dirname(d))} {f} {i}'] = read
    return out


def name_of(x, i):
    """What tells one of a list from the others, whatever their order."""
    if not isinstance(x, dict): return i
    for k in ('Y', 'UUID', 'uuid'):
        if k in x: return x[k]
    if 'chunk_pos' in x: return f'{x["type"]} {x["chunk_pos"]}'
    if 'x' in x and 'z' in x: return f'{x["x"]} {x["y"]} {x["z"]} {x.get("i", "")}'
    if 'pos' in x: return x['pos']
    if 'id' in x and 'Slot' not in x: return x['id']
    return x['Name'] + x.get('Objective', '') if 'Name' in x else i


def leaves(v, path=''):
    if isinstance(v, dict):
        for k, x in v.items(): yield from leaves(x, f'{path}.{k}')
        if not v: yield path, '{}'
    elif isinstance(v, list) and v and any(isinstance(x, (dict, list)) for x in v):
        for i, x in enumerate(v): yield from leaves(x, f'{path}[{name_of(x, i)}]')
    else: yield path, sorted(v) if 'recipeBook' in path and isinstance(v, list) else v


# When things were saved, and the light: Flint keeps its own and has vanilla light the world anew.
LIGHT = ('.isLightOn', '.flint:light', 'Light')


def compare_files(a, b, title, but=()):
    seen = collections.OrderedDict()
    for key in list(a) + [k for k in b if k not in a]:
        if key not in a or key not in b:
            seen.setdefault(f'{"only vanilla" if key in a else "only Flint"} has {key.split(" ")[0]}: {str((a.get(key) or b.get(key))())[:100]}', []).append(key)
            continue
        va, vb = dict(leaves(a[key]())), dict(leaves(b[key]()))
        for p in list(va) + [p for p in vb if p not in va]:
            x, y = va.get(p), vb.get(p)
            if x == y or p.endswith(('.LastUpdate', '.LastPlayed', '.keepPacked') + tuple(but)): continue
            short = re.sub(r'\[[^][]*\]', '[]', p)
            if isinstance(x, tuple) and isinstance(y, tuple) and len(x[1]) == len(y[1]):
                n = [i for i in range(len(x[1])) if x[1][i] != y[1][i]]
                x, y = f'{len(n)} of {len(x[1])}, {n[0]}: {x[1][n[0]]}', y[1][n[0]]
            seen.setdefault(f'{key.split(" ")[0]} {short}: {str(x)[:90]} / {str(y)[:90]}', []).append(key.split(' ', 1)[-1] + p)
    print(f'== {title}: {len(a)} pieces, {len(seen)} kinds of difference')
    for what, who in seen.items(): print(f'  {what}   ({len(who)}: {who[0][-60:]})')


def flat(v, path=''):
    if isinstance(v, dict):
        for k, x in v.items(): yield from flat(x, f'{path}.{k}')
        if not v: yield path, '{}'
    elif path.startswith('.recipeBook'): yield path, sorted(v) if isinstance(v, list) else v
    elif isinstance(v, list) and v and all(isinstance(x, dict) and ('id' in x and 'Slot' not in x) for x in v) and path.endswith(('attributes', 'modifiers', 'active_effects')):
        for x in v: yield from flat({k: y for k, y in x.items() if k != 'id'}, f'{path}.{x["id"]}')  # their order is a hash map's
    elif isinstance(v, list) and any(isinstance(x, (dict, list)) for x in v):
        for i, x in enumerate(v): yield from flat(x, f'{path}[{i}]')
    else: yield path, str(v)


def compare(a, b, title):
    seen = collections.OrderedDict()
    for key in list(a) + [k for k in b if k not in a]:
        va, vb = a.get(key), b.get(key)
        if va == vb: continue
        if va is None or vb is None:
            seen.setdefault(f'{key.split(" ")[0]} only {"after" if va is None else "before"}: {(va or vb)[:150]}', []).append(key)
            continue
        if ' data: ' not in va or ' data: ' not in vb:
            seen.setdefault(f'{key}: {va[:200]!r} / {vb[:200]!r}', []).append(key)
            continue
        fa, fb = (dict(flat(snbt(data(v)))) for v in (va, vb))
        name = key if not key.startswith('entity') else (re.findall(r'"is_(\w+)"', va) or [va.split(' has the')[0]])[0]
        for p in list(fa) + [p for p in fb if p not in fa]:
            if fa.get(p) != fb.get(p):
                seen.setdefault(f'{re.sub(r"\[\d+\]", "[]", p)}: {str(fa.get(p))[:70]} / {str(fb.get(p))[:70]}', []).append(name)
    print(f'== {title}: {len(a)} things, {len(seen)} kinds of difference')
    for what, who in seen.items(): print(f'  {what}   ({len(who)}: {", ".join(dict.fromkeys(who))[:100]})')


def main():
    work, vanilla, flint, reports = sys.argv[1:]
    packets = json.load(open(f'{reports}/packets.json'))['play']
    Bot.names = {v['protocol_id']: k.removeprefix('minecraft:') for k, v in packets['clientbound'].items()}
    registries = json.load(open(f'{reports}/registries.json'))
    for reg, v in registries.items(): Bot.kinds[reg.removeprefix('minecraft:')] = {e['protocol_id']: n for n, e in v['entries'].items()}
    rules = sorted(n.removeprefix('minecraft:') for n in registries['minecraft:game_rule']['entries'])
    all_ = entities(reports)
    first, keep = f'{work}/first', int(os.environ.get('KEEP', 0))
    if not keep:
        shutil.rmtree(first, ignore_errors=True)
        make(first, os.environ.get('FIRST', 'vanilla'), vanilla, flint, reports, all_)

    def visit(kind, name, start, where):
        shutil.rmtree(f'{work}/{name}', ignore_errors=True)
        os.makedirs(f'{work}/{name}')
        shutil.copytree(f'{start}/world', f'{work}/{name}/world', ignore=shutil.ignore_patterns('session.lock'))
        s = Server(kind, f'{work}/{name}', where)
        said = look(s, len(all_), rules)
        s.stop()
        json.dump(said, open(f'{work}/{name}.json', 'w'))

    flints = threading.Thread(target=visit, args=('flint', 'flint', first, flint))
    if keep < 3: flints.start()
    if keep < 2:
        visit('vanilla', 'own', first, vanilla)
        visit('vanilla', 'own2', f'{work}/own', vanilla)
    if keep < 3:
        flints.join()
        visit('vanilla', 'back', f'{work}/flint', vanilla)
    said = {n: json.load(open(f'{work}/{n}.json')) for n in ('own', 'own2', 'flint', 'back')}
    compare(said['own'], said['flint'], "a vanilla world in vanilla / in Flint")
    compare(said['own2'], said['back'], 'opened twice by vanilla / by Flint, then vanilla')
    compare_files(saved(f'{work}/own'), saved(f'{work}/flint'), 'saved by vanilla / by Flint', LIGHT + ('.Y',))
    compare_files(saved(f'{work}/own2'), saved(f'{work}/back'), 'saved by vanilla after vanilla / after Flint')


def make(first, kind, vanilla, flint, reports, all_):
    pack = f'{first}/world/datapacks/all'
    os.makedirs(f'{pack}/data/all/function')
    json.dump({'pack': {'description': 'x', 'min_format': 1, 'max_format': 999}}, open(f'{pack}/pack.mcmeta', 'w'))
    blocks = json.load(open(f'{reports}/blocks.json'))
    states = [f'{b}[{",".join(f"{k}={v}" for k, v in st.get("properties", {}).items())}]' for b, e in blocks.items() for st in e['states']]
    with open(f'{pack}/data/all/function/states.mcfunction', 'w') as f:
        for i, st in enumerate(states): f.write(f'setblock {i % 32} {i // 1024 - 50} {i // 32 % 32 - 64} {st} strict\n')
    s = Server(kind, first, flint if kind == 'flint' else vanilla)
    x, z = area(len(all_))
    s.cmd('gamerule spawn_mobs false')
    s.cmd(f'forceload add 0 0 {x * 16 - 1} {z * 16 - 1}')
    s.cmd(f'forceload add 0 -64 {x * 16 - 1} -1')
    for d in ('the_nether', 'the_end'): s.cmd(f'execute in {d} run forceload add -64 -64 63 63')
    s.join()

    def do(c):
        said = s.cmd(c)
        if '<--[HERE]' in said or 'rror' in said or said.startswith(('Unable', 'No ', 'Unknown', 'Invalid', 'Could not')): print('  not done:', c[:160], '->', said[-200:])
    for i, (b, d) in enumerate(BLOCKS): do(f'setblock {i % 40 * 3 + 2} -60 {-8 - i // 40 * 8} {b}{{{d}}}')
    for i, (n, d) in enumerate(all_): do('summon {} {} {} {} {}'.format(n, spot(i)[0], -60, spot(i)[1], d))
    for c in LEVEL: do(c)
    lived = int(os.environ.get('LIVED', 0))
    if lived:
        for c in VILLAGE: do(c)
        s.cmd('tick unfreeze')
        for c in TRIPS:
            do(c)
            s.pump(1.5)
        s.cmd('tick freeze')
        s.cmd(f'tick step {lived}')
        s.cmd('tick rate 200')
        s.pump(lived / 150 + 2)
        s.cmd('tick rate 20')
    else:
        s.cmd('tick step 45')
        s.pump(4)
    do('gamerule max_command_sequence_length 1000000')
    do('function all:states')
    for i, b in enumerate(SOON): do(f'setblock {i * 4 + 2} -20 -24 {b}')
    s.stop()


if __name__ == '__main__':
    main()
