package main

import (
	"fmt"
	"math"
	"sort"
	"strings"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "mount_nautilus", What: "saddling a tame nautilus, swimming and dashing about on it in a tank",
		Mobs: []string{"nautilus"}, Packets: []string{"UpdateEquip"}, Spot: [2]int{1100, 700}, Run: rideNautilus,
	})
}

func rideNautilus(e *Env) {
	c := e.Join("Rider")
	bx, bz := e.Scn.Spot[0], e.Scn.Spot[1]
	sx, sz := float64(bx)+0.5, float64(bz)+0.5
	e.Place(c, sx, sz)
	c.Ticks(20)
	e.Cmd("gamerule domobspawning false")
	if e.Srv.Kind == "flint" {
		e.Console("summon nautilus %.1f -60 %.1f {Owner:[I;0,0,0,1],Rotation:[0f,0f]}", sx+1.5, sz)
	} else {
		e.Console("summon nautilus %.1f -60 %.1f 0 0 minecraft:spawn_tame_adult", sx+1.5, sz)
	}
	var id uint64
	if !c.WaitFor(60, func() bool {
		for i, en := range c.Ents {
			if en.Type == "minecraft:nautilus" {
				id = i
				return true
			}
		}
		return false
	}) {
		e.Fail("no nautilus")
	}
	c.Ticks(5)
	flags := func() string {
		s := []string{}
		for _, f := range []struct {
			name string
			flag uint8
		}{{"tamed", protocol.EntityDataFlagTamed}, {"saddled", protocol.EntityDataFlagSaddled}, {"dashes", protocol.EntityDataFlagDash},
			{"keys", protocol.EntityDataFlagKeyboardControlled}, {"swims", protocol.EntityDataFlagSwim}, {"waits", protocol.EntityDataFlagHasDashTimeout}} {
			if c.metaFlag(id, f.flag) {
				s = append(s, f.name)
			}
		}
		return strings.Join(s, " ")
	}
	see := func() (p mgl32.Vec3, yaw float32) {
		c.State(func() {
			if en := c.Ents[id]; en != nil {
				p, yaw = en.Pos, en.Yaw
			}
		})
		return
	}
	// The sounds it made, without its voice.
	heard := func(mark int) string {
		var names []string
		c.State(func() {
			for _, r := range c.recs[mark:] {
				if pk, ok := r.Pk.(*packet.LevelSoundEvent); ok && r.FromServer && pk.EntityType == "minecraft:nautilus" {
					if n := fmt.Sprint(pk.SoundType); !strings.HasPrefix(n, "ambient") && n != "swim" {
						names = append(names, n)
					}
				}
			}
		})
		sort.Strings(names)
		return strings.Join(names, " ")
	}
	e.Check("the flags of a bare one", flags() == "tamed swims", "%s", flags())
	// (Mojang's server plays a second sound, "armor", for the armour.)
	for _, g := range [][2]string{{"saddle", "saddle"}, {"iron_nautilus_armor", "armor.equip_generic"}} {
		mark := c.seq()
		e.take(c, "Rider", g[0])
		c.useOn(id)
		c.Ticks(10)
		e.Check(g[0]+" goes on", c.has("minecraft:"+g[0]) < 0 && strings.HasSuffix(heard(mark), g[1]), "%v", strings.HasSuffix(heard(mark), g[1]))
	}
	e.Check("the flags of a saddled one", flags() == "tamed saddled dashes keys swims", "%s", flags())

	// ---- Getting on; then the tank fills up.
	mark := c.seq()
	c.useOn(id)
	c.Ticks(15)
	linked, seat := false, ""
	c.State(func() {
		for _, r := range c.recs[mark:] {
			if pk, ok := r.Pk.(*packet.SetActorLink); ok && r.FromServer && pk.EntityLink.Type != protocol.EntityLinkRemove {
				linked = true
			}
		}
		seat = fmt.Sprintf("%.3f %v %v", c.Meta[uint32(protocol.EntityDataKeySeatOffset)],
			c.Meta[uint32(protocol.EntityDataKeySeatThirdPersonCameraRadius)], c.Meta[uint32(protocol.EntityDataKeySeatCameraRelaxDistanceSmoothing)])
	})
	e.Check("a click gets on", linked && heard(mark) == "mount", "linked %v, heard %s", linked, heard(mark))
	e.Check("the seat", seat == "[0.000 2.145 0.000] 7 0", "%s", seat)
	for _, w := range [][4]int{{-6, -6, -6, 44}, {6, -6, 6, 44}, {-6, -6, 6, -6}, {-6, 44, 6, 44}} {
		e.Console("fill %d -60 %d %d -46 %d glass", bx+w[0], bz+w[1], bx+w[2], bz+w[3])
	}
	mark = c.seq()
	e.Console("fill %d -60 %d %d -46 %d water", bx-5, bz-5, bx+5, bz+43)
	c.Ticks(60)
	effect := ""
	c.State(func() {
		for _, r := range c.recs[mark:] {
			if pk, ok := r.Pk.(*packet.MobEffect); ok && r.FromServer {
				effect = fmt.Sprintf("effect %d level %d ambient %v", pk.EffectType, pk.Amplifier, pk.Ambient)
			}
		}
	})
	e.Check("its rider breathes with it", effect != "", "%s", effect)

	// ---- Swimming.
	e.Phase("ride")
	c.Look(0, 0)
	c.Ticks(60)
	c.Hold(Controls{Forward: 1})
	c.Ticks(30)
	a, _ := see()
	c.Ticks(20)
	b, _ := see()
	// Mojang's server is a little slower ahead and faster up and down: Flint keeps Java's
	// speeds (0.32 blocks a tick).
	pace := b.Sub(a).Mul(1.0 / 20)
	e.Check("the stick swims it ahead", pace[2] > 0.25 && pace[2] < 0.34 && math.Abs(float64(pace[1])) < 0.02, "%v", pace[2] > 0.25 && pace[2] < 0.34)
	c.Hold(Controls{})
	c.Ticks(40)
	c.Look(180, -45)
	c.Ticks(50)
	a, _ = see()
	c.Hold(Controls{Forward: 1})
	c.Ticks(20)
	c.Hold(Controls{})
	b, _ = see()
	up := b.Sub(a)
	e.Check("looking up swims it up", up[1] > 2.3 && up[1] < 3.2 && math.Abs(float64(up[1]+up[2])) < 0.1, "%v", up[1] > 2.3 && up[1] < 3.2)
	c.Look(0, 45)
	c.Ticks(50)
	a, _ = see()
	c.Hold(Controls{Forward: 1})
	c.Ticks(20)
	c.Hold(Controls{})
	b, _ = see()
	down := b.Sub(a)
	e.Check("looking down dives it", down[1] < -2.3 && down[1] > -3.2 && math.Abs(float64(down[1]+down[2])) < 0.1, "%v", down[1] < -2.3 && down[1] > -3.2)
	c.Look(180, 0)
	c.Ticks(60)
	// Half a second is short enough for one late packet on a busy machine to show: up to
	// three tries.
	sideways := false
	for try := 0; try < 3 && !sideways; try++ {
		if try > 0 {
			c.Hold(Controls{})
			c.Ticks(40)
		}
		a, _ = see()
		c.Hold(Controls{Strafe: 1})
		c.Ticks(10)
		c.Hold(Controls{Forward: -1})
		b, _ = see()
		side := b.Sub(a)
		sideways = side[0] < -0.9 && side[0] > -1.3 && math.Abs(float64(side[2])) < 0.1
	}
	e.Check("the stick swims it sideways", sideways, "%v", sideways)
	c.Ticks(20)
	c.Hold(Controls{})
	c.Ticks(40)
	b, _ = see()
	back := b.Sub(a)[2]
	e.Check("it backs up at half the speed", back > 2.4 && back < 3.6, "%v", back > 2.4 && back < 3.6)
	c.Look(90, 0)
	left := []float64{}
	for i := 0; i < 40; i++ {
		c.Ticks(1)
		if _, y := see(); len(left) > 0 || y < 175 {
			left = append(left, float64(y-90))
		}
	}
	turned := turnsByEighths(left)
	if !turned {
		fmt.Println(e.Srv.Kind, "left to turn", left)
	}
	e.Check("it turns an eighth of the way each tick", turned, "%v", turned)
	c.Look(180, 0)
	c.Ticks(60)

	// ---- Dashing.
	mark = c.seq()
	a, _ = see()
	c.Hold(Controls{Jump: true})
	c.Ticks(12)
	c.Hold(Controls{})
	waited, far := 0, float32(0)
	for i := 0; i < 60; i++ {
		c.Ticks(1)
		p, _ := see()
		far = max(far, p.Sub(a).Len())
		if c.metaFlag(id, protocol.EntityDataFlagHasDashTimeout) {
			waited++
		}
	}
	e.Check("letting go of the jump key dashes", far > 11 && far < 12.6, "between 11 and 12.6 blocks %v", far > 11 && far < 12.6)
	e.Check("it waits before it can dash again", waited >= 37 && waited <= 41, "about 40 ticks %v", waited >= 37 && waited <= 41)
	e.Check("only being ready again is heard", heard(mark) == "dash_ready", "%s", heard(mark))
	e.Phase("off")
	c.Send(&packet.Interact{ActionType: packet.InteractActionLeaveVehicle, TargetEntityRuntimeID: id})
	c.Ticks(15)
	c.State(func() {
		for _, r := range c.recs[mark:] {
			if pk, ok := r.Pk.(*packet.SetActorLink); ok && r.FromServer && pk.EntityLink.Type == protocol.EntityLinkRemove {
				linked = false
			}
		}
	})
	e.Check("the leave button gets off", !linked, "still linked %v", linked)
	e.Console("kill @e[type=nautilus]")
	e.Console("kill @e[type=item]")
}

// turnsByEighths tells whether what is left of a turn (in degrees, one reading a tick)
// shrinks by an eighth each tick. The readings may run ahead of the server or behind it by a
// few ticks: a packet can come late, and two at once.
func turnsByEighths(left []float64) bool {
	low, high, seen := math.Inf(1), math.Inf(-1), 0
	for i, l := range left {
		if l < 15 {
			break
		}
		off := math.Log(l/90)/math.Log(7.0/8) - float64(i)
		low, high = math.Min(low, off), math.Max(high, off)
		seen++
	}
	return seen > 8 && seen < 18 && high-low < 3.5
}
