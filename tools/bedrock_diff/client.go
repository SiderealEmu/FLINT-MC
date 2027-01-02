package main

import (
	"bytes"
	"context"
	"fmt"
	"log/slog"
	"math"
	"net"
	"reflect"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/df-mc/go-nethernet"
	"github.com/df-mc/go-nethernet/endpoint"
	"github.com/go-gl/mathgl/mgl32"
	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Rec is one packet as it crossed the wire, with the result of decoding it strictly.
type Rec struct {
	Seq        int
	Ms         int64
	FromServer bool
	ID         uint32
	Payload    []byte
	// Pk is the packet decoded with gophertunnel's codec (nil when the id is unknown or
	// decoding panicked before anything useful was read).
	Pk packet.Packet
	// Err is why the packet fails a strict decode ("" when it is fine).
	Err string
	// Canonical says that encoding the decoded packet again gives the same bytes.
	Canonical bool
	// Reencoded holds those other bytes for a small packet that is not canonical, so the
	// dump can show where the two part.
	Reencoded []byte
	Phase     string
}

// Ent is an entity the server has shown this client.
type Ent struct {
	RuntimeID  uint64
	UniqueID   int64
	Type       string
	Pos        mgl32.Vec3
	Yaw        float32
	Meta       protocol.EntityMetadata
	Attributes map[string]protocol.AttributeValue
	Moves      int
	// What it holds and wears: hand, other hand, helmet, chestplate, leggings, boots, body.
	Gear [7]protocol.ItemStack
}

// Controls are the buttons the scripted player is holding.
type Controls struct {
	Forward, Strafe float64
	Jump, Sneak     bool
	Sprint          bool
}

// Client is a scripted Bedrock player. It records every packet, keeps the state a real client
// keeps (own actor data, attributes, abilities, the world's blocks, inventory, entities) and
// moves like one: it runs the player physics itself from what the server told it and reports
// the result in PlayerAuthInput every tick, which is what server-authoritative movement
// expects.
type Client struct {
	Name   string
	Server string
	conn   *minecraft.Conn
	log    *slog.Logger

	mu      sync.Mutex
	recs    []Rec
	phase   string
	start   time.Time
	local   string
	shield  int32
	stopped bool
	pool    packet.Pool
	cpool   packet.Pool

	// What the server said about this player.
	RuntimeID   uint64
	UniqueID    int64
	GameMode    int32
	Meta        protocol.EntityMetadata
	Attributes  map[string]protocol.Attribute
	Abilities   *protocol.AbilityData
	Health      float32
	Dead        bool
	Dimension   int32
	Changes     int // how often it was sent to another dimension
	entering    *packet.ChangeDimension
	left        bool // the loading screen of `entering` has opened
	Corrections int
	Teleports   int
	Disconnect  string

	// Simulated movement (feet position).
	Pos, Vel    [3]float64
	OnGround    bool
	HorizColl   bool
	Yaw, Pitch  float32
	tick        uint64
	ctl         Controls
	wasJump     bool
	wasSprint   bool
	wasSneak    bool
	inputMode   uint32 // touch unless a script takes another
	interaction int32
	missedSwing bool // the next input says the player swung at nothing
	startUse    bool
	teleported  bool
	spawned     bool
	counted     bool // was told how many sleep, which comes with a server's first words

	// What the player rides (its runtime id, 0 for nothing).
	Riding uint64

	blockActions []protocol.PlayerBlockAction
	says         []int // flags for the next input
	itemUse      *protocol.UseItemTransactionData
	stackReq     *protocol.ItemStackRequest

	World     *World
	Ents      map[uint64]*Ent
	Rides     map[int64]int64 // who rides what, by unique id
	Inventory map[uint32][]protocol.ItemInstance
	HeldSlot  int
	Texts     []string
	Responses []protocol.ItemStackResponse
	Opened    []*packet.ContainerOpen
	closes    int
	asked     int32 // the number of the last request of `deed`
	still     bool  // does not walk or fall by itself
	Respawns  int

	// For `load`: what comes is counted, not looked at.
	raw atomic.Bool
	// For `watch`: only packets that could not be read are kept.
	forget               bool
	rawPackets, rawBytes atomic.Int64
	rawPacked            atomic.Int64        // the batches as they came, compressed
	rawMixes             map[string]int      // which kinds came together, and how often
	rawBatches           atomic.Int64        // how many they were
	packed               atomic.Int64        // those of all times, also before `raw`
	rawKinds             map[uint32][2]int64 // by packet id: how many, and their bytes

	closed chan struct{}
	// Closed when packets can be sent (some come before that).
	up   chan struct{}
	done sync.WaitGroup
}

const eyeHeight = 1.62

// Dial joins the server over NetherNet (the transport the real game uses since 1.26.60) and
// waits until the player has spawned.
func Dial(ctx context.Context, server, url, name string, log *slog.Logger) (*Client, error) {
	c := &Client{
		Name: name, Server: server, log: log, start: time.Now(), phase: "join",
		pool: packet.NewServerPool(), cpool: packet.NewClientPool(), Meta: protocol.NewEntityMetadata(),
		Attributes: map[string]protocol.Attribute{}, World: NewWorld(),
		Ents: map[uint64]*Ent{}, Rides: map[int64]int64{}, Inventory: map[uint32][]protocol.ItemInstance{},
		closed:    make(chan struct{}),
		up:        make(chan struct{}),
		inputMode: packet.InputModeTouch, interaction: packet.InteractionModelTouch,
	}
	// Flags start empty: the local player has no gravity or collision until told so.
	c.Meta = protocol.EntityMetadata{}
	d := minecraft.Dialer{
		IdentityData: login.IdentityData{
			DisplayName: name,
			Identity:    uuid.NewMD5(uuid.NameSpaceOID, []byte("flint-bedrock-diff:"+name)).String(),
		},
		ClientData: login.ClientData{
			DeviceOS:         protocol.DeviceIOS,
			DeviceModel:      "iPhone15,2",
			CurrentInputMode: 2,
			DefaultInputMode: 2,
			UIProfile:        1,
			LanguageCode:     "en_US",
		},
		ErrorLog:          log,
		PacketFunc:        c.onPacket,
		EnableClientCache: Keeps[name] != nil,
	}
	c.World.keep = Keeps[name]
	if Wardrobe != nil {
		Wardrobe(&d.ClientData, name)
	}
	dctx, cancel := context.WithTimeout(ctx, 60*time.Second)
	defer cancel()
	conn, err := d.DialContextNetwork(dctx, countingNet{minecraft.NetherNet{
		Signaling: endpoint.NewClient(),
		Dialer:    nethernet.Dialer{DisableTrickleICE: true},
	}, c}, url)
	if err != nil {
		return c, fmt.Errorf("%s: dial %s: %w", server, url, err)
	}
	c.conn = conn
	close(c.up)
	if err := conn.DoSpawnContext(dctx); err != nil {
		conn.Close()
		return c, fmt.Errorf("%s: spawn: %w", server, err)
	}
	c.mu.Lock()
	c.spawned = true
	c.mu.Unlock()
	// The game reports its loading screen opening and closing. Mojang's server ignores a
	// player's movement until the screen has closed.
	c.Send(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeStart})
	c.Send(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeEnd})
	c.done.Add(2)
	go c.drain()
	go c.tickLoop()
	return c, nil
}

// Close leaves the server.
// StopRecording ends the recording: what arrives while the script's clients leave one after
// the other is not part of the script.
func (c *Client) StopRecording() {
	c.mu.Lock()
	c.stopped = true
	c.mu.Unlock()
}

func (c *Client) Close() {
	select {
	case <-c.closed:
		return
	default:
	}
	close(c.closed)
	if c.conn != nil {
		c.conn.Close()
	}
	c.done.Wait()
}

// Phase names the part of the script that packets from now on belong to.
func (c *Client) Phase(name string) {
	c.mu.Lock()
	c.phase = name
	c.mu.Unlock()
}

// Records returns everything recorded so far.
func (c *Client) Records() []Rec {
	c.mu.Lock()
	defer c.mu.Unlock()
	return append([]Rec(nil), c.recs...)
}

// drain empties gophertunnel's packet queue; everything is handled in onPacket.
func (c *Client) drain() {
	defer c.done.Done()
	for {
		var err error
		if c.raw.Load() {
			_, err = c.conn.ReadBytes()
		} else {
			_, err = c.conn.ReadPacket()
		}
		if err != nil {
			c.mu.Lock()
			if c.Disconnect == "" {
				select {
				case <-c.closed:
				default:
					c.Disconnect = err.Error()
				}
			}
			c.mu.Unlock()
			return
		}
	}
}

// onPacket sees every packet in both directions, before gophertunnel handles it.
func (c *Client) onPacket(h packet.Header, payload []byte, src, dst net.Addr) {
	if c.raw.Load() {
		if src.String() != c.local {
			c.rawPackets.Add(1)
			c.rawBytes.Add(int64(len(payload)))
			c.mu.Lock()
			if c.rawKinds == nil {
				c.rawKinds = map[uint32][2]int64{}
			}
			k := c.rawKinds[h.PacketID]
			c.rawKinds[h.PacketID] = [2]int64{k[0] + 1, k[1] + int64(len(payload))}
			c.mu.Unlock()
		}
		if h.PacketID != packet.IDNetworkStackLatency && !LoadLists {
			return
		}
	}
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.local == "" {
		c.local = src.String() // the first packet is ours (RequestNetworkSettings)
	}
	if c.stopped {
		return
	}
	r := Rec{
		Seq: len(c.recs), Ms: time.Since(c.start).Milliseconds(), FromServer: src.String() != c.local,
		ID: h.PacketID, Payload: bytes.Clone(payload), Phase: c.phase,
	}
	if !c.spawned {
		r.Phase = "join" // everything up to the spawn is the join, whatever the script is at
	}
	if r.FromServer {
		r.Pk, r.Err, r.Canonical, r.Reencoded = strictDecode(c.pool, h, payload, c.shield)
		if r.Pk != nil {
			c.handle(r.Pk)
			if h := Huds[c.Name]; h != nil {
				h.take(c, r.Pk)
			}
		}
	} else if f, ok := c.cpool[h.PacketID]; ok {
		// Our own packets are decoded for the dumps only.
		pk := f()
		func() {
			defer func() { _ = recover() }()
			pk.Marshal(protocol.NewReader(bytes.NewBuffer(payload), c.shield, false))
			r.Pk = pk
		}()
	}
	if !c.forget || r.Err != "" {
		c.recs = append(c.recs, r)
	}
}

// strictDecode decodes a clientbound packet the way a client that tolerates nothing would:
// the id must be a packet this version sends to clients, decoding must not fail, and no bytes
// may be left over.
func strictDecode(pool packet.Pool, h packet.Header, payload []byte, shield int32) (pk packet.Packet, problem string, canonical bool, reencoded []byte) {
	f, ok := pool[h.PacketID]
	if !ok {
		return nil, fmt.Sprintf("packet id %d is not a packet servers send in protocol %d", h.PacketID, protocol.CurrentProtocol), false, nil
	}
	pk = f()
	buf := bytes.NewBuffer(payload)
	func() {
		defer func() {
			if e := recover(); e != nil {
				problem = fmt.Sprintf("decode failed: %v", e)
			}
		}()
		pk.Marshal(protocol.NewReader(buf, shield, false))
	}()
	if problem != "" {
		return pk, problem, false, nil
	}
	if buf.Len() != 0 {
		n := buf.Len()
		if n > 16 {
			n = 16
		}
		return pk, fmt.Sprintf("%d bytes left over after decoding (starting %x)", buf.Len(), buf.Bytes()[:n]), false, nil
	}
	out := bytes.NewBuffer(nil)
	func() {
		defer func() { _ = recover() }()
		pk.Marshal(protocol.NewWriter(out, shield))
	}()
	if bytes.Equal(out.Bytes(), payload) {
		return pk, "", true, nil
	}
	// The entries of an NBT compound have no order: the encoder writes them in whatever
	// order Go's map gives that time. Bytes of the same length that decode to the same
	// packet differ in such an order only, and are as standard as the encoder's own.
	if out.Len() == len(payload) {
		again := f()
		same := false
		func() {
			defer func() { _ = recover() }()
			again.Marshal(protocol.NewReader(bytes.NewBuffer(out.Bytes()), shield, false))
			same = reflect.DeepEqual(pk, again)
		}()
		if same {
			return pk, "", true, nil
		}
	}
	if len(payload) <= 8192 {
		reencoded = out.Bytes()
	}
	return pk, "", false, reencoded
}

// handle keeps the client's picture of the game up to date. Called with c.mu held.
func (c *Client) handle(p packet.Packet) {
	switch pk := p.(type) {
	case *packet.StartGame:
		c.RuntimeID, c.UniqueID, c.GameMode = pk.EntityRuntimeID, pk.EntityUniqueID, pk.PlayerGameMode
		if c.GameMode == 5 {
			c.GameMode = pk.WorldGameMode
		}
		c.Dimension = pk.Dimension
		c.Pos = [3]float64{float64(pk.PlayerPosition[0]), float64(pk.PlayerPosition[1]) - eyeHeight, float64(pk.PlayerPosition[2])}
		c.Yaw, c.Pitch = pk.Yaw, pk.Pitch
	case *packet.ItemRegistry:
		for _, it := range pk.Items {
			if it.Name == "minecraft:shield" {
				c.shield = int32(it.RuntimeID)
			}
		}
	case *packet.SetActorData:
		if pk.EntityRuntimeID == c.RuntimeID {
			for k, v := range pk.EntityMetadata {
				c.Meta[k] = v
			}
		} else if e := c.Ents[pk.EntityRuntimeID]; e != nil {
			for k, v := range pk.EntityMetadata {
				e.Meta[k] = v
			}
		}
	case *packet.SetActorLink:
		c.link(pk.EntityLink)
		if pk.EntityLink.RiderEntityUniqueID == c.UniqueID {
			c.Riding = 0
			if pk.EntityLink.Type != protocol.EntityLinkRemove {
				for id, e := range c.Ents {
					if e.UniqueID == pk.EntityLink.RiddenEntityUniqueID {
						c.Riding = id
					}
				}
			}
			c.Vel = [3]float64{}
		}
	case *packet.LevelEventGeneric:
		c.counted = c.counted || pk.EventID == packet.LevelEventSleepingPlayers
	case *packet.UpdateAttributes:
		if pk.EntityRuntimeID == c.RuntimeID {
			for _, a := range pk.Attributes {
				c.Attributes[a.Name] = a
				if a.Name == "minecraft:health" {
					c.Health = a.Value
					if a.Value <= 0 {
						c.Dead = true
					}
				}
			}
		} else if e := c.Ents[pk.EntityRuntimeID]; e != nil {
			for _, a := range pk.Attributes {
				e.Attributes[a.Name] = a.AttributeValue
			}
		}
	case *packet.UpdateAbilities:
		if pk.AbilityData.EntityUniqueID == c.UniqueID {
			d := pk.AbilityData
			c.Abilities = &d
		}
	case *packet.SetPlayerGameType:
		c.GameMode = pk.GameType
	case *packet.UpdatePlayerGameType:
		// Mojang's server announces a game mode change this way, to everyone.
		if pk.PlayerUniqueID == c.UniqueID {
			c.GameMode = pk.GameType
		}
	case *packet.SetHealth:
		c.Health = float32(pk.Health)
	case *packet.MovePlayer:
		if pk.EntityRuntimeID == c.RuntimeID {
			c.Pos = [3]float64{float64(pk.Position[0]), float64(pk.Position[1]) - eyeHeight, float64(pk.Position[2])}
			c.Vel = [3]float64{}
			c.Yaw, c.Pitch = pk.Yaw, pk.Pitch
			c.teleported = true
			// Getting off can put the player somewhere before the seat's link is cut, up to a
			// tick later: the seat holds it no longer.
			if pk.RiddenEntityRuntimeID == 0 {
				c.Riding = 0
			}
			if c.spawned {
				c.Teleports++
			}
		} else if e := c.Ents[pk.EntityRuntimeID]; e != nil {
			e.Pos = pk.Position
			e.Moves++
		}
	case *packet.CorrectPlayerMovePrediction:
		c.Pos = [3]float64{float64(pk.Position[0]), float64(pk.Position[1]) - eyeHeight, float64(pk.Position[2])}
		c.Vel = [3]float64{float64(pk.Delta[0]), float64(pk.Delta[1]), float64(pk.Delta[2])}
		c.OnGround = pk.OnGround
		c.Corrections++
	case *packet.SetActorMotion:
		if pk.EntityRuntimeID == c.RuntimeID {
			c.Vel = [3]float64{float64(pk.Velocity[0]), float64(pk.Velocity[1]), float64(pk.Velocity[2])}
		}
	case *packet.Respawn:
		if pk.State == packet.RespawnStateReadyToSpawn {
			// Where the server puts the player: at join (StartGame's height is a placeholder on
			// Mojang's server) and after a death.
			c.Dead = false
			c.Respawns++
			c.Pos = [3]float64{float64(pk.Position[0]), float64(pk.Position[1]) - eyeHeight, float64(pk.Position[2])}
			c.Vel = [3]float64{}
		}
	case *packet.ChangeDimension:
		c.Dimension = pk.Dimension
		c.World = NewWorld()
		if _, ok := pk.LoadingScreenID.Value(); ok {
			// The feet, unlike in the other packets. (A respawn on Mojang's server has a place
			// high up here instead and no loading screen; Respawn follows with the real one.)
			c.Pos = [3]float64{float64(pk.Position[0]), float64(pk.Position[1]), float64(pk.Position[2])}
		}
		c.Vel = [3]float64{}
		c.Changes++
		c.entering, c.left = pk, false
	case *packet.AddActor:
		e := &Ent{RuntimeID: pk.EntityRuntimeID, UniqueID: pk.EntityUniqueID, Type: pk.EntityType, Pos: pk.Position, Meta: protocol.EntityMetadata{}, Attributes: map[string]protocol.AttributeValue{}}
		for k, v := range pk.EntityMetadata {
			e.Meta[k] = v
		}
		for _, a := range pk.Attributes {
			e.Attributes[a.Name] = a
		}
		for _, l := range pk.EntityLinks {
			c.link(l)
		}
		c.Ents[pk.EntityRuntimeID] = e
	case *packet.AddPlayer:
		e := &Ent{RuntimeID: pk.EntityRuntimeID, UniqueID: pk.AbilityData.EntityUniqueID, Type: "minecraft:player", Pos: pk.Position, Meta: protocol.EntityMetadata{}, Attributes: map[string]protocol.AttributeValue{}}
		for k, v := range pk.EntityMetadata {
			e.Meta[k] = v
		}
		e.Gear[0] = pk.HeldItem.Stack
		c.Ents[pk.EntityRuntimeID] = e
	case *packet.AddItemActor:
		e := &Ent{RuntimeID: pk.EntityRuntimeID, UniqueID: pk.EntityUniqueID, Type: "minecraft:item", Pos: pk.Position, Meta: protocol.EntityMetadata{}, Attributes: map[string]protocol.AttributeValue{}}
		for k, v := range pk.EntityMetadata {
			e.Meta[k] = v
		}
		e.Gear[0] = pk.Item.Stack
		c.Ents[pk.EntityRuntimeID] = e
	case *packet.RemoveActor:
		for id, e := range c.Ents {
			if e.UniqueID == pk.EntityUniqueID {
				delete(c.Ents, id)
			}
		}
	case *packet.MoveActorAbsolute:
		if e := c.Ents[pk.EntityRuntimeID]; e != nil {
			e.Pos, e.Yaw = pk.Position, pk.Rotation[1]
			e.Moves++
		}
	case *packet.MoveActorDelta:
		if e := c.Ents[pk.EntityRuntimeID]; e != nil {
			if v, ok := pk.PositionX.Value(); ok {
				e.Pos[0] = v
			}
			if v, ok := pk.PositionY.Value(); ok {
				e.Pos[1] = v
			}
			if v, ok := pk.PositionZ.Value(); ok {
				e.Pos[2] = v
			}
			if v, ok := pk.RotationY.Value(); ok {
				e.Yaw = v
			}
			e.Moves++
		}
	case *packet.MobEquipment:
		if e := c.Ents[pk.EntityRuntimeID]; e != nil {
			at := 0
			if pk.WindowID == protocol.WindowIDOffHand {
				at = 1
			}
			e.Gear[at] = pk.NewItem.Stack
		}
	case *packet.MobArmourEquipment:
		if e := c.Ents[pk.EntityRuntimeID]; e != nil {
			for i, it := range []protocol.ItemInstance{pk.Helmet, pk.Chestplate, pk.Leggings, pk.Boots, pk.Body} {
				e.Gear[2+i] = it.Stack
			}
		}
	case *packet.BlockActorData:
		c.World.setActor(pk.NBTData)
	case *packet.InventoryContent:
		c.Inventory[pk.WindowID] = append([]protocol.ItemInstance(nil), pk.Content...)
	case *packet.InventorySlot:
		inv := c.Inventory[pk.WindowID]
		for len(inv) <= int(pk.Slot) {
			inv = append(inv, protocol.ItemInstance{})
		}
		inv[pk.Slot] = pk.NewItem
		c.Inventory[pk.WindowID] = inv
	case *packet.InventoryTransaction:
		// Mojang's server puts picked-up items into the inventory with a transaction.
		for _, a := range pk.Actions {
			if a.SourceType != protocol.InventoryActionSourceContainer {
				continue
			}
			wid, _ := a.WindowID.Value()
			inv := c.Inventory[uint32(wid)]
			for len(inv) <= int(a.InventorySlot) {
				inv = append(inv, protocol.ItemInstance{})
			}
			inv[a.InventorySlot] = a.NewItem
			c.Inventory[uint32(wid)] = inv
		}
	case *packet.PlayerHotBar:
		if pk.WindowID == 0 {
			c.HeldSlot = int(pk.SelectedHotBarSlot)
		}
	case *packet.LevelChunk:
		c.World.onLevelChunk(c, pk)
	case *packet.SubChunk:
		c.World.onSubChunk(c, pk)
	case *packet.ClientCacheMissResponse:
		c.World.onParts(c, pk)
	case *packet.NetworkChunkPublisherUpdate:
		c.World.middle, c.World.around = [2]int32{pk.Position[0] >> 4, pk.Position[2] >> 4}, int32(pk.Radius>>4)
	case *packet.UpdateBlock:
		if x, z := int(pk.Position[0]), int(pk.Position[2]); c.World.lacks(x, z) {
			c.World.problem("told of a block at %v while its land is not there yet", pk.Position)
		}
		if pk.Layer == 0 {
			c.World.Set(int(pk.Position[0]), int(pk.Position[1]), int(pk.Position[2]), pk.NewBlockRuntimeID)
		} else if pk.Layer == 1 {
			c.World.SetExtra(int(pk.Position[0]), int(pk.Position[1]), int(pk.Position[2]), pk.NewBlockRuntimeID)
		}
	case *packet.UpdateBlockSynced:
		if pk.Layer == 0 {
			c.World.Set(int(pk.Position[0]), int(pk.Position[1]), int(pk.Position[2]), pk.NewBlockRuntimeID)
		}
	case *packet.UpdateSubChunkBlocks:
		if x, z := int(pk.Position[0]), int(pk.Position[2]); c.World.lacks(x, z) {
			c.World.problem("told of blocks around %v while their land is not there yet", pk.Position)
		}
		for _, ch := range pk.Blocks {
			c.World.Set(int(ch.BlockPos[0]), int(ch.BlockPos[1]), int(ch.BlockPos[2]), ch.BlockRuntimeID)
		}
		for _, ch := range pk.Extra {
			c.World.SetExtra(int(ch.BlockPos[0]), int(ch.BlockPos[1]), int(ch.BlockPos[2]), ch.BlockRuntimeID)
		}
	case *packet.NetworkStackLatency:
		if pk.NeedsResponse {
			go func() {
				time.Sleep(slowGame(time.Since(c.start)))
				c.write(&packet.NetworkStackLatency{Timestamp: pk.Timestamp})
			}()
		}
	case *packet.Text:
		c.Texts = append(c.Texts, pk.Message+" "+strings.Join(pk.Parameters, " "))
	case *packet.ItemStackResponse:
		c.takeResponse(pk)
		c.Responses = append(c.Responses, pk.Responses...)
	case *packet.ContainerClose:
		c.closes++
	case *packet.ContainerOpen:
		c.Opened = append(c.Opened, pk)
	case *packet.Disconnect:
		c.Disconnect = "server: " + pk.Message
	}
}

// link keeps who rides what.
func (c *Client) link(l protocol.EntityLink) {
	if l.Type != protocol.EntityLinkRemove {
		c.Rides[l.RiderEntityUniqueID] = l.RiddenEntityUniqueID
	} else if c.Rides[l.RiderEntityUniqueID] == l.RiddenEntityUniqueID {
		delete(c.Rides, l.RiderEntityUniqueID)
	}
}

// write sends a packet (not holding c.mu: onPacket takes it for the outgoing copy).
func (c *Client) write(p packet.Packet) {
	if c.conn != nil {
		_ = c.conn.WritePacket(p)
	}
}

// Send sends a packet and flushes.
func (c *Client) Send(p packet.Packet) {
	c.write(p)
	_ = c.conn.Flush()
}

// Flag reports one of the player's own actor flags.
func (c *Client) Flag(i uint8) bool {
	key := uint32(protocol.EntityDataKeyFlags)
	if i >= 64 {
		key, i = protocol.EntityDataKeyFlagsTwo, i-64
	}
	v, _ := c.Meta[key].(int64)
	return v&(1<<i) != 0
}

func (c *Client) flying() bool {
	if c.Abilities == nil {
		return false
	}
	for _, l := range c.Abilities.Layers {
		if l.Abilities&protocol.AbilityFlying != 0 && l.Values&protocol.AbilityFlying != 0 {
			return true
		}
	}
	return false
}

func (c *Client) tickLoop() {
	defer c.done.Done()
	t := time.NewTicker(50 * time.Millisecond)
	defer t.Stop()
	for {
		select {
		case <-c.closed:
			return
		case <-t.C:
		}
		c.mu.Lock()
		reqs := c.World.requests(int(math.Floor(c.Pos[0])), int(math.Floor(c.Pos[1])), int(math.Floor(c.Pos[2])))
		pk := c.step()
		// The loading screen closes when there is ground to stand on.
		if ch := c.entering; ch != nil {
			_, screen := ch.LoadingScreenID.Value()
			if screen && !c.left {
				reqs = append(reqs, &packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeStart, LoadingScreenID: ch.LoadingScreenID})
			}
			c.left = true
			if c.World.Loaded(int(math.Floor(c.Pos[0])), int(math.Floor(c.Pos[2]))) {
				c.entering = nil
				if screen {
					reqs = append(reqs, &packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeEnd, LoadingScreenID: ch.LoadingScreenID})
				}
				reqs = append(reqs, &packet.PlayerAction{EntityRuntimeID: c.RuntimeID, ActionType: protocol.PlayerActionDimensionChangeDone})
			}
		}
		c.mu.Unlock()
		for _, r := range reqs {
			_ = c.conn.WritePacket(r)
		}
		if pk != nil {
			if err := c.conn.WritePacket(pk); err != nil {
				return
			}
			_ = c.conn.Flush()
		}
	}
}

// step advances the simulated player one tick and builds the PlayerAuthInput for it.
func (c *Client) step() packet.Packet {
	in := protocol.NewInputFlags(packet.InputFlagCount)
	in.Set(packet.InputFlagBlockBreakingDelayEnabled)
	jumpNow := false
	if v := c.Ents[c.Riding]; v != nil {
		// A rider sits where the vehicle and its seat are.
		seat, _ := c.Meta[protocol.EntityDataKeySeatOffset].(mgl32.Vec3)
		for i := range c.Pos {
			c.Pos[i] = float64(v.Pos[i] + seat[i])
		}
		c.Pos[1] -= eyeHeight
	} else if !c.still && !c.Dead && c.World.Loaded(int(math.Floor(c.Pos[0])), int(math.Floor(c.Pos[2]))) {
		jumpNow = c.physics()
	}
	if c.ctl.Forward > 0 {
		in.Set(packet.InputFlagUp)
	} else if c.ctl.Forward < 0 {
		in.Set(packet.InputFlagDown)
	}
	if c.ctl.Strafe > 0 {
		in.Set(packet.InputFlagLeft)
	} else if c.ctl.Strafe < 0 {
		in.Set(packet.InputFlagRight)
	}
	if c.ctl.Jump {
		in.Set(packet.InputFlagJumpDown)
		in.Set(packet.InputFlagJumping)
		in.Set(packet.InputFlagWantUp)
		in.Set(packet.InputFlagJumpCurrentRaw)
		if !c.wasJump {
			in.Set(packet.InputFlagJumpPressedRaw)
		}
	} else if c.wasJump {
		in.Set(packet.InputFlagJumpReleasedRaw)
	}
	c.wasJump = c.ctl.Jump
	if jumpNow {
		in.Set(packet.InputFlagStartJumping)
	}
	if c.ctl.Sneak {
		in.Set(packet.InputFlagSneaking)
		in.Set(packet.InputFlagSneakDown)
		in.Set(packet.InputFlagSneakCurrentRaw)
	}
	if c.ctl.Sprint {
		in.Set(packet.InputFlagSprintDown)
		in.Set(packet.InputFlagSprinting)
		if !c.wasSprint {
			in.Set(packet.InputFlagStartSprinting)
		}
	} else if c.wasSprint {
		in.Set(packet.InputFlagStopSprinting)
	}
	c.wasSprint = c.ctl.Sprint
	if c.ctl.Sneak && !c.wasSneak {
		in.Set(packet.InputFlagStartSneaking)
	} else if !c.ctl.Sneak && c.wasSneak {
		in.Set(packet.InputFlagStopSneaking)
	}
	c.wasSneak = c.ctl.Sneak
	if c.OnGround {
		in.Set(packet.InputFlagVerticalCollision)
	}
	if c.HorizColl {
		in.Set(packet.InputFlagHorizontalCollision)
	}
	if c.teleported {
		in.Set(packet.InputFlagHandledTeleport)
		c.teleported = false
	}
	pk := &packet.PlayerAuthInput{
		Pitch: c.Pitch, Yaw: c.Yaw, HeadYaw: c.Yaw,
		Position:         mgl32.Vec3{float32(c.Pos[0]), float32(c.Pos[1] + eyeHeight), float32(c.Pos[2])},
		MoveVector:       mgl32.Vec2{float32(c.ctl.Strafe), float32(c.ctl.Forward)},
		InputMode:        c.inputMode,
		PlayMode:         packet.PlayModeNormal,
		InteractionModel: c.interaction,
		InteractPitch:    c.Pitch, InteractYaw: c.Yaw,
		Tick:               c.tick,
		Delta:              mgl32.Vec3{float32(c.Vel[0]), float32(c.Vel[1]), float32(c.Vel[2])},
		AnalogueMoveVector: mgl32.Vec2{float32(c.ctl.Strafe), float32(c.ctl.Forward)},
		RawMoveVector:      mgl32.Vec2{float32(c.ctl.Strafe), float32(c.ctl.Forward)},
		CameraOrientation:  lookVector(c.Yaw, c.Pitch),
	}
	if len(c.blockActions) > 0 {
		in.Set(packet.InputFlagPerformBlockActions)
		pk.BlockActions = protocol.Option(c.blockActions)
		c.blockActions = nil
	}
	for _, f := range c.says {
		in.Set(f)
	}
	c.says = nil
	if c.startUse {
		in.Set(packet.InputFlagStartUsingItem)
		c.startUse = false
	}
	if c.missedSwing {
		in.Set(packet.InputFlagMissedSwing)
		c.missedSwing = false
	}
	if c.itemUse != nil {
		in.Set(packet.InputFlagPerformItemInteraction)
		pk.ItemInteractionData = protocol.Option(*c.itemUse)
		c.itemUse = nil
	}
	if c.stackReq != nil {
		in.Set(packet.InputFlagPerformItemStackRequest)
		pk.ItemStackRequest = protocol.Option(*c.stackReq)
		c.stackReq = nil
	}
	pk.InputData = in
	c.tick++
	return pk
}

func lookVector(yaw, pitch float32) mgl32.Vec3 {
	y, p := float64(yaw)*math.Pi/180, float64(pitch)*math.Pi/180
	return mgl32.Vec3{float32(-math.Sin(y) * math.Cos(p)), float32(-math.Sin(p)), float32(math.Cos(y) * math.Cos(p))}
}

// Ticks waits n client ticks.
func (c *Client) Ticks(n int) {
	c.mu.Lock()
	target := c.tick + uint64(n)
	c.mu.Unlock()
	for {
		time.Sleep(10 * time.Millisecond)
		c.mu.Lock()
		t, gone := c.tick, c.Disconnect != ""
		c.mu.Unlock()
		if t >= target || gone {
			return
		}
		select {
		case <-c.closed:
			return
		default:
		}
	}
}

// Tick is the client's tick count.
func (c *Client) Tick() uint64 {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.tick
}

// Hold sets the held buttons.
func (c *Client) Hold(ctl Controls) {
	c.mu.Lock()
	c.ctl = ctl
	c.mu.Unlock()
}

// Look turns the player.
func (c *Client) Look(yaw, pitch float32) {
	c.mu.Lock()
	c.Yaw, c.Pitch = yaw, pitch
	c.mu.Unlock()
}

// State runs f with the client's state locked.
func (c *Client) State(f func()) {
	c.mu.Lock()
	defer c.mu.Unlock()
	f()
}

// WaitFor polls cond (with the state locked) every tick, for at most ticks ticks.
func (c *Client) WaitFor(ticks int, cond func() bool) bool {
	for i := 0; i < ticks; i++ {
		c.mu.Lock()
		ok := cond()
		c.mu.Unlock()
		if ok {
			return true
		}
		c.Ticks(1)
	}
	return false
}

// QueueBlockAction adds a block action to the next PlayerAuthInput.
func (c *Client) QueueBlockAction(action int32, pos protocol.BlockPos, face int32) {
	c.mu.Lock()
	c.blockActions = append(c.blockActions, protocol.PlayerBlockAction{Action: action, BlockPos: pos, Face: face})
	c.mu.Unlock()
}

// QueueItemUse attaches an item interaction to the next PlayerAuthInput.
func (c *Client) QueueItemUse(d protocol.UseItemTransactionData) {
	c.mu.Lock()
	c.itemUse = &d
	c.mu.Unlock()
}

// takeResponse empties and recounts the inventory slots a request changed: the server names
// only their counts, as the game knows what it moved.
func (c *Client) takeResponse(pk *packet.ItemStackResponse) {
	inv := c.Inventory[protocol.WindowIDInventory]
	for _, r := range pk.Responses {
		if r.Status != protocol.ItemStackResponseStatusOK {
			continue
		}
		for _, info := range r.ContainerInfo {
			switch info.Container.ContainerID {
			case protocol.ContainerHotBar, protocol.ContainerInventory, protocol.ContainerCombinedHotBarAndInventory:
			default:
				continue
			}
			for _, s := range info.SlotInfo {
				if int(s.Slot) >= len(inv) || inv[s.Slot].Stack.NetworkID == 0 {
					continue
				}
				if s.Count == 0 {
					inv[s.Slot] = protocol.ItemInstance{}
				} else {
					inv[s.Slot].Stack.Count = uint16(s.Count)
				}
			}
		}
	}
}
