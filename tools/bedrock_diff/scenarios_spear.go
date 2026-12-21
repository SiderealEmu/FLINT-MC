package main

import (
	"fmt"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// actorEvents lists the actor events and use flags a client saw since a mark.
func actorEvents(c *Client, from int) (out []string) {
	for _, r := range c.Records()[from:] {
		if !r.FromServer {
			continue
		}
		switch pk := r.Pk.(type) {
		case *packet.ActorEvent:
			out = append(out, fmt.Sprintf("actor event %d data %d self %v", pk.EventType, pk.EventData, pk.EntityRuntimeID == c.RuntimeID))
		case *packet.Animate:
			out = append(out, fmt.Sprintf("animate %d self %v", pk.ActionType, pk.EntityRuntimeID == c.RuntimeID))
		case *packet.UpdateAttributes:
			for _, a := range pk.Attributes {
				if a.Name == "minecraft:player.hunger" {
					out = append(out, fmt.Sprintf("hunger %.1f", a.Value))
				}
			}
		}
	}
	return out
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "spear",
		What:    "a spear's jab, its reach and pierce, a charge with it lowered, and Lunge",
		Spot:    [2]int{2000, 300},
		Measure: true,
		Run: func(e *Env) {
			a := e.Join("Spearman")
			v := e.Join("Speared")
			b := e.Join("Behind")
			e.Cmd("gamerule pvp true")
			e.Cmd("gamerule naturalregeneration false")
			e.Cmd("gamerule natural_health_regeneration false")
			d := &duel{e: e, a: a, v: v, x: float64(e.Scn.Spot[0]) + 0.5, z: float64(e.Scn.Spot[1]) + 0.5}
			e.Place(b, d.x+6, d.z)
			d.reset(3)
			a.Ticks(70) // join protection
			a.State(func() {
				for id, en := range a.Ents {
					if en.Type == "minecraft:player" && en.Pos[0] < float32(d.x+3) {
						d.vid = id
					}
				}
			})
			arm := func(item, enchant string, level int) {
				e.Cmd("clear %s", a.Name)
				a.Ticks(4)
				e.Cmd("give %s %s", a.Name, item)
				a.WaitFor(40, func() bool { return a.has("minecraft:"+item) >= 0 })
				var slot int
				a.State(func() { slot = a.has("minecraft:" + item) })
				a.selectSlot(slot)
				if enchant != "" {
					e.Cmd("enchant %s %s %d", a.Name, enchant, level)
				}
				a.Ticks(30)
			}
			try := func(name string, act func()) {
				e.Phase(name)
				b.State(func() {})
				af, vf := a.seq(), v.seq()
				var vh, bh float64
				v.State(func() { vh = float64(v.Health) })
				b.State(func() { bh = float64(b.Health) })
				act()
				a.Ticks(12)
				b.Ticks(1)
				var bn float64
				b.State(func() { bn = float64(b.Health) })
				d.note(name, "%v, behind %.3f", hitSince(v, vf, vh), bh-bn)
				d.note(name+": attacker", "%v %v", events(a, af), actorEvents(a, af))
			}
			// The game stabs with an item use of the attack kind (it names no target).
			jab := func() {
				a.Send(&packet.Animate{ActionType: packet.AnimateActionSwingArm, EntityRuntimeID: a.RuntimeID, SwingSource: packet.AnimateSwingSourceAttack})
				a.useHeldAs(protocol.UseItemActionUseAsAttack, false)
			}
			for _, item := range []string{"wooden_spear", "iron_spear", "netherite_spear"} {
				arm(item, "", 0)
				d.reset(3)
				try(item+" jab from 3", jab)
			}
			arm("iron_spear", "", 0)
			for _, gap := range []float64{1.5, 4.5, 5.5} {
				d.reset(gap)
				try(fmt.Sprintf("iron jab from %.1f", gap), jab)
			}
			d.reset(3)
			try("iron spear, a plain attack", func() { a.Attack(d.vid) })
			d.reset(3)
			e.Place(b, d.x, d.z+4)
			a.Ticks(10)
			try("iron jab through two", jab)
			e.Place(b, d.x+6, d.z)
			d.reset(3)
			a.Ticks(10)
			try("iron jab again after 5 ticks", func() { jab(); a.Ticks(5); jab() })
			for _, wait := range []int{12, 40} {
				d.reset(9)
				try(fmt.Sprintf("charge walking from 9, lowered %d ticks before", wait), func() {
					a.useHeld(true)
					a.Ticks(wait)
					a.Hold(Controls{Forward: 1})
					a.Ticks(45)
					a.Hold(Controls{})
				})
				d.reset(9)
				try(fmt.Sprintf("charge sprinting from 9, lowered %d ticks before", wait), func() {
					a.useHeld(true)
					a.Ticks(wait)
					a.Hold(Controls{Forward: 1, Sprint: true})
					a.Ticks(35)
					a.Hold(Controls{})
				})
			}
			arm("iron_spear", "lunge", 3)
			d.reset(9)
			try("lunge 3 at nothing", jab)
			d.reset(3)
			try("lunge 3 from 3", jab)
		},
	})
}
