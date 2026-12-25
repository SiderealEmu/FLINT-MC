package main

import (
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "modes", What: "a player becomes a spectator, an adventurer, a creative player: what they may do and what others see (run with -only)",
		Measure: true, Spot: [2]int{3800, 900},
		Run: func(e *Env) {
			o, c := e.Join("Onlooker"), e.Join("Moder")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Console("gamemode survival %s", o.Name)
			e.Console("gamemode survival %s", c.Name)
			e.Place(o, float64(x)+3.5, float64(z)+0.5)
			e.Place(c, float64(x)+0.5, float64(z)+0.5)
			c.Look(0, 45)
			floor := protocol.BlockPos{int32(x), -61, int32(z + 2)}
			top := protocol.BlockPos{int32(x), -60, int32(z + 2)}
			mode := func(m string) {
				e.Phase("to " + m)
				e.Console("gamemode %s %s", m, c.Name)
				c.Ticks(15)
			}
			deeds := func(m string) {
				e.Console("setblock %d -60 %d air", x, z+2)
				e.Console("clear %s", c.Name)
				e.Console("give %s stone 3", c.Name)
				c.WaitFor(20, func() bool { return c.has("minecraft:stone") >= 0 })
				c.selectSlot(0)
				c.Ticks(3)
				e.Phase(m + " places")
				c.useBlock(floor, 1, [3]float32{0.5, 1, 0.5})
				c.Ticks(10)
				e.Phase(m + ", get a chest")
				e.Console("setblock %d -60 %d chest", x, z+2)
				c.Ticks(10)
				e.Phase(m + " opens a chest")
				c.useBlock(top, 1, [3]float32{0.5, 0.8, 0.5})
				c.Ticks(15)
				c.Send(&packet.ContainerClose{WindowID: 0xff, ContainerType: 0xff})
				c.Ticks(5)
				e.Phase(m + ", get a button")
				e.Console("setblock %d -60 %d stone", x, z+2)
				c.Ticks(10)
				e.Phase(m + " breaks")
				c.predictBreak(top, 1)
				c.Ticks(12)
				e.Phase(m + " is hurt")
				e.Console("damage %s 3", c.Name)
				c.Ticks(12)
				e.Phase(m + " burns")
				e.Console("setblock %d -60 %d fire", x, z)
				c.Ticks(30)
				e.Console("setblock %d -60 %d air", x, z)
				e.Console("effect %s clear", c.Name)
			}
			for _, m := range []string{"adventure", "spectator", "creative", "survival"} {
				mode(m)
				deeds(m)
			}
			mode("spectator")
			e.Phase("an item for a spectator")
			e.Console("give %s apple", c.Name)
			c.Ticks(15)
			mode("adventure")
			mode("creative")
			mode("spectator")
			mode("survival")
		},
	})
}
