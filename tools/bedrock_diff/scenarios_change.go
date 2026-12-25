package main

// What is washed away, loses its ground, is struck, lit or trampled: more cases for the script
// `events` (EVENT=change runs these alone).

func init() {
	change := func(what string, ticks int, java, bedrock, then, bthen []string) {
		eventCases = append(eventCases, eventCase{name: "change: " + what, java: java, bedrock: bedrock, then: then, bthen: bthen, ticks: ticks})
	}
	water := []string{"setblock X -60 Z+1 water"}
	for _, b := range []struct{ java, bedrock string }{{"torch", ""}, {"rail", ""}, {"redstone_wire", ""}, {"white_carpet", ""}, {"short_grass", ""}, {"lever[face=floor]", `lever ["lever_direction"="up_north_south"]`}, {"snow", "snow_layer"}, {"cobweb", "web"}, {"tripwire", "trip_wire"}} {
		bedrock := b.bedrock
		if bedrock == "" {
			bedrock = b.java
		}
		change(b.java+" is washed away", 20, []string{"setblock X -60 Z " + b.java}, []string{"setblock X -60 Z " + bedrock}, water, []string{"setblock X -60 Z+1 flowing_water"})
	}
	for _, b := range []string{"torch", "stone_button", "white_carpet"} {
		change(b+" under lava", 40, []string{"setblock X -60 Z " + b}, nil, []string{"setblock X -60 Z+1 lava"}, []string{"setblock X -60 Z+1 flowing_lava"})
	}
	frame := []string{"fill X -60 Z X+3 -56 Z obsidian", "fill X+1 -59 Z X+2 -57 Z air"}
	light := []string{"setblock X+1 -59 Z fire"}
	change("a portal is lit", 20, frame, nil, light, nil)
	change("a portal breaks", 20, append(append([]string{}, frame...), light...), nil, []string{"setblock X -58 Z air"}, nil)
	change("a pig on a field", 40, []string{"setblock X -60 Z farmland", "fill X-1 -60 Z-1 X+1 -60 Z+1 farmland"}, nil, []string{"summon pig X -53 Z"}, nil)
	change("soul sand under water", 40, []string{"setblock X -61 Z stone", "setblock X -60 Z water", "setblock X -59 Z water"}, nil, []string{"setblock X -61 Z soul_sand"}, nil)
	change("a door loses its ground", 20, []string{"setblock X -60 Z stone", "setblock X -59 Z oak_door[half=lower]", "setblock X -58 Z oak_door[half=upper]"},
		[]string{"setblock X -60 Z stone", "setblock X -59 Z wooden_door", `setblock X -58 Z wooden_door ["upper_block_bit"=true]`}, []string{"setblock X -60 Z air"}, nil)
	change("a chorus plant loses its ground", 30, []string{"setblock X -60 Z end_stone", "setblock X -59 Z chorus_plant", "setblock X -58 Z chorus_plant", "setblock X -57 Z chorus_flower"}, nil, []string{"setblock X -60 Z air"}, nil)
	change("kelp loses its ground", 30, []string{"setblock X -61 Z stone", "fill X -60 Z X -58 Z water", "setblock X -60 Z kelp_plant", "setblock X -59 Z kelp"},
		[]string{"setblock X -61 Z stone", "fill X -60 Z X -58 Z water", "setblock X -60 Z kelp", "setblock X -59 Z kelp"}, []string{"setblock X -61 Z air"}, nil)
	change("weeping vines lose their hold", 30, []string{"setblock X -56 Z netherrack", "setblock X -57 Z weeping_vines_plant", "setblock X -58 Z weeping_vines"},
		[]string{"setblock X -56 Z netherrack", "setblock X -57 Z weeping_vines", "setblock X -58 Z weeping_vines"}, []string{"setblock X -56 Z air"}, nil)
	change("sand falls into water", 30, []string{"setblock X -60 Z water"}, nil, []string{"setblock X -54 Z sand"}, nil)
	change("tnt beside tnt", 110, []string{"setblock X -60 Z tnt", "setblock X+1 -60 Z tnt"}, nil, []string{"setblock X -60 Z+1 redstone_block"}, nil)
	change("a mooshroom is struck", 30, []string{"summon mooshroom X -60 Z"}, nil, []string{"summon lightning_bolt X -60 Z"}, nil)
	change("a creeper is struck", 30, []string{"summon creeper X -60 Z {NoAI:1b}"}, []string{"summon creeper X -60 Z"}, []string{"summon lightning_bolt X -60 Z"}, nil)
	change("a boat in lava", 60, []string{"setblock X -61 Z lava"}, nil, []string{"summon oak_boat X -60 Z"}, []string{"summon boat X -60 Z"})
	change("a boat falls far", 60, nil, nil, []string{"summon oak_boat X -30 Z"}, []string{"summon boat X -30 Z"})
	change("an armour stand in fire", 100, []string{"setblock X -61 Z netherrack", "setblock X -60 Z fire"}, nil, []string{"summon armor_stand X -60 Z"}, nil)
	change("a minecart on a cactus", 40, []string{"setblock X -61 Z sand", "setblock X -60 Z cactus"}, nil, []string{"summon minecart X -58 Z"}, nil)
	change("a skeleton in powder snow", 520, []string{"weather clear", "time set 18000", "fill X -61 Z X -59 Z powder_snow", "summon skeleton X -61 Z"}, nil, []string{"time set 18000"}, nil)
	change("a zombie under water", 960, []string{"time set 18000", "fill X-1 -61 Z-1 X+1 -57 Z+1 glass", "fill X -61 Z X -58 Z water", "summon zombie X -61 Z"}, nil, []string{"time set 18000"}, nil)
	change("wet undead", 960, []string{"time set 18000", "fill X-3 -61 Z-1 X+3 -57 Z+1 glass", "fill X-2 -61 Z X-2 -58 Z water", "fill X+2 -61 Z X+2 -58 Z water", "summon husk X-1.5 -61 Z", "summon frostbite X+2.5 -61 Z"}, nil, []string{"time set 18000"}, nil)
	change("frozen undead", 520, []string{"weather clear", "time set 18000", "fill X-3 -61 Z-1 X+3 -57 Z+1 glass", "fill X-2 -61 Z X-2 -58 Z powder_snow", "fill X+2 -61 Z X+2 -58 Z powder_snow", "summon zombie X-1.5 -61 Z", "summon drowned X+2.5 -61 Z"}, nil, []string{"time set 18000"}, nil)
}
