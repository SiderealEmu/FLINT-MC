package main

import (
	"context"
	"fmt"
	"log/slog"
	"math"
	"strings"
	"sync"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Env is one scenario running on one server.
type Env struct {
	Srv     *Server
	Scn     *Scenario
	log     *slog.Logger
	mu      sync.Mutex
	clients map[string]*Client
	order   []string
	checks  []Check
	metrics []Metric
	phase   string
}

// Scenario is a script played identically on both servers. Everything a client is sent while
// it runs is compared afterwards, phase by phase.
type Scenario struct {
	Name string
	What string
	// Spot is where on the flat world the scenario plays, so that scenarios do not see each
	// other's leftovers.
	Spot [2]int
	// Mobs are the entity types the scenario summons; other mobs around are ignored.
	Mobs []string
	// Measure marks a measurement: it runs only when named with -only, its checks print
	// numbers to compare between the two servers, and its packets are only decoded
	// strictly, not compared field by field (the pvp scenarios, see docs/combat.md).
	Measure bool
	// Packets, when set, are the only packet types compared field by field (a scenario about
	// one subject, such as sounds, that needs items and mobs to play). Every packet is still
	// decoded strictly.
	Packets []string
	// Near, when set, is the middle of the place the scenario plays in, where each server has a
	// land of its own around it (the Nether): what sounds more than 16 blocks away is that
	// land's own doing, and not compared.
	Near *mgl32.Vec3
	Run  func(e *Env)
}

type fatal struct{ msg string }

// Fail stops the scenario on this server.
func (e *Env) Fail(format string, a ...any) {
	panic(fatal{fmt.Sprintf(format, a...)})
}

// Join connects a scripted player. The name is the same on both servers.
func (e *Env) Join(name string) *Client {
	c, err := Dial(context.Background(), e.Srv.Kind, e.Srv.URL, name, e.log)
	for try := 0; err != nil && try < 2 && strings.Contains(err.Error(), "ICE"); try++ {
		// The WebRTC handshake itself failed (not something the server sent): try again.
		time.Sleep(time.Second)
		c, err = Dial(context.Background(), e.Srv.Kind, e.Srv.URL, name, e.log)
	}
	e.mu.Lock()
	e.clients[name] = c
	e.order = append(e.order, name)
	e.mu.Unlock()
	if err != nil {
		e.Fail("%s could not join: %v", name, err)
	}
	if err == nil {
		// A server's first words about a player (who sleeps, health, hunger) may come after the word that it may
		// show itself: they belong to the joining, not to what the script does next.
		c.WaitFor(20, func() bool { return c.counted })
		c.Ticks(2)
	}
	c.Phase(e.phase)
	return c
}

// Phase starts a new part of the script.
func (e *Env) Phase(name string) {
	e.mu.Lock()
	defer e.mu.Unlock()
	e.phase = name
	for _, c := range e.clients {
		c.Phase(name)
	}
}

// Console runs a command on the server console and gives it a moment to take effect.
func (e *Env) Console(format string, a ...any) {
	e.Srv.Console(format, a...)
	time.Sleep(150 * time.Millisecond)
}

// Check records something the scenario verified.
func (e *Env) Check(name string, ok bool, format string, a ...any) {
	e.mu.Lock()
	e.checks = append(e.checks, Check{Name: name, OK: ok, Detail: fmt.Sprintf(format, a...)})
	e.mu.Unlock()
}

// Measure records a number that must come out the same on both servers (within tol).
func (e *Env) Measure(name string, value, tol float64) {
	e.mu.Lock()
	e.metrics = append(e.metrics, Metric{Name: name, Value: value, Tol: tol})
	e.mu.Unlock()
}

// AtMost records a number that must not be higher on Flint than on the reference server.
func (e *Env) AtMost(name string, value float64) {
	e.mu.Lock()
	e.metrics = append(e.metrics, Metric{Name: name, Value: value, AtMost: true})
	e.mu.Unlock()
}

// Place teleports a player to a spot on the ground and waits until it stands there.
func (e *Env) Place(c *Client, x, z float64) {
	e.Console("tp %s %.1f -60 %.1f", c.Name, x, z)
	ok := c.WaitFor(100, func() bool {
		return math.Abs(c.Pos[0]-x) < 0.01 && math.Abs(c.Pos[2]-z) < 0.01 && c.World.Loaded(int(math.Floor(x)), int(math.Floor(z)))
	})
	if !ok {
		var pos [3]float64
		c.State(func() { pos = c.Pos })
		e.Fail("%s was not teleported to %.1f, %.1f (client is at %.2f, %.2f, %.2f)", c.Name, x, z, pos[0], pos[1], pos[2])
	}
	c.WaitFor(40, func() bool { return c.OnGround })
}

// runScenario plays a scenario on one server.
func runScenario(s *Scenario, srv *Server, log *slog.Logger) (res *Result) {
	e := &Env{Srv: srv, Scn: s, log: log, clients: map[string]*Client{}, phase: "join"}
	res = &Result{Server: srv.Kind, Recordings: map[string]*Recording{}}
	func() {
		defer func() {
			if r := recover(); r != nil {
				f, ok := r.(fatal)
				if !ok {
					panic(r)
				}
				res.Err = f.msg
			}
		}()
		s.Run(e)
	}()
	for _, c := range e.clients {
		if c != nil {
			c.StopRecording()
		}
	}
	for _, name := range e.order {
		c := e.clients[name]
		c.Close()
		rec := &Recording{Server: srv.Kind, Client: name, Recs: c.Records()}
		c.State(func() {
			rec.Chunks = append(rec.Chunks, c.World.Problems...)
			rec.Stats = fmt.Sprintf("%d chunks, %d sub chunk replies, %d block entities, %d corrections, %d teleports", c.World.LevelChunks, c.World.SubChunkReplies, c.World.BlockEntities, c.Corrections, c.Teleports)
			if c.Disconnect != "" && res.Err == "" {
				res.Err = name + " was disconnected: " + c.Disconnect
			}
		})
		res.Recordings[name] = rec
	}
	res.Checks = e.checks
	res.Metrics = e.metrics
	time.Sleep(300 * time.Millisecond) // let the server notice the players are gone
	return res
}

func (c *Client) pos() (p [3]float64) {
	c.State(func() { p = c.Pos })
	return p
}

var scenarios = []*Scenario{
	{
		Name: "join", What: "join, stand around for three seconds, leave",
		Run: func(e *Env) {
			c := e.Join("Joiner")
			c.Ticks(60)
			var ground, gravity, collision bool
			var y float64
			c.State(func() {
				ground, y = c.OnGround, c.Pos[1]
				gravity, collision = c.Flag(protocol.EntityDataFlagHasGravity), c.Flag(protocol.EntityDataFlagHasCollision)
			})
			e.Check("the player is told it has gravity", gravity, "HasGravity flag %v", gravity)
			e.Check("the player is told it collides with blocks", collision, "HasCollision flag %v", collision)
			var col string
			c.State(func() { col = c.World.Column(int(math.Floor(c.Pos[0])), int(math.Floor(c.Pos[2])), -64, -59) })
			e.Check("the player comes to rest on the ground", ground && math.Abs(y+60) < 0.01, "on ground %v at y %.3f (blocks there: %s)", ground, y, col)
			var movement float32
			c.State(func() { movement = c.Attributes["minecraft:movement"].Value })
			e.Check("the player is given a walking speed", movement > 0, "minecraft:movement %.3f", movement)
			e.Check("the player's chunks arrive", c.World.Loaded(int(math.Floor(c.pos()[0])), int(math.Floor(c.pos()[2]))), "%d chunks", c.World.LevelChunks)
		},
	},
	{
		Name: "move", What: "fall, walk, jump and sprint the way a real client does, watched by a second player",
		Spot: [2]int{100, 100},
		Run: func(e *Env) {
			w := e.Join("Watcher")
			c := e.Join("Mover")
			x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(w, x-3, z-3)
			e.Place(c, x, z)

			e.Phase("fall")
			e.Console("tp %s %.1f -55 %.1f", c.Name, x, z)
			c.WaitFor(40, func() bool { return c.Pos[1] > -56 })
			landed := c.WaitFor(60, func() bool { return c.OnGround })
			e.Check("a player put in the air falls and lands", landed && math.Abs(c.pos()[1]+60) < 0.01, "landed %v at y %.3f", landed, c.pos()[1])

			e.Phase("walk")
			c.Look(0, 0) // south, +z
			start := c.pos()
			c.Hold(Controls{Forward: 1})
			c.Ticks(40)
			c.Hold(Controls{})
			c.Ticks(10)
			end := c.pos()
			dist := end[2] - start[2]
			e.Check("walking for two seconds covers about 8.6 blocks", dist > 7.5 && dist < 9.5, "moved %.2f blocks", dist)
			e.Measure("blocks walked in two seconds", dist, 0.05)

			e.Phase("jump")
			top := -1000.0
			c.Hold(Controls{Jump: true})
			for i := 0; i < 12; i++ {
				c.Ticks(1)
				top = math.Max(top, c.pos()[1])
				if i == 1 {
					c.Hold(Controls{})
				}
			}
			back := c.WaitFor(20, func() bool { return c.OnGround })
			e.Check("a jump rises about 1.25 blocks and lands again", top > -58.9 && top < -58.6 && back, "top y %.3f, landed %v", top, back)

			e.Phase("sprint")
			start = c.pos()
			c.Hold(Controls{Forward: 1, Sprint: true})
			c.Ticks(40)
			c.Hold(Controls{})
			c.Ticks(10)
			end = c.pos()
			e.Check("sprinting for two seconds covers about 11 blocks", end[2]-start[2] > 9.8 && end[2]-start[2] < 12.5, "moved %.2f blocks", end[2]-start[2])
			e.Measure("blocks sprinted in two seconds", end[2]-start[2], 0.3)

			var corrections, teleports int
			var health float32
			c.State(func() { corrections, teleports, health = c.Corrections, c.Teleports, c.Health })
			e.Check("the server leaves the player where the client moved it", teleports <= 2, "%d teleports (2 were asked for)", teleports)
			e.AtMost("movement corrections from the server", float64(corrections))
			e.AtMost("teleports", float64(teleports))
			e.Measure("health after a five block fall", float64(health), 1.5)

			// What the other player saw.
			var seen *Ent
			w.State(func() {
				for _, en := range w.Ents {
					if en.Type == "minecraft:player" {
						cp := *en
						seen = &cp
					}
				}
			})
			if seen == nil {
				e.Check("another player sees the mover", false, "no AddPlayer")
			} else {
				dx, dy, dz := float64(seen.Pos[0])-end[0], float64(seen.Pos[1])-(end[1]+eyeHeight), float64(seen.Pos[2])-end[2]
				e.Check("another player sees the mover", true, "")
				e.Check("another player sees the mover where it is", math.Abs(dx) < 0.3 && math.Abs(dy) < 0.05 && math.Abs(dz) < 0.3, "off by %.2f, %.2f, %.2f after %d moves", dx, dy, dz, seen.Moves)
			}
		},
	},
	{
		Name: "break", What: "dig a block by hand in survival, pick up the drop and put the block back",
		Spot: [2]int{200, 100},
		Run: func(e *Env) {
			c := e.Join("Digger")
			x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(c, x, z)
			target := protocol.BlockPos{int32(e.Scn.Spot[0]), -61, int32(e.Scn.Spot[1]) + 1}
			grass := blockHash("minecraft:grass_block")
			var before uint32
			c.State(func() { before = c.World.Block(int(target[0]), int(target[1]), int(target[2])) })
			e.Check("the ground is a grass block", before == grass, "block id %d, grass is %d", before, grass)

			e.Phase("dig")
			c.Look(0, 60)
			ticks := c.breakBlock(target, 1, 0.6)
			gone := c.WaitFor(20, func() bool { return c.World.Block(int(target[0]), int(target[1]), int(target[2])) == airHash })
			e.Check("the block breaks after the time the client works out", gone, "broke %v after %d ticks of digging", gone, ticks)

			e.Phase("pickup")
			c.Hold(Controls{Forward: 1})
			got := c.WaitFor(60, func() bool { return c.has("minecraft:dirt") >= 0 })
			c.Hold(Controls{})
			slot := -1
			c.State(func() { slot = c.has("minecraft:dirt") })
			e.Check("the dropped dirt is picked up", got, "dirt in inventory slot %d", slot)
			if !got {
				return
			}

			e.Phase("place")
			e.Place(c, x, z)
			c.Look(0, 60)
			c.selectSlot(slot)
			c.Ticks(2)
			c.placeBlock(protocol.BlockPos{target[0], target[1] - 1, target[2]}, 1, slot)
			placed := c.WaitFor(20, func() bool {
				return c.World.Block(int(target[0]), int(target[1]), int(target[2])) == blockHash("minecraft:dirt")
			})
			var now uint32
			c.State(func() { now = c.World.Block(int(target[0]), int(target[1]), int(target[2])) })
			e.Check("the dirt is placed back", placed, "block id now %d", now)
			c.Ticks(10)
		},
	},
}

// items: names by network id, learned from the item registry.
func (c *Client) itemName(networkID int32) string {
	for _, r := range c.recs {
		if reg, ok := r.Pk.(*packet.ItemRegistry); ok {
			for _, it := range reg.Items {
				if int32(it.RuntimeID) == networkID {
					return it.Name
				}
			}
		}
	}
	return ""
}

// has returns the inventory slot holding the named item, or -1. Call with the state locked.
func (c *Client) has(name string) int {
	for i, it := range c.Inventory[protocol.WindowIDInventory] {
		if it.Stack.NetworkID != 0 && it.Stack.Count > 0 && c.itemName(it.Stack.NetworkID) == name {
			return i
		}
	}
	return -1
}

// predictBreak is the moment a block gives way for the client, which tells the server so.
func (c *Client) predictBreak(pos protocol.BlockPos, face int32) {
	c.State(func() {
		c.blockActions = append(c.blockActions, protocol.PlayerBlockAction{Action: protocol.PlayerActionPredictDestroyBlock, BlockPos: pos, Face: face})
		held := protocol.ItemInstance{}
		if inv := c.Inventory[protocol.WindowIDInventory]; c.HeldSlot < len(inv) {
			held = inv[c.HeldSlot]
		}
		c.itemUse = &protocol.UseItemTransactionData{
			ActionType: protocol.UseItemActionBreakBlock, TriggerType: protocol.TriggerTypePlayerInput,
			BlockPosition: pos, BlockFace: face, HotBarSlot: int32(c.HeldSlot), HeldItem: held,
			Position:         vec3(c.Pos[0], c.Pos[1]+eyeHeight, c.Pos[2]),
			BlockRuntimeID:   c.World.Block(int(pos[0]), int(pos[1]), int(pos[2])),
			ClientPrediction: protocol.ClientPredictionSuccess,
		}
	})
}

// breakBlock digs a block the way the survival client does: start, crack every tick for as
// long as the client's own timer says, then predict the break. hardness is the block's; the
// time is five times longer while the player is not on the ground, as in the real game.
func (c *Client) breakBlock(pos protocol.BlockPos, face int32, hardness float64) int {
	ticks := int(math.Ceil(hardness * 1.5 * 20))
	var ground bool
	c.State(func() { ground = c.OnGround })
	if !ground {
		ticks *= 5
	}
	c.QueueBlockAction(protocol.PlayerActionStartBreak, pos, face)
	c.Ticks(1)
	for i := 0; i < ticks; i++ {
		c.QueueBlockAction(protocol.PlayerActionCrackBreak, pos, face)
		c.Ticks(1)
	}
	c.predictBreak(pos, face)
	c.Ticks(1)
	c.QueueBlockAction(protocol.PlayerActionAbortBreak, pos, face)
	c.Ticks(1)
	return ticks
}

// selectSlot holds the item in a hotbar slot.
func (c *Client) selectSlot(slot int) {
	var held protocol.ItemInstance
	c.State(func() {
		if inv := c.Inventory[protocol.WindowIDInventory]; slot < len(inv) {
			held = inv[slot]
		}
		c.HeldSlot = slot
	})
	c.Send(&packet.MobEquipment{EntityRuntimeID: c.RuntimeID, NewItem: held, InventorySlot: byte(slot), HotBarSlot: byte(slot), WindowID: protocol.WindowIDInventory})
}

// placeBlock uses the held item on a block face, as a tap on that block does.
func (c *Client) placeBlock(on protocol.BlockPos, face int32, slot int) {
	var tx protocol.UseItemTransactionData
	c.State(func() {
		held := protocol.ItemInstance{}
		if inv := c.Inventory[protocol.WindowIDInventory]; slot < len(inv) {
			held = inv[slot]
		}
		tx = protocol.UseItemTransactionData{
			ActionType: protocol.UseItemActionClickBlock, TriggerType: protocol.TriggerTypePlayerInput,
			BlockPosition: on, BlockFace: face, HotBarSlot: int32(slot), HeldItem: held,
			Position:         vec3(c.Pos[0], c.Pos[1]+eyeHeight, c.Pos[2]),
			ClickedPosition:  vec3(0.5, 1, 0.5),
			BlockRuntimeID:   c.World.Block(int(on[0]), int(on[1]), int(on[2])),
			ClientPrediction: protocol.ClientPredictionSuccess,
		}
	})
	c.Send(&packet.InventoryTransaction{TransactionData: &tx})
}

func scenarioNames() string {
	var n []string
	for _, s := range scenarios {
		n = append(n, s.Name)
	}
	return strings.Join(n, ", ")
}
