package main

import (
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "dragonfight", What: "the End: its dragon flies about, is hurt, dies, leaves a portal, and four crystals bring it back (run with -only)",
		Measure: true, Spot: [2]int{0, 0},
		Run: func(e *Env) {
			o, c := e.Join("Onlooker"), e.Join("Slayer")
			e.Console("gamemode creative %s", o.Name)
			e.Console("gamemode creative %s", c.Name)
			for _, p := range []*Client{c, o} {
				e.in(2, "tp %s 24.5 90 24.5", p.Name)
				p.WaitFor(200, func() bool { return p.Dimension == 2 && p.entering == nil && p.World.Loaded(24, 24) })
			}
			// A place to stand on, and a roof over it.
			e.in(2, "fill 21 80 21 28 80 28 obsidian")
			e.in(2, "fill 21 84 21 28 84 28 obsidian")
			for i, p := range []*Client{c, o} {
				e.in(2, "tp %s %d.5 81 24.5", p.Name, 23+3*i)
			}
			c.Ticks(100)
			e.Phase("it flies about")
			c.Ticks(500)
			dragon := func(what string) {
				if e.Srv.Kind == "bds" {
					e.in(2, "damage @e[type=ender_dragon] %s entity_attack entity %s", what, c.Name)
				} else {
					e.in(2, "damage @e[type=ender_dragon,limit=1] %s player_attack by %s", what, c.Name)
				}
			}
			e.Phase("it is hurt")
			dragon("20")
			c.Ticks(60)
			e.Phase("it dies")
			dragon("1000")
			c.Ticks(460)
			e.Phase("get to the portal")
			// The rim of the portal is three blocks from the middle.
			c.WaitFor(100, func() bool { return c.World.Loaded(0, 0) })
			e.in(2, "gamemode creative %s", c.Name)
			y := 90
			for y > 40 && !c.World.Solid(3, y, 0) {
				y--
			}
			e.Check("there is a portal", y > 40, "%s", c.World.Column(3, 0, y-3, y+3))
			e.Phase("the onlooker leaves")
			e.in(2, "tp %s 1.5 %d 0.5", o.Name, y)
			o.Ticks(60)
			e.Phase("the poem is over")
			o.Send(&packet.ShowCredits{PlayerRuntimeID: o.RuntimeID, StatusType: packet.ShowCreditsStatusEnd})
			home := o.WaitFor(100, func() bool { return o.Dimension == 0 && o.entering == nil })
			e.Check("it is home", home, "dimension %d", o.Dimension)
			e.Phase("get the crystals")
			e.Console("give %s end_crystal 4", c.Name)
			c.WaitFor(20, func() bool { return c.has("minecraft:end_crystal") >= 0 })
			c.selectSlot(c.has("minecraft:end_crystal"))
			// (An orb in the way keeps a crystal out in Java.)
			orb := "xp_orb"
			if e.Srv.Kind == "flint" {
				orb = "experience_orb"
			}
			for _, at := range [][2]int{{3, 0}, {-3, 0}, {0, 3}, {0, -3}} {
				e.in(2, "setblock %d %d %d obsidian", at[0]*2, y, at[1]*2)
				e.in(2, "tp %s %d.5 %d %d.5", c.Name, at[0]*2, y+1, at[1]*2)
				e.in(2, "kill @e[type=%s]", orb)
				c.Ticks(10)
				e.Phase("a crystal is set down")
				c.useBlock(protocol.BlockPos{int32(at[0]), int32(y), int32(at[1])}, 1, [3]float32{0.5, 1, 0.5})
				c.Ticks(10)
			}
			e.Phase("it comes back")
			e.in(2, "tp %s 23.5 81 24.5", c.Name)
			c.Ticks(900)
		},
	})
}
