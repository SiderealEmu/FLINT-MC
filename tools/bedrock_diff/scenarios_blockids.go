package main

import (
	"os"
	"strconv"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// blockids places every line of the file BEDROCK_DIFF_BLOCKS ("wool_stairs [\"a\"=1]") and
// prints the block runtime ids clients are told ("hand wool_slab" places
// the item twice, "hand torch 3" once against the south side of a block,
// "hand bed:5" one of its colours, "run COMMAND" runs a command; the scenario plays around
// 2200 -60 300): how the rows of src/assets/java_to_bedrock_blocks.bin for new blocks are checked.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "blockids",
		What:    "the runtime ids of the blocks listed in the file BEDROCK_DIFF_BLOCKS",
		Spot:    [2]int{2200, 300},
		Measure: true,
		Run: func(e *Env) {
			text, _ := os.ReadFile(os.Getenv("BEDROCK_DIFF_BLOCKS"))
			a := e.Join("Reader")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Place(a, float64(x)+0.5, float64(z)+0.5)
			a.Ticks(20)
			e.Phase("blocks")
			for i, line := range strings.Split(strings.TrimSpace(string(text)), "\n") {
				from := a.seq()
				dx, dz := i%7*2-6, 3+i/7%6*2
				e.Console("setblock %d -58 %d air", x+dx, z+dz)
				if item, held := strings.CutPrefix(line, "hand "); held {
					item, side, _ := strings.Cut(item, " ")
					item, data, _ := strings.Cut(item, ":")
					// Placed twice by hand on the block below, as slabs become double.
					e.Console("clear %s", a.Name)
					e.Console("give %s %s 4 %s", a.Name, item, data)
					a.WaitFor(40, func() bool { return a.has("minecraft:"+item) >= 0 })
					var slot int
					a.State(func() { slot = a.has("minecraft:" + item) })
					if slot < 0 {
						e.Check(line, false, "no such item")
						continue
					}
					a.selectSlot(slot)
					on := protocol.BlockPos{int32(x + i%5 - 2), -61, int32(z + 2)}
					e.Console("fill %d -60 %d %d -59 %d air", on[0]-1, on[2]-1, on[0]+1, on[2]+1)
					if side != "" {
						// Against that side of a block of stone instead.
						on[1]++
						face, _ := strconv.Atoi(side)
						e.Console("setblock %d -60 %d stone", on[0], on[2])
						a.Ticks(3)
						from = a.seq()
						a.placeBlock(on, int32(face), slot)
					} else {
						a.placeBlock(on, 1, slot)
						a.Ticks(8)
						a.placeBlock(protocol.BlockPos{on[0], on[1] + 1, on[2]}, 1, slot)
					}
					a.Ticks(8)
				} else if cmd, ok := strings.CutPrefix(line, "run "); ok {
					e.Console("%s", cmd)
				} else {
					e.Console("setblock %d -58 %d %s", x+dx, z+dz, line)
				}
				a.Ticks(3)
				var all []uint32
				for _, r := range a.Records()[from:] {
					if pk, ok := r.Pk.(*packet.UpdateBlock); ok && r.FromServer && pk.Layer == 0 {
						all = append(all, pk.NewBlockRuntimeID)
					}
				}
				e.Check(line, true, "%d", all)
			}
		},
	})
}
