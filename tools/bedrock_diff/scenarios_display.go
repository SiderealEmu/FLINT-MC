package main

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "display", What: "an item display, turned and changed: on Mojang's server the fox and the /playanimation commands it is shown with",
		Mobs: []string{"fox"}, Packets: []string{"AnimateEntity", "MobEquipment"}, Spot: [2]int{960, 420}, Run: runDisplay,
	})
}

// What the animations of the fox are set to while it holds a block of stone that stands
// straight, the same half as large again and turned by 45 degrees, and a diamond in its place.
const (
	displayStill  = "v.body_x_rot=90;v.attack_body_rot_y=0;v.body_z_rot=0;v.head_rotation_x=0;v.head_rotation_y=0;v.head_rotation_z=0;v.swelling_scale1=2.1381;v.swelling_scale2=2.1381;v.head_position_x=0;v.head_position_y=10.632;v.head_position_z=24.588;"
	displayTurned = "v.body_x_rot=90;v.attack_body_rot_y=0;v.body_z_rot=-45;v.head_rotation_x=0;v.head_rotation_y=0;v.head_rotation_z=0;v.swelling_scale1=2.6186;v.swelling_scale2=2.6186;v.head_position_x=4.3205;v.head_position_y=13.0453;v.head_position_z=25.2694;"
	displayFlat   = "v.body_x_rot=90;v.attack_body_rot_y=0;v.body_z_rot=-45;v.head_rotation_x=90;v.head_rotation_y=0;v.head_rotation_z=25;v.swelling_scale1=1.7854;v.swelling_scale2=1.7854;v.head_position_x=11.4359;v.head_position_y=11.1928;v.head_position_z=-0.8325;"
)

// Bedrock has no display entities. Flint shows an item display as a fox that holds the item,
// put where it belongs by animations every client has. The same can be had on Mojang's server
// with commands, so what those send is what Flint must send.
func runDisplay(e *Env) {
	c := e.Join("Viewer")
	sx, sz := e.Scn.Spot[0], e.Scn.Spot[1]
	x, z := float64(sx)+0.5, float64(sz)+0.5
	e.Place(c, x, z)
	flint := e.Srv.Kind == "flint"
	set := func(expr string) {
		e.Console(`playanimation @e[type=fox] animation.player.attack.positions none 0 "%s" flint.set`, expr)
	}
	play := func() {
		for _, a := range [][2]string{
			{"animation.player.sleeping", "controller.animation.fox.move"},
			{"animation.creeper.swelling", "flint.scale"},
			{"animation.ender_dragon.neck_head_movement", "flint.head"},
			{"animation.warden.move", "flint.body"},
			{"animation.player.attack.rotations", "flint.turn"},
		} {
			e.Console(`playanimation @e[type=fox] %s none 0 "" %s`, a[0], a[1])
		}
		set(displayStill)
	}
	e.Phase("summon")
	if flint {
		e.Console(`summon item_display %.1f -58 %.1f {item:{id:"minecraft:stone"}}`, x, z+3)
		// It plays everything again a second later.
		c.Ticks(40)
	} else {
		e.Console("summon fox %.1f -60 %.1f 0 0 minecraft:as_adult", x, z+3)
		c.Ticks(2)
		e.Console("replaceitem entity @e[type=fox] slot.weapon.mainhand 0 stone")
		play()
		c.Ticks(20)
		play()
		c.Ticks(5)
	}
	e.Phase("turn")
	if flint {
		e.Console("data merge entity @e[type=item_display,limit=1] {transformation:{translation:[0f,0f,0f],left_rotation:[0f,0.38268343f,0f,0.9238795f],scale:[1.5f,1.5f,1.5f],right_rotation:[0f,0f,0f,1f]}}")
	} else {
		set(displayTurned)
	}
	// Within 0.7 s of the last pose Flint takes it for one that changes all the time, and leads
	// the fox by numbers of its own instead (`bedrock/held.rs`).
	c.Ticks(25)
	e.Phase("item")
	if flint {
		e.Console("item replace entity @e[type=item_display] contents with diamond")
	} else {
		e.Console("replaceitem entity @e[type=fox] slot.weapon.mainhand 0 diamond")
		set(displayFlat)
	}
	c.Ticks(5)
	c.StopRecording()
	e.Console("kill @e[type=%s]", map[bool]string{true: "item_display", false: "fox"}[flint])
}
