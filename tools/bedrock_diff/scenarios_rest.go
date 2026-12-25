package main

import (
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Items that rest after use, and a shield an axe has struck: what the owner's game is told, so
// that it greys them.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "rest", What: "a sword and an axe on a raised shield, a pearl, a wind charge, a horn: how long they rest",
		Packets: []string{"ClientStartItemCooldown"},
		Spot:    [2]int{2360, 300},
		Run: func(e *Env) {
			a := e.Join("Striker")
			v := e.Join("Target")
			e.Cmd("gamerule pvp true")
			e.Cmd("gamerule naturalregeneration false")
			e.Cmd("gamerule natural_health_regeneration false")
			d := &duel{e: e, a: a, v: v, x: float64(e.Scn.Spot[0]) + 0.5, z: float64(e.Scn.Spot[1]) + 0.5}
			d.reset(2)
			a.Ticks(70) // join protection
			a.State(func() {
				for id, en := range a.Ents {
					if en.Type == "minecraft:player" {
						d.vid = id
					}
				}
			})
			// (Of the last one of a stack Mojang's server doesn't say that it rests.)
			hold := func(c *Client, item string, count int) {
				e.Cmd("clear %s", c.Name)
				c.Ticks(4)
				e.Cmd("give %s %s %d", c.Name, item, count)
				c.WaitFor(40, func() bool { return c.has("minecraft:"+item) >= 0 })
				slot := 0
				c.State(func() { slot = max(c.has("minecraft:"+item), 0) })
				c.selectSlot(slot)
				c.Ticks(4)
			}
			hold(v, "shield", 1)
			for _, weapon := range []string{"iron_sword", "iron_axe"} {
				d.arm(weapon)
				d.reset(2)
				v.Hold(Controls{Sneak: true})
				v.Ticks(15)
				e.Phase(map[string]string{"iron_sword": "a sword", "iron_axe": "an axe"}[weapon] + " on the shield")
				h := d.hit(12)
				d.note("the blow", "%v", h)
				v.Hold(Controls{})
				v.Ticks(20)
			}
			for _, item := range []string{"ender_pearl", "wind_charge", "goat_horn"} {
				count := 4
				if item == "goat_horn" {
					count = 1
				}
				e.Phase("set up " + item)
				d.reset(6)
				hold(v, item, count)
				v.Look(0, -60)
				v.Ticks(12)
				e.Phase(item)
				v.useHeld(false)
				v.Ticks(15) // (a horn blown for 20 ticks is told a second time)
			}
		},
	})
}

// A shield goes down for a moment when its holder, who sneaks on, does something with a hand.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "lowered", What: "a player behind a raised shield hits, swings, clicks blocks and animals, and is struck three ticks later",
		Measure: true,
		Spot:    [2]int{2400, 300},
		Run: func(e *Env) {
			a := e.Join("Striker")
			v := e.Join("Target")
			e.Cmd("gamerule pvp true")
			e.Cmd("gamerule naturalregeneration false")
			e.Cmd("gamerule natural_health_regeneration false")
			d := &duel{e: e, a: a, v: v, x: float64(e.Scn.Spot[0]) + 0.5, z: float64(e.Scn.Spot[1]) + 0.5}
			d.reset(2)
			a.Ticks(70) // join protection
			other := func(c *Client) (id uint64) {
				c.State(func() {
					for i, en := range c.Ents {
						if en.Type == "minecraft:player" {
							id = i
						}
					}
				})
				return id
			}
			d.vid = other(a)
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			e.Console("setblock %d -60 %d chest", sx+1, sz+3)
			e.Console("setblock %d -60 %d stone", sx-1, sz+3)
			e.Console("setblock %d -60 %d lever", sx, sz+4)
			e.Cmd("clear Target")
			v.Ticks(4)
			e.Cmd("give Target shield 1")
			v.WaitFor(40, func() bool { return v.has("minecraft:shield") >= 0 })
			slot := 0
			v.State(func() { slot = max(v.has("minecraft:shield"), 0) })
			v.selectSlot(slot)
			d.arm("iron_sword")
			click := func(x, z int32) func() {
				return func() { v.useBlock(protocol.BlockPos{x, -60, z}, 1, [3]float32{0.5, 0.5, 0.5}) }
			}
			swing := func() {
				v.Send(&packet.Animate{ActionType: packet.AnimateActionSwingArm, EntityRuntimeID: v.RuntimeID})
			}
			for _, deed := range []struct {
				name string
				do   func()
				wait int
			}{
				{"nothing", func() {}, 3},
				{"a hit", func() { v.Attack(other(v)) }, 3},
				{"a hit 9 ticks ago", func() { v.Attack(other(v)) }, 9},
				{"a hit 11 ticks ago", func() { v.Attack(other(v)) }, 11},
				{"a hit 13 ticks ago", func() { v.Attack(other(v)) }, 13},
				{"a hit 16 ticks ago", func() { v.Attack(other(v)) }, 16},
				{"a swing", swing, 3},
				{"a click on a chest", click(sx+1, sz+3), 3},
				{"a click on stone", click(sx-1, sz+3), 3},
				{"a click on a lever", click(sx, sz+4), 3},
				{"a click in the air", func() { v.useHeld(false) }, 3},
				{"a click on the striker", func() { v.useOn(other(v)) }, 3},
				{"a click while standing", nil, 8},
				{"sneaking for 3 ticks", nil, 3},
				{"sneaking for 5 ticks", nil, 5},
				{"sneaking for 7 ticks", nil, 7},
			} {
				d.reset(2)
				if deed.do != nil {
					v.Hold(Controls{Sneak: true})
					v.Ticks(15)
				}
				e.Phase(deed.name)
				if deed.do != nil {
					deed.do()
				} else if deed.name == "a click while standing" {
					v.useHeld(false)
				} else {
					v.Hold(Controls{Sneak: true})
				}
				v.Ticks(deed.wait)
				h := d.hit(12)
				d.note("the blow after "+deed.name, "%v", h)
				v.Hold(Controls{})
				v.Ticks(12)
			}
		},
	})
}

// A shield in the other hand of a sneaking player who eats, draws a bow or throws something.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "othershield", What: "a player with a shield in the other hand eats, draws a bow, throws, lets go, and is struck a little later",
		Measure: true,
		Spot:    [2]int{2440, 300},
		Run: func(e *Env) {
			a := e.Join("Striker")
			v := e.Join("Target")
			e.Cmd("gamerule pvp true")
			e.Cmd("gamerule naturalregeneration false")
			e.Cmd("gamerule natural_health_regeneration false")
			d := &duel{e: e, a: a, v: v, x: float64(e.Scn.Spot[0]) + 0.5, z: float64(e.Scn.Spot[1]) + 0.5}
			d.reset(2)
			a.Ticks(70) // join protection
			other := func(c *Client) (id uint64) {
				c.State(func() {
					for i, en := range c.Ents {
						if en.Type == "minecraft:player" {
							id = i
						}
					}
				})
				return id
			}
			d.vid = other(a)
			put := func(item string, count int) {
				e.Cmd("clear Target")
				v.Ticks(4)
				if e.Srv.Kind == "flint" {
					e.Console("item replace entity Target weapon.offhand with shield")
				} else {
					e.Console("replaceitem entity Target slot.weapon.offhand 0 shield")
				}
				if item != "bow" {
					e.Cmd("give Target %s %d", item, count)
				} else {
					e.Cmd("give Target bow 1")
					e.Cmd("give Target arrow 8")
				}
				v.WaitFor(40, func() bool { return v.has("minecraft:"+item) >= 0 })
				slot := 0
				v.State(func() { slot = max(v.has("minecraft:"+item), 0) })
				v.selectSlot(slot)
				v.Ticks(4)
			}
			d.arm("iron_sword")
			for _, deed := range []struct {
				name, item string
				holds      int // ticks it is held in use
				wait       int // ticks from its end to the blow (0: struck while it lasts)
			}{
				{"holding a bow", "bow", 0, 3},
				{"drawing a bow for 3 ticks", "bow", 3, 0},
				{"drawing a bow for 12 ticks", "bow", 12, 0},
				{"a shot 3 ticks ago", "bow", 12, 3},
				{"a shot 8 ticks ago", "bow", 12, 8},
				{"a shot 13 ticks ago", "bow", 12, 13},
				{"eating for 3 ticks", "golden_apple", 3, 0},
				{"eating for 12 ticks", "golden_apple", 12, 0},
				{"a bite given up 3 ticks ago", "golden_apple", 12, 3},
				{"a bite given up 8 ticks ago", "golden_apple", 12, 8},
				{"a snowball 3 ticks ago", "snowball", -1, 3},
				{"a snowball 8 ticks ago", "snowball", -1, 8},
			} {
				put(deed.item, 4)
				d.reset(2)
				v.Look(180, -60) // (over the striker's head)
				v.Hold(Controls{Sneak: true})
				v.Ticks(15)
				e.Phase(deed.name)
				if deed.holds != 0 {
					v.useHeld(deed.holds > 0)
					v.Ticks(max(deed.holds, 0))
				}
				if deed.holds > 0 && deed.wait > 0 {
					v.letGo()
				}
				v.Ticks(deed.wait)
				h := d.hit(12)
				d.note("the blow after "+deed.name, "%v", h)
				if deed.holds > 0 && deed.wait == 0 {
					v.letGo()
				}
				v.Hold(Controls{})
				v.Ticks(8)
			}
		},
	})
}
