package main

import "github.com/sandertv/gophertunnel/minecraft/protocol"

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "wearout", What: "things that break in the hand: a shovel on dirt and a sword on a pig, and what others hear of it",
		Packets: []string{"LevelSoundEvent", "PlaySound", "LevelEvent", "ActorEvent", "MobEquipment"},
		Spot:    [2]int{760, 300},
		Run: func(e *Env) {
			c := e.Join("Worker")
			w := e.Join("Watcher")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Place(c, float64(x)+0.5, float64(z)+0.5)
			e.Place(w, float64(x)+3.5, float64(z)+0.5)
			// The script may be played a second time in the same world.
			ground := protocol.BlockPos{int32(x), -61, int32(z) + 2}
			e.Console("setblock %d %d %d grass_block", ground[0], ground[1], ground[2])
			e.Console("clear %s", c.Name)
			c.Ticks(40)
			hold := func(name string, damage int) bool {
				if e.Srv.Kind == "flint" {
					e.Console("give %s %s[damage=%d]", c.Name, name, damage)
				} else {
					// Mojang's tools last one use longer than Java's (a damage of 250 is still whole).
					e.Console("give %s %s 1 %d", c.Name, name, damage+1)
				}
				c.WaitFor(40, func() bool { return c.has("minecraft:"+name) >= 0 })
				slot := -1
				c.State(func() { slot = c.has("minecraft:" + name) })
				e.Check("got "+name, slot >= 0, "it was not given")
				if slot < 0 {
					return false
				}
				c.selectSlot(slot)
				c.Ticks(10)
				return true
			}
			e.Phase("shovel")
			if !hold("iron_shovel", 249) {
				return
			}
			c.breakBlock(ground, 1, 0.6/6)
			c.Ticks(20)
			gone := func(name string) {
				ok := false
				c.State(func() { ok = c.has("minecraft:"+name) < 0 })
				e.Check(name+" broke", ok, "it is still there")
			}
			gone("iron_shovel")
			e.Phase("sword")
			if !hold("iron_sword", 249) {
				return
			}
			e.Console("summon pig %d.5 -60 %d.5", x, z+2)
			c.Ticks(20)
			pig := e.entity(c, "pig")
			// (A pig on the move can be out of reach.)
			for i := 0; i < 4; i++ {
				broken := false
				c.State(func() { broken = c.has("minecraft:iron_sword") < 0 })
				if broken {
					break
				}
				c.Attack(pig)
				c.Ticks(20)
			}
			gone("iron_sword")
		},
	})
	scenarios = append(scenarios, &Scenario{
		Name: "watchdig", What: "someone else digs: the cracks, the splinters and the knocking a bystander gets",
		Packets: []string{"LevelSoundEvent", "LevelEvent"},
		Spot:    [2]int{780, 300},
		Run: func(e *Env) {
			c := e.Join("Digger")
			w := e.Join("Watcher")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Place(c, float64(x)+0.5, float64(z)+0.5)
			e.Place(w, float64(x)+3.5, float64(z)+0.5)
			ground := protocol.BlockPos{int32(x), -61, int32(z) + 2}
			e.Console("setblock %d %d %d grass_block", ground[0], ground[1], ground[2])
			c.Ticks(40)
			e.Phase("dig")
			c.breakBlock(ground, 1, 0.6)
			c.Ticks(20)
			// One given up half way.
			e.Phase("stop")
			wall := protocol.BlockPos{int32(x) + 1, -61, int32(z) + 2}
			c.QueueBlockAction(protocol.PlayerActionStartBreak, wall, 1)
			c.Ticks(1)
			for i := 0; i < 9; i++ {
				c.QueueBlockAction(protocol.PlayerActionCrackBreak, wall, 1)
				c.Ticks(1)
			}
			c.QueueBlockAction(protocol.PlayerActionAbortBreak, wall, 1)
			c.Ticks(20)
		},
	})
}
