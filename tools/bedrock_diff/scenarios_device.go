package main

import (
	"fmt"
	"os"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
)

// What redstone sets going: dispensers and droppers with items of all kinds, and the blocks
// that open, ring, light up or craft. Nobody touches anything; a player stands by.

// firedCase is an item a dispenser (or dropper) fires, and what stands in front of it.
type firedCase struct {
	item   string // "java=bedrock" where the names differ; "nothing" leaves it empty
	front  string // a block in front, "java=bedrock"
	mob    string // or a mob
	from   string // "dropper", or the dispenser
	twice  bool   // fired once more
	floor  string // the block below that in front
	potion bool
}

var firedCases = []firedCase{
	{item: "nothing"}, {item: "stone"}, {item: "stone", from: "dropper"}, {item: "nothing", from: "dropper"},
	{item: "stone", from: "dropper", front: "chest"},
	{item: "arrow"}, {item: "egg"}, {item: "snowball"}, {item: "experience_bottle"}, {item: "fire_charge"},
	{item: "firework_rocket"}, {item: "wind_charge"}, {item: "splash_potion"}, {item: "trident"}, {item: "ender_pearl"},
	{item: "tnt"}, {item: "water_bucket", twice: true}, {item: "lava_bucket", twice: true}, {item: "powder_snow_bucket", twice: true},
	{item: "cod_bucket"}, {item: "bucket"}, {item: "glass_bottle", front: "water"}, {item: "glass_bottle"},
	{item: "bone_meal", front: "oak_sapling", floor: "dirt"}, {item: "bone_meal"},
	{item: "flint_and_steel"}, {item: "flint_and_steel", front: "tnt"}, {item: "flint_and_steel", front: "campfire[lit=false]=campfire [\"extinguished\"=true]"},
	{item: "shears", mob: "sheep"}, {item: "shears", front: "beehive[honey_level=5]=beehive [\"honey_level\"=5]"}, {item: "shears"},
	{item: "cow_spawn_egg"}, {item: "armor_stand"}, {item: "minecart", front: "rail"}, {item: "minecart"}, {item: "chest_minecart", front: "rail"},
	{item: "oak_boat", front: "water"}, {item: "oak_boat"}, {item: "honeycomb", front: "copper_block"}, {item: "iron_axe", front: "exposed_copper"},
	{item: "shulker_box=undyed_shulker_box"}, {item: "carved_pumpkin"}, {item: "skeleton_skull"}, {item: "iron_helmet"},
	{item: "saddle", mob: "horse"}, {item: "glowstone", front: "respawn_anchor"}, {item: "potion", front: "dirt", potion: true}, {item: "brush", mob: "armadillo"},
	{item: "lead"}, {item: "music_disc_13", front: "jukebox"}, {item: "sulfur_cube_bucket"},
}

// poweredCases are the blocks that get power, and lose it again.
var poweredCases = []string{
	"iron_door[facing=north]=iron_door", "iron_trapdoor", "oak_trapdoor=trapdoor", "oak_fence_gate=fence_gate", "copper_door", "copper_trapdoor",
	"bell", "note_block=noteblock", "tnt", "redstone_lamp", "copper_bulb", "powered_rail=golden_rail", "activator_rail",
	"crafter", "hopper", "lectern", "oak_shelf[facing=north]=oak_shelf [\"minecraft:cardinal_direction\"=\"north\"]",
	"piston[facing=up]=piston [\"facing_direction\"=1]", "sticky_piston[facing=up]=sticky_piston [\"facing_direction\"=1]",
	"dragon_head", "big_dripleaf", "command_block", "creaking_heart",
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "devices", What: "dispensers with all kinds of items, and blocks that redstone sets going: what is heard, seen, and becomes of them (run with -only)",
		Measure: true,
		Spot:    [2]int{1500, 900},
		Run: func(e *Env) {
			flint := e.Srv.Kind == "flint"
			a := e.Join("Onlooker")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			e.Place(a, float64(sx)-2.5, float64(sz)+0.5)
			a.Look(-90, 30)
			only := os.Getenv("DEVICE")
			picked := func(name string) bool { return only == "" || strings.Contains(" "+only+" ", " "+name+" ") }
			mine := func(s string) string { // how this server spells it
				java, bedrock, two := cutNames(s)
				if two && !flint {
					return bedrock
				}
				return java
			}
			clean := func() {
				e.Console("fill %d -60 %d %d -57 %d air", sx-1, sz-3, sx+1, sz+3)
				e.Console("fill %d -61 %d %d -61 %d grass_block", sx-1, sz-3, sx+1, sz+3)
				e.Console("kill @e[type=!player]")
				e.Console("kill @e[type=!player]")
				a.Ticks(6)
			}
			// The dispenser at z+1 faces north; its power comes from behind.
			for _, t := range firedCases {
				if !picked(strings.Split(t.item, "=")[0]) {
					continue
				}
				from := "dispenser"
				if t.from != "" {
					from = t.from
				}
				what := from + ", " + strings.Split(t.item, "=")[0]
				if t.front != "" {
					what += " at " + strings.FieldsFunc(t.front, func(r rune) bool { return r == '[' || r == '=' })[0]
				}
				if t.mob != "" {
					what += " at " + t.mob
				}
				e.Phase("set up " + what)
				clean()
				if t.floor != "" {
					e.Console("setblock %d -61 %d %s", sx, sz, t.floor)
				}
				if t.front != "" {
					e.Console("setblock %d -60 %d %s", sx, sz, mine(t.front))
				}
				if flint {
					e.Console("setblock %d -60 %d %s[facing=north]", sx, sz+1, from)
				} else {
					e.Console("setblock %d -60 %d %s [\"facing_direction\"=2]", sx, sz+1, from)
				}
				if t.item != "nothing" {
					if flint {
						item := mine(t.item)
						if t.potion {
							item += "[potion_contents=water]"
						}
						e.Console("item replace block %d -60 %d container.0 with %s 1", sx, sz+1, item)
					} else {
						e.Console("replaceitem block %d -60 %d slot.container 0 %s 1", sx, sz+1, mine(t.item))
					}
				}
				if t.mob != "" {
					if flint {
						e.Console("summon %s %d.5 -60 %d.5 {NoAI:1b}", t.mob, sx, sz)
					} else {
						e.Console("summon %s %d.5 -60 %d.5", t.mob, sx, sz)
					}
				}
				a.Ticks(12)
				times := 1
				if t.twice {
					times = 2
				}
				for i := range times {
					mark := a.seq()
					name := what
					if i > 0 {
						name += " again"
					}
					e.Phase(name)
					e.Console("setblock %d -60 %d redstone_block", sx, sz+2)
					a.Ticks(14)
					e.Check(name, true, "%s", a.saidOf(mark, 0, nil))
					e.Check(name+", blocks", true, "%s", a.madeOf(mark, protocol.BlockPos{sx, -60, sz}))
					e.Console("setblock %d -60 %d air", sx, sz+2)
					a.Ticks(6)
				}
			}
			for _, s := range poweredCases {
				java, _, _ := cutNames(s)
				name, _, _ := strings.Cut(java, "[")
				if !picked(name) {
					continue
				}
				e.Phase("set up " + name)
				clean()
				e.Console("setblock %d -60 %d %s", sx, sz, mine(s))
				a.Ticks(12)
				for _, power := range []string{"redstone_block", "air"} {
					what := fmt.Sprintf("%s, %s", name, map[string]string{"air": "off", "redstone_block": "on"}[power])
					e.Phase(what)
					mark := a.seq()
					e.Console("setblock %d -60 %d %s", sx, sz+1, power)
					a.Ticks(14)
					e.Check(what, true, "%s", a.saidOf(mark, 0, nil))
					e.Check(what+", blocks", true, "%s", a.madeOf(mark, protocol.BlockPos{sx, -60, sz}))
				}
			}
			clean()
		},
	})
}

// cutNames parts "java=bedrock"; an "=" inside brackets belongs to the block's states.
func cutNames(s string) (java, bedrock string, two bool) {
	depth := 0
	for i, r := range s {
		switch {
		case r == '[':
			depth++
		case r == ']':
			depth--
		case r == '=' && depth == 0:
			return s[:i], s[i+1:], true
		}
	}
	return s, s, false
}
