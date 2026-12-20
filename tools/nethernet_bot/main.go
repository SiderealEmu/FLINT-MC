// nethernet_bot: joins a Bedrock server over NetherNet (HTTP signaling or LAN discovery) with
// gophertunnel, checks that it spawns and receives chunks, then leaves.
//
//	nethernet_bot ping <url>             GET /v1/join and print it
//	nethernet_bot join <url> [seconds]   join, count packets, leave
//	nethernet_bot lan [host:port]        LAN discovery request (default 255.255.255.255:7551)
//	nethernet_bot lanjoin [host:port] [seconds]   discover, then join over LAN signaling
package main

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"log/slog"
	"net"
	"net/http"
	"os"
	"strconv"
	"time"

	"github.com/df-mc/go-nethernet"
	"github.com/df-mc/go-nethernet/discovery"
	"github.com/df-mc/go-nethernet/endpoint"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func main() {
	if len(os.Args) < 2 {
		fmt.Println("usage: nethernet_bot ping|join|lan|lanjoin ...")
		os.Exit(2)
	}
	if os.Getenv("NN_DEBUG") != "" {
		slog.SetLogLoggerLevel(slog.LevelDebug)
	}
	var err error
	switch os.Args[1] {
	case "ping":
		err = ping(os.Args[2])
	case "join":
		err = join(os.Args[2], secs(3, 8))
	case "lan":
		_, err = lan(arg(2, "255.255.255.255:7551"))
	case "lanjoin":
		err = lanJoin(arg(2, "255.255.255.255:7551"), secs(3, 8))
	default:
		err = fmt.Errorf("unknown command %q", os.Args[1])
	}
	if err != nil {
		fmt.Println("FAIL:", err)
		os.Exit(1)
	}
}

func arg(i int, def string) string {
	if len(os.Args) > i {
		return os.Args[i]
	}
	return def
}

func secs(i int, def int) time.Duration {
	if len(os.Args) > i {
		if n, err := strconv.Atoi(os.Args[i]); err == nil {
			return time.Duration(n) * time.Second
		}
	}
	return time.Duration(def) * time.Second
}

func ping(url string) error {
	resp, err := http.Get(url + "/v1/join")
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	b, _ := io.ReadAll(resp.Body)
	fmt.Printf("HTTP %d %s\n%s\n", resp.StatusCode, resp.Header.Get("Content-Type"), b)
	var v map[string]any
	if err := json.Unmarshal(b, &v); err != nil {
		return fmt.Errorf("bad JSON: %w", err)
	}
	fmt.Println("PASS ping")
	return nil
}

func dialer() minecraft.Dialer {
	return minecraft.Dialer{
		IdentityData: login.IdentityData{DisplayName: "NetherBot"},
		ErrorLog:     slog.Default(),
	}
}

func join(url string, stay time.Duration) error {
	ctx, cancel := context.WithTimeout(context.Background(), 40*time.Second)
	defer cancel()
	start := time.Now()
	conn, err := dialer().DialContextNetwork(ctx, minecraft.NetherNet{Signaling: wrap(endpoint.NewClient()), Dialer: nethernet.Dialer{DisableTrickleICE: true}}, url)
	if err != nil {
		return fmt.Errorf("dial: %w", err)
	}
	return play(conn, start, stay)
}

func play(conn *minecraft.Conn, start time.Time, stay time.Duration) error {
	defer conn.Close()
	fmt.Printf("connected in %v (remote %v)\n", time.Since(start).Round(time.Millisecond), conn.RemoteAddr())
	gd := conn.GameData()
	fmt.Printf("game data: world %q, entity %d, pos %v, gamemode %d\n", gd.WorldName, gd.EntityRuntimeID, gd.PlayerPosition, gd.PlayerGameMode)
	if err := conn.DoSpawn(); err != nil {
		return fmt.Errorf("spawn: %w", err)
	}
	fmt.Printf("spawned in %v\n", time.Since(start).Round(time.Millisecond))
	_ = conn.WritePacket(&packet.Text{TextType: packet.TextTypeChat, SourceName: gd.WorldName, Message: "hello over NetherNet", XUID: ""})
	counts := map[string]int{}
	deadline := time.Now().Add(stay)
	_ = conn.SetReadDeadline(deadline)
	for {
		pk, err := conn.ReadPacket()
		if err != nil {
			if time.Now().After(deadline.Add(-100 * time.Millisecond)) {
				break
			}
			return fmt.Errorf("read: %w (counts %v)", err, counts)
		}
		counts[fmt.Sprintf("%T", pk)[8:]]++
	}
	fmt.Printf("packets: %v\n", counts)
	if counts["LevelChunk"] == 0 {
		return fmt.Errorf("no chunks received")
	}
	fmt.Println("PASS join")
	return nil
}

func lan(addr string) (map[uint64][]byte, error) {
	l, err := discovery.ListenConfig{BroadcastAddress: udpAddr(addr), Log: slog.Default()}.Listen(":0")
	if err != nil {
		return nil, err
	}
	defer l.Close()
	time.Sleep(3 * time.Second)
	res := l.Responses()
	for id, data := range res {
		var d discovery.ServerData
		if err := d.UnmarshalBinary(data); err != nil {
			return nil, fmt.Errorf("bad server data from %d: %w", id, err)
		}
		fmt.Printf("LAN server %d: %+v\n", id, d)
	}
	if len(res) == 0 {
		return nil, fmt.Errorf("no LAN responses")
	}
	fmt.Println("PASS lan")
	return res, nil
}

func lanJoin(addr string, stay time.Duration) error {
	l, err := discovery.ListenConfig{BroadcastAddress: udpAddr(addr), Log: slog.Default()}.Listen(":0")
	if err != nil {
		return err
	}
	defer l.Close()
	time.Sleep(3 * time.Second)
	var target uint64
	for id := range l.Responses() {
		target = id
	}
	if target == 0 {
		return fmt.Errorf("no LAN responses")
	}
	fmt.Printf("joining LAN server %d\n", target)
	ctx, cancel := context.WithTimeout(context.Background(), 40*time.Second)
	defer cancel()
	start := time.Now()
	d := dialer()
	d.DisablePortFollowing = true
	conn, err := d.DialContextNetwork(ctx, minecraft.NetherNet{Signaling: wrap(l), Dialer: nethernet.Dialer{AllowIdentitylessServer: true}}, strconv.FormatUint(target, 10))
	if err != nil {
		return fmt.Errorf("dial: %w", err)
	}
	return play(conn, start, stay)
}

func udpAddr(s string) *net.UDPAddr {
	a, err := net.ResolveUDPAddr("udp", s)
	if err != nil {
		panic(err)
	}
	return a
}
