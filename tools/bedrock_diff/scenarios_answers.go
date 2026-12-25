package main

import (
	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// What a client asks or tells now and then by itself: which of it is answered, and what others
// are told of it.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "answers", What: "a measurement: packets a client sends by itself (names typed on an anvil, abilities, emotes, armour hidden, settings), and who hears what of them",
		Measure: true,
		Spot:    [2]int{2440, 300},
		Run: func(e *Env) {
			o, c := e.Join("Bystander"), e.Join("Asker")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(o, x+3, z)
			e.Place(c, x, z)
			c.Look(0, 40)
			var self uint64
			c.State(func() { self = c.RuntimeID })
			say := func(what string, pk packet.Packet) {
				e.Phase(what)
				c.Send(pk)
				c.Ticks(12)
			}
			wear := func(what, slot, java string) {
				if e.Srv.Kind == "flint" {
					e.Console("item replace entity %s armor.%s with %s", c.Name, java, what)
				} else {
					e.Console("replaceitem entity %s slot.armor.%s 0 %s", c.Name, slot, what)
				}
			}
			mode := func(m string) {
				e.Phase("get ready: " + m)
				if e.Srv.Kind == "flint" {
					e.Console("gamemode %s %s", m, c.Name)
				} else {
					e.Console("gamemode %s %s", m, c.Name)
				}
				c.Ticks(10)
			}
			say("a text without a screen", &packet.FilterText{Text: "Nobody"})
			e.Phase("get ready: anvil")
			spec := `anvil ["minecraft:cardinal_direction"="south"]`
			if e.Srv.Kind == "flint" {
				spec = "anvil[facing=north]"
			}
			on := protocol.BlockPos{sx, -60, sz + 2}
			e.Console("setblock %d %d %d %s", on[0], on[1], on[2], spec)
			c.Ticks(5)
			_, ok := c.screen(on)
			e.Check("the screen opens", ok, "%v", ok)
			say("a name on the anvil", &packet.FilterText{Text: "Excalibur"})
			say("no name on the anvil", &packet.FilterText{Text: ""})
			e.Console("setblock %d %d %d air", on[0], on[1], on[2])
			c.Ticks(10)
			say("emotes", &packet.EmoteList{PlayerRuntimeID: self, EmotePieces: []uuid.UUID{uuid.MustParse("4c8ae710-df2e-47cd-814d-cc7bf21a3d67")}})
			say("inventory options", &packet.SetPlayerInventoryOptions{LeftInventoryTab: 3, RightInventoryTab: 2, Filtering: true, InventoryLayout: 2, CraftingLayout: 1})
			say("server settings", &packet.ServerSettingsRequest{})
			for _, m := range []string{"survival", "creative"} {
				mode(m)
				say(m+": may it fly", &packet.RequestAbility{Ability: packet.AbilityFlying, Value: true})
				say(m+": no more", &packet.RequestAbility{Ability: packet.AbilityFlying, Value: false})
			}
			mode("survival")
			wear("diamond_chestplate", "chest", "chest")
			wear("elytra", "chest", "chest")
			wear("golden_helmet", "head", "head")
			c.Ticks(10)
			say("armour hidden", &packet.PlayerToggleArmorVisibilityRequest{HideArmor: true})
			say("armour shown", &packet.PlayerToggleArmorVisibilityRequest{HideArmor: false})
			if e.Srv.Kind != "flint" {
				e.Phase("get ready: the rule")
				e.Console("gamerule invisiblearmor true")
				c.Ticks(10)
				say("rule: armour hidden", &packet.PlayerToggleArmorVisibilityRequest{HideArmor: true})
				e.Phase("rule: somebody comes")
				l := e.Join("Latecomer")
				e.Place(l, x+3, z+2)
				l.Ticks(20)
				say("rule: armour shown", &packet.PlayerToggleArmorVisibilityRequest{HideArmor: false})
				e.Console("gamerule invisiblearmor false")
			}
			say("multiplayer off", &packet.MultiPlayerSettings{ActionType: 1})
			say("multiplayer on", &packet.MultiPlayerSettings{ActionType: 0})
			e.Phase("the end")
			c.Ticks(10)
		},
	})
}
