// nethernet_bot: joins a Bedrock server over NetherNet (HTTP signaling or LAN discovery) with
// gophertunnel, checks that it spawns and receives chunks, then leaves.
//
//	nethernet_bot ping <url>             GET /v1/join and print it
//	nethernet_bot join <url> [seconds]   join, count packets, leave
//	nethernet_bot split <url> [players] [seconds]   split screen: 2-4 players on one connection (split.go)
//	nethernet_bot skins <url> [seconds]  join with a skin and report the skins shown (skins.go)
//	nethernet_bot same <url> <url> [seconds]   do two servers tell who joins the same (same.go)
//	nethernet_bot lan [host:port]        LAN discovery request (default 255.255.255.255:7551)
//	nethernet_bot lanjoin [host:port] [seconds]   discover, then join over LAN signaling
//	nethernet_bot blocks <dump> <out.bin> write the StartGame block definitions in a dump
//	nethernet_bot payload <dump> <id> <out.bin>   write the first payload of a packet id
//	nethernet_bot decode <dump> [id,id...]       print each server packet as gophertunnel reads it
//	nethernet_bot roundtrip <dump>               report server packets gophertunnel can't read
//	                                             whole or writes back differently
//
// With DUMP=<file>, join and lanjoin record every packet, one per line: milliseconds, sender
// address, packet id, length and the payload in hex. With DIG=<ticks>, the bot breaks the
// block under its feet over that many ticks, as a client with server-authoritative breaking
// (DIG_AT=x,y,z sets its eye position first). With RESPAWN=1, the bot respawns when it dies
// (kill it from the server's console) and fails unless the server then sends its body's size
// again (a client shrinks its player at death).
package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"log/slog"
	"math"
	"net"
	"net/http"
	"os"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/df-mc/go-nethernet"
	"github.com/df-mc/go-nethernet/discovery"
	"github.com/df-mc/go-nethernet/endpoint"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func main() {
	if len(os.Args) < 2 {
		fmt.Println("usage: nethernet_bot ping|join|same|split|skins|lan|lanjoin|blocks|payload|decode|roundtrip|tune|far|farview|link ...")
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
	case "same":
		err = same(arg(2, ""), arg(3, ""), secs(4, 4))
	case "lan":
		_, err = lan(arg(2, "255.255.255.255:7551"))
	case "lanjoin":
		err = lanJoin(arg(2, "255.255.255.255:7551"), secs(3, 8))
	case "split":
		n := 2
		if v, e := strconv.Atoi(arg(3, "2")); e == nil {
			n = v
		}
		err = split(arg(2, ""), n, secs(4, 3))
	case "blocks":
		err = blocks(arg(2, ""), arg(3, ""))
	case "payload":
		err = payload(arg(2, ""), arg(3, ""), arg(4, ""))
	case "decode":
		err = decode(arg(2, ""), arg(3, ""))
	case "roundtrip":
		err = roundtrip(arg(2, ""))
	case "skins":
		err = skins(arg(2, ""), secs(3, 8))
	case "link":
		err = link(arg(2, ""), secs(3, 30))
	case "tune":
		view, _ := strconv.Atoi(arg(3, "36"))
		low, _ := strconv.Atoi(arg(4, "0"))
		mid, _ := strconv.Atoi(arg(5, "0"))
		err = tune(arg(2, ""), int32(view), int32(low), int32(mid))
	case "far":
		real, _ := strconv.Atoi(arg(4, "4"))
		view, _ := strconv.Atoi(arg(5, "16"))
		err = far(arg(2, ""), arg(3, "127.0.0.1:25575"), int32(real), int32(view))
	case "farview":
		view, _ := strconv.Atoi(arg(4, "96"))
		err = farView(arg(2, ""), arg(3, "127.0.0.1:25575"), int32(view), secs(5, 120))
	case "farwalk":
		n := func(i int, def string) int32 { v, _ := strconv.Atoi(arg(i, def)); return int32(v) }
		err = farWalk(arg(2, ""), arg(3, "127.0.0.1:25575"), n(4, "32"), n(5, "160"), n(6, "10"), n(7, "10"), n(8, "100"))
	case "farfly":
		n := func(i int, def string) int32 { v, _ := strconv.Atoi(arg(i, def)); return int32(v) }
		err = farFly(arg(2, ""), arg(3, "127.0.0.1:25575"), n(4, "28"), n(5, "40"), secs(6, 30), secs(7, 60), n(8, "0"))
	case "cavefly":
		n := func(i int, def string) int32 { v, _ := strconv.Atoi(arg(i, def)); return int32(v) }
		err = caveFly(arg(2, ""), arg(3, ""), arg(4, ""), arg(5, ""), n(6, "32"), n(7, "20"), n(8, "300"), n(9, "0"), n(10, "0"))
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
	d := minecraft.Dialer{
		IdentityData: login.IdentityData{DisplayName: "NetherBot"},
		ErrorLog:     slog.Default(),
	}
	if path := os.Getenv("DUMP"); path != "" {
		f, err := os.Create(path)
		if err != nil {
			panic(err)
		}
		var mu sync.Mutex
		start := time.Now()
		d.PacketFunc = func(h packet.Header, payload []byte, src, dst net.Addr) {
			mu.Lock()
			defer mu.Unlock()
			fmt.Fprintf(f, "%d %s %d %d %s\n", time.Since(start).Milliseconds(), strings.ReplaceAll(src.String(), " ", "_"), h.PacketID, len(payload), hex.EncodeToString(payload))
		}
	}
	return d
}

// payload writes the first payload of packet id in a DUMP file.
func payload(dump, id, out string) error {
	data, err := firstPayload(dump, id)
	if err != nil {
		return err
	}
	if err := os.WriteFile(out, data, 0o644); err != nil {
		return err
	}
	fmt.Printf("PASS payload: packet %s, %d bytes\n", id, len(data))
	return nil
}

func firstPayload(dump, id string) ([]byte, error) {
	f, err := os.Open(dump)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 64<<20), 64<<20)
	for sc.Scan() {
		fs := strings.Fields(sc.Text())
		if len(fs) == 5 && fs[2] == id {
			return hex.DecodeString(fs[4])
		}
	}
	return nil, fmt.Errorf("no packet %s in %s", id, dump)
}

// blocks writes the block definitions of the first StartGame in a DUMP file (a varuint
// count, then each name and its network NBT properties), the list Flint sends in its own
// StartGame: vanilla's data-driven blocks, which the game only knows from the server.
func blocks(dump, out string) error {
	data, err := firstPayload(dump, strconv.Itoa(packet.IDStartGame))
	if err != nil {
		return err
	}
	var sg packet.StartGame
	sg.Marshal(protocol.NewReader(bytes.NewReader(data), 0, false))
	n := len(sg.Blocks)
	// Cut the server's own bytes out rather than encode the list again, which would reorder
	// its NBT: StartGame without blocks matches the original before and after the list.
	sg.Blocks = nil
	var buf bytes.Buffer
	sg.Marshal(protocol.NewWriter(&buf, 0))
	empty := buf.Bytes()
	pre := 0
	for pre < len(empty) && pre < len(data) && empty[pre] == data[pre] {
		pre++
	}
	post := 0
	for post < len(empty)-pre-1 && empty[len(empty)-1-post] == data[len(data)-1-post] {
		post++
	}
	if pre+1+post != len(empty) || empty[pre] != 0 {
		return fmt.Errorf("could not find the block list in StartGame (%d same before, %d after, %d of %d bytes)", pre, post, len(empty), len(data))
	}
	list := data[pre : len(data)-post]
	if err := os.WriteFile(out, list, 0o644); err != nil {
		return err
	}
	fmt.Printf("PASS blocks: %d definitions, %d bytes\n", n, len(list))
	return nil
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
	if ms, err := strconv.Atoi(os.Getenv("SPAWN_DELAY")); err == nil && ms > 0 {
		// Stay on the loading screen for a while (a slow device; or to be there when the
		// server does something, such as a live update).
		time.Sleep(time.Duration(ms) * time.Millisecond)
	}
	if err := conn.DoSpawn(); err != nil {
		return fmt.Errorf("spawn: %w", err)
	}
	fmt.Printf("spawned in %v\n", time.Since(start).Round(time.Millisecond))
	_ = conn.WritePacket(&packet.Text{TextType: packet.TextTypeChat, SourceName: gd.WorldName, Message: "hello over NetherNet", XUID: ""})
	if n, err := strconv.Atoi(os.Getenv("DIG")); err == nil {
		go digBelow(conn, n)
	}
	if ms, err := strconv.Atoi(os.Getenv("CHAT_EVERY")); err == nil && ms > 0 {
		// A chat line every so often: the server's log then shows how long the bot stayed
		// (across a live update, for one).
		go func() {
			for i := 1; ; i++ {
				time.Sleep(time.Duration(ms) * time.Millisecond)
				if conn.WritePacket(&packet.Text{TextType: packet.TextTypeChat, SourceName: gd.WorldName, Message: fmt.Sprintf("still here %d", i), XUID: ""}) != nil {
					return
				}
			}
		}()
	}
	counts := map[string]int{}
	// RESPAWN: the size of the bot's own body the server last sent since the bot died.
	var ownSize [2]float32
	var asked time.Time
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
		if os.Getenv("RESPAWN") != "" {
			// Die and come back as the game does: Respawn (client ready) a moment after the
			// death screen came up (the player pressing the button; Mojang's server ignores
			// one sent with the death itself), then the respawn action when the server
			// names the place.
			if !asked.IsZero() && time.Now().After(asked) {
				asked = time.Time{}
				_ = conn.WritePacket(&packet.Respawn{State: packet.RespawnStateClientReadyToSpawn, EntityRuntimeID: gd.EntityRuntimeID})
			}
			switch pk := pk.(type) {
			case *packet.DeathInfo:
				fmt.Printf("died (%s)\n", pk.Cause)
				asked = time.Now().Add(time.Second)
			case *packet.Respawn:
				if pk.State == packet.RespawnStateReadyToSpawn && counts["DeathInfo"] > 0 {
					fmt.Printf("respawning at %v\n", pk.Position)
					_ = conn.WritePacket(&packet.PlayerAction{EntityRuntimeID: gd.EntityRuntimeID, ActionType: protocol.PlayerActionRespawn})
				}
			case *packet.SetActorData:
				if pk.EntityRuntimeID == gd.EntityRuntimeID && counts["DeathInfo"] > 0 {
					if w, ok := pk.EntityMetadata[protocol.EntityDataKeyWidth].(float32); ok {
						ownSize[0] = w
					}
					if h, ok := pk.EntityMetadata[protocol.EntityDataKeyHeight].(float32); ok {
						ownSize[1] = h
					}
				}
			}
			_ = conn.Flush()
		}
	}
	fmt.Printf("packets: %v\n", counts)
	if os.Getenv("RESPAWN") != "" {
		// A client shrinks its player at death; the server must give the size back, or the
		// player walks into blocks afterwards.
		if counts["DeathInfo"] == 0 {
			return fmt.Errorf("RESPAWN: the bot was not killed")
		}
		if ownSize != [2]float32{0.6, 1.8} {
			return fmt.Errorf("after the respawn the bot's own size is %v, want [0.6 1.8]", ownSize)
		}
		fmt.Println("  ok   own body size sent again after the respawn: 0.6 x 1.8")
	}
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

// digBelow breaks the block under the bot's feet the way the game does with server-authoritative
// block breaking: StartBreak, a CrackBreak every tick, then PredictDestroyBlock after `ticks`,
// with a PlayerAuthInput every tick (the server expects one per tick) for a second more.
func digBelow(conn *minecraft.Conn, ticks int) {
	time.Sleep(time.Second) // let the chunks arrive
	pos := conn.GameData().PlayerPosition
	// BDS's StartGame position is a placeholder until it has found the spawn; DIG_AT=x,y,z
	// gives the eye position the server moved the player to.
	if at := strings.Split(os.Getenv("DIG_AT"), ","); len(at) == 3 {
		for i, v := range at {
			f, _ := strconv.ParseFloat(v, 32)
			pos[i] = float32(f)
		}
	}
	feet := pos.Y() - 1.62
	below := protocol.BlockPos{int32(math.Floor(float64(pos.X()))), int32(math.Floor(float64(feet))) - 1, int32(math.Floor(float64(pos.Z())))}
	fmt.Printf("digging %v for %d ticks\n", below, ticks)
	t := time.NewTicker(50 * time.Millisecond)
	defer t.Stop()
	first := uint64(conn.GameData().Time) // the server's tick at StartGame
	if v, err := strconv.ParseUint(os.Getenv("DIG_TICK"), 10, 64); err == nil {
		first = v
	}
	for tick := 0; tick <= ticks+20; tick++ {
		<-t.C
		pk := &packet.PlayerAuthInput{
			Pitch:            90,
			Position:         pos,
			InputData:        protocol.NewInputFlags(packet.InputFlagCount),
			InputMode:        packet.InputModeMouse,
			PlayMode:         packet.PlayModeNormal,
			InteractionModel: packet.InteractionModelCrosshair,
			InteractPitch:    90,
			Tick:             first + uint64(tick),
		}
		pk.InputData.Set(packet.InputFlagVerticalCollision)
		var acts []protocol.PlayerBlockAction
		switch {
		case tick == 0:
			acts = append(acts, protocol.PlayerBlockAction{Action: protocol.PlayerActionStartBreak, BlockPos: below, Face: 1})
		case tick < ticks:
			acts = append(acts, protocol.PlayerBlockAction{Action: protocol.PlayerActionCrackBreak, BlockPos: below, Face: 1})
		case tick == ticks:
			acts = append(acts, protocol.PlayerBlockAction{Action: protocol.PlayerActionPredictDestroyBlock, BlockPos: below, Face: 1})
		}
		if len(acts) > 0 {
			pk.InputData.Set(packet.InputFlagPerformBlockActions)
			pk.BlockActions = protocol.Option(acts)
		}
		if conn.WritePacket(pk) != nil {
			return
		}
	}
}
