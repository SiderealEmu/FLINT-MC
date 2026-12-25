package main

import (
	"fmt"
	"math"
)

// The farther away a mob is, the less often a player is told where it is: Mojang's server does so
// every (blocks away / 11) ticks, up to 6, Flint every 3 and from 66 blocks on every 6. Two players, one
// among a herd and one far from it, must have every cow in the same place all the same, also
// after the far one has come and gone.

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "herd", What: "whether a player among a herd and one far away see each cow in the same place, and how often each is told",
		Spot: [2]int{2700, 900},
		Mobs: []string{"cow"},
		// Only the checks: cows go where they like.
		Packets: []string{"-"},
		Run: func(e *Env) {
			X, Z := e.Scn.Spot[0], e.Scn.Spot[1]
			flint := e.Srv.Kind == "flint"
			gap := 60
			if flint {
				gap = 80
			}
			near, far := e.Join("Near"), e.Join("Far")
			e.Place(near, float64(X)+0.5, float64(Z)+0.5)
			e.Place(far, float64(X+gap)+0.5, float64(Z)+0.5)
			e.Phase("put")
			for i := range 10 {
				e.Console("summon cow %d -60 %d", X-4+i%5*2, Z-1+i/5*2)
			}
			near.Ticks(40)
			type seen struct {
				pos   [3]float32
				moves int
			}
			look := func(c *Client) map[int64]seen {
				all := map[int64]seen{}
				c.State(func() {
					for _, en := range c.Ents {
						if en.Type == "minecraft:cow" {
							all[en.UniqueID] = seen{en.Pos, en.Moves}
						}
					}
				})
				return all
			}
			// apart is how far a cow is at most from where the other player has it.
			apart := func() (cows int, most float64) {
				a, b := look(near), look(far)
				for id, p := range a {
					if q, ok := b[id]; ok {
						cows++
						most = math.Max(most, math.Hypot(float64(p.pos[0]-q.pos[0]), float64(p.pos[2]-q.pos[2])))
					}
				}
				return
			}
			told := func(before, after map[int64]seen) (n int) {
				for id, s := range after {
					n += s.moves - before[id].moves
				}
				return
			}
			a, b := look(near), look(far)
			most, cows := 0.0, 10
			for range 60 {
				near.Ticks(10)
				n, d := apart()
				most, cows = math.Max(most, d), min(cows, n)
			}
			nearTold, farTold := told(a, look(near)), told(b, look(far))
			e.Check("both see the ten cows", cows == 10, "%d", cows)
			e.Check("a cow that walks is not far from where the other has it", most < 2.5, "%.2f blocks", most)
			e.Check("the far player is told of them half as often at most", nearTold > 100 && farTold*100 < nearTold*62, "%d and %d moves", nearTold, farTold)

			// Coming closer and going away again, with everything standing still at some point.
			if !flint {
				return
			}
			for i, dx := range []int{30, gap, 5, gap, gap} {
				e.Phase(fmt.Sprintf("move %d", i))
				e.Place(far, float64(X+dx)+0.5, float64(Z)+0.5)
				near.Ticks(57 + i)
				e.Console("tick freeze")
				near.Ticks(20)
				n, d := apart()
				e.Check(fmt.Sprintf("at %d blocks, once time stands still, both have every cow in the same place", dx), n == 10 && d == 0, "%d cows, %.3f blocks apart", n, d)
				e.Console("tick unfreeze")
				near.Ticks(5)
			}
		},
	})
}
