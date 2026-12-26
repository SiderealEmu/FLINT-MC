package main

import (
	"fmt"
	"slices"
	"strings"
)

// Borders, if set, is given the biomes of each chunk that comes: one storage per sub-chunk, nil
// where it is the same as the one below.
var Borders func(cx, cz int32, subs int, stores []*[4096]uint32)

// How the biomes in Mojang's chunks are laid out where two of them meet: whether they change with the height,
// and whether their borders are frayed. A measurement: run with -only borders, NATURAL=1 has
// the servers make natural land.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "borders", What: "a measurement: how the biomes of natural land lie in chunks (run with -only and NATURAL=1)",
		Measure: true,
		Packets: []string{"-"},
		Run: func(e *Env) {
			type tally struct{ same, one, several, columns, quads, twice int }
			by := map[int]*tally{}
			chunks, bordered := 0, 0
			shown := 0
			// How many sub-chunks above the highest one sent still have biomes of their own.
			above := map[int]int{}
			Borders = func(cx, cz int32, subs int, stores []*[4096]uint32) {
				chunks++
				own := 0
				for i, s := range stores {
					if s != nil {
						own = i + 1
					}
				}
				above[own-subs]++
				any := false
				var last *[4096]uint32
				for i, s := range stores {
					t := by[i]
					if t == nil {
						t = &tally{}
						by[i] = t
					}
					if s == nil {
						t.same++
						continue
					}
					if last != nil && *last == *s {
						t.twice++
					}
					last = s
					if !slices.ContainsFunc(s[:], func(v uint32) bool { return v != s[0] }) {
						t.one++
						continue
					}
					any = true
					t.several++
					// (x, z, y from the outermost in.)
					at := func(x, y, z int) uint32 { return s[x<<8|z<<4|y] }
					columns, quads := true, true
					for x := range 16 {
						for z := range 16 {
							for y := range 16 {
								columns = columns && at(x, y, z) == at(x, 0, z)
								quads = quads && at(x, y, z) == at(x&^3, y&^3, z&^3)
							}
						}
					}
					if columns {
						t.columns++
					}
					if quads {
						t.quads++
					}
					if shown < 12 && (i == 8 || i == 9 || i == 14) {
						shown++
						var b strings.Builder
						for _, y := range []int{0, 7, 15} {
							fmt.Fprintf(&b, "\n  height %d:", y)
							for z := range 16 {
								b.WriteString("\n   ")
								for x := range 16 {
									fmt.Fprintf(&b, " %3d", at(x, y, z))
								}
							}
						}
						fmt.Printf("BORDERS %s chunk %d %d sub-chunk %d%s\n", e.Srv.Kind, cx, cz, i, b.String())
					}
				}
				if any {
					bordered++
				}
			}
			defer func() { Borders = nil }()
			c := e.Join("Surveyor")
			e.Srv.Console("gamemode spectator %s", c.Name)
			for i := range 12 {
				e.Srv.Console("tp %s %d 150 %d", c.Name, 1500*(i%4)+700, 1500*(i/4)+700)
				c.Ticks(160)
			}
			fmt.Printf("BORDERS %s: %d chunks, %d with several biomes; own ones end so far above the blocks: %v\n", e.Srv.Kind, chunks, bordered, above)
			for i := range 24 {
				if t := by[i]; t != nil {
					fmt.Printf("BORDERS %s sub-chunk %2d: %4d as below, %4d one biome, %4d several, of these %d the same at every height, %d in cubes of 4; %d sent although as below\n", e.Srv.Kind, i, t.same, t.one, t.several, t.columns, t.quads, t.twice)
				}
			}
			e.Check("chunks came", chunks > 100, "%d", chunks)
		},
	})
}
