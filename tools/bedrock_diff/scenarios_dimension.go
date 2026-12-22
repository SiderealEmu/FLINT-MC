package main

import (
	"math"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// worlds are the dimensions' names in commands, by their Bedrock number.
var worlds = []string{"overworld", "nether", "the_end"}

// in runs a command in a dimension (0 the Overworld, 1 the Nether, 2 the End).
func (e *Env) in(dim int, format string, a ...any) {
	name := worlds[dim]
	if e.Srv.Kind == "flint" && dim == 1 {
		name = "the_nether"
	}
	e.Console("execute in "+name+" run "+format, a...)
}

// Send a player to a place in a dimension and wait until it stands there.
func (e *Env) send(c *Client, dim int, x, y, z float64) {
	e.in(dim, "tp %s %.1f %.1f %.1f", c.Name, x, y, z)
	ok := c.WaitFor(200, func() bool {
		return c.Dimension == int32(dim) && c.entering == nil && math.Abs(c.Pos[0]-x) < 0.01 && math.Abs(c.Pos[2]-z) < 0.01 && c.World.Loaded(int(math.Floor(x)), int(math.Floor(z)))
	})
	if !ok {
		var pos [3]float64
		var d int32
		c.State(func() { pos, d = c.Pos, c.Dimension })
		e.Fail("%s did not get to %s %.1f %.1f (it is in %s at %.2f)", c.Name, worlds[dim], x, z, worlds[d], pos)
	}
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "dimensions", What: "to the Nether, the End and back, with someone looking on, and a death in the End",
		// (Not the blocks: each server has its own Nether, where lava flows.)
		Packets: []string{"ChangeDimension", "PlayStatus", "PlayerAction", "Respawn", "MovePlayer", "MoveActorAbsolute", "AddPlayer", "RemoveActor", "PlayerList",
			"SetActorData", "UpdateAttributes", "MobEffect", "ActorEvent", "DeathInfo", "Text", "LocatorBar", "PlayerLocation", "StopSound", "LevelSoundEvent", "PlaySound",
			"SetPlayerGameType", "UpdateAbilities", "SetSpawnPosition", "SyncWorldClocks", "PlayerHotBar", "SetHealth", "Disconnect"},
		Spot: [2]int{3100, 300},
		Run: func(e *Env) {
			o := e.Join("Onlooker")
			c := e.Join("Traveller")
			sx, sz := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			// A room in the Nether and a platform far out in the End's void, the same on both.
			e.Console("gamemode creative %s", c.Name)
			for _, dim := range []int{1, 2} {
				e.send(c, dim, sx, 100, sz)
				x, z := int(sx), int(sz)
				c.WaitFor(200, func() bool {
					return c.World.Loaded(x-8, z-8) && c.World.Loaded(x+8, z-8) && c.World.Loaded(x-8, z+8) && c.World.Loaded(x+8, z+8)
				})
				e.in(dim, "fill %d 99 %d %d 105 %d stone", x-6, z-6, x+6, z+6)
				e.in(dim, "fill %d 100 %d %d 104 %d air", x-5, z-5, x+5, z+5)
				e.in(dim, "setblock %d 104 %d glowstone", x, z)
				ok := c.WaitFor(40, func() bool { return c.World.Solid(x+3, 99, z) && !c.World.Solid(x+3, 100, z) })
				e.Check("there is a room in "+worlds[dim], ok, "%s", c.World.Column(x+3, z, 98, 101))
			}
			e.Console("gamemode survival %s", c.Name)
			e.Place(o, sx+3, sz)
			e.send(c, 0, sx, -60, sz)
			c.Ticks(60)

			e.Phase("to the Nether")
			e.send(c, 1, sx, 100, sz)
			c.Ticks(20)
			e.Phase("after it")
			e.send(o, 1, sx+3, 100, sz)
			o.Ticks(20)
			e.Phase("back home")
			e.send(c, 0, sx, -60, sz)
			c.Ticks(20)
			e.Phase("to the End")
			e.send(c, 2, sx, 100, sz)
			c.Ticks(20)
			e.Phase("die there")
			e.Console("kill %s", c.Name)
			e.Check("it dies", c.WaitFor(40, func() bool { return c.Dead }), "")
			c.Ticks(10)
			e.Phase("come back to life")
			before := 0
			c.State(func() { before = c.Respawns })
			c.Send(&packet.Respawn{State: packet.RespawnStateClientReadyToSpawn, EntityRuntimeID: c.RuntimeID})
			ready := c.WaitFor(60, func() bool { return c.Respawns > before })
			c.Send(&packet.PlayerAction{EntityRuntimeID: c.RuntimeID, ActionType: protocol.PlayerActionRespawn})
			alive := c.WaitFor(100, func() bool { return c.Health > 0 && c.Dimension == 0 && c.entering == nil })
			c.Ticks(20)
			e.Check("it is asked for", ready, "Respawn (ready) %v", ready)
			e.Check("it lives in the Overworld", alive, "health %.1f, dimension %d", c.Health, c.Dimension)
			e.Phase("the onlooker comes home")
			e.send(o, 0, sx+3, -60, sz)
			o.Ticks(20)
		},
	})
}
