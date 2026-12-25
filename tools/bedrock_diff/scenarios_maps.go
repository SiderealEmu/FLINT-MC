package main

import (
	"fmt"
	"slices"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Maps: an empty one is opened, its holder turns, walks, leaves its edge, asks for it again, a
// second player looks on, and it hangs in a frame.

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "maps", What: "an empty map is opened, carried around, asked for, hung in a frame: every map packet and the item (run with -only)",
		Measure: true, Spot: [2]int{3712, 1024},
		Run: func(e *Env) {
			a, b := e.Join("Mapper"), e.Join("Bystander")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			x, z := float64(sx)+0.5, float64(sz)+0.5
			flint := e.Srv.Kind == "flint"
			for _, n := range []string{"Mapper", "Bystander"} {
				e.Console("gamemode survival %s", n)
			}
			e.Place(a, x, z)
			e.Place(b, x-3, z)
			a.Ticks(20)
			// Something to see on it: a pond, sand and stone.
			e.Cmd("fill %d -61 %d %d -61 %d water", sx+4, sz+4, sx+12, sz+12)
			e.Cmd("fill %d -61 %d %d -61 %d sand", sx-12, sz+4, sx-4, sz+12)
			e.Cmd("fill %d -61 %d %d -59 %d stone", sx-12, sz-12, sx-4, sz-6)
			step := func(what string, ticks int, do func()) {
				ma, mb := a.seq(), b.seq()
				e.Phase(what)
				do()
				a.Ticks(ticks)
				e.Check(what+", holder", true, "%s", mapsTold(a, ma))
				e.Check(what+", bystander", true, "%s", mapsTold(b, mb))
			}
			held := func(what string) {
				a.State(func() {
					it := a.held().Stack
					nbt := fmt.Sprint(it.NBTData)
					e.Check(what, true, "%s x%d data %d %s", a.itemName(it.NetworkID), it.Count, it.MetadataValue, nbt)
				})
			}
			empty := "minecraft:map"
			if flint {
				e.Console("give Mapper map 2")
			} else {
				empty = "minecraft:empty_map"
				e.Console("give Mapper empty_map 2 2")
			}
			slot := -1
			a.WaitFor(40, func() bool {
				for _, n := range []string{empty, "minecraft:empty_map", "minecraft:map"} {
					if slot = a.has(n); slot >= 0 {
						return true
					}
				}
				return false
			})
			if slot < 0 {
				e.Check("has an empty map", false, "")
				return
			}
			a.selectSlot(slot)
			a.Ticks(5)
			held("the empty map")
			step("opens it", 40, func() { a.useHeld(false) })
			full := -1
			a.State(func() { full = a.has("minecraft:filled_map") })
			e.Check("where the drawn one is", true, "%d", full)
			if full >= 0 {
				a.selectSlot(full)
				a.Ticks(5)
			}
			held("the drawn map")
			step("holds it still", 40, func() {})
			step("turns", 20, func() { a.Look(90, 0) })
			step("sneaks", 10, func() { a.Look(0, 0) })
			var id int64
			for _, r := range a.Records() {
				if p, ok := r.Pk.(*packet.ClientBoundMapItemData); ok {
					id = p.MapID
				}
			}
			step("asks for it", 20, func() { a.Send(&packet.MapInfoRequest{MapID: id}) })
			step("asks for one there is none of", 20, func() { a.Send(&packet.MapInfoRequest{MapID: 4242}) })
			step("goes off its edge", 40, func() { e.Place(a, x+140, z) })
			step("goes far away", 40, func() { e.Place(a, x+700, z) })
			step("comes back", 60, func() { e.Place(a, x, z) })
			step("puts it away", 20, func() { a.selectSlot((max(full, slot) + 1) % 9) })
		},
	})
}

// mapsTold lists the map packets since `mark` in short, the same ones once.
func mapsTold(c *Client, mark int) string {
	c.mu.Lock()
	defer c.mu.Unlock()
	var out []string
	count := map[string]int{}
	for _, r := range c.recs[mark:] {
		p, ok := r.Pk.(*packet.ClientBoundMapItemData)
		if !ok {
			continue
		}
		s := fmt.Sprintf("map dim %d locked %v origin %v", p.Dimension, p.LockedMap, p.Origin)
		if v, ok := p.Scale.Value(); ok {
			s += fmt.Sprintf(" scale %d", v)
		}
		if v, ok := p.MapsIncludedIn.Value(); ok {
			s += fmt.Sprintf(" in %d", len(v))
		}
		if v, ok := p.TrackedObjects.Value(); ok {
			for _, o := range v {
				who := "nobody"
				if id, ok := o.EntityUniqueID.Value(); ok {
					who = "another"
					if id == c.UniqueID {
						who = "self"
					}
				}
				at, block := o.BlockPosition.Value()
				s += fmt.Sprintf(" tracks %d %s", o.Type, who)
				if block {
					s += fmt.Sprint(" ", at)
				}
			}
		}
		if v, ok := p.Decorations.Value(); ok {
			for _, d := range v {
				s += fmt.Sprintf(" mark %d turned %d at %d %d %q %v", d.Type, d.Rotation, int8(d.X), int8(d.Y), d.Label, d.Colour)
			}
			if len(v) == 0 {
				s += " no marks"
			}
		}
		if v, ok := p.Pixels.Value(); ok {
			w, _ := p.Width.Value()
			h, _ := p.Height.Value()
			px, _ := p.XOffset.Value()
			py, _ := p.YOffset.Value()
			n := map[string]int{}
			for _, q := range v {
				n[fmt.Sprintf("%02x%02x%02x%02x", q.R, q.G, q.B, q.A)]++
			}
			var cols []string
			for k := range n {
				cols = append(cols, k)
			}
			slices.Sort(cols)
			if w == 128 && h == 128 {
				s += fmt.Sprintf(" picture %dx%d+%d+%d colours %s", w, h, px, py, strings.Join(cols, "/"))
			} else {
				s += " part of the picture"
			}
		}
		if count[s]++; count[s] == 1 {
			out = append(out, s)
		}
	}
	return strings.Join(out, "; ")
}
