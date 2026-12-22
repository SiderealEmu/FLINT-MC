package main

import (
	"encoding/json"
	"fmt"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "pistons",
		What:    "a piston and a sticky piston move two blocks: blocks and block actors, packet by packet",
		Spot:    [2]int{2700, 300},
		Measure: true,
		Run: func(e *Env) {
			c := e.Join("Watcher")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Cmd("gamerule domobspawning false")
			e.Place(c, float64(sx)+0.5, float64(sz)+0.5)
			c.Look(0, 20)
			c.Ticks(70)
			show := func(what string, from int) {
				var lines []string
				first := int64(-1)
				for _, r := range c.Records()[from:] {
					if !r.FromServer {
						continue
					}
					line := ""
					switch pk := r.Pk.(type) {
					case *packet.UpdateBlock:
						line = fmt.Sprintf("block %v = %d layer %d flags %d", pk.Position, pk.NewBlockRuntimeID, pk.Layer, pk.Flags)
					case *packet.UpdateSubChunkBlocks:
						line = "sub chunk"
						for _, b := range pk.Blocks {
							line += fmt.Sprintf(" %v = %d", b.BlockPos, b.BlockRuntimeID)
						}
						for _, b := range pk.Extra {
							line += fmt.Sprintf(" extra %v = %d", b.BlockPos, b.BlockRuntimeID)
						}
					case *packet.BlockActorData:
						js, _ := json.Marshal(pk.NBTData)
						line = "actor " + string(js)
					case *packet.LevelSoundEvent:
						line = fmt.Sprintf("sound %v %d at %v", pk.SoundType, pk.ExtraData, pk.Position)
					case *packet.BlockEvent:
						line = fmt.Sprintf("block event %v %d %d", pk.Position, pk.EventType, pk.EventData)
					default:
						continue
					}
					ms := r.Ms
					if first < 0 {
						first = ms
					}
					lines = append(lines, fmt.Sprintf("\n    %4d %s", ms-first, line))
				}
				e.Check(what, true, "%v", lines)
			}
			x, z := sx, sz+4
			for _, kind := range []string{"piston", "sticky_piston"} {
				e.Phase(kind)
				state := `["facing_direction"=4]` // Mojang's pistons name the side they come from
				if e.Srv.Kind == "flint" {
					state = "[facing=east]"
				}
				e.Cmd("setblock %d -60 %d %s%s", x, z, kind, state)
				e.Cmd("setblock %d -60 %d stone", x+1, z)
				e.Cmd("setblock %d -60 %d oak_planks", x+2, z)
				c.Ticks(10)
				from := c.seq()
				e.Cmd("setblock %d -60 %d redstone_block", x-1, z)
				c.Ticks(20)
				show(kind+" out", from)
				from = c.seq()
				e.Cmd("setblock %d -60 %d air", x-1, z)
				c.Ticks(20)
				show(kind+" in", from)
				e.Cmd("fill %d -60 %d %d -60 %d air", x-1, z, x+4, z)
				c.Ticks(10)
			}
		},
	})
}
