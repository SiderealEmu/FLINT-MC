package main

import (
	"github.com/sandertv/gophertunnel/minecraft/protocol"
)

// Blocks of two halves, and those that shatter with a sound of their own: what the one who breaks
// them and a bystander see and hear, in survival and in creative mode, whichever half is hit.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "shatter", What: "beds, doors, tall plants, pots and turtle eggs broken in survival and creative mode (run with -only)",
		Measure: true, Spot: [2]int{2700, 960},
		Run: func(e *Env) {
			a, b := e.Join("Breaker"), e.Join("Bystander")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			e.Console("gamemode creative Bystander")
			e.Place(a, float64(sx)+0.5, float64(sz)+0.5)
			e.Place(b, float64(sx)-5.5, float64(sz)+0.5)
			a.Look(0, 30)
			at := protocol.BlockPos{sx, -60, sz + 2}
			for _, it := range []struct {
				item, with string
				hardness   float64
				other      protocol.BlockPos
			}{
				{"red_bed", "", 0.2, protocol.BlockPos{0, 0, 1}},
				{"oak_door", "", 3, protocol.BlockPos{0, 1, 0}},
				{"iron_door", "", 5 * 10 / 3.0, protocol.BlockPos{0, 1, 0}},
				{"large_fern", "", 0, protocol.BlockPos{0, 1, 0}},
				{"peony", "", 0, protocol.BlockPos{0, 1, 0}},
				{"decorated_pot", "", 0, protocol.BlockPos{}},
				{"decorated_pot", "wooden_sword", 0, protocol.BlockPos{}},
				{"turtle_egg", "", 0.5, protocol.BlockPos{}},
			} {
				for _, mode := range []string{"survival", "creative"} {
					for _, half := range []protocol.BlockPos{{}, it.other} {
						name := it.item
						if it.with != "" {
							name += " with a " + it.with
						}
						name += " in " + mode
						if half != (protocol.BlockPos{}) {
							name += ", its other half"
						}
						e.Phase("put down " + name)
						e.Console("gamemode survival Breaker")
						e.Console("clear Breaker")
						e.Console("fill %d -60 %d %d -57 %d air", sx-3, sz+1, sx+3, sz+5)
						e.Console("kill @e[type=!player]")
						a.Ticks(3)
						e.Console("kill @e[type=!player]")
						bedrock := it.item + " 1"
						switch it.item {
						case "red_bed":
							bedrock = "bed 1 14"
						case "oak_door":
							bedrock = "wooden_door 1"
						}
						slot := -1
						for try := 0; try < 3 && slot < 0; try++ {
							a.Ticks(10 * try)
							slot = e.giveNew(a, put{item: bedrock, java: it.item})
						}
						if slot < 0 {
							for _, what := range []string{"itself", "bystander", "blocks"} {
								e.Check(name+", "+what, false, "the item never came")
							}
							continue
						}
						a.selectSlot(slot)
						a.Ticks(2)
						a.useBlock(protocol.BlockPos{at[0], at[1] - 1, at[2]}, 1, [3]float32{0.5, 1, 0.5})
						a.Ticks(3)
						if it.with != "" {
							a.selectSlot(max(0, e.giveNew(a, put{item: it.with, java: it.with})))
						} else {
							a.selectSlot(8)
						}
						e.Console("gamemode %s Breaker", mode)
						a.Ticks(5)
						hit := protocol.BlockPos{at[0] + half[0], at[1] + half[1], at[2] + half[2]}
						ma, mb := a.seq(), b.seq()
						e.Phase(name)
						if mode == "creative" {
							a.QueueBlockAction(protocol.PlayerActionStartBreak, hit, 1)
							a.Ticks(1)
							a.QueueBlockAction(protocol.PlayerActionContinueDestroyBlock, hit, 1)
							a.predictBreak(hit, 1)
						} else {
							a.breakBlock(hit, 1, it.hardness)
						}
						a.Ticks(6)
						e.Check(name+", itself", true, "%s", a.saidOf(ma, 0, nil))
						e.Check(name+", bystander", true, "%s", b.saidOf(mb, 0, nil))
						e.Check(name+", blocks", true, "%s", b.madeOf(mb, at))
						if half == it.other {
							break
						}
					}
				}
			}
		},
	})
}
