package main

// far: far terrain (src/world/far.rs) on Bedrock. Joins as a console that asks for 16
// chunks and checks that the whole view arrives, each chunk once, that the chunks past
// the real distance are surface chunks (smaller packets), and that after a teleport no
// chunk is sent twice: of those that come within the real distance only the blocks that are
// others than in the surface chunk are told of (farwalk compares them all).
//
//	nethernet_bot far http://HOST:19132 HOST:25575 [real distance, default 4] [view, default 16]
//	nethernet_bot far raknet:HOST:19132 HOST:25575 ...
//
// The server: offline mode, level_type "normal", creative, RCON enabled with password
// "test", and
//
//	[far_terrain]
//	enabled = true
//	real_distance = 4
//	view_distance = 16

import (
	"context"
	"encoding/binary"
	"fmt"
	"io"
	"net"
	"sort"
	"strings"
	"time"

	"github.com/df-mc/go-nethernet"
	"github.com/df-mc/go-nethernet/endpoint"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// rcon runs one console command over RCON (password "test").
func rcon(addr, cmd string) (string, error) {
	c, err := net.DialTimeout("tcp", addr, 3*time.Second)
	if err != nil {
		return "", err
	}
	defer c.Close()
	_ = c.SetDeadline(time.Now().Add(5 * time.Second))
	send := func(id, kind int32, body string) error {
		b := make([]byte, 12, 14+len(body))
		binary.LittleEndian.PutUint32(b[0:], uint32(10+len(body)))
		binary.LittleEndian.PutUint32(b[4:], uint32(id))
		binary.LittleEndian.PutUint32(b[8:], uint32(kind))
		b = append(b, body...)
		b = append(b, 0, 0)
		_, err := c.Write(b)
		return err
	}
	read := func() (string, error) {
		var n [4]byte
		if _, err := io.ReadFull(c, n[:]); err != nil {
			return "", err
		}
		b := make([]byte, binary.LittleEndian.Uint32(n[:]))
		if _, err := io.ReadFull(c, b); err != nil {
			return "", err
		}
		if len(b) < 10 {
			return "", fmt.Errorf("short RCON answer")
		}
		return string(b[8 : len(b)-2]), nil
	}
	if err := send(1, 3, "test"); err != nil {
		return "", err
	}
	if _, err := read(); err != nil {
		return "", err
	}
	if err := send(2, 2, cmd); err != nil {
		return "", err
	}
	return read()
}

func cheb(a, b protocol.ChunkPos) int32 {
	dx, dz := a[0]-b[0], a[1]-b[1]
	if dx < 0 {
		dx = -dx
	}
	if dz < 0 {
		dz = -dz
	}
	if dx > dz {
		return dx
	}
	return dz
}

func median(v []int) int {
	if len(v) == 0 {
		return 0
	}
	s := append([]int(nil), v...)
	sort.Ints(s)
	return s[len(s)/2]
}

func far(url, rconAddr string, real, view int32) error {
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	d := dialer()
	d.IdentityData.DisplayName = "FarBot"
	d.ClientData = login.ClientData{DeviceOS: protocol.DeviceXBOX, DeviceModel: "Xbox Series X", MemoryTier: 4, MaxViewDistance: 64}
	var conn *minecraft.Conn
	var err error
	if addr, ok := strings.CutPrefix(url, "raknet:"); ok {
		conn, err = d.DialContext(ctx, "raknet", addr)
	} else {
		conn, err = d.DialContextNetwork(ctx, minecraft.NetherNet{Signaling: wrap(endpoint.NewClient()), Dialer: nethernet.Dialer{DisableTrickleICE: true}}, url)
	}
	if err != nil {
		return fmt.Errorf("dial: %w", err)
	}
	defer conn.Close()
	if err := conn.DoSpawn(); err != nil {
		return fmt.Errorf("spawn: %w", err)
	}
	failed := 0
	check := func(ok bool, format string, a ...any) {
		word := "PASS"
		if !ok {
			word = "FAIL"
			failed++
		}
		fmt.Printf("%s %s\n", word, fmt.Sprintf(format, a...))
	}
	// The bot always asks for 16 chunks (gophertunnel's client).
	want := view
	if want > 16 {
		want = 16
	}
	check(int32(conn.ChunkRadius()) == want, "view distance %d (want %d: past the real distance the server shows surface chunks)", conn.ChunkRadius(), want)

	// Every LevelChunk since spawning: its size each time it came.
	sizes := map[protocol.ChunkPos][]int{}
	// How many blocks of each chunk were told of by themselves.
	told := map[protocol.ChunkPos]int{}
	listen := func(quiet time.Duration, most time.Duration) {
		end := time.Now().Add(most)
		last := time.Now()
		for time.Now().Before(end) && time.Since(last) < quiet {
			_ = conn.SetReadDeadline(time.Now().Add(200 * time.Millisecond))
			pk, err := conn.ReadPacket()
			if err != nil {
				continue
			}
			switch p := pk.(type) {
			case *packet.LevelChunk:
				sizes[p.Position] = append(sizes[p.Position], len(p.RawPayload))
				last = time.Now()
			case *packet.UpdateBlock:
				told[protocol.ChunkPos{p.Position[0] >> 4, p.Position[2] >> 4}]++
			case *packet.UpdateSubChunkBlocks:
				for _, b := range p.Blocks {
					told[protocol.ChunkPos{b.BlockPos[0] >> 4, b.BlockPos[2] >> 4}]++
				}
			case *packet.NetworkStackLatency:
				if p.NeedsResponse {
					_ = conn.WritePacket(&packet.NetworkStackLatency{Timestamp: p.Timestamp})
				}
			}
		}
	}
	pos := conn.GameData().PlayerPosition
	floor := func(v float32) int32 {
		n := int32(v)
		if float32(n) > v {
			n--
		}
		return n
	}
	center := protocol.ChunkPos{floor(pos.X()) >> 4, floor(pos.Z()) >> 4}
	// New players are scattered around the spawn point: stand where the test expects.
	x, z := float64(center[0]*16+8), float64(center[1]*16+8)
	if out, err := rcon(rconAddr, fmt.Sprintf("tp FarBot %.1f 200 %.1f", x, z)); err != nil {
		return fmt.Errorf("rcon: %w (%s)", err, out)
	}
	start := time.Now()
	listen(4*time.Second, 40*time.Second)
	took := time.Since(start) - 4*time.Second

	inView := 0
	twice := 0
	var near, farSizes []int
	for p, s := range sizes {
		dx, dz := p[0]-center[0], p[1]-center[1]
		if dx*dx+dz*dz <= want*want {
			inView++
		}
		if len(s) > 1 {
			twice++
		}
		if cheb(p, center) <= real {
			near = append(near, s[0])
		} else {
			farSizes = append(farSizes, s[0])
		}
	}
	check(inView >= circle(want), "%d of the %d chunks of view distance %d arrived (%.1f s after the first)", inView, circle(want), want, took.Seconds())
	check(twice == 0, "no chunk was sent twice (%d were)", twice)
	check(int32(len(near)) == (2*real+1)*(2*real+1), "%d chunks within the real distance %d", len(near), real)
	mn, mf := median(near), median(farSizes)
	check(len(farSizes) > 0 && mf*10 < mn*8, "surface chunks are smaller: median %d bytes against %d for real chunks", mf, mn)

	// Five chunks east: nothing comes twice, and of the surface chunks that are now within the
	// real distance the blocks are told of that can be seen and are others than in the real ones.
	before := map[protocol.ChunkPos]bool{}
	for p := range sizes {
		before[p] = true
	}
	moved := protocol.ChunkPos{center[0] + 5, center[1]}
	told = map[protocol.ChunkPos]int{}
	if _, err := rcon(rconAddr, fmt.Sprintf("tp FarBot %.1f 200 %.1f", x+80, z)); err != nil {
		return fmt.Errorf("rcon: %w", err)
	}
	listen(4*time.Second, 40*time.Second)
	again, came, changed, blocks := 0, 0, 0, 0
	for p, s := range sizes {
		if len(s) > 1 {
			again++
		}
		if before[p] && cheb(p, center) > real && cheb(p, moved) <= real {
			came++
			blocks += told[p]
			if told[p] > 0 {
				changed++
			}
		}
	}
	check(again == 0, "after moving 5 chunks no chunk was sent again (%d were)", again)
	check(came == 45 && changed > 0, "of the %d surface chunks that came within the real distance (want 45), %d have other blocks: %d were told of", came, changed, blocks)
	newView := 0
	for p := range sizes {
		dx, dz := p[0]-moved[0], p[1]-moved[1]
		if dx*dx+dz*dz <= want*want {
			newView++
		}
	}
	check(newView >= circle(want), "%d of the %d chunks around the new position are there", newView, circle(want))
	if failed > 0 {
		return fmt.Errorf("%d checks failed", failed)
	}
	fmt.Println("PASS far")
	return nil
}
