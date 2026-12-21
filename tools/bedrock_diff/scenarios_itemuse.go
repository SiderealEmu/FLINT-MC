package main

import "github.com/sandertv/gophertunnel/minecraft/protocol"

// itemUse is one item used on one block: what stands there before, on each server, and what
// must have become of it.
type itemUse struct {
	name          string
	bedrock, java string
	item          string
	bedrockItem   string // when Bedrock's /give spells it differently
	face          int32
	same          bool   // the block stays as it is
	gives         string // the item the player holds afterwards ("" = do not look)
}

var itemUses = []itemUse{
	{name: "strip a log", bedrock: "oak_log", java: "oak_log", item: "iron_axe", face: 1},
	{name: "scrape copper", bedrock: "exposed_copper", java: "exposed_copper", item: "iron_axe", face: 1},
	{name: "scrape wax", bedrock: "waxed_copper", java: "waxed_copper_block", item: "iron_axe", face: 1},
	{name: "wax copper", bedrock: "copper_block", java: "copper_block", item: "honeycomb", face: 1},
	{name: "carve a pumpkin", bedrock: "pumpkin", java: "pumpkin", item: "shears", face: 2},
	{name: "make a path", bedrock: "grass_block", java: "grass_block", item: "iron_shovel", face: 1},
	{name: "fill a cauldron", bedrock: "cauldron", java: "cauldron", item: "water_bucket", face: 1, gives: "bucket"},
	{name: "bottle from a cauldron", bedrock: `cauldron ["cauldron_liquid"="water","fill_level"=6]`, java: "water_cauldron[level=3]", item: "glass_bottle", face: 1, gives: "potion"},
	{name: "bucket from a cauldron", bedrock: `cauldron ["cauldron_liquid"="water","fill_level"=6]`, java: "water_cauldron[level=3]", item: "bucket", face: 1, gives: "water_bucket"},
	{name: "lava in a cauldron", bedrock: "cauldron", java: "cauldron", item: "lava_bucket", face: 1, gives: "bucket"},
	{name: "lava from a cauldron", bedrock: `cauldron ["cauldron_liquid"="lava","fill_level"=6]`, java: "lava_cauldron", item: "bucket", face: 1, gives: "lava_bucket"},
	{name: "powder snow in a cauldron", bedrock: "cauldron", java: "cauldron", item: "powder_snow_bucket", face: 1, gives: "bucket"},
	{name: "powder snow from a cauldron", bedrock: `cauldron ["cauldron_liquid"="powder_snow","fill_level"=6]`, java: "powder_snow_cauldron[level=3]", item: "bucket", face: 1, gives: "powder_snow_bucket"},
	{name: "bottle into a cauldron", bedrock: `cauldron ["cauldron_liquid"="water","fill_level"=2]`, java: "water_cauldron[level=1]", item: "potion", face: 1, gives: "glass_bottle"},
	{name: "till dirt", bedrock: "dirt", java: "dirt", item: "iron_hoe", face: 1},
	{name: "wash a shulker box", bedrock: `cauldron ["cauldron_liquid"="water","fill_level"=6]`, java: "water_cauldron[level=3]", item: "red_shulker_box", face: 1, gives: "undyed_shulker_box"},
	{name: "bottle from water", bedrock: "water", java: "water", item: "glass_bottle", face: 1, same: true, gives: "potion"},
	{name: "water on dirt", bedrock: "dirt", java: "dirt", item: "potion", face: 1, gives: "glass_bottle"},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "itemuse", What: "axes, honeycomb, shears, bottles and buckets used on blocks and cauldrons: the block, the item, the sounds and the sparkles",
		Packets: []string{"LevelSoundEvent", "PlaySound", "LevelEvent"},
		Spot:    [2]int{1700, 300},
		Run: func(e *Env) {
			l := e.Join("UseListener")
			c := e.Join("Useful")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(l, x, z-3)
			e.Place(c, x, z)
			c.Look(0, 40)
			on := protocol.BlockPos{sx, -60, sz + 2}
			at := func() (id uint32) {
				c.State(func() { id = c.World.Block(int(on[0]), int(on[1]), int(on[2])) })
				return id
			}
			// Water has walls, so that it stays where it is.
			for _, d := range [][2]int32{{1, 0}, {-1, 0}, {0, 1}, {0, -1}} {
				e.Console("setblock %d -60 %d glass", on[0]+d[0], on[2]+d[1])
			}
			for _, u := range itemUses {
				e.Phase("set up " + u.name)
				spec, item := u.bedrock, u.item
				if u.bedrockItem != "" {
					item = u.bedrockItem
				}
				if e.Srv.Kind == "flint" {
					spec, item = u.java, u.item
				}
				e.Console("clear %s", c.Name)
				e.Console("setblock %d %d %d air", on[0], on[1], on[2])
				c.Ticks(5)
				e.Console("setblock %d %d %d %s", on[0], on[1], on[2], spec)
				if item == "potion" && e.Srv.Kind == "flint" {
					item = "potion[potion_contents=water]"
				}
				e.Console("give %s %s 1", c.Name, item)
				got := c.WaitFor(40, func() bool { return c.has("minecraft:"+u.item) >= 0 })
				slot := -1
				c.State(func() { slot = c.has("minecraft:" + u.item) })
				e.Check("the item to "+u.name+" arrives", got, "slot %d", slot)
				if !got {
					continue
				}
				c.selectSlot(slot)
				c.Ticks(8)
				before := at()
				e.Check("the block to "+u.name+" is there", before != airHash, "")
				e.Phase(u.name)
				cursor := [3]float32{0.5, 1, 0.5}
				if u.face == 2 {
					cursor = [3]float32{0.5, 0.5, 0}
				}
				c.useBlock(on, u.face, cursor)
				if !u.same {
					changed := c.WaitFor(20, func() bool { return c.World.Block(int(on[0]), int(on[1]), int(on[2])) != before })
					e.Check(u.name+" changes the block", changed, "block id %d before", before)
				}
				if u.gives != "" {
					ok := c.WaitFor(20, func() bool { return c.has("minecraft:"+u.gives) >= 0 })
					e.Check(u.name+" leaves a "+u.gives, ok, "")
				}
				c.Ticks(12)
			}
			e.Phase("sponge")
			e.Console("setblock %d %d %d water", on[0], on[1], on[2])
			c.Ticks(8)
			e.Console("setblock %d %d %d sponge", on[0], on[1]+1, on[2])
			dry := c.WaitFor(20, func() bool { return c.World.Block(int(on[0]), int(on[1]), int(on[2])) == airHash })
			e.Check("a sponge soaks up the water", dry, "")
			c.Ticks(10)
			e.Phase("clean up")
			e.Console("setblock %d %d %d air", on[0], on[1]+1, on[2])
			e.Console("kill @e[type=item]")
		},
	})
}
