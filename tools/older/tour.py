# A tour of the whole game: an op in creative mode is shown every block, item, mob, particle,
# effect, sound, screen and text there is, so that the recording holds every kind of packet with
# every kind of content. src/java/older/tests.rs turns it into the packets of older versions and
# Decode.java reads those with the games' own code.
#
#   python3 tools/older/tour.py ops > <server folder>/ops.json     (offline mode, creative)
#   python3 tools/older/tour.py <host> <port> <out dir> <reports folder of Mojang's generator>
import hashlib, json, os, sys, time, uuid
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
import javabot
from javabot import st, vi

def offline(name):
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + name.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    return str(uuid.UUID(bytes=bytes(h)))

if sys.argv[1] == 'ops':
    print(json.dumps([{'uuid': offline('Tourist'), 'name': 'Tourist', 'level': 4, 'bypassesPlayerLimit': False}]))
    sys.exit()

host, port, out, reports = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
only = sys.argv[5].split(',') if len(sys.argv) > 5 else None
R = {k[10:]: [n[10:] for n, _ in sorted(v['entries'].items(), key=lambda e: e[1]['protocol_id'])] for k, v in json.load(open(reports + '/registries.json')).items()}
BLOCKS = json.load(open(reports + '/blocks.json'))
DATA = reports + '/../data/minecraft'
def data(kind):
    d = f'{DATA}/{kind}'
    return sorted(os.path.relpath(os.path.join(p, f), d)[:-5] for p, _, fs in os.walk(d) for f in fs if f.endswith('.json')) if os.path.isdir(d) else []

javabot.setup(host, port, out, {n: i for i, n in enumerate(R['item'])})
me = javabot.join('Tourist')
other = javabot.join('Friend')

def do(*lines, wait=0.0):
    for l in lines:
        me.send(7, st(l))
    me.pump(wait or 0.02 + 0.004 * len(lines))
    other.pump(0.005)

def batches(l, n):
    return [l[i:i + n] for i in range(0, len(l), n)]

X, Y, Z = 8, 200, 8
def ground():
    do(f'fill {X-20} {Y-1} {Z-20} {X+20} {Y-1} {Z+20} stone', f'tp @s {X} {Y} {Z}', f'tp Friend {X+3} {Y} {Z}', 'gamerule send_command_feedback true', 'time set noon', 'gamerule advance_time false', wait=1.0)
    me.move(X, Y, Z)

def items():
    for l in batches(R['item'], 36):
        do(*(f'item replace entity @s container.{i} with {n}' for i, n in enumerate(l) if n != 'air'), wait=0.15)
    for l in batches([i for i in R['item'] if i != 'air'], 6):
        do(*(f'item replace entity Friend {slot} with {n}' for slot, n in zip(('weapon.mainhand', 'weapon.offhand', 'armor.head', 'armor.chest', 'armor.legs', 'armor.feet'), l)), wait=0.06)
    do('clear Friend')
    with_parts = [f'potion[potion_contents={{potion:"{p}"}}]' for p in R['potion']]
    with_parts += [f'tipped_arrow[potion_contents={{potion:"{p}",custom_color:1234,custom_effects:[{{id:"{e}",amplifier:3,duration:200,show_icon:0b}}]}}]' for p, e in zip(R['potion'], R['mob_effect'])]
    with_parts += [f'suspicious_stew[suspicious_stew_effects=[{{id:"{e}",duration:100}}]]' for e in R['mob_effect']]
    with_parts += [f'enchanted_book[stored_enchantments={{"{e}":2}}]' for e in data('enchantment')]
    with_parts += [f'diamond_sword[enchantments={{"{e}":3}}]' for e in data('enchantment')]
    with_parts += [f'iron_chestplate[trim={{material:"{m}",pattern:"{p}"}}]' for m in data('trim_material') for p in data('trim_pattern')[:6]]
    with_parts += [f'iron_boots[trim={{material:"iron",pattern:"{p}"}}]' for p in data('trim_pattern')]
    with_parts += [f'white_banner[banner_patterns=[{{pattern:"{p}",color:"red"}},{{pattern:"cross",color:"lime"}}]]' for p in data('banner_pattern')]
    with_parts += [f'goat_horn[instrument="{i}"]' for i in data('instrument')]
    with_parts += [f'stone[custom_name={n}]' for n in TEXTS]
    with_parts += [f'stone[lore=[{n},"b"],item_name={n}]' for n in TEXTS]
    with_parts += [f'stone[{c}]' for c in COMPONENTS]
    for l in batches(with_parts, 36):
        do(*(f'item replace entity @s container.{i} with {n}' for i, n in enumerate(l)), wait=0.2)
    do('clear')

TEXTS = [
    '"plain"', '{text:"red",color:"red",bold:true,italic:false,underlined:true,strikethrough:true,obfuscated:true}', '{text:"hex",color:"#12abef",shadow_color:-16711936,font:"minecraft:uniform",insertion:"hey"}',
    '{translate:"block.minecraft.stone"}', '{translate:"chat.type.text",with:["a",{text:"b",color:"green"},3]}', '{translate:"no.such.key",fallback:"else"}', '{translate:"item.minecraft.poplar_boat"}',
    '{keybind:"key.jump"}', '[{text:"a"},{text:"b",extra:["c"]}]', '{selector:"@e[limit=2]",separator:"-"}', '{score:{name:"@s",objective:"points"}}',
    '{text:"open",click_event:{action:"open_url",url:"https://example.com"},hover_event:{action:"show_text",value:{text:"over",color:"blue"}}}',
    '{text:"run",click_event:{action:"run_command",command:"/help"},hover_event:{action:"show_item",id:"minecraft:diamond_sword",count:1,components:{"minecraft:enchantments":{"minecraft:sharpness":5}}}}',
    '{text:"page",click_event:{action:"change_page",page:2},hover_event:{action:"show_entity",id:"minecraft:sulfur_cube",uuid:[I;1,2,3,4],name:"Cube"}}',
    '{text:"copy",click_event:{action:"copy_to_clipboard",value:"x"}}', '{text:"ask",click_event:{action:"suggest_command",command:"/say hi"}}',
    '{text:"dialog",click_event:{action:"show_dialog",dialog:"minecraft:server_links"}}', '{text:"own",click_event:{action:"custom",id:"a:b",payload:{x:1}}}',
    '{type:"object",object:"atlas",sprite:"minecraft:block/stone"}', '{object:"player",player:{name:"Tourist"}}', '{object:"atlas",sprite:"item/apple",fallback:"apple"}',
]

COMPONENTS = [
    'custom_data={a:1b,b:[1,2]}', 'max_stack_size=16', 'max_damage=50,damage=3,max_stack_size=1', 'unbreakable={}', 'item_model="minecraft:apple"', 'rarity="epic"', 'can_break={blocks:"stone",state:{}}', 'can_place_on=[{blocks:"#planks"},{blocks:["oak_log"],state:{axis:"y"}}]',
    'attribute_modifiers=[{type:"attack_damage",id:"a:b",amount:2.5,operation:"add_value",slot:"mainhand"},{type:"scale",id:"a:c",amount:0.5,operation:"add_multiplied_total",slot:"any",display:{type:"override",value:"Big"}}]',
    'custom_model_data={floats:[1.0f],flags:[true],strings:["a"],colors:[123]}', 'tooltip_display={hide_tooltip:true}', 'tooltip_display={hidden_components:["enchantments","lore"]}', 'repair_cost=3', 'enchantment_glint_override=true',
    'food={nutrition:3,saturation:1.5,can_always_eat:true}', 'consumable={consume_seconds:1.0,animation:"drink",sound:"entity.generic.drink",has_consume_particles:false,on_consume_effects:[{type:"apply_effects",effects:[{id:"speed",duration:10}],probability:0.5},{type:"clear_all_effects"},{type:"teleport_randomly",diameter:5},{type:"remove_effects",effects:"speed"},{type:"play_sound",sound:"entity.cat.ambient"}]}',
    'use_remainder={id:"bowl"}', 'use_cooldown={seconds:2.0,cooldown_group:"a:b"}', 'damage_resistant={types:"#is_fire"}', 'tool={rules:[{blocks:"#mineable/pickaxe",speed:3.0,correct_for_drops:true}],default_mining_speed:1.5,damage_per_block:2}', 'weapon={item_damage_per_attack:2,disable_blocking_for_seconds:1.0}',
    'enchantable={value:5}', 'equippable={slot:"head",equip_sound:"item.armor.equip_iron",asset_id:"iron",dispensable:true}', 'repairable={items:"#planks"}', 'glider={}', 'tooltip_style="a:b"', 'death_protection={death_effects:[{type:"clear_all_effects"}]}', 'blocks_attacks={block_delay_seconds:0.2,damage_reductions:[{base:1.0,factor:0.5}]}',
    'dyed_color=1193046', 'map_color=5', 'map_id=0', 'map_decorations={a:{type:"red_x",x:1.0,z:2.0,rotation:90.0f}}', 'charged_projectiles=[{id:"arrow"},{id:"firework_rocket"}]', 'bundle_contents=[{id:"stone",count:3},{id:"poplar_log",count:2}]', 'potion_duration_scale=0.5',
    'writable_book_content={pages:["one",{raw:"two",filtered:"2"}]}', 'written_book_content={title:"T",author:"A",generation:1,pages:[{raw:{text:"p",color:"red"}},"q"]}', 'trim={material:"gold",pattern:"coast"}', 'debug_stick_state={"oak_log":"axis"}', 'entity_data={id:"pig",Health:3.0f}', 'bucket_entity_data={Age:3}', 'block_entity_data={id:"chest",Items:[]}',
    'instrument="ponder_goat_horn"', 'ominous_bottle_amplifier=3', 'jukebox_playable="cat"', 'provides_banner_patterns="#pattern_item/flower"', 'recipes=["minecraft:stick"]', 'lodestone_tracker={target:{pos:[I;1,2,3],dimension:"overworld"},tracked:false}', 'firework_explosion={shape:"star",colors:[I;1,2],fade_colors:[I;3],has_trail:true,has_twinkle:true}', 'fireworks={flight_duration:2,explosions:[{shape:"burst",colors:[I;5]}]}',
    'profile={name:"Friend"}', 'profile={id:[I;1,2,3,4],properties:[{name:"textures",value:"eA=="}]}', 'note_block_sound="entity.cat.ambient"', 'base_color="red"', 'pot_decorations=["angler_pottery_sherd","brick","brick","heart_pottery_sherd"]', 'container=[{slot:0,item:{id:"stone",count:2}},{slot:4,item:{id:"poplar_log"}}]', 'block_state={facing:"east"}', 'bees=[{entity_data:{id:"bee"},ticks_in_hive:3,min_ticks_in_hive:10}]', 'lock={items:"stick"}', 'container_loot={loot_table:"chests/igloo_chest"}',
    'break_sound="block.stone.break"', 'attack_range={}', 'minimum_attack_charge=0.5', 'damage_type="arrow"', 'use_effects={can_sprint:true}', 'piercing_weapon={}', 'kinetic_weapon={}', 'dye="red"', 'waxed={}',
]

def commands():
    do('scoreboard objectives add points dummy', 'scoreboard objectives add styled dummy {text:"S",color:"gold"}', 'scoreboard players set @s points 3', 'scoreboard objectives setdisplay sidebar points', 'scoreboard objectives setdisplay list styled', 'scoreboard objectives setdisplay below_name points',
       'scoreboard objectives modify styled numberformat styled {color:"red",bold:true}', 'scoreboard objectives modify styled numberformat fixed {text:"n"}', 'scoreboard objectives modify points numberformat blank', 'scoreboard players set Friend styled 4', 'scoreboard players display name Friend styled {text:"F",color:"aqua"}', 'scoreboard players display numberformat Friend styled fixed "x"',
       'scoreboard objectives modify points rendertype hearts', 'scoreboard players reset Friend styled', 'scoreboard objectives setdisplay sidebar.team.red points')
    do('team add t1 {text:"One",color:"red"}', 'team modify t1 color red', 'team modify t1 prefix {text:"<"}', 'team modify t1 suffix ">"', 'team modify t1 friendlyFire false', 'team modify t1 nametagVisibility hideForOwnTeam', 'team modify t1 collisionRule pushOtherTeams', 'team join t1 @s', 'team join t1 Friend', 'team leave Friend', 'team add t2', 'team remove t2')
    for t in TEXTS:
        do(f'tellraw @a {t}', f'title @a title {t}', f'title @a subtitle {t}', f'title @a actionbar {t}', wait=0.05)
    do('title @a times 5 20 5', 'title @a clear', 'title @a reset', 'say hello', 'me waves', 'msg Friend psst', 'teammsg team', 'tell @s self')
    do('bossbar add a:b {text:"Boss",color:"red"}', 'bossbar set a:b players @a', 'bossbar set a:b value 30', 'bossbar set a:b color green', 'bossbar set a:b style notched_10', 'bossbar set a:b name "Other"', 'bossbar set a:b visible false', 'bossbar set a:b visible true', 'bossbar remove a:b')
    do('worldborder set 500', 'worldborder set 400 10', 'worldborder center 3 4', 'worldborder warning distance 7', 'worldborder warning time 9', 'worldborder set 60000000')
    do('weather thunder', 'weather clear', 'weather rain', 'time set 1000', 'time add 5', 'time set midnight', 'time set noon', 'difficulty hard', 'difficulty easy', 'gamerule advance_time true', 'gamerule advance_time false', 'gamerule immediate_respawn true', 'gamerule limited_crafting true', 'gamerule limited_crafting false', 'gamerule reduced_debug_info true', 'gamerule reduced_debug_info false', wait=0.5)
    do('gamemode survival', 'gamemode adventure', 'gamemode spectator', 'gamemode creative', 'gamemode survival Friend', 'gamemode creative Friend', 'xp add @s 100 points', 'xp set @s 30 levels', 'tick freeze', 'tick step 3', 'tick unfreeze', 'tick rate 40', 'tick rate 20', 'setworldspawn', 'spawnpoint', 'rotate @s 20 10', 'rotate @s facing 0 100 0', wait=0.5)
    do('advancement grant @s everything', wait=1.0)
    do('advancement revoke @s everything', wait=0.5)
    do('recipe give @s *', wait=1.0)
    do('recipe take @s *', 'recipe give @s minecraft:stick', wait=0.5)
    for d in data('dialog'):
        do(f'dialog show @s {d}')
    do('dialog show @s {type:"minecraft:multi_action",title:{text:"T",click_event:{action:"run_command",command:"/help"}},external_title:"E",body:[{type:"minecraft:plain_message",contents:{translate:"block.minecraft.poplar_log"}},{type:"minecraft:item",item:{id:"minecraft:poplar_log",count:2},description:{contents:"d",width:100}}],inputs:[{type:"minecraft:text",key:"a",label:"L"},{type:"minecraft:boolean",key:"b",label:{text:"B"}},{type:"minecraft:single_option",key:"c",label:"C",options:[{id:"x",display:{text:"X"}},"y"]},{type:"minecraft:number_range",key:"d",label:"D",start:0,end:10}],actions:[{label:"Go",tooltip:"tip",action:{type:"minecraft:run_command",command:"/help"}},{label:"In",action:{type:"minecraft:dynamic/custom",id:"a:b"}}]}', 'dialog clear @s', wait=0.3)
    do('spectate Friend', 'gamemode spectator', 'spectate Friend', 'spectate', 'gamemode creative', 'locate biome plains', 'waypoint list', 'waypoint modify Friend color red', 'waypoint modify Friend style set bowtie', 'swing @s', 'swing Friend offhand', 'help', 'seed', 'list', 'place feature oak', 'fetchprofile name Friend', 'random roll 1..5', 'stopwatch create a:b', wait=0.5)
    me.send(15, vi(1) + st('/give @s '))   # suggestions
    me.send(12, vi(1))   # statistics
    me.send(12, vi(2))   # game rules
    me.pump(0.5)

def mobs():
    for l in batches([e for e in R['entity_type'] if e not in ('player', 'fishing_bobber', 'ender_dragon')], 12):
        do(*(f'summon {e} {X-6+i} {Y} {Z+6}' for i, e in enumerate(l)), wait=0.6)
        do('kill @e[type=!player]', wait=0.15)
    def some(l, n=12):
        for b in batches(l, n):
            do(*(f'summon {e.split("{")[0]} {X-6+i} {Y} {Z+6} {{{e.split("{", 1)[1]}' for i, e in enumerate(b)), wait=0.35)
            do('kill @e[type=!player]', wait=0.08)
    some([f'{k}{{variant:"{v}",NoAI:1b}}' for k in ('cat', 'chicken', 'cow', 'frog', 'pig', 'wolf', 'zombie_nautilus') for v in data(k + '_variant')])
    some([f'{k}{{sound_variant:"{v}",NoAI:1b}}' for k in ('cat', 'chicken', 'cow', 'pig', 'wolf') for v in data(k + '_sound_variant')])
    some([f'painting{{variant:"{v}",facing:0b}}' for v in data('painting_variant')], 6)
    some([f'villager{{VillagerData:{{type:"{t}",profession:"{p}",level:2}}}}' for t in R['villager_type'] for p in R['villager_profession']][::3])
    some(['zombie{IsBaby:1b,equipment:{mainhand:{id:"poplar_sword"},head:{id:"iron_helmet"}}}', 'armor_stand{ShowArms:1b,Small:1b,Pose:{Head:[10f,20f,30f]},equipment:{head:{id:"stone"}}}', 'item{Item:{id:"poplar_log",count:3}}', 'item{Item:{id:"diamond_sword",components:{"minecraft:enchantments":{"minecraft:sharpness":3}}}}', 'item_frame{Item:{id:"filled_map",components:{"minecraft:map_id":0}},Facing:1b}', 'glow_item_frame{Item:{id:"clock"},Facing:1b,ItemRotation:3b}',
          'block_display{block_state:{Name:"poplar_log",Properties:{axis:"x"}},transformation:{left_rotation:[0f,0f,0f,1f],right_rotation:[0f,0f,0f,1f],scale:[2f,2f,2f],translation:[1f,0f,0f]},brightness:{sky:3,block:4},billboard:"center"}', 'item_display{item:{id:"poplar_log"},item_display:"ground"}', 'text_display{text:{translate:"block.minecraft.poplar_log",color:"red"},background:123,see_through:1b,alignment:"left"}', 'interaction{width:2f,height:3f,response:1b}', 'falling_block{BlockState:{Name:"poplar_planks"}}', 'tnt{fuse:80,block_state:{Name:"stone"}}'])
    some(['enderman{carriedBlockState:{Name:"grass_block"}}', 'sheep{Color:3b,Sheared:1b}', 'creeper{powered:1b,ignited:0b}', 'slime{Size:5}', 'magma_cube{Size:3}', 'phantom{size:4}', 'pufferfish{PuffState:2}', 'tropical_fish{Variant:65536}', 'salmon{type:"large"}', 'axolotl{Variant:3}', 'fox{Type:"snow",Sleeping:1b}', 'panda{MainGene:"playful",HiddenGene:"lazy"}'])
    some(['parrot{Variant:2}', 'rabbit{RabbitType:3}', 'horse{Variant:770,Tame:1b}', 'llama{Variant:2,ChestedHorse:1b}', 'mooshroom{Type:"brown"}', 'shulker{Color:4b,Peek:30b,AttachFace:0b}', 'bee{HasNectar:1b,AngerTime:100}', 'goat{HasLeftHorn:0b}', 'copper_golem{weather_state:"oxidized"}', 'mannequin{profile:"Friend",description:{text:"hi"}}', 'sulfur_cube{Size:2}', 'wither{Invul:100}'])
    some(['area_effect_cloud{Radius:3f,Duration:100,custom_particle:{type:"dust",color:123,scale:1.5}}', 'arrow{Color:255,pickup:1b,crit:1b,PierceLevel:2b}', 'firework_rocket{LifeTime:30,FireworksItem:{id:"firework_rocket",components:{"minecraft:fireworks":{explosions:[{shape:"star",colors:[I;1,2]}]}}}}', 'potion{}', 'splash_potion{Item:{id:"splash_potion",components:{"minecraft:potion_contents":{potion:"swiftness"}}}}', 'eye_of_ender{}', 'experience_orb{Value:100}', 'lightning_bolt{}', 'end_crystal{ShowBottom:0b,beam_target:[I;1,2,3]}', 'cushion{}', 'minecart{DisplayState:{Name:"poplar_log"},DisplayOffset:8}', 'oak_boat{}'])
    do(f'summon pig {X+2} {Y} {Z+2} {{Tags:["p"],NoAI:1b,CustomName:{{text:"Pig",color:"red"}},CustomNameVisible:1b,Glowing:1b,attributes:[{{id:"max_health",base:30}}],active_effects:[{{id:"speed",duration:1000,amplifier:2}}]}}', wait=0.3)
    do('ride @s mount @e[tag=p,limit=1]', 'ride @s dismount', 'ride Friend mount @e[tag=p,limit=1]', 'ride Friend dismount', 'damage @e[tag=p,limit=1] 1 minecraft:arrow by @s', 'effect give @e[tag=p] glowing 5', 'data merge entity @e[tag=p,limit=1] {NoAI:0b,Air:20s}', 'tp @e[tag=p] ~2 ~ ~', 'execute as @e[tag=p] at @s run tp @s ~0.5 ~ ~0.5 45 10', 'swing @e[tag=p]', wait=0.5)
    do(*(f'effect give @s {e} 3 2' for e in R['mob_effect']), wait=0.3)
    do('effect give @s speed infinite 300 true', 'effect clear @s', *(f'attribute @s {a} modifier add a:b 0.1 add_value' for a in R['attribute']), wait=0.3)
    do(*(f'attribute @s {a} modifier remove a:b' for a in R['attribute']), wait=0.2)
    do('gamemode survival Friend', wait=0.1)
    for d in data('damage_type'):
        do(f'damage Friend 0.5 {d} at 0 100 0', 'effect give Friend instant_health 1 5')
    other.pump(0.5)
    do('kill Friend', wait=0.5); other.send(12, vi(0)); other.pump(1.0)
    do(f'tp Friend {X+3} {Y} {Z}', 'gamemode creative Friend')
    do(f'summon villager {X} {Y} {Z+2} {{Tags:["v"],NoAI:1b,VillagerData:{{type:"plains",profession:"farmer",level:3}},Offers:{{Recipes:[{{buy:{{id:"emerald",count:3}},buyB:{{id:"poplar_log",count:1}},sell:{{id:"poplar_planks",count:4}},maxUses:5,xp:2,priceMultiplier:0.05f}},{{buy:{{id:"stick",count:3}},sell:{{id:"enchanted_book",components:{{"minecraft:stored_enchantments":{{"minecraft:mending":1}}}}}},maxUses:5}}]}}}}', wait=0.4)

def particles():
    extra = {'block': '{block_state:"poplar_log"}', 'block_marker': '{block_state:"barrier"}', 'block_crumble': '{block_state:"stone"}', 'dust_pillar': '{block_state:"stone"}', 'falling_dust': '{block_state:"sand"}', 'dust': '{color:[1.0,0.5,0.2],scale:2}', 'dust_color_transition': '{from_color:[1.0,0.5,0.2],scale:2,to_color:[0,0,1]}', 'item': '{item:"poplar_log"}', 'sculk_charge': '{roll:1.0}', 'shriek': '{delay:3}', 'entity_effect': '{color:[0.1,0.2,0.3,0.4]}', 'tinted_leaves': '{color:[0.1,0.2,0.3,0.4]}', 'flash': '{color:[0.1,0.2,0.3,0.4]}', 'effect': '{color:123,power:1.0}', 'instant_effect': '{color:123,power:1.0}', 'dragon_breath': '{power:1.0}', 'vibration': '{destination:{type:"block",pos:[1,2,3]},arrival_in_ticks:5}', 'trail': '{target:[1.0,2.0,3.0],color:123,duration:5}', 'geyser': '{water_blocks:2}', 'geyser_plume': '{water_blocks:2}', 'geyser_base': '{water_blocks:2,burst_impulse_base:1.0}', 'geyser_poof': '{water_blocks:2,burst_impulse_base:1.0}'}
    for p in R['particle_type']:
        do(f'particle {p}{extra.get(p, "")} ~ ~1 ~ 0.5 0.5 0.5 0.1 5', f'particle {p}{extra.get(p, "")} ~ ~1 ~ 0.5 0.5 0.5 0.1 0 force')

def sounds():
    for l in batches(R['sound_event'], 60):
        do(*(f'playsound {s} master @s' for s in l))
    do('playsound a:own music @s ~ ~ ~ 1 1', 'stopsound @s', 'stopsound @s master', 'stopsound @s * minecraft:entity.cat.ambient', 'stopsound @s music a:own')

def blocks():
    names = [n[10:] for n in BLOCKS]
    # Every block, thirty at a time in the air beside the player (placed without neighbours' say).
    for l in batches(names, 40):
        do(*(f'setblock {X-10+i%20} {Y+4+i//20*2} {Z+8} {n} strict' for i, n in enumerate(l)), wait=0.12)
    do(f'fill {X-10} {Y+4} {Z+8} {X+10} {Y+8} {Z+8} air')
    # A wall of all of them, which a chunk then holds.
    for i, n in enumerate(names):
        me.send(7, st(f'setblock {X-20+i%40} {Y+20+i//40} {Z+16} {n} strict'))
        if i % 40 == 0: me.pump(0.05); other.pump(0.01)
    signs = [f'oak_sign{{front_text:{{messages:[{t},"b","c",{{text:"d",color:"red"}}],color:"red",has_glowing_text:1b}},is_waxed:1b}}' for t in TEXTS]
    more = signs + ['white_banner{patterns:[{pattern:"cross",color:"red"}],CustomName:"B"}', 'player_head{profile:{name:"Friend"},note_block_sound:"entity.cat.ambient",custom_name:"H"}', 'decorated_pot{sherds:["angler_pottery_sherd","brick","brick","heart_pottery_sherd"]}', 'campfire{Items:[{Slot:0b,id:"beef",count:1}]}', 'spawner{SpawnData:{entity:{id:"pig"}}}', 'trial_spawner[trial_spawner_state=active]', 'vault[vault_state=active]', 'suspicious_sand', 'jukebox[has_record=true]{RecordItem:{id:"music_disc_cat"}}', 'oak_shelf[powered=true]{Items:[{Slot:0b,id:"poplar_log",count:1}]}', 'beacon', 'conduit', 'bell', 'end_gateway{ExitPortal:[I;1,2,3]}', 'structure_block{name:"a:b",mode:"SAVE"}', 'jigsaw{name:"a:b"}', 'command_block{Command:"say hi"}', 'test_block', 'test_instance_block', 'red_bed[part=foot]', 'red_bed[part=head]', 'chiseled_bookshelf{Items:[{Slot:0b,id:"book",count:1}]}', 'sculk_shrieker', 'creaking_heart', 'crafter{Items:[{Slot:0b,id:"stick",count:1}]}']
    for l in batches(more, 20):
        do(*(f'setblock {X-10+i} {Y+4} {Z+8} {n} strict' for i, n in enumerate(l)), wait=0.2)
    do(f'data merge block {X-10} {Y+4} {Z+8} {{}}', wait=0.2)

def screens():
    opens = ['anvil', 'beacon', 'blast_furnace', 'brewing_stand', 'cartography_table', 'crafter', 'crafting_table', 'enchanting_table', 'furnace', 'dispenser', 'chest', 'barrel', 'ender_chest', 'grindstone', 'hopper', 'jukebox', 'loom', 'shulker_box', 'smithing_table', 'smoker', 'stonecutter', 'lectern[has_book=true]{Book:{id:"written_book",components:{"minecraft:written_book_content":{title:"T",author:"A",pages:["x"]}}}}']
    for b in opens:
        do(f'setblock {X+1} {Y} {Z+1} air', f'setblock {X+1} {Y} {Z+1} {b}', 'item replace entity @s hotbar.0 with diamond_sword', wait=0.15)
        me.use_on(X + 1, Y, Z + 1, 1)
        me.pump(0.25)
        if me.window:
            do('item replace entity @s container.10 with poplar_log 5')
            me.click(3); me.click(4); me.pump(0.1)
            me.close()
        me.pump(0.05)
    do(f'setblock {X+1} {Y} {Z+1} air')
    for t in ('horse{Tame:1b,NoAI:1b}', 'chest_minecart{}', 'villager{NoAI:1b,VillagerData:{type:"plains",profession:"farmer",level:3}}'):
        do(f'summon {t.split("{")[0]} {X+1} {Y} {Z+1} {{Tags:["o"],{t.split("{", 1)[1]}', wait=0.3)
        ids = [e for e in getattr(me, 'events', []) if e[0] == 'add_entity']
        do('ride @s mount @e[tag=o,limit=1]', wait=0.2)
        me.send(42, vi(me.id) + vi(5) + vi(0)); me.pump(0.2); me.close()
        do('ride @s dismount', 'kill @e[tag=o]', wait=0.1)
    do('item replace entity @s hotbar.0 with written_book[written_book_content={title:"T",author:"A",pages:["x"]}]', wait=0.1)
    me.use_item(0, 0); me.pump(0.2)

def travel():
    do('explode ~ ~5 ~ 3', f'summon tnt {X} {Y+3} {Z+9} {{fuse:1}}', f'summon wind_charge {X} {Y+2} {Z}', f'summon creeper {X+3} {Y} {Z+3} {{Fuse:1,ignited:1b}}', wait=0.8)
    do(f'summon ender_dragon {X} {Y+20} {Z}', wait=0.6); do('kill @e[type=ender_dragon]', wait=1.0)
    for d in ('the_nether', 'the_end', 'overworld'):
        do(f'execute in {d} run tp @s 100 90 100', wait=2.0)
    do('tp @s 1000 120 1000', wait=2.0)
    do(f'tp @s {X} {Y} {Z}', wait=2.0)
    do('kill @s', wait=0.5); me.send(12, vi(0)); me.pump(1.0)
    do('transfer example.com 1234 Friend', wait=0.2)
    do('kick @s {text:"Bye",color:"red"}', wait=0.3)

ground()
for part in (commands, items, mobs, particles, sounds, blocks, screens, travel):
    if only and part.__name__ not in only and part is not ground:
        continue
    t = time.time()
    try:
        part()
    except (EOFError, OSError) as e:
        print(part.__name__, 'ended:', repr(e))
        break
    print(f'{part.__name__}: {time.time() - t:.0f} s, {me.seq} packets so far', flush=True)
