package main

// link: what a bad connection feels like (tools/link_bench.py runs it behind badlink). Joins
// with a view distance of 16 and writes down when each chunk came and, for every chat line that
// holds "T<unix time in microseconds>;", how long that line was on its way: the server's
// console says one every 50 ms. Prints one JSON object.
//
//	nethernet_bot link URL|raknet:HOST:PORT SECONDS

import (
	"context"
	"encoding/json"
	"fmt"
	"strconv"
	"strings"
	"time"

	"github.com/df-mc/go-nethernet"
	"github.com/df-mc/go-nethernet/endpoint"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func link(url string, stay time.Duration) error {
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	start := time.Now()
	d := dialer()
	d.IdentityData.DisplayName = "LinkBot"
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
	ms := func(t time.Time) float64 { return float64(t.Sub(start).Microseconds()) / 1000 }
	out := struct {
		Start  int64        `json:"start"`
		Spawn  float64      `json:"spawn"`
		Chunks []float64    `json:"chunks"`
		Lines  [][2]float64 `json:"lines"` // when it came, and how long it took
	}{Start: start.UnixMicro(), Spawn: ms(time.Now())}
	deadline := start.Add(stay)
	_ = conn.SetReadDeadline(deadline)
	for {
		pk, err := conn.ReadPacket()
		if err != nil {
			if time.Now().After(deadline.Add(-100 * time.Millisecond)) {
				break
			}
			return fmt.Errorf("read: %w", err)
		}
		now := time.Now()
		switch p := pk.(type) {
		case *packet.LevelChunk:
			out.Chunks = append(out.Chunks, ms(now))
		case *packet.NetworkStackLatency:
			if p.NeedsResponse {
				_ = conn.WritePacket(&packet.NetworkStackLatency{Timestamp: p.Timestamp})
				_ = conn.Flush()
			}
		case *packet.Text:
			text := p.Message + " " + strings.Join(p.Parameters, " ")
			if _, rest, ok := strings.Cut(text, "T"); ok {
				if n, err := strconv.ParseInt(strings.SplitN(rest, ";", 2)[0], 10, 64); err == nil {
					out.Lines = append(out.Lines, [2]float64{ms(now), float64(now.UnixMicro()-n) / 1000})
				}
			}
		}
	}
	b, err := json.Marshal(out)
	fmt.Println(string(b))
	return err
}
