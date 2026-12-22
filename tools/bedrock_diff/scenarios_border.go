package main

import (
	"math"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Bedrock has no world border, so there is nothing to compare: this plays on Flint alone and
// checks the three things that stand in for it (src/bedrock/conn/border.rs). The client
// moves by its own physics, so it stops at the edge only if it was shown the wall there.

const denyBlockParticle = 2008

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "border", What: "a Bedrock player at a world border: the unseen wall, its particles, the red fog, and a player that gets past",
		Spot:    [2]int{2000, 2000},
		Measure: true,
		Run: func(e *Env) {
			if e.Srv.Kind != "flint" {
				return
			}
			X, Z := float64(e.Scn.Spot[0]), float64(e.Scn.Spot[1])
			c := e.Join("Settler")
			barrier := blockHash("minecraft:barrier")
			// The edge is halfway through a block: the wall stands on the next whole one, as Java's.
			e.Console("worldborder center %.1f %.1f", X+0.5, Z+0.5)
			e.Console("worldborder warning distance 3")
			e.Console("worldborder set 20")
			e.Place(c, X+0.5, Z+0.5)
			east := e.Scn.Spot[0] + 11
			block := func(x, y, z int) (b uint32) {
				c.State(func() { b = c.World.Block(x, y, z) })
				return b
			}
			// seen counts what came since the record at from.
			seen := func(from int) (particles int, fogs [][]string, back int) {
				for _, r := range c.Records()[from:] {
					switch p := r.Pk.(type) {
					case *packet.LevelEvent:
						if p.EventType == denyBlockParticle {
							particles++
						}
					case *packet.PlayerFog:
						fogs = append(fogs, p.Stack)
					case *packet.MovePlayer:
						back++
					}
				}
				return
			}

			e.Phase("middle")
			start := len(c.Records())
			c.Ticks(30)
			n, fogs, _ := seen(start)
			e.Check("nothing is shown in the middle", n == 0 && len(fogs) == 0 && block(east, -60, int(Z)) == airHash, "%d particles, fogs %v", n, fogs)

			e.Phase("walk")
			start = len(c.Records())
			c.Look(-90, 0) // east
			c.Hold(Controls{Forward: 1, Sprint: true})
			c.Ticks(80)
			pos := c.pos()
			n, fogs, back := seen(start)
			e.Check("the player stops at the wall", math.Abs(pos[0]-(X+11-playerWidth/2)) < 0.001, "at %.3f from the middle", pos[0]-X)
			e.Check("nobody has to put it back", back == 0, "%d teleports", back)
			e.Check("the wall is unseen blocks", block(east, -60, int(Z)) == barrier && block(east, -57, int(Z)+3) == barrier, "%d", block(east, -60, int(Z)))
			e.Check("the ground outside stays in sight", block(east, -61, int(Z)) != barrier && block(east, -61, int(Z)) != airHash, "%d", block(east, -61, int(Z)))
			e.Check("particles show where the border is", n >= 35, "%d", n)
			e.Check("a red fog warns", len(fogs) == 1 && len(fogs[0]) == 1 && fogs[0][0] == "minecraft:fog_crimson_forest", "%v", fogs)

			e.Phase("jump")
			c.Hold(Controls{Forward: 1, Sprint: true, Jump: true})
			c.Ticks(60)
			pos = c.pos()
			e.Check("jumping does not help", math.Abs(pos[0]-(X+11-playerWidth/2)) < 0.001, "at %.3f from the middle", pos[0]-X)
			c.Hold(Controls{})

			e.Phase("block")
			e.Console("setblock %d -60 %d stone", east, int(Z))
			c.Ticks(10)
			stone := block(east, -60, int(Z))
			e.Console("setblock %d -60 %d air", east, int(Z))
			c.Ticks(10)
			e.Check("a block put outside is seen, and the wall comes back after it", stone != barrier && stone != airHash && block(east, -60, int(Z)) == barrier, "%d, then %d", stone, block(east, -60, int(Z)))

			// A creative player's client breaks what it sees at once.
			e.Console("gamemode creative %s", c.Name)
			spot := protocol.BlockPos{int32(east), -59, int32(Z)}
			c.State(func() { c.World.Set(east, -59, int(Z), airHash) })
			c.QueueBlockAction(protocol.PlayerActionStartBreak, spot, 4)
			c.QueueBlockAction(protocol.PlayerActionPredictDestroyBlock, spot, 4)
			c.Ticks(10)
			e.Check("the wall cannot be broken", block(east, -59, int(Z)) == barrier, "%d", block(east, -59, int(Z)))
			e.Console("gamemode survival %s", c.Name)

			e.Phase("cheat")
			start = len(c.Records())
			c.State(func() { c.Pos[0] = X + 25 })
			c.Ticks(20)
			pos = c.pos()
			_, _, back = seen(start)
			e.Check("whoever gets past is put back at the wall", back > 0 && math.Abs(pos[0]-(X+11-playerWidth/2)) < 0.01, "%d teleports, at %.3f", back, pos[0]-X)

			e.Phase("away")
			start = len(c.Records())
			e.Console("worldborder set 200")
			c.Ticks(20)
			_, fogs, _ = seen(start)
			left := 0
			for z := -8; z <= 8; z++ {
				for y := -64; y < -50; y++ {
					if block(east, y, int(Z)+z) == barrier {
						left++
					}
				}
			}
			e.Check("the wall and the fog go with the border", left == 0 && len(fogs) == 1 && len(fogs[0]) == 0, "%d barriers left, fogs %v", left, fogs)
			c.Look(-90, 0)
			c.Hold(Controls{Forward: 1, Sprint: true})
			c.Ticks(30)
			pos = c.pos()
			e.Check("the way is free again", pos[0] > X+13, "at %.3f from the middle", pos[0]-X)
			c.Hold(Controls{})

			e.Phase("spectator")
			e.Console("gamemode spectator %s", c.Name)
			e.Console("worldborder set 40")
			start = len(c.Records())
			c.State(func() { c.Pos[0] = X + 25 })
			c.Ticks(20)
			_, _, back = seen(start)
			e.Check("a spectator goes where it likes", back == 0 && c.pos()[0] > X+24 && block(e.Scn.Spot[0]+21, -60, int(Z)) == airHash, "%d teleports, at %.3f", back, c.pos()[0]-X)
			e.Console("gamemode survival %s", c.Name)
			e.Console("worldborder set 59999968")
			e.Console("worldborder center 0 0")
			e.Console("worldborder warning distance 5")
		},
	})
}
