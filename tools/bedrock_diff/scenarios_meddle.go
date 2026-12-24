package main

import (
	"fmt"
	"os"
	"sort"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Items used on mobs: what the player and a bystander hear and see of it, what the mob looks
// like afterwards and what is left in the hand. Mojang's mobs have a will of their own and
// Flint's stand still, so only what is said within half a second of each click counts, each
// thing once.

// meddleCase is one mob and the items used on it, one after another.
type meddleCase struct {
	mob   string // as both servers name it
	event string // Mojang's server: the spawn event
	calls string // Mojang's server: an event run on it once it stands there
	tag   string // Flint: more data for it
	first string // both: a command run about it before the clicks ("@" stands for the mob)
	tame  string // both: used on it until it is tame, unheard
	items string // used on it in this order
}

var meddleCases = []meddleCase{
	{mob: "sheep", items: "red_dye red_dye shears shears wheat wheat"},
	{mob: "cow", event: "minecraft:spawn_adult", items: "bucket wheat wheat cow_spawn_egg"},
	{mob: "cow", event: "minecraft:entity_born", tag: ",Age:-24000", items: "wheat bucket golden_dandelion golden_dandelion"},
	{mob: "cow", event: "minecraft:spawn_adult", items: "2xwheat"},
	{mob: "sulfur_cube", event: "minecraft:spawn_small", tag: ",Age:-24000", items: "slime_ball"},
	{mob: "mooshroom", event: "minecraft:become_red_adult", items: "bowl bucket poppy shears"},
	{mob: "mooshroom", event: "minecraft:become_brown_adult", tag: `,Type:"brown"`, items: "poppy allium bowl"},
	{mob: "pig", event: "minecraft:spawn_adult", items: "carrot carrot saddle shears"},
	{mob: "chicken", event: "minecraft:ageable_grow_up", items: "wheat_seeds wheat_seeds"},
	{mob: "wolf", tame: "bone", items: "blue_dye beef wolf_armor stick shears stick"},
	{mob: "wolf", tame: "bone", first: "damage @ 10", items: "beef"},
	{mob: "wolf", items: "bone"},
	{mob: "cat", tame: "cod", items: "blue_dye cod"},
	{mob: "cat", items: "cod"},
	{mob: "parrot", items: "wheat_seeds"},
	{mob: "parrot", items: "cookie"},
	{mob: "ocelot", items: "cod"},
	{mob: "fox", event: "minecraft:ageable_grow_up", items: "sweet_berries"},
	{mob: "horse", event: "minecraft:spawn_tame_adult", tag: ",Tame:1b", items: "saddle iron_horse_armor sugar golden_carrot shears shears"},
	{mob: "donkey", event: "minecraft:spawn_tame_adult", tag: ",Tame:1b", items: "chest apple"},
	{mob: "llama", event: "minecraft:spawn_adult", calls: "minecraft:on_tame", tag: ",Tame:1b", items: "white_carpet chest hay_block shears"},
	{mob: "camel", event: "minecraft:spawn_adult", items: "cactus saddle shears"},
	{mob: "axolotl", items: "water_bucket"},
	{mob: "cod", items: "water_bucket"},
	{mob: "tadpole", items: "slime_ball water_bucket"},
	{mob: "frog", items: "slime_ball"},
	{mob: "turtle", event: "minecraft:ageable_grow_up", items: "seagrass"},
	{mob: "panda", event: "minecraft:ageable_grow_up", items: "bamboo"},
	{mob: "strider", event: "minecraft:spawn_adult", items: "warped_fungus saddle shears"},
	{mob: "hoglin", event: "minecraft:spawn_adult", items: "crimson_fungus"},
	{mob: "bee", event: "minecraft:spawn_adult", items: "poppy"},
	{mob: "goat", event: "minecraft:ageable_grow_up", items: "bucket wheat"},
	{mob: "armadillo", event: "minecraft:spawn_adult", items: "brush spider_eye"},
	{mob: "copper_golem", items: "honeycomb honeycomb iron_axe"},
	{mob: "copper_golem", calls: "minecraft:oxidize_copper", tag: `,weather_state:"exposed"`, items: "iron_axe"},
	{mob: "iron_golem", first: "damage @ 40", items: "iron_ingot"},
	{mob: "sniffer", event: "minecraft:spawn_adult", items: "torchflower_seeds"},
	{mob: "piglin", items: "gold_ingot"},
	{mob: "zombie_villager", first: "effect @ weakness", items: "golden_apple"},
	{mob: "creeper", items: "flint_and_steel"},
	{mob: "allay", items: "dirt nothing dirt"},
	{mob: "snow_golem", items: "shears shears"},
	{mob: "bogged", items: "shears shears"},
	{mob: "happy_ghast", event: "minecraft:spawn_adult", items: "white_harness shears snowball"},
	{mob: "nautilus", event: "minecraft:spawn_tame_adult", tag: ",Owner:Meddler", items: "saddle iron_nautilus_armor cod shears"},
	{mob: "nautilus", event: "minecraft:spawn_wild_adult", items: "pufferfish"},
	{mob: "horse", event: "minecraft:spawn_adult", items: "sugar wheat"},
	{mob: "dolphin", items: "cod"},
	{mob: "squid", items: "lead"},
	{mob: "zombie", items: "zombie_spawn_egg"},
	{mob: "rabbit", items: "carrot carrot"},
	{mob: "mule", event: "minecraft:ageable_grow_up", calls: "minecraft:on_tame", tag: ",Tame:1b", items: "chest saddle"},
}

// saidOf lists what a client was told since mark: sounds, sparkles, what the mob does and what
// of its data changed. Things a mob says of its own accord are left out.
func (c *Client) saidOf(mark int, mob uint64, before protocol.EntityMetadata) string {
	c.mu.Lock()
	defer c.mu.Unlock()
	said := map[string]bool{}
	short := func(s string) string { return strings.TrimPrefix(s, "minecraft:") }
	whose := func(id uint64) string {
		switch {
		case id == mob:
			return "mob"
		case c.Ents[id] == nil:
			return "self"
		}
		return short(c.Ents[id].Type)
	}
	for _, r := range c.recs[mark:] {
		switch p := r.Pk.(type) {
		case *packet.LevelSoundEvent:
			if p.SoundType == "ambient" || p.SoundType == "step" || strings.HasPrefix(p.SoundType, "ambient.") || p.SoundType == "fall" ||
				// (Mojang's server says these of everything that flies; no game knows a sound for them.)
				p.SoundType == "disappeared" || p.SoundType == "reappeared" || p.SoundType == "undefined" {
				continue
			}
			said[fmt.Sprintf("sound %s/%d/%s", p.SoundType, p.ExtraData, short(p.EntityType))] = true
		case *packet.PlaySound:
			said["plays "+p.SoundName] = true
		case *packet.LevelEventGeneric:
			said[fmt.Sprintf("event %d", p.EventID)] = true
		case *packet.LevelEvent:
			if p.EventType == 1004 { // (A pitch by chance.)
				p = &packet.LevelEvent{EventType: 1004}
			}
			said[fmt.Sprintf("level %d/%d", p.EventType, p.EventData)] = true
		case *packet.ActorEvent:
			said[fmt.Sprintf("event %s %d/%d", whose(p.EntityRuntimeID), p.EventType, p.EventData)] = true
		case *packet.Animate:
			said[fmt.Sprintf("swing %s %d", whose(p.EntityRuntimeID), p.ActionType)] = true
		case *packet.SpawnParticleEffect:
			said["particle "+p.ParticleName] = true
		case *packet.AddItemActor:
			said["drops "+short(c.itemName(p.Item.Stack.NetworkID))] = true
		case *packet.AddActor:
			said["appears "+short(p.EntityType)] = true
		case *packet.RemoveActor:
			said["one goes"] = true
		case *packet.SetActorLink:
			said[fmt.Sprintf("link %d", p.EntityLink.Type)] = true
		case *packet.ContainerOpen:
			said[fmt.Sprintf("screen %d", p.ContainerType)] = true
		}
	}
	if e := c.Ents[mob]; e != nil {
		for k, v := range e.Meta {
			if k == protocol.EntityDataKeyFlags || k == protocol.EntityDataKeyFlagsTwo {
				was, _ := before[k].(int64)
				is, _ := v.(int64)
				for i := 0; i < 64; i++ {
					if (was^is)>>i&1 == 1 {
						n := i
						if k == protocol.EntityDataKeyFlagsTwo {
							n += 64
						}
						said[fmt.Sprintf("flag %d=%d", n, is>>i&1)] = true
					}
				}
			} else if fmt.Sprint(before[k]) != fmt.Sprint(v) {
				said[fmt.Sprintf("data %d=%v", k, v)] = true
			}
		}
	}
	list := make([]string, 0, len(said))
	for s := range said {
		list = append(list, s)
	}
	sort.Strings(list)
	return strings.Join(list, ", ")
}

// inHand says what a client holds.
func (c *Client) inHand() (s string) {
	c.State(func() {
		if it := c.held().Stack; it.Count > 0 {
			s = fmt.Sprintf("%s x%d", strings.TrimPrefix(c.itemName(it.NetworkID), "minecraft:"), it.Count)
		} else {
			s = "nothing"
		}
	})
	return
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "meddle", What: "items used on mobs of all kinds: feeding, dyeing, shearing, milking, dressing (run with -only)",
		Measure: true,
		Spot:    [2]int{640, 900},
		Run: func(e *Env) {
			flint := e.Srv.Kind == "flint"
			a := e.Join("Meddler")
			b := e.Join("Bystander")
			x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(a, x, z)
			e.Place(b, x-3, z)
			if !flint {
				e.Console("gamerule domobspawning false")
			}
			e.Console("time set 18000")
			only := os.Getenv("MEDDLE")
			for _, m := range meddleCases {
				if only != "" && !strings.Contains(" "+only+" ", " "+m.mob+" ") {
					continue
				}
				e.Phase(m.mob)
				sel := "@e[type=" + m.mob + "]"
				if flint {
					sel = "@e[type=" + m.mob + ",limit=1]"
					e.Console("summon %s %.1f -60 %.1f {NoAI:1b,Silent:0b,Rotation:[90f,0f]%s}", m.mob, x+2, z, m.tag)
				} else if m.mob == "villager" || m.event != "" {
					e.Console("summon %s %.1f -60 %.1f 90 0 %s", m.mob, x+2, z, m.event)
				} else {
					e.Console("summon %s %.1f -60 %.1f 90 0", m.mob, x+2, z)
				}
				find := func(c *Client) (id uint64) {
					c.WaitFor(40, func() bool {
						for i, en := range c.Ents {
							if strings.HasPrefix(strings.TrimPrefix(en.Type, "minecraft:"), m.mob) {
								id = i
								return true
							}
						}
						return false
					})
					return
				}
				ia, ib := find(a), find(b)
				if ia == 0 || ib == 0 {
					e.Check(m.mob+": appears", false, "")
					continue
				}
				if m.calls != "" && !flint {
					e.Console("event entity %s %s", sel, m.calls)
				}
				switch {
				case strings.HasPrefix(m.first, "effect") && flint:
					e.Console("effect give %s weakness 60 0", sel)
				case strings.HasPrefix(m.first, "effect"):
					e.Console("effect %s weakness 60 0", sel)
				case m.first != "":
					e.Console("%s", strings.ReplaceAll(m.first, "@", sel))
				}
				for try := 0; m.tame != "" && try < 40 && !a.metaFlag(ia, protocol.EntityDataFlagTamed); try++ {
					e.Console("clear Meddler")
					e.take(a, "Meddler", m.tame)
					a.useOn(ia)
					a.Ticks(6)
				}
				for i, item := range strings.Fields(m.items) {
					item, pair := strings.CutPrefix(item, "2x")
					if item == "golden_dandelion" {
						a.Ticks(45) // a rest between two of them
					}
					e.Console("clear Meddler")
					if item != "nothing" {
						e.take(a, "Meddler", item)
					}
					if pair {
						e.Console("give Meddler %s", item)
						if flint {
							e.Console("summon %s %.1f -60 %.1f {Rotation:[90f,0f]%s}", m.mob, x+2, z+1, m.tag)
							e.Console("data merge entity %s {NoAI:0b}", sel)
						} else {
							e.Console("summon %s %.1f -60 %.1f 90 0 %s", m.mob, x+2, z+1, m.event)
						}
					}
					a.Ticks(8)
					look := func(c *Client, id uint64) (was protocol.EntityMetadata) {
						was = protocol.EntityMetadata{}
						c.State(func() {
							if en := c.Ents[id]; en != nil {
								for k, v := range en.Meta {
									was[k] = v
								}
							}
						})
						return
					}
					wa, wb := look(a, ia), look(b, ib)
					ma, mb := a.seq(), b.seq()
					a.useOn(ia)
					a.Ticks(10)
					if pair {
						// Another of its kind beside it is fed too: they have a young one.
						var other uint64
						a.State(func() {
							for i, en := range a.Ents {
								if i != ia && strings.TrimPrefix(en.Type, "minecraft:") == m.mob {
									other = i
								}
							}
						})
						if other != 0 {
							a.useOn(other)
						}
						a.Ticks(140)
					}
					what := fmt.Sprintf("%s, %d. %s", m.mob, i+1, item)
					e.Check(what+", hand", true, "%s", a.inHand())
					e.Check(what+", itself", true, "%s", a.saidOf(ma, ia, wa))
					e.Check(what+", bystander", true, "%s", b.saidOf(mb, ib, wb))
				}
				e.Console("kill %s", sel)
				e.Console("kill @e[type=item]")
				a.WaitFor(30, func() bool { return a.Ents[ia] == nil })
				if flint {
					e.Console("kill @e[type=!player]")
				} else {
					e.Console("kill @e[type=!player]")
				}
				a.Ticks(20)
			}
		},
	})
}
