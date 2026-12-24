package main

import (
	"fmt"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// How fast blocks give way. The client works out by itself how long it digs, by the numbers of
// its own edition, and Mojang's server tells everybody that pace when the digging starts (level
// event 3600). Where Flint's pace is slower than the client's, a block would come back after it
// was dug.

// digWith are the tools each block is dug with.
var digWith = []string{"", "diamond_pickaxe", "diamond_axe", "diamond_shovel", "diamond_hoe", "shears", "diamond_sword"}

// withoutKin leaves out the blocks that only differ in colour or kind of wood from another one.
func withoutKin(items []creative) []creative {
	have := map[string]bool{}
	for _, it := range items {
		have[it.name] = true
	}
	var left []creative
	for _, it := range items {
		kin := it.item.MetadataValue != 0
		for _, c := range []string{"light_blue_", "light_gray_", "orange_", "magenta_", "yellow_", "lime_", "pink_", "gray_", "cyan_", "purple_", "blue_", "brown_", "green_", "red_", "black_"} {
			if rest, ok := strings.CutPrefix(it.name, c); ok && have["white_"+rest] {
				kin = true
			}
		}
		for _, w := range []string{"spruce_", "birch_", "jungle_", "acacia_", "dark_oak_", "mangrove_", "cherry_", "pale_oak_", "poplar_"} {
			if rest, ok := strings.CutPrefix(it.name, w); ok && have["oak_"+rest] {
				kin = true
			}
		}
		if !kin {
			left = append(left, it)
		}
	}
	return left
}

// digAll puts the items down and digs at each block for two ticks with every tool.
func digAll(e *Env, a, b *Client, some []creative, spots []protocol.BlockPos) {
	for n := range some {
		at := spots[n]
		a.selectSlot(n)
		a.Ticks(2)
		a.useBlock(protocol.BlockPos{at[0], at[1] - 1, at[2]}, 1, [3]float32{0.5, 1, 0.5})
		a.Ticks(2)
	}
	e.Console("clear Builder")
	e.Console("gamemode survival Builder")
	for _, t := range digWith[1:] {
		e.Console("give Builder %s", t)
	}
	a.WaitFor(60, func() bool { return a.has("minecraft:diamond_sword") >= 0 })
	a.Ticks(4)
	pace := make([][]string, len(some))
	for _, t := range digWith {
		slot, name := len(digWith), "hand"
		if t != "" {
			name = strings.TrimPrefix(t, "diamond_")
			a.State(func() { slot = a.has("minecraft:" + t) })
		}
		if slot < 0 || slot > 8 {
			e.Check("tool "+t, false, "not in the hotbar")
			continue
		}
		a.selectSlot(slot)
		a.Ticks(2)
		for n, it := range some {
			at := spots[n]
			mark := b.seq()
			e.Phase(it.label + " with " + name)
			a.QueueBlockAction(protocol.PlayerActionStartBreak, at, 1)
			a.Ticks(2)
			a.QueueBlockAction(protocol.PlayerActionAbortBreak, at, 1)
			a.Ticks(1)
			seen := "-"
			b.State(func() {
				for _, r := range b.recs[mark:] {
					if p, ok := r.Pk.(*packet.LevelEvent); ok && p.EventType == 3600 && p.Position[0] == float32(at[0]) && p.Position[2] == float32(at[2]) {
						seen = fmt.Sprint(p.EventData)
					}
				}
			})
			pace[n] = append(pace[n], name+" "+seen)
		}
	}
	for n, it := range some {
		e.Check(it.label+", pace", true, "%s", strings.Join(pace[n], ", "))
	}
	e.Console("gamemode creative Builder")
}

// What else sets the pace: enchantments, effects, water, being in the air.
var digWays = []struct {
	name   string
	before []string
	water  bool
	air    bool
}{
	{name: "plain"},
	{name: "efficiency 1", before: []string{"enchant Builder efficiency 1"}},
	{name: "efficiency 3", before: []string{"enchant Builder efficiency 3"}},
	{name: "efficiency 5", before: []string{"enchant Builder efficiency 5"}},
	{name: "haste 1", before: []string{"effect Builder haste 60 0 true"}},
	{name: "haste 2", before: []string{"effect Builder haste 60 1 true"}},
	{name: "haste 3", before: []string{"effect Builder haste 60 2 true"}},
	{name: "conduit power 1", before: []string{"effect Builder conduit_power 60 0 true"}},
	{name: "conduit power 2", before: []string{"effect Builder conduit_power 60 1 true"}},
	{name: "haste 2 and conduit power 1", before: []string{"effect Builder haste 60 1 true", "effect Builder conduit_power 60 0 true"}},
	{name: "fatigue 1", before: []string{"effect Builder mining_fatigue 60 0 true"}},
	{name: "fatigue 2", before: []string{"effect Builder mining_fatigue 60 1 true"}},
	{name: "fatigue 3", before: []string{"effect Builder mining_fatigue 60 2 true"}},
	{name: "fatigue 4", before: []string{"effect Builder mining_fatigue 60 3 true"}},
	{name: "haste 2 and fatigue 1", before: []string{"effect Builder haste 60 1 true", "effect Builder mining_fatigue 60 0 true"}},
	{name: "efficiency 3 and haste 2", before: []string{"enchant Builder efficiency 3", "effect Builder haste 60 1 true"}},
	{name: "under water", water: true},
	{name: "under water with aqua affinity", water: true, before: []string{"replaceitem"}},
	{name: "under water, efficiency 3", water: true, before: []string{"enchant Builder efficiency 3"}},
	{name: "in the air", air: true},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "digways", What: "how fast stone, dirt and obsidian give way with enchantments, effects, under water and in the air (run with -only)",
		Measure: true,
		Spot:    [2]int{2100, 900},
		Run:     digWaysRun,
	})
}

func digWaysRun(e *Env) {
	a := e.Join("Builder")
	b := e.Join("Bystander")
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	e.Place(a, float64(sx)+0.5, float64(sz)+0.5)
	e.Place(b, float64(sx)-5.5, float64(sz)+0.5)
	a.Look(0, 30)
	kinds := []string{"stone", "dirt", "obsidian"}
	for _, w := range digWays {
		e.Phase(w.name)
		e.Console("fill %d -60 %d %d -56 %d air", sx-4, sz-5, sx+6, sz+6)
		if w.water {
			// (A basin around the player and what it digs at.)
			e.Console("fill %d -60 %d %d -57 %d glass", sx-3, sz-2, sx+3, sz+4)
			e.Console("fill %d -60 %d %d -57 %d water", sx-2, sz-1, sx+2, sz+3)
		}
		for i, k := range kinds {
			e.Console("setblock %d -60 %d %s", sx-1+int32(i), sz+2, k)
		}
		e.Cmd("effect Builder clear")
		e.Console("clear Builder")
		e.Console("give Builder diamond_pickaxe")
		a.WaitFor(60, func() bool { return a.has("minecraft:diamond_pickaxe") >= 0 })
		if w.name == "under water with aqua affinity" {
			// (Enchanted in the hand, then put on by using it.)
			e.Console("clear Builder")
			e.Console("give Builder diamond_helmet")
			a.WaitFor(60, func() bool { return a.has("minecraft:diamond_helmet") >= 0 })
			e.Console("enchant Builder aqua_affinity 1")
			a.Ticks(5)
			a.useInAir()
			a.Ticks(5)
			e.Console("give Builder diamond_pickaxe")
			a.WaitFor(60, func() bool { return a.has("minecraft:diamond_pickaxe") >= 0 })
		} else {
			for _, line := range w.before {
				e.Cmd("%s", line)
			}
		}
		a.Ticks(15)
		var said []string
		for i, k := range kinds {
			at := protocol.BlockPos{sx - 1 + int32(i), -60, sz + 2}
			mark := b.seq()
			if w.air {
				a.Hold(Controls{Jump: true})
				a.Ticks(4)
				a.Hold(Controls{})
			}
			a.QueueBlockAction(protocol.PlayerActionStartBreak, at, 1)
			a.Ticks(1)
			a.QueueBlockAction(protocol.PlayerActionAbortBreak, at, 1)
			a.Ticks(2)
			seen := "-"
			b.State(func() {
				for _, r := range b.recs[mark:] {
					if p, ok := r.Pk.(*packet.LevelEvent); ok && p.EventType == 3600 {
						seen = fmt.Sprint(p.EventData)
					}
				}
			})
			said = append(said, k+" "+seen)
			a.Ticks(12)
		}
		e.Check(w.name+", pace", true, "%s", strings.Join(said, ", "))
	}
	e.Cmd("effect Builder clear")
	e.Console("fill %d -60 %d %d -56 %d air", sx-4, sz-5, sx+6, sz+6)
}

// A player who holds the button and looks from one block to the next: what becomes of the
// cracks. In which order the game says "given up" and "going on there" differs with how it is
// played, so all orders are tried. A step is `action block`, `+` puts two into one packet.
var digMoves = []struct{ name, steps string }{
	{"given up, then a new start", "start a;crack a*6;abort a;start b;crack b*6;abort b"},
	{"given up and a new start at once", "start a;crack a*6;abort a+start b;crack b*6;abort b"},
	{"given up and going on at once", "start a;crack a*6;abort a+go b;crack b*6;abort b"},
	{"going on, given up in the same packet", "start a;crack a*6;go b+abort a;crack b*6;abort b"},
	{"going on, given up a tick later", "start a;crack a*6;go b;abort a+crack b;crack b*6;abort b"},
	{"only going on", "start a;crack a*6;go b;crack b*6;abort b"},
	{"only a new start", "start a;crack a*6;start b;crack b*6;abort b"},
	{"only cracks there", "start a;crack a*6;crack b*6;abort b"},
	{"there and back", "start a;crack a*4;go b;crack b*4;go a;crack a*6;abort a"},
	{"there and back, each given up", "start a;crack a*4;abort a+go b;crack b*4;abort b+go a;crack a*6;abort a"},
	{"the same block twice", "start a;crack a*4;abort a;start a;crack a*6;abort a"},
	{"the same block twice, never given up", "start a;crack a*4;wait;start a;crack a*6;abort a"},
	{"start and going on", "start a+go a;crack a*6;abort a"},
	{"let go without a word, then another", "start a;crack a*4;wait*12;start b;crack b*6;abort b"},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "digmove", What: "digging that moves from one log to the next: where the cracks are that the digger and a bystander see (run with -only)",
		Measure: true,
		Spot:    [2]int{2100, 900},
		Run: func(e *Env) {
			a := e.Join("Builder")
			b := e.Join("Bystander")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			e.Place(a, float64(sx)+0.5, float64(sz)+0.5)
			e.Place(b, float64(sx)-5.5, float64(sz)+0.5)
			a.Look(0, 30)
			at := map[string]protocol.BlockPos{"a": {sx, -59, sz + 2}, "b": {sx, -60, sz + 2}}
			acts := map[string]int32{"start": protocol.PlayerActionStartBreak, "crack": protocol.PlayerActionCrackBreak,
				"abort": protocol.PlayerActionAbortBreak, "go": protocol.PlayerActionContinueDestroyBlock}
			for _, m := range digMoves {
				e.Phase(m.name)
				for _, p := range at {
					e.Console("setblock %d %d %d air", p[0], p[1], p[2])
					e.Console("setblock %d %d %d oak_log", p[0], p[1], p[2])
				}
				a.Ticks(10)
				ma, mb := a.seq(), b.seq()
				for _, step := range strings.Split(m.steps, ";") {
					times := 1
					if s, n, ok := strings.Cut(step, "*"); ok {
						step = s
						fmt.Sscan(n, &times)
					}
					for range times {
						for _, act := range strings.Split(step, "+") {
							if what, where, ok := strings.Cut(act, " "); ok {
								a.QueueBlockAction(acts[what], at[where], 2)
							}
						}
						a.Ticks(1)
					}
				}
				a.Ticks(6)
				// How long after the first action the digger heard of the cracks.
				var asked, told int64
				a.State(func() {
					for _, r := range a.recs[ma:] {
						switch p := r.Pk.(type) {
						case *packet.PlayerAuthInput:
							if l, ok := p.BlockActions.Value(); ok && asked == 0 && len(l) > 0 {
								asked = r.Ms
							}
						case *packet.LevelEvent:
							if asked != 0 && told == 0 && p.EventType == 3600 {
								told = r.Ms
							}
						}
					}
				})
				e.Check(m.name+", first after ms", true, "%d", told-asked)
				said := func(c *Client, mark int) string {
					var out []string
					c.State(func() {
						for _, r := range c.recs[mark:] {
							p, ok := r.Pk.(*packet.LevelEvent)
							if !ok || p.EventType < 3600 || p.EventType > 3602 {
								continue
							}
							where := "?"
							for n, q := range at {
								if p.Position[1] == float32(q[1]) && p.Position[0] == float32(q[0]) {
									where = n
								}
							}
							what := map[int32]string{3600: "cracks", 3601: "ends", 3602: "pace"}[p.EventType]
							if p.EventData != 0 {
								what += fmt.Sprintf(" %d", p.EventData)
							}
							out = append(out, where+" "+what)
						}
					})
					return strings.Join(out, ", ")
				}
				e.Check(m.name+", itself", true, "%s", said(a, ma))
				e.Check(m.name+", bystander", true, "%s", said(b, mb))
			}
		},
	})
}
