// What is hard on the SDK, for Flint's own tests: memory that Go tidies up while the server hands things
// over, files, goroutines, long work, and mistakes of a plugin.
package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"slices"
	"strings"
	"time"

	"github.com/SiderealEmu/FLINT-MC/plugin-sdk/go/flint"
)

func main() {}

func init() {
	flint.Register(flint.Plugin{Info: flint.NewPluginInfo("strain", "Strain", "0.1.0"), Enable: enable})
	flint.OnChat(func(_ flint.Player, message string) flint.ChatOutcome {
		switch message {
		case "panic":
			var none map[string]int
			none["a"] = 1
		case "loud":
			return flint.ChatOutcomeRewrite("LOUD")
		case "hush":
			return flint.Cancel
		}
		return flint.Allow
	})
	flint.OnChat(func(_ flint.Player, message string) flint.ChatOutcome {
		if message == "second" {
			return flint.ChatOutcomeRewrite("the second one hears it, too")
		}
		return nil
	})
	flint.OnJob("sum", func(upTo []byte) ([]byte, error) {
		var n, sum int
		if _, err := fmt.Sscan(string(upTo), &n); err != nil {
			return nil, err
		}
		for i := range n {
			sum += i
		}
		return fmt.Append(nil, sum), nil
	})
}

func init() {
	flint.OnMakeChunk(func(chunk *flint.LandChunk) error {
		if chunk.Land != "gentle" {
			return errors.New("nobody knows " + chunk.Land)
		}
		hills := flint.NewNoise(chunk.Seed, 4)
		for x, z := range chunk.Columns() {
			chunk.Fill(x, z, chunk.MinY, 70+int32(hills.At(float64(x)/50, float64(z)/50)*20), "stone")
		}
		chunk.Dress()
		// A floor over four chunks, of which each makes its own part.
		chunk.FillBox([3]int32{-20, 100, -20}, [3]int32{20, 100, 20}, "oak_planks")
		chunk.Set(3, 101, -2, "chest[facing=east]")
		chunk.SetContents(3, 101, -2, `{Items:[{Slot:0b,id:"minecraft:bread",count:3}]}`)
		return nil
	})
}

func enable() error {
	fmt.Println("what a plugin prints is in the log")
	for name, do := range map[string]func(*flint.Call) error{
		"small": small, "large": large, "garbage": garbage, "files": files, "goroutines": goroutines, "jobs": jobs,
		"land": land, "look": look,
		"nothing": func(call *flint.Call) error {
			var nobody *flint.Player
			call.Reply(nobody.Name)
			return nil
		},
		"later": func(*flint.Call) error {
			flint.Sleep(5)
			panic(errors.New("it went wrong later"))
		},
		"no": func(*flint.Call) error { return errors.New("No, not now.") },
	} {
		flint.AddCommand(flint.Command{Name: name, Aliases: []string{"very-" + name}, Run: do})
	}
	return nil
}

// look has menus whose clicks are waited for.
func look(call *flint.Call) error {
	player, err := call.Me()
	if err != nil {
		return err
	}
	stone := func(slots ...uint32) (items []flint.MenuItem) {
		for _, slot := range slots {
			items = append(items, flint.MenuItem{Slot: slot, Item: flint.Item("minecraft:stone", 1)})
		}
		return items
	}
	first, err := flint.OpenMenu(player, flint.NewItemMenu("First", 1, func(m *flint.ItemMenu) {
		m.Items, m.Open, m.Keeping = stone(0, 1, 2), []flint.OpenSlot{{Slot: 8}}, flint.MenuKeepingHandOver
	}))
	if err != nil {
		return err
	}
	changed := false
	for click := range first.Clicks() {
		if changed = click.Slot == 2; changed {
			break
		}
		call.Replyf("first: %d", click.Slot)
		// (What is clicked meanwhile waits.)
		if click.Slot == 0 {
			flint.Sleep(20)
		} else {
			first.Close()
		}
	}
	if !changed {
		call.Replyf("the first is gone, with %d emeralds", first.Items()[0].Item.Count)
		return nil
	}
	// Another takes its place, which ends the first.
	second, err := flint.OpenMenu(player, flint.NewItemMenu("Second", 1, func(m *flint.ItemMenu) { m.Items = stone(0) }))
	if err != nil {
		return err
	}
	_, still := first.Click()
	first.Close()
	call.Replyf("the first is gone: %t, the second is not", !still)
	for click := range second.Clicks() {
		call.Replyf("second: %d %v", click.Slot, map[flint.MenuClick]string{flint.MenuClickPrimary: "primary"}[click.Click])
	}
	flint.Broadcast("the second is gone")
	return nil
}

// small makes so many calls that the collector would begin within one of them.
func small(call *flint.Call) error {
	at := flint.At(0, -61, 0)
	was := at.Block()
	for range 100_000 {
		if now := at.Block(); now != was {
			return fmt.Errorf("%s became %s", was, now)
		}
	}
	call.Reply("small: " + was)
	return nil
}

// large hands over what does not fit into the room there is for that.
func large(call *flint.Call) error {
	text := strings.Repeat("0123456789", 20_000)
	flint.Storage.Set("large", text)
	var kept []string
	for i := range 400 {
		got, _ := flint.Storage.Get("large")
		if got != text {
			return errors.New("it came back as something else")
		}
		if i%40 == 0 {
			kept = append(kept, got)
		}
	}
	for _, own := range kept {
		if own != text {
			return errors.New("what was kept changed")
		}
	}
	call.Replyf("large: %d", len(kept))
	return nil
}

func garbage(call *flint.Call) error {
	start, n := time.Now(), 0
	for i := range 200_000 {
		words := []string{fmt.Sprint(i), "x", strings.Repeat("y", i%50)}
		slices.Sort(words)
		n += len(words)
	}
	if time.Since(start) <= 0 {
		return errors.New("the clock stands still")
	}
	call.Replyf("garbage: %d", n)
	return nil
}

func files(call *flint.Call) error {
	type note struct {
		Name string
		At   []int
	}
	written, err := json.Marshal(note{"x", []int{1, 2}})
	if err != nil {
		return err
	}
	if err := errors.Join(os.MkdirAll("sub/dir", 0o755), os.WriteFile("sub/dir/note.json", written, 0o644)); err != nil {
		return err
	}
	read, err := os.ReadFile("sub/dir/note.json")
	if err != nil {
		return err
	}
	var own note
	if err := json.Unmarshal(read, &own); err != nil {
		return err
	}
	in, err := os.ReadDir("sub")
	if err != nil {
		return err
	}
	_, none := os.ReadFile("../../server.toml")
	call.Replyf("files: %v %s %v", own, in[0].Name(), none != nil)
	return nil
}

// goroutines ask the server things in turns, each with memory of its own to tidy up.
func goroutines(call *flint.Call) error {
	done := make(chan string)
	for i := range 8 {
		go func() {
			at, was := flint.At(int32(i), -61, 0), ""
			for range 2_000 {
				was = at.Block() + strings.Repeat("!", i)
			}
			done <- was
		}()
	}
	all := map[string]bool{}
	for range 8 {
		all[<-done] = true
	}
	call.Replyf("goroutines: %d", len(all))
	return nil
}

func jobs(call *flint.Call) error {
	sum, err := flint.RunJob("sum", []byte("10000000"))
	if err != nil {
		return err
	}
	_, none := flint.RunJob("sum", []byte("many"))
	call.Replyf("jobs: %s, %v", sum, none)
	return nil
}

// land makes a world of its own land, and takes a piece of it along in every way there is.
func land(call *flint.Call) error {
	world, err := flint.CreateWorld(flint.NewNewWorld("hills", flint.NewOwnLand("gentle", func(l *flint.OwnLand) { l.Biomes = []string{"meadow"} })))
	if err != nil {
		return err
	}
	at := func(x, y, z int32) flint.BlockPos { return flint.BlockPos{Dimension: world, X: x, Y: y, Z: z} }
	var chunks []flint.ChunkPos
	for i := range int32(36) {
		chunks = append(chunks, flint.ChunkPos{Dimension: world, X: i%6 - 3, Z: i/6 - 3})
	}
	if err := flint.HoldChunks(chunks); err != nil {
		return err
	}
	var floor flint.BlockArea
	for range 200 {
		flint.Sleep(1)
		if floor, err = flint.ReadBlocks(at(-20, 100, -20), at(20, 101, 20)); err == nil {
			break
		}
	}
	if err != nil {
		return err
	}
	call.Replyf("made: %v, %s on %s", floor.Count(), floor.Get(23, 1, 18), at(23, 69, 18).Block())
	if floor.Contents(23, 1, 18) == "" {
		return errors.New("nothing in the chest")
	}

	floor.Replace("oak_planks", "glass")
	changed, err := floor.PlaceAs(at(-20, 110, -20), flint.AreaPlacing{Turn: flint.TemplateTurnRight})
	if err != nil {
		return err
	}
	// (Turned right, the back is on the right.)
	call.Replyf("placed: %d, %s", changed, at(20-18, 111, -20+23).Block())

	house := flint.NewBuilding(floor)
	file, err := house.Write(flint.BuildingFormatSchematic)
	if err != nil {
		return err
	}
	if house, err = flint.ReadBuilding(file); err != nil {
		return err
	}
	parts, sum := house.Parts(at(-20, 120, -20), flint.AreaPlacing{}), uint32(0)
	for _, part := range parts {
		changed, err := part.What.Place(part.At)
		if err != nil {
			return err
		}
		sum += changed
		flint.Sleep(1)
	}
	call.Replyf("built: %d in %d parts, %s", sum, len(parts), at(3, 121, -2).Block())
	return flint.RemoveWorld(world)
}
