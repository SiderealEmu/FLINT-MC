package main

import (
	"fmt"
	"math"
	"slices"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// How a player who sneaks, sprints, swims, crawls or glides is shown to the others: the flags,
// the size, and how high above the feet the place is that they are told.

func init() {
	flags := map[uint]string{
		protocol.EntityDataFlagSneaking:           "Sneaking",
		protocol.EntityDataFlagSprinting:          "Sprinting",
		protocol.EntityDataFlagUsingItem:          "UsingItem",
		protocol.EntityDataFlagGliding:            "Gliding",
		protocol.EntityDataFlagSwimming:           "Swimming",
		protocol.EntityDataFlagBlocking:           "Blocking",
		protocol.EntityDataFlagTransitionBlocking: "TransitionBlocking",
		protocol.EntityDataFlagSleeping:           "Sleeping",
		protocol.EntityDataFlagCrawling:           "Crawling",
	}
	look := func(m protocol.EntityMetadata) string {
		var out []string
		one, _ := m[protocol.EntityDataKeyFlags].(int64)
		two, _ := m[protocol.EntityDataKeyFlagsTwo].(int64)
		for bit, name := range flags {
			if bit < 64 && one>>bit&1 != 0 || bit >= 64 && two>>(bit-64)&1 != 0 {
				out = append(out, name)
			}
		}
		slices.Sort(out)
		return fmt.Sprintf("%s, %.3g x %.3g", strings.Join(out, "+"), m[protocol.EntityDataKeyWidth], m[protocol.EntityDataKeyHeight])
	}
	scenarios = append(scenarios, &Scenario{
		Name: "postures", What: "a player sneaks, sprints, swims, crawls and glides: how a bystander sees them (run with -only)",
		Measure: true, Spot: [2]int{2600, 960},
		Run: func(e *Env) {
			a, b := e.Join("Mover"), e.Join("Watcher")
			x, z := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			e.Console("gamemode survival Mover")
			e.Cmd("effect Mover resistance 9999 4 true")
			e.Cmd("effect Mover water_breathing 9999 0 true")
			e.Place(b, float64(x)-7.5, float64(z)+0.5)
			e.Place(a, float64(x)+0.5, float64(z)+0.5)
			seen := protocol.EntityMetadata{}
			b.State(func() {
				for _, ent := range b.Ents {
					if ent.Type == "minecraft:player" {
						for k, v := range ent.Meta {
							seen[k] = v
						}
					}
				}
			})
			scene := func(name string, ticks int, do func()) {
				mark := b.seq()
				e.Phase(name)
				var feet []float64
				do()
				for range ticks {
					a.Ticks(1)
					a.State(func() { feet = append(feet, a.Pos[1]) })
				}
				b.State(func() {
					who := uint64(0)
					for id, ent := range b.Ents {
						if strings.HasSuffix(ent.Type, "Mover") || ent.Type == "minecraft:player" {
							who = id
						}
					}
					if who == 0 {
						e.Check(name, false, "not seen")
						return
					}
					told := ""
					looks := []string{}
					for _, r := range b.recs[mark:] {
						y := float32(math.NaN())
						switch p := r.Pk.(type) {
						case *packet.SetActorData:
							if p.EntityRuntimeID == who {
								for k, v := range p.EntityMetadata {
									seen[k] = v
								}
								if s := look(seen); !slices.Contains(looks, s) {
									looks = append(looks, s)
								}
							}
						case *packet.MovePlayer:
							if r.FromServer && p.EntityRuntimeID == who {
								y = p.Position[1]
							}
						case *packet.MoveActorAbsolute:
							if p.EntityRuntimeID == who {
								y = p.Position[1]
							}
						}
						// The height told goes with the height the player was at then: the one that
						// comes closest to the eyes of somebody who stands.
						if y == y {
							near := math.Inf(1)
							for _, f := range feet {
								if math.Abs(float64(y)-f-1.62) < math.Abs(near-1.62) {
									near = float64(y) - f
								}
							}
							told = fmt.Sprintf("%.1f", near)
						}
					}
					e.Check(name, true, "ends as %s", look(seen))
					e.Check(name+", height told", true, "%s above the feet", told)
					e.Check(name+", on the way", true, "%s", strings.Join(looks, " > "))
				})
			}
			scene("sneaks", 30, func() { a.Hold(Controls{Sneak: true}) })
			scene("stands again", 30, func() { a.Hold(Controls{}) })
			scene("sprints", 30, func() { a.Look(-90, 0); a.Hold(Controls{Forward: 1, Sprint: true}) })
			scene("stops", 30, func() { a.Hold(Controls{}) })
			// A passage one block high.
			e.Place(a, float64(x)+0.5, float64(z)+0.5)
			scene("crawls", 30, func() {
				a.Say(packet.InputFlagStartCrawling)
				a.Ticks(2)
				e.Console("fill %d -59 %d %d -59 %d stone", x-1, z-1, x+1, z+1)
			})
			scene("gets up", 30, func() {
				e.Console("fill %d -59 %d %d -59 %d air", x-1, z-1, x+1, z+1)
				a.Ticks(4)
				a.Say(packet.InputFlagStopCrawling)
			})
			e.Console("fill %d -60 %d %d -56 %d glass", x-3, z-3, x+8, z+3)
			e.Console("fill %d -60 %d %d -57 %d water", x-2, z-2, x+7, z+2)
			e.Console("tp Mover %d.5 -59 %d.5", x, z)
			a.Ticks(20)
			scene("swims", 35, func() {
				a.Hold(Controls{Forward: 1, Sprint: true})
				a.Ticks(1)
				a.Say(packet.InputFlagStartSwimming)
			})
			scene("stops swimming", 30, func() {
				a.Hold(Controls{})
				a.Say(packet.InputFlagStopSwimming)
			})
			e.Console("fill %d -60 %d %d -56 %d air", x-3, z-3, x+8, z+3)
			if e.Srv.Kind == "flint" {
				e.Console("item replace entity Mover armor.chest with elytra")
			} else {
				e.Console("replaceitem entity Mover slot.armor.chest 0 elytra")
			}
			e.Console("tp Mover %d.5 60 %d.5", x, z)
			a.WaitFor(20, func() bool { return a.Pos[1] > 0 })
			a.Ticks(12)
			scene("glides", 30, func() {
				// (The jump key, pressed while falling, opens the wings.)
				a.Look(-90, 20)
				a.Hold(Controls{Jump: true, Forward: 1})
				a.Say(packet.InputFlagStartGliding)
				a.Ticks(2)
				a.Hold(Controls{Forward: 1})
			})
			scene("stops gliding", 50, func() { a.Say(packet.InputFlagStopGliding) })
		},
	})
}

// Say puts a flag into the next input the player sends.
func (c *Client) Say(flag int) {
	c.State(func() { c.says = append(c.says, flag) })
}
