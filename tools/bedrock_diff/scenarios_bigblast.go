package main

import (
	"fmt"
	"maps"
	"os"
	"slices"
	"strconv"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "bigblast", What: "a cube of TNT (SIDE=10 blocks wide) on rock sets itself off: what a player is told of it in each quarter of a second (run with -only)",
		Measure: true, Spot: [2]int{5600, 1024},
		Run: func(e *Env) {
			side, _ := strconv.Atoi(os.Getenv("SIDE"))
			if side == 0 {
				side = 10
			}
			c := e.Join("Watcher")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Console("gamemode creative Watcher")
			e.Place(c, float64(x)+0.5, float64(z)+26.5)
			c.Ticks(60)
			for y := -60; y < -49; y += 5 {
				e.Cmd("fill %d %d %d %d %d %d stone", x-24, y, z-24, x+23, min(y+4, -50), z+23)
			}
			e.Cmd("fill %d -49 %d %d %d %d tnt", x-side/2, z-side/2, x+(side-1)/2, -50+side, z+(side-1)/2)
			c.Ticks(60)
			mark := c.seq()
			e.Phase("blast")
			e.Cmd("setblock %d -49 %d redstone_block", x+(side-1)/2+1, z)
			c.Ticks(400)
			e.Check("told", true, "%s", c.blastOf(mark))
		},
	})
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "bigsand", What: "two layers of sand (SIDE=20 blocks wide) lose what held them: what a player is told in each quarter of a second (run with -only)",
		Measure: true, Spot: [2]int{5600, 1536},
		Run: func(e *Env) {
			side, _ := strconv.Atoi(os.Getenv("SIDE"))
			if side == 0 {
				side = 20
			}
			c := e.Join("Watcher")
			x, z := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Console("gamemode creative Watcher")
			e.Place(c, float64(x)+0.5, float64(z)+float64(side)/2+12.5)
			c.Ticks(60)
			e.Cmd("fill %d -36 %d %d -36 %d glass", x-side/2, z-side/2, x+(side-1)/2, z+(side-1)/2)
			e.Cmd("fill %d -35 %d %d -34 %d sand", x-side/2, z-side/2, x+(side-1)/2, z+(side-1)/2)
			c.Ticks(60)
			mark := c.seq()
			e.Phase("fall")
			e.Cmd("fill %d -36 %d %d -36 %d air", x-side/2, z-side/2, x+(side-1)/2, z+(side-1)/2)
			c.Ticks(160)
			e.Check("told", true, "%s", c.blastOf(mark))
		},
	})
}

// blastOf sums up what came since `mark`, a quarter of a second to a line.
func (c *Client) blastOf(mark int) string {
	c.mu.Lock()
	defer c.mu.Unlock()
	type share struct {
		n     map[string]int
		bytes int
	}
	shares := map[int64]*share{}
	from := int64(-1)
	for _, r := range c.recs[mark:] {
		if !r.FromServer || r.Pk == nil {
			continue
		}
		if from < 0 {
			from = r.Ms
		}
		s := shares[(r.Ms-from)/250]
		if s == nil {
			s = &share{n: map[string]int{}}
			shares[(r.Ms-from)/250] = s
		}
		name := strings.TrimPrefix(fmt.Sprintf("%T", r.Pk), "*packet.")
		switch p := r.Pk.(type) {
		case *packet.UpdateBlock:
			name += fmt.Sprintf("/%d", p.Flags)
		case *packet.LevelEvent:
			name += fmt.Sprintf("/%d", p.EventType)
		case *packet.LevelEventGeneric:
			name += fmt.Sprintf("/%d", p.EventID)
		case *packet.LevelSoundEvent:
			name += fmt.Sprintf("/%v", p.SoundType)
		case *packet.UpdateSubChunkBlocks:
			s.n["blocks in UpdateSubChunkBlocks"] += len(p.Blocks) + len(p.Extra)
		}
		s.n[name]++
		s.bytes += len(r.Payload)
	}
	var out strings.Builder
	for _, at := range slices.Sorted(maps.Keys(shares)) {
		s := shares[at]
		fmt.Fprintf(&out, "\n  %5.2f s %7d B", float64(at)/4, s.bytes)
		for _, name := range slices.Sorted(maps.Keys(s.n)) {
			fmt.Fprintf(&out, "  %s x%d", name, s.n[name])
		}
	}
	return out.String()
}
