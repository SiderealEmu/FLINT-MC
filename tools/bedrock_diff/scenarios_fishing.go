package main

import (
	"fmt"
	"slices"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Fishing from the cast to the catch: the bobber, its line, the bite, what is pulled out, and
// what a hook does to a mob and on dry land.

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "fishing", What: "a rod is cast into water until something bites, on land and at a cow: what the angler and a bystander hear and see (run with -only)",
		Measure: true, Spot: [2]int{3200, 960},
		Run: func(e *Env) {
			a, b := e.Join("Angler"), e.Join("Bystander")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			x, z := float64(sx)+0.5, float64(sz)+0.5
			for _, n := range []string{"Angler", "Bystander"} {
				e.Console("gamemode survival %s", n)
			}
			e.Place(a, x, z)
			e.Place(b, x-3, z)
			a.Look(0, 25)
			a.Ticks(20)
			e.Cmd("fill %d -63 %d %d -61 %d water", sx-5, sz+2, sx+5, sz+12)
			if e.Srv.Kind == "flint" {
				e.Console("give Angler fishing_rod")
			} else {
				e.Console("give Angler fishing_rod 1 0")
			}
			slot := -1
			a.WaitFor(40, func() bool { slot = a.has("minecraft:fishing_rod"); return slot >= 0 })
			if slot < 0 {
				e.Check("has a rod", false, "")
				return
			}
			a.selectSlot(slot)
			a.Ticks(4)
			e.Console("enchant Angler lure 3")
			a.Ticks(10)
			tell := func(what string, ma, mb int) {
				e.Check(what+", angler", true, "%s", e.tale(a, ma))
				e.Check(what+", bystander", true, "%s", e.tale(b, mb))
			}
			for try := range 3 {
				what := fmt.Sprintf("cast %d", try+1)
				ma, mb := a.seq(), b.seq()
				e.Phase(what)
				a.useHeld(false)
				a.Ticks(40)
				tell(what, ma, mb)
				a.State(func() {
					for _, ent := range a.Ents {
						if ent.Type == "minecraft:fishing_hook" {
							e.Check(what+", where it floats", true, "%.1f %.1f %.1f", float64(ent.Pos[0])-x, ent.Pos[1], float64(ent.Pos[2])-z)
						}
					}
				})
				ma, mb = a.seq(), b.seq()
				e.Phase(what + " waits")
				at := a.seq()
				bit := a.WaitFor(500, func() bool {
					for _, r := range a.recs[at:] {
						if p, ok := r.Pk.(*packet.ActorEvent); ok && (p.EventType == packet.ActorEventFishhookHookTime || p.EventType == packet.ActorEventFishhookBubble) {
							return true
						}
					}
					return false
				})
				tell(what+" waits", ma, mb)
				e.Check(what+", it bites", bit, "")
				ma, mb = a.seq(), b.seq()
				e.Phase(what + " reels in")
				a.Ticks(3)
				a.useHeld(false)
				a.Ticks(40)
				tell(what+" reels in", ma, mb)
			}
			// On dry land.
			e.Cmd("fill %d -63 %d %d -61 %d stone", sx-5, sz+2, sx+5, sz+12)
			a.Ticks(5)
			ma, mb := a.seq(), b.seq()
			e.Phase("on land")
			a.useHeld(false)
			a.Ticks(50)
			tell("on land", ma, mb)
			ma, mb = a.seq(), b.seq()
			e.Phase("on land, back")
			a.useHeld(false)
			a.Ticks(20)
			tell("on land, back", ma, mb)
			// The rod is put away with the line out.
			a.useHeld(false)
			a.Ticks(30)
			ma, mb = a.seq(), b.seq()
			e.Phase("put away")
			a.selectSlot((slot + 1) % 9)
			a.Ticks(20)
			tell("put away", ma, mb)
			a.selectSlot(slot)
			a.Ticks(5)
			// A cow in a pen on the line.
			e.Cmd("kill @e[type=item]")
			e.Cmd("fill %d -60 %d %d -60 %d glass", sx-1, sz+3, sx+1, sz+5)
			e.Cmd("setblock %d -60 %d air", sx, sz+4)
			e.Cmd("summon cow %d -60 %d", sx, sz+4)
			a.Ticks(30)
			a.Look(0, 20)
			a.Ticks(3)
			ma, mb = a.seq(), b.seq()
			e.Phase("at a cow")
			a.useHeld(false)
			a.Ticks(30)
			tell("at a cow", ma, mb)
			ma, mb = a.seq(), b.seq()
			e.Phase("pulls the cow")
			a.useHeld(false)
			a.Ticks(20)
			tell("pulls the cow", ma, mb)
			e.Cmd("kill @e[type=cow]")
			e.Cmd("fill %d -60 %d %d -60 %d air", sx-1, sz+3, sx+1, sz+5)
			e.Cmd("fill %d -63 %d %d -61 %d dirt", sx-5, sz+2, sx+5, sz+12)
		},
	})
}

// tale is what a client was told since `mark`, each thing once, in order.
func (e *Env) tale(c *Client, mark int) string {
	c.mu.Lock()
	defer c.mu.Unlock()
	var out []string
	say := func(format string, a ...any) {
		if s := fmt.Sprintf(format, a...); !slices.Contains(out, s) {
			out = append(out, s)
		}
	}
	short := func(s string) string { return strings.TrimPrefix(s, "minecraft:") }
	who := map[uint64]string{c.RuntimeID: "self"}
	for id, ent := range c.Ents {
		who[id] = short(ent.Type)
	}
	for _, r := range c.recs {
		switch p := r.Pk.(type) {
		case *packet.AddActor:
			who[p.EntityRuntimeID] = short(p.EntityType)
		case *packet.AddItemActor:
			who[p.EntityRuntimeID] = "item"
		}
	}
	data := func(id uint64, m protocol.EntityMetadata) {
		keys := make([]uint32, 0, len(m))
		for k := range m {
			keys = append(keys, k)
		}
		slices.Sort(keys)
		for _, k := range keys {
			switch v := m[k].(type) {
			case int64:
				if name := who[uint64(v)]; v != 0 && name != "" && k != protocol.EntityDataKeyFlags && k != protocol.EntityDataKeyFlagsTwo {
					say("%s data %d=<%s>", who[id], k, name)
					continue
				}
				if k == protocol.EntityDataKeyFlags {
					var on []string
					for b := range 64 {
						if v>>b&1 == 1 {
							on = append(on, entityDataFlagNames[b])
						}
					}
					say("%s flags %s", who[id], strings.Join(on, "+"))
					continue
				}
				say("%s data %d=%d", who[id], k, v)
			default:
				if _, ok := v.(float32); ok && k >= 33 && k <= 35 {
					// (Where the fish is, by chance.)
					say("%s data %d", who[id], k)
					continue
				}
				say("%s data %d=%v", who[id], k, v)
			}
		}
	}
	for _, r := range c.recs[mark:] {
		if !r.FromServer {
			continue
		}
		switch p := r.Pk.(type) {
		case *packet.AddActor:
			say("appears %s", short(p.EntityType))
			data(p.EntityRuntimeID, p.EntityMetadata)
		case *packet.AddItemActor:
			say("appears item, from fishing %v", p.FromFishing)
			data(p.EntityRuntimeID, p.EntityMetadata)
		case *packet.RemoveActor:
			say("%s goes", who[uint64(p.EntityUniqueID)])
		case *packet.TakeItemActor:
			say("%s taken", who[p.ItemEntityRuntimeID])
		case *packet.SetActorData:
			if who[p.EntityRuntimeID] != "player" && p.EntityRuntimeID != c.RuntimeID {
				data(p.EntityRuntimeID, p.EntityMetadata)
			}
		case *packet.SetActorMotion:
			say("%s pushed", who[p.EntityRuntimeID])
		case *packet.LevelSoundEvent:
			if p.SoundType != "step" {
				say("sound %s/%d/%s", p.SoundType, p.ExtraData, short(p.EntityType))
			}
		case *packet.PlaySound:
			say("plays %s", p.SoundName)
		case *packet.LevelEvent:
			say("level %d/%d", p.EventType, p.EventData)
		case *packet.LevelEventGeneric:
			say("generic %d", p.EventID)
		case *packet.ActorEvent:
			say("%s event %d/%d", who[p.EntityRuntimeID], p.EventType, p.EventData)
		case *packet.Animate:
			say("%s swings %d", who[p.EntityRuntimeID], p.ActionType)
		case *packet.SpawnParticleEffect:
			say("particle %s", p.ParticleName)
		case *packet.SpawnExperienceOrb:
			say("orb")
		case *packet.InventorySlot:
			say("slot told")
		case *packet.SetActorLink:
			say("link %d", p.EntityLink.Type)
		}
	}
	return strings.Join(out, ", ")
}
