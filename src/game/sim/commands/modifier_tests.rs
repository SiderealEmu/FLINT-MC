//! Item modifiers, slot sources and conditions typed in commands, against the answers of a
//! vanilla 26.4.1 server (tools/parity/item_modifiers.py compares many more of them).

use super::super::redstone_tests::{TestSim, sim};
use super::*;

fn run(s: &mut Sim, line: &str) -> String {
    s.console_command(line, false).concat()
}

/// Two chests, and a pig with a name, data and a score.
fn scene(name: &str) -> TestSim {
    let mut s = sim(name);
    for c in [
        "setblock 0 -50 0 chest",
        "setblock 2 -50 0 chest",
        "scoreboard objectives add values dummy",
        "scoreboard players set Bob values 4",
        "summon pig 3 -50 3 {Tags:[who],CustomName:Piggy,variant:cold,UUID:[I;1,2,3,4],NoAI:1b,NoGravity:1b,data:{a:1,b:[1,2,{c:3}]},equipment:{mainhand:{id:diamond}}}",
        "scoreboard players set @e[tag=who] values 7",
        "data merge storage parity:s {n:5,l:[1,2],c:{f:0.5f,x:'y'}}",
    ] {
        run(&mut s, c);
    }
    s
}

fn items(s: &mut Sim) -> String {
    let all = run(s, "data get block 0 -50 0 Items");
    all.split_once("data: ").map(|x| x.1.to_string()).unwrap_or(all)
}

/// An item, a modifier and what becomes of the item.
const MODIFIED: &[(&str, &str, &str)] = &[
    ("stone 3", "{type:copy_components,source:this,include:[custom_name,'pig/variant']}", r#"[{components: {"minecraft:pig/variant": "minecraft:cold", "minecraft:custom_name": "Piggy"}, count: 3, Slot: 0b, id: "minecraft:stone"}]"#),
    ("bundle[bundle_contents=[{id:diamond_sword},{id:stone,count:2}]]", "{type:copy_custom_data,source:{type:storage,source:'parity:s'},ops:[{source:'Pos[]',target:'a.p',op:append},{source:'l[]',target:'a.p',op:append}]}", r#"[{components: {"minecraft:bundle_contents": [{id: "minecraft:diamond_sword"}, {count: 2, id: "minecraft:stone"}], "minecraft:custom_data": {a: {p: [1, 2]}}}, count: 1, Slot: 0b, id: "minecraft:bundle"}]"#),
    ("diamond_sword[damage=1500,enchantments={sharpness:3,unbreaking:1}]", "{type:copy_name,source:this}", r#"[{components: {"minecraft:enchantments": {"minecraft:sharpness": 3, "minecraft:unbreaking": 1}, "minecraft:damage": 1500, "minecraft:custom_name": "Piggy"}, count: 1, Slot: 0b, id: "minecraft:diamond_sword"}]"#),
    ("apple[custom_data={a:1,b:[1,2]}] 2", "{type:discard}", "[]"),
    ("crossbow[charged_projectiles=[{id:arrow}]]", "{type:enchant_randomly,options:mending,only_compatible:0b}", r#"[{components: {"minecraft:enchantments": {"minecraft:mending": 1}, "minecraft:charged_projectiles": [{id: "minecraft:arrow"}]}, count: 1, Slot: 0b, id: "minecraft:crossbow"}]"#),
    ("iron_chestplate[attribute_modifiers=[{type:armor,id:'a:b',amount:3,operation:add_value,slot:chest}]]", "{type:enchant_with_levels,levels:30,options:mending}", r#"[{components: {"minecraft:attribute_modifiers": [{amount: 3.0d, id: "a:b", slot: "chest", type: "minecraft:armor", operation: "add_value"}], "minecraft:enchantments": {"minecraft:mending": 1}}, count: 1, Slot: 0b, id: "minecraft:iron_chestplate"}]"#),
    ("written_book[written_book_content={title:t,author:a,pages:['a',{text:b,color:red}]}]", "{type:filtered,item_filter:{items:stone},on_pass:{type:set_count,count:1},on_fail:{type:set_count,count:2}}", r#"[{components: {"minecraft:written_book_content": {pages: [{raw: "a"}, {raw: {color: "red", text: "b"}}], author: "a", title: {raw: "t"}}}, count: 2, Slot: 0b, id: "minecraft:written_book"}]"#),
    ("wet_sponge", "{type:furnace_smelt,use_input_count:0b}", r#"[{count: 1, Slot: 0b, id: "minecraft:sponge"}]"#),
    ("apple[custom_data={a:1,b:[1,2]}] 2", "{type:limit_count,limit:{min:5,max:3}}", r#"[{components: {"minecraft:custom_data": {a: 1, b: [1, 2]}}, count: 5, Slot: 0b, id: "minecraft:apple"}]"#),
    ("bundle[bundle_contents=[{id:diamond_sword},{id:stone,count:2}]]", "{type:modify_contents,component:bundle_contents,modifier:{type:set_count,count:100}}", r#"[{components: {"minecraft:bundle_contents": [{id: "minecraft:diamond_sword"}]}, count: 1, Slot: 0b, id: "minecraft:bundle"}]"#),
    ("shulker_box", "{type:sequence,functions:[{type:set_count,count:2},{type:set_name,name:x}]}", r#"[{components: {"minecraft:custom_name": "x"}, count: 1, Slot: 0b, id: "minecraft:shulker_box"}]"#),
    ("leather_helmet[dyed_color=255]", "{type:set_attributes,modifiers:[{id:x,attribute:luck,operation:add_multiplied_base,amount:0.1f,slot:[mainhand]}]}", r#"[{components: {"minecraft:attribute_modifiers": [{amount: 0.10000000149011612d, id: "minecraft:x", slot: "mainhand", type: "minecraft:luck", operation: "add_multiplied_base"}], "minecraft:dyed_color": 255}, count: 1, Slot: 0b, id: "minecraft:leather_helmet"}]"#),
    ("map", "{type:set_banner_pattern,patterns:[{pattern:{asset_id:'a:b',translation_key:k},color:red},{pattern:'minecraft:skull',color:blue}],append:0b}", r#"[{components: {"minecraft:banner_patterns": [{color: "red", pattern: {translation_key: "k", asset_id: "a:b"}}, {color: "blue", pattern: "minecraft:skull"}]}, count: 1, Slot: 0b, id: "minecraft:map"}]"#),
    ("ominous_bottle", "{type:set_book_cover,author:q}", r#"[{components: {"minecraft:written_book_content": {author: "q", title: {raw: ""}, resolved: 1b}}, count: 1, Slot: 0b, id: "minecraft:ominous_bottle"}]"#),
    ("shulker_box", "{type:set_components,components:{damage:3}}", r#"[{components: {"minecraft:damage": 3}, count: 1, Slot: 0b, id: "minecraft:shulker_box"}]"#),
    ("wet_sponge", "{type:set_contents,component:bundle_contents,entries:[{type:alternatives,children:[{type:item,name:stone,condition:{type:killed_by_player}},{type:item,name:dirt}]}]}", r#"[{components: {"minecraft:bundle_contents": [{id: "minecraft:dirt"}]}, count: 1, Slot: 0b, id: "minecraft:wet_sponge"}]"#),
    ("egg 16", "{type:set_count,count:{type:max,inputs:3}}", r#"[{count: 3, Slot: 0b, id: "minecraft:egg"}]"#),
    ("elytra 1", "{type:set_custom_data,tag:'{x:1b,y:[1,2]}'}", r#"[{components: {"minecraft:custom_data": {x: 1b, y: [1, 2]}}, count: 1, Slot: 0b, id: "minecraft:elytra"}]"#),
    ("diamond_sword[damage=1500,enchantments={sharpness:3,unbreaking:1}]", "{type:set_custom_model_data,flags:{values:[1b,0b],mode:append}}", r#"[{components: {"minecraft:custom_model_data": {flags: [1b, 0b]}, "minecraft:enchantments": {"minecraft:sharpness": 3, "minecraft:unbreaking": 1}, "minecraft:damage": 1500}, count: 1, Slot: 0b, id: "minecraft:diamond_sword"}]"#),
    ("crossbow[charged_projectiles=[{id:arrow}]]", "{type:set_damage,damage:-0.5f}", r#"[{components: {"minecraft:damage": 465, "minecraft:charged_projectiles": [{id: "minecraft:arrow"}]}, count: 1, Slot: 0b, id: "minecraft:crossbow"}]"#),
    ("book 2", "{type:set_enchantments,enchantments:{sharpness:{type:uniform,min:4,max:4}}}", r#"[{components: {"minecraft:stored_enchantments": {"minecraft:sharpness": 4}}, count: 1, Slot: 0b, id: "minecraft:enchanted_book"}]"#),
    ("map", "{type:set_firework_explosion}", r#"[{components: {"minecraft:firework_explosion": {shape: "small_ball"}}, count: 1, Slot: 0b, id: "minecraft:map"}]"#),
    ("wet_sponge", "{type:set_fireworks,explosions:{values:[{shape:burst,colors:[I;1,2],fade_colors:[3,4],has_trail:1b,has_twinkle:true}],mode:insert,offset:1}}", r#"[{components: {"minecraft:fireworks": {}}, count: 1, Slot: 0b, id: "minecraft:wet_sponge"}]"#),
    ("wet_sponge", "{type:set_instrument,options:[seek_goat_horn]}", r#"[{components: {"minecraft:instrument": "minecraft:seek_goat_horn"}, count: 1, Slot: 0b, id: "minecraft:wet_sponge"}]"#),
    ("bucket 16", "{type:set_item,item:bundle}", r#"[{count: 1, Slot: 0b, id: "minecraft:bundle"}]"#),
    ("elytra 1", "{type:set_loot_table,loot_table_id:'chests/igloo_chest'}", r#"[{components: {"minecraft:container_loot": {loot_table: "minecraft:chests/igloo_chest"}}, count: 1, Slot: 0b, id: "minecraft:elytra"}]"#),
    ("goat_horn", "{type:set_lore,lore:['x',{text:y,color:red}],mode:append}", r#"[{components: {"minecraft:lore": ["x", {color: "red", text: "y"}]}, count: 1, Slot: 0b, id: "minecraft:goat_horn"}]"#),
    ("goat_horn", "{type:set_name,name:{player:'Bob'}}", r#"[{components: {"minecraft:custom_name": {player: {name: "Bob"}}}, count: 1, Slot: 0b, id: "minecraft:goat_horn"}]"#),
    ("apple[custom_data={a:1,b:[1,2]}] 2", "{type:set_ominous_bottle_amplifier,amplifier:{type:constant,value:3}}", r#"[{components: {"minecraft:custom_data": {a: 1, b: [1, 2]}, "minecraft:ominous_bottle_amplifier": 3}, count: 2, Slot: 0b, id: "minecraft:apple"}]"#),
    ("beef 3", "{type:set_potion,id:awkward}", r#"[{components: {"minecraft:potion_contents": {potion: "minecraft:awkward"}}, count: 3, Slot: 0b, id: "minecraft:beef"}]"#),
    ("book 2", "{type:set_random_potion,options:swiftness}", r#"[{components: {"minecraft:potion_contents": {potion: "minecraft:swiftness"}}, count: 2, Slot: 0b, id: "minecraft:book"}]"#),
    ("suspicious_stew", "{type:set_stew_effect,effects:[{type:instant_health,duration:3}]}", r#"[{components: {"minecraft:suspicious_stew_effects": [{duration: 3, id: "minecraft:instant_health"}]}, count: 1, Slot: 0b, id: "minecraft:suspicious_stew"}]"#),
    ("diamond_sword[damage=1500,enchantments={sharpness:3,unbreaking:1}]", "{type:set_writable_book_pages,pages:['a',{raw:b,filtered:c}],mode:replace_section,offset:1,size:1}", r#"[{components: {"minecraft:enchantments": {"minecraft:sharpness": 3, "minecraft:unbreaking": 1}, "minecraft:damage": 1500, "minecraft:writable_book_content": {}}, count: 1, Slot: 0b, id: "minecraft:diamond_sword"}]"#),
    ("beef 3", "{type:set_written_book_pages,pages:['a',{raw:{text:b,color:red}}],mode:insert,offset:1}", r#"[{components: {"minecraft:written_book_content": {author: "", title: {raw: ""}}}, count: 3, Slot: 0b, id: "minecraft:beef"}]"#),
    ("beef 3", "{type:toggle_tooltips,toggles:{lore:0b,damage:0b,custom_name:1b}}", r#"[{components: {"minecraft:tooltip_display": {hidden_components: ["minecraft:damage", "minecraft:lore"]}}, count: 3, Slot: 0b, id: "minecraft:beef"}]"#),
];

#[test]
fn items_are_modified() {
    let mut s = scene("modifiers");
    for (item, modifier, then) in MODIFIED {
        run(&mut s, &format!("item replace block 0 -50 0 container.0 with {item}"));
        let answer = run(&mut s, &format!("execute as @e[tag=who] run item modify block 0 -50 0 container.0 {modifier}"));
        assert_eq!(items(&mut s), *then, "{item} <- {modifier}: {answer}");
    }
}

#[test]
fn a_component_that_does_not_fit_stops_all() {
    let mut s = scene("components-that-do-not-fit");
    run(&mut s, "item replace block 0 -50 0 container.0 with diamond_sword");
    run(&mut s, "item modify block 0 -50 0 container.0 {type:set_components,components:{max_stack_size:64,custom_name:'x'}}");
    assert_eq!(items(&mut s), r#"[{count: 1, Slot: 0b, id: "minecraft:diamond_sword"}]"#);
}

#[test]
fn scores_in_names_are_shown_as_the_objective_says() {
    let mut s = scene("scores-in-names");
    run(&mut s, "item replace block 0 -50 0 container.0 with stone");
    run(&mut s, "scoreboard objectives modify values numberformat fixed {text:x,color:red}");
    run(&mut s, "execute as @e[tag=who] run item modify block 0 -50 0 container.0 {type:set_name,name:{score:{name:'*',objective:values}},entity:this}");
    assert_eq!(items(&mut s), r#"[{components: {"minecraft:custom_name": {color: "red", text: "x"}}, count: 1, Slot: 0b, id: "minecraft:stone"}]"#);
}

/// Uses of slot sources: the command, its answer and the chest after it.
const SLOTS: &[(&str, &str, &str)] = &[
    ("item replace block 0 -50 0 {type:slot_range,slots:'contents'} from entity @s weapon.mainhand", "Replaced 1 slot(s) at 0, -50, 0", r#"[{count: 1, Slot: 0b, id: "minecraft:diamond"}, {components: {"minecraft:bundle_contents": [{count: 2, id: "minecraft:stone"}, {id: "minecraft:dirt"}]}, count: 1, Slot: 1b, id: "minecraft:bundle"}, {components: {"minecraft:container": [{item: {count: 5, id: "minecraft:stone"}, slot: 1}, {item: {components: {"minecraft:container": [{item: {count: 16, id: "minecraft:egg"}, slot: 0}]}, id: "minecraft:chest"}, slot: 3}]}, count: 1, Slot: 2b, id: "minecraft:shulker_box"}, {components: {"minecraft:charged_projectiles": [{id: "minecraft:arrow"}, {id: "minecraft:spectral_arrow"}]}, count: 1, Slot: 4b, id: "minecraft:crossbow"}, {count: 64, Slot: 5b, id: "minecraft:dirt"}, {count: 2, Slot: 26b, id: "minecraft:egg"}]"#),
    ("item replace block 0 -50 0 {type:limit_slots,limit:3,slot_source:{type:contents,component:bundle_contents,slot_source:{type:slot_range,slots:'container.*'}}} with air", "Replaced 1 slot(s) at 0, -50, 0 with [Air]", r#"[{components: {"minecraft:bundle_contents": []}, count: 3, Slot: 0b, id: "minecraft:stone"}, {components: {"minecraft:bundle_contents": [{id: "minecraft:dirt"}]}, count: 1, Slot: 1b, id: "minecraft:bundle"}, {components: {"minecraft:bundle_contents": [], "minecraft:container": [{item: {count: 5, id: "minecraft:stone"}, slot: 1}, {item: {components: {"minecraft:container": [{item: {count: 16, id: "minecraft:egg"}, slot: 0}]}, id: "minecraft:chest"}, slot: 3}]}, count: 1, Slot: 2b, id: "minecraft:shulker_box"}, {components: {"minecraft:bundle_contents": [], "minecraft:charged_projectiles": [{id: "minecraft:arrow"}, {id: "minecraft:spectral_arrow"}]}, count: 1, Slot: 4b, id: "minecraft:crossbow"}, {components: {"minecraft:bundle_contents": []}, count: 64, Slot: 5b, id: "minecraft:dirt"}, {components: {"minecraft:bundle_contents": []}, count: 2, Slot: 26b, id: "minecraft:egg"}]"#),
    ("item modify block 0 -50 0 container.0 {type:set_name,name:n}", "Modified 1 slot(s) at 0, -50, 0", r#"[{components: {"minecraft:custom_name": "n"}, count: 3, Slot: 0b, id: "minecraft:stone"}, {components: {"minecraft:bundle_contents": [{count: 2, id: "minecraft:stone"}, {id: "minecraft:dirt"}]}, count: 1, Slot: 1b, id: "minecraft:bundle"}, {components: {"minecraft:container": [{item: {count: 5, id: "minecraft:stone"}, slot: 1}, {item: {components: {"minecraft:container": [{item: {count: 16, id: "minecraft:egg"}, slot: 0}]}, id: "minecraft:chest"}, slot: 3}]}, count: 1, Slot: 2b, id: "minecraft:shulker_box"}, {components: {"minecraft:charged_projectiles": [{id: "minecraft:arrow"}, {id: "minecraft:spectral_arrow"}]}, count: 1, Slot: 4b, id: "minecraft:crossbow"}, {count: 64, Slot: 5b, id: "minecraft:dirt"}, {count: 2, Slot: 26b, id: "minecraft:egg"}]"#),
    ("execute if slots block 0 -50 0 container.0", "Test passed. Count: 1", r#"[{count: 3, Slot: 0b, id: "minecraft:stone"}, {components: {"minecraft:bundle_contents": [{count: 2, id: "minecraft:stone"}, {id: "minecraft:dirt"}]}, count: 1, Slot: 1b, id: "minecraft:bundle"}, {components: {"minecraft:container": [{item: {count: 5, id: "minecraft:stone"}, slot: 1}, {item: {components: {"minecraft:container": [{item: {count: 16, id: "minecraft:egg"}, slot: 0}]}, id: "minecraft:chest"}, slot: 3}]}, count: 1, Slot: 2b, id: "minecraft:shulker_box"}, {components: {"minecraft:charged_projectiles": [{id: "minecraft:arrow"}, {id: "minecraft:spectral_arrow"}]}, count: 1, Slot: 4b, id: "minecraft:crossbow"}, {count: 64, Slot: 5b, id: "minecraft:dirt"}, {count: 2, Slot: 26b, id: "minecraft:egg"}]"#),
    ("item modify block 0 -50 0 {type:group,terms:[{type:slot_range,slots:'container.2'},{type:slot_range,slots:'container.4'}]} {type:set_count,count:4}", "Modified 2 slot(s) at 0, -50, 0", r#"[{count: 3, Slot: 0b, id: "minecraft:stone"}, {components: {"minecraft:bundle_contents": [{count: 2, id: "minecraft:stone"}, {id: "minecraft:dirt"}]}, count: 1, Slot: 1b, id: "minecraft:bundle"}, {components: {"minecraft:container": [{item: {count: 5, id: "minecraft:stone"}, slot: 1}, {item: {components: {"minecraft:container": [{item: {count: 16, id: "minecraft:egg"}, slot: 0}]}, id: "minecraft:chest"}, slot: 3}]}, count: 1, Slot: 2b, id: "minecraft:shulker_box"}, {components: {"minecraft:charged_projectiles": [{id: "minecraft:arrow"}, {id: "minecraft:spectral_arrow"}]}, count: 1, Slot: 4b, id: "minecraft:crossbow"}, {count: 64, Slot: 5b, id: "minecraft:dirt"}, {count: 2, Slot: 26b, id: "minecraft:egg"}]"#),
    ("execute if slots block 0 -50 0 {type:filtered,item_filter:{items:stone},slot_source:{type:contents,component:container,slot_source:{type:slot_range,slots:'container.*'}}}", "Test passed. Count: 1", r#"[{count: 3, Slot: 0b, id: "minecraft:stone"}, {components: {"minecraft:bundle_contents": [{count: 2, id: "minecraft:stone"}, {id: "minecraft:dirt"}]}, count: 1, Slot: 1b, id: "minecraft:bundle"}, {components: {"minecraft:container": [{item: {count: 5, id: "minecraft:stone"}, slot: 1}, {item: {components: {"minecraft:container": [{item: {count: 16, id: "minecraft:egg"}, slot: 0}]}, id: "minecraft:chest"}, slot: 3}]}, count: 1, Slot: 2b, id: "minecraft:shulker_box"}, {components: {"minecraft:charged_projectiles": [{id: "minecraft:arrow"}, {id: "minecraft:spectral_arrow"}]}, count: 1, Slot: 4b, id: "minecraft:crossbow"}, {count: 64, Slot: 5b, id: "minecraft:dirt"}, {count: 2, Slot: 26b, id: "minecraft:egg"}]"#),
    ("item replace entity @s weapon.offhand from block 0 -50 0 container.*", "Replaced 1 slot(s) on Piggy", r#"[{count: 3, Slot: 0b, id: "minecraft:stone"}, {components: {"minecraft:bundle_contents": [{count: 2, id: "minecraft:stone"}, {id: "minecraft:dirt"}]}, count: 1, Slot: 1b, id: "minecraft:bundle"}, {components: {"minecraft:container": [{item: {count: 5, id: "minecraft:stone"}, slot: 1}, {item: {components: {"minecraft:container": [{item: {count: 16, id: "minecraft:egg"}, slot: 0}]}, id: "minecraft:chest"}, slot: 3}]}, count: 1, Slot: 2b, id: "minecraft:shulker_box"}, {components: {"minecraft:charged_projectiles": [{id: "minecraft:arrow"}, {id: "minecraft:spectral_arrow"}]}, count: 1, Slot: 4b, id: "minecraft:crossbow"}, {count: 64, Slot: 5b, id: "minecraft:dirt"}, {count: 2, Slot: 26b, id: "minecraft:egg"}]"#),
    ("execute if items block 0 -50 0 {type:contents,component:bundle_contents,slot_source:{type:slot_range,slots:'container.1'}} stone", "Test passed. Count: 2", r#"[{count: 3, Slot: 0b, id: "minecraft:stone"}, {components: {"minecraft:bundle_contents": [{count: 2, id: "minecraft:stone"}, {id: "minecraft:dirt"}]}, count: 1, Slot: 1b, id: "minecraft:bundle"}, {components: {"minecraft:container": [{item: {count: 5, id: "minecraft:stone"}, slot: 1}, {item: {components: {"minecraft:container": [{item: {count: 16, id: "minecraft:egg"}, slot: 0}]}, id: "minecraft:chest"}, slot: 3}]}, count: 1, Slot: 2b, id: "minecraft:shulker_box"}, {components: {"minecraft:charged_projectiles": [{id: "minecraft:arrow"}, {id: "minecraft:spectral_arrow"}]}, count: 1, Slot: 4b, id: "minecraft:crossbow"}, {count: 64, Slot: 5b, id: "minecraft:dirt"}, {count: 2, Slot: 26b, id: "minecraft:egg"}]"#),
    ("execute if slots block 0 -50 0 {type:group,terms:[{type:slot_range,slots:'container.1'},{type:slot_range,slots:'container.2'}]}", "Test passed. Count: 2", r#"[{count: 3, Slot: 0b, id: "minecraft:stone"}, {components: {"minecraft:bundle_contents": [{count: 2, id: "minecraft:stone"}, {id: "minecraft:dirt"}]}, count: 1, Slot: 1b, id: "minecraft:bundle"}, {components: {"minecraft:container": [{item: {count: 5, id: "minecraft:stone"}, slot: 1}, {item: {components: {"minecraft:container": [{item: {count: 16, id: "minecraft:egg"}, slot: 0}]}, id: "minecraft:chest"}, slot: 3}]}, count: 1, Slot: 2b, id: "minecraft:shulker_box"}, {components: {"minecraft:charged_projectiles": [{id: "minecraft:arrow"}, {id: "minecraft:spectral_arrow"}]}, count: 1, Slot: 4b, id: "minecraft:crossbow"}, {count: 64, Slot: 5b, id: "minecraft:dirt"}, {count: 2, Slot: 26b, id: "minecraft:egg"}]"#),
    ("item replace block 0 -50 0 {type:filtered,item_filter:{items:stone},slot_source:{type:slot_range,slots:'container.*'}} from block 2 -50 0 container.*", "Replaced 1 slot(s) at 0, -50, 0", r#"[{components: {"minecraft:bundle_contents": [{count: 2, id: "minecraft:stone"}, {id: "minecraft:dirt"}]}, count: 1, Slot: 1b, id: "minecraft:bundle"}, {components: {"minecraft:container": [{item: {count: 5, id: "minecraft:stone"}, slot: 1}, {item: {components: {"minecraft:container": [{item: {count: 16, id: "minecraft:egg"}, slot: 0}]}, id: "minecraft:chest"}, slot: 3}]}, count: 1, Slot: 2b, id: "minecraft:shulker_box"}, {components: {"minecraft:charged_projectiles": [{id: "minecraft:arrow"}, {id: "minecraft:spectral_arrow"}]}, count: 1, Slot: 4b, id: "minecraft:crossbow"}, {count: 64, Slot: 5b, id: "minecraft:dirt"}, {count: 2, Slot: 26b, id: "minecraft:egg"}]"#),
    ("item override block 2 -50 0 container.* from block 0 -50 0 {type:contents,component:bundle_contents,slot_source:{type:slot_range,slots:'container.*'}}", "Replaced 27 slot(s) at 2, -50, 0", r#"[{count: 3, Slot: 0b, id: "minecraft:stone"}, {components: {"minecraft:bundle_contents": [{count: 2, id: "minecraft:stone"}, {id: "minecraft:dirt"}]}, count: 1, Slot: 1b, id: "minecraft:bundle"}, {components: {"minecraft:container": [{item: {count: 5, id: "minecraft:stone"}, slot: 1}, {item: {components: {"minecraft:container": [{item: {count: 16, id: "minecraft:egg"}, slot: 0}]}, id: "minecraft:chest"}, slot: 3}]}, count: 1, Slot: 2b, id: "minecraft:shulker_box"}, {components: {"minecraft:charged_projectiles": [{id: "minecraft:arrow"}, {id: "minecraft:spectral_arrow"}]}, count: 1, Slot: 4b, id: "minecraft:crossbow"}, {count: 64, Slot: 5b, id: "minecraft:dirt"}, {count: 2, Slot: 26b, id: "minecraft:egg"}]"#),
    ("item fill block 2 -50 0 container.* from block 0 -50 0 {type:slot_range,source:container,slots:'container.*'}", "Replaced 27 slot(s) at 2, -50, 0", r#"[{count: 3, Slot: 0b, id: "minecraft:stone"}, {components: {"minecraft:bundle_contents": [{count: 2, id: "minecraft:stone"}, {id: "minecraft:dirt"}]}, count: 1, Slot: 1b, id: "minecraft:bundle"}, {components: {"minecraft:container": [{item: {count: 5, id: "minecraft:stone"}, slot: 1}, {item: {components: {"minecraft:container": [{item: {count: 16, id: "minecraft:egg"}, slot: 0}]}, id: "minecraft:chest"}, slot: 3}]}, count: 1, Slot: 2b, id: "minecraft:shulker_box"}, {components: {"minecraft:charged_projectiles": [{id: "minecraft:arrow"}, {id: "minecraft:spectral_arrow"}]}, count: 1, Slot: 4b, id: "minecraft:crossbow"}, {count: 64, Slot: 5b, id: "minecraft:dirt"}, {count: 2, Slot: 26b, id: "minecraft:egg"}]"#),
];

#[test]
fn slots_inside_items() {
    let mut s = scene("slot-sources");
    for (command, answer, then) in SLOTS {
        run(&mut s, "data modify block 0 -50 0 Items set value [{Slot:0b,id:stone,count:3},{Slot:1b,id:bundle,count:1,components:{bundle_contents:[{id:stone,count:2},{id:dirt}]}},{Slot:2b,id:shulker_box,count:1,components:{container:[{slot:1,item:{id:stone,count:5}},{slot:3,item:{id:chest,components:{container:[{slot:0,item:{id:egg,count:16}}]}}}]}},{Slot:4b,id:crossbow,count:1,components:{charged_projectiles:[{id:arrow},{id:spectral_arrow}]}},{Slot:5b,id:dirt,count:64},{Slot:26b,id:egg,count:2}]");
        run(&mut s, "data modify block 2 -50 0 Items set value [{Slot:1b,id:dirt,count:60},{Slot:3b,id:egg,count:3}]");
        run(&mut s, "item replace entity @e[tag=who] weapon.offhand with air");
        assert_eq!(run(&mut s, &format!("execute as @e[tag=who] run {command}")), *answer, "{command}");
        assert_eq!(items(&mut s), *then, "{command}");
    }
}

/// Conditions, and the answer of `/execute if predicate`.
const CONDITIONS: &[(&str, &str)] = &[
    ("{type:killed_by_player}", ""),
    ("{type:random_chance,chance:1f}", "Test passed"),
    ("{type:random_chance,chance:0f}", ""),
    ("{type:survives_explosion}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{type:pig}}", r#"Failed to parse structure: Unknown registry key in ResourceKey[minecraft:root / minecraft:entity_sub_predicate_type]: minecraft:type; Unknown registry key in ResourceKey[minecraft:root / minecraft:entity_sub_predicate_type]: minecraft:type missed input: {type:"pig"}...type:pig}}<--[HERE]"#),
    ("{type:entity_properties,entity:this,predicate:{'minecraft:entity_type':pig}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{'minecraft:entity_type':cow}}", ""),
    ("{type:entity_properties,entity:this,predicate:{'minecraft:components':{'pig/variant':cold}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{'minecraft:predicates':{custom_data:{a:1}}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{'minecraft:predicates':{'pig/variant':[warm,cold]}}}", r#"Failed to parse structure: Not a map: ["warm","cold"] missed input: {"pig/variant":["warm","cold"]} missed input: {"minecraft:predicates":{"pig/variant":["warm","cold"]}}...m,cold]}}}<--[HERE]"#),
    ("{type:entity_properties,entity:this,predicate:{'minecraft:components':{custom_name:'Piggy'}}}", "Test passed"),
    ("{type:entity_properties,entity:attacker}", "Test passed"),
    ("{type:entity_scores,entity:this,scores:{values:7}}", "Test passed"),
    ("{type:entity_scores,entity:this,scores:{values:{min:8}}}", ""),
    ("{type:inverted,term:{type:killed_by_player}}", "Test passed"),
    ("{type:any_of,terms:[{type:killed_by_player},{type:random_chance,chance:1f}]}", "Test passed"),
    ("{type:all_of,terms:{type:random_chance,chance:1f}}", "Test passed"),
    ("{type:all_of,terms:[]}", "Test passed"),
    ("{type:match_tool}", ""),
    ("{type:location_check,predicate:{dimension:overworld}}", "Test passed"),
    ("{type:location_check,offsetY:200,predicate:{position:{y:{max:100}}}}", ""),
    ("{type:weather_check,raining:0b}", "Test passed"),
    ("{type:time_check,clock:overworld,value:{min:0}}", "Test passed"),
    ("{type:int_value_check,value:3,test:{min:1,max:3}}", "Test passed"),
    ("{type:int_value_check,value:{type:score,target:this,score:values},test:7}", "Test passed"),
    ("{type:float_value_check,value:0.5f,test:{max:0.25f}}", ""),
    ("{type:random_chance_with_enchanted_bonus,unenchanted_chance:1f,enchanted_chance:0f,enchantment:looting}", "Test passed"),
    ("{type:table_bonus,enchantment:fortune,chances:[1f,0f]}", "Test passed"),
    ("{type:match_block,blocks:stone}", ""),
    ("{type:damage_source_properties}", ""),
    ("'a:b'", r#"Failed to parse structure: Not a map: "a:b"...cate 'a:b'<--[HERE]"#),
    ("{type:enchantment_active_check,active:1b}", ""),
    ("{type:entity_properties,entity:this,predicate:{entity_type:pig}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{entity_type:['minecraft:pig',cow]}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{entity_type:'#can_breathe_under_water'}}", ""),
    ("{type:entity_properties,entity:this,predicate:{distance:{absolute:{max:100}}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{distance:{x:0,y:{min:-1,max:1}}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{movement:{speed:0,fall_distance:{max:1}}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{movement:{x:{min:1}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{effects:{speed:{}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{effects:{speed:{amplifier:1,duration:{min:5},ambient:0b,visible:1b}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{effects:{luck:{}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{nbt:{Tags:[who]}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{nbt:'{Tags:[nobody]}'}}", ""),
    ("{type:entity_properties,entity:this,predicate:{flags:{is_on_fire:0b,is_baby:0b}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{flags:{is_on_ground:1b}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{flags:{is_sneaking:1b,is_sprinting:0b,is_swimming:0b,is_flying:0b,is_in_water:0b,is_fall_flying:0b}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{equipment:{mainhand:{items:diamond}}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{equipment:{head:{},offhand:{count:1}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{equipment:{mainhand:{predicates:{custom_data:{}}},legs:{items:[]}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{vehicle:{}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{passenger:{entity_type:pig}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{targeted_entity:{}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{team:red}}", ""),
    ("{type:entity_properties,entity:this,predicate:{slots:{'weapon.mainhand':{items:'#diamond_tool_materials'}}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{slots:{'weapon.*':{count:1},contents:{}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{components:{'pig/variant':cold}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{components:{custom_name:'Piggy'}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{components:{'pig/sound_variant':classic}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{predicates:{custom_data:{a:1}}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{predicates:{custom_data:{a:2}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{entity_tags:{any_of:[who,x]}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{entity_tags:{all_of:[who],none_of:[x]}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{'type_specific/player':{level:3,gamemode:[survival]}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{'type_specific/player':{food:{level:1},recipes:{'a:b':1b},advancements:{'story/root':1b,'a:b':{x:0b}},input:{jump:1b},looking_at:{},stats:[{type:custom,stat:jump,value:1}]}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{'type_specific/cube_mob':{size:1}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{'type_specific/fishing_hook':{in_open_water:1b}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{'type_specific/lightning':{blocks_set_on_fire:1,entity_struck:{}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{'type_specific/raider':{has_raid:0b,is_captain:1b}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{'type_specific/sheep':{sheared:1b}}}", ""),
    ("{type:location_check,predicate:{position:{x:{min:0},z:{max:9}}}}", "Test passed"),
    ("{type:location_check,predicate:{position:{y:-50}}}", "Test passed"),
    ("{type:location_check,predicate:{biomes:plains}}", "Test passed"),
    ("{type:location_check,predicate:{biomes:'#is_overworld'}}", "Test passed"),
    ("{type:location_check,predicate:{biomes:[desert,plains]}}", "Test passed"),
    ("{type:location_check,predicate:{structures:mansion}}", ""),
    ("{type:location_check,predicate:{structures:'#village'}}", ""),
    ("{type:location_check,predicate:{dimension:overworld}}", "Test passed"),
    ("{type:location_check,predicate:{dimension:'a:b'}}", ""),
    ("{type:location_check,predicate:{smokey:0b}}", "Test passed"),
    ("{type:location_check,predicate:{light:{light:{min:3}}}}", "Test passed"),
    ("{type:location_check,predicate:{block:{blocks:air}}}", "Test passed"),
    ("{type:location_check,predicate:{block:{blocks:'#air',state:{}}}}", "Test passed"),
    ("{type:location_check,predicate:{block:{blocks:[stone,'minecraft:air'],nbt:{}}}}", ""),
    ("{type:location_check,predicate:{block:{state:{facing:north}}}}", ""),
    ("{type:location_check,predicate:{block:{state:{facing:{min:a,max:z}}}}}", ""),
    ("{type:location_check,predicate:{block:{predicates:{},components:{}}}}", "Test passed"),
    ("{type:location_check,predicate:{fluid:{fluids:water}}}", ""),
    ("{type:location_check,predicate:{fluid:{fluids:'#water',state:{level:'1'}}}}", ""),
    ("{type:location_check,predicate:{can_see_sky:1b}}", "Test passed"),
    ("{type:location_check,predicate:{}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{location:{position:{x:{min:0},z:{max:9}}}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{stepping_on:{position:{y:-50}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{movement_affected_by:{biomes:plains}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{location:{biomes:'#is_overworld'}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{stepping_on:{biomes:[desert,plains]}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{movement_affected_by:{structures:mansion}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{location:{structures:'#village'}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{stepping_on:{dimension:overworld}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{movement_affected_by:{dimension:'a:b'}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{location:{smokey:0b}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{stepping_on:{light:{light:{min:3}}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{movement_affected_by:{block:{blocks:air}}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{location:{block:{blocks:'#air',state:{}}}}}", "Test passed"),
    ("{type:entity_properties,entity:this,predicate:{stepping_on:{block:{blocks:[stone,'minecraft:air'],nbt:{}}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{movement_affected_by:{block:{state:{facing:north}}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{location:{block:{state:{facing:{min:a,max:z}}}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{stepping_on:{block:{predicates:{},components:{}}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{movement_affected_by:{fluid:{fluids:water}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{location:{fluid:{fluids:'#water',state:{level:'1'}}}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{stepping_on:{can_see_sky:1b}}}", ""),
    ("{type:entity_properties,entity:this,predicate:{movement_affected_by:{}}}", "Test passed"),
    ("{type:damage_source_properties,predicate:{tags:[{id:'is_fire',expected:1b}],source_entity:{},direct_entity:{entity_type:pig},is_direct:1b}}", r#"Failed to parse structure: Failed to parse either. First: Not a tag id; Second: Failed to parse either. First: Not a list: "is_fire"; Second: Failed to get element minecraft:is_fire from registry minecraft:damage_type...irect:1b}}<--[HERE]"#),
    ("{type:time_check,clock:overworld,period:24000L,value:{min:0,max:24000}}", "Test passed"),
    ("{type:match_block,blocks:[stone],state:{a:b},nbt:{},predicates:{},components:{}}", ""),
    ("{type:match_tool,predicate:{items:stone,count:{min:1}}}", ""),
    ("{type:random_chance_with_enchanted_bonus,unenchanted_chance:0f,enchanted_chance:{type:linear,base:1f,per_level_above_first:0f},enchantment:looting}", ""),
];

#[test]
fn conditions_hold() {
    let mut s = scene("conditions");
    for (condition, answer) in CONDITIONS {
        assert_eq!(run(&mut s, &format!("execute as @e[tag=who] at @s if predicate {condition}")), *answer, "{condition}");
    }
}

/// What stands a block below the feet, and a block below that: whether vanilla smells smoke.
/// Whatever stands in the way of the smoke hides a fire, unless it lies right on top of it.
#[test]
fn smoke_gets_past_what_lies_on_the_fire() {
    let mut s = scene("smoke");
    for (blocks, smells) in [
        (["air", "campfire"], true),
        (["air", "campfire[lit=false]"], false),
        (["stone", "campfire"], true),
        (["oak_slab", "soul_campfire"], true),
        (["campfire[lit=false]", "campfire"], true),
        (["campfire", "stone"], true),
        (["stone", "air"], false),
        (["stone", "fire"], false),
    ] {
        for (y, block) in [(-52, blocks[1]), (-51, blocks[0])] {
            run(&mut s, &format!("setblock 6 {y} 6 {block}"));
        }
        let said = run(&mut s, "execute positioned 6 -50 6 if predicate {type:location_check,predicate:{smokey:1b}}");
        assert_eq!(said == "Test passed", smells, "{blocks:?}: {said}");
        run(&mut s, "fill 6 -52 6 6 -51 6 air");
    }
    // Two blocks above the fire it is stopped.
    for c in ["setblock 6 -53 6 campfire", "setblock 6 -51 6 stone"] {
        run(&mut s, c);
    }
    assert_ne!(run(&mut s, "execute positioned 6 -50 6 if predicate {type:location_check,predicate:{smokey:1b}}"), "Test passed");
}

/// A block entity tells of what it holds also when that is nothing, and an item which is
/// given that keeps it, unless it is as the item is anyway.
#[test]
fn empty_blocks_say_that_they_are_empty() {
    let mut s = scene("empty-blocks");
    let blank = "{color:black,has_glowing_text:0b,messages:['','','','']}";
    let sides = format!("{{sign_text_front:{blank},sign_text_back:{blank}}}");
    let bricks = "{pot_decorations:{back:{id:brick},left:{id:brick},right:{id:brick},front:{id:brick}},container:[]}";
    for (block, components) in [
        ("barrel", "{container:[]}"),
        ("furnace", "{container:[]}"),
        ("campfire", "{container:[]}"),
        ("oak_shelf", "{container:[]}"),
        ("decorated_pot", "{container:[],pot_decorations:{}}"),
        ("decorated_pot{sherds:{back:brick,left:brick,right:brick,front:brick}}", bricks),
        ("bee_nest", "{bees:[]}"),
        ("red_banner", "{banner_patterns:[]}"),
        ("oak_sign", &sides),
        ("oak_wall_hanging_sign", &sides),
    ] {
        run(&mut s, &format!("setblock 6 -50 6 {block}"));
        let said = run(&mut s, &format!("execute positioned 6 -50 6 if predicate {{type:location_check,predicate:{{block:{{components:{components}}}}}}}"));
        assert_eq!(said, "Test passed", "{block}");
        run(&mut s, "setblock 6 -50 6 air");
    }
    let sized = |n: &str| format!("execute positioned 6 -50 6 if predicate {{type:location_check,predicate:{{block:{{predicates:{{container:{{items:{{size:{n}}}}}}}}}}}}}");
    run(&mut s, "setblock 6 -50 6 barrel");
    assert_eq!(run(&mut s, &sized("0")), "Test passed");
    run(&mut s, "item replace block 6 -50 6 container.3 with stone");
    assert_eq!((run(&mut s, &sized("0")).as_str(), run(&mut s, &sized("1")).as_str()), ("Test failed", "Test passed"));

    use crate::data::items;
    use crate::game::item::ItemStack;
    let empty = crate::game::block_data::collect("barrel", &Default::default());
    for (item, keeps) in [("stone", true), ("copper_chest", true), ("barrel", false), ("white_shulker_box", false)] {
        let mut stack = ItemStack::new(items::item_id(item).unwrap(), 1);
        for (name, v) in &empty.0 {
            stack.put(name.strip_prefix("minecraft:").unwrap(), v.clone());
        }
        assert_eq!(stack.component("container").is_some(), keeps, "{item}");
    }
}

/// Whose tick asks how deep it is in water (`Entity.baseTick`), and who burns to see.
#[test]
fn who_feels_water_and_who_burns() {
    let mut s = scene("who-feels-water");
    run(&mut s, "forceload add 0 0");
    let flag = |s: &mut Sim, name: &str| {
        let ask = format!("execute as @e[tag=wet] if predicate {{type:entity_properties,entity:this,predicate:{{'minecraft:flags':{{{name}:1b}}}}}}");
        run(s, &ask).starts_with("Test passed")
    };
    for (kind, feels) in [("end_crystal", false), ("marker", false), ("lightning_bolt", true), ("ominous_item_spawner", true), ("area_effect_cloud", true), ("armor_stand", true), ("ender_dragon", true)] {
        run(&mut s, "fill 5 -50 5 7 -48 7 water");
        run(&mut s, &format!("summon {kind} 6.5 -49.5 6.5 {{Tags:[wet],NoGravity:1b,Fire:50s,spawn_item_after_ticks:100L,Duration:100}}"));
        s.run_tick();
        s.run_tick();
        let is = run(&mut s, "data get entity @e[tag=wet,limit=1]");
        assert_eq!(flag(&mut s, "is_in_water"), feels, "{kind}: {is}");
        run(&mut s, "kill @e[tag=wet]");
        s.run_tick();
    }
    run(&mut s, "fill 5 -50 5 7 -48 7 air");
    for (kind, burns) in [("wither_skull", false), ("snowball", true), ("blaze", false)] {
        run(&mut s, &format!("summon {kind} 6.5 -49.5 6.5 {{Tags:[wet],NoGravity:1b,NoAI:1b,Fire:50s}}"));
        assert_eq!(flag(&mut s, "is_on_fire"), burns, "{kind}");
        run(&mut s, "kill @e[tag=wet]");
        s.run_tick();
    }
}
