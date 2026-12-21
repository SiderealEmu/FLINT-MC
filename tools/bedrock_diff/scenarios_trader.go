package main

import (
	"fmt"
	"sort"
	"strings"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "trader", What: "a wandering trader at night drinks its potion and turns invisible, then opens its trades (run with -only)",
		Mobs:    []string{"wandering_trader"},
		Measure: true,
		Spot:    [2]int{760, 1220},
		Run: func(e *Env) {
			c := e.Join("Peddler")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(c, x, z)
			c.Ticks(20)
			e.Console("gamemode creative Peddler")
			e.Console("time set 18000")
			c.Ticks(20)
			mark := c.seq()
			e.Console("summon wandering_trader %.1f -60 %.1f", x+2.5, z)
			var tid uint64
			if !c.WaitFor(60, func() bool {
				for id, en := range c.Ents {
					if en.Type == "minecraft:wandering_trader" {
						tid = id
						return true
					}
				}
				return false
			}) {
				e.Fail("no trader")
			}
			if e.Srv.Kind == "flint" {
				e.Console("effect give @e[type=wandering_trader] slowness 9999 255 true")
			} else {
				e.Console("effect @e[type=wandering_trader] slowness 9999 255 true")
			}
			// Mojang's Bedrock trader drinks only while it flees something at night, so
			// a zombie that cannot move stands a few blocks off.
			e.Console("summon zombie %.1f -60 %.1f", x+7.5, z)
			if e.Srv.Kind == "flint" {
				e.Console("effect give @e[type=zombie] slowness 9999 255 true")
			} else {
				e.Console("effect @e[type=zombie] slowness 9999 255 true")
			}
			invisible := c.WaitFor(400, func() bool {
				f, _ := c.Ents[tid].Meta[protocol.EntityDataKeyFlags].(int64)
				return f&(1<<protocol.EntityDataFlagInvisible) != 0
			})
			c.Ticks(10)
			heard := map[string]int{}
			c.State(func() {
				for _, r := range c.recs[mark:] {
					if pk, ok := r.Pk.(*packet.LevelSoundEvent); ok && pk.EntityType == "minecraft:wandering_trader" {
						heard[pk.SoundType]++
					}
				}
			})
			var names []string
			for k, n := range heard {
				names = append(names, fmt.Sprintf("%s x%d", k, n))
			}
			sort.Strings(names)
			e.Check("it turns invisible at night", invisible, "invisible %v", invisible)
			e.Check("the sounds it makes", heard["disappeared"] == 1, "%s", strings.Join(names, ", "))

			// Its trades.
			mark = c.seq()
			var tx protocol.UseItemOnEntityTransactionData
			c.State(func() {
				tx = protocol.UseItemOnEntityTransactionData{
					TargetEntityRuntimeID: tid, ActionType: protocol.UseItemOnEntityActionInteract,
					HotBarSlot: int32(c.HeldSlot), HeldItem: c.held(),
					Position:        mgl32.Vec3{float32(c.Pos[0]), float32(c.Pos[1] + eyeHeight), float32(c.Pos[2])},
					ClickedPosition: mgl32.Vec3{0, 1, 0},
				}
			})
			c.Send(&packet.InventoryTransaction{TransactionData: &tx})
			var ut *packet.UpdateTrade
			c.WaitFor(40, func() bool {
				for _, r := range c.recs[mark:] {
					if pk, ok := r.Pk.(*packet.UpdateTrade); ok {
						ut = pk
						return true
					}
				}
				return false
			})
			if ut == nil {
				e.Fail("no trading screen")
			}
			offers, err := tradeOffers(ut)
			recipes, _ := offers["Recipes"].([]any)
			tiers := map[any]int{}
			for _, r := range recipes {
				if m, ok := r.(map[string]any); ok {
					tiers[m["tier"]]++
				}
			}
			e.Check("the trading screen", ut.WindowType == 15 && err == nil,
				"name %q tier %d new %v demand %v offers %d by tier %v tiers %v", ut.DisplayName, ut.TradeTier, ut.NewTradeUI, ut.DemandBasedPrices, len(recipes), tiers, offers["TierExpRequirements"])
			if len(recipes) > 0 {
				e.Check("an offer", true, "%v", tradeKeys(recipes[0].(map[string]any)))
			}
			c.Send(&packet.ContainerClose{WindowID: ut.WindowID})

			// At dawn it drinks milk and shows itself again.
			e.Console("kill @e[type=zombie]")
			c.Ticks(10)
			mark = c.seq()
			e.Console("time set 1000")
			visible := c.WaitFor(600, func() bool {
				f, _ := c.Ents[tid].Meta[protocol.EntityDataKeyFlags].(int64)
				return f&(1<<protocol.EntityDataFlagInvisible) == 0
			})
			c.Ticks(10)
			var seen []string
			c.State(func() {
				for _, r := range c.recs[mark:] {
					switch pk := r.Pk.(type) {
					case *packet.LevelSoundEvent:
						if pk.EntityType == "minecraft:wandering_trader" {
							seen = append(seen, "sound "+pk.SoundType)
						}
					case *packet.ActorEvent:
						if pk.EntityRuntimeID == tid {
							seen = append(seen, fmt.Sprintf("event %d", pk.EventType))
						}
					case *packet.MobEquipment:
						if pk.EntityRuntimeID == tid && pk.HotBarSlot == 0 {
							seen = append(seen, fmt.Sprintf("holds %d", pk.NewItem.Stack.NetworkID))
						}
					}
				}
			})
			e.Check("it drinks milk at dawn", visible, "visible %v: %s", visible, strings.Join(seen, ", "))
			c.Ticks(10)
			e.Console("kill @e[type=wandering_trader]")
			e.Console("kill @e[type=trader_llama]")
			e.Console("kill @e[type=zombie]")
			e.Console("time set 1000")
		},
	})
}
