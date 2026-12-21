package main

import (
	"fmt"
	"math"
)

// How far away a player is shown entities of each kind. Java servers send an entity only
// within its type's tracking range (items and orbs 6 chunks, arrows 4, armor stands and
// most mobs 10, players 32), never past the player's view distance. This script measures
// what Mojang's Bedrock server does with entities at several distances, and what it takes
// away again when the player walks off. Both servers run with a view distance of 8 here.

// rangeDistances are how far east of the watcher each entity is put, in blocks.
var rangeDistances = []int{40, 72, 88, 104, 120}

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
		Name: "range", What: "which entities a player is sent at 40 to 120 blocks, and which are taken away when it walks off",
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
			// Another player, past the view distance.
			far := e.Join("Faraway")
			e.Place(far, float64(X+136)+0.5, float64(Z)+0.5)
			w.Ticks(40)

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
			look := func(when string) {
				for _, k := range rangeKinds {
					for _, d := range rangeDistances {
						got, detail := has(k.bedrock, X+d, Z+k.dz)
						e.Check(fmt.Sprintf("%s: the %s put %d blocks east is shown", when, k.name, d), got, "%s", detail)
					}
				}
				got, detail := has("minecraft:player", X+136, Z)
				e.Check(fmt.Sprintf("%s: the player 136 blocks east is shown", when), got, "%s", detail)
			}
			e.Phase("look")
			look("from the start")

			// Coming 64 blocks nearer puts everything within 4 chunks (the reference server's
			// tick distance here).
			e.Phase("approach")
			e.Place(w, float64(X+64)+0.5, float64(Z)+0.5)
			w.Ticks(60)
			look("64 blocks nearer")

			// And back: what is taken away again.
			e.Phase("leave")
			e.Place(w, float64(X)+0.5, float64(Z)+0.5)
			w.Ticks(60)
			look("back at the start")
		},
	})
}
