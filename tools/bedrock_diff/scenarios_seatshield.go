package main

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "seatshield", What: "a Bedrock player holds its shield up while it sits on something, without sneaking",
		Mobs:    []string{"cushion", "minecart", "boat", "pig"},
		Packets: []string{"SetActorLink"},
		Spot:    [2]int{640, 300},
		Measure: true,
		Run: func(e *Env) {
			a := e.Join("Poker")
			v := e.Join("Rider")
			flint := e.Srv.Kind == "flint"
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
			if d.vid == 0 {
				e.Fail("the attacker never saw the victim")
			}
			e.Cmd("give %s iron_sword", a.Name)
			e.Cmd("give %s shield", v.Name)
			a.WaitFor(40, func() bool { return a.has("minecraft:iron_sword") >= 0 })
			v.WaitFor(40, func() bool { return v.has("minecraft:shield") >= 0 })
			var as, vs int
			a.State(func() { as = a.has("minecraft:iron_sword") })
			v.State(func() { vs = v.has("minecraft:shield") })
			a.selectSlot(as)
			v.selectSlot(vs)
			d.reset(2)
			d.note("a hit on a player who stands with a shield", "%v", d.hit(12))
			for _, seat := range [][2]string{{"cushion", "cushion"}, {"minecart", "minecart"}, {"boat", "oak_boat"}, {"pig", "pig"}} {
				e.Phase(seat[0])
				d.reset(2)
				kind := seat[0]
				if flint {
					kind = seat[1]
				}
				e.Console("summon %s %.1f -60 %.1f", kind, d.x, d.z+2)
				v.Ticks(4)
				if flint {
					e.Console("ride %s mount @e[type=%s,limit=1]", v.Name, kind)
				} else {
					e.Console("ride %s start_riding @e[type=%s,c=1] teleport_rider", v.Name, kind)
				}
				v.Ticks(20)
				d.note("a hit on one who sits on a "+seat[0], "%v", d.hit(12))
				a.Ticks(20)
				v.Hold(Controls{Sneak: true})
				if flint {
					e.Console("ride %s dismount", v.Name)
				} else {
					e.Console("ride %s stop_riding", v.Name)
				}
				v.Ticks(4)
				v.Hold(Controls{})
				e.Console("kill @e[type=%s]", kind)
				a.Ticks(10)
				d.reset(2)
				d.note("and once it stands again", "%v", d.hit(12))
			}
		},
	})
}
