package main

import (
	"fmt"
	"os"
	"regexp"
	"strings"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "arrive",
		What:    "somebody comes to blocks that stood there before: the block actors each chunk brings along",
		Spot:    [2]int{4000, 1200},
		Measure: true,
		Run:     arrive,
	})
}

// Blocks with data of their own on either edition, as each server's setblock spells them ("" for
// Bedrock's: the same).
var arriveBlocks = [][2]string{
	{"chest", ""}, {"trapped_chest", ""}, {"ender_chest", ""}, {"barrel", ""}, {"copper_chest", ""},
	{"white_shulker_box", ""}, {"shulker_box", "undyed_shulker_box"},
	{"furnace", ""}, {"blast_furnace", ""}, {"smoker", ""}, {"hopper", ""}, {"dispenser", ""}, {"dropper", ""}, {"crafter", ""},
	{"brewing_stand", ""}, {"enchanting_table", ""}, {"beacon", ""}, {"conduit", ""}, {"bell", ""}, {"lodestone", ""},
	{"campfire", ""}, {"soul_campfire", ""}, {"chiseled_bookshelf", ""}, {"lectern", ""}, {"jukebox", ""}, {"note_block", "noteblock"},
	{"cauldron", ""}, {"water_cauldron[level=2]", `cauldron ["fill_level"=4]`}, {"lava_cauldron", `cauldron ["fill_level"=6,"cauldron_liquid"="lava"]`},
	{"piston", ""}, {"sticky_piston", ""}, {"comparator", "unpowered_comparator"}, {"daylight_detector", ""},
	{"sculk_sensor", ""}, {"calibrated_sculk_sensor", ""}, {"sculk_shrieker", ""}, {"sculk_catalyst", ""},
	{"spawner", "mob_spawner"}, {"trial_spawner", ""}, {"vault", ""}, {"flower_pot", ""}, {"decorated_pot", ""},
	{"oak_sign", "standing_sign"}, {"oak_hanging_sign", ""}, {"white_banner", "standing_banner"}, {"skeleton_skull", ""}, {"white_bed", "bed"},
	{"command_block", ""}, {"structure_block", ""}, {"jigsaw", ""}, {"end_portal_frame", ""}, {"end_portal", ""}, {"end_gateway", ""},
	{"suspicious_sand", ""}, {"copper_golem_statue", ""}, {"oak_shelf", ""}, {"creaking_heart", ""}, {"beehive", ""}, {"bee_nest", ""},
	{"sponge", ""}, {"nether_portal", "portal"}, {"redstone_torch", ""}, {"repeater", "unpowered_repeater"}, {"lightning_rod", ""}, {"potent_sulfur", ""},
}

func arrive(e *Env) {
	sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
	a := e.Join("Setter")
	e.Console("gamemode creative Setter")
	e.Place(a, float64(sx)+0.5, float64(sz)-3.5)
	a.Ticks(40)
	want := os.Getenv("ARRIVE")
	var all [][2]string
	for _, b := range arriveBlocks {
		if want == "" || regexp.MustCompile(want).MatchString(b[0]) {
			all = append(all, b)
		}
	}
	at := func(i int) [3]int32 { return [3]int32{int32(sx - 8 + i%8*2), -60, int32(sz + i/8*2)} }
	e.Phase("set up")
	e.Console("fill %d -61 %d %d -61 %d stone", sx-10, sz-1, sx+10, sz+18)
	for i, b := range all {
		name := b[0]
		if e.Srv.Kind == "bds" && b[1] != "" {
			name = b[1]
		}
		p := at(i)
		e.Console("setblock %d %d %d %s", p[0], p[1], p[2], name)
	}
	a.Ticks(30)
	e.Phase("somebody comes")
	b := e.Join("Newcomer")
	e.Place(b, float64(sx)+0.5, float64(sz)-3.5)
	b.Ticks(80)
	for i, blk := range all {
		p := at(i)
		text := "nothing"
		b.State(func() {
			if m, ok := b.World.Actors[p]; ok {
				text = withoutPlace(m)
			}
		})
		e.Check(blk[0], true, "%s", text)
	}
	e.Phase("clean up")
	e.Console("fill %d -60 %d %d -60 %d air", sx-10, sz-1, sx+10, sz+18)
	e.Console("fill %d -61 %d %d -61 %d grass_block", sx-10, sz-1, sx+10, sz+18)
	e.Console("kill @e[type=!player]")
}

// withoutPlace writes a block actor out without where it is.
func withoutPlace(m map[string]any) string {
	out := map[string]any{}
	for k, v := range m {
		if k != "x" && k != "y" && k != "z" {
			out[k] = v
		}
	}
	return strings.TrimPrefix(fmt.Sprint(out), "map")
}
