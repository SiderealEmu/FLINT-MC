package main

import (
	"fmt"
	"math"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Experience: levels given and taken, orbs that lie, come and are taken in, what ore, mobs,
// bottles and a player's death leave, and Mending.

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "xp", What: "levels given and taken, orbs of every source on their way to a player: bar, sounds, orbs, as the player and a bystander hear and see it (run with -only)",
		Measure: true, Spot: [2]int{3968, 1024},
		Run: func(e *Env) {
			a, b := e.Join("Learner"), e.Join("Bystander")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			x, z := float64(sx)+0.5, float64(sz)+0.5
			flint := e.Srv.Kind == "flint"
			for _, n := range []string{"Learner", "Bystander"} {
				e.Console("gamemode survival %s", n)
			}
			e.Place(a, x, z)
			e.Place(b, x-12, z)
			a.Look(0, 25)
			a.Ticks(30)
			step := func(what string, ticks int, do func()) {
				ma, mb := a.seq(), b.seq()
				e.Phase(what)
				do()
				a.Ticks(ticks)
				e.Check(what, true, "%s", e.learnt(a, ma))
				e.Check(what+", bystander", true, "%s", e.learnt(b, mb))
			}
			levels := func(n int) {
				if flint {
					e.Console("xp add Learner %d levels", n)
				} else {
					e.Console("xp %dL Learner", n)
				}
			}
			points := func(n int) {
				if flint {
					e.Console("xp add Learner %d points", n)
				} else {
					e.Console("xp %d Learner", n)
				}
			}
			a.Ticks(70) // (Java plays the sound of a level only 5 seconds after the last, or after joining.)
			step("one level", 15, func() { levels(1) })
			step("the fifth level", 15, func() { levels(4) })
			step("five levels at once, right after", 15, func() { levels(5) })
			a.Ticks(100)
			step("ten more after a while", 15, func() { levels(10) })
			step("levels taken", 15, func() { levels(-13) })
			step("a few points", 15, func() { points(3) })
			step("points for several levels", 15, func() { points(60) })
			step("all levels taken", 15, func() { levels(-100) })

			orb := func(dx, dz float64) {
				if flint {
					e.Console("summon experience_orb %.2f -60 %.2f", x+dx, z+dz)
				} else {
					e.Console("summon xp_orb %.2f -60 %.2f", x+dx, z+dz)
				}
			}
			step("an orb too far away", 40, func() { orb(9.5, 0) })
			step("an orb four blocks away", 60, func() { orb(4, 0) })
			step("an orb at the feet", 30, func() { orb(0, 0.3) })

			e.effect("Learner", "haste", 100, 5)
			pick := e.giveItem(a, "diamond_pickaxe")
			if pick >= 0 {
				a.selectSlot(pick)
			}
			for _, ore := range []string{"coal_ore", "diamond_ore", "mob_spawner=spawner"} {
				bedrock, java, two := strings.Cut(ore, "=")
				if !flint || !two {
					java = bedrock
				}
				at := protocol.BlockPos{int32(sx), -60, int32(sz) + 2}
				e.Cmd("setblock %d -60 %d %s", at[0], at[2], java)
				a.Ticks(10)
				step("digs "+bedrock, 60, func() { a.breakBlock(at, 1, 3) })
			}
			step("a pig killed by hand", 70, func() {
				e.Console("summon pig %.1f -60 %.1f", x, z+2)
				a.Ticks(10)
				if id := e.entity(a, "pig"); id != 0 {
					e.Console("damage @e[type=pig,x=%d,y=-60,z=%d,r=6] 9", sx, sz)
					e.Console("damage @e[type=pig,x=%d,y=-60,z=%d,distance=..6,limit=1] 9", sx, sz)
					a.Ticks(12)
					a.Attack(id)
				}
			})
			if n := e.giveItem(a, "experience_bottle"); n >= 0 {
				a.selectSlot(n)
				a.Look(0, 60)
				a.Ticks(5)
				step("throws a bottle", 70, func() { a.useHeld(false) })
			}
			levels(12)
			a.Ticks(20)
			step("dies", 60, func() { e.Console("kill Learner") })
			step("is born again", 60, func() { a.respawn() })
		},
	})
}

// learnt tells what a player heard and saw of experience since `mark`, the same thing in a row
// counted. Amounts and orbs that go by chance are told as "some".
func (e *Env) learnt(c *Client, mark int) string {
	c.mu.Lock()
	defer c.mu.Unlock()
	orbs := map[uint64]bool{}
	for _, r := range c.recs[:mark] {
		if p, ok := r.Pk.(*packet.AddActor); ok && p.EntityType == "minecraft:xp_orb" {
			orbs[p.EntityRuntimeID] = true
		}
	}
	var out []string
	times := map[string]int{}
	say := func(f string, a ...any) {
		s := fmt.Sprintf(f, a...)
		if times[s]++; times[s] == 1 {
			out = append(out, s)
		}
	}
	round := func(v float32) float64 { return math.Round(float64(v)*100) / 100 }
	for _, r := range c.recs[mark:] {
		if !r.FromServer {
			continue
		}
		switch p := r.Pk.(type) {
		case *packet.AddActor:
			if p.EntityType == "minecraft:xp_orb" {
				orbs[p.EntityRuntimeID] = true
				say("orb appears, value %v, flags %x, box %v %v", p.EntityMetadata[protocol.EntityDataKeyValue], p.EntityMetadata[protocol.EntityDataKeyFlags], p.EntityMetadata[protocol.EntityDataKeyWidth], p.EntityMetadata[protocol.EntityDataKeyHeight])
			}
		case *packet.SpawnExperienceOrb:
			say("orb packet %d", p.ExperienceAmount)
		case *packet.RemoveActor:
			if orbs[uint64(p.EntityUniqueID)] {
				say("orb goes")
			}
		case *packet.TakeItemActor:
			say("something taken, orb %v", orbs[p.ItemEntityRuntimeID])
		case *packet.SetActorMotion:
			if orbs[p.EntityRuntimeID] {
				say("orb pushed")
			}
		case *packet.MoveActorAbsolute:
			if orbs[p.EntityRuntimeID] {
				say("orb moves")
			}
		case *packet.MoveActorDelta:
			if orbs[p.EntityRuntimeID] {
				say("orb moves")
			}
		case *packet.SetActorData:
			if orbs[p.EntityRuntimeID] {
				say("orb data")
			}
		case *packet.UpdateAttributes:
			if p.EntityRuntimeID == c.RuntimeID {
				for _, at := range p.Attributes {
					if strings.HasPrefix(at.Name, "minecraft:player.") && at.Name != "minecraft:player.exhaustion" && at.Name != "minecraft:player.saturation" && at.Name != "minecraft:player.hunger" {
						say("%s %v", strings.TrimPrefix(at.Name, "minecraft:player."), round(at.Value))
					}
				}
			}
		case *packet.LevelSoundEvent:
			if p.SoundType != "step" && p.SoundType != "hit" {
				say("sound %s/%d", p.SoundType, p.ExtraData)
			}
		case *packet.PlaySound:
			say("plays %s", p.SoundName)
		case *packet.LevelEvent:
			if p.EventType != 3600 && p.EventType != 3601 && p.EventType != 3602 {
				say("level %d/%d", p.EventType, p.EventData)
			}
		case *packet.ActorEvent:
			say("event %d/%d", p.EventType, p.EventData)
		}
	}
	for i, s := range out {
		if n := times[s]; n > 1 {
			out[i] = fmt.Sprintf("%s x%d", s, n)
		}
	}
	return strings.Join(out, ", ")
}
