package main

// What `bedrock_diff hands` does when it is told a deed instead of a click: the Bedrock half of
// tools/plugin_twins, where a Java player and a Bedrock player do the same things one after the other.

import (
	"fmt"
	"math"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// deed does what the order says, as Mojang's game sends it, and says what went wrong, if anything did.
func (c *Client) deed(o order) (problem string) {
	at := protocol.BlockPos(o.At)
	one := func() (id uint64) {
		if id = c.nearest(o.Who); id == 0 {
			problem = "no " + o.Who + " to be seen"
		}
		return id
	}
	switch o.Do {
	case "wait":
	case "look":
		c.Look(o.Yaw, o.Pitch)
	case "keys":
		c.Hold(Controls{Forward: o.Forward, Strafe: o.Strafe, Jump: o.Jump, Sneak: o.Sneak, Sprint: o.Sprint})
	case "dig":
		c.dig(at, o.Face, o.Ticks)
		return
	case "hit":
		c.punch(at, o.Face)
	case "click":
		c.useBlock(at, o.Face, o.Spot)
	case "use":
		c.useHeld(false)
	case "hold":
		c.useHeld(true)
	case "raise shield", "lower shield":
		// (Here it is up while they sneak.)
		c.Hold(Controls{Sneak: o.Do == "raise shield"})
	case "release":
		c.letGo()
	case "eat":
		c.eat()
	case "attack":
		if id := one(); id != 0 {
			c.Attack(id)
		}
	case "interact":
		if id := one(); id != 0 {
			c.useAt(id, 0.8)
		}
	case "miss":
		c.State(func() { c.missedSwing = true })
		c.Send(&packet.Animate{ActionType: packet.AnimateActionSwingArm, EntityRuntimeID: c.RuntimeID, SwingSource: packet.AnimateSwingSourceMine})
	case "select":
		c.selectSlot(o.Slot)
	case "drop":
		c.dropHeld(o.Count)
	case "chat":
		c.Send(&packet.Text{TextType: packet.TextTypeChat, SourceName: c.Name, Message: o.Text, XUID: c.conn.IdentityData().XUID})
	case "command":
		c.Command(o.Text)
	case "respawn":
		c.respawn()
	case "leave":
		c.State(func() { o.Count = int(c.Riding) })
		c.leave(uint64(o.Count))
	case "get up":
		c.Send(&packet.PlayerAction{EntityRuntimeID: c.RuntimeID, ActionType: protocol.PlayerActionStopSleeping})
	case "pick":
		c.Send(&packet.BlockPickRequest{Position: at, AddBlockNBT: o.Jump, HotBarSlot: byte(c.HeldSlot)})
	case "pick entity":
		var id int64
		c.State(func() {
			if en := c.Ents[c.nearestOf(o.Who)]; en != nil {
				id = en.UniqueID
			}
		})
		c.Send(&packet.ActorPickRequest{EntityUniqueID: id, HotBarSlot: byte(c.HeldSlot)})
	case "glide":
		c.Say(packet.InputFlagStartGliding)
	case "stop gliding":
		c.Say(packet.InputFlagStopGliding)
	case "fly":
		c.Say(packet.InputFlagStartFlying)
	case "stop flying":
		c.Say(packet.InputFlagStopFlying)
	case "sign":
		c.writeSign("Sign", at, o.Text, "")
	case "book":
		c.Send(&packet.BookEdit{ActionType: packet.BookActionReplacePage, InventorySlot: int32(c.HeldSlot), PageNumber: 0, Text: o.Text})
	case "sign book":
		c.Send(&packet.BookEdit{ActionType: packet.BookActionSign, InventorySlot: int32(c.HeldSlot), Title: o.Text, Author: c.Name})
	case "inventory":
		c.Send(&packet.Interact{ActionType: packet.InteractActionOpenInventory, TargetEntityRuntimeID: c.RuntimeID})
	case "move":
		problem = c.moveStack(o)
	case "craft":
		problem = c.craftFromBag(o)
	case "close":
		id, kind := byte(0xff), byte(0xff)
		c.State(func() {
			if n := len(c.Opened); n > 0 {
				id, kind = c.Opened[n-1].WindowID, c.Opened[n-1].ContainerType
			}
		})
		c.Send(&packet.ContainerClose{WindowID: id, ContainerType: kind})
	default:
		return "what is " + o.Do + "?"
	}
	c.Ticks(max(o.Ticks, 1))
	return problem
}

// nearest is the entity of this kind (`cow`) that stands closest, 0 for none.
func (c *Client) nearest(kind string) (id uint64) {
	c.until(func() bool { id = c.nearestOf(kind); return id != 0 })
	return id
}

func (c *Client) nearestOf(kind string) (best uint64) {
	least := math.Inf(1)
	for id, en := range c.Ents {
		if id == c.RuntimeID || strings.TrimPrefix(en.Type, "minecraft:") != kind {
			continue
		}
		far := math.Hypot(float64(en.Pos[0])-c.Pos[0], float64(en.Pos[2])-c.Pos[2])
		if far < least || far == least && id < best {
			best, least = id, far
		}
	}
	return best
}

// dig breaks a block that gives way after so many ticks.
func (c *Client) dig(at protocol.BlockPos, face int32, ticks int) {
	c.QueueBlockAction(protocol.PlayerActionStartBreak, at, face)
	c.Send(&packet.Animate{ActionType: packet.AnimateActionSwingArm, EntityRuntimeID: c.RuntimeID, SwingSource: packet.AnimateSwingSourceMine})
	c.Ticks(1)
	for range ticks {
		c.QueueBlockAction(protocol.PlayerActionCrackBreak, at, face)
		c.Ticks(1)
	}
	c.predictBreak(at, face)
	c.Ticks(1)
	c.QueueBlockAction(protocol.PlayerActionAbortBreak, at, face)
	c.Ticks(1)
}

// eat has them eat or drink up what they hold.
func (c *Client) eat() {
	var id int32
	c.State(func() { id = c.held().Stack.NetworkID })
	c.useHeld(true)
	for bite := range 8 {
		c.Ticks(4)
		if bite < 7 {
			c.Send(&packet.ActorEvent{EntityRuntimeID: c.RuntimeID, EventType: packet.ActorEventFeed, EventData: id << 16})
		}
	}
	c.useHeld(false)
}

// dropHeld throws so many of what is in the hand away, as the drop key does.
func (c *Client) dropHeld(count int) {
	var had, left, falls protocol.ItemInstance
	var slot int
	c.State(func() { slot, had = c.HeldSlot, c.held() })
	left, falls = had, had
	falls.StackNetworkID, falls.Stack.Count = 0, uint16(count)
	if left.Stack.Count -= uint16(count); left.Stack.Count == 0 {
		left = protocol.ItemInstance{}
	}
	c.Send(&packet.InventoryTransaction{Actions: []protocol.InventoryAction{
		{SourceType: protocol.InventoryActionSourceWorld, SourceFlags: protocol.Option[uint32](0), NewItem: falls},
		{SourceType: protocol.InventoryActionSourceContainer, WindowID: protocol.Option[int8](protocol.WindowIDInventory), InventorySlot: uint32(slot), OldItem: had, NewItem: left},
	}, TransactionData: &protocol.NormalTransactionData{}})
}

// ask sends a request about stacks and waits for the answer.
func (c *Client) ask(actions ...protocol.StackRequestAction) string {
	c.State(func() { c.asked -= 2 })
	if s := stackReq(c, protocol.ItemStackRequest{RequestID: c.asked - 101, Actions: actions}); s != protocol.ItemStackResponseStatusOK {
		return fmt.Sprintf("the server said %d to a request", s)
	}
	return ""
}

// places are the names of the parts of screens in orders.
var places = map[string]byte{
	"hotbar": protocol.ContainerHotBar, "bag": protocol.ContainerInventory, "chest": protocol.ContainerLevelEntity,
	"grid": protocol.ContainerCraftingInput, "made": protocol.ContainerCreatedOutput, "helmet": protocol.ContainerArmor, "offhand": protocol.ContainerOffhand,
	"fuel": protocol.ContainerFurnaceFuel, "smelts": protocol.ContainerFurnaceIngredient, "smelted": protocol.ContainerFurnaceResult,
	"anvil": protocol.ContainerAnvilInput, "anvil more": protocol.ContainerAnvilMaterial, "cursor": protocol.ContainerCursor,
}

// moveStack puts things from one place of the open screens to another.
func (c *Client) moveStack(o order) string {
	from, to := places[o.From], places[o.To]
	known := func(box byte, slot int) (id int32) {
		if id = answered(c, box, slot); id != 0 || box != protocol.ContainerHotBar && box != protocol.ContainerInventory {
			return id
		}
		c.State(func() {
			if inv := c.Inventory[protocol.WindowIDInventory]; slot < len(inv) {
				id = inv[slot].StackNetworkID
			}
		})
		return id
	}
	p := &protocol.PlaceStackRequestAction{}
	p.Count = byte(o.Count)
	p.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: from}, Slot: byte(o.Slot), StackNetworkID: known(from, o.Slot)}
	p.Destination = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: to}, Slot: byte(o.Into)}
	return c.ask(p)
}

// craftFromBag makes something with one click in the recipe book, out of the first slot of the hotbar.
func (c *Client) craftFromBag(o order) string {
	var recipe uint32
	for _, r := range c.Records() {
		if pk, ok := r.Pk.(*packet.CraftingData); ok {
			for _, rec := range pk.ShapelessRecipes {
				if strings.TrimPrefix(rec.RecipeID, "minecraft:") == o.Text {
					recipe = rec.RecipeNetworkID
				}
			}
		}
	}
	if recipe == 0 {
		return "no recipe " + o.Text
	}
	use := &protocol.ConsumeStackRequestAction{}
	use.Count = 1
	c.State(func() {
		use.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerHotBar}, Slot: 0, StackNetworkID: c.held().StackNetworkID}
	})
	put := &protocol.PlaceStackRequestAction{}
	put.Count = byte(o.Count)
	put.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerCreatedOutput}, Slot: 50, StackNetworkID: c.asked - 103}
	put.Destination = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerInventory}, Slot: byte(o.Into)}
	return c.ask(&protocol.AutoCraftRecipeStackRequestAction{RecipeNetworkID: recipe, NumberOfCrafts: 1, Ingredients: ingredients(c, recipe)}, use, put)
}
