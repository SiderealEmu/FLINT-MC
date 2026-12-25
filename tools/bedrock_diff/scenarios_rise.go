package main

import "fmt"

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "rise", What: "/structure load that builds block by block and layer by layer (run with -only)",
		Measure: true, Packets: []string{"UpdateBlock", "UpdateSubChunkBlocks", "LevelSoundEvent", "LevelEvent", "AddActor"},
		Spot: [2]int{3600, 900},
		Run: func(e *Env) {
			c := e.Join("Builder")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Console("gamemode creative %s", c.Name)
			e.Place(c, float64(x)+0.5, float64(z)+0.5)
			e.Console("fill %d -50 %d %d -48 %d stone", x+8, z, x+10, z+1)
			e.Console("setblock %d -48 %d torch", x+8, z)
			c.Ticks(10)
			e.Console("structure save own:rise %d -50 %d %d -48 %d memory", x+8, z, x+10, z+1)
			for i, how := range []string{"block_by_block 2", "layer_by_layer 2", "block_by_block 0", "layer_by_layer 0.3", "block_by_block 0.3", "block_by_block"} {
				for _, turned := range []string{"0_degrees none", "90_degrees x"} {
					e.Console("fill %d -60 %d %d -57 %d air", x+2, z+2, x+5, z+5)
					c.Ticks(10)
					e.Phase(fmt.Sprintf("%d. %s %s", i, how, turned))
					e.Console("structure load own:rise %d -60 %d %s %s", x+2, z+2, turned, how)
					c.Ticks(50)
				}
			}
			e.Phase("two at once")
			e.Console("fill %d -60 %d %d -57 %d air", x+2, z+2, x+5, z+8)
			c.Ticks(10)
			e.Console("structure load own:rise %d -60 %d 0_degrees none block_by_block 2", x+2, z+2)
			e.Console("structure load own:rise %d -60 %d 0_degrees none block_by_block 2", x+2, z+6)
			c.Ticks(60)
		},
	})
}
