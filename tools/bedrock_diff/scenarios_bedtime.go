package main

import (
	"fmt"
	"slices"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Four villagers and two babies, with beds that lie all ways: what a client is
// told when they go to bed at night, what somebody who comes later is told of them, and how they
// get up in the morning.

func init() {
	// The keys that make a sleeper: flags, a player's flags, the bed and which way it lies, size.
	keys := []uint32{26, 28, 29, 53, 54, 38}
	flags := map[uint]string{76: "Sleeping", 24: "Sitting", 23: "Resting"}
	meta := func(m protocol.EntityMetadata) string {
		var out []string
		one, a := m[protocol.EntityDataKeyFlags].(int64)
		two, b := m[protocol.EntityDataKeyFlagsTwo].(int64)
		for bit, name := range flags {
			if bit < 64 && a && one>>bit&1 != 0 || bit >= 64 && b && two>>(bit-64)&1 != 0 {
				out = append(out, name)
			}
		}
		slices.Sort(out)
		for _, k := range keys {
			if v, ok := m[k]; ok {
				out = append(out, fmt.Sprintf("%d=%v", k, v))
			}
		}
		return strings.Join(out, " ")
	}
	scenarios = append(scenarios, &Scenario{
		Name: "bedtime", What: "six villagers go to bed, somebody comes near while they sleep, their chunk is unloaded and loaded, and they get up (run with -only)",
		Measure: true, Spot: [2]int{2300, 900},
		Run: func(e *Env) {
			flint := e.Srv.Kind == "flint"
			a := e.Join("Neighbour")
			x, z := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			e.Console("gamemode creative Neighbour")
			e.Place(a, float64(x)+18.5, float64(z)-7.5)
			e.Console("time set 1000")
			ways := []struct {
				name      string
				direction int
				dx, dz    int32
			}{{"south", 0, 0, 1}, {"west", 1, -1, 0}, {"north", 2, 0, -1}, {"east", 3, 1, 0}, {"south", 0, 0, 1}, {"east", 3, 1, 0}}
			where := func(p [3]float32) string {
				i := (int32(p[0]) - x + 3) / 8
				if i < 0 || i >= int32(len(ways)) {
					return "far away"
				}
				return fmt.Sprintf("%s (%d): %.2f %.2f %.2f", ways[i].name, i, p[0]-float32(x+8*i), p[1], p[2]-float32(z))
			}
			// (One room for all: Mojang's villagers do not mind whose bed is in whose pen, and then
			// cannot get to theirs.)
			e.Console("fill %d -60 %d %d -58 %d glass", x-4, z-4, x+44, z+4)
			e.Console("fill %d -60 %d %d -58 %d air", x-3, z-3, x+43, z+3)
			for i, w := range ways {
				cx := x + 8*int32(i)
				// The pillow is in the middle, the foot next to it. (Mojang's /setblock makes a foot
				// the pillow and adds the other half.)
				if flint {
					e.Console("setblock %d -60 %d red_bed[part=foot,facing=%s]", cx-w.dx, z-w.dz, w.name)
					e.Console("setblock %d -60 %d red_bed[part=head,facing=%s]", cx, z, w.name)
				} else {
					e.Console(`setblock %d -60 %d bed ["direction"=%d,"head_piece_bit"=false]`, cx, z, w.direction)
				}
				baby := ""
				if i > 3 {
					baby = map[bool]string{true: " {Age:-24000}", false: " 0 0 minecraft:entity_born"}[flint]
				}
				e.Console("summon villager %d.5 -60 %d.5%s", cx, z+3, baby)
			}
			// (Mojang's villagers take their time with both.)
			ticks := 300
			if !flint {
				ticks = 500
			}
			e.Phase("by day")
			mark := a.seq()
			a.Ticks(ticks)
			tell := func(phase string, c *Client, mark int) {
				var out []string
				kind := map[uint64]string{}
				last := map[uint64][3]float32{}
				turned := map[uint64]string{}
				c.State(func() {
					for id, n := range c.Ents {
						if strings.Contains(n.Type, "villager") {
							kind[id] = "villager"
						}
					}
					for _, r := range c.recs[mark:] {
						switch p := r.Pk.(type) {
						case *packet.AddActor:
							if strings.Contains(p.EntityType, "villager") {
								kind[p.EntityRuntimeID] = "villager"
								last[p.EntityRuntimeID] = p.Position
								out = append(out, fmt.Sprintf("comes %s, yaw %.0f head %.0f body %.0f, %s", where(p.Position), p.Yaw, p.HeadYaw, p.BodyYaw, meta(p.EntityMetadata)))
							}
						case *packet.MoveActorAbsolute:
							if kind[p.EntityRuntimeID] != "" {
								last[p.EntityRuntimeID] = p.Position
								if phase != "by day" && (phase != "to bed" || p.Flags != 0) {
									out = append(out, fmt.Sprintf("%d at %s, turned %.0f, flags %d", p.EntityRuntimeID, where(p.Position), p.Rotation, p.Flags))
								}
							}
						case *packet.MoveActorDelta:
							if kind[p.EntityRuntimeID] != "" {
								was := last[p.EntityRuntimeID]
								if v, ok := p.PositionX.Value(); ok {
									was[0] = v
								}
								if v, ok := p.PositionY.Value(); ok {
									was[1] = v
								}
								if v, ok := p.PositionZ.Value(); ok {
									was[2] = v
								}
								last[p.EntityRuntimeID] = was
								if v, ok := p.RotationY.Value(); ok {
									turned[p.EntityRuntimeID] = fmt.Sprintf("turned %.0f", v)
								}
								if v, ok := p.RotationYHead.Value(); ok {
									turned[p.EntityRuntimeID] += fmt.Sprintf(" head %.0f", v)
								}
							}
						case *packet.SetActorData:
							if s := meta(p.EntityMetadata); kind[p.EntityRuntimeID] != "" && s != "" {
								out = append(out, fmt.Sprintf("%d %s, %s", p.EntityRuntimeID, where(last[p.EntityRuntimeID]), s))
							}
						case *packet.Animate:
							if kind[p.EntityRuntimeID] != "" {
								out = append(out, fmt.Sprintf("%d animate %d", p.EntityRuntimeID, p.ActionType))
							}
						case *packet.ActorEvent:
							if kind[p.EntityRuntimeID] != "" {
								out = append(out, fmt.Sprintf("%d event %d", p.EntityRuntimeID, p.EventType))
							}
						}
					}
				})
				for i, l := range out {
					// (28 is the bed, of which Mojang's server says nothing: a client keeps it.)
					e.Check(fmt.Sprintf("%s %02d", phase, i), !strings.Contains(l, " 28="), "%s", l)
				}
				i := 0
				for id, p := range last {
					e.Check(fmt.Sprintf("%s ends %02d", phase, i), true, "%d %s %s", id, where(p), turned[id])
					i++
				}
			}
			tell("by day", a, mark)
			e.Phase("to bed")
			mark = a.seq()
			if !flint {
				ticks = 1000
			}
			e.Console("time set 15000") // (Mojang's go to bed at 14000 and get up at 2000.)
			a.Ticks(ticks)
			tell("to bed", a, mark)
			e.Phase("somebody comes")
			b := e.Join("Latecomer")
			e.Place(b, float64(x)+18.5, float64(z)-7.5)
			b.Ticks(40)
			tell("somebody comes", b, 0)
			// Everybody goes far away, so that the chunk is saved, and comes back: those who were
			// loaded asleep must be told as those who lay down while somebody watched.
			e.Phase("comes back")
			b.Close()
			e.Place(a, float64(x)+1500.5, float64(z)-7.5)
			a.Ticks(400)
			mark = a.seq()
			// (First to where they are seen but stand still, if simulation_distance is 3.)
			e.Place(a, float64(x)+18.5, float64(z)-59.5)
			a.Ticks(100)
			e.Place(a, float64(x)+18.5, float64(z)-7.5)
			a.Ticks(100)
			tell("comes back", a, mark)
			e.Phase("morning")
			mark = a.seq()
			e.Console("time set 2500")
			a.Ticks(min(ticks, 400))
			tell("morning", a, mark)
		},
	})
	scenarios = append(scenarios, &Scenario{
		Name: "siesta", What: "a player lies down in a bed and gets up again: what they, somebody who watches and somebody who comes later are told, and how big their body is after each way out of bed (run with -only)",
		Measure: true, Spot: [2]int{2300, 960},
		Run: func(e *Env) {
			flint := e.Srv.Kind == "flint"
			a, b := e.Join("Sleeper"), e.Join("Watcher")
			x, z := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			e.Place(a, float64(x)+1.5, float64(z)+0.5)
			e.Place(b, float64(x)-4.5, float64(z)+0.5)
			bed := protocol.BlockPos{x, -60, z}
			a.Ticks(30)
			e.Console("time set 15000")
			if flint {
				e.Console("gamerule players_sleeping_percentage 100")
				e.Console("setblock %d -60 %d red_bed[part=foot,facing=south]", x, z-1)
				e.Console("setblock %d -60 %d red_bed[part=head,facing=south]", x, z)
			} else {
				e.Console(`setblock %d -60 %d bed ["direction"=0,"head_piece_bit"=false]`, x, z)
			}
			a.Ticks(20)
			tell := func(phase, who string, c *Client, mark int) {
				var out []string
				c.State(func() {
					self := func(id uint64) bool { return c == a && id == a.RuntimeID || c != a && id != c.RuntimeID }
					at := func(p [3]float32) string {
						return fmt.Sprintf("%.2f %.2f %.2f", p[0]-float32(x), p[1], p[2]-float32(z))
					}
					for _, r := range c.recs[mark:] {
						switch p := r.Pk.(type) {
						case *packet.AddPlayer:
							out = append(out, fmt.Sprintf("comes %s, yaw %.0f head %.0f, %s", at(p.Position), p.Yaw, p.HeadYaw, meta(p.EntityMetadata)))
						case *packet.MovePlayer:
							if r.FromServer && self(p.EntityRuntimeID) {
								out = append(out, fmt.Sprintf("at %s, yaw %.0f head %.0f, mode %d", at(p.Position), p.Yaw, p.HeadYaw, p.Mode))
							}
						case *packet.MoveActorAbsolute:
							if self(p.EntityRuntimeID) {
								out = append(out, "at "+at(p.Position))
							}
						case *packet.SetActorData:
							if s := meta(p.EntityMetadata); self(p.EntityRuntimeID) && s != "" {
								out = append(out, s)
							}
						case *packet.Animate:
							if r.FromServer && self(p.EntityRuntimeID) {
								out = append(out, fmt.Sprintf("animate %d", p.ActionType))
							}
						}
					}
				})
				for i, l := range slices.Compact(out) {
					if i < 12 {
						e.Check(fmt.Sprintf("%s, %s %02d", phase, who, i), true, "%s", l)
					}
				}
			}
			e.Phase("lies down")
			ma, mb := a.seq(), b.seq()
			a.useBlock(bed, 1, [3]float32{0.5, 0.56, 0.5})
			a.Ticks(30)
			tell("lies down", "itself", a, ma)
			tell("lies down", "watcher", b, mb)
			e.Phase("somebody comes")
			c := e.Join("Latecomer")
			e.Place(c, float64(x)-4.5, float64(z)+2.5)
			c.Ticks(20)
			tell("somebody comes", "latecomer", c, 0)
			e.Phase("gets up")
			ma, mb = a.seq(), b.seq()
			a.Send(&packet.PlayerAction{EntityRuntimeID: a.RuntimeID, ActionType: protocol.PlayerActionStopSleeping})
			a.Ticks(20)
			tell("gets up", "itself", a, ma)
			tell("gets up", "watcher", b, mb)

			// The game shrinks its own player in bed and stays small unless it is told that it has
			// grown again: then it walks part of the way into blocks and suffocates in them.
			size := func(mark int) string {
				w, h := "?", "?"
				a.State(func() {
					for _, r := range a.recs[mark:] {
						if p, ok := r.Pk.(*packet.SetActorData); ok && p.EntityRuntimeID == a.RuntimeID {
							if v, ok := p.EntityMetadata[protocol.EntityDataKeyWidth]; ok {
								w = fmt.Sprint(v)
							}
							if v, ok := p.EntityMetadata[protocol.EntityDataKeyHeight]; ok {
								h = fmt.Sprint(v)
							}
						}
					}
				})
				return w + " x " + h
			}
			grown := func(how string, mark int) {
				got := size(mark)
				e.Check("grown again after "+how, got == "0.6 x 1.8", "%s", got)
			}
			grown("leaving the bed", ma)
			a.Ticks(60)
			e.Console("gamemode survival %s", a.Name)
			for _, way := range []struct{ how, order string }{
				{"being hurt", fmt.Sprintf("damage %s 1", a.Name)},
				{"the bed is broken", fmt.Sprintf("setblock %d -60 %d air", x, z)},
			} {
				e.Phase(way.how)
				e.Place(a, float64(x)+1.5, float64(z)+0.5)
				a.Ticks(20)
				ma = a.seq()
				a.useBlock(bed, 1, [3]float32{0.5, 0.56, 0.5})
				a.Ticks(30)
				got := size(ma)
				e.Check("small in bed before "+way.how, got == "0.2 x 0.2", "%s", got)
				ma = a.seq()
				e.Console("%s", way.order)
				a.Ticks(20)
				grown(way.how, ma)
			}
			// The morning, which comes when one of them has slept.
			e.Phase("the morning")
			if flint {
				e.Console("setblock %d -60 %d red_bed[part=foot,facing=south]", x, z-1)
				e.Console("setblock %d -60 %d red_bed[part=head,facing=south]", x, z)
				e.Console("gamerule players_sleeping_percentage 1")
			} else {
				e.Console(`setblock %d -60 %d bed ["direction"=0,"head_piece_bit"=false]`, x, z)
				e.Console("gamerule playerssleepingpercentage 1")
			}
			e.Place(a, float64(x)+1.5, float64(z)+0.5)
			a.Ticks(20)
			ma = a.seq()
			a.useBlock(bed, 1, [3]float32{0.5, 0.56, 0.5})
			a.Ticks(160)
			grown("the night", ma)
		},
	})
}
