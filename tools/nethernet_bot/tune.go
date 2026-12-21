package main

// tune: device-aware tuning (src/net/tune.rs). Joins as different devices and checks the
// view distance each gets, that the chunks of that view arrive, and that the server's
// latency probe (NetworkStackLatency) comes and can be answered.
//
//	nethernet_bot tune http://HOST:19132 [server view distance, default 12]
//
// The server must run a flat world in offline mode with the default [tuning] settings
// (weak devices 6, mid-range 10).

import (
	"context"
	"fmt"
	"strconv"
	"time"

	"github.com/df-mc/go-nethernet"
	"github.com/df-mc/go-nethernet/endpoint"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

type tuneCase struct {
	name string
	data login.ClientData
	// want is the view distance expected when the server's is serverView.
	want func(serverView int32) int32
	// ask, when set, is a second request made after spawning, and the answer expected.
	ask     int32
	wantAsk func(serverView int32) int32
}

func tune(url string, serverView int32) error {
	min32 := func(a, b int32) int32 {
		if a < b {
			return a
		}
		return b
	}
	// The bot always asks for 16 chunks first (gophertunnel's client).
	cases := []tuneCase{
		{name: "Xbox, lots of memory", data: login.ClientData{DeviceOS: protocol.DeviceXBOX, DeviceModel: "Xbox Series X", MemoryTier: 4, MaxViewDistance: 64},
			want: func(v int32) int32 { return min32(16, v) }},
		{name: "Xbox, memory not measured", data: login.ClientData{DeviceOS: protocol.DeviceXBOX, DeviceModel: "Xbox One", MemoryTier: 0},
			want: func(v int32) int32 { return min32(16, v) }},
		{name: "old Android phone", data: login.ClientData{DeviceOS: protocol.DeviceAndroid, DeviceModel: "SM-J320", MemoryTier: 1, UIProfile: 1},
			want: func(v int32) int32 { return min32(6, v) }, ask: 4, wantAsk: func(v int32) int32 { return 4 }},
		{name: "mid-range iPhone", data: login.ClientData{DeviceOS: protocol.DeviceIOS, DeviceModel: "iPhone12,1", MemoryTier: 2, UIProfile: 1},
			want: func(v int32) int32 { return min32(10, v) }, ask: 64, wantAsk: func(v int32) int32 { return min32(10, v) }},
		{name: "new iPhone", data: login.ClientData{DeviceOS: protocol.DeviceIOS, DeviceModel: "iPhone18,3", MemoryTier: 3, UIProfile: 1},
			want: func(v int32) int32 { return min32(16, v) }},
		{name: "PC that supports only 8", data: login.ClientData{DeviceOS: protocol.DeviceWin10, DeviceModel: "System Product Name", MemoryTier: 4, MaxViewDistance: 8},
			want: func(v int32) int32 { return min32(8, v) }},
		{name: "Switch, little memory", data: login.ClientData{DeviceOS: protocol.DeviceNX, DeviceModel: "Switch", MemoryTier: 1},
			want: func(v int32) int32 { return min32(6, v) }},
		{name: "Switch, memory not measured", data: login.ClientData{DeviceOS: protocol.DeviceNX, DeviceModel: "Switch", MemoryTier: 0},
			want: func(v int32) int32 { return min32(10, v) }},
	}
	failed := 0
	for i, c := range cases {
		if err := tuneOne(url, i, c, serverView); err != nil {
			fmt.Printf("FAIL %s: %v\n", c.name, err)
			failed++
		}
	}
	if failed > 0 {
		return fmt.Errorf("%d of %d devices failed", failed, len(cases))
	}
	fmt.Println("PASS tune")
	return nil
}

// circle is the number of chunks in a view circle of radius r.
func circle(r int32) int {
	n := 0
	for dx := -r; dx <= r; dx++ {
		for dz := -r; dz <= r; dz++ {
			if dx*dx+dz*dz <= r*r {
				n++
			}
		}
	}
	return n
}

func tuneOne(url string, i int, c tuneCase, serverView int32) error {
	ctx, cancel := context.WithTimeout(context.Background(), 40*time.Second)
	defer cancel()
	d := dialer()
	d.IdentityData.DisplayName = "TuneBot" + strconv.Itoa(i)
	d.ClientData = c.data
	conn, err := d.DialContextNetwork(ctx, minecraft.NetherNet{Signaling: wrap(endpoint.NewClient()), Dialer: nethernet.Dialer{DisableTrickleICE: true}}, url)
	if err != nil {
		return fmt.Errorf("dial: %w", err)
	}
	defer conn.Close()
	if err := conn.DoSpawn(); err != nil {
		return fmt.Errorf("spawn: %w", err)
	}
	want := c.want(serverView)
	if got := conn.ChunkRadius(); int32(got) != want {
		return fmt.Errorf("view distance %d, want %d", got, want)
	}
	chunks := map[protocol.ChunkPos]bool{}
	probes := 0
	asked := false
	var second int32 = -1
	deadline := time.Now().Add(7 * time.Second)
	_ = conn.SetReadDeadline(deadline)
	for {
		pk, err := conn.ReadPacket()
		if err != nil {
			if time.Now().After(deadline.Add(-100 * time.Millisecond)) {
				break
			}
			return fmt.Errorf("read: %w", err)
		}
		switch p := pk.(type) {
		case *packet.LevelChunk:
			chunks[p.Position] = true
		case *packet.NetworkStackLatency:
			// A real client answers with the same timestamp.
			if p.NeedsResponse {
				probes++
				_ = conn.WritePacket(&packet.NetworkStackLatency{Timestamp: p.Timestamp})
			}
		case *packet.ChunkRadiusUpdated:
			second = p.ChunkRadius
		}
		if c.ask != 0 && !asked && len(chunks) >= circle(want) {
			asked = true
			_ = conn.WritePacket(&packet.RequestChunkRadius{ChunkRadius: c.ask, MaxChunkRadius: uint8(c.ask)})
		}
	}
	if len(chunks) < circle(want) {
		return fmt.Errorf("%d chunks, want the %d of view distance %d", len(chunks), circle(want), want)
	}
	if probes == 0 {
		return fmt.Errorf("no latency probe in 7 s")
	}
	extra := ""
	if c.ask != 0 {
		if w := c.wantAsk(serverView); second != w {
			return fmt.Errorf("asked for %d later: got %d, want %d", c.ask, second, w)
		}
		extra = fmt.Sprintf(", then asked for %d and got %d", c.ask, second)
	}
	fmt.Printf("PASS %s: view distance %d, %d chunks, %d latency probe(s)%s\n", c.name, want, len(chunks), probes, extra)
	return nil
}
