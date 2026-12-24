package main

import (
	"fmt"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// How fast blocks give way. The client works out by itself how long it digs, by the numbers of
// its own edition, and Mojang's server tells everybody that pace when the digging starts (level
// event 3600). Where Flint's pace is slower than the client's, a block would come back after it
// was dug.

// digWith are the tools each block is dug with.
var digWith = []string{"", "diamond_pickaxe", "diamond_axe", "diamond_shovel", "diamond_hoe", "shears", "diamond_sword"}

// withoutKin leaves out the blocks that only differ in colour or kind of wood from another one.
func withoutKin(items []creative) []creative {
	have := map[string]bool{}
	for _, it := range items {
		have[it.name] = true
	}
	var left []creative
	for _, it := range items {
		kin := it.item.MetadataValue != 0
		for _, c := range []string{"light_blue_", "light_gray_", "orange_", "magenta_", "yellow_", "lime_", "pink_", "gray_", "cyan_", "purple_", "blue_", "brown_", "green_", "red_", "black_"} {
			if rest, ok := strings.CutPrefix(it.name, c); ok && have["white_"+rest] {
				kin = true
			}
		}
		for _, w := range []string{"spruce_", "birch_", "jungle_", "acacia_", "dark_oak_", "mangrove_", "cherry_", "pale_oak_", "poplar_"} {
			if rest, ok := strings.CutPrefix(it.name, w); ok && have["oak_"+rest] {
				kin = true
			}
		}
		if !kin {
			left = append(left, it)
		}
	}
	return left
}

// digAll puts the items down and digs at each block for two ticks with every tool.
func digAll(e *Env, a, b *Client, some []creative, spots []protocol.BlockPos) {
	for n := range some {
		at := spots[n]
		a.selectSlot(n)
		a.Ticks(2)
		a.useBlock(protocol.BlockPos{at[0], at[1] - 1, at[2]}, 1, [3]float32{0.5, 1, 0.5})
		a.Ticks(2)
	}
	e.Console("clear Builder")
	e.Console("gamemode survival Builder")
	for _, t := range digWith[1:] {
		e.Console("give Builder %s", t)
	}
	a.WaitFor(60, func() bool { return a.has("minecraft:diamond_sword") >= 0 })
	a.Ticks(4)
	pace := make([][]string, len(some))
	for _, t := range digWith {
		slot, name := len(digWith), "hand"
		if t != "" {
			name = strings.TrimPrefix(t, "diamond_")
			a.State(func() { slot = a.has("minecraft:" + t) })
		}
		if slot < 0 || slot > 8 {
			e.Check("tool "+t, false, "not in the hotbar")
			continue
		}
		a.selectSlot(slot)
		a.Ticks(2)
		for n, it := range some {
			at := spots[n]
			mark := b.seq()
			e.Phase(it.label + " with " + name)
			a.QueueBlockAction(protocol.PlayerActionStartBreak, at, 1)
			a.Ticks(2)
			a.QueueBlockAction(protocol.PlayerActionAbortBreak, at, 1)
			a.Ticks(1)
			seen := "-"
			b.State(func() {
				for _, r := range b.recs[mark:] {
					if p, ok := r.Pk.(*packet.LevelEvent); ok && p.EventType == 3600 && p.Position[0] == float32(at[0]) && p.Position[2] == float32(at[2]) {
						seen = fmt.Sprint(p.EventData)
					}
				}
			})
			pace[n] = append(pace[n], name+" "+seen)
		}
	}
	for n, it := range some {
		e.Check(it.label+", pace", true, "%s", strings.Join(pace[n], ", "))
	}
	e.Console("gamemode creative Builder")
}
