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
		Name: "mount_happy_ghast", What: "putting a harness on a happy ghast, flying it, getting off and standing on it",
		Mobs: []string{"happy_ghast"}, Packets: []string{"UpdateEquip"}, Spot: [2]int{900, 600}, Run: rideGhast,
	})
}

func rideGhast(e *Env) {
	c := e.Join("Rider")
	sx, sz := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
	e.Place(c, sx, sz)
	c.Ticks(20)
	e.Cmd("gamerule domobspawning false")
	if e.Srv.Kind == "flint" {
		e.Console("summon happy_ghast %.1f -58 %.1f {Rotation:[0f,0f]}", sx+3.5, sz)
	} else {
		e.Console("summon happy_ghast %.1f -58 %.1f 0 0 minecraft:spawn_adult", sx+3.5, sz)
	}
	var id uint64
	if !c.WaitFor(60, func() bool {
		for i, en := range c.Ents {
			if en.Type == "minecraft:happy_ghast" {
				id = i
				return true
			}
		}
		return false
	}) {
		e.Fail("no happy ghast")
	}
	c.Ticks(5)
	flags := func() string {
		s := []string{}
		for _, f := range []struct {
			name string
			flag uint8
		}{{"tamed", protocol.EntityDataFlagTamed}, {"flown", protocol.EntityDataFlagWASDAirControlled}, {"rises", protocol.EntityDataFlagCanUseVerticalMovementAction},
			{"solid", protocol.EntityDataFlagCollidable}, {"falls", protocol.EntityDataFlagHasGravity}} {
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
				if pk, ok := r.Pk.(*packet.LevelSoundEvent); ok && r.FromServer && pk.EntityType == "minecraft:happy_ghast" && fmt.Sprint(pk.SoundType) != "ambient" {
					names = append(names, fmt.Sprint(pk.SoundType))
				}
			}
		})
		sort.Strings(names)
		return strings.Join(names, " ")
	}
	e.Check("the flags of a bare one", flags() == "tamed", "%s", flags())
	mark := c.seq()
	e.take(c, "Rider", "white_harness")
	c.useOn(id)
	c.Ticks(10)
	e.Check("a harness goes on", c.has("minecraft:white_harness") < 0 && heard(mark) == "armor.equip_generic", "heard %s", heard(mark))
	e.Check("the flags of a harnessed one", flags() == "tamed flown rises", "%s", flags())

	// ---- Getting on.
	mark = c.seq()
	c.useOn(id)
	c.Ticks(15)
	linked, seat := false, ""
	c.State(func() {
		for _, r := range c.recs[mark:] {
			if pk, ok := r.Pk.(*packet.SetActorLink); ok && r.FromServer && pk.EntityLink.Type != protocol.EntityLinkRemove {
				linked = true
			}
		}
		seat = fmt.Sprintf("%.2f %v %v", c.Meta[uint32(protocol.EntityDataKeySeatOffset)],
			c.Meta[uint32(protocol.EntityDataKeySeatThirdPersonCameraRadius)], c.Meta[uint32(protocol.EntityDataKeySeatCameraRelaxDistanceSmoothing)])
	})
	e.Check("a click gets on", linked && heard(mark) == "attach mount", "linked %v, heard %s", linked, heard(mark))
	// (A hair to the left of the middle is the middle.)
	seat = strings.ReplaceAll(seat, "-0.00", "0.00")
	e.Check("the front seat", seat == "[0.00 5.02 1.70] 8 6", "%s", seat)

	// ---- Flying.
	e.Phase("ride")
	c.Look(0, 0)
	c.Ticks(60)
	from, _ := see()
	c.Hold(Controls{Forward: 1})
	c.Ticks(40)
	c.Hold(Controls{})
	p, _ := see()
	ahead := p[2] - from[2]
	e.Check("the stick flies it ahead", ahead > 4.7 && ahead < 5.7 && math.Abs(float64(p[1]-from[1])) < 0.1, "%.0f blocks in 40 ticks", ahead)
	c.Ticks(60)
	from, _ = see()
	c.Hold(Controls{Jump: true})
	c.Ticks(40)
	c.Hold(Controls{})
	p, _ = see()
	up := p[1] - from[1]
	e.Check("the jump key lifts it", up > 2.1 && up < 2.8, "between 2.1 and 2.8 blocks %v", up > 2.1 && up < 2.8)
	c.Ticks(60)
	from, _ = see()
	c.Look(0, 45)
	c.Hold(Controls{Forward: 1})
	c.Ticks(30)
	c.Hold(Controls{})
	p, _ = see()
	down := from[1]-p[1] > 1.2 && p[2]-from[2] > 1.2
	e.Check("looking down flies it down", down, "%v", down)
	c.Look(90, 0)
	left := []float64{}
	for i := 0; i < 45; i++ {
		c.Ticks(1)
		if _, y := see(); len(left) > 0 || y > 5 && y < 180 {
			left = append(left, float64(90-y))
		}
	}
	turned := turnsByEighths(left)
	if !turned {
		fmt.Println(e.Srv.Kind, "left to turn", left)
	}
	e.Check("it turns an eighth of the way each tick", turned, "%v", turned)

	// ---- Getting off lands on its back, and it holds still for whoever stands there.
	e.Phase("off")
	mark = c.seq()
	c.Send(&packet.Interact{ActionType: packet.InteractActionLeaveVehicle, TargetEntityRuntimeID: id})
	c.Ticks(40)
	c.State(func() {
		for _, r := range c.recs[mark:] {
			if pk, ok := r.Pk.(*packet.SetActorLink); ok && r.FromServer && pk.EntityLink.Type == protocol.EntityLinkRemove {
				linked = false
			}
		}
	})
	e.Check("the leave button gets off", !linked && heard(mark) == "detach", "still linked %v, heard %s", linked, heard(mark))
	p, _ = see()
	var me [3]float64
	c.State(func() { me = c.Pos })
	e.Check("its rider stands on its back", math.Abs(me[1]-float64(p[1])-4) < 0.1, "%.1f blocks above its feet", me[1]-float64(p[1]))
	e.Check("it is solid under them", flags() == "tamed flown rises solid", "%s", flags())
	c.Ticks(40)
	q, _ := see()
	still := q.Sub(p).Len() < 0.05
	e.Check("it holds still", still, "%v", still)
	e.Console("kill @e[type=happy_ghast]")
}
