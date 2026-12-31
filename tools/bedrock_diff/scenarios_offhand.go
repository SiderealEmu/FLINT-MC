package main

import (
	"fmt"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// useOff uses what the off hand holds: on a block (at its upper side) or, with no block, in the air.
func (c *Client) useOff(on *protocol.BlockPos) {
	var tx protocol.UseItemTransactionData
	c.State(func() {
		tx = protocol.UseItemTransactionData{
			ActionType: protocol.UseItemActionClickAir, TriggerType: protocol.TriggerTypePlayerInput,
			BlockFace: 255, HotBarSlot: int32(c.HeldSlot), Hand: protocol.HandSlotOffHand, HeldItem: c.inOff(),
			Position:         vec3(c.Pos[0], c.Pos[1]+eyeHeight, c.Pos[2]),
			ClientPrediction: protocol.ClientPredictionSuccess,
		}
		if on != nil {
			tx.ActionType, tx.BlockPosition, tx.BlockFace = protocol.UseItemActionClickBlock, *on, 1
			tx.ClickedPosition = vec3(0.5, 1, 0.5)
			tx.BlockRuntimeID = c.World.Block(int(on[0]), int(on[1]), int(on[2]))
		}
	})
	c.Send(&packet.InventoryTransaction{TransactionData: &tx})
}

// inOff is what the off hand holds, for who has the state.
func (c *Client) inOff() (it protocol.ItemInstance) {
	if inv := c.Inventory[protocol.WindowIDOffHand]; len(inv) > 0 {
		it = inv[0]
	}
	return it
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "offhand", What: "any item in the off hand (Mojang's experiment \"Off-hand Parity\", EXPERIMENTS=offhand_parity)",
		Mobs:    []string{"cow"},
		Packets: []string{"StartGame", "ResourcePackStack", "ItemStackResponse", "InventoryContent", "InventorySlot", "MobEquipment", "UpdateBlock", "LevelSoundEvent", "CompletedUsingItem", "PlayerHotBar"},
		Spot:    [2]int{1960, 300},
		Measure: true,
		Run: func(e *Env) {
			l := e.Join("OffWatcher")
			c := e.Join("OffHander")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(l, x, z-3)
			e.Place(c, x, z)
			c.Look(0, 30)
			held := func() (s string) {
				main := c.inHand()
				c.State(func() {
					off := c.inOff()
					name := "nothing"
					if off.Stack.Count > 0 {
						name = fmt.Sprintf("%d %s", off.Stack.Count, c.itemName(off.Stack.NetworkID))
					}
					s = main + " | " + name
				})
				return s
			}
			request := int32(-1)
			// put moves what lies in a place of the inventory into the off hand, as a hand in the screen does.
			put := func(item string) uint8 {
				var slot int
				var id int32
				c.State(func() {
					if slot = c.has("minecraft:" + item); slot >= 0 {
						id = c.Inventory[protocol.WindowIDInventory][slot].StackNetworkID
					}
				})
				if slot < 0 {
					return 255
				}
				p := &protocol.PlaceStackRequestAction{}
				c.State(func() { p.Count = byte(c.Inventory[protocol.WindowIDInventory][slot].Stack.Count) })
				p.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerHotBar}, Slot: byte(slot), StackNetworkID: id}
				p.Destination = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerOffhand}, Slot: 1}
				request -= 2
				return stackReq(c, protocol.ItemStackRequest{RequestID: request, Actions: []protocol.StackRequestAction{p}})
			}
			fresh := func(item string, n int) {
				e.Phase("set up " + item)
				e.Console("clear %s", c.Name)
				c.Ticks(4)
				e.Console("give %s %s %d", c.Name, item, n)
				c.WaitFor(40, func() bool { return c.has("minecraft:"+item) >= 0 })
				c.Ticks(4)
			}
			c.Send(&packet.Interact{ActionType: packet.InteractActionOpenInventory, TargetEntityRuntimeID: c.RuntimeID})
			c.Ticks(6)
			for _, item := range []string{"torch", "stone", "bread", "iron_axe", "shield", "diamond_sword"} {
				fresh(item, 1)
				e.Phase("put " + item)
				status := put(item)
				c.Ticks(8)
				e.Check(item+" goes into the off hand", status == protocol.ItemStackResponseStatusOK, "status %d", status)
			}
			fresh("stone", 3)
			c.selectSlot(0)
			c.Ticks(4)
			for i := 0; i < 2; i++ {
				e.Phase(fmt.Sprintf("swap %d", i))
				c.State(func() { c.says = append(c.says, packet.InputFlagSwapOffhand) })
				c.Ticks(8)
				e.Check(fmt.Sprintf("hands after swap %d", i), true, "%s", held())
			}
			e.Phase("place")
			put("stone")
			c.Ticks(4)
			on := protocol.BlockPos{sx, -61, sz + 2}
			c.useOff(&on)
			c.Ticks(10)
			var up string
			c.State(func() {
				up = fmt.Sprint(c.World.Block(int(on[0]), int(on[1])+1, int(on[2])) != c.World.Block(int(on[0]), int(on[1])+3, int(on[2])))
			})
			e.Check("a block out of the off hand stands", up == "true", "%s", held())
			fresh("bread", 3)
			put("bread")
			e.Console("effect %s", map[bool]string{true: "give " + c.Name + " hunger 5 255", false: c.Name + " hunger 5 255"}[e.Srv.Kind == "flint"])
			c.Ticks(110)
			e.Phase("eat")
			c.useOff(nil)
			c.Ticks(45)
			e.Check("bread is eaten out of the off hand", true, "%s", held())
			fresh("iron_axe", 1)
			put("iron_axe")
			log := protocol.BlockPos{sx + 1, -60, sz + 2}
			e.Console("setblock %d %d %d oak_log", log[0], log[1], log[2])
			c.Ticks(6)
			var was, is uint32
			c.State(func() { was = c.World.Block(int(log[0]), int(log[1]), int(log[2])) })
			e.Phase("strip")
			c.useOff(&log)
			c.Ticks(8)
			c.State(func() { is = c.World.Block(int(log[0]), int(log[1]), int(log[2])) })
			e.Check("an axe in the off hand strips a log", is != was, "%s", held())
			// An animal, fed out of the off hand; what a tap would do is told for the button of touch screens.
			fresh("wheat", 2)
			put("wheat")
			e.Console("summon cow %.1f -60 %.1f", x, z+2)
			c.Ticks(12)
			cow := e.entity(c, "cow")
			e.Phase("look at a cow")
			c.Send(&packet.Interact{ActionType: packet.InteractActionMouseOverEntity, TargetEntityRuntimeID: cow})
			c.Ticks(8)
			var text any
			c.State(func() {
				text = c.Meta[protocol.EntityDataKeyInteractText]
			})
			e.Check("the button's text", true, "%v", text)
			for hand, name := range []string{"main", "off"} {
				e.Phase("feed the cow, " + name + " hand")
				var tx protocol.UseItemOnEntityTransactionData
				c.State(func() {
					tx = protocol.UseItemOnEntityTransactionData{
						TargetEntityRuntimeID: cow, ActionType: protocol.UseItemOnEntityActionInteract,
						HotBarSlot: int32(c.HeldSlot), Hand: byte(hand), HeldItem: []protocol.ItemInstance{c.held(), c.inOff()}[hand],
						Position:        vec3(c.Pos[0], c.Pos[1]+eyeHeight, c.Pos[2]),
						ClickedPosition: vec3(0, 0.8, 0),
					}
				})
				c.Send(&packet.InventoryTransaction{TransactionData: &tx})
				c.Ticks(10)
				if hand == 1 {
					e.Check("a cow is fed out of the off hand", true, "%s", held())
				}
			}
			e.Console("kill @e[type=cow]")
			e.Phase("clean up")
			e.Console("clear %s", c.Name)
			e.Console("setblock %d %d %d air", log[0], log[1], log[2])
			e.Console("setblock %d %d %d air", on[0], on[1]+1, on[2])
		},
	})

	// One press of the use button is a click with each hand to this experiment's client, where the item in
	// the main hand is nothing to use on a block. What the main hand opened or worked ends it, as on Java.
	scenarios = append(scenarios, &Scenario{
		Name: "bothhands", What: "one press with both hands: a block that answers the main hand, a torch in the other (EXPERIMENTS=offhand_parity)",
		Packets: []string{"ContainerOpen", "ContainerClose", "InventoryContent", "InventorySlot", "UpdateBlock"},
		Spot:    [2]int{1990, 300},
		Measure: true,
		Run: func(e *Env) {
			c := e.Join("BothHands")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			e.Place(c, float64(sx)+0.5, float64(sz)+0.5)
			c.Look(0, 30)
			e.Console("clear %s", c.Name)
			c.Ticks(4)
			e.Console("give %s torch 9", c.Name)
			c.WaitFor(40, func() bool { return c.has("minecraft:torch") >= 0 })
			c.Ticks(4)
			c.selectSlot(0)
			c.State(func() { c.says = append(c.says, packet.InputFlagSwapOffhand) })
			c.Ticks(8)
			e.Console("give %s stick 1", c.Name)
			c.Ticks(8)
			torches := func() (n int) {
				c.State(func() { n = int(c.inOff().Stack.Count) })
				return n
			}
			on := protocol.BlockPos{sx, -60, sz + 2}
			at := func(y int32) (id uint32) {
				c.State(func() { id = c.World.Block(int(on[0]), int(y), int(on[2])) })
				return id
			}
			for _, b := range []struct {
				name          string
				answers, menu bool
			}{{"stone", false, false}, {"crafting_table", true, true}, {"barrel", true, true}, {"noteblock", true, false}} {
				e.Phase("click " + b.name)
				java := b.name
				if b.name == "noteblock" && e.Srv.Kind == "flint" {
					java = "note_block"
				}
				e.Console("setblock %d %d %d %s", on[0], on[1], on[2], java)
				c.Ticks(8)
				air, had := at(-57), torches()
				opened := 0
				c.State(func() { opened = len(c.Opened) })
				c.useBlock(on, 1, [3]float32{0.5, 1, 0.5})
				c.useOff(&on)
				c.Ticks(12)
				var window *packet.ContainerOpen
				c.State(func() {
					if len(c.Opened) > opened {
						window = c.Opened[len(c.Opened)-1]
					}
				})
				if window != nil {
					c.Send(&packet.ContainerClose{WindowID: window.WindowID, ContainerType: window.ContainerType})
					c.Ticks(6)
				}
				stands := at(-59) != air
				e.Check(b.name+": the menu", (window != nil) == b.menu, "opened %v", window != nil)
				e.Check(b.name+": the torch", stands != b.answers && (torches() == had) == b.answers, "stands %v, %d fewer in the hand", stands, had-torches())
				e.Console("setblock %d %d %d air", on[0], on[1]+1, on[2])
				e.Console("setblock %d %d %d air", on[0], on[1], on[2])
				c.Ticks(6)
			}
			e.Console("clear %s", c.Name)
		},
	})
}
