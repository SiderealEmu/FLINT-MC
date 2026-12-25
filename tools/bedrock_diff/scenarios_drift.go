package main

import (
	"fmt"
	"maps"
	"math"
	"slices"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// How things that fall, fly and drift are told: items, orbs, sand, lit TNT, by land and in
// water. A client only sees them where the last packet put them.

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "drift", What: "items, orbs, sand and TNT fall, drift in a stream and come to a player: where each is told to be, and how long nothing is heard while it moves (run with -only)",
		Measure: true, Spot: [2]int{4096, 1024},
		Run: func(e *Env) {
			a := e.Join("Watcher")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			x, z := float64(sx)+0.5, float64(sz)+0.5
			flint := e.Srv.Kind == "flint"
			e.Console("gamemode spectator Watcher")
			e.Place(a, x, z)
			a.Ticks(20)
			show := func(what string, ticks int, java, bedrock string) {
				mark := a.seq()
				e.Phase(what)
				if flint {
					e.Console("%s", java)
				} else {
					e.Console("%s", bedrock)
				}
				a.Ticks(ticks)
				for _, s := range a.drifts(mark, x, z) {
					e.Check(what, true, "%s", s)
				}
			}
			show("an orb falls", 40, fmt.Sprintf("summon experience_orb %.1f -52 %.1f", x+3, z+3), fmt.Sprintf("summon xp_orb %.1f -52 %.1f", x+3, z+3))
			show("sand falls", 50, fmt.Sprintf("setblock %d -50 %d sand", sx+3, sz-3), fmt.Sprintf("setblock %d -50 %d sand", sx+3, sz-3))
			show("TNT falls", 100, fmt.Sprintf("summon tnt %.1f -50 %.1f {fuse:80}", x-9, z-9), fmt.Sprintf("summon tnt %.1f -50 %.1f", x-9, z-9))
			e.Cmd("setblock %d -50 %d chest", sx-3, sz+3)
			if flint {
				e.Console("item replace block %d -50 %d container.0 with stone 5", sx-3, sz+3)
			} else {
				e.Console("replaceitem block %d -50 %d slot.container 0 stone 5", sx-3, sz+3)
			}
			a.Ticks(5)
			show("a chest's items fall", 60, fmt.Sprintf("setblock %d -50 %d air destroy", sx-3, sz+3), fmt.Sprintf("setblock %d -50 %d air destroy", sx-3, sz+3))
			// A stream in a trough.
			e.Cmd("fill %d -60 %d %d -60 %d stone", sx+4, sz-1, sx+13, sz+1)
			e.Cmd("fill %d -60 %d %d -60 %d air", sx+5, sz, sx+12, sz)
			e.Cmd("setblock %d -60 %d water", sx+5, sz)
			a.Ticks(60)
			show("an orb in a stream", 60, fmt.Sprintf("summon experience_orb %.1f -59 %.1f", x+6, z), fmt.Sprintf("summon xp_orb %.1f -59 %.1f", x+6, z))
			show("sand lands on a slab", 50, fmt.Sprintf("setblock %d -50 %d gravel", sx+3, sz-5), fmt.Sprintf("setblock %d -50 %d gravel", sx+3, sz-5))
			e.Console("gamemode survival Watcher")
			a.Ticks(5)
			show("an orb comes", 60, fmt.Sprintf("summon experience_orb %.1f -60 %.1f", x-5, z), fmt.Sprintf("summon xp_orb %.1f -60 %.1f", x-5, z))
		},
	})
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "spill", What: "200 blocks of sand, 40 lit TNT, 100 orbs and the stacks of 8 chests fall at once: what telling one player of it costs (run with -only)",
		Measure: true, Spot: [2]int{4224, 1024},
		Run: func(e *Env) {
			a := e.Join("Watcher")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			x, z := float64(sx)+0.5, float64(sz)+0.5
			flint := e.Srv.Kind == "flint"
			e.Console("gamemode spectator Watcher")
			e.Place(a, x, z)
			a.Ticks(40)
			show := func(what string, ticks int, do func()) {
				mark := a.seq()
				e.Phase(what)
				do()
				a.Ticks(ticks)
				e.Check(what, true, "%s", a.costs(mark, ticks))
			}
			show("sand", 60, func() { e.Cmd("fill %d -46 %d %d -45 %d sand", sx+4, sz-5, sx+13, sz+4) })
			show("orbs", 60, func() {
				for i := range 100 {
					name := "xp_orb"
					if flint {
						name = "experience_orb"
					}
					e.Console("summon %s %d.5 %d %d.5", name, sx-12+i%10, -50, sz-5+i/10)
				}
			})
			for i := range 8 {
				e.Cmd("setblock %d -50 %d chest", sx-16+i*2, sz+8)
				for slot := range 27 {
					if flint {
						e.Console("item replace block %d -50 %d container.%d with stone 64", sx-16+i*2, sz+8, slot)
					} else {
						e.Console("replaceitem block %d -50 %d slot.container %d stone 64", sx-16+i*2, sz+8, slot)
					}
				}
			}
			a.Ticks(10)
			show("chests", 80, func() {
				for i := range 8 {
					e.Console("setblock %d -50 %d air destroy", sx-16+i*2, sz+8)
				}
			})
			show("tnt", 60, func() {
				for i := range 40 {
					if flint {
						e.Console("summon tnt %d.5 -50 %d.5 {fuse:400}", sx-10+i%10, sz-14+i/10)
					} else {
						e.Console("summon tnt %d.5 -50 %d.5", sx-10+i%10, sz-14+i/10)
					}
				}
			})
		},
	})
}

// costs tells how many packets and bytes about bodies came since `mark`, by kind and a tick.
func (c *Client) costs(mark, ticks int) string {
	c.mu.Lock()
	defer c.mu.Unlock()
	n, size := map[string]int{}, map[string]int{}
	for _, r := range c.recs[mark:] {
		if !r.FromServer {
			continue
		}
		switch r.Pk.(type) {
		case *packet.AddActor, *packet.AddItemActor, *packet.MoveActorAbsolute, *packet.MoveActorDelta, *packet.SetActorMotion, *packet.SetActorData, *packet.RemoveActor:
			name := strings.TrimPrefix(fmt.Sprintf("%T", r.Pk), "*packet.")
			n[name]++
			size[name] += len(r.Payload)
		}
	}
	var out []string
	for _, name := range slices.Sorted(maps.Keys(n)) {
		out = append(out, fmt.Sprintf("%s x%d %d B", name, n[name], size[name]))
	}
	return strings.Join(out, ", ")
}

// drifts tells of every body that appeared since `mark` what its client heard: how many moves
// and pushes, the longest silence between two places more than a tenth of a block apart, and
// where it was half a second after it came, one second after, and last.
func (c *Client) drifts(mark int, x, z float64) (out []string) {
	c.mu.Lock()
	defer c.mu.Unlock()
	type body struct {
		kind                 string
		at                   [3]float64
		ticks                []uint64
		places               [][3]float64
		moves, pushes, datas int
		gone                 bool
	}
	all, unique := map[uint64]*body{}, map[int64]uint64{}
	var order []uint64
	add := func(id uint64, kind string, p [3]float32, tick uint64) {
		b := &body{kind: strings.TrimPrefix(kind, "minecraft:")}
		for i := range 3 {
			b.at[i] = float64(p[i])
		}
		b.ticks, b.places = append(b.ticks, tick), append(b.places, b.at)
		all[id] = b
		order = append(order, id)
	}
	put := func(b *body, tick uint64) {
		b.moves++
		b.ticks, b.places = append(b.ticks, tick), append(b.places, b.at)
	}
	tick := c.tick
	for _, r := range c.recs[mark:] {
		if p, ok := r.Pk.(*packet.PlayerAuthInput); ok {
			tick = p.Tick
			break
		}
	}
	for _, r := range c.recs[mark:] {
		if p, ok := r.Pk.(*packet.PlayerAuthInput); ok {
			tick = p.Tick
			continue
		}
		if !r.FromServer {
			continue
		}
		switch p := r.Pk.(type) {
		case *packet.AddActor:
			add(p.EntityRuntimeID, p.EntityType, p.Position, tick)
			unique[p.EntityUniqueID] = p.EntityRuntimeID
		case *packet.AddItemActor:
			add(p.EntityRuntimeID, "item", p.Position, tick)
			unique[p.EntityUniqueID] = p.EntityRuntimeID
		case *packet.MoveActorAbsolute:
			if b := all[p.EntityRuntimeID]; b != nil {
				for i := range 3 {
					b.at[i] = float64(p.Position[i])
				}
				put(b, tick)
			}
		case *packet.MoveActorDelta:
			if b := all[p.EntityRuntimeID]; b != nil {
				for i, v := range []protocol.Optional[float32]{p.PositionX, p.PositionY, p.PositionZ} {
					if f, ok := v.Value(); ok {
						b.at[i] = float64(f)
					}
				}
				put(b, tick)
			}
		case *packet.SetActorMotion:
			if b := all[p.EntityRuntimeID]; b != nil {
				b.pushes++
			}
		case *packet.SetActorData:
			if b := all[p.EntityRuntimeID]; b != nil {
				b.datas++
			}
		case *packet.RemoveActor:
			if b := all[unique[p.EntityUniqueID]]; b != nil {
				b.gone = true
			}
		}
	}
	for _, id := range order {
		b := all[id]
		where := func(p [3]float64) string {
			return fmt.Sprintf("%.1f %.1f %.1f", p[0]-x, p[1], p[2]-z)
		}
		after := func(n uint64) string {
			i := len(b.ticks) - 1
			for i > 0 && b.ticks[i] > b.ticks[0]+n {
				i--
			}
			return where(b.places[i])
		}
		silent := uint64(0)
		for i := 1; i < len(b.ticks); i++ {
			p, q := b.places[i-1], b.places[i]
			if math.Hypot(math.Hypot(p[0]-q[0], p[1]-q[1]), p[2]-q[2]) > 0.1 {
				silent = max(silent, b.ticks[i]-b.ticks[i-1])
			}
		}
		out = append(out, fmt.Sprintf("%s: moves %d, pushes %d, data %d, silent for %d ticks; from %s, after 10 ticks %s, 20 %s, last %s, gone %v",
			b.kind, b.moves, b.pushes, b.datas, silent, where(b.places[0]), after(10), after(20), where(b.places[len(b.places)-1]), b.gone))
	}
	slices.Sort(out)
	return out
}
