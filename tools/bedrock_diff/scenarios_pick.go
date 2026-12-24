package main

import (
	"fmt"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Picking the block or the mob a player looks at (the middle mouse button): where the item
// goes and what it carries.

type pickCase struct {
	what     string
	survival bool
	// Items in the inventory before: "slot.hotbar 5 stone".
	items []string
	hold  int
	// What stands there: a block ("chest" with an item put in when nbt is set) or a mob.
	block, mob string
	nbt        bool
	// The block's name on Flint if it is another.
	java string
}

var pickCases = []pickCase{
	{what: "nothing in the inventory", block: "stone"},
	{what: "nothing in the inventory, slot 3 held", block: "stone", hold: 3},
	{what: "the hand is full", block: "stone", items: []string{"slot.hotbar 0 dirt"}},
	{what: "the hand and the slot after it are full", block: "stone", hold: 4, items: []string{"slot.hotbar 4 dirt", "slot.hotbar 5 glass"}},
	{what: "in another hotbar slot", block: "stone", items: []string{"slot.hotbar 0 dirt", "slot.hotbar 5 stone"}},
	{what: "in the bag, the hand is empty", block: "stone", items: []string{"slot.inventory 11 stone 5"}},
	{what: "in the bag, the hand is full", block: "stone", items: []string{"slot.hotbar 0 dirt", "slot.inventory 11 stone 5"}},
	{what: "a full hotbar", block: "stone", hold: 2, items: fullBar()},
	{what: "a full hotbar and it is in the bag", block: "stone", hold: 2, items: append(fullBar(), "slot.inventory 11 stone 5")},
	{what: "survival without one", survival: true, block: "stone"},
	{what: "survival, in the bag", survival: true, block: "stone", items: []string{"slot.hotbar 0 dirt", "slot.inventory 11 stone 5"}},
	{what: "survival, in the hotbar", survival: true, block: "stone", items: []string{"slot.hotbar 6 stone 5"}},
	{what: "a chest", block: "chest"},
	{what: "a chest with its data", block: "chest", nbt: true},
	{what: "wheat", block: "wheat"},
	{what: "a tripwire", block: "trip_wire"},
	{what: "redstone dust", block: "redstone_wire"},
	{what: "water", block: "water"},
	{what: "a candle cake", block: "candle_cake"},
	{what: "a kelp stem", block: "kelp"},
	{what: "a melon stem", block: "melon_stem"},
	{what: "a flower pot", block: "flower_pot"},
	{what: "fire", block: "soul_fire"},
	{what: "a cow", mob: "cow"},
	{what: "a cow, the hand is full", mob: "cow", items: []string{"slot.hotbar 0 dirt"}},
	{what: "a cow in survival", mob: "cow", survival: true},
	{what: "a cow in survival with its egg in the bag", mob: "cow", survival: true, items: []string{"slot.inventory 11 cow_spawn_egg"}},
	{what: "a minecart", mob: "minecart"},
	{what: "a chest minecart", mob: "chest_minecart"},
	{what: "an armor stand", mob: "armor_stand"},
	{what: "an end crystal", mob: "ender_crystal"},
	{what: "a boat", mob: "boat"},
	{what: "a cauldron of water", block: `cauldron ["cauldron_liquid"="water","fill_level"=6]`, java: "water_cauldron[level=3]"},
	{what: "a cauldron of lava", block: `cauldron ["cauldron_liquid"="lava","fill_level"=6]`, java: "lava_cauldron"},
	{what: "a head", block: "dragon_head"},
	{what: "a bed", block: `bed ["head_piece_bit"=true]`, java: "red_bed[part=head]"},
	{what: "the head of a piston", block: "piston_arm_collision", java: "piston_head"},
	{what: "the head of a sticky piston", block: "sticky_piston_arm_collision", java: "piston_head[type=sticky]"},
}

func fullBar() (l []string) {
	for i := 0; i < 9; i++ {
		l = append(l, fmt.Sprintf("slot.hotbar %d dirt %d", i, i+1))
	}
	return
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "pick", What: "picking the block or the mob a player looks at",
		Mobs: []string{"cow", "minecart", "chest_minecart", "armor_stand", "ender_crystal", "boat"},
		Spot: [2]int{2400, 300}, Measure: true,
		Run: func(e *Env) {
			c := e.Join("Picker")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Place(c, float64(x)+0.5, float64(z)+0.5)
			c.Ticks(20)
			flint := e.Srv.Kind == "flint"
			for i, tc := range pickCases {
				e.Phase(fmt.Sprintf("p%d", i))
				e.Console("clear Picker")
				if tc.survival {
					e.Console("gamemode survival Picker")
				} else {
					e.Console("gamemode creative Picker")
				}
				for _, it := range tc.items {
					if flint {
						f := strings.SplitN(it, " ", 3)
						e.Console("item replace entity Picker %s.%s with %s", strings.Replace(f[0], "slot.", "", 1), f[1], f[2])
					} else {
						e.Console("replaceitem entity Picker %s", it)
					}
				}
				at := protocol.BlockPos{int32(x), -60, int32(z + 2)}
				e.Console("setblock %d %d %d air", at[0], at[1], at[2])
				var unique int64
				if tc.mob != "" {
					name := tc.mob
					if flint && name == "ender_crystal" {
						name = "end_crystal"
					} else if flint && name == "boat" {
						name = "oak_boat"
					}
					mark := c.seq()
					e.Console("summon %s %d -60 %d", name, x+2, z)
					c.WaitFor(40, func() bool {
						for _, r := range c.recs[mark:] {
							if pk, ok := r.Pk.(*packet.AddActor); ok && r.FromServer {
								unique = pk.EntityUniqueID
							}
						}
						return unique != 0
					})
				} else {
					name := tc.block
					if flint && tc.java != "" {
						name = tc.java
					}
					e.Console("setblock %d %d %d %s", at[0], at[1], at[2], name)
					if tc.block == "chest" {
						if flint {
							e.Console("item replace block %d %d %d container.3 with diamond 2", at[0], at[1], at[2])
						} else {
							e.Console("replaceitem block %d %d %d slot.container 3 diamond 2", at[0], at[1], at[2])
						}
					}
				}
				c.Ticks(6)
				c.selectSlot(tc.hold)
				c.Ticks(4)
				mark := c.seq()
				if tc.mob != "" {
					c.Send(&packet.ActorPickRequest{EntityUniqueID: unique, HotBarSlot: byte(tc.hold), WithData: tc.nbt})
				} else {
					c.Send(&packet.BlockPickRequest{Position: at, AddBlockNBT: tc.nbt, HotBarSlot: byte(tc.hold)})
				}
				c.Ticks(10)
				var got []string
				c.State(func() {
					item := func(it protocol.ItemInstance) string {
						if it.Stack.NetworkID == 0 || it.Stack.Count == 0 {
							return "empty"
						}
						s := fmt.Sprintf("%s x%d", strings.TrimPrefix(c.itemName(it.Stack.NetworkID), "minecraft:"), it.Stack.Count)
						if len(it.Stack.NBTData) > 0 {
							s += fmt.Sprintf(" %v", it.Stack.NBTData)
						}
						return s
					}
					for _, r := range c.recs[mark:] {
						if !r.FromServer {
							continue
						}
						switch pk := r.Pk.(type) {
						case *packet.InventorySlot:
							got = append(got, fmt.Sprintf("slot %d/%d = %s", pk.WindowID, pk.Slot, item(pk.NewItem)))
						case *packet.PlayerHotBar:
							got = append(got, fmt.Sprintf("hotbar %d %d %v", pk.SelectedHotBarSlot, pk.WindowID, pk.SelectHotBarSlot))
						case *packet.InventoryContent:
							if pk.WindowID == 0 {
								got = append(got, "all of the inventory")
							}
						case *packet.MobEquipment:
							got = append(got, fmt.Sprintf("holds %d = %s", pk.HotBarSlot, item(pk.NewItem)))
						}
					}
					var inv []string
					for i, it := range c.Inventory[protocol.WindowIDInventory] {
						if it.Stack.NetworkID != 0 && it.Stack.Count > 0 {
							inv = append(inv, fmt.Sprintf("%d:%s", i, item(it)))
						}
					}
					got = append(got, "has "+strings.Join(inv, ", "))
				})
				e.Check(tc.what, true, "%s", strings.Join(got, "; "))
				if tc.mob != "" {
					if flint {
						e.Console("kill @e[type=!player]")
					} else {
						e.Console("event entity @e[type=%s] minecraft:despawn", tc.mob)
						e.Console("kill @e[type=!player]")
					}
					c.Ticks(5)
				}
			}
		},
	})
}
