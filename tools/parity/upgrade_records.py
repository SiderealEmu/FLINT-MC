#!/usr/bin/env python3
"""Records as older versions of the game saved them, one line each ("KIND VERSION SNBT"), for
Upgrade.java: something for every step of the upgrade (src/world/datafix), odd cases too.
usage: upgrade_records.py > records.txt"""

V118, V1182, V119, V1194, V1201, V1202, V1204, V1206, V121, V1213, V1214, V1215, V1216, V1218, V12110, V12111 = (
    2865, 2975, 3105, 3337, 3465, 3578, 3700, 3839, 3953, 4082, 4189, 4325, 4435, 4440, 4556, 4671)
VERSIONS = [V118, V1182, V119, V1194, V1201, V1202, V1204, V1206, V121, V1213, V1214, V1215, V1216, V12110, V12111, 4790, 5010, 5120]


def out(kind, version, snbt):
    print(kind, version, snbt)


def entity(version, *snbt):
    # (Each in a record of its own: vanilla leaves a whole list alone if it doesn't know one thing in it.)
    for e in snbt:
        out("entities", version, "{Entities:[%s],Position:[I;1,2]}" % e)


def block_entity(version, *snbt):
    for b in snbt:
        out("chunk", version, '{Status:"full",__context:{dimension:"minecraft:overworld"},sections:[],block_entities:[%s]}' % b)


SEEN = [0]


def item(version, *snbt):
    """Items in a chest; every seventh also on the ground, with a player and in a shulker box."""
    count = "Count:1b" if version < 3818 else "count:1"
    for s in snbt:
        i = s if s.startswith("{") else "{id:\"minecraft:%s\",%s}" % (s, count)
        block_entity(version, '{id:"minecraft:chest",x:1,y:2,z:3,Items:[{Slot:3b,%s]}' % i[1:])
        SEEN[0] += 1
        if SEEN[0] % 7:
            continue
        entity(version, '{id:"minecraft:item",Item:%s}' % i)
        out("player", version, "{Inventory:[{Slot:3b,%s],EnderItems:[{Slot:4b,%s]}" % (i[1:], i[1:]))
        if version < 3818:
            box = 'Count:1b,tag:{BlockEntityTag:{Items:[{Slot:5b,%s]}}' % i[1:]
        else:
            box = 'count:1,components:{"minecraft:container":[{slot:5,item:%s}]}' % i
        block_entity(version, '{id:"minecraft:chest",Items:[{Slot:0b,id:"minecraft:white_shulker_box",%s}]}' % box)


def tagged(version, id, *tags):
    item(version, *['{id:"minecraft:%s",Count:2b,tag:{%s}}' % (id, t) for t in tags])


def made(version, id, *components):
    item(version, *['{id:"minecraft:%s",count:2,components:{%s}}' % (id, c) for c in components])


# ---- level.dat and the terrain's settings
LEVEL = ('BorderCenterX:3.5d,BorderCenterZ:-8.0d,BorderSize:1000.0d,BorderSizeLerpTime:40L,BorderSizeLerpTarget:900.0d,BorderSafeZone:4.0d,'
         'BorderDamagePerBlock:0.3d,BorderWarningBlocks:6,BorderWarningTime:12,SpawnX:10,SpawnY:70,SpawnZ:-20,SpawnAngle:90.0f,Time:12345L,DayTime:6000L,'
         'Difficulty:3b,DifficultyLocked:1b,hardcore:1b,clearWeatherTime:5,rainTime:100,thunderTime:200,raining:1b,thundering:0b,'
         'WanderingTraderSpawnDelay:1200,WanderingTraderSpawnChance:50,WanderingTraderId:[I;1,2,3,4],LevelName:"old",allowCommands:1b')
RULES = ["announceAdvancements", "commandBlockOutput", "disableElytraMovementCheck", "disableRaids", "doDaylightCycle", "doEntityDrops", "doFireTick",
         "doImmediateRespawn", "doInsomnia", "doLimitedCrafting", "doMobLoot", "doMobSpawning", "doPatrolSpawning", "doTileDrops", "doTraderSpawning",
         "doWeatherCycle", "drowningDamage", "fallDamage", "fireDamage", "forgiveDeadPlayers", "freezeDamage", "keepInventory", "logAdminCommands",
         "mobGriefing", "naturalRegeneration", "reducedDebugInfo", "sendCommandFeedback", "showDeathMessages", "spectatorsGenerateChunks", "universalAnger",
         "allowFireTicksAwayFromPlayer", "allowEnteringNetherUsingPortals", "blockExplosionDropDecay", "commandBlocksEnabled", "enableCommandBlocks",
         "disablePlayerMovementCheck", "doVinesSpread", "doWardenSpawning", "enderPearlsVanishOnDeath", "globalSoundEvents", "lavaSourceConversion", "locatorBar",
         "mobExplosionDropDecay", "projectilesCanBreakBlocks", "pvp", "spawnMonsters", "spawnerBlocksEnabled", "tntExplodes", "tntExplosionDropDecay",
         "waterSourceConversion", "entitiesWithPassengersCanUsePortals"]
NUMBERS = ["maxCommandChainLength", "maxEntityCramming", "playersSleepingPercentage", "randomTickSpeed", "spawnRadius", "commandModificationBlockLimit",
           "maxCommandForkCount", "minecartMaxSpeed", "playersNetherPortalCreativeDelay", "playersNetherPortalDefaultDelay", "snowAccumulationHeight", "spawnChunkRadius"]
for v in VERSIONS:
    out("level", v, "{%s}" % LEVEL)
    out("level", v, "{}")
    for value in ("true", "false", "TRUE", "nonsense"):
        out("level", v, "{GameRules:{%s}}" % ",".join('%s:"%s"' % (r, value) for r in RULES))
    for value in ("3", "-5", "100", "0", "x", "99999999999"):
        out("level", v, "{GameRules:{%s}}" % ",".join('%s:"%s"' % (r, value) for r in NUMBERS))
    out("level", v, '{GameRules:{doFireTick:"true",allowFireTicksAwayFromPlayer:"true",gameLoopFunction:"a:b"}}')
    out("level", v, '{enabled_features:["minecraft:vanilla","minecraft:update_1_20","minecraft:update_1_21","minecraft:bundle","minecraft:winter_drop",'
        '"minecraft:locator_bar","minecraft:trade_rebalance"]}')
    out("level", v, '{enabled_features:["minecraft:vanilla"],removed_features:["minecraft:old"]}')
    out("level", v, '{DragonFight:{NeedsStateScanning:1b,DragonKilled:1b,PreviouslyKilled:0b,Dragon:[I;1,2,3,4],ExitPortalLocation:{X:0,Y:60,Z:0},'
        'Gateways:[I;1,2,3],IsRespawning:1b}}')
    out("level", v, '{DimensionData:{"1":{DragonFight:{NeedsStateScanning:0b,DragonKilled:0b,ExitPortalLocation:{X:0,Y:60,Z:1},Gateways:[I;5,2]}}}}')
    out("level", v, '{ScheduledEvents:[{Name:"a:b",TriggerTime:12L,Callback:{Type:"minecraft:function",Name:"a:b"}},{Name:"c:d",TriggerTime:13L,'
        'Callback:{Type:"function_tag",Name:"c:d"}}]}')
    text = '"plain"' if v >= 4290 else "'{\"text\":\"bar\",\"color\":\"red\"}'"
    out("level", v, '{CustomBossEvents:{"a:b":{Name:%s,Value:3,Max:10,Color:"red",Players:[]}}}' % text)
    out("level", v, "{Difficulty:0b,Time:77L}")
    out("level", v, "{Difficulty:1b,hardcore:0b}")
    if v < 4771:
        out("level", v, '{WorldGenSettings:{seed:5L,generate_features:1b,bonus_chest:0b}}')
SPREAD = '{spacing:34,separation:8,salt:10387312}'
for v in (V118, V1182, V119):
    out("world_gen", v, '{seed:5L,dimensions:{"minecraft:overworld":{type:"minecraft:overworld",generator:{type:"minecraft:flat",settings:{biome:"minecraft:plains",'
        'structures:{structures:{"minecraft:village":%s,"minecraft:mineshaft":{spacing:1,separation:0,salt:0}},stronghold:{distance:32,spread:3,count:128}},layers:'
        '[{block:"minecraft:grass",height:1},{block:"minecraft:chain",height:2}]}}},"minecraft:the_nether":{type:"minecraft:the_nether",generator:{type:"minecraft:noise",'
        'settings:"minecraft:nether",biome_source:{type:"minecraft:multi_noise",preset:"minecraft:nether"}}}}}' % SPREAD)
    out("world_gen", v, '{dimensions:{a:{generator:{settings:{structures:{structures:{}}}}},b:{generator:{settings:{structures:{stronghold:{count:1}}}}},c:{generator:'
        '{settings:{}}}}}')
out("world_gen", V1194, '{dimensions:{"minecraft:overworld":{type:"minecraft:overworld",generator:{type:"minecraft:noise",settings:"minecraft:overworld",biome_source:'
    '{type:"minecraft:multi_noise",preset:"minecraft:overworld_update_1_20"}}}}}')

# ---- files of data/
for v in VERSIONS:
    text = '{text:"n",color:"red"}' if v >= 4290 else "'{\"text\":\"n\",\"color\":\"red\"}'"
    out("scoreboard", v, "{data:{Objectives:[{Name:a,DisplayName:%s,CriteriaName:dummy}],Teams:[{Name:t,DisplayName:%s,MemberNamePrefix:%s,MemberNameSuffix:%s}],"
        "PlayerScores:[{Name:x,Objective:a,Score:3,Locked:0b,display:%s}],DisplaySlots:{%s}}}" % (
            (text,) * 5 + (",".join("slot_%d:a%d" % (i, i) for i in range(21)) if v < 3566 else "list:a",)))
    if v < 3807:
        out("map", v, "{data:{scale:1b,dimension:\"minecraft:overworld\",banners:[{Pos:{X:1,Y:2,Z:3},Color:red,Name:'{\"text\":\"b\"}'},{Pos:{X:4,Y:2,Z:3},Color:blue}],"
            "frames:[{Pos:{X:5,Y:6,Z:7},Rotation:90,EntityId:12}]}}")
    else:
        out("map", v, '{data:{scale:1b,banners:[{pos:[I;1,2,3],color:red,name:%s}],frames:[{pos:[I;1,2,3],rotation:90,entity_id:12}]}}' % text)
    if v < 4309:
        out("raids", v, "{data:{Tick:55,NextAvailableID:3,Raids:[{Id:1,Started:1b,Active:1b,TicksActive:7L,BadOmenLevel:2,GroupsSpawned:1,PreRaidTicks:3,PostRaidTicks:4,"
            "TotalHealth:80.0f,NumGroups:5,Status:ongoing,CX:1,CY:2,CZ:3,HeroesOfTheVillage:[[I;1,2,3,4]]}]}}")
        out("raids", v, "{data:{Raids:[],Tick:5}}")
    if v < 3565:
        out("random_sequences", v, '{data:{"minecraft:entities/cow":{source:[L;1,2]}}}')
    if v < 4297:
        out("chunks", v, "{data:{Forced:[L;4294967298,-1,5]}}")
        out("chunks", v, "{data:{Forced:[L;]}}")
    elif v < 4309:
        out("chunks", v, '{data:{tickets:[{type:"minecraft:forced",level:31,ticks_left:0L,chunk_pos:-4294967290L}]}}')
    out("last_id", v, "{data:{map:7}}")
    out("custom_boss_events", v, '{data:{"a:b":{Name:%s}}}' % text)
    if v >= 4544:
        out("world_border", v, "{data:{center_x:1.0d,size:5.0d,warning_time:15,warning_blocks:5}}")

# ---- chunks
BIOMES = ["plains", "desert", "savanna", "snowy_plains", "taiga", "badlands", "beach", "warm_ocean", "ocean", "jungle", "windswept_hills", "eroded_badlands"]
STARTS = ["mineshaft", "Mineshaft", "shipwreck", "ocean_ruin", "village", "ruined_portal", "pillager_outpost", "mansion", "jungle_pyramid", "desert_pyramid", "igloo",
          "swamp_hut", "stronghold", "monument", "fortress", "endcity", "buried_treasure", "nether_fossil", "bastion_remnant", "unheard_of"]
for v in (V118, V1182, V119):
    for b in range(len(BIOMES)):
        palette = ",".join('"minecraft:%s"' % BIOMES[i % len(BIOMES)] for i in range(b, b + 1 + b % 4))
        for d in ("overworld", "the_nether"):
            ids = STARTS if v < 2970 else ["minecraft:village_plains"]
            out("chunk", v, '{Status:"full",__context:{dimension:"minecraft:%s"},isLightOn:%db,blending_data:{old_noise:1b},structures:{starts:{%s},References:{%s}},sections:'
                '[{Y:0b,biomes:{palette:[%s]},BlockLight:[B;1b],SkyLight:[B;1b],block_states:{palette:[{Name:"minecraft:grass"},{Name:"minecraft:grass_block",Properties:'
                '{snowy:"false"}},{Name:"minecraft:chain",Properties:{axis:"y"}}]}},{Y:1b,biomes:{palette:["minecraft:%s"]}}]}' % (
                    d, b % 2, ",".join('"%s":{id:"%s",Children:[]}' % (s, s if i % 5 else "INVALID") for i, s in enumerate(ids)),
                    ",".join('"%s":[L;%s]' % (s, "1,2" if i % 6 else "") for i, s in enumerate(ids)), palette, BIOMES[(b * 5) % len(BIOMES)]))
STATUSES = ["empty", "structure_starts", "structure_references", "biomes", "noise", "surface", "carvers", "liquid_carvers", "features", "light", "spawn", "heightmaps", "full",
            "initialize_light", "minecraft:noise", "minecraft:full", "minecraft:features"]
for v in (V118, V119, V1194, V1204, V121, V1215, V12111, 4790, 5010):
    for s in STATUSES:
        for retro in ("", ',below_zero_retrogen:{target_status:"%s",missing_bedrock:[L;1]}'):
            for t in (["full", "minecraft:noise", "minecraft:features", "carvers", "heightmaps", "spawn"] if retro else [""]):
                for d in (["overworld"] if retro or v != V1204 else ["overworld", "the_end"]):
                    r = retro % t if retro else ""
                    out("chunk", v, '{Status:"%s"%s,__context:{dimension:"minecraft:%s"},isLightOn:1b,Heightmaps:{WORLD_SURFACE:[L;1],WORLD_SURFACE_WG:[L;2],OCEAN_FLOOR:[L;3],'
                        'MOTION_BLOCKING:[L;4],OCEAN_FLOOR_WG:[L;5]},blending_data:{min_section:-4,max_section:20,heights:[1.5d,1.7976931348623157E308d]},sections:[{Y:-1b,biomes:'
                        '{palette:["minecraft:plains"]},block_states:{palette:[{%s:"minecraft:stone"}]}},{Y:2b,BlockLight:[B;1b],biomes:{palette:["minecraft:plains"]},block_states:'
                        '{palette:[{%s:"minecraft:stone"}]}}]}' % (s, r, d, *(["id" if v > 5006 else "Name"] * 2)))
for v in (5118, 5120):
    for s in ("noise_biomes", "terrain", "full", "structure_starts"):
        for r in ("", ',retrogen:{target_status:"minecraft:full",statuses_to_rerun:["minecraft:biomes"]}', ',retrogen:{target_status:"full",has_below_zero_retrogen:1b}'):
            out("chunk", v, '{status:"minecraft:%s"%s,__context:{dimension:"minecraft:overworld"},blending_data:{min_section:0},sections:[]}' % (s, r))
for v in (V118, V1204, V1215, V12111, 5110):
    out("chunk", v, '{%s:"minecraft:full",sections:[],block_ticks:[{i:"minecraft:grass",x:1,y:2,z:3,t:4,p:0},{i:"minecraft:chain",x:1}],fluid_ticks:[{i:"minecraft:flowing_water",'
        't:1},{i:"minecraft:flowing_lava"},{i:"minecraft:water"}],UpgradeData:{neighbor_block_ticks:[[{i:"minecraft:grass"}],[]],neighbor_fluid_ticks:[[{i:"minecraft:flowing_water"}]]}}'
        % ("Status" if v < 5116 else "status"))
block = {"creaking_heart": ["active:'true'", "active:'false'", "axis:'y'"], "test_block": ["test_block_mode:'start'", "test_block_mode:'log'"], "grass": [""], "chain": ["axis:'x'"]}
for v in (V1213, V1214, V1215, V1204):
    for b, props in block.items():
        for p in props:
            state = '{Name:"minecraft:%s"%s}' % (b, ",Properties:{%s}" % p if p else "")
            out("structure", v, "{palette:[%s],palettes:[[%s]],blocks:[],entities:[],size:[1,1,1]}" % (state, state))
            entity(v, '{id:"minecraft:falling_block",BlockState:%s}' % state, '{id:"minecraft:enderman",carriedBlockState:%s}' % state,
                   '{id:"minecraft:minecart",DisplayState:%s}' % state, '{id:"minecraft:block_display",block_state:%s}' % state)
            block_entity(v, '{id:"minecraft:piston",blockState:%s}' % state)
for v in (V118, V1204, V12111, 4800, 4890):
    out("structure", v, '{blocks:[{pos:[0,0,0],state:0,nbt:{id:"minecraft:bed"}},{pos:[1,0,0],state:0,nbt:{id:"minecraft:chest",Items:[]}}],palette:[],entities:[]}')
    block_entity(v, '{id:"minecraft:bed",x:1}', '{id:"minecraft:chest",x:2}', '{id:"minecraft:bed",x:3}')
    entity(v, '{id:"minecraft:falling_block",TileEntityData:{id:"minecraft:bed"}}', '{id:"minecraft:falling_block",TileEntityData:{id:"minecraft:chest"}}')
    for s in ("minecraft:grass[a=b]", "minecraft:chain[axis=y]{x:1}", "minecraft:chain", "stone", "grass"):
        block_entity(v, '{id:"minecraft:jigsaw",final_state:"%s"}' % s)
for v in (V118, V1182, V119):
    out("poi", v, '{Sections:{"4":{Valid:1b,Records:[{pos:[I;1,2,3],type:"minecraft:unemployed",free_tickets:1},{type:"minecraft:nitwit"},{type:"minecraft:home"},{pos:[I;1,2,3]}]}}}')

# ---- entities
for v in VERSIONS:
    e = lambda id, more="": '{id:"minecraft:%s"%s}' % (id, "," + more if more else "")
    if v < 3087:
        entity(v, *[e("cat", "CatType:%d" % i) for i in range(-1, 13)], e("cat"), *[e("frog", "Variant:%d" % i) for i in range(5)], e("goat"), e("goat", "IsScreamingGoat:1b"))
    if v < 3097:
        entity(v, *[e("cat", 'variant:"minecraft:%s"' % c) for c in ("british", "tabby")])
    entity(v, e("painting", 'Motive:"minecraft:kebab",Facing:2b,TileX:1,TileY:2,TileZ:3'), e("painting", 'variant:"minecraft:kebab",facing:2b'))
    entity(v, e("tnt", "Fuse:20s"), e("tnt"), e("tnt", "fuse:20s"), e("tnt_minecart", "TNTFuse:5"))
    entity(v, e("arrow", 'Potion:"minecraft:poison",Color:255,CustomPotionEffects:[{Id:1,Duration:20}]'), e("arrow", 'Potion:"minecraft:empty"'), e("arrow"),
           e("arrow", "Color:5"), e("spectral_arrow", "Duration:20"), e("trident", '%s:{id:"minecraft:trident",Count:1b,tag:{Damage:5}}' % ("Trident" if v < 3685 else "item")),
           e("arrow", 'custom_potion_effects:[{id:"minecraft:speed"}],inBlockState:{Name:"minecraft:grass"}'))
    armor = '{id:"minecraft:iron_horse_armor",Count:1b}'
    entity(v, e("horse", "ArmorItem:%s,ArmorItems:[{},{},%s,{}],ArmorDropChances:[0.085f,0.085f,0.0f,0.085f],SaddleItem:{id:\"minecraft:saddle\",Count:1b}" % (armor, armor)),
           e("horse", "Attributes:[{Name:\"minecraft:horse.jump_strength\",Base:0.7d}]"), e("horse"),
           *[e(m, "DecorItem:{id:\"minecraft:red_carpet\",Count:1b},Items:[{Slot:2b,id:\"minecraft:stone\",Count:1b},{Slot:16b,id:\"minecraft:grass\",Count:1b},{id:\"minecraft:dirt\"}],"
               "SaddleItem:{id:\"minecraft:saddle\",Count:1b}") for m in ("llama", "trader_llama", "mule", "donkey", "camel", "skeleton_horse", "zombie_horse")])
    entity(v, *[e("wolf", 'Health:%sf,Attributes:[{Name:"%s",Base:%sd},{Name:"minecraft:generic.armor",Base:20.0d}]' % (h, n, b))
                for h, n, b in ((20, "minecraft:generic.max_health", 20.0), (8, "generic.max_health", 8.0), (15, "generic.max_health", 20.0), (15, "minecraft:generic.max_health", 40.0))])
    pos = "{X:1,Y:2,Z:3}"
    entity(v, e("bee", "HivePos:%s,FlowerPos:%s" % (pos, pos)), e("end_crystal", "BeamTarget:%s" % pos), e("wandering_trader", "WanderTarget:%s" % pos),
           *[e(m, "PatrolTarget:%s" % pos) for m in ("witch", "ravager", "pillager", "illusioner", "evoker", "vindicator", "zombie")],
           e("cow", "Leash:%s" % pos), e("cow", "Leash:{UUID:[I;1,2,3,4]}"))
    entity(v, *[e("boat", 'Type:"%s"' % w) for w in ("oak", "spruce", "birch", "jungle", "acacia", "cherry", "dark_oak", "mangrove", "bamboo", "what")], e("boat"),
           *[e("chest_boat", 'Type:"%s",Items:[{Slot:0b,id:"minecraft:grass",Count:1b}]' % w) for w in ("oak", "bamboo", "cherry")])
    entity(v, *[e("salmon", 'type:"%s"' % t) for t in ("small", "medium", "large")], e("salmon"))
    stand = "ArmorItems:[%s],HandItems:[%s]"
    old = lambda i: '{id:"minecraft:%s",Count:1b,count:1}' % i
    chances = ["ArmorDropChances:[0.085f,0.085f,0.085f,0.085f],HandDropChances:[0.085f,0.085f]", "ArmorDropChances:[1.0f,0.5f,0.085f,2.0f],HandDropChances:[2.0f,0.0f],"
               "body_armor_drop_chance:2.0f", "HandDropChances:[2.0f]", ""]
    entity(v, *[e("zombie", (stand % (",".join([old("iron_boots"), "{}", old("iron_chestplate"), old("grass")]), ",".join([old("iron_sword"), "{}"]))) + ("," + c if c else "")) for c in chances],
           e("zombie", stand % ("{},{},{},{}", "{},{}")), e("wolf", 'body_armor_item:%s,body_armor_drop_chance:1.0f' % old("wolf_armor")))
    entity(v, e("pig", "Saddle:1b"), e("pig", "Saddle:0b"), e("strider", "Saddle:1b"), e("pig"), e("pig", "Saddle:1b,drop_chances:{head:1.0f}"))
    entity(v, e("cow", "FallDistance:1.7f"), e("vex", "LifeTicks:5,BoundX:1,BoundY:2,BoundZ:3"), e("phantom", "Size:3,AX:1,AY:2,AZ:3"),
           e("turtle", "HomePosX:1,HomePosY:2,HomePosZ:3,TravelPosX:4,TravelPosY:5,TravelPosZ:6,HasEgg:1b"), e("item_frame", "TileX:1,TileY:2,TileZ:3,Facing:1b"),
           e("glow_item_frame", 'TileX:1,TileY:2,TileZ:3,Item:{id:"minecraft:grass",Count:1b}'), e("leash_knot", "TileX:1,TileY:2,TileZ:3"),
           e("villager", "SleepingX:1,SleepingY:2,SleepingZ:3"), e("cow", "TileX:1,TileY:2,TileZ:3,SleepingX:1"))
    p = lambda i: 'Item:{id:"minecraft:%s",Count:1b,count:1}' % i
    if v < 4306:
        entity(v, e("potion", p("splash_potion")), e("potion", p("lingering_potion")), e("potion"), e("potion", p("potion")))
    entity(v, *[e("copper_golem", "weather_state:%d" % i) for i in range(-1, 6)], e("villager"), e("zombie_villager"), e("zombie_villager", 'Offers:{Recipes:[]}'))
    entity(v, e("cow", 'locator_bar_icon:{color:5}'), e("cow", "locator_bar_icon:{}"))
    for m in ("villager", "bee", "allay", "llama", "piglin_brute", "warden", "zombie"):
        name = "minecraft:generic.follow_range" if v < 4055 else "minecraft:follow_range"
        key, base = ("Name", "Base") if v < 3945 else ("id", "base")
        entity(v, *[e(m, '%s:[{%s:"%s",%s:%sd}]' % ("Attributes" if v < 3945 else "attributes", key, name, base, b)) for b in (48.0, 40.0, 16.0, 12.0, 24.0)])
    trade = '{buy:{id:"minecraft:emerald",Count:1b,count:1},buyB:%s,sell:{id:"minecraft:grass",Count:1b,count:1},uses:0}'
    entity(v, *[e(m, "Offers:{Recipes:[%s]}" % ",".join(trade % b for b in (
        '{id:"minecraft:air",Count:0b}', '{id:"minecraft:book",Count:1b,count:1}', '{id:"minecraft:book",Count:0b,count:0}', "{}"))) for m in ("villager", "wandering_trader")])
    entity(v, '{id:"minecraft:zombie",Passengers:[{id:"minecraft:arrow",Potion:"minecraft:poison",Passengers:[{id:"minecraft:boat",Type:"birch"}]}]}')
    entity(v, e("spawner_minecart", 'SpawnData:{entity:{id:"minecraft:boat",Type:"birch"}},SpawnPotentials:[{weight:1,data:{entity:{id:"minecraft:pig",Saddle:1b}}}]'))
    names = ("minecraft:grass", "minecraft:nameplate_distance", "nameplate_distance", "minecraft:generic.nameplate_distance")
    if v > 3945:
        entity(v, e("cow", "attributes:[%s]" % ",".join('{id:"%s",base:1.0d}' % n for n in names)))
        out("player", v, "{attributes:[%s]}" % ",".join('{id:"%s",base:1.0d}' % n for n in names))
    entity(v, e("allay", 'listener:{event:{game_event:"minecraft:entity_dying"}}'), e("warden", 'listener:{event:{game_event:"minecraft:shulker_open"}}'))
    out("player", v, '{Inventory:[%s],FallDistance:2.25f,SpawnX:1,SpawnY:2,SpawnZ:3,SpawnAngle:45.0f,SpawnDimension:"minecraft:the_nether",SpawnForced:1b,enteredNetherPosition:{x:1.5d,y:2.0d,z:3.0d},'
        'SleepingX:4,SleepingY:5,SleepingZ:6,ShoulderEntityLeft:{id:"minecraft:parrot"},RootVehicle:{Attach:[I;1,2,3,4],Entity:{id:"minecraft:boat",Type:"cherry"}},'
        'recipeBook:{recipes:["minecraft:quartz_slab_from_stonecutting","minecraft:stick"],toBeDisplayed:["minecraft:stone_brick_walls_from_stone_stonecutting"]},'
        'locator_bar_icon:{color:3}}' % ",".join('{Slot:%db,id:"minecraft:%s",Count:1b,count:1}' % s for s in (
            (0, "grass"), (100, "iron_boots"), (101, "iron_leggings"), (102, "elytra"), (103, "iron_helmet"), (-106, "shield"), (35, "chain"))))
    out("player", v, "{SpawnX:1,SpawnY:2,SpawnZ:3,Inventory:[]}")
    out("player", v, "{SpawnX:1,SpawnY:2,ender_pearls:[{id:\"minecraft:ender_pearl\",Item:{id:\"minecraft:ender_pearl\",Count:1b},ender_pearl_dimension:\"minecraft:overworld\"}]}")
    out("player", v, "{respawn:{pos:[I;1,2,3],angle:30.0f},Inventory:[]}")

# ---- effects
for v in (V118, V1194, V1201):
    effects = ",".join("{Id:%d%s,Amplifier:%db,Duration:%d,Ambient:0b,ShowParticles:1b,ShowIcon:1b,FactorCalculationData:{effect_changed_timestamp:%d,padding_duration:22},HiddenEffect:{Id:3%s,Duration:9,"
                       "HiddenEffect:{Id:4,Duration:3}}}" % (i, "b" if i % 2 else "", i % 5, i * 20, i * 7, "b" if i % 2 else "") for i in range(0, 36))
    entity(v, "{id:\"minecraft:cow\",ActiveEffects:[%s]}" % effects, "{id:\"minecraft:area_effect_cloud\",Effects:[%s],Potion:\"minecraft:luck\",Color:5}" % effects,
           "{id:\"minecraft:arrow\",CustomPotionEffects:[%s]}" % effects, '{id:"minecraft:mooshroom",EffectId:19b,EffectDuration:60}', '{id:"minecraft:mooshroom",EffectDuration:60}',
           '{id:"minecraft:mooshroom",EffectId:0b}', '{id:"minecraft:mooshroom"}')
    out("player", v, "{ActiveEffects:[%s]}" % effects)
    tagged(v, "potion", "CustomPotionEffects:[%s]" % effects)
    tagged(v, "suspicious_stew", "Effects:[{EffectId:5b,EffectDuration:7},{EffectId:9b},{EffectDuration:3}]")
    block_entity(v, *['{id:"minecraft:beacon",Primary:%d,Secondary:%d,Levels:3}' % (i, i + 1) for i in (-1, 0, 1, 5, 33, 40)])

# ---- particles of clouds
for v in (V118, V1201, V1204, V1206, V1215):
    kinds = ["minecraft:entity_effect", "flame", "minecraft:item minecraft:grass", 'item minecraft:diamond_sword{Damage:3}', "minecraft:block minecraft:chain[axis=x]", "block stone",
             "minecraft:falling_dust minecraft:sand", "block_marker minecraft:barrier", "minecraft:dust 1.0 0.5 0.25 2.0", "dust_color_transition 1 0 0 1.5 0 1 0",
             "minecraft:sculk_charge 0.5", "minecraft:vibration 1.5 2.5 -3.5 20", "minecraft:shriek 5"]
    if v < 3818:
        entity(v, *['{id:"minecraft:area_effect_cloud",Particle:"%s"}' % k.replace('"', '\\"') for k in kinds])
    entity(v, '{id:"minecraft:area_effect_cloud"}', '{id:"minecraft:area_effect_cloud",Potion:"minecraft:poison",Color:123,effects:[{id:"minecraft:speed"}]}',
           '{id:"minecraft:area_effect_cloud",Color:0}')
    if v >= 3818:
        entity(v, '{id:"minecraft:area_effect_cloud",Particle:{type:"minecraft:block",block_state:{Name:"minecraft:chain"}}}', '{id:"minecraft:area_effect_cloud",Particle:{type:"item",item:{id:"minecraft:chain",count:1}}}')

# ---- block entities
T = "'{\"text\":\"%s\"}'"
TEXTS = [T % "a", "'\"plain\"'", "'[\"a\",{\"text\":\"b\",\"bold\":true,\"italic\":\"false\"}]'", "'{\"translate\":\"x.y\",\"with\":[\"a\",{\"text\":\"c\"}],\"extra\":[{\"score\":{\"name\":\"a\",\"objective\":\"b\"}}]}'",
         "'{\"text\":\"\"}'", "'not json'", "''", "'null'", "'5'", "'true'",
         "'{\"text\":\"h\",\"hoverEvent\":{\"action\":\"show_text\",\"contents\":\"tip\"}}'", "'{\"text\":\"h\",\"hoverEvent\":{\"action\":\"show_text\",\"value\":{\"text\":\"tip\",\"underlined\":\"true\"}}}'",
         "'{\"text\":\"h\",\"hoverEvent\":{\"action\":\"show_item\",\"contents\":\"minecraft:grass\"}}'",
         "'{\"text\":\"h\",\"hoverEvent\":{\"action\":\"show_item\",\"contents\":{\"id\":\"minecraft:chain\",\"count\":2}}}'",
         "'{\"text\":\"h\",\"hoverEvent\":{\"action\":\"show_item\",\"value\":\"{id:\\\\\"minecraft:stone\\\\\",Count:1b,count:3}\"}}'",
         "'{\"text\":\"h\",\"hoverEvent\":{\"action\":\"show_entity\",\"contents\":{\"type\":\"minecraft:pig\",\"id\":\"00000000-0000-0001-0000-000000000002\",\"name\":\"Pig\"}}}'",
         "'{\"text\":\"h\",\"hoverEvent\":{\"action\":\"show_entity\",\"value\":\"{type:\\\\\"minecraft:pig\\\\\",id:\\\\\"00000000-0000-0001-0000-000000000002\\\\\",name:\\'\\\\\"P\\\\\"\\'}\"}}'",
         "'{\"text\":\"c\",\"clickEvent\":{\"action\":\"open_url\",\"value\":\"https://example.com\"}}'", "'{\"text\":\"c\",\"clickEvent\":{\"action\":\"open_url\",\"value\":\"no url\"}}'",
         "'{\"text\":\"c\",\"clickEvent\":{\"action\":\"run_command\",\"value\":\"/say hi\"}}'", "'{\"text\":\"c\",\"clickEvent\":{\"action\":\"suggest_command\",\"value\":\"/x\"}}'",
         "'{\"text\":\"c\",\"clickEvent\":{\"action\":\"change_page\",\"value\":\"3\"}}'", "'{\"text\":\"c\",\"clickEvent\":{\"action\":\"change_page\",\"value\":\"x\"}}'",
         "'{\"text\":\"c\",\"clickEvent\":{\"action\":\"copy_to_clipboard\",\"value\":\"x\"}}'", "'{\"text\":\"c\",\"clickEvent\":{\"action\":\"open_file\",\"value\":\"/etc\"}}'",
         "'{\"selector\":\"@a\",\"separator\":{\"text\":\", \",\"strikethrough\":\"1\"}}'", "'{\"nbt\":\"a\",\"block\":\"~ ~ ~\",\"interpret\":\"true\"}'",
         "'{\"keybind\":\"key.jump\",\"obfuscated\":0,\"color\":\"#ff0000\",\"insertion\":\"i\",\"font\":\"minecraft:alt\"}'", "'[]'", "'{}'", "'[[\"a\"],\"b\"]'", "'{\"text\":1.5}'",
         "'{\"extra\":[\"a\",\"b\"],\"text\":\"\"}'", "'{\"extra\":[\"a\",{\"text\":\"b\"},[\"c\"]],\"text\":\"\"}'"]
for v in (V118, V1182, V1194, V1201, V1204, V1206, V121, V1214):
    for t in TEXTS:
        entity(v, "{id:\"minecraft:cow\",CustomName:%s}" % t, "{id:\"minecraft:text_display\",text:%s}" % t, "{id:\"minecraft:command_block_minecart\",LastOutput:%s}" % t)
        block_entity(v, *["{id:\"minecraft:%s\",CustomName:%s}" % (b, t) for b in ("chest", "banner", "beacon", "furnace", "enchanting_table", "crafter")],
                     "{id:\"minecraft:command_block\",LastOutput:%s,CustomName:%s}" % (t, t))
        if v < 3439:
            block_entity(v, *["{id:\"minecraft:%s\",Text1:%s,Text2:%s,Text3:%s,Text4:%s,Color:red,GlowingText:1b%s}" % (s, t, T % "b", t, T % "d", f)
                              for s in ("sign", "hanging_sign") for f in ("", ",FilteredText1:%s,FilteredText3:%s" % (T % "f", t))])
        else:
            block_entity(v, *["{id:\"minecraft:%s\",front_text:{messages:[%s],color:red,has_glowing_text:1b%s},back_text:{messages:[%s]},is_waxed:1b%s}" % (
                s, ",".join([t] * 4), f, ",".join([T % ""] * 4), g) for s in ("sign", "hanging_sign") for g in ("", ",_filtered_correct:1b", ",Text1:'a',Color:blue")
                for f in ("", ",filtered_messages:[%s]" % ",".join([T % ""] * 4), ",filtered_messages:[%s]" % ",".join([T % "z", T % "", t, t]))])
        if v < 3818:
            tagged(v, "stick", "display:{Name:%s,Lore:[%s,%s]}" % (t, t, T % "l"))
            tagged(v, "written_book", "title:\"t\",author:\"a\",generation:1,resolved:1b,pages:[%s,%s],filtered_pages:{\"1\":%s},filtered_title:\"f\"" % (t, T % "p", t))
        else:
            made(v, "stick", "\"minecraft:custom_name\":%s,\"minecraft:lore\":[%s,%s],\"minecraft:item_name\":%s" % (t, t, T % "l", t))
            made(v, "written_book", "\"minecraft:written_book_content\":{title:{raw:\"t\"},author:\"a\",pages:[{raw:%s},{raw:%s,filtered:%s}]}" % (t, T % "p", t))
    block_entity(v, '{id:"minecraft:sign"}', '{id:"minecraft:hanging_sign"}')
PATTERNS = ("b bl br tl tr bs ts ls rs cs ms drs dls ss cr sc bt tt bts tts ld rd lud rud mc mr vh hh vhr hhb bo cbo gra gru bri glb cre sku flo moj pig zz").split()
for v in (V118, V1194, V1204):
    patterns = ",".join('{Pattern:"%s",Color:%d}' % (p, i % 17) for i, p in enumerate(PATTERNS)) + ',{Pattern:"b"}'
    block_entity(v, '{id:"minecraft:banner",Patterns:[%s]}' % patterns, '{id:"minecraft:banner",CustomName:\'{"color":"gold","translate":"block.minecraft.ominous_banner"}\',Patterns:[]}')
    tagged(v, "white_banner", "BlockEntityTag:{Patterns:[%s]}" % patterns, 'BlockEntityTag:{Patterns:[],id:"minecraft:banner"},display:{Name:\'{"color":"gold","translate":"block.minecraft.ominous_banner"}\'},HideFlags:32')
    tagged(v, "shield", "BlockEntityTag:{Patterns:[%s],Base:3}" % patterns, "BlockEntityTag:{Base:14}", "BlockEntityTag:{Patterns:[]}", "Damage:3")
    bees = '[{EntityData:{id:"minecraft:bee",HivePos:{X:1,Y:2,Z:3}},TicksInHive:5,MinOccupationTicks:600}]'
    block_entity(v, '{id:"minecraft:beehive",Bees:%s,FlowerPos:{X:1,Y:2,Z:3}}' % bees, '{id:"minecraft:end_gateway",ExitPortal:{X:1,Y:2,Z:3},Age:5L}')
    tagged(v, "beehive", "BlockEntityTag:{Bees:%s},BlockStateTag:{honey_level:\"5\"}" % bees, "BlockEntityTag:{Bees:[]}")
    prop = 'Properties:{textures:[{Value:"abc",Signature:"def"},{Value:"g"}]}'
    owners = ['"Bob"', '""', '"not a player name"', '{Name:"Bob"}', '{Name:"Bob",Id:[I;1,2,3,4],%s}' % prop, "{Id:[I;1,2,3,4]}", "{}", "{Name:\"\",Properties:{}}"]
    block_entity(v, *['{id:"minecraft:skull",SkullOwner:%s}' % o for o in owners], '{id:"minecraft:skull",ExtraType:"Bob"}', '{id:"minecraft:skull",ExtraType:"Bob",SkullOwner:{Name:"Al"},note_block_sound:"a:b"}')
    tagged(v, "player_head", *["SkullOwner:%s" % o for o in owners], 'BlockEntityTag:{note_block_sound:"a:b"}')
for v in VERSIONS:
    block_entity(v, *['{id:"minecraft:%s",Lock:%s}' % (b, l) for b in ("chest", "beacon", "shulker_box") for l in ('""', '"key"', '"a \\"b\\" \\\\"', "5")],
                 *['{id:"minecraft:%s",CookTime:5s,CookTimeTotal:200s,BurnTime:60s,RecipesUsed:{"minecraft:quartz_slab_from_stonecutting":3,"minecraft:x":1}}' % f for f in ("furnace", "smoker", "blast_furnace")],
                 '{id:"minecraft:furnace"}', '{id:"minecraft:jukebox",IsPlaying:1b,RecordStartTick:10L,TickCount:50L,RecordItem:{id:"minecraft:music_disc_13",Count:1b,count:1}}',
                 '{id:"minecraft:jukebox",RecordStartTick:10L,TickCount:10L}', '{id:"minecraft:jukebox"}')
    if v >= 4068:
        block_entity(v, *['{id:"minecraft:chest",lock:%s}' % l for l in ("{}", "{components:{\"minecraft:custom_name\":'\"\"'}}", "{components:{\"minecraft:custom_name\":'\"k\"'}}",
                                                                          "{items:\"minecraft:stick\"}", "{components:{\"minecraft:custom_name\":'\"\"',\"minecraft:damage\":1}}")])
    if v < 3438:
        block_entity(v, '{id:"minecraft:suspicious_sand",loot_table:"a:b",loot_table_seed:5L,item:{id:"minecraft:pottery_shard_archer",Count:1b}}')
    block_entity(v, '{id:"minecraft:brushable_block",LootTable:"a:b",item:{id:"minecraft:air",Count:0b,count:0}}', '{id:"minecraft:brushable_block",item:{id:"minecraft:stick",Count:1b,count:1}}')
    sherds = ",".join('"minecraft:%s"' % s for s in ("brick", "angler_pottery_sherd", "archer_pottery_shard", "snort_pottery_shard"))
    block_entity(v, '{id:"minecraft:decorated_pot",%s:[%s]}' % ("shards" if v < 3448 else "sherds", sherds), '{id:"minecraft:decorated_pot"}', '{id:"minecraft:decorated_pot",sherds:["minecraft:brick"]}',
                 '{id:"minecraft:decorated_pot",item:{id:"minecraft:grass",Count:1b,count:1}}')
    block_entity(v, '{id:"minecraft:sculk_sensor",listener:{event:{game_event:"minecraft:block_press"}}}', '{id:"minecraft:sculk_shrieker",listener:{event:{game_event:"minecraft:wolf_shaking"}}}')
    block_entity(v, '{id:"minecraft:mob_spawner",SpawnData:{entity:{id:"minecraft:boat",Type:"birch"}},SpawnPotentials:[{weight:1,data:{entity:{id:"minecraft:pig",Saddle:1b}}}]}')
    for b, items in (("campfire", "Items:[%s]"), ("chiseled_bookshelf", "Items:[%s]"), ("barrel", "Items:[%s]"), ("lectern", "Book:%s"), ("jukebox", "RecordItem:%s")):
        block_entity(v, '{id:"minecraft:%s",%s}' % (b, items % '{Slot:0b,id:"minecraft:grass",Count:1b,count:1}'))
    block_entity(v, '{id:"minecraft:vault",config:{key_item:{id:"minecraft:chain",count:1}},server_data:{items_to_eject:[{id:"minecraft:chain",count:1}]},shared_data:{display_item:{id:"minecraft:chain",count:1}}}')

# ---- trial spawners, as the game's own chambers wrote them
def mobs(name, extra="", gear=""):
    e = ',equipment:{loot_table:"minecraft:equipment/trial_chamber_%s",slot_drop_chances:0.0f}' % gear if gear else ""
    return "[{weight:1,data:{entity:{id:\"minecraft:%s\"%s}%s}}]" % (name, extra, e)
EJECT = 'loot_tables_to_eject:[{weight:3,data:"minecraft:spawners/ominous/trial_chamber/key"},{weight:7,data:"minecraft:spawners/ominous/trial_chamber/consumables"}]'
SLIME = "[{weight:3,data:{entity:{id:\"minecraft:slime\",Size:1}}},{weight:1,data:{entity:{id:\"minecraft:slime\",Size:2}}}]"
KINDS = [("breeze", 1.0, 0.5, 20, ""), ("husk", 3.0, 0.5, 20, "melee"), ("spider", 3.0, 0.5, 20, ""), ("zombie", 3.0, 0.5, 20, "melee"), ("bogged", 3.0, 0.5, 20, "ranged"),
         ("skeleton", 4.0, 2.0, 160, "ranged"), ("stray", 4.0, 2.0, 160, "ranged"), ("cave_spider", 3.0, 0.5, 20, ""), ("silverfish", 3.0, 0.5, 20, ""), ("slime", 3.0, 0.5, 20, ""),
         ("zombie", 2.0, 0.5, 20, "melee"), ("creeper", 3.0, 0.5, 20, "")]
for v in (V1206, V121, V1213):
    for name, at_once, more, ticks, gear in KINDS:
        baby = ",IsBaby:1b" if (name, at_once) == ("zombie", 2.0) else ""
        s = SLIME if name == "slime" else mobs(name, baby)
        normal = "simultaneous_mobs:%sf,simultaneous_mobs_added_per_player:%sf,ticks_between_spawn:%d,spawn_potentials:%s" % (at_once, more, ticks, s)
        if name == "breeze":
            normal += ",total_mobs:2.0f,total_mobs_added_per_player:1.0f"
            hard = "%s,simultaneous_mobs:2.0f,total_mobs:4.0f" % EJECT
        else:
            hard = EJECT + (",spawn_potentials:%s" % mobs(name, baby, gear) if gear else ",simultaneous_mobs:4.0f,total_mobs:12.0f")
        merged = "%s,spawn_potentials:%s,simultaneous_mobs:%sf,simultaneous_mobs_added_per_player:%sf,ticks_between_spawn:%d" % (
            EJECT, mobs(name, baby, gear) if gear else s, at_once if gear else 4.0, more, ticks) + ("" if gear else ",total_mobs:12.0f")
        for n, o in ((normal, hard), (normal, merged), (normal, "%s" % EJECT), (normal + ",x:1", hard)):
            block_entity(v, '{id:"minecraft:trial_spawner",normal_config:{%s},ominous_config:{%s},spawn_data:{entity:{id:"minecraft:pig",Saddle:1b}}}' % (n, o))
for v in (V1204, V1206, V1213):
    block_entity(v, '{id:"minecraft:trial_spawner",spawn_range:4,total_mobs:6.0f,simultaneous_mobs:2.0f,total_mobs_added_per_player:2.0f,simultaneous_mobs_added_per_player:1.0f,'
                 'ticks_between_spawn:40,spawn_potentials:[],loot_tables_to_eject:[],items_to_drop_when_ominous:"a:b",registered_players:[]}', '{id:"minecraft:trial_spawner"}')

# ---- items with tags
ENCHANTED = '%s:[{id:"minecraft:sweeping",lvl:3s},{id:"sharpness",lvl:5s},{id:"minecraft:mending",lvl:0s},{id:"minecraft:unbreaking",lvl:300s},{lvl:1s},{id:"minecraft:protection"}]'
UUIDS = ["CB3F55D3-645C-4F38-A497-9C13A33DB5CF", "FA233E1C-4180-4865-B01B-BCCE9785ACA3", "845DB27C-C624-495F-8C9F-6020A9A58B6B", "0-0-0-1-2", "91AEAA56-376B-4498-935B-2F7F68070635"]


def ints(u):
    n = 0
    for part, bits in zip(u.split("-"), (32, 16, 16, 16, 48)):
        n = n << bits | int(part, 16)
    w = [n >> s & 0xffffffff for s in (96, 64, 32, 0)]
    return "[I;%s]" % ",".join(str(x - (1 << 32) if x >> 31 else x) for x in w)


MODIFIERS = ",".join('{AttributeName:"%s",Name:"%s",Amount:%sd,Operation:%d,UUID:%s%s}' % (a, n, x, o, ints(u), s) for a, n, x, o, u, s in (
    ("generic.attack_damage", "Weapon modifier", 5.0, 0, UUIDS[0], ',Slot:"mainhand"'), ("minecraft:generic.attack_speed", "x", -2.5, 1, UUIDS[1], ""),
    ("minecraft:horse.jump_strength", "y", 0.1, 2, UUIDS[2], ',Slot:"feet"'), ("generic.max_health", "z", 4.0, 3, UUIDS[3], ',Slot:"head"'),
    ("generic.armor", "Random spawn bonus", 4.0, 0, "1-2-3-4-5", ""), ("generic.armor", "Random spawn bonus", 3.0, 0, "1-2-3-4-6", "")))
STAR = '{Type:%db,Colors:[I;1,2],FadeColors:[I;3],Trail:1b,Flicker:0b}'
TAGS = ['Damage:5', 'Unbreakable:1b', 'Unbreakable:1b,HideFlags:4', "HideFlags:255", "HideFlags:0", 'RepairCost:3', 'RepairCost:0', 'CustomModelData:7', ENCHANTED % "Enchantments",
        ENCHANTED % "Enchantments" + ",HideFlags:1", "Enchantments:[]", "Enchantments:[{}]", 'AttributeModifiers:[%s]' % MODIFIERS, 'AttributeModifiers:[%s],HideFlags:2' % MODIFIERS, "AttributeModifiers:[]",
        'CanDestroy:["minecraft:grass","#minecraft:logs","minecraft:chest[facing=north]{Lock:\\"a\\"}","chain"]', 'CanPlaceOn:["minecraft:grass"],HideFlags:16', 'CanDestroy:["stone"],HideFlags:8',
        'display:{color:255}', 'display:{color:255},HideFlags:64', 'display:{MapColor:1234}', 'custom:{a:1b},other:[I;1]', 'BlockStateTag:{facing:"north",lit:"true"}',
        'BlockEntityTag:{Items:[{Slot:0b,id:"minecraft:grass",Count:3b}],Lock:"k"}', 'BlockEntityTag:{LootTable:"a:b",LootTableSeed:5L}', 'BlockEntityTag:{LootTable:"a:b"}', 'BlockEntityTag:{x:1}',
        'EntityTag:{NoGravity:1b,Pos:[1.0d,2.0d,3.0d]}', 'EntityTag:{id:"minecraft:boat",Type:"birch"}', 'Trim:{material:"minecraft:iron",pattern:"minecraft:coast"}',
        'Trim:{material:"minecraft:iron",pattern:"minecraft:coast"},HideFlags:128', "HideFlags:32", 'HideFlags:33,custom:1b', "Items:[]"]
KIND_TAGS = {
    "enchanted_book": [ENCHANTED % "StoredEnchantments", ENCHANTED % "StoredEnchantments" + ",HideFlags:32", ""],
    "crossbow": ['Charged:1b,ChargedProjectiles:[{id:"minecraft:arrow",Count:1b},{id:"minecraft:firework_rocket",Count:1b,tag:{Fireworks:{Flight:2b}}}]', "Charged:0b,ChargedProjectiles:[]", 'Charged:0b,ChargedProjectiles:[{id:"minecraft:arrow",Count:1b}]'],
    "bundle": ['Items:[{id:"minecraft:grass",Count:5b},{id:"minecraft:chain",Count:1b,tag:{Damage:3}}]', "Items:[]"],
    "filled_map": ['map:5', 'map:5,map_scale_direction:1', 'map:5,map_to_lock:1b', 'map:5,Decorations:[{id:"+",type:26b,x:1.0d,z:2.0d,rot:180.0d},{id:"a",type:8b,x:1.0d,z:2.0d,rot:0.0d}]',
                   'display:{MapColor:7},map:0', 'map:5,display:{Name:\'{"translate":"filled_map.monument"}\'}', 'map:1,display:{Name:\'{"translate":"filled_map.buried_treasure"}\'},Decorations:[{id:"+",type:26b,x:1.0d,z:2.0d,rot:180.0d}]',
                   'map:1,display:{Name:\'{"translate":"filled_map.mansion"}\'},Decorations:[{id:"+",type:8b,x:1.0d,z:2.0d,rot:180.0d}]'],
    "map": ['display:{Name:\'{"translate":"filled_map.buried_treasure"}\'}', ""],
    "potion": ['Potion:"minecraft:poison"', 'Potion:"minecraft:empty"', "CustomPotionColor:5", 'custom_potion_effects:[{id:"minecraft:speed",duration:5}]', ""],
    "tipped_arrow": ['Potion:"minecraft:poison",CustomPotionColor:6'], "splash_potion": ['Potion:"swiftness"'], "lingering_potion": ['Potion:"minecraft:swiftness",HideFlags:32'],
    "suspicious_stew": ['effects:[{id:"minecraft:speed",duration:5}]', "Effects:[]"], "writable_book": ['pages:["a","b"]', 'pages:["a"],filtered_pages:{"0":"z"}', "pages:[]"],
    "written_book": ['title:"t",author:"a",pages:[\'"x"\']', 'title:"t"', 'author:"a",generation:2,resolved:0b,filtered_title:"f",title:"t",pages:[]', 'title:"a title that is much longer than thirty-two characters",author:"b",pages:[]'],
    "firework_rocket": ["Fireworks:{Flight:3b,Explosions:[%s,%s]}" % (STAR % 1, STAR % 4), "Fireworks:{Explosions:[]}", "Fireworks:{Flight:1b}", ""],
    "firework_star": ["Explosion:%s" % (STAR % i) for i in range(6)] + ["Explosion:{}"],
    "compass": ['LodestonePos:{X:1,Y:2,Z:3},LodestoneDimension:"minecraft:overworld",LodestoneTracked:1b', "LodestoneTracked:0b", 'LodestoneTracked:1b,LodestoneDimension:"minecraft:overworld"', 'LodestonePos:{X:1,Y:2,Z:3}'],
    "goat_horn": ['instrument:"minecraft:sing_goat_horn"', "SoundVariant:3", "SoundVariant:12"], "knowledge_book": ['Recipes:["minecraft:stick","minecraft:quartz_slab_from_stonecutting"]'],
    "debug_stick": ['DebugProperty:{"minecraft:stone":"a"}'], "axolotl_bucket": ["Variant:%d,Age:5,NoAI:1b,Health:7.0f" % i for i in range(-1, 6)] + ["HuntingCooldown:5L,Silent:1b,Glowing:1b,Invulnerable:0b,NoGravity:1b"],
    "tropical_fish_bucket": ["BucketVariantTag:%d" % i for i in (0, 1, 65536, 117506305, 918529, 235340288, 185008129, 16777984, 50726144, 67764993, 257)] + ["", "x:1"],
    "salmon_bucket": ['type:"large"', "NoAI:1b"], "pufferfish_bucket": ["PuffState:1,x:5"], "tadpole_bucket": ["Age:5"], "cod_bucket": ["NoAI:1b"],
    "decorated_pot": ['BlockEntityTag:{sherds:["minecraft:brick","minecraft:angler_pottery_sherd"]}', 'BlockEntityTag:{sherds:["minecraft:brick","minecraft:brick","minecraft:brick","minecraft:angler_pottery_sherd"],id:"minecraft:decorated_pot"}'],
    "player_head": ["display:{Name:'\"x\"'}"], "chest": ['BlockEntityTag:{Items:[{Slot:3b,id:"minecraft:grass",Count:1b},{Slot:4b,id:"minecraft:air",Count:0b}],CustomName:\'"n"\'}', 'BlockEntityTag:{id:"minecraft:chest"}'],
    "red_bed": ["BlockEntityTag:{x:1}", "BlockEntityTag:{}", 'BlockEntityTag:{id:"minecraft:bed"}'], "spawner": ['BlockEntityTag:{SpawnData:{entity:{id:"minecraft:pig",Saddle:1b}}}'],
 "command_block": ['BlockEntityTag:{Command:"say hi"}'], "painting": ['EntityTag:{variant:"minecraft:kebab"}', 'EntityTag:{variant:"minecraft:kebab",x:1b}', 'EntityTag:{Motive:"minecraft:kebab",id:"minecraft:painting"}'],
    "pig_spawn_egg": ['EntityTag:{id:"minecraft:cow"}', 'EntityTag:{id:"minecraft:frog"}', "EntityTag:{}", 'EntityTag:{Saddle:1b}'],
    "item_frame": ["EntityTag:{Invisible:1b}"], "armor_stand": ["EntityTag:{Small:1b,ArmorItems:[{},{},{},{id:\"minecraft:grass\",Count:1b}]}"], "bow": ["Damage:0", "Damage:-3"], "elytra": ["Damage:431"],
    "white_shulker_box": ["BlockEntityTag:{Items:[]}"], "leather_boots": ["display:{color:0}"], "clock": [""], "bee_nest": ["BlockStateTag:{honey_level:\"3\"}"],
}
for v in (V118, V119, V1194, V1201, V1204):
    for t in TAGS:
        tagged(v, "diamond_sword", t)
    tagged(v, "grass", "Damage:1")
    for id, tags in KIND_TAGS.items():
        for t in tags:
            tagged(v, id, t)
    item(v, *["grass", "chain", "scute", "ocean_explorer_map", "pottery_shard_archer", "archer_pottery_shard", "stone"], '{id:"stone",Count:300}', '{id:"minecraft:air",Count:0b}', "{Count:1b}",
         '{id:"minecraft:stone",Count:1b,tag:{}}', '{id:"minecraft:stone",Count:-1b}', '{id:"minecraft:stone",Count:1b,other:5}')

# ---- items with components
NAMES = ("buried_treasure explorer_jungle explorer_swamp mansion monument trial_chambers village_desert village_plains village_savanna village_snowy village_taiga other").split()
COMPONENTS = ['"minecraft:damage":5', '"minecraft:unbreakable":{}', '"minecraft:unbreakable":{show_in_tooltip:0b}', '"minecraft:hide_tooltip":{}', '"minecraft:hide_additional_tooltip":{}',
              '"minecraft:hide_additional_tooltip":{},"minecraft:map_id":5,"minecraft:bundle_contents":[{id:"minecraft:chain",count:1}],"!minecraft:potion_contents":{}',
              '"minecraft:enchantments":{levels:{"minecraft:sharpness":3},show_in_tooltip:0b}', '"minecraft:enchantments":{levels:{"minecraft:sharpness":3}}', '"minecraft:enchantments":{"minecraft:sharpness":3}',
              '"minecraft:stored_enchantments":{levels:{"minecraft:mending":1},show_in_tooltip:0b}', '"minecraft:dyed_color":{rgb:255,show_in_tooltip:0b}', '"minecraft:dyed_color":{rgb:255}', '"minecraft:dyed_color":255',
              '"minecraft:trim":{material:"minecraft:iron",pattern:"minecraft:coast",show_in_tooltip:0b}', '"minecraft:jukebox_playable":{song:"minecraft:13",show_in_tooltip:0b}', '"minecraft:jukebox_playable":{song:"minecraft:13"}',
              '"minecraft:can_break":{predicates:[{blocks:"minecraft:grass"},{blocks:["minecraft:chain","stone"]}],show_in_tooltip:0b}', '"minecraft:can_place_on":{predicates:[{blocks:"minecraft:chain"}]}',
              '"minecraft:can_place_on":{blocks:"#minecraft:logs"}', '"minecraft:can_break":[{blocks:"minecraft:chain"}]', '"minecraft:custom_model_data":5', '"minecraft:custom_model_data":{floats:[1.0f]}', '"minecraft:fire_resistant":{}',
              '"minecraft:lock":""', '"minecraft:lock":"k"', '"minecraft:lock":{components:{"minecraft:custom_name":\'""\'}}', '"minecraft:lock":{items:"minecraft:stick"}',
              '"minecraft:food":{nutrition:4,saturation:2.5f,can_always_eat:1b,eat_seconds:0.8f,using_converts_to:{id:"minecraft:chain",count:1},effects:[{effect:{id:"minecraft:speed",duration:5},probability:0.5f},{effect:{id:"minecraft:luck"}}]}',
              '"minecraft:food":{nutrition:4,saturation:2.5f}', '"minecraft:equippable":{slot:"head",model:"a:b"}', '"minecraft:equippable":{slot:"head",asset_id:"a:b",equip_sound:"a:b"}', '"minecraft:equippable":{slot:"head",shearing_sound:"a:b"}',
              '"minecraft:consumable":{consume_seconds:1.0f,animation:"spear"}', '"minecraft:consumable":{animation:"drink",sound:"a:b"}', '"minecraft:swing_animation":{type:"stab",duration:5}', '"!minecraft:swing_animation":{}',
              '"minecraft:map_color":5', '"!minecraft:map_color":{}', '"minecraft:block_transformer":{a:1}', '"minecraft:tooltip_display":{hidden_components:["minecraft:map_color","minecraft:swing_animation","minecraft:damage"]}',
              '"minecraft:lodestone_target":{pos:[I;1,2,3],dimension:"minecraft:overworld",tracked:1b}', '"minecraft:lodestone_target":{tracked:0b}', '"minecraft:block_entity_data":{id:"minecraft:bed"}',
              '"minecraft:block_entity_data":{id:"minecraft:furnace",BurnTime:5s,CookTime:3s}', '"minecraft:entity_data":{id:"minecraft:pig",Saddle:1b}', '"minecraft:charged_projectiles":[{id:"minecraft:chain",count:1}]',
              '"minecraft:pot_decorations":["minecraft:brick","minecraft:angler_pottery_sherd"]', '"minecraft:pot_decorations":[]', '"minecraft:bees":[{entity_data:{id:"minecraft:bee",FallDistance:1.0f},ticks_in_hive:1}]',
              '"minecraft:use_remainder":{id:"minecraft:chain",count:1}', '"minecraft:rarity":"rare"', "\"minecraft:item_name\":'{\"translate\":\"block.minecraft.ominous_banner\",\"color\":\"gold\"}'",
              "\"minecraft:custom_name\":'{\"translate\":\"block.minecraft.ominous_banner\"}'"]
WITH_IDS = ",".join('{type:"%s",uuid:%s,name:"%s",amount:%sd,operation:"add_value",slot:"mainhand"}' % (t, ints(u), n, a) for t, u, n, a in (
    ("minecraft:generic.attack_damage", UUIDS[0], "a", 1.0), ("generic.attack_speed", UUIDS[1], "b", 2.0), ("minecraft:player.block_interaction_range", UUIDS[4], "c", 3.0), ("minecraft:luck", "7-7-7-7-7", "d", 4.0),
    ("minecraft:zombie.spawn_reinforcements", "8-7-7-7-7", "Random spawn bonus", 5.0), ("minecraft:generic.armor", "8-7-7-7-9", "Random spawn bonus", 6.0), ("minecraft:horse.jump_strength", "8-7-7-7-7", "Leader zombie bonus", 5.0)))
WITH_NAMES = ",".join('{type:"%s",id:"minecraft:%s",amount:1.0d,operation:"add_value",slot:"any"}' % t for t in (
    ("minecraft:generic.attack_damage", "a"), ("minecraft:nameplate_distance", "b"), ("minecraft:attack_speed", "c"), ("player.sneaking_speed", "d")))
for v in (V1206, V121, V1213, V1214, V1215, V1216, V12111, 4800, 5010, 5120):
    for c in COMPONENTS:
        # (Forms of another version than the item's.)
        if ("predicates" in c and v >= 4307) or ("can_break\":[" in c and v < 4307) or ("using_converts_to" in c and v >= 4059):
            continue
        made(v, "diamond_sword", c)
    m = WITH_IDS if v < 3945 else WITH_NAMES
    for extra in ("", ",show_in_tooltip:0b"):
        made(v, "stick", '"minecraft:attribute_modifiers":%s' % ("{modifiers:[%s]%s}" % (m, extra) if v < 4307 else "[%s]" % m))
    made(v, "white_banner", *[c for c in COMPONENTS if "ominous" in c])
    for n in NAMES:
        name = ("'{\"translate\":\"filled_map.%s\"}'" if v < 4290 else '{translate:"filled_map.%s"}') % n
        marks = {"explorer_jungle": "jungle_temple", "explorer_swamp": "swamp_hut", "buried_treasure": "red_x"}
        marked = '"minecraft:map_decorations":{"+":{type:"minecraft:%s",x:1.0d,z:2.0d,rotation:180.0f}},"minecraft:map_color":3' % marks.get(n, n)
        for key in ("custom_name", "item_name"):
            made(v, "filled_map", '"minecraft:%s":%s' % (key, name), '"minecraft:%s":%s,%s' % (key, name, marked))
            made(v, "map", '"minecraft:%s":%s' % (key, name))
    made(v, "salmon_bucket", '"minecraft:bucket_entity_data":{type:"small",Health:3.0f}', '"minecraft:bucket_entity_data":{Health:3.0f}', '"minecraft:damage":1')
    made(v, "axolotl_bucket", *['"minecraft:bucket_entity_data":{Variant:%d}' % i for i in range(-1, 7)], '"minecraft:bucket_entity_data":{}')
    made(v, "tropical_fish_bucket", *['"minecraft:bucket_entity_data":{BucketVariantTag:%d,Age:1}' % i for i in (0, 1, 65536, 117506305, 918529, 235340288, 185008129, 16777984, 257, 1281, -1)])
    made(v, "painting", '"minecraft:entity_data":{id:"minecraft:painting",variant:"minecraft:kebab"}', '"minecraft:entity_data":{id:"minecraft:painting",variant:"minecraft:kebab",a:1}',
         '"minecraft:entity_data":{id:"minecraft:painting"}', '"minecraft:entity_data":{id:"minecraft:pig",variant:"a"}')
    item(v, "chain", "ocean_explorer_map", "swamp_explorer_map", "trial_explorer_map", "woodland_explorer_map", "jungle_explorer_map", "scute", "stone")

# ---- attributes of entities
for v in (V118, V1204, V1206, V1213):
    named = v >= 3818 and "Attributes" or "Attributes"
    if v < 3945:
        both = [("generic.max_health", '[%s]' % ",".join('{Name:"%s",Amount:%sd,Operation:%d,UUID:%s}' % (n, a, o, ints(u)) for n, a, o, u in (
            ("effect.minecraft.speed", 1.0, 0, UUIDS[4]), ("Random spawn bonus", 0.5, 1, "9-9-9-9-9"), ("Random spawn bonus", 0.25, 1, "9-9-9-9-8"), ("Leader zombie bonus", 2.0, 2, "9-9-9-9-7"), ("else", 2.0, 3, "9-9-9-9-6"),
            ("twice", 1.0, 0, UUIDS[4])))), ("minecraft:zombie.spawn_reinforcements", "[]")]
        a = "Attributes:[%s,{Name:\"minecraft:generic.armor\",Base:2.0d}]" % ",".join('{Name:"%s",Base:20.0d,Modifiers:%s}' % b for b in both)
    else:
        a = 'attributes:[{id:"minecraft:generic.max_health",base:20.0d,modifiers:[{id:"a:b",amount:1.0d,operation:"add_value"}]},{id:"minecraft:player.luck",base:1.0d}]'
    entity(v, '{id:"minecraft:zombie",%s}' % a)
    out("player", v, "{%s}" % a)

# ---- structure templates, back to 1.14 (src/world/datafix/early.rs)
V114, V1144, V115, V1161, V1165, V117 = 1952, 1976, 2230, 2567, 2586, 2730
OLD = [V114, V1144, V115, V1161, V1165, V117]


def template(version, blocks="", nbt="", entities=""):
    out("structure", version, "{DataVersion:%d,size:[1,1,1],palette:[%s],blocks:[%s],entities:[%s]}" % (version, blocks, nbt, entities))


def old_state(version, *names):
    for n in names:
        name, _, props = n.partition(" ")
        props = ",".join('%s:"%s"' % tuple(p.split("=")) for p in props.split(",") if p)
        template(version, '{Name:"minecraft:%s"%s}' % (name, ",Properties:{%s}" % props if props else ""))


def old_block_entity(version, *snbt):
    for b in snbt:
        template(version, '{Name:"minecraft:stone"}', "{pos:[0,0,0],state:0,nbt:%s}" % b)


def old_entity(version, *snbt):
    for e in snbt:
        template(version, entities="{pos:[0.5d,0.0d,0.5d],blockPos:[0,0,0],nbt:%s}" % e)


def old_item(version, *snbt):
    old_block_entity(version, *['{id:"minecraft:chest",Items:[{Slot:3b,%s]}' % i[1:] for i in snbt])


UUID = "UUIDMost:81985529216486895L,UUIDLeast:-81985529216486896L"
ML = "{M:81985529216486895L,L:-81985529216486896L}"
WRITTEN = '"01234567-89ab-cdef-fedc-ba9876543210"'
for v in OLD:
    old_state(
        v, "cobblestone_wall east=true,west=false,north=true,south=false,up=true,waterlogged=false", "stone_brick_wall east=low,west=none", "blackstone_wall east=true",
        "redstone_wire east=none,west=none,north=none,south=none,power=0", "redstone_wire east=side,west=none,north=none,south=none,power=3",
        "redstone_wire east=none,west=none,north=up,south=none", "redstone_wire east=side,west=none,north=none,south=side", "redstone_wire power=4",
        "jigsaw facing=down", "jigsaw facing=west", "jigsaw", "jigsaw orientation=up_north", "cauldron level=0", "cauldron level=2", "cauldron", "grass_path",
        "oak_stairs facing=east,half=top,shape=straight,waterlogged=false", "soul_fire_wall_torch facing=east", "soul_fire_torch", "warped_fungi", "bee_hive facing=north,honey_level=3",
        "weathered_copper_block", "semi_weathered_copper_block", "lightly_weathered_cut_copper_stairs facing=east", "waxed_copper", "waxed_semi_weathered_copper", "exposed_copper_block",
        "grimstone_slab type=top", "chiseled_grimstone", "cave_vines_head age=3,berries=true", "cave_vines_body berries=true", "azalea_leaves_flowers distance=3",
        "chain axis=y", "grass", "creaking_heart creaking=active")
    old_block_entity(
        v, '{id:"minecraft:mob_spawner",Delay:20s,SpawnData:{id:"minecraft:zombie",HandItems:[{id:"minecraft:grass",Count:1b},{}]},'
        'SpawnPotentials:[{Weight:3,Entity:{id:"minecraft:zombie",CustomName:\'"Z"\'}},{Weight:1b,Entity:{id:"minecraft:pig"}},{Entity:{id:"minecraft:cow"}}]}',
        '{id:"minecraft:mob_spawner",SpawnData:{entity:{id:"minecraft:zombie"}},SpawnPotentials:[{weight:2,data:{entity:{id:"minecraft:pig"}}}]}', '{id:"minecraft:mob_spawner"}',
        '{id:"minecraft:jigsaw",attachement_type:"mine:door",target_pool:"mine:pool",final_state:"minecraft:grass_path"}', '{id:"minecraft:jigsaw",final_state:"minecraft:cauldron[level=3]"}',
        '{id:"minecraft:jigsaw",name:"a:b",target:"c:d",pool:"e:f",joint:"rollable",final_state:"minecraft:jigsaw[facing=up]"}',
        '{id:"minecraft:sign",Text1:\'{"text":"one"}\',Text2:\'"two"\',Text3:\'\',Text4:\'{"text":"","extra":["x"]}\',Color:"black"}',
        '{id:"minecraft:furnace",BurnTime:5s,CookTime:3s,CookTimeTotal:200s,RecipesUsedSize:2s,RecipeLocation0:"minecraft:stone",RecipeAmount0:3,RecipeLocation1:"glass",RecipeAmount1:0,Items:[]}',
        '{id:"minecraft:smoker",RecipesUsedSize:1s,RecipeLocation0:"baked_potato",RecipeAmount0:7}', '{id:"minecraft:blast_furnace"}',
        '{id:"minecraft:skull",Owner:{Id:%s,Name:"Ann"}}' % WRITTEN, '{id:"minecraft:skull",Owner:{Name:"Ann"}}', '{id:"minecraft:skull",SkullOwner:{Id:[I;1,2,3,4],Name:"Ann"}}',
        '{id:"minecraft:conduit",target_uuid:%s}' % ML, '{id:"minecraft:conduit",Target:[I;1,2,3,4]}',
        '{id:"minecraft:banner",CustomName:\'{"color":"gold","translate":"block.minecraft.illager_banner"}\',Patterns:[{Pattern:"mr",Color:9}]}')
    if v >= V115:
        old_block_entity(v, '{id:"minecraft:beehive",Bees:[{MinOccupationTicks:600,TicksInHive:3,EntityData:{id:"minecraft:bee",HurtBy:%s,%s}}],FlowerPos:{X:1,Y:2,Z:3}}' % (WRITTEN, UUID))
    old_item(
        v, '{id:"minecraft:white_banner",Count:1b,tag:{display:{Name:\'{"color":"gold","translate":"block.minecraft.illager_banner"}\'},BlockEntityTag:{Patterns:[{Pattern:"mr",Color:9}]}}}',
        '{id:"minecraft:grass_path",Count:2b}', '{id:"minecraft:zombie_pigman_spawn_egg",Count:1b,tag:{EntityTag:{id:"minecraft:zombie_pigman"}}}', '{id:"minecraft:bee_hive",Count:1b}',
        '{id:"minecraft:warped_fungi",Count:1b}', '{id:"minecraft:soul_fire_lantern",Count:1b}', '{id:"minecraft:waxed_copper",Count:1b}', '{id:"minecraft:weathered_copper_block",Count:1b}',
        '{id:"minecraft:grimstone_tiles",Count:1b}', '{id:"minecraft:azalea_leaves_flowers",Count:1b}',
        '{id:"minecraft:player_head",Count:1b,tag:{SkullOwner:{Id:%s,Name:"Ann"}}}' % WRITTEN, '{id:"minecraft:player_head",Count:1b,tag:{SkullOwner:"Ann"}}',
        '{id:"minecraft:iron_sword",Count:1b,tag:{Damage:3,AttributeModifiers:[{AttributeName:"generic.attackDamage",Name:"x",Amount:3.0d,Operation:0,%s,Slot:"mainhand"},'
        '{AttributeName:"generic.maxHealth",Name:"y",Amount:2.0d,Operation:1,%s}]}}' % (UUID, UUID))
    old_entity(
        v, '{id:"minecraft:villager",VillagerData:{type:"minecraft:plains",profession:"minecraft:farmer",level:1},Offers:{Recipes:[%s]},%s,Gossips:[{Type:"golem",Value:3,TargetMost:1L,TargetLeast:2L},'
        '{Type:"trading",Value:4,TargetMost:3L,TargetLeast:4L}],Brain:{memories:{"minecraft:home":{pos:[I;1,2,3],dimension:"minecraft:overworld"}}},Attributes:[{Name:"generic.followRange",Base:16.0d},'
        '{Name:"generic.maxHealth",Base:20.0d,Modifiers:[{Name:"m",Amount:1.0d,Operation:0,%s}]}]}'
        % (",".join('{buy:{id:"minecraft:wheat",Count:20b},sell:{id:"minecraft:emerald",Count:1b},maxUses:16}' for _ in range(5)), UUID, UUID),
        '{id:"minecraft:villager",VillagerData:{level:3},Xp:80}', '{id:"minecraft:villager",VillagerData:{level:4}}', '{id:"minecraft:villager"}', '{id:"minecraft:zombie_villager",VillagerData:{level:5}}',
        '{id:"minecraft:zombie_villager",Xp:3,ConversionPlayerMost:5L,ConversionPlayerLeast:6L,Gossips:[{Type:"trading",Value:4,TargetMost:3L,TargetLeast:4L}]}',
        '{id:"minecraft:armor_stand",%s,ArmorItems:[{},{},{},{id:"minecraft:grass_path",Count:1b}],Attributes:[{Name:"generic.armorToughness",Base:1.0d}],Pose:{Head:[1.0f,2.0f,3.0f]}}' % UUID,
        '{id:"minecraft:arrow",OwnerUUIDMost:7L,OwnerUUIDLeast:8L,player:0b}', '{id:"minecraft:trident",Trident:{id:"minecraft:trident",Count:1b}}', '{id:"minecraft:spectral_arrow",pickup:2b,player:1b}',
        '{id:"minecraft:egg",owner:%s}' % ML, '{id:"minecraft:potion",owner:%s,Potion:{id:"minecraft:splash_potion",Count:1b,tag:{Potion:"minecraft:healing"}}}' % ML,
        '{id:"minecraft:llama_spit",Owner:{OwnerUUIDMost:7L,OwnerUUIDLeast:8L}}', '{id:"minecraft:item",Owner:%s,Thrower:%s,Item:{id:"minecraft:grass_path",Count:1b}}' % (ML, ML),
        '{id:"minecraft:wolf",OwnerUUID:%s,LoveCauseMost:7L,LoveCauseLeast:8L,Leash:{UUIDMost:7L,UUIDLeast:8L},CollarColor:3b}' % WRITTEN, '{id:"minecraft:horse",OwnerUUID:"nobody",Leash:{X:1,Y:2,Z:3}}',
        '{id:"minecraft:shulker_bullet",Owner:%s,Target:%s}' % (ML, ML), '{id:"minecraft:evoker_fangs",OwnerUUIDMost:7L,OwnerUUIDLeast:8L}',
        '{id:"minecraft:area_effect_cloud",OwnerUUIDMost:7L,OwnerUUIDLeast:8L,Radius:3.0f}', '{id:"minecraft:fox",TrustedUUIDs:[%s,{M:0L,L:0L}],Type:"snow"}' % ML,
        '{id:"minecraft:shulker",Rotation:[180.0f,0.0f],AttachFace:0b,Color:16b}', '{id:"minecraft:spawner_minecart",SpawnData:{id:"minecraft:%s"},SpawnPotentials:[{Weight:2,Entity:{id:"minecraft:pig"}}]}' % ("zombie_pigman" if v < 2509 else "zombified_piglin"),
        '{id:"minecraft:item_frame",Facing:2b,TileX:1,TileY:2,TileZ:3,Item:{id:"minecraft:soul_fire_torch",Count:1b}}', '{id:"minecraft:painting",Facing:1b,Motive:"minecraft:kebab",TileX:1,TileY:2,TileZ:3}',
        '{id:"minecraft:falling_block",BlockState:{Name:"minecraft:grass_path"},Time:1}', '{id:"minecraft:pig",Passengers:[{id:"minecraft:%s",%s}]}' % ("zombie_pigman" if v < 2509 else "zombified_piglin", UUID))
    if v < 2509:
        old_entity(v, '{id:"minecraft:zombie_pigman",HurtBy:%s,Anger:3s}' % WRITTEN)
    else:
        old_entity(v, '{id:"minecraft:zombified_piglin",HurtBy:"",%s}' % UUID, '{id:"minecraft:strider",NoGravity:1b,Attributes:[{Name:"minecraft:generic.max_health",Base:20.0d}]}',
                   '{id:"minecraft:piglin",Brain:{memories:{"minecraft:angry_at":{value:%s,ttl:30L}}}}' % WRITTEN)

# (A file that does not say its version is taken to be of 1.9.)
old_state(500, "kelp age=3", "kelp_plant", "stone_slab type=top,waterlogged=false", "tube_coral_fan waterlogged=true", "tube_coral_wall_fan facing=east", "stone", "oak_stairs facing=east,half=top",
          "melon", "melon_stem age=3", "spawner", "nether_portal axis=x", "oak_sign rotation=3", "cobblestone_wall east=low,west=none,up=true", "redstone_wire power=4,east=none,west=none,north=none,south=none",
          "cauldron", "water_cauldron level=2", "jigsaw orientation=up_north", "snow layers=1", "vine east=true,north=false,south=false,up=false,west=false", "oak_leaves distance=7,persistent=true", "grass_block snowy=false",
          "short_grass", "chain axis=y", "iron_chain axis=y", "lever face=wall,facing=east,powered=false", "chest facing=north,type=single", "torch", "redstone_torch lit=true", "pumpkin", "carved_pumpkin facing=east",
          "wheat age=7", "farmland moisture=7", "oak_door facing=east,half=lower,hinge=left,open=false,powered=false", "hopper enabled=true,facing=down", "end_portal_frame eye=false,facing=east")
old_block_entity(500, '{id:"minecraft:chest",Items:[{Slot:0b,id:"minecraft:grass",count:1}]}', '{id:"minecraft:jigsaw",name:"a:b",target:"c:d",pool:"e:f",final_state:"minecraft:stone"}',
                 '{id:"minecraft:mob_spawner",SpawnData:{entity:{id:"minecraft:pig"}}}')
old_entity(500, '{id:"minecraft:pig",Health:3.0f}', '{id:"minecraft:villager"}')
