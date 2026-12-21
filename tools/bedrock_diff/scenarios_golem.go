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
		Name: "golem", What: "an iron golem cracks when hurt, is mended with an iron ingot, then fights a zombie (run with -only)",
		Mobs:    []string{"iron_golem", "zombie"},
		Measure: true,
		Spot:    [2]int{800, 1260},
		Run: func(e *Env) {
			c := e.Join("Smith")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(c, x, z)
			c.Ticks(20)
			e.Console("gamemode creative Smith")
			e.Console("time set 1000")
			e.Console("give Smith iron_ingot 4")
			if !c.WaitFor(40, func() bool { return c.has("minecraft:iron_ingot") >= 0 }) {
				e.Fail("no iron")
			}
			c.selectSlot(c.has("minecraft:iron_ingot"))
			c.Ticks(10)

			mark := c.seq()
			e.Console("summon iron_golem %.1f -60 %.1f", x+2.5, z)
			var gid uint64
			if !c.WaitFor(60, func() bool {
				for id, en := range c.Ents {
					if en.Type == "minecraft:iron_golem" {
						gid = id
						return true
					}
				}
				return false
			}) {
				e.Fail("no golem")
			}
			// 100 health: 40 damage leaves 60, past the first crack (75%). Flint's console
			// takes Java's command syntax.
			if e.Srv.Kind == "flint" {
				e.Console("effect give @e[type=iron_golem] slowness 9999 255 true")
				c.Ticks(10)
				e.Console("damage @e[type=iron_golem,limit=1] 40")
			} else {
				e.Console("effect @e[type=iron_golem] slowness 9999 255 true")
				c.Ticks(10)
				e.Console("damage @e[type=iron_golem] 40")
			}
			c.Ticks(20)
			e.Check("hurt", true, "%s", strings.Join(golemSeen(c, mark, gid), ", "))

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
			e.Check("mended", true, "%s", strings.Join(golemSeen(c, mark, gid), ", "))

			mark = c.seq()
			e.Console("summon zombie %.1f -60 %.1f", x+5.5, z)
			c.Ticks(200)
			e.Check("fights", true, "%s", strings.Join(golemSeen(c, mark, gid), ", "))
			e.Console("kill @e[type=iron_golem]")
			e.Console("kill @e[type=zombie]")
			e.Console("kill @e[type=item]")
		},
	})
}

// golemSeen lists the sounds, actor events and data flags a client got about the golem.
func golemSeen(c *Client, mark int, gid uint64) []string {
	var seen []string
	c.State(func() {
		for _, r := range c.recs[mark:] {
			switch pk := r.Pk.(type) {
			case *packet.LevelSoundEvent:
				if pk.EntityType == "minecraft:iron_golem" || pk.EntityType == "minecraft:zombie" {
					seen = append(seen, fmt.Sprintf("sound %s/%s", strings.TrimPrefix(pk.EntityType, "minecraft:"), pk.SoundType))
				}
			case *packet.ActorEvent:
				who := "zombie"
				if pk.EntityRuntimeID == gid {
					who = "golem"
				}
				seen = append(seen, fmt.Sprintf("event %s %d/%d", who, pk.EventType, pk.EventData))
			case *packet.SetActorMotion:
				who := "zombie"
				if pk.EntityRuntimeID == gid {
					who = "golem"
				}
				seen = append(seen, fmt.Sprintf("motion %s %.2f", who, pk.Velocity[1]))
			}
		}
	})
	return seen
}
