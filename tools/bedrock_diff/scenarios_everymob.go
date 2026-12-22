package main

import (
	"math"
	"strings"
)

// everyMob lists every living kind of mob as Java and Bedrock call it, with the data that makes
// a Java one a baby ("" where there are no babies on both editions).
var everyMob = []struct{ java, bedrock, baby string }{
	{"allay", "", ""}, {"armadillo", "", "Age:-24000"}, {"axolotl", "", "Age:-24000"}, {"bat", "", ""}, {"bee", "", "Age:-24000"},
	{"blaze", "", ""}, {"bogged", "", ""}, {"breeze", "", ""}, {"camel", "", "Age:-24000"}, {"camel_husk", "", ""}, {"cat", "", "Age:-24000"},
	{"cave_spider", "", ""}, {"chicken", "", "Age:-24000"}, {"cod", "", ""}, {"copper_golem", "", ""}, {"cow", "", "Age:-24000"},
	{"creaking", "", ""}, {"creeper", "", ""}, {"dolphin", "", "Age:-24000"}, {"donkey", "", "Age:-24000"}, {"drowned", "", "IsBaby:1b"},
	{"elder_guardian", "", ""}, {"enderman", "", ""}, {"endermite", "", ""}, {"evoker", "evocation_illager", ""}, {"fox", "", "Age:-24000"},
	{"frog", "", ""}, {"frostbite", "", ""}, {"ghast", "", ""}, {"happy_ghast", "", "Age:-24000"}, {"glow_squid", "", "Age:-24000"}, {"goat", "", "Age:-24000"},
	{"guardian", "", ""}, {"hoglin", "", "Age:-24000"}, {"horse", "", "Age:-24000"}, {"husk", "", "IsBaby:1b"}, {"iron_golem", "", ""}, {"llama", "", "Age:-24000"},
	{"magma_cube", "", ""}, {"mooshroom", "", "Age:-24000"}, {"mule", "", "Age:-24000"}, {"nautilus", "", "Age:-24000"}, {"ocelot", "", "Age:-24000"},
	{"panda", "", "Age:-24000"}, {"parched", "", ""}, {"parrot", "", ""}, {"phantom", "", ""}, {"pig", "", "Age:-24000"}, {"piglin", "", "IsBaby:1b"},
	{"piglin_brute", "", ""}, {"pillager", "", ""}, {"polar_bear", "", "Age:-24000"}, {"pufferfish", "", ""}, {"rabbit", "", "Age:-24000"},
	{"ravager", "", ""}, {"salmon", "", ""}, {"sheep", "", "Age:-24000"}, {"shulker", "", ""}, {"silverfish", "", ""}, {"skeleton", "", ""},
	{"skeleton_horse", "", "Age:-24000"}, {"slime", "", ""}, {"sniffer", "", "Age:-24000"}, {"snow_golem", "", ""}, {"spider", "", ""}, {"squid", "", "Age:-24000"},
	{"stray", "", ""}, {"strider", "", "Age:-24000"}, {"sulfur_cube", "", ""}, {"tadpole", "", ""}, {"trader_llama", "", "Age:-24000"},
	{"tropical_fish", "tropicalfish", ""}, {"turtle", "", "Age:-24000"}, {"vex", "", ""}, {"villager", "villager_v2", "Age:-24000"}, {"vindicator", "", ""},
	{"wandering_trader", "", ""}, {"warden", "", ""}, {"witch", "", ""}, {"wither", "", ""}, {"wither_skeleton", "", ""}, {"wolf", "", "Age:-24000"},
	{"zoglin", "", "IsBaby:1b"}, {"zombie", "", "IsBaby:1b"}, {"zombie_horse", "", "Age:-24000"}, {"zombie_nautilus", "", ""},
	{"zombie_villager", "zombie_villager_v2", "IsBaby:1b"}, {"zombified_piglin", "zombie_pigman", "IsBaby:1b"},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "everymob", What: "every kind of mob appears, three grown ones and three babies: what the player is sent about each", Spot: [2]int{2400, 0}, Measure: true,
		Run: func(e *Env) {
			c := e.Join("Zoologist")
			x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(c, x, z)
			e.Console("gamemode creative %s", c.Name)
			c.Ticks(10)
			for _, m := range everyMob {
				id := m.bedrock
				if id == "" {
					id = m.java
				}
				for _, baby := range []bool{false, true} {
					if baby && m.baby == "" {
						continue
					}
					phase := id
					if baby {
						phase += " baby"
					}
					e.Phase(phase)
					// (/summon knows villagers by their old name.)
					name := strings.TrimSuffix(id, "_v2")
					before := map[uint64]bool{}
					for k := range c.Ents {
						before[k] = true
					}
					for i := range 3 {
						mx, mz := x+6+float64(i)*3, z+float64(i)*3
						switch {
						case e.Srv.Kind == "bds" && baby:
							e.Srv.Console("summon %s %.1f -60 %.1f 0 0 minecraft:entity_born", name, mx, mz)
						case e.Srv.Kind == "bds":
							e.Srv.Console("summon %s %.1f -60 %.1f", name, mx, mz)
						case baby:
							e.Srv.Console("summon %s %.1f -60 %.1f {%s}", m.java, mx, mz, m.baby)
						default:
							e.Srv.Console("summon %s %.1f -60 %.1f", m.java, mx, mz)
						}
					}
					ok := c.WaitFor(12, func() bool {
						n := 0
						for k, en := range c.Ents {
							if !before[k] && strings.TrimPrefix(en.Type, "minecraft:") == id && math.Abs(float64(en.Pos[0])-x) < 20 {
								n++
							}
						}
						return n >= 3
					})
					if !ok {
						e.Check(phase+" appears", false, "not all three")
					}
					e.Phase("clean")
					e.Srv.Console("kill @e[type=!player]")
					c.Ticks(2)
				}
			}
		},
	})
}
