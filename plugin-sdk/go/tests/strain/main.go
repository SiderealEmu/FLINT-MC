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

func enable() error {
	fmt.Println("what a plugin prints is in the log")
	for name, do := range map[string]func(*flint.Call) error{
		"small": small, "large": large, "garbage": garbage, "files": files, "goroutines": goroutines, "jobs": jobs,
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
		flint.AddCommand(flint.Command{Name: name, Run: do})
	}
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
