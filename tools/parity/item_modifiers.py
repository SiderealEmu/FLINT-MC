#!/usr/bin/env python3
"""Compare what Flint and vanilla make of item modifiers.

    item_modifiers.py <vanilla rcon port> <flint rcon port> [-n COUNT] [-s SEED] [-c NAME,...] [-t] [-v]

Both servers run flat worlds with RCON (password "parity"). Every kind of item modifier has some
good examples below, with conditions, numbers and data taken from an entity, scores and a command
storage; from them come COUNT more with one or two things changed (see item_values.py). Each is
used on an item in a chest with `/item modify`, as a pig with a name; the answer, and what the
chest then holds, have to be the same on both. -t puts them in a loot table instead (`/loot`).
Only modifiers with one possible result are among the good ones.

    -w when      conditions, with `/execute if predicate`
    -w numbers   number providers, with `/compute`
    -w slots     slot sources (also inside bundles and boxes), with `/item` and `/execute if`
"""

import argparse
import random
import re
import sys
import time

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from item_values import EXPLOSIONS, GOOD as VALUES, MATCH, TEXTS, mutate  # noqa: E402
from vanilla_run import Rcon  # noqa: E402

INTS = ["2", "{type:constant,value:3}", "{type:uniform,min:4,max:4}", "{type:binomial,n:3,p:1f}", "{type:score,target:this,score:values}", "{type:score,target:{type:fixed,name:Bob},score:values,fallback:9}",
        "{type:storage,storage:'parity:s',path:n}", "{type:add,inputs:[1,2,{type:mul,inputs:[2,2]}]}", "{type:conditional,condition:{type:weather_check,raining:1b},on_true:1,on_false:5}",
        "{type:max,inputs:3}", "{type:pow,base:2,exponent:3}", "{type:from_float,input:2.7f}", "{type:floor_mod,left:-3,right:5}", "{type:sub,left:1,right:4}", "0", "-1", "300"]
FLOATS = ["0.5f", "{type:constant,value:0.25f}", "{type:uniform,min:0.5f,max:0.5f}", "{type:from_int,input:1}", "{type:score,target:this,score:values,scale:0.1f}", "{type:storage,storage:'parity:s',path:'c.f'}",
          "{type:div,left:1f,right:4f}", "{type:sqrt,input:0.25f}", "{type:avg,inputs:[0f,1f]}", "1", "0", "-0.5f", "2.5f"]
WHEN = [
    "{type:killed_by_player}", "{type:random_chance,chance:1f}", "{type:random_chance,chance:0f}", "{type:survives_explosion}", "{type:entity_properties,entity:this,predicate:{type:pig}}",
    "{type:entity_properties,entity:this,predicate:{'minecraft:entity_type':pig}}", "{type:entity_properties,entity:this,predicate:{'minecraft:entity_type':cow}}",
    "{type:entity_properties,entity:this,predicate:{'minecraft:components':{'pig/variant':cold}}}", "{type:entity_properties,entity:this,predicate:{'minecraft:predicates':{custom_data:{a:1}}}}",
    "{type:entity_properties,entity:this,predicate:{'minecraft:predicates':{'pig/variant':[warm,cold]}}}", "{type:entity_properties,entity:this,predicate:{'minecraft:components':{custom_name:'Piggy'}}}",
    "{type:entity_properties,entity:attacker}", "{type:entity_scores,entity:this,scores:{values:7}}", "{type:entity_scores,entity:this,scores:{values:{min:8}}}", "{type:inverted,term:{type:killed_by_player}}",
    "{type:any_of,terms:[{type:killed_by_player},{type:random_chance,chance:1f}]}", "{type:all_of,terms:{type:random_chance,chance:1f}}", "{type:all_of,terms:[]}", "{type:match_tool}", "{type:location_check,predicate:{dimension:overworld}}",
    "{type:location_check,offsetY:200,predicate:{position:{y:{max:100}}}}", "{type:weather_check,raining:0b}", "{type:time_check,clock:overworld,value:{min:0}}", "{type:int_value_check,value:3,test:{min:1,max:3}}",
    "{type:int_value_check,value:{type:score,target:this,score:values},test:7}", "{type:float_value_check,value:0.5f,test:{max:0.25f}}", "{type:random_chance_with_enchanted_bonus,unenchanted_chance:1f,enchanted_chance:0f,enchantment:looting}",
    "{type:table_bonus,enchantment:fortune,chances:[1f,0f]}", "{type:match_block,blocks:stone}", "{type:damage_source_properties}", "'a:b'", "{type:enchantment_active_check,active:1b}",
]
STONE, NAMED = "{type:item,name:stone}", "{type:item,name:stick,modifier:{type:set_name,name:n}}"
NEW = ["{type:item,name:apple}", "{type:item,name:dirt,modifier:{type:set_count,count:3}}", NAMED, "{type:empty}", "{type:item,name:arrow,modifier:{type:set_count,count:100}}", "{type:tag,items:'#coals'}",
       "{type:group,children:[%s,%s]}" % (STONE, "{type:item,name:potion}"), "{type:alternatives,children:[{type:item,name:stone,condition:{type:killed_by_player}},{type:item,name:dirt}]}",
       "{type:loot_table,value:{pools:[{rolls:2,entries:[{type:item,name:egg}]}]}}", "{type:slots,slot_source:{type:slot_range,source:this,slots:'weapon.mainhand'}}", "{type:slots,slot_source:{type:slot_range,slots:'container.*'}}",
       "{type:item,name:diamond_sword}", "{type:item,name:cobblestone,weight:0}"]
HOLDS = ["container", "bundle_contents", "charged_projectiles"]
MODES = ["", ",mode:append", ",mode:replace_all", ",mode:insert", ",mode:insert,offset:1", ",mode:replace_section", ",mode:replace_section,offset:1,size:1", ",mode:insert,offset:9"]
PLACES = ["block_entity", "this", "attacker", "tool", "{type:storage,source:'parity:s'}", "{type:context,target:this}"]


def each(form, values):
    return [form % v for v in values]


GOOD = {
    "set_count": each("count:%s", INTS) + ["count:3,add:1b", "count:-2,add:1b", "count:-200,add:1b"],
    "set_item": each("item:%s", ["stone", "'minecraft:diamond_sword'", "potion", "air", "bundle"]),
    "enchant_with_levels": ["levels:30,options:mending", "levels:0,options:[]", "levels:30,options:[mending],include_additional_cost_component:1b", "levels:5,options:sharpness"],
    "enchant_randomly": ["options:mending", "options:[]", "options:mending,only_compatible:0b", "options:silk_touch,only_compatible:0b", "options:binding_curse,only_compatible:0b,include_additional_cost_component:1b"],
    "set_enchantments": ["", "enchantments:{sharpness:3}", "enchantments:{sharpness:3,smite:2},add:1b", "enchantments:{sharpness:0,unbreaking:300}", "enchantments:{unbreaking:-1},add:1b", "enchantments:{},add:0b"] + each("enchantments:{sharpness:%s}", INTS),
    "set_custom_data": each("tag:%s", ["{a:2}", "{b:{c:1}}", "'{x:1b,y:[1,2]}'", "{}", "{b:[3]}"]),
    "set_components": each("components:%s", ["{damage:3}", "{'!damage':{},rarity:epic}", "{max_stack_size:1}", "{custom_name:'hi',lore:['a']}", "{'!custom_data':{}}", "{'!food':{},food:{nutrition:1,saturation:1}}", "{max_stack_size:99}"]),
    "furnace_smelt": ["", "use_input_count:0b"],
    "enchanted_count_increase": ["enchantment:looting,count:1", "enchantment:looting,count:1,limit:5"],
    "set_damage": each("damage:%s", FLOATS) + each("damage:%s,add:1b", FLOATS),
    "set_attributes": each("modifiers:[%s]", ["", "{id:'a:b',attribute:armor,operation:add_value,amount:1,slot:head}", "{id:x,attribute:luck,operation:add_multiplied_base,amount:0.1f,slot:[mainhand]}"])
    + ["replace:0b,modifiers:[{id:x,attribute:'minecraft:attack_damage',operation:add_multiplied_total,amount:{type:from_int,input:2},slot:any}]"],
    "set_name": each("name:%s", TEXTS) + ["", "name:n,target:item_name", "name:{selector:'@s'},entity:this", "name:{score:{name:'*',objective:values}},entity:this", "name:{nbt:'data.a',entity:'@s'},entity:this,target:item_name",
                 "name:{nbt:'l',storage:'parity:s'},entity:this", "name:{selector:'@s'},entity:attacker", "name:['a',{selector:'@e[tag=who]'}],entity:this"],
    "exploration_map": ["destination:'#village'", "destination:mansion,decoration:red_x,zoom:1,search_radius:5,skip_existing_chunks:0b", "destination:[mansion,monument]"],
    "set_stew_effect": ["", "effects:[]", "effects:[{type:speed,duration:3}]", "effects:[{type:instant_health,duration:3}]"],
    "copy_name": each("source:%s", ["this", "attacker", "block_entity", "direct_attacker", "attacking_player", "tool"]),
    "set_contents": ["component:%s,entries:[%s]" % (h, e) for h in HOLDS for e in NEW] + ["component:container,entries:[%s,%s]" % (NEW[1], NEW[4])],
    "modify_contents": ["component:%s,modifier:%s" % (h, m) for h in HOLDS for m in ["{type:set_count,count:2}", "[{type:set_name,name:x},{type:set_count,count:1,add:1b}]", "{type:discard}", "{type:set_item,item:diamond_sword}", "'a:b'", "{type:set_count,count:100}"]],
    "filtered": ["item_filter:%s,on_pass:{type:set_count,count:1},on_fail:{type:set_count,count:2}" % m for m in MATCH] + ["item_filter:{items:stone}", "item_filter:{},on_pass:{type:discard}"],
    "limit_count": each("limit:%s", ["{min:2}", "{max:1}", "{min:5,max:3}", "{}", "{min:%s,max:20}" % INTS[4], "{max:{type:uniform,min:2,max:2}}"]),
    "apply_bonus": ["enchantment:fortune,formula:ore_drops", "enchantment:fortune,formula:binomial_with_bonus_count,parameters:{extra:1,probability:1f}", "enchantment:fortune,formula:uniform_bonus_count,parameters:{bonusMultiplier:1}"],
    "set_loot_table": ["loot_table_id:'chests/igloo_chest'", "loot_table_id:'chests/igloo_chest',seed:5L", "loot_table_id:'a:b'"],
    "explosion_decay": [""],
    "set_lore": ["lore:['x',{text:y,color:red}]" + m for m in MODES] + ["lore:[]", "lore:[{selector:'@s'}],entity:this,mode:append"],
    "fill_player_head": each("entity:%s", ["this", "attacker"]),
    "copy_custom_data": ["source:%s,ops:[%s]" % (s, o) for s in PLACES[1:2] + PLACES[4:] for o in [
        "{source:'data.a',target:x,op:replace},{source:n,target:x,op:replace}", "{source:'Pos[]',target:'a.p',op:append},{source:'l[]',target:'a.p',op:append}", "{source:'c',target:'b',op:merge},{source:data,target:b,op:merge}",
        "{source:nope,target:x,op:replace}", "{source:'l[0]',target:'l[0]',op:replace},{source:l,target:'{}.q',op:append}", "{source:'',target:all,op:merge}"]] + ["source:block_entity,ops:[]"],
    "copy_state": ["block:furnace,properties:[facing]"],
    "set_banner_pattern": ["patterns:%s,append:%s" % (p, a) for p in VALUES["banner_patterns"][:3] for a in ("0b", "1b")],
    "set_potion": each("id:%s", ["swiftness", "'minecraft:long_poison'", "awkward"]),
    "set_random_dyes": ["number_of_dyes:0", "number_of_dyes:-3"],
    "set_random_potion": ["options:swiftness", "options:[]", "options:[healing]"],
    "set_instrument": ["options:ponder_goat_horn", "options:[]", "options:[seek_goat_horn]"],
    "sequence": ["functions:[]", "functions:[{type:set_count,count:2},{type:set_name,name:x}]", "functions:{type:set_count,count:2}", "functions:[{type:discard},{type:set_item,item:stone},{type:set_count,count:3}]"],
    "copy_components": each("source:%s", PLACES[:4]) + ["source:this,include:[custom_name,'pig/variant']", "source:this,exclude:[custom_data]", "source:this,include:[custom_name],exclude:[custom_name]"],
    "set_fireworks": ["", "flight_duration:3", "flight_duration:300"] + ["explosions:{values:[%s]%s}" % (e, m) for e in EXPLOSIONS[:2] for m in MODES],
    "set_firework_explosion": ["", "shape:star", "colors:[1,2],fade_colors:[I;3],trail:1b,twinkle:0b", "shape:creeper,colors:[]"],
    "set_book_cover": ["", "title:t,author:a,generation:2", "title:{raw:x,filtered:y}", "author:q", "generation:0"],
    "set_written_book_pages": ["pages:['a',{raw:{text:b,color:red}}]" + m for m in MODES],
    "set_writable_book_pages": ["pages:['a',{raw:b,filtered:c}]" + m for m in MODES],
    "toggle_tooltips": each("toggles:%s", ["{enchantments:0b}", "{enchantments:1b,damage:0b,lore:0b}", "{}", "{lore:0b,damage:0b,custom_name:1b}"]),
    "set_ominous_bottle_amplifier": each("amplifier:%s", INTS),
    "set_custom_model_data": [""] + ["floats:{values:[1f,%s]%s}" % (f, m) for f, m in zip(FLOATS, MODES)] + ["flags:{values:[1b,0b]%s}" % m for m in MODES] + ["strings:{values:[x,y]},colors:{values:[1,[1f,0f,0f],{type:constant,value:3}],mode:append}"],
    "discard": [""],
}
ITEMS = [
    "stone 3", "apple[custom_data={a:1,b:[1,2]}] 2", "diamond_sword[damage=1500,enchantments={sharpness:3,unbreaking:1}]", "enchanted_book[stored_enchantments={binding_curse:2,fortune:3}]", "book 2",
    "potion[potion_contents={potion:swiftness,custom_effects:[{id:luck,duration:5}]},custom_name=old]", "chest[container=[{slot:0,item:{id:stone,count:3}},{slot:2,item:{id:dirt,components:{custom_name:x}}}]] 5",
    "bundle[bundle_contents=[{id:diamond_sword},{id:stone,count:2}]]", "bundle", "shulker_box", "firework_star[firework_explosion={shape:star,has_twinkle:1b}]", "firework_rocket[fireworks={flight_duration:2,explosions:[{shape:star},{shape:burst}]}]",
    "writable_book[writable_book_content={pages:['a','b']}]", "written_book[written_book_content={title:t,author:a,pages:['a',{text:b,color:red}]}]", "beef 3", "wet_sponge", "player_head", "goat_horn", "suspicious_stew", "white_banner[banner_patterns=[{pattern:creeper,color:red}]]",
    "stick[lore=[a,b,c],custom_model_data={floats:[5f,6f],flags:[1b],strings:[q]},tooltip_display={hidden_components:[damage]}]", "crossbow[charged_projectiles=[{id:arrow}]]", "ominous_bottle", "leather_helmet[dyed_color=255]", "map", "air", "elytra 1", "egg 16",
    "iron_chestplate[attribute_modifiers=[{type:armor,id:'a:b',amount:3,operation:add_value,slot:chest}]]", "bucket 16",
]

# What an entity can be tested for (the pig that does the commands).
ENTITY = [
    "entity_type:pig", "entity_type:['minecraft:pig',cow]", "entity_type:'#can_breathe_under_water'", "distance:{absolute:{max:100}}", "distance:{x:0,y:{min:-1,max:1}}", "movement:{speed:0,fall_distance:{max:1}}", "movement:{x:{min:1}}",
    "effects:{speed:{}}", "effects:{speed:{amplifier:1,duration:{min:5},ambient:0b,visible:1b}}", "effects:{luck:{}}", "nbt:{Tags:[who]}", "nbt:'{Tags:[nobody]}'", "flags:{is_on_fire:0b,is_baby:0b}", "flags:{is_on_ground:1b}", "flags:{is_sneaking:1b,is_sprinting:0b,is_swimming:0b,is_flying:0b,is_in_water:0b,is_fall_flying:0b}",
    "equipment:{mainhand:{items:diamond}}", "equipment:{head:{},offhand:{count:1}}", "equipment:{mainhand:{predicates:{custom_data:{}}},legs:{items:[]}}", "periodic_tick:1", "periodic_tick:1000000", "vehicle:{}", "passenger:{entity_type:pig}", "targeted_entity:{}", "team:red",
    "slots:{'weapon.mainhand':{items:'#diamond_tool_materials'}}", "slots:{'weapon.*':{count:1},contents:{}}", "components:{'pig/variant':cold}", "components:{custom_name:'Piggy'}", "components:{'pig/sound_variant':classic}", "predicates:{custom_data:{a:1}}", "predicates:{custom_data:{a:2}}",
    "entity_tags:{any_of:[who,x]}", "entity_tags:{all_of:[who],none_of:[x]}", "'type_specific/player':{level:3,gamemode:[survival]}", "'type_specific/player':{food:{level:1},recipes:{'a:b':1b},advancements:{'story/root':1b,'a:b':{x:0b}},input:{jump:1b},looking_at:{},stats:[{type:custom,stat:jump,value:1}]}", "'type_specific/cube_mob':{size:1}",
    "'type_specific/fishing_hook':{in_open_water:1b}", "'type_specific/lightning':{blocks_set_on_fire:1,entity_struck:{}}", "'type_specific/raider':{has_raid:0b,is_captain:1b}", "'type_specific/sheep':{sheared:1b}",
]
PLACE = [
    "position:{x:{min:0},z:{max:9}}", "position:{y:-50}", "biomes:plains", "biomes:'#is_overworld'", "biomes:[desert,plains]", "structures:mansion", "structures:'#village'", "dimension:overworld", "dimension:'a:b'", "smokey:0b", "light:{light:{min:3}}", "block:{blocks:air}", "block:{blocks:'#air',state:{}}", "block:{blocks:[stone,'minecraft:air'],nbt:{}}",
    "block:{state:{facing:north}}", "block:{state:{facing:{min:a,max:z}}}", "block:{predicates:{},components:{}}", "fluid:{fluids:water}", "fluid:{fluids:'#water',state:{level:'1'}}", "can_see_sky:1b", "",
]
WHEN += ["{type:entity_properties,entity:this,predicate:{%s}}" % e for e in ENTITY] + ["{type:location_check,predicate:{%s}}" % e for e in PLACE] + ["{type:entity_properties,entity:this,predicate:{%s:{%s}}}" % (k, e) for k, e in zip(["location", "stepping_on", "movement_affected_by"] * 7, PLACE)] + [
    "{type:damage_source_properties,predicate:{tags:[{id:'is_fire',expected:1b}],source_entity:{},direct_entity:{entity_type:pig},is_direct:1b}}", "{type:environment_attribute_check,attribute:'gameplay/sky_light_level',value:15f}", "{type:environment_attribute_check,attribute:'gameplay/bed_rule',value:{}}", "{type:time_check,clock:overworld,period:24000L,value:{min:0,max:24000}}",
    "{type:match_block,blocks:[stone],state:{a:b},nbt:{},predicates:{},components:{}}", "{type:match_tool,predicate:{items:stone,count:{min:1}}}", "{type:random_chance_with_enchanted_bonus,unenchanted_chance:0f,enchanted_chance:{type:linear,base:1f,per_level_above_first:0f},enchantment:looting}",
]
WHOLE = INTS + [
    "{type:weighted_list,distribution:[{data:3,weight:1}]}", "{type:weighted_list,distribution:[{data:{type:score,target:this,score:values},weight:1},{data:2,weight:0}]}", "{type:number_dispatcher,cases:[{condition:{type:random_chance,chance:0f},value:1},{condition:{type:random_chance,chance:1f},value:2}],default:3}", "{type:number_dispatcher,cases:[],default:3}", "{type:number_dispatcher,cases:[]}",
    "{type:storage,storage:'parity:s',path:'c.f'}", "{type:storage,storage:'parity:s',path:'l[]',fallback:4}", "{type:storage,storage:'parity:s',path:'c.x',fallback:4}", "{type:storage,storage:'a:b',path:x}", "{type:environment_attribute,attribute:'gameplay/sky_light_level'}", "{type:div,left:7,right:0}", "{type:div,left:-7,right:2}", "{type:floor_div,left:-7,right:2}", "{type:mod,left:-7,right:2}", "{type:avg,inputs:[1,2]}",
    "{type:min,inputs:[]}", "{type:abs,input:-3}", "{type:negate,input:3}", "{type:square,input:3}", "{type:cube,input:3}", "{type:sign,input:-3}", "{type:conditional,condition:{type:random_chance,chance:0f},on_true:1}", "{type:uniform,min:5,max:4}", "{type:pow,base:2,exponent:-1}", "{type:pow,base:3,exponent:40}", "{type:mul,inputs:[100000,100000]}", "{type:from_float,input:1e20f}", "{type:score,target:{type:context,target:this},score:nothing}",
    "{type:score,target:attacker,score:values}", "{type:clamp,value:5,min:1,max:3}",
]
BROKEN = FLOATS + [
    "{type:weighted_list,distribution:[{data:0.5f,weight:1}]}", "{type:number_dispatcher,cases:[{condition:{type:random_chance,chance:1f},value:0.5f}],default:3}", "{type:conditional,condition:{type:random_chance,chance:0f},on_true:1f}", "{type:storage,storage:'parity:s',path:n,fallback:1f}", "{type:storage,storage:'parity:s',path:x,fallback:1.5f}", "{type:environment_attribute,attribute:'visual/fog_start_distance'}",
    "{type:div,left:1f,right:0f}", "{type:mod,left:-7.5f,right:2f}", "{type:pow,base:2f,exponent:0.5f}", "{type:length,inputs:[3f,4f]}", "{type:min,inputs:[]}", "{type:enchantment_level,amount:{type:linear,base:1f,per_level_above_first:1f}}", "{type:mul,inputs:[1e30f,1e30f]}",
] + ["{type:%s,input:%s}" % (n, v) for n in "abs sqrt sin cos tan asin acos atan square cube cbrt round floor ceil truncate frac log log2 log10 exp negate reciprocal sign degrees radians".split() for v in ("0.3f", "-1.5f")]
RANGES = ["container.*", "container.0", "container.5", "container.%d-3" % 1, "weapon.mainhand", "contents", "armor.*", "container.26"]
SLOTS = RANGES[:3] + ["{type:slot_range,slots:'%s'}" % r for r in RANGES] + ["{type:slot_range,source:%s,slots:'%s'}" % (s, r) for s in ("this", "container", "block_entity") for r in ("container.*", "weapon.mainhand", "contents", "weapon.*")] + ["{type:empty}", "[]", "'a:b'"]
INNER = ["{type:slot_range,slots:'container.*'}", "{type:slot_range,slots:'container.1'}", "{type:slot_range,slots:'container.2'}", "{type:slot_range,slots:'container.4'}", "{type:empty}"]
SLOTS += ["{type:contents,component:%s,slot_source:%s}" % (h, s) for h in HOLDS for s in INNER] + ["{type:filtered,item_filter:%s,slot_source:%s}" % (f, s) for f in ("{items:stone}", "{count:{min:2}}", "{}") for s in INNER[:2] + ["{type:contents,component:container,slot_source:%s}" % INNER[0]]]
SLOTS += ["{type:limit_slots,limit:%d,slot_source:%s}" % (n, s) for n in (1, 3) for s in (INNER[0], "{type:contents,component:bundle_contents,slot_source:%s}" % INNER[0])] + ["{type:group,terms:[%s,%s]}" % (a, b) for a, b in zip(INNER[1:4], INNER[2:5])] + ["{type:contents,component:container,slot_source:{type:contents,component:container,slot_source:%s}}" % INNER[0], "{type:group,terms:[]}"]
STORE = "[{Slot:0b,id:stone,count:3},{Slot:1b,id:bundle,count:1,components:{bundle_contents:[{id:stone,count:2},{id:dirt}]}},{Slot:2b,id:shulker_box,count:1,components:{container:[{slot:1,item:{id:stone,count:5}},{slot:3,item:{id:chest,components:{container:[{slot:0,item:{id:egg,count:16}}]}}}]}},{Slot:4b,id:crossbow,count:1,components:{charged_projectiles:[{id:arrow},{id:spectral_arrow}]}},{Slot:5b,id:dirt,count:64},{Slot:26b,id:egg,count:2}]"
USES = [
    "item replace block 2 -50 0 container.* from block 0 -50 0 %s", "item replace block 2 -50 0 container.3 from block 0 -50 0 %s", "item fill block 2 -50 0 container.* from block 0 -50 0 %s", "item override block 2 -50 0 container.* from block 0 -50 0 %s", "item replace block 0 -50 0 %s with egg 2", "item fill block 0 -50 0 %s with stone 5", "item override block 0 -50 0 %s with egg 40", "item replace block 0 -50 0 %s with air",
    "item replace block 0 -50 0 %s from entity @s weapon.mainhand", "item replace block 0 -50 0 %s from block 2 -50 0 container.*", "item modify block 0 -50 0 %s {type:set_count,count:4}", "item modify block 0 -50 0 %s {type:set_name,name:n}", "item modify block 0 -50 0 %s {type:discard}", "execute if items block 0 -50 0 %s stone", "execute if items block 0 -50 0 %s *", "execute if slots block 0 -50 0 %s",
    "item replace entity @s weapon.offhand from block 0 -50 0 %s", "item replace entity @s %s with egg", "item replace block 2 -50 0 container.* from block 0 -50 0 %s {type:set_count,count:1,add:1b}",
]


def modifiers(a, rng):
    names = [n for n in GOOD if not a.c or n in a.c.split(",")]
    form = lambda n, v: "{type:%s%s%s}" % (n, "," if v else "", v)  # noqa: E731
    uses = [(item, form(n, v)) for n in names for v in GOOD[n] for item in rng.sample(ITEMS, 5)]
    # (With conditions, on what shows that they held.)
    uses += [("stone 3", "{type:set_count,count:5,condition:%s}" % c) for c in WHEN if not a.c]
    uses += [("stone 3", "{type:set_count,count:5,condition:[%s]}" % ",".join(WHEN[1:3]))] if not a.c else []
    for _ in range(a.n):
        n = rng.choice(names)
        m = form(n, rng.choice(GOOD[n]))
        if rng.random() < 0.2:
            m = m[:-1] + ",condition:%s}" % rng.choice(WHEN)
        uses.append((rng.choice(ITEMS), mutate(rng, m) if rng.random() < 0.8 else m))
    look = "data get block 0 -50 0 Items"
    for item, m in uses:
        if a.t:
            table = "{pools:[{rolls:1,entries:[{type:item,name:%s,modifier:%s}]}]}" % (item.split("[")[0].split(" ")[0], m)
            yield f"{item} <- {m}", ["data modify block 0 -50 0 Items set value []", f"execute as @e[tag=who] run loot replace block 0 -50 0 container.0 loot {table}", look]
        else:
            yield f"{item} <- {m}", [f"item replace block 0 -50 0 container.0 with {item}", f"execute as @e[tag=who] run item modify block 0 -50 0 container.0 {m}", look]


def changed(a, rng, good):
    """The good ones, then more of them with changes."""
    yield from good
    for _ in range(a.n):
        yield mutate(rng, rng.choice(good))


def conditions(a, rng):
    for c in changed(a, rng, WHEN):
        yield c, [f"execute as @e[tag=who] at @s if predicate {c}"]


def numbers(a, rng):
    for kind, good in (("integer", WHOLE), ("float", BROKEN)):
        for c in changed(a, rng, good):
            yield c, [f"execute as @e[tag=who] run compute default {kind} {c}"]


def slots(a, rng):
    fresh = ["data modify block 0 -50 0 Items set value " + STORE, "data modify block 2 -50 0 Items set value [{Slot:1b,id:dirt,count:60},{Slot:3b,id:egg,count:3}]", "item replace entity @e[tag=who] weapon.offhand with air"]
    look = ["data get block 0 -50 0 Items", "data get block 2 -50 0 Items", "data get entity @e[tag=who,limit=1] equipment"]
    good = [(s, u) for s in SLOTS for u in USES]
    for s, u in good + [(mutate(rng, s) if s[0] == "{" else s, u) for s, u in rng.choices(good, k=a.n)]:
        yield u % s, [fresh[0], "execute as @e[tag=who] run " + u % s, *look, *fresh[1:]]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("vanilla", type=int)
    ap.add_argument("flint", type=int)
    ap.add_argument("-n", type=int, default=2000)
    ap.add_argument("-s", type=int, default=1)
    ap.add_argument("-c", default="")
    ap.add_argument("-t", action="store_true")
    ap.add_argument("-w", choices=["when", "numbers", "slots"])
    ap.add_argument("-v", action="store_true")
    ap.add_argument("-m", type=int, default=40, help="how many differences to print")
    a = ap.parse_args()
    rng = random.Random(a.s)
    tests = {None: modifiers, "when": conditions, "numbers": numbers, "slots": slots}[a.w](a, rng)
    tests = list(tests)
    servers = [Rcon(a.vanilla, "parity"), Rcon(a.flint, "parity")]
    for s in servers:
        s.cmd("kill @e[tag=who]")
    time.sleep(1.5)  # (The next one has the same UUID.)
    for s in servers:
        for c in ("forceload add 0 0", "setblock 0 -50 0 air", "setblock 0 -50 0 chest", "setblock 2 -50 0 air", "setblock 2 -50 0 chest", "scoreboard objectives remove values", "scoreboard objectives add values dummy", "scoreboard players set Bob values 4",
                  "summon pig 3 -50 3 {Tags:[who],CustomName:Piggy,variant:cold,UUID:[I;1,2,3,4],NoAI:1b,NoGravity:1b,PersistenceRequired:1b,data:{a:1,b:[1,2,{c:3}]},equipment:{mainhand:{id:diamond}}}",
                  "scoreboard players set @e[tag=who] values 7", "data merge storage parity:s {n:5,l:[1,2],c:{f:0.5f,x:'y'}}", "gamerule advance_time false", "gamerule advance_weather false", "weather clear", "time set 0"):
            s.cmd(c)
    differ, fine, bad = 0, 0, {}
    for name, commands in tests:
        if max(map(len, commands)) > 1300:
            continue
        got = [[s.cmd(c) for c in commands] for s in servers]
        fine += got[0][1 if len(got[0]) > 1 else 0].startswith(("Modified", "Dropped", "Test", "Replaced", "Computed", "Filled", "Overrode"))
        if a.v:
            print(name, "\n   ", got[0][1:])
        if got[0] != got[1]:
            differ += 1
            kind = re.search(r"type:'?(?:minecraft:)?([a-z_]+)", name)
            bad[kind and kind[1]] = bad.get(kind and kind[1], 0) + 1
            if differ <= a.m:
                print(f"{name}\n  vanilla: {' | '.join(got[0])}\n  flint:   {' | '.join(got[1])}")
    print(f"{len(tests)} uses ({fine} of them did something), {differ} with another result {bad or ''}")
    sys.exit(differ > 0)


if __name__ == "__main__":
    main()
