package main

import (
	"fmt"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Items and orbs that never come to rest, in columns of bubbles: who is far away is told of them
// less often (Mojang's server does it every blocks / 11 ticks, up to 6), and has them in the same
// place all the same once they rest. And who is too far away to hear a mob is not told of its steps.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "afar", What: "whether a player beside dancing items and one far away have them in the same place in the end, how often each is told, and who hears mobs walk",
		Spot: [2]int{4352, 1024},
		Mobs: []string{"cow"},
		// Only the checks: they dance as they like.
		Packets: []string{"-"},
		Run: func(e *Env) {
			X, Z := e.Scn.Spot[0], e.Scn.Spot[1]
			flint := e.Srv.Kind == "flint"
			gap := 62
			if flint {
				gap = 72
			}
			near, far := e.Join("Near"), e.Join("Far")
			for _, c := range []*Client{near, far} {
				e.Console("gamemode spectator %s", c.Name)
			}
			e.Place(near, float64(X)+0.5, float64(Z)+0.5)
			e.Place(far, float64(X+gap)+0.5, float64(Z)+0.5)
			near.Ticks(40)
			type thing struct {
				pos   [3]float32
				moves int
			}
			look := func(c *Client) map[int64]thing {
				all := map[int64]thing{}
				c.State(func() {
					for _, en := range c.Ents {
						if en.Type == "minecraft:xp_orb" || en.Type == "minecraft:item" {
							all[en.UniqueID] = thing{en.Pos, en.Moves}
						}
					}
				})
				return all
			}
			for i := range 4 {
				x, z := X-3+2*i, Z+4
				e.Cmd("fill %d -60 %d %d -53 %d glass", x-1, z-1, x+1, z+1)
				e.Cmd("fill %d -59 %d %d -52 %d air", x, z, x, z)
				e.Cmd("setblock %d -60 %d soul_sand", x, z)
				e.Cmd("fill %d -59 %d %d -55 %d water", x, z, x, z)
			}
			near.Ticks(20)
			for i := range 4 {
				x, z := X-3+2*i, Z+4
				if flint {
					e.Console("summon experience_orb %d.5 -54 %d.5 {Value:3}", x, z)
				} else {
					e.Console("summon xp_orb %d.5 -54 %d.5", x, z)
				}
			}
			near.Ticks(40)
			a, b := look(near), look(far)
			near.Ticks(300)
			told := func(before, after map[int64]thing) (n int) {
				for id, s := range after {
					n += s.moves - before[id].moves
				}
				return
			}
			nearTold, farTold := told(a, look(near)), told(b, look(far))
			e.Check("the far player is told of dancing orbs far less often", farTold > 50 && farTold*3 < nearTold, "%d and %d moves", nearTold, farTold)
			// The water goes, and they fall and lie.
			for i := range 4 {
				e.Cmd("fill %d -59 %d %d -55 %d air", X-3+2*i, Z+4, X-3+2*i, Z+4)
			}
			near.Ticks(60)
			a, b = look(near), look(far)
			same := len(a) == len(b) && len(a) > 0
			for id, p := range a {
				same = same && b[id].pos == p.pos
			}
			e.Check("at rest both have every orb in the same place", same, "%v and %v", a, b)
			if !flint {
				return // (its clients make the sounds of steps themselves)
			}
			e.Phase("steps")
			// One more, just within earshot.
			e.Place(far, float64(X+20)+0.5, float64(Z-5)+0.5)
			beyond := e.Join("Beyond")
			e.Console("gamemode spectator Beyond")
			e.Place(beyond, float64(X+60)+0.5, float64(Z-5)+0.5)
			e.Cmd("fill %d -60 %d %d -59 %d glass", X-4, Z-9, X+4, Z-1)
			e.Cmd("fill %d -60 %d %d -59 %d air", X-3, Z-8, X+3, Z-2)
			near.Ticks(20)
			marks := []int{near.seq(), far.seq(), beyond.seq()}
			for i := range 16 {
				e.Console("summon cow %d -60 %d", X-2+i%4, Z-7+i/4)
			}
			steps := func(c *Client, mark int) (n int) {
				c.State(func() {
					for _, r := range c.recs[mark:] {
						if pk, ok := r.Pk.(*packet.LevelSoundEvent); ok && fmt.Sprint(pk.SoundType) == "step" && pk.EntityType == "minecraft:cow" {
							n++
						}
					}
				})
				return
			}
			for range 60 {
				if near.Ticks(40); steps(near, marks[0]) >= 8 {
					break
				}
			}
			e.Console("tick freeze")
			near.Ticks(20)
			heard := []int{steps(near, marks[0]), steps(far, marks[1]), steps(beyond, marks[2])}
			e.Console("tick unfreeze")
			e.Check("steps are told to those in earshot, all of them, and to nobody else", heard[0] >= 8 && heard[1] == heard[0] && heard[2] == 0, "%v", heard)
		},
	})
}
