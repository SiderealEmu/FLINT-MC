package main

import (
	"fmt"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "portals", What: "a nether portal is lit, broken, walked through and shoved things through; the last eye opens an End portal and somebody goes in, comes back and reads the poem (run with -only)",
		Measure: true, Spot: [2]int{4100, 900},
		Packets: []string{"ChangeDimension", "PlayStatus", "PlayerAction", "Respawn", "MovePlayer", "AddPlayer", "AddActor", "AddItemActor", "RemoveActor", "ShowCredits", "MobEffect",
			"SetActorData", "ActorEvent", "Text", "StopSound", "LevelSoundEvent", "LevelEvent", "LevelEventGeneric", "PlaySound", "SpawnParticleEffect", "SetSpawnPosition", "UpdateBlock", "CompletedUsingItem", "Animate"},
		Run: func(e *Env) {
			o, c := e.Join("Onlooker"), e.Join("Wayfarer")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			fx, fz := float64(x), float64(z)
			e.Console("gamemode survival %s", c.Name)
			e.Console("gamemode creative %s", o.Name)
			e.Place(o, fx+5.5, fz-3.5)
			e.Place(c, fx+1.5, fz-1.5)
			c.Look(0, 45)
			c.Ticks(10)

			// Two blocks wide and three high, along x.
			e.Console("fill %d -60 %d %d -56 %d obsidian", x, z, x+3, z)
			e.Console("fill %d -59 %d %d -57 %d air", x+1, z, x+2, z)
			e.Console("give %s flint_and_steel", c.Name)
			c.WaitFor(20, func() bool { return c.has("minecraft:flint_and_steel") >= 0 })
			c.selectSlot(0)
			c.Ticks(5)
			bottom := protocol.BlockPos{int32(x + 1), -60, int32(z)}
			light := func() { c.useBlock(bottom, 1, [3]float32{0.5, 1, 0.5}) }
			e.Phase("light it")
			light()
			c.Ticks(20)
			e.Phase("the frame breaks")
			e.Console("setblock %d -58 %d air", x, z)
			c.Ticks(20)
			e.Phase("get it whole")
			e.Console("setblock %d -58 %d obsidian", x, z)
			c.Ticks(10)
			e.Phase("light it again")
			light()
			c.Ticks(20)

			into := func(what string, ticks int) {
				from := c.Dimension
				e.Phase(what)
				e.Console("tp %s %.1f -59 %.1f", c.Name, fx+2, fz+0.5)
				ok := c.WaitFor(ticks, func() bool { return c.Dimension != from && c.entering == nil })
				e.Check(what, ok, "dimension %d", c.Dimension)
				e.Phase(what + ", after it")
				c.Ticks(40)
			}
			home := func() {
				e.Phase("home by command")
				e.send(c, 0, fx+1.5, -60, fz-1.5)
				c.Ticks(20)
			}
			into("a survivor goes through", 200)
			home()
			e.Console("gamemode creative %s", c.Name)
			c.Ticks(10)
			into("a creative player goes through", 100)
			home()

			e.Phase("a pig is shoved in")
			e.Console("summon pig %.1f -59 %.1f", fx+2, fz+0.5)
			c.Ticks(30)
			e.Phase("get the ring")
			e.Console("setblock %d -58 %d air", x, z)
			rx, rz := x+12, z
			ring := func(eye bool, dx, dz int, facing string) {
				b := fmt.Sprintf("end_portal_frame[facing=%s,eye=%v]", facing, eye)
				if e.Srv.Kind == "bds" {
					b = fmt.Sprintf(`end_portal_frame ["minecraft:cardinal_direction"="%s","end_portal_eye_bit"=%v]`, facing, eye)
				}
				e.Console("setblock %d -60 %d %s", rx+dx, rz+dz, b)
			}
			for i := -1; i <= 1; i++ {
				ring(i != 0, i, -2, "south")
				ring(true, i, 2, "north")
				ring(true, -2, i, "east")
				ring(true, 2, i, "west")
			}
			e.Console("clear %s", c.Name)
			e.Console("give %s ender_eye 2", c.Name)
			e.Place(o, float64(rx)+5.5, float64(rz)-5.5)
			e.Place(c, float64(rx)+0.5, float64(rz)-3.5)
			c.WaitFor(20, func() bool { return c.has("minecraft:ender_eye") >= 0 })
			c.selectSlot(0)
			c.Ticks(20)
			e.Phase("the last eye")
			c.useBlock(protocol.BlockPos{int32(rx), -60, int32(rz - 2)}, 1, [3]float32{0.5, 0.8, 0.5})
			c.Ticks(30)
			e.Phase("to the End")
			e.Console("tp %s %.1f -59.5 %.1f", c.Name, float64(rx)+0.5, float64(rz)+0.5)
			ok := c.WaitFor(200, func() bool { return c.Dimension == 2 && c.entering == nil })
			e.Check("it is in the End", ok, "dimension %d", c.Dimension)
			e.Phase("in the End")
			c.Ticks(60)
			e.Phase("out of the End")
			e.in(2, "setblock 60 80 60 end_portal")
			e.in(2, "tp %s 60.5 80.5 60.5", c.Name)
			c.Ticks(60)
			e.Phase("the poem is over")
			c.Send(&packet.ShowCredits{PlayerRuntimeID: c.RuntimeID, StatusType: packet.ShowCreditsStatusEnd})
			c.WaitFor(100, func() bool { return c.Dimension == 0 && c.entering == nil })
			e.Check("it is home", c.Dimension == 0, "dimension %d", c.Dimension)
			c.Ticks(40)
		},
	})
}
