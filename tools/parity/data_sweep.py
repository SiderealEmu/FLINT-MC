#!/usr/bin/env python3
"""Every field of every kind of data taken away and written wrongly, vanilla beside Flint.

  data_sweep.py VANILLA_RCON FLINT_RCON blocks|entities|items [-s SEED] [-r REPORTS] [KIND...]

Both servers: flat worlds, RCON (password "parity"), no players needed; the game should stand still (`tick freeze`) and
the chunk at 0 0 be force loaded. For every kind something with much data is made; then each field of it is taken away
and written in a dozen wrong ways, and after each command both are asked for all there is. Told is each difference once.

  blocks    45 kinds of blocks that keep data, by /setblock, /data and /clone (STEP=1: with a tick in between)
  entities  138 kinds, by /summon and /data; of what all have in common a part is tried on each (-s: another part;
            STEP=1: with a tick after each /summon)
  items     every item component, in /item and as data of a chest; the words of refusals are compared, too. REPORTS is
            the folder of vanilla's reports (registries.json, minecraft/components/item), N=130 looks at most a component

One to two minutes each. V is what vanilla says, F is Flint.
"""
import argparse
import collections
import glob
import json
import os
import random
import re
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import command_fuzz as cf
from still import mobs, things

IT = '{id:stone,count:3}'
def slots(n): return 'Items:[%s]'%','.join('{Slot:%db,id:%s,count:%d}'%(i,k,i+1) for i,k in zip(range(n),['stone','apple','diamond_sword','coal','potion']))
BOX = lambda n: slots(n)+',CustomName:"c",lock:{items:"stone"}'
LOOT = 'LootTable:"chests/igloo_chest",LootTableSeed:5L,CustomName:"c"'
SIGN = 'front_text:{messages:["a",{text:"b",color:"red"},"",""],color:"red",has_glowing_text:1b},back_text:{messages:["q","","",""],color:"blue"},is_waxed:1b'
# Blocks and data they may have (a # behind the name: the same block with other data).
BLOCKS = dict([
 ('chest',BOX(5)),('chest#',LOOT),('trapped_chest',BOX(3)),('barrel',BOX(4)),('red_shulker_box',BOX(4)),('red_shulker_box#',LOOT),
 ('copper_chest',BOX(4)),('hopper',BOX(5)+',TransferCooldown:7'),('dispenser',BOX(5)),('dispenser#',LOOT),('dropper',BOX(5)),
 ('crafter',BOX(5)+',disabled_slots:[I;6,7],triggered:1,crafting_ticks_remaining:3'),
 ('furnace',BOX(3)+',lit_time_remaining:50s,lit_total_time:80s,cooking_time_spent:9s,cooking_total_time:200s,RecipesUsed:{"minecraft:stone":3}'),
 ('smoker',BOX(3)),('blast_furnace',BOX(3)),('brewing_stand',BOX(5)+',Fuel:9b,BrewTime:55s'),('oak_sign',SIGN),('oak_hanging_sign',SIGN),
 ('white_banner','patterns:[{pattern:cross,color:red},{pattern:flower,color:blue}],CustomName:"b"'),
 ('player_head','profile:{name:"Ann",id:[I;1,2,3,4],properties:[{name:"a",value:"b"}]},note_block_sound:"entity.pig.ambient",custom_name:"h"'),
 ('skeleton_skull','note_block_sound:"entity.pig.ambient",custom_name:"h"'),
 ('campfire',slots(4)+',CookingTimes:[I;5,6,7,8],CookingTotalTimes:[I;600,600,600,600]'),
 ('jukebox','RecordItem:{id:music_disc_cat,count:1},ticks_since_song_started:50L'),
 ('lectern','Book:{id:written_book,count:1,components:{written_book_content:{title:"t",author:"a",pages:["x","y","z"]}}},Page:2'),
 ('beacon','primary_effect:speed,secondary_effect:regeneration,CustomName:"bc",lock:{items:"stone"},Levels:3'),
 ('spawner','Delay:77s,MinSpawnDelay:100s,MaxSpawnDelay:300s,SpawnCount:2s,MaxNearbyEntities:3s,RequiredPlayerRange:5s,SpawnRange:2s,SpawnData:{entity:{id:pig},custom_spawn_rules:{sky_light_limit:[0,7]}},SpawnPotentials:[{weight:2,data:{entity:{id:cow}}}]'),
 ('trial_spawner','spawn_data:{entity:{id:pig}},normal_config:{simultaneous_mobs:3f},ominous_config:{total_mobs:9f},required_player_range:3,target_cooldown_length:99,registered_players:[[I;1,2,3,4]],current_mobs:[[I;1,2,3,5]],cooldown_ends_at:55L,next_mob_spawns_at:44L,total_mobs_spawned:2,ejecting_loot_table:"chests/igloo_chest"'),
 ('vault','config:{key_item:{id:stone,count:1},activation_range:2,deactivation_range:3,loot_table:"chests/igloo_chest",override_loot_table_to_display:"chests/igloo_chest"},shared_data:{display_item:{id:apple,count:1},connected_players:[[I;1,2,3,4]],connected_particles_range:4d},server_data:{rewarded_players:[[I;1,2,3,4]],state_updating_resumes_at:9L,items_to_eject:[{id:stone,count:1}],total_ejections_needed:4}'),
 ('decorated_pot','sherds:[brick,angler_pottery_sherd,brick,heart_pottery_sherd],item:'+IT),
 ('decorated_pot#','sherds:[brick,angler_pottery_sherd,brick,heart_pottery_sherd],LootTable:"chests/igloo_chest",LootTableSeed:4L'),
 ('chiseled_bookshelf','Items:[{Slot:0b,id:book,count:1},{Slot:3b,id:enchanted_book,count:1}],last_interacted_slot:3'),
 ('oak_shelf',slots(3)+',align_items_to_bottom:1b'),
 ('command_block','Command:"say 1",auto:1b,powered:1b,conditionMet:1b,TrackOutput:1b,LastOutput:"o",SuccessCount:3,CustomName:"n",UpdateLastExecution:1b,LastExecution:7L'),
 ('structure_block','name:"a:b",author:"me",metadata:"m",posX:1,posY:2,posZ:3,sizeX:4,sizeY:5,sizeZ:6,rotation:"CLOCKWISE_90",mirror:"LEFT_RIGHT",mode:"SAVE",ignoreEntities:0b,strict:1b,powered:1b,showair:1b,showboundingbox:0b,integrity:0.5f,seed:9L'),
 ('jigsaw','name:"a:b",target:"a:t",pool:"a:c",final_state:"stone",joint:"aligned",selection_priority:3,placement_priority:4'),
 ('suspicious_sand','item:'+IT),('suspicious_sand#','LootTable:"archaeology/desert_pyramid",LootTableSeed:3L,hit_direction:2'),
 ('bell',''),('enchanting_table','CustomName:"e"'),('conduit','Target:[I;1,2,3,4]'),('comparator','OutputSignal:9'),('daylight_detector',''),
 ('bee_nest','flower_pos:[I;1,-60,1],bees:[{entity_data:{id:bee},ticks_in_hive:0,min_ticks_in_hive:9999}]'),
 ('sculk_sensor','last_vibration_frequency:9,listener:{event_delay:3,selector:{tick:-1L}}'),('calibrated_sculk_sensor','last_vibration_frequency:9'),
 ('sculk_shrieker','warning_level:3'),('sculk_catalyst','cursors:[{pos:[I;1,-60,1],charge:9,decay_delay:1,update_delay:1,facings:["up"]}]'),
 ('creaking_heart','creaking:[I;1,2,3,4]'),('ender_chest',''),('copper_golem_statue','CustomName:"g"'),
 ('end_gateway','Age:300L,exit_portal:[I;1,-60,1],ExactTeleport:1b'),('end_portal',''),('red_bed',''),
 ('test_block','mode:"log",message:"m",powered:1b'),
 ('test_instance_block','data:{test:"minecraft:always_pass",size:[I;3,3,3],status:"cleared",rotation:"none",ignore_entities:1b,error_message:"x"}'),
 ('potent_sulfur',''),('moving_piston','blockState:{Name:"stone"},facing:1,progress:0.5f,extending:1b,source:1b'),
])
# Entities that still/mobs.py and still/things.py do not have.
ENTITIES = {
 'spawner_minecart':'Delay:77s,MinSpawnDelay:100s,MaxSpawnDelay:300s,SpawnCount:2s,MaxNearbyEntities:3s,SpawnData:{entity:{id:pig}},SpawnPotentials:[{weight:2,data:{entity:{id:cow}}}]',
 'hopper_minecart':'Items:[{Slot:1b,id:stone}],Enabled:0b',
 'item_frame':'Item:{id:stone},ItemRotation:3b,ItemDropChance:0.5f,Fixed:1b,Invisible:1b,Facing:1b','glow_item_frame':'Item:{id:stone},Facing:1b',
 'painting':'variant:aztec,facing:2b',
 'text_display':'text:"x",line_width:90,background:3,text_opacity:9b,shadow:1b,see_through:1b,default_background:1b,alignment:left,billboard:center,view_range:2f,shadow_radius:1f,shadow_strength:2f,width:1f,height:2f,glow_color_override:5,brightness:{sky:3,block:4},interpolation_duration:3,teleport_duration:4,start_interpolation:0,transformation:{translation:[1f,0f,0f],scale:[1f,2f,1f],left_rotation:[0f,0f,0f,1f],right_rotation:[0f,0f,0f,1f]}',
 'item_display':'item:{id:stone},item_display:gui,billboard:fixed','block_display':'block_state:{Name:oak_log}',
 'interaction':'width:2f,height:3f,response:1b,attack:{player:[I;1,2,3,4],timestamp:4L}','marker':'data:{a:1}','leash_knot':'','llama_spit':'',
 'egg':'Item:{id:egg}','ender_pearl':'Item:{id:ender_pearl}','experience_bottle':'Item:{id:experience_bottle}',
 'lingering_potion':'Item:{id:lingering_potion}','dragon_fireball':'acceleration_power:0d','wind_charge':'','breeze_wind_charge':'',
 'lightning_bolt':'',
 'blaze':'','breeze':'','cave_spider':'','cod':'FromBucket:1b','elder_guardian':'','guardian':'','endermite':'Lifetime:9','illusioner':'SpellTicks:3',
 'mule':'ChestedHorse:1b,Tame:1b','ocelot':'Trusting:1b','parched':'','piglin_brute':'IsImmuneToZombification:1b','silverfish':'',
 'skeleton_horse':'SkeletonTrap:1b,SkeletonTrapTime:4','spider':'','squid':'Age:-9','glow_squid':'DarkTicksRemaining:9','stray':'',
 'trader_llama':'DespawnDelay:400','wandering_trader':'DespawnDelay:400,wander_target:[I;1,2,3]','warden':'anger:{suspects:[]}','witch':'',
 'wither_skeleton':'','bogged':'sheared:1b','zoglin':'IsBaby:1b','zombie_horse':'','giant':'','nautilus':'','zombie_nautilus':'variant:warm',
 'camel_husk':'','sulfur_cube':'','ender_dragon':'DragonPhase:9','creaking':'','frostbite':'','ice_ball':'','cushion':'color:red',
 'oak_chest_boat':'Items:[{Slot:1b,id:stone}]','bamboo_chest_raft':'LootTable:"chests/igloo_chest",LootTableSeed:4L',
 'mannequin':'profile:"Ann",hidden_layers:["hat"],main_hand:left,pose:crouching,immovable:1b,description:[{text:"a",color:"red"},{text:"b"}]'}
ANY = 'CustomName:"n",Glowing:1b,TicksFrozen:5,Air:100s,Invulnerable:1b,Silent:1b,PortalCooldown:4,data:{x:1},HasVisualFire:1b,fall_distance:2d'
LIVING = 'AbsorptionAmount:4f,active_effects:[{id:speed,duration:99,amplifier:1b}],equipment:{head:{id:stone}},HurtTime:3s,DeathTime:0s,FallFlying:0b,current_impulse_context_reset_grace_time:3,locator_bar_icon:{style:"a:b"},CanPickUpLoot:1b,PersistenceRequired:1b,LeftHanded:1b,DeathLootTable:"blocks/stone",DeathLootTableSeed:4L,drop_chances:{head:0.5f},home_pos:[I;1,-60,1],home_radius:3,attributes:[{id:scale,base:1.5d}],last_hurt_by_player:[I;1,2,3,4],last_hurt_by_player_memory_time:5'
# Item components vanilla's own items do not have, or have only simple ones of.
TEXT = [{'text':'a','color':'red'},'b']
ITEM = {'id':'minecraft:apple','count':3,'components':{'minecraft:custom_name':'x'}}
ITEMS = {
 'additional_trade_cost':[3],'base_color':['red'],
 'block_entity_data':[{'id':'minecraft:chest','Items':[{'Slot':0,'id':'stone','count':1}],'CustomName':'q'}],
 'can_break':[{'blocks':'#minecraft:logs','state':{'axis':'y'},'nbt':{'a':1}},[{'blocks':['stone','dirt']},{'state':{'age':{'min':'1','max':'3'}}}]],
 'can_place_on':[{'blocks':'stone'}],
 'container_loot':[{'loot_table':'chests/igloo_chest','seed':5}],'creative_slot_lock':[{}],'custom_data':[{'a':1,'b':{'c':[1,2]}}],
 'custom_model_data':[{'floats':[1.5,2],'flags':[True,False],'strings':['a','b'],'colors':[255,[0.5,0.2,0.1]]}],
 'custom_name':[{'text':'a','color':'red','bold':True,'extra':['b',{'translate':'x','with':['q',3]}],'hover_event':{'action':'show_text','value':'h'},'click_event':{'action':'run_command','command':'say 1'}}],
 'lore':[[TEXT[0],'b']],
 'dyed_color':[1234,[0.1,0.2,0.3]],'firework_explosion':[{'shape':'star','colors':[1,2],'fade_colors':[3],'has_trail':True,'has_twinkle':True}],
 'fireworks':[{'flight_duration':2,'explosions':[{'shape':'burst','colors':[5]},{'shape':'creeper'}]}],
 'intangible_projectile':[{}],'lock':[{'items':'stone','count':{'min':1,'max':3},'components':{'damage':3},'predicates':{'damage':{'durability':3}}}],
 'lodestone_tracker':[{'target':{'pos':[1,2,3],'dimension':'minecraft:overworld'},'tracked':False}],
 'map_id':[3],'map_post_processing':['lock',1],'map_color':[33],'map_decorations':[{'a':{'type':'minecraft:player','x':1.5,'z':2.5,'rotation':90.0}}],
 'note_block_sound':['entity.pig.ambient'],
 'profile':[{'name':'Ann','id':[1,2,3,4],'properties':[{'name':'a','value':'b','signature':'c'}],'texture':'a:b','cape':'c:d','elytra':'e:f','model':'slim'},'Bob'],
 'sulfur_cube_content':[ITEM],'tooltip_style':['a:b'],'trim':[{'pattern':'coast','material':'iron'}],'unbreakable':[{}],'waxed':[{}],
 'zombie_nautilus/variant':['temperate'],
 'written_book_content':[{'title':{'raw':'t','filtered':'u'},'author':'me','generation':2,'pages':[{'raw':TEXT[0],'filtered':'f'},'p'],'resolved':True}],
 'writable_book_content':[{'pages':[{'raw':'a','filtered':'b'},'c']}],
 'bees':[[{'entity_data':{'id':'bee','Health':3},'ticks_in_hive':3,'min_ticks_in_hive':44}]],
 'container':[[{'slot':3,'item':ITEM},{'slot':255,'item':{'id':'stone'}}]],'bundle_contents':[[ITEM,{'id':'stone','count':2}]],
 'charged_projectiles':[[{'id':'arrow'},ITEM]],
 'potion_contents':[{'potion':'speed','custom_color':5,'custom_effects':[{'id':'poison','amplifier':2,'duration':33,'ambient':True,'show_particles':False,'show_icon':True,'hidden_effect':{'id':'poison','duration':99}}],'custom_name':'q'},'swiftness'],
 'suspicious_stew_effects':[[{'id':'poison','duration':44}]],
 'pot_decorations':[['brick','angler_pottery_sherd','brick','heart_pottery_sherd'],{'front':'brick','back':'angler_pottery_sherd'}],
 'banner_patterns':[[{'pattern':'cross','color':'red'},{'pattern':{'asset_id':'a:b','translation_key':'k'},'color':'blue'}]],
 'enchantments':[{'sharpness':3,'unbreaking':255}],'stored_enchantments':[{'mending':1}],'recipes':[['minecraft:stone','a:b']],
 'debug_stick_state':[{'minecraft:oak_log':'axis'}],'block_state':[{'axis':'x','a':'b'}],
 'death_protection':[{'death_effects':[{'type':'clear_all_effects'},{'type':'apply_effects','effects':[{'id':'poison'}],'probability':0.5},{'type':'remove_effects','effects':'poison'},{'type':'teleport_randomly','diameter':5},{'type':'play_sound','sound':{'sound_id':'a:b','range':4.0}}]}],
 'consumable':[{'consume_seconds':1.5,'animation':'drink','sound':'entity.pig.ambient','has_consume_particles':False,'on_consume_effects':[{'type':'teleport_randomly'}]}],
 'equippable':[{'slot':'head','equip_sound':'entity.pig.ambient','asset_id':'a:b','camera_overlay':'c:d','allowed_entities':['pig','cow'],'dispensable':False,'swappable':False,'damage_on_hurt':False,'equip_on_interact':True,'can_be_sheared':True,'shearing_sound':'entity.cow.ambient'}],
 'tool':[{'rules':[{'blocks':'#minecraft:logs','speed':3.5,'correct_for_drops':True},{'blocks':['stone']}],'default_mining_speed':2.5,'damage_per_block':3,'can_destroy_blocks_in_creative':False}],
 'attribute_modifiers':[[{'type':'attack_damage','id':'a:b','amount':3.5,'operation':'add_value','slot':'head','display':{'type':'override','value':'x'}},{'type':'armor','id':'c:d','amount':1,'operation':'add_multiplied_base','display':{'type':'hidden'}}]],
 'blocks_attacks':[{'block_delay_seconds':1.0,'disable_cooldown_scale':0.5,'damage_reductions':[{'type':'arrow','base':1.0,'factor':0.5,'horizontal_blocking_angle':33.0}],'item_damage':{'threshold':1.0,'base':2.0,'factor':3.0},'bypassed_by':'#minecraft:bypasses_shield','block_sound':'entity.pig.ambient','disabled_sound':'entity.cow.ambient'}],
 'instrument':['ponder_goat_horn',{'sound_event':'a:b','use_duration':3.5,'range':22.0,'description':'q'}],
 'jukebox_playable':['cat',{'sound_event':'a:b','description':'q','length_in_seconds':22.5,'comparator_output':5}],
 'provides_trim_material':['iron',{'asset_name':'a','description':'q','override_armor_assets':{'iron':'b'}}],
 'use_cooldown':[{'seconds':3.5,'cooldown_group':'a:b'}],'use_remainder':[ITEM],
 'weapon':[{'item_damage_per_attack':3,'disable_blocking_for_seconds':2.5}],
 'food':[{'nutrition':3,'saturation':2.5,'can_always_eat':True}],'repairable':[{'items':['stone','apple']}],'enchantable':[{'value':5}],
 'damage_resistant':[{'types':'#minecraft:is_fire'}],'tooltip_display':[{'hide_tooltip':True,'hidden_components':['damage','lore']}],
 'entity_data':[{'id':'minecraft:pig','NoAI':True}],'bucket_entity_data':[{'Health':3}],
 'painting/variant':['kebab',{'asset_id':'a:b','width':3,'height':2,'title':'t','author':'u'}],
}
VARIANTS = {'axolotl': 'blue', 'cat': 'siamese', 'chicken': 'cold', 'cow': 'cold', 'fox': 'snow', 'frog': 'cold', 'horse': 'black',
            'llama': 'white', 'mooshroom': 'brown', 'parrot': 'gray', 'pig': 'cold', 'rabbit': 'evil', 'villager': 'snow', 'wolf': 'ashen'}
ITEMS.update({f'{k}/variant': [v] for k, v in VARIANTS.items()})
ITEMS.update({f'{k}/sound_variant': ['classic'] for k in ('cat', 'chicken', 'cow', 'pig', 'wolf')})
ITEMS.update({'salmon/size': ['large'], 'tropical_fish/pattern': ['betty']})
ITEMS.update({k: ['red'] for k in ('cat/collar', 'cushion/color', 'sheep/color', 'shulker/color', 'tropical_fish/base_color',
                                   'tropical_fish/pattern_color', 'wolf/collar')})

WRONG = ['"zz"', '3', '-1', '0', '300s', '1.5d', '[]', '{}', '[I;1,2]', '[{}]', '{id:"zz"}', '2147483647', '1b']
AT = '5 -60 5'
ONE = '@e[tag=q,limit=1]'
CHANCE = {'UUID', 'Motion', 'Rotation', 'Pos'}


def split(t):
    """The fields of the compound that /data get tells, each as its text."""
    t = t[t.index('{') + 1:t.rindex('}')]
    parts, depth, quote, start, i = [], 0, None, 0, 0
    while i < len(t):
        ch = t[i]
        if quote:
            if ch == '\\':
                i += 1
            elif ch == quote:
                quote = None
        elif ch in '"\'':
            quote = ch
        elif ch in '{[':
            depth += 1
        elif ch in '}]':
            depth -= 1
        elif ch == ',' and depth == 0:
            parts.append(t[start:i])
            start = i + 1
        i += 1
    parts.append(t[start:])
    pairs = [p.strip().split(':', 1) for p in parts if ':' in p]
    return {k.strip('"'): v.strip() for k, v in pairs}


def without(t, times):
    """`t` with the innermost brackets taken out, `times` times."""
    for _ in range(times):
        t = re.sub(r'\{[^{}]*\}|\[[^\[\]]*\]', '0', t)
    return t


class Sweep:
    def __init__(self, ports, seed):
        self.con = [cf.Rcon(p) for p in ports]
        self.rng = random.Random(seed)
        self.looks = self.different = 0
        self.seen = set()

    def ask(self, c):
        return [k.cmd(c) for k in self.con]

    def plain(self, c):
        return [cf.plain(a, c) for a in self.ask(c)]

    def tell(self, key, head, v, f):
        if key not in self.seen:
            self.seen.add(key)
            print(head[:260], '\n     V', v[:230], '\n     F', f[:230], flush=True)

    def look(self, kind, c, where):
        """What there is now, compared; vanilla's fields come back."""
        self.looks += 1
        got = []
        for a in self.ask(f'data get {where}'):
            try:
                got.append(split(re.sub('\u00a7.', '', a)) if 'has the following' in a else {'!': cf.plain(a, '')[:150]})
            except ValueError:
                got.append({'?': a[:150]})
        v, f = got
        for z in got:
            if 'attributes' in z:  # (in no order)
                z['attributes'] = str(sorted(re.findall(r'\{(?:[^{}]|\{[^{}]*\})*\}', z['attributes'])))
            for k in ('EggLayTime', 'scute_time'):  # (by chance where data does not say it)
                if re.fullmatch(r'\d{4,}', z.get(k, '')):
                    z[k] = 'some time'
            if kind == 'zombie_villager':
                z.pop('VillagerData', 0)
        d = [k for k in sorted({*v, *f}) if v.get(k) != f.get(k) and k not in CHANCE]
        if d:
            self.different += 1
            said = ['; '.join(f'{k}: {z.get(k)}'[:110] for k in d) for z in got]
            self.tell((kind if len(d) > 1 else '', re.sub(r'\d+', 'N', str(said))), f'# {kind} {c}', *said)
        return v

    def do(self, kind, c, where):
        a, b = self.plain(c)
        if a != b:
            self.tell((a[:20], b[:20]), f'! {kind} {c}', a, b)
        if os.environ.get('STEP') and c.startswith(('setblock', 'summon')) and not c.endswith(' air'):
            self.ask('tick step 1')
            time.sleep(0.12)
        return self.look(kind, c, where)

    def blocks(self, only):
        for name, rich in BLOCKS.items():
            kind = name.rstrip('#')
            if only and kind not in only:
                continue
            do = lambda c: self.do(kind, c, f'block {AT}')
            back = f'data merge block {AT} {{{rich}}}'
            do(f'setblock {AT} air')
            do(f'setblock {AT} {kind}')
            keys = [k for k in do(back) if k not in ('id', 'x', 'y', 'z')]
            keys += [k for k in re.findall(r'(?:^|,)(\w+):', without(rich, 3)) if k not in keys]
            for k in keys:
                do(f'data remove block {AT} {k}')
                do(back)
                for w in WRONG:
                    do(f'data modify block {AT} {k} set value {w}')
                do(f'setblock {AT} air')
                do(f'setblock {AT} {kind}{{{rich}}}')
            for x in ('foo:1', 'CustomName:"new"', 'Items:[{Slot:0b,id:apple,count:1}]', 'lock:{items:"apple"}', 'components:{custom_data:{a:1}}',
                      'components:{custom_name:"x"}', 'components:{"minecraft:lore":["x"]}', 'LootTable:"chests/igloo_chest"', 'id:"minecraft:chest"', 'x:3'):
                do(f'data merge block {AT} {{{x}}}')
            do(f'clone {AT} {AT} 7 -60 7')
            do(back)

    def entities(self, only):
        kinds = {k: ([v], k in ('blaze', 'witch', 'warden')) for k, v in ENTITIES.items()}
        kinds.update({k: (list(v), False) for k, v in things.K.items()})
        kinds.update({k: ([v], True) for k, v in mobs.K.items()})
        for m in (mobs, things):
            m.R.seed(self.rng.random())
        wrong = WRONG + ['[I;1,2,3,4]', '1e30d', '"minecraft:stone"', '"air"', '[{text:"a"},"b"]', '{text:"a"}']
        shared = set(re.findall(r'(\w+):', without(ANY + ',' + LIVING, 2)))
        for kind, (made, living) in kinds.items():
            if only and kind not in only:
                continue
            do = lambda c: self.do(kind, c, f'entity {ONE}')
            own = sorted({x() if callable(x) else x for x in made for _ in range(3)} - {''})
            rich = ','.join(['Tags:[q],NoGravity:1b,NoAI:1b', ANY] + [LIVING] * living + own)
            summon, back = f'summon {kind} 3.5 -60 3.5 {{{rich}}}', f'data merge entity {ONE} {{{rich}}}'
            self.ask('kill @e[type=!player]')
            keys = [k for k in do(summon) if k not in CHANCE and k != 'Tags']
            common = sorted(shared & set(keys))
            few = self.rng.sample(common, min(6, len(common)))
            for k in [k for k in keys if k not in shared] + few:
                do(f'data remove entity {ONE} {k}')
                do(back)
                for w in self.rng.sample(wrong, 3 if k in few else 8):
                    do(f'data modify entity {ONE} {k} set value {w}')
                self.ask('kill @e[type=!player]')
                do(summon)

    def items(self, only, reports):
        names = [n.split(':')[1] for n in json.load(open(f'{reports}/registries.json'))['minecraft:data_component_type']['entries']]
        theirs = collections.defaultdict(dict)
        for f in sorted(glob.glob(f'{reports}/minecraft/components/item/*.json')):
            for c, w in (json.load(open(f)).get('components') or {}).items():
                theirs[c.split(':')[1]].setdefault(json.dumps(w, sort_keys=True), w)
        self.ask(f'setblock {AT} air')
        self.ask(f'setblock {AT} chest')
        most = int(os.environ.get('N', '130'))
        for name in sorted(names):
            if only and name not in only:
                continue
            have = sorted(theirs[name].values(), key=lambda w: -len(json.dumps(w)))
            values = ITEMS.get(name, []) + have[:1] + (self.rng.sample(have, 2) if len(have) > 1 else [])
            tries = [x for v in values for x in spoiled(v)]
            if len(tries) > most:
                tries = values + self.rng.sample(tries, most)
            for v in tries:
                text = snbt(v)
                self.both(name, f'item replace block {AT} container.0 with stone[{name}={text}]', False)
                self.both(name, f'data modify block {AT} Items set value [{{Slot:0b,id:stone,count:1,components:{{"{name}":{text}}}}}]', True)
            self.both(name, f'item replace block {AT} container.0 with stone[!{name}]', False)

    def both(self, name, c, as_data):
        self.looks += 1
        a, b = self.plain(c)
        if as_data:
            a, b = self.plain(f'data get block {AT} Items')
        if a != b:
            self.different += 1
            i = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
            key = (name, as_data, re.sub(r'\d+', 'N', a)[:60], re.sub(r'\d+', 'N', b)[:60])
            self.tell(key, f'# {c}', a[max(0, i - 60):], b[max(0, i - 60):])


class Raw(str):
    """A value that is written as it is."""


SPOILT = [Raw(x) for x in WRONG + ['""', '"Zz z"', '1e30d', '-0.5f', '[B;1b]', '{type:"zz"}', '2147483648L', 'true', '"minecraft:stone"',
                                                 '"#a:b"', '["zz",3]', '"red"', '{text:"x"}']]


def snbt(v):
    if isinstance(v, Raw):
        return str(v)
    if isinstance(v, bool):
        return 'true' if v else 'false'
    if isinstance(v, str):
        return json.dumps(v)
    if isinstance(v, list):
        return '[' + ','.join(map(snbt, v)) + ']'
    if isinstance(v, dict):
        return '{' + ','.join(f'{json.dumps(k)}:{snbt(x)}' for k, x in v.items()) + '}'
    return repr(v)


def spoiled(v):
    """`v`, and `v` with each part of it taken away, written wrongly, doubled or with something more in it."""
    def paths(v, p=()):
        yield p
        for k in (v if isinstance(v, dict) else range(min(len(v), 3)) if isinstance(v, list) else ()):
            yield from paths(v[k], p + (k,))

    def put(v, p, w):
        if not p:
            return w
        v = v.copy()
        if len(p) == 1 and w is None:
            del v[p[0]]
        else:
            v[p[0]] = put(v[p[0]], p[1:], w)
        return v

    yield v
    for p in list(paths(v)):
        part = v
        for k in p:
            part = part[k]
        if p:
            yield put(v, p, None)
        for w in SPOILT:
            yield put(v, p, w)
        if isinstance(part, dict):
            yield put(v, p, {**part, 'foo': 3})
        if isinstance(part, list):
            yield put(v, p, part * 2)
            yield put(v, p, part + [Raw('"zz"')])


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument('ports', type=int, nargs=2)
    a.add_argument('what', choices=['blocks', 'entities', 'items'])
    a.add_argument('kinds', nargs='*')
    a.add_argument('-s', '--seed', type=int, default=1)
    a.add_argument('-r', '--reports', default='reports')
    a = a.parse_args()
    s = Sweep(a.ports, a.seed)
    if a.what == 'items':
        s.items(set(a.kinds), a.reports)
    else:
        getattr(s, a.what)(set(a.kinds))
    print(s.looks, 'looks,', s.different, 'different')


if __name__ == '__main__':
    main()
