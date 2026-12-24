package main

// farfly: how full the view of a Bedrock player is who flies fast over land that nobody has seen
// yet. Joins, waits for the whole view (or as much of it as comes in WAIT seconds), flies east and
// looks four times a second at how much of the view is there, by how far to the side it is from
// where the player flies: a player who sees only what lies straight ahead shows as small numbers
// in the other columns.
//
//	nethernet_bot farfly raknet:HOST:19132 HOST:25575 [view, default 28] [blocks a second, default 40] [seconds, default 30] [wait, default 60] [z, default 0]
//
// The server is the one `far` needs, with a [far_terrain] view_distance of at least VIEW. Fly over
// new land each time: another Z, or a new world.

import (
	"context"
	"fmt"
	"math"
	"os"
	"strings"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// The view is looked at in slices so many degrees wide, from straight ahead to straight behind
// (left and right together).
const slice = 30

func farFly(url, rconAddr string, view, speed int32, seconds, wait time.Duration, z int32) error {
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	d := dialer()
	d.IdentityData.DisplayName = "FlyBot"
	d.ClientData = login.ClientData{DeviceOS: protocol.DeviceXBOX, DeviceModel: "Xbox", MemoryTier: 4, MaxViewDistance: int(view)}
	addr, ok := strings.CutPrefix(url, "raknet:")
	if !ok {
		return fmt.Errorf("farfly joins by raknet only")
	}
	conn, err := d.DialContext(ctx, "raknet", addr)
	if err != nil {
		return fmt.Errorf("dial: %w", err)
	}
	defer conn.Close()
	if err := conn.DoSpawn(); err != nil {
		return fmt.Errorf("spawn: %w", err)
	}
	const height = 160
	x := 8.0
	if _, err := rcon(rconAddr, fmt.Sprintf("tp FlyBot %d %d %d", int32(x), height, z)); err != nil {
		return fmt.Errorf("rcon: %w", err)
	}
	_ = conn.WritePacket(&packet.RequestChunkRadius{ChunkRadius: view, MaxChunkRadius: uint8(view)})
	have := map[protocol.ChunkPos]bool{}
	chunks, bytes := 0, 0
	center := func() protocol.ChunkPos { return protocol.ChunkPos{int32(math.Floor(x)) >> 4, z >> 4} }
	read := func(end time.Time) {
		for time.Now().Before(end) {
			_ = conn.SetReadDeadline(time.Now().Add(max(time.Until(end), 20*time.Millisecond)))
			pk, err := conn.ReadPacket()
			if err != nil {
				return
			}
			switch p := pk.(type) {
			case *packet.LevelChunk:
				have[p.Position] = true
				chunks++
				bytes += len(p.RawPayload)
			case *packet.NetworkChunkPublisherUpdate:
				c, r := protocol.ChunkPos{p.Position[0] >> 4, p.Position[2] >> 4}, int32(p.Radius>>4)+1
				for at := range have {
					if dx, dz := at[0]-c[0], at[1]-c[1]; dx*dx+dz*dz > r*r {
						delete(have, at)
					}
				}
			case *packet.NetworkStackLatency:
				if p.NeedsResponse {
					_ = conn.WritePacket(&packet.NetworkStackLatency{Timestamp: p.Timestamp})
				}
			}
		}
	}
	tick := uint64(0)
	input := func() {
		tick++
		_ = conn.WritePacket(&packet.PlayerAuthInput{
			Yaw: 270, HeadYaw: 270, InputData: protocol.NewInputFlags(packet.InputFlagCount), InputMode: packet.InputModeGamePad,
			InteractionModel: packet.InteractionModelCrosshair, Tick: tick, Position: mgl32.Vec3{float32(x), height + 1.62, float32(z)},
		})
		_ = conn.Flush()
	}
	full := circle(view)
	start := time.Now()
	for len(have) < full && time.Since(start) < wait {
		input()
		read(time.Now().Add(50 * time.Millisecond))
	}
	fmt.Printf("%d of %d chunks there after %.1f s; flying at %d blocks a second for %.0f s\n", len(have), full, time.Since(start).Seconds(), speed, seconds.Seconds())
	chunks, bytes = 0, 0

	// How many chunks of each slice there should be, how many there are, and how far one sees in it
	// to the first that is missing.
	type sums struct{ want, there, clear, looks float64 }
	look := func() []sums {
		c := center()
		out := make([]sums, 180/slice)
		clear := make([]float64, len(out))
		for i := range clear {
			clear[i] = float64(view)
		}
		for dz := -view; dz <= view; dz++ {
			for dx := -view; dx <= view; dx++ {
				if dx*dx+dz*dz > view*view || dx == 0 && dz == 0 {
					continue
				}
				off := math.Abs(math.Atan2(float64(dz), float64(dx))) * 180 / math.Pi
				i := min(int(off/slice), len(out)-1)
				out[i].want++
				if have[protocol.ChunkPos{c[0] + dx, c[1] + dz}] {
					out[i].there++
				} else {
					clear[i] = min(clear[i], math.Hypot(float64(dx), float64(dz)))
				}
			}
		}
		for i := range out {
			out[i].clear, out[i].looks = clear[i], 1
		}
		return out
	}
	show := func(label string, s []sums) {
		fmt.Printf("%8s", label)
		for _, s := range s {
			fmt.Printf("  %3.0f%% %4.1f", 100*s.there/s.want, s.clear/s.looks)
		}
		fmt.Println()
	}
	fmt.Print("  degrees")
	for i := 0; i < 180/slice; i++ {
		fmt.Printf("  %3d-%-3d  ", i*slice, (i+1)*slice)
	}
	fmt.Println("\n          (of the chunks there, and chunks to the first that is missing)")
	total := make([]sums, 180/slice)
	start = time.Now()
	ticks := int(seconds / (50 * time.Millisecond))
	from := x
	for t := 1; t <= ticks; t++ {
		x = from + float64(speed)*float64(t)/20
		input()
		read(start.Add(time.Duration(t) * 50 * time.Millisecond))
		if t%5 != 0 {
			continue
		}
		now := look()
		if t%100 == 0 {
			show(fmt.Sprintf("%d s", t/20), now)
		}
		// (The first third still lives on what was there before.)
		if t > ticks/3 {
			for i, n := range now {
				total[i].want += n.want
				total[i].there += n.there
				total[i].clear += n.clear
				total[i].looks++
			}
		}
	}
	show("mean", total)
	if os.Getenv("MAP") != "" {
		// The view from above at the end, the way the player flies up.
		for dx := view; dx >= -view; dx-- {
			for dz := -view; dz <= view; dz++ {
				c, sign := center(), " "
				if dx == 0 && dz == 0 {
					sign = "^"
				} else if have[protocol.ChunkPos{c[0] + dx, c[1] + dz}] {
					sign = "#"
				} else if dx*dx+dz*dz <= view*view {
					sign = "."
				}
				fmt.Print(sign)
			}
			fmt.Println()
		}
	}
	fmt.Printf("%.0f chunks a second came, %.1f KB each\n", float64(chunks)/seconds.Seconds(), float64(bytes)/1024/float64(max(chunks, 1)))
	return nil
}
