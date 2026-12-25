package main

import (
	"fmt"
	"sort"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "learn", What: "a newcomer finds one thing after another: which recipes come into the recipe book (run with -only; each server has its own rules on that)",
		Measure: true,
		Spot:    [2]int{2540, 900},
		Run:     runLearn,
	})
}

// recipeMakes is what each recipe the client was sent makes, by the recipe's name.
func (c *Client) recipeMakes() map[string]string {
	names := map[int32]string{}
	makes := map[string]string{}
	c.State(func() {
		for _, r := range c.recs {
			if p, ok := r.Pk.(*packet.ItemRegistry); ok {
				for _, it := range p.Items {
					names[int32(it.RuntimeID)] = strings.TrimPrefix(it.Name, "minecraft:")
				}
			}
		}
		add := func(id, block string, out []protocol.ItemStack) {
			if len(out) > 0 {
				makes[id] = names[out[0].NetworkID]
				if block != "crafting_table" {
					makes[id] += " in " + block
				}
			}
		}
		for _, r := range c.recs {
			if p, ok := r.Pk.(*packet.CraftingData); ok {
				for _, x := range p.ShapedRecipes {
					add(x.RecipeID, x.Block, x.Output)
				}
				for _, x := range p.ShapelessRecipes {
					add(x.RecipeID, x.Block, x.Output)
				}
				for _, x := range p.UserDataShapelessRecipes {
					add(x.RecipeID, x.Block, x.Output)
				}
			}
		}
	})
	return makes
}

// learned is what a client was told since mark of its recipe book.
func (c *Client) learned(mark int, makes map[string]string) string {
	var out []string
	c.State(func() {
		for _, r := range c.recs[mark:] {
			p, ok := r.Pk.(*packet.UnlockedRecipes)
			if !ok {
				continue
			}
			set := map[string]bool{}
			for _, id := range p.Recipes {
				if m, ok := makes[id]; ok {
					set[m] = true
				} else {
					set["?"+id] = true
				}
			}
			var list []string
			for m := range set {
				list = append(list, m)
			}
			sort.Strings(list)
			if len(list) > 25 {
				list = append(list[:25], "...")
			}
			out = append(out, fmt.Sprintf("type %d, %d recipes: %s", p.UnlockType, len(p.Recipes), strings.Join(list, ", ")))
		}
	})
	return strings.Join(out, "; ")
}

func runLearn(e *Env) {
	a := e.Join("Learner")
	a.Ticks(20)
	makes := a.recipeMakes()
	e.Check("on joining", true, "%s", a.learned(0, makes))
	e.Console("gamemode survival Learner")
	for _, item := range []string{"oak_log", "oak_planks", "stick", "cobblestone", "iron_ingot", "beef", "redstone", "white_wool"} {
		m := a.seq()
		e.Phase(item)
		e.Console("give Learner %s", item)
		a.Ticks(20)
		e.Check(item, true, "%s", a.learned(m, makes))
	}
	m := a.seq()
	e.Phase("into the water")
	e.Place(a, float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5)
	e.Console("setblock %d -60 %d water", e.Scn.Spot[0], e.Scn.Spot[1])
	a.Ticks(20)
	e.Check("in water", true, "%s", a.learned(m, makes))
	e.Console("setblock %d -60 %d air", e.Scn.Spot[0], e.Scn.Spot[1])
	for _, c := range []string{"recipe take Learner minecraft:furnace", "recipe give Learner minecraft:furnace"} {
		m := a.seq()
		e.Phase(c)
		e.Console("%s", c)
		a.Ticks(10)
		e.Check(c, true, "%s", a.learned(m, makes))
	}
}
