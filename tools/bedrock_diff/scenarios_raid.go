package main

import (
	"fmt"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "zombiedoor", What: "zombies break an oak door down on hard to get at a player (run with -only)",
		Mobs:    []string{"zombie"},
		Measure: true,
		Spot:    [2]int{1240, 1240},
		Run:     runZombieDoor,
	}, &Scenario{
		Name: "raid", What: "Bad Omen starts a raid in a village of three, wave after wave is killed (run with -only)",
		Mobs:    []string{"villager_v2", "pillager", "vindicator", "witch", "ravager", "evocation_illager"},
		Measure: true,
		Spot:    [2]int{1240, 1340},
		Run:     runRaid,
	})
}

// omen joins the survival player both scripts use, with Resistance V, at the script's spot.
func omen(e *Env) *Client {
	c := e.Join("Omen")
	e.Place(c, float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5)
	c.Ticks(20)
	e.Console("difficulty hard")
	e.Console("gamemode survival Omen")
	e.effect("Omen", "resistance", 9999, 4)
	return c
}

func (e *Env) effect(who, name string, secs, amp int) {
	if e.Srv.Kind == "flint" {
		e.Console("effect give %s %s %d %d true", who, name, secs, amp)
	} else {
		e.Console("effect %s %s %d %d true", who, name, secs, amp)
	}
}

// saw reports whether a packet recorded since mark matches.
func (c *Client) saw(mark int, match func(packet.Packet) bool) bool {
	for _, r := range c.recs[mark:] {
		if match(r.Pk) {
			return true
		}
	}
	return false
}

// runZombieDoor builds a corridor one block wide along z, the player at one end, zombies at
// the other and an oak door between them.
func runZombieDoor(e *Env) {
	flint := e.Srv.Kind == "flint"
	c := omen(e)
	e.Console("time set 18000")
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Phase("door")
	e.Console("fill %d -60 %d %d -58 %d stone", sx-1, sz-2, sx+1, sz+20)
	e.Console("fill %d -60 %d %d -59 %d air", sx, sz-1, sx, sz+19)
	mark := c.seq()
	for i := 0; i < 24; i++ {
		if flint {
			if i > 2 {
				break
			}
			e.Console("summon zombie %.1f -60 %.1f {CanBreakDoors:1b,PersistenceRequired:1b}", x, z+18)
		} else {
			e.Console("summon zombie %.1f -60 %.1f", x, z+18)
		}
	}
	// The door falls shut before zombies that have seen the player (Mojang's need to).
	near := c.WaitFor(400, func() bool {
		for _, en := range c.Ents {
			if en.Type == "minecraft:zombie" && float64(en.Pos[2]) < z+10 {
				return true
			}
		}
		return false
	})
	if !near {
		e.Fail("no zombie came")
	}
	if flint {
		e.Console("setblock %d -60 %d oak_door[half=lower,facing=north]", sx, sz+3)
		e.Console("setblock %d -59 %d oak_door[half=upper,facing=north]", sx, sz+3)
	} else {
		// Bedrock's door directions are a quarter turn from Java's; both halves come at once.
		e.Console(`setblock %d -60 %d wooden_door ["upper_block_bit"=false,"minecraft:cardinal_direction"="east"]`, sx, sz+3)
	}
	broken := c.WaitFor(1200, func() bool {
		return c.saw(mark, func(p packet.Packet) bool {
			pk, ok := p.(*packet.LevelEvent)
			return ok && pk.EventType == packet.LevelEventSoundZombieDoorCrash
		})
	})
	c.Ticks(10)
	e.Check("the door breaks", broken, "%s", strings.Join(raidSeen(c, mark), ", "))
	e.Console("kill @e[type=zombie]")
	e.Console("fill %d -60 %d %d -58 %d air", sx-1, sz-2, sx+1, sz+20)
	e.Console("kill @e[type=item]")
}

// runRaid puts down three beds, three villagers and a bell, gives the player Bad Omen and
// kills each wave that comes.
func runRaid(e *Env) {
	flint := e.Srv.Kind == "flint"
	c := omen(e)
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	z := float64(sz) + 0.5
	villager, evoker := "villager_v2", "evocation_illager"
	if flint {
		villager, evoker = "villager", "evoker"
	}
	for i := int32(0); i < 3; i++ {
		bx := sx + 3 + 2*i
		if flint {
			e.Console("setblock %d -60 %d red_bed[part=foot,facing=south]", bx, sz)
			e.Console("setblock %d -60 %d red_bed[part=head,facing=south]", bx, sz+1)
			e.Console("summon villager %d.5 -60 %.1f", bx, z-2)
		} else {
			e.Console(`setblock %d -60 %d bed ["direction"=0,"head_piece_bit"=false]`, bx, sz)
			e.Console("summon villager %d.5 -60 %.1f 0 0 minecraft:become_farmer", bx, z-2)
		}
	}
	e.Console("setblock %d -60 %d bell", sx-2, sz)
	e.effect("@e[type="+villager+"]", "resistance", 9999, 4)
	// By day the villagers walk about and claim the beds.
	e.Console("time set 1000")
	c.Ticks(300)
	e.Phase("raid")
	mark := c.seq()
	e.effect("Omen", "bad_omen", 600, 0)
	horn := func(p packet.Packet) bool {
		switch pk := p.(type) {
		case *packet.LevelSoundEvent:
			return strings.Contains(fmt.Sprint(pk.SoundType), "raid.horn")
		case *packet.PlaySound:
			return strings.Contains(pk.SoundName, "raid")
		}
		return false
	}
	started := c.WaitFor(1500, func() bool { return c.saw(mark, horn) })
	c.Ticks(100)
	e.Check("a raid starts", started, "%s", strings.Join(raidSeen(c, mark), ", "))
	e.Phase("won")
	mark = c.seq()
	won := func(p packet.Packet) bool {
		pk, ok := p.(*packet.BossEvent)
		return ok && strings.Contains(strings.ToLower(pk.BossBarTitle), "victory")
	}
	done := false
	for wave := 0; wave < 9 && !done; wave++ {
		if wave == 0 {
			// The player strikes down the first wave's pillagers, which makes a hero of it.
			if flint {
				e.Console("execute as @e[type=pillager] run damage @s 1000 player_attack by Omen")
			} else {
				e.Console("damage @e[type=pillager] 1000 entity_attack entity Omen")
			}
			c.Ticks(20)
		}
		for _, mob := range []string{"pillager", "vindicator", "witch", "ravager", evoker, "vex"} {
			e.Console("kill @e[type=%s]", mob)
		}
		at := c.seq()
		c.WaitFor(400, func() bool { done = c.saw(mark, won); return done || c.saw(at, horn) })
	}
	c.Ticks(200)
	e.Check("the raid is won", done, "%s", strings.Join(raidSeen(c, mark), ", "))
	e.Console("fill %d -60 %d %d -60 %d air", sx-2, sz, sx+8, sz+1)
	e.Console("kill @e[type=item]")
}

// raidSeen lists the raid's own packets: boss bar, sounds, level and actor events (runs of
// the same line are counted), the player's effects and the raiders' data flags.
func raidSeen(c *Client, mark int) []string {
	var seen []string
	last, n := "", 0
	add := func(format string, a ...any) {
		s := fmt.Sprintf(format, a...)
		if s == last {
			n++
			seen[len(seen)-1] = fmt.Sprintf("%s x%d", s, n)
			return
		}
		seen, last, n = append(seen, s), s, 1
	}
	c.State(func() {
		for _, r := range c.recs[mark:] {
			switch pk := r.Pk.(type) {
			case *packet.BossEvent:
				add("boss type %d %q %.2f colour %d overlay %d", pk.EventType, pk.BossBarTitle, pk.HealthPercentage, pk.Colour, pk.Overlay)
			case *packet.LevelSoundEvent:
				if s := fmt.Sprint(pk.SoundType); !strings.Contains(s, "step") {
					at := ""
					if s == "raid.horn" {
						at = fmt.Sprintf(" at %.1f from %.1f", pk.Position, c.Pos)
					}
					add("sound %s/%s%s", strings.TrimPrefix(pk.EntityType, "minecraft:"), s, at)
				}
			case *packet.PlaySound:
				add("play %s vol %.1f pitch %.2f", pk.SoundName, pk.Volume, pk.Pitch)
			case *packet.LevelEvent:
				add("level event %d/%d", pk.EventType, pk.EventData)
			case *packet.ActorEvent:
				add("event %d/%d", pk.EventType, pk.EventData)
			case *packet.MobEffect:
				add("effect %d op %d amp %d dur %d", pk.EffectType, pk.Operation, pk.Amplifier, pk.Duration)
			case *packet.BlockActorData:
				add("block actor %v", pk.NBTData)
			case *packet.Text:
				add("text %q", pk.Message)
			}
		}
	})
	return seen
}
