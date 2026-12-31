package main

// farwalk: what a Bedrock player who walks through a wide view is sent a second time. The game
// drops and draws a chunk anew when it is sent whole again, which looks like a flash from afar.
// Joins, waits for the whole view and walks east, on which way no chunk may come again. Then
// somebody else joins there, who gets the real chunks whole, and both must have the same blocks:
// at the surface as far as chunks are real, and in the ground near the player.
//
//	nethernet_bot farwalk raknet:HOST:19132 HOST:25575 [view, default 32] [blocks to walk, default 160] [blocks a second, default 10] [real distance, default 10] [height, default 100]
//
// The server is the one `far` needs, with a [far_terrain] view_distance of at least VIEW. It also
// needs plain_buried_rock = false: rock that nobody can see is sent as plain rock otherwise, to the
// second player more of it than to the first.

import (
	"bytes"
	"context"
	"encoding/binary"
	"fmt"
	"strings"
	"time"

	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// section holds the first block layer of a sub chunk; nil is all air.
type section = *[4096]uint32

// paletted reads a paletted storage in network form.
func paletted(buf *bytes.Buffer) (section, error) {
	h, err := buf.ReadByte()
	if err != nil {
		return nil, err
	}
	bits := int(h >> 1)
	var idx [4096]uint32
	size := int32(1)
	if bits > 0 {
		per := 32 / bits
		for i := 0; i < 4096; i += per {
			w := binary.LittleEndian.Uint32(buf.Next(4))
			for j := 0; j < per && i+j < 4096; j++ {
				idx[i+j] = w >> (j * bits) & (1<<bits - 1)
			}
		}
		if err := protocol.Varint32(buf, &size); err != nil {
			return nil, err
		}
	}
	pal := make([]uint32, size)
	for i := range pal {
		var v int32
		if err := protocol.Varint32(buf, &v); err != nil {
			return nil, err
		}
		pal[i] = uint32(v)
	}
	out := new([4096]uint32)
	for i, v := range idx {
		if int(v) >= len(pal) {
			return nil, fmt.Errorf("index %d outside a palette of %d", v, size)
		}
		out[i] = pal[v]
	}
	return out, nil
}

// sections reads the blocks of a LevelChunk.
func sections(pk *packet.LevelChunk) ([24]section, error) {
	var out [24]section
	buf := bytes.NewBuffer(pk.RawPayload)
	for i := uint32(0); i < pk.SubChunkCount; i++ {
		v, _ := buf.ReadByte()
		layers, _ := buf.ReadByte()
		if v == 9 {
			_, _ = buf.ReadByte()
		} else if v != 8 {
			return out, fmt.Errorf("sub chunk version %d", v)
		}
		for l := byte(0); l < layers; l++ {
			s, err := paletted(buf)
			if err != nil {
				return out, err
			}
			if l == 0 {
				out[i] = s
			}
		}
	}
	return out, nil
}

// walker is a player who keeps the blocks they are told of.
type walker struct {
	conn    *minecraft.Conn
	have    map[protocol.ChunkPos]*[24]section
	again   map[int32]int // whole chunks that came a second time, by distance
	center  protocol.ChunkPos
	chunks  int // LevelChunks
	updates int // blocks told of one by one
	most    int // of them, at most within 50 ms
	radii   int // changes of the view distance
	slice   time.Time
	inSlice int
	touched func(protocol.BlockPos) // called for each place in the ground that changes, if set
	bad     error
}

func joinWalk(url, name string, view int32) (*walker, error) {
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	d := dialer()
	d.IdentityData.DisplayName = name
	d.ClientData = login.ClientData{DeviceOS: protocol.DeviceWin10, DeviceModel: "PC", MemoryTier: 4, MaxViewDistance: int(view)}
	addr, ok := strings.CutPrefix(url, "raknet:")
	if !ok {
		return nil, fmt.Errorf("farwalk joins by raknet only")
	}
	conn, err := d.DialContext(ctx, "raknet", addr)
	if err != nil {
		return nil, fmt.Errorf("dial: %w", err)
	}
	if err := conn.DoSpawn(); err != nil {
		return nil, fmt.Errorf("spawn: %w", err)
	}
	return &walker{conn: conn, have: map[protocol.ChunkPos]*[24]section{}, again: map[int32]int{}}, nil
}

// put changes one block.
func (w *walker) put(p protocol.BlockPos, id uint32) {
	w.updates++
	if time.Since(w.slice) > 50*time.Millisecond {
		w.slice, w.inSlice = time.Now(), 0
	}
	w.inSlice++
	w.most = max(w.most, w.inSlice)
	c, y := w.have[protocol.ChunkPos{p[0] >> 4, p[2] >> 4}], p[1]+64
	if c == nil || y < 0 || y >= 384 {
		return
	}
	s := c[y>>4]
	if s == nil {
		s = new([4096]uint32)
		for i := range s {
			s[i] = airID
		}
		c[y>>4] = s
	}
	i := (p[0]&15)<<8 | (p[2]&15)<<4 | y&15
	if w.touched != nil && plain(s[i]) && !plain(id) {
		w.touched(p)
	}
	s[i] = id
}

func (w *walker) read(until func() bool, end time.Time) {
	for !until() && time.Now().Before(end) && w.bad == nil {
		_ = w.conn.SetReadDeadline(time.Now().Add(100 * time.Millisecond))
		pk, err := w.conn.ReadPacket()
		if err != nil {
			continue
		}
		switch p := pk.(type) {
		case *packet.LevelChunk:
			w.chunks++
			now, err := sections(p)
			if err != nil {
				w.bad = fmt.Errorf("chunk %v: %w", p.Position, err)
				return
			}
			if _, had := w.have[p.Position]; had {
				w.again[cheb(p.Position, w.center)]++
			}
			w.have[p.Position] = &now
		case *packet.NetworkChunkPublisherUpdate:
			// (The game forgets what is outside, and has to get it again.)
			c, r := protocol.ChunkPos{p.Position[0] >> 4, p.Position[2] >> 4}, int32(p.Radius>>4)+1
			for at := range w.have {
				if dx, dz := at[0]-c[0], at[1]-c[1]; dx*dx+dz*dz > r*r {
					delete(w.have, at)
				}
			}
		case *packet.ChunkRadiusUpdated:
			w.radii++
		case *packet.UpdateBlock:
			if p.Layer == 0 {
				w.put(p.Position, p.NewBlockRuntimeID)
			}
		case *packet.UpdateBlockSynced:
			// (One that begins to fall or lands.)
			if p.Layer == 0 {
				w.put(p.Position, p.NewBlockRuntimeID)
			}
		case *packet.UpdateSubChunkBlocks:
			for _, b := range p.Blocks {
				w.put(b.BlockPos, b.BlockRuntimeID)
			}
		case *packet.NetworkStackLatency:
			if p.NeedsResponse {
				_ = w.conn.WritePacket(&packet.NetworkStackLatency{Timestamp: p.Timestamp})
			}
		}
	}
}

func farWalk(url, rconAddr string, view, blocks, speed, real, height int32) error {
	w, err := joinWalk(url, "WalkBot", view)
	if err != nil {
		return err
	}
	defer w.conn.Close()
	pos := w.conn.GameData().PlayerPosition
	w.center = protocol.ChunkPos{int32(pos.X()) >> 4, int32(pos.Z()) >> 4}
	x, z := w.center[0]*16+8, w.center[1]*16+8
	tp := func(name string, x int32) error {
		_, err := rcon(rconAddr, fmt.Sprintf("tp %s %d %d %d", name, x, height, z))
		return err
	}
	if err := tp("WalkBot", x); err != nil {
		return fmt.Errorf("rcon: %w", err)
	}
	_ = w.conn.WritePacket(&packet.RequestChunkRadius{ChunkRadius: view, MaxChunkRadius: uint8(view)})
	never := func() bool { return false }
	w.read(func() bool { return len(w.have) >= circle(view) }, time.Now().Add(150*time.Second))
	w.read(never, time.Now().Add(3*time.Second))
	if len(w.have) < circle(view) {
		return fmt.Errorf("%d of %d chunks arrived (%v)", len(w.have), circle(view), w.bad)
	}
	fmt.Printf("%d chunks there; walking %d blocks at %d a second\n", len(w.have), blocks, speed)
	w.again, w.updates, w.most, w.chunks, w.radii = map[int32]int{}, 0, 0, 0, 0
	const step = 2
	start := time.Now()
	for i := int32(step); i <= blocks; i += step {
		if err := tp("WalkBot", x+i); err != nil {
			return fmt.Errorf("rcon: %w", err)
		}
		w.center[0] = (x + i) >> 4
		w.read(never, start.Add(time.Duration(i)*time.Second/time.Duration(speed)))
	}
	// (Who came fast gets most of the ground nearby only now.)
	w.read(never, time.Now().Add(time.Duration(8+blocks/100)*time.Second))
	if w.bad != nil {
		return w.bad
	}
	total := 0
	for _, n := range w.again {
		total += n
	}
	fmt.Printf("%d chunks came, %d of them again (by distance: %v); %d blocks were told of, at most %d in 50 ms; the view distance changed %d times\n", w.chunks, total, w.again, w.updates, w.most, w.radii)

	// Somebody who sees the same place for the first time. (Nothing grows or flows meanwhile.)
	if _, err := rcon(rconAddr, "tick freeze"); err != nil {
		return fmt.Errorf("rcon: %w", err)
	}
	defer func() { _, _ = rcon(rconAddr, "tick unfreeze") }()
	other, err := joinWalk(url, "NewBot", real)
	if err != nil {
		return err
	}
	defer other.conn.Close()
	if err := tp("NewBot", x+blocks); err != nil {
		return fmt.Errorf("rcon: %w", err)
	}
	quiet := time.Now().Add(6 * time.Second)
	go func() { other.read(never, quiet) }()
	w.read(never, quiet.Add(time.Second))
	at := func(c *[24]section, x, y, z int) uint32 {
		if s := c[y>>4]; s != nil {
			return s[x<<8|z<<4|y&15]
		}
		return airID
	}
	same, surface, near, deep := 0, 0, 0, 0
	py := int(height) + 64
	for p, now := range other.have {
		mine := w.have[p]
		if mine == nil || cheb(p, w.center) > real {
			continue
		}
		same++
		dx, dz := int(p[0]-w.center[0]), int(p[1]-w.center[1])
		for x := 0; x < 16; x++ {
			for z := 0; z < 16; z++ {
				top := 383
				for top > 0 && at(now, x, top, z) == airID && at(mine, x, top, z) == airID {
					top--
				}
				for y := 0; y <= top; y++ {
					if at(now, x, y, z) == at(mine, x, y, z) {
						continue
					}
					dy := y>>4 - py>>4
					if y == top {
						surface++
						if surface <= 20 {
							fmt.Printf("  at %d %d %d: %d here, %d there\n", p[0]*16+int32(x), y-64, p[1]*16+int32(z), at(mine, x, y, z), at(now, x, y, z))
						}
					} else if dx*dx+dy*dy+dz*dz <= 9 {
						near++
					} else {
						deep++
					}
				}
			}
		}
	}
	fmt.Printf("of %d real chunks, %d blocks at the surface are others than the ones a new player sees, %d in the ground nearby, and %d further down that are told of later\n", same, surface, near, deep)
	if same < circle(real)*9/10 {
		return fmt.Errorf("only %d chunks to compare", same)
	}
	if total > 0 || surface > 0 || near > 0 {
		return fmt.Errorf("%d chunks came again, %d blocks at the surface and %d nearby are wrong", total, surface, near)
	}
	fmt.Println("PASS farwalk")
	return nil
}

// airID is what Bedrock calls air in chunks and block updates.
var airID = uint32(0xdbf44120)

// plain: the block is one of those (stone, deepslate) that are in the place of all that is hidden
// in chunks shown from afar.
func plain(id uint32) bool { return id == 0x80310e21 || id == 0x3b4268e2 }
