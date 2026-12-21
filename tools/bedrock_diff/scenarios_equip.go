package main

import "github.com/sandertv/gophertunnel/minecraft/protocol"

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "equip", What: "putting armour on by using it from the hand: what ends up where, what both players hear",
		Packets: []string{"LevelSoundEvent", "PlaySound", "LevelEvent"},
		Spot:    [2]int{1800, 300},
		Run: func(e *Env) {
			l := e.Join("EquipListener")
			c := e.Join("Equipper")
			x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(l, x, z-3)
			e.Place(c, x, z)
			c.Look(0, 0)
			worn := func(slot int) (name string) {
				c.State(func() {
					if inv := c.Inventory[protocol.WindowIDArmour]; slot < len(inv) && inv[slot].Stack.Count > 0 {
						name = c.itemName(inv[slot].Stack.NetworkID)
					}
				})
				return name
			}
			for _, u := range []struct {
				item string
				slot int
				back string // what the hand holds afterwards
			}{
				{"leather_helmet", 0, ""},
				{"iron_helmet", 0, "leather_helmet"},
				{"golden_chestplate", 1, ""},
				{"elytra", 1, "golden_chestplate"},
				{"diamond_leggings", 2, ""},
				{"netherite_boots", 3, ""},
				{"chainmail_boots", 3, "netherite_boots"},
				{"copper_boots", 3, "chainmail_boots"},
				{"turtle_helmet", 0, "iron_helmet"},
			} {
				e.Phase("set up " + u.item)
				e.Console("clear %s", c.Name)
				c.Ticks(4)
				if u.back != "" {
					// `clear` takes worn armour too: put the piece to swap with back on.
					e.Console("give %s %s 1", c.Name, u.back)
					c.WaitFor(40, func() bool { return c.has("minecraft:"+u.back) >= 0 })
					c.selectSlot(0)
					c.Ticks(4)
					c.useHeld(false)
					c.Ticks(10)
				}
				e.Console("give %s %s 1", c.Name, u.item)
				got := c.WaitFor(40, func() bool { return c.has("minecraft:"+u.item) >= 0 })
				e.Check(u.item+" arrives", got, "")
				if !got {
					continue
				}
				slot := 0
				c.State(func() { slot = c.has("minecraft:" + u.item) })
				c.selectSlot(slot)
				c.Ticks(8)
				e.Phase("wear " + u.item)
				c.useHeld(false)
				c.Ticks(16)
				e.Check(u.item+" is worn", worn(u.slot) == "minecraft:"+u.item, "wearing %q", worn(u.slot))
				if u.back != "" {
					c.State(func() { slot = c.has("minecraft:" + u.back) })
					e.Check(u.back+" comes back to the hand", slot >= 0, "slot %d", slot)
				}
			}
			e.Phase("clean up")
			e.Console("clear %s", c.Name)
		},
	})
}
