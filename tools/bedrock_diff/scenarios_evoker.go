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
		Name: "evoker", What: "an evoker summons vexes and calls up fangs at a survival player; a vex alone charges (run with -only)",
		Mobs:    []string{"evoker", "vex"},
		Measure: true,
		Spot:    [2]int{880, 1380},
		Run: func(e *Env) {
			c := e.Join("Evoked")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(c, x, z)
			c.Ticks(20)
			e.Console("time set 18000")
			e.Console("gamemode survival Evoked")
			if e.Srv.Kind == "flint" {
				e.Console("effect give Evoked resistance 9999 4 true")
			} else {
				e.Console("effect Evoked resistance 9999 4 true")
			}
			c.Ticks(80)
			for _, mob := range []struct {
				name, bedrock string
				dist          float64
				ticks         int
			}{{"evoker", "evocation_illager", 10, 300}, {"vex", "vex", 6, 120}} {
				e.Phase(mob.name)
				mark := c.seq()
				name := mob.name
				if e.Srv.Kind != "flint" {
					name = mob.bedrock
				}
				e.Console("summon %s %.1f -58 %.1f", name, x+mob.dist, z)
				if !c.WaitFor(60, func() bool {
					for _, en := range c.Ents {
						if en.Type == "minecraft:"+mob.bedrock {
							return true
						}
					}
					return false
				}) {
					e.Fail("no %s", mob.name)
				}
				c.Ticks(mob.ticks)
				e.Check(mob.name, true, "%s", strings.Join(spellSeen(c, mark), ", "))
				e.Console("kill @e[type=vex]")
				e.Console("kill @e[type=%s]", name)
				c.Ticks(20)
			}
			e.Console("kill @e[type=item]")
		},
	})
}

// spellSeen lists what a client got about evokers, vexes and fangs: sounds, actor events,
// equipment, and changes to their flags and spell data. Fangs after the first are counted,
// not listed.
func spellSeen(c *Client, mark int) []string {
	var seen []string
	types := map[uint64]string{}
	uniq := map[int64]string{}
	flags := map[uint64][2]int64{}
	keys := map[uint64]map[uint32]string{}
	fangs := 0
	c.State(func() {
		for _, r := range c.recs[mark:] {
			var meta protocol.EntityMetadata
			var id uint64
			switch pk := r.Pk.(type) {
			case *packet.LevelSoundEvent:
				seen = append(seen, fmt.Sprintf("sound %s/%s", strings.TrimPrefix(pk.EntityType, "minecraft:"), pk.SoundType))
			case *packet.PlaySound:
				seen = append(seen, "playsound "+pk.SoundName)
			case *packet.ActorEvent:
				who := types[pk.EntityRuntimeID]
				if who == "evocation_fang" && fangs > 1 {
					continue
				}
				seen = append(seen, fmt.Sprintf("event %s %d/%d", who, pk.EventType, pk.EventData))
			case *packet.Animate:
				if t := types[pk.EntityRuntimeID]; t != "" {
					seen = append(seen, fmt.Sprintf("swing %s %d", t, pk.ActionType))
				}
			case *packet.MobEquipment:
				if t := types[pk.EntityRuntimeID]; t != "" {
					seen = append(seen, fmt.Sprintf("equip %s %s", t, c.itemName(pk.NewItem.Stack.NetworkID)))
				}
			case *packet.AddActor:
				t := strings.TrimPrefix(pk.EntityType, "minecraft:")
				if t != "evocation_illager" && t != "vex" && t != "evocation_fang" {
					continue
				}
				types[pk.EntityRuntimeID] = t
				uniq[pk.EntityUniqueID] = t
				if t == "evocation_fang" {
					fangs++
					if fangs > 1 {
						continue
					}
				}
				seen = append(seen, "add "+t)
				meta, id = pk.EntityMetadata, pk.EntityRuntimeID
			case *packet.SetActorData:
				t := types[pk.EntityRuntimeID]
				if t == "" || (t == "evocation_fang" && fangs > 1) {
					continue
				}
				meta, id = pk.EntityMetadata, pk.EntityRuntimeID
			case *packet.RemoveActor:
				if t := uniq[pk.EntityUniqueID]; t != "" && t != "evocation_fang" {
					seen = append(seen, "remove "+t)
				}
			}
			if meta == nil {
				continue
			}
			t := types[id]
			old := flags[id]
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
					was, is := old[i]&(1<<b) != 0, v&(1<<b) != 0
					if is && !was {
						on = append(on, "+"+name)
					} else if was && !is {
						off = append(off, "-"+name)
					}
				}
				old[i] = v
				if len(on)+len(off) > 0 {
					seen = append(seen, fmt.Sprintf("%s flags %s", t, strings.Join(append(on, off...), " ")))
				}
			}
			flags[id] = old
			if keys[id] == nil {
				keys[id] = map[uint32]string{}
			}
			var ks []int
			for k := range meta {
				ks = append(ks, int(k))
			}
			sort.Ints(ks)
			for _, k := range ks {
				switch uint32(k) {
				case protocol.EntityDataKeyTarget, 77, 78, protocol.EntityDataKeyVariant:
					v := fmt.Sprint(meta[uint32(k)])
					if keys[id][uint32(k)] != v {
						keys[id][uint32(k)] = v
						seen = append(seen, fmt.Sprintf("%s %s=%s", t, entityDataKeyNames[uint32(k)], v))
					}
				}
			}
		}
	})
	return append(seen, fmt.Sprintf("fangs %d", fangs))
}
