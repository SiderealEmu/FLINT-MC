package main

import (
	"fmt"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// hurtCauses names each cause as Bedrock's /damage does, with Java's nearest damage type.
// Left out: override, self_destruct, piston, charging and soul_campfire (0, 13, 20, 25 and
// 33), which Java does not have, suffocation, for which Mojang's server sent nothing, and
// campfire (32): the block itself hurts with the number of fire (script `harm`).
var hurtCauses = []struct{ bds, java string }{
	{"none", "generic"},
	{"contact", "cactus"},
	{"entity_attack", "mob_attack"},
	{"projectile", "arrow"},
	{"fall", "fall"},
	{"fire", "in_fire"},
	{"fire_tick", "on_fire"},
	{"lava", "lava"},
	{"drowning", "drown"},
	{"block_explosion", "bad_respawn_point"},
	{"entity_explosion", "explosion"},
	{"void", "out_of_world"},
	{"magic", "magic"},
	{"wither", "wither"},
	{"starve", "starve"},
	{"anvil", "falling_anvil"},
	{"thorns", "thorns"},
	{"falling_block", "falling_block"},
	{"fly_into_wall", "fly_into_wall"},
	{"magma", "hot_floor"},
	{"fireworks", "fireworks"},
	{"lightning", "lightning_bolt"},
	{"temperature", "dry_out"},
	{"freezing", "freeze"},
	{"stalactite", "falling_stalactite"},
	{"stalagmite", "stalagmite"},
	{"ram_attack", "mob_attack_no_aggro"},
	{"sonic_boom", "sonic_boom"},
	{"mace_smash", "mace_smash"},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "hurtcause", What: "a survival player is hurt by every damage cause in turn: the number in the hurt event (run with -only)",
		Measure: true,
		Spot:    [2]int{1240, 1140},
		Run: func(e *Env) {
			c := e.Join("Hurtee")
			e.Place(c, float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5)
			c.Ticks(20)
			e.Console("gamemode survival Hurtee")
			e.effect("Hurtee", "regeneration", 9999, 255)
			c.Ticks(80) // Java's three seconds of protection after joining
			e.Phase("hurt")
			var got []string
			for _, cause := range hurtCauses {
				mark := c.seq()
				if e.Srv.Kind == "flint" {
					e.Console("damage Hurtee 1 minecraft:%s", cause.java)
				} else {
					e.Console("damage Hurtee 1 %s", cause.bds)
				}
				c.Ticks(24)
				data := -99.0
				c.State(func() {
					for _, r := range c.recs[mark:] {
						if pk, ok := r.Pk.(*packet.ActorEvent); ok && pk.EventType == packet.ActorEventHurt {
							data = float64(pk.EventData)
						}
					}
				})
				got = append(got, fmt.Sprintf("%s %.0f", cause.bds, data))
				e.Measure("hurt by "+cause.bds, data, 0)
			}
			e.Check("hurt", true, "%s", strings.Join(got, ", "))

			// A fall's event also says where: how far above the feet, for the player (its eyes)
			// and for a cow.
			e.Phase("fall")
			spot := func(command string, feet float64) float64 {
				mark, y := c.seq(), -99.0
				e.Console("%s", command)
				c.Ticks(24)
				c.State(func() {
					for _, r := range c.recs[mark:] {
						if pk, ok := r.Pk.(*packet.ActorEvent); ok && pk.EventType == packet.ActorEventHurt {
							if at, ok := pk.FireAtPosition.Value(); ok {
								y = float64(at.Y()) - feet
							}
						}
					}
				})
				return y
			}
			damage, cow := "damage %s 1 fall", "@e[type=cow]"
			if e.Srv.Kind == "flint" {
				damage, cow = "damage %s 1 minecraft:fall", "@e[type=cow,limit=1]"
			}
			e.Measure("a player's fall, above its feet", spot(fmt.Sprintf(damage, "Hurtee"), -60), 0.001)
			e.Console("summon cow %d -60 %d", e.Scn.Spot[0]+3, e.Scn.Spot[1])
			c.Ticks(20)
			e.Measure("a cow's fall, above its feet", spot(fmt.Sprintf(damage, cow), -60), 0.001)
			e.Console("kill @e[type=cow]")
		},
	})
}
