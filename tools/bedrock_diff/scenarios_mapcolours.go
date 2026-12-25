package main

import (
	"fmt"
	"os"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// The colour every kind of block has on a map, read off a map that was drawn over a field of them.

// (Mojang's name after a '=' where it is another one.)
var mapBlocks = strings.Fields(`grass_block sand sandstone gravel clay dirt coarse_dirt rooted_dirt=dirt_with_roots podzol mycelium mud moss_block farmland
	stone cobblestone deepslate andesite granite diorite tuff calcite bedrock obsidian bricks=brick_block snow_block=snow ice packed_ice blue_ice
	water lava netherrack soul_sand magma_block=magma glowstone end_stone crimson_nylium warped_nylium nether_wart_block warped_wart_block
	oak_planks spruce_planks birch_planks jungle_planks acacia_planks dark_oak_planks mangrove_planks cherry_planks bamboo_planks crimson_planks warped_planks
	pale_oak_planks oak_log crimson_hyphae warped_hyphae
	oak_leaves spruce_leaves birch_leaves jungle_leaves acacia_leaves dark_oak_leaves mangrove_leaves cherry_leaves azalea_leaves pale_oak_leaves
	iron_block gold_block diamond_block emerald_block lapis_block redstone_block coal_block copper_block raw_iron_block raw_gold_block raw_copper_block
	netherite_block amethyst_block quartz_block purpur_block prismarine dark_prismarine sea_lantern tnt hay_block pumpkin melon=melon_block sponge
	white_wool orange_wool magenta_wool light_blue_wool yellow_wool lime_wool pink_wool gray_wool light_gray_wool cyan_wool purple_wool blue_wool
	brown_wool green_wool red_wool black_wool
	white_terracotta orange_terracotta magenta_terracotta light_blue_terracotta yellow_terracotta lime_terracotta pink_terracotta gray_terracotta
	light_gray_terracotta cyan_terracotta purple_terracotta blue_terracotta brown_terracotta green_terracotta red_terracotta black_terracotta
	terracotta=hardened_clay dripstone_block sculk resin_block honeycomb_block slime_block=slime bone_block bookshelf crafting_table furnace glass`)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "mapcolours", What: "a map is drawn over a field of 140 kinds of blocks: the colour of each (run with -only; HIGH=1 puts them a block up, ONLY='poppy lily_pad=waterlily' others, FLAT_BIOME=6 has Mojang's server make a swamp)",
		Measure: true, Spot: [2]int{3840, 1024},
		Run: func(e *Env) {
			a := e.Join("Mapper")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			x, z := float64(sx)+0.5, float64(sz)+0.5
			flint := e.Srv.Kind == "flint"
			e.Console("gamemode creative Mapper")
			e.Place(a, x, z)
			a.Ticks(20)
			y := -61
			if os.Getenv("HIGH") != "" {
				y = -60
			}
			const wide = 16
			mapBlocks := mapBlocks
			if only := os.Getenv("ONLY"); only != "" {
				mapBlocks = strings.Fields(only)
			}
			at := func(i int) (int, int) { return sx - 32 + i%wide*4, sz - 24 + i/wide*4 }
			for i, b := range mapBlocks {
				java, bedrock, two := strings.Cut(b, "=")
				if flint || !two {
					bedrock = java
				}
				bx, bz := at(i)
				e.Cmd("fill %d %d %d %d %d %d %s", bx, y, bz, bx+2, y, bz+2, bedrock)
				if i%20 == 0 {
					a.Ticks(1)
				}
			}
			// Water of eight depths, between walls.
			depths := []int{1, 2, 3, 4, 6, 8, 10, 12}
			for i, d := range depths {
				bx, bz := at(len(mapBlocks)/wide*wide + wide + i)
				e.Cmd("fill %d -61 %d %d %d %d stone", bx-1, bz-1, bx+3, d-62, bz+3)
				a.Ticks(1)
				e.Cmd("fill %d -61 %d %d %d %d water", bx, bz, bx+2, d-62, bz+2)
			}
			if flint {
				e.Console("give Mapper map 1")
			} else {
				e.Console("give Mapper empty_map 1 0")
			}
			a.Ticks(10)
			a.State(func() {})
			slot := -1
			a.WaitFor(40, func() bool {
				for _, n := range []string{"minecraft:empty_map", "minecraft:map"} {
					if slot = a.has(n); slot >= 0 {
						return true
					}
				}
				return false
			})
			a.selectSlot(max(slot, 0))
			a.Ticks(5)
			a.useHeld(false)
			a.Ticks(10)
			full := -1
			a.State(func() { full = a.has("minecraft:filled_map") })
			e.Check("has a map", full >= 0, "%d", full)
			a.selectSlot(max(full, 0))
			a.Ticks(100)
			var id int64
			for _, r := range a.Records() {
				if p, ok := r.Pk.(*packet.ClientBoundMapItemData); ok {
					id = p.MapID
				}
			}
			mark := a.seq()
			a.Send(&packet.MapInfoRequest{MapID: id})
			a.Ticks(20)
			got := map[int]string{}
			for _, r := range a.Records()[mark:] {
				p, ok := r.Pk.(*packet.ClientBoundMapItemData)
				if !ok {
					continue
				}
				if v, ok := p.Pixels.Value(); ok && len(v) == 128*128 {
					for i := range len(mapBlocks)/wide*wide + wide + len(depths) {
						bx, bz := at(i)
						// (The middle of its nine pixels.)
						q := v[(bz+1-sz+64)*128+bx+1-sx+64]
						got[i] = fmt.Sprintf("%02x%02x%02x", q.B, q.G, q.R)
					}
				}
			}
			for i, b := range mapBlocks {
				java, _, _ := strings.Cut(b, "=")
				e.Check(java, true, "%s", got[i])
			}
			for i, d := range depths {
				e.Check(fmt.Sprintf("water %d deep", d), true, "%s", got[len(mapBlocks)/wide*wide+wide+i])
			}
		},
	})
}
