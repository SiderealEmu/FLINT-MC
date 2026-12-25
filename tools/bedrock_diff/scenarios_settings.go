package main

import (
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// The settings screen of Bedrock's pause menu, by which an operator changes the world: game rules,
// difficulty, game modes, what others may do.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "settings", What: "an operator, then a guest, changes game rules, difficulty and game modes in the settings screen",
		Packets: []string{"GameRulesChanged", "SetDifficulty", "SetDefaultGameType", "SetPlayerGameType", "UpdatePlayerGameType", "Text", "CommandOutput", "UpdateAbilities", "SettingsCommand"},
		Spot:    [2]int{2420, 300},
		Run: func(e *Env) {
			boss, guest := e.Join("Boss"), e.Join("Guest")
			sx, sz := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(boss, sx, sz)
			e.Place(guest, sx+3, sz)
			e.Console("op %s", boss.Name)
			boss.Ticks(20)
			for _, c := range []*Client{guest, boss} {
				who := map[*Client]string{guest: "guest: ", boss: "operator: "}[c]
				say := func(what string, pk packet.Packet) {
					e.Phase(who + what)
					c.Send(pk)
					c.Ticks(12)
				}
				say("game rule", &packet.SettingsCommand{CommandLine: "/gamerule keepinventory true", SuppressOutput: true})
				say("game rule told", &packet.SettingsCommand{CommandLine: "/gamerule keepinventory false"})
				say("difficulty", &packet.SetDifficulty{Difficulty: 3})
				say("default game mode", &packet.SetDefaultGameType{GameType: 1})
				say("own game mode", &packet.SetPlayerGameType{GameType: 1})
				say("own game mode back", &packet.SetPlayerGameType{GameType: 0})
				say("default game mode back", &packet.SetDefaultGameType{GameType: 0})
				say("difficulty back", &packet.SetDifficulty{Difficulty: 2})
			}
			var self int64
			guest.State(func() { self = guest.UniqueID })
			for _, r := range []struct {
				what  string
				level int32
				flags uint16
			}{{"a visitor", 0, 0}, {"a member", 1, 0x3f}, {"an operator", 2, 0xff}, {"of a kind of its own", 3, 0x21}, {"a member again", 1, 0x3f}} {
				e.Phase("operator: the guest becomes " + r.what)
				boss.Send(&packet.RequestPermissions{EntityUniqueID: self, PermissionLevel: r.level, RequestedPermissions: r.flags})
				boss.Ticks(12)
			}
			e.Phase("guest: makes itself an operator")
			guest.Send(&packet.RequestPermissions{EntityUniqueID: self, PermissionLevel: 2, RequestedPermissions: 0xff})
			guest.Ticks(12)
		},
	})
}
