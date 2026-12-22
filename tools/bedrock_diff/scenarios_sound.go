package main

import (
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// soundBlock is a block the sounds scenario clicks: where it stands relative to the spot,
// how each server's setblock spells it, and the face the player taps.
type soundBlock struct {
	name         string
	dx, dy, dz   int32
	bedrock      string
	java         string
	face         int32
	cursor       [3]float32
	closes       bool
	upperBedrock string
	upperJava    string
}

var soundBlocks = []soundBlock{
	{name: "door", dx: 0, dz: 2, bedrock: `wooden_door ["upper_block_bit"=false]`, java: "oak_door[half=lower,facing=east]", face: 2, cursor: [3]float32{0.5, 0.5, 0.8}, closes: true,
		upperBedrock: `wooden_door ["upper_block_bit"=true]`, upperJava: "oak_door[half=upper,facing=east]"},
	{name: "trapdoor", dx: 1, dz: 2, bedrock: "trapdoor", java: "oak_trapdoor[facing=east]", face: 1, cursor: [3]float32{0.5, 0.19, 0.5}, closes: true},
	{name: "gate", dx: -1, dz: 2, bedrock: "fence_gate", java: "oak_fence_gate[facing=south]", face: 2, cursor: [3]float32{0.5, 0.5, 0.4}, closes: true},
	{name: "button", dx: 2, dz: 1, bedrock: `wooden_button ["facing_direction"=1]`, java: "oak_button[face=floor]", face: 1, cursor: [3]float32{0.5, 0.1, 0.5}},
	{name: "lever", dx: -2, dz: 1, bedrock: `lever ["lever_direction"="up_north_south"]`, java: "lever[face=floor]", face: 1, cursor: [3]float32{0.5, 0.4, 0.5}, closes: true},
}

// useBlock taps a block face with whatever the hotbar slot holds.
func (c *Client) useBlock(on protocol.BlockPos, face int32, cursor [3]float32) {
	var tx protocol.UseItemTransactionData
	c.State(func() {
		held := protocol.ItemInstance{}
		if inv := c.Inventory[protocol.WindowIDInventory]; c.HeldSlot < len(inv) {
			held = inv[c.HeldSlot]
		}
		tx = protocol.UseItemTransactionData{
			ActionType: protocol.UseItemActionClickBlock, TriggerType: protocol.TriggerTypePlayerInput,
			BlockPosition: on, BlockFace: face, HotBarSlot: int32(c.HeldSlot), HeldItem: held,
			Position:         vec3(c.Pos[0], c.Pos[1]+eyeHeight, c.Pos[2]),
			ClickedPosition:  vec3(float64(cursor[0]), float64(cursor[1]), float64(cursor[2])),
			BlockRuntimeID:   c.World.Block(int(on[0]), int(on[1]), int(on[2])),
			ClientPrediction: protocol.ClientPredictionSuccess,
		}
	})
	c.Send(&packet.InventoryTransaction{TransactionData: &tx})
}

// useHeld uses the held item in the air (the press that starts eating, and the one the game
// sends again when its own eating timer runs out).
func (c *Client) useHeld(start bool) { c.useHeldAs(protocol.UseItemActionClickAir, start) }

// useHeldAs sends the held item's use transaction with one of the UseItemAction* kinds.
func (c *Client) useHeldAs(action uint32, start bool) {
	var tx protocol.UseItemTransactionData
	c.State(func() {
		held := protocol.ItemInstance{}
		if inv := c.Inventory[protocol.WindowIDInventory]; c.HeldSlot < len(inv) {
			held = inv[c.HeldSlot]
		}
		tx = protocol.UseItemTransactionData{
			ActionType: action, TriggerType: protocol.TriggerTypePlayerInput,
			BlockFace: 255, HotBarSlot: int32(c.HeldSlot), HeldItem: held,
			Position:         vec3(c.Pos[0], c.Pos[1]+eyeHeight, c.Pos[2]),
			ClientPrediction: protocol.ClientPredictionSuccess,
		}
		c.startUse = start
	})
	c.Send(&packet.InventoryTransaction{TransactionData: &tx})
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "sounds", What: "doors, a button, a lever, a chest, placing, tilling, lighting, throwing, a hit, eating, a bucket: what the player and a bystander hear",
		Mobs:    []string{"cow", "snowball"},
		Packets: []string{"LevelSoundEvent", "PlaySound", "ActorEvent", "CompletedUsingItem", "BlockEvent"},
		Spot:    [2]int{1500, 300},
		Run: func(e *Env) {
			l := e.Join("Listener")
			c := e.Join("Hearer")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(l, x, z-2)
			e.Place(c, x, z)
			c.Look(0, 30)
			block := func(spec string, bx, by, bz int32) {
				e.Console("setblock %d %d %d %s", bx, by, bz, spec)
			}
			for _, b := range soundBlocks {
				lower, upper := b.bedrock, b.upperBedrock
				if e.Srv.Kind == "flint" {
					lower, upper = b.java, b.upperJava
				}
				block(lower, sx+b.dx, -60+b.dy, sz+b.dz)
				if upper != "" {
					block(upper, sx+b.dx, -59+b.dy, sz+b.dz)
				}
			}
			c.Ticks(20)
			for _, b := range soundBlocks {
				pos := protocol.BlockPos{sx + b.dx, -60 + b.dy, sz + b.dz}
				at := func() uint32 { return c.World.Block(int(pos[0]), int(pos[1]), int(pos[2])) }
				var before uint32
				c.State(func() { before = at() })
				e.Check("the "+b.name+" is there", before != airHash, "block id %d", before)
				e.Phase(b.name + " on")
				c.useBlock(pos, b.face, b.cursor)
				changed := c.WaitFor(20, func() bool { return at() != before })
				e.Check("a tap changes the "+b.name, changed, "block id %d before", before)
				c.Ticks(10)
				if !b.closes {
					// A wooden button springs back by itself after a second and a half.
					e.Phase(b.name + " off")
					back := c.WaitFor(60, func() bool { return at() == before })
					e.Check("the "+b.name+" springs back", back, "")
					c.Ticks(10)
					continue
				}
				e.Phase(b.name + " off")
				c.useBlock(pos, b.face, b.cursor)
				back := c.WaitFor(20, func() bool { return at() == before })
				e.Check("a second tap puts the "+b.name+" back", back, "")
				c.Ticks(10)
			}

			// arm gives the player an item and holds it.
			arm := func(item string) int {
				e.Phase("give " + item)
				e.Console("give %s %s 1", c.Name, item)
				got := c.WaitFor(40, func() bool { return c.has("minecraft:"+item) >= 0 })
				slot := -1
				c.State(func() { slot = c.has("minecraft:" + item) })
				e.Check("the "+item+" arrives", got, "slot %d", slot)
				if !got {
					e.Fail("no %s", item)
				}
				c.selectSlot(slot)
				c.Ticks(5)
				return slot
			}
			gone := func(item string) bool {
				return c.WaitFor(40, func() bool { return c.has("minecraft:"+item) < 0 })
			}
			blockAt := func(p protocol.BlockPos) (id uint32) {
				c.State(func() { id = c.World.Block(int(p[0]), int(p[1]), int(p[2])) })
				return id
			}
			top := [3]float32{0.5, 1, 0.5}

			arm("dirt")
			e.Phase("place")
			c.Look(90, 60)
			spot := protocol.BlockPos{sx - 1, -60, sz}
			c.useBlock(protocol.BlockPos{sx - 1, -61, sz}, 1, top)
			placed := c.WaitFor(20, func() bool {
				return c.World.Block(int(spot[0]), int(spot[1]), int(spot[2])) == blockHash("minecraft:dirt")
			})
			e.Check("the dirt is placed", placed, "block id %d", blockAt(spot))
			c.Ticks(10)

			arm("wooden_hoe")
			e.Phase("till")
			field := protocol.BlockPos{sx + 1, -61, sz - 1}
			was := blockAt(field)
			c.useBlock(field, 1, top)
			tilled := c.WaitFor(20, func() bool { return c.World.Block(int(field[0]), int(field[1]), int(field[2])) != was })
			e.Check("the hoe tills the grass", tilled, "block id %d", blockAt(field))
			c.Ticks(10)

			arm("flint_and_steel")
			e.Phase("ignite")
			fire := protocol.BlockPos{sx - 1, -60, sz - 1}
			c.useBlock(protocol.BlockPos{sx - 1, -61, sz - 1}, 1, top)
			lit := c.WaitFor(20, func() bool { return c.World.Block(int(fire[0]), int(fire[1]), int(fire[2])) != airHash })
			e.Check("flint and steel lights a fire", lit, "block id %d", blockAt(fire))
			c.Ticks(5)
			e.Console("setblock %d %d %d air", fire[0], fire[1], fire[2])
			c.Ticks(10)

			arm("snowball")
			e.Phase("throw")
			c.Look(0, -20)
			c.useHeld(false)
			e.Check("the snowball is thrown", gone("snowball"), "")
			c.Ticks(20)

			e.Phase("chest")
			chest := protocol.BlockPos{sx + 2, -60, sz}
			e.Console("setblock %d %d %d chest", chest[0], chest[1], chest[2])
			c.WaitFor(20, func() bool { return c.World.Block(int(chest[0]), int(chest[1]), int(chest[2])) != airHash })
			e.Phase("chest open")
			c.useBlock(chest, 4, [3]float32{0, 0.5, 0.5})
			opened := c.WaitFor(20, func() bool { return len(c.Opened) > 0 })
			e.Check("the chest opens", opened, "")
			c.Ticks(10)
			e.Phase("chest close")
			var window byte
			c.State(func() {
				if len(c.Opened) > 0 {
					window = c.Opened[len(c.Opened)-1].WindowID
				}
			})
			c.Send(&packet.ContainerClose{WindowID: window})
			c.Ticks(15)

			e.Phase("level up")
			if e.Srv.Kind == "flint" {
				e.Console("xp add %s 1 levels", c.Name)
			} else {
				e.Console("xp 1L %s", c.Name)
			}
			c.Ticks(15)

			e.Phase("summon")
			e.Console("kill @e[type=cow]")
			e.Console("summon cow %.1f -60 %.1f", x+1.3, z-1.3)
			var cow uint64
			seen := c.WaitFor(40, func() bool {
				for _, en := range c.Ents {
					if en.Type == "minecraft:cow" {
						cow = en.RuntimeID
						return true
					}
				}
				return false
			})
			e.Check("the cow appears", seen, "")
			if seen {
				e.Phase("attack")
				c.Look(-135, 30)
				c.Attack(cow)
				c.Ticks(15)
			}
			e.Phase("tidy")
			e.Console("kill @e[type=cow]")
			c.Ticks(10)
			// What the cow dropped lies about a block from where the water is poured next, and
			// now and then it lands in it with a splash.
			e.Console("kill @e[type=item]")
			c.Ticks(2)

			arm("golden_apple")
			e.Phase("eat")
			c.useHeld(true)
			// The game eats for 32 ticks, telling the server about each bite (the crumbs and
			// the crunch), and then uses the item once more.
			var apple int32
			c.State(func() {
				if inv := c.Inventory[protocol.WindowIDInventory]; c.HeldSlot < len(inv) {
					apple = inv[c.HeldSlot].Stack.NetworkID
				}
			})
			c.Ticks(4)
			for i := 0; i < 7; i++ {
				c.Ticks(4)
				if i < 6 {
					c.Send(&packet.ActorEvent{EntityRuntimeID: c.RuntimeID, EventType: packet.ActorEventFeed, EventData: apple << 16})
				}
			}
			c.Ticks(1)
			c.useHeld(false)
			e.Check("the golden apple is eaten", gone("golden_apple"), "")
			c.Ticks(20)

			arm("water_bucket")
			e.Phase("pour")
			c.Look(-90, 60)
			pool := protocol.BlockPos{sx + 1, -60, sz}
			c.useBlock(protocol.BlockPos{sx + 1, -61, sz}, 1, top)
			poured := c.WaitFor(20, func() bool { return c.World.Block(int(pool[0]), int(pool[1]), int(pool[2])) != airHash })
			e.Check("the bucket pours water", poured, "block id %d", blockAt(pool))
			c.Ticks(6) // it flows to the player's feet: a splash
			e.Phase("scoop")
			c.State(func() {
				if s := c.has("minecraft:bucket"); s >= 0 {
					c.HeldSlot = s
				}
			})
			c.useBlock(pool, 1, top)
			scooped := c.WaitFor(20, func() bool { return c.has("minecraft:water_bucket") >= 0 })
			e.Check("the bucket scoops the water up again", scooped, "")
			c.Ticks(20)
		},
	})
}
