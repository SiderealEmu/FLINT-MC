package main

import (
	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// cushionLinks lists the SetActorLink packets a client got since a mark: (vehicle, rider,
// type). The caller holds the client's state lock.
func cushionLinks(c *Client, from int) [][3]int64 {
	var out [][3]int64
	for _, r := range c.recs[from:] {
		if pk, ok := r.Pk.(*packet.SetActorLink); ok && r.FromServer {
			out = append(out, [3]int64{pk.EntityLink.RiddenEntityUniqueID, pk.EntityLink.RiderEntityUniqueID, int64(pk.EntityLink.Type)})
		}
	}
	return out
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "cushion", What: "a cushion placed, sat on, got off, summoned and broken: how it looks and sounds to the player and a bystander",
		Mobs:    []string{"cushion"},
		Packets: []string{"AddActor", "SetActorData", "SetActorLink", "LevelSoundEvent", "LevelEvent", "RemoveActor"},
		Spot:    [2]int{600, 300},
		Run: func(e *Env) {
			c := e.Join("Sitter")
			w := e.Join("Watcher")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(c, x, z)
			e.Place(w, x, z+3)
			c.Ticks(20)
			flint := e.Srv.Kind == "flint"

			e.Phase("give")
			e.Console("give Sitter red_cushion 2")
			got := c.WaitFor(40, func() bool { return c.has("minecraft:red_cushion") >= 0 })
			e.Check("the cushions arrive", got, "")
			slot := c.has("minecraft:red_cushion")
			if slot < 0 {
				e.Fail("no cushion to place")
			}
			c.selectSlot(slot)
			c.Ticks(5)

			// On top of the block two east of the player, the player looking south.
			e.Phase("place")
			c.placeBlock(protocol.BlockPos{sx + 2, -61, sz}, 1, slot)
			var cushion uint64
			var unique int64
			placed := c.WaitFor(30, func() bool {
				for id, en := range c.Ents {
					if en.Type == "minecraft:cushion" {
						cushion, unique = id, en.UniqueID
						return true
					}
				}
				return false
			})
			e.Check("a placed cushion appears", placed, "")
			if !placed {
				e.Fail("no cushion")
			}
			var variant any
			c.State(func() { variant = c.Ents[cushion].Meta[protocol.EntityDataKeyVariant] })
			e.Check("the red cushion shows as variant 1", variant == int32(1), "variant %v", variant)
			c.Ticks(20)

			e.Phase("sit")
			mark := c.seq()
			var tx protocol.UseItemOnEntityTransactionData
			c.State(func() {
				tx = protocol.UseItemOnEntityTransactionData{
					TargetEntityRuntimeID: cushion, ActionType: protocol.UseItemOnEntityActionInteract,
					HotBarSlot: int32(c.HeldSlot), HeldItem: c.held(),
					Position:        mgl32.Vec3{float32(c.Pos[0]), float32(c.Pos[1] + eyeHeight), float32(c.Pos[2])},
					ClickedPosition: mgl32.Vec3{0, 0.25, 0},
				}
			})
			c.Send(&packet.InventoryTransaction{TransactionData: &tx})
			sat := c.WaitFor(30, func() bool {
				for _, l := range cushionLinks(c, mark) {
					if l[0] == unique && l[2] == 1 {
						return true
					}
				}
				return false
			})
			var links [][3]int64
			c.State(func() { links = cushionLinks(c, mark) })
			e.Check("a tap on the cushion sits the player on it", sat, "links %v", links)
			c.Ticks(20)

			e.Phase("getup")
			mark = c.seq()
			if flint {
				e.Console("ride Sitter dismount")
			} else {
				e.Console("ride Sitter stop_riding")
			}
			up := c.WaitFor(30, func() bool {
				for _, l := range cushionLinks(c, mark) {
					if l[0] == unique && l[2] == 0 {
						return true
					}
				}
				return false
			})
			c.State(func() { links = cushionLinks(c, mark) })
			e.Check("getting off unlinks the player", up, "links %v", links)
			c.Ticks(20)

			// A cushion with no colour of its own is white (Bedrock variant 15).
			e.Phase("summon")
			e.Console("summon cushion %.1f -60 %.1f", x+4, z)
			var white any
			summoned := c.WaitFor(30, func() bool {
				for id, en := range c.Ents {
					if en.Type == "minecraft:cushion" && id != cushion {
						white = en.Meta[protocol.EntityDataKeyVariant]
						return true
					}
				}
				return false
			})
			e.Check("a summoned cushion is white (variant 15)", summoned && white == int32(15), "variant %v", white)
			c.Ticks(10)

			e.Phase("survival")
			e.Console("gamemode survival Sitter")
			c.Ticks(20)
			e.Phase("break")
			c.Attack(cushion)
			gone := c.WaitFor(30, func() bool { _, ok := c.Ents[cushion]; return !ok })
			e.Check("a hit in survival breaks the cushion", gone, "")
			back := c.WaitFor(40, func() bool {
				i := c.has("minecraft:red_cushion")
				return i >= 0 && c.Inventory[protocol.WindowIDInventory][i].Stack.Count == 2
			})
			e.Check("the broken cushion drops and is picked up", back, "")
			c.Ticks(10)
		},
	})
}
