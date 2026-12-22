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
		Name: "cubebucket", What: "sulfur cubes caught with an empty bucket and let out again, one of them with a block inside (run with -only)",
		Mobs:    []string{"sulfur_cube"},
		Measure: true,
		Spot:    [2]int{800, 1500},
		Run: func(e *Env) {
			c := e.Join("Catcher")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(c, x, z)
			c.Ticks(20)
			e.Cmd("gamemode survival Catcher")
			e.Cmd("gamerule domobspawning false")
			for _, block := range []string{"", "dirt", "tnt"} {
				e.Phase("cube" + block)
				name := "with " + block
				if block == "" {
					name = "empty"
				}
				e.Console("kill @e[type=item]")
				e.Console("clear Catcher")
				if block != "" {
					e.Console("give Catcher %s 1", block)
				}
				e.Console("give Catcher bucket 1")
				if !c.WaitFor(40, func() bool { return c.has("minecraft:bucket") >= 0 }) {
					e.Fail("no bucket")
				}
				if e.Srv.Kind == "flint" {
					e.Console("summon sulfur_cube %.1f -60 %.1f {Size:1}", x+2, z)
				} else {
					e.Console("summon sulfur_cube %.1f -60 %.1f", x+2, z)
				}
				cube := func(wait int) (id uint64, ok bool) {
					ok = c.WaitFor(wait, func() bool {
						for i, en := range c.Ents {
							if en.Type == "minecraft:sulfur_cube" {
								id = i
								return true
							}
						}
						return false
					})
					return
				}
				id, ok := cube(40)
				if !ok {
					e.Fail("no cube")
				}
				c.Ticks(10)
				if block != "" {
					c.selectSlot(c.has("minecraft:" + block))
					c.Ticks(3)
					c.useOn(id)
					c.Ticks(10)
				}
				c.selectSlot(c.has("minecraft:bucket"))
				c.Ticks(5)
				c.Send(&packet.Interact{ActionType: packet.InteractActionMouseOverEntity, TargetEntityRuntimeID: id,
					Position: protocol.Option(mgl32.Vec3{float32(x + 2), -59.7, float32(z)})})
				c.Ticks(10)
				var text any
				c.State(func() { text = c.Meta[protocol.EntityDataKeyInteractText] })
				mark := c.seq()
				c.useOn(id)
				c.Ticks(20)
				_, still := cube(1)
				e.Check(name+": caught", !still, "button %q; %s", text, strings.Join(bucketSeen(c, mark), "; "))
				slot := c.has("minecraft:sulfur_cube_bucket")
				if slot < 0 {
					e.Fail("no bucket with a cube")
				}
				c.selectSlot(slot)
				c.Ticks(5)
				var held string
				c.State(func() { held = fmt.Sprintf("%v", c.held().Stack.NBTData) })
				e.Check(name+": the bucket", true, "%s", held)
				mark = c.seq()
				c.useBlock(protocol.BlockPos{sx + 2, -61, sz}, 1, [3]float32{0.5, 1, 0.5})
				c.Ticks(20)
				_, back := cube(20)
				e.Check(name+": out again", back && c.has("minecraft:bucket") >= 0, "%s", strings.Join(bucketSeen(c, mark), "; "))
				// A dead cube leaves two small ones, which go as well.
				for range 3 {
					e.Console("kill @e[type=sulfur_cube]")
					c.Ticks(30)
				}
			}
		},
	})
}

// bucketSeen lists the sounds and the comings and goings of cubes a client heard of.
func bucketSeen(c *Client, mark int) []string {
	var seen []string
	c.State(func() {
		for _, r := range c.recs[mark:] {
			switch pk := r.Pk.(type) {
			case *packet.LevelSoundEvent:
				seen = append(seen, fmt.Sprintf("sound %s/%s at %.1f %.1f %.1f", strings.TrimPrefix(pk.EntityType, "minecraft:"), pk.SoundType, pk.Position[0], pk.Position[1], pk.Position[2]))
			case *packet.PlaySound:
				seen = append(seen, fmt.Sprintf("play %s at %.1f %.1f %.1f", pk.SoundName, pk.Position[0], pk.Position[1], pk.Position[2]))
			case *packet.ActorEvent:
				seen = append(seen, fmt.Sprintf("event %d/%d", pk.EventType, pk.EventData))
			case *packet.AddActor:
				seen = append(seen, fmt.Sprintf("add %s", pk.EntityType))
			case *packet.RemoveActor:
				seen = append(seen, "remove")
			}
		}
	})
	return seen
}
