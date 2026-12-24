package main

// cavefly: what a Bedrock player sees change who flies fast through a large cave. Caves are
// solid rock in chunks that are shown from afar, and become caves when the player comes near:
// that must happen before they come into sight.
//
// Looks for the longest way through wide caves on a second server that has the same seed and no
// far terrain, flies it on the first one, and looks in 1,500 directions at every step: how many
// of these looks end at plain rock where the real cave has none (at most 1 in 2,000 may, as a
// cave far off can show through a gap too narrow for the server's own looks), and how many
// sections change while they are in sight.
//
//	nethernet_bot cavefly raknet:HOST:PORT HOST:RCON raknet:REFHOST:PORT REFHOST:RCON [view, default 32] [blocks a second, default 20] [most blocks to fly, default 300] [center x] [center z]

import (
	"fmt"
	"math"
	"sort"
	"time"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

type cell [3]int32

// block is what the player has at a place; false: no chunk there.
func (w *walker) block(c cell) (uint32, bool) {
	ch := w.have[protocol.ChunkPos{c[0] >> 4, c[2] >> 4}]
	y := c[1] + 64
	if ch == nil || y < 0 || y >= 384 {
		return 0, false
	}
	s := ch[y>>4]
	if s == nil {
		return airID, true
	}
	return s[(c[0]&15)<<8|(c[2]&15)<<4|y&15], true
}

// look follows a ray to the first block that is not air, at most `far` blocks away.
func (w *walker) look(from [3]float64, dir [3]float64, far float64) (cell, float64, bool) {
	var at cell
	var step [3]int32
	var next, each [3]float64
	for i := range at {
		at[i] = int32(math.Floor(from[i]))
		each[i] = math.Inf(1)
		next[i] = math.Inf(1)
		if dir[i] > 0 {
			step[i], each[i] = 1, 1/dir[i]
			next[i] = (float64(at[i]) + 1 - from[i]) / dir[i]
		} else if dir[i] < 0 {
			step[i], each[i] = -1, -1/dir[i]
			next[i] = (float64(at[i]) - from[i]) / dir[i]
		}
	}
	d := 0.0
	for d < far {
		id, there := w.block(at)
		if !there {
			return at, d, false
		}
		if id != airID {
			return at, d, true
		}
		a := 0
		if next[1] < next[a] {
			a = 1
		}
		if next[2] < next[a] {
			a = 2
		}
		d = next[a]
		next[a] += each[a]
		at[a] += step[a]
	}
	return at, far, false
}

// caveWay is the longest way through places with two blocks of air all around, in the dark.
func (w *walker) caveWay(center protocol.ChunkPos, r int32, most int) []cell {
	free := map[cell]bool{}
	const lowest, highest = -56, 30
	n := r*2*16 + 16
	x0, z0 := (center[0]-r)*16, (center[1]-r)*16
	// Every second place each way is enough.
	for x := int32(0); x < n; x += 2 {
		for z := int32(0); z < n; z += 2 {
		next:
			for y := int32(lowest); y < highest; y += 2 {
				c := cell{x0 + x, y, z0 + z}
				for i := int32(0); i < 125; i++ {
					if id, ok := w.block(cell{c[0] + i%5 - 2, c[1] + i/5%5 - 2, c[2] + i/25 - 2}); !ok || id != airID {
						continue next
					}
				}
				free[c] = true
			}
		}
	}
	// The place farthest from any, and then the one farthest from that.
	spread := func(from cell, seen map[cell]cell) cell {
		list := []cell{from}
		seen[from] = from
		for i := 0; i < len(list); i++ {
			for a := 0; a < 3; a++ {
				for _, d := range []int32{-2, 2} {
					c := list[i]
					c[a] += d
					if _, was := seen[c]; free[c] && !was {
						seen[c] = list[i]
						list = append(list, c)
					}
				}
			}
		}
		return list[len(list)-1]
	}
	var best []cell
	done := map[cell]bool{}
	// (In a fixed order, so that the same land gives the same way.)
	all := make([]cell, 0, len(free))
	for c := range free {
		all = append(all, c)
	}
	sort.Slice(all, func(i, j int) bool {
		a, b := all[i], all[j]
		return a[0] < b[0] || a[0] == b[0] && (a[1] < b[1] || a[1] == b[1] && a[2] < b[2])
	})
	for _, c := range all {
		if done[c] {
			continue
		}
		group := map[cell]cell{}
		end := spread(c, group)
		for g := range group {
			done[g] = true
		}
		back := map[cell]cell{}
		at := spread(end, back)
		way := []cell{at}
		for back[at] != at {
			at = back[at]
			way = append(way, at)
		}
		if len(way) > len(best) {
			best = way
		}
	}
	if len(best)*2 > most {
		best = best[:most/2]
	}
	return best
}

func caveFly(url, rconAddr, refURL, refRcon string, view, speed, most, cx, cz int32) error {
	const refView = 20
	ref, err := joinWalk(refURL, "RefBot", refView)
	if err != nil {
		return fmt.Errorf("reference: %w", err)
	}
	defer ref.conn.Close()
	never := func() bool { return false }
	go func() { _, _ = rcon(refRcon, "gamemode spectator RefBot") }()
	if _, err := rcon(refRcon, fmt.Sprintf("tp RefBot %d 100 %d", cx, cz)); err != nil {
		return fmt.Errorf("reference rcon: %w", err)
	}
	ref.center = protocol.ChunkPos{cx >> 4, cz >> 4}
	_ = ref.conn.WritePacket(&packet.RequestChunkRadius{ChunkRadius: refView, MaxChunkRadius: refView})
	ref.read(func() bool {
		n := 0
		for p := range ref.have {
			if cheb(p, ref.center) <= refView {
				n++
			}
		}
		return n >= circle(refView)
	}, time.Now().Add(120*time.Second))
	ref.read(never, time.Now().Add(2*time.Second))
	way := ref.caveWay(ref.center, 9, int(most))
	if len(way) < 20 {
		return fmt.Errorf("no large cave around %d %d", cx, cz)
	}
	fmt.Printf("a way of %d blocks from %v to %v\n", len(way)*2, way[0], way[len(way)-1])

	w, err := joinWalk(url, "CaveBot", view)
	if err != nil {
		return err
	}
	defer w.conn.Close()
	if _, err := rcon(rconAddr, "gamemode spectator CaveBot"); err != nil {
		return fmt.Errorf("rcon: %w", err)
	}
	tp := func(c cell) error {
		_, err := rcon(rconAddr, fmt.Sprintf("tp CaveBot %d %d %d", c[0], c[1]-1, c[2]))
		w.center = protocol.ChunkPos{c[0] >> 4, c[2] >> 4}
		return err
	}
	if err := tp(way[0]); err != nil {
		return err
	}
	_ = w.conn.WritePacket(&packet.RequestChunkRadius{ChunkRadius: view, MaxChunkRadius: uint8(view)})
	w.read(func() bool {
		n := 0
		for p := range w.have {
			dx, dz := p[0]-w.center[0], p[1]-w.center[1]
			if dx*dx+dz*dz <= view*view {
				n++
			}
		}
		return n >= circle(view)
	}, time.Now().Add(150*time.Second))
	w.read(never, time.Now().Add(5*time.Second))
	w.again, w.updates, w.most, w.chunks, w.radii = map[int32]int{}, 0, 0, 0, 0

	const looks = 1500
	var dirs [looks][3]float64
	for i := range dirs {
		y := 1 - 2*(float64(i)+0.5)/looks
		a := math.Pi * (1 + math.Sqrt(5)) * float64(i)
		dirs[i] = [3]float64{math.Cos(a) * math.Sqrt(1-y*y), y, math.Sin(a) * math.Sqrt(1-y*y)}
	}
	// What each step saw, by the distance of what it saw wrongly.
	wrong, total, steps, worst, farthest := map[int]int{}, 0, 0, 0, 0.0
	sections := map[cell]int{}
	w.touched = func(p protocol.BlockPos) { sections[cell{p[0] >> 4, p[1] >> 4, p[2] >> 4}]++ }
	var line []int
	inSight, changes := 0, 0
	start := time.Now()
	for i := 0; i < len(way); i++ {
		if err := tp(way[i]); err != nil {
			return err
		}
		eye := [3]float64{float64(way[i][0]) + 0.5, float64(way[i][1]) + 0.5, float64(way[i][2]) + 0.5}
		clear(sections)
		// What is in sight before the changes of this step.
		visible := map[cell]bool{}
		bad := 0
		for _, d := range dirs {
			hit, far, ok := ref.look(eye, d, 224)
			if !ok {
				continue
			}
			mine, near, _ := w.look(eye, d, 224)
			farthest = max(farthest, far)
			total++
			// (Water and lava flow only where players are, so they may stand elsewhere here.)
			a, _ := w.block(mine)
			if b, _ := ref.block(mine); plain(a) && b == airID {
				bad++
				wrong[int(near)/16*16]++
			}
			for _, c := range []cell{mine, hit} {
				visible[cell{c[0] >> 4, c[1] >> 4, c[2] >> 4}] = true
			}
		}
		steps++
		worst = max(worst, bad)
		line = append(line, bad)
		w.read(never, start.Add(time.Duration(i+1)*2*time.Second/time.Duration(speed)))
		for s := range sections {
			changes++
			if visible[s] {
				inSight++
			}
		}
	}
	w.touched = nil
	fmt.Println("looks that end wrongly, step by step:", line)
	if w.bad != nil {
		return w.bad
	}
	again := 0
	for _, n := range w.again {
		again += n
	}
	sum := 0
	for _, n := range wrong {
		sum += n
	}
	fmt.Printf("%d steps in %.1f s; the cave is up to %.0f blocks deep\n", steps, time.Since(start).Seconds(), farthest)
	fmt.Printf("%.2f%% of the looks end at rock that is none (at worst %.1f%% of one step's); by distance: %v\n", 100*float64(sum)/float64(total), 100*float64(worst)/looks, wrong)
	fmt.Printf("%d changes of sections, %d of them in sight; %d blocks told of, at most %d in 50 ms; %d chunks came, %d again %v; the view distance changed %d times\n", changes, inSight, w.updates, w.most, w.chunks, again, w.again, w.radii)
	if again > 0 || sum*2000 > total {
		return fmt.Errorf("the player sees rock turn into cave")
	}
	fmt.Println("PASS cavefly")
	return nil
}
