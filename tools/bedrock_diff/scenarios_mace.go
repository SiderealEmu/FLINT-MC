package main

import (
	"fmt"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// drop lets the attacker fall `height` blocks onto the victim and hit it on the way, when
// the feet are `above` over the ground. It reports the fall so far and what came of it.
func (d *duel) drop(height, above float64) (fall float64, h Hit) {
	d.reset(1)
	d.e.Console("tp %s %.2f %.2f %.2f", d.a.Name, d.x, -60+height, d.z)
	d.a.WaitFor(40, func() bool { return d.a.Pos[1] > -60+height-1.0 })
	d.a.WaitFor(100, func() bool { return d.a.Pos[1] < -60+above })
	d.a.State(func() { fall = -60 + height - d.a.Pos[1] })
	h = d.hit(14)
	return fall, h
}

// events lists the sounds, level events and pushes a client was sent since a mark.
func events(c *Client, from int) (out []string) {
	for _, r := range c.Records()[from:] {
		if !r.FromServer {
			continue
		}
		switch pk := r.Pk.(type) {
		case *packet.LevelSoundEvent:
			out = append(out, fmt.Sprintf("sound %v at %.2f %.2f %.2f", pk.SoundType, pk.Position[0], pk.Position[1], pk.Position[2]))
		case *packet.LevelEvent:
			out = append(out, fmt.Sprintf("event %d data %d at %.2f %.2f %.2f", pk.EventType, pk.EventData, pk.Position[0], pk.Position[1], pk.Position[2]))
		case *packet.SpawnParticleEffect:
			out = append(out, fmt.Sprintf("particle %s at %.2f %.2f %.2f", pk.ParticleName, pk.Position[0], pk.Position[1], pk.Position[2]))
		case *packet.SetActorMotion:
			if pk.EntityRuntimeID == c.RuntimeID {
				out = append(out, fmt.Sprintf("push %.4f %.4f %.4f", pk.Velocity[0], pk.Velocity[1], pk.Velocity[2]))
			}
		}
	}
	return out
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "mace",
		What:    "a mace swung while falling: the damage by height, the shockwave, the sounds, Density, Breach and Wind Burst",
		Spot:    [2]int{1900, 300},
		Measure: true,
		Run: func(e *Env) {
			a := e.Join("Smasher")
			v := e.Join("Smashed")
			b := e.Join("Bystander")
			e.Cmd("gamerule pvp true")
			e.Cmd("gamerule naturalregeneration false")
			e.Cmd("gamerule natural_health_regeneration false")
			d := &duel{e: e, a: a, v: v, x: float64(e.Scn.Spot[0]) + 0.5, z: float64(e.Scn.Spot[1]) + 0.5}
			e.Place(b, d.x+2, d.z+1)
			d.reset(1)
			a.Ticks(70) // join protection
			e.Cmd("effect %s health_boost 1000 24 true", v.Name)
			e.Cmd("effect %s instant_health 1 10 true", a.Name)
			a.State(func() {
				for id, en := range a.Ents {
					if en.Type == "minecraft:player" && en.Pos[0] < float32(d.x+1) {
						d.vid = id
					}
				}
			})
			arm := func(enchant string, level int) {
				e.Cmd("clear %s", a.Name)
				a.Ticks(4)
				e.Cmd("give %s mace", a.Name)
				a.WaitFor(40, func() bool { return a.has("minecraft:mace") >= 0 })
				var slot int
				a.State(func() { slot = a.has("minecraft:mace") })
				a.selectSlot(slot)
				if enchant != "" {
					e.Cmd("enchant %s %s %d", a.Name, enchant, level)
				}
				a.Ticks(8)
			}
			try := func(name string, height, above float64) {
				e.Phase(name)
				e.Cmd("effect %s instant_health 1 10 true", a.Name)
				af, bf := a.seq(), b.seq()
				e.Place(b, d.x+2, d.z+1)
				fall, h := d.drop(height, above)
				d.note(name, "fell %.3f: damage %.3f", fall, h.Damage)
				d.note(name+": attacker", "%v", events(a, af))
				d.note(name+": bystander", "%v", events(b, bf))
			}
			arm("", 0)
			for _, height := range []float64{2.0, 3.0, 4.5, 7, 12} {
				above := 1.0
				if height > 10 {
					above = 2.5 // more than a block a tick by then
				}
				try(fmt.Sprintf("smash from %.1f", height), height, above)
			}
			arm("density", 5)
			try("density 5 from 4.5", 4.5, 1)
			arm("wind_burst", 1)
			try("wind burst 1 from 4.5", 4.5, 1)
			arm("wind_burst", 3)
			try("wind burst 3 from 4.5", 4.5, 1)
			for _, p := range [][2]string{{"head", "helmet"}, {"chest", "chestplate"}, {"legs", "leggings"}, {"feet", "boots"}} {
				e.Cmd("replaceitem entity %s slot.armor.%s 0 diamond_%s", v.Name, p[0], p[1])
			}
			arm("", 0)
			try("armoured victim from 4.5", 4.5, 1)
			arm("breach", 4)
			try("breach 4 from 4.5", 4.5, 1)
		},
	})
}
