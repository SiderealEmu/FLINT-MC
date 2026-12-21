package main

import (
	"fmt"
	"math"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// The block ids of suspicious sand and gravel by how far they are brushed (0 to 3), and of
// what they crumble to.
var (
	suspiciousSand   = [4]uint32{2154357929, 121406134, 1502994895, 1340528924}
	suspiciousGravel = [4]uint32{623036, 3192988271, 1069068886, 1881416009}
	plainSand        = uint32(138639715)
)

// brushSetup puts a player with a brush next to the scenario's spot and returns the level
// its feet are on and the hotbar slot of the brush.
func brushSetup(e *Env, c *Client, blocks func(y int)) (y, slot int) {
	x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
	e.Place(c, x, z)
	c.State(func() { y = int(math.Floor(c.Pos[1] + 0.01)) })
	e.Phase("place")
	blocks(y)
	c.Ticks(20)
	e.Phase("give")
	e.Console("give %s brush 1", c.Name)
	got := c.WaitFor(40, func() bool { return c.has("minecraft:brush") >= 0 })
	c.State(func() { slot = c.has("minecraft:brush") })
	e.Check("the brush arrives", got, "slot %d", slot)
	if !got {
		e.Fail("no brush")
	}
	c.selectSlot(slot)
	c.Ticks(10)
	return y, slot
}

// heardSound counts a level sound among everything a client was sent.
func heardSound(c *Client, name string) int {
	n := 0
	for _, r := range c.Records() {
		if s, ok := r.Pk.(*packet.LevelSoundEvent); ok && s.SoundType == name {
			n++
		}
	}
	return n
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "brush", What: "a brush on suspicious sand: every stroke, the stages the block shows, the block crumbling, a block left alone covering itself up, what a bystander hears",
		Packets: []string{"UpdateBlock", "BlockActorData", "LevelSoundEvent", "LevelEvent", "CompletedUsingItem"},
		Spot:    [2]int{60, 160},
		Run: func(e *Env) {
			l := e.Join("Listener")
			c := e.Join("Digger")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Place(l, float64(sx)+0.5, float64(sz)-1.5)
			var sand, gravel, stone protocol.BlockPos
			_, slot := brushSetup(e, c, func(y int) {
				sand = protocol.BlockPos{int32(sx + 1), int32(y), int32(sz)}
				gravel = protocol.BlockPos{int32(sx + 1), int32(y), int32(sz + 1)}
				stone = protocol.BlockPos{int32(sx + 1), int32(y), int32(sz - 1)}
				e.Console("setblock %d %d %d suspicious_sand", sand[0], sand[1], sand[2])
				e.Console("setblock %d %d %d suspicious_gravel", gravel[0], gravel[1], gravel[2])
				e.Console("setblock %d %d %d stone", stone[0], stone[1], stone[2])
			})
			at := func(p protocol.BlockPos) (id uint32) {
				c.State(func() { id = c.World.Block(int(p[0]), int(p[1]), int(p[2])) })
				return id
			}
			e.Check("the suspicious sand and gravel are there", at(sand) == suspiciousSand[0] && at(gravel) == suspiciousGravel[0], "block ids %d and %d", at(sand), at(gravel))

			// A tap every twelve ticks: the block takes a stroke every ten at most, so each
			// tap is one stroke.
			shows := map[int]uint32{1: suspiciousSand[1], 3: suspiciousSand[2], 6: suspiciousSand[3], 10: plainSand}
			for n := 1; n <= 10; n++ {
				e.Phase(fmt.Sprintf("stroke %d", n))
				c.placeBlock(sand, 4, slot)
				c.Ticks(12)
				if want, ok := shows[n]; ok {
					e.Check(fmt.Sprintf("stroke %d changes what the sand shows", n), at(sand) == want, "block id %d", at(sand))
				}
				if n == 1 {
					raised := false
					l.State(func() {
						if d := l.Ents[c.RuntimeID]; d != nil {
							f, _ := d.Meta[protocol.EntityDataKeyFlags].(int64)
							raised = f&(1<<protocol.EntityDataFlagUsingItem) != 0
						}
					})
					e.Check("the bystander sees the brush at work", raised, "")
				}
			}
			e.Check("the bystander hears every stroke", heardSound(l, "brush") == 10, "%d", heardSound(l, "brush"))
			e.Check("and the block crumbling", heardSound(l, "brush_completed") == 1 && heardSound(c, "brush_completed") == 1, "%d", heardSound(l, "brush_completed"))

			e.Phase("stone")
			c.placeBlock(stone, 4, slot)
			c.Ticks(12)
			e.Check("a brush on plain stone is only heard", heardSound(l, "brush") == 11, "%d", heardSound(l, "brush"))

			e.Phase("gravel")
			c.placeBlock(gravel, 4, slot)
			c.Ticks(12)
			e.Check("gravel is brushed the same way", at(gravel) == suspiciousGravel[1], "block id %d", at(gravel))
			e.Phase("cover")
			back := c.WaitFor(120, func() bool {
				return c.World.Block(int(gravel[0]), int(gravel[1]), int(gravel[2])) == suspiciousGravel[0]
			})
			e.Check("left alone, the gravel covers itself up again", back, "block id %d", at(gravel))
			// Ten seconds after the first tap the brush is put down for the player.
			over := c.WaitFor(120, func() bool {
				for _, r := range c.recs {
					if _, ok := r.Pk.(*packet.CompletedUsingItem); ok {
						return true
					}
				}
				return false
			})
			e.Check("ten seconds after the first tap the use of the brush is over", over, "")
			c.Ticks(10)
		},
	}, &Scenario{
		Name: "brushfast", What: "a brush held down on suspicious sand (a tap every tick): the block takes a stroke every ten ticks",
		Packets: []string{"LevelEvent"},
		Spot:    [2]int{60, 180},
		Run: func(e *Env) {
			c := e.Join("Digger")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			var sand protocol.BlockPos
			_, slot := brushSetup(e, c, func(y int) {
				sand = protocol.BlockPos{int32(sx + 1), int32(y), int32(sz)}
				e.Console("setblock %d %d %d suspicious_sand", sand[0], sand[1], sand[2])
			})
			e.Phase("hold")
			took := -1
			for t := 0; t < 140; t++ {
				var id uint32
				c.State(func() { id = c.World.Block(int(sand[0]), int(sand[1]), int(sand[2])) })
				if id == plainSand {
					took = t
					break
				}
				c.placeBlock(sand, 4, slot)
				c.Ticks(1)
			}
			e.Check("ten strokes take ninety ticks of holding the brush down", took >= 84 && took <= 102, "%d ticks", took)
			n := heardSound(c, "brush")
			e.Check("the bristles are heard about every nine ticks", n >= 9 && n <= 12, "%d times", n)
			c.Ticks(10)
		},
	})
}
