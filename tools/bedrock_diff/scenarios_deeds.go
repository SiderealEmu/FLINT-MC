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

// lying is an item on the ground before the middle: out of a chest that is taken away.
func lying(item string) []string {
	return []string{"setblock X -60 Z chest", "PUT " + item, "setblock X -60 Z air destroy"}
}

// each summons every one of the mobs, side by side.
func each(mobs ...string) (all []string) {
	for i, m := range mobs {
		all = append(all, fmt.Sprintf("summon %s X -60 Z+%d", m, i%6))
	}
	return
}

// What mobs do when nobody fights: the creative player beside them is nobody's prey. (Java's
// /summon makes mobs that pick nothing up unless told so.)
var peace = []deed{
	{name: "a panda and bamboo", ticks: 300, java: append(lying("bamboo"), "summon panda X -60 Z {CanPickUpLoot:1b}"),
		bds: append(lying("bamboo"), "summon panda X -60 Z")},
	{name: "a fox and berries", ticks: 300, java: append(lying("sweet_berries"), "summon fox X -60 Z {CanPickUpLoot:1b}"),
		bds: append(lying("sweet_berries"), "summon fox X -60 Z")},
	{name: "a piglin and gold", ticks: 200, java: append(lying("gold_ingot"), "summon piglin X -60 Z")},
	{name: "a villager and bread", ticks: 200, java: append(lying("bread"), "summon villager X -60 Z", "summon villager X -60 Z+2")},
	{name: "bats under a ceiling", ticks: 400, java: append([]string{"ROOF"}, each("bat", "bat", "bat")...)},
	{name: "a song for parrots and allays", ticks: 200, java: []string{"setblock X -60 Z jukebox", "summon parrot X -60 Z+2", "summon allay X -60 Z+1", "WAIT",
		"setblock X -59 Z hopper", "PUTIN music_disc_cat"}},
	{name: "an armadillo and a zombie", ticks: 200, java: []string{"summon armadillo X -60 Z", "summon zombie X -60 Z+3"}},
	{name: "a trader at night", ticks: 200, java: []string{"summon wandering_trader X -60 Z"}},
	{name: "a villager finds work", ticks: 400, java: []string{"time set 2500", "setblock X -60 Z+2 composter", "summon villager X -60 Z"}},
	{name: "bees and flowers", ticks: 900, java: []string{"time set 1000", "setblock X -60 Z poppy", "setblock X -60 Z+2 poppy", "summon bee X -59 Z", "summon bee X -59 Z+2"}},
	{name: "a wolf begs", ticks: 160, java: []string{"HOLD bone", "summon wolf X -60 Z"}},
	{name: "pigs of the nether turn", ticks: 400, java: []string{"summon piglin X -60 Z", "summon hoglin X -60 Z+4"}},
	{name: "a copper golem at work", ticks: 500, java: []string{"setblock X -60 Z copper_chest", "PUT dirt", "setblock X -60 Z+4 chest", "summon copper_golem X -60 Z+2"}},
	{name: "a shulker peeks", ticks: 300, java: each("shulker", "shulker", "shulker")},
	{name: "a day in the field", ticks: 1500, java: append([]string{"time set 1000"},
		each("camel", "horse", "sniffer", "panda", "fox", "cat", "rabbit", "goat", "turtle", "chicken", "frog", "llama")...)},
	{name: "a night in the field", ticks: 1200, java: each("donkey", "wolf", "ocelot", "strider", "snow_golem", "polar_bear", "armadillo", "mooshroom", "pig", "skeleton_horse", "fox", "cat")},
	{name: "sniffers dig", ticks: 3000, java: append([]string{"time set 1000"}, each("sniffer", "sniffer", "sniffer", "sniffer")...)},
	{name: "frogs and goats leap", ticks: 1500, java: append([]string{"time set 1000", "fill X -60 Z+6 X -60 Z+6 stone", "fill X -60 Z+8 X -59 Z+8 stone"}, each("frog", "frog", "goat", "frog", "goat", "frog")...)},
	{name: "a warden alone", ticks: 1500, java: []string{"summon warden X -60 Z+4"}},
}

// The two bosses. (A dragon away from its island flies around the middle of the world, so what
// it does in a fight is not to be seen here, only that it is there, is hurt and dies.)
var bosses = []deed{
	{name: "a wither comes and fights", ticks: 500, java: []string{"summon wither X -60 Z+2 {Invul:220}"}, bds: []string{"summon wither X -60 Z+2 0 0 minecraft:from_built"}},
	{name: "a wither among cows", ticks: 300, java: append(each("cow", "cow", "cow"), "summon wither X -58 Z+4")},
	{name: "a wither killed", ticks: 60, java: []string{"summon wither X -60 Z+2", "WAIT", "kill @e[type=wither]"}},
	{name: "a dragon comes", ticks: 100, java: []string{"summon ender_dragon X -50 Z+2"}},
	{name: "a dragon killed", ticks: 260, java: []string{"summon ender_dragon X -50 Z+2", "WAIT", "kill @e[type=ender_dragon]"}},
	{name: "a crystal", ticks: 60, java: []string{"summon end_crystal X -60 Z+2"}, bds: []string{"summon ender_crystal X -60 Z+2"}},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "bosses", What: "a wither and a dragon come, fight and die: bars, sounds, events, flags, data (run with -only; DEED and PART as for deeds)",
		Measure: true, Spot: [2]int{1300, 1620},
		Run: func(e *Env) { runDeeds(e, bosses, "survival") },
	}, &Scenario{
		Name: "peace", What: "what mobs do when nobody fights: eat, rest, dance, work, dig (run with -only; DEED and PART as for deeds)",
		Measure: true, Spot: [2]int{1300, 1560},
		Run: func(e *Env) { runDeeds(e, peace, "creative") },
	}, &Scenario{
		Name: "deeds", What: "what mobs do by themselves, in fights and otherwise: sounds, events, flags (run with -only; DEED=wolf picks some, PART=0/4 a quarter of them)",
		Measure: true,
		Spot:    [2]int{1300, 1500},
		Run:     func(e *Env) { runDeeds(e, deeds, "survival") },
	})
}

func runDeeds(e *Env, deeds []deed, mode string) {
	flint := e.Srv.Kind == "flint"
	a := e.Join("Onlooker")
	v := e.Join("Victim")
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	e.Console("gamemode creative Onlooker")
	e.Console("gamemode %s Victim", mode)
	e.Cmd("gamerule domobspawning false")
	// (Mobs that may not grief pick nothing up either.)
	if flint {
		e.Console("gamerule mob_griefing %v", mode == "creative")
	} else {
		e.Console("gamerule mobgriefing %v", mode == "creative")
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
		e.Console("time set 18000")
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
			verb, what, _ := strings.Cut(line, " ")
			switch verb {
			case "WAIT":
				v.Ticks(20)
				continue
			case "PUT", "PUTIN": // into the chest in the middle, or into what stands on it
				y := map[string]int{"PUT": -60, "PUTIN": -59}[verb]
				if flint {
					e.Console("item replace block %d %d %d container.0 with %s 1", sx, y, sz, what)
				} else {
					e.Console("replaceitem block %d %d %d slot.container 0 %s 1", sx, y, sz, what)
				}
				continue
			case "ROOF":
				e.Console("fill %d -57 %d %d -56 %d stone", sx-5, sz-6, sx+5, sz+6)
				continue
			case "HOLD":
				v.selectSlot(max(0, e.giveNew(v, put{item: what + " 1", java: what})))
				continue
			}
			e.Console("%s", fill(line))
		}
		v.Ticks(d.ticks)
		e.Check(d.name, true, "%s", a.deedsOf(mark))
	}
	e.Console("kill @e[type=!player]")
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
		if t := whose(id); t == "wither" || t == "ender_dragon" {
			for k, v := range meta {
				if k != protocol.EntityDataKeyFlags && k != protocol.EntityDataKeyFlagsTwo && fmt.Sprint(v) != "0" {
					said[fmt.Sprintf("%s data %d", t, k)] = true
				}
			}
		}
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
		case *packet.BossEvent:
			said[fmt.Sprintf("bar %d %q colour %d overlay %d", p.EventType, p.BossBarTitle, p.Colour, p.Overlay)] = true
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
