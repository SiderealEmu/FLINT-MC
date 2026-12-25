package main

// Blocks that act by themselves when redstone, a mob or an item reaches them: more cases for the
// script `events` (EVENT=machine runs these alone).

// powered is a block at the middle that gets redstone beside it, and loses it again.
func powered(what, block, bblock string, first ...string) eventCase {
	c := eventCase{
		name:  "machine: " + what,
		java:  append(append([]string{}, first...), "setblock X -60 Z "+block),
		then:  []string{"setblock X -60 Z+1 redstone_block"},
		ticks: 24,
	}
	c.bedrock = append(append([]string{}, first...), "setblock X -60 Z "+bblock)
	return c
}

// unpowered is the same with the power taken away.
func unpowered(what, block, bblock string, first ...string) eventCase {
	c := powered(what+" goes out", block, bblock, first...)
	c.java = append(c.java, c.then...)
	c.bedrock = append(c.bedrock, c.then...)
	c.then = []string{"setblock X -60 Z+1 air"}
	return c
}

func init() {
	const chest = "setblock X -60 Z-1 chest"
	eventCases = append(eventCases,
		powered("a lamp", "redstone_lamp", "redstone_lamp"),
		unpowered("a lamp", "redstone_lamp", "redstone_lamp"),
		powered("a bulb", "copper_bulb", "copper_bulb"),
		powered("an iron trapdoor", "iron_trapdoor", "iron_trapdoor"),
		unpowered("an iron trapdoor", "iron_trapdoor", "iron_trapdoor"),
		powered("a wooden trapdoor", "oak_trapdoor", "trapdoor"),
		powered("a copper trapdoor", "copper_trapdoor", "copper_trapdoor"),
		powered("a fence gate", "oak_fence_gate", "fence_gate"),
		unpowered("a fence gate", "oak_fence_gate", "fence_gate"),
		eventCase{
			name:    "machine: an iron door",
			java:    []string{"setblock X -60 Z iron_door[half=lower]", "setblock X -59 Z iron_door[half=upper]"},
			bedrock: []string{"setblock X -60 Z iron_door"},
			then:    []string{"setblock X -60 Z+1 redstone_block"}, ticks: 20,
		},
		eventCase{
			name:    "machine: an iron door shuts",
			java:    []string{"setblock X -60 Z iron_door[half=lower]", "setblock X -59 Z iron_door[half=upper]", "setblock X -60 Z+1 redstone_block"},
			bedrock: []string{"setblock X -60 Z iron_door", "setblock X -60 Z+1 redstone_block"},
			then:    []string{"setblock X -60 Z+1 air"}, ticks: 20,
		},
		powered("a note block", "note_block", "noteblock"),
		powered("a note block on gold", "note_block", "noteblock", "setblock X -61 Z gold_block"),
		powered("a note block under a head", "note_block", "noteblock", "setblock X -59 Z creeper_head"),
		powered("an empty dispenser", "dispenser[facing=north]", `dispenser ["facing_direction"=2]`),
		powered("an empty dropper", "dropper[facing=north]", `dropper ["facing_direction"=2]`),
		powered("an empty crafter", "crafter", "crafter"),
		eventCase{
			name:    "machine: a dropper into a chest",
			java:    []string{chest, "setblock X -60 Z dropper[facing=north]", "item replace block X -60 Z container.0 with stone"},
			bedrock: []string{chest, `setblock X -60 Z dropper ["facing_direction"=2]`, "replaceitem block X -60 Z slot.container 0 stone"},
			then:    []string{"setblock X -60 Z+1 redstone_block"}, ticks: 20,
		},
		eventCase{
			name:    "machine: a crafter crafts",
			java:    []string{"setblock X -60 Z crafter[orientation=north_up]", "item replace block X -60 Z container.0 with oak_log"},
			bedrock: []string{`setblock X -60 Z crafter ["orientation"="north_up"]`, "replaceitem block X -60 Z slot.container 0 oak_log"},
			then:    []string{"setblock X -60 Z+1 redstone_block"}, ticks: 24,
		},
		powered("a powered rail", "powered_rail", "golden_rail"),
		powered("a hopper", "hopper", "hopper"),
		powered("a big dripleaf", "big_dripleaf", "big_dripleaf"),
		eventCase{
			name:    "machine: an observer",
			java:    []string{"setblock X -60 Z observer[facing=south]", "setblock X -60 Z-1 redstone_lamp"},
			bedrock: []string{`setblock X -60 Z observer ["minecraft:facing_direction"="south"]`, "setblock X -60 Z-1 redstone_lamp"},
			then:    []string{"setblock X -60 Z+1 stone"}, ticks: 20,
		},
		same("machine: a torch goes out", 20, []string{"setblock X -60 Z stone", "setblock X -59 Z redstone_torch"}, []string{"setblock X -60 Z+1 redstone_block"}),
		same("machine: a torch comes on", 20, []string{"setblock X -60 Z stone", "setblock X -59 Z redstone_torch", "setblock X -60 Z+1 redstone_block"}, []string{"setblock X -60 Z+1 air"}),
		eventCase{
			name: "machine: a pig on a stone plate", java: []string{"setblock X -60 Z stone_pressure_plate"},
			then: []string{"summon pig X -60 Z {NoAI:1b,Silent:1b}"}, bthen: []string{"summon pig X -60 Z"}, ticks: 20,
		},
		eventCase{
			name: "machine: a pig on a wooden plate", java: []string{"setblock X -60 Z oak_pressure_plate"}, bedrock: []string{"setblock X -60 Z wooden_pressure_plate"},
			then: []string{"summon pig X -60 Z {NoAI:1b,Silent:1b}"}, bthen: []string{"summon pig X -60 Z"}, ticks: 20,
		},
		eventCase{
			name: "machine: a pig on a golden plate", java: []string{"setblock X -60 Z light_weighted_pressure_plate"},
			then: []string{"summon pig X -60 Z {NoAI:1b,Silent:1b}"}, bthen: []string{"summon pig X -60 Z"}, ticks: 20,
		},
		eventCase{
			name:    "machine: a pig leaves a plate",
			java:    []string{"setblock X -60 Z stone_pressure_plate", "summon pig X -60 Z {NoAI:1b,Silent:1b}"},
			bedrock: []string{"setblock X -60 Z stone_pressure_plate", "summon pig X -60 Z"},
			then:    []string{"tp @e[type=pig] X -50 Z+20"}, ticks: 40,
		},
		eventCase{
			name: "machine: a pig on a dripleaf", java: []string{"setblock X -60 Z big_dripleaf"},
			then: []string{"summon pig X -58.9 Z {Silent:1b}"}, bthen: []string{"summon pig X -58.9 Z"}, ticks: 60,
		},
		eventCase{
			name:    "machine: a pig in a tripwire",
			java:    []string{"setblock X -60 Z+2 stone", "setblock X -60 Z-2 stone", "setblock X -60 Z tripwire[north=true,south=true]", "setblock X -60 Z+1 tripwire_hook[facing=north]", "setblock X -60 Z-1 tripwire_hook[facing=south]"},
			bedrock: []string{"setblock X -60 Z+2 stone", "setblock X -60 Z-2 stone", "setblock X -60 Z trip_wire", `setblock X -60 Z+1 tripwire_hook ["direction"=2]`, `setblock X -60 Z-1 tripwire_hook ["direction"=0]`},
			then:    []string{"summon pig X -60 Z {NoAI:1b,Silent:1b}"}, bthen: []string{"summon pig X -60 Z"}, ticks: 30,
		},
		eventCase{
			name:    "machine: a catalyst blooms",
			java:    []string{"setblock X -61 Z sculk_catalyst", "summon cow X -60 Z {NoAI:1b,Silent:1b}"},
			bedrock: []string{"setblock X -61 Z sculk_catalyst", "summon cow X -60 Z"},
			then:    []string{"kill @e[type=cow]"}, ticks: 50,
		},
		eventCase{
			name: "machine: amethyst resonates", java: []string{"setblock X -60 Z amethyst_block", "setblock X -60 Z-1 sculk_sensor"},
			then: []string{"setblock X -60 Z-3 stone", "setblock X -60 Z-3 air destroy"}, ticks: 50,
		},
		eventCase{
			name:    "machine: a minecart with tnt on an activator rail",
			java:    []string{"setblock X -60 Z activator_rail", "summon tnt_minecart X -60 Z"},
			bedrock: []string{"setblock X -60 Z activator_rail", "summon tnt_minecart X -60 Z"},
			then:    []string{"setblock X -60 Z+1 redstone_block"}, ticks: 100,
		},
		eventCase{
			name: "machine: a pig slides down honey", java: []string{"setblock X -60 Z honey_block", "setblock X -59 Z honey_block", "setblock X -58 Z honey_block"},
			then: []string{"summon pig X+1.38 -57.5 Z"}, bthen: []string{"summon pig X+1.38 -57.5 Z"}, ticks: 50,
		},
		eventCase{
			name: "machine: a pig bounces on slime", java: []string{"setblock X -60 Z slime_block"}, bedrock: []string{"setblock X -60 Z slime"},
			then: []string{"summon pig X -55 Z"}, ticks: 50,
		},
		eventCase{
			name: "machine: a pig bounces on a shelf mushroom", java: []string{"setblock X -60 Z stone", "setblock X -59 Z shelf_mushroom"},
			then: []string{"summon pig X -55 Z"}, ticks: 50,
		},
		eventCase{
			name: "machine: a pig bounces on a bed", java: []string{"setblock X -60 Z red_bed"}, bedrock: []string{"setblock X -60 Z bed"},
			then: []string{"summon pig X -55 Z"}, ticks: 50,
		},
		eventCase{
			name: "machine: an armour stand bounces on slime", java: []string{"setblock X -60 Z slime_block"}, bedrock: []string{"setblock X -60 Z slime"},
			then: []string{"summon armor_stand X -55 Z"}, ticks: 40,
		},
		eventCase{
			name: "machine: a boat bounces on slime", java: []string{"setblock X -60 Z slime_block"}, bedrock: []string{"setblock X -60 Z slime"},
			then: []string{"summon oak_boat X -55 Z"}, bthen: []string{"summon boat X -55 Z"}, ticks: 40,
		},
		eventCase{
			name:    "machine: a spawner starts",
			java:    []string{`setblock X -60 Z spawner{SpawnData:{entity:{id:"minecraft:pig"}},Delay:20,MinSpawnDelay:200,MaxSpawnDelay:300}`},
			bedrock: []string{"setblock X -60 Z mob_spawner"},
			ticks:   60,
		},
		eventCase{
			name:    "machine: frogspawn is taken away",
			java:    []string{"setblock X -61 Z water", "setblock X -60 Z frogspawn"},
			bedrock: []string{"setblock X -61 Z water", "setblock X -60 Z frog_spawn"},
			then:    []string{"setblock X -61 Z stone"}, ticks: 20,
		},
	)
	// Every instrument: what a note block stands on, or the head on it.
	for _, b := range []string{
		"stone", "sand", "glass", "oak_log", "clay", "packed_ice", "white_wool",
		"bone_block", "iron_block", "soul_sand", "pumpkin", "emerald_block", "hay_block",
		"glowstone", "copper_block", "exposed_copper", "weathered_copper", "oxidized_copper",
	} {
		c := powered("notes on "+b, "note_block", "noteblock", "setblock X -61 Z "+b)
		c.ticks = 6
		eventCases = append(eventCases, c)
	}
	for _, head := range []string{"zombie_head", "skeleton_skull", "creeper_head", "dragon_head", "wither_skeleton_skull", "piglin_head", "player_head"} {
		c := powered("notes under "+head, "note_block", "noteblock", "setblock X -59 Z "+head)
		c.ticks = 6
		eventCases = append(eventCases, c)
	}
}
