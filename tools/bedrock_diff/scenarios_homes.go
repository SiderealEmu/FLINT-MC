package main

import (
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// dieAndWake kills a player and brings it back to life as the game does, in whichever
// dimension that is.
func (e *Env) dieAndWake(c *Client, name string) {
	e.Phase(name + ", die")
	e.Console("kill %s", c.Name)
	c.WaitFor(40, func() bool { return c.Dead })
	c.Ticks(25)
	e.Phase(name + ", wake")
	before := 0
	c.State(func() { before = c.Respawns })
	c.Send(&packet.Respawn{State: packet.RespawnStateClientReadyToSpawn, EntityRuntimeID: c.RuntimeID})
	c.WaitFor(60, func() bool { return c.Respawns > before })
	c.Send(&packet.PlayerAction{EntityRuntimeID: c.RuntimeID, ActionType: protocol.PlayerActionRespawn})
	alive := c.WaitFor(200, func() bool { return c.Health > 0 && c.entering == nil })
	c.Ticks(20)
	e.Check("it lives after "+name, alive, "in %s", worlds[c.Dimension])
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "homes", What: "a bed and a respawn anchor as a player's home: set, woken up at, used up and gone (run with -only)",
		Measure: true, Spot: [2]int{3400, 900},
		Run: func(e *Env) {
			o, c := e.Join("Onlooker"), e.Join("Settler")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			sx, sz := float64(x)+0.5, float64(z)+0.5
			at := protocol.BlockPos{int32(x), -60, int32(z + 2)}
			e.Console("gamerule keepinventory true")
			e.Console("gamemode creative %s", o.Name)
			e.Console("gamemode survival %s", c.Name)
			e.Console("time set 1000")
			e.Place(o, sx+4, sz)
			e.Place(c, sx, sz)
			c.Look(0, 45)
			c.Ticks(20)
			bed := func() {
				if e.Srv.Kind == "bds" {
					e.Console(`setblock %d -60 %d bed ["direction"=0,"head_piece_bit"=true]`, x, z+3)
					e.Console(`setblock %d -60 %d bed ["direction"=0]`, x, z+2)
				} else {
					e.Console("setblock %d -60 %d white_bed[part=head,facing=south]", x, z+3)
					e.Console("setblock %d -60 %d white_bed[part=foot,facing=south]", x, z+2)
				}
				c.Ticks(10)
			}
			use := func(name string, on protocol.BlockPos) {
				e.Phase(name)
				c.selectSlot(0)
				c.useBlock(on, 1, [3]float32{0.5, 0.5, 0.5})
				c.Ticks(15)
			}
			bed()
			use("a bed by day", at)
			use("the bed again", at)
			e.dieAndWake(c, "at the bed")
			e.Phase("the bed is gone")
			e.Console("setblock %d -60 %d air", x, z+3)
			e.Console("setblock %d -60 %d air", x, z+2)
			c.Ticks(10)
			e.dieAndWake(c, "without the bed")
			e.dieAndWake(c, "once more without")

			// An anchor in the Nether.
			for _, p := range []*Client{c, o} {
				e.send(p, 1, sx, 100, sz)
			}
			c.WaitFor(200, func() bool {
				return c.World.Loaded(x-8, z-8) && c.World.Loaded(x+8, z-8) && c.World.Loaded(x-8, z+8) && c.World.Loaded(x+8, z+8)
			})
			e.in(1, "fill %d 98 %d %d 105 %d obsidian", x-6, z-6, x+6, z+6)
			e.in(1, "fill %d 100 %d %d 104 %d air", x-5, z-5, x+5, z+5)
			e.in(1, "fill %d 99 %d %d 99 %d stone", x-5, z-5, x+5, z+5)
			e.send(o, 1, sx+3, 100, sz)
			e.send(c, 1, sx, 100, sz)
			if e.Srv.Kind == "bds" {
				e.in(1, `setblock %d 100 %d respawn_anchor ["respawn_anchor_charge"=2]`, x, z+2)
			} else {
				e.in(1, "setblock %d 100 %d respawn_anchor[charges=2]", x, z+2)
			}
			c.Ticks(10)
			up := protocol.BlockPos{int32(x), 100, int32(z + 2)}
			use("an anchor", up)
			use("the anchor again", up)
			e.dieAndWake(c, "at the anchor")
			e.dieAndWake(c, "at the anchor's last")
			use("the empty anchor", up)
			e.dieAndWake(c, "at the empty anchor")

			// A place set by a command.
			e.Place(c, sx, sz)
			e.Phase("a place of its own")
			e.Console("spawnpoint %s %d -60 %d", c.Name, x, z)
			c.Ticks(10)
			e.dieAndWake(c, "at its place")
			e.Console("gamerule keepinventory false")
		},
	})
}
