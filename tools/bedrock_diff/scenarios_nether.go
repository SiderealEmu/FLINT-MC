package main

import (
	"fmt"
	"os"
	"strings"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
)

// What the Nether makes of things: water and ice that dry up, beds that blow up, sponges that
// dry, anchors to come back to life at.

// netherCase is something used on the floor of a room there (on the block, if one is set first).
type netherCase struct {
	name, block, bedrock string // the block, and how BDS spells it ("": the same)
	items                string // used one after another; "nothing" is an empty hand
	breaks               bool   // the block is broken in the end
}

var netherCases = []netherCase{
	{name: "water", items: "water_bucket"},
	{name: "fish", items: "cod_bucket"},
	{name: "powder snow", items: "powder_snow_bucket"},
	{name: "wet sponge", items: "wet_sponge"},
	{name: "ice", items: "ice", breaks: true},
	{name: "lava", items: "lava_bucket bucket"},
	{name: "cauldron", block: "cauldron", items: "water_bucket bucket"},
	{name: "slab", block: "oak_slab", items: "water_bucket"},
	{name: "campfire", items: "campfire water_bucket"},
	{name: "anchor", block: "respawn_anchor", items: "glowstone nothing nothing"},
	{name: "bed", items: "red_bed"},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "nether", What: "items used in a room in the Nether: water, ice and wet sponges that dry up, an anchor, a bed that blows up",
		// (Not all blocks: each server has its own Nether, where lava flows.)
		Packets: []string{"LevelSoundEvent", "LevelEvent", "LevelEventGeneric", "PlaySound", "SpawnParticleEffect", "ActorEvent", "Text", "SetSpawnPosition", "BlockEvent", "Animate", "AddActor", "Respawn"},
		Spot:    [2]int{3100, 900},
		Near:    &mgl32.Vec3{3100.5, 100, 900.5},
		Run: func(e *Env) {
			o, c := e.Join("Onlooker"), e.Join("Diver")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			sx, sz := float64(x)+0.5, float64(z)+0.5
			e.Console("gamemode creative %s", c.Name)
			e.Console("gamemode creative %s", o.Name)
			for _, p := range []*Client{c, o} {
				e.send(p, 1, sx, 100, sz)
			}
			c.WaitFor(200, func() bool {
				return c.World.Loaded(x-8, z-8) && c.World.Loaded(x+8, z-8) && c.World.Loaded(x-8, z+8) && c.World.Loaded(x+8, z+8)
			})
			e.in(1, "fill %d 98 %d %d 105 %d obsidian", x-6, z-6, x+6, z+6)
			clean := func() {
				e.in(1, "fill %d 100 %d %d 104 %d air", x-5, z-5, x+5, z+5)
				e.in(1, "fill %d 99 %d %d 99 %d stone", x-5, z-5, x+5, z+5)
				e.in(1, "setblock %d 104 %d glowstone", x, z)
				// (The fish first: what it drops would end up in the diver's hand.)
				e.in(1, "kill @e[type=cod]")
				e.in(1, "kill @e[type=item]")
			}
			clean()
			e.send(o, 1, sx+3, 100, sz)
			e.send(c, 1, sx, 100, sz)
			ok := c.WaitFor(60, func() bool { return c.World.Solid(x, 99, z+2) && !c.World.Solid(x, 100, z+2) })
			e.Check("there is a room", ok, "%s", c.World.Column(x, z+2, 98, 101))
			floor := protocol.BlockPos{int32(x), 99, int32(z + 2)}
			top := protocol.BlockPos{int32(x), 100, int32(z + 2)}
			c.Look(0, 45)
			for _, n := range netherCases {
				if only := os.Getenv("ONLY"); only != "" && !strings.Contains(n.name, only) {
					continue
				}
				e.Phase(n.name + ", get ready")
				clean()
				if n.block != "" {
					b := n.block
					if e.Srv.Kind == "bds" && n.bedrock != "" {
						b = n.bedrock
					}
					e.in(1, "setblock %d 100 %d %s", x, z+2, b)
				}
				c.Ticks(10)
				for i, item := range strings.Fields(n.items) {
					e.Console("clear %s", c.Name)
					if item != "nothing" {
						if item == "red_bed" && e.Srv.Kind == "bds" {
							item = "bed 1 14"
						}
						e.Console("give %s %s", c.Name, item)
						c.WaitFor(20, func() bool { return c.has("minecraft:"+strings.Fields(item)[0]) >= 0 })
					}
					c.selectSlot(0)
					c.Ticks(3)
					e.Phase(fmt.Sprintf("%s: %d %s", n.name, i+1, strings.Fields(n.items)[i]))
					on := floor
					if n.block != "" || i > 0 {
						on = top
					}
					c.useBlock(on, 1, [3]float32{0.5, 1, 0.5})
					c.Ticks(12)
				}
				if n.breaks {
					e.Phase(n.name + " broken")
					c.predictBreak(top, 1)
					c.Ticks(12)
				}
				if n.name == "bed" {
					e.Phase("sleep there")
					c.useBlock(top, 1, [3]float32{0.5, 0.5, 0.5})
					c.Ticks(20)
				}
			}
		},
	})
}
