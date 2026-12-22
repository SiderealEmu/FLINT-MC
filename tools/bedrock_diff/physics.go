package main

import (
	"math"

	"github.com/go-gl/mathgl/mgl32"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
)

// The player physics a Bedrock client runs for its own player. The server only checks the
// result, so anything the client needs for this (the gravity and collision flags, movement
// speed, abilities) has to come from the server: a server that forgets to send them gives a
// player that floats and cannot jump, which only a client that really simulates will notice.

const (
	playerWidth  = 0.6
	playerHeight = 1.8
	gravity      = 0.08
	drag         = 0.98
	jumpVelocity = 0.42
)

// physics advances the player one tick and reports whether a jump started.
func (c *Client) physics() (jumped bool) {
	if c.flying() {
		// Creative flight: hover, no gravity. The scenarios do not fly around.
		c.Vel = [3]float64{}
		c.OnGround = false
		return false
	}
	speed := 0.1
	boosted := false
	if a, ok := c.Attributes["minecraft:movement"]; ok {
		speed = float64(a.Value)
		// The server answers a sprint by raising the attribute itself.
		boosted = a.Default > 0 && a.Value > a.Default*1.29
	}
	if c.ctl.Sprint && !boosted {
		speed *= 1.3 // predicted until the server's value arrives
	}
	f, s := c.ctl.Forward*0.98, c.ctl.Strafe*0.98
	if c.ctl.Sneak {
		f, s = f*0.3, s*0.3
	}
	friction := 0.91
	accel := 0.02
	if c.OnGround {
		friction = 0.6 * 0.91
		accel = speed * (0.16277136 / (friction * friction * friction))
	}
	if c.ctl.Jump && c.OnGround {
		c.Vel[1] = jumpVelocity
		jumped = true
	}
	if mag := math.Sqrt(f*f + s*s); mag >= 0.01 {
		if mag < 1 {
			mag = 1
		}
		f, s = f/mag*accel, s/mag*accel
		yaw := float64(c.Yaw) * math.Pi / 180
		c.Vel[0] += s*math.Cos(yaw) - f*math.Sin(yaw)
		c.Vel[2] += f*math.Cos(yaw) + s*math.Sin(yaw)
	}
	want := c.Vel
	got := want
	if c.Flag(protocol.EntityDataFlagHasCollision) {
		got = c.collide(want)
	}
	for i := range c.Pos {
		c.Pos[i] += got[i]
	}
	c.OnGround = want[1] != got[1] && want[1] < 0
	c.HorizColl = want[0] != got[0] || want[2] != got[2]
	for i := range c.Vel {
		if want[i] != got[i] {
			c.Vel[i] = 0
		}
	}
	// Water holds a player back and lets them sink slowly.
	fall, slow := gravity, drag
	if waterHashes[c.World.Block(int(math.Floor(c.Pos[0])), int(math.Floor(c.Pos[1])), int(math.Floor(c.Pos[2])))] {
		fall, slow = 0.02, 0.8
	}
	if c.Flag(protocol.EntityDataFlagHasGravity) {
		c.Vel[1] -= fall
	}
	c.Vel[1] *= slow
	c.Vel[0] *= friction
	c.Vel[2] *= friction
	for i := range c.Vel {
		if math.Abs(c.Vel[i]) < 0.003 {
			c.Vel[i] = 0
		}
	}
	return jumped
}

type box struct{ min, max [3]float64 }

// collide clips a movement against the solid blocks around the player.
func (c *Client) collide(d [3]float64) [3]float64 {
	b := box{
		min: [3]float64{c.Pos[0] - playerWidth/2, c.Pos[1], c.Pos[2] - playerWidth/2},
		max: [3]float64{c.Pos[0] + playerWidth/2, c.Pos[1] + playerHeight, c.Pos[2] + playerWidth/2},
	}
	var lo, hi [3]int
	for i := 0; i < 3; i++ {
		lo[i] = int(math.Floor(math.Min(b.min[i], b.min[i]+d[i]))) - 1
		hi[i] = int(math.Floor(math.Max(b.max[i], b.max[i]+d[i]))) + 1
	}
	var blocks []box
	for x := lo[0]; x <= hi[0]; x++ {
		for y := lo[1]; y <= hi[1]; y++ {
			for z := lo[2]; z <= hi[2]; z++ {
				if c.World.Solid(x, y, z) {
					blocks = append(blocks, box{[3]float64{float64(x), float64(y), float64(z)}, [3]float64{float64(x + 1), float64(y + 1), float64(z + 1)}})
				}
			}
		}
	}
	// A happy ghast holding still is as solid as a block. (Boats and shulkers are too, but no
	// script stands on one.)
	for _, e := range c.Ents {
		f, _ := e.Meta[uint32(protocol.EntityDataKeyFlagsTwo)].(int64)
		w, _ := e.Meta[uint32(protocol.EntityDataKeyWidth)].(float32)
		h, _ := e.Meta[uint32(protocol.EntityDataKeyHeight)].(float32)
		if e.Type == "minecraft:happy_ghast" && f&(1<<(protocol.EntityDataFlagCollidable-64)) != 0 {
			x, y, z, r := float64(e.Pos[0]), float64(e.Pos[1]), float64(e.Pos[2]), float64(w)/2
			blocks = append(blocks, box{[3]float64{x - r, y, z - r}, [3]float64{x + r, y + float64(h), z + r}})
		}
	}
	for _, axis := range [3]int{1, 0, 2} {
		m := d[axis]
		for _, o := range blocks {
			m = clip(o, b, axis, m)
		}
		d[axis] = m
		b.min[axis] += m
		b.max[axis] += m
	}
	return d
}

// clip limits movement m of box b along axis so that it stops at box o.
func clip(o, b box, axis int, m float64) float64 {
	for i := 0; i < 3; i++ {
		if i != axis && (b.max[i] <= o.min[i]+1e-9 || b.min[i] >= o.max[i]-1e-9) {
			return m
		}
	}
	// A box that already sinks into another by a hair (positions travel as 32-bit floats)
	// still rests on it.
	const hair = 1e-4
	if m > 0 && b.max[axis] <= o.min[axis]+hair {
		if gap := o.min[axis] - b.max[axis]; gap < m {
			return math.Max(gap, 0)
		}
	}
	if m < 0 && b.min[axis] >= o.max[axis]-hair {
		if gap := o.max[axis] - b.min[axis]; gap > m {
			return math.Min(gap, 0)
		}
	}
	return m
}

func vec3(x, y, z float64) mgl32.Vec3 {
	return mgl32.Vec3{float32(x), float32(y), float32(z)}
}
