#!/usr/bin/env python3
"""Compare what Flint and vanilla say to values typed for item components.

    item_values.py <vanilla rcon port> <flint rcon port> [-n COUNT] [-s SEED] [-c NAME,...]
                   [-p | -d] [-v]
    item_values.py <vanilla rcon port> <flint rcon port> -w texts|styles|dialogs [-n COUNT]

Both servers run flat worlds with RCON (password "parity"). Every component has some good
values below; from them come COUNT more with one or two things changed (another kind of value,
a number out of range, a field left out or too many). Each is given to an item in a chest, and
the answer, and what the chest then holds, have to be the same on both. -p does the same with
item predicates (`execute if items`), asking each of a dozen items; -d with items
written out in the data of a chest and of an item that lies there; -w with texts, styles and dialogs typed in commands; -v
prints every value tried.
"""

import argparse
import random
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from vanilla_run import Rcon  # noqa: E402

TEXTS = [
    '"plain"', "{text:'a',color:red,bold:true}", "{text:'a',color:'#ff00aa',extra:['b',{text:'c'}]}", "['a','b',{text:c,italic:1b}]",
    "{translate:'item.minecraft.stone',with:[1,'x',{text:y}],fallback:'f'}", "{keybind:'key.jump'}", "{score:{name:'a',objective:'b'}}",
    "{selector:'@a[limit=1]',separator:', '}", "{nbt:'Items[0].id',block:'~ ~1 ~',interpret:true}", "{nbt:'a.b',storage:'x:y',plain:1b}",
    "{nbt:'a',entity:'@s',separator:'-'}", "{type:text,text:'q'}", "{type:translatable,translate:'q'}",
    "{text:a,click_event:{action:open_url,url:'https://a.b/c'}}", "{text:a,click_event:{action:run_command,command:'/say hi'}}",
    "{text:a,click_event:{action:suggest_command,command:'x'}}", "{text:a,click_event:{action:change_page,page:3}}",
    "{text:a,click_event:{action:copy_to_clipboard,value:'v'}}", "{text:a,click_event:{action:custom,id:'a:b',payload:{x:1}}}",
    "{text:a,hover_event:{action:show_text,value:'h'}}", "{text:a,hover_event:{action:show_item,id:stone,count:2,components:{damage:3}}}",
    "{text:a,hover_event:{action:show_entity,id:pig,uuid:[I;1,2,3,4],name:'n'}}",
    "{text:a,hover_event:{action:show_entity,id:pig,uuid:'00000000-0000-0001-0000-000000000002'}}",
    "{text:a,shadow_color:-1,underlined:1b,strikethrough:0b,obfuscated:1b,insertion:i,font:'x:y'}", "{text:a,shadow_color:[1f,0.5f,0f,1f]}",
    "{object:atlas,sprite:'item/stone'}", "{object:player,player:{name:'Bob'},hat:0b}", "{sprite:'item/stone',atlas:'items'}", "{player:'Bob'}",
    "''", "{text:''}", "[{text:a,color:blue},'b']", "{text:a,extra:[{text:b,extra:['c']}]}",
]
SOUNDS = ["'item.armor.equip_iron'", "{sound_id:'a:b',range:3f}", "{sound_id:'x'}"]
ITEMS = ["{id:stone}", "{id:diamond,count:3}", "'dirt'", "{id:stick,components:{damage:4,'!max_stack_size':{}}}",
         "{id:'minecraft:apple',count:2,components:{custom_name:'hi',food:{nutrition:1,saturation:2}}}"]
EFFECTS = ["{id:speed}", "{id:poison,duration:100,amplifier:2,ambient:1b,show_particles:0b}", "{id:luck,show_icon:0b,hidden_effect:{duration:5,amplifier:1}}"]
CONSUME = ["{type:apply_effects,effects:[%s],probability:0.5f}" % EFFECTS[1], "{type:clear_all_effects}", "{type:remove_effects,effects:'speed'}",
           "{type:remove_effects,effects:[speed,luck]}", "{type:teleport_randomly,diameter:3f,directional_particles:0b}", "{type:play_sound,sound:%s}" % SOUNDS[0]]
MATCH = ["{items:stone}", "{items:[stone,dirt],count:3}", "{items:'#planks',count:{min:1,max:4}}", "{count:{min:2,max:2}}", "{components:{damage:3,rarity:epic}}",
         "{predicates:{damage:{durability:{min:1}},food:{}}}", "{predicates:{enchantments:[{enchantments:sharpness,levels:{min:2}}]}}", "{}"]
BLOCKS = ["{blocks:stone}", "{blocks:'#logs',state:{axis:x}}", "{blocks:[stone,dirt],nbt:{a:1}}", "{state:{age:{min:'1',max:'3'}},nbt:'{b:2}'}", "{}",
          "[{blocks:stone},{blocks:dirt}]", "[{blocks:stone}]", "{predicates:{damage:{damage:3}}}", "{blocks:chest,predicates:{lore:{}},components:{rarity:epic}}"]
EXPLOSIONS = ["{shape:star}", "{shape:burst,colors:[I;1,2],fade_colors:[3,4],has_trail:1b,has_twinkle:true}", "{shape:small_ball,colors:[],has_trail:0b}"]
DYES = ["red", "light_blue", "'black'"]
DATA = ["{}", "{a:1,b:[1,2]}", "'{a:1}'", "{x:{y:'z'}}"]
SIGNS = ["{messages:['a','','','d']}", "{messages:['a','b','c',{text:d,color:red}],color:red,has_glowing_text:1b}",
         "{messages:['a','b','c','d'],filtered_messages:['a','','','']}", "{messages:['a','b','c','d'],filtered_messages:['a','b','c','d']}"]
TRIMMED = ["iron", "{palette_id:'a:b',description:'x'}"]


def reg(*names):
    return [f"'{n}'" for n in names] + ["'nope:nope'"]


GOOD = {
    "custom_data": DATA,
    "bucket_entity_data": DATA,
    "max_stack_size": ["1", "64", "99"],
    "max_damage": ["1", "500"],
    "damage": ["0", "5"],
    "repair_cost": ["0", "3"],
    "unbreakable": ["{}"],
    "intangible_projectile": ["{}"],
    "glider": ["{}"],
    "waxed": ["{}"],
    "use_effects": ["{}", "{can_sprint:true,interact_vibrations:0b,speed_multiplier:0.5f}", "{can_sprint:0b,speed_multiplier:0.2f}"],
    "custom_name": TEXTS,
    "item_name": TEXTS[:4],
    "minimum_attack_charge": ["0.5f", "1"],
    "damage_type": reg("fall", "lava"),
    "item_model": ["stone", "'a:b/c'"],
    "tooltip_style": ["stone", "'a:b/c'"],
    "note_block_sound": ["stone", "'a:b/c'"],
    "lore": ["[]", "['a','b']", "[{text:a,color:red},'b']", "['a','b','a']"],
    "rarity": ["common", "epic"],
    "enchantments": ["{}", "{sharpness:3}", "{sharpness:3,'minecraft:unbreaking':1}", "{sharpness:3,'minecraft:sharpness':1}", "{mending:255,looting:1,smite:4}"],
    "stored_enchantments": ["{}", "{sharpness:3}", "{fortune:2,'minecraft:unbreaking':1}"],
    "can_place_on": BLOCKS,
    "can_break": BLOCKS,
    "attribute_modifiers": [
        "[]", "[{type:armor,id:'a:b',amount:1.5,operation:add_value}]",
        "[{type:attack_damage,id:x,amount:3,operation:add_multiplied_base,slot:mainhand,display:{type:hidden}}]",
        "[{type:scale,id:x,amount:3,operation:add_multiplied_total,slot:any,display:{type:override,value:'t'}},{type:luck,id:y,amount:1,operation:add_value,display:{type:default}}]",
    ],
    "custom_model_data": ["{}", "{floats:[1f,2f],flags:[1b,0b],strings:[a,b],colors:[1,[1f,0f,0.5f]]}", "{colors:[I;1,2]}"],
    "tooltip_display": ["{}", "{hide_tooltip:1b}", "{hidden_components:[lore,damage,lore],split_lines:0b}"],
    "enchantment_glint_override": ["true", "0b"],
    "food": ["{nutrition:1,saturation:2}", "{nutrition:0,saturation:0.5f,can_always_eat:1b}"],
    "consumable": ["{}", "{consume_seconds:1.6f,animation:eat}", "{consume_seconds:3,animation:drink,sound:%s,has_consume_particles:0b,on_consume_effects:[%s,%s]}" % (SOUNDS[1], CONSUME[0], CONSUME[1])]
    + ["{on_consume_effects:[%s]}" % c for c in CONSUME],
    "use_remainder": ITEMS,
    "sulfur_cube_content": ITEMS,
    "use_cooldown": ["{seconds:1f}", "{seconds:0.5,cooldown_group:'a:b'}"],
    "damage_resistant": ["{types:'#is_fire'}", "{types:lava}", "{types:[lava,fall]}"],
    "tool": ["{rules:[]}", "{rules:[{blocks:'#mineable/pickaxe',speed:3f,correct_for_drops:1b},{blocks:[stone]}],default_mining_speed:2f,damage_per_block:3,can_destroy_blocks_in_creative:0b}"],
    "weapon": ["{}", "{item_damage_per_attack:2,disable_blocking_for_seconds:5f}"],
    "attack_range": ["{}", "{min_reach:1f,max_reach:4f,min_creative_reach:1f,max_creative_reach:6f,hitbox_margin:0.5f,mob_factor:1.5f}", "{max_reach:3f}"],
    "enchantable": ["{value:5}"],
    "equippable": [
        "{slot:head}", "{slot:chest,equip_sound:%s,asset_id:'a:b',camera_overlay:'c:d',allowed_entities:'#skeletons',dispensable:0b,swappable:0b,damage_on_hurt:0b,equip_on_interact:1b,can_be_sheared:1b,shearing_sound:%s}" % (SOUNDS[0], SOUNDS[1]),
        "{slot:body,allowed_entities:[pig,cow]}",
    ],
    "repairable": ["{items:stick}", "{items:'#planks'}", "{items:[stick,stone]}"],
    "death_protection": ["{}", "{death_effects:[%s,%s]}" % (CONSUME[0], CONSUME[5])],
    "blocks_attacks": [
        "{}", "{block_delay_seconds:1f,disable_cooldown_scale:2f,damage_reductions:[{base:1f,factor:0.5f},{type:'#is_fire',base:0,factor:1,horizontal_blocking_angle:45f}],item_damage:{threshold:3f,base:1f,factor:0.5f},bypassed_by:'#bypasses_shield',block_sound:%s,disabled_sound:%s}" % (SOUNDS[0], SOUNDS[2]),
        "{damage_reductions:[{base:0f,factor:1f}],item_damage:{threshold:1f,base:0f,factor:1f}}", "{damage_reductions:[]}",
    ],
    "piercing_weapon": ["{}", "{deals_knockback:0b,dismounts:1b,sound:%s,hit_sound:%s}" % (SOUNDS[0], SOUNDS[1])],
    "kinetic_weapon": ["{}", "{contact_cooldown_ticks:5,delay_ticks:3,dismount_conditions:{max_duration_ticks:4,min_speed:1f},knockback_conditions:{max_duration_ticks:4,min_relative_speed:2f},damage_conditions:{max_duration_ticks:1},forward_movement:0.3f,damage_multiplier:2f,sound:%s,hit_sound:%s}" % (SOUNDS[0], SOUNDS[1])],
    "attack_animation": ["{}", "{type:stab,duration:3}", "{type:whack,duration:6}"],
    "interact_animation": ["{}", "{type:none,duration:0}"],
    "block_transformer": reg("flattening", "tilling", "waxing"),
    "villager_food": ["{nutrition:4}"],
    "dispense_behavior": reg("equip", "ignite") + ["[{type:equip}]", "[{type:drop_item},{type:ignite}]", "[]"],
    "dye": DYES, "base_color": DYES, "wolf/collar": DYES, "cat/collar": DYES, "sheep/color": DYES, "shulker/color": DYES, "cushion/color": DYES,
    "tropical_fish/base_color": DYES, "tropical_fish/pattern_color": DYES,
    "dyed_color": ["123", "[1f,0.5f,0f]", "-1"],
    "map_id": ["3", "-1"],
    "map_decorations": ["{}", "{a:{type:red_x,x:1,z:2.5,rotation:90f}}", "{a:{type:player,x:1d,z:2d,rotation:0f},b:{type:mansion,x:0,z:0,rotation:0}}"],
    "charged_projectiles": ["[]", "[{id:arrow}]", "[%s,%s]" % (ITEMS[1], ITEMS[3])],
    "bundle_contents": ["[]", "[{id:arrow}]", "[%s,%s]" % (ITEMS[1], ITEMS[4])],
    "potion_contents": ["{}", "swiftness", "{potion:swiftness}", "{potion:'minecraft:healing',custom_color:3,custom_name:x,custom_effects:[%s,%s]}" % (EFFECTS[1], EFFECTS[2])] + ["{custom_effects:[%s]}" % e for e in EFFECTS],
    "potion_duration_scale": ["0.5f", "2"],
    "suspicious_stew_effects": ["[]", "[{id:speed}]", "[{id:speed,duration:160},{id:luck,duration:3}]"],
    "writable_book_content": ["{}", "{pages:['a',{raw:b},{raw:c,filtered:d}]}", "{pages:[]}"],
    "written_book_content": ["{title:t,author:a}", "{title:{raw:t,filtered:u},author:a,generation:2,pages:['x',{raw:{text:y,color:red}},{raw:'z',filtered:'w'}],resolved:1b}"],
    "trim": ["{material:iron,pattern:vex}", "{material:%s,pattern:{asset_id:'a:b',description:'x',decal:1b}}" % TRIMMED[1], "{material:gold,pattern:{asset_id:'a:b',description:{translate:x}}}"],
    "provides_trim_material": TRIMMED,
    "debug_stick_state": ["{}", "{oak_log:axis}", "{'minecraft:oak_stairs':facing,furnace:lit}"],
    "entity_data": ["{id:pig}", "{id:'minecraft:pig',a:1}", "'{id:cow}'"],
    "block_entity_data": ["{id:chest}", "{id:'minecraft:furnace',a:1}"],
    "instrument": ["ponder_goat_horn", "{sound_event:%s,use_duration:2f,range:3f,description:'x'}" % SOUNDS[1], "{sound_event:%s,use_duration:2f,range:3f,durability_damage:2,description:{text:x,bold:1b}}" % SOUNDS[0]],
    "ominous_bottle_amplifier": ["0", "4"],
    "jukebox_playable": reg("cat", "pigstep"),
    "provides_banner_patterns": ["'#pattern_item/creeper'", "creeper", "[creeper,skull]", "[]"],
    "recipes": ["[]", "[stick,'a:b']"],
    "lodestone_tracker": ["{}", "{target:{dimension:overworld,pos:[I;1,2,3]},tracked:0b}", "{target:{dimension:'the_nether',pos:[1,2,3]}}"],
    "firework_explosion": EXPLOSIONS,
    "fireworks": ["{}", "{flight_duration:3,explosions:[%s,%s]}" % (EXPLOSIONS[1], EXPLOSIONS[2])],
    "profile": ["Bob", "{}", "{name:Bob}", "{id:[I;1,2,3,4]}", "{id:[I;1,2,3,4],name:Bob}", "{name:Bob,properties:[{name:textures,value:v,signature:s}],texture:'a:b',model:slim}", "{id:[I;1,2,3,4],name:Bob,properties:{textures:[v,w],x:[y]},cape:c,elytra:'d:e'}"],
    "banner_patterns": ["[]", "[{pattern:creeper,color:red}]", "[{pattern:{asset_id:'a:b',translation_key:k},color:red},{pattern:'minecraft:skull',color:blue}]"],
    "pot_decorations": ["{}", "{back:brick,left:{id:brick},right:'angler_pottery_sherd',front:%s}" % ITEMS[3]],
    "container": ["[]", "[{slot:0,item:%s},{slot:3,item:%s}]" % (ITEMS[0], ITEMS[3]), "[{slot:3,item:{id:stone}},{slot:1,item:{id:dirt,count:5}},{slot:3,item:'stick'}]"],
    "block_state": ["{}", "{axis:x,b:c}"],
    "bees": ["[]", "[{entity_data:{id:bee},ticks_in_hive:3,min_ticks_in_hive:5}]"],
    "lock": MATCH,
    "container_loot": ["{loot_table:'chests/village/village_temple'}", "{loot_table:'a:b',seed:5}", "{loot_table:'a:b',seed:0}"],
    "break_sound": SOUNDS,
    "compostable": ["{layers:3}", "{layers:'compostable/low'}"],
    "cooking_fuel": ["{burn_time:3,speed_multiplier:1f}", "{burn_time:'a:b',speed_multiplier:'c:d'}"],
    "brewing_fuel": ["{uses:3,speed_multiplier:1f}"],
    "mob_visibility": ["{targeting_entity_types:'#skeletons',visibility:0.5f}", "{targeting_entity_types:pig,visibility:3}"],
    "villager/variant": reg("desert", "plains"),
    "wolf/variant": reg("ashen", "pale"),
    "wolf/sound_variant": reg("classic", "sad"),
    "fox/variant": ["red", "snow"], "salmon/size": ["small", "large"], "parrot/variant": ["red_blue", "gray"], "tropical_fish/pattern": ["kob", "clayfish"],
    "mooshroom/variant": ["red", "brown"], "rabbit/variant": ["brown", "evil"], "horse/variant": ["white", "dark_brown"], "llama/variant": ["creamy", "gray"], "axolotl/variant": ["lucy", "blue"],
    "pig/variant": reg("cold", "warm"), "pig/sound_variant": reg("classic"), "cow/variant": reg("cold", "warm"), "cow/sound_variant": reg("classic"),
    "chicken/variant": reg("cold", "warm"), "chicken/sound_variant": reg("classic"), "zombie_nautilus/variant": reg("temperate", "warm"), "frog/variant": reg("cold", "warm"),
    "painting/variant": reg("kebab", "pointer"), "cat/variant": reg("tabby", "red"), "cat/sound_variant": reg("classic"),
    "provides_pottery_pattern": reg("angler", "blank"),
    "sign_text_front": SIGNS, "sign_text_back": SIGNS[:1],
}
RANGE = ["{min:1,max:3}", "2", "{min:2}", "{max:4}", "{}"]
DOUBLES = ["{min:1.5,max:3}", "2.5", "{min:2}", "{max:4d}", "{}"]


def collection(tests):
    a, b = tests[0], tests[-1]
    return ["{}", "{contains:[%s]}" % a, "{contains:[%s,%s],size:2}" % (a, b), "{count:[{test:%s,count:{min:1}}],size:{max:3}}" % b]


# What `~` may be given in an item predicate.
TESTS = {
    "count": RANGE,
    "damage": ["{}", "{durability:{min:1}}", "{damage:3,durability:{min:1,max:5}}"],
    "enchantments": ["[]", "[{}]", "[{enchantments:sharpness,levels:{min:2}}]", "[{enchantments:[sharpness,smite]},{levels:3}]"],
    "stored_enchantments": ["[]", "[{enchantments:'#curse',levels:{min:2}}]"],
    "potion_contents": ["{}", "{potions:swiftness}", "{potions:[swiftness,healing]}"] + ["{effects:%s}" % c for c in collection(["{speed:{amplifier:{min:1}}}", "{luck:{ambient:1b,duration:{max:100}}}"])],
    "custom_data": DATA,
    "container": ["{}"] + ["{items:%s}" % c for c in collection(MATCH)],
    "bundle_contents": ["{}"] + ["{items:%s}" % c for c in collection(MATCH)],
    "firework_explosion": ["{}", "{shape:star,has_twinkle:1b,has_trail:0b}"],
    "fireworks": ["{}", "{flight_duration:{min:1}}"] + ["{explosions:%s}" % c for c in collection(["{shape:star}", "{has_trail:1b}"])],
    "writable_book_content": ["{}"] + ["{pages:%s}" % c for c in collection(["'a'", "'b'"])],
    "written_book_content": ["{}", "{author:a,title:t,generation:{max:2},resolved:1b}"] + ["{pages:%s}" % c for c in collection(["'a'", "{text:b,color:red}"])],
    "attribute_modifiers": ["{}"] + ["{modifiers:%s}" % c for c in collection(["{attribute:armor}", "{id:'a:b',amount:{min:1},operation:add_value,slot:mainhand}"])],
    "trim": ["{}", "{material:iron}", "{pattern:[vex,wild],material:gold}"],
    "jukebox_playable": ["{}", "{song:cat}", "{song:[cat,pigstep]}"],
    "villager/variant": ["desert", "[desert,plains]"],
    "food": ["{}"],
    "max_damage": ["{}"],
}
# The items that are tested.
ASKED = [
    "stone 3",
    "apple[custom_data={a:1,b:[1,2]}] 2",
    "diamond_sword[damage=1560,enchantments={sharpness:3,unbreaking:1}]",
    "enchanted_book[stored_enchantments={binding_curse:2,fortune:3}]",
    "potion[potion_contents={potion:swiftness,custom_effects:[{id:luck,duration:5,ambient:1b,amplifier:2}]}]",
    "chest[container=[{slot:0,item:{id:stone,count:3}},{slot:1,item:{id:dirt,components:{damage:3,rarity:epic}}}]]",
    "bundle[bundle_contents=[{id:diamond_sword,components:{enchantments:{sharpness:2}}},{id:stone}]]",
    "firework_star[firework_explosion={shape:star,has_twinkle:1b}]",
    "firework_rocket[fireworks={flight_duration:3,explosions:[{shape:star},{shape:burst,has_trail:1b}]}]",
    "writable_book[writable_book_content={pages:['a','b']}]",
    "written_book[written_book_content={title:t,author:a,generation:1,resolved:1b,pages:['a',{text:b,color:red}]}]",
    "iron_chestplate[trim={material:iron,pattern:vex}]",
    "music_disc_cat",
    "stick[villager/variant=desert,attribute_modifiers=[{type:armor,id:'a:b',amount:3,operation:add_value,slot:mainhand}],food={nutrition:1,saturation:2}]",
]
# What else is typed in commands, and the command that says most about it.
STYLES = ["{" + s.split(",", 1)[1] for s in TEXTS if s.startswith("{text:a,") and "extra" not in s] + ["{}", "{bold:1b,color:gold,italic:0b}"]
BUTTONS = [
    "{label:'go'}", "{label:{text:a,color:red},tooltip:t,width:20}", "{label:a,action:{type:open_url,url:'https://a.b/c'}}",
    "{label:a,action:{type:run_command,command:'say hi'}}", "{label:a,action:{type:suggest_command,command:x}}", "{label:a,action:{type:change_page,page:2}}",
    "{label:a,action:{type:copy_to_clipboard,value:v}}", "{label:a,action:{type:custom,id:'a:b',payload:{x:1}}}",
    "{label:a,action:{type:show_dialog,dialog:{type:notice,title:in}}}", "{label:a,action:{type:show_dialog,dialog:server_links}}",
    "{label:a,action:{type:'dynamic/run_command',template:'say $(a) and $(b_2)'}}", "{label:a,action:{type:'dynamic/custom',id:'a:b',additions:{q:1}}}",
]
INPUTS = [
    "{type:boolean,key:a,label:l,initial:1b,on_true:yes,on_false:no}", "{type:number_range,key:b_1,label:l,start:0,end:10,initial:3,step:0.5,width:100,label_format:'a.b'}",
    "{type:number_range,key:c,label:l,start:5,end:-5}", "{type:single_option,key:d,label:l,label_visible:0b,options:['x',{id:y,display:{text:why},initial:1b}]}",
    "{type:text,key:e,label:l,initial:abc,max_length:5,multiline:{max_lines:3,height:40}}", "{type:text,key:f,label:l,width:300}",
]
BODIES = [
    "{type:plain_message,contents:'hello',width:300}", "{type:item,item:{id:stone,count:2},description:'d',show_decorations:0b,show_tooltip:0b,width:20,height:30}",
    "{type:item,item:'dirt',description:{contents:{text:d},width:9}}",
]
DIALOGS = (
    ["{type:notice,title:t}", "{type:confirmation,title:t,yes:{label:y},no:{label:n}}", "{type:server_links,title:t,columns:1,button_width:9,exit_action:{label:x}}",
     "{type:dialog_list,title:t,dialogs:server_links}", "{type:dialog_list,title:t,dialogs:'#pause_screen_additions'}",
     "{type:dialog_list,title:t,dialogs:[server_links,{type:notice,title:u}],columns:3}", "{type:dialog_list,title:t,dialogs:{type:notice,title:u}}",
     "{type:notice,title:t,external_title:e,can_close_with_escape:0b,pause:0b,after_action:none,body:[%s],inputs:[%s]}" % (",".join(BODIES), ",".join(INPUTS)),
     "{type:multi_action,title:t,actions:[%s],columns:4,after_action:wait_for_response}" % ",".join(BUTTONS)]
    + ["{type:notice,title:t,action:%s}" % b for b in BUTTONS]
    + ["{type:notice,title:t,inputs:[%s]}" % b for b in INPUTS]
    + ["{type:notice,title:t,body:%s}" % b for b in BODIES]
)
TYPED = {
    "texts": (TEXTS, ["bossbar set parity:values name '-'", "bossbar set parity:values name {}", "bossbar set parity:values name {}"]),
    "styles": (STYLES, ["scoreboard objectives modify values numberformat blank", "scoreboard objectives modify values numberformat styled {}"]),
    "dialogs": (DIALOGS, ["dialog show @a {}"]),
}
WRONG = ["1", "-1", "0", "500", "1.5f", "-2.5d", "true", "x", "'BAD id'", "'a:b'", "''", "'#planks'", "[]", "[1]", "[1,'a']", "['a']", "[{}]", "{}", "{a:1}", "[I;1,2]", "[I;1,2,3,4,5]", "[B;1b]", "3000000000L",
         "'{a:'", "'x y'", "stone", "'%s'" % ("y" * 40), "[1,2,3]", "[1.0f,2.0f,3.0f,4.0f]", "{id:stone,count:200}", "{id:air}", "{type:nope}", "100.5", "[[1],[2]]"]


class Value:
    """SNBT read into Python: ('c', {k: v}), ('l', [..]) or ('v', text)."""

    def __init__(self, s):
        self.s, self.i = s, 0
        self.tree = self.value()
        assert self.i == len(s), (s, self.i)

    def token(self, stop):
        s, start = self.s, self.i
        if s[self.i] in "'\"":
            q = s[self.i]
            self.i += 1
            while s[self.i] != q:
                self.i += 1
            self.i += 1
        else:
            while self.i < len(s) and s[self.i] not in stop:
                self.i += 1
        return s[start:self.i]

    def value(self):
        s = self.s
        if s[self.i] == "{":
            self.i += 1
            out = []
            while s[self.i] != "}":
                k = self.token(":")
                self.i += 1
                out.append((k, self.value()))
                if s[self.i] == ",":
                    self.i += 1
            self.i += 1
            return ("c", out)
        if s[self.i] == "[" and s[self.i + 1 : self.i + 3] not in ("I;", "B;", "L;"):
            self.i += 1
            out = []
            while s[self.i] != "]":
                out.append(self.value())
                if s[self.i] == ",":
                    self.i += 1
            self.i += 1
            return ("l", out)
        if s[self.i] == "[":
            end = s.index("]", self.i) + 1
            t, self.i = s[self.i : end], end
            return ("v", t)
        return ("v", self.token(",]}"))


def show(t):
    kind, v = t
    if kind == "c":
        return "{" + ",".join(f"{k}:{show(x)}" for k, x in v) + "}"
    return "[" + ",".join(map(show, v)) + "]" if kind == "l" else v


def nodes(t, path=()):
    yield path
    kind, v = t
    if kind != "v":
        for i, x in enumerate(v):
            yield from nodes(x[1] if kind == "c" else x, path + (i,))


def change(t, path, f):
    if not path:
        return f(t)
    kind, v = t
    v = list(v)
    i = path[0]
    v[i] = (v[i][0], change(v[i][1], path[1:], f)) if kind == "c" else change(v[i], path[1:], f)
    return (kind, v)


def mutate(rng, s):
    t = Value(s).tree
    for _ in range(rng.choice([1, 1, 1, 2])):
        path = rng.choice(list(nodes(t)))

        def f(x):
            kind, v = x
            what = rng.random()
            if kind != "v" and v and what < 0.3:
                v = list(v)
                v.pop(rng.randrange(len(v)))
                return (kind, v)
            if kind == "c" and what < 0.45:
                return (kind, v + [(rng.choice(["zz", "'a b'", "id", "type"]), Value(rng.choice(WRONG)).tree)]) if not any(k in ("id", "type") for k, _ in v) else x
            if kind == "l" and what < 0.45:
                return (kind, v + [Value(rng.choice(WRONG)).tree])
            return Value(rng.choice(WRONG)).tree

        t = change(t, path, f)
    return show(t)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("vanilla", type=int)
    ap.add_argument("flint", type=int)
    ap.add_argument("-n", type=int, default=2000)
    ap.add_argument("-s", type=int, default=1)
    ap.add_argument("-c", default="")
    ap.add_argument("-p", action="store_true")
    ap.add_argument("-w", choices=TYPED)
    ap.add_argument("-d", action="store_true")
    ap.add_argument("-v", action="store_true")
    ap.add_argument("-m", type=int, default=40, help="how many differences to print")
    a = ap.parse_args()
    rng = random.Random(a.s)
    good = {a.w: TYPED[a.w][0]} if a.w else TESTS if a.p else GOOD
    names = [n for n in good if not a.c or n in a.c.split(",")]
    values = [(n, v) for n in names for v in good[n]]
    sure = len(values)
    while len(values) < sure + a.n:
        n = rng.choice(names)
        values.append((n, mutate(rng, rng.choice(good[n]))))
    values = [v if a.w else n + ("~" if a.p else "=") + v for n, v in values]
    if a.p:
        # (Whole components can be asked for too, and that there is one.)
        same = [n for n in names if n in GOOD and n != "custom_data"]
        values += [n + "=" + v for n in same for v in GOOD[n]] + [w + n for n in GOOD for w in ("", "!")]
        values += ["damage=1560", "villager/variant=desert", "food={saturation:2.0f,nutrition:1}", "max_stack_size=64", "!damage|food", "food|tool,!damage", "count=3", "count", "!count~{min:2}", "nope", "nope={}", "nope~{}"]
    servers = [Rcon(a.vanilla, "parity"), Rcon(a.flint, "parity")]
    for s in servers:
        for c in ("forceload add 0 0", "setblock 0 -50 0 air", "setblock 0 -50 0 chest", "gamerule send_command_feedback true", "bossbar add parity:values '-'", "scoreboard objectives add values dummy"):
            s.cmd(c)
        for i, item in enumerate(ASKED if a.p else []):
            said = s.cmd(f"item replace block 0 -50 0 container.{i} with {item}")
            assert said.startswith("Replaced"), said
    seen, different, fine = set(), 0, 0
    for typed in values:
        if typed in seen or len(typed) > 1300:
            continue
        seen.add(typed)
        if a.w:
            commands = [c.replace("{}", typed) for c in TYPED[a.w][1]]
        elif a.d:
            item, tag = f"{{id:stone,components:{{'{typed.replace("=", chr(39) + ":", 1)}}}}}", f"v{a.s}_{len(seen)}"
            commands = ["setblock 0 -50 0 air", f"setblock 0 -50 0 chest{{Items:[{item}]}}", "data get block 0 -50 0 Items"]
            commands += [f"summon item 0 -40 0 {{Item:{item},Tags:[{tag}],Age:5990s}}", f"data get entity @e[tag={tag},limit=1] Item"]
        elif a.p:
            commands = [f"execute if items block 0 -50 0 container.{i} *[{typed}]" for i in range(len(ASKED))]
            if not servers[0].cmd(commands[0]).startswith("Test "):
                commands = commands[:1]  # What cannot be read is said to be wrong for every item alike.
        else:
            commands = ["item replace block 0 -50 0 container.0 with air", f"item replace block 0 -50 0 container.0 with stone[{typed}]", "data get block 0 -50 0 Items[0].components"]
        got = [[s.cmd(c) for c in commands] for s in servers]
        if a.w:
            fine += "[HERE]" not in got[0][-1]
        elif a.p:
            fine += any(x.startswith("Test passed") for x in got[0])
        elif a.d:
            fine += "components" in got[0][2]
        else:
            fine += not got[0][-1].startswith("Found no")
        if a.v:
            print(typed, "\n   ", got[0] if a.p or a.w else got[0][1:])
        if got[0] != got[1]:
            different += 1
            if different <= a.m:
                if a.p and len(commands) > 1:
                    got = [[item.split("[")[0] + " " + x for item, x, y in zip(ASKED, side, other) if x != y] for side, other in (got, got[::-1])]
                print(f"{typed}\n  vanilla: {' | '.join(got[0][-2:])}\n  flint:   {' | '.join(got[1][-2:])}")
    print(f"{len(seen)} values ({fine} of them good), {different} answered differently")
    sys.exit(different != 0)



if __name__ == "__main__":
    main()
