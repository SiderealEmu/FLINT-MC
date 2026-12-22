package main

import (
	"context"
	"flag"
	"fmt"
	"log/slog"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"
)

// load measures what a Flint server spends on Bedrock players: some stand among many mobs
// for a while, and the server's processor time is taken from the system (Linux only).
func load(args []string) int {
	fs := flag.NewFlagSet("load", flag.ExitOnError)
	flint := fs.String("flint", "", "Flint binary")
	players := fs.Int("players", 30, "how many players")
	mobs := fs.Int("mobs", 200, "how many mobs")
	kinds := fs.String("kinds", "cow,pig,sheep,chicken", "which mobs, in turn")
	secs := fs.Int("seconds", 20, "how long to measure")
	out := fs.String("out", "bedrock_load_out", "directory for the server")
	_ = fs.Parse(args)
	if *flint == "" {
		usage()
	}
	s, err := StartFlint(*flint, filepath.Join(*out, "flint"), freePorts(24000, 1))
	if err != nil {
		fmt.Println("FAIL:", err)
		return 1
	}
	defer s.Stop()
	s.Console("gamerule spawn_mobs false")
	s.Console("gamerule random_tick_speed 0")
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
		c.WaitFor(200, func() bool { return c.World.Loaded(0, 0) })
		// From here on packets are only counted: reading them all would leave the server no room.
		c.raw.Store(true)
	}
	names := strings.Split(*kinds, ",")
	for i := range *mobs {
		// (In a field of 40 by 40 blocks, all within every player's sight.)
		x, z := i%20*2-20, i/20%20*2-20
		s.Console("summon %s %d -60 %d {PersistenceRequired:1b}", names[i%len(names)], x, z)
	}
	time.Sleep(5 * time.Second)
	bytes, packets := counted(all)
	from, start := threads(s.cmd.Process.Pid), time.Now()
	time.Sleep(time.Duration(*secs) * time.Second)
	took := time.Since(start).Seconds()
	to := threads(s.cmd.Process.Pid)
	b, p := counted(all)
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
	fmt.Printf("%d players, %d mobs: %.1f%% of a core", *players, *mobs, total/took)
	for name, v := range sum {
		if v/took >= 0.5 {
			fmt.Printf(", %s %.1f", name, v/took)
		}
	}
	each := took * float64(*players)
	fmt.Printf("; each player %.0f packets and %.1f kB a second; %d lost\n", float64(p-packets)/each, float64(b-bytes)/each/1000, lost)
	return 0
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
