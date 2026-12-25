package main

import (
	"fmt"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "lids", What: "how long after a glance into a chest, an ender chest, a barrel or a shulker box it is heard closing (run with -only)",
		Measure: true, Spot: [2]int{3900, 900},
		Run: func(e *Env) {
			c := e.Join("Peeker")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Console("gamemode survival %s", c.Name)
			e.Place(c, float64(x)+0.5, float64(z)+0.5)
			c.Look(0, 45)
			at := protocol.BlockPos{int32(x), -60, int32(z + 2)}
			look := func() { c.useBlock(at, 1, [3]float32{0.5, 0.8, 0.5}) }
			shut := func() { c.Send(&packet.ContainerClose{WindowID: 0xff, ContainerType: 0xff}) }
			box := "undyed_shulker_box"
			if e.Srv.Kind == "flint" {
				box = "shulker_box"
			}
			for _, b := range []string{"chest", "ender_chest", "barrel", box} {
				e.Phase("get " + b)
				e.Console("setblock %d -60 %d %s", x, z+2, b)
				c.Ticks(12)
				for _, n := range []int{2, 4, 6, 8, 12, 20} {
					e.Phase(fmt.Sprintf("%s for %d ticks", b, n))
					look()
					c.Ticks(n)
					shut()
					c.Ticks(25)
				}
				e.Phase(b + " opened again meanwhile")
				look()
				c.Ticks(15)
				shut()
				c.Ticks(4)
				look()
				c.Ticks(15)
				shut()
				c.Ticks(25)
				e.Phase(b + " taken away while it closes")
				look()
				c.Ticks(15)
				shut()
				c.Ticks(2)
				e.Console("setblock %d -60 %d air", x, z+2)
				c.Ticks(20)
			}
		},
	})
}
