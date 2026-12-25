package main

// What is hit, destroyed, burnt out or powered: more cases for the script `events` (EVENT=late
// runs these alone).

func init() {
	late := func(what string, ticks int, java, bedrock, then, bthen []string) {
		eventCases = append(eventCases, eventCase{name: "late: " + what, java: java, bedrock: bedrock, then: then, bthen: bthen, ticks: ticks})
	}
	late("a redstone torch burns out", 120, []string{"setblock X -60 Z stone", "setblock X -59 Z+1 stone", "setblock X -59 Z redstone_wire"}, nil,
		[]string{"setblock X -60 Z+1 redstone_wall_torch[facing=south]"}, []string{`setblock X -60 Z+1 redstone_torch ["torch_facing_direction"="north"]`})
	late("a zombie makes a villager one of its own", 40, []string{"difficulty hard", "summon zombie X -60 Z {NoAI:1b}", "summon villager X+2 -60 Z {NoAI:1b}"},
		[]string{"difficulty hard", "summon zombie X -60 Z", "summon villager X+2 -60 Z"},
		[]string{"damage @e[type=villager,limit=1] 100 minecraft:mob_attack by @e[type=zombie,limit=1]"}, []string{"damage @e[type=villager_v2] 100 entity_attack entity @e[type=zombie,c=1]"})
	power := []string{"setblock X -60 Z+1 redstone_block"}
	for _, b := range [][3]string{{"an iron trapdoor", "iron_trapdoor", "iron_trapdoor"}, {"a fence gate", "oak_fence_gate", "fence_gate"}, {"a copper bulb", "copper_bulb", "copper_bulb"},
		{"a copper trapdoor", "copper_trapdoor", "copper_trapdoor"}, {"a lamp", "redstone_lamp", "redstone_lamp"}} {
		late(b[0]+" by redstone", 20, []string{"setblock X -60 Z " + b[1]}, []string{"setblock X -60 Z " + b[2]}, power, nil)
	}
	late("coral dries up", 130, []string{"setblock X -60 Z tube_coral_block"}, nil, []string{"setblock X -60 Z+1 stone"}, nil)
	for _, v := range [][3]string{{"a minecart", "minecart", "minecart"}, {"a boat", "oak_boat", "boat"}, {"an armour stand", "armor_stand", "armor_stand"}, {"a chest minecart", "chest_minecart", "chest_minecart"}} {
		late(v[0]+" is destroyed", 20, []string{"summon " + v[1] + " X -60 Z"}, []string{"summon " + v[2] + " X -60 Z"},
			[]string{"damage @e[type=" + v[1] + ",limit=1] 100"}, []string{"damage @e[type=" + v[2] + "] 100 entity_attack"})
	}
	hurt := func(what, mob, bmob, amount, cause, bcause string, ticks int, java, bedrock []string) {
		late(what, ticks, append(java, "summon "+mob+" X -60 Z"), append(bedrock, "summon "+bmob+" X -60 Z"),
			[]string{"damage @e[type=" + mob + ",limit=1] " + amount + " minecraft:" + cause}, []string{"damage @e[type=" + bmob + "] " + amount + " " + bcause})
	}
	hurt("an iron golem cracks", "iron_golem", "iron_golem", "40", "generic", "none", 20, nil, nil)
	hurt("an enderman hurt by magic", "enderman", "enderman", "2", "magic", "magic", 40, nil, nil)
	hurt("a sheep hurt by thorns", "sheep", "sheep", "2", "thorns", "thorns", 20, nil, nil)
	hurt("a cow drowns", "cow", "cow", "2", "drown", "drowning", 20, nil, nil)
	hurt("a cow freezes", "cow", "cow", "2", "freeze", "freezing", 20, nil, nil)
	hurt("a cow falls hard", "cow", "cow", "6", "fall", "fall", 20, nil, nil)
	hurt("a cow on a hot floor", "cow", "cow", "2", "hot_floor", "magma", 20, nil, nil)
	late("an enderman in water", 60, []string{"fill X -60 Z X -59 Z water"}, nil, []string{"summon enderman X -60 Z"}, nil)
	late("a snow golem in water", 60, []string{"fill X -60 Z X -59 Z water"}, nil, []string{"summon snow_golem X -60 Z"}, nil)
	late("a blaze in water", 60, []string{"fill X -60 Z X -58 Z water"}, nil, []string{"summon blaze X -60 Z"}, nil)
	column := func(mob string) []string {
		return []string{"fill X-1 -61 Z-1 X+1 -57 Z+1 glass", "fill X -60 Z X -57 Z water", "summon " + mob + " X -60 Z"}
	}
	late("a cow in deep water", 420, column("cow"), nil, []string{"time set 1000"}, nil)
	for _, mob := range []string{"snow_golem", "pig", "horse", "villager", "witch", "pillager", "vindicator", "ravager", "piglin", "hoglin", "panda", "polar_bear", "fox", "cat", "ocelot", "rabbit",
		"llama", "camel", "strider", "sniffer", "parrot", "bee", "allay", "mooshroom", "wandering_trader", "slime", "ghast", "blaze", "breeze", "silverfish", "cave_spider", "shulker",
		"copper_golem", "vex", "phantom", "warden", "creaking", "turtle", "frog", "axolotl", "sulfur_cube", "happy_ghast", "magma_cube", "endermite"} {
		late("deep water: "+mob, 4, column(mob), nil, []string{"time set 1000"}, nil)
	}
	late("a piglin in deep water", 420, column("piglin"), nil, []string{"time set 1000"}, nil)
	late("an item on a cactus", 40, []string{"setblock X -61 Z sand", "setblock X -60 Z cactus"}, nil, []string{`summon item X -58 Z {Item:{id:"minecraft:stick",count:1}}`}, []string{"setblock X -57 Z torch", "setblock X -57 Z air destroy"})
	late("an orb in lava", 40, []string{"setblock X -60 Z lava"}, nil, []string{"summon experience_orb X -58 Z {Value:3s}"}, []string{"summon xp_orb X -58 Z"})
	late("a fence loses its lead", 20, []string{"setblock X -60 Z oak_fence", "summon leash_knot X -60 Z"}, nil, []string{"setblock X -60 Z air"}, nil)
	late("a jukebox is destroyed", 20, []string{"setblock X -60 Z jukebox"}, nil, []string{"setblock X -60 Z air destroy"}, nil)
	late("dirt under a path", 20, []string{"setblock X -60 Z dirt_path"}, []string{"setblock X -60 Z grass_path"}, []string{"setblock X -59 Z stone"}, nil)

	for _, s := range []eventCase{
		shot("arrow", "arrow", "oak_button[face=wall,facing=south]", `wooden_button ["facing_direction"=3]`),
		shot("egg", "egg", "stone", "stone"),
		shot("ender_pearl", "ender_pearl", "stone", "stone"),
		shot("experience_bottle", "experience_bottle", "stone", "stone"),
		shot("splash_potion[potion_contents=healing]", "splash_potion 1 21", "stone", "stone"),
		shot("lingering_potion[potion_contents=swiftness]", "lingering_potion 1 14", "stone", "stone"),
		shot("tipped_arrow[potion_contents=swiftness]", "arrow 1 15", "stone", "stone"),
		shot("spectral_arrow", "arrow", "stone", "stone"),
		shot("wind_charge", "wind_charge", "oak_trapdoor[facing=south]", "trapdoor"),
		shot("wind_charge", "wind_charge", "lever[face=floor]", `lever ["lever_direction"="up_north_south"]`),
		shot("arrow", "arrow", "campfire", "campfire"),
		shot("snowball", "snowball", "decorated_pot", "decorated_pot"),
		shot("fire_charge", "fire_charge", "stone", "stone"),
	} {
		s.name = "late: " + s.name
		eventCases = append(eventCases, s)
	}
}
