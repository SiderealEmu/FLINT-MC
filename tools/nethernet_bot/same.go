package main

// same: two servers with the same world tell who joins the same, whichever order they choose
// (quick_join on and off). Joins one after the other with a view distance of 8 and compares what
// came of each kind of packet, byte by byte. How often the view distance and its centre are
// told may differ, not what is said last. The world must stand still: no mobs, and `gamerule
// respawn_radius 0` (.github/scripts/quick_join_bedrock.sh).
//
//	nethernet_bot same URL_A URL_B [seconds]

import (
	"bytes"
	"context"
	"fmt"
	"net"
	"os"
	"slices"
	"sort"
	"sync"
	"time"

	"github.com/df-mc/go-nethernet"
	"github.com/df-mc/go-nethernet/endpoint"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// told is what a server said while one player joined.
type told struct {
	order []uint32
	said  map[uint32][][]byte
	spawn time.Duration
}

func listen(url string, stay time.Duration) (*told, error) {
	ctx, cancel := context.WithTimeout(context.Background(), 40*time.Second)
	defer cancel()
	t := &told{said: map[uint32][][]byte{}}
	var mu sync.Mutex
	local := ""
	d := dialer()
	d.IdentityData.DisplayName = "SameBot"
	d.IdentityData.Identity = "9f1b2c5e-6a0d-4a54-8d5e-52f3a1c0b7d1" // (else a new one each time)
	d.PacketFunc = func(h packet.Header, payload []byte, src, _ net.Addr) {
		mu.Lock()
		defer mu.Unlock()
		if local == "" { // (the first packet is the client's)
			local = src.String()
		}
		if src.String() != local {
			t.order = append(t.order, h.PacketID)
			t.said[h.PacketID] = append(t.said[h.PacketID], bytes.Clone(payload))
		}
	}
	start := time.Now()
	conn, err := d.DialContextNetwork(ctx, minecraft.NetherNet{Signaling: wrap(endpoint.NewClient()), Dialer: nethernet.Dialer{DisableTrickleICE: true}}, url)
	if err != nil {
		return nil, fmt.Errorf("dial %s: %w", url, err)
	}
	if err := conn.DoSpawn(); err != nil {
		conn.Close()
		return nil, fmt.Errorf("spawn %s: %w", url, err)
	}
	t.spawn = time.Since(start)
	_ = conn.SetReadDeadline(time.Now().Add(stay))
	for {
		if _, err := conn.ReadPacket(); err != nil {
			break
		}
	}
	conn.Close()
	time.Sleep(200 * time.Millisecond)
	mu.Lock()
	defer mu.Unlock()
	return t, nil
}

// but: the same but for stretches of n bytes, at most so many of them.
func but(n, times int) func(a, b []byte) bool {
	return func(a, b []byte) bool {
		if len(a) != len(b) {
			return false
		}
		left := times
		for i := 0; i < len(a); i++ {
			if a[i] != b[i] {
				if left--; left < 0 {
					return false
				}
				i += n - 1
			}
		}
		return true
	}
}

func same(a, b string, stay time.Duration) error {
	one, err := listen(a, stay)
	if err != nil {
		return err
	}
	two, err := listen(b, stay)
	if err != nil {
		return err
	}
	if os.Getenv("ORDER") != "" {
		for _, t := range []*told{one, two} {
			var last uint32
			for _, id := range t.order {
				if id != last {
					fmt.Print(id, " ")
				}
				last = id
			}
			fmt.Println()
		}
	}
	ids := map[uint32]bool{}
	for _, t := range []*told{one, two} {
		for id := range t.said {
			ids[id] = true
		}
	}
	var list []int
	for id := range ids {
		list = append(list, int(id))
	}
	sort.Ints(list)
	wrong, n := 0, 0
	for _, i := range list {
		id := uint32(i)
		x, y := one.said[id], two.said[id]
		n += len(x)
		ok := false
		switch id {
		case packet.IDChunkRadiusUpdated, packet.IDNetworkChunkPublisherUpdate:
			ok = len(x) > 0 && len(y) > 0 && bytes.Equal(x[len(x)-1], y[len(y)-1])
		case packet.IDStartGame: // (the world's age and its id)
			ok = slices.EqualFunc(x, y, but(36, 2))
		case packet.IDPlayerList: // (the skin's name, made up at each login)
			ok = slices.EqualFunc(x, y, but(36, 2))
		case packet.IDUnlockedRecipes:
			// (That nothing is known yet may be said twice.)
			ok = slices.EqualFunc(slices.CompactFunc(x, bytes.Equal), slices.CompactFunc(y, bytes.Equal), bytes.Equal)
		case packet.IDText:
			// (The sword by the crosshair fills as the ticks go by from the join on: who is in the world a tick later sees
			// one step less. How it ends has to be the same.)
			filling := func(p []byte) bool { return bytes.Contains(p, []byte("flint:sword:crosshair:")) }
			ok = slices.EqualFunc(slices.DeleteFunc(slices.Clone(x), filling), slices.DeleteFunc(slices.Clone(y), filling), bytes.Equal)
		case packet.IDSyncWorldClocks, packet.IDSetTime:
			ok = (len(x) > 0) == (len(y) > 0) // (what time it is)
		case packet.IDNetworkStackLatency:
			ok = true // (asked every few seconds: who took longer to join may hear it once more, or at all)
		case packet.IDLevelChunk:
			slices.SortFunc(x, bytes.Compare)
			slices.SortFunc(y, bytes.Compare)
			ok = slices.EqualFunc(x, y, bytes.Equal)
		default:
			ok = slices.EqualFunc(x, y, bytes.Equal)
		}
		if !ok {
			wrong++
			fmt.Printf("packet %d: %d and %d of them, not the same\n", id, len(x), len(y))
			for k := range max(len(x), len(y)) {
				var p, q []byte
				if k < len(x) {
					p = x[k]
				}
				if k < len(y) {
					q = y[k]
				}
				if !bytes.Equal(p, q) {
					at := 0
					for at < len(p) && at < len(q) && p[at] == q[at] {
						at++
					}
					fmt.Printf("  number %d, from byte %d on:\n    %.120x\n    %.120x\n", k, at, p[at:], q[at:])
					break
				}
			}
		}
	}
	fmt.Printf("%d packets of %d kinds, %d chunks; in the world after %v and %v\n", n, len(list), len(one.said[packet.IDLevelChunk]), one.spawn.Round(time.Millisecond), two.spawn.Round(time.Millisecond))
	if wrong > 0 {
		return fmt.Errorf("%d kinds of packets differ", wrong)
	}
	// Who comes back is told the recipes they know, as all they know and not as news.
	for i, url := range []string{a, b} {
		back, err := listen(url, stay)
		if err != nil {
			return err
		}
		first := []*told{one, two}[i].said[packet.IDUnlockedRecipes]
		again := back.said[packet.IDUnlockedRecipes]
		if len(first) == 0 || first[0][0] != 1 || len(again) == 0 || again[0][0] != 1 || !bytes.Contains(again[0], []byte("crafting_table")) {
			return fmt.Errorf("%s: known recipes at the first visit %.60q, at the second %.60q", url, first, again)
		}
	}
	if len(one.said[packet.IDLevelChunk]) == 0 || len(one.said[packet.IDCraftingData]) != 1 {
		return fmt.Errorf("no land or no recipes came")
	}
	fmt.Println("PASS same")
	return nil
}
