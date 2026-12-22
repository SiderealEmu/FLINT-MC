package main

import "fmt"

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "dive", What: "a player falls into a pool from different heights and comes up again: the splash and the sounds of going under, for itself and for another",
		Packets: []string{"LevelSoundEvent", "PlaySound", "ActorEvent", "LevelEvent"},
		Spot:    [2]int{0, 2700},
		Run: func(e *Env) {
			c, w := e.Join("Diver"), e.Join("Shore")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			fx, fz := float64(x)+0.5, float64(z)+0.5
			e.Place(c, fx, fz)
			e.Place(w, fx, fz+4)
			c.Ticks(70) // Java's protection after joining, and the land there
			// A pool above the ground, two deep.
			e.Console("fill %d -60 %d %d -59 %d stone", x+4, z-3, x+10, z+3)
			e.Console("fill %d -60 %d %d -59 %d water", x+5, z-2, x+9, z+2)
			c.Ticks(10)
			for _, h := range []int{0, 1, 3, 6, 12} {
				e.Phase(fmt.Sprintf("dive %d", h))
				e.Console("tp Diver %d.5 %d %.1f", x+7, -57+h, fz)
				c.Ticks(60)
				e.Phase("out")
				e.Console("tp Diver %.1f -60 %.1f", fx, fz)
				c.Ticks(20)
			}
		},
	})
}
