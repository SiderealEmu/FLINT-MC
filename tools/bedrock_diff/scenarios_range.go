package main

import (
	"fmt"
	"math"
)

// How far away a player is shown entities of each kind, and when they are taken away
// again. Java servers send an entity only within its type's tracking range (items and orbs
// 6 chunks, arrows 4, armor stands and most mobs 10), never past the player's view
// distance; Flint does the same for Bedrock players. Mojang's Bedrock server has no ranges
// by type: a player gets what is in the chunks its server runs (entities can be put no
// farther than about 72 blocks away here, with its tick distance of 4).

// rangeDistances are how far east of the watcher each entity is put, in blocks.
var rangeDistances = []int{24, 40, 56, 72}

// rangeKinds are the entities put at each distance, one line of them per kind.
var rangeKinds = []struct {
	name, bedrock string
	// bds and flint are the console commands that put one at x, z on each server.
	bds, flint string
	dz         int
}{
	// (an armor stand, not an animal: it stays where it is put)
	{"armor stand", "minecraft:armor_stand", "summon armor_stand %d -60 %d", "summon armor_stand %d -60 %d", 0},
	{"orb", "minecraft:xp_orb", "summon xp_orb %d -60 %d", "summon experience_orb %d -60 %d", 4},
	{"arrow", "minecraft:arrow", "summon arrow %d -60 %d", "summon arrow %d -60 %d", 8},
	// A broken block drops an item (neither server summons item entities).
	{"item", "minecraft:item", "setblock %d -61 %d air destroy", "setblock %d -61 %d air destroy", 12},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "range", What: "which entities a player is sent at 24 to 72 blocks, which are taken away when it walks 64 blocks off, and which come back",
		Spot: [2]int{2400, 900},
		Mobs: []string{"armor_stand", "xp_orb", "arrow", "item"},
		// Only the checks: which entities arrive is the subject, not their fields.
		Packets: []string{"-"},
		Run: func(e *Env) {
			X, Z := e.Scn.Spot[0], e.Scn.Spot[1]
			flint := e.Srv.Kind == "flint"
			w := e.Join("Watcher")
			e.Place(w, float64(X)+0.5, float64(Z)+0.5)
			e.Phase("put")
			for _, k := range rangeKinds {
				for _, d := range rangeDistances {
					cmd := k.bds
					if flint {
						cmd = k.flint
					}
					e.Console(cmd, X+d, Z+k.dz)
				}
			}
			w.Ticks(60)

			// Which of them the watcher has, by kind and distance (an item pops out a little way;
			// the distances are 16 blocks apart).
			has := func(bedrock string, x, z int) (bool, string) {
				found, nearest := false, math.Inf(1)
				w.State(func() {
					for _, en := range w.Ents {
						if en.Type != bedrock {
							continue
						}
						dx, dz := math.Abs(float64(en.Pos[0])-float64(x)-0.5), math.Abs(float64(en.Pos[2])-float64(z)-0.5)
						found = found || dx < 7 && dz < 7
						nearest = math.Min(nearest, math.Hypot(dx, dz))
					}
				})
				return found, fmt.Sprintf("%v (nearest %.0f blocks off)", found, nearest)
			}
			// look checks that each is shown or, with away, that each was taken away.
			look := func(when string, away bool) {
				for _, k := range rangeKinds {
					for _, d := range rangeDistances {
						got, detail := has(k.bedrock, X+d, Z+k.dz)
						if away {
							e.Check(fmt.Sprintf("%s: the %s put %d blocks east was taken away", when, k.name, d), !got, "%s", detail)
						} else {
							e.Check(fmt.Sprintf("%s: the %s put %d blocks east is shown", when, k.name, d), got, "%s", detail)
						}
					}
				}
			}
			e.Phase("look")
			look("from the start", false)

			// 64 blocks west, everything is 88 to 136 blocks away.
			e.Phase("leave")
			e.Place(w, float64(X-64)+0.5, float64(Z)+0.5)
			w.Ticks(60)
			look("64 blocks west", true)

			// And back.
			e.Phase("return")
			e.Place(w, float64(X)+0.5, float64(Z)+0.5)
			w.Ticks(60)
			look("back again", false)
		},
	})
}
