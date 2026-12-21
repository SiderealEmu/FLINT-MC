package main

import (
	"math"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// conduitFrame lists the frame spots around a conduit (vanilla's three rings of sixteen,
// forty-two spots in all), the horizontal ring first.
func conduitFrame() (ring, rest [][3]int32) {
	seen := map[[3]int32]bool{}
	add := func(o [3]int32, to *[][3]int32) {
		if !seen[o] {
			seen[o] = true
			*to = append(*to, o)
		}
	}
	abs := func(v int32) int32 {
		if v < 0 {
			return -v
		}
		return v
	}
	for a := int32(-2); a <= 2; a++ {
		for b := int32(-2); b <= 2; b++ {
			if abs(a) == 2 || abs(b) == 2 {
				add([3]int32{a, 0, b}, &ring)
			}
		}
	}
	for a := int32(-2); a <= 2; a++ {
		for b := int32(-2); b <= 2; b++ {
			if abs(a) == 2 || abs(b) == 2 {
				add([3]int32{0, a, b}, &rest)
				add([3]int32{a, b, 0}, &rest)
			}
		}
	}
	return ring, rest
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "conduit", What: "a conduit in water with a ring of prismarine wakes up, gives a player in the rain its power, and with the whole frame attacks a zombie in the rain",
		Mobs:    []string{"zombie"},
		Packets: []string{"LevelSoundEvent", "BlockActorData", "MobEffect"},
		Spot:    [2]int{60, 220},
		Run: func(e *Env) {
			c := e.Join("Keeper") // a name of its own: a later script's player must not come back with Conduit Power
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			e.Place(c, float64(sx)+0.5, float64(sz)+0.5)
			var y int32
			c.State(func() { y = int32(math.Floor(c.Pos[1] + 0.01)) })
			// The conduit's spot: four blocks east, one up; the water around it rests on the ground.
			px, py, pz := sx+5, y+1, sz
			e.Phase("build")
			e.Console("fill %d %d %d %d %d %d glass", px-2, py-1, pz-2, px+2, py+1, pz+2)
			e.Console("fill %d %d %d %d %d %d water", px-1, py-1, pz-1, px+1, py+1, pz+1)
			ring, rest := conduitFrame()
			for _, o := range ring {
				e.Console("setblock %d %d %d prismarine", px+o[0], py+o[1], pz+o[2])
			}
			e.Console("setblock %d %d %d glass", px, py-1, pz)
			c.Ticks(20)
			e.Phase("give")
			e.Console("give %s conduit 1", c.Name)
			got := c.WaitFor(40, func() bool { return c.has("minecraft:conduit") >= 0 })
			var slot int
			c.State(func() { slot = c.has("minecraft:conduit") })
			e.Check("the conduit arrives", got, "slot %d", slot)
			if !got {
				e.Fail("no conduit")
			}
			c.selectSlot(slot)
			c.Ticks(10)
			e.Phase("place")
			c.placeBlock(protocol.BlockPos{px, py - 1, pz}, 1, slot)
			c.Ticks(10)
			e.Console("setblock %d %d %d water", px, py-1, pz)
			c.Ticks(100)
			e.Phase("rain")
			e.Console("weather rain")
			c.Ticks(100)
			var power bool
			c.State(func() {
				for _, r := range c.recs {
					if m, ok := r.Pk.(*packet.MobEffect); ok && m.EffectType == packet.EffectConduitPower {
						power = true
					}
				}
			})
			e.Check("in the rain the player gets Conduit Power", power, "")
			e.Phase("frame")
			for _, o := range rest {
				e.Console("setblock %d %d %d prismarine", px+o[0], py+o[1], pz+o[2])
			}
			c.Ticks(60)
			e.Phase("zombie")
			// The zombie stands in a cell of glass, open to the rain, four blocks from the conduit.
			zx, zz := px+4, pz+3
			e.Console("fill %d %d %d %d %d %d glass", zx-1, y, zz-1, zx+1, y+2, zz+1)
			e.Console("fill %d %d %d %d %d %d air", zx, y, zz, zx, y+2, zz)
			e.Console("summon zombie %d %d %d", zx, y, zz)
			// A fixed time: Mojang's server hits a target from the check after it picked it,
			// Flint (as Java) at once. Checks come every 40 ticks and a hit takes 4 of the
			// zombie's 20 health: in 90 ticks Mojang's server hits it at least once, Flint at
			// most three times, so it never dies here (160 ticks let Flint's fifth hit kill
			// it on some runs, and Flint plays the death sound Mojang leaves to the game).
			c.Ticks(90)
			var hurt, attack bool
			c.State(func() {
				for _, r := range c.recs {
					if a, ok := r.Pk.(*packet.ActorEvent); ok && a.EventType == packet.ActorEventHurt {
						if d := c.Ents[a.EntityRuntimeID]; d != nil && d.Type == "minecraft:zombie" {
							hurt = true
						}
					}
					if s, ok := r.Pk.(*packet.LevelSoundEvent); ok && s.SoundType == "conduit.attack" {
						attack = true
					}
				}
			})
			e.Check("with the whole frame the conduit hurts a zombie in the rain", hurt, "")
			e.Check("the attack is heard", attack, "")
			e.Phase("broken")
			e.Console("setblock %d %d %d glass", px-2, py, pz)
			for _, o := range rest {
				e.Console("setblock %d %d %d glass", px+o[0], py+o[1], pz+o[2])
			}
			c.Ticks(100)
			c.StopRecording()
			e.Console("weather clear")
			e.Console("kill @e[type=zombie]")
			c.Ticks(5)
			// What the zombie dropped (see clearItems), and the rain fades out over 100
			// ticks: both must be gone before the next script.
			e.Console("kill @e[type=item]")
			c.Ticks(105)
		},
	})
}
