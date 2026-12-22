package main

import (
	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// decorPackets are what a player is sent about things that hang and stand around.
var decorPackets = []string{"AddActor", "AddPainting", "RemoveActor", "SetActorData", "SetActorLink", "MobEquipment", "MobArmourEquipment", "LevelSoundEvent", "PlaySound", "ActorEvent", "LevelEvent", "Animate", "UpdateBlock", "BlockActorData", "AddItemActor"}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "frame", What: "an item frame hung on a wall, filled, turned, emptied and broken; a glowing one; one on the floor",
		Packets: decorPackets, Spot: [2]int{840, 480}, Run: runFrame,
	}, &Scenario{
		Name: "painting", What: "a painting hung on a wall and broken",
		Packets: decorPackets, Spot: [2]int{840, 540}, Run: runPainting,
	}, &Scenario{
		Name: "stand", What: "an armour stand placed, dressed, undressed, posed and broken",
		Mobs: []string{"armor_stand"}, Packets: decorPackets, Spot: [2]int{900, 420}, Run: runStand,
	}, &Scenario{
		Name: "lead", What: "a pig put on a lead, tied to a fence and let go",
		Mobs: []string{"pig", "leash_knot"}, Packets: decorPackets, Spot: [2]int{900, 480}, Run: runLead,
	})
}

// wall builds a wall two blocks to the south of the scenario's spot and gives a block of it
// at the height of the eyes.
func (e *Env) wall() protocol.BlockPos {
	sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
	e.Console("fill %d -60 %d %d -56 %d stone", sx-3, sz+3, sx+3, sz+3)
	return protocol.BlockPos{int32(sx), -59, int32(sz + 3)}
}

// punch hits a block once, without breaking it.
func (c *Client) punch(pos protocol.BlockPos, face int32) {
	c.QueueBlockAction(protocol.PlayerActionStartBreak, pos, face)
	c.Ticks(1)
	c.QueueBlockAction(protocol.PlayerActionAbortBreak, pos, face)
	c.Ticks(1)
}

func runFrame(e *Env) {
	c, w := e.Join("Framer"), e.Join("Visitor")
	sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Place(c, x, z)
	e.Place(w, x+2, z)
	on := e.wall()
	c.Look(0, 0)
	c.Ticks(20)
	flint := e.Srv.Kind == "flint"
	item := func(bedrock, java string) string {
		if flint {
			return java
		}
		return bedrock
	}
	at := protocol.BlockPos{on[0], on[1], on[2] - 1}
	block := func() (id uint32) {
		c.State(func() { id = c.World.Block(int(at[0]), int(at[1]), int(at[2])) })
		return
	}
	hand := func(name string) {
		e.Console("clear Framer")
		c.Ticks(3)
		e.take(c, "Framer", name)
	}
	for _, k := range []struct{ name, bedrock, java string }{{"frame", "frame", "item_frame"}, {"glow frame", "glow_frame", "glow_item_frame"}} {
		e.Phase("set up " + k.name)
		e.Console("clear Framer")
		e.Console("give Framer %s", item(k.bedrock, k.java))
		c.WaitFor(40, func() bool { return c.has("minecraft:"+k.bedrock) >= 0 })
		c.selectSlot(c.has("minecraft:" + k.bedrock))
		c.Ticks(5)
		e.Phase("place " + k.name)
		c.useBlock(on, 2, [3]float32{0.5, 0.5, 0})
		c.Ticks(15)
		e.Check("a "+k.name+" hangs", block() != airHash, "")
		e.Phase("take an item")
		hand("diamond")
		e.Phase("fill " + k.name)
		c.useBlock(at, 2, [3]float32{0.5, 0.5, 0.9})
		c.Ticks(15)
		for i := 0; i < 2; i++ {
			e.Phase("turn " + k.name)
			c.useBlock(at, 2, [3]float32{0.5, 0.5, 0.9})
			c.Ticks(15)
		}
		e.Phase("empty " + k.name)
		c.punch(at, 2)
		c.Ticks(20)
		e.Check("a punch leaves the "+k.name+" hanging", block() != airHash, "")
		e.Phase("break " + k.name)
		c.punch(at, 2)
		c.Ticks(20)
		if block() != airHash {
			c.breakBlock(at, 2, 0.25)
			c.Ticks(10)
		}
		e.Check("the "+k.name+" breaks", block() == airHash, "")
		e.Phase("clean up " + k.name)
		e.Console("kill @e[type=item]")
		c.Ticks(10)
	}
	// The wall goes away behind one, and one lies on the floor.
	e.Phase("floor")
	e.Console("give Framer %s 2", item("frame", "item_frame"))
	c.WaitFor(40, func() bool { return c.has("minecraft:frame") >= 0 })
	c.selectSlot(c.has("minecraft:frame"))
	c.Ticks(5)
	c.useBlock(protocol.BlockPos{int32(sx), -61, int32(sz + 1)}, 1, [3]float32{0.5, 1, 0.5})
	c.Ticks(15)
	e.Phase("wall")
	c.useBlock(on, 2, [3]float32{0.5, 0.5, 0})
	c.Ticks(15)
	e.Console("setblock %d %d %d air", on[0], on[1], on[2])
	c.Ticks(120)
	e.Check("a frame falls with its wall", block() == airHash, "")
	e.Console("kill @e[type=item]")
}

func runPainting(e *Env) {
	c, w := e.Join("Painter"), e.Join("Critic")
	sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Place(c, x, z)
	e.Place(w, x+2, z)
	on := e.wall()
	// One block of wall, so that only the smallest pictures fit.
	e.Console("fill %d -60 %d %d -56 %d air", sx-3, sz+3, sx+3, sz+3)
	e.Console("setblock %d %d %d stone", on[0], on[1], on[2])
	c.Look(0, 0)
	c.Ticks(20)
	e.take(c, "Painter", "painting")
	e.Phase("place")
	mark := c.seq()
	c.useBlock(on, 2, [3]float32{0.5, 0.5, 0})
	c.Ticks(20)
	var id uint64
	for _, r := range c.Records() {
		if p, ok := r.Pk.(*packet.AddPainting); ok && r.Seq >= mark {
			id = p.EntityRuntimeID
			e.Measure("across the wall", float64(p.Position[0])-x, 0.01)
			e.Measure("height", float64(p.Position[1]), 0.01)
			e.Measure("off the wall", float64(p.Position[2])-z, 0.01)
			e.Measure("direction", float64(p.Direction), 0)
		}
	}
	e.Check("a painting hangs", id != 0, "%v", id != 0)
	if id == 0 {
		return
	}
	c.selectSlot(8)
	e.Phase("break")
	c.Attack(id)
	c.Ticks(20)
	e.Console("kill @e[type=item]")
}

// useAt taps an entity at a height above its feet.
func (c *Client) useAt(target uint64, height float32) {
	var tx protocol.UseItemOnEntityTransactionData
	c.State(func() {
		var at mgl32.Vec3
		if en := c.Ents[target]; en != nil {
			at = en.Pos
		}
		at[1] += height
		tx = protocol.UseItemOnEntityTransactionData{
			TargetEntityRuntimeID: target, ActionType: protocol.UseItemOnEntityActionInteract,
			HotBarSlot: int32(c.HeldSlot), HeldItem: c.held(),
			Position:        mgl32.Vec3{float32(c.Pos[0]), float32(c.Pos[1] + eyeHeight), float32(c.Pos[2])},
			ClickedPosition: at,
		}
	})
	c.Send(&packet.InventoryTransaction{TransactionData: &tx})
}

func runStand(e *Env) {
	c, w := e.Join("Tailor"), e.Join("Client")
	sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Place(c, x, z)
	e.Place(w, x+3, z)
	c.Look(0, 40)
	c.Ticks(20)
	e.take(c, "Tailor", "armor_stand")
	e.Phase("place")
	c.useBlock(protocol.BlockPos{int32(sx), -61, int32(sz + 2)}, 1, [3]float32{0.5, 1, 0.5})
	stand := e.entity(c, "armor_stand")
	c.Ticks(20)
	for _, k := range []struct {
		item string
		at   float32
	}{{"iron_helmet", 1.8}, {"iron_chestplate", 1.2}, {"iron_leggings", 0.6}, {"iron_boots", 0.2}, {"stick", 1}} {
		e.Phase("take " + k.item)
		e.Console("clear Tailor")
		c.Ticks(3)
		e.take(c, "Tailor", k.item)
		c.Ticks(5)
		if k.item == "stick" {
			e.Phase("stick")
		} else {
			e.Phase("give it " + k.item)
		}
		c.useAt(stand, k.at)
		c.Ticks(15)
		e.Check("the stand took the "+k.item, c.has("minecraft:"+k.item) < 0, "")
	}
	e.Phase("undress")
	c.selectSlot(8)
	c.Ticks(3)
	c.useAt(stand, 1.8)
	c.Ticks(15)
	e.Check("the helmet comes off", c.has("minecraft:iron_helmet") >= 0, "")
	e.Phase("pose")
	c.selectSlot(8)
	c.Hold(Controls{Sneak: true})
	c.Ticks(5)
	c.useAt(stand, 1)
	c.Ticks(10)
	c.Hold(Controls{})
	c.Ticks(10)
	e.Phase("hit")
	mark := c.seq()
	c.Attack(stand)
	c.Ticks(20)
	e.shaking(c, "stand", mark, stand)
	e.Phase("break")
	for i := 0; i < 2; i++ {
		c.Attack(stand)
		c.Ticks(3)
	}
	c.Ticks(20)
	gone := false
	c.State(func() { gone = c.Ents[stand] == nil })
	e.Check("two quick hits break the stand", gone, "gone %v", gone)
	// Another one, turned by command and dropped from eight blocks up.
	e.Phase("summon")
	e.Console("setblock %d -53 %d stone", sx, sz+2)
	e.Console("summon armor_stand %.1f -52 %.1f", x, z+2)
	second := e.entity(c, "armor_stand", stand)
	c.Ticks(20)
	e.Phase("turn")
	e.Console("tp @e[type=armor_stand] %.1f -52 %.1f 90 0", x, z+2)
	c.Ticks(20)
	e.Phase("fall")
	e.Console("setblock %d -53 %d air", sx, sz+2)
	c.Ticks(40)
	e.Measure("where it lands", float64(c.where(second)[1]), 0.02)
	e.Console("kill @e[type=armor_stand]")
	c.Ticks(20)
	e.Console("kill @e[type=item]")
}

func runLead(e *Env) {
	c, w := e.Join("Leader"), e.Join("Bystander")
	sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Place(c, x, z)
	e.Place(w, x+4, z)
	c.Look(0, 40)
	fence := protocol.BlockPos{int32(sx - 2), -60, int32(sz + 1)}
	e.Console("setblock %d %d %d oak_fence", fence[0], fence[1], fence[2])
	c.Ticks(20)
	e.take(c, "Leader", "lead")
	if e.Srv.Kind == "flint" {
		e.Console("summon pig %.1f -60 %.1f {NoAI:1b}", x, z+2)
	} else {
		e.Console("summon pig %.1f -60 %.1f", x, z+2)
	}
	pig := e.entity(c, "pig")
	c.Ticks(20)
	e.Phase("tie")
	c.useOn(pig)
	c.Ticks(15)
	e.Check("the pig is on the lead", c.metaFlag(pig, protocol.EntityDataFlagLeashed), "")
	e.Phase("knot")
	c.useBlock(fence, 1, [3]float32{0.5, 0.5, 0.5})
	knot := e.entity(c, "leash_knot")
	c.Ticks(15)
	at := c.where(knot)
	e.Measure("knot x", float64(at[0])-x, 0.01)
	e.Measure("knot y", float64(at[1]), 0.01)
	e.Measure("knot z", float64(at[2])-z, 0.01)
	// The button a touch screen shows for it.
	c.selectSlot(8)
	c.Send(&packet.Interact{ActionType: packet.InteractActionMouseOverEntity, TargetEntityRuntimeID: knot, Position: protocol.Option(at)})
	var text any
	c.WaitFor(20, func() bool {
		text = c.Meta[protocol.EntityDataKeyInteractText]
		return text == "action.interact.retrieve"
	})
	e.Check("the button for the knot", text == "action.interact.retrieve", "%v", text)
	c.Send(&packet.Interact{ActionType: packet.InteractActionMouseOverEntity, TargetEntityRuntimeID: 0})
	c.Ticks(5)
	e.Phase("untie")
	c.useOn(knot)
	c.Ticks(20)
	e.Phase("off")
	c.useOn(pig)
	c.Ticks(20)
	e.Phase("break the knot")
	e.take(c, "Leader", "lead")
	c.useOn(pig)
	c.Ticks(10)
	c.useBlock(fence, 1, [3]float32{0.5, 0.5, 0.5})
	c.Ticks(10)
	e.Console("setblock %d %d %d air", fence[0], fence[1], fence[2])
	c.Ticks(120)
	e.Phase("kill")
	e.Console("kill @e[type=pig]")
	e.Console("kill @e[type=item]")
}
