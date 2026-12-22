# Item components on the wire: gives a creative op bot one stack per case with /give and
# records the bytes each arrives as, to hold Flint's against a real vanilla server's.
#
#   python3 tools/item_bot.py ops > <server folder>/ops.json      (both servers)
#   python3 tools/item_bot.py run host port out.json              (once per server)
#   python3 tools/item_bot.py diff vanilla.json flint.json
#
# Compounds inside NBT come in any order from vanilla, so NBT is compared by value.
import sys, os, json, time
sys.path.insert(0, os.path.dirname(__file__))

NAME = 'ItemOp'
S = 'minecraft:block.note_block.harp'
COND = '{max_duration_ticks:5,min_speed:1.5f}'
CASES = [
    'stick[use_effects={}]', 'stick[use_effects={can_sprint:true,interact_vibrations:false,speed_multiplier:0.5f}]',
    'stick[minimum_attack_charge=0.5f]', 'stick[damage_type="minecraft:arrow"]',
    'stone[can_place_on={blocks:"minecraft:dirt"}]',
    'stone[can_place_on=[{blocks:["minecraft:dirt","minecraft:stone"]},{blocks:"#minecraft:logs"}]]',
    'stone[can_break={blocks:"minecraft:oak_stairs",state:{facing:"north",half:{min:"bottom"}}}]',
    'stone[can_break={blocks:"minecraft:chest",nbt:{a:1}}]',
    'stone[can_break={blocks:"minecraft:chest",components:{"minecraft:damage":3}}]',
    'stick[attribute_modifiers=[{type:"attack_damage",id:"flint:a",amount:4.5d,operation:"add_value"}]]',
    'stick[attribute_modifiers=[{type:"max_health",id:"flint:b",amount:0.5d,operation:"add_multiplied_total",slot:"offhand",display:{type:"hidden"}},'
    '{type:"waypoint_receive_range",id:"flint:c",amount:1.0d,operation:"add_multiplied_base",slot:"saddle",display:{type:"override",value:"hi"}}]]',
    'stick[custom_model_data={floats:[1.5f,2.0f],flags:[true,false],strings:["a","b"],colors:[255,16711680]}]', 'stick[custom_model_data={}]',
    'stick[food={nutrition:3,saturation:1.5f}]', 'stick[food={nutrition:3,saturation:1.5f,can_always_eat:true}]',
    'stick[consumable={}]',
    'stick[consumable={consume_seconds:2.0f,animation:"drink",sound:"%s",has_consume_particles:false,on_consume_effects:[' % S +
    '{type:"apply_effects",effects:[{id:"speed",duration:100,amplifier:1}],probability:0.5f},{type:"remove_effects",effects:"minecraft:poison"},'
    '{type:"clear_all_effects"},{type:"teleport_randomly"},{type:"teleport_randomly",diameter:4.0f,directional_particles:false},{type:"play_sound",sound:"%s"}]}]' % S,
    'stick[consumable={sound:{sound_id:"flint:own",range:8.0f}}]',
    'stick[use_remainder={id:"stone"}]', 'stick[use_remainder={id:"stone",count:3,components:{"minecraft:damage":2}}]',
    'stick[use_cooldown={seconds:2.0f}]', 'stick[use_cooldown={seconds:2.0f,cooldown_group:"flint:g"}]',
    'stick[damage_resistant={types:"#minecraft:is_fire"}]', 'stick[damage_resistant={types:["minecraft:arrow","minecraft:cactus"]}]',
    'stick[tool={rules:[]}]',
    'stick[tool={rules:[{blocks:"#minecraft:mineable/axe",speed:3.0f,correct_for_drops:true},{blocks:["stone","dirt"]},{blocks:"minecraft:water"}],default_mining_speed:2.0f,damage_per_block:3,can_destroy_blocks_in_creative:false}]',
    'stick[weapon={}]', 'stick[weapon={item_damage_per_attack:2,disable_blocking_for_seconds:5.0f}]',
    'stick[attack_range={}]', 'stick[attack_range={min_reach:1.0f,max_reach:4.5f,hitbox_margin:0.1f,mob_factor:0.5f}]',
    'stick[enchantable={value:15}]', 'stick[equippable={slot:"head"}]', 'stick[equippable={slot:"offhand"}]',
    'stick[equippable={slot:"chest",equip_sound:"%s",asset_id:"flint:a",camera_overlay:"flint:o",allowed_entities:["zombie","player"],dispensable:false,swappable:false,damage_on_hurt:false,equip_on_interact:true,can_be_sheared:true,shearing_sound:"%s"}]' % (S, S),
    'stick[repairable={items:"minecraft:stone"}]', 'stick[repairable={items:"#minecraft:planks"}]',
    'stick[tooltip_style="flint:t"]', 'stick[death_protection={}]',
    'stick[death_protection={death_effects:[{type:"clear_all_effects"}]}]', 'stick[blocks_attacks={}]',
    'stick[blocks_attacks={block_delay_seconds:0.25f,disable_cooldown_scale:2.0f,damage_reductions:[{type:"#minecraft:is_fire",horizontal_blocking_angle:45.0f,base:1.0f,factor:0.5f}],item_damage:{threshold:3.0f,base:1.0f,factor:2.0f},bypassed_by:"#minecraft:bypasses_shield",block_sound:"%s",disabled_sound:"%s"}]' % (S, S),
    'stick[piercing_weapon={}]', 'stick[piercing_weapon={deals_knockback:false,dismounts:true,sound:"%s",hit_sound:"%s"}]' % (S, S),
    'stick[kinetic_weapon={}]',
    'stick[kinetic_weapon={contact_cooldown_ticks:3,delay_ticks:4,dismount_conditions:%s,knockback_conditions:%s,damage_conditions:{max_duration_ticks:9,min_relative_speed:2.0f},forward_movement:0.4f,damage_multiplier:1.5f,sound:"%s"}]' % (COND, COND, S),
    'stick[attack_animation={}]', 'stick[interact_animation={type:"stab",duration:12}]',
    'stick[block_transformer="minecraft:axe"]', 'stick[villager_food={nutrition:4}]', 'stick[dye="magenta"]',
    'stick[map_decorations={a:{type:"player",x:1.0d,z:2.0d,rotation:3.0f}}]', 'stick[debug_stick_state={"minecraft:oak_stairs":"half"}]',
    'stick[recipes=["minecraft:beacon"]]', 'stick[bucket_entity_data={NoAI:1b}]',
    'stick[entity_data={id:"minecraft:cow",Age:5}]', 'stick[block_entity_data={id:"minecraft:chest",x:1}]',
    'stick[provides_trim_material="minecraft:gold"]', 'stick[provides_banner_patterns="#minecraft:pattern_item/creeper"]',
    'stick[provides_banner_patterns=["minecraft:cross"]]', 'stick[provides_pottery_pattern="minecraft:angler"]',
    'compass[lodestone_tracker={}]', 'compass[lodestone_tracker={target:{dimension:"overworld",pos:[I;-100,64,3000]},tracked:false}]',
    'stick[firework_explosion={shape:"creeper"}]', 'stick[firework_explosion={shape:"burst",colors:[I;1,2],fade_colors:[I;3],has_trail:true,has_twinkle:true}]',
    'firework_rocket[fireworks={}]', 'firework_rocket[fireworks={flight_duration:3,explosions:[{shape:"star",colors:[I;255]},{shape:"large_ball"}]}]',
    'player_head[profile={id:[I;1,2,3,4]}]', 'player_head[profile={id:[I;1,2,3,-4],name:"Flint",properties:[{name:"textures",value:"abc",signature:"def"},{name:"x",value:"y"}]}]',
    'player_head[profile={id:[I;1,2,3,4],texture:"flint:skin",cape:"flint:cape",model:"slim"}]', 'player_head[profile={properties:[{name:"textures",value:"abc"}],model:"wide"}]',
    'player_head[note_block_sound="flint:s"]', 'shulker_box[container=[]]',
    'shulker_box[container=[{slot:2,item:{id:"stone",count:5}},{slot:5,item:{id:"diamond_sword",components:{"minecraft:damage":7}}}]]',
    'oak_stairs[block_state={half:"top"}]', 'beehive[bees=[{entity_data:{id:"minecraft:bee",Age:1},ticks_in_hive:10,min_ticks_in_hive:600}]]', 'beehive[bees=[]]',
    'stick[sulfur_cube_content={id:"stone"}]', 'stick[lock={items:"minecraft:stick"}]', 'chest[container_loot={loot_table:"minecraft:chests/simple_dungeon"}]',
    'stick[break_sound="%s"]' % S, 'stick[compostable={layers:2}]', 'stick[cooking_fuel={burn_time:200,speed_multiplier:1.5f}]',
    'stick[brewing_fuel={uses:20,speed_multiplier:1.0f}]', 'stick[mob_visibility={targeting_entity_types:"zombie",visibility:0.5f}]',
    'stick[villager/variant="snow"]', 'stick[wolf/variant="ashen"]', 'stick[wolf/sound_variant="big"]', 'stick[wolf/collar="lime"]', 'stick[fox/variant="snow"]',
    'stick[salmon/size="large"]', 'stick[parrot/variant="gray"]', 'stick[tropical_fish/pattern="glitter"]', 'stick[tropical_fish/pattern="kob"]',
    'stick[tropical_fish/base_color="red"]', 'stick[tropical_fish/pattern_color="blue"]', 'stick[mooshroom/variant="brown"]', 'stick[rabbit/variant="evil"]',
    'stick[pig/variant="cold"]', 'stick[pig/sound_variant="big"]', 'stick[cow/variant="warm"]', 'stick[cow/sound_variant="moody"]', 'stick[chicken/variant="cold"]',
    'stick[chicken/sound_variant="picky"]', 'stick[zombie_nautilus/variant="warm"]', 'stick[frog/variant="warm"]', 'stick[horse/variant="dark_brown"]',
    'stick[painting/variant="kebab"]', 'stick[llama/variant="gray"]', 'stick[axolotl/variant="cyan"]', 'stick[cat/variant="siamese"]', 'stick[cat/sound_variant="royal"]',
    'stick[cat/collar="red"]', 'stick[sheep/color="pink"]', 'stick[shulker/color="cyan"]', 'stick[cushion/color="white"]',
    # Components sent before this test existed.
    'diamond_sword[damage=5,unbreakable={},custom_name="x",lore=["a",{text:"b"}],rarity="epic",enchantments={sharpness:3}]',
    'stick[tooltip_display={hide_tooltip:true,hidden_components:["damage"]}]', 'leather_boots[dyed_color=255,trim={material:"gold",pattern:"coast"}]',
    'potion[potion_contents={potion:"swiftness",custom_color:5,custom_effects:[{id:"speed",duration:3}]}]', 'goat_horn[instrument="sing_goat_horn"]',
    'white_banner[banner_patterns=[{pattern:"cross",color:"red"}],base_color="blue"]', 'suspicious_stew[suspicious_stew_effects=[{id:"speed"}]]',
    'crossbow[charged_projectiles=[{id:"arrow"}]]', 'bundle[bundle_contents=[{id:"stone",count:3}]]', 'writable_book[writable_book_content={pages:["a"]}]',
    'written_book[written_book_content={title:"t",author:"a",pages:["p"]}]', 'decorated_pot[pot_decorations={back:"brick"}]', 'stick[jukebox_playable="cat"]',
]

# Cases that differ without the client noticing.
SAME_TO_CLIENTS = {
    'stick[use_effects={}]': "equal to the item's own value, which vanilla leaves out",
    'stick[attack_animation={}]': "equal to the item's own value",
    'shulker_box[container=[]]': "equal to the item's own value",
    'beehive[bees=[]]': "equal to the item's own value",
    'stone[can_break={blocks:"minecraft:oak_stairs",state:{facing:"north",half:{min:"bottom"}}}]': 'order of a map',
    'stick[map_decorations={a:{type:"player",x:1.0d,z:2.0d,rotation:3.0f}}]': 'order of a map, namespace written out',
    'diamond_sword[damage=5,unbreakable={},custom_name="x",lore=["a",{text:"b"}],rarity="epic",enchantments={sharpness:3}]': 'plain text as {text:"b"}',
}

def ops():
    import command_bot
    print(json.dumps([{'uuid': command_bot.offline_uuid(NAME), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}]))

def run(host, port, out):
    import javabot
    from javabot import st
    javabot.setup(host, int(port), '/tmp/cap', {})
    c = javabot.join(NAME)
    got = {}
    for case in CASES:
        c.pump(0.1)
        c.send(7, st('clear @s'))
        c.pump(0.15)
        c.events.clear()
        c.send(7, st('give @s ' + case))
        for _ in range(20):
            c.pump(0.05)
            hit = [e for e in c.events if e[0] == 'set_slot' and e[4]]
            if hit: break
        got[case] = c.comps[(hit[-1][1], hit[-1][2])].hex() if hit else None
        if not hit: print('nothing came for', case)
    json.dump(got, open(out, 'w'), indent=1)
    print(len(got), 'cases')

def diff(a, b):
    a, b = json.load(open(a)), json.load(open(b))
    bad = 0
    for case in CASES:
        x, y = a.get(case), b.get(case)
        if x != y:
            if case in SAME_TO_CLIENTS and x and y:
                print('as good as the same:', case[:60], '--', SAME_TO_CLIENTS[case])
                continue
            bad += 1
            print(case[:150], '\n   ', x, '\n   ', y)
    print(f'{len(CASES) - bad} of {len(CASES)} the same')
    return bad

if __name__ == '__main__':
    if sys.argv[1] == 'ops': ops()
    elif sys.argv[1] == 'run': run(*sys.argv[2:5])
    else: sys.exit(1 if diff(sys.argv[2], sys.argv[3]) else 0)
