// A race against the clock: from the plate of the start to the plate of the finish. An operator puts
// both down where they stand (/course start, /course finish), and the ten best times are kept.
package main

import (
	"errors"
	"fmt"
	"time"

	"github.com/SiderealEmu/FLINT-MC/plugin-sdk/go/flint"
)

//flint:impact 2

const (
	startPlate  = "minecraft:light_weighted_pressure_plate"
	finishPlate = "minecraft:heavy_weighted_pressure_plate"
)

var (
	limit  = flint.SettingTime("limit", "10m", "How long a run can take before it is over.")
	cheers = flint.SettingToggle("cheers", true, "Tell everybody when somebody has a new best time.")
	greets = flint.SettingText("greeting", "§eGo, {player}! §7Your best: {course.best|none yet}", "What is said to who begins a run.")

	// Who runs now, and which of their runs it is.
	runs = map[flint.ID]*run{}
	// Where an operator has just put a plate under their own feet, which is no race.
	putting = map[flint.ID]string{}
)

type run struct{ ticks uint32 }

func init() {
	flint.Register(flint.Plugin{
		Info: flint.NewPluginInfo("course", "Course", "0.1.0", func(info *flint.PluginInfo) {
			info.Description = "Races against the clock, from one plate to another"
		}),
		Enable: enable,
	})
	flint.OnPlatePress(pressed)
	flint.OnQuit(func(player flint.Player) flint.Outcome {
		delete(runs, player.ID)
		delete(putting, player.ID)
		return flint.Allow
	})
}

func main() {}

func enable() error {
	flint.AddCommand(flint.Command{
		Name:        "course",
		Description: "Races against the clock",
		Forms: [][]flint.CommandPart{
			{},
			{flint.PartWord("top"), flint.PartWhole("count", 1, 100)},
			{flint.PartWord("quit")},
			{flint.PartWord("start")},
			{flint.PartWord("finish")},
			{flint.PartWord("forget"), flint.PartText("who")},
		},
		Run: command,
	})
	flint.AddWord("course.best", "The best time of the player", func(_ string, about *flint.Player) string {
		if about == nil {
			return ""
		}
		best, err := bestOf(about.UUID)
		if err != nil || best == 0 {
			return ""
		}
		return clock(best)
	})
	return flint.DB.Batch("CREATE TABLE IF NOT EXISTS best (uuid TEXT PRIMARY KEY, name TEXT, ticks INTEGER)")
}

func command(call *flint.Call) error {
	switch {
	case call.Has("top"):
		return top(call, call.Whole("count"))
	case call.Has("quit"):
		player, err := call.Me()
		if err != nil {
			return err
		}
		if runs[player.ID] == nil {
			return errors.New("You are not running.")
		}
		delete(runs, player.ID)
		call.Reply("§7Another time, then.")
		return nil
	case call.Has("start"):
		return put(call, startPlate, "start")
	case call.Has("finish"):
		return put(call, finishPlate, "finish")
	case call.Has("forget"):
		return forget(call, call.Text("who"))
	}
	return top(call, 10)
}

// put puts a plate where an operator stands, and takes away the one there was.
func put(call *flint.Call, plate, what string) error {
	player, err := call.Me()
	if err != nil {
		return err
	}
	if player.OpLevel < 2 {
		return errors.New("Only operators can do this.")
	}
	at := player.Location.Block()
	delete(runs, player.ID)
	putting[player.ID] = name(at)
	if err := at.SetBlock(plate); err != nil {
		return err
	}
	if old, ok := flint.Storage.Get(what); ok && old != name(at) {
		var was flint.BlockPos
		var dimension string
		if _, err := fmt.Sscan(old, &dimension, &was.X, &was.Y, &was.Z); err == nil {
			if was.Dimension = flint.DimensionNamed(dimension); was.Dimension != nil {
				was.SetBlock("air")
			}
		}
	}
	flint.Storage.Set(what, name(at))
	call.Replyf("§aThe %s is here now.", what)
	return nil
}

// name is a place as a text, to be kept.
func name(at flint.BlockPos) string {
	return fmt.Sprintf("%s %d %d %d", flint.DimensionID(at.Dimension), at.X, at.Y, at.Z)
}

func pressed(at flint.BlockPos, block string, by flint.Entity) flint.Outcome {
	if by.Kind != "minecraft:player" {
		return flint.Allow
	}
	if put := putting[by.ID]; put != "" {
		delete(putting, by.ID)
		if put == name(at) {
			return flint.Allow
		}
	}
	start, _ := flint.Storage.Get("start")
	finish, _ := flint.Storage.Get("finish")
	switch name(at) {
	case start:
		if player := flint.GetPlayer(by); player != nil {
			flint.Go(func() { race(*player) })
		}
	case finish:
		if own := runs[by.ID]; own != nil {
			delete(runs, by.ID)
			if player := flint.GetPlayer(by); player != nil {
				arrived(*player, own.ticks)
			}
		}
	}
	return flint.Allow
}

// race shows a player how long they run, until something else ends it.
func race(player flint.Player) {
	own := &run{}
	runs[player.ID] = own
	player.SendMessage(flint.Fill(greets.Get(), &player))
	flint.PlaySound("minecraft:block.note_block.pling", player.Location, 1, 2, player)
	most := limit.Get()
	for runs[player.ID] == own {
		if own.ticks >= most {
			delete(runs, player.ID)
			player.SendMessage("§cThat took too long.")
			return
		}
		player.SendActionBar("§e" + clock(own.ticks))
		flint.Sleep(2)
		own.ticks += 2
	}
}

func arrived(player flint.Player, ticks uint32) {
	before, err := bestOf(player.UUID)
	if err != nil {
		flint.Error(err)
		return
	}
	player.SendTitle("§a"+clock(ticks), "", 5, 40, 10)
	if before != 0 && before <= ticks {
		player.SendMessage("§7You ran " + clock(ticks) + ". Your best is " + clock(before) + ".")
		return
	}
	if _, err := flint.DB.Execute("INSERT OR REPLACE INTO best VALUES (?, ?, ?)", player.UUID, player.Name, ticks); err != nil {
		flint.Error(err)
		return
	}
	player.SendMessage("§aA new best time: " + clock(ticks) + "!")
	if cheers.Get() {
		flint.Broadcast("§6" + player.Name + " ran the course in " + clock(ticks))
	}
}

func bestOf(uuid string) (ticks uint32, err error) {
	rows, err := flint.DB.Query("SELECT ticks FROM best WHERE uuid = ?", uuid)
	if err != nil || len(rows) == 0 {
		return 0, err
	}
	var kept int
	err = rows[0].Scan(&kept)
	return uint32(kept), err
}

func top(call *flint.Call, count int) error {
	rows, err := flint.DB.Query("SELECT name, ticks FROM best ORDER BY ticks, name LIMIT ?", count)
	if err != nil {
		return err
	}
	if len(rows) == 0 {
		return errors.New("Nobody has finished the course yet.")
	}
	for i, row := range rows {
		var name string
		var ticks int
		if err := row.Scan(&name, &ticks); err != nil {
			return err
		}
		call.Replyf("§e%d. §f%s §7%s", i+1, name, clock(uint32(ticks)))
	}
	return nil
}

// forget takes somebody off the list, once the operator has said that they mean it.
func forget(call *flint.Call, who string) error {
	player, err := call.Me()
	if err != nil {
		return err
	}
	if player.OpLevel < 2 {
		return errors.New("Only operators can do this.")
	}
	answer, err := flint.AskForm(player, flint.ConfirmForm{Title: "Course", Body: "Forget the time of " + who + "?", Yes: "Forget it", No: "Keep it"})
	if err != nil || answer != flint.FormResponse(flint.FormResponseConfirmed(true)) {
		return err
	}
	gone, err := flint.DB.Execute("DELETE FROM best WHERE name = ?", who)
	if err != nil {
		return err
	}
	if gone == 0 {
		return errors.New(who + " has no time here.")
	}
	call.Reply("§aThe time of " + who + " is forgotten.")
	return nil
}

// clock is ticks as people read them: 1:05.40
func clock(ticks uint32) string {
	length := time.Duration(ticks) * time.Second / 20
	return fmt.Sprintf("%d:%05.2f", int(length.Minutes()), (length % time.Minute).Seconds())
}
