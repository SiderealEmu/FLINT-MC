package main

import (
	"cmp"
	"context"
	"flag"
	"fmt"
	"log/slog"
	"maps"
	"math"
	"math/rand/v2"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"time"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// load measures what a Flint server spends on Bedrock players: some stand or walk
// among many mobs for a while, and the server's processor time is taken from the system (Linux only).
func load(args []string) int {
	fs := flag.NewFlagSet("load", flag.ExitOnError)
	flint := fs.String("flint", "", "Flint binary")
	players := fs.Int("players", 30, "how many players")
	mobs := fs.Int("mobs", 200, "how many mobs")
	field := fs.Int("field", 40, "how many blocks wide the field is that the mobs stand in")
	kinds := fs.String("kinds", "cow,pig,sheep,chicken", "which mobs, in turn")
	walk := fs.Bool("walk", false, "the players walk about instead of standing")
	skins := fs.String("skins", "plain", "how large the players' skins are: plain (32x64, all black), classic (64x64), fine (128x128) or creator (a character creator's, 256x256 with a model of its own)")
	secs := fs.Int("seconds", 20, "how long to measure")
	do := fs.String("do", "", "a file of console commands to run once everybody is there (redstone to watch, say)")
	land := fs.String("land", "", "a world folder to play in, with its own mobs, instead of flat land (-mobs is 0 then)")
	kindsShown := fs.Int("top", 6, "how many kinds of packets to list")
	fs.BoolVar(&LoadLists, "about", false, "also list what one player's packets were about: which kinds of things moved or were heard, and how far away (costs this tool time)")
	out := fs.String("out", "bedrock_load_out", "directory for the server")
	_ = fs.Parse(args)
	dress, ok := wardrobes[*skins]
	if *flint == "" || !ok {
		usage()
	}
	Wardrobe = dress
	Land = *land
	s, err := StartFlint(*flint, filepath.Join(*out, "flint"), freePorts(24000, 1))
	if err != nil {
		fmt.Println("FAIL:", err)
		return 1
	}
	defer s.Stop()
	if *land == "" {
		s.Console("gamerule spawn_mobs false")
		s.Console("gamerule random_tick_speed 0")
	} else {
		*mobs = 0
	}
	s.Console("time set day")
	log := slog.New(slog.NewTextHandler(os.Stderr, &slog.HandlerOptions{Level: slog.LevelError + 4}))
	var all []*Client
	defer func() {
		for _, c := range all {
			c.Close()
		}
	}()
	for i := range *players {
		c, err := Dial(context.Background(), "flint", s.URL, fmt.Sprintf("Load%d", i), log)
		if err != nil {
			fmt.Println("FAIL:", err)
			return 1
		}
		all = append(all, c)
		s.Console("gamemode creative Load%d", i)
		// (A player who walks needs the ground it is to walk on.)
		c.WaitFor(200, func() bool {
			if *land != "" {
				x, z := int(c.Pos[0]), int(c.Pos[2])
				return c.World.Loaded(x-40, z-40) && c.World.Loaded(x-40, z+40) && c.World.Loaded(x+40, z-40) && c.World.Loaded(x+40, z+40)
			}
			return c.World.Loaded(0, 0) && (!*walk || c.World.Loaded(-40, -40) && c.World.Loaded(-40, 40) && c.World.Loaded(40, -40) && c.World.Loaded(40, 40))
		})
		// From here on packets are only counted: reading them all would leave the server no room.
		c.raw.Store(true)
	}
	if *do != "" {
		raw, err := os.ReadFile(*do)
		if err != nil {
			fmt.Println("FAIL:", err)
			return 1
		}
		for _, line := range strings.Split(strings.TrimSpace(string(raw)), "\n") {
			s.Console("%s", line)
		}
	}
	stop := make(chan struct{})
	defer close(stop)
	if *walk {
		go stroll(all, stop)
	}
	names := strings.Split(*kinds, ",")
	for i := range *mobs {
		// (A field of 40 by 40 blocks is all within every player's sight.)
		x, z := i%20**field/20-*field/2, i/20%20**field/20-*field/2
		s.Console("summon %s %d -60 %d {PersistenceRequired:1b}", names[i%len(names)], x, z)
	}
	time.Sleep(5 * time.Second)
	bytes, packets := counted(all)
	packed, batches := make([]int64, len(all)), int64(0)
	for i, c := range all {
		batches -= c.rawBatches.Load()
		packed[i] = c.rawPacked.Load()
	}
	kinds0, wire0, sent0 := byKind(all[0]), wireBytes(), netstat("/proc/net/snmp", "Udp:", "OutDatagrams")
	from, start := threads(s.cmd.Process.Pid), time.Now()
	time.Sleep(time.Duration(*secs) * time.Second)
	took := time.Since(start).Seconds()
	to := threads(s.cmd.Process.Pid)
	b, p := counted(all)
	if LoadLists {
		for _, line := range about(all[0], int64(*secs)*1000) {
			fmt.Println(line)
		}
	}
	least, most := math.Inf(1), 0.0
	for i, c := range all {
		batches += c.rawBatches.Load()
		v := float64(c.rawPacked.Load()-packed[i]) / took / 1000
		least, most = min(least, v), max(most, v)
	}
	kinds1, wire1, sent1 := byKind(all[0]), wireBytes(), netstat("/proc/net/snmp", "Udp:", "OutDatagrams")
	sum := map[string]float64{}
	total := 0.0
	for id, t := range to {
		spent := t.cpu - from[id].cpu
		sum[strings.TrimRight(t.name, "0123456789-")] += spent
		total += spent
	}
	lost := 0
	for _, c := range all {
		if c.Disconnect != "" {
			lost++
		}
	}
	how := "standing"
	if *walk {
		how = "walking"
	}
	fmt.Printf("%d players %s, %d mobs: %.1f%% of a core", *players, how, *mobs, total/took)
	for name, v := range sum {
		if v/took >= 0.5 {
			fmt.Printf(", %s %.1f", name, v/took)
		}
	}
	each := took * float64(*players)
	fmt.Printf("; each player %.0f packets and %.1f kB a second; packed %.1f to %.1f; %d lost\n", float64(p-packets)/each, float64(b-bytes)/each/1000, least, most, lost)
	fmt.Printf("on the wire, both ways: %.1f kB in %.1f datagrams a second for each player, who hears something %.1f times a second; the packets of one player, a second:", float64(wire1-wire0)/each/1000, float64(sent1-sent0)/each, float64(batches)/each)
	ids := slices.SortedFunc(maps.Keys(kinds1), func(a, b uint32) int { return cmp.Compare(kinds1[b][1]-kinds0[b][1], kinds1[a][1]-kinds0[a][1]) })
	for _, id := range ids[:min(*kindsShown, len(ids))] {
		fmt.Printf(" %s %.0f (%.0f B)", kindName(id), float64(kinds1[id][0]-kinds0[id][0])/took, float64(kinds1[id][1]-kinds0[id][1])/took)
	}
	fmt.Println()
	if LoadLists {
		all[0].mu.Lock()
		defer all[0].mu.Unlock()
		mixes := all[0].rawMixes
		for _, m := range slices.SortedFunc(maps.Keys(mixes), func(a, b string) int { return cmp.Or(mixes[b]-mixes[a], cmp.Compare(a, b)) }) {
			fmt.Printf("%6d times together: %s\n", mixes[m], m)
		}
	}
	return 0
}

var serverPackets = packet.NewServerPool()

func kindName(id uint32) string {
	if f, ok := serverPackets[id]; ok {
		return strings.TrimPrefix(fmt.Sprintf("%T", f()), "*packet.")
	}
	return fmt.Sprint(id)
}

// LoadLists is set if `load` is to keep and take apart the packets it counts.
var LoadLists bool

// about lists what the packets of the last `ms` were about, the most frequent first.
func about(c *Client, ms int64) (lines []string) {
	n, types, at := map[string]int{}, map[uint64]string{}, map[uint64][3]float32{}
	recs := c.Records()
	var me [3]float64
	c.State(func() { me = c.Pos })
	far := func(p [3]float32) float64 {
		return math.Ceil(math.Hypot(float64(p[0])-me[0], float64(p[2])-me[2])/16) * 16
	}
	for _, r := range recs {
		say := func(f string, a ...any) {
			if recs[len(recs)-1].Ms-r.Ms < ms {
				n[fmt.Sprintf(f, a...)]++
			}
		}
		switch pk := r.Pk.(type) {
		case *packet.AddActor:
			types[pk.EntityRuntimeID], at[pk.EntityRuntimeID] = pk.EntityType, pk.Position
		case *packet.AddItemActor:
			types[pk.EntityRuntimeID], at[pk.EntityRuntimeID] = "item", pk.Position
		case *packet.MoveActorAbsolute:
			at[pk.EntityRuntimeID] = pk.Position
			say("%s placed, up to %.0f blocks away", types[pk.EntityRuntimeID], far(pk.Position))
		case *packet.MoveActorDelta:
			p := at[pk.EntityRuntimeID]
			for k, f := range []protocol.Optional[float32]{pk.PositionX, pk.PositionY, pk.PositionZ} {
				if v, ok := f.Value(); ok {
					p[k] = v
				}
			}
			at[pk.EntityRuntimeID] = p
			say("%s moved, up to %.0f blocks away", types[pk.EntityRuntimeID], far(p))
		case *packet.SetActorData:
			say("%s data %v", types[pk.EntityRuntimeID], slices.Sorted(maps.Keys(pk.EntityMetadata)))
		case *packet.UpdateBlock:
			p := pk.Position
			say("block %08x, layer %d, up to %.0f blocks away", pk.NewBlockRuntimeID, pk.Layer, far([3]float32{float32(p[0]), float32(p[1]), float32(p[2])}))
		case *packet.LevelSoundEvent:
			say("%s sound %v, up to %.0f blocks away", pk.EntityType, pk.SoundType, far(pk.Position))
		}
	}
	for _, k := range slices.SortedFunc(maps.Keys(n), func(a, b string) int { return cmp.Or(n[b]-n[a], cmp.Compare(a, b)) }) {
		lines = append(lines, fmt.Sprintf("%6d %s", n[k], k))
	}
	return
}

// byKind is how many packets of each kind came to a player so far, and their bytes.
func byKind(c *Client) map[uint32][2]int64 {
	c.mu.Lock()
	defer c.mu.Unlock()
	return maps.Clone(c.rawKinds)
}

// wireBytes is what this machine has sent over IP so far.
func wireBytes() int64 { return netstat("/proc/net/netstat", "IpExt:", "OutOctets") }

// netstat is one of the kernel's counters: lines come in pairs, names and values.
func netstat(file, group, name string) int64 {
	raw, _ := os.ReadFile(file)
	var names []string
	for _, line := range strings.Split(string(raw), "\n") {
		f := strings.Fields(line)
		if len(f) == 0 || f[0] != group {
			continue
		}
		if names == nil {
			names = f
			continue
		}
		if i := slices.Index(names, name); i > 0 {
			n, _ := strconv.ParseInt(f[i], 10, 64)
			return n
		}
	}
	return 0
}

// stroll walks everyone about within 40 blocks of the middle, with a new direction each second
// or so: the same ways in every run.
func stroll(all []*Client, stop chan struct{}) {
	dice := rand.New(rand.NewPCG(1, 2))
	yaws := make([]float64, len(all))
	midX, midZ := 0.0, 0.0
	if Land != "" {
		midX, midZ = all[0].Pos[0], all[0].Pos[2]
	}
	for {
		for i, c := range all {
			c.mu.Lock()
			x, z := c.Pos[0]-midX, c.Pos[2]-midZ
			c.mu.Unlock()
			if math.Hypot(x, z) > 40 {
				yaws[i] = math.Atan2(x, -z) * 180 / math.Pi
			} else {
				yaws[i] += dice.Float64()*90 - 45
			}
			c.Look(float32(yaws[i]), float32(dice.Float64()*30))
			c.Hold(Controls{Forward: 1})
			// (Spread over the second, as people's turns are.)
			select {
			case <-stop:
				return
			case <-time.After(time.Second / time.Duration(len(all))):
			}
		}
	}
}

func counted(all []*Client) (bytes, packets int64) {
	for _, c := range all {
		bytes += c.rawBytes.Load()
		packets += c.rawPackets.Load()
	}
	return
}

type thread struct {
	name string
	cpu  float64 // hundredths of a second
}

// threads is the processor time of every thread of a process.
func threads(pid int) map[string]thread {
	list := map[string]thread{}
	dirs, _ := filepath.Glob(fmt.Sprintf("/proc/%d/task/*/stat", pid))
	for _, d := range dirs {
		raw, err := os.ReadFile(d)
		if err != nil {
			continue
		}
		name, rest, _ := strings.Cut(string(raw), ") ")
		_, name, _ = strings.Cut(name, "(")
		f := strings.Fields(rest)
		user, _ := strconv.ParseFloat(f[11], 64)
		sys, _ := strconv.ParseFloat(f[12], 64)
		list[d] = thread{name, user + sys}
	}
	return list
}
