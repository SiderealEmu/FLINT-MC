package main

import (
	"fmt"
	"os"
	"regexp"
	"slices"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
)

// Things that happen by themselves: something falls and lands, water meets lava, a shot hits a
// block, a mob dies or changes. A player stands by.

// eventCase sets a scene and starts something. In the lines X and Z stand for the middle of the
// scene. `bedrock` and `bthen` are the lines for Mojang's server where its words differ.
type eventCase struct {
	name          string
	java, bedrock []string // the scene; an empty bedrock is the same as java
	then, bthen   []string // what starts it
	ticks         int
}

// shot is something shot north at the block in the middle.
func shot(what, bwhat, block, bblock string, first ...string) eventCase {
	return eventCase{
		name:    what + " at " + strings.FieldsFunc(block, func(r rune) bool { return r == '[' || r == ' ' })[0],
		java:    append(slices.Clone(first), "setblock X -60 Z "+block),
		bedrock: append(slices.Clone(first), "setblock X -60 Z "+bblock),
		then:    []string{"setblock X -60 Z+4 dispenser[facing=north]", "item replace block X -60 Z+4 container.0 with " + what, "setblock X -60 Z+5 redstone_block"},
		bthen:   []string{`setblock X -60 Z+4 dispenser ["facing_direction"=2]`, "replaceitem block X -60 Z+4 slot.container 0 " + bwhat, "setblock X -60 Z+5 redstone_block"},
		ticks:   24,
	}
}

func same(name string, ticks int, scene, then []string) eventCase {
	return eventCase{name: name, java: scene, then: then, ticks: ticks}
}

var eventCases = []eventCase{
	same("anvil falls", 20, nil, []string{"setblock X -57 Z anvil"}),
	same("sand falls", 20, nil, []string{"setblock X -57 Z sand"}),
	same("sand falls on a torch", 20, []string{"setblock X -60 Z torch"}, []string{"setblock X -57 Z sand"}),
	same("concrete powder in water", 20, []string{"setblock X -60 Z water"}, []string{"setblock X -57 Z red_concrete_powder"}),
	same("water on lava", 20, []string{"setblock X -60 Z lava"}, []string{"setblock X -60 Z+1 water"}),
	same("lava on water", 40, []string{"setblock X -60 Z water"}, []string{"setblock X -59 Z lava"}),
	same("sponge", 10, []string{"setblock X -60 Z water"}, []string{"setblock X -60 Z+1 sponge"}),
	same("lightning", 20, nil, []string{"summon lightning_bolt X -60 Z"}),
	{name: "lightning on a rod", java: []string{"setblock X -60 Z lightning_rod"}, then: []string{"summon lightning_bolt X -59 Z"}, ticks: 20},
	{name: "lightning on copper", java: []string{"setblock X -60 Z oxidized_copper"}, then: []string{"summon lightning_bolt X -59 Z"}, ticks: 20},
	same("tnt", 100, nil, []string{"setblock X -60 Z tnt", "setblock X -60 Z+1 redstone_block"}),
	{name: "creeper", then: []string{"summon creeper X -60 Z {ignited:1b}"}, bthen: []string{"summon creeper X -60 Z 0 0 minecraft:start_exploding_forced"}, ticks: 45},
	{name: "crystal", java: []string{"summon end_crystal X -60 Z"}, bedrock: []string{"summon ender_crystal X -60 Z"}, then: []string{"damage @e[type=end_crystal,limit=1] 5"}, bthen: []string{"damage @e[type=ender_crystal,c=1] 5 entity_attack"}, ticks: 10},
	same("water on fire", 20, []string{"setblock X -61 Z netherrack", "setblock X -60 Z fire"}, []string{"setblock X -60 Z+1 water"}),
	{name: "campfire in water", java: []string{"setblock X -60 Z campfire"}, then: []string{"setblock X -59 Z water"}, ticks: 20},
	same("cactus breaks", 20, []string{"setblock X -61 Z sand", "setblock X -60 Z cactus"}, []string{"setblock X -60 Z+1 stone"}),
	same("sugar cane loses its ground", 20, []string{"setblock X -61 Z dirt", "setblock X -61 Z+1 water", "setblock X -60 Z " + "sugar_cane"}, []string{"setblock X -61 Z air"}),
	same("torch loses its ground", 10, []string{"setblock X -60 Z stone", "setblock X -59 Z torch"}, []string{"setblock X -60 Z air"}),
	same("a chest is destroyed", 10, []string{"setblock X -60 Z chest"}, []string{"setblock X -60 Z air destroy"}),
	same("glass is destroyed", 10, []string{"setblock X -60 Z glass"}, []string{"setblock X -60 Z air destroy"}),
	same("ice is destroyed", 10, []string{"setblock X -60 Z ice"}, []string{"setblock X -60 Z air destroy"}),
	same("scaffolding falls", 40, []string{"setblock X -60 Z stone", "setblock X -59 Z scaffolding"}, []string{"setblock X -60 Z air"}),
	same("bamboo loses its ground", 10, []string{"setblock X -61 Z dirt", "setblock X -60 Z bamboo", "setblock X -59 Z bamboo"}, []string{"setblock X -61 Z air"}),
	{name: "dripstone falls", java: []string{"setblock X -57 Z stone", "setblock X -58 Z pointed_dripstone[vertical_direction=down]"}, bedrock: []string{"setblock X -57 Z stone", `setblock X -58 Z pointed_dripstone ["hanging"=true]`}, then: []string{"setblock X -57 Z air"}, ticks: 30},
	{name: "icicle falls", java: []string{"setblock X -57 Z packed_ice", "setblock X -58 Z icicle[vertical_direction=down]"}, bedrock: []string{"setblock X -57 Z packed_ice", `setblock X -58 Z icicle ["hanging"=true]`}, then: []string{"setblock X -57 Z air"}, ticks: 30},
	{name: "sulfur spike falls", java: []string{"setblock X -57 Z stone", "setblock X -58 Z sulfur_spike[vertical_direction=down]"}, bedrock: []string{"setblock X -57 Z stone", `setblock X -58 Z sulfur_spike ["hanging"=true]`}, then: []string{"setblock X -57 Z air"}, ticks: 30},
	same("gravel falls on a slab", 20, []string{"setblock X -60 Z stone_slab"}, []string{"setblock X -57 Z gravel"}),
	same("anvil falls on a torch", 20, []string{"setblock X -60 Z torch"}, []string{"setblock X -57 Z anvil"}),
	same("suspicious sand falls", 20, nil, []string{"setblock X -57 Z suspicious_sand"}),
	same("sand falls on sand", 20, nil, []string{"setblock X -57 Z sand", "setblock X -56 Z sand", "setblock X -55 Z sand"}),
	{name: "wither skull", then: []string{"summon wither_skull X -58 Z {Motion:[0.0,-1.0,0.0]}"}, bthen: []string{"summon wither_skull X -58 Z"}, ticks: 20},
	{name: "cow dies", java: []string{"summon cow X -60 Z {NoAI:1b}"}, bedrock: []string{"summon cow X -60 Z"}, then: []string{"kill @e[type=cow]"}, ticks: 30},
	{name: "slime dies", java: []string{"summon slime X -60 Z {Size:1}"}, bedrock: []string{"summon slime X -60 Z 0 0 minecraft:spawn_medium"}, then: []string{"kill @e[type=slime]"}, ticks: 40},
	{name: "pig hurt", java: []string{"summon pig X -60 Z {NoAI:1b}"}, bedrock: []string{"summon pig X -60 Z"}, then: []string{"damage @e[type=pig,limit=1] 2"}, bthen: []string{"damage @e[type=pig,c=1] 2"}, ticks: 14},
	{name: "pig struck by lightning", java: []string{"summon pig X -60 Z"}, then: []string{"summon lightning_bolt X -60 Z"}, ticks: 20},
	{name: "villager struck by lightning", java: []string{"summon villager X -60 Z"}, bedrock: []string{"summon villager_v2 X -60 Z"}, then: []string{"summon lightning_bolt X -60 Z"}, ticks: 20},
	{name: "wither", then: []string{"summon wither X -60 Z"}, ticks: 10},
	{name: "warden", then: []string{"summon warden X -60 Z"}, ticks: 10},
	{name: "evoker fangs", then: []string{"summon evoker_fangs X -60 Z"}, bthen: []string{"summon evocation_fang X -60 Z"}, ticks: 30},
	same("experience", 10, nil, []string{"summon experience_bottle X -58 Z"}),
	same("bell by redstone", 10, []string{"setblock X -60 Z stone", "setblock X -59 Z bell"}, []string{"setblock X -59 Z+1 redstone_block"}),
	{name: "sculk sensor", java: []string{"setblock X -60 Z sculk_sensor"}, then: []string{"setblock X -60 Z+2 stone", "setblock X -60 Z+2 air destroy"}, ticks: 50},
	{name: "sculk shrieker", java: []string{"setblock X -60 Z sculk_sensor", "setblock X -60 Z-1 sculk_shrieker"}, then: []string{"setblock X -60 Z+2 stone", "setblock X -60 Z+2 air destroy"}, ticks: 50},
	{name: "conduit", then: []string{"setblock X -60 Z conduit"}, ticks: 10},
	{name: "dragon breath", then: []string{"summon dragon_fireball X -59 Z"}, ticks: 30},
	shot("arrow", "arrow", "target", "target"),
	shot("arrow", "arrow", "bell", `bell`),
	shot("arrow", "arrow", "decorated_pot", "decorated_pot"),
	shot("arrow", "arrow", "chorus_flower", "chorus_flower", "setblock X -61 Z end_stone"),
	shot("arrow", "arrow", "tnt", "tnt"),
	shot("arrow", "arrow", "amethyst_block", "amethyst_block"),
	shot("arrow", "arrow", "note_block", "noteblock"),
	shot("arrow", "arrow", "water", "water"),
	shot("arrow", "arrow", "slime_block", "slime"),
	shot("arrow", "arrow", "honey_block", "honey_block"),
	shot("snowball", "snowball", "target", "target"),
	shot("snowball", "snowball", "water", "water"),
	shot("fire_charge", "fire_charge", "tnt", "tnt"),
	shot("fire_charge", "fire_charge", "candle", "candle"),
	shot("fire_charge", "fire_charge", "campfire[lit=false]", `campfire ["extinguished"=true]`),
	shot("wind_charge", "wind_charge", "candle[lit=true]", `candle ["lit"=true]`),
	shot("wind_charge", "wind_charge", "oak_button[face=wall,facing=south]", `wooden_button ["facing_direction"=3]`),
	shot("wind_charge", "wind_charge", "bell", "bell"),
	shot("splash_potion[potion_contents=water]", "splash_potion", "campfire", "campfire"),
	shot("splash_potion[potion_contents=water]", "splash_potion", "fire", "fire"),
	shot("splash_potion[potion_contents=water]", "splash_potion", "candle[lit=true]", `candle ["lit"=true]`),
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "events", What: "things fall, burn, break, meet and are shot at: what a player hears and sees (run with -only; EVENT='anvil|sand' picks some)",
		Measure: true,
		Spot:    [2]int{1900, 900},
		Run: func(e *Env) {
			flint := e.Srv.Kind == "flint"
			a := e.Join("Onlooker")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			e.Console("gamemode creative Onlooker")
			e.Console("time set 1000")
			e.Place(a, float64(sx)-6.5, float64(sz)+0.5)
			a.Look(-90, 20)
			fill := func(line string) string {
				var out []string
				for _, w := range strings.Fields(line) {
					var d int32
					switch {
					case w == "X":
						w = fmt.Sprint(sx)
						if strings.HasPrefix(line, "summon") {
							w += ".5"
						}
					case strings.HasPrefix(w, "X+") || strings.HasPrefix(w, "X-"): // (from the block's corner, as it is)
						if _, err := fmt.Sscanf(w[1:], "%d", &d); err == nil && !strings.Contains(w, ".") {
							w = fmt.Sprint(sx + d)
							break
						}
						var off float64
						fmt.Sscanf(w[1:], "%f", &off)
						w = fmt.Sprintf("%.2f", float64(sx)+off)
					case w == "Z" || strings.HasPrefix(w, "Z+") || strings.HasPrefix(w, "Z-"):
						fmt.Sscanf(w[1:], "%d", &d)
						w = fmt.Sprint(sz + d)
						if strings.HasPrefix(line, "summon") {
							w += ".5"
						}
					}
					out = append(out, w)
				}
				return strings.Join(out, " ")
			}
			only := os.Getenv("EVENT")
			for i, t := range eventCases {
				if only != "" && !regexp.MustCompile(only).MatchString(t.name) {
					continue
				}
				what := fmt.Sprintf("%d. %s", i+1, t.name)
				scene, then := t.java, t.then
				if !flint && t.bedrock != nil {
					scene = t.bedrock
				}
				if !flint && t.bthen != nil {
					then = t.bthen
				}
				e.Phase("set up " + what)
				e.Console("fill %d -60 %d %d -55 %d air", sx-4, sz-6, sx+4, sz+6)
				e.Console("fill %d -63 %d %d -62 %d dirt", sx-6, sz-7, sx+6, sz+7)
				e.Console("fill %d -61 %d %d -61 %d grass_block", sx-6, sz-7, sx+6, sz+7)
				e.Console("kill @e[type=!player]")
				a.Ticks(24)
				e.Console("kill @e[type=!player]")
				a.Ticks(4)
				for _, line := range scene {
					e.Console("%s", fill(line))
				}
				a.Ticks(20)
				mark := a.seq()
				e.Phase(what)
				for _, line := range then {
					e.Console("%s", fill(line))
				}
				a.Ticks(t.ticks)
				e.Check(what, true, "%s", a.saidOf(mark, 0, nil))
				e.Check(what+", blocks", true, "%s", a.madeOf(mark, protocol.BlockPos{sx, -60, sz}))
			}
			e.Console("kill @e[type=!player]")
			e.Console("fill %d -60 %d %d -55 %d air", sx-4, sz-6, sx+4, sz+6)
		},
	})
}
