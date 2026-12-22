package main

import (
	"encoding/binary"
	"fmt"
)

// waterHash is the network id of still water (liquid_depth 0), the block Bedrock keeps in
// the second layer of every wet spot.
var waterHash = liquidHash("minecraft:water", 0)

// waterHashes are the ids of water, still and flowing, of every depth.
var waterHashes = func() map[uint32]bool {
	m := map[uint32]bool{}
	for depth := byte(0); depth < 16; depth++ {
		m[liquidHash("minecraft:water", depth)] = true
		m[liquidHash("minecraft:flowing_water", depth)] = true
	}
	return m
}()

// liquidHash is the network id of a liquid of a depth (0: a source).
func liquidHash(name string, depth byte) uint32 {
	var d []byte
	str := func(s string) {
		d = binary.LittleEndian.AppendUint16(d, uint16(len(s)))
		d = append(d, s...)
	}
	d = append(d, 10, 0, 0, 8)
	str("name")
	str(name)
	d = append(d, 10)
	str("states")
	d = append(d, 3)
	str("liquid_depth")
	d = append(d, depth, 0, 0, 0, 0, 0)
	h := uint32(0x811c9dc5)
	for _, b := range d {
		h ^= uint32(b)
		h *= 0x01000193
	}
	return h
}

// wetBlock is a block that stands in water. On Bedrock the water is a second block in the
// same spot; a server that leaves it out gives the player a pocket of air to fall through.
type wetBlock struct {
	name string
	// The commands that put it into a two-deep column of water at ~ -62 ~ and ~ -61 ~ (%d %d
	// are x and z), Mojang's spelling and Flint's (Java's) where they differ.
	bds, flint []string
	// How many blocks of the column are wet blocks (from y -62 up).
	height int
	// The block under the column.
	floorBDS, floorFlint string
	// The block's state is not the same on every run (Mojang's kelp gets a random age).
	random bool
}

var wetBlocks = []wetBlock{
	{name: "kelp", bds: []string{"setblock %d -62 %d kelp"}, height: 1, random: true},
	{name: "seagrass", bds: []string{"setblock %d -62 %d seagrass"}, height: 1},
	{
		name:   "tall seagrass",
		bds:    []string{`setblock %d -62 %d seagrass ["sea_grass_type"="double_bot"]`, `setblock %d -61 %d seagrass ["sea_grass_type"="double_top"]`},
		flint:  []string{"setblock %d -62 %d tall_seagrass[half=lower]", "setblock %d -61 %d tall_seagrass[half=upper]"},
		height: 2,
	},
	{name: "bubble column that pulls down", height: 2, floorBDS: "magma", floorFlint: "magma_block"},
	{name: "bubble column that pushes up", height: 2, floorBDS: "soul_sand", floorFlint: "soul_sand"},
	{name: "waterlogged slab", bds: []string{"setblock %d -62 %d oak_slab"}, flint: []string{"setblock %d -62 %d oak_slab[waterlogged=true]"}, height: 1},
	{name: "sea pickle", bds: []string{"setblock %d -62 %d sea_pickle"}, height: 1},
	{name: "coral", bds: []string{"setblock %d -62 %d brain_coral"}, height: 1},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "water", What: "kelp, seagrass, bubble columns and waterlogged blocks keep their water, in chunks and in block changes",
		// Well away from every other script (the summon script at 1000, 100 leaves mobs).
		Spot: [2]int{1100, 612},
		Run: func(e *Env) {
			X, Z := e.Scn.Spot[0], e.Scn.Spot[1]
			x, z := float64(X)+0.5, float64(Z)+0.5
			at := func(i int) (int, int) { return X - 8 + 2*i, Z + 3 }
			flint := e.Srv.Kind == "flint"

			// New players appear within ten blocks of the world spawn before they are moved
			// here, and from some of those spots Flint shows them the items the bundle
			// script threw out at once (Mojang's server moves them on before it sends
			// entities), which failed this script by chance: those go first.
			e.Console("kill @e[type=item]")

			// The builder watches the blocks arrive one change at a time.
			b := e.Join("Builder")
			e.Place(b, x, z)
			e.Phase("build")
			// Bubble columns first: Mojang's server grows them on random ticks, which the
			// tests keep off (they would also grow the kelp), so they run for a moment.
			for i, w := range wetBlocks {
				cx, cz := at(i)
				if w.floorBDS != "" {
					floor := w.floorBDS
					if flint {
						floor = w.floorFlint
					}
					e.Console("setblock %d -63 %d %s", cx, cz, floor)
				}
				e.Console("setblock %d -62 %d water", cx, cz)
				e.Console("setblock %d -61 %d water", cx, cz)
			}
			randomTicks := "gamerule randomtickspeed %d"
			if flint {
				randomTicks = "gamerule random_tick_speed %d"
			}
			e.Console(randomTicks, 200)
			b.Ticks(100)
			e.Console(randomTicks, 0)
			for i, w := range wetBlocks {
				cx, cz := at(i)
				cmds := w.bds
				if flint && w.flint != nil {
					cmds = w.flint
				}
				for _, cmd := range cmds {
					e.Console(cmd, cx, cz)
				}
			}
			b.Ticks(20)

			// The diver arrives afterwards and gets the same blocks as chunks.
			e.Phase("arrive")
			d := e.Join("Diver")
			e.Place(d, x+1, z)
			d.Ticks(20)

			// As chunks, the way a player meets them in the sea: both layers of every spot are
			// also compared with Mojang's server, id for id.
			for i, w := range wetBlocks {
				cx, cz := at(i)
				for h := 0; h < w.height; h++ {
					var block, extra uint32
					d.State(func() { block, extra = d.World.Block(cx, -62+h, cz), d.World.Extra(cx, -62+h, cz) })
					name := w.name
					if w.height > 1 {
						name += fmt.Sprintf(" (block %d of %d)", h+1, w.height)
					}
					e.Check(fmt.Sprintf("in a chunk, %s has its water", name), block != airHash && block != waterHash && extra == waterHash,
						"block id %d with %s in its second layer", int32(block), layerName(extra))
					if !w.random {
						e.Measure(fmt.Sprintf("in a chunk, %s: block id", name), float64(block), 0)
					}
					e.Measure(fmt.Sprintf("in a chunk, %s: second layer id", name), float64(extra), 0)
				}
			}
			// As block changes. Mojang's server sends the first layer only and leaves the
			// second to the game, which keeps the water when a block that can hold it replaces
			// water. Flint says what the second layer holds, because Java's rules for which
			// blocks hold water are not the game's; this client takes the layers as sent, so
			// the check is Flint's alone.
			for i, w := range wetBlocks {
				cx, cz := at(i)
				for h := 0; h < w.height; h++ {
					var block, extra uint32
					b.State(func() { block, extra = b.World.Block(cx, -62+h, cz), b.World.Extra(cx, -62+h, cz) })
					name := w.name
					if w.height > 1 {
						name += fmt.Sprintf(" (block %d of %d)", h+1, w.height)
					}
					ok := block != airHash && block != waterHash
					if flint {
						ok = ok && extra == waterHash
					}
					e.Check(fmt.Sprintf("as a block change, %s arrives", name), ok, "block id %d with %s in its second layer", int32(block), layerName(extra))
				}
			}

			// A dry block that replaces a wet one must not keep the water (again Flint says
			// so; Mojang's server leaves it to the game).
			e.Phase("replace")
			for i := range wetBlocks {
				cx, cz := at(i)
				e.Console("setblock %d -62 %d stone", cx, cz)
			}
			b.Ticks(20)
			for _, c := range []*Client{b, d} {
				for i, w := range wetBlocks {
					cx, cz := at(i)
					var block, extra uint32
					c.State(func() { block, extra = c.World.Block(cx, -62, cz), c.World.Extra(cx, -62, cz) })
					ok := block == blockHash("minecraft:stone")
					if flint {
						ok = ok && extra == airHash
					}
					e.Check(fmt.Sprintf("%s sees the stone that replaced %s", c.Name, w.name), ok, "block id %d with %s in its second layer", int32(block), layerName(extra))
				}
			}
		},
	})
}

func layerName(id uint32) string {
	switch id {
	case airHash:
		return "nothing"
	case waterHash:
		return "water"
	}
	return fmt.Sprintf("block id %d", int32(id))
}
