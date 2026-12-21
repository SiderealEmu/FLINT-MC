package main

import (
	"fmt"
	"sort"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// enchantSeen sums up what a client was told since a mark: block updates, level events and
// sounds by how often they came, and its own movement speed.
func enchantSeen(c *Client, from int) []string {
	n := map[string]int{}
	var speeds []string
	for _, r := range c.Records()[from:] {
		if !r.FromServer {
			continue
		}
		switch pk := r.Pk.(type) {
		case *packet.UpdateBlock:
			n[fmt.Sprintf("block %d", pk.NewBlockRuntimeID)]++
		case *packet.UpdateSubChunkBlocks:
			for _, b := range append(pk.Blocks, pk.Extra...) {
				n[fmt.Sprintf("block %d", b.BlockRuntimeID)]++
			}
		case *packet.LevelEvent:
			n[fmt.Sprintf("level event %d data %d", pk.EventType, pk.EventData)]++
		case *packet.SpawnParticleEffect:
			n["particle "+pk.ParticleName]++
		case *packet.LevelSoundEvent:
			n[fmt.Sprintf("sound %s extra %d", pk.SoundType, pk.ExtraData)]++
		case *packet.PlaySound:
			n["play "+pk.SoundName]++
		case *packet.ActorEvent:
			n[fmt.Sprintf("actor event %d data %d self %v", pk.EventType, pk.EventData, pk.EntityRuntimeID == c.RuntimeID)]++
		case *packet.UpdateAttributes:
			for _, a := range pk.Attributes {
				if a.Name == "minecraft:movement" && pk.EntityRuntimeID == c.RuntimeID {
					speeds = append(speeds, fmt.Sprintf("speed %.4f", a.Value))
				}
			}
		}
	}
	var out []string
	for k, v := range n {
		out = append(out, fmt.Sprintf("%dx %s", v, k))
	}
	sort.Strings(out)
	return append(out, speeds...)
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "enchants",
		What:    "Frost Walker over water, Soul Speed on soul sand and soil, brittle ice underfoot, Thorns against a hitter",
		Spot:    [2]int{2100, 300},
		Measure: true,
		Run: func(e *Env) {
			a := e.Join("Walker")
			v := e.Join("Watcher")
			e.Cmd("gamerule pvp true")
			e.Cmd("gamerule naturalregeneration false")
			e.Cmd("gamerule natural_health_regeneration false")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(v, x+4, z-3)
			e.Place(a, x, z)
			a.Look(0, 0)
			a.Ticks(70)
			wear := func(item, enchant string, level int) {
				e.Cmd("clear %s", a.Name)
				a.Ticks(4)
				e.Cmd("give %s %s", a.Name, item)
				a.WaitFor(40, func() bool { return a.has("minecraft:"+item) >= 0 })
				var slot int
				a.State(func() { slot = a.has("minecraft:" + item) })
				a.selectSlot(slot)
				e.Cmd("enchant %s %s %d", a.Name, enchant, level)
				a.Ticks(6)
				a.useHeld(false)
				a.Ticks(10)
			}
			try := func(name string, act func()) {
				e.Phase(name)
				af, vf := a.seq(), v.seq()
				act()
				v.Ticks(1)
				e.Check(name+": walker", true, "%v", enchantSeen(a, af))
				e.Check(name+": watcher", true, "%v", enchantSeen(v, vf))
			}
			e.Console("fill %d -61 %d %d -61 %d water", sx-6, sz+3, sx+6, sz+16)
			wear("iron_boots", "frost_walker", 2)
			try("frost walker over water", func() {
				a.Hold(Controls{Forward: 1})
				a.Ticks(50)
				a.Hold(Controls{})
				a.Ticks(20)
			})
			try("the ice melts", func() { a.Ticks(300) })
			e.Place(a, x, z)
			e.Console("fill %d -61 %d %d -61 %d grass_block", sx-6, sz+3, sx+6, sz+16)
			e.Console("fill %d -61 %d %d -61 %d soul_sand", sx-6, sz+3, sx+6, sz+10)
			e.Console("fill %d -61 %d %d -61 %d soul_soil", sx-6, sz+11, sx+6, sz+20)
			wear("iron_boots", "soul_speed", 3)
			try("soul speed", func() {
				a.Hold(Controls{Forward: 1})
				a.Ticks(100)
				a.Hold(Controls{})
				a.Ticks(10)
			})
			try("standing still on soul soil", func() {
				e.Place(a, x, z+12)
				a.Ticks(30)
			})
			e.Cmd("clear %s", a.Name)
			e.Console("fill %d -61 %d %d -61 %d brittle_ice", sx-6, sz+3, sx+6, sz+20)
			for i := 0; i < 5; i++ {
				try(fmt.Sprintf("on brittle ice, step %d", i+1), func() {
					if i == 0 {
						e.Place(a, x, z+12)
					}
					a.Hold(Controls{Forward: 1})
					a.Ticks(3)
					a.Hold(Controls{})
					a.Ticks(25)
				})
			}
			e.Console("fill %d -61 %d %d -61 %d grass_block", sx-6, sz+3, sx+6, sz+20)
			e.Place(a, x, z)
			e.Place(v, x, z+2)
			wear("iron_chestplate", "thorns", 3)
			var vid uint64
			v.State(func() {
				for id, en := range v.Ents {
					if en.Type == "minecraft:player" {
						vid = id
					}
				}
			})
			for i := 0; i < 8; i++ {
				try(fmt.Sprintf("thorns, hit %d", i+1), func() {
					e.Cmd("effect %s instant_health 1 4 true", a.Name)
					v.Attack(vid)
					v.Ticks(25)
				})
			}
		},
	})
}
