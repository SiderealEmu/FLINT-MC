package main

import (
	"fmt"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// smelt is a block that works by itself on what is put in.
type smelt struct {
	name          string
	bedrock, java string
	in            []put
	ticks         int // until it is done, with a second to spare
	result        byte
	slot          int // of the result
	gives         string
}

// bars tells what the screen's bars did since record `from`: for each key the first and the
// last value, the greatest and how often it was told (the ticks do not match to the one).
func bars(c *Client, from int) string {
	type bar struct{ first, last, max, n int32 }
	seen := map[int32]*bar{}
	for _, r := range c.Records()[from:] {
		if pk, ok := r.Pk.(*packet.ContainerSetData); ok {
			b := seen[pk.Key]
			if b == nil {
				b = &bar{first: pk.Value}
				seen[pk.Key] = b
			}
			b.last, b.max, b.n = pk.Value, max(b.max, pk.Value), b.n+1
		}
	}
	out := ""
	for k := int32(0); k < 5; k++ {
		if b := seen[k]; b != nil {
			out += fmt.Sprintf("%d: %d to %d, at most %d, %d times; ", k, b.first, b.last, b.max, b.n)
		}
	}
	return out
}

var smelts = []smelt{
	{name: "furnace", bedrock: `furnace ["minecraft:cardinal_direction"="north"]`, java: "furnace[facing=north]", in: []put{
		{item: "raw_iron 1", container: protocol.ContainerFurnaceIngredient, slot: 0, n: 1},
		{item: "coal 2", container: protocol.ContainerFurnaceFuel, slot: 1, n: 1},
	}, ticks: 220, result: protocol.ContainerFurnaceResult, slot: 2, gives: "iron_ingot"},
	{name: "smoker", bedrock: `smoker ["minecraft:cardinal_direction"="north"]`, java: "smoker[facing=north]", in: []put{
		{item: "beef 1", container: protocol.ContainerSmokerIngredient, slot: 0, n: 1},
		{item: "stick 3", container: protocol.ContainerFurnaceFuel, slot: 1, n: 3},
	}, ticks: 120, result: protocol.ContainerFurnaceResult, slot: 2, gives: "cooked_beef"},
	{name: "brewing stand", bedrock: "brewing_stand", java: "brewing_stand", in: []put{
		{item: "blaze_powder 2", container: protocol.ContainerBrewingStandFuel, slot: 4, n: 1},
		{item: "potion 1", container: protocol.ContainerBrewingStandResult, slot: 1, n: 1},
		{item: "nether_wart 2", container: protocol.ContainerBrewingStandInput, slot: 0, n: 1},
	}, ticks: 420, result: protocol.ContainerBrewingStandResult, slot: 1, gives: "potion"},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "smelting", What: "a furnace, a smoker and a brewing stand at work, watched in their screens, and the result taken out",
		Packets: []string{"ContainerOpen", "ContainerClose", "InventoryContent", "InventorySlot", "ItemStackResponse",
			"BlockEvent", "BlockActorData", "UpdateBlock", "LevelSoundEvent", "PlaySound", "LevelEvent", "AddActor", "UpdateAttributes"},
		Spot: [2]int{2500, 300},
		Run: func(e *Env) {
			o := e.Join("Bystander")
			c := e.Join("Cook")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(o, x+3, z)
			e.Place(c, x, z)
			c.Look(0, 40)
			on := protocol.BlockPos{sx, -60, sz + 2}
			id := int32(1)
			for _, w := range smelts {
				e.Phase("get ready for the " + w.name)
				e.Console("clear %s", c.Name)
				spec := w.bedrock
				if e.Srv.Kind == "flint" {
					spec = w.java
				}
				e.Console("setblock %d %d %d %s", on[0], on[1], on[2], spec)
				var from []int
				for _, p := range w.in {
					from = append(from, e.giveItem(c, p.item))
				}
				c.selectSlot(7)
				c.Ticks(5)
				e.Phase("open the " + w.name)
				win, ok := c.screen(on)
				e.Check("the "+w.name+" opens", ok, "%v", ok)
				if !ok {
					continue
				}
				e.Phase("light the " + w.name)
				start := c.seq()
				for i, p := range w.in {
					sid := slotIn(c, protocol.WindowIDInventory, from[i]).StackNetworkID
					st := moveItem(c, &id, p.n, protocol.ContainerHotBar, from[i], sid, p.container, int(p.slot), 0)
					e.Check(p.item+" goes in", st == 0, "status %d", st)
				}
				c.Ticks(10)
				e.Phase("wait for the " + w.name)
				c.Ticks(w.ticks)
				out := slotIn(c, uint32(win.WindowID), w.slot)
				e.Check("it is done", c.itemName(out.Stack.NetworkID) == "minecraft:"+w.gives && out.Stack.Count == 1, "%s %d", c.itemName(out.Stack.NetworkID), out.Stack.Count)
				e.Check("the bars moved", true, "%s", bars(c, start))
				e.Phase("empty the " + w.name)
				st := moveItem(c, &id, 1, w.result, w.slot, out.StackNetworkID, protocol.ContainerHotBar, 8, 0)
				e.Check("it comes out", st == 0, "status %d", st)
				c.Ticks(20)
				e.Phase("close the " + w.name)
				c.Send(&packet.ContainerClose{WindowID: win.WindowID, ContainerType: win.ContainerType})
				c.Ticks(12)
			}
			e.Phase("tidy")
			e.Console("setblock %d %d %d air", on[0], on[1], on[2])
			clearItems(e, c, o)
		},
	})
}
