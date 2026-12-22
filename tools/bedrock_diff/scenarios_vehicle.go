package main

import (
	"math"
	"os"
	"strings"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// vehiclePackets are what a player is sent about a vehicle and its riders. Where it moves is
// measured instead: the two servers send their steps differently.
var vehiclePackets = []string{"AddActor", "RemoveActor", "SetActorData", "SetActorLink", "LevelSoundEvent", "ActorEvent", "LevelEvent", "ContainerOpen", "ContainerClose", "Animate"}

// entity waits for an entity of a type to be shown and gives its runtime id. Entities in
// `not` are passed over.
func (e *Env) entity(c *Client, kind string, not ...uint64) (id uint64) {
	ok := c.WaitFor(40, func() bool {
	next:
		for i, en := range c.Ents {
			if strings.TrimPrefix(en.Type, "minecraft:") != kind {
				continue
			}
			for _, n := range not {
				if n == i {
					continue next
				}
			}
			id = i
			return true
		}
		return false
	})
	if !ok {
		e.Fail("no %s was shown", kind)
	}
	return
}

// where is an entity's position as this client was last told.
func (c *Client) where(id uint64) (p mgl32.Vec3) {
	c.State(func() {
		if en := c.Ents[id]; en != nil {
			p = en.Pos
		}
	})
	return
}

// meta reads one value of an entity's data (of the player's own with its own id).
func (c *Client) meta(id uint64, key uint32) (v any) {
	c.State(func() {
		if id == c.RuntimeID {
			v = c.Meta[key]
		} else if en := c.Ents[id]; en != nil {
			v = en.Meta[key]
		}
	})
	return
}

// values are the values of one key in the entity data this client was sent for an entity since
// a mark, in order.
func (c *Client) values(mark int, id uint64, key uint32) (vs []float64) {
	for _, r := range c.Records()[mark:] {
		pk, ok := r.Pk.(*packet.SetActorData)
		if !ok || !r.FromServer || pk.EntityRuntimeID != id {
			continue
		}
		switch v := pk.EntityMetadata[key].(type) {
		case int32:
			vs = append(vs, float64(v))
		case float32:
			vs = append(vs, float64(v))
		}
	}
	return
}

// shaking measures how something that was hit shakes: from which value down to which, and
// that it leans to the other side than before.
func (e *Env) shaking(c *Client, what string, mark int, id uint64) {
	hurt := c.values(mark, id, protocol.EntityDataKeyHurt)
	if len(hurt) == 0 {
		e.Check("a hit shakes the "+what, false, "no Hurt values")
		return
	}
	e.Measure("the shaking of the "+what+" starts at", hurt[0], 0)
	e.Measure("the shaking of the "+what+" ends at", hurt[len(hurt)-1], 0)
	e.Measure("steps in the shaking of the "+what, float64(len(hurt)), 1)
	lean := c.values(mark, id, protocol.EntityDataKeyHurtDirection)
	e.Check("the "+what+" leans the other way", len(lean) == 1 && lean[0] == -1, "%v", lean)
}

// leave presses the button that gets off a vehicle.
func (c *Client) leave(vehicle uint64) {
	c.Send(&packet.Interact{ActionType: packet.InteractActionLeaveVehicle, TargetEntityRuntimeID: vehicle})
}

func flat(a, b mgl32.Vec3) float64 {
	return math.Hypot(float64(b[0]-a[0]), float64(b[2]-a[2]))
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "boat", What: "a boat placed on water, two players in it, rowing and turning, getting off, breaking it",
		Mobs:    []string{"boat"},
		Packets: vehiclePackets,
		Spot:    [2]int{720, 420},
		Run:     runBoat,
	})
}

func runBoat(e *Env) {
	c, w := e.Join("Rower"), e.Join("Mate")
	sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Place(c, x, z)
	e.Place(w, x+1, z)
	// A pool to the south, one block deep.
	e.Console("fill %d -61 %d %d -61 %d water", sx-6, sz+1, sx+6, sz+30)
	c.Ticks(20)
	e.take(c, "Rower", "oak_boat")

	e.Phase("place")
	c.Look(0, 40)
	c.Ticks(3)
	c.useBlock(protocol.BlockPos{int32(sx), -61, int32(sz + 2)}, 1, [3]float32{0.5, 0.9, 0.5})
	boat := e.entity(c, "boat")
	e.entity(w, "boat")
	c.Ticks(20)
	// It bobs up and down.
	e.Measure("height of a boat on water", float64(c.where(boat)[1]), 0.05)

	e.Phase("board")
	c.selectSlot(8)
	c.useOn(boat)
	c.Ticks(15)
	e.Check("a tap on the boat sits the player in it", c.Riding == boat, "riding %v", c.Riding != 0)

	e.Phase("mate")
	w.useOn(boat)
	w.Ticks(25)
	e.Check("a second player gets in", w.Riding == boat, "riding %v", w.Riding != 0)

	e.Phase("mateoff")
	w.leave(boat)
	w.Ticks(15)
	e.Check("the second player gets out", w.Riding == 0, "riding %v", w.Riding != 0)

	e.Phase("row")
	a, rowed := c.where(boat), c.seq()
	c.Hold(Controls{Forward: 1})
	c.Ticks(40)
	b := c.where(boat)
	c.Hold(Controls{})
	e.Measure("blocks rowed in 40 ticks", flat(a, b), 0.4)
	for side, key := range map[string]uint32{"left": protocol.EntityDataKeyRowTimeLeft, "right": protocol.EntityDataKeyRowTimeRight} {
		if times := c.values(rowed, boat, key); len(times) > 1 {
			e.Measure("steps of the "+side+" paddle in 40 ticks", float64(len(times)), 5)
			e.Measure("one step of the "+side+" paddle", times[len(times)-1]-times[len(times)-2], 0.002)
		} else {
			e.Check("the "+side+" paddle moves", false, "%v", times)
		}
	}
	c.Ticks(40)
	e.Measure("blocks it glides on", flat(b, c.where(boat)), 0.4)

	e.Phase("turn")
	c.Hold(Controls{Strafe: 1})
	c.Ticks(10)
	c.Hold(Controls{})
	c.Ticks(20)

	e.Phase("off")
	c.leave(boat)
	c.Ticks(15)
	e.Check("the leave button gets out", c.Riding == 0, "riding %v", c.Riding != 0)
	pos, at := c.pos(), c.where(boat)
	e.Measure("how far from the boat the player stands", math.Hypot(pos[0]-float64(at[0]), pos[2]-float64(at[2])), 0.3)
	e.Measure("how high the player stands", pos[1], 0.1)

	e.Place(w, x+8, z)
	// Hits in survival: four of a bare hand do not break it, a fifth does.
	e.Phase("hit")
	e.Console("gamemode survival Rower")
	e.Console("tp Rower %.2f -60 %.2f", at[0]+1.5, at[2])
	c.Ticks(20)
	mark := c.seq()
	c.Attack(boat)
	c.Ticks(20)
	e.shaking(c, "boat", mark, boat)
	e.Phase("break")
	hits := 0
	for ; hits < 12; hits++ {
		c.Attack(boat)
		c.Ticks(6)
		gone := false
		c.State(func() { gone = c.Ents[boat] == nil })
		if gone {
			break
		}
	}
	e.Measure("quick hits to break it", float64(hits+1), 0)
	c.Ticks(30)
	e.Console("gamemode creative Rower")
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "chestboat", What: "a chest boat and a raft: getting in, the chest from beside and from the seat, breaking a boat with things in it",
		Mobs:    []string{"boat", "chest_boat"},
		Packets: vehiclePackets,
		Spot:    [2]int{720, 480},
		Run:     runChestBoat,
	}, &Scenario{
		Name: "minecart", What: "a minecart placed on rails, ridden, pushed and broken; the other minecarts",
		Mobs:    []string{"minecart", "chest_minecart", "hopper_minecart", "tnt_minecart"},
		Packets: vehiclePackets,
		Spot:    [2]int{780, 420},
		Run:     runMinecart,
	}, &Scenario{
		Name: "riders", What: "mobs put in boats and minecarts, and a minecart on a slope",
		Mobs: []string{"boat", "minecart", "pig", "zombie", "skeleton", "chicken"},
		// The seats are measured; how mobs look otherwise is for the mobs script.
		Packets: []string{"SetActorLink"},
		Spot:    [2]int{840, 420},
		Run:     runRiders,
	})
}

// The mobs the riders scenario seats (the environment variable RIDERS names others).
var riderMobs = []string{"pig", "zombie", "skeleton", "chicken"}

// runRiders seats one mob after another by command and looks at where each sits.
func runRiders(e *Env) {
	c := e.Join("Onlooker")
	sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Place(c, x, z)
	e.Console("fill %d -60 %d %d -58 %d glass", sx-5, sz+3, sx+5, sz+9)
	e.Console("fill %d -60 %d %d -58 %d air", sx-4, sz+4, sx+4, sz+8)
	c.Ticks(20)
	flint := e.Srv.Kind == "flint"
	for _, v := range []string{"boat", "minecart"} {
		java := v
		if v == "boat" {
			java = "oak_boat"
		}
		mobs := riderMobs
		if l := os.Getenv("RIDERS"); l != "" {
			mobs = strings.Split(l, ",")
		}
		for _, m := range mobs {
			e.Phase(v + " " + m)
			jm := strings.TrimSuffix(m, "_v2")
			if flint {
				e.Console("summon %s %.1f -60 %.1f {NoAI:1b}", java, x, z+5.5)
				e.Console("summon %s %.1f -60 %.1f {NoAI:1b,Age:0,IsBaby:0b}", jm, x+2, z+5.5)
			} else {
				e.Console("summon %s %.1f -60 %.1f", v, x, z+5.5)
				grown := ""
				if m == "zombie" {
					grown = " 0 0 minecraft:as_adult" // now and then it is a baby, which sits higher
				}
				e.Console("summon %s %.1f -60 %.1f%s", jm, x+2, z+5.5, grown)
			}
			ride := e.entity(c, v)
			mob := e.entity(c, m)
			c.Ticks(5)
			if flint {
				e.Console("ride @e[type=%s,limit=1] mount @e[type=%s,limit=1]", jm, java)
			} else {
				e.Console("ride @e[type=%s] start_riding @e[type=%s] teleport_rider", jm, v)
			}
			c.Ticks(10)
			seat, _ := c.meta(mob, protocol.EntityDataKeySeatOffset).(mgl32.Vec3)
			e.Measure(m+" in a "+v+": height of the seat", float64(seat[1]), 0.02)
			e.Measure(m+" in a "+v+": seat along", float64(seat[0]), 0.02)
			e.Measure(m+" in a "+v+": seat across", float64(seat[2]), 0.02)
			_ = ride
			if flint {
				e.Console("kill @e[type=%s]", java)
				e.Console("kill @e[type=%s]", jm)
			} else {
				e.Console("kill @e[type=%s]", v)
				e.Console("kill @e[type=%s]", jm)
			}
			e.Console("kill @e[type=item]")
			c.Ticks(30)
		}
	}
	// A cart on the way down a slope.
	e.Phase("slope")
	e.Console("fill %d -60 %d %d -60 %d stone", sx+10, sz, sx+10, sz+1)
	e.Console("fill %d -59 %d %d -59 %d stone", sx+10, sz, sx+10, sz)
	c.Ticks(5)
	e.Console("fill %d -60 %d %d -60 %d rail", sx+10, sz+2, sx+10, sz+12)
	e.Console("setblock %d -59 %d rail", sx+10, sz+1)
	e.Console("setblock %d -58 %d rail", sx+10, sz)
	c.Ticks(10)
	e.Console("summon minecart %.1f -58 %.1f", float64(sx)+10.5, z)
	e.entity(c, "minecart")
	c.Ticks(60)
}

func runChestBoat(e *Env) {
	c, w := e.Join("Captain"), e.Join("Sailor")
	sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Place(c, x, z)
	e.Place(w, x+3, z)
	e.Console("gamemode creative Captain")
	c.Ticks(20)
	for _, k := range []struct{ item, kind string }{{"bamboo_raft", "boat"}, {"oak_chest_boat", "chest_boat"}} {
		e.take(c, "Captain", k.item)
		e.Phase("place " + k.item)
		c.Look(0, 40)
		c.Ticks(3)
		c.useBlock(protocol.BlockPos{int32(sx), -61, int32(sz + 2)}, 1, [3]float32{0.5, 1, 0.5})
		boat := e.entity(c, k.kind)
		c.Ticks(20)
		e.Measure("height of a "+k.item+" on land", float64(c.where(boat)[1]), 0.03)

		e.Phase("board " + k.item)
		c.selectSlot(8)
		c.useOn(boat)
		c.Ticks(15)
		e.Check("a tap on the "+k.item+" gets in", c.Riding == boat, "riding %v", c.Riding != 0)
		if k.kind == "chest_boat" {
			e.Phase("open")
			opened := len(c.Opened)
			c.Send(&packet.Interact{ActionType: packet.InteractActionOpenInventory, TargetEntityRuntimeID: boat})
			c.Ticks(10)
			e.Check("the inventory key opens the chest", len(c.Opened) == opened+1, "%d screens", len(c.Opened)-opened)
			if len(c.Opened) > opened {
				c.Send(&packet.ContainerClose{WindowID: c.Opened[len(c.Opened)-1].WindowID})
			}
			c.Ticks(10)
		}
		e.Phase("off " + k.item)
		c.leave(boat)
		c.Ticks(15)
		e.Place(c, x, z)
		if k.kind == "chest_boat" {
			// Sneaking opens the chest without getting in.
			e.Phase("sneak")
			opened := len(c.Opened)
			c.Hold(Controls{Sneak: true})
			c.Ticks(5)
			c.useOn(boat)
			c.Ticks(10)
			e.Check("sneaking opens the chest from beside", len(c.Opened) == opened+1 && c.Riding == 0, "%d screens, riding %v", len(c.Opened)-opened, c.Riding != 0)
			if len(c.Opened) > opened {
				c.Send(&packet.ContainerClose{WindowID: c.Opened[len(c.Opened)-1].WindowID})
			}
			c.Hold(Controls{})
			c.Ticks(10)
		}
		e.Phase("break " + k.item)
		c.Attack(boat)
		c.Ticks(15)
		gone := false
		c.State(func() { gone = c.Ents[boat] == nil })
		e.Check("a creative hit breaks the "+k.item, gone, "gone %v", gone)
		e.Console("kill @e[type=item]")
	}
}

func runMinecart(e *Env) {
	c, w := e.Join("Miner"), e.Join("Guard")
	sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Place(c, x, z)
	e.Place(w, x+3, z)
	e.Console("fill %d -60 %d %d -60 %d rail", sx, sz+2, sx, sz+30)
	e.Console("gamemode creative Miner")
	c.Ticks(20)
	rail := protocol.BlockPos{int32(sx), -60, int32(sz + 2)}
	put := func(item, kind string) uint64 {
		e.take(c, "Miner", item)
		e.Phase("place " + item)
		c.Look(0, 40)
		c.Ticks(3)
		c.useBlock(rail, 1, [3]float32{0.5, 0.1, 0.5})
		id := e.entity(c, kind)
		c.Ticks(10)
		return id
	}
	cart := put("minecart", "minecart")
	e.Measure("height of a minecart on rails", float64(c.where(cart)[1]), 0.03)

	e.Phase("board")
	c.selectSlot(8)
	c.useOn(cart)
	c.Ticks(15)
	e.Check("a tap on the minecart sits the player in it", c.Riding == cart, "riding %v", c.Riding != 0)

	e.Phase("ride")
	a := c.where(cart)
	c.Look(0, 0)
	c.Hold(Controls{Forward: 1})
	c.Ticks(40)
	e.Measure("blocks the rider's own push moves it in 40 ticks", flat(a, c.where(cart)), 0.5)
	c.Hold(Controls{})
	c.Ticks(60)

	e.Phase("off")
	c.leave(cart)
	c.Ticks(15)
	e.Check("the leave button gets out", c.Riding == 0, "riding %v", c.Riding != 0)

	c.Ticks(60) // the cart rolls on for a while

	e.Phase("hit")
	at := c.where(cart)
	e.Place(w, x+8, z)
	e.Console("gamemode survival Miner")
	e.Console("tp Miner %.2f -60 %.2f", at[0]+1.6, at[2])
	c.Ticks(20)
	mark := c.seq()
	c.Attack(cart)
	c.Ticks(20)
	e.shaking(c, "minecart", mark, cart)
	at = c.where(cart)
	e.Console("tp Miner %.2f -60 %.2f", at[0]+1.6, at[2])
	c.Ticks(5)
	e.Phase("break")
	hits := 0
	for ; hits < 12; hits++ {
		c.Attack(cart)
		c.Ticks(6)
		gone := false
		c.State(func() { gone = c.Ents[cart] == nil })
		if gone {
			break
		}
	}
	e.Measure("quick hits to break it", float64(hits+1), 0)
	e.Console("gamemode creative Miner")
	e.Console("kill @e[type=item]")
	e.Place(c, x, z)

	for _, k := range []string{"chest_minecart", "hopper_minecart", "tnt_minecart"} {
		id := put(k, k)
		if k != "tnt_minecart" {
			e.Phase("open " + k)
			c.selectSlot(8)
			opened := len(c.Opened)
			c.useOn(id)
			c.Ticks(10)
			e.Check("a tap opens the "+k, len(c.Opened) == opened+1, "%d screens", len(c.Opened)-opened)
			if len(c.Opened) > opened {
				c.Send(&packet.ContainerClose{WindowID: c.Opened[len(c.Opened)-1].WindowID})
			}
			c.Ticks(10)
		} else {
			e.Phase("prime")
			e.Console("setblock %d -61 %d redstone_block", sx, sz+2)
			mark := c.seq()
			e.Console("setblock %d -60 %d activator_rail", sx, sz+2)
			c.Ticks(20)
			if fuse := c.values(mark, id, protocol.EntityDataKeyFuseTime); len(fuse) > 1 {
				e.Measure("the fuse starts at", fuse[0], 1)
				e.Measure("the fuse burns a tick at a time", fuse[0]-fuse[1], 0)
			} else {
				e.Check("the fuse burns", false, "%v", fuse)
			}
		}
		e.Phase("break " + k)
		c.Attack(id)
		c.Ticks(10)
		e.Console("kill @e[type=item]")
	}
	e.Console("kill @e[type=tnt_minecart]")
}
