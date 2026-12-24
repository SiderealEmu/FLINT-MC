package main

import (
	"fmt"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Music: a disc put into a jukebox, taken out, and the jukebox broken, as heard by who stands
// there, who comes later, who is far away, and who goes and comes back.

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "records", What: "a jukebox plays: who is told of the music, from where on, and when it stops (run with -only)",
		Measure: true,
		Spot:    [2]int{1400, 900},
		Run: func(e *Env) {
			names := []string{"Deejay", "Middle", "Remote"}
			away := []float64{0, 45, 90}
			var all []*Client
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			for i, n := range names {
				c := e.Join(n)
				e.Place(c, x+away[i], z)
				all = append(all, c)
			}
			a := all[0]
			a.Look(0, 30)
			at := protocol.BlockPos{sx, -60, sz + 2}
			step := func(what string, ticks int, do func()) {
				marks := make([]int, len(all))
				for i, c := range all {
					marks[i] = c.seq()
				}
				e.Phase(what)
				do()
				a.Ticks(ticks)
				for i, c := range all {
					mark := 0 // (who has just joined)
					if i < len(marks) {
						mark = marks[i]
					}
					e.Check(what+", "+names[i], true, "%s", c.music(mark))
				}
			}
			disc := func(name string) func() {
				return func() {
					e.Console("clear Deejay")
					e.Console("give Deejay %s", name)
					a.WaitFor(40, func() bool { return a.has("minecraft:"+name) >= 0 })
					if s := a.has("minecraft:" + name); s >= 0 {
						a.selectSlot(s)
					}
					a.Ticks(4)
					a.useBlock(at, 1, [3]float32{0.5, 1, 0.5})
				}
			}
			empty := func() {
				e.Console("clear Deejay")
				a.Ticks(4)
				a.useBlock(at, 1, [3]float32{0.5, 1, 0.5})
			}
			e.Console("setblock %d %d %d jukebox", at[0], at[1], at[2])
			a.Ticks(10)
			step("a disc goes in", 60, disc("music_disc_11"))
			step("the far one comes", 60, func() { e.Place(all[2], x-3, z) })
			step("and goes away", 60, func() { e.Place(all[2], x+90, z) })
			step("very far", 60, func() { e.Place(all[2], x+400, z) })
			step("and comes back", 60, func() { e.Place(all[2], x-3, z) })
			step("somebody joins", 60, func() {
				c := e.Join("Newcomer")
				e.Place(c, x-4, z)
				names = append(names, "Newcomer")
				all = append(all, c)
			})
			step("the disc comes out", 20, empty)
			step("the same goes in", 30, disc("music_disc_11"))
			step("the jukebox is broken", 20, func() { e.Console("setblock %d %d %d air destroy", at[0], at[1], at[2]) })
			e.Console("setblock %d %d %d jukebox", at[0], at[1], at[2])
			a.Ticks(4)
			step("a second jukebox plays", 30, func() {
				e.Console("setblock %d %d %d jukebox", at[0]+2, at[1], at[2])
				disc("music_disc_11")()
				a.Ticks(10)
				at[0] += 2
				disc("music_disc_13")()
				at[0] -= 2
			})
			step("to its end", 75*20, func() {})
			e.Console("kill @e[type=!player]")
		},
	})
}

// music is what a client was told of sounds, particles and jukeboxes since mark, with the
// time in ticks since then.
func (c *Client) music(mark int) string {
	c.mu.Lock()
	defer c.mu.Unlock()
	var out []string
	if mark >= len(c.recs) {
		return ""
	}
	from := c.recs[mark].Ms
	last := map[string]int{}
	for _, r := range c.recs[mark:] {
		var s string
		switch p := r.Pk.(type) {
		case *packet.PlaySound:
			h, _ := p.Handle.Value()
			sec, some := p.PlaybackPositionSeconds.Value()
			delay, late := p.StartDelaySeconds.Value()
			s = fmt.Sprintf("plays %s %v vol %g pitch %g handle %d from %v %.1f delay %v %.1f far %v", p.SoundName, p.Position, p.Volume, p.Pitch, h, some, sec, late, delay, p.BypassListenerRangeCheck)
		case *packet.RecordStarted:
			s = fmt.Sprintf("record %d", p.Handle)
		case *packet.ClientboundUpdateSoundData:
			s = fmt.Sprintf("update %d: %+v", p.ServerSoundHandle, p.Update)
		case *packet.StopSound:
			s = fmt.Sprintf("stops %s %v", p.SoundName, p.StopAll)
		case *packet.LevelSoundEvent:
			s = "sound " + p.SoundType
		case *packet.SpawnParticleEffect:
			s = "particle " + p.ParticleName
		case *packet.LevelEvent:
			if p.EventType != 3500 {
				s = fmt.Sprintf("level %d/%d", p.EventType, p.EventData)
			}
		case *packet.LevelEventGeneric:
			s = fmt.Sprintf("event %d", p.EventID)
		case *packet.Text:
			s = fmt.Sprintf("text %d %s %v", p.TextType, p.Message, p.Parameters)
		case *packet.BlockActorData:
			if p.NBTData["id"] == "Jukebox" {
				s = fmt.Sprintf("actor %v", p.NBTData)
			}
		}
		if s == "" || strings.Contains(s, "sound step") {
			continue
		}
		if n := last[s]; n > 0 {
			last[s]++
			continue
		}
		last[s]++
		out = append(out, fmt.Sprintf("%d: %s", (r.Ms-from)/50, s))
	}
	for i, s := range out {
		_, k, _ := strings.Cut(s, ": ")
		if n := last[k]; n > 1 {
			out[i] = fmt.Sprintf("%s (x%d)", s, n)
		}
	}
	return strings.Join(out, "; ")
}
