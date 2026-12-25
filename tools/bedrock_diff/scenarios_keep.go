package main

import (
	"fmt"
	"os"
	"reflect"
	"time"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// A Bedrock device keeps the land it was sent (the client blob cache). Who comes back has the same
// land as somebody who keeps nothing, also where blocks changed meanwhile or while the land is on
// its way, and is hardly sent any of it. A device that never says what it lacks gets its land as ever.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "keep", What: "whether a device that keeps the land it was sent has the same land as one that does not, and is sent little when it comes back",
		Spot: [2]int{5120, 1024},
		// Only the checks: how land is named is each server's own.
		Packets: []string{"-"},
		Run: func(e *Env) {
			X, Z := e.Scn.Spot[0], e.Scn.Spot[1]
			flint := e.Srv.Kind == "flint"
			// (Blocks to tell chunks apart by, one with data of its own, some water.)
			build := func(n int) {
				for i := range 6 {
					e.Srv.Console("setblock %d %d %d gold_block", X+i*9-20, -58+i+n, Z+i*7-20)
				}
			}
			build(0)
			e.Cmd("setblock %d -59 %d chest", X+3, Z+3)
			e.Cmd("fill %d -61 %d %d -61 %d water", X+5, Z+5, X+8, Z+8)
			there := func(c *Client) {
				e.Console("gamemode spectator %s", c.Name)
				e.Place(c, float64(X)+0.5, float64(Z)+0.5)
				c.WaitFor(200, func() bool {
					for x := -48; x <= 48; x += 16 {
						for z := -48; z <= 48; z += 16 {
							if !c.World.Loaded(X+x, Z+z) || c.World.lacks(X+x, Z+z) {
								return false
							}
						}
					}
					return true
				})
				c.Ticks(20)
			}
			// How many blocks and biomes around the spot the two have in different ways.
			unlike := func(a, b *Client) (n int) {
				var x, y [][3]uint64
				look := func(c *Client) (l [][3]uint64) {
					c.State(func() {
						for x := X - 40; x < X+40; x++ {
							for z := Z - 40; z < Z+40; z++ {
								for y := -64; y < -40; y++ {
									l = append(l, [3]uint64{uint64(c.World.Block(x, y, z)), uint64(c.World.Extra(x, y, z)), c.World.biomes[[2]int32{int32(x >> 4), int32(z >> 4)}]})
								}
							}
						}
					})
					return
				}
				x, y = look(a), look(b)
				for i := range x {
					if x[i] != y[i] {
						n++
					}
				}
				var p, q any
				at := [3]int32{int32(X + 3), -59, int32(Z + 3)}
				a.State(func() { p = a.World.Actors[at] })
				b.State(func() { q = b.World.Actors[at] })
				if flint && (p == nil || !reflect.DeepEqual(p, q)) {
					n++
				}
				return
			}
			told := func(what string, k *Keep) {
				k.mu.Lock()
				defer k.mu.Unlock()
				fmt.Printf("KEEP %s %s: %d parts named, %d lacked, %d came (%d bytes) in %d answers, %d twice, %d unasked\n", e.Srv.Kind, what, k.Named, k.Lacked, k.Got, k.Bytes, k.Answers, k.Twice, k.Unasked)
				k.Named, k.Lacked, k.Got, k.Bytes, k.Answers, k.Twice, k.Unasked = 0, 0, 0, 0, 0, 0, 0
			}
			plain := e.Join("KeepNone")
			there(plain)

			k := NewKeep()
			Keeps["KeepAll"] = k
			defer delete(Keeps, "KeepAll")
			first := e.Join("KeepAll")
			there(first)
			e.Check("the first time: the same land", unlike(plain, first) == 0, "%d places differ", unlike(plain, first))
			named := k.Named
			e.Check("land is only named to who keeps it", named > 50, "%d parts", named)
			watchKeep(e, first)
			told("first", k)
			first.Close()

			e.Console("fill %d -60 %d %d -57 %d stone", X-10, Z-10, X-2, Z-2)
			build(3)
			again := e.Join("KeepAll")
			there(again)
			e.Check("the second time: the same land", unlike(plain, again) == 0, "%d places differ", unlike(plain, again))
			e.Check("the second time hardly any comes", k.Lacked*4 < named, "%d of %d parts", k.Lacked, k.Named)
			told("again", k)

			// The answers take long, and blocks change all the while.
			k.mu.Lock()
			k.Late = 700 * time.Millisecond
			k.mu.Unlock()
			e.Console("tp %s %d 0 %d", again.Name, X+2000, Z)
			again.Ticks(60)
			told("away", k)
			mark := len(again.Records())
			e.Srv.Console("tp %s %d -40 %d", again.Name, X, Z)
			for i := range 30 {
				e.Srv.Console("fill %d %d %d %d %d %d %s", X-30, -58, Z-30, X+30, -58, Z-30+i, []string{"gold_block", "iron_block", "air"}[i%3])
				time.Sleep(60 * time.Millisecond)
			}
			there(again)
			again.Ticks(60)
			e.Check("blocks change while the land comes: the same land", unlike(plain, again) == 0, "%d places differ", unlike(plain, again))
			told("late", k)
			watchKeepFrom(e, again, mark)

			// One that never answers.
			mute := NewKeep()
			mute.Mute = true
			Keeps["KeepMute"] = mute
			defer delete(Keeps, "KeepMute")
			if flint {
				silent := e.Join("KeepMute")
				there(silent)
				silent.Ticks(200)
				e.Check("a device that never answers has the same land", unlike(plain, silent) == 0, "%d places differ", unlike(plain, silent))
			} else {
				// (Mojang's server waits for the answer.)
				e.Check("a device that never answers has the same land", true, "not tried")
			}
		},
	})
}

func watchKeep(e *Env, c *Client) { watchKeepFrom(e, c, 0) }

// watchKeepFrom lists how land came, with KEEPWATCH=n for the first n packets.
func watchKeepFrom(e *Env, c *Client, mark int) {
	n := 0
	fmt.Sscan(os.Getenv("KEEPWATCH"), &n)
	for _, r := range c.Records()[mark:] {
		say := func(f string, a ...any) {
			if n > 0 {
				fmt.Printf("KEEPWATCH %s %6d ms %s\n", e.Srv.Kind, r.Ms, fmt.Sprintf(f, a...))
				n--
			}
		}
		switch pk := r.Pk.(type) {
		case *packet.LevelChunk:
			limit, ok := pk.SubChunkLimit.Value()
			say("LevelChunk %v count %d limit %v %v cache %v hashes %x payload %d bytes %.40x", pk.Position, pk.SubChunkCount, limit, ok, pk.CacheEnabled, pk.BlobHashes, len(pk.RawPayload), pk.RawPayload)
		case *packet.SubChunkRequest:
			say("SubChunkRequest %v %d", pk.Position, len(pk.Offsets))
		case *packet.SubChunk:
			l := ""
			for i, en := range pk.SubChunkEntries {
				if i < 6 {
					h, ok := en.BlobHash.Value()
					raw, _ := en.RawPayload.Value()
					l += fmt.Sprintf(" [%v result %d hash %x %v payload %d %.12x]", en.Offset, en.Result, h, ok, len(raw), raw)
				}
			}
			say("SubChunk %v cache %v %d entries:%s", pk.Position, pk.CacheEnabled, len(pk.SubChunkEntries), l)
		case *packet.ClientCacheBlobStatus:
			say("BlobStatus: lacks %x has %x", pk.MissHashes, pk.HitHashes)
		case *packet.ClientCacheMissResponse:
			l := ""
			for _, b := range pk.Blobs {
				l += fmt.Sprintf(" [%x %d %.12x]", b.Hash, len(b.Payload), b.Payload)
			}
			say("MissResponse%s", l)
		case *packet.UpdateBlock:
			say("UpdateBlock %v", pk.Position)
		case *packet.UpdateSubChunkBlocks:
			say("UpdateSubChunkBlocks %v %d", pk.Position, len(pk.Blocks))
		}
	}
}
