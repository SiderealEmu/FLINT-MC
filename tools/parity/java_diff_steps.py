"""The session java_diff.py plays: what the acting player does and what the console orders."""
import struct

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

    @step('the watcher leaves', wait=1)
    def _(s):
        s.b.sock.close()
        s.b_log, s.b = s.b, None
        s.a.pump(1)

    @step('the end', wait=0)
    def _(s):
        s.b = s.b_log
        s.b.pump = lambda secs: None
