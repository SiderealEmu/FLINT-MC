package main

import (
	"fmt"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "boosts", What: "a player over a geyser and one who swims beside dolphins: what pushes them (run with -only)",
		Measure: true,
		Spot:    [2]int{2260, 900},
		Run:     runBoosts,
	})
}

// pushes is what a client was told since mark that moves its own player, in order and with how
// many ticks lay between.
func (c *Client) pushes(mark int) string {
	var out []string
	var first int64
	c.State(func() {
		for _, r := range c.recs[mark:] {
			if first == 0 {
				first = r.Ms
			}
			say := func(format string, a ...any) {
				out = append(out, fmt.Sprintf("%d: ", (r.Ms-first)/50)+fmt.Sprintf(format, a...))
			}
			switch p := r.Pk.(type) {
			case *packet.MovementEffect:
				say("movement effect %d for %d (own %v)", p.Type, p.Duration, p.EntityRuntimeID == c.RuntimeID)
			case *packet.SetActorMotion:
				if p.EntityRuntimeID == c.RuntimeID {
					say("motion %.2f %.2f %.2f", p.Velocity[0], p.Velocity[1], p.Velocity[2])
				}
			case *packet.MobEffect:
				say("effect %d op %d level %d for %d", p.EffectType, p.Operation, p.Amplifier, p.Duration)
			}
		}
	})
	n := len(out)
	if n > 14 {
		out = append(out[:14], "...")
	}
	return fmt.Sprintf("%d: %s", n, strings.Join(out, ", "))
}

func runBoosts(e *Env) {
	flint := e.Srv.Kind == "flint"
	a := e.Join("Floater")
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Console("gamemode survival Floater")
	e.Console("gamerule %s false", map[bool]string{true: "spawn_mobs", false: "domobspawning"}[flint])
	e.Place(a, x+4, z)
	for i, deep := range []int32{1, 3} {
		gz := sz + int32(i)*8
		e.Console("setblock %d -61 %d lava", sx, gz)
		e.Console("fill %d -60 %d %d %d %d glass", sx-1, gz-1, sx+1, -60+deep, gz+1)
		e.Console("fill %d -59 %d %d %d %d water", sx, gz, sx, -60+deep, gz)
		e.Console("setblock %d -60 %d potent_sulfur", sx, gz)
		a.Ticks(20)
		m := a.seq()
		e.Phase(fmt.Sprintf("over a geyser %d deep", deep))
		e.Console("tp Floater %.1f %d %.1f", x, -58+deep, float64(gz)+0.5)
		a.Ticks(60)
		e.Check(fmt.Sprintf("geyser %d deep", deep), true, "%s", a.pushes(m))
		m = a.seq()
		e.Console("tp Floater %.1f -60 %.1f", x+4, z)
		a.Ticks(20)
		e.Check("away from it", true, "%s", a.pushes(m))
		e.Console("setblock %d -60 %d stone", sx, gz)
	}
	// A pool with dolphins.
	px, pz := sx+10, sz
	e.Console("fill %d -60 %d %d -54 %d glass", px, pz, px+14, pz+14)
	e.Console("fill %d -59 %d %d -54 %d water", px+1, pz+1, px+13, pz+13)
	e.Console("tp Floater %d -57 %d", px+4, pz+4)
	a.Ticks(20)
	for range 3 {
		e.Console("summon dolphin %d -57 %d", px+6, pz+6)
	}
	m := a.seq()
	e.Phase("among dolphins")
	a.Look(-45, 0)
	a.Hold(Controls{Forward: 1, Sprint: true})
	a.Say(packet.InputFlagStartSwimming)
	a.Ticks(100)
	e.Check("among dolphins", true, "%s", a.pushes(m))
	a.Hold(Controls{})
	e.Console("kill @e[type=dolphin]")
	e.Console("gamemode creative Floater")
}
