package main

import (
	"fmt"
	"math"
	"strings"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// useOn right-clicks an entity with the held item.
func (c *Client) useOn(target uint64) {
	var tx protocol.UseItemOnEntityTransactionData
	c.State(func() {
		tx = protocol.UseItemOnEntityTransactionData{
			TargetEntityRuntimeID: target, ActionType: protocol.UseItemOnEntityActionInteract,
			HotBarSlot: int32(c.HeldSlot), HeldItem: c.held(),
			Position:        mgl32.Vec3{float32(c.Pos[0]), float32(c.Pos[1] + eyeHeight), float32(c.Pos[2])},
			ClickedPosition: mgl32.Vec3{0, 0.8, 0},
		}
	})
	c.Send(&packet.InventoryTransaction{TransactionData: &tx})
}

// take gives the player an item and holds it.
func (e *Env) take(c *Client, name string, item string) {
	e.Console("give %s %s", name, item)
	c.WaitFor(40, func() bool { return c.has("minecraft:"+item) >= 0 })
	if s := c.has("minecraft:" + item); s >= 0 {
		c.selectSlot(s)
	}
	c.Ticks(3)
}

// metaFlag reads one of an entity's flags as the server last told this client.
func (c *Client) metaFlag(id uint64, flag uint8) (on bool) {
	c.State(func() {
		en := c.Ents[id]
		if en == nil {
			return
		}
		key, bit := protocol.EntityDataKeyFlags, flag
		if flag >= 64 {
			key, bit = protocol.EntityDataKeyFlagsTwo, flag-64
		}
		v, _ := en.Meta[uint32(key)].(int64)
		on = v&(1<<bit) != 0
	})
	return
}

// mountCase is a mount to saddle, open and ride: its spawn event on Mojang's server.
type mountCase struct {
	name, event string
	gear        []string // clicked onto it before it is ridden
	slots       int      // the slots its screen shows (0: rolled for each animal)
	calls       string   // the event Mojang's server runs on it once it stands there
	led         bool     // carries its rider where it likes: no steering, no jumping
	dash        bool     // the jump key makes it dash
}

var mountCases = []mountCase{
	{"horse", "minecraft:spawn_tame_adult", []string{"saddle", "iron_horse_armor"}, 2, "", false, false},
	{"donkey", "minecraft:spawn_tame_adult", []string{"saddle", "chest"}, 16, "", false, false},
	{"llama", "minecraft:spawn_adult", []string{"white_carpet", "chest"}, 0, "minecraft:on_tame", true, false},
	{"camel", "minecraft:spawn_adult", []string{"saddle"}, 1, "", false, true},
}

func init() {
	for i, m := range mountCases {
		m := m
		scenarios = append(scenarios, &Scenario{
			Name: "mount_" + m.name, What: "saddling a " + m.name + ", its screen, riding, jumping and getting off",
			Mobs: []string{m.name},
			// Speed, colour and health are rolled for each animal, so only the packets
			// without them are compared; the checks read the rest.
			Packets: []string{"UpdateEquip"},
			Spot:    [2]int{900 + 100*(i/3), 360 + 60*(i%3)},
			Run:     func(e *Env) { rideMount(e, m) },
		})
	}
}

func rideMount(e *Env, m mountCase) {
	c := e.Join("Rider")
	sx, sz := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
	e.Place(c, sx, sz)
	c.Ticks(20)
	e.Cmd("gamerule domobspawning false")
	if e.Srv.Kind == "flint" {
		e.Console("summon %s %.1f -60 %.1f {Tame:1b,Rotation:[0f,0f]}", m.name, sx+2, sz)
	} else {
		e.Console("summon %s %.1f -60 %.1f 0 0 %s", m.name, sx+2, sz, m.event)
	}
	var id uint64
	if !c.WaitFor(60, func() bool {
		for i, en := range c.Ents {
			if strings.TrimPrefix(en.Type, "minecraft:") == m.name {
				id = i
				return true
			}
		}
		return false
	}) {
		e.Fail("no %s", m.name)
	}
	c.Ticks(5)
	if m.calls != "" && e.Srv.Kind != "flint" {
		e.Console("event entity @e[type=%s] %s", m.name, m.calls)
		c.Ticks(5)
	}
	for _, it := range m.gear {
		e.take(c, "Rider", it)
		c.useOn(id)
		c.Ticks(10)
		e.Check(it+" goes on", c.has("minecraft:"+it) < 0, "left in the hand: %v", c.has("minecraft:"+it) >= 0)
	}
	flags := func() string {
		return fmt.Sprintf("tamed %v saddled %v chested %v jump %v keys %v", c.metaFlag(id, protocol.EntityDataFlagTamed), c.metaFlag(id, protocol.EntityDataFlagSaddled),
			c.metaFlag(id, protocol.EntityDataFlagChested), c.metaFlag(id, protocol.EntityDataFlagPowerJump), c.metaFlag(id, protocol.EntityDataFlagKeyboardControlled))
	}
	want := fmt.Sprintf("tamed true saddled %v chested %v jump %v keys %v", !m.led, m.slots == 0 || m.slots == 16, !m.led && !m.dash, !m.led)
	if m.dash {
		e.Check("it can dash", c.metaFlag(id, protocol.EntityDataFlagDash), "")
	}
	e.Check("the flags of a saddled "+m.name, flags() == want, "%s", flags())

	// ---- Getting on.
	mark := c.seq()
	c.useOn(id)
	c.Ticks(15)
	linked := false
	c.State(func() {
		for _, r := range c.recs[mark:] {
			if pk, ok := r.Pk.(*packet.SetActorLink); ok && r.FromServer && pk.EntityLink.Type != protocol.EntityLinkRemove {
				linked = true
			}
		}
	})
	e.Check("a click gets on", linked, "linked %v", linked)

	// ---- The screen: gear slots, then the chest.
	e.Phase("open")
	mark = c.seq()
	c.Send(&packet.Interact{ActionType: packet.InteractActionOpenInventory, TargetEntityRuntimeID: id})
	c.Ticks(12)
	win, slots, first := -1, 0, int32(0)
	var saddle int32
	content := func(from int) {
		c.State(func() {
			for _, r := range c.recs[from:] {
				if pk, ok := r.Pk.(*packet.InventoryContent); ok && r.FromServer && win >= 0 && int(pk.WindowID) == win && len(pk.Content) > 0 {
					slots, first, saddle = len(pk.Content), pk.Content[0].Stack.NetworkID, pk.Content[0].StackNetworkID
				}
				if pk, ok := r.Pk.(*packet.UpdateEquip); ok && r.FromServer {
					win = int(pk.WindowID)
				}
			}
		})
	}
	content(mark)
	e.Check("the inventory key opens its screen", win > 0 && (slots == m.slots || m.slots == 0 && slots%3 == 1 && slots > 3 && slots < 17) && c.itemName(first) == "minecraft:"+m.gear[0],
		"window open %v, a screen of the right size %v, first %s", win > 0, slots == m.slots || m.slots == 0 && slots%3 == 1, c.itemName(first))
	// The saddle to the inventory, and back.
	slot := func(ct, slot byte, id int32) protocol.StackRequestSlotInfo {
		return protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: ct}, Slot: slot, StackNetworkID: id}
	}
	move := func(rid int32, from, to protocol.StackRequestSlotInfo) (ok bool) {
		mark := c.seq()
		a := &protocol.PlaceStackRequestAction{}
		a.Count, a.Source, a.Destination = 1, from, to
		c.Send(&packet.ItemStackRequest{Requests: []protocol.ItemStackRequest{{RequestID: rid, Actions: []protocol.StackRequestAction{a}}}})
		c.Ticks(8)
		c.State(func() {
			for _, r := range c.recs[mark:] {
				if pk, is := r.Pk.(*packet.ItemStackResponse); is {
					for _, resp := range pk.Responses {
						if resp.RequestID == rid && resp.Status == protocol.ItemStackResponseStatusOK {
							ok = true
							for _, ci := range resp.ContainerInfo {
								for _, s := range ci.SlotInfo {
									if s.Count > 0 {
										saddle = s.StackNetworkID
									}
								}
							}
						}
					}
				}
			}
		})
		return
	}
	off := move(-1, slot(protocol.ContainerHorseEquip, 0, saddle), slot(protocol.ContainerCombinedHotBarAndInventory, 20, 0))
	bare := c.metaFlag(id, protocol.EntityDataFlagSaddled)
	on := move(-3, slot(protocol.ContainerCombinedHotBarAndInventory, 20, saddle), slot(protocol.ContainerHorseEquip, 0, 0))
	e.Check("its "+m.gear[0]+" comes off and goes back on in the screen", off && !bare && on && c.metaFlag(id, protocol.EntityDataFlagSaddled) != m.led,
		"off %v (still saddled %v), on %v (saddled %v)", off, bare, on, c.metaFlag(id, protocol.EntityDataFlagSaddled))
	c.Send(&packet.ContainerClose{WindowID: byte(win)})
	c.Ticks(10)

	// ---- Riding: the stick and the jump key.
	e.Phase("ride")
	where := func() (p mgl32.Vec3) {
		c.State(func() {
			if en := c.Ents[id]; en != nil {
				p = en.Pos
			}
		})
		return
	}
	attr := func(name string) (v float64) {
		c.State(func() {
			if en := c.Ents[id]; en != nil {
				v = float64(en.Attributes[name].Value)
			}
		})
		return
	}
	if m.dash {
		dashMount(e, c, id, where, attr)
	} else if !m.led {
		steerMount(e, c, m, where, attr)
	}

	// ---- Getting off.
	mark = c.seq()
	c.Send(&packet.Interact{ActionType: packet.InteractActionLeaveVehicle, TargetEntityRuntimeID: id})
	c.Ticks(15)
	c.State(func() {
		for _, r := range c.recs[mark:] {
			if pk, ok := r.Pk.(*packet.SetActorLink); ok && r.FromServer && pk.EntityLink.Type == protocol.EntityLinkRemove {
				linked = false
			}
		}
	})
	e.Check("the leave button gets off", !linked, "still linked %v", linked)
	e.Console("kill @e[type=%s]", m.name)
	c.Ticks(5)
	e.Console("kill @e[type=item]")
}

// steerMount rides ahead with the stick and jumps, checking both against the mount's own
// attributes.
func steerMount(e *Env, c *Client, m mountCase, where func() mgl32.Vec3, attr func(string) float64) {
	c.Look(0, 0)
	c.Hold(Controls{Forward: 1})
	c.Ticks(40)
	a, t0 := where(), c.tick
	c.Ticks(20)
	b, t1 := where(), c.tick
	speed := math.Hypot(float64(b[0]-a[0]), float64(b[2]-a[2])) / float64(t1-t0)
	should := attr("minecraft:movement") * 0.98 / 0.454
	e.Check("it runs at the speed its attribute gives", should > 0.2 && math.Abs(speed-should) < 0.2*should, "%.3f blocks a tick of %.3f, attribute %.4f", speed, should, attr("minecraft:movement"))
	// Mojang's server makes only a small hop of a jump from a standstill.
	ground := where()[1]
	c.Hold(Controls{Forward: 1, Jump: true})
	c.Ticks(12)
	held := where()[1]
	c.Hold(Controls{Forward: 1})
	top := ground
	for i := 0; i < 40; i++ {
		c.Ticks(1)
		if y := where()[1]; y > top {
			top = y
		}
	}
	e.Check("letting go of the jump key jumps", held == ground && top-ground > 1.2, "%.2f while held, then %.2f blocks up, strength %.3f", held-ground, top-ground, attr("minecraft:horse.jump_strength"))
}

// dashMount rides ahead, gallops and dashes, checking against the mount's own attributes.
func dashMount(e *Env, c *Client, id uint64, where func() mgl32.Vec3, attr func(string) float64) {
	c.Look(0, 0)
	c.Hold(Controls{Forward: 1})
	// (It may have sat down in the meantime, and takes 52 ticks to stand up.)
	for i, start := 0, where(); i < 120 && where().Sub(start).Len() < 0.5; i++ {
		c.Ticks(1)
	}
	c.Ticks(40)
	pace := func(n int) float64 {
		a, t0 := where(), c.tick
		c.Ticks(n)
		b, t1 := where(), c.tick
		return math.Hypot(float64(b[0]-a[0]), float64(b[2]-a[2])) / float64(t1-t0)
	}
	walk, should := pace(20), attr("minecraft:movement")/0.454
	e.Check("it runs at the speed its attribute gives", should > 0.15 && math.Abs(walk-should) < 0.1*should, "%.3f blocks a tick of %.3f, attribute %.4f", walk, should, attr("minecraft:movement"))
	c.Hold(Controls{Forward: 1, Sprint: true})
	c.Ticks(30)
	fast := pace(20)
	e.Check("it gallops when its rider sprints", math.Abs(fast-should-0.1/0.454) < 0.06, "%.3f blocks a tick", fast)
	c.Hold(Controls{})
	c.Ticks(20)
	mark := c.seq()
	from := where()
	c.Hold(Controls{Jump: true})
	c.Ticks(12)
	c.Hold(Controls{})
	var top, far float32
	waited := 0
	for i := 0; i < 80; i++ {
		c.Ticks(1)
		p := where()
		top, far = max(top, p[1]-from[1]), max(far, p[2]-from[2])
		if c.metaFlag(id, protocol.EntityDataFlagHasDashTimeout) {
			waited++
		}
	}
	// Mojang's server pushes with 20 times the walking speed, Java with 22.2: Flint keeps Java's.
	e.Check("letting go of the jump key dashes", top > 1.8 && top < 1.9 && far > 9 && far < 12, "%.2f blocks up", top)
	e.Check("it waits before it can dash again", waited >= 53 && waited <= 57, "about 55 ticks %v", waited >= 53 && waited <= 57)
	var sounds []string
	c.State(func() {
		for _, r := range c.recs[mark:] {
			if pk, ok := r.Pk.(*packet.LevelSoundEvent); ok && r.FromServer && fmt.Sprint(pk.SoundType) != "step" {
				sounds = append(sounds, fmt.Sprint(pk.SoundType))
			}
		}
	})
	e.Check("only being ready again is heard", fmt.Sprint(sounds) == "[dash_ready]", "%v", sounds)
}

// stickCase is a mount steered with something on a stick.
type stickCase struct {
	name, stick string
	event       string // Mojang's server: grown up
}

func init() {
	for i, m := range []stickCase{{"pig", "carrot_on_a_stick", "minecraft:spawn_adult"}, {"strider", "warped_fungus_on_a_stick", "spawn_adult"}} {
		m := m
		scenarios = append(scenarios, &Scenario{
			Name: "mount_" + m.name, What: "steering a saddled " + m.name + " with something on a stick",
			Mobs: []string{m.name}, Packets: []string{"UpdateEquip"},
			Spot: [2]int{900, 660 + 60*i},
			Run:  func(e *Env) { rideStick(e, m) },
		})
	}
}

func rideStick(e *Env, m stickCase) {
	c := e.Join("Rider")
	sx, sz := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
	e.Place(c, sx, sz)
	c.Ticks(20)
	e.Cmd("gamerule domobspawning false")
	if e.Srv.Kind == "flint" {
		e.Console("summon %s %.1f -60 %.1f {Rotation:[0f,0f]}", m.name, sx+2, sz)
	} else {
		e.Console("summon %s %.1f -60 %.1f 0 0 %s", m.name, sx+2, sz, m.event)
	}
	var id uint64
	c.WaitFor(60, func() bool {
		for i, en := range c.Ents {
			if strings.TrimPrefix(en.Type, "minecraft:") == m.name {
				id = i
				return true
			}
		}
		return false
	})
	c.Ticks(5)
	e.take(c, "Rider", "saddle")
	c.useOn(id)
	c.Ticks(10)
	e.Check("a saddle goes on", c.metaFlag(id, protocol.EntityDataFlagSaddled), "")
	where := func() (p mgl32.Vec3) {
		c.State(func() {
			if en := c.Ents[id]; en != nil {
				p = en.Pos
			}
		})
		return
	}
	pace := func(n int) float64 {
		a, t0 := where(), c.tick
		c.Ticks(n)
		b, t1 := where(), c.tick
		return math.Hypot(float64(b[0]-a[0]), float64(b[2]-a[2])) / float64(t1-t0)
	}
	e.take(c, "Rider", m.stick)
	c.useOn(id)
	c.Ticks(5) // the seat comes with the way the server has the player look
	c.Look(0, 0)
	c.Ticks(60)
	a := where()
	plain := pace(20)
	b := where()
	// Java's pigs and striders are a little slower than Mojang's Bedrock server's: Flint
	// keeps Java's speeds.
	e.Check("with the stick in the hand it goes where its rider looks", b[2]-a[2] > 1 && b[0]-a[0] < 0.1 && plain > 0.06 && plain < 0.2, "ahead %v", b[2]-a[2] > 1)
	c.Look(90, 0)
	c.Ticks(40)
	a = where()
	c.Ticks(20)
	b = where()
	e.Check("it turns with its rider", a[0]-b[0] > 1 && b[2]-a[2] < 0.3, "to the side %v", a[0]-b[0] > 1)
	c.useHeld(true)
	c.Ticks(45)
	fast := pace(15)
	worn := false
	c.State(func() { _, worn = c.held().Stack.NBTData["Damage"] })
	e.Check("using the stick spurs it on and wears the stick", fast > 1.1*plain && worn, "faster %v, worn %v", fast > 1.1*plain, worn)
	c.Send(&packet.Interact{ActionType: packet.InteractActionLeaveVehicle, TargetEntityRuntimeID: id})
	c.Ticks(10)
	e.Console("kill @e[type=%s]", m.name)
	c.Ticks(5)
	e.Console("kill @e[type=item]")
}
