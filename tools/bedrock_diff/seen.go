package main

import (
	"context"
	"encoding/binary"
	"flag"
	"fmt"
	"log/slog"
	"math/rand/v2"
	"os"
	"path/filepath"
	"time"
)

// Rock is what a server may leave out where nobody sees it (`plain_buried_rock`), by network id.
var rockHashes = func() map[uint32]bool {
	all := map[uint32]bool{}
	for _, n := range []string{
		"stone", "granite", "diorite", "andesite", "tuff", "calcite", "dripstone_block", "cobblestone", "mossy_cobblestone",
		"dirt", "coarse_dirt", "dirt_with_roots", "clay", "gravel", "sand", "red_sand", "sandstone", "red_sandstone", "obsidian",
		"coal_ore", "iron_ore", "copper_ore", "gold_ore", "redstone_ore", "emerald_ore", "lapis_ore", "diamond_ore",
		"deepslate_coal_ore", "deepslate_iron_ore", "deepslate_copper_ore", "deepslate_gold_ore", "deepslate_redstone_ore",
		"deepslate_emerald_ore", "deepslate_lapis_ore", "deepslate_diamond_ore", "raw_iron_block", "raw_copper_block",
		"infested_stone", "amethyst_block", "smooth_basalt", "netherrack", "quartz_ore", "nether_gold_ore", "ancient_debris",
		"blackstone", "soul_soil", "end_stone", "packed_ice", "blue_ice", "snow", "hardened_clay", "white_terracotta",
		"orange_terracotta", "yellow_terracotta", "brown_terracotta", "red_terracotta", "light_gray_terracotta",
	} {
		all[blockHash("minecraft:"+n)] = true
	}
	for _, n := range []string{"deepslate", "basalt", "infested_deepslate"} {
		for _, axis := range []string{"x", "y", "z"} {
			all[stateHash("minecraft:"+n, "pillar_axis", 8, append([]byte{1, 0}, axis...))] = true
		}
	}
	all[stateHash("minecraft:bedrock", "infiniburn_bit", 1, []byte{0})] = true
	return all
}()

// stateHash is `blockHash` for a block with one state: its NBT type and value.
func stateHash(name, state string, kind byte, value []byte) uint32 {
	var d []byte
	str := func(s string) {
		d = binary.LittleEndian.AppendUint16(d, uint16(len(s)))
		d = append(d, s...)
	}
	d = append(d, 10, 0, 0, 8)
	str("name")
	str(name)
	d = append(d, 10)
	str("states")
	d = append(d, kind)
	str(state)
	d = append(append(d, value...), 0, 0)
	h := uint32(0x811c9dc5)
	for _, b := range d {
		h = (h ^ uint32(b)) * 0x01000193
	}
	return h
}

// OpenIn reports whether a block of rock has a side that is not covered by rock, in both of two worlds. (Where
// new land meets other new land, what grows over the edge goes by which was made first: it may differ.)
func (w *World) OpenIn(o *World, x, y, z int) bool {
	for _, s := range [6][3]int{{1}, {-1}, {0, 1}, {0, -1}, {0, 0, 1}, {0, 0, -1}} {
		px, py, pz := x+s[0], y+s[1], z+s[2]
		if py >= -64 && w.Loaded(px, pz) && o.Loaded(px, pz) && !rockHashes[w.Block(px, py, pz)] && !rockHashes[o.Block(px, py, pz)] {
			return true
		}
	}
	return false
}

// Hidden reports whether a block of rock has nothing but rock around it, so that no game draws it. (What
// lies beyond the land a client has is not looked at.)
func (w *World) Hidden(x, y, z int) bool {
	for _, s := range [7][3]int{{}, {1}, {-1}, {0, 1}, {0, -1}, {0, 0, 1}, {0, 0, -1}} {
		if !rockHashes[w.Block(x+s[0], y+s[1], z+s[2])] && w.Loaded(x+s[0], z+s[2]) && y+s[1] >= -64 {
			return false
		}
	}
	return true
}

// seen compares what a spectator sees of a world that leaves out hidden rock with one that does not: they
// go to the same places, in the air and in the rock, while the same holes are made around them.
func seen(args []string) int {
	fs := flag.NewFlagSet("seen", flag.ExitOnError)
	flint := fs.String("flint", "", "Flint binary")
	land := fs.String("land", "", "a world folder with natural land")
	places := fs.Int("places", 30, "how many places")
	seed := fs.Int("seed", 1, "another seed, other places")
	view := fs.Int("view", 5, "the servers' view distance")
	out := fs.String("out", "bedrock_seen_out", "directory for the servers")
	_ = fs.Parse(args)
	if *flint == "" || *land == "" {
		usage()
	}
	Land = *land
	_ = os.Setenv("BEDROCK_DIFF_VIEW", fmt.Sprint(*view))
	_ = os.Setenv("BEDROCK_DIFF_FLINT_CONFIG", os.Getenv("BEDROCK_DIFF_FLINT_CONFIG")+"\n[tuning]\nadaptive = false\n[far_terrain]\nenabled = false\n")
	log := slog.New(slog.NewTextHandler(os.Stderr, &slog.HandlerOptions{Level: slog.LevelError + 4}))
	var servers [2]*Server
	var both [2]*Client
	hows := []string{"off", "on"}
	if os.Getenv("SEEN_BOTH") != "" { // (what differs without it)
		hows[1] = os.Getenv("SEEN_BOTH")
	}
	for i, how := range hows {
		_ = os.Setenv("BEDROCK_DIFF_BURY", how)
		s, err := StartFlint(*flint, filepath.Join(*out, fmt.Sprint(i, how)), freePorts(24000+i*100, 1))
		if err != nil {
			fmt.Println("FAIL:", err)
			return 1
		}
		defer s.Stop()
		servers[i] = s
		c, err := Dial(context.Background(), "flint", s.URL, "Looker", log)
		if err != nil {
			fmt.Println("FAIL:", err)
			return 1
		}
		defer c.Close()
		both[i] = c
	}
	console := func(f string, v ...any) {
		for _, s := range servers {
			s.Console(f, v...)
		}
	}
	console("gamemode spectator Looker")
	console("gamerule random_tick_speed 0")
	console("gamerule spawn_mobs false")
	console("tick freeze")
	dice := rand.New(rand.NewPCG(11, uint64(*seed)))
	bad, blocks, left, grown := 0, 0, 0, map[[2]string]int{}
	for n := range *places {
		x, y, z := dice.IntN(160)-80, dice.IntN(150)-60, dice.IntN(160)-80
		console("tp Looker %d %d %d", x, y, z)
		for range 30 {
			ax, ay, az := x+dice.IntN(60)-30, y+dice.IntN(30)-15, z+dice.IntN(60)-30
			what := []string{"air", "air", "glass", "iron_ore", "stone"}[dice.IntN(5)]
			// (Where there is no land yet nothing can be filled, and each server has it at another moment.)
			for _, c := range both {
				c.WaitFor(200, func() bool {
					return c.World.Loaded(ax, az) && c.World.Loaded(ax+5, az+5) && c.World.Loaded(ax+5, az) && c.World.Loaded(ax, az+5)
				})
			}
			console("fill %d %d %d %d %d %d %s", ax, ay, az, ax+dice.IntN(5), ay+dice.IntN(5), az+dice.IntN(5), what)
			time.Sleep(time.Duration(dice.IntN(30)) * time.Millisecond)
		}
		for _, c := range both {
			if !c.WaitFor(400, func() bool {
				for dx := -*view; dx <= *view; dx++ {
					for dz := -*view; dz <= *view; dz++ {
						if dx*dx+dz*dz <= *view**view && !c.World.Loaded(x+dx*16, z+dz*16) {
							return false
						}
					}
				}
				return true
			}) {
				fmt.Printf("place %d: the land did not come\n", n)
				bad++
			}
		}
		// Until no more land comes.
		for had := -1; ; {
			time.Sleep(700 * time.Millisecond)
			now := 0
			for _, c := range both {
				c.State(func() { now += len(c.World.chunks) })
			}
			if now == had {
				break
			}
			had = now
		}
		a, b := both[0], both[1]
		a.State(func() {
			b.State(func() {
				// (A game lets go of chunks out of view by itself.)
				for _, w := range []*World{a.World, b.World} {
					for at := range w.chunks {
						if dx, dz := at[0]-w.middle[0], at[1]-w.middle[1]; dx*dx+dz*dz > (w.around+1)*(w.around+1) {
							delete(w.chunks, at)
						}
					}
				}
				wrong, first := 0, ""
				for at, on := range a.World.chunks {
					if !on || !b.World.chunks[at] {
						continue
					}
					for i := range 256 {
						px, pz := int(at[0])*16+i&15, int(at[1])*16+i>>4
						for py := -64; py < 200; py++ {
							p, q := a.World.Block(px, py, pz), b.World.Block(px, py, pz)
							blocks++
							if p == q && a.World.Extra(px, py, pz) == b.World.Extra(px, py, pz) {
								continue
							}
							if !rockHashes[p] || !rockHashes[q] {
								// (Grass that grew, water that ran before the ticks stood still.)
								grown[[2]string{a.World.Column(px, pz, py, py), b.World.Column(px, pz, py, py)}]++
								continue
							}
							left++
							close := max(px-x, x-px, py-y, y-py, pz-z, z-pz) <= 10
							if close || a.World.OpenIn(b.World, px, py, pz) {
								if wrong++; wrong == 1 {
									first = fmt.Sprintf("%d %d %d (%d blocks from the player): %s and %s", px, py, pz, max(px-x, x-px, py-y, y-py, pz-z, z-pz), a.World.Column(px, pz, py, py), b.World.Column(px, pz, py, py))
									for _, s := range [6][3]int{{1}, {-1}, {0, 1}, {0, -1}, {0, 0, 1}, {0, 0, -1}} {
										first += fmt.Sprintf("; beside %v %s", s, a.World.Column(px+s[0], pz+s[2], py+s[1], py+s[1])+" and "+b.World.Column(px+s[0], pz+s[2], py+s[1], py+s[1]))
									}
								}
							}
						}
					}
				}
				if wrong > 0 {
					bad++
					fmt.Printf("place %d (%d %d %d): %d blocks are seen as they are not, such as %s\n", n, x, y, z, wrong, first)
				}
			})
		})
	}
	fmt.Printf("%d places, %d blocks compared, %d left out where nobody sees them, %d pairs that are no rock; %d places wrong\n", *places, blocks, left, len(grown), bad)
	fmt.Println(grown)
	if bad > 0 {
		return 1
	}
	return 0
}
