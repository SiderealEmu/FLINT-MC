package main

import (
	"fmt"
	"sort"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "effectends",
		What:    "cows that die infested, oozing, weaving and wind charged, and what comes out of them",
		Spot:    [2]int{2500, 300},
		Measure: true,
		Run: func(e *Env) {
			c := e.Join("Watcher")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Cmd("gamerule domobspawning false")
			e.Cmd("kill @e[type=!player]")
			e.Place(c, x, z)
			c.Look(0, 20)
			c.Ticks(70)
			seen := func(what string, from int) {
				var spawned []string
				for _, r := range c.Records()[from:] {
					if pk, ok := r.Pk.(*packet.AddActor); ok && r.FromServer {
						spawned = append(spawned, fmt.Sprintf("%s y%.2f v%.2f,%.2f,%.2f", pk.EntityType, pk.Position[1]+60, pk.Velocity[0], pk.Velocity[1], pk.Velocity[2]))
					}
				}
				sort.Strings(spawned)
				e.Check(what, true, "%v spawned %v", enchantSeen(c, from), spawned)
			}
			cow := "@e[type=cow,c=1]"
			if e.Srv.Kind == "flint" {
				cow = "@e[type=cow,limit=1]" // Java's spelling
			}
			for _, effect := range []string{"infested", "oozing", "weaving", "wind_charged"} {
				e.Cmd("summon cow %d -60 %d", sx, sz+5)
				c.Ticks(10)
				e.Cmd("effect %s %s 100 0", cow, effect)
				c.Ticks(10)
				e.Phase(effect)
				from := c.seq()
				if effect == "infested" {
					for i := 0; i < 40; i++ {
						e.Cmd("effect %s instant_health 1 3", cow)
						e.Cmd("damage %s 1 magic", cow)
						c.Ticks(12)
					}
					seen("infested, hit", from)
					from = c.seq()
				}
				e.Cmd("damage %s 100 magic", cow)
				c.Ticks(15)
				seen(effect+", dying", from)
				from = c.seq()
				c.Ticks(20)
				seen(effect+", gone", from)
				e.Cmd("kill @e[type=!player]")
				c.Ticks(30)
			}
		},
	})
}
