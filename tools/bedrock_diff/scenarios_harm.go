package main

import (
	"fmt"
	"os"
	"regexp"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// harm is a way in which the surroundings hurt a player.
type harm struct {
	name          string
	java, bedrock []string // what is built (X, Z: where the player stands), Bedrock's way where it differs
	up            float64  // how far above the ground the player is put
	effects       []string // given first
	first         int      // ticks spent three blocks beside it before
	ticks         int
	out           bool // the player is taken out again and watched a little longer
	dies          bool
}

func init() {
	one := func(block string) []string { return []string{"setblock X -60 Z " + block} }
	pit := func(liquid string) []string {
		return []string{"fill X-1 -60 Z-1 X+1 -56 Z+1 glass", "fill X -60 Z X -57 Z " + liquid}
	}
	harms := []harm{
		{name: "fire", java: one("fire"), ticks: 45, out: true},
		{name: "soul fire", java: []string{"setblock X -61 Z soul_sand", "setblock X -60 Z soul_fire"}, ticks: 45, out: true},
		{name: "lava", java: pit("lava"), ticks: 35, out: true},
		{name: "burning, then into water", java: append(pit("water"), "setblock X+3 -60 Z fire"), first: 35, ticks: 25},
		{name: "a campfire", java: one("campfire"), ticks: 45, out: true},
		{name: "a magma block", java: []string{"setblock X -61 Z magma_block"}, bedrock: []string{"setblock X -61 Z magma"}, ticks: 35, out: true},
		{name: "a cactus", java: []string{"setblock X -61 Z sand", "setblock X -60 Z cactus"}, up: 1, ticks: 35, out: true},
		{name: "berries", java: one("sweet_berry_bush[age=3]"), bedrock: one(`sweet_berry_bush ["growth"=3]`), up: 2, ticks: 35},
		{name: "powder snow", java: []string{"fill X -60 Z X -59 Z powder_snow"}, ticks: 220, out: true},
		{name: "drowning", java: pit("water"), ticks: 345, out: true},
		{name: "drowning in the last moment", java: pit("water"), effects: []string{"water_breathing 3 0"}, ticks: 120, out: true},
		{name: "in a wall", java: []string{"fill X -60 Z X -59 Z stone"}, ticks: 35, out: true},
		{name: "a fall of 5", up: 5, ticks: 35},
		{name: "a fall of 12", up: 12, ticks: 40},
		{name: "a fall onto a stalagmite", java: one("pointed_dripstone"), bedrock: one(`pointed_dripstone ["hanging"=false]`), up: 5, ticks: 40},
		{name: "a fall onto hay", java: []string{"setblock X -61 Z hay_block"}, up: 12, ticks: 40},
		{name: "a fall into a web", java: one("cobweb"), bedrock: one("web"), up: 12, ticks: 60},
		{name: "poison", effects: []string{"poison 4 1"}, ticks: 90},
		{name: "wither", effects: []string{"wither 4 1"}, ticks: 90},
		{name: "hunger", effects: []string{"hunger 6 255"}, ticks: 160},
		{name: "dies of a fall", up: 40, ticks: 70, dies: true},
		{name: "dies in lava", java: pit("lava"), effects: []string{"instant_damage 1 1"}, ticks: 50, dies: true},
		{name: "dies in fire", java: one("fire"), effects: []string{"wither 6 2"}, ticks: 120, dies: true},
		{name: "dies with armour and things", effects: []string{"instant_damage 1 3"}, ticks: 60, dies: true},
	}
	scenarios = append(scenarios, &Scenario{
		Name: "harm", What: "a player burns, freezes, drowns, falls, starves and dies: what the player and a bystander see and hear (run with -only; EVENT='fall|lava' picks some)",
		Measure: true, Spot: [2]int{2960, 960},
		Run: func(e *Env) {
			a, b := e.Join("Unlucky"), e.Join("Bystander")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Console("gamemode survival Unlucky")
			e.Console("gamemode creative Bystander")
			e.Cmd("gamerule naturalregeneration false")
			away := func() { e.Place(a, float64(x)+3.5, float64(z)+0.5) }
			away()
			e.Place(b, float64(x)-5.5, float64(z)+0.5)
			ta, tb := &told{who: a.RuntimeID}, &told{}
			b.State(func() {
				for id, ent := range b.Ents {
					if ent.Type == "minecraft:player" {
						tb.who = id
					}
				}
			})
			a.Ticks(70) // Java's three seconds of protection after joining
			for _, h := range harms {
				if only := os.Getenv("EVENT"); only != "" && !regexp.MustCompile(only).MatchString(h.name) {
					continue
				}
				build := h.java
				if e.Srv.Kind != "flint" && h.bedrock != nil {
					build = h.bedrock
				}
				for _, line := range build {
					for i := 3; i > 0; i-- {
						for d, s := range map[int]string{i: fmt.Sprintf("+%d", i), -i: fmt.Sprintf("-%d", i)} {
							line = strings.ReplaceAll(line, "X"+s, fmt.Sprint(x+d))
							line = strings.ReplaceAll(line, "Z"+s, fmt.Sprint(z+d))
						}
					}
					e.Console("%s", strings.NewReplacer("X", fmt.Sprint(x), "Z", fmt.Sprint(z)).Replace(line))
				}
				if strings.Contains(h.name, "armour") {
					e.Cmd("replaceitem entity Unlucky slot.armor.chest 0 iron_chestplate")
					e.Cmd("give Unlucky dirt 3")
				}
				a.Ticks(15 + h.first)
				ta.news(a)
				tb.news(b)
				tell := func(what string) {
					e.Check(h.name+what+", itself", true, "%s", brief(ta.news(a)))
					e.Check(h.name+what+", bystander", true, "%s", brief(tb.news(b)))
				}
				e.Phase(h.name)
				for _, eff := range h.effects {
					e.Cmd("effect Unlucky %s", eff)
				}
				if h.java != nil || h.up > 0 {
					e.Console("tp Unlucky %.1f %.1f %.1f", float64(x)+0.5, -60+h.up, float64(z)+0.5)
				}
				a.Ticks(h.ticks)
				tell("")
				dead := false
				a.State(func() { dead = a.Health <= 0 })
				if dead != h.dies {
					e.Check(h.name+", the player's end", false, "dead: %v", dead)
				}
				if dead {
					e.Phase(h.name + ", again")
					var before int
					a.State(func() { before = a.Respawns })
					a.Send(&packet.Respawn{State: packet.RespawnStateClientReadyToSpawn, EntityRuntimeID: a.RuntimeID})
					a.WaitFor(60, func() bool { return a.Respawns > before })
					a.Send(&packet.PlayerAction{EntityRuntimeID: a.RuntimeID, ActionType: protocol.PlayerActionRespawn})
					a.WaitFor(60, func() bool { return a.Health > 0 })
					a.Ticks(20)
				}
				away()
				if h.out || h.dies {
					a.Ticks(40)
					tell(", again")
				}
				// All put back.
				e.Console("fill %d -60 %d %d -55 %d air", x-3, z-3, x+3, z+3)
				e.Console("setblock %d -61 %d grass_block", x, z)
				e.Cmd("kill @e[type=item]")
				e.Console("setblock %d -60 %d water", x+3, z) // (puts out what still burns)
				a.Ticks(5)
				e.Console("fill %d -60 %d %d -60 %d air", x, z-3, x+6, z+3)
				e.Cmd("effect Unlucky clear")
				e.Cmd("effect Unlucky instant_health 1 4 true")
				a.Ticks(5)
				e.Cmd("effect Unlucky saturation 1 9 true")
				a.Ticks(60)
			}
		},
	})
}

// brief shortens what a client was told: of a number that changes step by step only the first and
// the last value, and nothing of the commands that made it happen.
func brief(news string) string {
	var out []string
	at := map[string]int{}
	first := map[string]string{}
	for _, part := range strings.Split(news, ", ") {
		if strings.Contains(part, "rawtext") || strings.Contains(part, "commands.") || strings.ContainsAny(part, "{}") {
			continue
		}
		part = strings.TrimSpace(part)
		key, value, ok := strings.Cut(part, " of ")
		if ok {
			i := strings.LastIndex(key, " ")
			key, value = key[:i], key[i+1:]
		} else if key, value, ok = strings.Cut(part, "="); !ok || !strings.HasPrefix(key, "data ") {
			out = append(out, part)
			continue
		}
		if i, seen := at[key]; seen {
			out[i] = key + " " + first[key] + " to " + value
		} else {
			at[key], first[key] = len(out), value
			out = append(out, key+" "+value)
		}
	}
	return strings.Join(out, ", ")
}

func init() {
	// A cow that burns: what the script `events` (EVENT=burn) tells of its end.
	burning := []string{"setblock X -61 Z+3 water", "setblock X -62 Z+3 dirt", "setblock X -60 Z fire", "summon cow X -60 Z"}
	eventCases = append(eventCases,
		eventCase{name: "burn: a cow is put into water", java: burning, then: []string{"setblock X -60 Z air", "tp @e[type=cow] X+0.5 -61 Z+3"}, ticks: 20},
		eventCase{name: "burn: it rains on a cow", java: burning, then: []string{"setblock X -60 Z air", "weather rain"}, ticks: 20},
		eventCase{name: "burn: a cow in snow", java: []string{"weather clear", "setblock X -62 Z powder_snow", "setblock X -61 Z powder_snow"}, then: []string{"summon cow X -61 Z"}, ticks: 200},
		eventCase{name: "burn: a cow in lava", java: []string{"setblock X -62 Z lava", "setblock X -61 Z lava"}, then: []string{"summon cow X -61 Z"}, ticks: 60},
	)
}
