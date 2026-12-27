package main

import (
	"fmt"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Somebody very hungry with more than one of the same food. Their game clicks once more when it
// thinks that the food is eaten up: does the server take that for the end, or for the next one?
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "seconds", What: "a hungry player with a stack of food eats one: how many are gone when their game says so on time, early, late, never, and when it goes on (run with -only)",
		Measure: true,
		Spot:    [2]int{1760, 900},
		Run: func(e *Env) {
			flint := e.Srv.Kind == "flint"
			a := e.Join("Glutton")
			e.Console("gamemode survival Glutton")
			for _, t := range []struct {
				what  string
				after int // ticks from the first click to the one that ends it, 0: there is none
				on    bool
			}{{"on time", 32, false}, {"4 ticks early", 28, false}, {"1 tick early", 31, false}, {"4 ticks late", 36, false}, {"never", 0, false}, {"goes on", 32, true}} {
				e.Phase(t.what)
				e.Console("clear Glutton")
				e.Place(a, float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5)
				if flint {
					e.Console("effect give Glutton hunger 5 255 true")
				} else {
					e.Console("effect Glutton hunger 5 255 true")
				}
				a.Ticks(106)
				e.Console("give Glutton melon_slice 5")
				slot := -1
				a.WaitFor(40, func() bool { slot = a.has("minecraft:melon_slice"); return slot >= 0 })
				if slot < 0 {
					e.Check(t.what, false, "they have nothing to eat")
					continue
				}
				a.selectSlot(slot)
				a.Ticks(5)
				var said []string
				look := func() { said = append(said, a.inHand()) }
				bite := func(tick int) {
					if tick%4 == 0 {
						var id int32
						a.State(func() { id = a.held().Stack.NetworkID })
						a.Send(&packet.ActorEvent{EntityRuntimeID: a.RuntimeID, EventType: packet.ActorEventFeed, EventData: id << 16})
					}
				}
				a.useHeld(true)
				for tick := range 32 {
					if tick > 0 && tick == t.after {
						a.useHeld(false)
					}
					a.Ticks(1)
					if tick < 28 {
						bite(tick)
					}
				}
				switch {
				case t.after == 32:
					a.useHeld(false)
				case t.after > 32:
					a.Ticks(t.after - 32)
					a.useHeld(false)
				}
				if t.on {
					a.useHeld(true)
				}
				for range 5 {
					a.Ticks(16)
					look()
				}
				e.Check(fmt.Sprintf("their game says %s", t.what), true, "in the hand every 16 ticks: %s", strings.Join(said, ", "))
				a.letGo()
			}
			e.Console("clear Glutton")
		},
	})
}
