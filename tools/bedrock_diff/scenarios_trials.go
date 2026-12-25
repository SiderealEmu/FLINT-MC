package main

import (
	"fmt"
	"os"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "trials", What: "a vault opened, refused and tried with the wrong thing, a trial spawner woken, beaten and woken by an omen: what a client sees and hears (run with -only; ONLY=vault or spawner picks one)",
		Measure: true,
		Spot:    [2]int{2820, 900},
		Run:     runTrials,
	})
}

// doings is what a client was told since mark of the block at p and of what happens within 12
// blocks of it, in order: equal things in a row are counted. Players' own packets are left out.
func (c *Client) doings(mark int, p protocol.BlockPos) string {
	type line struct {
		what string
		n    int
	}
	var out []line
	var first int64
	kinds := map[uint64]string{}
	near := func(v [3]float32) bool {
		for i := range v {
			if d := v[i] - float32(p[i]); d > 12 || d < -12 {
				return false
			}
		}
		return true
	}
	last := ""
	c.State(func() {
		for _, r := range c.recs[mark:] {
			if !r.FromServer {
				continue
			}
			if first == 0 {
				first = r.Ms
			}
			say := func(format string, a ...any) {
				s := fmt.Sprintf(format, a...)
				for i := max(0, len(out)-3); i < len(out); i++ {
					if out[i].what == s {
						out[i].n++
						return
					}
				}
				out = append(out, line{s, 1})
			}
			rel := func(v [3]float32) string {
				return fmt.Sprintf("(%.1f %.1f %.1f)", v[0]-float32(p[0]), v[1]-float32(p[1]), v[2]-float32(p[2]))
			}
			switch k := r.Pk.(type) {
			case *packet.LevelEvent:
				if near(k.Position) {
					say("event %d/%d %s", k.EventType, k.EventData, rel(k.Position))
				}
			case *packet.LevelSoundEvent:
				if near(k.Position) && k.SoundType != "step" && !strings.HasPrefix(k.SoundType, "ambient") {
					say("sound %s/%d %s", k.SoundType, k.ExtraData, k.EntityType)
				}
			case *packet.PlaySound:
				say("plays %s %.1f %.1f", k.SoundName, k.Volume, k.Pitch)
			case *packet.UpdateBlock:
				if k.Position == p {
					say("block%d %d", k.Layer, k.NewBlockRuntimeID)
				}
			case *packet.BlockEvent:
				if k.Position == p {
					say("block event %d/%d", k.EventType, k.EventData)
				}
			case *packet.BlockActorData:
				if k.Position == p {
					if s := fmt.Sprintf("actor %v", k.NBTData); s != last {
						last = s
						say("%s", s)
					}
				}
			case *packet.AddActor:
				kinds[k.EntityRuntimeID] = strings.TrimPrefix(k.EntityType, "minecraft:")
				say("a %s", kinds[k.EntityRuntimeID])
			case *packet.AddItemActor:
				say("an item")
			case *packet.ActorEvent:
				if t, ok := kinds[k.EntityRuntimeID]; ok {
					say("%s event %d/%d", t, k.EventType, k.EventData)
				}
			case *packet.MobEffect:
				say("effect %d op %d for %d", k.EffectType, k.Operation, k.Duration)
			case *packet.SpawnParticleEffect:
				say("particle %s", k.ParticleName)
			}
		}
	})
	var s []string
	for _, l := range out {
		if l.n > 1 {
			l.what += fmt.Sprintf(" x%d", l.n)
		}
		s = append(s, l.what)
	}
	return strings.Join(s, " | ")
}

func runTrials(e *Env) {
	flint := e.Srv.Kind == "flint"
	only := os.Getenv("ONLY")
	a := e.Join("Raider")
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	at := protocol.BlockPos{sx, -60, sz}
	z := float64(sz) + 0.5
	e.Console("gamemode survival Raider")
	e.Console("difficulty normal")
	e.Console("time set noon")
	e.Place(a, float64(sx)+9.5, z)
	phase := func(name string, ticks int, do func()) {
		m := a.seq()
		e.Phase(name)
		do()
		a.Ticks(ticks)
		e.Check(name, true, "%s", a.doings(m, at))
	}
	hold := func(item string) {
		e.Console("clear Raider")
		e.Console("give Raider %s 3", item)
		slot := -1
		a.WaitFor(40, func() bool { slot = a.has("minecraft:" + item); return slot >= 0 })
		a.selectSlot(max(slot, 0))
		a.Ticks(4)
	}
	use := func() { a.useBlock(at, 5, [3]float32{1, 0.5, 0.5}) }
	if only != "spawner" {
		phase("vault: put there", 10, func() {
			if flint {
				e.Console("setblock %d -60 %d vault[facing=east]", sx, sz)
			} else {
				e.Console(`setblock %d -60 %d vault ["minecraft:cardinal_direction"="east"]`, sx, sz)
			}
		})
		phase("vault: somebody comes", 50, func() { e.Console("tp Raider %.1f -60 %.1f 90 0", float64(sx)+2.5, z) })
		hold("stick")
		phase("vault: a stick", 25, use)
		hold("trial_key")
		phase("vault: the key", 140, use)
		phase("vault: the key again", 25, use)
		phase("vault: they leave", 50, func() { e.Console("tp Raider %.1f -60 %.1f 90 0", float64(sx)+9.5, z) })
		e.Console("kill @e[type=item]")
		e.Console("setblock %d -60 %d air", sx, sz)
		a.Ticks(10)
	}
	if only != "vault" {
		spawning := map[bool]string{true: "gamerule spawn_mobs %s", false: "gamerule domobspawning %s"}[flint]
		phase("spawner: put there", 10, func() { e.Console("setblock %d -60 %d trial_spawner", sx, sz) })
		hold("zombie_spawn_egg")
		e.Console("tp Raider %.1f -60 %.1f 90 0", float64(sx)+2.5, z)
		a.Ticks(10)
		phase("spawner: an egg", 15, use)
		e.Console("effect %s", map[bool]string{true: "give Raider resistance 999 4 true", false: "Raider resistance 999 4 true"}[flint])
		e.Console(spawning, "true")
		phase("spawner: wakes", 60, func() {})
		for i := range 7 {
			phase(fmt.Sprintf("spawner: beaten %d", i+1), 45, func() { e.Console("kill @e[type=zombie]") })
		}
		phase("spawner: rewards", 140, func() {})
		phase("spawner: an omen", 330, func() {
			e.Console("effect %s", map[bool]string{true: "give Raider bad_omen 600 0", false: "Raider bad_omen 600 0"}[flint])
		})
		e.Console(spawning, "false")
		e.Console("setblock %d -60 %d air", sx, sz)
		e.Console("kill @e[type=!player]")
	}
	e.Console("effect %s", map[bool]string{true: "clear Raider", false: "Raider clear"}[flint])
	e.Console("gamemode creative Raider")
}
