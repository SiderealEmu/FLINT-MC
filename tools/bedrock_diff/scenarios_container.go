package main

import (
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// openable is a block with a screen: how each server's setblock spells it, and where in the
// screen the script puts what (container 0xff: nothing goes in).
type openable struct {
	name          string
	bedrock, java string
	container     byte
	slot          byte
	item          string // from the player's hotbar
}

var openables = []openable{
	{name: "chest", bedrock: `chest ["minecraft:cardinal_direction"="north"]`, java: "chest[facing=north]", container: protocol.ContainerLevelEntity, slot: 5, item: "stone"},
	{name: "trapped chest", bedrock: `trapped_chest ["minecraft:cardinal_direction"="north"]`, java: "trapped_chest[facing=north]", container: protocol.ContainerLevelEntity, slot: 0, item: "stone"},
	{name: "ender chest", bedrock: `ender_chest ["minecraft:cardinal_direction"="north"]`, java: "ender_chest[facing=north]", container: protocol.ContainerLevelEntity, slot: 3, item: "stone"},
	{name: "barrel", bedrock: `barrel ["facing_direction"=2]`, java: "barrel[facing=north]", container: protocol.ContainerBarrel, slot: 1, item: "stone"},
	{name: "shulker box", bedrock: "undyed_shulker_box", java: "shulker_box[facing=up]", container: protocol.ContainerShulkerBox, slot: 26, item: "stone"},
	{name: "hopper", bedrock: `hopper ["facing_direction"=0]`, java: "hopper[facing=down]", container: protocol.ContainerLevelEntity, slot: 2, item: "stone"},
	{name: "dispenser", bedrock: `dispenser ["facing_direction"=2]`, java: "dispenser[facing=north]", container: protocol.ContainerLevelEntity, slot: 4, item: "stone"},
	{name: "dropper", bedrock: `dropper ["facing_direction"=2]`, java: "dropper[facing=north]", container: protocol.ContainerLevelEntity, slot: 8, item: "stone"},
	{name: "crafter", bedrock: `crafter ["orientation"="north_up"]`, java: "crafter[orientation=north_up]", container: protocol.ContainerLevelEntity, slot: 0, item: "stone"},
	{name: "furnace", bedrock: `furnace ["minecraft:cardinal_direction"="north"]`, java: "furnace[facing=north]", container: protocol.ContainerFurnaceIngredient, slot: 0, item: "stone"},
	{name: "blast furnace", bedrock: `blast_furnace ["minecraft:cardinal_direction"="north"]`, java: "blast_furnace[facing=north]", container: protocol.ContainerFurnaceFuel, slot: 1, item: "coal"},
	{name: "smoker", bedrock: `smoker ["minecraft:cardinal_direction"="north"]`, java: "smoker[facing=north]", container: protocol.ContainerFurnaceFuel, slot: 1, item: "coal"},
	{name: "brewing stand", bedrock: "brewing_stand", java: "brewing_stand", container: protocol.ContainerBrewingStandFuel, slot: 4, item: "blaze_powder"},
	{name: "crafting table", bedrock: "crafting_table", java: "crafting_table", container: protocol.ContainerCraftingInput, slot: 32, item: "stone"},
	{name: "anvil", bedrock: `anvil ["minecraft:cardinal_direction"="south"]`, java: "anvil[facing=north]", container: protocol.ContainerAnvilInput, slot: 1, item: "stone"},
	{name: "grindstone", bedrock: `grindstone ["attachment"="standing","direction"=0]`, java: "grindstone[face=floor,facing=north]", container: 0xff},
	{name: "stonecutter", bedrock: "stonecutter_block", java: "stonecutter", container: protocol.ContainerStonecutterInput, slot: 3, item: "stone"},
	{name: "loom", bedrock: `loom ["direction"=2]`, java: "loom[facing=north]", container: 0xff},
	{name: "cartography table", bedrock: "cartography_table", java: "cartography_table", container: 0xff},
	{name: "smithing table", bedrock: "smithing_table", java: "smithing_table", container: 0xff},
	{name: "enchanting table", bedrock: "enchanting_table", java: "enchanting_table", container: protocol.ContainerEnchantingInput, slot: 14, item: "iron_sword"},
	{name: "beacon", bedrock: "beacon", java: "beacon", container: 0xff},
}

// slotIn is what the client was told a slot of an open window holds.
func slotIn(c *Client, window uint32, slot int) (it protocol.ItemInstance) {
	c.State(func() {
		if w := c.Inventory[window]; slot >= 0 && slot < len(w) {
			it = w[slot]
		}
	})
	return
}

// moveItem places n items from one slot of a screen into another (the numbers after the slots
// are the stack network ids of what they hold).
func moveItem(c *Client, id *int32, n byte, from byte, fs int, fid int32, to byte, ts int, tid int32) uint8 {
	p := &protocol.PlaceStackRequestAction{}
	p.Count = n
	p.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: from}, Slot: byte(fs), StackNetworkID: fid}
	p.Destination = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: to}, Slot: byte(ts), StackNetworkID: tid}
	*id -= 2
	return bundleReq(c, *id, p)
}

// answered is the stack network id the server's last answer gave a slot.
func answered(c *Client, container byte, slot int) (id int32) {
	c.State(func() {
		for _, r := range c.Responses {
			for _, ci := range r.ContainerInfo {
				for _, s := range ci.SlotInfo {
					if ci.Container.ContainerID == container && int(s.Slot) == slot && s.Count > 0 {
						id = s.StackNetworkID
					}
				}
			}
		}
	})
	return
}

// screens opens the block at `on` and returns the window, or false.
func (c *Client) screen(on protocol.BlockPos) (w *packet.ContainerOpen, ok bool) {
	n := 0
	c.State(func() { n = len(c.Opened) })
	c.useBlock(on, 1, [3]float32{0.5, 0.9, 0.5})
	ok = c.WaitFor(30, func() bool { return len(c.Opened) > n })
	c.State(func() {
		if ok {
			w = c.Opened[len(c.Opened)-1]
		}
	})
	c.Ticks(8)
	return
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "containers", What: "every block with a screen: opened, something put in and taken out, closed, with someone looking on",
		Packets: []string{"ContainerOpen", "ContainerClose", "ContainerSetData", "InventoryContent", "InventorySlot", "ItemStackResponse",
			"BlockEvent", "BlockActorData", "UpdateBlock", "LevelSoundEvent", "PlaySound", "LevelEvent"},
		Spot: [2]int{2300, 300},
		Run: func(e *Env) {
			o := e.Join("Bystander")
			c := e.Join("Opener")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(o, x+3, z)
			e.Place(c, x, z)
			c.Look(0, 40)
			for _, it := range []string{"stone 32", "coal 16", "blaze_powder 4", "iron_sword 1"} {
				e.Console("give %s %s", c.Name, it)
				name := "minecraft:" + strings.Fields(it)[0]
				c.WaitFor(40, func() bool { return c.has(name) >= 0 })
			}
			c.selectSlot(8)
			c.Ticks(5)
			on := protocol.BlockPos{sx, -60, sz + 2}
			id := int32(1)
			for _, b := range openables {
				e.Phase("set up " + b.name)
				spec := b.bedrock
				if e.Srv.Kind == "flint" {
					spec = b.java
				}
				e.Console("setblock %d %d %d air", on[0], on[1], on[2])
				e.Console("setblock %d %d %d %s", on[0], on[1], on[2], spec)
				c.Ticks(8)
				e.Phase("open " + b.name)
				w, ok := c.screen(on)
				e.Check(b.name+" opens", ok, "%v", ok)
				if !ok {
					continue
				}
				if b.container != 0xff {
					e.Phase("fill " + b.name)
					from := -1
					c.State(func() { from = c.has("minecraft:" + b.item) })
					it := slotIn(c, protocol.WindowIDInventory, from).StackNetworkID
					if now := answered(c, protocol.ContainerHotBar, from); now != 0 {
						it = now
					}
					n := byte(2)
					if b.item == "iron_sword" {
						n = 1
					}
					st := moveItem(c, &id, n, protocol.ContainerHotBar, from, it, b.container, int(b.slot), 0)
					c.Ticks(8)
					e.Check(b.item+" goes into the "+b.name, st == protocol.ItemStackResponseStatusOK, "status %d", st)
					e.Phase("empty " + b.name)
					if st == protocol.ItemStackResponseStatusOK {
						st = moveItem(c, &id, 1, b.container, int(b.slot), answered(c, b.container, int(b.slot)), protocol.ContainerHotBar, 7, 0)
						c.Ticks(8)
						e.Check("one comes back out of the "+b.name, st == protocol.ItemStackResponseStatusOK, "status %d", st)
						st = moveItem(c, &id, 1, protocol.ContainerHotBar, 7, answered(c, protocol.ContainerHotBar, 7), protocol.ContainerHotBar, from, answered(c, protocol.ContainerHotBar, from))
						e.Check("and back to its stack", st == protocol.ItemStackResponseStatusOK, "status %d", st)
					}
				}
				e.Phase("close " + b.name)
				c.Send(&packet.ContainerClose{WindowID: w.WindowID, ContainerType: w.ContainerType})
				c.Ticks(16)
			}
			// The way a shulker box faces is in its block actor, not in the block.
			e.Phase("put a shulker box on the side of a block")
			if e.Srv.Kind == "flint" {
				e.Console("give %s shulker_box 1", c.Name)
			} else {
				e.Console("give %s undyed_shulker_box 1", c.Name)
			}
			c.WaitFor(40, func() bool { return c.has("minecraft:undyed_shulker_box") >= 0 })
			slot := -1
			c.State(func() { slot = c.has("minecraft:undyed_shulker_box") })
			e.Check("holds a shulker box", slot >= 0, "slot %d", slot)
			e.Console("setblock %d %d %d stone", on[0], on[1], on[2])
			if slot >= 0 {
				c.selectSlot(slot)
				c.Ticks(5)
				c.placeBlock(on, 5, slot)
			}
			c.Ticks(8)
			// A hopper without and with power.
			e.Phase("power a hopper")
			e.Console("setblock %d %d %d air", on[0]+1, on[1], on[2])
			e.Console("setblock %d %d %d air", on[0], on[1], on[2])
			if e.Srv.Kind == "flint" {
				e.Console("setblock %d %d %d hopper[facing=down]", on[0], on[1], on[2])
			} else {
				e.Console(`setblock %d %d %d hopper ["facing_direction"=0]`, on[0], on[1], on[2])
			}
			c.Ticks(5)
			e.Console("setblock %d %d %d redstone_block", on[0]+1, on[1], on[2])
			c.Ticks(8)
			e.Phase("tidy")
			e.Console("setblock %d %d %d air", on[0]+1, on[1], on[2])
			c.Ticks(8) // else both blocks may go in one tick on one server only
			e.Console("setblock %d %d %d air", on[0], on[1], on[2])
			clearItems(e, c, o)
		},
	})
}
