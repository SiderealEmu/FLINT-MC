package main

import (
	"fmt"
	"math"
	"strings"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Hit is what one attack did, as the victim's client saw it.
type Hit struct {
	Damage float64
	// Motion is the velocity the server pushed the victim with (zero: none sent).
	Motion  [3]float64
	Pushed  bool
	Crit    bool
	Magic   bool
	Sounds  []string
	Blocked bool
}

func (h Hit) String() string {
	s := fmt.Sprintf("damage %.3f", h.Damage)
	if h.Pushed {
		s += fmt.Sprintf(", push %.4f %.4f %.4f (flat %.4f)", h.Motion[0], h.Motion[1], h.Motion[2], math.Hypot(h.Motion[0], h.Motion[2]))
	} else {
		s += ", no push"
	}
	if h.Crit {
		s += ", crit"
	}
	if h.Magic {
		s += ", magic crit"
	}
	if len(h.Sounds) > 0 {
		s += fmt.Sprintf(", sounds %v", h.Sounds)
	}
	return s
}

// held is the item in the hand, as the client knows it.
func (c *Client) held() (it protocol.ItemInstance) {
	if inv := c.Inventory[protocol.WindowIDInventory]; c.HeldSlot < len(inv) {
		it = inv[c.HeldSlot]
	}
	return it
}

// Attack hits an entity the way a tap on it does: the arm swing first, then the transaction.
func (c *Client) Attack(target uint64) {
	var tx protocol.UseItemOnEntityTransactionData
	c.State(func() {
		tx = protocol.UseItemOnEntityTransactionData{
			TargetEntityRuntimeID: target, ActionType: protocol.UseItemOnEntityActionAttack,
			HotBarSlot: int32(c.HeldSlot), HeldItem: c.held(),
			Position:        mgl32.Vec3{float32(c.Pos[0]), float32(c.Pos[1] + eyeHeight), float32(c.Pos[2])},
			ClickedPosition: mgl32.Vec3{0, 1, 0},
		}
	})
	c.Send(&packet.Animate{ActionType: packet.AnimateActionSwingArm, EntityRuntimeID: c.RuntimeID, SwingSource: packet.AnimateSwingSourceAttack})
	c.Send(&packet.InventoryTransaction{TransactionData: &tx})
}

// seq is how many packets the client has recorded.
func (c *Client) seq() int {
	c.mu.Lock()
	defer c.mu.Unlock()
	return len(c.recs)
}

// hitSince reads what the victim (and the attacker, for sounds) was sent since the marks.
func hitSince(v *Client, vFrom int, before float64) Hit {
	var h Hit
	for _, r := range v.Records()[vFrom:] {
		if !r.FromServer {
			continue
		}
		switch pk := r.Pk.(type) {
		case *packet.SetActorMotion:
			if pk.EntityRuntimeID == v.RuntimeID && !h.Pushed {
				h.Motion, h.Pushed = [3]float64{float64(pk.Velocity[0]), float64(pk.Velocity[1]), float64(pk.Velocity[2])}, true
			}
		case *packet.Animate:
			if pk.EntityRuntimeID == v.RuntimeID {
				h.Crit = h.Crit || pk.ActionType == packet.AnimateActionCriticalHit
				h.Magic = h.Magic || pk.ActionType == packet.AnimateActionMagicCriticalHit
			}
		case *packet.LevelSoundEvent:
			h.Sounds = append(h.Sounds, fmt.Sprint(pk.SoundType))
		}
	}
	var now float64
	v.State(func() { now = float64(v.Health) })
	h.Damage = before - now
	return h
}

// Cmd runs a console command written the Bedrock way on either server: Flint takes Java's
// commands, so the few that are spelled differently are rewritten for it.
func (e *Env) Cmd(format string, a ...any) {
	line := fmt.Sprintf(format, a...)
	if e.Srv.Kind == "flint" {
		f := strings.Fields(line)
		switch {
		case f[0] == "effect" && len(f) == 3 && f[2] == "clear":
			line = "effect clear " + f[1]
		case f[0] == "effect" && len(f) == 4 && f[3] == "0":
			line = "effect clear " + f[1] + " " + f[2]
		case f[0] == "effect":
			line = "effect give " + strings.Join(f[1:], " ")
		case f[0] == "replaceitem" && len(f) == 6:
			line = fmt.Sprintf("item replace entity %s %s with %s", f[2], strings.TrimPrefix(f[3], "slot."), f[5])
		case line == "gamerule domobspawning false":
			line = "gamerule spawn_mobs false"
		case line == "gamerule naturalregeneration false":
			line = "gamerule natural_health_regeneration false"
		}
	} else if line == "gamerule natural_health_regeneration false" {
		return
	}
	e.Console("%s", line)
}

// duel is two players set up to hit each other.
type duel struct {
	e    *Env
	a, v *Client
	x, z float64
	vid  uint64
}

// reset heals the victim, clears its hurt time and stands both still: the attacker at the
// spot looking south at the victim `gap` blocks away.
func (d *duel) reset(gap float64) {
	d.e.Cmd("effect %s instant_health 1 10 true", d.v.Name)
	d.a.Hold(Controls{})
	d.v.Hold(Controls{})
	d.e.Place(d.a, d.x, d.z)
	d.e.Place(d.v, d.x, d.z+gap)
	d.a.Look(0, 0)
	d.v.Look(180, 0)
	d.a.Ticks(25)
	d.a.WaitFor(40, func() bool { return true })
	d.v.WaitFor(60, func() bool { return d.v.Health >= 20 })
}

// hit attacks once and reports what came of it after `wait` ticks.
func (d *duel) hit(wait int) Hit {
	var before float64
	d.v.State(func() { before = float64(d.v.Health) })
	from := d.v.seq()
	d.a.Attack(d.vid)
	d.v.Ticks(wait)
	return hitSince(d.v, from, before)
}

func (d *duel) note(name string, format string, a ...any) {
	d.e.Check(name, true, format, a...)
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "pvp",
		What:    "two players hit each other: damage, knockback, crits, cooldown, reach, shields",
		Spot:    [2]int{300, 300},
		Measure: true,
		Run: func(e *Env) {
			a := e.Join("Striker")
			v := e.Join("Target")
			e.Cmd("gamerule pvp true")
			e.Cmd("gamerule naturalregeneration false")
			e.Cmd("gamerule natural_health_regeneration false")
			d := &duel{e: e, a: a, v: v, x: float64(e.Scn.Spot[0]) + 0.5, z: float64(e.Scn.Spot[1]) + 0.5}
			d.reset(2)
			a.Ticks(70) // join protection
			a.State(func() {
				for id, en := range a.Ents {
					if en.Type == "minecraft:player" {
						d.vid = id
					}
				}
			})
			if d.vid == 0 {
				e.Fail("the attacker never saw the victim")
			}

			e.Phase("fist")
			d.reset(2)
			d.note("fist on the ground", "%v", d.hit(12))

			e.Phase("spam")
			d.reset(2)
			var hits []string
			var before float64
			v.State(func() { before = float64(v.Health) })
			for i := 0; i < 30; i++ {
				from := v.seq()
				a.Attack(d.vid)
				a.Ticks(2)
				h := hitSince(v, from, before)
				v.State(func() { before = float64(v.Health) })
				if h.Damage != 0 || h.Pushed {
					hits = append(hits, fmt.Sprintf("t%d:%.2f", i*2, h.Damage))
				}
				// keep the victim in reach
				if i%5 == 4 {
					e.Cmd("tp %s %.1f -60 %.1f", v.Name, d.x, d.z+2)
				}
			}
			d.note("a hit every 2 ticks for 60 ticks", "%v", hits)

			for _, item := range []string{"wooden_sword", "stone_sword", "iron_sword", "diamond_sword", "netherite_sword", "golden_sword", "iron_axe", "diamond_axe", "wooden_axe", "netherite_axe", "iron_pickaxe", "iron_shovel", "iron_hoe", "trident", "mace", "stick"} {
				e.Phase(item)
				e.Cmd("clear %s", a.Name)
				a.Ticks(4)
				e.Cmd("give %s %s", a.Name, item)
				a.WaitFor(40, func() bool { return a.has("minecraft:"+item) >= 0 })
				var slot int
				a.State(func() { slot = a.has("minecraft:" + item) })
				if slot < 0 {
					d.note(item, "not given")
					continue
				}
				a.selectSlot(slot)
				d.reset(2)
				d.note(item+" on the ground", "%v", d.hit(12))
				if item == "iron_sword" {
					// Straight after: is there any cooldown at all?
					d.reset(2)
					d.hit(11)
					d.note("iron sword again after 11 ticks", "%v", d.hit(12))
					d.reset(2)
					d.hit(6)
					d.note("iron sword again after 6 ticks", "%v", d.hit(12))
					// Sprinting hit.
					d.reset(4)
					a.Hold(Controls{Forward: 1, Sprint: true})
					a.Ticks(8)
					h := d.hit(12)
					a.Hold(Controls{})
					d.note("iron sword while sprinting", "%v", h)
					// A second sprinting hit without letting go of sprint.
					d.reset(6)
					a.Hold(Controls{Forward: 1, Sprint: true})
					a.Ticks(8)
					h1 := d.hit(11)
					h2 := d.hit(12)
					a.Hold(Controls{})
					d.note("two sprinting hits in a row", "%v | %v", h1, h2)
					// Falling hit (critical).
					d.reset(2)
					a.Hold(Controls{Jump: true})
					a.Ticks(2)
					a.Hold(Controls{})
					a.WaitFor(20, func() bool { return a.Vel[1] < -0.05 })
					h = d.hit(12)
					d.note("iron sword while falling", "%v", h)
					// Rising hit.
					d.reset(2)
					a.Hold(Controls{Jump: true})
					a.Ticks(3)
					a.Hold(Controls{})
					h = d.hit(12)
					d.note("iron sword while rising", "%v", h)
					// Sprinting and falling.
					d.reset(5)
					a.Hold(Controls{Forward: 1, Sprint: true, Jump: true})
					a.Ticks(3)
					a.Hold(Controls{Forward: 1, Sprint: true})
					a.WaitFor(20, func() bool { return a.Vel[1] < -0.05 })
					h = d.hit(12)
					a.Hold(Controls{})
					d.note("iron sword while sprinting and falling", "%v", h)
					// Victim in the air.
					d.reset(2)
					v.Hold(Controls{Jump: true})
					v.Ticks(2)
					v.Hold(Controls{})
					v.Ticks(3)
					var vy float64
					v.State(func() { vy = v.Vel[1] })
					h = d.hit(12)
					d.note("iron sword on a jumping victim", "victim vy %.3f: %v", vy, h)
					// Victim walking towards the attacker.
					d.reset(3)
					v.Hold(Controls{Forward: 1})
					v.Ticks(5)
					var vz float64
					v.State(func() { vz = v.Vel[2] })
					h = d.hit(12)
					v.Hold(Controls{})
					d.note("iron sword on a victim walking in", "victim vz %.3f: %v", vz, h)
					// Reach.
					for _, gap := range []float64{2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5, 6.0, 7.0, 8.0} {
						d.reset(gap)
						d.note(fmt.Sprintf("iron sword from %.1f blocks", gap), "%v", d.hit(12))
					}
					// Sharpness.
					for lvl := 1; lvl <= 5; lvl += 2 {
						e.Cmd("enchant %s sharpness %d", a.Name, lvl)
						a.Ticks(5)
						d.reset(2)
						d.note(fmt.Sprintf("iron sword with sharpness %d", lvl), "%v", d.hit(12))
						e.Cmd("clear %s", a.Name)
						a.Ticks(4)
						e.Cmd("give %s iron_sword", a.Name)
						a.WaitFor(40, func() bool { return a.has("minecraft:iron_sword") >= 0 })
						a.State(func() { slot = a.has("minecraft:iron_sword") })
						a.selectSlot(slot)
					}
					e.Cmd("enchant %s knockback 2", a.Name)
					a.Ticks(5)
					d.reset(2)
					d.note("iron sword with knockback 2", "%v", d.hit(12))
				}
			}

			e.Phase("armour")
			e.Cmd("clear %s", a.Name)
			a.Ticks(4)
			e.Cmd("give %s diamond_sword", a.Name)
			a.WaitFor(40, func() bool { return a.has("minecraft:diamond_sword") >= 0 })
			var slot int
			a.State(func() { slot = a.has("minecraft:diamond_sword") })
			a.selectSlot(slot)
			for _, set := range []string{"leather", "iron", "diamond", "netherite"} {
				for _, p := range [][2]string{{"head", "helmet"}, {"chest", "chestplate"}, {"legs", "leggings"}, {"feet", "boots"}} {
					e.Cmd("replaceitem entity %s slot.armor.%s 0 %s_%s", v.Name, p[0], set, p[1])
				}
				a.Ticks(5)
				d.reset(2)
				d.note("diamond sword on full "+set, "%v", d.hit(12))
			}
			for _, p := range []string{"head", "chest", "legs", "feet"} {
				e.Cmd("replaceitem entity %s slot.armor.%s 0 air", v.Name, p)
			}

			e.Phase("shield")
			e.Cmd("give %s shield", v.Name)
			v.WaitFor(40, func() bool { return v.has("minecraft:shield") >= 0 })
			var vs int
			v.State(func() { vs = v.has("minecraft:shield") })
			v.selectSlot(vs)
			d.reset(2)
			d.note("diamond sword on a held shield, not sneaking", "%v", d.hit(12))
			for _, delay := range []int{1, 3, 5, 7, 10} {
				d.reset(2)
				v.Hold(Controls{Sneak: true})
				v.Ticks(delay)
				h := d.hit(12)
				v.Hold(Controls{})
				d.note(fmt.Sprintf("diamond sword on a shield raised %d ticks before", delay), "%v", h)
			}
			e.Cmd("clear %s", a.Name)
			a.Ticks(4)
			e.Cmd("give %s iron_axe", a.Name)
			a.WaitFor(40, func() bool { return a.has("minecraft:iron_axe") >= 0 })
			a.State(func() { slot = a.has("minecraft:iron_axe") })
			a.selectSlot(slot)
			d.reset(2)
			v.Hold(Controls{Sneak: true})
			v.Ticks(12)
			h1 := d.hit(12)
			h2 := d.hit(12)
			v.Ticks(40)
			h3 := d.hit(12)
			v.Ticks(80)
			h4 := d.hit(12)
			v.Hold(Controls{})
			d.note("iron axe on a raised shield: at once, 12 ticks, 64 ticks and 156 ticks later", "%v | %v | %v | %v", h1, h2, h3, h4)
		},
	})
}

// arm clears the attacker's inventory and puts one item in its hand.
func (d *duel) arm(item string, enchants ...string) bool {
	d.e.Cmd("clear %s", d.a.Name)
	d.a.Ticks(4)
	d.e.Cmd("give %s %s", d.a.Name, item)
	d.a.WaitFor(40, func() bool { return d.a.has("minecraft:"+item) >= 0 })
	slot := -1
	d.a.State(func() { slot = d.a.has("minecraft:" + item) })
	if slot < 0 {
		return false
	}
	d.a.selectSlot(slot)
	d.a.Ticks(3)
	for _, en := range enchants {
		d.e.Cmd("enchant %s %s", d.a.Name, en)
		d.a.Ticks(4)
	}
	return true
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "pvp2",
		What:    "combat in finer steps: sprint and Knockback pushes, victims in the air, critical hits through a jump, reach, shield timing",
		Spot:    [2]int{400, 300},
		Measure: true,
		Run: func(e *Env) {
			a := e.Join("Striker")
			v := e.Join("Target")
			e.Cmd("gamerule pvp true")
			e.Cmd("gamerule naturalregeneration false")
			d := &duel{e: e, a: a, v: v, x: float64(e.Scn.Spot[0]) + 0.5, z: float64(e.Scn.Spot[1]) + 0.5}
			d.reset(2)
			a.Ticks(70)
			a.State(func() {
				for id, en := range a.Ents {
					if en.Type == "minecraft:player" {
						d.vid = id
					}
				}
			})
			sprintHit := func(name string) {
				d.reset(4)
				a.Hold(Controls{Forward: 1, Sprint: true})
				a.Ticks(8)
				h := d.hit(12)
				a.Hold(Controls{})
				d.note(name, "%v", h)
			}
			e.Phase("knock")
			d.arm("iron_sword")
			sprintHit("sprint, no enchant")
			// Sprint flag on but standing still.
			d.reset(4)
			a.Hold(Controls{Forward: 1, Sprint: true})
			a.Ticks(8)
			a.Hold(Controls{Sprint: true})
			a.Ticks(10)
			h := d.hit(12)
			a.Hold(Controls{})
			d.note("sprint key held but standing still", "%v", h)
			d.arm("iron_sword", "knockback 1")
			d.reset(2)
			d.note("knockback 1", "%v", d.hit(12))
			sprintHit("sprint + knockback 1")
			d.arm("iron_sword", "knockback 2")
			d.reset(2)
			d.note("knockback 2", "%v", d.hit(12))
			sprintHit("sprint + knockback 2")
			// Knockback 2 from the side: is the push along the attacker's look or away from it?
			d.reset(2)
			a.Look(45, 0)
			d.note("knockback 2 looking 45 degrees off", "%v", d.hit(12))
			d.arm("iron_sword")
			d.reset(2)
			a.Look(45, 0)
			d.note("plain hit looking 45 degrees off", "%v", d.hit(12))
			// The attacker stands diagonally.
			d.reset(2)
			e.Place(a, d.x+1.5, d.z+0.5)
			a.Look(45, 0)
			d.note("plain hit from the side (attacker +1.5 x, -1.5 z of the victim)", "%v", d.hit(12))

			e.Phase("air")
			for _, wait := range []int{1, 3, 5, 7, 9, 11} {
				d.reset(2)
				v.Hold(Controls{Jump: true})
				v.Ticks(2)
				v.Hold(Controls{})
				v.Ticks(wait)
				var vy float64
				var ground bool
				v.State(func() { vy, ground = v.Vel[1], v.OnGround })
				d.note(fmt.Sprintf("hit on a victim %d ticks into a jump", wait+2), "vy %.4f ground %v: %v", vy, ground, d.hit(12))
			}

			e.Phase("crit")
			for _, wait := range []int{2, 4, 7, 9, 10} {
				d.reset(2)
				a.Hold(Controls{Jump: true})
				a.Ticks(2)
				a.Hold(Controls{})
				a.Ticks(wait)
				var vy float64
				var ground bool
				a.State(func() { vy, ground = a.Vel[1], a.OnGround })
				d.note(fmt.Sprintf("hit %d ticks into the attacker's jump", wait+2), "attacker vy %.4f ground %v: %v", vy, ground, d.hit(12))
			}
			// Sprint-jump crit.
			d.reset(5)
			a.Hold(Controls{Forward: 1, Sprint: true})
			a.Ticks(4)
			a.Hold(Controls{Forward: 1, Sprint: true, Jump: true})
			a.Ticks(2)
			a.Hold(Controls{Forward: 1, Sprint: true})
			a.Ticks(8)
			var vy float64
			a.State(func() { vy = a.Vel[1] })
			h = d.hit(12)
			a.Hold(Controls{})
			d.note("sprinting and falling", "attacker vy %.4f: %v", vy, h)
			// Crit with sharpness.
			d.arm("iron_sword", "sharpness 5")
			d.reset(2)
			a.Hold(Controls{Jump: true})
			a.Ticks(2)
			a.Hold(Controls{})
			a.Ticks(8)
			d.note("falling with sharpness 5", "%v", d.hit(12))
			d.arm("stick")
			d.reset(2)
			a.Hold(Controls{Jump: true})
			a.Ticks(2)
			a.Hold(Controls{})
			a.Ticks(8)
			d.note("falling with a stick", "%v", d.hit(12))

			e.Phase("reach")
			d.arm("iron_sword")
			for _, gap := range []float64{6.0, 6.2, 6.4, 6.6, 6.8} {
				d.reset(gap)
				d.note(fmt.Sprintf("iron sword from %.1f blocks", gap), "%v", d.hit(12))
			}

			e.Phase("immunity")
			for _, gapTicks := range []int{8, 9, 10, 11, 12} {
				d.reset(2)
				d.hit(gapTicks)
				e.Cmd("tp %s %.1f -60 %.1f", v.Name, d.x, d.z+2)
				d.note(fmt.Sprintf("second hit %d ticks after the first", gapTicks), "%v", d.hit(12))
			}
			// A stronger hit inside the immunity window.
			d.arm("stick")
			d.reset(2)
			d.hit(3)
			d.arm("iron_sword")
			d.note("iron sword a few ticks after a stick hit", "%v", d.hit(12))

			e.Phase("shield")
			e.Cmd("give %s shield", v.Name)
			v.WaitFor(40, func() bool { return v.has("minecraft:shield") >= 0 })
			var vs int
			v.State(func() { vs = v.has("minecraft:shield") })
			v.selectSlot(vs)
			for round := 0; round < 2; round++ {
				for delay := 0; delay <= 10; delay++ {
					d.reset(2)
					v.Hold(Controls{Sneak: true})
					v.Ticks(delay)
					h := d.hit(12)
					v.Hold(Controls{})
					d.note(fmt.Sprintf("round %d: shield raised %d ticks before the hit", round, delay), "%v", h)
				}
			}
			// What the attacker gets when blocked.
			d.reset(2)
			v.Hold(Controls{Sneak: true})
			v.Ticks(15)
			from := a.seq()
			a.Attack(d.vid)
			a.Ticks(10)
			var am string
			for _, r := range a.Records()[from:] {
				if m, ok := r.Pk.(*packet.SetActorMotion); ok && r.FromServer && m.EntityRuntimeID == a.RuntimeID {
					am += fmt.Sprintf("%.3f %.3f %.3f; ", m.Velocity[0], m.Velocity[1], m.Velocity[2])
				}
			}
			v.Hold(Controls{})
			d.note("the attacker's own push when its hit is blocked", "%s", am)
			// Axe: how long is the shield down?
			d.arm("iron_axe")
			for _, later := range []int{20, 60, 95, 105, 120} {
				d.reset(2)
				v.Hold(Controls{Sneak: true})
				v.Ticks(15)
				h1 := d.hit(1)
				v.Ticks(later)
				e.Cmd("tp %s %.1f -60 %.1f", v.Name, d.x, d.z+2)
				v.Ticks(3)
				h2 := d.hit(12)
				v.Hold(Controls{})
				d.note(fmt.Sprintf("axe on a shield, then again %d ticks later", later+4), "%v | %v", h1, h2)
				v.Ticks(100)
			}
		},
	})
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "pvp3",
		What:    "every weapon's damage, knockback resistance, a stronger hit inside the hurt time, hits on mobs",
		Spot:    [2]int{500, 300},
		Measure: true,
		Run: func(e *Env) {
			a := e.Join("Striker")
			v := e.Join("Target")
			e.Cmd("gamerule pvp true")
			e.Cmd("gamerule naturalregeneration false")
			d := &duel{e: e, a: a, v: v, x: float64(e.Scn.Spot[0]) + 0.5, z: float64(e.Scn.Spot[1]) + 0.5}
			d.reset(2)
			a.Ticks(70)
			a.State(func() {
				for id, en := range a.Ents {
					if en.Type == "minecraft:player" {
						d.vid = id
					}
				}
			})
			e.Phase("table")
			var table string
			for _, tier := range []string{"wooden", "stone", "copper", "golden", "iron", "diamond", "netherite"} {
				for _, kind := range []string{"sword", "axe", "pickaxe", "shovel", "hoe", "spear"} {
					item := tier + "_" + kind
					if !d.arm(item) {
						table += item + "=? "
						continue
					}
					d.reset(2)
					h := d.hit(11)
					table += fmt.Sprintf("%s=%g ", item, h.Damage)
				}
			}
			for _, item := range []string{"trident", "mace", "stick", "diamond", "bow", "shears", "fishing_rod", "blaze_rod"} {
				if !d.arm(item) {
					table += item + "=? "
					continue
				}
				d.reset(2)
				h := d.hit(11)
				table += fmt.Sprintf("%s=%g ", item, h.Damage)
			}
			d.note("weapon table", "%s", table)

			e.Phase("resistance")
			d.arm("iron_sword")
			e.Cmd("replaceitem entity %s slot.armor.head 0 netherite_helmet", v.Name)
			d.reset(2)
			d.note("one netherite piece", "%v", d.hit(12))
			e.Cmd("replaceitem entity %s slot.armor.chest 0 netherite_chestplate", v.Name)
			d.reset(2)
			d.note("two netherite pieces", "%v", d.hit(12))
			d.reset(4)
			a.Hold(Controls{Forward: 1, Sprint: true})
			a.Ticks(8)
			h := d.hit(12)
			a.Hold(Controls{})
			d.note("two netherite pieces, sprint hit", "%v", h)
			e.Cmd("replaceitem entity %s slot.armor.head 0 air", v.Name)
			e.Cmd("replaceitem entity %s slot.armor.chest 0 air", v.Name)

			e.Phase("stronger")
			e.Cmd("clear %s", a.Name)
			a.Ticks(4)
			e.Cmd("give %s stick", a.Name)
			e.Cmd("give %s iron_sword", a.Name)
			a.WaitFor(40, func() bool { return a.has("minecraft:iron_sword") >= 0 && a.has("minecraft:stick") >= 0 })
			var s1, s2 int
			a.State(func() { s1, s2 = a.has("minecraft:stick"), a.has("minecraft:iron_sword") })
			a.selectSlot(s1)
			d.reset(2)
			h1 := d.hit(2)
			a.selectSlot(s2)
			a.Ticks(1)
			h2 := d.hit(12)
			d.note("stick, then an iron sword 3 ticks later", "%v | %v", h1, h2)

			e.Phase("mob")
			e.Cmd("gamerule domobspawning false")
			for _, mob := range []string{"cow", "zombie"} {
				d.arm("iron_sword")
				d.reset(2)
				e.Cmd("tp %s %.1f -60 %.1f", v.Name, d.x+20, d.z)
				e.Cmd("summon %s %.1f -60 %.1f", mob, d.x, d.z+2)
				a.Ticks(20)
				var mid uint64
				a.State(func() {
					for id, en := range a.Ents {
						if en.Type == "minecraft:"+mob {
							mid = id
						}
					}
				})
				if mid == 0 {
					d.note("hit a "+mob, "never seen")
					continue
				}
				read := func() (float32, mgl32.Vec3) {
					var hp float32
					var pos mgl32.Vec3
					a.State(func() {
						if en := a.Ents[mid]; en != nil {
							hp, pos = en.Attributes["minecraft:health"].Value, en.Pos
						}
					})
					return hp, pos
				}
				hp0, p0 := read()
				from := a.seq()
				a.Attack(mid)
				a.Ticks(3)
				var motion string
				for _, r := range a.Records()[from:] {
					if m, ok := r.Pk.(*packet.SetActorMotion); ok && r.FromServer && m.EntityRuntimeID == mid && motion == "" {
						motion = fmt.Sprintf("%.3f %.3f %.3f", m.Velocity[0], m.Velocity[1], m.Velocity[2])
					}
				}
				a.Ticks(20)
				hp1, p1 := read()
				d.note("hit a "+mob+" with an iron sword", "health %.1f -> %.1f, motion sent %q, moved %.2f %.2f %.2f", hp0, hp1, motion, p1[0]-p0[0], p1[1]-p0[1], p1[2]-p0[2])
				e.Cmd("kill @e[type=%s]", mob)
			}
		},
	})
}

// pvpj plays the fights of tools/combat_bot.py (two Java players) with two Bedrock players.
// With Flint's default Java combat rules both must print the same numbers: that is what
// "Java and Bedrock players feel the same" means. Run it against Flint alone.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "pvpj",
		What:    "Bedrock players under Flint's Java combat rules: the numbers tools/combat_bot.py gets for Java players",
		Spot:    [2]int{420, 300},
		Measure: true,
		Run: func(e *Env) {
			a := e.Join("Striker")
			v := e.Join("Target")
			e.Cmd("gamerule pvp true")
			e.Cmd("gamerule naturalregeneration false")
			e.Cmd("gamerule domobspawning false")
			d := &duel{e: e, a: a, v: v, x: float64(e.Scn.Spot[0]) + 0.5, z: float64(e.Scn.Spot[1]) + 0.5}
			d.reset(2)
			a.Ticks(70)
			a.State(func() {
				for id, en := range a.Ents {
					if en.Type == "minecraft:player" {
						d.vid = id
					}
				}
			})
			// want: the lines vanilla 26.4.1 gives tools/combat_bot.py (several where a tick more or less
			// changes the number). Only Flint is held to them.
			line := func(name string, h Hit, want ...string) {
				push := "none"
				if h.Pushed {
					push = fmt.Sprintf("%.2f %.2f %.2f", h.Motion[0], h.Motion[1], h.Motion[2])
				}
				got := fmt.Sprintf("damage %.2f push %s", h.Damage, push)
				ok := e.Srv.Kind != "flint"
				for _, w := range want {
					ok = ok || w == got
				}
				e.Check(name, ok, "%s", got)
			}
			ready := func(gap float64) {
				d.reset(gap)
				a.Ticks(30)
			}
			e.Phase("fist")
			ready(2)
			line("fist", d.hit(12), "damage 1.00 push 0.00 0.36 0.40")
			e.Phase("sword")
			d.arm("iron_sword")
			ready(2)
			line("iron sword, recharged", d.hit(12), "damage 6.00 push 0.00 0.36 0.40")
			ready(2)
			d.hit(10)
			// Not recharged yet (an iron sword needs 12.5 ticks): 4.59 after 10 ticks, 5.26 after 11.
			// The victim comes down from the first hit just then. The server knows how fast it falls,
			// and half of that is missing from the push up when it has landed (0.40 less up to
			// 0.18); in the air it goes on falling. One tick decides which.
			var again []string
			for _, dmg := range []string{"4.59", "5.26"} {
				for up := 20; up <= 40; up++ {
					again = append(again, fmt.Sprintf("damage %s push 0.00 0.%d 0.40", dmg, up), fmt.Sprintf("damage %s push 0.00 -0.%d 0.40", dmg, up))
				}
			}
			line("iron sword again 10 ticks later", d.hit(12), append(again, "damage 0.00 push none")...)
			ready(4)
			a.Hold(Controls{Forward: 1, Sprint: true})
			a.Ticks(8)
			h := d.hit(12)
			a.Hold(Controls{})
			line("iron sword while sprinting", h, "damage 6.00 push 0.00 0.40 0.70")
			ready(2)
			a.Hold(Controls{Jump: true})
			a.Ticks(2)
			a.Hold(Controls{})
			// Early on the way down, but with one move down sent. On the last tick before it lands
			// the server's own copy of the player may already stand when the blow comes, and then
			// it is no critical hit, on Mojang's Java server either.
			a.WaitFor(20, func() bool { return a.Vel[1] < -0.05 })
			a.Ticks(1)
			line("iron sword while falling", d.hit(12), "damage 9.00 push 0.00 0.36 0.40")
			e.Phase("knockback")
			d.arm("iron_sword", "knockback 2")
			ready(2)
			line("iron sword with knockback 2", d.hit(12), "damage 6.00 push 0.00 0.40 1.20")
			// The cooldown meter Flint draws for Bedrock players (their client has none).
			bars, last := 0, ""
			for _, r := range a.Records() {
				if pk, ok := r.Pk.(*packet.SetTitle); ok && r.FromServer && pk.ActionType == packet.TitleActionSetActionBar {
					bars++
					if strings.TrimSpace(pk.Text) != "" {
						last = pk.Text
					}
				}
			}
			d.e.Check("cooldown meter", bars > 0 || e.Srv.Kind != "flint", "%d action bar updates, such as %q", bars, last)
		},
	})
}
