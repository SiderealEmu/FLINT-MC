package main

import (
	"fmt"
	"sort"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "fireworks", What: "rockets with stars, from the hand, from a crossbow and behind a gliding player: how they look, sound and burst (run with -only)",
		Measure: true,
		Spot:    [2]int{1420, 900},
		Run:     runFireworks,
	})
}

// rockets is what a client was told since mark of firework rockets: how each came, what it
// carries, how it moved, its sounds and its burst, in order.
func (c *Client) rockets(mark int) string {
	var out []string
	mine := map[uint64]bool{}
	say := func(format string, a ...any) {
		if s := fmt.Sprintf(format, a...); len(out) == 0 || out[len(out)-1] != s {
			out = append(out, s)
		}
	}
	c.State(func() {
		for _, r := range c.recs[mark:] {
			switch p := r.Pk.(type) {
			case *packet.AddActor:
				if !strings.Contains(p.EntityType, "firework") {
					continue
				}
				mine[p.EntityRuntimeID] = true
				var data []string
				for k, v := range p.EntityMetadata {
					if k != 16 && k != 17 && k != 18 && k != protocol.EntityDataKeyWidth && k != protocol.EntityDataKeyHeight {
						continue
					}
					// (Whose back it is on has a number of the server's own.)
					if n, ok := v.(int64); ok && k == 18 {
						v = n != -1
					}
					data = append(data, fmt.Sprintf("%d=%v", k, v))
				}
				sort.Strings(data)
				say("a rocket %v turned %.0f %.0f", data, p.Pitch, p.Yaw)
			case *packet.ActorEvent:
				if mine[p.EntityRuntimeID] {
					say("event %d/%d", p.EventType, p.EventData)
				}
			case *packet.RemoveActor:
				if mine[uint64(p.EntityUniqueID)] {
					say("gone")
				}
			case *packet.SetActorMotion:
				if mine[p.EntityRuntimeID] {
					say("motion")
				}
			case *packet.MoveActorAbsolute:
				if mine[p.EntityRuntimeID] {
					say("goes")
				}
			case *packet.MoveActorDelta:
				if mine[p.EntityRuntimeID] {
					say("moves")
				}
			case *packet.MovementEffect:
				// (How long one flies is chance.)
				say("effect %d, lasts %v", p.Type, p.Duration > 15 && p.Duration < 35)
			case *packet.LevelSoundEvent:
				if r.FromServer && p.SoundType != "step" {
					say("sound %s/%d", p.SoundType, p.ExtraData)
				}
			case *packet.PlaySound:
				say("plays %s", p.SoundName)
			case *packet.LevelEvent:
				say("level %d", p.EventType)
			}
		}
	})
	return strings.Join(out, ", ")
}

func runFireworks(e *Env) {
	a, b := e.Join("Rocketeer"), e.Join("Gazer")
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Console("gamemode creative Rocketeer")
	e.Console("gamemode creative Gazer")
	e.Place(a, x, z)
	e.Place(b, x-5, z)
	a.Look(0, 30)
	var all, some []creative
	for _, it := range a.creativeItems() {
		if it.name == "firework_rocket" {
			all = append(all, it)
		}
	}
	e.Check("rockets in the creative list", true, "%d", len(all))
	for _, n := range []int{0, 1, 5, 12} {
		if n < len(all) {
			some = append(some, all[n])
		}
	}
	a.takeCreative(some, -101)
	on := protocol.BlockPos{sx, -61, sz + 2}
	for n, it := range some {
		a.selectSlot(n)
		a.Ticks(4)
		ma, mb := a.seq(), b.seq()
		e.Phase("off the ground: " + it.label)
		a.State(func() { e.Check(it.label+", carries", true, "%v", a.held().Stack.NBTData) })
		a.useBlock(on, 1, [3]float32{0.5, 1, 0.5})
		a.Ticks(50)
		e.Check(it.label+", owner", true, "%s", a.rockets(ma))
		e.Check(it.label+", gazer", true, "%s", b.rockets(mb))
	}
	// A crossbow takes the one in the other hand; no command gives that one stars.
	if e.Srv.Kind == "flint" {
		e.Console("item replace entity Rocketeer weapon.offhand with firework_rocket 3")
	} else {
		e.Console("replaceitem entity Rocketeer slot.weapon.offhand 0 firework_rocket 3")
	}
	e.Console("give Rocketeer crossbow")
	a.WaitFor(40, func() bool { return a.has("minecraft:crossbow") >= 0 })
	slot := 0
	a.State(func() { slot = max(0, a.has("minecraft:crossbow")) })
	a.selectSlot(slot)
	a.Look(0, -60)
	a.Ticks(6)
	ma, mb := a.seq(), b.seq()
	e.Phase("crossbow is drawn")
	a.useHeld(true)
	a.Ticks(30)
	a.useHeldAs(protocol.UseItemActionClickAir, false)
	a.letGo()
	a.Ticks(6)
	e.Check("crossbow drawn, owner", true, "%s", a.rockets(ma))
	e.Check("crossbow drawn, gazer", true, "%s", b.rockets(mb))
	a.State(func() { e.Check("crossbow holds", true, "%v", a.held().Stack.NBTData) })
	ma, mb = a.seq(), b.seq()
	e.Phase("crossbow shoots")
	a.useHeld(true)
	a.Ticks(50)
	e.Check("crossbow shot, owner", true, "%s", a.rockets(ma))
	e.Check("crossbow shot, gazer", true, "%s", b.rockets(mb))
	// Out of dispensers, up and to the south.
	for _, d := range []struct{ name, java, bedrock string }{{"up", "[facing=up]", ` ["facing_direction"=1]`}, {"south", "[facing=south]", ` ["facing_direction"=3]`}} {
		at := fmt.Sprintf("%d -60 %d", sx, sz+3)
		if e.Srv.Kind == "flint" {
			e.Console("setblock %s dispenser%s", at, d.java)
			e.Console("item replace block %s container.0 with firework_rocket", at)
		} else {
			e.Console("setblock %s dispenser%s", at, d.bedrock)
			e.Console("replaceitem block %s slot.container 0 firework_rocket", at)
		}
		mb = b.seq()
		e.Phase("dispenser " + d.name)
		e.Console("setblock %d -60 %d redstone_block", sx+1, sz+3)
		b.Ticks(45)
		e.Check("dispenser "+d.name, true, "%s", b.rockets(mb))
		e.Console("setblock %d -60 %d air", sx+1, sz+3)
		e.Console("setblock %s air", at)
	}
	// Behind a player who glides.
	if e.Srv.Kind == "flint" {
		e.Console("item replace entity Rocketeer armor.chest with elytra")
	} else {
		e.Console("replaceitem entity Rocketeer slot.armor.chest 0 elytra")
	}
	e.Console("gamemode survival Rocketeer")
	e.Console("tp Rocketeer %.1f 20 %.1f", x, z)
	a.selectSlot(1)
	a.WaitFor(20, func() bool { return a.Pos[1] > 0 })
	a.Ticks(12)
	a.Look(-90, 0)
	a.Hold(Controls{Jump: true, Forward: 1})
	a.Say(packet.InputFlagStartGliding)
	a.Ticks(2)
	a.Hold(Controls{Forward: 1})
	a.Ticks(6)
	ma, mb = a.seq(), b.seq()
	e.Phase("boost")
	a.useInAir()
	a.Ticks(40)
	e.Check("boost, owner", true, "%s", a.rockets(ma))
	e.Check("boost, gazer", true, "%s", b.rockets(mb))
	a.Hold(Controls{})
	e.Console("clear Rocketeer")
}
