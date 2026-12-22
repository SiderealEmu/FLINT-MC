package main

import (
	"github.com/sandertv/gophertunnel/minecraft/protocol"
)

// Copper golems as blocks: a statue that is posed, waxed, scraped and woken, and a golem
// built from a pumpkin on copper.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "golemstatue", What: "a copper golem statue posed, waxed, scraped and woken, and a copper golem built", Measure: true,
		Packets: []string{"LevelSoundEvent", "PlaySound", "LevelEvent", "BlockActorData", "UpdateBlock", "AddActor"},
		Spot:    [2]int{2300, 600},
		Run: func(e *Env) {
			c := e.Join("Statuary")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Place(c, float64(sx)+0.5, float64(sz)+0.5)
			c.Look(0, 0)
			hold := func(item string) bool {
				e.Console("clear %s", c.Name)
				c.Ticks(6)
				if item == "" {
					return true
				}
				e.Console("give %s %s", c.Name, item)
				if !c.WaitFor(40, func() bool { return c.has("minecraft:"+item) >= 0 }) {
					e.Check(item+" arrives", false, "")
					return false
				}
				slot := 0
				c.State(func() { slot = c.has("minecraft:" + item) })
				c.selectSlot(slot)
				c.Ticks(8)
				return true
			}
			at := protocol.BlockPos{int32(sx), -60, int32(sz + 2)}
			click := func(phase, item string) {
				e.Phase("set up " + phase)
				if hold(item) {
					e.Phase(phase)
					c.useBlock(at, 2, [3]float32{0.5, 0.5, 0.3})
					c.Ticks(15)
				}
			}
			e.Phase("a statue appears")
			if e.Srv.Kind == "flint" {
				e.Console("setblock %d %d %d copper_golem_statue[facing=north]", at[0], at[1], at[2])
			} else {
				e.Console(`setblock %d %d %d copper_golem_statue ["minecraft:cardinal_direction"="north"]`, at[0], at[1], at[2])
			}
			c.Ticks(10)
			click("pose it", "")
			click("pose it again", "")
			click("wax it", "honeycomb")
			click("scrape the wax", "iron_axe")
			click("wake it", "iron_axe")
			c.Ticks(10)
			e.Console("kill @e[type=copper_golem]")
			e.Phase("set up a body")
			e.Console("setblock %d %d %d exposed_copper", at[0], at[1], at[2])
			c.Ticks(5)
			if hold("carved_pumpkin") {
				e.Phase("build a golem")
				c.useBlock(at, 1, [3]float32{0.5, 1, 0.5})
				c.Ticks(20)
			}
			e.Phase("clean up")
			e.Console("kill @e[type=copper_golem]")
			e.Console("setblock %d %d %d air", at[0], at[1], at[2])
			c.Ticks(5)
		},
	})
}
