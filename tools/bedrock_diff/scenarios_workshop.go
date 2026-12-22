package main

import (
	"reflect"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// put is an item and the slot of the open screen it goes into.
type put struct {
	item      string // as given, with a count ("coal 4"); "": one more of the last one's
	java      string // the same as Java's /give takes it, when that is not the same words
	container byte
	slot      byte
	n         byte // how many go in
}

// work is something made in one go: what goes where, and the action that makes it.
type work struct {
	name          string
	bedrock, java string // the block, as each server spells it ("" for the player's own grid)
	in            []put
	// craft is the request's first action, nil when the server offers none.
	craft func(c *Client) protocol.StackRequestAction
	text  string
	// shows is the data of what was made as the other player sees it in the maker's hand,
	// compared when it is set.
	shows string
}

// recipe finds the network id of the one recipe that makes `out` on `block`.
func recipe(c *Client, out, block string) uint32 {
	is := func(it []protocol.ItemStack) bool {
		return len(it) > 0 && c.itemName(it[0].NetworkID) == "minecraft:"+out
	}
	for _, r := range c.Records() {
		pk, ok := r.Pk.(*packet.CraftingData)
		if !ok {
			continue
		}
		for _, rec := range pk.ShapedRecipes {
			if rec.Block == block && is(rec.Output) {
				return rec.RecipeNetworkID
			}
		}
		for _, rec := range pk.ShapelessRecipes {
			if rec.Block == block && is(rec.Output) {
				return rec.RecipeNetworkID
			}
		}
		for _, rec := range pk.SmithingTransformRecipes {
			if rec.Block == block && is([]protocol.ItemStack{rec.Result}) {
				return rec.RecipeNetworkID
			}
		}
	}
	return 0
}

func craftOf(out, block string) func(c *Client) protocol.StackRequestAction {
	return func(c *Client) protocol.StackRequestAction {
		if id := recipe(c, out, block); id != 0 {
			return &protocol.CraftRecipeStackRequestAction{RecipeNetworkID: id, NumberOfCrafts: 1}
		}
		return nil
	}
}

// offered is the enchanting table's cheapest offer.
func offered(c *Client) protocol.StackRequestAction {
	var last *packet.PlayerEnchantOptions
	for _, r := range c.Records() {
		if pk, ok := r.Pk.(*packet.PlayerEnchantOptions); ok && len(pk.Options) > 0 {
			last = pk
		}
	}
	if last == nil {
		return nil
	}
	return &protocol.CraftRecipeStackRequestAction{RecipeNetworkID: last.Options[0].RecipeNetworkID, NumberOfCrafts: 1}
}

var works = []work{
	{name: "arrows on the crafting table", bedrock: "crafting_table", java: "crafting_table", in: []put{
		{item: "flint 2", container: protocol.ContainerCraftingInput, slot: 33, n: 1},
		{item: "stick 2", container: protocol.ContainerCraftingInput, slot: 36, n: 1},
		{item: "feather 2", container: protocol.ContainerCraftingInput, slot: 39, n: 1},
	}, craft: craftOf("arrow", "crafting_table")},
	{name: "polished andesite on the stonecutter", bedrock: "stonecutter_block", java: "stonecutter", in: []put{
		{item: "andesite 4", container: protocol.ContainerStonecutterInput, slot: 3, n: 1},
	}, craft: craftOf("polished_andesite", "stonecutter")},
	{name: "a netherite sword on the smithing table", bedrock: "smithing_table", java: "smithing_table", in: []put{
		{item: "netherite_upgrade_smithing_template 1", container: protocol.ContainerSmithingTableTemplate, slot: 53, n: 1},
		{item: "diamond_sword 1", container: protocol.ContainerSmithingTableInput, slot: 51, n: 1},
		{item: "netherite_ingot 2", container: protocol.ContainerSmithingTableMaterial, slot: 52, n: 1},
	}, craft: craftOf("netherite_sword", "smithing_table")},
	{name: "a stripe on the loom", bedrock: `loom ["direction"=2]`, java: "loom[facing=north]", in: []put{
		{item: "banner 1", container: protocol.ContainerLoomInput, slot: 9, n: 1},
		{item: "red_dye 2", container: protocol.ContainerLoomDye, slot: 10, n: 1},
	}, craft: func(*Client) protocol.StackRequestAction {
		return &protocol.CraftLoomRecipeStackRequestAction{Pattern: "bs", TimesCrafted: 1}
	}},
	{name: "a named sword on the anvil", bedrock: `anvil ["minecraft:cardinal_direction"="north"]`, java: "anvil[facing=north]", in: []put{
		{item: "iron_sword 1", container: protocol.ContainerAnvilInput, slot: 1, n: 1},
	}, craft: func(*Client) protocol.StackRequestAction {
		return &protocol.CraftRecipeOptionalStackRequestAction{}
	}, text: "Sting"},
	{name: "the first offer of the enchanting table", bedrock: "enchanting_table", java: "enchanting_table", in: []put{
		{item: "wooden_sword 1", container: protocol.ContainerEnchantingInput, slot: 14, n: 1},
		{item: "lapis_lazuli 5", container: protocol.ContainerEnchantingMaterial, slot: 15, n: 3},
	}, craft: offered},
}

// givenAs is an item as the server's own /give takes it.
func givenAs(e *Env, item string) string {
	name := strings.Fields(item)[0]
	given := item
	if e.Srv.Kind == "flint" && name == "banner" {
		given = strings.Replace(item, "banner", "white_banner", 1)
	}
	if e.Srv.Kind == "flint" && name == "potion" {
		given = strings.Replace(item, "potion", `potion[potion_contents={potion:"water"}]`, 1)
	}
	return given
}

// giveItem gives an item (Bedrock's name) and returns its slot, or -1.
func (e *Env) giveItem(c *Client, item string) int {
	name := strings.Fields(item)[0]
	given := givenAs(e, item)
	e.Console("give %s %s", c.Name, given)
	c.WaitFor(40, func() bool { return c.has("minecraft:"+name) >= 0 })
	slot := -1
	c.State(func() { slot = c.has("minecraft:" + name) })
	return slot
}

// giveNew gives an item that lands in the first free slot of the hotbar and returns that slot.
func (e *Env) giveNew(c *Client, p put) int {
	free := -1
	for i := 0; i < 9 && free < 0; i++ {
		if slotIn(c, protocol.WindowIDInventory, i).Stack.NetworkID == 0 {
			free = i
		}
	}
	given := givenAs(e, p.item)
	if e.Srv.Kind == "flint" && p.java != "" {
		given = p.java
	}
	e.Console("give %s %s", c.Name, given)
	there := func() bool {
		w := c.Inventory[protocol.WindowIDInventory]
		return free >= 0 && free < len(w) && w[free].Stack.NetworkID != 0
	}
	if !c.WaitFor(40, there) {
		return -1
	}
	return free
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "workshop", What: "things made: crafting table, stonecutter, smithing table, loom, anvil and enchanting table",
		Packets: []string{"ContainerOpen", "ContainerClose", "InventoryContent", "InventorySlot", "ItemStackResponse", "PlayerEnchantOptions",
			"UpdateBlock", "LevelSoundEvent", "PlaySound", "LevelEvent", "UpdateAttributes", "ActorEvent", "AddActor"},
		Spot: [2]int{2400, 300},
		Run:  func(e *Env) { runWorks(e, works) },
	})
}

// runWorks makes each of the works, watched by somebody else, who is shown those
// results that say what they should be.
func runWorks(e *Env, works []work) {
	o := e.Join("Bystander")
	c := e.Join("Maker")
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Place(o, x+3, z)
	e.Place(c, x, z)
	c.Look(0, 40)
	on := protocol.BlockPos{sx, -60, sz + 2}
	if e.Srv.Kind == "flint" { // which remembers the player of an earlier run
		e.Console("xp set %s 0 levels", c.Name)
	}
	id := int32(1)
	for _, w := range works {
		e.Phase("get ready for " + w.name)
		e.Console("clear %s", c.Name)
		if e.Srv.Kind == "flint" {
			e.Console("xp add %s 30 levels", c.Name)
		} else {
			e.Console("xp 30L %s", c.Name)
		}
		c.Ticks(5)
		spec := w.bedrock
		if e.Srv.Kind == "flint" {
			spec = w.java
		}
		e.Console("setblock %d %d %d %s", on[0], on[1], on[2], spec)
		type src struct {
			slot int
			id   int32
		}
		var from []src
		for _, p := range w.in {
			if p.item == "" {
				from = append(from, from[len(from)-1])
				continue
			}
			slot := e.giveNew(c, p)
			e.Check("holds "+p.item, slot >= 0 && slot < 9, "slot %d", slot)
			from = append(from, src{slot: slot})
		}
		c.selectSlot(7)
		c.Ticks(5)
		for i := range from {
			from[i].id = slotIn(c, protocol.WindowIDInventory, from[i].slot).StackNetworkID
		}
		e.Phase("open for " + w.name)
		win, ok := c.screen(on)
		e.Check("the screen opens", ok, "%v", ok)
		if !ok {
			continue
		}
		e.Phase("fill in " + w.name)
		for i, p := range w.in {
			st := moveItem(c, &id, p.n, protocol.ContainerHotBar, from[i].slot, from[i].id, p.container, int(p.slot), 0)
			e.Check(p.item+" goes in", st == 0, "status %d", st)
		}
		c.Ticks(10)
		e.Phase("make " + w.name)
		if craft := w.craft(c); craft == nil {
			e.Check("there is something to make", false, "none")
		} else {
			id -= 2
			actions := []protocol.StackRequestAction{craft}
			for _, p := range w.in {
				use := &protocol.ConsumeStackRequestAction{}
				use.Count = 1
				use.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: p.container}, Slot: p.slot, StackNetworkID: answered(c, p.container, int(p.slot))}
				actions = append(actions, use)
			}
			take := &protocol.PlaceStackRequestAction{}
			take.Count = 1
			if strings.HasPrefix(w.name, "arrows") {
				take.Count = 4
			}
			take.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerCreatedOutput}, Slot: 50, StackNetworkID: id}
			take.Destination = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerHotBar}, Slot: 8}
			actions = append(actions, take)
			req := protocol.ItemStackRequest{RequestID: id, Actions: actions}
			if w.text != "" {
				req.FilterStrings = []string{w.text}
				req.FilterCause = protocol.FilterCauseAnvilText
			}
			st := stackReq(c, req)
			e.Check("it is made", st == 0, "status %d", st)
		}
		c.Ticks(12)
		e.Phase("close after " + w.name)
		c.Send(&packet.ContainerClose{WindowID: win.WindowID, ContainerType: win.ContainerType})
		c.Ticks(12)
		if w.shows != "" {
			e.Phase("show " + w.name)
			c.selectSlot(8)
			c.Ticks(12)
			held := ""
			for _, r := range o.Records() {
				if pk, ok := r.Pk.(*packet.MobEquipment); ok && r.FromServer {
					// Mending leaves "Damage 0" on Mojang's server.
					nbt := map[string]any{}
					for k, v := range pk.NewItem.Stack.NBTData {
						if k != "Damage" {
							nbt[k] = v
						}
					}
					held = nbtText(toTree(reflect.ValueOf(nbt), newRoles(), ""))
				}
			}
			e.Check("it is what it should be", held == w.shows, "%s", held)
		}
	}
	e.Phase("tidy")
	e.Console("setblock %d %d %d air", on[0], on[1], on[2])
	clearItems(e, c, o)
}

// stackReq sends one item stack request and returns the status of its answer (255: none).
func stackReq(c *Client, req protocol.ItemStackRequest) uint8 {
	c.Send(&packet.ItemStackRequest{Requests: []protocol.ItemStackRequest{req}})
	status := uint8(255)
	c.WaitFor(30, func() bool {
		for _, r := range c.Responses {
			if r.RequestID == req.RequestID {
				status = r.Status
				return true
			}
		}
		return false
	})
	return status
}
