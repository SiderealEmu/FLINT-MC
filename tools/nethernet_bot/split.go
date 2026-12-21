// split: Bedrock split screen. A console with two to four local players keeps ONE
// connection; the extra players ("sub-clients") log in on it with SubClientLogin and every
// packet header then says which of them it belongs to.
//
//	nethernet_bot split <url> [players] [seconds]   players: 2-4 on the one connection
//	nethernet_bot split raknet:<host:port> ...      the same over RakNet
//
// The first player joins the usual way (gophertunnel); the others are scripted here, since
// no library plays a sub-client: login, StartGame, chunk radius, spawn, movement, chat,
// leaving and joining again. Every packet the server sends to any of them is decoded with
// gophertunnel's strict decoders.
//
// The header's two id fields are named after what Mojang's server does with them, which is
// the reverse of gophertunnel's names: bits 10-11 name the player a packet is FOR (the
// server's packets carry the sub-client there), bits 12-13 the player it is FROM (the
// client's packets carry the sub-client there). Bedrock Dedicated Server ignores a
// SubClientLogin that has its id in bits 10-11.
//
// SPLIT_SCENARIO picks another script than the default one:
//
//	refused   the server has split screen turned off: the sub-client's login is refused
//	          with the reason SubClientLoginDisabled and player 1 plays on
//	kick      wait for the server to kick the last sub-client (run `kick <name>` on its
//	          console meanwhile): only that player goes, and it can join again
//	samename  the sub-client logs in under player 1's own name and id (what a careless
//	          console or an offline guest may do): it must still be a player of its own
//	update    wait for a live update of the server (send it SIGHUP, or run `upgrade` on
//	          its console meanwhile): every player of the console carries on as the same
//	          entity with no new StartGame, and the rest of the script still works
//
// gophertunnel closes the whole connection on any Disconnect packet, also one addressed to a
// sub-client, so over NetherNet those are renamed before it sees them (subDisconnects). Over
// RakNet they are not: run `refused` and `kick` over NetherNet.
//
// SPLIT_NAME=<prefix> names the players <prefix>1..4 (default: Split<n>_<random>).
// SPLIT_TRACE=<file> writes one line per packet (time, direction, player, name, length).
// SPLIT_QUIET_SUBS=1 makes the sub-clients send nothing after their login (to see what a
// server sends unasked).
package main

import (
	"bytes"
	"compress/flate"
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"encoding/binary"
	"fmt"
	"io"
	"net"
	"os"
	"sort"
	"strconv"
	"strings"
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

// splitPlayer is one of the players sharing the connection (0 is the primary).
type splitPlayer struct {
	n          byte
	name       string
	loggedIn   bool // PlayStatus login success
	started    bool // StartGame
	spawned    bool // PlayStatus player spawn
	runtimeID  uint64
	pos        mgl32.Vec3
	tick       uint64
	walk       mgl32.Vec2 // the stick: {0, 1} walks forward (south, yaw 0)
	counts     map[string]int
	listed     map[string]bool   // names in PlayerList adds
	bodies     map[string]uint64 // AddPlayer: name -> runtime id
	unique     map[string]int64  // AddPlayer: name -> unique id
	adds       map[string]int    // AddPlayer packets per name
	removed    map[int64]bool    // RemoveActor unique ids
	moved      map[uint64]int    // movement packets seen per runtime id
	chat       []string          // "source: message"
	starts     int               // StartGame packets received
	loginAs    string            // the name its login asks for, when not `name`
	reason     int32             // the reason of the Disconnect packet it got
	disconnect string
	badDecode  []string
}

func newSplitPlayer(n byte, name string) *splitPlayer {
	return &splitPlayer{n: n, name: name, counts: map[string]int{}, listed: map[string]bool{}, bodies: map[string]uint64{}, unique: map[string]int64{}, adds: map[string]int{}, removed: map[int64]bool{}, moved: map[uint64]int{}}
}

type splitRaw struct {
	to      byte // the player the packet is for (bits 10-11)
	from    byte // bits 12-13: always 0 from a server
	id      uint32
	payload []byte
}

type splitSession struct {
	conn    *minecraft.Conn
	players []*splitPlayer
	pool    packet.Pool
	trace   *os.File
	start   time.Time
	in      chan splitRaw
	readErr chan error
	fails   []string
	quiet   bool
}

// idSubDisconnect is the unused packet id a sub-client's Disconnect is renamed to.
const idSubDisconnect = 0x3fe

// subDisconnects is the NetherNet connection with every Disconnect that is addressed to a
// sub-client renamed to idSubDisconnect, so that gophertunnel does not take it for player
// 1's and close the connection.
type subDisconnects struct {
	*nethernet.Conn
	batches int
}

func (c *subDisconnects) ReadPacket() ([]byte, error) {
	b, err := c.Conn.ReadPacket()
	if err != nil || len(b) == 0 {
		return b, err
	}
	if c.batches++; c.batches == 1 {
		return b, nil // NetworkSettings: compression starts after it
	}
	var batch []byte
	switch b[0] {
	case 0xff:
		batch = bytes.Clone(b[1:])
	case 0x00:
		if batch, err = io.ReadAll(flate.NewReader(bytes.NewReader(b[1:]))); err != nil {
			return b, nil
		}
	default:
		return b, nil
	}
	for off := 0; off < len(batch); {
		size, n := binary.Uvarint(batch[off:])
		if n <= 0 || off+n+int(size) > len(batch) {
			break
		}
		off += n
		if h, hn := binary.Uvarint(batch[off : off+int(size)]); hn == 2 && h&0x3ff == packet.IDDisconnect && h>>10&3 != 0 {
			h = h&^0x3ff | idSubDisconnect
			batch[off], batch[off+1] = byte(h)|0x80, byte(h>>7)
		}
		off += int(size)
	}
	return append([]byte{0xff}, batch...), nil
}

// splitNet is gophertunnel's NetherNet network with subDisconnects on every connection.
type splitNet struct{ minecraft.NetherNet }

func (n splitNet) DialContext(ctx context.Context, address string) (net.Conn, error) {
	return hideSubDisconnects(n.NetherNet.DialContext(ctx, address))
}

func (n splitNet) DialContextIdentity(ctx context.Context, address string, token string, key *ecdsa.PrivateKey) (net.Conn, error) {
	return hideSubDisconnects(n.NetherNet.DialContextIdentity(ctx, address, token, key))
}

func hideSubDisconnects(conn net.Conn, err error) (net.Conn, error) {
	if c, ok := conn.(*nethernet.Conn); ok && err == nil {
		return &subDisconnects{Conn: c}, nil
	}
	return conn, err
}

func splitHeader(id uint32, to, from byte) uint32 {
	return id | uint32(to)<<10 | uint32(from)<<12
}

// write sends a packet from player n (0 goes through gophertunnel as usual).
func (s *splitSession) write(n byte, pk packet.Packet) {
	if s.trace != nil {
		fmt.Fprintf(s.trace, "%6d C>S p%d %s\n", time.Since(s.start).Milliseconds(), n, strings.TrimPrefix(fmt.Sprintf("%T", pk), "*packet."))
	}
	if n == 0 {
		_ = s.conn.WritePacket(pk)
		return
	}
	var buf bytes.Buffer
	_ = protocol.WriteVaruint32(&buf, splitHeader(pk.ID(), 0, n))
	pk.Marshal(protocol.NewWriter(&buf, 0))
	_, _ = s.conn.Write(buf.Bytes())
}

func (s *splitSession) fail(format string, a ...any) {
	s.fails = append(s.fails, fmt.Sprintf(format, a...))
}

func (s *splitSession) check(ok bool, what string) {
	if ok {
		fmt.Println("  ok  ", what)
	} else {
		fmt.Println("  FAIL", what)
		s.fail("%s", what)
	}
}

// handle decodes one packet from the server and updates the player it is for.
func (s *splitSession) handle(r splitRaw) {
	if r.id == idSubDisconnect {
		r.id = packet.IDDisconnect
	}
	name := fmt.Sprintf("Unknown%d", r.id)
	var pk packet.Packet
	if f, ok := s.pool[r.id]; ok {
		pk = f()
		name = strings.TrimPrefix(fmt.Sprintf("%T", pk), "*packet.")
	}
	if s.trace != nil {
		fmt.Fprintf(s.trace, "%6d S>C p%d from%d %s %d\n", time.Since(s.start).Milliseconds(), r.to, r.from, name, len(r.payload))
	}
	if int(r.to) >= len(s.players) {
		s.fail("packet %s for player %d, who does not exist", name, r.to)
		return
	}
	p := s.players[r.to]
	p.counts[name]++
	if r.from != 0 && r.id != packet.IDAddPlayer {
		s.fail("packet %s for player %d has bits 12-13 set (%d)", name, r.to+1, r.from)
	}
	if pk == nil {
		return
	}
	buf := bytes.NewBuffer(r.payload)
	func() {
		defer func() {
			if e := recover(); e != nil {
				p.badDecode = append(p.badDecode, fmt.Sprintf("%s: %v", name, e))
			}
		}()
		pk.Marshal(protocol.NewReader(buf, 0, false))
		if buf.Len() != 0 {
			p.badDecode = append(p.badDecode, fmt.Sprintf("%s: %d unread bytes", name, buf.Len()))
		}
	}()
	switch pk := pk.(type) {
	case *packet.PlayStatus:
		switch pk.Status {
		case packet.PlayStatusLoginSuccess:
			p.loggedIn = true
		case packet.PlayStatusPlayerSpawn:
			p.spawned = true
			if p.n != 0 && !s.quiet {
				s.write(p.n, &packet.SetLocalPlayerAsInitialised{EntityRuntimeID: p.runtimeID})
			}
		default:
			p.disconnect = fmt.Sprintf("play status %d", pk.Status)
		}
	case *packet.StartGame:
		p.started = true
		p.starts++
		p.runtimeID = pk.EntityRuntimeID
		p.pos = groundPos(pk.PlayerPosition)
		if p.n != 0 && !s.quiet {
			s.write(p.n, &packet.RequestChunkRadius{ChunkRadius: 6, MaxChunkRadius: 6})
		}
	case *packet.PlayerList:
		for _, e := range pk.Entries {
			if e.ActionType == protocol.PlayerListActionAdd {
				p.listed[e.Username] = true
				// The list says which players are split-screen sub-clients.
				for _, q := range s.players {
					if q.name == e.Username && e.SubClient != (q.n != 0) {
						s.fail("player list entry of %s for player %d: sub-client flag is %v", e.Username, r.to+1, e.SubClient)
					}
				}
			}
		}
	case *packet.AddPlayer:
		p.bodies[pk.Username] = pk.EntityRuntimeID
		p.unique[pk.Username] = pk.AbilityData.EntityUniqueID
		p.adds[pk.Username]++
		delete(p.removed, pk.AbilityData.EntityUniqueID)
		// Mojang's server marks the body of a player of this same connection with that
		// player's id in bits 12-13 (the game must not take it for a stranger).
		for _, q := range s.players {
			if q.name == pk.Username && r.from != q.n {
				s.fail("AddPlayer of %s for player %d has %d in bits 12-13, expected %d", pk.Username, r.to+1, r.from, q.n)
			}
		}
	case *packet.RemoveActor:
		p.removed[pk.EntityUniqueID] = true
	case *packet.MovePlayer:
		if pk.EntityRuntimeID == p.runtimeID {
			p.pos = pk.Position
		} else {
			p.moved[pk.EntityRuntimeID]++
		}
	case *packet.MoveActorDelta:
		p.moved[pk.EntityRuntimeID]++
	case *packet.MoveActorAbsolute:
		p.moved[pk.EntityRuntimeID]++
	case *packet.Text:
		p.chat = append(p.chat, pk.SourceName+": "+pk.Message)
	case *packet.Disconnect:
		p.disconnect = fmt.Sprintf("disconnect reason %d %q", pk.Reason, pk.Message)
		p.reason = pk.Reason
	}
}

// updated waits for the server to be updated under the console's players (a new server
// process takes the game over; each player is shown the others again) and checks that
// all of them carried on.
func (s *splitSession) updated(wait time.Duration, heard func(p, from *splitPlayer) bool) {
	p0, subs := s.players[0], s.players[1:]
	type was struct {
		id     uint64
		starts int
		adds   map[string]int
		pos    mgl32.Vec3
	}
	before := map[*splitPlayer]was{}
	for _, p := range s.players {
		adds := map[string]int{}
		for k, v := range p.adds {
			adds[k] = v
		}
		before[p] = was{p.runtimeID, p.starts, adds, p.pos}
	}
	fmt.Println("waiting for the server to be updated")
	again := s.pump(wait, func() bool {
		for _, p := range s.players {
			for _, q := range s.players {
				if p != q && (p.adds[q.name] <= before[p].adds[q.name] || p.removed[p.unique[q.name]]) {
					return false
				}
			}
		}
		return true
	})
	s.check(again, "after the update every player is shown every other one again")
	// What the new process still has to say (and anything it should not).
	s.check(s.pump(time.Second, nil), "the connection stays up across the update")
	for _, p := range s.players {
		b := before[p]
		s.check(p.starts == b.starts && p.runtimeID == b.id, fmt.Sprintf("player %d carried on as the same entity, with no new StartGame", p.n+1))
		s.check(p.pos.Sub(b.pos).Len() < 0.5, fmt.Sprintf("player %d was not moved (%v, was %v)", p.n+1, p.pos, b.pos))
		for _, q := range s.players {
			s.check(p == q || (p.listed[q.name] && p.bodies[q.name] == q.runtimeID), fmt.Sprintf("player %d sees %s as the same entity", p.n+1, q.name))
		}
	}
	steps := map[uint64]int{}
	for _, p := range subs {
		steps[p.runtimeID] = p0.moved[p.runtimeID]
	}
	for step := 0; step < 20; step++ {
		for _, p := range subs {
			p.walk = mgl32.Vec2{0, 1}
			p.pos[2] += 0.2
		}
		s.pump(50*time.Millisecond, nil)
	}
	for _, p := range subs {
		p.walk = mgl32.Vec2{}
	}
	s.check(s.pump(5*time.Second, func() bool {
		for _, p := range subs {
			if p0.moved[p.runtimeID] <= steps[p.runtimeID] {
				return false
			}
		}
		return true
	}), "player 1 sees every sub-client walk after the update")
	for _, p := range s.players {
		p.chat = nil
	}
	for _, p := range subs {
		s.write(p.n, &packet.Text{TextType: packet.TextTypeChat, SourceName: p.name, Message: "hello from " + p.name})
	}
	s.check(s.pump(5*time.Second, func() bool {
		for _, p := range s.players {
			for _, q := range subs {
				if !heard(p, q) {
					return false
				}
			}
		}
		return true
	}), "every player hears every sub-client's chat after the update")
}

// pump handles packets and sends each spawned player's input every tick until `until`
// reports true or the time runs out. It returns false on a timeout or a lost connection.
func (s *splitSession) pump(d time.Duration, until func() bool) bool {
	deadline := time.After(d)
	tick := time.NewTicker(50 * time.Millisecond)
	defer tick.Stop()
	for {
		if until != nil && until() {
			return true
		}
		select {
		case r := <-s.in:
			s.handle(r)
		case err := <-s.readErr:
			s.fail("connection lost: %v", err)
			return false
		case <-tick.C:
			for _, p := range s.players {
				if !p.spawned || (p.n != 0 && s.quiet) {
					continue
				}
				p.tick++
				s.write(p.n, &packet.PlayerAuthInput{
					Position:           p.pos,
					MoveVector:         p.walk,
					AnalogueMoveVector: p.walk,
					RawMoveVector:      p.walk,
					CameraOrientation:  mgl32.Vec3{0, 0, 1},
					Delta:              mgl32.Vec3{0, 0, p.walk[1] * 0.2},
					InputData:          flags(p.walk[1] != 0),
					InputMode:          packet.InputModeGamePad,
					Tick:               p.tick,
				})
			}
			_ = s.conn.Flush()
		case <-deadline:
			return until == nil
		}
	}
}

// subLogin sends player n's SubClientLogin: its own identity and key, self-signed (the
// server must run in offline mode, as for every bot here).
func (s *splitSession) subLogin(p *splitPlayer) {
	key, _ := ecdsa.GenerateKey(elliptic.P384(), rand.Reader)
	cd := s.conn.ClientData()
	name := p.name
	if p.loginAs != "" {
		name = p.loginAs
	}
	cd.ThirdPartyName = name
	cd.SelfSignedID = uuid.New().String()
	cd.ClientRandomID = int64(1000 + int(p.n))
	// What consoles leave out of a sub-client's client data (Geyser's hardware reports).
	cd.ServerAddress = ""
	cd.GameVersion = ""
	id := login.IdentityData{DisplayName: name, Identity: uuid.New().String()}
	if p.loginAs != "" {
		id.Identity = s.conn.IdentityData().Identity
	}
	s.write(p.n, &packet.SubClientLogin{ConnectionRequest: login.EncodeOffline(id, cd, key, false)})
	_ = s.conn.Flush()
}

// groundPos: Mojang's server starts a player at height 32767 and leaves finding the ground
// to the game. SPLIT_GROUND_Y names the ground for that case (-60 in its flat world).
func groundPos(p mgl32.Vec3) mgl32.Vec3 {
	if p[1] > 30000 {
		if y, err := strconv.ParseFloat(os.Getenv("SPLIT_GROUND_Y"), 32); err == nil {
			p[1] = float32(y) + 1.62
		}
	}
	return p
}

func flags(forward bool) protocol.InputFlags {
	f := protocol.NewInputFlags(66)
	if forward {
		f.Set(packet.InputFlagUp)
	}
	return f
}

func split(url string, players int, stay time.Duration) error {
	if players < 2 || players > 4 {
		return fmt.Errorf("players must be 2 to 4")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 40*time.Second)
	defer cancel()
	s := &splitSession{pool: packet.NewServerPool(), start: time.Now(), in: make(chan splitRaw, 65536), readErr: make(chan error, 1), quiet: os.Getenv("SPLIT_QUIET_SUBS") != ""}
	if path := os.Getenv("SPLIT_TRACE"); path != "" {
		f, err := os.Create(path)
		if err != nil {
			return err
		}
		defer f.Close()
		s.trace = f
	}
	stamp := strconv.FormatInt(time.Now().UnixMilli()%100000, 10)
	scenario := os.Getenv("SPLIT_SCENARIO")
	for n := 0; n < players; n++ {
		name := fmt.Sprintf("Split%d_%s", n+1, stamp)
		if prefix := os.Getenv("SPLIT_NAME"); prefix != "" {
			name = fmt.Sprintf("%s%d", prefix, n+1)
		}
		s.players = append(s.players, newSplitPlayer(byte(n), name))
	}
	if scenario == "samename" {
		// The server is expected to name the extra players after the first: "Name(2)".
		for _, p := range s.players[1:] {
			p.loginAs = s.players[0].name
			p.name = fmt.Sprintf("%s(%d)", s.players[0].name, p.n+1)
		}
	}
	d := dialer()
	d.IdentityData = login.IdentityData{DisplayName: s.players[0].name}
	var conn *minecraft.Conn
	var err error
	if addr, ok := strings.CutPrefix(url, "raknet:"); ok {
		// Clients before 1.26.60 (and this bot, to cover Flint's other transport).
		conn, err = d.DialContext(ctx, "raknet", addr)
	} else {
		conn, err = d.DialContextNetwork(ctx, splitNet{minecraft.NetherNet{Signaling: wrap(endpoint.NewClient()), Dialer: nethernet.Dialer{DisableTrickleICE: true}}}, url)
	}
	if err != nil {
		return fmt.Errorf("dial: %w", err)
	}
	defer conn.Close()
	s.conn = conn
	if err := conn.DoSpawn(); err != nil {
		return fmt.Errorf("spawn: %w", err)
	}
	p0 := s.players[0]
	gd := conn.GameData()
	p0.loggedIn, p0.started, p0.spawned, p0.starts = true, true, true, 1
	p0.runtimeID, p0.pos = gd.EntityRuntimeID, groundPos(gd.PlayerPosition)
	fmt.Printf("player 1 (%s) spawned as entity %d in %v\n", p0.name, p0.runtimeID, time.Since(s.start).Round(time.Millisecond))

	go func() {
		for {
			b, err := conn.ReadBytes()
			if err != nil {
				s.readErr <- err
				return
			}
			buf := bytes.NewBuffer(b)
			var h uint32
			if err := protocol.Varuint32(buf, &h); err != nil {
				continue
			}
			s.in <- splitRaw{to: byte(h >> 10 & 3), from: byte(h >> 12 & 3), id: h & 0x3ff, payload: bytes.Clone(buf.Bytes())}
		}
	}()
	s.pump(500*time.Millisecond, nil)

	subs := s.players[1:]
	all := func(f func(p *splitPlayer) bool) func() bool {
		return func() bool {
			for _, p := range subs {
				if !f(p) {
					return false
				}
			}
			return true
		}
	}
	for _, p := range subs {
		s.subLogin(p)
	}
	fmt.Println("split screen logins:")
	if scenario == "refused" {
		s.check(s.pump(10*time.Second, all(func(p *splitPlayer) bool { return p.disconnect != "" })), "every sub-client's login is answered with a Disconnect")
		for _, p := range subs {
			s.check(p.reason == packet.DisconnectReasonSubClientLoginDisabled && !p.loggedIn && !p.started, fmt.Sprintf("player %d: reason SubClientLoginDisabled, no login success, no StartGame (%s)", p.n+1, p.disconnect))
			p.disconnect = ""
		}
		alive := func() int {
			return p0.counts["MoveActorAbsolute"] + p0.counts["MoveActorDelta"] + p0.counts["SetTime"] + p0.counts["LevelSoundEvent"] + p0.counts["NetworkChunkPublisherUpdate"] + p0.counts["SetActorMotion"]
		}
		before := alive()
		s.check(s.pump(3*time.Second, nil), "player 1's connection stays up")
		s.check(alive() > before, "player 1 keeps getting the game's packets")
		if len(s.fails) > 0 {
			return fmt.Errorf("%s", strings.Join(s.fails, "; "))
		}
		fmt.Println("PASS split (refused)")
		return nil
	}
	s.check(s.pump(10*time.Second, all(func(p *splitPlayer) bool { return p.loggedIn })), "every sub-client got PlayStatus login success")
	s.check(s.pump(10*time.Second, all(func(p *splitPlayer) bool { return p.started })), "every sub-client got its own StartGame")
	ids := map[uint64]bool{}
	for _, p := range s.players {
		ids[p.runtimeID] = true
	}
	s.check(len(ids) == players, fmt.Sprintf("the %d players are %d different entities", players, len(ids)))
	if s.quiet {
		s.pump(stay, nil)
	} else {
		s.check(s.pump(15*time.Second, all(func(p *splitPlayer) bool { return p.spawned })), "every sub-client got PlayStatus player spawn")
		s.check(s.pump(15*time.Second, all(func(p *splitPlayer) bool { return p.counts["LevelChunk"] > 0 })), "every sub-client got chunks of its own")
		// Everyone knows everyone: the list and the bodies.
		s.check(s.pump(10*time.Second, func() bool {
			for _, p := range s.players {
				for _, q := range s.players {
					if p != q && (!p.listed[q.name] || p.bodies[q.name] != q.runtimeID) {
						return false
					}
				}
			}
			return true
		}), "every player has every other one in its player list and sees their body")

		// Each sub-client walks: the others must see it move.
		for step := 0; step < 20; step++ {
			for _, p := range subs {
				p.walk = mgl32.Vec2{0, 1}
				p.pos[2] += 0.2
			}
			s.pump(50*time.Millisecond, nil)
		}
		for _, p := range subs {
			p.walk = mgl32.Vec2{}
		}
		s.check(s.pump(5*time.Second, func() bool {
			for _, p := range subs {
				if p0.moved[p.runtimeID] == 0 {
					return false
				}
			}
			return true
		}), "player 1 sees every sub-client walk")

		// Chat from each sub-client, under its own name, reaches every player.
		for _, p := range subs {
			s.write(p.n, &packet.Text{TextType: packet.TextTypeChat, SourceName: p.name, Message: "hello from " + p.name})
		}
		heard := func(p *splitPlayer, from *splitPlayer) bool {
			for _, c := range p.chat {
				if strings.Contains(c, "hello from "+from.name) && strings.Contains(c, from.name) {
					return true
				}
			}
			return false
		}
		s.check(s.pump(5*time.Second, func() bool {
			for _, p := range s.players {
				for _, q := range subs {
					if !heard(p, q) {
						return false
					}
				}
			}
			return true
		}), "every player hears every sub-client's chat")
		if scenario == "update" {
			s.updated(stay, heard)
		} else {
			s.pump(stay, nil)
		}

		// The last sub-client leaves (or is kicked): only that player goes.
		last := subs[len(subs)-1]
		gone := p0.unique[last.name]
		if scenario == "kick" {
			fmt.Printf("waiting for the server to kick %s\n", last.name)
			kicked := s.pump(20*time.Second, func() bool { return last.disconnect != "" })
			s.check(kicked, "the kicked sub-client gets a Disconnect of its own ("+last.disconnect+")")
			last.disconnect = ""
			for _, p := range s.players {
				s.check(p == last || p.disconnect == "", fmt.Sprintf("player %d was not disconnected", p.n+1))
			}
		} else {
			s.write(last.n, &packet.Disconnect{HideDisconnectionScreen: true})
		}
		s.check(s.pump(5*time.Second, func() bool { return p0.removed[gone] }), "a sub-client that leaves disappears for player 1")
		s.check(s.pump(1500*time.Millisecond, nil), "the connection stays up after a sub-client left")

		// And joins again in the same slot.
		loginAs := last.loginAs
		*last = *newSplitPlayer(last.n, last.name)
		last.loginAs = loginAs
		s.subLogin(last)
		s.check(s.pump(15*time.Second, func() bool { return last.spawned }), "the sub-client joins again in the same slot")
		s.check(s.pump(5*time.Second, func() bool {
			return p0.bodies[last.name] == last.runtimeID && last.runtimeID != 0 && !p0.removed[p0.unique[last.name]]
		}), "player 1 sees it again")
		s.pump(time.Second, nil)
	}

	if os.Getenv("SPLIT_DEBUG") != "" {
		for _, p := range s.players {
			fmt.Printf("  debug player %d: pos %v moved %v\n", p.n+1, p.pos, p.moved)
		}
	}
	fmt.Println("packets per player:")
	for _, p := range s.players {
		names := make([]string, 0, len(p.counts))
		for k := range p.counts {
			names = append(names, k)
		}
		sort.Strings(names)
		var b strings.Builder
		for _, k := range names {
			fmt.Fprintf(&b, " %s:%d", k, p.counts[k])
		}
		fmt.Printf("  player %d (%s, entity %d):%s\n", p.n+1, p.name, p.runtimeID, b.String())
		if p.disconnect != "" {
			s.fail("player %d: %s", p.n+1, p.disconnect)
		}
		for _, e := range p.badDecode {
			s.fail("player %d: packet does not decode: %s", p.n+1, e)
		}
	}
	if len(s.fails) > 0 {
		return fmt.Errorf("%s", strings.Join(s.fails, "; "))
	}
	fmt.Println("PASS split")
	return nil
}
