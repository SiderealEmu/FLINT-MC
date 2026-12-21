package main

import (
	"fmt"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// horns are the goat horns in the order of Bedrock's item data.
var horns = []string{"ponder", "sing", "seek", "feel", "admire", "call", "yearn", "dream"}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "hornlodestone", What: "the eight goat horns, and a compass bound to a lodestone that then breaks",
		Packets: []string{"LevelSoundEvent", "PlaySound", "LevelEvent", "PlayerStartItemCooldown"},
		Spot:    [2]int{2300, 300},
		Run: func(e *Env) {
			l := e.Join("HornListener")
			c := e.Join("Horner")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(l, x, z-3)
			e.Place(c, x, z)
			c.Look(0, 0)
			hold := func(item string, data int) bool {
				e.Console("clear %s", c.Name)
				c.Ticks(4)
				line := fmt.Sprintf("give %s %s 1 %d", c.Name, item, data)
				if e.Srv.Kind == "flint" {
					line = fmt.Sprintf("give %s %s", c.Name, item)
					if item == "goat_horn" {
						line += fmt.Sprintf("[instrument=%q]", horns[data]+"_goat_horn")
					}
				}
				e.Console("%s", line)
				if !c.WaitFor(40, func() bool { return c.has("minecraft:"+item) >= 0 }) {
					e.Check(item+" arrives", false, "")
					return false
				}
				slot := 0
				c.State(func() { slot = c.has("minecraft:" + item) })
				c.selectSlot(slot)
				c.Ticks(8)
				return true
			}
			for i := range horns {
				e.Phase(fmt.Sprintf("set up horn %d", i))
				if !hold("goat_horn", i) {
					continue
				}
				e.Phase(fmt.Sprintf("horn %d", i))
				c.useHeld(false)
				if i == 0 {
					c.Ticks(20)
					e.Phase("horn 0 again too soon")
					c.useHeld(false)
				}
				c.Ticks(20)
				e.Phase("the horn cools down")
				c.Ticks(130)
			}
			e.Phase("set up lodestone")
			on := protocol.BlockPos{int32(sx), -60, int32(sz + 2)}
			e.Console("setblock %d %d %d lodestone", on[0], on[1], on[2])
			if !hold("compass", 0) {
				return
			}
			e.Phase("bind the compass")
			c.useBlock(on, 1, [3]float32{0.5, 1, 0.5})
			bound := c.WaitFor(40, func() bool { return c.has("minecraft:lodestone_compass") >= 0 })
			e.Check("the compass is bound", bound, "")
			var handle int32
			// The compass's handle as it is now (Flint's changes when the lodestone goes,
			// Mojang's keeps it and changes the answer).
			read := func() {
				c.State(func() {
					if slot := c.has("minecraft:lodestone_compass"); slot >= 0 {
						handle, _ = c.Inventory[protocol.WindowIDInventory][slot].Stack.NBTData["trackingHandle"].(int32)
					}
				})
			}
			read()
			e.Check("it has a handle", handle != 0, "")
			ask := func() (got *packet.PositionTrackingDBServerBroadcast) {
				read()
				from := c.seq()
				c.Send(&packet.PositionTrackingDBClientRequest{TrackingID: handle})
				c.Ticks(10)
				for _, r := range c.Records()[from:] {
					if pk, ok := r.Pk.(*packet.PositionTrackingDBServerBroadcast); ok {
						got = pk
					}
				}
				return got
			}
			a := ask()
			e.Check("the server says where", a != nil && a.BroadcastAction == 0 && fmt.Sprint(a.Payload["pos"]) == fmt.Sprint([]any{on[0], on[1], on[2]}), "%+v", a)
			e.Phase("the lodestone goes")
			e.Console("setblock %d %d %d air", on[0], on[1], on[2])
			c.Ticks(20)
			a = ask()
			e.Check("it is gone", a == nil || a.BroadcastAction != 0, "%+v", a)
			c.State(func() {
				for _, s := range c.Inventory[protocol.WindowIDInventory] {
					if s.Stack.Count > 0 {
						e.Check("item left", true, "%s %v", c.itemName(s.Stack.NetworkID), s.Stack.NBTData)
					}
				}
			})
			e.Phase("clean up")
			e.Console("clear %s", c.Name)
		},
	})
}
