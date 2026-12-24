package main

import (
	"fmt"
	"os"
	"slices"
	"sort"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// What mobs do by themselves: fight a player or each other, eat, swell, puff up, shake
// themselves dry. For each scene: the sounds, events, flags and particles that come of it. What
// mobs do comes by chance, so what only one of the servers shows is a hint, not yet a difference.

// deed is a scene. X and Z stand for the middle; the victim, a survival player who cannot be
// killed, stands four blocks north of it. `bds` are the lines where Mojang's words differ.
type deed struct {
	name      string
	java, bds []string
	ticks     int
}

// against is a mob, or several, set before the victim.
func against(ticks int, mobs ...string) (all []deed) {
	for _, m := range mobs {
		all = append(all, deed{name: m, java: []string{"summon " + m + " X -60 Z"}, ticks: ticks})
	}
	return
}

// provoked is a mob the victim has hit.
func provoked(ticks int, mobs ...string) (all []deed) {
	for _, m := range mobs {
		all = append(all, deed{name: m + ", hit", ticks: ticks,
			java: []string{"summon " + m + " X -60 Z", "damage @e[type=" + m + ",limit=1] 1 minecraft:player_attack by Victim"},
			bds:  []string{"summon " + m + " X -60 Z", "damage @e[type=" + m + "] 1 entity_attack entity Victim"}})
	}
	return
}

// pair is two mobs that have something to settle.
func pair(ticks int, first, second string) deed {
	return deed{name: first + " and " + second, ticks: ticks, java: []string{"summon " + first + " X -60 Z+2", "summon " + second + " X -60 Z+5"}}
}

var deeds = slices.Concat(
	against(100, "zombie", "husk", "drowned", "zombie_villager", "skeleton", "stray", "bogged", "parched", "wither_skeleton", "spider", "cave_spider",
		"witch", "blaze", "ghast", "slime", "magma_cube", "phantom", "vindicator", "pillager", "ravager", "guardian", "elder_guardian", "shulker",
		"breeze", "creaking", "hoglin", "zoglin", "piglin_brute", "piglin", "endermite", "silverfish", "sulfur_cube"),
	against(60, "creeper"),
	against(240, "warden"),
	provoked(100, "enderman", "wolf", "bee", "llama", "polar_bear", "panda", "dolphin", "goat", "iron_golem", "zombified_piglin", "cow", "rabbit",
		"armadillo", "squid", "glow_squid", "horse", "camel", "turtle", "axolotl", "frog", "fox", "cat", "chicken", "villager", "strider", "sniffer", "allay",
		"parrot", "bat", "pufferfish", "nautilus", "copper_golem", "snow_golem"),
	[]deed{
		pair(120, "cat", "creeper"), pair(140, "wolf", "sheep"), pair(140, "wolf", "skeleton"), pair(140, "fox", "chicken"), pair(140, "ocelot", "chicken"),
		pair(140, "iron_golem", "zombie"), pair(140, "zombie", "villager"), pair(140, "axolotl", "drowned"), pair(140, "snow_golem", "zombie"),
		pair(140, "wither_skeleton", "piglin"), pair(140, "hoglin", "piglin"),
		{name: "lambs eat grass", ticks: 160, java: slices.Repeat([]string{"summon sheep X -60 Z {Age:-24000}"}, 5),
			bds: slices.Repeat([]string{"summon sheep X -60 Z 0 0 minecraft:entity_born"}, 5)},
		{name: "a wet wolf", ticks: 100, java: []string{"setblock X -61 Z water", "summon wolf X -61 Z", "WAIT", "setblock X -61 Z grass_block", "tp @e[type=wolf] X -60 Z"}},
		{name: "a frog and small slimes", ticks: 160, java: []string{"summon frog X -60 Z", "summon slime X -60 Z+2 {Size:0}", "summon slime X -60 Z+1 {Size:0}"},
			bds: []string{"summon frog X -60 Z", "summon slime X -60 Z+2 0 0 spawn_small", "summon slime X -60 Z+1 0 0 spawn_small"}},
	})

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "deeds", What: "what mobs do by themselves, in fights and otherwise: sounds, events, flags (run with -only; DEED=wolf picks some, PART=0/4 a quarter of them)",
		Measure: true,
		Spot:    [2]int{1300, 1500},
		Run: func(e *Env) {
			flint := e.Srv.Kind == "flint"
			a := e.Join("Onlooker")
			v := e.Join("Victim")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			e.Console("gamemode creative Onlooker")
			e.Console("time set 18000")
			e.Cmd("gamerule domobspawning false")
			if flint {
				e.Console("gamerule mob_griefing false")
			} else {
				e.Console("gamerule mobgriefing false")
			}
			e.Place(a, float64(sx)-7.5, float64(sz)+0.5)
			a.Look(-90, 20)
			fill := func(line string) string {
				var out []string
				for _, w := range strings.Fields(line) {
					n, mid := int32(0), ""
					if strings.HasPrefix(line, "summon") || strings.HasPrefix(line, "tp") {
						mid = ".5"
					}
					switch {
					case w == "X":
						w = fmt.Sprint(sx) + mid
					case w == "Z" || strings.HasPrefix(w, "Z+"):
						fmt.Sscanf(w[1:], "%d", &n)
						w = fmt.Sprint(sz+n) + mid
					}
					out = append(out, w)
				}
				if flint {
					return strings.Join(out, " ")
				}
				return strings.ReplaceAll(strings.Join(out, " "), "zombified_piglin", "zombie_pigman")
			}
			part, parts := 0, 1
			fmt.Sscanf(os.Getenv("PART"), "%d/%d", &part, &parts)
			for i, d := range deeds {
				if !strings.Contains(d.name, os.Getenv("DEED")) || i*parts/len(deeds) != part {
					continue
				}
				e.Phase("set up " + d.name)
				e.Console("kill @e[type=!player]")
				e.Console("fill %d -60 %d %d -56 %d air", sx-6, sz-8, sx+6, sz+8)
				e.Console("fill %d -61 %d %d -61 %d grass_block", sx-6, sz-8, sx+6, sz+8)
				e.Cmd("effect Victim clear")
				e.Cmd("effect Victim resistance 9999 4 true")
				e.Cmd("effect Victim instant_health 1 4 true")
				e.Place(v, float64(sx)+0.5, float64(sz)-3.5)
				v.Ticks(10)
				e.Console("kill @e[type=!player]")
				v.Ticks(4)
				mark := a.seq()
				e.Phase(d.name)
				lines := d.java
				if !flint && d.bds != nil {
					lines = d.bds
				}
				for _, line := range lines {
					if line == "WAIT" {
						v.Ticks(20)
						continue
					}
					e.Console("%s", fill(line))
				}
				v.Ticks(d.ticks)
				e.Check(d.name, true, "%s", a.deedsOf(mark))
			}
			e.Console("kill @e[type=!player]")
		},
	})
}

// deedsOf is all that was said of mobs since mark, each thing once.
func (c *Client) deedsOf(mark int) string {
	c.mu.Lock()
	defer c.mu.Unlock()
	said := map[string]bool{}
	short := func(s string) string { return strings.TrimPrefix(s, "minecraft:") }
	types, flags := map[uint64]string{}, map[uint64][2]int64{}
	for id, e := range c.Ents {
		types[id] = short(e.Type)
	}
	whose := func(id uint64) string {
		if t := types[id]; t != "" {
			return t
		}
		return "?"
	}
	look := func(id uint64, meta protocol.EntityMetadata) {
		was := flags[id]
		for i, k := range []uint32{protocol.EntityDataKeyFlags, protocol.EntityDataKeyFlagsTwo} {
			is, ok := meta[k].(int64)
			if !ok {
				continue
			}
			for b := range 64 {
				if is>>b&1 == 1 && was[i]>>b&1 == 0 {
					name := entityDataFlagNames[b+64*i]
					if name == "" {
						name = fmt.Sprint(b + 64*i)
					}
					said[whose(id)+" +"+name] = true
				}
			}
			was[i] = is
		}
		flags[id] = was
	}
	for _, r := range c.recs[mark:] {
		switch p := r.Pk.(type) {
		case *packet.AddActor:
			types[p.EntityRuntimeID] = short(p.EntityType)
			said["comes "+short(p.EntityType)] = true
			look(p.EntityRuntimeID, p.EntityMetadata)
		case *packet.SetActorData:
			look(p.EntityRuntimeID, p.EntityMetadata)
		case *packet.LevelSoundEvent:
			if s := p.SoundType; s != "ambient" && !strings.HasPrefix(s, "ambient.") && s != "step" && s != "disappeared" && s != "reappeared" && s != "undefined" {
				said[fmt.Sprintf("sound %s/%s/%d", short(p.EntityType), s, p.ExtraData)] = true
			}
		case *packet.PlaySound:
			said["plays "+p.SoundName] = true
		case *packet.LevelEventGeneric:
			said[fmt.Sprintf("event %d", p.EventID)] = true
			if p.EventID == 2023 {
				said["trail "+genericEvent(p.SerialisedEventData)] = true
			}
		case *packet.LevelEvent:
			said[fmt.Sprintf("level %d/%d", p.EventType, p.EventData)] = true
		case *packet.ActorEvent:
			said[fmt.Sprintf("event %s %d/%d", whose(p.EntityRuntimeID), p.EventType, p.EventData)] = true
		case *packet.Animate:
			said[fmt.Sprintf("swing %s %d", whose(p.EntityRuntimeID), p.ActionType)] = true
		case *packet.AnimateEntity:
			said["animates "+p.Animation] = true
		case *packet.SpawnParticleEffect:
			said["particle "+p.ParticleName] = true
		case *packet.AddItemActor:
			said["drops "+short(c.itemName(p.Item.Stack.NetworkID))] = true
		case *packet.MobEffect:
			said[fmt.Sprintf("effect %d", p.EffectType)] = true
		case *packet.MobEquipment:
			said[whose(p.EntityRuntimeID)+" holds "+short(c.itemName(p.NewItem.Stack.NetworkID))] = true
		}
	}
	list := make([]string, 0, len(said))
	for s := range said {
		list = append(list, s)
	}
	sort.Strings(list)
	return strings.Join(list, ", ")
}
