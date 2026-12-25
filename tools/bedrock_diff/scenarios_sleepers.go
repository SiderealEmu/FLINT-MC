package main

import (
	"fmt"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Who is told how many sleep: the level events 9800 and 9801 (what the screen of a Bedrock player
// in bed counts by), words, and the time.

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "sleepers", What: "three players go to bed, get up, die, travel and leave: what each is told of how many sleep (run with -only)",
		Measure: true, Spot: [2]int{2380, 960},
		Run: func(e *Env) {
			flint := e.Srv.Kind == "flint"
			x, z := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			all := map[string]*Client{}
			marks := map[string]int{}
			var names []string
			tell := func(phase string) {
				for _, n := range names {
					c := all[n]
					var out []string
					c.State(func() {
						for _, r := range c.recs[marks[n]:] {
							switch p := r.Pk.(type) {
							case *packet.LevelEventGeneric:
								out = append(out, fmt.Sprintf("event %d %s", p.EventID, numbers(p.SerialisedEventData)))
							case *packet.Text:
								if !strings.Contains(p.Message, "commands.") {
									out = append(out, fmt.Sprintf("text %d %s %v", p.TextType, p.Message, p.Parameters))
								}
							case *packet.SetTitle:
								out = append(out, fmt.Sprintf("title %d %s", p.ActionType, p.Text))
							}
						}
						marks[n] = len(c.recs)
					})
					e.Check(phase+", "+n, true, "%s", strings.Join(out, "; "))
				}
			}
			join := func(n string, dx float64) *Client {
				c := e.Join(n)
				all[n] = c
				names = append(names, n)
				e.Place(c, float64(x)+dx, float64(z)+2.5)
				e.Console("gamemode survival %s", n)
				c.Ticks(20)
				return c
			}
			beds := func(i int32) protocol.BlockPos { return protocol.BlockPos{x + 3*i, -60, z} }
			e.Console("time set 15000")
			sleep := func(c *Client, i int32) {
				c.useBlock(beds(i), 1, [3]float32{0.5, 0.56, 0.5})
				c.Ticks(20)
			}
			up := func(c *Client) {
				c.Send(&packet.PlayerAction{EntityRuntimeID: c.RuntimeID, ActionType: protocol.PlayerActionStopSleeping})
				c.Ticks(20)
			}
			a := join("Anna", 0.5)
			for i := range int32(3) {
				p := beds(i)
				if flint {
					e.Console("setblock %d -60 %d red_bed[part=foot,facing=south]", p[0], p[2]-1)
					e.Console("setblock %d -60 %d red_bed[part=head,facing=south]", p[0], p[2])
				} else {
					e.Console(`setblock %d -60 %d bed ["direction"=0,"head_piece_bit"=false]`, p[0], p[2])
				}
			}
			a.Ticks(20)
			tell("one is here")
			b := join("Bert", 3.5)
			tell("a second comes")
			sleep(a, 0)
			tell("the first lies down")
			c := join("Cleo", 6.5)
			tell("a third comes")
			sleep(b, 1)
			tell("the second lies down")
			up(b)
			tell("the second gets up")
			percent := func(n int) {
				rule := "playerssleepingpercentage"
				if flint {
					rule = "players_sleeping_percentage"
				}
				e.Console("gamerule %s %d", rule, n)
				a.Ticks(10)
				tell(fmt.Sprintf("%d percent are asked for", n))
			}
			percent(50)
			percent(101)
			sleep(b, 1)
			tell("the second lies down all the same")
			up(b)
			percent(100)
			e.Console("gamemode spectator Cleo")
			c.Ticks(20)
			tell("the third is a spectator")
			e.Console("gamemode survival Cleo")
			c.Ticks(20)
			tell("the third is back")
			e.Console("kill Cleo")
			c.Ticks(30)
			tell("the third dies")
			var before int
			c.State(func() { before = c.Respawns })
			c.Send(&packet.Respawn{State: packet.RespawnStateClientReadyToSpawn, EntityRuntimeID: c.RuntimeID})
			c.WaitFor(60, func() bool { return c.Respawns > before })
			c.Send(&packet.PlayerAction{EntityRuntimeID: c.RuntimeID, ActionType: protocol.PlayerActionRespawn})
			c.WaitFor(60, func() bool { return c.Health > 0 })
			c.Ticks(20)
			tell("the third lives again")
			e.send(c, 1, 0.5, 100, 0.5)
			c.Ticks(40)
			tell("the third is in the Nether")
			sleep(b, 1)
			b.Ticks(10)
			tell("both others sleep")
			b.Ticks(120)
			tell("morning")
		},
	})
}

// numbers reads the numbers of a level event's data: Bedrock's network NBT without a compound
// around it.
func numbers(b []byte) string {
	var out []string
	varint := func() (v uint64) {
		for i := 0; len(b) > 0 && i < 64; i += 7 {
			c := b[0]
			b = b[1:]
			v |= uint64(c&127) << i
			if c < 128 {
				break
			}
		}
		return v
	}
	for len(b) > 1 && b[0] == 3 {
		b = b[1:]
		n := int(varint())
		if n > len(b) {
			break
		}
		name := string(b[:n])
		b = b[n:]
		v := varint()
		out = append(out, fmt.Sprintf("%s=%d", name, int64(v>>1)^-int64(v&1)))
	}
	if len(b) > 1 {
		out = append(out, fmt.Sprintf("and % x", b))
	}
	return strings.Join(out, " ")
}
