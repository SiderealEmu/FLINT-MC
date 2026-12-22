package main

import (
	"fmt"
	"math"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Items handed out by the give scenario: names that are the same in both editions, picked to
// cover blocks, tools with durability, food, buckets, armour and oddly encoded items.
var giveItems = []string{
	"stone", "oak_log", "oak_planks", "cobblestone", "dirt", "sand", "glass", "torch",
	"crafting_table", "furnace", "chest", "iron_ingot", "gold_ingot", "diamond", "coal", "stick",
	"iron_pickaxe", "diamond_sword", "bow", "arrow", "bread", "apple", "cooked_beef",
	"water_bucket", "bucket", "shield", "ender_pearl", "white_wool", "iron_helmet", "elytra",
	"compass", "shears", "flint_and_steel", "tnt", "redstone", "lever",
}

// Mobs summoned by the summon scenario. (The wolf comes before the skeleton: one that finds its
// prey there in its very first tick is shown angry from the start, on either server.)
var summonMobs = []string{"wolf", "cow", "pig", "chicken", "zombie", "skeleton", "creeper", "spider", "villager", "iron_golem", "armor_stand", "slime"}

func init() {
	spot := func(n int) [2]int { return [2]int{300 + 100*n, 100} }
	scenarios = append(scenarios,
		&Scenario{
			Name: "falldamage", What: "fall fifteen blocks and take the damage", Spot: spot(0),
			Run: func(e *Env) {
				c := e.Join("Faller")
				x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
				e.Place(c, x, z)
				// Flint follows Java, where a player who has just joined cannot be hurt for
				// three seconds: wait that out so both servers are asked the same thing.
				c.Ticks(70)
				e.Phase("fall")
				e.Console("tp %s %.1f -45 %.1f", c.Name, x, z)
				c.WaitFor(40, func() bool { return c.Pos[1] > -46 })
				landed := c.WaitFor(100, func() bool { return c.OnGround })
				// The lowest health in the second after landing: a full stomach heals a
				// point back within half a second.
				health := float32(20)
				for i := 0; i < 20; i++ {
					c.Ticks(1)
					c.State(func() { health = min(health, c.Health) })
				}
				e.Check("the player lands", landed, "landed %v", landed)
				e.Check("a fifteen block fall hurts", health < 20 && health > 0, "health %.1f", health)
				e.Measure("health after a fifteen block fall", float64(health), 1.5)
			},
		},
		&Scenario{
			Name: "players", What: "a second player arrives, sneaks, raises a shield, swings, chats and leaves", Spot: spot(1),
			Run: func(e *Env) {
				a := e.Join("Alice")
				x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
				e.Place(a, x, z)
				e.Phase("arrive")
				b := e.Join("Bob")
				e.Place(b, x+2, z)
				a.Ticks(20)
				seen := false
				a.State(func() {
					for _, en := range a.Ents {
						seen = seen || en.Type == "minecraft:player"
					}
				})
				e.Check("the first player sees the second arrive", seen, "AddPlayer %v", seen)
				e.Phase("sneak")
				b.Hold(Controls{Sneak: true})
				b.Ticks(10)
				e.Check("the first player sees the second sneak", sneaks(a, b), "sneaking %v", sneaks(a, b))
				b.Hold(Controls{})
				b.Ticks(6)
				e.Check("and stand up again", !sneaks(a, b), "sneaking %v", sneaks(a, b))
				e.Phase("shield")
				e.Cmd("give %s shield", b.Name)
				b.WaitFor(40, func() bool { return b.has("minecraft:shield") >= 0 })
				var slot int
				b.State(func() { slot = b.has("minecraft:shield") })
				b.selectSlot(slot)
				b.Ticks(10)
				b.Hold(Controls{Sneak: true})
				b.Ticks(20)
				b.Hold(Controls{})
				b.Ticks(10)
				e.Phase("swing")
				b.Send(&packet.Animate{ActionType: packet.AnimateActionSwingArm, EntityRuntimeID: b.RuntimeID})
				b.Ticks(6)
				e.Phase("chat")
				b.Send(&packet.Text{TextType: packet.TextTypeChat, SourceName: b.Name, Message: "hello there"})
				heard := a.WaitFor(20, func() bool {
					for _, t := range a.Texts {
						if strings.Contains(t, "hello there") {
							return true
						}
					}
					return false
				})
				e.Check("chat reaches the other player", heard, "heard %v", heard)
				e.Phase("leave")
				b.Close()
				gone := a.WaitFor(40, func() bool {
					for _, en := range a.Ents {
						if en.Type == "minecraft:player" {
							return false
						}
					}
					return true
				})
				e.Check("a player who leaves disappears", gone, "removed %v", gone)
			},
		},
		&Scenario{
			Name: "inventory", What: "get items, move a stack in the inventory screen, drop one", Spot: spot(2),
			Run: func(e *Env) {
				c := e.Join("Packer")
				x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
				e.Place(c, x, z)
				e.Phase("give")
				e.Console("give %s stone 20", c.Name)
				got := c.WaitFor(40, func() bool { return c.has("minecraft:stone") >= 0 })
				var slot int
				var item protocol.ItemInstance
				c.State(func() {
					if slot = c.has("minecraft:stone"); slot >= 0 {
						item = c.Inventory[protocol.WindowIDInventory][slot]
					}
				})
				e.Check("given items arrive", got && item.Stack.Count == 20, "slot %d count %d", slot, item.Stack.Count)
				if !got {
					return
				}
				e.Phase("open")
				c.Send(&packet.Interact{ActionType: packet.InteractActionOpenInventory, TargetEntityRuntimeID: c.RuntimeID})
				opened := c.WaitFor(20, func() bool { return len(c.Opened) > 0 })
				e.Check("the inventory screen opens", opened, "ContainerOpen %v", opened)
				e.Phase("move")
				src := protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerHotBar}, Slot: byte(slot), StackNetworkID: item.StackNetworkID}
				dst := protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerInventory}, Slot: 20}
				place := &protocol.PlaceStackRequestAction{}
				place.Count, place.Source, place.Destination = 20, src, dst
				c.Send(&packet.ItemStackRequest{Requests: []protocol.ItemStackRequest{{RequestID: -1, Actions: []protocol.StackRequestAction{place}}}})
				answered := c.WaitFor(20, func() bool { return len(c.Responses) > 0 })
				var status uint8 = 255
				var newID int32
				c.State(func() {
					if len(c.Responses) > 0 {
						status = c.Responses[0].Status
						for _, ci := range c.Responses[0].ContainerInfo {
							for _, si := range ci.SlotInfo {
								if si.Slot == 20 {
									newID = si.StackNetworkID
								}
							}
						}
					}
				})
				e.Check("moving a stack is accepted", answered && status == protocol.ItemStackResponseStatusOK, "answered %v, status %d", answered, status)
				e.Phase("drop")
				drop := &protocol.DropStackRequestAction{Count: 1, Source: protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerInventory}, Slot: 20, StackNetworkID: newID}}
				c.Send(&packet.ItemStackRequest{Requests: []protocol.ItemStackRequest{{RequestID: -3, Actions: []protocol.StackRequestAction{drop}}}})
				dropped := c.WaitFor(30, func() bool {
					for _, en := range c.Ents {
						if en.Type == "minecraft:item" {
							return true
						}
					}
					return false
				})
				e.Check("dropping an item puts it in the world", dropped, "item entity %v", dropped)
				e.Phase("close")
				c.Send(&packet.ContainerClose{WindowID: 0xff, ContainerType: 0xff})
				c.Ticks(10)
			},
		},
		&Scenario{
			Name: "gamemode", What: "switch to creative and back to survival", Spot: spot(3),
			Run: func(e *Env) {
				c := e.Join("Moder")
				x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
				e.Place(c, x, z)
				e.Phase("creative")
				e.Console("gamemode creative %s", c.Name)
				c.Ticks(20)
				var mode int32
				mayFly := false
				c.State(func() {
					mode = c.GameMode
					if c.Abilities != nil {
						for _, l := range c.Abilities.Layers {
							mayFly = mayFly || l.Values&protocol.AbilityMayFly != 0
						}
					}
				})
				e.Check("the client is told it is in creative", mode == packet.GameTypeCreative, "game type %d", mode)
				// The game works flight out from the game mode when the server sends no abilities.
				mayFly = mayFly || mode == packet.GameTypeCreative
				e.Check("creative lets the player fly", mayFly, "may fly %v", mayFly)
				e.Phase("survival")
				e.Console("gamemode survival %s", c.Name)
				c.Ticks(20)
				c.State(func() { mode = c.GameMode })
				e.Check("the client is told it is back in survival", mode == packet.GameTypeSurvival, "game type %d", mode)
			},
		},
		&Scenario{
			Name: "death", What: "die and respawn", Spot: spot(4),
			Run: func(e *Env) {
				c := e.Join("Victim")
				x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
				e.Place(c, x, z)
				e.Phase("die")
				e.Console("kill %s", c.Name)
				died := c.WaitFor(40, func() bool { return c.Dead })
				e.Check("the client is told it died", died, "health %.1f", c.Health)
				c.Ticks(20)
				e.Phase("respawn")
				var before int
				c.State(func() {
					before = c.Respawns
					// The game shrinks its own player when it dies, told to or not, and
					// only a server gives the size back.
					c.Meta[protocol.EntityDataKeyWidth], c.Meta[protocol.EntityDataKeyHeight] = float32(0.2), float32(0.2)
				})
				c.Send(&packet.Respawn{State: packet.RespawnStateClientReadyToSpawn, EntityRuntimeID: c.RuntimeID})
				ready := c.WaitFor(60, func() bool { return c.Respawns > before })
				c.Send(&packet.PlayerAction{EntityRuntimeID: c.RuntimeID, ActionType: protocol.PlayerActionRespawn})
				alive := c.WaitFor(60, func() bool { return c.Health > 0 })
				c.Ticks(20)
				e.Check("the server answers the respawn request", ready, "Respawn (ready) %v", ready)
				e.Check("the player is alive again", alive, "health %.1f", c.Health)
				var width, height any
				c.State(func() { width, height = c.Meta[protocol.EntityDataKeyWidth], c.Meta[protocol.EntityDataKeyHeight] })
				// Without it the respawned player walks part of the way into blocks.
				e.Check("the player's body is full size again", width == float32(0.6) && height == float32(1.8), "%v wide, %v high", width, height)
			},
		},
		&Scenario{
			Name: "sky", What: "night falls, rain starts and stops", Spot: spot(5),
			Run: func(e *Env) {
				c := e.Join("Skywatch")
				x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
				e.Place(c, x, z)
				e.Phase("night")
				e.Console("time set 13000")
				c.Ticks(20)
				e.Phase("rain")
				e.Console("weather rain")
				c.Ticks(40)
				e.Phase("clear")
				e.Console("weather clear")
				c.Ticks(30)
				e.Console("time set 1000")
			},
		},
		&Scenario{
			Name: "give", What: "receive " + fmt.Sprint(len(giveItems)) + " different items, each compared field by field", Spot: spot(6),
			Run: func(e *Env) {
				c := e.Join("Hoarder")
				x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
				e.Place(c, x, z)
				missing := 0
				for _, it := range giveItems {
					e.Phase("give " + it)
					e.Console("give %s %s 1", c.Name, it)
					if !c.WaitFor(20, func() bool { return c.has("minecraft:"+it) >= 0 }) {
						missing++
					}
				}
				e.Check("every given item arrives", missing == 0, "%d of %d did not arrive", missing, len(giveItems))
			},
		},
		&Scenario{
			Name: "summon", What: "see " + fmt.Sprint(len(summonMobs)) + " kinds of mobs appear, each compared field by field", Spot: spot(7),
			Mobs: append([]string{"villager_v2"}, summonMobs...),
			Run: func(e *Env) {
				c := e.Join("Rancher")
				x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
				e.Place(c, x, z)
				// In creative the hostile mobs leave the player alone: a creeper that reaches it
				// before the script ends blows it up on one server and not the other.
				e.Console("gamemode creative %s", c.Name)
				e.Console("kill @e[type=!player]")
				c.Ticks(10)
				missing := 0
				for i, m := range summonMobs {
					e.Phase("summon " + m)
					mx, mz := x+4+float64(i%4)*3, z-6+math.Floor(float64(i)/4)*4
					e.Console("summon %s %.1f -60 %.1f", m, mx, mz)
					ok := c.WaitFor(30, func() bool {
						for _, en := range c.Ents {
							if strings.HasPrefix(en.Type, "minecraft:"+m) && math.Abs(float64(en.Pos[0])-mx) < 3 {
								return true
							}
						}
						return false
					})
					if !ok {
						missing++
					}
					c.Ticks(10)
				}
				e.Check("every summoned mob appears", missing == 0, "%d of %d did not appear", missing, len(summonMobs))
				e.Console("kill @e[type=!player]")
			},
		},
	)
}

// sneaks tells whether client a sees player b sneaking (the Sneaking flag in b's data).
func sneaks(a, b *Client) bool {
	on := false
	a.State(func() {
		if en := a.Ents[b.RuntimeID]; en != nil {
			f, _ := en.Meta[protocol.EntityDataKeyFlags].(int64)
			on = f&(1<<protocol.EntityDataFlagSneaking) != 0
		}
	})
	return on
}
