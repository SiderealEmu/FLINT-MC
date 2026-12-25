package main

import "fmt"

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "farblast", What: "from how far away an explosion, a thunderbolt, a breaking block and an anvil are told (run with -only)",
		Measure: true, Spot: [2]int{5000, 900},
		Run: func(e *Env) {
			c := e.Join("Watcher")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Console("gamemode creative %s", c.Name)
			e.Console("gamerule mobgriefing false")
			e.Place(c, float64(x)+0.5, float64(z)+0.5)
			c.Ticks(60)
			for _, d := range []int{10, 20, 40, 60, 75, 90, 110, 130, 150} {
				e.Phase(fmt.Sprintf("%d blocks: blast", d))
				if e.Srv.Kind == "bds" {
					e.Console("summon ender_crystal %d -60 %d", x+d, z)
					c.Ticks(3)
					e.Console("damage @e[type=ender_crystal] 5")
				} else {
					e.Console("summon tnt %d -60 %d {fuse:1}", x+d, z)
				}
				c.Ticks(10)
				e.Phase(fmt.Sprintf("%d blocks: lightning", d))
				e.Console("summon lightning_bolt %d -60 %d", x+d, z)
				c.Ticks(15)
				e.Phase(fmt.Sprintf("%d blocks: block", d))
				e.Console("setblock %d -60 %d stone", x+d, z)
				c.Ticks(4)
				e.Console("setblock %d -60 %d air destroy", x+d, z)
				c.Ticks(6)
			}
		},
	})
}
