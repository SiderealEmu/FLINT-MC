package main

import (
	"strings"

	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Commands a player types: what the player and somebody next to it are sent. The two servers
// have different commands (Flint has Java's), so each step names both; what they do is the
// same.

// typed is one command a player types.
type typed struct {
	phase      string
	flint, bds string
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "typed", What: "commands typed by a player without and with the right to them",
		Spot: [2]int{920, 1420},
		Run: func(e *Env) {
			a := e.Join("Typist")
			b := e.Join("Reader")
			x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(a, x, z)
			e.Place(b, x+4, z)
			a.Ticks(20)
			run := func(list []typed) {
				for _, t := range list {
					line := t.flint
					if e.Srv.Kind != "flint" && t.bds != "" {
						line = t.bds
					}
					e.Phase(t.phase)
					a.Command(line)
					a.Ticks(12)
				}
			}
			run([]typed{
				{"refused", "time set 6000", ""},
				{"unknown", "nosuchcommand", ""},
				{"tell", "tell Reader psst", ""},
				{"me", "me waves", ""},
			})
			e.Phase("op")
			e.Console("op Typist")
			a.Ticks(20)
			run([]typed{
				{"unfinished", "give", ""},
				{"nobody", "give Nobody diamond", ""},
				{"give", "give @s diamond 3", ""},
				{"sword", "give @s iron_sword", ""},
				{"clear", "clear @s", ""},
				{"levels", "xp add @s 5 levels", "xp 5L @s"},
				{"points", "xp add @s 3 points", "xp 3 @s"},
				{"nolevels", "xp add @s -5 levels", "xp -5L @s"},
				{"effect", "effect give @s speed 30 1", "effect @s speed 30 1"},
				{"noeffect", "effect clear @s", "effect @s clear"},
				{"setblock", "setblock ~2 ~ ~ stone", ""},
				{"fill", "fill ~2 ~ ~ ~2 ~2 ~ glass", ""},
				{"unfill", "fill ~2 ~ ~ ~2 ~2 ~ air", ""},
				{"time", "time set 6000", ""},
				{"rain", "weather rain", ""},
				{"sun", "weather clear", ""},
				{"difficulty", "difficulty hard", ""},
				{"easy", "difficulty easy", ""},
				{"rule", "gamerule keep_inventory true", "gamerule keepinventory true"},
				{"norule", "gamerule keep_inventory false", "gamerule keepinventory false"},
				{"titletimes", "title @a times 5 20 5", ""},
				{"title", `title @a title "Hi"`, "title @a title Hi"},
				{"subtitle", `title @a subtitle "there"`, "title @a subtitle there"},
				{"actionbar", `title @a actionbar "you"`, "title @a actionbar you"},
				{"titleclear", "title @a clear", ""},
				{"titlereset", "title @a reset", ""},
				{"playsound", "playsound entity.experience_orb.pickup master @a", "playsound random.orb @a"},
				{"stopsound", "stopsound @a", ""},
				{"say", "say hello", ""},
				{"tellraw", `tellraw @a {"text":"raw"}`, `tellraw @a {"rawtext":[{"text":"raw"}]}`},
				{"spawnpoint", "spawnpoint @s ~ ~ ~", ""},
				{"objective", "scoreboard objectives add kills dummy", ""},
				{"sidebar", "scoreboard objectives setdisplay sidebar kills", ""},
				{"score", "scoreboard players set @s kills 5", ""},
				{"addscore", "scoreboard players add @s kills 2", ""},
				{"list", "scoreboard objectives setdisplay list kills", ""},
				{"belowname", "scoreboard objectives setdisplay below_name kills", "scoreboard objectives setdisplay belowname kills"},
				{"noobjective", "scoreboard objectives remove kills", ""},
				{"creative", "gamemode creative", ""},
				{"survival", "gamemode survival Typist", ""},
				{"tp", "tp @s ~1 ~ ~", ""},
				{"hurt", "damage @s 3 generic", "damage @s 3 none"},
				{"kill", "kill @s", ""},
			})
			e.Phase("respawn")
			a.respawn()
			a.Ticks(40)
			e.Phase("deop")
			e.Console("deop Typist")
			a.Ticks(20)
		},
	})
}

// Command types a command into the chat.
func (c *Client) Command(line string) {
	id := uuid.New()
	c.Send(&packet.CommandRequest{
		CommandLine:   "/" + strings.TrimPrefix(line, "/"),
		CommandOrigin: protocol.CommandOrigin{Origin: protocol.CommandOriginPlayer, UUID: id, RequestID: id.String()},
		Version:       "latest",
	})
}

// respawn does what the game does when the player presses Respawn.
func (c *Client) respawn() {
	var before int
	c.State(func() { before = c.Respawns })
	c.Send(&packet.Respawn{State: packet.RespawnStateClientReadyToSpawn, EntityRuntimeID: c.RuntimeID})
	c.WaitFor(60, func() bool { return c.Respawns > before })
	c.Send(&packet.PlayerAction{EntityRuntimeID: c.RuntimeID, ActionType: protocol.PlayerActionRespawn})
}
