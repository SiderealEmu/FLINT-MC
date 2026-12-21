package main

import (
	"fmt"
	"sort"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "illager", What: "a pillager loads and fires its crossbow, a vindicator and a ravager attack a survival player (run with -only)",
		Mobs:    []string{"pillager", "vindicator", "ravager"},
		Measure: true,
		Spot:    [2]int{880, 1340},
		Run: func(e *Env) {
			c := e.Join("Raided")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(c, x, z)
			c.Ticks(20)
			e.Console("time set 18000")
			e.Console("gamemode survival Raided")
			// Resistance V: no damage, so the player lives through the ravager.
			if e.Srv.Kind == "flint" {
				e.Console("effect give Raided resistance 9999 4 true")
			} else {
				e.Console("effect Raided resistance 9999 4 true")
			}
			c.Ticks(80)
			for _, mob := range []struct {
				name  string
				dist  float64
				ticks int
			}{{"pillager", 8, 160}, {"vindicator", 4, 80}, {"ravager", 4, 100}} {
				e.Phase(mob.name)
				mark := c.seq()
				e.Console("summon %s %.1f -60 %.1f", mob.name, x+mob.dist, z)
				var id uint64
				if !c.WaitFor(60, func() bool {
					for i, en := range c.Ents {
						if en.Type == "minecraft:"+mob.name {
							id = i
							return true
						}
					}
					return false
				}) {
					e.Fail("no %s", mob.name)
				}
				c.Ticks(mob.ticks)
				e.Check(mob.name, true, "%s", strings.Join(illagerSeen(c, mark, id), ", "))
				e.Console("kill @e[type=%s]", mob.name)
				c.Ticks(20)
			}
			e.Console("kill @e[type=item]")
			e.Console("kill @e[type=arrow]")
		},
	})
}

// illagerSeen lists what a client got about one mob: sounds, actor events, equipment, data
// flags turning on or off, and changes to its target and charge amount.
func illagerSeen(c *Client, mark int, id uint64) []string {
	var seen []string
	var flags [2]int64
	keys := map[uint32]string{}
	c.State(func() {
		for _, r := range c.recs[mark:] {
			var meta protocol.EntityMetadata
			switch pk := r.Pk.(type) {
			case *packet.LevelSoundEvent:
				seen = append(seen, fmt.Sprintf("sound %s/%s", strings.TrimPrefix(pk.EntityType, "minecraft:"), pk.SoundType))
			case *packet.ActorEvent:
				who := "other"
				if pk.EntityRuntimeID == id {
					who = "mob"
				}
				seen = append(seen, fmt.Sprintf("event %s %d/%d", who, pk.EventType, pk.EventData))
			case *packet.AnimateEntity:
				seen = append(seen, fmt.Sprintf("animate %s", pk.Animation))
			case *packet.Animate:
				if pk.EntityRuntimeID == id {
					seen = append(seen, fmt.Sprintf("swing %d", pk.ActionType))
				}
			case *packet.MobEquipment:
				if pk.EntityRuntimeID == id {
					seen = append(seen, fmt.Sprintf("equip %s slot %d", c.itemName(pk.NewItem.Stack.NetworkID), pk.InventorySlot))
				}
			case *packet.AddActor:
				if pk.EntityRuntimeID == id {
					seen = append(seen, "add")
					meta = pk.EntityMetadata
				}
			case *packet.SetActorData:
				if pk.EntityRuntimeID == id {
					meta = pk.EntityMetadata
				}
			case *packet.AddItemActor:
				seen = append(seen, "add item")
			}
			if meta == nil {
				continue
			}
			for i, k := range []uint32{protocol.EntityDataKeyFlags, protocol.EntityDataKeyFlagsTwo} {
				v, ok := meta[k].(int64)
				if !ok {
					continue
				}
				var on, off []string
				for b := 0; b < 64; b++ {
					n := b + 64*i
					name := entityDataFlagNames[n]
					if name == "" {
						name = fmt.Sprint(n)
					}
					was, is := flags[i]&(1<<b) != 0, v&(1<<b) != 0
					if is && !was {
						on = append(on, "+"+name)
					} else if was && !is {
						off = append(off, "-"+name)
					}
				}
				flags[i] = v
				if len(on)+len(off) > 0 {
					seen = append(seen, "flags "+strings.Join(append(on, off...), " "))
				}
			}
			var ks []int
			for k := range meta {
				ks = append(ks, int(k))
			}
			sort.Ints(ks)
			for _, k := range ks {
				switch uint32(k) {
				case protocol.EntityDataKeyTarget, protocol.EntityDataKeyChargeAmount, protocol.EntityDataKeyVariant, protocol.EntityDataKeyMarkVariant:
					v := fmt.Sprint(meta[uint32(k)])
					if keys[uint32(k)] != v {
						keys[uint32(k)] = v
						seen = append(seen, fmt.Sprintf("%s=%s", entityDataKeyNames[uint32(k)], v))
					}
				}
			}
		}
	})
	return seen
}
