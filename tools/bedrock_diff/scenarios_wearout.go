package main

import "github.com/sandertv/gophertunnel/minecraft/protocol"

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "wearout", What: "things that break in the hand: a shovel on dirt and a sword on a pig, and what others hear of it",
		Packets: []string{"LevelSoundEvent", "PlaySound", "LevelEvent", "ActorEvent", "InventorySlot", "MobEquipment"},
		Spot:    [2]int{760, 300},
		Run: func(e *Env) {
			c := e.Join("Worker")
			w := e.Join("Watcher")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Place(c, float64(x)+0.5, float64(z)+0.5)
			e.Place(w, float64(x)+3.5, float64(z)+0.5)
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
			c.breakBlock(protocol.BlockPos{int32(x), -61, int32(z) + 2}, 1, 0.6/6*1.5)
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
			c.Attack(pig)
			c.Ticks(20)
			gone("iron_sword")
			e.Console("kill @e[type=pig]")
			c.Ticks(10)
		},
	})
}
