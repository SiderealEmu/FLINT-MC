package main

import (
	"fmt"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// The locator bar: what one player is told of where another one is, near, far, hidden and
// in another dimension.

// waypoint is a locator bar entry as the packets so far leave it.
type waypoint struct {
	visible, client bool
	pos             [3]float32
	dim             int32
	texture         string
	size            float32
	actor           int64
}

func (w *waypoint) apply(u protocol.Waypoint) {
	if v, ok := u.Visible.Value(); ok {
		w.visible = v
	}
	if v, ok := u.WorldPosition.Value(); ok {
		w.pos, w.dim = v.Position, v.DimensionID
	}
	if v, ok := u.TexturePath.Value(); ok {
		w.texture = strings.TrimPrefix(v, "textures/ui/locator_bar_")
	}
	if v, ok := u.IconSize.Value(); ok {
		w.size = v[0]
	}
	if v, ok := u.ClientPositionAuthority.Value(); ok {
		w.client = v
	}
	if v, ok := u.ActorUniqueID.Value(); ok {
		w.actor = v
	}
}

func (w *waypoint) String() string {
	if w == nil {
		return "none"
	}
	return fmt.Sprintf("visible %v, %s of size %.2f, moved by the client %v, at %.0f %.0f %.0f in %d", w.visible, w.texture, w.size, w.client, w.pos[0], w.pos[1], w.pos[2], w.dim)
}

// locatorBar is what the client's locator bar shows, from all it was sent.
func (c *Client) locatorBar() (list []*waypoint) {
	on := map[string]*waypoint{}
	var order []string
	c.State(func() {
		for _, r := range c.recs {
			pk, ok := r.Pk.(*packet.LocatorBar)
			if !ok || !r.FromServer {
				continue
			}
			for _, w := range pk.Waypoints {
				k := w.GroupHandle.String()
				switch w.Action {
				case protocol.WaypointActionAdd:
					on[k] = &waypoint{}
					order = append(order, k)
				case protocol.WaypointActionRemove:
					delete(on, k)
				}
				if on[k] != nil {
					on[k].apply(w.Waypoint)
				}
			}
		}
	})
	for _, k := range order {
		if on[k] != nil {
			list = append(list, on[k])
		}
	}
	return
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "locator", What: "another player on the locator bar, near, far, hidden and gone",
		Spot: [2]int{0, 2600}, Measure: true,
		Run: func(e *Env) {
			a := e.Join("Looker")
			x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(a, x, z)
			b := e.Join("Goer")
			// Its falls between the teleports would kill it on Flint, by Java's rules.
			if e.Srv.Kind == "flint" {
				e.Console("gamerule fall_damage false")
			} else {
				e.Console("gamerule falldamage false")
			}
			e.Place(b, x+4, z)
			show := func(what string) {
				a.Ticks(30)
				s := "nobody"
				if l := a.locatorBar(); len(l) > 0 {
					s = ""
					for _, w := range l {
						s += w.String() + " "
					}
				}
				e.Check(what, true, "%s", s)
			}
			show("four blocks away")
			for _, d := range []int{40, 60, 80, 100, 126, 130, 150, 178, 182, 200, 230, 255, 260, 280, 300, 330, 335, 400, 600, 1000, 3000} {
				e.Console("tp Goer %d 0 %d", int(x)+d, int(z))
				show(fmt.Sprintf("%d blocks away", d))
			}
			e.Console("tp Goer %d -60 %d", int(x)+8, int(z))
			show("back")
			b.Hold(Controls{Sneak: true})
			show("sneaking")
			b.Hold(Controls{})
			show("standing again")
			if e.Srv.Kind == "flint" {
				e.Console("item replace entity Goer armor.head with carved_pumpkin")
			} else {
				e.Console("replaceitem entity Goer slot.armor.head 0 carved_pumpkin")
			}
			show("under a pumpkin")
			e.Console("clear Goer")
			e.effect("Goer", "invisibility", 30, 0)
			show("invisible")
			if e.Srv.Kind == "flint" {
				e.Console("effect clear Goer")
			} else {
				e.Console("effect Goer clear")
			}
			e.Console("gamemode spectator Goer")
			show("spectating")
			e.Console("gamemode survival Goer")
			show("not spectating any more")
			if e.Srv.Kind == "flint" {
				e.Console("execute in the_nether run tp Goer 0 80 0")
			} else {
				e.Console("execute in nether run tp Goer 0 80 0")
			}
			show("in the Nether")
			b.Close()
			show("gone")
		},
	})
}
