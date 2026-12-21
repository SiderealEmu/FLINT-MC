package main

import (
	"fmt"
	"sort"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "springs",
		What:    "sulfur springs of all kinds, coral on dry land and sniffer eggs that hatch on moss (four minutes)",
		Spot:    [2]int{2600, 300},
		Measure: true,
		Run: func(e *Env) {
			c := e.Join("Watcher")
			sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Cmd("gamerule domobspawning false")
			e.Cmd("kill @e[type=!player]")
			e.Place(c, float64(sx)+0.5, float64(sz)+0.5)
			c.Look(0, 20)
			c.Ticks(70)
			seen := func(what string, from int) {
				var motions, actors []string
				for _, r := range c.Records()[from:] {
					if !r.FromServer {
						continue
					}
					switch pk := r.Pk.(type) {
					case *packet.SetActorMotion:
						motions = append(motions, fmt.Sprintf("%v %.2f", pk.EntityRuntimeID == c.RuntimeID, pk.Velocity[1]))
					case *packet.AddActor:
						motions = append(motions, pk.EntityType)
					case *packet.MobEffect:
						motions = append(motions, fmt.Sprintf("effect %d op %d for %d", pk.EffectType, pk.Operation, pk.Duration))
					case *packet.BlockEvent:
						motions = append(motions, fmt.Sprintf("block event %d %d", pk.EventType, pk.EventData))
					case *packet.BlockActorData:
						actors = append(actors, fmt.Sprint(pk.NBTData))
					}
				}
				sort.Strings(motions)
				if len(motions) > 12 {
					motions = motions[:12]
				}
				if len(actors) > 6 {
					actors = actors[:6]
				}
				e.Check(what, true, "%v motions %v actors %v", enchantSeen(c, from), motions, actors)
			}
			// A pool one deep over the sulfur, with glass around it.
			pool := func(x, z int, below string) {
				e.Cmd("setblock %d -61 %d %s", x, z, below)
				e.Cmd("fill %d -60 %d %d -59 %d glass", x-1, z-1, x+1, z+1)
				e.Cmd("setblock %d -59 %d water", x, z)
				e.Cmd("setblock %d -60 %d potent_sulfur", x, z)
			}
			for i, below := range []string{"stone", "lava", "magma"} {
				if e.Srv.Kind == "flint" && below == "magma" {
					below = "magma_block"
				}
				e.Phase(fmt.Sprintf("spring %d", i))
				from := c.seq()
				x, z := sx+4*(i-1), sz+6
				pool(x, z, below)
				c.Ticks(5)
				seen(below+" placed", from)
				from = c.seq()
				e.Cmd("summon cow %d -59 %d", x, z)
				if i == 2 {
					c.Ticks(700) // the wait is up to thirty seconds
				} else {
					c.Ticks(90)
				}
				seen(below+" with a cow", from)
				from = c.seq()
				e.Cmd("tp Watcher %d -59 %d", x, z)
				c.Ticks(60)
				seen(below+" with a player", from)
				e.Cmd("tp Watcher %d -60 %d", sx, sz)
				e.Cmd("fill %d -61 %d %d -59 %d air", x-1, z-1, x+1, z+1)
				e.Cmd("kill @e[type=!player]")
				c.Ticks(30)
			}
			e.Phase("coral")
			from := c.seq()
			dry := "brain_coral"
			if e.Srv.Kind == "flint" {
				dry = "brain_coral[waterlogged=false]" // full of water by default, as on Java
			}
			e.Cmd("setblock %d -60 %d %s", sx, sz+3, dry)
			e.Cmd("setblock %d -60 %d brain_coral_block", sx+1, sz+3)
			c.Ticks(120)
			seen("coral", from)
			for i := 0; i < 3; i++ {
				e.Phase(fmt.Sprintf("egg %d", i))
				from = c.seq()
				e.Cmd("setblock %d -61 %d moss_block", sx+i, sz+4)
				state := fmt.Sprintf("sniffer_egg[hatch=%d]", i)
				if e.Srv.Kind == "bds" {
					state = fmt.Sprintf("sniffer_egg [\"cracked_state\"=\"%s\"]", []string{"no_cracks", "cracked", "max_cracked"}[i])
				}
				e.Cmd("setblock %d -60 %d %s", sx+i, sz+4, state)
				c.Ticks(20)
				seen(fmt.Sprintf("egg %d placed", i), from)
			}
			e.Phase("eggs")
			from = c.seq()
			c.Ticks(4400)
			seen("eggs, after a while", from)
		},
	})
}
