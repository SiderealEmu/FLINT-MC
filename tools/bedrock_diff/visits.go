package main

import (
	"context"
	"flag"
	"fmt"
	"log/slog"
	"maps"
	"math/rand/v2"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"sync"
	"time"
)

// visits measures what coming to a server costs: players join, wait until all land in view is
// there, leave, and come again. With -keep their devices keep the land (the client blob cache).
func visits(args []string) int {
	fs := flag.NewFlagSet("visits", flag.ExitOnError)
	flint := fs.String("flint", "", "Flint binary")
	players := fs.Int("players", 1, "how many players, who come at the same time")
	times := fs.Int("times", 3, "how often they come")
	keep := fs.Bool("keep", false, "their devices keep the land they are sent")
	late := fs.Duration("late", 0, "how long a device takes to say which land it lacks (a line's way there and back)")
	restart := fs.Bool("restart", false, "the server stops and starts between two visits")
	view := fs.Int("view", 8, "the server's view distance")
	land := fs.String("land", "", "a world folder to play in instead of flat land")
	roam := fs.Int("roam", 0, "instead, two players, one of whom keeps land with -keep, go to so many places and must have the same land everywhere, while blocks change")
	update := fs.Bool("update", false, "with -roam: a live update at every fourth place, while the land there is on its way")
	out := fs.String("out", "bedrock_visits_out", "directory for the server")
	_ = fs.Parse(args)
	if *flint == "" {
		usage()
	}
	Land = *land
	// (What a player gets must not hang on how busy this machine is.)
	if err := os.Setenv("BEDROCK_DIFF_FLINT_CONFIG", os.Getenv("BEDROCK_DIFF_FLINT_CONFIG")+"\n[tuning]\nadaptive = false\n"); err != nil {
		return 1
	}
	start := func(n int) (*Server, error) {
		dir := filepath.Join(*out, fmt.Sprint("flint", n))
		s, err := StartFlint(*flint, dir, freePorts(24000, 1))
		// (The next one goes on with its world.)
		Land = filepath.Join(dir, "world")
		return s, err
	}
	if err := os.Setenv("BEDROCK_DIFF_VIEW", fmt.Sprint(*view)); err != nil {
		return 1
	}
	s, err := start(0)
	if err != nil {
		fmt.Println("FAIL:", err)
		return 1
	}
	defer func() { s.Stop() }()
	log := slog.New(slog.NewTextHandler(os.Stderr, &slog.HandlerOptions{Level: slog.LevelError + 4}))
	if *roam > 0 {
		return roams(s, log, *roam, *view, *late, *keep, *update)
	}
	for i := range *players {
		if name := fmt.Sprint("Visit", i); *keep {
			Keeps[name] = NewKeep()
			Keeps[name].Late = *late
		}
	}
	cpu := func() (sum float64) {
		for _, t := range threads(s.cmd.Process.Pid) {
			sum += t.cpu
		}
		return
	}
	// All chunks of the view circle.
	want := 0
	for x := -*view; x <= *view; x++ {
		for z := -*view; z <= *view; z++ {
			if x*x+z*z <= *view**view {
				want++
			}
		}
	}
	for n := range *times {
		if n > 0 && *restart {
			s.Stop()
			if s, err = start(n); err != nil {
				fmt.Println("FAIL:", err)
				return 1
			}
		}
		s.Console("time set day")
		// (Leftovers of the visit before, and of the start.)
		time.Sleep(3 * time.Second)
		before := cpu()
		var wg sync.WaitGroup
		var mu sync.Mutex
		var kB, near, whole float64
		var problems []string
		for i := range *players {
			wg.Add(1)
			go func() {
				defer wg.Done()
				name := fmt.Sprint("Visit", i)
				c, err := Dial(context.Background(), "flint", s.URL, name, log)
				if err != nil {
					mu.Lock()
					problems = append(problems, err.Error())
					mu.Unlock()
					return
				}
				defer c.Close()
				there := func(r int) func() bool {
					return func() bool {
						if r == *view {
							return len(c.World.chunks) >= want && len(c.World.landing) == 0
						}
						x, z := int(c.Pos[0]), int(c.Pos[2])
						for dx := -r; dx <= r; dx++ {
							for dz := -r; dz <= r; dz++ {
								if !c.World.Loaded(x+dx*16, z+dz*16) || c.World.lacks(x+dx*16, z+dz*16) {
									return false
								}
							}
						}
						return true
					}
				}
				ok := c.WaitFor(1200, there(1))
				a := time.Since(c.start).Seconds()
				ok = c.WaitFor(1200, there(*view)) && ok
				b := time.Since(c.start).Seconds()
				// (What else a player is told on joining may come after the land.)
				c.Ticks(20)
				mu.Lock()
				defer mu.Unlock()
				kB, near, whole = kB+float64(c.packed.Load())/1000, near+a, whole+b
				if !ok {
					problems = append(problems, "the land did not come")
				}
			}()
		}
		wg.Wait()
		p := float64(*players)
		fmt.Printf("visit %d: %.0f kB down for each player, land around them after %.2f s, all of it after %.2f s, %.0f ms of the server's processor time each %s\n", n+1, kB/p, near/p, whole/p, (cpu()-before)*10/p, strings.Join(problems, "; "))
	}
	return 0
}

// roams sends a player whose device keeps land and one whose does not to the same places, some of
// them again and again, and changes blocks there while the land is on its way.
func roams(s *Server, log *slog.Logger, places, view int, late time.Duration, keep, update bool) int {
	k := NewKeep()
	k.Late, k.Once = late, os.Getenv("KEEP_ONCE") != ""
	if keep {
		Keeps["Keeps"] = k
	}
	var both [2]*Client
	for i, name := range []string{"Plain", "Keeps"} {
		c, err := Dial(context.Background(), "flint", s.URL, name, log)
		if err != nil {
			fmt.Println("FAIL:", err)
			return 1
		}
		defer c.Close()
		s.Console("gamemode spectator %s", name)
		both[i] = c
	}
	dice := rand.New(rand.NewPCG(7, 8))
	blocks := []string{"gold_block", "air", "oak_stairs[waterlogged=true]", "chest", "glowstone", "water", "red_banner"}
	bad, seen := 0, 0
	for n := range places {
		x, z := dice.IntN(40)*16-320, dice.IntN(12)*16-96
		change := func() {
			ax, y, az := x+dice.IntN(160)-80, 50+dice.IntN(40), z+dice.IntN(160)-80
			s.Console("fill %d %d %d %d %d %d %s", ax, y, az, ax+dice.IntN(9), y+dice.IntN(5), az+dice.IntN(9), blocks[dice.IntN(len(blocks))])
		}
		s.Console("tp @a %d 120 %d", x, z)
		for range 40 {
			change()
			time.Sleep(time.Duration(dice.IntN(40)) * time.Millisecond)
		}
		if update && n%4 == 3 {
			s.Console("upgrade")
			time.Sleep(6 * time.Second)
		}
		s.Console("tick freeze")
		for _, c := range both {
			if !c.WaitFor(400, func() bool {
				for dx := -view; dx <= view; dx++ {
					for dz := -view; dz <= view; dz++ {
						if dx*dx+dz*dz <= view*view && (!c.World.Loaded(x+dx*16, z+dz*16) || c.World.lacks(x+dx*16, z+dz*16)) {
							return false
						}
					}
				}
				return true
			}) {
				fmt.Printf("place %d: the land did not come to %s", n, c.Name)
				c.State(func() {
					fmt.Printf(" (it is at %v)", c.Pos)
					for dx := -view; dx <= view; dx++ {
						for dz := -view; dz <= view; dz++ {
							if dx*dx+dz*dz <= view*view && !c.World.Loaded(x+dx*16, z+dz*16) {
								fmt.Printf(", no chunk %d %d", x>>4+dx, z>>4+dz)
							}
						}
					}
					for _, l := range c.World.landing {
						fmt.Printf(", %v needs %x", l.chunk.Position, slices.Collect(maps.Keys(l.needs)))
					}
				})
				fmt.Println()
				bad++
			}
		}
		time.Sleep(700*time.Millisecond + 2*lineLag)
		a, b := both[0], both[1]
		a.State(func() {
			b.State(func() {
				unlike, first := 0, ""
				differ := func(f string, v ...any) {
					if unlike++; unlike == 1 {
						first = fmt.Sprintf(f, v...)
					}
				}
				near := func(cx, cz int32) bool {
					dx, dz := int(cx)-x>>4, int(cz)-z>>4
					return dx*dx+dz*dz <= view*view
				}
				for at, on := range a.World.chunks {
					if !on || !near(at[0], at[1]) {
						continue
					}
					seen++
					if a.World.biomes[at] != b.World.biomes[at] {
						differ("biomes of chunk %v", at)
					}
					for bx := range 16 {
						for bz := range 16 {
							for y := -64; y < 160; y++ {
								px, pz := int(at[0])*16+bx, int(at[1])*16+bz
								if p, q := a.World.Block(px, y, pz), b.World.Block(px, y, pz); p != q || a.World.Extra(px, y, pz) != b.World.Extra(px, y, pz) {
									// (Rock that nobody sees may be left out for one of them.)
									if a.World.Hidden(px, y, pz) && b.World.Hidden(px, y, pz) {
										continue
									}
									differ("block %d %d %d: %x and %x", px, y, pz, p, q)
								}
							}
						}
					}
				}
				for at, p := range a.World.Actors {
					if q := b.World.Actors[at]; near(at[0]>>4, at[2]>>4) && !reflect.DeepEqual(p, q) {
						// (What was told of a block that is gone stays with who was there.)
						if a.World.Block(int(at[0]), int(at[1]), int(at[2])) != airHash {
							differ("block actor at %v: %v and %v", at, p, q)
						}
					}
				}
				for i, c := range both {
					for id, p := range c.Ents {
						if q := both[1-i].Ents[id]; q == nil && !strings.HasSuffix(p.Type, "player") {
							differ("%s has %s at %v, %s does not", c.Name, p.Type, p.Pos, both[1-i].Name)
						}
					}
				}
				if unlike > 0 {
					bad++
					fmt.Printf("place %d (%d %d): %d differences, such as %s\n", n, x, z, unlike, first)
				}
				for _, w := range []*World{a.World, b.World} {
					for _, p := range w.Problems {
						bad++
						fmt.Println("problem:", p)
					}
					w.Problems = nil
				}
			})
		})
		s.Console("tick unfreeze")
	}
	k.mu.Lock()
	fmt.Printf("%d places, %d chunks compared, %d places or packets wrong; %d parts named, %d lacked, %d came (%d twice, %d unasked)\n", places, seen, bad, k.Named, k.Lacked, k.Got, k.Twice, k.Unasked)
	k.mu.Unlock()
	if bad > 0 {
		return 1
	}
	return 0
}
