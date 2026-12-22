package main

import "fmt"

// landingPackets are what players are sent when somebody comes down hard.
var landingPackets = []string{"LevelSoundEvent", "PlaySound", "ActorEvent", "LevelEvent"}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "landing", What: "a player, a pig, a chicken and an armour stand fall from different heights: the dust and the sounds",
		Mobs:    []string{"pig", "chicken", "armor_stand"},
		Packets: landingPackets,
		Spot:    [2]int{960, 420},
		Run:     runLanding,
	})
}

func runLanding(e *Env) {
	c, w := e.Join("Jumper"), e.Join("Spotter")
	x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
	e.Place(c, x, z)
	e.Place(w, x+4, z)
	c.Ticks(70) // Java's protection after joining
	// Heights over the ground: no harm, the first that hurts, a hard one.
	for _, h := range []int{2, 3, 4, 5, 8, 12} {
		e.Phase(fmt.Sprintf("player %d", h))
		e.Console("tp Jumper %.1f %d %.1f", x, -60+h, z)
		c.WaitFor(40, func() bool { return c.Pos[1] > float64(-61+h) })
		c.WaitFor(100, func() bool { return c.OnGround })
		c.Ticks(10)
		e.Cmd("effect Jumper instant_health 1 3")
		c.Ticks(15)
	}
	// Small drops, and what is soft to land on.
	// (Not 0.05: Mojang's server lets others hear that one or not, from run to run.)
	for _, h := range []float64{0.1, 0.3, 1.25} {
		e.Phase(fmt.Sprintf("step %.2f", h))
		e.Console("tp Jumper %.1f %.2f %.1f", x, -60+h, z)
		c.Ticks(25)
	}
	e.Phase("sneak")
	c.Hold(Controls{Sneak: true})
	c.Ticks(5)
	e.Console("tp Jumper %.1f -59 %.1f", x, z)
	c.Ticks(25)
	c.Hold(Controls{})
	for _, b := range []string{"slime", "hay_block", "honey_block", "powder_snow"} {
		for _, h := range []int{2, 8} {
			e.Phase(fmt.Sprintf("%s %d", b, h))
			block := b
			if e.Srv.Kind == "flint" && b == "slime" {
				block = "slime_block"
			}
			bx, bz := e.Scn.Spot[0], e.Scn.Spot[1]
			e.Console("setblock %d -60 %d %s", bx, bz, block)
			e.Console("tp Jumper %.1f %d %.1f", x, -59+h, z)
			c.Ticks(60)
			e.Phase("clear")
			e.Console("setblock %d -60 %d air", bx, bz)
			e.Cmd("effect Jumper instant_health 1 3")
			c.Ticks(20)
		}
	}
	e.Phase("creative")
	e.Console("gamemode creative Jumper")
	c.Ticks(5)
	e.Console("tp Jumper %.1f %d %.1f", x, -48, z)
	c.WaitFor(40, func() bool { return c.Pos[1] > -49 })
	c.WaitFor(100, func() bool { return c.OnGround })
	c.Ticks(10)
	e.Console("gamemode survival Jumper")
	for _, m := range []string{"pig", "chicken", "armor_stand"} {
		for _, h := range []int{3, 4, 5, 8, 12} {
			e.Phase(fmt.Sprintf("%s %d", m, h))
			nbt := ""
			if e.Srv.Kind == "flint" {
				nbt = " {Silent:0b}"
			}
			e.Console("summon %s %.1f %d %.1f%s", m, x+1, -60+h, z+3, nbt)
			c.Ticks(45)
			e.Console("kill @e[type=%s]", m)
			c.Ticks(25)
		}
	}
	e.Console("kill @e[type=item]")
	e.Console("kill @e[type=xp_orb]")
}
