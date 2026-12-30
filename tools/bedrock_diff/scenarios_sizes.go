package main

import (
	"fmt"
	"maps"
	"slices"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// How big a player is told that its own body is. The game shrinks it by itself in bed and at
// death, and waits for the server to make it grow again. A player that stays narrower than the
// server has it walks part of the way into blocks, and suffocates in them.

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "sizes", What: "a player sneaks, crawls, swims, glides, rides, changes its game mode and its world and dies: how big it is told to be (run with -only)",
		Measure: true, Spot: [2]int{2600, 1200},
		Run: func(e *Env) {
			a := e.Join("Shrinker")
			x, z := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			fx, fz := float64(x)+0.5, float64(z)+0.5
			flint := e.Srv.Kind == "flint"
			e.Console("gamerule keepinventory true")
			e.Console("gamemode survival %s", a.Name)
			e.Place(a, fx, fz)
			// The game's own idea of its body: as wide as any player's until it is told otherwise.
			w, h, s := float32(0.6), float32(1.8), float32(1)
			scene := func(name string, ticks int, do func()) {
				mark := a.seq()
				e.Phase(name)
				do()
				a.Ticks(ticks)
				var told []string
				a.State(func() {
					for _, r := range a.recs[mark:] {
						p, ok := r.Pk.(*packet.SetActorData)
						if !ok || p.EntityRuntimeID != a.RuntimeID {
							continue
						}
						for _, k := range []struct {
							key  uint32
							name string
							is   *float32
						}{{protocol.EntityDataKeyWidth, "width", &w}, {protocol.EntityDataKeyHeight, "height", &h}, {protocol.EntityDataKeyScale, "scale", &s}} {
							if v, ok := p.EntityMetadata[k.key].(float32); ok {
								*k.is = v
								told = append(told, fmt.Sprintf("%s %.3g", k.name, v))
							}
						}
					}
				})
				e.Check(name, true, "told %s", strings.Join(slices.Compact(told), ", "))
				e.Check("as wide as ever after "+name, w == 0.6 && s == 1, "%.3g x %.3g, scale %.3g", w, h, s)
			}
			scene("sneaking", 10, func() { a.Hold(Controls{Sneak: true}) })
			scene("standing", 10, func() { a.Hold(Controls{}) })
			scene("crawling", 15, func() {
				a.Say(packet.InputFlagStartCrawling)
				a.Ticks(2)
				e.Console("fill %d -59 %d %d -59 %d stone", x-1, z-1, x+1, z+1)
			})
			scene("getting up", 15, func() {
				e.Console("fill %d -59 %d %d -59 %d air", x-1, z-1, x+1, z+1)
				a.Ticks(4)
				a.Say(packet.InputFlagStopCrawling)
			})
			e.Console("fill %d -60 %d %d -56 %d glass", x-3, z-3, x+8, z+3)
			e.Console("fill %d -60 %d %d -57 %d water", x-2, z-2, x+7, z+2)
			scene("swimming", 20, func() {
				a.Look(-90, 0)
				a.Hold(Controls{Forward: 1, Sprint: true})
				a.Ticks(1)
				a.Say(packet.InputFlagStartSwimming)
			})
			scene("stopping to swim", 15, func() {
				a.Hold(Controls{})
				a.Say(packet.InputFlagStopSwimming)
			})
			e.Console("fill %d -60 %d %d -56 %d air", x-3, z-3, x+8, z+3)
			if flint {
				e.Console("item replace entity %s armor.chest with elytra", a.Name)
			} else {
				e.Console("replaceitem entity %s slot.armor.chest 0 elytra", a.Name)
			}
			e.Console("tp %s %.1f -20 %.1f", a.Name, fx, fz)
			a.WaitFor(20, func() bool { return a.Pos[1] > -40 })
			a.Ticks(8)
			scene("gliding", 15, func() {
				a.Hold(Controls{Jump: true, Forward: 1})
				a.Say(packet.InputFlagStartGliding)
				a.Ticks(2)
				a.Hold(Controls{Forward: 1})
			})
			scene("stopping to glide", 15, func() { a.Say(packet.InputFlagStopGliding) })
			a.Hold(Controls{})
			e.Console("gamemode creative %s", a.Name)
			for _, v := range [][2]string{{"minecart", "minecart"}, {"boat", "oak_boat"}, {"horse", "horse"}} {
				e.Place(a, fx, fz)
				if flint {
					e.Console("summon %s %.1f -60 %.1f", v[1], fx+2, fz)
				} else {
					e.Console("summon %s %.1f -60 %.1f", v[0], fx+2, fz)
				}
				a.Ticks(10)
				scene("riding a "+v[0], 15, func() {
					if flint {
						e.Console("execute as @e[type=%s,limit=1] run ride %s mount @s", v[1], a.Name)
					} else {
						e.Console("ride %s start_riding @e[type=%s,c=1] teleport_ride", a.Name, v[0])
					}
				})
				scene("leaving a "+v[0], 15, func() {
					if flint {
						e.Console("ride %s dismount", a.Name)
					} else {
						e.Console("ride %s stop_riding", a.Name)
					}
				})
				if flint {
					e.Console("kill @e[type=%s]", v[1])
				} else {
					e.Console("kill @e[type=%s]", v[0])
				}
			}
			e.Place(a, fx, fz)
			scene("spectating", 10, func() { e.Console("gamemode spectator %s", a.Name) })
			scene("playing again", 10, func() { e.Console("gamemode survival %s", a.Name) })
			die := func(name string) {
				e.Console("kill %s", a.Name)
				a.WaitFor(40, func() bool { return a.Dead })
				a.Ticks(25)
				scene(name, 40, func() {
					a.respawn()
					a.WaitFor(200, func() bool { return a.Health > 0 && a.entering == nil })
				})
			}
			die("dying")
			scene("going to the Nether", 40, func() {
				e.send(a, 1, fx, 100, fz)
				a.WaitFor(200, func() bool { return a.Dimension == 1 && a.entering == nil })
			})
			die("dying in the Nether")
			e.Console("gamerule keepinventory false")
			if !flint {
				return
			}
			// What Mojang's server has not got: the scale attribute (with a pack that makes players
			// twice as big it says scale 2, and the size as ever), and a live update.
			// (Others see it as big: who was there before, and who comes later.)
			big := func(name string, want float32, others ...*Client) {
				got := float32(1)
				a.State(func() {
					if v, ok := a.Meta[protocol.EntityDataKeyScale].(float32); ok {
						got = v
					}
				})
				e.Check(name, got == want, "scale %.3g", got)
				for _, o := range others {
					seen := protocol.EntityMetadata{}
					o.State(func() {
						if en := o.Ents[a.RuntimeID]; en != nil {
							maps.Copy(seen, en.Meta)
						}
					})
					got, _ := seen[protocol.EntityDataKeyScale].(float32)
					e.Check(name+", as "+o.Name+" sees", got == want && seen[protocol.EntityDataKeyWidth] == float32(0.6), "scale %.3g, %v wide", got, seen[protocol.EntityDataKeyWidth])
				}
			}
			waker := e.Join("Waker")
			e.Place(waker, fx+3, fz)
			e.Place(a, fx, fz)
			e.Phase("the scale attribute")
			e.Console("attribute %s scale base set 2", a.Name)
			a.Ticks(10)
			late := e.Join("Latecomer")
			e.Place(late, fx+3, fz+2)
			late.Ticks(10)
			big("told that it is twice as big", 2, waker, late)
			e.Console("attribute %s scale base set 0.5", a.Name)
			a.Ticks(10)
			big("told that it is half as big", 0.5, waker, late)
			e.Console("attribute %s scale base reset", a.Name)
			a.Ticks(10)
			big("told that it is as big as ever", 1, waker, late)
			e.Console("time set midnight")
			e.Console("gamerule players_sleeping_percentage 100")
			e.Console("setblock %d -60 %d red_bed[part=foot,facing=south]", x-2, z-1)
			e.Console("setblock %d -60 %d red_bed[part=head,facing=south]", x-2, z)
			a.Ticks(10)
			a.useBlock(protocol.BlockPos{x - 2, -60, z}, 1, [3]float32{0.5, 0.56, 0.5})
			a.Ticks(10)
			a.State(func() { w, _ = a.Meta[protocol.EntityDataKeyWidth].(float32) })
			e.Check("small in bed before a live update", w == 0.2, "%.3g wide", w)
			e.Phase("a live update")
			mark := a.seq()
			e.Console("upgrade")
			woken := a.WaitFor(400, func() bool {
				return slices.ContainsFunc(a.recs[mark:], func(r Rec) bool {
					p, ok := r.Pk.(*packet.Animate)
					return ok && r.FromServer && p.EntityRuntimeID == a.RuntimeID && p.ActionType == packet.AnimateActionStopSleep
				})
			})
			a.Ticks(20)
			a.State(func() { w, _ = a.Meta[protocol.EntityDataKeyWidth].(float32) })
			e.Check("woken by a live update, and as wide as ever", woken && w == 0.6, "woken %v, %.3g wide", woken, w)
		},
	})
}
