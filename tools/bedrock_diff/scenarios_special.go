package main

import (
	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// multi crafts by one of the client's built-in recipes, which the server only switches on.
func multi(id string) func(c *Client) protocol.StackRequestAction {
	want := uuid.MustParse(id)
	return func(c *Client) protocol.StackRequestAction {
		for _, r := range c.Records() {
			pk, ok := r.Pk.(*packet.CraftingData)
			if !ok {
				continue
			}
			for _, m := range pk.MultiRecipes {
				if m.UUID == want {
					return &protocol.CraftRecipeStackRequestAction{RecipeNetworkID: m.RecipeNetworkID, NumberOfCrafts: 1}
				}
			}
		}
		return nil
	}
}

func grid(slot byte, item, java string) put {
	return put{item: item, java: java, container: protocol.ContainerCraftingInput, slot: 32 + slot, n: 1}
}

const (
	ct        = "crafting_table"
	fireworks = "00000000-0000-0000-0000-000000000002"
)

var specials = []work{
	{name: "a mended sword", bedrock: ct, java: ct, in: []put{
		grid(0, "iron_sword 1 100", "iron_sword[damage=100]"), grid(1, "iron_sword 1 120", "iron_sword[damage=120]"),
	}, craft: multi("00000000-0000-0000-0000-000000000001")},
	{name: "a star", bedrock: ct, java: ct, in: []put{
		grid(0, "gunpowder 2", ""), grid(1, "red_dye 2", ""), grid(2, "blue_dye 2", ""), grid(3, "diamond 2", ""),
	}, craft: multi(fireworks), shows: "{FireworksItem:{FireworkColor:0x0104,FireworkFade:0x,FireworkFlicker:0,FireworkTrail:1,FireworkType:0},customColor:-9029272}"},
	{name: "a rocket", bedrock: ct, java: ct, in: []put{
		grid(0, "paper 2", ""), grid(1, "gunpowder 5", ""), grid(2, "", ""),
	}, craft: multi(fireworks), shows: "{Fireworks:{Explosions:[],Flight:2}}"},
	{name: "a pot", bedrock: ct, java: ct, in: []put{
		grid(3, "angler_pottery_sherd 2", ""), grid(1, "brick 5", ""), grid(5, "", ""), grid(7, "", ""),
	}, craft: multi("685a742a-c42e-4a4e-88ea-5eb83fc98e5b"), shows: "{sherds:[minecraft:brick,minecraft:angler_pottery_sherd,minecraft:brick,minecraft:brick]}"},
	{name: "a shield with a banner", bedrock: ct, java: ct, in: []put{
		grid(0, "shield 1", ""), grid(1, "banner 1 1", "red_banner"),
	}, craft: multi("00000000-0000-0000-0000-0000000000c8"), shows: "{Base:1,Type:0}"},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "special", What: "crafts without a recipe of their own: mending, fireworks, pots, shields, copies",
		Packets: []string{"InventoryContent", "InventorySlot", "ItemStackResponse", "MobEquipment"},
		Spot:    [2]int{2400, 400},
		Run:     func(e *Env) { runWorks(e, specials) },
	})
}
