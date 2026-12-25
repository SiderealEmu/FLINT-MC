package main

import (
	"fmt"
	"math"
	"os"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "flights", What: "things thrown and shot at a wall and over a field: where they come from, how they fly and where they end (run with -only; WIELD=\"bow egg\" picks some)",
		Measure: true,
		Spot:    [2]int{1980, 900},
		Run:     runFlights,
	})
}

// flight is what a client was told since mark of things that fly (not of players): how each
// came, each of its first moves and its last ones from where the thrower stood, how often it
// was moved and by what, how it went.
func (c *Client) flight(mark int, x, z float64) string {
	type shot struct {
		how, end            string
		last                [3]float32
		turn                [2]float32
		way                 []string
		moves, places, pace int
	}
	var order []*shot
	by := map[uint64]*shot{}
	note := func(s *shot) {
		s.moves++
		s.way = append(s.way, fmt.Sprintf("(%.1f %.1f %.1f; %.0f %.0f)", float64(s.last[0])-x, s.last[1]+60, float64(s.last[2])-z, s.turn[0], s.turn[1]))
	}
	c.State(func() {
		for _, r := range c.recs[mark:] {
			switch p := r.Pk.(type) {
			case *packet.AddActor:
				v := p.Velocity
				s := &shot{last: p.Position, turn: [2]float32{p.Pitch, p.Yaw}}
				s.how = fmt.Sprintf("%s at (%.2f %.2f %.2f) at %.2f, turned %.0f %.0f", strings.TrimPrefix(p.EntityType, "minecraft:"),
					float64(p.Position[0])-x, p.Position[1]+60, float64(p.Position[2])-z, math.Sqrt(float64(v[0]*v[0]+v[1]*v[1]+v[2]*v[2])), p.Pitch, p.Yaw)
				by[p.EntityRuntimeID] = s
				order = append(order, s)
			case *packet.RemoveActor:
				if s := by[uint64(p.EntityUniqueID)]; s != nil {
					s.end = "gone"
				}
			case *packet.SetActorMotion:
				if s := by[p.EntityRuntimeID]; s != nil {
					s.pace++
				}
			case *packet.ActorEvent:
				if s := by[p.EntityRuntimeID]; s != nil {
					s.end += fmt.Sprintf("event %d/%d ", p.EventType, p.EventData)
				}
			case *packet.MoveActorAbsolute:
				if s := by[p.EntityRuntimeID]; s != nil {
					s.last = p.Position
					s.places++
					note(s)
				}
			case *packet.MoveActorDelta:
				s := by[p.EntityRuntimeID]
				if s == nil {
					continue
				}
				if v, ok := p.PositionX.Value(); ok {
					s.last[0] = v
				}
				if v, ok := p.PositionY.Value(); ok {
					s.last[1] = v
				}
				if v, ok := p.PositionZ.Value(); ok {
					s.last[2] = v
				}
				if v, ok := p.RotationX.Value(); ok {
					s.turn[0] = v
				}
				if v, ok := p.RotationY.Value(); ok {
					s.turn[1] = v
				}
				note(s)
			}
		}
	})
	var out []string
	for _, s := range order {
		way := s.way
		if len(way) > 5 {
			way = append(append(append([]string{}, way[:3]...), "..."), way[len(way)-2:]...)
		}
		out = append(out, fmt.Sprintf("%s: %d moves %s (%d placed, %d paces) %s", s.how, s.moves, strings.Join(way, " "), s.places, s.pace, s.end))
	}
	return strings.Join(out, "; ")
}

func runFlights(e *Env) {
	flint := e.Srv.Kind == "flint"
	a, b := e.Join("Thrower"), e.Join("Watcher")
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Console("gamemode survival Thrower")
	e.Place(b, x-4, z)
	e.Console("fill %d -60 %d %d -54 %d stone", sx-3, sz+8, sx+3, sz+8)
	only := os.Getenv("WIELD")
	for _, t := range []wieldCase{
		{item: "egg"}, {item: "snowball"}, {item: "ender_pearl"}, {item: "experience_bottle"}, {item: "wind_charge"}, {item: "splash_potion"}, {item: "lingering_potion"},
		{item: "bow", also: "arrow", hold: 25}, {item: "crossbow", also: "arrow", hold: 30, times: 2}, {item: "trident", hold: 15},
	} {
		if only != "" && !strings.Contains(" "+only+" ", " "+t.item+" ") {
			continue
		}
		e.Phase("set up " + t.item)
		e.Console("clear Thrower")
		e.Console("kill @e[type=!player]")
		e.Place(a, x, z)
		if flint && strings.HasSuffix(t.item, "potion") {
			e.Console("give Thrower %s[potion_contents=water]", t.item)
			e.Console("give Thrower %s[potion_contents=water]", t.item)
		} else {
			e.Console("give Thrower %s", t.item)
			if t.hold == 0 {
				e.Console("give Thrower %s", t.item)
			}
		}
		if t.also != "" {
			e.Console("give Thrower %s 5", t.also)
		}
		slot := -1
		a.WaitFor(40, func() bool { slot = a.has("minecraft:" + t.item); return slot >= 0 })
		if slot < 0 {
			e.Check(t.item+": has it", false, "")
			continue
		}
		a.selectSlot(slot)
		a.Ticks(20)
		for _, way := range []struct {
			name       string
			yaw, pitch float32
		}{{"at the wall", 0, 0}, {"over the field", 180, -10}} {
			a.State(func() { slot = a.has("minecraft:" + t.item) })
			if slot < 0 {
				continue
			}
			a.selectSlot(slot)
			a.Look(way.yaw, way.pitch)
			a.Ticks(4)
			mb := b.seq()
			e.Phase(t.item + " " + way.name)
			for range max(t.times, 1) {
				a.useHeld(t.hold > 0)
				if t.hold > 0 {
					a.Ticks(t.hold)
					a.letGo()
				}
			}
			a.Ticks(40)
			e.Check(t.item+" "+way.name, true, "%s", b.flight(mb, x, z))
		}
	}
	e.Console("clear Thrower")
}
