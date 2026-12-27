#!/usr/bin/env python3
"""A world stopped in the middle of everything goes on: like in vanilla?

  go_on.py WORK_DIR VANILLA_DIR FLINT_BINARY REPORTS

A vanilla server builds machines, puts creatures and things with clocks of their own into a flat world, sets timers of every
kind going (functions, boss bars, borders, weather) and is stopped in the middle of it. Then vanilla, vanilla once more and
Flint each open a copy, let it go on to the same tick (ON=200 after the stop) and save. Told is what is saved in another way
by Flint, but for what comes out differently from one vanilla to the next. KEEP=1 uses the first world again. Under a minute.
PLAYER=1: a player rides through it all, beside machines that want one, is there when it stops, and comes back. Before the
second stop things are on the cursor, a pearl is in the air, and somebody else has gone to bed.
"""
import json
import os
import re
import shutil
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import world_swap as ws

ws.PORTS = {'vanilla': (28460, 28461), 'again': (28462, 28463), 'flint': (28465, 28466)}
OURS = 4242  # (the first number of the UUIDs given here)
W = 12  # (cells to a row, eight blocks apart)


# Machines: commands with places from the corner of their cell, `~x ~y ~z`.
def ring(delay):
    """A pulse that runs round and round."""
    out = [f'setblock ~{x} ~ ~{z} redstone_wire' for x, z in ((0, 0), (4, 0), (4, 4), (0, 4))]
    for x, z, f in ((2, 0, 'west'), (4, 2, 'north'), (2, 4, 'east'), (0, 2, 'south')):
        out.append(f'setblock ~{x} ~ ~{z} repeater[facing={f},delay={delay}]')
        for a, b in (((x - 1, z), (x + 1, z)) if f in ('west', 'east') else ((x, z - 1), (x, z + 1))):
            out.append(f'setblock ~{a} ~ ~{b} redstone_wire')
    return out + ['setblock ~5 ~ ~0 redstone_block', 'setblock ~5 ~ ~0 air']


STONE = 'item:{id:"stone"},count:1'
MACHINES = {
    'furnace': ['setblock ~ ~ ~ furnace{Items:[{Slot:0b,id:raw_iron,count:9},{Slot:1b,id:coal,count:2}]}', 'setblock ~2 ~ ~ blast_furnace{Items:[{Slot:0b,id:raw_iron,count:9},{Slot:1b,id:stick,count:9}]}',
                'setblock ~4 ~ ~ smoker{Items:[{Slot:0b,id:beef,count:9},{Slot:1b,id:lava_bucket,count:1}]}', 'setblock ~ ~ ~2 furnace{Items:[{Slot:0b,id:raw_gold,count:1}],lit_time_remaining:30s,lit_total_time:1600s,cooking_time_spent:20s,cooking_total_time:200s}'],
    'brewing': ['setblock ~ ~ ~ brewing_stand{Items:[{Slot:0b,id:potion,count:1,components:{potion_contents:{potion:water}}},{Slot:3b,id:nether_wart,count:4},{Slot:4b,id:blaze_powder,count:2}]}',
                'setblock ~2 ~ ~ campfire{Items:[{Slot:0b,id:beef,count:1},{Slot:2b,id:kelp,count:1}],CookingTimes:[I;400,0,590,0],CookingTotalTimes:[I;600,0,600,0]}'],
    'hoppers': ['setblock ~ ~2 ~ chest{Items:[{Slot:0b,id:stone,count:64},{Slot:5b,id:apple,count:64}]}', 'setblock ~ ~1 ~ hopper[facing=down]', 'setblock ~ ~ ~ hopper[facing=east]', 'setblock ~1 ~ ~ hopper[facing=east]', 'setblock ~2 ~ ~ chest', 'setblock ~2 ~ ~1 comparator[facing=north]', 'setblock ~2 ~ ~2 redstone_wire'],
    'ring 1': ring(1), 'ring 3': ring(3),
    'comparator clock': ['setblock ~ ~ ~ comparator[facing=west,mode=subtract]', 'setblock ~1 ~ ~ redstone_wire', 'setblock ~1 ~ ~1 redstone_wire', 'setblock ~ ~ ~1 redstone_wire', 'setblock ~-1 ~ ~ redstone_block'],
    'observers': ['setblock ~ ~ ~ observer[facing=east]', 'setblock ~1 ~ ~ observer[facing=west]', 'setblock ~-1 ~ ~ redstone_lamp', 'setblock ~2 ~ ~ note_block'],
    'torches': ['setblock ~ ~ ~ stone', 'setblock ~1 ~ ~ redstone_wall_torch[facing=east]', 'setblock ~1 ~1 ~ stone', 'setblock ~ ~1 ~ redstone_wire', 'setblock ~4 ~ ~ stone', 'setblock ~5 ~ ~ redstone_wall_torch[facing=east]', 'setblock ~6 ~ ~ redstone_wire'],
    'lamp': ['setblock ~ ~ ~ redstone_lamp', 'setblock ~ ~1 ~ redstone_block', 'LATE setblock ~ ~1 ~ air', 'setblock ~2 ~ ~ copper_bulb', 'LATE setblock ~2 ~1 ~ redstone_block'],
    'pistons': ['setblock ~ ~ ~ piston[facing=east]', 'setblock ~1 ~ ~ stone', 'setblock ~2 ~ ~ chiseled_stone_bricks', 'LATE setblock ~ ~1 ~ redstone_block', 'setblock ~ ~ ~3 sticky_piston[facing=east]', 'setblock ~1 ~ ~3 slime_block', 'setblock ~1 ~1 ~3 stone', 'setblock ~ ~1 ~3 redstone_block', 'LATE setblock ~ ~1 ~3 air'],
    'buttons': ['setblock ~ ~ ~ stone', 'LATE setblock ~ ~1 ~ stone_button[face=floor,powered=false]', 'LATE setblock ~2 ~ ~ target[power=9]', 'setblock ~4 ~ ~ stone_pressure_plate', 'setblock ~4 ~ ~3 light_weighted_pressure_plate', 'summon item ~4.5 ~0.1 ~3.5 {Item:{id:stone,count:5},Age:5950s,UUID:%}', 'setblock ~ ~ ~4 oak_pressure_plate', 'summon item ~0.5 ~0.1 ~4.5 {Item:{id:stone,count:5},UUID:%}'],
    'water': ['LATE setblock ~3 ~ ~3 water', 'setblock ~5 ~ ~3 torch', 'setblock ~3 ~ ~5 oak_sign'], 'lava': ['LATE setblock ~3 ~ ~3 lava'], 'water falls': ['setblock ~3 ~25 ~3 stone', 'LATE setblock ~3 ~26 ~3 water'],
    'stone': ['setblock ~ ~ ~ glass', 'setblock ~ ~ ~2 glass', 'LATE setblock ~1 ~ ~ lava', 'LATE setblock ~3 ~ ~ water'],
    'falls': ['LATE setblock ~ ~40 ~ sand', 'LATE setblock ~2 ~30 ~ anvil[facing=east]', 'LATE setblock ~4 ~35 ~ red_concrete_powder', 'setblock ~4 ~ ~ water', 'LATE setblock ~ ~30 ~3 dragon_egg', 'LATE setblock ~2 ~20 ~3 scaffolding[bottom=true,distance=7]', 'LATE setblock ~4 ~50 ~3 gravel'],
    'dripstone': ['setblock ~ ~15 ~ dripstone_block', 'setblock ~ ~14 ~ pointed_dripstone[vertical_direction=down]', 'LATE setblock ~ ~15 ~ air'],
    'leaves': ['setblock ~ ~ ~ oak_log', *(f'setblock ~{x} ~ ~ oak_leaves[distance={x}]' for x in range(1, 6)), 'LATE setblock ~ ~ ~ air'],
    'plants': ['setblock ~ ~-1 ~ dirt', 'setblock ~ ~ ~ bamboo', 'setblock ~ ~1 ~ bamboo', 'LATE setblock ~ ~-1 ~ stone', 'setblock ~2 ~-1 ~ sand', 'setblock ~2 ~ ~ cactus', 'setblock ~2 ~1 ~ cactus', 'LATE setblock ~3 ~ ~ stone', 'LATE setblock ~5 ~ ~ kelp', 'LATE setblock ~5 ~ ~3 tube_coral', 'LATE setblock ~3 ~ ~3 fire_coral_block'],
    'sculk': ['setblock ~ ~ ~ sculk_sensor', 'LATE setblock ~3 ~ ~ stone', 'setblock ~ ~ ~4 calibrated_sculk_sensor', 'setblock ~5 ~ ~5 sculk_shrieker[can_summon=true]'],
    'hatching': ['setblock ~ ~ ~ sniffer_egg', 'setblock ~2 ~-1 ~ water', 'setblock ~2 ~ ~ frogspawn', 'setblock ~4 ~ ~ dried_ghast[hydration=2]', 'setblock ~4 ~ ~2 water'],
    'composter': ['setblock ~ ~ ~ composter[level=7]', 'setblock ~2 ~ ~ composter[level=6]', 'setblock ~2 ~1 ~ hopper{Items:[{Slot:0b,id:cake,count:3}]}', 'setblock ~2 ~-1 ~ hopper[facing=down]'],
    'jukebox': ['setblock ~ ~ ~ jukebox[has_record=true]{RecordItem:{id:music_disc_13,count:1},ticks_since_song_started:3500L}', 'setblock ~1 ~ ~ redstone_wire', 'setblock ~3 ~ ~ bell', 'setblock ~5 ~ ~ jukebox[has_record=true]{RecordItem:{id:music_disc_cat,count:1},ticks_since_song_started:50L}'],
    'crafter': ['setblock ~ ~ ~ crafter[orientation=north_up]{Items:[{Slot:0b,id:oak_log,count:9}]}', 'setblock ~2 ~ ~ dispenser[facing=up]{Items:[{Slot:0b,id:stone,count:9}]}', 'setblock ~4 ~ ~ dropper[facing=up]{Items:[{Slot:0b,id:stone,count:9}]}', *(f'LATE setblock ~{x} ~1 ~ redstone_block' for x in (0,)), 'LATE setblock ~2 ~ ~1 redstone_block', 'LATE setblock ~4 ~ ~1 redstone_block'],
    'commands': ['setblock ~ ~ ~ repeating_command_block[facing=east]{auto:1b,Command:"scoreboard players add #rep go 1"}', 'setblock ~1 ~ ~ chain_command_block[facing=east,conditional=true]{auto:1b,Command:"scoreboard players add #chain go 1"}', 'setblock ~2 ~ ~ chain_command_block[facing=east]{auto:1b,Command:"execute if score #rep go matches 100.. run setblock ~ ~2 ~ gold_block"}',
                 'LATE setblock ~ ~ ~3 command_block{auto:1b,Command:"scoreboard players add #once go 1"}', 'setblock ~3 ~ ~3 repeating_command_block{Command:"scoreboard players add #wired go 1"}', 'setblock ~4 ~ ~3 lever[face=floor,powered=true]'],
    'gateway': ['setblock ~ ~ ~ end_gateway{Age:900L,ExactTeleport:1b,exit_portal:[I;5,60,5]}', 'setblock ~3 ~ ~ beacon', 'setblock ~5 ~ ~ conduit', 'setblock ~ ~ ~4 daylight_detector', 'setblock ~1 ~ ~4 redstone_wire', 'setblock ~5 ~ ~4 respawn_anchor[charges=2]'],
    'dripleaf': ['setblock ~ ~-1 ~ clay', 'setblock ~ ~ ~ big_dripleaf', 'summon pig ~0.5 ~1 ~0.5 {NoAI:1b,UUID:%}', 'setblock ~3 ~ ~ tripwire_hook[facing=east,attached=true]', 'setblock ~4 ~ ~ tripwire[attached=true]', 'setblock ~5 ~ ~ tripwire_hook[facing=west,attached=true]', 'setblock ~2 ~ ~ stone', 'setblock ~6 ~ ~ stone', 'LATE summon armor_stand ~4.5 ~ ~0.5 {UUID:%}'],
    'rails': [*(f'setblock ~{x} ~ ~{z} rail' for x in range(6) for z in range(6) if x in (0, 5) or z in (0, 5)), 'setblock ~2 ~ ~0 powered_rail[shape=east_west]', 'setblock ~2 ~-1 ~0 redstone_block', 'setblock ~3 ~ ~5 powered_rail[shape=east_west]', 'setblock ~3 ~-1 ~5 redstone_block', 'setblock ~5 ~ ~3 detector_rail[shape=north_south]',
              'summon minecart ~3.5 ~0.1 ~0.5 {Motion:[0.4d,0d,0d],UUID:%}'],
    'cart': ['setblock ~ ~ ~ rail[shape=east_west]', 'summon hopper_minecart ~0.5 ~0.1 ~0.5 {UUID:%}', 'setblock ~ ~2 ~ stone', 'setblock ~ ~1 ~ chest{Items:[{Slot:0b,id:stone,count:64}]}', 'setblock ~3 ~ ~ rail[shape=east_west]', 'summon furnace_minecart ~3.5 ~0.1 ~0.5 {Fuel:90s,PushX:0.0d,UUID:%}', 'setblock ~3 ~ ~4 rail[shape=east_west]', 'summon tnt_minecart ~3.5 ~0.1 ~4.5 {fuse:3000,UUID:%}'],
    'stream': [*(f'setblock ~{x} ~ ~{z} glass' for x in range(7) for z in (0, 2)), 'setblock ~6 ~ ~1 glass', 'setblock ~ ~ ~1 water', 'summon item ~1.5 ~0.2 ~1.5 {Item:{id:diamond,count:5},UUID:%}', 'summon oak_boat ~2.5 ~3 ~5.5 {UUID:%}'],
    'spawner': ['setblock ~ ~ ~ spawner{Delay:77s,SpawnData:{entity:{id:pig}}}', 'setblock ~2 ~ ~ beehive[honey_level=5]{bees:[{entity_data:{id:bee},min_ticks_in_hive:6000,ticks_in_hive:5}]}', 'setblock ~4 ~ ~ creaking_heart[natural=true]', 'setblock ~4 ~ ~3 trial_spawner', 'setblock ~2 ~ ~3 vault', 'setblock ~ ~ ~3 enchanting_table', 'setblock ~ ~ ~5 lectern[has_book=true]{Book:{id:written_book,count:1,components:{written_book_content:{title:t,author:a,pages:[a,b,c]}}},Page:1}', 'setblock ~ ~ ~6 comparator[facing=north]'],
}
# Creatures and things with clocks of their own.
CREATURES = '''
pig {NoAI:1b,active_effects:[{id:speed,duration:90,amplifier:1b},{id:poison,duration:120},{id:regeneration,duration:300,amplifier:2b},{id:absorption,duration:150,amplifier:3b}]}
pig {NoAI:1b,active_effects:[{id:speed,duration:60,amplifier:3b,hidden_effect:{id:speed,duration:400,amplifier:1b}},{id:wither,duration:100},{id:health_boost,duration:-1,amplifier:2b},{id:glowing,duration:100}]}
pig {NoAI:1b,Age:-150} | pig {NoAI:1b,InLove:120} | pig {NoAI:1b,Fire:80s} | pig {NoAI:1b,TicksFrozen:139,Air:20s} | pig {NoAI:1b,HurtTime:9s,Health:1f} | pig {NoAI:1b,PortalCooldown:200} | pig {NoAI:1b,Health:0f,DeathTime:-150s}
pig {NoAI:1b,NoGravity:1b,Motion:[0.1d,0.2d,0d]} | cow {NoAI:1b,Age:300} | tadpole {NoAI:1b,Age:23900} | sheep {NoAI:1b,Sheared:1b,Age:-30} | chicken {NoAI:1b,EggLayTime:70} | chicken {NoAI:1b,EggLayTime:7000,Pos:[%Xd,-40d,%Zd]}
zombie_villager {NoAI:1b,ConversionTime:120} | piglin {NoAI:1b,TimeInOverworld:200} | hoglin {NoAI:1b,TimeInOverworld:200} | zombie {NoAI:1b,DrownedConversionTime:90,InWaterTime:-1} | skeleton {NoAI:1b,StrayConversionTime:90}
creeper {NoAI:1b,Fuse:30s} | wither {NoAI:1b,Invul:150} | vex {NoAI:1b,life_ticks:100,NoGravity:1b} | wandering_trader {NoAI:1b,DespawnDelay:130} | villager {NoAI:1b,Age:-90,VillagerData:{type:plains,profession:farmer,level:2},Xp:12}
allay {NoAI:1b,DuplicationCooldown:90L} | bee {NoAI:1b,AngerTime:90,NoGravity:1b} | wolf {NoAI:1b,AngerTime:90} | enderman {NoAI:1b,carriedBlockState:{id:stone}} | pufferfish {NoAI:1b,PuffState:2} | copper_golem {NoAI:1b} | fox {NoAI:1b,Sleeping:1b} | camel {NoAI:1b,LastPoseTick:-50L}
goat {NoAI:1b} | sniffer {NoAI:1b} | warden {NoAI:1b} | shulker {NoAI:1b,Peek:30b} | snow_golem {NoAI:1b} | iron_golem {NoAI:1b} | horse {NoAI:1b,Tame:1b,Temper:5} | slime {NoAI:1b,Size:2} | phantom {NoAI:1b,NoGravity:1b} | strider {NoAI:1b} | turtle {NoAI:1b,has_egg:1b}
armor_stand {Pos:[%Xd,-20d,%Zd]} | armor_stand {Fire:60s} | mannequin {Pos:[%Xd,-20d,%Zd]} | item {Item:{id:stone,count:3},Age:5850s} | item {Item:{id:stone,count:3},PickupDelay:90s,Age:-1000s} | item {Item:{id:stone,count:3},Age:-32768s,Pos:[%Xd,-10d,%Zd]} | experience_orb {Value:7s,Age:5850s} | experience_orb {Value:7s,Count:3}
item {Item:{id:stone,count:3},Fire:300s} | item {Item:{id:netherite_ingot,count:3},Motion:[0.3d,0.9d,0.1d]} | falling_block {BlockState:{id:sand},Pos:[%Xd,90d,%Zd]} | falling_block {BlockState:{id:anvil},NoGravity:1b,Time:480} | tnt {fuse:9000s,Motion:[0.02d,0.9d,0d]} | tnt {fuse:3000s,Pos:[%Xd,60d,%Zd]}
area_effect_cloud {Duration:9000,Radius:3f,RadiusPerTick:-0.01f,WaitTime:60,potion_contents:{potion:healing}} | area_effect_cloud {Duration:100,Radius:1f} | area_effect_cloud {Duration:9000,Radius:2f,ReapplicationDelay:10,potion_contents:{custom_effects:[{id:speed,duration:400}]}}
arrow {inGround:1b,life:1100s,inBlockState:{id:stone},Pos:[%Xd,-60d,%Zd]} | arrow {Pos:[%Xd,80d,%Zd],Motion:[0.2d,1d,0d]} | trident {Pos:[%Xd,80d,%Zd],Motion:[0.1d,0d,0.1d]} | snowball {Pos:[%Xd,90d,%Zd],Motion:[0d,2d,0.1d]} | ender_pearl {Pos:[%Xd,90d,%Zd],Motion:[0d,2.5d,0.1d]}
fireball {Pos:[%Xd,30d,%Zd],acceleration_power:0.002d,Motion:[0d,0.05d,0d]} | shulker_bullet {Pos:[%Xd,30d,%Zd],Steps:5} | firework_rocket {LifeTime:3000,Life:5,Pos:[%Xd,-20d,%Zd],FireworksItem:{id:firework_rocket,count:1}} | eye_of_ender {NoGravity:1b} | evoker_fangs {Warmup:90} | ominous_item_spawner {item:{id:stone,count:1},spawn_item_after_ticks:120L,Pos:[%Xd,-40d,%Zd]}
interaction {} | marker {} | block_display {block_state:{id:stone},start_interpolation:0,interpolation_duration:400} | text_display {text:a} | end_crystal {} | leash_knot {} | item_frame {Facing:1b,Item:{id:clock,count:1}} | oak_boat {Pos:[%Xd,-30d,%Zd]} | minecart {Pos:[%Xd,-30d,%Zd]} | command_block_minecart {Command:"scoreboard players add #cart go 1"}
lightning_bolt {} | experience_bottle {Pos:[%Xd,90d,%Zd],Motion:[0d,2.5d,0d]} | wind_charge {Pos:[%Xd,30d,%Zd],Motion:[0d,0.01d,0d]} | dragon_fireball {Pos:[%Xd,30d,%Zd]} | oak_chest_boat {Items:[{Slot:1b,id:stone,count:1}]} | parrot {NoAI:1b} | bat {NoAI:1b} | squid {NoAI:1b} | glow_squid {NoAI:1b,DarkTicksRemaining:90}
'''
TIMERS = [
    'schedule function go:a 60t', 'schedule function go:a 90t append', 'schedule function go:a 150t append', 'schedule function go:b 1d', 'schedule function #go:both 120t', 'schedule function go:chain 5t', 'schedule function go:gone 100t', 'schedule clear go:gone',
    'bossbar add go:b "Boss"', 'bossbar set go:b value 33', 'worldborder set 5000', 'worldborder set 4000 30s', 'weather thunder 130t', 'time set 12500', 'difficulty hard', 'random value 0..1000 go:seq', 'random reset go:own 77 true false', 'random value 0..1000 go:own',
    'data merge storage go:s {x:1b,list:[1,2,3]}', 'scoreboard objectives add trig trigger', 'scoreboard players enable Ann trig', 'team add red', 'team join red Ann', 'gamerule max_entity_cramming 3', 'gamerule max_command_forks 500', 'execute in the_nether run setblock 8 100 8 sand', 'execute in the_end run setblock 8 100 8 sand',
    'execute in the_nether run summon item 20 100 20 {Item:{id:stone,count:1},NoGravity:1b,Age:5900s,UUID:%}', 'execute in the_end run summon pig 20 100 20 {NoAI:1b,NoGravity:1b,Age:-100,UUID:%}',
]
PLAYED = '''
setblock ~6 ~ ~ spawner{Delay:77s,SpawnCount:2s,MaxNearbyEntities:3s,SpawnData:{entity:{id:pig,NoAI:1b}}}
setblock ~6 ~ ~5 trial_spawner{required_player_range:20,target_cooldown_length:150,normal_config:{total_mobs:2f,simultaneous_mobs:1f,ticks_between_spawn:30,spawn_range:2,spawn_potentials:[{weight:1,data:{entity:{id:pig,NoAI:1b}}}]}}
setblock ~6 ~ ~9 vault{config:{key_item:{id:trial_key,count:1}}}
setblock ~-3 ~ ~3 sculk_shrieker[can_summon=true]
fill ~-2 ~-1 ~7 ~ ~-1 ~9 iron_block
setblock ~-1 ~ ~8 beacon{primary_effect:speed}
summon horse ~ ~ ~ {NoAI:1b,Tame:1b,Tags:[mount],equipment:{saddle:{id:saddle,count:1}},UUID:%}
summon parrot ~1 ~ ~ {NoAI:1b,Tags:[bird],UUID:%}
summon wolf ~2 ~ ~ {NoAI:1b,Tags:[pet],Sitting:1b,UUID:%}
data modify entity @n[tag=pet] Owner set from entity P0 UUID
effect give P0 regeneration 40 1
effect give P0 absorption 60 2
effect give P0 speed 9 3
effect give P0 speed 50 1
effect give P0 trial_omen infinite
experience add P0 345
give P0 stone 70
give P0 iron_sword[damage=9,enchantments={sharpness:2}]
item replace entity P0 armor.chest with elytra[damage=40]
item replace entity P0 weapon.offhand with shield
item replace entity P0 enderchest.3 with bundle[bundle_contents=[{id:apple,count:3}]]
item replace entity P0 player.cursor with egg 3
item replace entity P0 player.crafting.2 with oak_log 3
spawnpoint P0 ~ ~ ~ 90 10
recipe give P0 chest
advancement grant P0 only story/root
advancement grant P0 only adventure/kill_all_mobs zombie
attribute P0 scale base set 1.1
attribute P0 max_health modifier add a:b 4 add_value
tag P0 add x
gamemode adventure P0
gamemode survival P0
damage P0 3 generic
ride P0 mount @n[tag=mount]
bossbar set go:b players P0
title P0 times 5 6 7
summon ender_pearl ~ ~60 ~ {Motion:[0d,2.5d,0.1d],Tags:[pearl],UUID:%}
data modify entity @n[tag=pearl] Owner set from entity P0 UUID
'''.strip().split('\n')
# What they are at when the next stop comes, for all three.
LEAVING = '''
time set midnight
kill @e[type=item]
setblock ~ ~ ~14 red_bed[part=foot,facing=south]
setblock ~ ~ ~15 red_bed[part=head,facing=south]
tp P0 ~ ~ ~
tp P1 ~2 ~ ~14
item replace entity P0 player.cursor with egg 5
item replace entity P0 player.crafting.1 with oak_log 4
item replace entity P1 player.cursor with stick 7
item replace entity P1 weapon.mainhand with apple 7
ride P0 mount @n[tag=mount]
summon ender_pearl ~ ~60 ~ {Motion:[0d,2.5d,0.1d],Tags:[pearl],UUID:%}
data modify entity @n[tag=pearl] Owner set from entity P0 UUID
'''.strip().split('\n')
SEEN = range(1, 9)  # (the first ticks after the start: who is there already?)
FUNCTIONS = {'tick': 'scoreboard players add #tick go 1\nscoreboard players add #n go 1\n' + '\n'.join(f'execute if score #n go matches {n} store result score #seen{n} go if entity @e' for n in SEEN),
             'load': 'scoreboard objectives add go dummy\nscoreboard players add #load go 1\nscoreboard players set #n go 0\nexecute store result score #things go if entity @e\n'
                     'execute store success score #block go if block 1 -61 1 grass_block\nexecute store success score #data go if data block 1 -60 1 id\nexecute in the_nether store success score #below go if block 8 0 8 bedrock',
             'a': 'scoreboard players add #a go 1\nexecute store result score #a_at go run time query gametime', 'b': 'say no',
             'gone': 'scoreboard players set #gone go 1', 'chain': 'scoreboard players add #chained go 1\nexecute if score #chained go matches ..30 run schedule function go:chain 7t', 'roll': 'execute store result score #roll go run random value 0..1000 go:seq'}


class Scene:
    """The commands that build it all, each thing with a UUID that is known."""

    def __init__(self):
        self.now, self.late, self.who, self.what = [], [], 0, {}
        for i, (name, lines) in enumerate(MACHINES.items()):
            x, z = i % W * 8 + 1, i // W * 9 + 1
            self.what[x // 8, z // 9] = name
            for c in lines:
                late, c = c.startswith('LATE '), c.removeprefix('LATE ')
                (self.late if late else self.now).append(self.named(re.sub(r'~(-?[\d.]*)', lambda m: '~' + m[1], c), name, x, z))
        self.rows = len(MACHINES) // W + 1
        for i, c in enumerate(x.strip() for line in CREATURES.strip().split('\n') for x in line.split(' | ')):
            kind, data = c.split(' ', 1)
            x, z = i % 24 * 4 + 2.5, self.rows * 9 + 6.5 + i // 24 * 5
            high = re.search(r',?Pos:\[%Xd,(-?\d+)d,%Zd\]', data)
            data = data.replace(high[0], '').replace('{,', '{') if high else data
            self.now.append(self.named(f'summon {kind} {x} {high[1] if high else -60} {z} {data[:-1]}{"," * (data != "{}")}UUID:%}}', kind, None, None))
        self.now += [self.named(c, c, None, None) for c in TIMERS]
        self.far = self.rows * 9 + 6 + (i // 24 + 1) * 5
        self.near = f'8.5 -60 {self.far + 5.5}'
        self.played, self.leaving = ([self.named(f'execute positioned {self.near} run {c}', c, None, None) for c in x] for x in (PLAYED, LEAVING))

    def named(self, c, what, x, z):
        if x is not None:
            c = f'execute positioned {x} -60 {z} run {c}'
        while '%' in c:
            self.who += 1
            self.what[self.who] = what
            c = c.replace('%', f'[I;{OURS},0,0,{self.who}]', 1)
        return c


USUAL = {'minecraft:air', 'minecraft:plains', 'minecraft:bedrock', 'minecraft:dirt', 'minecraft:grass_block snowy=false'}


def flat(v, path=''):
    """Every value that is saved, by its place; those without a name of their own by their kind and order."""
    if isinstance(v, dict):
        for k, x in v.items():
            yield from flat(x, f'{path}.{k}')
        if not v:
            yield path, '{}'
    elif isinstance(v, list) and any(isinstance(x, (dict, list)) for x in v):
        seen = {}
        for i, x in enumerate(v):
            n = ws.name_of(x, i)
            if isinstance(n, tuple) and n[1][0] == OURS:
                n = f'#{n[1][3]}'
            elif isinstance(n, tuple) and len(n[1]) == 4:
                n = x.get('id', '?')
            seen[n] = k = seen.get(n, 0) + 1
            yield from flat(x, f'{path}[{n}{f"~{k}" if k > 1 else ""}]')
    elif isinstance(v, tuple) and len(v) == 2 and isinstance(v[1], tuple) and len(v[1]) > 60:
        if v[1].count(v[1][0]) == len(v[1]):
            return
        for i, x in enumerate(v[1]):  # (blocks: only what is not usual)
            if x not in USUAL:
                yield f'{path}@{i % 16},{i // 256},{i // 16 % 16}', x
    else:
        yield path, v


SKIP = ws.LIGHT + ('.DataVersion', '.Heightmaps', '.LastUpdate', '.LastPlayed', '.keepPacked', '.InhabitedTime', '.ServerBrands', '.WasModded', '.seed')


def finished(files):
    """The land that is whole. (At the edge of what a player sees some of it is only begun.)"""
    return {key.split(' ', 1)[1] for key, read in files.items() if key.startswith('region ') and read().get('status') == 'minecraft:full'}


def all_of(folders):
    files = [ws.saved(f) for f in folders]
    whole = set.intersection(*map(finished, files))
    return [values({k: v for k, v in f.items() if '.mca ' not in k or k.split(' ', 1)[1] in whole}) for f in files]


def values(files):
    out = {}
    for key, read in files.items():
        if 'icon' not in key:
            for p, v in flat(read()):
                if not any(s in p for s in SKIP):
                    out[f'{key} {p}'] = v
    return out


def join(s, name='P0'):
    """A player comes, and says that they are still there until the server stops."""
    with ws.JOIN:
        ws.javabot.HOST, ws.javabot.PORT = '127.0.0.1', ws.PORTS[s.kind][0]
        bot = ws.Bot(name)

    def stay():
        try:
            while True:
                bot.pump(1)
        except (EOFError, OSError):
            pass
    threading.Thread(target=stay, daemon=True).start()
    time.sleep(1)
    return bot


def main():
    work, vanilla, flint, reports = sys.argv[1:]
    first, ticks, scene, player = f'{work}/first', int(os.environ.get('ON', 200)), Scene(), os.environ.get('PLAYER')
    if not os.environ.get('KEEP'):
        shutil.rmtree(first, ignore_errors=True)
        pack = f'{first}/world/datapacks/go/data'
        os.makedirs(f'{pack}/go/function')
        os.makedirs(f'{pack}/go/tags/function')
        os.makedirs(f'{pack}/minecraft/tags/function')
        json.dump({'pack': {'description': 'x', 'min_format': 1, 'max_format': 999}}, open(f'{first}/world/datapacks/go/pack.mcmeta', 'w'))
        for name, text in FUNCTIONS.items():
            open(f'{pack}/go/function/{name}.mcfunction', 'w').write(text)
        for tag in ('tick', 'load'):
            json.dump({'values': [f'go:{tag}']}, open(f'{pack}/minecraft/tags/function/{tag}.json', 'w'))
        json.dump({'values': ['go:a', 'go:roll']}, open(f'{pack}/go/tags/function/both.json', 'w'))
        s = ws.Server('vanilla', first, vanilla)
        for c in ('gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'gamerule fire_spread_radius_around_player 0', f'forceload add -16 -16 {W * 8 + 15} {scene.far + 32}',
                  *(f'execute in {d} run forceload add 0 0 31 31' for d in ('the_nether', 'the_end'))):
            s.cmd(c)
        time.sleep(1.5)
        s.cmd('tick step 5')
        time.sleep(.5)

        def do(c):
            said = s.cmd(c)
            if '<--[HERE]' in said or said.startswith(('Unable', 'No ', 'Unknown', 'Invalid', 'Could not', 'Failed', 'Expected')):
                print('  not done:', c[:160], '->', said[-160:])
        for c in scene.now:
            do(c)
        if player:
            join(s)
            s.cmd(f'tp P0 {scene.near}')
            for c in scene.played:
                do(c)
        s.cmd('tick step 40')
        time.sleep(2.5)
        for c in scene.late:
            do(c)
        s.cmd('tick step 1')
        time.sleep(.2)
        s.stop()

    def on(kind, name):
        shutil.rmtree(f'{work}/{name}', ignore_errors=True)
        os.makedirs(f'{work}/{name}')
        shutil.copytree(f'{first}/world', f'{work}/{name}/world', ignore=shutil.ignore_patterns('session.lock'))
        s = ws.Server(kind, f'{work}/{name}', flint if kind == 'flint' else vanilla)
        now = lambda: int(re.findall(r'-?\d+', s.cmd('time query gametime'))[-1])
        time.sleep(.5)
        begun[name] = now()
        if player:
            join(s)
            other = join(s, 'P1')
        s.cmd('tick rate 100')
        s.cmd(f'tick step {began + ticks - now()}')
        while now() < began + ticks:
            time.sleep(.1)
        asked = {n: re.search(r' has (-?\d+)', s.cmd(f'scoreboard players get #{n} go')) for n in ('things', 'block', 'data', 'below', *(f'seen{n}' for n in SEEN), 'a', 'chained', 'rep', 'chain', 'once', 'wired', 'cart', 'roll', 'a_at', 'gone')}
        said[name] = [now()] + [f'{n} {x and x[1]}' for n, x in asked.items()] + [s.cmd(c) for c in ('worldborder get', 'random value 0..1000 go:seq')]
        if player:
            for c in scene.leaving:
                s.cmd(c)
            time.sleep(.5)
            x, y, z = (int(float(v)) for v in scene.near.split())
            other.use_on(x, y, z + 14)
            time.sleep(.5)
            said[name].append(s.cmd('data get entity P1 SleepingX'))
        s.stop()

    began = ws.nbt(ws.gzip.open(f'{first}/world/level.dat').read())['Data']['Time']
    began = int(re.sub(r'\D', '', str(began)))
    begun, said = {}, {}
    runs = [threading.Thread(target=on, args=a) for a in (('vanilla', 'own'), ('again', 'again'), ('flint', 'flint'))]
    for r in runs:
        r.start()
    for r in runs:
        r.join()
    print('stopped at', began, 'first asked at', begun)
    for name in said:
        print(name, said[name])
    a, b, f = all_of([f'{work}/{n}' for n in ('own', 'again', 'flint')])
    kinds, chance = {}, 0
    for p in {**a, **b, **f}:
        if a.get(p) != b.get(p):
            chance += 1
        elif a.get(p) != f.get(p):
            key = re.sub(r'\d+', '0', re.sub(r'\[[^][]*\]|@.*', '[]', p.split(' ', 1)[-1] if '.mca' not in p else p.split('.mca ')[1].split(' ', 1)[1]))
            kinds.setdefault(key, []).append((p, a.get(p), f.get(p)))
    print(f'{len(a)} values, {chance} by chance, {sum(map(len, kinds.values()))} others on Flint, of {len(kinds)} kinds')
    for key, v in sorted(kinds.items()):
        print(f'== {key}: {len(v)}')
        for p, x, y in v[:int(os.environ.get("MANY", 4))]:
            who = ', '.join(f'{scene.what.get(int(n))}' for n in re.findall(r'\[#(\d+)\]', p))
            print(f'   {p[:150]}  {who}\n      V {str(x)[:150]}\n      F {str(y)[:150]}')


if __name__ == '__main__':
    main()
