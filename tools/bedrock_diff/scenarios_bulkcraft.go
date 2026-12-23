package main

import (
	"fmt"
	"sort"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// bulk is a recipe made many times over in one request, as shift-clicking a result or a recipe in the
// book does.
type bulk struct {
	name  string
	give  []string // to the first slots of the hotbar
	grid  []byte   // how many of each go to the grid's slots 32.. first; nil: straight out of the bag
	out   string
	times byte
	use   []byte // how many of each are used up
	take  []byte // how many go to the slots from 9 on
	want  string // what the answer says of the slots
}

var bulks = []bulk{
	{name: "7 gold ingots to nuggets", give: []string{"gold_ingot 64"}, grid: []byte{64}, out: "gold_nugget", times: 7, use: []byte{7}, take: []byte{63}, want: "status 0: 13/32 x57, 29/09 x63"},
	{name: "nuggets for two slots", give: []string{"gold_ingot 64"}, grid: []byte{64}, out: "gold_nugget", times: 7, use: []byte{7}, take: []byte{40, 23}, want: "status 0: 13/32 x57, 29/09 x40, 29/10 x23"},
	{name: "some nuggets left lying", give: []string{"gold_ingot 64"}, grid: []byte{64}, out: "gold_nugget", times: 7, use: []byte{7}, take: []byte{40}, want: "status 0: 13/32 x57, 29/09 x40"},
	{name: "more nuggets than made", give: []string{"gold_ingot 64"}, grid: []byte{64}, out: "gold_nugget", times: 1, use: []byte{1}, take: []byte{10}, want: "refused"},
	{name: "fewer ingots than needed", give: []string{"gold_ingot 64"}, grid: []byte{64}, out: "gold_nugget", times: 7, use: []byte{6}, take: []byte{63}, want: "refused"},
	{name: "more ingots than there are", give: []string{"gold_ingot 4"}, grid: []byte{4}, out: "gold_nugget", times: 7, use: []byte{4}, take: []byte{63}, want: "refused"},
	{name: "from the book: 8 ingots", give: []string{"gold_ingot 64"}, out: "gold_nugget", times: 8, use: []byte{8}, take: []byte{64, 8}, want: "status 0: 12/00 x56, 29/09 x64, 29/10 x8"},
	{name: "from the book: 64 ingots", give: []string{"gold_ingot 64"}, out: "gold_nugget", times: 64, use: []byte{64}, take: []byte{64, 64, 64, 64, 64, 64, 64, 64, 64}, want: "status 0: 12/00 x0, 29/09 x64, 29/10 x64, 29/11 x64, 29/12 x64, 29/13 x64, 29/14 x64, 29/15 x64, 29/16 x64, 29/17 x64"},
	{name: "from the book: too few ingots", give: []string{"gold_ingot 64"}, out: "gold_nugget", times: 7, use: []byte{6}, take: []byte{63}, want: "refused"},
	{name: "from the book: honey and its bottles", give: []string{"honey_bottle 16", "honey_bottle 16", "honey_bottle 16", "honey_bottle 16"}, out: "honey_block", times: 9, use: []byte{9, 9, 9, 9}, take: []byte{9}, want: ""},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "bulkcraft", What: "recipes made many times over in one request, in the grid and from the recipe book",
		Packets: []string{"-"},
		Spot:    [2]int{2500, 300},
		Run:     runBulks,
	})
}

// said is what an answer says of the slots: container, slot, count.
func said(c *Client, id int32) string {
	var out []string
	c.State(func() {
		for _, r := range c.Responses {
			if r.RequestID != id {
				continue
			}
			for _, ci := range r.ContainerInfo {
				for _, s := range ci.SlotInfo {
					out = append(out, fmt.Sprintf("%d/%02d x%d", ci.Container.ContainerID, s.Slot, s.Count))
				}
			}
		}
	})
	sort.Strings(out)
	return strings.Join(out, ", ")
}

// ingredients is what a recipe says it takes.
func ingredients(c *Client, net uint32) []protocol.ItemDescriptorCount {
	for _, r := range c.Records() {
		if pk, ok := r.Pk.(*packet.CraftingData); ok {
			for _, rec := range pk.ShapelessRecipes {
				if rec.RecipeNetworkID == net {
					return rec.Input
				}
			}
			for _, rec := range pk.ShapedRecipes {
				if rec.RecipeNetworkID == net {
					return rec.Input
				}
			}
		}
	}
	return nil
}

func runBulks(e *Env) {
	c := e.Join("Crafter")
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	e.Place(c, float64(sx)+0.5, float64(sz)+0.5)
	c.Look(0, 40)
	on := protocol.BlockPos{sx, -60, sz + 2}
	e.Console("setblock %d %d %d crafting_table", on[0], on[1], on[2])
	id := int32(1)
	for _, b := range bulks {
		e.Phase(b.name)
		e.Console("clear %s", c.Name)
		c.Ticks(5)
		var ids []int32
		var slots []int
		for _, g := range b.give {
			slots = append(slots, e.giveNew(c, put{item: g}))
		}
		c.Ticks(5)
		for _, s := range slots {
			ids = append(ids, slotIn(c, protocol.WindowIDInventory, s).StackNetworkID)
		}
		win, ok := c.screen(on)
		if !ok {
			e.Check("the table opens", false, "no")
			continue
		}
		for i, n := range b.grid {
			st := moveItem(c, &id, n, protocol.ContainerHotBar, slots[i], ids[i], protocol.ContainerCraftingInput, 32+i, 0)
			e.Check("goes in", st == 0, "status %d", st)
			ids[i] = answered(c, protocol.ContainerCraftingInput, 32+i)
		}
		id -= 2
		net := recipe(c, b.out, "crafting_table")
		var actions []protocol.StackRequestAction
		if b.grid != nil {
			actions = append(actions, &protocol.CraftRecipeStackRequestAction{RecipeNetworkID: net, NumberOfCrafts: b.times})
		} else {
			actions = append(actions, &protocol.AutoCraftRecipeStackRequestAction{RecipeNetworkID: net, NumberOfCrafts: b.times, Ingredients: ingredients(c, net)})
		}
		for i, n := range b.use {
			i = min(i, len(ids)-1)
			use := &protocol.ConsumeStackRequestAction{}
			use.Count = n
			use.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerCraftingInput}, Slot: byte(32 + i), StackNetworkID: ids[i]}
			if b.grid == nil {
				use.Source.Container.ContainerID, use.Source.Slot = protocol.ContainerCombinedHotBarAndInventory, byte(slots[i])
			}
			actions = append(actions, use)
		}
		for i, n := range b.take {
			take := &protocol.PlaceStackRequestAction{}
			take.Count = n
			take.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerCreatedOutput}, Slot: 50, StackNetworkID: id}
			take.Destination = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerInventory}, Slot: byte(9 + i)}
			actions = append(actions, take)
		}
		st := stackReq(c, protocol.ItemStackRequest{RequestID: id, Actions: actions})
		got := fmt.Sprintf("status %d: %s", st, said(c, id))
		if st != 0 { // (Mojang's server has fifty numbers for no.)
			got = "refused"
		}
		e.Check("the answer", b.want == "" || got == b.want, "%s", got)
		// (Mojang's server leaves in the grid what the game itself takes out before it closes.)
		for i := range b.grid {
			left := byte(0)
			c.State(func() {
				for _, r := range c.Responses {
					for _, ci := range r.ContainerInfo {
						for _, s := range ci.SlotInfo {
							if ci.Container.ContainerID == protocol.ContainerCraftingInput && int(s.Slot) == 32+i {
								left = s.Count
							}
						}
					}
				}
			})
			if left > 0 {
				back := moveItem(c, &id, left, protocol.ContainerCraftingInput, 32+i, answered(c, protocol.ContainerCraftingInput, 32+i), protocol.ContainerHotBar, 8, 0)
				e.Check("comes out", back == 0, "status %d", back)
			}
		}
		c.Send(&packet.ContainerClose{WindowID: win.WindowID, ContainerType: win.ContainerType})
		c.Ticks(12)
	}
	e.Phase("tidy")
	e.Console("setblock %d %d %d air", on[0], on[1], on[2])
	clearItems(e, c)
}
