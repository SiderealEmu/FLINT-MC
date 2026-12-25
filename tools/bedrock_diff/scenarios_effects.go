package main

import (
	"fmt"
	"math"
	"os"
	"slices"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Every effect on a player: what the player and a bystander are told when it begins, when a
// stronger one replaces it, when it is taken away and when it runs out.

var effectNames = []string{"speed", "slowness", "haste", "mining_fatigue", "strength", "instant_health", "instant_damage", "jump_boost",
	"nausea", "regeneration", "resistance", "fire_resistance", "water_breathing", "invisibility", "blindness", "night_vision", "hunger",
	"weakness", "poison", "wither", "health_boost", "absorption", "saturation", "levitation", "conduit_power", "slow_falling", "bad_omen",
	"hero_of_the_village", "darkness", "trial_omen", "wind_charged", "weaving", "oozing", "infested", "raid_omen", "breath_of_the_nautilus"}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "effects", What: "every effect begins, grows stronger, is taken away and runs out: what the player and a bystander are told (run with -only; EFFECT=poison picks some)",
		Measure: true, Spot: [2]int{2800, 960},
		Run: func(e *Env) {
			a, b := e.Join("Drinker"), e.Join("Bystander")
			x, z := float64(e.Scn.Spot[0]), float64(e.Scn.Spot[1])
			e.Console("gamemode survival Drinker")
			e.Console("gamemode creative Bystander")
			e.Place(a, x+0.5, z+0.5)
			e.Place(b, x-5.5, z+0.5)
			ta, tb := &told{who: a.RuntimeID}, &told{}
			b.State(func() {
				for id, ent := range b.Ents {
					if ent.Type == "minecraft:player" {
						tb.who = id
					}
				}
			})
			a.Ticks(20)
			ta.news(a)
			tb.news(b)
			for _, name := range effectNames {
				if !strings.Contains(name, os.Getenv("EFFECT")) {
					continue
				}
				given := name
				if e.Srv.Kind != "flint" && name == "hero_of_the_village" {
					given = "village_hero"
				}
				step := func(what string, ticks int, cmd string) {
					e.Phase(name + " " + what)
					e.Cmd("%s", cmd)
					a.Ticks(ticks)
					e.Check(name+" "+what+", itself", true, "%s", ta.news(a))
					e.Check(name+" "+what+", bystander", true, "%s", tb.news(b))
				}
				step("begins", 12, "effect Drinker "+given+" 30 0")
				if !strings.HasPrefix(name, "instant") {
					step("grows", 12, "effect Drinker "+given+" 40 1")
					step("is taken away", 12, "effect Drinker clear")
					step("runs out", 32, "effect Drinker "+given+" 1 0")
				}
				// Whole again, for the next.
				e.Cmd("effect Drinker clear")
				e.Place(a, x+0.5, z+0.5)
				e.Cmd("effect Drinker instant_health 1 4 true")
				a.Ticks(12)
				e.Cmd("effect Drinker saturation 1 9 true")
				a.Ticks(25)
				ta.news(a)
				tb.news(b)
			}
			if !strings.Contains("several", os.Getenv("EFFECT")) {
				return
			}
			// Several at once: which come first, how many are shown, and what hides them.
			step := func(what string, ticks int, lines ...string) {
				e.Phase("several, " + what)
				for _, l := range lines {
					e.Cmd("%s", l)
					a.Ticks(3)
				}
				a.Ticks(ticks)
				e.Check("several, "+what+", itself", true, "%s", ta.news(a))
				e.Check("several, "+what+", bystander", true, "%s", tb.news(b))
			}
			step("three", 6, "effect Drinker strength 60 0", "effect Drinker speed 60 0", "effect Drinker haste 60 0")
			step("the middle one goes", 6, "effect Drinker speed 0")
			step("hidden ones", 6, "effect Drinker resistance 60 0 true", "effect Drinker strength 60 1 true")
			step("ten", 6, "effect Drinker night_vision 60 0", "effect Drinker water_breathing 60 0", "effect Drinker slow_falling 60 0",
				"effect Drinker jump_boost 60 0", "effect Drinker weakness 60 0", "effect Drinker slowness 60 0", "effect Drinker speed 60 0",
				"effect Drinker regeneration 60 0", "effect Drinker health_boost 60 0", "effect Drinker absorption 60 0")
			step("all gone", 6, "effect Drinker clear")
			// Fire that does no harm.
			fx, fy, fz := int(x), -60, int(z)
			step("in fire, immune", 20, "effect Drinker fire_resistance 60 0", fmt.Sprintf("setblock %d %d %d fire", fx, fy, fz))
			step("out of it", 30, fmt.Sprintf("setblock %d %d %d air", fx, fy, fz), "effect Drinker clear")
			// A cow in a pen, and somebody who comes to see it later.
			e.Cmd("fill %d -60 %d %d -59 %d glass", fx-4, fz+3, fx-2, fz+5)
			e.Cmd("setblock %d -60 %d air", fx-3, fz+4)
			e.Cmd("setblock %d -59 %d air", fx-3, fz+4)
			e.Cmd("summon cow %d -60 %d", fx-3, fz+4)
			a.Ticks(20)
			tc := &told{}
			a.State(func() {
				for id, ent := range a.Ents {
					if ent.Type == "minecraft:cow" {
						tc.who = id
					}
				}
			})
			tc.news(a)
			cow := func(what string, lines ...string) {
				e.Phase("cow, " + what)
				for _, l := range lines {
					e.Cmd("%s", l)
					a.Ticks(3)
				}
				a.Ticks(8)
				e.Check("cow, "+what, true, "%s", tc.news(a))
			}
			cow("speed", "effect @e[type=cow] speed 60 0")
			cow("two more", "effect @e[type=cow] strength 60 0", "effect @e[type=cow] regeneration 60 0")
			cow("hidden", "effect @e[type=cow] speed 60 1 true")
			cow("invisible", "effect @e[type=cow] invisibility 60 0")
			cow("immune", "effect @e[type=cow] fire_resistance 60 0")
			cow("clear", "effect @e[type=cow] clear")
			cow("omen", "effect @e[type=cow] bad_omen 60 0", "effect @e[type=cow] darkness 60 0", "effect @e[type=cow] raid_omen 60 0")
			cow("clear again", "effect @e[type=cow] clear")
			e.Cmd("effect @e[type=cow] strength 60 0")
			c := e.Join("Newcomer")
			e.Place(c, x+3.5, z+0.5)
			c.Ticks(20)
			c.State(func() {
				for _, ent := range c.Ents {
					if ent.Type == "minecraft:cow" {
						e.Check("newcomer sees the cow", true, "%s", effectBits(ent.Meta[protocol.EntityDataKeyVisibleMobEffects]))
					}
				}
			})
			e.Cmd("effect @e[type=cow] clear")
			e.Cmd("kill @e[type=cow]")
		},
	})
}

// told is what a client knows of a player: the flags, data and attributes, to tell what changed.
type told struct {
	who  uint64
	mark int
	data map[uint32]string
	bits [2]int64
	attr map[string]string
}

// news is what has been said of the player and around it since the last time.
func (t *told) news(c *Client) string {
	c.mu.Lock()
	defer c.mu.Unlock()
	if t.data == nil {
		t.data, t.attr = map[uint32]string{}, map[string]string{}
	}
	var out []string
	say := func(format string, a ...any) {
		if s := fmt.Sprintf(format, a...); !slices.Contains(out, s) {
			out = append(out, s)
		}
	}
	short := func(s string) string { return strings.TrimPrefix(s, "minecraft:") }
	for _, r := range c.recs[t.mark:] {
		switch p := r.Pk.(type) {
		case *packet.MobEffect:
			if p.EntityRuntimeID == t.who {
				say("effect op%d %d amp %d for %d particles %v ambient %v", p.Operation, p.EffectType, p.Amplifier, p.Duration, p.Particles, p.Ambient)
			} else {
				say("effect of another op%d %d", p.Operation, p.EffectType)
			}
		case *packet.SetActorData:
			if p.EntityRuntimeID != t.who {
				continue
			}
			keys := make([]uint32, 0, len(p.EntityMetadata))
			for k := range p.EntityMetadata {
				keys = append(keys, k)
			}
			slices.Sort(keys)
			for _, k := range keys {
				v := p.EntityMetadata[k]
				if k == protocol.EntityDataKeyFlags || k == protocol.EntityDataKeyFlagsTwo {
					i := 0
					if k == protocol.EntityDataKeyFlagsTwo {
						i = 1
					}
					is, _ := v.(int64)
					for b := range 64 {
						if (is^t.bits[i])>>b&1 == 1 {
							say("flag %s=%d", entityDataFlagNames[b+64*i], is>>b&1)
						}
					}
					t.bits[i] = is
				} else if s := fmt.Sprint(v); s != t.data[k] {
					t.data[k] = s
					if k == protocol.EntityDataKeyVisibleMobEffects {
						s = effectBits(v)
					}
					say("data %d=%s", k, s)
				}
			}
		case *packet.UpdateAttributes:
			if p.EntityRuntimeID != t.who {
				continue
			}
			for _, at := range p.Attributes {
				s := fmt.Sprintf("%.4g of %.4g", at.Value, at.Max)
				if s != t.attr[at.Name] {
					t.attr[at.Name] = s
					say("%s %s", short(at.Name), s)
				}
			}
		case *packet.LevelSoundEvent:
			say("sound %s/%d/%s", p.SoundType, p.ExtraData, short(p.EntityType))
		case *packet.PlaySound:
			say("plays %s", p.SoundName)
		case *packet.LevelEvent:
			say("level %d/%d", p.EventType, p.EventData)
		case *packet.LevelEventGeneric:
			say("event %d", p.EventID)
		case *packet.ActorEvent:
			say("event %d/%d", p.EventType, p.EventData)
		case *packet.SpawnParticleEffect:
			say("particle %s", p.ParticleName)
		case *packet.SetActorMotion:
			if p.EntityRuntimeID == t.who {
				say("push %.1g", math.Abs(float64(p.Velocity[1])))
			}
		case *packet.Text:
			say("text %s", p.Message)
		case *packet.AddActor:
			say("appears %s", short(p.EntityType))
		}
	}
	t.mark = len(c.recs)
	return strings.Join(out, ", ")
}

// effectBits takes the visible effects of a body apart: seven bits each, the effect's number and
// whether it is ambient.
func effectBits(v any) string {
	n, ok := v.(int64)
	if !ok {
		return fmt.Sprint(v)
	}
	var out []string
	for u := uint64(n); u != 0; u >>= 7 {
		out = append(out, fmt.Sprintf("%d/%d", u>>1&63, u&1))
	}
	return "effects(" + strings.Join(out, " ") + ")"
}
