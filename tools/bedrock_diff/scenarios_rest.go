package main

// Items that rest after use, and a shield an axe has struck: what the owner's game is told, so
// that it greys them.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "rest", What: "a sword and an axe on a raised shield, a pearl, a wind charge, a horn: how long they rest",
		Packets: []string{"ClientStartItemCooldown"},
		Spot:    [2]int{2360, 300},
		Run: func(e *Env) {
			a := e.Join("Striker")
			v := e.Join("Target")
			e.Cmd("gamerule pvp true")
			e.Cmd("gamerule naturalregeneration false")
			e.Cmd("gamerule natural_health_regeneration false")
			d := &duel{e: e, a: a, v: v, x: float64(e.Scn.Spot[0]) + 0.5, z: float64(e.Scn.Spot[1]) + 0.5}
			d.reset(2)
			a.Ticks(70) // join protection
			a.State(func() {
				for id, en := range a.Ents {
					if en.Type == "minecraft:player" {
						d.vid = id
					}
				}
			})
			// (Of the last one of a stack Mojang's server doesn't say that it rests.)
			hold := func(c *Client, item string, count int) {
				e.Cmd("clear %s", c.Name)
				c.Ticks(4)
				e.Cmd("give %s %s %d", c.Name, item, count)
				c.WaitFor(40, func() bool { return c.has("minecraft:"+item) >= 0 })
				slot := 0
				c.State(func() { slot = max(c.has("minecraft:"+item), 0) })
				c.selectSlot(slot)
				c.Ticks(4)
			}
			hold(v, "shield", 1)
			for _, weapon := range []string{"iron_sword", "iron_axe"} {
				d.arm(weapon)
				d.reset(2)
				v.Hold(Controls{Sneak: true})
				v.Ticks(15)
				e.Phase(map[string]string{"iron_sword": "a sword", "iron_axe": "an axe"}[weapon] + " on the shield")
				h := d.hit(12)
				d.note("the blow", "%v", h)
				v.Hold(Controls{})
				v.Ticks(20)
			}
			for _, item := range []string{"ender_pearl", "wind_charge", "goat_horn"} {
				count := 4
				if item == "goat_horn" {
					count = 1
				}
				e.Phase("set up " + item)
				d.reset(6)
				hold(v, item, count)
				v.Look(0, -60)
				v.Ticks(12)
				e.Phase(item)
				v.useHeld(false)
				v.Ticks(15) // (a horn blown for 20 ticks is told a second time)
			}
		},
	})
}
