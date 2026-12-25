"""The session java_diff.py plays: what the acting player does and what the console orders."""
import hashlib
import struct
import uuid

from javabot import pos_long, st, vi


def fill(step, commands, chapter):
    # ------------------------------------------------------------ joining
    @step('join: the actor')
    def _(s):
        s.a = s.join('Actor')
        s.a.log = [('join: the actor', n, x) for _, n, x in s.a.log]
        s.a.step = 'join: the actor'

    @step('join: the watcher', wait=2)
    def _(s):
        s.b = s.join('Watcher')
        s.b.log = [('join: the watcher', n, x) for _, n, x in s.b.log]
        s.a.step = s.b.step = 'join: the watcher'

    commands('ready', 'gamemode survival Actor', 'gamemode survival Watcher', 'tp Actor 0.5 -60 0.5 0 0', 'tp Watcher 3.5 -60 0.5 90 0', wait=1)
    chapter('orders')
    commands('operator', 'op Actor')
    commands('no operator', 'deop Actor')
    commands('operator again', 'op Actor')

    # ------------------------------------------------------------ what the console orders
    for mode in ('creative', 'adventure', 'spectator', 'survival'):
        commands(f'game mode {mode}', f'gamemode {mode} Actor')
    for what in ('peaceful', 'hard', 'easy'):
        commands(f'difficulty {what}', f'difficulty {what}')
    commands('time', 'time set noon', 'time set 1000')
    commands('rain', 'weather rain', wait=1)
    commands('thunder', 'weather thunder', wait=1)
    commands('clear weather', 'weather clear', wait=1)
    commands('give', 'give Actor diamond 3', 'give Actor diamond_sword[damage=5] 1')
    commands('give a full inventory', 'give Actor cobblestone 3000')
    commands('clear', 'clear Actor', 'kill @e[type=item]')
    commands('effect', 'effect give Actor speed 30 1')
    commands('effect replaced', 'effect give Actor speed 30 2')
    commands('hidden effect', 'effect give Actor strength 30 0 true')
    commands('glowing', 'effect give Actor glowing 30')
    commands('invisible', 'effect give Actor invisibility 30')
    commands('absorption', 'effect give Actor absorption 30 1')
    commands('health boost', 'effect give Actor health_boost 30 1')
    commands('effects end', 'effect clear Actor')
    commands('blindness and darkness', 'effect give Actor blindness 5', 'effect give Actor darkness 5')
    commands('effects end again', 'effect clear Actor')
    commands('effects with particles of their own', *(f'effect give Actor {e} 30' for e in ('wind_charged', 'weaving', 'oozing', 'infested')))
    commands('those end', 'effect clear Actor')
    commands('levels', 'xp add Actor 7 levels', wait=0.4)
    commands('points', 'xp add Actor 20 points')
    commands('no levels', 'xp set Actor 0 levels', 'xp set Actor 0 points')
    commands('an attribute', 'attribute Actor max_health base set 30')
    commands('a modifier', 'attribute Actor movement_speed modifier add a:b 0.1 add_value')
    commands('no modifier', 'attribute Actor movement_speed modifier remove a:b', 'attribute Actor max_health base reset')
    commands('scale', 'attribute Actor scale base set 0.5')
    commands('no scale', 'attribute Actor scale base reset')
    commands('title', 'title Actor times 5 10 5', 'title Actor subtitle "below"', 'title Actor title {text:"A",color:"red"}')
    commands('action bar', 'title Actor actionbar "hello"')
    commands('no title', 'title Actor clear', 'title Actor reset')
    commands('tellraw', 'tellraw @a ["",{text:"x",bold:true},{selector:"@a"},{keybind:"key.jump"},{score:{name:"Actor",objective:"none"}}]')
    commands('say and me', 'say hello', 'me waves', 'msg Actor psst', 'teammsg x')
    commands('sounds', 'playsound minecraft:block.note_block.harp master @a 0 -60 0 1 1', 'stopsound @a master minecraft:block.note_block.harp')
    commands('all sounds stopped', 'stopsound @a')
    commands('particles', 'particle minecraft:flame 0 -58 0 0.1 0.1 0.1 0 5', 'particle minecraft:dust{color:[1.0,0.0,0.0],scale:1.0} 0 -58 0', 'particle block{block_state:"stone"} 0 -58 0 0 0 0 0 1 force')
    commands('a boss bar', 'bossbar add a:b "Bar"', 'bossbar set a:b players @a')
    commands('the boss bar changes', 'bossbar set a:b value 40', 'bossbar set a:b color red', 'bossbar set a:b style notched_6', 'bossbar set a:b name "New"', 'bossbar set a:b visible false', 'bossbar set a:b visible true')
    commands('no boss bar', 'bossbar remove a:b')
    commands('an objective', 'scoreboard objectives add o dummy "Obj"', 'scoreboard objectives setdisplay sidebar o', 'scoreboard players set Actor o 5', 'scoreboard players set x o 3')
    commands('the objective changes', 'scoreboard objectives modify o displayname "New"', 'scoreboard players display name x o "Ex"', 'scoreboard players display numberformat x o blank', 'scoreboard objectives modify o numberformat styled {color:"red"}', 'scoreboard players reset x o')
    commands('hearts in the list', 'scoreboard objectives add h health', 'scoreboard objectives setdisplay list h', 'scoreboard objectives setdisplay below_name h', wait=1)
    commands('no objective', 'scoreboard objectives remove o', 'scoreboard objectives remove h')
    commands('a team', 'team add t "Team"', 'team join t Actor', 'team modify t color red', 'team modify t prefix "["', 'team modify t suffix "]"', 'team modify t nametagVisibility never', 'team modify t collisionRule never', 'team modify t friendlyFire false', 'team modify t seeFriendlyInvisibles false')
    commands('chat in a team', 'say with a team')
    commands('no team', 'team leave Actor', 'team remove t')
    commands('an advancement', 'advancement grant Actor only minecraft:story/mine_stone')
    commands('no advancement', 'advancement revoke Actor everything')
    commands('recipes', 'recipe give Actor minecraft:stick', 'recipe give Actor minecraft:crafting_table')
    commands('no recipes', 'recipe take Actor *')
    commands('game rules', 'gamerule reduced_debug_info true', 'gamerule immediate_respawn true', 'gamerule limited_crafting true')
    commands('game rules back', 'gamerule reduced_debug_info false', 'gamerule immediate_respawn false', 'gamerule limited_crafting false')
    commands('world border', 'worldborder set 1000', 'worldborder center 5 5', 'worldborder warning time 5', 'worldborder warning distance 9')
    commands('world border moves', 'worldborder set 900 5')
    commands('world border back', 'worldborder center 0 0', 'worldborder set 59999968', 'worldborder warning time 15', 'worldborder warning distance 5')
    commands('world spawn', 'setworldspawn 5 -60 5 90', 'spawnpoint Actor 3 -60 3', 'setworldspawn 0 -60 0')
    commands('tick rate', 'tick rate 25', 'tick freeze', 'tick step 3', wait=1)
    commands('tick rate back', 'tick unfreeze', 'tick rate 20')
    commands('damage', 'damage Actor 3 minecraft:generic', wait=1)
    commands('damage by somebody', 'damage Actor 2 minecraft:player_attack by Watcher', wait=1)
    commands('healed', 'effect give Actor instant_health 1 3', wait=1)
    commands('on fire', 'damage Actor 1 minecraft:on_fire', wait=1)
    commands('a teleport', 'tp Actor 10.5 -60 0.5 90 10', 'tp Actor 0.5 -60 0.5 0 0')
    commands('a turn', 'rotate Actor 45 0', 'tp Actor ~ ~ ~ facing 5 -59 5')
    commands('spectating', 'gamemode spectator Actor', 'spectate Watcher Actor', wait=1)
    commands('no more spectating', 'spectate @s Actor', 'gamemode survival Actor', 'tp Actor 0.5 -60 0.5 0 0', wait=1)
    commands('a dialog', 'dialog show Actor {type:"minecraft:notice",title:"Hi"}', 'dialog clear Actor')
    commands('a waypoint', 'waypoint modify Watcher color red', 'waypoint modify Watcher style set minecraft:bowtie', wait=1)
    commands('no waypoint', 'waypoint modify Watcher color reset', 'waypoint modify Watcher style reset')
    commands('blocks', 'setblock 4 -60 4 stone', 'fill 5 -60 4 7 -60 6 dirt', 'setblock 4 -60 4 oak_sign{front_text:{messages:["a","","",""]}}', 'setblock 5 -60 4 chest{Items:[{Slot:0b,id:"stone",count:1}]}')
    commands('blocks destroyed', 'setblock 4 -60 4 stone replace', 'setblock 4 -60 4 air destroy', 'fill 5 -60 4 7 -60 6 air')
    commands('no items', 'kill @e[type=item]')

    # ------------------------------------------------------------ mobs and things
    chapter('mobs')
    commands('a pig', 'summon pig 2 -60 4 {NoAI:1b,Silent:1b,Tags:["m"]}')
    commands('the pig changes', 'data merge entity @e[type=pig,limit=1] {CustomName:"Bob",CustomNameVisible:1b,Glowing:1b,NoGravity:1b,TicksFrozen:20}')
    commands('the pig hurt', 'damage @e[type=pig,limit=1] 2 minecraft:generic', wait=1)
    commands('the pig dies', 'kill @e[type=pig]', wait=1.6)
    commands('no meat', 'kill @e[type=item]', 'kill @e[type=experience_orb]')
    commands('a zombie in armour', 'summon zombie 2 -60 4 {NoAI:1b,Silent:1b,equipment:{head:{id:"iron_helmet"},mainhand:{id:"iron_sword"}}}')
    commands('the zombie changes', 'item replace entity @e[type=zombie,limit=1] weapon.offhand with shield', 'effect give @e[type=zombie,limit=1] speed 10 1', 'data merge entity @e[type=zombie,limit=1] {IsBaby:1b}')
    commands('no zombie', 'tp @e[type=zombie] 0 -200 0', wait=1)
    commands('things', 'summon armor_stand 2 -60 4 {ShowArms:1b,Small:1b}', 'summon item_frame 2 -59 6 {Facing:1b,Item:{id:"stone"}}', 'summon text_display 0 -58 4 {text:"hi"}', 'summon interaction 1 -60 6 {width:2f}', 'summon oak_boat 4 -60 7', 'summon minecart 6 -60 7', 'summon end_crystal 8 -60 7', wait=1)
    commands('things ride', 'ride Actor mount @e[type=oak_boat,limit=1]', wait=1)
    commands('things ride no more', 'ride Actor dismount', 'tp Actor 0.5 -60 0.5 0 0', wait=1)
    commands('no things', 'kill @e[type=!player]', 'kill @e[type=item]', wait=1)

    # ------------------------------------------------------------ what the player does
    chapter('player')

    @step('the hand')
    def _(s):
        s.a.send(46)

    @step('another slot')
    def _(s):
        s.cmd('item replace entity Actor hotbar.3 with stone')
        s.a.send(54, struct.pack('>h', 3))
        s.wait(0.2)
        s.a.send(54, struct.pack('>h', 0))

    @step('sneaking')
    def _(s):
        s.a.sneak(True)
        s.wait(0.5)
        s.a.sneak(False)

    @step('sprinting')
    def _(s):
        s.a.send(42, vi(s.a.id) + vi(1) + vi(0))
        s.wait(0.5)
        s.a.send(42, vi(s.a.id) + vi(2) + vi(0))

    @step('armour')
    def _(s):
        s.cmd('item replace entity Actor armor.head with diamond_helmet', 'item replace entity Actor armor.chest with elytra', 'item replace entity Actor weapon.offhand with shield')

    @step('hands swapped')
    def _(s):
        s.give('iron_sword')
        s.a.send(41, vi(8) + pos_long(0, 0, 0) + b'\0' + vi(0))

    @step('shield up', wait=1)
    def _(s):
        s.give('shield')
        s.a.use_item(0, 0)
        s.wait(0.5)
        s.a.send(41, vi(6) + pos_long(0, 0, 0) + b'\0' + vi(0))

    @step('nothing worn')
    def _(s):
        s.cmd('clear Actor')

    @step('eating', wait=1)
    def _(s):
        s.cmd('effect give Actor hunger 2 255')
        s.wait(2.2)
        s.give('bread')
        s.a.use_item(0, 0)
        s.wait(2)

    @step('drinking', wait=1)
    def _(s):
        s.give('potion[potion_contents={potion:"minecraft:swiftness"}]')
        s.a.use_item(0, 0)
        s.wait(2)

    @step('drinking harm', wait=1)
    def _(s):
        s.give('potion[potion_contents={potion:"minecraft:harming"}]')
        s.a.use_item(0, 0)
        s.wait(2)

    @step('chorus fruit', wait=1)
    def _(s):
        s.give('chorus_fruit')
        s.a.use_item(0, 0)
        s.wait(2)

    @step('back from there')
    def _(s):
        s.cmd('tp Actor 0.5 -60 0.5 0 0', 'effect give Actor instant_health 1 5')

    @step('sober')
    def _(s):
        s.cmd('effect clear Actor', 'effect give Actor saturation 1 9', 'clear Actor')

    @step('a block placed')
    def _(s):
        s.give('stone', count=2)
        s.use_on(1, -61, 2)

    @step('the block dug', wait=1)
    def _(s):
        s.cmd('gamemode creative Actor')
        s.wait(0.3)
        s.a.dig(1, -60, 2)

    @step('dug by hand', wait=1)
    def _(s):
        s.cmd('gamemode survival Actor', 'setblock 1 -60 2 dirt')
        s.wait(0.3)
        s.a.dig(1, -60, 2)
        for _ in range(16):
            s.a.send(46)
            s.wait(0.05)
        s.a.send(41, vi(3) + pos_long(1, -60, 2) + bytes([1]) + vi(900))

    @step('swept', wait=0.3)
    def _(s):
        s.cmd('kill @e[type=item]', 'clear Actor')

    @step('dropped', wait=1)
    def _(s):
        s.give('stone', count=3)
        s.a.look(180, 30)
        s.a.drop_one()

    @step('picked up', wait=1)
    def _(s):
        s.cmd('execute at Actor run summon item ~ ~ ~ {Item:{id:"dirt",count:2}}')
        s.wait(0.4)
        s.cmd('kill @e[type=item]')

    @step('experience', wait=1.5)
    def _(s):
        s.cmd('execute at Actor run summon experience_orb ~ ~ ~ {Value:3}')

    for name, block, extra in (
        ('chest', 'chest', ''), ('barrel', 'barrel', ''), ('ender chest', 'ender_chest', ''), ('shulker box', 'shulker_box', ''), ('furnace', 'furnace', ''),
        ('blast furnace', 'blast_furnace', ''), ('smoker', 'smoker', ''), ('crafting table', 'crafting_table', ''), ('anvil', 'anvil', ''), ('grindstone', 'grindstone', ''),
        ('enchanting table', 'enchanting_table', ''), ('smithing table', 'smithing_table', ''), ('loom', 'loom', ''), ('stonecutter', 'stonecutter', ''),
        ('cartography table', 'cartography_table', ''), ('brewing stand', 'brewing_stand', ''), ('beacon', 'beacon', ''), ('hopper', 'hopper', ''),
        ('dispenser', 'dispenser', ''), ('dropper', 'dropper', ''), ('crafter', 'crafter', ''), ('lectern', 'lectern[has_book=true]', '{Book:{id:"written_book",components:{written_book_content:{title:"t",author:"a",pages:["x","y"]}}}}'),
    ):
        def opened(s, block=block, extra=extra):
            s.cmd('clear Actor', f'setblock 2 -60 2 {block}{extra}')
            s.wait(0.3)
            s.use_on(2, -60, 2, 1)
            s.wait(0.5)
            s.a.close()
            s.wait(0.4)
            s.cmd('setblock 2 -60 2 air')

        step(f'open {name}')(opened)

    chapter('clicks')
    for name, block, item in (
        ('door', 'oak_door', None), ('trapdoor', 'oak_trapdoor', None), ('gate', 'oak_fence_gate', None), ('lever', 'lever[face=floor]', None),
        ('button', 'stone_button[face=floor]', None), ('note block', 'note_block', None), ('repeater', 'repeater', None), ('comparator', 'comparator', None),
        ('daylight detector', 'daylight_detector', None), ('cake', 'cake', None), ('bell', 'bell[attachment=floor]', None), ('candle', 'candle[lit=true]', None),
        ('flower pot', 'flower_pot', 'poppy'), ('jukebox', 'jukebox', 'music_disc_cat'), ('campfire', 'campfire', 'beef'), ('composter', 'composter', 'wheat_seeds'),
        ('cauldron', 'water_cauldron[level=3]', 'glass_bottle'), ('decorated pot', 'decorated_pot', 'stick'), ('bookshelf', 'chiseled_bookshelf[facing=north]', 'book'),
        ('sign', 'oak_sign', 'red_dye'), ('sign editor', 'oak_sign', None), ('respawn anchor', 'respawn_anchor', 'glowstone'), ('vault', 'vault', None), ('beehive', 'beehive[honey_level=5]', 'shears'),
        ('tnt lit', 'air', None), ('grass bone meal', 'grass_block', 'bone_meal'), ('log stripped', 'oak_log', 'iron_axe'), ('path', 'grass_block', 'iron_shovel'), ('farmland', 'dirt', 'iron_hoe'),
        ('copper waxed', 'copper_block', 'honeycomb'), ('water bucket', 'stone', 'water_bucket'), ('fire', 'stone', 'flint_and_steel'), ('dragon egg', 'air', None),
    ):
        def clicked(s, block=block, item=item, face=2 if 'bookshelf' in block else 1):
            s.cmd('clear Actor', f'setblock 2 -60 2 {block}')
            if item:
                s.give(item)
            s.wait(0.3)
            s.use_on(2, -60, 2, face)
            s.wait(0.6)
            s.cmd('fill 1 -60 1 3 -58 3 air', 'kill @e[type=item]')

        step(f'click {name}')(clicked)

    chapter('items')
    # Items used in the air or on a mob.
    for name, item, secs in (
        ('snowball', 'snowball', 1), ('egg', 'egg', 1), ('ender pearl', 'ender_pearl', 1.2), ('splash potion', 'splash_potion[potion_contents={potion:"minecraft:healing"}]', 1.2),
        ('lingering potion', 'lingering_potion[potion_contents={potion:"minecraft:swiftness"}]', 1.2), ('bottle of enchanting', 'experience_bottle', 1.5), ('wind charge', 'wind_charge', 1),
        ('goat horn', 'goat_horn[instrument="minecraft:sing_goat_horn"]', 0.6), ('spyglass', 'spyglass', 0.6), ('written book', 'written_book[written_book_content={title:"t",author:"a",pages:["x"]}]', 0.5),
        ('empty map', 'map', 0.8), ('fishing rod', 'fishing_rod', 1), ('iron helmet put on', 'iron_helmet', 0.6), ('firework', 'firework_rocket', 0.4), ('ender eye', 'ender_eye', 0.6), ('bundle', 'bundle[bundle_contents=[{id:"stone",count:2}]]', 0.6),
    ):
        def used(s, item=item, secs=secs):
            s.cmd('clear Actor', 'tp Actor 0.5 -60 0.5 0 30')
            s.give(item)
            s.wait(0.2)
            s.a.use_item(0.0, 30.0)
            s.wait(secs)
            s.cmd('kill @e[type=!player]', 'effect clear @a', 'clear Actor')

        step(f'use {name}')(used)

    @step('a bow shot', wait=1)
    def _(s):
        s.cmd('clear Actor', 'tp Actor 0.5 -60 0.5 0 0')
        s.cmd('item replace entity Actor hotbar.1 with arrow 3')
        s.give('bow')
        s.a.use_item(0.0, 0.0)
        s.wait(1.2)
        s.a.send(41, vi(6) + pos_long(0, 0, 0) + b'\0' + vi(0))
        s.wait(1)
        s.cmd('kill @e[type=arrow]')

    @step('a crossbow loaded', wait=0.5)
    def _(s):
        s.cmd('clear Actor', 'item replace entity Actor hotbar.1 with arrow 3')
        s.give('crossbow')
        s.a.use_item(0.0, 0.0)
        s.wait(1.6)
        s.a.send(41, vi(6) + pos_long(0, 0, 0) + b'\0' + vi(0))
        s.wait(0.5)

    @step('the crossbow shot', wait=1)
    def _(s):
        s.a.use_item(0.0, 0.0)
        s.wait(0.6)
        s.cmd('kill @e[type=arrow]')

    @step('a trident thrown', wait=1)
    def _(s):
        s.cmd('clear Actor')
        s.give('trident')
        s.a.use_item(0.0, 0.0)
        s.wait(0.8)
        s.a.send(41, vi(6) + pos_long(0, 0, 0) + b'\0' + vi(0))
        s.wait(1)
        s.cmd('kill @e[type=trident]')

    chapter('fights')
    # Fights.
    @step('a mob hit', wait=1)
    def _(s):
        s.cmd('clear Actor', 'summon cow 0.5 -60 2.5 {NoAI:1b,Silent:1b,Health:10f}')
        s.give('iron_sword')
        s.wait(0.8)
        s.a.send(1, vi(s.nearest('cow')))
        s.a.send(46)

    @step('a critical hit', wait=1)
    def _(s):
        s.wait(0.6)
        x, y, z = s.a.pos
        for dy in (0.42, 0.75, 1.0, 1.17, 1.25, 1.24, 1.17, 1.0):
            s.a.move(x, y + dy, z, False)
            s.wait(0.05)
        s.a.send(1, vi(s.nearest('cow')))
        s.a.move(x, y, z, True)

    @step('a mob killed', wait=1.8)
    def _(s):
        s.wait(0.6)
        s.a.send(1, vi(s.nearest('cow')))

    @step('swept again', wait=0.4)
    def _(s):
        s.cmd('kill @e[type=!player]', 'clear Actor')

    @step('a player hit', wait=1)
    def _(s):
        s.cmd('tp Watcher 0.5 -60 2.5 180 0')
        s.give('wooden_sword')
        s.wait(0.8)
        s.a.send(1, vi(s.nearest('player')))

    @step('a player blown back', wait=1)
    def _(s):
        s.cmd('tp Watcher 3.5 -60 0.5 90 0', 'effect give @a instant_health 1 5', 'clear Actor')

    # Animals.
    @step('a cow fed', wait=1)
    def _(s):
        s.cmd('summon cow 0.5 -60 2.5 {NoAI:1b,Silent:1b}')
        s.give('wheat', count=3)
        s.wait(0.3)
        s.use_mob(s.nearest('cow'))

    @step('a cow milked', wait=0.6)
    def _(s):
        s.give('bucket')
        s.use_mob(s.nearest('cow'))

    @step('a cow on a lead', wait=1)
    def _(s):
        s.give('lead')
        s.use_mob(s.nearest('cow'))
        s.wait(0.6)
        s.cmd('clear Actor')
        s.wait(0.1)
        s.use_mob(s.nearest('cow'))

    @step('a cow named', wait=0.6)
    def _(s):
        s.give('name_tag[custom_name="Moo"]')
        s.use_mob(s.nearest('cow'))
        s.wait(0.4)
        s.cmd('kill @e[type=!player]', 'clear Actor')

    @step('a sheep shorn', wait=0.8)
    def _(s):
        s.cmd('summon sheep 0.5 -60 2.5 {NoAI:1b,Silent:1b}')
        s.give('shears')
        s.wait(0.3)
        s.use_mob(s.nearest('sheep'))
        s.wait(0.6)
        s.cmd('kill @e[type=!player]')

    @step('a villager trades', wait=0.6)
    def _(s):
        s.cmd('kill @e[type=!player]', 'summon villager 0.5 -60 2.5 {NoAI:1b,Silent:1b,VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Offers:{Recipes:[{buy:{id:"wheat",count:2},sell:{id:"emerald",count:1},maxUses:5}]}}')
        s.give('wheat', count=8)
        s.wait(0.3)
        s.use_mob(s.nearest('villager'))
        s.wait(0.5)
        s.a.send(52, vi(0))
        s.wait(0.3)
        s.a.click(2)
        s.wait(0.3)
        s.a.close()

    @step('a horse ridden', wait=1)
    def _(s):
        s.cmd('kill @e[type=!player]', 'clear Actor', 'summon horse 0.5 -60 2.5 {NoAI:1b,Silent:1b,Tame:1b,Variant:0,equipment:{saddle:{id:"saddle"}},attributes:[{id:"max_health",base:20},{id:"movement_speed",base:0.2},{id:"jump_strength",base:0.5}]}')
        s.wait(0.3)
        s.use_mob(s.nearest('horse'))
        s.wait(0.5)
        s.a.send(42, vi(s.a.id) + vi(5) + vi(0))
        s.wait(0.4)
        s.a.close()

    @step('off the horse', wait=1)
    def _(s):
        s.a.sneak(True)
        s.wait(0.3)
        s.a.sneak(False)
        s.wait(0.3)
        s.cmd('kill @e[type=!player]', 'tp Actor 0.5 -60 0.5 0 0')

    @step('an item frame', wait=0.6)
    def _(s):
        s.cmd('setblock 0 -59 3 stone')
        s.give('item_frame')
        s.use_on(0, -59, 3, 2)
        s.wait(0.5)
        s.give('compass')
        s.use_mob(s.nearest('item_frame'))
        s.wait(0.4)
        s.use_mob(s.nearest('item_frame'))
        s.wait(0.4)
        s.a.send(1, vi(s.nearest('item_frame')))
        s.wait(0.4)
        s.a.send(1, vi(s.nearest('item_frame')))
        s.wait(0.4)
        s.cmd('kill @e[type=!player]', 'setblock 0 -59 3 air', 'clear Actor')

    @step('an armour stand dressed', wait=0.6)
    def _(s):
        s.cmd('summon armor_stand 0.5 -60 2.5')
        s.give('iron_chestplate')
        s.wait(0.3)
        s.use_mob(s.nearest('armor_stand'))
        s.wait(0.4)
        s.a.send(1, vi(s.nearest('armor_stand')))
        s.wait(0.3)
        s.a.send(1, vi(s.nearest('armor_stand')))
        s.wait(0.4)
        s.cmd('kill @e[type=!player]', 'clear Actor')

    chapter('work')
    # Screens at work. The player's own slots follow the block's in each window.
    B = (2, -60, 2)

    def screen(name, block, items, act, wait=0.8, before=()):
        """Open a block with things in the hands (inventory slots from the first hotbar one on),
        do something in its screen and close it."""
        def go(s):
            s.cmd('clear Actor', *before, f'setblock 2 -60 2 {block}', *(f'item replace entity Actor hotbar.{i} with {x}' for i, x in enumerate(items)))
            s.wait(0.4)
            s.use_on(*B, 1)
            s.wait(0.4)
            act(s)
            s.wait(0.3)
            s.a.close()
            s.wait(0.3)
            s.cmd('setblock 2 -60 2 air', 'kill @e[type=item]', 'kill @e[type=experience_orb]', 'clear Actor')
        step(name, wait)(go)

    def clicks(*todo):
        """Clicks one after another: (slot, button, mode), or a function."""
        def act(s):
            for t in todo:
                if callable(t):
                    t(s)
                else:
                    s.a.click(*t)
                s.wait(0.25)
        return act

    def button(n):
        return lambda s: s.a.send(17, vi(s.a.window) + vi(n))

    def rename(text):
        return lambda s: s.a.send(49, st(text))

    screen('smelting', 'furnace[lit=true]{Items:[{Slot:0b,id:"beef",count:2}],cooking_time_spent:185,cooking_total_time:200,lit_time_remaining:25,lit_total_time:1600}', (),
           lambda s: (s.wait(2), s.a.click(2, 0, 1), s.wait(0.3)))
    screen('fuel put in', 'furnace', ('raw_iron 2', 'lava_bucket', 'coal 3', 'stick'), clicks((30, 0, 1), (31, 0, 1), (32, 0, 1), (33, 0, 1), (1, 0, 0), (-999, 0, 0)))
    screen('a blast furnace fed', 'blast_furnace', ('raw_iron 2', 'coal 3', 'beef'), clicks((30, 0, 1), (31, 0, 1), (32, 0, 1)))
    screen('brewing', 'brewing_stand{Items:[{Slot:0b,id:"potion",components:{potion_contents:{potion:"awkward"}}},{Slot:3b,id:"sugar",count:2}],BrewTime:15,Fuel:3,total_fuel:20,total_brew_time:400}', (),
           lambda s: (s.wait(1.2), s.a.click(0, 0, 1), s.wait(0.3)))
    screen('a brewing stand filled', 'brewing_stand', ('glass_bottle 2', 'potion[potion_contents={potion:"water"}]', 'nether_wart 2', 'blaze_powder 2'), clicks((32, 0, 1), (33, 0, 1), (34, 0, 1), (35, 0, 1)))
    screen('an anvil: named', 'anvil', ('diamond_sword[damage=100]',), clicks((30, 0, 1), rename('Pointy'), (2, 0, 1)), before=('xp set Actor 30 levels',))
    screen('an anvil: mended', 'anvil', ('diamond_sword[damage=1000]', 'diamond 3'), clicks((30, 0, 1), (31, 0, 1), (2, 0, 0), (30, 0, 0)), before=('xp set Actor 30 levels',))
    screen('an anvil: joined', 'anvil', ('diamond_sword[enchantments={sharpness:3}]', 'enchanted_book[stored_enchantments={sharpness:3,unbreaking:2}]'), clicks((30, 0, 1), (31, 0, 1), (2, 0, 1)), before=('xp set Actor 30 levels',))
    screen('an anvil: too dear', 'anvil', ('diamond_sword[repair_cost=63]', 'diamond'), clicks((30, 0, 1), (31, 0, 1), (2, 0, 1)), before=('xp set Actor 30 levels',))
    screen('a grindstone', 'grindstone', ('diamond_sword[enchantments={sharpness:3},damage=20]', 'diamond_sword[damage=1500]'), clicks((30, 0, 1), (31, 0, 1), (2, 0, 1)), before=('xp set Actor 0 levels',))
    screen('a loom', 'loom', ('white_banner 2', 'red_dye 2'), clicks((31, 0, 1), (32, 0, 1), button(3), button(1), (3, 0, 1)))
    screen('a loom with a pattern', 'loom', ('white_banner', 'red_dye', 'creeper_banner_pattern'), clicks((31, 0, 1), (32, 0, 1), (33, 0, 1), (3, 0, 0)))
    screen('a stonecutter', 'stonecutter', ('stone 3',), clicks((29, 0, 1), button(2), (1, 0, 0), (1, 0, 1)))
    screen('a smithing table', 'smithing_table', ('netherite_upgrade_smithing_template', 'diamond_sword[damage=5,custom_name="S"]', 'netherite_ingot 2'), clicks((31, 0, 1), (32, 0, 1), (33, 0, 1), (3, 0, 1)))
    screen('a trim', 'smithing_table', ('coast_armor_trim_smithing_template', 'iron_chestplate', 'gold_ingot'), clicks((31, 0, 1), (32, 0, 1), (33, 0, 1), (3, 0, 1)))
    screen('a cartography table', 'cartography_table', ('filled_map[map_id=9999]', 'paper 2', 'map 2', 'glass_pane'), clicks((30, 0, 1), (32, 0, 1), (2, 0, 1)))
    screen('a crafting table', 'crafting_table', ('oak_planks 8', 'stick 3'), clicks((37, 0, 0), (1, 1, 0), (2, 1, 0), (3, 1, 0), (37, 0, 0), (38, 0, 0), (5, 1, 0), (8, 1, 0), (38, 0, 0), (0, 0, 1)))
    screen('things dragged', 'chest', ('dirt 10', 'dirt 60', 'stone 5'),
           clicks((54, 0, 0), (-999, 0, 5), (0, 1, 5), (1, 1, 5), (2, 1, 5), (-999, 2, 5), (55, 0, 0), (-999, 4, 5), (5, 5, 5), (6, 5, 5), (-999, 6, 5), (56, 0, 0)))
    screen('numbers pressed', 'chest{Items:[{Slot:3b,id:"gold_ingot",count:5}]}', ('dirt 10', 'stone 3'), clicks((3, 0, 2), (4, 1, 2), (3, 40, 2), (3, 8, 2)))
    screen('dropped from a slot', 'chest{Items:[{Slot:3b,id:"gold_ingot",count:5}]}', ('dirt 10',), clicks((3, 0, 4), (3, 1, 4), (54, 0, 4)))
    screen('gathered', 'chest{Items:[{Slot:3b,id:"dirt",count:5},{Slot:7b,id:"dirt",count:30}]}', ('dirt 10', 'dirt 3'), clicks((3, 0, 0), (3, 0, 6), (-999, 1, 0), (10, 0, 0)))
    screen('a beacon set', 'beacon', ('emerald',), clicks(lambda s: s.wait(4.5), (28, 0, 1), lambda s: s.a.send(53, b'\1' + vi(0) + b'\0'), lambda s: s.wait(4.5)), before=('fill 1 -61 1 3 -61 3 iron_block',))
    commands('no beacon', 'fill 1 -61 1 3 -61 3 grass_block', 'effect clear @a')
    screen('a crafter set', 'crafter', ('oak_planks 3',), clicks((36, 0, 0), (0, 1, 0), (1, 1, 0), lambda s: s.a.send(20, vi(5) + vi(s.a.window) + b'\0'), lambda s: s.a.send(20, vi(5) + vi(s.a.window) + b'\1'), (36, 0, 0)))
    screen('a crafter fired', 'crafter[orientation=up_north]{Items:[{Slot:0b,id:"oak_log",count:2}]}', (), lambda s: (s.cmd('setblock 3 -60 2 redstone_block'), s.wait(0.8), s.cmd('setblock 3 -60 2 air')))
    screen('pages turned', 'lectern[has_book=true]{Book:{id:"written_book",components:{written_book_content:{title:"t",author:"a",pages:["x","y","z"]}}}}', (), clicks(button(2), button(1), button(102), button(3)))
    screen('a chest broken open', 'chest{Items:[{Slot:3b,id:"gold_ingot",count:5}]}', (), lambda s: (s.cmd('setblock 2 -60 2 air destroy'), s.wait(0.5)))
    screen('walked away', 'chest', (), lambda s: (s.cmd('tp Actor 20.5 -60 0.5 0 0'), s.wait(0.5), s.cmd('tp Actor 0.5 -60 0.5 0 0'), s.wait(0.3)))
    screen('a chest filled by order', 'chest', (), lambda s: (s.cmd('item replace block 2 -60 2 container.4 with diamond 3'), s.wait(0.3), s.cmd('data merge block 2 -60 2 {Items:[]}')))
    screen('a double chest', 'chest[facing=north,type=left]', ('dirt 3',), clicks((81, 0, 1), (0, 0, 1)), before=('setblock 3 -60 2 chest[facing=north,type=right]',))
    commands('no double chest', 'fill 1 -60 1 4 -60 4 air', 'kill @e[type=item]')
    screen('a chest locked', 'chest{lock:{items:"stick"}}', ('dirt',), lambda s: None)
    screen('a chest named', 'chest{CustomName:{text:"Box",color:"red"}}', (), lambda s: None)
    screen('a chest under a block', 'chest', (), lambda s: None, before=('setblock 2 -59 2 stone',))
    commands('no block on it', 'setblock 2 -59 2 air')

    @step('a chest two look into', wait=0.8)
    def _(s):
        s.cmd('clear Actor', 'setblock 2 -60 2 barrel{Items:[{Slot:3b,id:"gold_ingot",count:5}]}')
        s.wait(0.3)
        s.use_on(*B)
        s.wait(0.3)
        s.b.use_on(*B, 1)
        s.wait(0.4)
        s.a.click(3, 1, 0)
        s.wait(0.3)
        s.a.click(6)
        s.wait(0.3)
        s.b.click(6, 0, 1)
        s.wait(0.3)
        s.a.close()
        s.wait(0.3)
        s.b.close()
        s.wait(0.5)
        s.cmd('setblock 2 -60 2 air', 'clear Watcher')

    for name, mob in (('a chest cart', 'chest_minecart'), ('a hopper cart', 'hopper_minecart'), ('a donkey', 'donkey')):
        def looked(s, mob=mob):
            s.cmd('clear Actor', f'summon {mob} 0.5 -60 2.5 {{NoAI:1b,Silent:1b,Tame:1b,ChestedHorse:1b,Items:[{{Slot:1b,id:"dirt",count:3}}]}}')
            s.give('stick')
            s.wait(0.3)
            if mob == 'donkey':
                s.a.sneak(True)
                s.wait(0.2)
            s.use_mob(s.nearest(mob), mob == 'donkey')
            s.wait(0.4)
            s.a.click(1, 0, 1)
            s.wait(0.3)
            s.a.close()
            s.a.sneak(False)
            s.wait(0.3)
            s.cmd('kill @e[type=!player]', 'clear Actor')
            s.wait(1.2)
            s.cmd('kill @e[type=item]')
        step(f'{name} opened')(looked)

    @step('a sign written', wait=0.6)
    def _(s):
        s.cmd('clear Actor')
        s.give('oak_sign')
        s.use_on(2, -61, 2, 1)
        s.wait(0.4)
        s.a.send(62, pos_long(*B) + st('one') + st('') + st('three') + st('') + vi(0))
        s.wait(0.4)
        s.give('glow_ink_sac')
        s.use_on(*B)
        s.wait(0.3)
        s.give('honeycomb')
        s.use_on(*B)
        s.wait(0.3)
        s.use_on(*B)
        s.wait(0.3)
        s.cmd('setblock 2 -60 2 air')

    @step('a book written', wait=0.6)
    def _(s):
        s.give('writable_book')
        s.a.send(24, vi(0) + vi(2) + st('page one') + st('two') + b'\0')
        s.wait(0.3)
        s.a.send(24, vi(0) + vi(1) + st('page one') + b'\1' + st('Title'))
        s.wait(0.3)
        s.cmd('clear Actor')

    @step('meat done', wait=1)
    def _(s):
        s.cmd('setblock 2 -60 2 campfire{Items:[{Slot:0b,id:"beef",count:1}],CookingTimes:[I;590,0,0,0],CookingTotalTimes:[I;600,0,0,0]}')
        s.wait(1)
        s.cmd('setblock 2 -60 2 air', 'kill @e[type=item]')

    # Blocks that redstone sets off.
    for name, block in (
        ('a dispenser: arrow', 'dispenser[facing=up]{Items:[{Slot:0b,id:"arrow",count:2}]}'), ('a dispenser: water', 'dispenser[facing=up]{Items:[{Slot:0b,id:"water_bucket",count:1}]}'),
        ('a dispenser: egg', 'dispenser[facing=up]{Items:[{Slot:0b,id:"pig_spawn_egg",count:1}]}'), ('a dispenser: firework', 'dispenser[facing=up]{Items:[{Slot:0b,id:"firework_rocket",count:1}]}'),
        ('a dispenser: empty', 'dispenser[facing=up]'), ('a dropper', 'dropper[facing=up]{Items:[{Slot:0b,id:"dirt",count:2}]}'), ('a bell', 'bell[attachment=floor]'), ('a note block', 'note_block'),
        ('a piston', 'piston[facing=up]'), ('a sticky piston', 'sticky_piston[facing=up]'), ('an iron door', 'iron_door'), ('a lamp', 'redstone_lamp'), ('a copper bulb', 'copper_bulb'),
        ('a hopper stopped', 'hopper'), ('tnt', 'tnt'), ('a powered rail', 'powered_rail'), ('a command block', 'command_block{Command:"say hi"}'),
    ):
        def fired(s, block=block):
            s.cmd(f'setblock 2 -60 2 {block}')
            s.wait(0.4)
            s.cmd('setblock 3 -60 2 redstone_block')
            s.wait(0.6)
            s.cmd('setblock 3 -60 2 air')
            s.wait(0.6)
            s.cmd('kill @e[type=!player]', 'fill 0 -60 1 4 -57 4 air', 'kill @e[type=item]')
        step(f'{name} set off')(fired)

    chapter('gear')
    # Tools and armour in use, and what hurts.
    def struck(name, held, before=(), worn=(), wait=1, mob='cow', data='', off=None):
        """The actor hits a mob with something in the hand."""
        def go(s):
            s.cmd('clear Actor', 'effect clear @a', *before, f'summon {mob} 0.5 -60 2.5 {{NoAI:1b,Silent:1b,Health:20f{data}}}')
            for slot, item in worn:
                s.cmd(f'item replace entity Actor armor.{slot} with {item}')
            s.give(held)
            s.wait(1.3)
            s.a.send(1, vi(s.nearest(mob)))
            s.a.send(46)
            s.wait(wait)
            s.cmd('kill @e[type=!player]', 'clear Actor')
            s.wait(0.4)
            s.cmd('kill @e[type=item]', 'kill @e[type=experience_orb]')
        step(name)(go)

    struck('a sword about to break', 'iron_sword[damage=249]')
    struck('fire aspect', 'iron_sword[enchantments={fire_aspect:1}]')
    struck('knockback', 'iron_sword[enchantments={knockback:2}]')
    struck('sharpness', 'iron_sword[enchantments={sharpness:5}]')
    struck('smite on a zombie', 'iron_sword[enchantments={smite:5}]', mob='zombie')
    struck('bane on a spider', 'iron_sword[enchantments={bane_of_arthropods:5}]', mob='spider')
    struck('an axe', 'iron_axe')
    struck('a bare hand', 'air')
    struck('a mace', 'mace')
    struck('a trident in the hand', 'trident[enchantments={impaling:5}]')
    struck('a feather', 'feather')
    struck('a stand hit', 'stick', mob='armor_stand')
    struck('a crystal hit', 'stick', mob='end_crystal', before=('gamemode creative @a',))
    commands('after the crystal', 'gamemode survival @a', 'fill -6 -61 -6 6 -61 8 grass_block', 'fill -6 -64 -6 6 -62 8 dirt', 'fill -6 -60 -6 6 -54 8 air')

    @step('a sweep', wait=1)
    def _(s):
        s.cmd('clear Actor', *(f'summon pig {x} -60 2.5 {{NoAI:1b,Silent:1b}}' for x in (0.5, 1.5, -0.5)))
        s.give('iron_sword')
        s.wait(1.3)
        s.a.send(1, vi(s.nearest('pig')))
        s.wait(0.6)
        s.cmd('kill @e[type=!player]', 'kill @e[type=item]')

    def beaten(name, held, worn, shield=False, gap=0.4):
        """The watcher hits the actor, who wears or holds something."""
        def go(s):
            s.cmd('clear @a', 'effect clear @a', 'effect give @a instant_health 1 5', 'tp Actor 0.5 -60 0.5 0 0', 'tp Watcher 0.5 -60 2.5 180 0', f'item replace entity Watcher weapon.mainhand with {held}')
            for slot, item in worn:
                s.cmd(f'item replace entity Actor {slot} with {item}')
            s.wait(1.2)
            if shield:
                s.a.dig_seq += 1
                s.a.send(67, vi(1) + vi(s.a.dig_seq) + struct.pack('>ff', 0.0, 0.0))
                s.wait(gap)
            me = [i for i, n in s.b.ents.items() if n == 'player' and i != s.b.id][-1:]
            s.b.send(1, vi(me[0] if me else s.a.id))
            s.b.send(46)
            s.wait(1)
            if shield:
                s.a.send(41, vi(6) + pos_long(0, 0, 0) + b'\0' + vi(0))
            s.cmd('clear @a', 'tp Watcher 3.5 -60 0.5 90 0', 'tp Actor 0.5 -60 0.5 0 0', 'effect give @a instant_health 1 5')
            s.wait(0.3)
            s.cmd('effect clear @a')
        step(name)(go)

    beaten('a blow on armour', 'iron_sword', (('armor.chest', 'iron_chestplate'), ('armor.head', 'leather_helmet')))
    beaten('a blow on thorns', 'iron_sword', (('armor.chest', 'iron_chestplate[enchantments={thorns:7}]'),))
    beaten('a blow on worn-out armour', 'iron_sword', (('armor.chest', 'iron_chestplate[damage=239]'),))
    beaten('a blow on a shield', 'iron_sword', (('weapon.offhand', 'shield'),), shield=True, gap=0.8)
    beaten('an axe on a shield', 'iron_axe', (('weapon.offhand', 'shield'),), shield=True, gap=0.8)
    beaten('a blow with fire', 'iron_sword[enchantments={fire_aspect:2}]', ())

    @step('a totem', wait=1)
    def _(s):
        s.cmd('clear @a', 'item replace entity Actor weapon.offhand with totem_of_undying')
        s.wait(0.3)
        s.cmd('damage Actor 100')
        s.wait(1)
        s.cmd('effect clear Actor', 'effect give Actor instant_health 1 5')

    @step('a fall', wait=1)
    def _(s):
        s.cmd('tp Actor 0.5 -54 0.5 0 0')
        s.wait(0.2)
        for y in (-54.1, -55, -56, -57, -58, -59):
            s.a.move(0.5, y, 0.5, False)
            s.wait(0.1)
        s.a.move(0.5, -60, 0.5, True)
        s.wait(0.5)
        s.cmd('effect give Actor instant_health 1 5')

    for name, block, secs in (('in lava', 'lava', 0.7), ('in fire', 'fire', 0.7), ('in snow', 'powder_snow', 1), ('in a berry bush', 'sweet_berry_bush[age=3]', 0.7), ('on a cactus', 'cactus', 0.7), ('in the wall', 'stone', 0.8)):
        def inside(s, block=block, secs=secs):
            s.cmd('effect clear @a', 'fill 1 -60 3 3 -58 5 glass hollow', f'setblock 2 -60 4 {block}', 'setblock 2 -59 4 air', 'tp Actor 2.5 -59.9 4.5 0 0')
            if block == 'stone':
                s.cmd('setblock 2 -59 4 stone', 'tp Actor 2.5 -60 4.5 0 0')
            s.wait(secs)
            s.cmd('tp Actor 0.5 -60 0.5 0 0', 'fill 1 -60 3 3 -58 5 air', 'kill @e[type=item]')
            s.wait(0.2)
            s.cmd('setblock 0 -60 0 water')
            s.wait(0.3)
            s.cmd('setblock 0 -60 0 air', 'effect give Actor instant_health 1 5')
        step(name, wait=1)(inside)

    @step('under water', wait=1)
    def _(s):
        s.cmd('fill 1 -60 3 3 -57 5 glass hollow', 'fill 2 -60 4 2 -58 4 water', 'tp Actor 2.5 -60 4.5 0 0')
        s.wait(2)
        s.cmd('tp Actor 0.5 -60 0.5 0 0', 'fill 1 -60 3 3 -57 5 air')

    @step('gliding', wait=1)
    def _(s):
        s.cmd('clear Actor', 'item replace entity Actor armor.chest with elytra', 'tp Actor 0.5 -40 0.5 0 0')
        s.give('firework_rocket', count=2)
        s.a.move(0.5, -40.2, 0.5, False)
        s.wait(0.1)
        s.a.send(42, vi(s.a.id) + vi(6) + vi(0))
        s.wait(0.2)
        s.a.move(0.5, -40.4, 0.6, False)
        s.a.use_item(0.0, 0.0)
        s.wait(0.6)
        s.cmd('tp Actor 0.5 -60 0.5 0 0', 'clear Actor')
        s.wait(0.2)
        s.a.move(0.5, -60, 0.5, True)

    @step('riptide', wait=1)
    def _(s):
        s.cmd('weather rain')
        s.wait(0.5)
        s.give('trident[enchantments={riptide:1}]')
        s.a.use_item(0.0, -80.0)
        s.wait(0.8)
        s.a.send(41, vi(6) + pos_long(0, 0, 0) + b'\0' + vi(0))
        s.wait(0.8)
        s.cmd('weather clear', 'clear Actor', 'tp Actor 0.5 -60 0.5 0 0')

    # Things put down.
    for name, item in (
        ('a painting', 'painting[painting/variant="kebab"]'), ('an armour stand', 'armor_stand'), ('a boat', 'oak_boat'), ('a cart', 'minecart'), ('a pig egg', 'pig_spawn_egg'), ('a fish bucket', 'cod_bucket'),
        ('a door', 'oak_door'), ('a bed', 'red_bed'), ('a head', 'player_head'), ('a banner', 'white_banner'), ('a slab', 'oak_slab'), ('a torch', 'torch'), ('sand', 'sand'), ('a chest', 'chest[custom_name="C"]'),
        ('a crystal', 'end_crystal'), ('string', 'string'), ('lava', 'lava_bucket'), ('powder snow', 'powder_snow_bucket'), ('a scaffold', 'scaffolding'), ('a lily pad', 'lily_pad'), ('a sapling', 'oak_sapling'),
    ):
        def put(s, item=item):
            s.cmd('clear Actor', 'tp Actor 0.5 -60 0.5 0 40')
            floor = {'end_crystal': 'obsidian', 'minecart': 'rail'}.get(item)
            if floor == 'rail':
                s.cmd('setblock 2 -60 2 rail')
            elif floor or item == 'painting[painting/variant="kebab"]':
                s.cmd(f'setblock 2 -60 2 {floor or "stone"}')
            s.give(item, count=2)
            s.wait(0.3)
            if item.startswith('painting'):
                s.use_on(2, -60, 2, 2)
            elif floor:
                s.use_on(2, -60, 2, 1)
            elif item == 'oak_boat':
                s.a.look(0, 40)
                s.a.use_item(0.0, 40.0)
            else:
                s.use_on(2, -61, 2, 1)
            s.wait(0.8)
            s.cmd('kill @e[type=!player]', 'fill 0 -60 1 4 -57 4 air', 'fill 0 -61 0 4 -61 4 grass_block', 'clear Actor', 'kill @e[type=item]')
        step(f'{name} put down')(put)

    chapter('rides')
    # Whatever carries a player.
    STILL = 'NoAI:1b,Silent:1b'

    def rides(name, summon, act, before=(), hold=None, wait=0.8, sneaking=False):
        """The actor gets on something, does something there and gets off."""
        kind = summon.split()[0]

        def go(s):
            s.cmd('kill @e[type=!player]', 'clear Actor', 'tp Actor 0.5 -60 0.5 0 0', *before, f'summon {summon}')
            if hold:
                s.give(hold)
            s.wait(0.4)
            s.use_mob(s.nearest(kind))
            s.wait(0.5)
            act(s, s.nearest(kind))
            s.wait(0.4)
            s.a.sneak(True)
            s.wait(0.3)
            s.a.sneak(False)
            s.wait(0.3)
            s.cmd('kill @e[type=!player]', 'fill 0 -60 1 4 -58 6 air', 'clear Actor', 'effect clear @a', 'tp Actor 0.5 -60 0.5 0 0')
            s.wait(0.2)
            s.cmd('kill @e[type=item]')
        step(name, wait)(go)

    def rowed(s, _):
        s.a.send(35, b'\1\1')
        s.wait(0.5)
        for i in range(5):
            s.a.send(34, struct.pack('>dddff', 0.5, -60.0, 2.5 + 0.1 * i, 0.0, 0.0) + b'\1')
            s.a.send(13)
            s.wait(0.1)
        s.a.send(35, b'\1\0')
        s.wait(0.4)
        s.a.send(35, b'\0\0')
        s.wait(0.3)

    def nothing(s, _):
        s.wait(0.3)

    def key(power):
        """The jump key let go at some strength, then the ride's own screen."""
        def act(s, _):
            s.a.send(42, vi(s.a.id) + vi(3) + vi(power))
            s.wait(0.6)
            s.a.send(42, vi(s.a.id) + vi(5) + vi(0))
            s.wait(0.4)
            s.a.close()
        return act

    def boosted(s, _):
        s.a.use_item(0.0, 0.0)
        s.wait(0.5)

    rides('a boat rowed', 'oak_boat 0.5 -60 2.5', rowed)
    rides('a chest boat looked into', 'oak_chest_boat 0.5 -60 2.5 {Items:[{Slot:1b,id:"dirt",count:3}]}', key(0))
    rides('a cart sat in', 'minecart 0.5 -60 2.5', nothing, before=('setblock 0 -60 2 rail',))
    rides('a pig steered', 'pig 0.5 -60 2.5 {Silent:1b,Age:0,variant:"temperate",equipment:{saddle:{id:"saddle"}},attributes:[{id:"movement_speed",base:0}]}', boosted, hold='carrot_on_a_stick')
    rides('a strider steered', 'strider 0.5 -60 2.5 {Silent:1b,Age:0,equipment:{saddle:{id:"saddle"}},attributes:[{id:"movement_speed",base:0}]}', boosted, hold='warped_fungus_on_a_stick')
    for name, mob, data in (
        ('horse', 'horse', ',Variant:0'), ('camel', 'camel', ''), ('mule', 'mule', ',ChestedHorse:1b'), ('skeleton horse', 'skeleton_horse', ''), ('nautilus', 'nautilus', ''), ('camel husk', 'camel_husk', ''),
    ):
        rides(f'a {name} jumped with', f'{mob} 0.5 -60 2.5 {{{STILL},Tame:1b,Age:0{data},equipment:{{saddle:{{id:"saddle"}}}},attributes:[{{id:"max_health",base:20}},{{id:"movement_speed",base:0.2}}]}}', key(80))
    rides('a happy ghast flown', f'happy_ghast 0.5 -60 5.5 {{{STILL},Age:0,equipment:{{body:{{id:"white_harness"}}}}}}', nothing)
    rides('a llama sat on', f'llama 0.5 -60 2.5 {{{STILL},Tame:1b,Age:0,Variant:0,Strength:3,ChestedHorse:1b,attributes:[{{id:"max_health",base:20}}]}}', key(0))
    rides('a wild horse thrown off', 'horse 0.5 -60 2.5 {Silent:1b,Age:0,Variant:0,Temper:0,attributes:[{id:"max_health",base:20},{id:"movement_speed",base:0}]}', lambda s, _: s.wait(0.2))

    @step('two in a boat', wait=0.6)
    def _(s):
        s.cmd('summon oak_boat 0.5 -60 2.5', 'summon pig 4.5 -60 4.5 {NoAI:1b,Silent:1b,Age:0,variant:"temperate"}')
        s.wait(0.4)
        s.use_mob(s.nearest('oak_boat'))
        s.wait(0.4)
        s.cmd('ride Watcher mount @e[type=oak_boat,limit=1]')
        s.wait(0.4)
        s.cmd('ride Watcher dismount', 'ride @e[type=pig,limit=1] mount @e[type=oak_boat,limit=1]')
        s.wait(0.4)
        s.cmd('kill @e[type=oak_boat]')
        s.wait(0.4)
        s.cmd('kill @e[type=!player]', 'tp Actor 0.5 -60 0.5 0 0', 'tp Watcher 3.5 -60 0.5 90 0')

    for name, mob, data in (('a boat', 'oak_boat', ''), ('a cart', 'minecart', ''), ('a chest cart', 'chest_minecart', ',Items:[{Slot:0b,id:"dirt",count:3}]'), ('a tnt cart', 'tnt_minecart', ''), ('a painting', 'painting', ''), ('a knot', 'leash_knot', '')):
        def broken(s, mob=mob, data=data):
            if mob == 'leash_knot':
                s.cmd('setblock 0 -60 2 oak_fence', 'summon cow 2.5 -60 3.5 {NoAI:1b,Silent:1b,Age:0,variant:"temperate",leash:[I;0,-60,2]}')
            elif mob == 'painting':
                s.cmd('setblock 0 -59 3 stone', 'summon painting 0 -59 2 {facing:2b,variant:"kebab",block_pos:[I;0,-59,2]}')
            else:
                s.cmd(f'summon {mob} 0.5 -60 2.5 {{{data.lstrip(",")}}}')
            s.give('stick')
            s.wait(0.5)
            for _ in range(6):
                s.a.send(1, vi(s.nearest(mob)))
                s.a.send(46)
                # (A client hits one thing a tick: the anti-cheat guard counts.)
                s.a.send(13)
                s.wait(0.35)
                if s.nearest(mob) not in s.a.ents:
                    break
            s.cmd('kill @e[type=!player]', 'fill 0 -60 1 4 -58 6 air', 'clear Actor')
        step(f'{name} beaten to bits', 0.8)(broken)

    for name, mob, item in (('coal for a cart', 'furnace_minecart', 'coal 2'), ('a hopper cart looked into', 'hopper_minecart', None)):
        def fed(s, mob=mob, item=item):
            s.cmd('setblock 0 -60 2 rail', f'summon {mob} 0.5 -60 2.5')
            if item:
                s.give(item)
            s.wait(0.4)
            s.use_mob(s.nearest(mob))
            s.wait(0.5)
            s.a.close()
            s.cmd('kill @e[type=!player]', 'setblock 0 -60 2 air', 'clear Actor')
        step(name, 0.6)(fed)

    @step('a tnt cart lit', wait=0.8)
    def _(s):
        s.cmd('setblock 0 -60 2 activator_rail', 'summon tnt_minecart 0.5 -60 2.5')
        s.wait(0.4)
        s.cmd('setblock 1 -60 2 redstone_block')
        s.wait(0.6)
        s.cmd('kill @e[type=!player]', 'fill 0 -60 2 1 -60 2 air')

    @step('through the eyes of a cow', wait=0.8)
    def _(s):
        s.cmd('gamemode spectator Actor', 'summon cow 0.5 -60 2.5 {NoAI:1b,Silent:1b,Age:0,variant:"temperate"}')
        s.wait(0.5)
        s.a.send(63, vi(s.nearest('cow') + 1))
        s.wait(0.5)
        s.cmd('tp @e[type=cow] 0.5 -60 3.5')
        s.wait(0.4)
        s.a.sneak(True)
        s.wait(0.4)
        s.a.sneak(False)
        s.a.send(63, vi(s.nearest('cow') + 1))
        s.wait(0.4)
        s.cmd('kill @e[type=cow]')
        s.wait(1.4)
        s.cmd('gamemode creative Actor', 'gamemode survival Actor', 'tp Actor 0.5 -60 0.5 0 0')

    @step('a spectator visits', wait=0.8)
    def _(s):
        s.cmd('gamemode spectator Actor')
        s.wait(0.3)
        s.a.send(64, uuid.UUID(bytes=hashlib.md5(b'OfflinePlayer:Watcher').digest(), version=3).bytes)
        s.wait(0.6)
        s.cmd('gamemode survival Actor', 'tp Actor 0.5 -60 0.5 0 0')

    chapter('tended')
    # Animals and others that want something of a player.
    def tended(name, summon, *items, wait=0.8, secs=0.6, before=()):
        kind = summon.split()[0]

        def go(s):
            s.cmd('kill @e[type=!player]', 'clear Actor', 'tp Actor 0.5 -60 0.5 0 0', *before, f'summon {summon}')
            s.wait(0.4)
            for item in items:
                if item:
                    s.give(item)
                else:
                    s.cmd('clear Actor')
                    s.wait(0.2)
                s.use_mob(s.nearest(kind))
                s.wait(secs)
            s.cmd('kill @e[type=!player]', 'clear Actor')
            s.wait(0.3)
            s.cmd('kill @e[type=item]', 'kill @e[type=experience_orb]')
        step(name, wait)(go)

    AT = '0.5 -60 2.5'
    MINE = 'Owner:[I;%d,%d,%d,%d]' % struct.unpack('>iiii', uuid.UUID(bytes=hashlib.md5(b'OfflinePlayer:Actor').digest(), version=3).bytes)
    B0 = f'{STILL},Age:0'
    tended('a dog sits, stands', f'wolf {AT} {{{B0},{MINE},variant:"pale",sound_variant:"classic"}}', None, None)
    tended('a dog dressed', f'wolf {AT} {{{B0},{MINE},variant:"pale",sound_variant:"classic"}}', 'wolf_armor[damage=20]', 'armadillo_scute', 'blue_dye', 'shears')
    tended('a dog healed', f'wolf {AT} {{{B0},{MINE},Health:10f,variant:"pale",sound_variant:"classic"}}', 'cooked_beef')
    tended('a cat fed', f'cat {AT} {{{B0},{MINE},variant:"tabby",sound_variant:"classic"}}', 'cod', 'cod', 'red_dye', None)
    tended('a parrot tended', f'parrot {AT} {{{STILL},{MINE},Variant:0}}', None, 'cookie')
    tended('a sheep dyed', f'sheep {AT} {{{B0},Color:0b}}', 'red_dye', 'wheat', 'shears')
    tended('a mooshroom milked', f'mooshroom {AT} {{{B0},Type:"red"}}', 'bowl', 'shears')
    tended('a brown mooshroom', f'mooshroom {AT} {{{B0},Type:"brown"}}', 'allium', 'bowl')
    tended('a goat milked', f'goat {AT} {{{B0}}}', 'bucket', 'wheat')
    tended('a fish caught', f'cod {AT} {{{STILL}}}', 'water_bucket')
    tended('an axolotl caught', f'axolotl {AT} {{{B0},Variant:0}}', 'water_bucket')
    tended('a tadpole caught', f'tadpole {AT} {{{STILL}}}', 'water_bucket')
    tended('a sulfur cube caught', f'sulfur_cube {AT} {{{STILL},Size:0}}', 'bucket')
    tended('a snow golem shorn', f'snow_golem {AT} {{{STILL}}}', 'shears', before=('gamerule mob_griefing false',))
    tended('an iron golem mended', f'iron_golem {AT} {{{STILL},Health:50f}}', 'iron_ingot')
    tended('a copper golem waxed', f'copper_golem {AT} {{{STILL}}}', 'honeycomb', 'iron_axe', 'poppy')
    tended('a bogged shorn', f'bogged {AT} {{{STILL}}}', 'shears')
    tended('a creeper lit', f'creeper {AT} {{{STILL},ignited:0b,Fuse:200s}}', 'flint_and_steel')
    tended('an armadillo brushed', f'armadillo {AT} {{{B0}}}', 'brush', 'spider_eye')
    tended('an allay handed', f'allay {AT} {{{STILL}}}', 'dirt', None)
    tended('a piglin handed gold', f'piglin {AT} {{Silent:1b,IsImmuneToZombification:1b,attributes:[{{id:"movement_speed",base:0}}]}}', 'gold_ingot')
    tended('a zombie villager healed', f'zombie_villager {AT} {{{STILL},active_effects:[{{id:"weakness",duration:600}}],VillagerData:{{type:"plains",profession:"none",level:1}}}}', 'golden_apple', before=('time set midnight',))
    commands('day again', 'time set 1000', 'gamerule mob_griefing true')
    tended('a llama carpeted', f'llama {AT} {{{B0},Tame:1b,{MINE},Variant:0,Strength:3,attributes:[{{id:"max_health",base:20}}]}}', 'chest', 'hay_block')
    tended('a horse fed', f'horse {AT} {{{B0},Tame:1b,{MINE},Variant:0,Health:5f,attributes:[{{id:"max_health",base:20}}]}}', 'golden_apple', 'saddle', 'iron_horse_armor')
    tended('a wild horse fed', f'horse {AT} {{{B0},Variant:0,Temper:0,attributes:[{{id:"max_health",base:20}}]}}', 'sugar', 'stick')
    tended('a pig saddled', f'pig {AT} {{{B0},variant:"temperate"}}', 'saddle', 'carrot')
    tended('a strider saddled', f'strider {AT} {{{B0}}}', 'warped_fungus', 'saddle')
    tended('a happy ghast harnessed', f'happy_ghast 0.5 -60 5.5 {{{B0}}}', 'red_harness', 'snowball', 'shears')
    tended('a dried ghast fed', f'happy_ghast 0.5 -60 3.5 {{{STILL},Age:-24000}}', 'snowball')
    tended('a calf fed', f'cow {AT} {{{STILL},Age:-24000,variant:"temperate"}}', 'wheat', 'golden_dandelion')
    tended('a frog fed', f'frog {AT} {{{B0},variant:"temperate"}}', 'slime_ball')
    tended('a turtle fed', f'turtle {AT} {{{B0}}}', 'seagrass')
    tended('a panda fed', f'panda {AT} {{{B0},MainGene:"normal",HiddenGene:"normal"}}', 'bamboo')
    tended('a dolphin fed', f'dolphin {AT} {{{B0}}}', 'cod')
    tended('a fox fed', f'fox {AT} {{{B0},Type:"red"}}', 'sweet_berries')
    tended('a bee fed', f'bee {AT} {{{B0}}}', 'poppy')
    tended('a sniffer fed', f'sniffer {AT} {{{B0}}}', 'torchflower_seeds')
    tended('a mob named', f'zombie {AT} {{{STILL}}}', 'name_tag[custom_name="Bob"]')
    tended('a villager nods off', f'villager {AT} {{{STILL},VillagerData:{{type:"plains",profession:"nitwit",level:1}}}}', None)
    tended('a trader looked up', f'wandering_trader {AT} {{{STILL}}}', None)

    chapter('doings')
    # Things built, called up and set going.
    def done(name, act, before=(), hold=None, at=30.0, wait=0.8, secs=0.8, after=()):
        """The actor (looking down at `at` degrees) does something on the ground before them."""
        def go(s):
            s.cmd('kill @e[type=!player]', 'clear Actor', f'tp Actor 0.5 -60 0.5 0 {at}', *before)
            if hold:
                s.give(hold)
            s.wait(0.4)
            act(s)
            s.wait(secs)
            s.cmd(*after, 'fill -5 -60 -5 9 -54 11 air', 'fill -5 -63 -5 9 -62 11 dirt', 'fill -5 -61 -5 9 -61 11 grass_block', 'kill @e[type=!player]', 'clear Actor', 'effect clear @a', 'tp Actor 0.5 -60 0.5 0 0')
            s.wait(0.3)
            s.cmd('kill @e[type=item]', 'kill @e[type=experience_orb]')
        step(name, wait)(go)

    def on(x, y, z, face=1):
        return lambda s: s.use_on(x, y, z, face)

    def air(secs=0.0):
        """The held item used in the air, and after some time let go of."""
        def act(s):
            s.a.use_item(0.0, 30.0)
            if secs:
                s.wait(secs)
                s.a.send(41, vi(6) + pos_long(0, 0, 0) + b'\0' + vi(0))
        return act

    def order(*lines, wait=0.6):
        def act(s):
            for line in lines:
                s.cmd(line)
                s.wait(wait)
        return act

    # (One sees the top of a block from above only.)
    UP = ('setblock 0 -60 0 stone', 'tp Actor 0.5 -59 0.5 0 30')
    GOLEM = (*UP, 'setblock 2 -60 3 iron_block', 'setblock 2 -59 3 iron_block', 'setblock 1 -59 3 iron_block', 'setblock 3 -59 3 iron_block')
    done('an iron golem built', on(2, -59, 3), before=GOLEM, hold='carved_pumpkin')
    done('a snow golem built', on(2, -59, 3), before=(*UP, 'setblock 2 -60 3 snow_block', 'setblock 2 -59 3 snow_block'), hold='carved_pumpkin')
    done('a copper golem built', on(2, -60, 3), before=('setblock 2 -60 3 copper_block',), hold='carved_pumpkin')
    done('a wither built', on(3, -59, 3), before=(*UP, 'setblock 2 -60 3 soul_sand', 'setblock 2 -59 3 soul_sand', 'setblock 1 -59 3 soul_sand', 'setblock 3 -59 3 soul_sand', 'setblock 1 -58 3 wither_skeleton_skull', 'setblock 2 -58 3 wither_skeleton_skull'), hold='wither_skeleton_skull')
    done('a portal lit', on(1, -60, 3), before=('fill 0 -60 3 3 -56 3 obsidian', 'fill 1 -59 3 2 -57 3 air'), hold='flint_and_steel')
    done('an eye put in', on(2, -60, 3), before=('setblock 2 -60 3 end_portal_frame',), hold='ender_eye')
    done('an anchor blown up', on(2, -60, 3), before=('setblock 2 -60 3 respawn_anchor[charges=1]', 'gamemode creative Actor'), after=('gamemode survival Actor',))
    done('a lodestone', on(2, -60, 3), before=('setblock 2 -60 3 lodestone',), hold='compass')
    done('a sign waxed', on(2, -60, 3), before=('setblock 2 -60 3 oak_sign',), hold='honeycomb')
    done('an ender chest', lambda s: (s.use_on(2, -60, 3), s.wait(0.5), s.a.close()), before=('setblock 2 -60 3 ender_chest',))
    done('a shulker box', lambda s: (s.use_on(2, -60, 3), s.wait(0.5), s.a.close(), s.wait(0.6), s.cmd('setblock 2 -60 3 air destroy')), before=('setblock 2 -60 3 red_shulker_box{Items:[{Slot:0b,id:"dirt",count:3}]}',))
    done('a chest that is a trap', lambda s: (s.use_on(2, -60, 3), s.wait(0.5), s.a.close()), before=('setblock 2 -60 3 trapped_chest',))
    done('a disc taken out', on(2, -60, 3), before=('setblock 2 -60 3 jukebox{RecordItem:{id:"music_disc_cat",count:1}}',))
    done('a lectern given a book', on(2, -60, 3), before=('setblock 2 -60 3 lectern',), hold='written_book[written_book_content={title:"t",author:"a",pages:["x"]}]')
    done('a shelf filled', on(2, -60, 3, 2), before=('setblock 2 -60 3 oak_shelf[facing=north]',), hold='dirt 3')
    done('candles', on(2, -60, 3), before=('setblock 2 -60 3 candle',), hold='flint_and_steel')
    done('a cake with a candle', on(2, -60, 3), before=('setblock 2 -60 3 cake',), hold='candle')
    done('a cave vine picked', on(2, -59, 3), before=('setblock 2 -58 3 stone', 'setblock 2 -59 3 cave_vines[berries=true]'))
    done('berries picked', on(2, -60, 3), before=('setblock 2 -60 3 sweet_berry_bush[age=3]',))
    done('wheat grown', on(2, -60, 3), before=('setblock 2 -61 3 farmland[moisture=7]', 'setblock 2 -60 3 wheat[age=6]'), hold='bone_meal')
    done('a pumpkin carved', on(2, -60, 3, 2), before=('setblock 2 -60 3 pumpkin',), hold='shears')
    done('water scooped', air(), before=('fill 0 -61 1 1 -61 3 water',), hold='bucket', at=60.0)
    done('a bottle filled', air(), before=('fill 0 -61 1 1 -61 3 water',), hold='glass_bottle', at=60.0)
    for name, item, secs in (
        ('milk drunk', 'milk_bucket', 1.9), ('honey drunk', 'honey_bottle', 2.3), ('a stew eaten', 'suspicious_stew[suspicious_stew_effects=[{id:"night_vision",duration:100}]]', 1.9), ('an ominous bottle', 'ominous_bottle[ominous_bottle_amplifier=2]', 1.9),
        ('a golden apple', 'enchanted_golden_apple', 1.9), ('a soup', 'mushroom_stew', 1.9), ('dried kelp', 'dried_kelp', 1.1), ('rotten flesh', 'rotten_flesh[consumable={on_consume_effects:[{type:"apply_effects",effects:[{id:"hunger",duration:600}]}]}]', 1.9),
        ('a spear charged', 'iron_spear', 1.2), ('a brush in the air', 'brush', 0.8), ('riptide on land', 'trident[enchantments={riptide:1}]', 0.8), ('a shield lowered', 'shield', 0.6), ('a spyglass put down', 'spyglass', 0.6),
    ):
        done(name, air(secs), hold=item, before=('effect give Actor hunger 1 200',) if 'eaten' in name or 'soup' in name or 'kelp' in name or 'flesh' in name else ('effect give Actor poison 5',) if 'drunk' in name else ())
    done('sand brushed', lambda s: (s.use_on(2, -60, 3), s.wait(2.4)), before=('setblock 2 -60 3 suspicious_sand{item:{id:"emerald",count:1}}',), hold='brush')
    done('a vault opened', lambda s: (s.use_on(2, -60, 3), s.wait(2.5)), before=('setblock 2 -60 3 vault{config:{key_item:{id:"trial_key",count:1},loot_table:"minecraft:chests/simple_dungeon"}}',), hold='trial_key', secs=2)
    done('sand falls', order('setblock 2 -56 3 sand', wait=1.4))
    done('an anvil falls', order('setblock 2 -57 3 anvil', wait=1.4))
    done('a dripstone falls', order('setblock 2 -56 3 stone', 'setblock 2 -57 3 pointed_dripstone[vertical_direction=down]', 'setblock 2 -56 3 air', wait=0.6), secs=1.2)
    done('a rod struck', order('summon lightning_bolt 2.5 -59 3.5', wait=1.2), before=('setblock 2 -60 3 lightning_rod',))
    done('a shrieker shrieks', order('tp Actor 2.5 -59 3.5', wait=2.5), before=('gamerule spawn_wardens false', 'setblock 2 -60 3 sculk_shrieker[can_summon=true]'), after=('gamerule spawn_wardens true',))
    done('a sensor senses', order('setblock 3 -60 4 stone', 'setblock 3 -60 4 air', wait=1.2), before=('setblock 2 -60 3 sculk_sensor',), secs=1.5)
    done('a catalyst blooms', order('kill @e[type=pig]', wait=1.5), before=('setblock 2 -60 3 sculk_catalyst', 'summon pig 3.5 -60 3.5 {NoAI:1b,Silent:1b,Age:0,variant:"temperate"}'))
    done('a bell rung by a bow', order('summon arrow 2.5 -58.6 1.5 {Motion:[0.0,0.0,1.0]}', wait=1), before=('setblock 2 -60 3 stone', 'setblock 2 -59 3 bell[attachment=floor]'))
    done('a target hit', order('summon arrow 2.5 -59.5 1.5 {Motion:[0.0,0.0,1.0]}', wait=1.2), before=('setblock 2 -60 3 target',))
    done('a pot shot', order('summon arrow 2.5 -59.5 1.5 {Motion:[0.0,0.0,1.0]}', wait=1), before=('setblock 2 -60 3 decorated_pot',))
    done('a sponge put in', on(2, -61, 3), before=('fill 1 -60 2 3 -60 4 water', 'setblock 2 -60 3 air'), hold='sponge')
    done('lava meets water', order('setblock 2 -60 3 lava', 'setblock 3 -60 3 water', wait=1))
    done('ice melts to water', order('setblock 2 -60 3 ice', 'setblock 2 -60 3 air destroy', 'setblock 2 -60 3 frosted_ice[age=3]', wait=0.6), secs=1.6)
    done('a bee nest smoked', order('setblock 2 -60 3 campfire', 'setblock 2 -59 3 bee_nest[honey_level=5]', wait=0.4))
    done('the tnt goes off', order('summon tnt 2.5 -60 5.5 {fuse:10}', wait=1.5), before=('gamemode creative Actor',), after=('gamemode survival Actor',))
    done('a creeper goes off', order('summon creeper 2.5 -60 5.5 {ignited:1b,Fuse:5s,NoAI:1b}', wait=1.5), before=('gamemode creative Actor',), after=('gamemode survival Actor',))
    done('a wind charge bursts', order('summon wind_charge 2.5 -58 3.5 {Motion:[0.0,-0.5,0.0]}', wait=1.2))
    done('a cloud lingers', order('summon area_effect_cloud 0.5 -60 0.5 {Radius:2f,Duration:20,potion_contents:{potion:"swiftness"}}', wait=1.6))
    done('fangs bite', order('summon evoker_fangs 0.5 -60 0.5', wait=1.6))
    done('a firework bursts', order('summon firework_rocket 2.5 -58 5.5 {LifeTime:2,FireworksItem:{id:"firework_rocket",count:1,components:{fireworks:{explosions:[{shape:"star",colors:[I;255]}]}}}}', wait=1))
    done('an orb comes', order('summon experience_orb 1.5 -60 1.5 {Value:20s}', wait=1.2), after=('xp set Actor 0 levels', 'xp set Actor 0 points'))
    done('rain and thunder', order('weather rain', 'weather thunder', 'weather clear', wait=1.2))
    done('harder, softer', order('difficulty hard', 'difficulty peaceful', 'difficulty easy', wait=0.4))
    done('modes', order('gamemode creative Actor', 'gamemode adventure Actor', 'gamemode spectator Actor', 'gamemode survival Actor', wait=0.4))
    done('shrunk and grown', order('attribute Actor scale base set 0.5', 'attribute Actor scale base set 3', 'attribute Actor scale base set 1', wait=0.4))
    done('unseen and aglow', order('effect give Actor invisibility 5', 'effect give Actor glowing 5', 'effect clear Actor', wait=0.4))
    done('a trap of cobweb', order('tp Actor 2.5 -60 3.5', 'tp Actor 0.5 -60 0.5', wait=0.5), before=('setblock 2 -60 3 cobweb',))
    done('a skeleton shoots', order('summon skeleton 0.5 -60 6.5 {equipment:{mainhand:{id:"bow"},head:{id:"stone"}},attributes:[{id:"movement_speed",base:0}]}', wait=3.5), after=('effect give Actor instant_health 1 5',))

    chapter('foes')
    # What mobs do to the players of their own accord.
    commands('a night of foes', 'time set midnight', 'difficulty normal', 'gamerule advance_time false', 'gamerule spawn_mobs false')

    def foe(name, summon, wait=3.0, before=(), then=()):
        """A mob is let loose on the actor, who stands and bears it."""
        def go(s):
            s.cmd('kill @e[type=!player]', 'clear Actor', 'effect clear @a', 'tp Actor 0.5 -60 0.5 0 0', 'tp Watcher 3.5 -60 0.5 90 0', 'gamemode creative Watcher',
                  'effect give Actor resistance infinite 3', 'effect give Actor instant_health 1 5', *before)
            s.wait(0.4)
            s.cmd(*(f'summon {line}' for line in ([summon] if isinstance(summon, str) else summon)))
            s.wait(wait)
            for line in then:
                s.cmd(line)
                s.wait(1)
            s.cmd('kill @e[type=!player]', 'kill @e[type=!player]', 'fill -5 -60 -5 9 -54 11 air', 'fill -5 -63 -5 9 -62 11 dirt', 'fill -5 -61 -5 9 -61 11 grass_block', 'effect clear @a')
            s.wait(0.4)
        step(name, 0.5)(go)

    AHEAD, FAR = '0.5 -60 3.5', '0.5 -60 7.5'
    foe('a zombie strikes', f'zombie {AHEAD}')
    foe('a husk strikes', f'husk {AHEAD}')
    foe('a drowned throws', f'drowned {FAR} {{equipment:{{mainhand:{{id:trident}}}}}}', wait=4)
    foe('a stray shoots', f'stray {FAR} {{equipment:{{mainhand:{{id:bow}}}}}}')
    foe('a bogged shoots', f'bogged {FAR} {{equipment:{{mainhand:{{id:bow}}}}}}', wait=4)
    foe('a parched shoots', f'parched {FAR} {{equipment:{{mainhand:{{id:bow}}}}}}', wait=4)
    foe('a wither skeleton strikes', f'wither_skeleton {AHEAD} {{equipment:{{mainhand:{{id:stone_sword}}}}}}')
    foe('a pillager shoots', f'pillager {FAR} {{equipment:{{mainhand:{{id:crossbow}}}}}}', wait=5)
    foe('a vindicator strikes', f'vindicator {AHEAD} {{equipment:{{mainhand:{{id:iron_axe}}}}}}')
    foe('an evoker casts', f'evoker {FAR}', wait=8)
    foe('an illusioner casts', f'illusioner {FAR} {{equipment:{{mainhand:{{id:bow}}}}}}', wait=5)
    foe('a vex strikes', f'vex {AHEAD} {{equipment:{{mainhand:{{id:iron_sword}}}}}}', wait=4)
    foe('a ravager strikes', f'ravager {AHEAD}')
    foe('a witch throws', f'witch {FAR}', wait=5)
    foe('a spider leaps', f'spider {FAR}')
    foe('a cave spider bites', f'cave_spider {AHEAD}')
    foe('an enderman strikes', f'enderman {AHEAD}', then=('damage @e[type=enderman,limit=1] 1 player_attack by Actor', 'damage @e[type=enderman,limit=1] 1 arrow'))
    foe('an endermite bites', f'endermite {AHEAD}')
    foe('a silverfish bites', f'silverfish {AHEAD}')
    foe('a slime jumps', f'slime {AHEAD} {{Size:1}}', wait=4)
    foe('a magma cube jumps', f'magma_cube {AHEAD} {{Size:1}}', wait=4)
    foe('a phantom swoops', 'phantom 0.5 -50 7.5', wait=8)
    foe('a blaze shoots', f'blaze {FAR}', wait=6)
    foe('a ghast shoots', 'ghast 0.5 -52 22.5', wait=6)
    foe('a shulker shoots', f'shulker {FAR}', wait=6)
    foe('a guardian beams', 'guardian 0.5 -59 7.5', wait=6, before=('fill -2 -60 5 3 -58 10 glass', 'fill -1 -60 6 2 -58 9 water', 'fill -1 -59 5 2 -58 5 air'))
    foe('an elder guardian haunts', f'elder_guardian {FAR}', wait=4)
    foe('a hoglin tosses', f'hoglin {AHEAD} {{IsImmuneToZombification:1b}}')
    foe('a zoglin tosses', f'zoglin {AHEAD}')
    foe('a piglin strikes', f'piglin {AHEAD} {{IsImmuneToZombification:1b,equipment:{{mainhand:{{id:golden_sword}}}}}}', wait=4)
    foe('a brute strikes', f'piglin_brute {AHEAD} {{IsImmuneToZombification:1b,equipment:{{mainhand:{{id:golden_axe}}}}}}')
    foe('a breeze shoots', f'breeze {FAR}', wait=6)
    foe('a creaking strikes', f'creaking {AHEAD}')
    foe('a warden comes', f'warden {FAR}', wait=8, then=('damage @e[type=warden,limit=1] 1 player_attack by Actor', 'effect give Actor instant_health 1 5') * 3)
    foe('a bee stings', f'bee {AHEAD}', then=('damage @e[type=bee,limit=1] 1 player_attack by Actor',) * 3)
    foe('a wolf bites', f'wolf {AHEAD}', wait=1, then=('damage @e[type=wolf,limit=1] 1 player_attack by Actor',) * 2)
    foe('a llama spits', f'llama {FAR}', wait=1, then=('damage @e[type=llama,limit=1] 1 player_attack by Actor',) * 3)
    foe('a polar bear strikes', f'polar_bear {AHEAD}', wait=1, then=('damage @e[type=polar_bear,limit=1] 1 player_attack by Actor',) * 3)
    foe('a panda strikes', f'panda {AHEAD}', wait=1, then=('damage @e[type=panda,limit=1] 1 player_attack by Actor',) * 3)
    foe('a golem strikes', f'iron_golem {AHEAD}', wait=1, then=('damage @e[type=iron_golem,limit=1] 1 player_attack by Actor',) * 3)
    foe('a pufferfish swells', f'pufferfish {AHEAD}', before=('gamemode survival Watcher', 'fill -2 -60 2 3 -60 5 water'), wait=4)
    foe('zombies and a villager', (f'zombie {FAR}', f'villager {AHEAD}'), wait=5, before=('difficulty hard',), then=('difficulty normal',))
    foe('a fox and a hen', (f'fox {FAR}', f'chicken {AHEAD}'), wait=6)
    foe('a frog and a slime', (f'frog {FAR}', f'slime {AHEAD} {{Size:0}}'), wait=6)
    foe('a turned pig', f'pig {AHEAD}', wait=0.5, then=('summon lightning_bolt 0.5 -60 3.5',))
    commands('no more foes', 'time set 1000', 'difficulty easy', 'gamerule advance_time true', 'gamerule spawn_mobs true', 'gamemode survival Watcher')

    chapter('beasts')
    # What mobs do for themselves, and what becomes of them.
    commands('a quiet field', 'time set 1000', 'gamerule advance_time false', 'gamerule spawn_mobs false', 'gamemode creative Watcher')

    def beast(name, summon, wait=3.0, before=(), then=(), gap=1.0):
        """Mobs are set down and watched; both players only look on."""
        def go(s):
            s.cmd('kill @e[type=!player]', 'clear Actor', 'effect clear @a', 'gamemode creative Actor', 'tp Actor 0.5 -60 0.5 0 0', 'tp Watcher 3.5 -60 0.5 90 0', *before)
            s.wait(0.4)
            s.cmd(*(f'summon {line}' for line in ([summon] if isinstance(summon, str) else summon)))
            s.wait(wait)
            for line in then:
                s.cmd(line)
                s.wait(gap)
            s.cmd('kill @e[type=!player]', 'kill @e[type=!player]', 'fill -5 -60 -5 9 -54 11 air', 'fill -5 -63 -5 9 -62 11 dirt', 'fill -5 -61 -5 9 -61 11 grass_block', 'effect clear @a')
            s.wait(0.4)
        step(name, 0.5)(go)

    HERE, THERE = '0.5 -60 3.5', '1.5 -60 4.5'
    for kind in ('cow', 'pig', 'rabbit', 'wolf', 'cat', 'frog', 'turtle', 'bee', 'hoglin', 'strider', 'horse', 'llama', 'fox', 'goat', 'panda', 'axolotl', 'camel', 'armadillo', 'sniffer'):
        more = ',Tame:1b,Owner:[I;1,2,3,4]' if kind in ('wolf', 'cat', 'horse', 'llama') else ',IsImmuneToZombification:1b' if kind == 'hoglin' else ''
        beast(f'{kind}s in love', (f'{kind} {HERE} {{InLove:600{more}}}', f'{kind} {THERE} {{InLove:600{more}}}'), wait=4.5)
    chapter('changes')
    commands('a quiet field again', 'time set 1000', 'gamerule advance_time false', 'gamerule spawn_mobs false', 'gamemode creative Watcher')
    beast('a hen lays', f'chicken {HERE} {{EggLayTime:10}}', wait=1.5)
    beast('a calf grows up', f'cow {HERE} {{Age:-10}}', wait=1.5)
    beast('a tadpole grows up', f'tadpole {HERE} {{Age:23990}}', wait=1.5)
    beast('a zombie drowns', f'zombie {HERE} {{InWaterTime:595,NoAI:1b,IsBaby:0b}}', before=('fill -1 -60 2 2 -58 5 water',), wait=1.5)
    beast('a zombie turns', f'zombie {HERE} {{DrownedConversionTime:10,IsBaby:0b}}', wait=1.5)
    beast('a husk turns', f'husk {HERE} {{DrownedConversionTime:10,IsBaby:0b}}', wait=1.5)
    beast('a skeleton freezes', f'skeleton {HERE} {{StrayConversionTime:10}}', before=('fill 0 -60 3 0 -59 3 powder_snow', 'time set midnight'), wait=1.5, then=('time set 1000',))
    beast('a piglin turns', f'piglin {HERE} {{TimeInOverworld:290}}', wait=1.5)
    beast('a hoglin turns', f'hoglin {HERE} {{TimeInOverworld:290}}', wait=1.5)
    beast('a villager is healed', f'zombie_villager {HERE} {{ConversionTime:10}}', wait=1.5)
    for kind in ('villager', 'mooshroom', 'creeper'):
        beast(f'a {kind} struck', f'{kind} {HERE}', wait=0.5, then=('summon lightning_bolt 0.5 -60 3.5',))
    beast('a slime splits', f'slime {HERE} {{Size:3}}', wait=0.5, then=('damage @e[type=slime,limit=1,sort=nearest] 100 player_attack by Actor',), gap=2)
    beast('a zombie takes a sword', f'zombie {HERE} {{CanPickUpLoot:1b,IsBaby:0b}}', wait=1.5, before=('time set midnight',), then=(f'summon item {HERE} {{Item:{{id:diamond_sword}}}}', f'summon item {HERE} {{Item:{{id:iron_helmet}}}}', 'time set 1000'), gap=2)
    beast('an allay fetches', f'allay {HERE} {{equipment:{{mainhand:{{id:stone}}}}}}', wait=0.5, then=('summon item 0.5 -60 6.5 {Item:{id:stone,count:3},PickupDelay:0}',), gap=4)
    beast('a fox fetches', f'fox {HERE}', wait=0.5, then=(f'summon item {THERE} {{Item:{{id:sweet_berries,count:2}},PickupDelay:0}}',), gap=5)
    beast('an armadillo rolls up', f'armadillo {HERE}', wait=1, then=('damage @e[type=armadillo,limit=1] 1 player_attack by Actor',), gap=5)
    beast('an axolotl plays dead', f'axolotl {HERE}', wait=1, before=('fill -1 -60 2 2 -58 5 water',), then=('damage @e[type=axolotl,limit=1] 4 player_attack by Actor',) * 4)
    beast('a parrot dances', f'parrot {HERE}', wait=0.5, then=('setblock 2 -60 3 jukebox{RecordItem:{id:"minecraft:music_disc_cat"}}', 'setblock 2 -60 3 air'), gap=2)
    beast('a camel sits', f'camel {HERE} {{LastPoseTick:-1L}}')
    beast('a golem offers a poppy', (f'iron_golem {HERE}', f'villager {THERE} {{Age:-24000}}'), wait=6)
    beast('villagers meet', (f'villager {HERE} {{Inventory:[{{id:bread,count:12}}]}}', f'villager {THERE} {{Inventory:[{{id:bread,count:12}}]}}'), wait=6,
          before=('setblock 3 -60 6 bell', 'setblock -2 -60 6 white_bed[part=head,facing=north]', 'setblock -2 -60 7 white_bed[part=foot,facing=north]'))
    beast('a villager takes up work', f'villager {HERE}', wait=6, before=('setblock 2 -60 5 composter',))
    beast('a copper golem at work', f'copper_golem {HERE}', wait=8, before=('setblock 2 -60 5 copper_chest{Items:[{Slot:0b,id:stone,count:20}]}', 'setblock -1 -60 5 chest'))
    beast('a sniffer digs', f'sniffer {HERE}', wait=8)
    beast('a panda sneezes', f'panda {HERE} {{Age:-24000,MainGene:"weak",HiddenGene:"weak"}}', wait=8)
    beast('a goat rams', (f'goat {HERE} {{IsScreamingGoat:1b}}', 'zombie 0.5 -60 9.5 {NoAI:1b,IsBaby:0b,Silent:1b}'), wait=8)
    beast('a sulfur cube swallows', f'sulfur_cube {HERE} {{Size:1}}', wait=0.5, then=(f'summon item {THERE} {{Item:{{id:stone,count:1}},PickupDelay:0}}',), gap=5)
    beast('a wither awakes', f'wither {HERE} {{Invul:20}}', wait=2.5)
    commands('the field is left', 'gamerule advance_time true', 'gamerule spawn_mobs true', 'gamemode survival Watcher', 'gamemode survival Actor')

    chapter('harms')
    # All that hurts, and what is broken.
    commands('a field of pain', 'gamerule natural_health_regeneration false', 'gamerule spawn_mobs false', 'gamerule random_tick_speed 0')

    def harm(name, *lines, wait=1.2, secs=0.2, end=()):
        """Something befalls the actor, who has all their hearts before."""
        def go(s):
            s.a.send(12, vi(0))  # (alive again, if the last one was the end of them)
            s.wait(0.2)
            s.a.send(44)
            s.cmd('kill @e[type=!player]', 'clear Actor', 'effect clear @a', 'gamemode survival Actor', 'tp Actor 0.5 -60 0.5 0 30', 'tp Watcher 3.5 -60 0.5 90 0', 'effect give Actor instant_health 1 5', 'effect give Actor saturation 1 20')
            s.wait(0.6)
            for line in lines:
                if isinstance(line, str):
                    s.cmd(line)
                else:
                    line(s)
                s.wait(secs)
            s.wait(wait)
            s.cmd(*end, 'kill @e[type=!player]', 'fill -5 -60 -5 9 -54 11 air', 'fill -5 -63 -5 9 -62 11 dirt', 'fill -5 -61 -5 9 -61 11 grass_block', 'effect clear @a', 'tp Actor 0.5 -60 0.5 0 30')
            s.wait(0.4)
        step(name, 0.5)(go)

    for kind in ('in_fire', 'on_fire', 'lava', 'hot_floor', 'in_wall', 'cramming', 'drown', 'starve', 'cactus', 'fall', 'ender_pearl', 'fly_into_wall', 'out_of_world', 'generic', 'magic', 'wither', 'dragon_breath', 'dry_out',
                 'sweet_berry_bush', 'freeze', 'stalagmite', 'falling_block', 'falling_anvil', 'falling_stalactite', 'sting', 'mob_attack', 'player_attack', 'arrow', 'trident', 'fireworks', 'thrown', 'thorns', 'explosion',
                 'sonic_boom', 'bad_respawn_point', 'outside_border', 'generic_kill', 'wind_charge', 'mace_smash', 'campfire', 'lightning_bolt', 'spit', 'spear'):
        harm(f'harm by {kind}', f'damage Actor 3 {kind}', wait=0.6)
    harm('fire underfoot', 'setblock 0 -60 0 fire', wait=2)
    harm('soul fire underfoot', 'setblock 0 -61 0 soul_sand', 'setblock 0 -60 0 soul_fire', wait=2)
    harm('lava underfoot', 'setblock 0 -60 0 lava', wait=1, end=('setblock 0 -60 0 air',))
    harm('magma underfoot', 'setblock 0 -61 0 magma_block', wait=1.5)
    harm('a campfire underfoot', 'tp Actor 0.5 -59 0.5', 'setblock 0 -60 0 campfire', wait=1.5)
    harm('sand overhead', 'fill 0 -60 0 0 -58 0 sand', wait=1.5)
    harm('powder snow around', 'fill 0 -60 0 0 -58 0 powder_snow', wait=9)
    harm('a cactus beside', 'setblock 1 -61 0 sand', 'setblock 1 -60 0 cactus', 'tp Actor 0.75 -60 0.5', wait=1.5)
    harm('an anvil on the head', 'setblock 0 -55 0 anvil', wait=2)
    harm('a dripstone on the head', 'setblock 0 -54 0 stone', 'setblock 0 -55 0 pointed_dripstone[vertical_direction=down]', 'setblock 0 -54 0 air', wait=2)
    harm('lightning', 'summon lightning_bolt 0.5 -60 0.5', wait=2)
    for effect in ('instant_damage', 'poison', 'wither', 'levitation', 'infested', 'oozing', 'weaving', 'wind_charged', 'hunger', 'nausea', 'conduit_power', 'dolphins_grace', 'slow_falling', 'invisibility', 'glowing', 'raid_omen'):
        harm(f'{effect} upon them', f'effect give Actor {effect} {1 if effect == "instant_damage" else 5} 1', 'damage Actor 1', 'effect clear Actor', secs=0.7)
    for thing in ('oak_boat', 'bamboo_chest_raft', 'minecart', 'chest_minecart', 'hopper_minecart', 'furnace_minecart', 'tnt_minecart', 'spawner_minecart', 'command_block_minecart', 'armor_stand', 'end_crystal', 'item', 'experience_orb', 'mannequin'):
        extra = {'item': ' {Item:{id:stone},PickupDelay:100}', 'experience_orb': ' {Value:3}'}.get(thing, '')
        harm(f'{thing} struck and broken', f'summon {thing} 2.5 -60 5.5{extra}', f'damage @e[type={thing},limit=1] 1 player_attack by Actor', f'damage @e[type={thing},limit=1] 1 arrow', f'damage @e[type={thing},limit=1] 100 in_fire',
             f'damage @e[type={thing},limit=1] 100 player_attack by Actor', f'damage @e[type={thing},limit=1] 100 generic_kill', secs=0.4)
    for thing in ('item_frame', 'glow_item_frame', 'painting', 'leash_knot'):
        harm(f'{thing} left without a wall', 'setblock 2 -60 5 oak_fence' if thing == 'leash_knot' else 'setblock 2 -60 6 stone', f'summon {thing} 2 -60 5 {{Facing:2b,facing:2b,Item:{{id:stone}}}}', 'setblock 2 -60 6 air', 'setblock 2 -60 5 air', secs=0.6, wait=5.5)
    commands('no more harm', 'gamerule natural_health_regeneration true', 'gamerule spawn_mobs true', 'gamerule random_tick_speed 3')

    chapter('worlds')
    # Screens.
    @step('the inventory clicked')
    def _(s):
        s.cmd('clear Actor', 'give Actor oak_log 4')
        s.wait(0.2)
        s.a.window = 0
        s.a.click(36)
        s.wait(0.2)
        s.a.click(1)
        s.wait(0.3)
        s.a.click(0, 0, 1)
        s.wait(0.3)
        s.a.close()

    @step('a recipe from the book', wait=0.6)
    def _(s):
        s.cmd('clear Actor', 'recipe give Actor minecraft:stick', 'give Actor oak_planks 8')
        s.wait(0.3)
        s.cmd('recipe take Actor *', 'clear Actor')

    @step('statistics')
    def _(s):
        s.cmd('execute as Actor run trigger none')
        s.a.send(12, vi(1))

    @step('game rules asked')
    def _(s):
        s.a.send(12, vi(2))

    @step('suggestions')
    def _(s):
        s.a.send(15, vi(7) + st('/gamemode s'))

    @step('a command of the player')
    def _(s):
        s.a.send(7, st('time query daytime'))
        s.wait(0.2)
        s.a.send(7, st('nonsense here'))
        s.wait(0.2)
        s.a.send(7, st('give'))

    @step('chat', wait=0.8)
    def _(s):
        import time
        s.a.send(9, st('hello there') + struct.pack('>qq', int(time.time() * 1000), 0) + b'\0' + vi(0) + b'\0\0\0' + b'\1')

    @step('a block picked')
    def _(s):
        s.cmd('gamemode creative Actor', 'setblock 1 -60 2 gold_block')
        s.wait(0.3)
        s.a.send(36, pos_long(1, -60, 2) + b'\0')
        s.wait(0.3)
        s.cmd('setblock 1 -60 2 air', 'clear Actor', 'gamemode survival Actor')

    # Beds, death and other worlds.
    @step('asleep', wait=1)
    def _(s):
        s.cmd('time set midnight', 'setblock 1 -60 2 red_bed[part=foot,facing=south]', 'setblock 1 -60 3 red_bed[part=head,facing=south]')
        s.wait(0.4)
        s.use_on(1, -60, 2, 1)
        s.wait(1)
        s.a.send(42, vi(s.a.id) + vi(0) + vi(0))

    @step('a bed by day', wait=0.6)
    def _(s):
        s.cmd('time set 1000')
        s.wait(0.3)
        s.use_on(1, -60, 2, 1)
        s.wait(0.3)
        s.cmd('fill 1 -60 2 1 -60 3 air', 'kill @e[type=item]')

    @step('lightning', wait=1)
    def _(s):
        s.cmd('summon lightning_bolt 20 -60 20')
        s.wait(1)
        s.cmd('fill 18 -60 18 22 -58 22 air')

    @step('an explosion', wait=1)
    def _(s):
        s.cmd('gamemode creative @a', 'summon tnt 8 -58 0 {fuse:1}')
        s.wait(0.8)
        s.cmd('gamemode survival @a', 'kill @e[type=!player]', 'fill 3 -61 -5 13 -61 5 grass_block', 'fill 3 -62 -5 13 -63 5 dirt')

    @step('dead', wait=1.5)
    def _(s):
        s.cmd('give Actor stone 3', 'xp set Actor 3 levels')
        s.wait(0.3)
        s.cmd('kill Actor')

    @step('alive again', wait=1.5)
    def _(s):
        s.a.send(12, vi(0))
        s.wait(0.8)
        s.a.send(44)

    @step('swept a third time', wait=0.5)
    def _(s):
        s.cmd('kill @e[type=!player]', 'clear Actor', 'xp set Actor 0 levels', 'tp Actor 0.5 -60 0.5 0 0', 'tp Watcher 3.5 -60 0.5 90 0')

    @step('to the Nether', wait=2.5)
    def _(s):
        s.cmd('execute in the_nether run forceload add 0 0')
        s.wait(1.5)
        s.cmd('execute in the_nether run fill -2 99 -2 2 99 2 stone', 'execute in the_nether run fill -2 100 -2 2 103 2 air', 'execute in the_nether run tp Actor 0.5 100 0.5')
        s.wait(1)
        s.a.send(44)

    @step('and back', wait=2)
    def _(s):
        s.cmd('execute in overworld run tp Actor 0.5 -60 0.5')
        s.wait(1)
        s.a.send(44)

    @step('both to the End', wait=2.5)
    def _(s):
        s.cmd('execute in the_end run forceload add 3000 0')
        s.wait(1.5)
        s.cmd('execute in the_end run fill 2990 99 -8 3008 99 8 stone', 'effect give Actor speed 60 1', 'effect give Watcher night_vision 60',
              'execute in the_end positioned 3003 100 3 run summon cow ~ ~ ~ {NoAI:1b,Silent:1b}',
              'execute in the_end run tp Actor 3000.5 100 0.5 0 0', 'execute in the_end run tp Watcher 3003.5 100 0.5 90 0')
        s.wait(1)
        s.a.send(44)
        s.b.send(44)

    @step('the poem begins', wait=1.5)
    def _(s):
        s.cmd('execute in the_end run setblock 3000 100 0 end_portal')

    @step('what happens to the reader', wait=1.5)
    def _(s):
        s.cmd('damage Actor 4', 'damage Actor 4 player_attack by Watcher', 'kill Actor', 'effect give Actor jump_boost 30', 'give Actor stone 2',
              'execute in the_end run summon experience_orb 3000.5 100 0.5 {Value:5s}', 'execute in the_end run tp Actor 3002 100 2',
              'execute in the_end positioned 3000 100 0 run tellraw @a {"selector":"@e[type=player,distance=..20]"}',
              'execute in the_end positioned 3000 100 0 run tellraw @a {"selector":"@p"}', 'execute as Actor at @s run playsound block.bell.use master @a ~ ~ ~')

    @step('the poem is over', wait=2.5)
    def _(s):
        s.a.send(12, vi(0))
        s.wait(1)
        s.a.send(44)

    @step('the watcher comes home', wait=2)
    def _(s):
        s.cmd('execute in overworld run tp Watcher 3.5 -60 0.5 90 0')
        s.wait(1)
        s.b.send(44)

    @step('the watcher leaves', wait=1)
    def _(s):
        s.b.sock.close()
        s.b_log, s.b = s.b, None
        s.a.pump(1)

    @step('the end', wait=0)
    def _(s):
        s.b = s.b_log
        s.b.pump = lambda secs: None
