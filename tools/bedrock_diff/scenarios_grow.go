package main

// Blocks that change by themselves with time: more cases for the script `events` (EVENT=grow
// runs these alone). Time is made to pass fast for blocks (the random ticks of a rule).

func init() {
	const (
		flintRule = "gamerule random_tick_speed "
		bdsRule   = "gamerule randomtickspeed "
	)
	// grows is a scene in which blocks get many random ticks for a while.
	grows := func(what string, ticks int, java, bedrock []string) {
		if bedrock == nil {
			bedrock = java
		}
		eventCases = append(eventCases, eventCase{
			name:    "grow: " + what,
			java:    append([]string{flintRule + "0"}, java...),
			bedrock: append([]string{bdsRule + "0"}, bedrock...),
			then:    []string{flintRule + "600"}, bthen: []string{bdsRule + "600"},
			ticks: ticks,
		})
	}
	one := func(block string) []string { return []string{"setblock X -60 Z " + block} }
	on := func(ground, block string) []string {
		return []string{"setblock X -61 Z " + ground, "setblock X -60 Z " + block}
	}
	grows("turtle eggs", 60, append([]string{"time set 22000"}, on("sand", "turtle_egg[eggs=2]")...), append([]string{"time set 22000"}, on("sand", `turtle_egg ["turtle_egg_count"="two_egg"]`)...))
	grows("a sniffer egg", 40, on("moss_block", "sniffer_egg"), nil)
	grows("wheat", 40, on("farmland[moisture=7]", "wheat"), on(`farmland ["moisturized_amount"=7]`, "wheat"))
	grows("an oak", 60, on("dirt", "oak_sapling"), nil)
	grows("a dying oak's leaves", 60, one("oak_leaves"), nil)
	grows("a pale oak's leaves", 60, one("pale_oak_leaves"), nil)
	grows("a fire", 60, on("dirt", "fire"), nil)
	grows("ice by a light", 40, []string{"setblock X -60 Z ice", "setblock X -59 Z glowstone"}, nil)
	grows("frosted ice", 60, one("frosted_ice"), nil)
	grows("copper", 60, one("copper_block"), nil)
	grows("budding amethyst", 40, one("budding_amethyst"), nil)
	grows("coral out of water", 60, one("tube_coral_block"), nil)
	grows("an eyeblossom at night", 40, append([]string{"time set 14000"}, on("grass_block", "closed_eyeblossom")...), nil)
	grows("an eyeblossom by day", 40, append([]string{"time set 1000"}, on("grass_block", "open_eyeblossom")...), nil)
	grows("four eyeblossoms at night", 60, []string{"time set 14000", "setblock X -60 Z closed_eyeblossom", "setblock X -60 Z+2 closed_eyeblossom", "setblock X -60 Z-2 closed_eyeblossom", "setblock X -60 Z-4 closed_eyeblossom"}, nil)
	grows("a cactus", 40, on("sand", "cactus"), nil)
	grows("sugar cane", 40, append([]string{"setblock X -61 Z+1 water"}, on("dirt", "sugar_cane")...), append([]string{"setblock X -61 Z+1 water"}, on("dirt", "reeds")...))
	grows("a pumpkin", 60, on("farmland[moisture=7]", "pumpkin_stem[age=7]"), on(`farmland ["moisturized_amount"=7]`, `pumpkin_stem ["growth"=7]`))
	grows("a chorus flower", 60, on("end_stone", "chorus_flower"), nil)
	grows("a redstone ore that glows", 40, one("redstone_ore[lit=true]"), one("lit_redstone_ore"))
	grows("dry farmland", 40, on("farmland", "air"), nil)
	grows("grass in the dark", 40, on("grass_block", "stone"), nil)
	grows("a dripstone over a cauldron", 100,
		[]string{"setblock X -55 Z water", "setblock X -56 Z stone", "setblock X -57 Z pointed_dripstone[vertical_direction=down]", "setblock X -60 Z cauldron"},
		[]string{"setblock X -55 Z water", "setblock X -56 Z stone", `setblock X -57 Z pointed_dripstone ["hanging"=true]`, "setblock X -60 Z cauldron"})
	grows("a dripstone under lava", 300,
		[]string{"setblock X -55 Z lava", "setblock X -56 Z stone", "setblock X -57 Z pointed_dripstone[vertical_direction=down]", "setblock X -60 Z cauldron"},
		[]string{"setblock X -55 Z lava", "setblock X -56 Z stone", `setblock X -57 Z pointed_dripstone ["hanging"=true]`, "setblock X -60 Z cauldron"})
	grows("a dripstone under nothing", 60,
		[]string{"setblock X -56 Z stone", "setblock X -57 Z pointed_dripstone[vertical_direction=down]"},
		[]string{"setblock X -56 Z stone", `setblock X -57 Z pointed_dripstone ["hanging"=true]`})
	grows("mud over a dripstone", 100,
		[]string{"setblock X -55 Z mud", "setblock X -56 Z stone", "setblock X -57 Z pointed_dripstone[vertical_direction=down]"},
		[]string{"setblock X -55 Z mud", "setblock X -56 Z stone", `setblock X -57 Z pointed_dripstone ["hanging"=true]`})
	grows("nothing more", 1, nil, nil)
	last := &eventCases[len(eventCases)-1]
	last.then, last.bthen = []string{flintRule + "3"}, []string{bdsRule + "1"}
}
