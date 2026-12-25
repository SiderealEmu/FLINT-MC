package main

import (
	"archive/zip"
	"fmt"
	"io"
	"strconv"
	"strings"
	"time"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Java's look for Bedrock players (src/looks): the pack a client downloads, and what the
// server tells it to draw. Mojang's server has none of it, so this plays on Flint alone, with
//
//	BEDROCK_DIFF_FLINT_CONFIG=$'[looks]\nstyle = "java"'
//
// How it looks can only be seen in the real game.

const swordMark = "flint:sword:"

// packFiles are the names of the files in the packs the client was given.
func (c *Client) packFiles() map[string]bool {
	files := map[string]bool{}
	for _, p := range c.conn.ResourcePacks() {
		r, err := zip.NewReader(io.NewSectionReader(readerAt{p.ReadAt}, 0, int64(p.Len())), int64(p.Len()))
		if err != nil {
			continue
		}
		for _, f := range r.File {
			files[f.Name] = true
		}
	}
	return files
}

type readerAt struct {
	read func(b []byte, off int64) (int, error)
}

func (r readerAt) ReadAt(b []byte, off int64) (int, error) { return r.read(b, off) }

// swords are the indicator's texts since a mark, without what they all begin with.
func (c *Client) swords(from int) (all []string) {
	for _, r := range c.Records()[from:] {
		if t, ok := r.Pk.(*packet.Text); ok && t.TextType == packet.TextTypeTip {
			all = append(all, strings.TrimPrefix(t.Message, swordMark))
		}
	}
	return
}

func sum(of map[string]int) (all int) {
	for _, n := range of {
		all += n
	}
	return
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "look",
		What:    "Java's look on Bedrock: its pack, the attack indicator, blows, armor stands, mobs and the border",
		Spot:    [2]int{460, 300},
		Mobs:    []string{"minecraft:cow", "minecraft:armor_stand", "minecraft:evocation_illager", "minecraft:rabbit", "minecraft:arrow"},
		Measure: true,
		Run: func(e *Env) {
			if e.Srv.Kind != "flint" {
				return
			}
			a := e.Join("Looker")
			want := []string{"manifest.json", "ui/_ui_defs.json", "ui/hud_screen.json", "ui/flint_sword.json", "particles/flint_sweep_attack.json", "textures/flint/ui/crosshair_attack_indicator_progress.png",
				"sounds/flint/player/attack/sweep1.ogg", "entity/evocation_illager.entity.json", "entity/rabbit.entity.json", "entity/arrow.entity.json", "models/entity/armor_stand.geo.json", "particles/flint_border_still_x0.json"}
			look := func() (files map[string]bool, missing []string) {
				files = a.packFiles()
				for _, f := range want {
					if !files[f] {
						missing = append(missing, f)
					}
				}
				return
			}
			files, missing := look()
			if len(missing) > 0 {
				// A file of Mojang's did not arrive. The server asks again after a minute, and who
				// joins then gets the whole pack.
				fmt.Printf("  the pack lacks %v: joining again in 80 seconds\n", missing)
				a.Close()
				time.Sleep(80 * time.Second)
				a = e.Join("Looker")
				files, missing = look()
			}
			e.Check("the pack arrives whole", len(missing) == 0, "%d files, missing %v", len(files), missing)

			e.Cmd("gamerule domobspawning false")
			X, Z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(a, X, Z)
			d := &duel{e: e, a: a}
			e.Console("summon cow %.1f -60 %.1f {NoAI:1b,attributes:[{id:\"minecraft:max_health\",base:200.0}],Health:200f}", X, Z+2)
			var cow uint64
			a.WaitFor(60, func() bool {
				for id, en := range a.Ents {
					if en.Type == "minecraft:cow" {
						cow = id
					}
				}
				return cow != 0
			})
			d.arm("iron_sword")
			a.Look(0, 20)
			a.Ticks(20)

			// One hit, and what the sword shows until it is ready again.
			hit := func(aim bool) ([]string, []string) {
				target := uint64(0)
				if aim {
					target = cow
				}
				a.Send(&packet.Interact{ActionType: packet.InteractActionMouseOverEntity, TargetEntityRuntimeID: target})
				a.Ticks(20)
				from := a.seq()
				a.Attack(cow)
				a.Ticks(20)
				var particles []string
				for _, r := range a.Records()[from:] {
					if s, ok := r.Pk.(*packet.PlaySound); ok {
						particles = append(particles, s.SoundName)
					}
					if p, ok := r.Pk.(*packet.SpawnParticleEffect); ok {
						particles = append(particles, p.ParticleName)
					}
				}
				return a.swords(from), particles
			}
			fills := func(texts []string, mark string) (steps []int) {
				for _, t := range texts {
					if n, ok := strings.CutPrefix(t, mark); ok && n != "" {
						v, _ := strconv.Atoi(n)
						steps = append(steps, v)
					}
				}
				return
			}
			rising := func(steps []int) bool {
				for i := 1; i < len(steps); i++ {
					if steps[i] < steps[i-1] {
						return false
					}
				}
				return len(steps) >= 10
			}

			e.Phase("touch")
			texts, particles := hit(true)
			e.Check("tapping, the sword fills beside the hotbar", rising(fills(texts, "hotbar:")) && len(fills(texts, "crosshair:")) == 0 && texts[len(texts)-1] == "off", "%v", texts)
			has := func(name string) bool {
				for _, p := range particles {
					if p == name {
						return true
					}
				}
				return false
			}
			e.Check("the sweep and the hearts are Java's", has("flint:sweep_attack") && has("flint:damage_indicator"), "%v", particles)

			e.Check("so is the sound of it, to the one who struck too", has("flint.player.attack.sweep"), "%v", particles)

			e.Phase("crosshair")
			a.State(func() {
				a.inputMode, a.interaction = packet.InputModeGamePad, packet.InteractionModelCrosshair
			})
			a.Ticks(2)
			texts, _ = hit(true)
			e.Check("with a crosshair it fills under it and says when it is ready", rising(fills(texts, "crosshair:")) && len(fills(texts, "hotbar:")) == 0 && texts[len(texts)-1] == "ready:", "%v", texts)
			texts, _ = hit(false)
			e.Check("pointing at nothing it goes", rising(fills(texts, "crosshair:")) && texts[len(texts)-1] == "off", "%v", texts)

			// The tip's place is taken, so what else would show there comes over the hotbar.
			e.Phase("overlay")
			e.Console("time set noon")
			bx, bz := e.Scn.Spot[0]-2, e.Scn.Spot[1]
			e.Console("setblock %d -60 %d red_bed[facing=south,part=foot]", bx, bz)
			e.Console("setblock %d -60 %d red_bed[facing=south,part=head]", bx, bz+1)
			a.Ticks(10)
			from := a.seq()
			a.useBlock(protocol.BlockPos{int32(bx), -60, int32(bz)}, 1, [3]float32{0.5, 0.56, 0.5})
			a.Ticks(20)
			var bar []string
			for _, r := range a.Records()[from:] {
				if t, ok := r.Pk.(*packet.SetTitle); ok && t.ActionType == packet.TitleActionSetActionBar {
					bar = append(bar, t.Text)
				}
			}
			other := 0
			for _, r := range a.Records() {
				if t, ok := r.Pk.(*packet.Text); ok && t.TextType == packet.TextTypeTip && !strings.HasPrefix(t.Message, swordMark) {
					other++
				}
			}
			e.Check("other messages come over the hotbar", len(bar) == 1 && len(bar[0]) > 1 && other == 0, "%q, %d as tips", bar, other)

			e.Phase("stand")
			e.Console("kill @e[type=cow]")
			a.Ticks(5)
			from = a.seq()
			e.Console("summon armor_stand %.1f -60 %.1f {ShowArms:1b,Pose:{Body:[0f,0f,30f],RightArm:[-90f,10f,0f]}}", X, Z+3)
			a.Ticks(10)
			held := func() (all []string) {
				for _, r := range a.Records()[from:] {
					if p, ok := r.Pk.(*packet.AnimateEntity); ok && p.Animation == "animation.flint.armor_stand" {
						all = append(all, p.StopCondition)
					}
				}
				return
			}
			first := held()
			e.Console("data merge entity @e[type=armor_stand,limit=1] {ShowArms:0b,Pose:{Body:[0f,0f,0f]}}")
			a.Ticks(10)
			then := held()
			e.Check("an armor stand is held in any pose", len(first) == 1 && strings.Contains(first[0], "v.flint_r0z=30;") && strings.Contains(first[0], "v.flint_armless=0;") &&
				len(then) == 2 && strings.Contains(then[1], "v.flint_r3x=-90;v.flint_r3y=10;") && strings.Contains(then[1], "v.flint_armless=1;"), "%q", then)

			// What Bedrock has no look for is marked for the pack.
			e.Phase("mobs")
			e.Console("summon illusioner %.1f -60 %.1f {NoAI:1b}", X+2, Z+3)
			e.Console("summon rabbit %.1f -60 %.1f {NoAI:1b,RabbitType:99}", X-2, Z+3)
			e.Console("summon rabbit %.1f -60 %.1f {NoAI:1b,RabbitType:1}", X-3, Z+3)
			e.Console("summon spectral_arrow %.1f -59 %.1f {NoGravity:1b}", X, Z+4)
			a.Ticks(10)
			marked := map[string]int{}
			for _, r := range a.Records()[from:] {
				if p, ok := r.Pk.(*packet.AddActor); ok {
					if flags, ok := p.EntityMetadata[protocol.EntityDataKeyFlags].(int64); ok && flags>>protocol.EntityDataFlagBribed&1 != 0 {
						marked[p.EntityType]++
					}
				}
			}
			e.Check("the illusioner, the killer rabbit and the spectral arrow are marked", marked["minecraft:evocation_illager"] == 1 && marked["minecraft:rabbit"] == 1 && marked["minecraft:arrow"] == 1 && len(marked) == 3, "%v", marked)

			// An unseen illusioner's four copies (bedrock/conn/mirrors.rs), which Java's game draws.
			e.Phase("copies")
			illagers := func() (all []*Ent) {
				a.State(func() {
					for _, en := range a.Ents {
						if en.Type == "minecraft:evocation_illager" {
							c := *en
							all = append(all, &c)
						}
					}
				})
				return
			}
			bows := func(all []*Ent) (n int) {
				for _, en := range all {
					if en.Gear[0].NetworkID != 0 {
						n++
					}
				}
				return
			}
			alone := illagers()
			e.Console("item replace entity @e[type=illusioner] weapon.mainhand with bow")
			a.Ticks(5)
			e.Check("an illusioner that is seen is alone", len(alone) == 1 && bows(illagers()) == 1, "%d", len(alone))
			// spread is how many copies there are, and how far the farthest is from the real one.
			spread := func() (copies int, far float64) {
				for _, en := range illagers() {
					if en.RuntimeID == alone[0].RuntimeID {
						continue
					}
					copies++
					far = max(far, float64(en.Pos.Sub(alone[0].Pos).Len()))
				}
				return
			}
			if len(alone) == 1 {
				e.Console("effect give @e[type=illusioner] invisibility 100")
				a.Ticks(10)
				n, far := spread()
				all := illagers()
				open := 0
				for _, en := range all {
					if w, _ := en.Meta[protocol.EntityDataKeyWidth].(float32); en.RuntimeID != alone[0].RuntimeID && w != 0 {
						open++
					}
				}
				e.Check("unseen, it has four copies where it is, which nobody can hit", n == 4 && far < 0.1 && open == 0 && bows(all) == 4, "%d copies up to %.2f away, %d with a box, %d bows", n, far, open, bows(all))
				e.Console("damage @e[type=illusioner,limit=1] 1")
				a.Ticks(20)
				n, far = spread()
				e.Check("after a blow they are apart", n == 4 && far > 0.4 && far < 4.5, "%d copies up to %.2f away", n, far)
				e.Console("effect clear @e[type=illusioner]")
				a.Ticks(10)
				n, _ = spread()
				e.Check("seen again, it is alone", n == 0 && bows(illagers()) == 1, "%d copies, %d bows", n, bows(illagers()))
				e.Console("effect give @e[type=illusioner] invisibility 100")
				a.Ticks(10)
				e.Console("kill @e[type=illusioner]")
				a.Ticks(40)
				e.Check("they go with it", len(illagers()) == 0, "%d left", len(illagers()))
			}

			e.Phase("border")
			e.Console("worldborder center %.1f %.1f", X, Z)
			from = a.seq()
			e.Console("worldborder set 30")
			a.Ticks(10)
			walls := func() map[string]int {
				all := map[string]int{}
				for _, r := range a.Records()[from:] {
					if p, ok := r.Pk.(*packet.SpawnParticleEffect); ok {
						all[p.ParticleName]++
					}
				}
				return all
			}
			still := walls()
			total := 0
			for name, n := range still {
				if strings.HasPrefix(name, "flint:border_still_") {
					total += n
				}
			}
			// Four walls of 30 blocks: a wide piece and seven slim ones each, four or five high.
			e.Check("the border is Java's wall", total == sum(still) && total >= 4*8*4 && total <= 4*8*6, "%v", still)
			from = a.seq()
			e.Console("worldborder add 20 10")
			a.Ticks(25)
			e.Check("a growing one has its own colour", func() bool {
				for name := range walls() {
					if strings.HasPrefix(name, "flint:border_grows_") {
						return true
					}
				}
				return false
			}(), "%v", walls())
			e.Console("worldborder set 59999968")
			e.Console("worldborder center 0 0")
		},
	})
}
