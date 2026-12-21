package main

import (
	"fmt"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// windowBundle is the window a bundle's contents are sent in (InventoryContent and
// InventorySlot with the dynamic container's name).
const windowBundle = 125

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "bundle", What: "fill a bundle in the inventory screen, take stacks back out, throw the rest out by hand", Spot: [2]int{40, 1120},
		// Far from the world spawn: the stacks thrown out stay there, and a player who joins
		// a later script sees them from the spawn on Flint (it shows items in every chunk a
		// Bedrock player has) but not on Mojang's server (water@Diver/arrive/AddItemActor).
		// The inventory and sound packets are what this script is about; the rest of the
		// session is compared by the other scripts.
		Packets: []string{"InventorySlot", "InventoryContent", "ItemStackResponse", "ContainerRegistryCleanup", "LevelSoundEvent"},
		Run: func(e *Env) {
			c := e.Join("Bundler")
			o := e.Join("Onlooker")
			x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(c, x, z)
			e.Place(o, x+3, z)
			e.Phase("give")
			for _, it := range []string{"bundle 1", "stone 20", "ender_pearl 5", "dirt 64"} {
				e.Console("give %s %s", c.Name, it)
				name := "minecraft:" + strings.Fields(it)[0]
				c.WaitFor(40, func() bool { return c.has(name) >= 0 })
			}
			c.Ticks(10)
			slot := func(name string) (int, protocol.ItemInstance) {
				at, it := -1, protocol.ItemInstance{}
				c.State(func() {
					if at = c.has(name); at >= 0 {
						it = c.Inventory[protocol.WindowIDInventory][at]
					}
				})
				return at, it
			}
			bs, bundle := slot("minecraft:bundle")
			ss, stone := slot("minecraft:stone")
			ps, pearl := slot("minecraft:ender_pearl")
			ds, dirt := slot("minecraft:dirt")
			id, hasID := bundle.Stack.NBTData["bundle_id"].(int32)
			e.Check("a bundle in the inventory names the container its contents are in", bs >= 0 && hasID, "slot %d, bundle_id %v (%v)", bs, id, hasID)
			if bs < 0 || ss < 0 || ps < 0 || ds < 0 || !hasID {
				return
			}
			e.Check("the bundle's contents arrive as that container, empty", bundleView(c) == "", "%s", bundleView(c))
			e.Phase("open")
			c.Send(&packet.Interact{ActionType: packet.InteractActionOpenInventory, TargetEntityRuntimeID: c.RuntimeID})
			c.WaitFor(20, func() bool { return len(c.Opened) > 0 })
			c.Ticks(5)

			dyn := protocol.FullContainerName{ContainerID: protocol.ContainerDynamic, DynamicContainerID: protocol.Option(uint32(id))}
			hot := protocol.FullContainerName{ContainerID: protocol.ContainerHotBar}
			cur := protocol.FullContainerName{ContainerID: protocol.ContainerCursor}
			next := int32(-1)
			// move sends a take or place of n items and reports the server's answer.
			move := func(take bool, n byte, from protocol.FullContainerName, fs int, fid int32, to protocol.FullContainerName, ts int, tid int32) uint8 {
				src := protocol.StackRequestSlotInfo{Container: from, Slot: byte(fs), StackNetworkID: fid}
				dst := protocol.StackRequestSlotInfo{Container: to, Slot: byte(ts), StackNetworkID: tid}
				var a protocol.StackRequestAction
				if take {
					t := &protocol.TakeStackRequestAction{}
					t.Count, t.Source, t.Destination = n, src, dst
					a = t
				} else {
					p := &protocol.PlaceStackRequestAction{}
					p.Count, p.Source, p.Destination = n, src, dst
					a = p
				}
				status := bundleReq(c, next, a)
				next -= 2
				c.Ticks(6)
				return status
			}
			// in is the stack network id of a slot inside the bundle.
			in := func(i int) int32 {
				var sid int32
				c.State(func() {
					if w := c.Inventory[windowBundle]; i < len(w) {
						sid = w[i].StackNetworkID
					}
				})
				return sid
			}
			ok := uint8(protocol.ItemStackResponseStatusOK)

			e.Phase("fill")
			st := move(false, 20, hot, ss, stone.StackNetworkID, dyn, 0, 0)
			e.Check("a stack goes into the bundle", st == ok && bundleView(c) == "0=stone*20", "status %d, bundle holds: %s", st, bundleView(c))
			e.Phase("fill2")
			st = move(false, 5, hot, ps, pearl.StackNetworkID, dyn, 1, 0)
			e.Check("a second stack goes into the next slot", st == ok && bundleView(c) == "0=stone*20 1=ender_pearl*5", "status %d, bundle holds: %s", st, bundleView(c))
			e.Phase("heavy")
			// 20 stone and 5 pearls (a pearl weighs four stone) fill 40 of 64: 64 dirt do not fit.
			st = move(false, 64, hot, ds, dirt.StackNetworkID, dyn, 2, 0)
			e.Check("more than the bundle can carry is refused", st != ok && bundleView(c) == "0=stone*20 1=ender_pearl*5", "refused %v, bundle holds: %s", st != ok, bundleView(c))
			e.Phase("fit")
			st = move(false, 24, hot, ds, dirt.StackNetworkID, dyn, 2, 0)
			e.Check("exactly what still fits is taken", st == ok && bundleView(c) == "0=stone*20 1=ender_pearl*5 2=dirt*24", "status %d, bundle holds: %s", st, bundleView(c))
			e.Phase("take")
			st = move(true, 24, dyn, 2, in(2), cur, 0, 0)
			e.Check("the newest stack comes out onto the cursor", st == ok && bundleView(c) == "0=stone*20 1=ender_pearl*5", "status %d, bundle holds: %s", st, bundleView(c))
			var curID int32
			c.State(func() {
				for _, r := range c.Responses {
					for _, ci := range r.ContainerInfo {
						if ci.Container.ContainerID == protocol.ContainerCursor && len(ci.SlotInfo) > 0 && ci.SlotInfo[0].Count > 0 {
							curID = ci.SlotInfo[0].StackNetworkID
						}
					}
				}
			})
			st = move(false, 24, cur, 0, curID, hot, 7, 0)
			e.Check("and from the cursor into a slot", st == ok, "status %d", st)
			e.Phase("part")
			st = move(true, 2, dyn, 1, in(1), hot, 6, 0)
			e.Check("part of a stack comes out", st == ok && bundleView(c) == "0=stone*20 1=ender_pearl*3", "status %d, bundle holds: %s", st, bundleView(c))
			e.Phase("move")
			st = move(false, 1, hot, bs, bundle.StackNetworkID, hot, 8, 0)
			e.Check("the bundle itself moves to another slot", st == ok, "status %d", st)
			e.Phase("close")
			c.Send(&packet.ContainerClose{WindowID: 0xff, ContainerType: 0xff})
			c.Ticks(10)
			c.selectSlot(8)
			c.Ticks(5)
			items := func() int {
				n := 0
				c.State(func() {
					for _, en := range c.Ents {
						if en.Type == "minecraft:item" {
							n++
						}
					}
				})
				return n
			}
			heard := func() int {
				n := 0
				for _, r := range o.Records() {
					if s, isSound := r.Pk.(*packet.LevelSoundEvent); isSound && s.SoundType == "bundle.drop_contents" {
						n++
					}
				}
				return n
			}
			use := func() {
				bundle.Stack.NBTData = map[string]any{"bundle_id": id}
				c.Send(&packet.InventoryTransaction{TransactionData: &protocol.UseItemTransactionData{
					ActionType: protocol.UseItemActionClickAir, TriggerType: protocol.TriggerTypePlayerInput,
					BlockFace: -1, HotBarSlot: 8, HeldItem: bundle,
					Position: vec3(c.Pos[0], c.Pos[1]+eyeHeight, c.Pos[2]), ClientPrediction: protocol.ClientPredictionSuccess,
				}})
				c.Ticks(30)
			}
			e.Phase("use")
			use()
			e.Check("using the bundle in the hand throws its newest stack out", items() == 1 && bundleView(c) == "0=stone*20", "item entities %d, bundle holds: %s", items(), bundleView(c))
			e.Check("a player nearby hears it", heard() == 1, "bundle.drop_contents heard %d times", heard())
			e.Phase("use2")
			use()
			e.Check("using it again throws the next stack out", items() == 2 && bundleView(c) == "", "item entities %d, bundle holds: %s", items(), bundleView(c))
			clearItems(e, c, o)
		},
	})
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "bundlechest", What: "a bundle put into a chest, filled there, found again when the chest is opened anew", Spot: [2]int{40, 1140},
		// Mojang's server keeps a bundle's id for as long as it runs; Flint gives a bundle it
		// shows a client again a new one. So this script compares what the player ends up
		// with (the checks) and the answers to its requests, not the inventory packets.
		Packets: []string{"ItemStackResponse"},
		Run: func(e *Env) {
			c := e.Join("Stower")
			x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(c, x, z)
			e.Phase("give")
			e.Console("setblock %d -60 %d chest", e.Scn.Spot[0]+1, e.Scn.Spot[1])
			for _, it := range []string{"bundle 1", "stone 20", "dirt 8"} {
				e.Console("give %s %s", c.Name, it)
				name := "minecraft:" + strings.Fields(it)[0]
				c.WaitFor(40, func() bool { return c.has(name) >= 0 })
			}
			c.Ticks(10)
			slot := func(name string) (int, protocol.ItemInstance) {
				at, it := -1, protocol.ItemInstance{}
				c.State(func() {
					if at = c.has(name); at >= 0 {
						it = c.Inventory[protocol.WindowIDInventory][at]
					}
				})
				return at, it
			}
			bs, bundle := slot("minecraft:bundle")
			ss, stone := slot("minecraft:stone")
			ds, dirt := slot("minecraft:dirt")
			id, hasID := bundle.Stack.NBTData["bundle_id"].(int32)
			if bs < 0 || ss < 0 || ds < 0 || !hasID {
				e.Check("the items arrive", false, "bundle slot %d (id %v), stone slot %d, dirt slot %d", bs, hasID, ss, ds)
				return
			}
			hot := protocol.FullContainerName{ContainerID: protocol.ContainerHotBar}
			box := protocol.FullContainerName{ContainerID: protocol.ContainerLevelEntity}
			dynOf := func(id int32) protocol.FullContainerName {
				return protocol.FullContainerName{ContainerID: protocol.ContainerDynamic, DynamicContainerID: protocol.Option(uint32(id))}
			}
			next := int32(-1)
			place := func(n byte, from protocol.FullContainerName, fs int, fid int32, to protocol.FullContainerName, ts int) uint8 {
				p := &protocol.PlaceStackRequestAction{}
				p.Count = n
				p.Source = protocol.StackRequestSlotInfo{Container: from, Slot: byte(fs), StackNetworkID: fid}
				p.Destination = protocol.StackRequestSlotInfo{Container: to, Slot: byte(ts)}
				status := bundleReq(c, next, p)
				next -= 2
				c.Ticks(6)
				return status
			}
			chest := protocol.BlockPos{int32(e.Scn.Spot[0] + 1), -60, int32(e.Scn.Spot[1])}
			// open taps the chest and returns its window.
			open := func() uint32 {
				n := 0
				c.State(func() { n = len(c.Opened); delete(c.Inventory, windowBundle) })
				c.placeBlock(chest, 1, 8)
				c.WaitFor(30, func() bool { return len(c.Opened) > n })
				c.Ticks(10)
				var w uint32
				c.State(func() {
					if len(c.Opened) > n {
						w = uint32(c.Opened[len(c.Opened)-1].WindowID)
					}
				})
				return w
			}
			ok := uint8(protocol.ItemStackResponseStatusOK)

			e.Phase("fill")
			st := place(20, hot, ss, stone.StackNetworkID, dynOf(id), 0)
			e.Check("a stack goes into the bundle with no screen open", st == ok && bundleView(c) == "0=stone*20", "status %d, bundle holds: %s", st, bundleView(c))
			e.Phase("stow")
			w := open()
			st = place(1, hot, bs, bundle.StackNetworkID, box, 3)
			e.Check("the bundle goes into the chest and its contents are sent again", st == ok && bundleView(c) == "0=stone*20", "status %d, bundle holds: %s", st, bundleView(c))
			e.Phase("fill-in-chest")
			st = place(8, hot, ds, dirt.StackNetworkID, dynOf(id), 1)
			e.Check("a stack goes into the bundle lying in the chest", st == ok && bundleView(c) == "0=stone*20 1=dirt*8", "status %d, bundle holds: %s", st, bundleView(c))
			e.Phase("reopen")
			c.Send(&packet.ContainerClose{WindowID: byte(w)})
			c.Ticks(20)
			w = open()
			var stowed protocol.ItemInstance
			c.State(func() {
				if inv := c.Inventory[w]; len(inv) > 3 {
					stowed = inv[3]
				}
			})
			id, hasID = stowed.Stack.NBTData["bundle_id"].(int32)
			e.Check("opening the chest again shows the bundle and what it holds", hasID && bundleView(c) == "0=stone*20 1=dirt*8", "bundle has an id %v, holds: %s", hasID, bundleView(c))
			e.Phase("fetch")
			st = place(1, box, 3, stowed.StackNetworkID, hot, 4)
			e.Check("the bundle comes back out of the chest", st == ok, "status %d", st)
			c.Send(&packet.ContainerClose{WindowID: byte(w)})
			c.Ticks(10)
			e.Phase("use")
			c.selectSlot(4)
			c.Ticks(5)
			stowed.Stack.NBTData = map[string]any{"bundle_id": id}
			c.Send(&packet.InventoryTransaction{TransactionData: &protocol.UseItemTransactionData{
				ActionType: protocol.UseItemActionClickAir, TriggerType: protocol.TriggerTypePlayerInput,
				BlockFace: -1, HotBarSlot: 4, HeldItem: stowed,
				Position: vec3(c.Pos[0], c.Pos[1]+eyeHeight, c.Pos[2]), ClientPrediction: protocol.ClientPredictionSuccess,
			}})
			c.Ticks(30)
			e.Check("used in the hand it throws its newest stack out", bundleView(c) == "0=stone*20", "bundle holds: %s", bundleView(c))
			clearItems(e, c)
		},
	})
}

// clearItems takes away the stacks a script threw out, unrecorded. Flint shows Bedrock players
// item entities from further away than Mojang's server does, so a later script's player
// who joins near world spawn saw these stacks on some runs (water@Diver/arrive).
func clearItems(e *Env, cs ...*Client) {
	for _, c := range cs {
		c.StopRecording()
	}
	e.Console("kill @e[type=item]")
	cs[0].Ticks(5)
}

// bundleReq sends one item stack request and waits for the server's answer to it.
func bundleReq(c *Client, id int32, actions ...protocol.StackRequestAction) uint8 {
	c.Send(&packet.ItemStackRequest{Requests: []protocol.ItemStackRequest{{RequestID: id, Actions: actions}}})
	status := uint8(255)
	c.WaitFor(30, func() bool {
		for _, r := range c.Responses {
			if r.RequestID == id {
				status = r.Status
				return true
			}
		}
		return false
	})
	return status
}

// bundleView lists what the client was told is inside its bundle, slot by slot.
func bundleView(c *Client) string {
	var out []string
	c.State(func() {
		for i, it := range c.Inventory[windowBundle] {
			if it.Stack.Count > 0 {
				out = append(out, fmt.Sprintf("%d=%s*%d", i, strings.TrimPrefix(c.itemName(it.Stack.NetworkID), "minecraft:"), it.Stack.Count))
			}
		}
	})
	return strings.Join(out, " ")
}
