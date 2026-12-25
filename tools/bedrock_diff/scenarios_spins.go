package main

import (
	"fmt"
	"os"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// What a bystander sees of a player who does something rarer: spins with a Riptide trident,
// is saved by a totem, carries a parrot on the shoulder.

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "spins", What: "a player spins with a Riptide trident, is saved by a totem and carries a parrot on its shoulder: what it and a bystander are told (run with -only; ONLY=riptide, totem or parrot picks one)",
		Measure: true,
		Spot:    [2]int{2620, 1000},
		Run:     runSpins,
	})
}

// links is every link between entities a client was told since mark, with what rides what.
func (c *Client) links(mark int) string {
	var out []string
	c.State(func() {
		names := map[int64]string{c.UniqueID: "self"}
		for _, e := range c.Ents {
			names[e.UniqueID] = strings.TrimPrefix(e.Type, "minecraft:")
		}
		say := func(l protocol.EntityLink, how string) {
			who := func(id int64) string {
				if n := names[id]; n != "" {
					return n
				}
				return "?"
			}
			out = append(out, fmt.Sprintf("%s %s on %s type %d immediate %v by rider %v", how, who(l.RiderEntityUniqueID), who(l.RiddenEntityUniqueID), l.Type, l.Immediate, l.RiderInitiated))
		}
		for _, r := range c.recs[mark:] {
			switch p := r.Pk.(type) {
			case *packet.SetActorLink:
				say(p.EntityLink, "link")
			case *packet.AddActor:
				for _, l := range p.EntityLinks {
					say(l, "comes with")
				}
			case *packet.RemoveActor:
				out = append(out, "one goes")
			}
		}
	})
	return strings.Join(out, " | ")
}

func runSpins(e *Env) {
	flint := e.Srv.Kind == "flint"
	pick := func(f, m string) string {
		if flint {
			return f
		}
		return m
	}
	a, b := e.Join("Spinner"), e.Join("Bystander")
	x, z := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	e.Console("gamemode survival Spinner")
	e.Console("gamerule %s false", pick("spawn_mobs", "domobspawning"))
	e.Cmd("effect Spinner regeneration 9999 4 true")
	e.Place(b, float64(x)-6.5, float64(z)+0.5)
	e.Place(a, float64(x)+0.5, float64(z)+0.5)
	a.Ticks(20)
	who := func() (id uint64) {
		b.State(func() {
			for i, ent := range b.Ents {
				if strings.HasSuffix(ent.Type, "Spinner") || ent.Type == "minecraft:player" {
					id = i
				}
			}
		})
		return id
	}
	look := func() protocol.EntityMetadata {
		m := protocol.EntityMetadata{}
		id := who()
		b.State(func() {
			if ent := b.Ents[id]; ent != nil {
				for k, v := range ent.Meta {
					m[k] = v
				}
			}
		})
		return m
	}
	step := func(name string, ticks int, do func()) {
		before, ma, mb := look(), a.seq(), b.seq()
		e.Phase(name)
		do()
		a.Ticks(ticks)
		e.Check(name+", itself", true, "%s", a.saidOf(ma, 0, nil))
		e.Check(name+", what moves it", true, "%s", a.pushes(ma))
		e.Check(name+", bystander", true, "%s", b.saidOf(mb, who(), before))
		e.Check(name+", links", true, "%s", b.links(mb))
	}
	if partOf("riptide") {
		e.Console("fill %d -60 %d %d -58 %d water", x-1, z-1, x+1, z+1)
		if flint {
			e.Console("give Spinner trident[enchantments={riptide:1}]")
		} else {
			e.Console("give Spinner trident")
		}
		a.WaitFor(40, func() bool { return a.has("minecraft:trident") >= 0 })
		a.selectSlot(a.has("minecraft:trident"))
		if !flint {
			e.Console("enchant Spinner riptide 1")
		}
		a.Ticks(10)
		a.Look(-90, -30)
		step("riptide: the trident is raised", 14, func() { a.useHeld(true) })
		step("riptide: it lets go", 8, func() {
			a.letGo()
			a.Say(packet.InputFlagStartSpinAttack)
		})
		step("riptide: it spins on", 20, func() {})
		step("riptide: over", 20, func() { a.Say(packet.InputFlagStopSpinAttack) })
		e.Console("fill %d -60 %d %d -58 %d air", x-1, z-1, x+1, z+1)
		e.Console("clear Spinner")
	}
	if partOf("totem") {
		e.Place(a, float64(x)+0.5, float64(z)+0.5)
		e.Console(pick("item replace entity Spinner weapon.offhand with totem_of_undying", "replaceitem entity Spinner slot.weapon.offhand 0 totem_of_undying"))
		a.Ticks(10)
		step("totem", 20, func() { e.Console(pick("damage Spinner 100 mob_attack", "damage Spinner 100 entity_attack")) })
		e.Cmd("effect Spinner instant_health 1 4 true")
	}
	if partOf("parrot") {
		e.Place(a, float64(x)+0.5, float64(z)+0.5)
		e.Console("clear Spinner")
		e.take(a, "Spinner", "wheat_seeds 64")
		e.Console("summon parrot %d.5 -60 %d.5", x+1, z)
		a.Ticks(20)
		parrot := uint64(0)
		a.State(func() {
			for i, ent := range a.Ents {
				if ent.Type == "minecraft:parrot" {
					parrot = i
				}
			}
		})
		a.selectSlot(max(a.has("minecraft:wheat_seeds"), 0))
		ma, mb := a.seq(), b.seq()
		e.Phase("parrot: fed")
		fed := 0
		for ; fed < 40 && !a.metaFlag(parrot, protocol.EntityDataFlagTamed); fed++ {
			a.useOn(parrot)
			a.Ticks(3)
		}
		e.Check("parrot: tame", a.metaFlag(parrot, protocol.EntityDataFlagTamed), "after feeding it")
		e.Phase("parrot: gets on the shoulder")
		for range 20 {
			if a.links(ma) != "" {
				break
			}
			a.Ticks(20)
		}
		a.Ticks(20)
		e.Check("parrot: gets on, itself", true, "%s", a.links(ma))
		e.Check("parrot: gets on, bystander", true, "%s", b.links(mb))
		mb = b.seq()
		c := e.Join("Newcomer")
		e.Place(c, float64(x)-4.5, float64(z)+0.5)
		c.Ticks(20)
		e.Check("parrot: a newcomer", true, "%s", c.links(0))
		ma, mb = a.seq(), b.seq()
		e.Phase("parrot: jumps off")
		a.Hold(Controls{Jump: true})
		a.Ticks(12)
		a.Hold(Controls{})
		a.Ticks(20)
		e.Check("parrot: jumps off, itself", true, "%s", a.links(ma))
		e.Check("parrot: jumps off, bystander", true, "%s", b.links(mb))
		e.Console("kill @e[type=parrot]")
	}
	e.Console("clear Spinner")
	e.Console("gamemode creative Spinner")
}

// partOf says whether ONLY leaves a part of a script in.
func partOf(part string) bool {
	only := os.Getenv("ONLY")
	return only == "" || strings.Contains(only, part)
}
