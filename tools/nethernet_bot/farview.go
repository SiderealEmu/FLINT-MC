package main

// farview: how long a whole Bedrock view takes to arrive, and what it weighs. Joins, asks for
// VIEW chunks (up to 96, as the game on a PC can), and waits for all of them. Then a tower is
// built most of the way to the edge of the view, in chunks nobody is near, and each of its
// blocks has to be told of.
//
//	nethernet_bot farview raknet:HOST:19132 HOST:25575 [view, default 96] [seconds to wait, default 120]
//
// The server is the one `far` needs, with a [far_terrain] view_distance of at least VIEW.

import (
	"context"
	"fmt"
	"strings"
	"time"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func farView(url, rconAddr string, view int32, most time.Duration) error {
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	d := dialer()
	d.IdentityData.DisplayName = "ViewBot"
	d.ClientData = login.ClientData{DeviceOS: protocol.DeviceWin10, DeviceModel: "PC", MemoryTier: 4, MaxViewDistance: int(view)}
	addr, ok := strings.CutPrefix(url, "raknet:")
	if !ok {
		return fmt.Errorf("farview joins by raknet only")
	}
	conn, err := d.DialContext(ctx, "raknet", addr)
	if err != nil {
		return fmt.Errorf("dial: %w", err)
	}
	defer conn.Close()
	if err := conn.DoSpawn(); err != nil {
		return fmt.Errorf("spawn: %w", err)
	}
	pos := conn.GameData().PlayerPosition
	center := protocol.ChunkPos{int32(pos.X()) >> 4, int32(pos.Z()) >> 4}
	at := func(c protocol.ChunkPos) (int32, int32) { return c[0]*16 + 8, c[1]*16 + 8 }
	x, z := at(center)
	if _, err := rcon(rconAddr, fmt.Sprintf("tp ViewBot %d 200 %d", x, z)); err != nil {
		return fmt.Errorf("rcon: %w", err)
	}
	_ = conn.WritePacket(&packet.RequestChunkRadius{ChunkRadius: view, MaxChunkRadius: uint8(view)})
	start := time.Now()
	sizes := map[protocol.ChunkPos]int{}
	bytes, given := 0, int32(0)
	told := map[protocol.BlockPos]bool{}
	last := map[protocol.BlockPos]uint32{}
	in := func(p protocol.ChunkPos) bool {
		dx, dz := p[0]-center[0], p[1]-center[1]
		return dx*dx+dz*dz <= view*view
	}
	have, next := 0, 0
	read := func(until func() bool, end time.Time) {
		for !until() && time.Now().Before(end) {
			_ = conn.SetReadDeadline(time.Now().Add(time.Second))
			pk, err := conn.ReadPacket()
			if err != nil {
				continue
			}
			switch p := pk.(type) {
			case *packet.LevelChunk:
				if _, had := sizes[p.Position]; !had && in(p.Position) {
					have++
				}
				sizes[p.Position] = len(p.RawPayload)
				bytes += len(p.RawPayload)
				if q := have * 4 / circle(view); q > next {
					next = q
					fmt.Printf("  %d%% after %.1f s\n", q*25, time.Since(start).Seconds())
				}
			case *packet.ChunkRadiusUpdated:
				given = p.ChunkRadius
			case *packet.UpdateBlock:
				told[p.Position] = true
				if p.Layer == 0 {
					last[p.Position] = p.NewBlockRuntimeID
				}
			case *packet.NetworkStackLatency:
				if p.NeedsResponse {
					_ = conn.WritePacket(&packet.NetworkStackLatency{Timestamp: p.Timestamp})
				}
			}
		}
	}
	read(func() bool { return have >= circle(view) }, start.Add(most))
	fmt.Printf("%d of %d chunks after %.1f s, %.1f MB before compression (%d bytes a chunk)\n", have, circle(view), time.Since(start).Seconds(), float64(bytes)/1e6, bytes/max(len(sizes), 1))
	if given != view || have < circle(view) {
		return fmt.Errorf("asked for %d chunks, was given %d, and %d of %d arrived", view, given, have, circle(view))
	}

	// The tower.
	tx, tz := at(protocol.ChunkPos{center[0] + view*3/4, center[1]})
	for _, c := range []string{fmt.Sprintf("forceload add %d %d", tx, tz), "", fmt.Sprintf("fill %d 200 %d %d 260 %d gold_block", tx, tz, tx, tz)} {
		if c == "" {
			read(func() bool { return false }, time.Now().Add(5*time.Second))
			continue
		}
		out, err := rcon(rconAddr, c)
		if err != nil {
			return fmt.Errorf("rcon: %w", err)
		}
		fmt.Printf("  %s: %s\n", c, out)
	}
	count := func() (n int) {
		for y := int32(200); y <= 260; y++ {
			if told[protocol.BlockPos{tx, y, tz}] {
				n++
			}
		}
		return n
	}
	defer func() { _, _ = rcon(rconAddr, fmt.Sprintf("forceload remove %d %d", tx, tz)) }()
	read(func() bool { return count() == 61 }, time.Now().Add(10*time.Second))
	if n := count(); n != 61 {
		return fmt.Errorf("%d of the 61 blocks of a tower %d chunks away arrived", n, view*3/4)
	}
	fmt.Printf("PASS farview: a tower built %d chunks away arrived\n", view*3/4)

	// A plugin's moving structure there: entities at that distance are not sent, so it is shown as
	// blocks, which go when it goes.
	const long = 5
	parts := ""
	for x := 0; x < long; x++ {
		parts += fmt.Sprintf("{at:[I;%d,0,0],block:\"minecraft:diamond_block\"},", x)
	}
	here := func(ok func(id uint32, had bool) bool) func() bool {
		return func() bool {
			for x := int32(0); x < long; x++ {
				id, had := last[protocol.BlockPos{tx + x, 280, tz}]
				if !ok(id, had) {
					return false
				}
			}
			return true
		}
	}
	summon := fmt.Sprintf("summon block_display %.1f 280.5 %.1f {Tags:[\"farview\"],\"flint:structure\":{blocks:[%s]}}", float64(tx)+0.5, float64(tz)+0.5, parts[:len(parts)-1])
	if out, err := rcon(rconAddr, summon); err != nil {
		return fmt.Errorf("rcon: %w", err)
	} else {
		fmt.Printf("  %s\n", out)
	}
	shown := here(func(_ uint32, had bool) bool { return had })
	read(shown, time.Now().Add(10*time.Second))
	if !shown() {
		return fmt.Errorf("a moving structure %d chunks away was not shown", view*3/4)
	}
	diamond := last[protocol.BlockPos{tx, 280, tz}]
	_, _ = rcon(rconAddr, "kill @e[type=block_display,tag=farview]")
	gone := here(func(id uint32, _ bool) bool { return id != diamond })
	read(gone, time.Now().Add(10*time.Second))
	if !gone() {
		return fmt.Errorf("the blocks of a moving structure stayed when it was gone")
	}
	fmt.Printf("PASS farview: a moving structure %d chunks away was shown as blocks, and went\n", view*3/4)
	return nil
}
