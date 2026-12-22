package main

import (
	"archive/zip"
	"io"
	"strconv"
	"strings"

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

func init() {
	scenarios = append(scenarios, &Scenario{
		Name:    "look",
		What:    "Java's look on Bedrock: its pack, the attack indicator, the sweep and the damage hearts",
		Spot:    [2]int{460, 300},
		Mobs:    []string{"minecraft:cow"},
		Measure: true,
		Run: func(e *Env) {
			if e.Srv.Kind != "flint" {
				return
			}
			a := e.Join("Looker")
			files := a.packFiles()
			want := []string{"manifest.json", "ui/_ui_defs.json", "ui/hud_screen.json", "ui/flint_sword.json", "particles/flint_sweep_attack.json", "textures/flint/ui/crosshair_attack_indicator_progress.png"}
			missing := []string{}
			for _, f := range want {
				if !files[f] {
					missing = append(missing, f)
				}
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
		},
	})
}
