package main

import (
	"fmt"
	"sort"
	"strings"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/nbt"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// tradeOffers decodes an UpdateTrade's offers (network little-endian NBT).
func tradeOffers(pk *packet.UpdateTrade) (map[string]any, error) {
	var offers map[string]any
	err := nbt.UnmarshalEncoding(pk.SerialisedOffers, &offers, nbt.NetworkLittleEndian)
	return offers, err
}

// tradeKeys lists the fields of a trade offer, sorted, so that the two servers' offers can
// be compared by shape (they draw different trades: Mojang's from Bedrock's trade tables,
// Flint's from Java's).
func tradeKeys(m map[string]any) string {
	var keys []string
	for k, v := range m {
		if sub, ok := v.(map[string]any); ok {
			var inner []string
			for k2 := range sub {
				if k2 != "Block" && k2 != "tag" { // block items and items with data only
					inner = append(inner, k2)
				}
			}
			sort.Strings(inner)
			k += "{" + strings.Join(inner, ",") + "}"
		}
		keys = append(keys, k)
	}
	sort.Strings(keys)
	return strings.Join(keys, " ")
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "trade", What: "open a farmer's trades, pay for the first offer and buy it, close the screen",
		Mobs:    []string{"villager_v2"},
		Packets: []string{"UpdateTrade", "ItemStackResponse", "LevelSoundEvent", "ContainerClose", "ContainerOpen"},
		Spot:    [2]int{700, 1220},
		Run: func(e *Env) {
			c := e.Join("Haggler")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(c, x, z)
			c.Ticks(20)
			flint := e.Srv.Kind == "flint"
			e.Console("gamemode survival Haggler")
			if flint {
				// Without AI a summoned farmer keeps its job with no composter (vanilla Java
				// takes the job of a villager with no experience and no job site at once).
				e.Console("summon villager %.1f -60 %.1f {VillagerData:{profession:\"minecraft:farmer\",level:1,type:\"minecraft:plains\"},NoAI:1b}", x+1.5, z)
			} else {
				e.Console("summon villager %.1f -60 %.1f 0 0 minecraft:become_farmer", x+1.5, z)
			}
			var vid uint64
			var vunique int64
			found := c.WaitFor(60, func() bool {
				for id, en := range c.Ents {
					if en.Type == "minecraft:villager_v2" {
						vid, vunique = id, en.UniqueID
						return true
					}
				}
				return false
			})
			if !found {
				e.Fail("no villager")
			}
			e.Console("effect @e[type=villager_v2] slowness 9999 255 true")
			c.Ticks(40)
			var maxTier any
			c.State(func() { maxTier = c.Ents[vid].Meta[protocol.EntityDataKeyMaxTradeTier] })
			e.Check("a villager has four tiers above its first", maxTier == int32(4), "MaxTradeTier %v", maxTier)

			e.Phase("interact")
			mark := c.seq()
			var tx protocol.UseItemOnEntityTransactionData
			c.State(func() {
				tx = protocol.UseItemOnEntityTransactionData{
					TargetEntityRuntimeID: vid, ActionType: protocol.UseItemOnEntityActionInteract,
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
			e.Check("the trading screen opens on the villager", ut.WindowType == 15 && ut.VillagerUniqueID == vunique && ut.NewTradeUI && ut.DemandBasedPrices && err == nil,
				"type %d villager %d (want %d) new %v demand %v err %v", ut.WindowType, ut.VillagerUniqueID, vunique, ut.NewTradeUI, ut.DemandBasedPrices, err)
			e.Check("it is named by its profession", ut.DisplayName == "entity.villager.farmer", "%q", ut.DisplayName)
			e.Check("the experience each tier needs", fmt.Sprint(offers["TierExpRequirements"]) == "[map[0:0] map[1:10] map[2:70] map[3:150] map[4:250]]", "%v", offers["TierExpRequirements"])
			c.Ticks(10)
			var target any
			c.State(func() { target = c.Ents[vid].Meta[protocol.EntityDataKeyTradeTarget] })
			e.Check("the villager trades with the player", target == c.UniqueID, "TradeTarget %v, player %d", target, c.UniqueID)

			// The first first-tier offer that wants something other than emeralds.
			net := int32(-1)
			var count byte
			var want, shape string
			recipes, _ := offers["Recipes"].([]any)
			for _, r := range recipes {
				m, _ := r.(map[string]any)
				if a, ok := m["buyA"].(map[string]any); ok && m["tier"] == int32(0) && a["Name"] != "minecraft:emerald" && net < 0 {
					net, _ = m["netId"].(int32)
					cnt, _ := a["Count"].(uint8)
					count = cnt
					want, _ = a["Name"].(string)
					shape = tradeKeys(m)
				}
			}
			e.Check("an offer to buy", net >= 0, "net %d count %d item %s", net, count, want)
			e.Check("an offer's fields", true, "%s", shape)
			if net < 0 {
				e.Fail("nothing to buy")
			}
			e.Console("give Haggler %s 64", strings.TrimPrefix(want, "minecraft:"))
			c.WaitFor(40, func() bool { return c.has(want) >= 0 })
			slot := c.has(want)
			if slot < 0 {
				e.Fail("no %s to pay with", want)
			}

			e.Phase("pay")
			var it protocol.ItemInstance
			c.State(func() { it = c.Inventory[protocol.WindowIDInventory][slot] })
			pay := &protocol.PlaceStackRequestAction{}
			pay.Count = count
			pay.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerHotBar}, Slot: byte(slot), StackNetworkID: it.StackNetworkID}
			pay.Destination = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerTradeTwoIngredientOne}, Slot: 4}
			st := bundleReq(c, -1, pay)
			var payID int32
			c.State(func() {
				for _, r := range c.Responses {
					if r.RequestID != -1 {
						continue
					}
					for _, ci := range r.ContainerInfo {
						for _, si := range ci.SlotInfo {
							if ci.Container.ContainerID == protocol.ContainerTradeTwoIngredientOne {
								payID = si.StackNetworkID
							}
						}
					}
				}
			})
			e.Check("the payment goes in", st == 0, "status %d", st)
			c.Ticks(5)

			e.Phase("buy")
			free := -1
			c.State(func() {
				for i := 0; i < 36; i++ {
					if c.Inventory[protocol.WindowIDInventory][i].Stack.Count == 0 {
						free = i
						break
					}
				}
			})
			craft := &protocol.CraftRecipeStackRequestAction{RecipeNetworkID: uint32(net), NumberOfCrafts: 1}
			use := &protocol.ConsumeStackRequestAction{}
			use.Count = count
			use.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerTradeTwoIngredientOne}, Slot: 4, StackNetworkID: payID}
			take := &protocol.PlaceStackRequestAction{}
			take.Count = 1
			take.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerCreatedOutput}, Slot: 50, StackNetworkID: -3}
			to := byte(protocol.ContainerInventory)
			if free < 9 {
				to = protocol.ContainerHotBar
			}
			take.Destination = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: to}, Slot: byte(free)}
			st = bundleReq(c, -3, craft, use, take)
			e.Check("the trade is made", st == 0, "status %d", st)
			// The answer puts the bought item where the request placed it.
			bought := ""
			c.State(func() {
				for _, r := range c.Responses {
					if r.RequestID != -3 {
						continue
					}
					for _, ci := range r.ContainerInfo {
						for _, si := range ci.SlotInfo {
							if ci.Container.ContainerID == to && int(si.Slot) == free {
								bought = fmt.Sprintf("%d in slot %d", si.Count, si.Slot)
							}
						}
					}
				}
			})
			e.Check("the bought item arrives", bought != "", "%s", bought)
			c.Ticks(30)
			var xp any
			c.State(func() { xp = c.Ents[vid].Meta[protocol.EntityDataKeyTradeExperience] })
			e.Check("the villager gained experience", xp != nil && xp != int32(0), "TradeExperience %v", xp)

			e.Phase("close")
			c.Send(&packet.ContainerClose{WindowID: ut.WindowID})
			c.Ticks(20)
			c.State(func() { target = c.Ents[vid].Meta[protocol.EntityDataKeyTradeTarget] })
			e.Check("the villager stops trading", target == int64(0), "TradeTarget %v", target)
			e.Console("kill @e[type=villager_v2]")
			e.Console("kill @e[type=xp_orb]")
			c.Ticks(5)
		},
	})
}
