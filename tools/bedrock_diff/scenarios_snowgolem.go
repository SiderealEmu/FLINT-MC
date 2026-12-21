package main

import (
	"fmt"
	"strings"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "snowgolem", What: "a snow golem built by placing a carved pumpkin on two snow blocks, throwing snowballs at a zombie, then sheared (run with -only)",
		Mobs:    []string{"snow_golem", "zombie"},
		Measure: true,
		Spot:    [2]int{840, 1300},
		Run: func(e *Env) {
			c := e.Join("Builder")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(c, x, z)
			c.Ticks(20)
			e.Console("gamemode creative Builder")
			e.Console("time set 18000")
			e.Console("give Builder carved_pumpkin 1")
			if !c.WaitFor(40, func() bool { return c.has("minecraft:carved_pumpkin") >= 0 }) {
				e.Fail("no pumpkin")
			}
			slot := c.has("minecraft:carved_pumpkin")
			c.selectSlot(slot)
			bx := sx + 2
			// The full snow block is "snow" on Bedrock, "snow_block" in Java's syntax.
			snow := "snow"
			if e.Srv.Kind == "flint" {
				snow = "snow_block"
			}
			e.Console("setblock %d -60 %d %s", bx, sz, snow)
			e.Console("setblock %d -59 %d %s", bx, sz, snow)
			c.Ticks(20)

			e.Phase("build")
			mark := c.seq()
			c.placeBlock(protocol.BlockPos{bx, -59, sz}, 1, slot)
			var gid uint64
			if !c.WaitFor(60, func() bool {
				for id, en := range c.Ents {
					if en.Type == "minecraft:snow_golem" {
						gid = id
						return true
					}
				}
				return false
			}) {
				e.Fail("no snow golem")
			}
			c.Ticks(5)
			c.State(func() {
				en := c.Ents[gid]
				e.Check("golem", true, "at %.2f %.2f %.2f", en.Pos[0], en.Pos[1], en.Pos[2])
			})
			e.Check("built", true, "%s", strings.Join(snowSeen(c, mark, gid, bx, sz), ", "))

			e.Phase("fight")
			mark = c.seq()
			e.Console("summon zombie %.1f -60 %.1f", x+8.0, z)
			c.Ticks(200)
			e.Check("fights", true, "%s", strings.Join(snowSeen(c, mark, gid, bx, sz), ", "))
			e.Console("kill @e[type=zombie]")
			c.Ticks(20)

			e.Phase("shear")
			e.Console("give Builder shears 1")
			if !c.WaitFor(40, func() bool { return c.has("minecraft:shears") >= 0 }) {
				e.Fail("no shears")
			}
			c.selectSlot(c.has("minecraft:shears"))
			c.Ticks(10)
			mark = c.seq()
			var tx protocol.UseItemOnEntityTransactionData
			c.State(func() {
				tx = protocol.UseItemOnEntityTransactionData{
					TargetEntityRuntimeID: gid, ActionType: protocol.UseItemOnEntityActionInteract,
					HotBarSlot: int32(c.HeldSlot), HeldItem: c.held(),
					Position:        mgl32.Vec3{float32(c.Pos[0]), float32(c.Pos[1] + eyeHeight), float32(c.Pos[2])},
					ClickedPosition: mgl32.Vec3{0, 1, 0},
				}
			})
			c.Send(&packet.InventoryTransaction{TransactionData: &tx})
			c.Ticks(20)
			sheared := false
			c.State(func() {
				if d := c.Ents[gid]; d != nil {
					f, _ := d.Meta[protocol.EntityDataKeyFlags].(int64)
					sheared = f&(1<<protocol.EntityDataFlagSheared) != 0
				}
			})
			e.Check("sheared", sheared, "%s", strings.Join(snowSeen(c, mark, gid, bx, sz), ", "))
			e.Console("kill @e[type=snow_golem]")
			e.Console("kill @e[type=item]")
			e.Console("kill @e[type=snowball]")
		},
	})
}

// snowSeen lists what a client got about the snow golem and the blocks around it: sounds,
// actor events, level events, new entities, and block changes (air or not) near the build.
func snowSeen(c *Client, mark int, gid uint64, bx, bz int32) []string {
	var seen []string
	c.State(func() {
		for _, r := range c.recs[mark:] {
			switch pk := r.Pk.(type) {
			case *packet.LevelSoundEvent:
				seen = append(seen, fmt.Sprintf("sound %s/%s", strings.TrimPrefix(pk.EntityType, "minecraft:"), pk.SoundType))
			case *packet.ActorEvent:
				who := "other"
				if pk.EntityRuntimeID == gid {
					who = "golem"
				}
				seen = append(seen, fmt.Sprintf("event %s %d", who, pk.EventType))
			case *packet.LevelEvent:
				seen = append(seen, fmt.Sprintf("level event %d at %.0f %.0f %.0f", pk.EventType, pk.Position[0], pk.Position[1], pk.Position[2]))
			case *packet.AddActor:
				seen = append(seen, "add "+strings.TrimPrefix(pk.EntityType, "minecraft:"))
			case *packet.AddItemActor:
				seen = append(seen, "add item")
			case *packet.UpdateBlock:
				p := pk.Position
				if p[0] >= bx-12 && p[0] <= bx+12 && p[2] >= bz-12 && p[2] <= bz+12 {
					what := "block"
					if pk.NewBlockRuntimeID == airHash {
						what = "air"
					}
					seen = append(seen, fmt.Sprintf("set %d %d %d %s layer %d", p[0], p[1], p[2], what, pk.Layer))
				}
			}
		}
	})
	return seen
}
