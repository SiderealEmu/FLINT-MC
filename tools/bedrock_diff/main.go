// bedrock_diff plays the same scripted Bedrock sessions against Mojang's Bedrock Dedicated
// Server and against Flint, and reports every difference in what the two servers send.
//
//	bedrock_diff run -flint <flint binary> -bds <unpacked BDS dir> [-only a,b] [-out dir]
//	bedrock_diff watch -url <url> -rcon <host:port> -password <password> command...
//	bedrock_diff list
package main

import (
	"bufio"
	"encoding/hex"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"log/slog"
	"os"
	"os/signal"
	"path/filepath"
	"reflect"
	"sort"
	"strings"
	"sync"
	"syscall"
)

func main() {
	if len(os.Args) < 2 {
		usage()
	}
	switch os.Args[1] {
	case "list":
		for _, s := range scenarios {
			fmt.Printf("%-12s %s\n", s.Name, s.What)
		}
	case "run":
		os.Exit(run(os.Args[2:]))
	case "seen":
		os.Exit(seen(os.Args[2:]))
	case "visits":
		os.Exit(visits(os.Args[2:]))
	case "load":
		os.Exit(load(os.Args[2:]))
	case "listen":
		os.Exit(listen(os.Args[2:]))
	case "watch":
		os.Exit(watch(os.Args[2:]))
	case "rejoin":
		os.Exit(rejoin(os.Args[2:]))
	case "hands":
		os.Exit(hands(os.Args[2:]))
	case "report":
		os.Exit(report(os.Args[2:]))
	default:
		usage()
	}
}

// report reads the differences a run saved and reports them again, for working on the list
// of expected differences without playing everything again.
func report(args []string) int {
	fs := flag.NewFlagSet("report", flag.ExitOnError)
	out := fs.String("out", "bedrock_diff_out", "directory of an earlier run")
	expected := fs.String("expected", "", "file of expected differences")
	_ = fs.Parse(args)
	raw, err := os.ReadFile(filepath.Join(*out, "diffs.json"))
	if err != nil {
		fmt.Println("FAIL:", err)
		return 2
	}
	var all []Diff
	if err := json.Unmarshal(raw, &all); err != nil {
		fmt.Println("FAIL:", err)
		return 2
	}
	exp, err := LoadExpected(defaultExpected(*expected))
	if err != nil {
		fmt.Println("FAIL:", err)
		return 2
	}
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	return finish(w, sameClock(all), exp, true)
}

func defaultExpected(path string) string {
	if path == "" {
		if _, err := os.Stat("expected_diffs.txt"); err == nil {
			return "expected_diffs.txt"
		}
	}
	return path
}

// finish reports the differences. full says that every script ran against both servers, so
// an expected difference that did not show up is worth a note.
func finish(w *bufio.Writer, all []Diff, exp *Expected, full bool) int {
	bad := Report(w, all, exp, false)
	if full {
		for _, u := range exp.Unused() {
			fmt.Fprintf(w, "note: expected difference no longer seen: %s\n", u)
		}
	}
	if bad > 0 {
		fmt.Fprintln(w, "FAIL")
		return 1
	}
	fmt.Fprintln(w, "PASS")
	return 0
}

func usage() {
	fmt.Println("usage: bedrock_diff run -flint <binary> [-bds <dir>] [-only names] [-out dir] [-expected file]\n       bedrock_diff report [-out dir] [-expected file]\n       bedrock_diff load -flint <binary> [-players 30] [-mobs 200] [-kinds cow,pig] [-walk] [-skins creator] [-seconds 20]\n       bedrock_diff watch -url <url> -rcon <host:port> -password <password> [-at \"x y z\"] command...\n       bedrock_diff listen -url <url> [-for 60s]\n       bedrock_diff hands -url <url> [-name Clicker]\n       bedrock_diff list")
	os.Exit(2)
}

func run(args []string) int {
	fs := flag.NewFlagSet("run", flag.ExitOnError)
	flintBin := fs.String("flint", "", "path of the flint binary")
	bdsDir := fs.String("bds", "", "directory holding Mojang's unpacked Bedrock Dedicated Server; empty: test Flint alone (strict decoding and checks only)")
	only := fs.String("only", "", "comma-separated scenarios to run (default: all of "+scenarioNames()+")")
	out := fs.String("out", "bedrock_diff_out", "directory for server folders, packet dumps and the report")
	expected := fs.String("expected", "", "file of expected differences (default: expected_diffs.txt beside the sources, if there)")
	port := fs.Int("port", 19250, "first of four ports to use")
	shard := fs.String("shard", "", "play only one part of the scripts, such as 2/6")
	verbose := fs.Bool("v", false, "log library messages")
	_ = fs.Parse(args)
	if *flintBin == "" && *bdsDir == "" {
		usage()
	}
	// The servers run in their own folders, so every path is made absolute first.
	for _, p := range []*string{flintBin, bdsDir, out} {
		if *p != "" {
			abs, err := filepath.Abs(*p)
			if err != nil {
				fmt.Println("FAIL:", err)
				return 2
			}
			*p = abs
		}
	}
	// Servers are stopped on the way out whatever ends the run.
	var started []*Server
	sig := make(chan os.Signal, 1)
	signal.Notify(sig, os.Interrupt, syscall.SIGTERM, syscall.SIGPIPE, syscall.SIGHUP)
	go func() {
		<-sig
		for _, s := range started {
			s.Stop()
		}
		os.Exit(130)
	}()
	log := slog.New(slog.NewTextHandler(io.Discard, nil))
	if *verbose {
		log = slog.Default()
	}
	exp, err := LoadExpected(defaultExpected(*expected))
	if err != nil {
		fmt.Println("FAIL:", err)
		return 2
	}
	_ = os.RemoveAll(*out)
	if err := os.MkdirAll(*out, 0o755); err != nil {
		fmt.Println("FAIL:", err)
		return 2
	}
	var chosen []*Scenario
	for _, s := range scenarios {
		if (*only == "" && !s.Measure) || strings.Contains(","+*only+",", ","+s.Name+",") {
			chosen = append(chosen, s)
		}
	}
	if *shard != "" {
		var i, n int
		if _, err := fmt.Sscanf(*shard, "%d/%d", &i, &n); err != nil || i < 1 || i > n {
			fmt.Println("FAIL: -shard wants a part such as 2/6, not", *shard)
			return 2
		}
		chosen = share(chosen, i, n)
	}

	*port = freePorts(*port, 4)
	var flint, bds *Server
	if *bdsDir != "" {
		if bds, err = StartBDS(*bdsDir, filepath.Join(*out, "bds"), *port+2); err != nil {
			fmt.Println("FAIL: starting the reference server:", err)
			return 2
		}
		started = append(started, bds)
		defer bds.Stop()
	}
	if bds != nil && *flintBin == "" {
		quietBDS(bds)
	}
	if *flintBin == "" {
		// The reference server alone: checks that the scenarios themselves are right.
		ok := true
		for _, s := range chosen {
			fmt.Printf("== %s (reference server only)\n", s.Name)
			r := runScenario(s, bds, log)
			dump(*out, s.Name, r)
			for _, c := range r.Checks {
				mark := "ok  "
				if !c.OK {
					mark, ok = "FAIL", false
				}
				fmt.Printf("  %s %s: %s\n", mark, c.Name, c.Detail)
			}
			for _, m := range r.Metrics {
				fmt.Printf("  ..   %s: %.4g\n", m.Name, m.Value)
			}
			if r.Err != "" {
				fmt.Println("  FAIL:", r.Err)
				ok = false
			}
		}
		if !ok {
			return 1
		}
		return 0
	}
	if flint, err = StartFlint(*flintBin, filepath.Join(*out, "flint"), *port); err != nil {
		fmt.Println("FAIL: starting Flint:", err)
		return 2
	}
	started = append(started, flint)
	defer flint.Stop()
	// A quiet, unchanging world on both: no natural spawns, fixed time and weather, and no
	// random ticks (grass grew back over the dirt the break script puts down, at a random
	// moment, and the next script's player saw that block change on one server only). Flint
	// uses Java's rule names, Mojang's server Bedrock's.
	for _, c := range []string{"gamerule spawn_mobs false", "gamerule advance_time false", "gamerule advance_weather false", "gamerule random_tick_speed 0", "time set 1000"} {
		flint.Console(c)
	}
	if bds != nil {
		quietBDS(bds)
	}

	var all []Diff
	var warnings []string
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	// play runs one script on both servers at once and compares them.
	play := func(s *Scenario) (found []Diff) {
		fmt.Fprintf(w, "== %s: %s\n", s.Name, s.What)
		w.Flush()
		var fr, br *Result
		var wg sync.WaitGroup
		wg.Add(1)
		go func() { defer wg.Done(); fr = runScenario(s, flint, log) }()
		if bds != nil {
			wg.Add(1)
			go func() { defer wg.Done(); br = runScenario(s, bds, log) }()
		}
		wg.Wait()
		dump(*out, s.Name, fr)
		if br == nil {
			// Flint alone: strict decoding and the checks.
			br = &Result{Server: "bds", Recordings: map[string]*Recording{}}
			for _, c := range fr.Checks {
				br.Checks = append(br.Checks, Check{Name: c.Name, OK: true})
			}
			for name := range fr.Recordings {
				br.Recordings[name] = &Recording{Server: "bds", Client: name}
			}
			d, _ := Compare(s, br, fr)
			for _, x := range d {
				if x.Kind == "strict" || x.Kind == "check" {
					found = append(found, x)
				}
			}
		} else {
			dump(*out, s.Name, br)
			d, wn := Compare(s, br, fr)
			for _, x := range d {
				if !s.Measure || x.Kind == "strict" || x.Kind == "check" {
					found = append(found, x)
				}
			}
			if !s.Measure {
				warnings = append(warnings, wn...)
			}
		}
		for i, c := range fr.Checks {
			mark := "ok  "
			if !c.OK {
				mark = "FAIL"
			}
			ref := ""
			if bds != nil && i < len(br.Checks) {
				ref = "   [mojang: " + br.Checks[i].Detail + "]"
				if s.Measure && c.OK && br.Checks[i].Detail != c.Detail {
					mark = "!=  "
				}
				if !br.Checks[i].OK {
					ref = "   [mojang FAILS too: " + br.Checks[i].Detail + "]"
				}
			}
			fmt.Fprintf(w, "  %s %s: %s%s\n", mark, c.Name, c.Detail, ref)
		}
		for i, m := range fr.Metrics {
			ref := ""
			if bds != nil && i < len(br.Metrics) {
				ref = fmt.Sprintf("   [mojang: %.4g]", br.Metrics[i].Value)
			}
			fmt.Fprintf(w, "  ..   %s: %.4g%s\n", m.Name, m.Value, ref)
		}
		if fr.Err != "" {
			fmt.Fprintf(w, "  FAIL on Flint: %s\n", fr.Err)
		}
		w.Flush()
		return found
	}
	var again []*Scenario
	for _, s := range chosen {
		found := play(s)
		for _, d := range found {
			if d.Kind != "strict" && !exp.Match(d) {
				again = append(again, s)
				break
			}
		}
		all = append(all, found...)
	}
	// Two servers never tick in step, so now and then a packet falls into the next phase or
	// a mob does something else. A script with an unexpected difference is played once more,
	// and only what differs both times counts. (What cannot be decoded always counts.)
	if len(again) > 0 && bds != nil {
		all = twice(w, all, again, exp, play)
	}
	fmt.Fprintln(w)
	for _, wn := range warnings {
		fmt.Fprintln(w, "WARNING", wn)
	}
	if rf, err := os.Create(filepath.Join(*out, "report.txt")); err == nil {
		rw := bufio.NewWriter(rf)
		Report(rw, all, &Expected{}, true)
		rw.Flush()
		rf.Close()
	}
	if raw, err := json.Marshal(all); err == nil {
		_ = os.WriteFile(filepath.Join(*out, "diffs.json"), raw, 0o644)
	}
	return finish(w, all, exp, bds != nil && *only == "" && *shard == "")
}

// twice plays the scripts of `again` once more and leaves out of `all` the unexpected
// differences that did not come back.
func twice(w *bufio.Writer, all []Diff, again []*Scenario, exp *Expected, play func(*Scenario) []Diff) []Diff {
	fmt.Fprintf(w, "\n%d script(s) differ unexpectedly and are played again\n", len(again))
	seen := map[string]bool{}
	for _, s := range again {
		for _, d := range play(s) {
			seen[d.Group()] = true
			if d.Kind == "strict" {
				all = append(all, d)
			}
		}
	}
	fmt.Fprintln(w)
	kept := all[:0]
	told := map[string]bool{}
	for _, d := range all {
		if d.Kind == "strict" || seen[d.Group()] || exp.Match(d) {
			kept = append(kept, d)
		} else if !told[d.Group()] {
			told[d.Group()] = true
			fmt.Fprintf(w, "note: differed the first time only: %s: mojang %s | flint %s\n", d.Group(), d.BDS, d.Flint)
		}
	}
	return kept
}

// slow lists the scripts that take long, in seconds (the others take about fifteen).
var slow = map[string]int{
	"touch":             145,
	"landing":           127,
	"hornlodestone":     79,
	"containers":        71,
	"smelting":          57,
	"conduit":           46,
	"itemuse":           44,
	"mount_nautilus":    42,
	"beacon":            40,
	"minecart":          35,
	"riders":            35,
	"frame":             32,
	"sounds":            30,
	"workshop":          29,
	"stand":             28,
	"mount_happy_ghast": 27,
	"dimensions":        27,
	"equip":             27,
	"boat":              26,
	"brush":             25,
	"mount_camel":       22,
	"water":             21,
	"lead":              21,
	"chestboat":         19,
}

// share picks part i of n (from 1) of the scripts, so that every part takes about as long.
func share(list []*Scenario, i, n int) (mine []*Scenario) {
	secs := func(s *Scenario) int {
		if t := slow[s.Name]; t > 0 {
			return t
		}
		return 15
	}
	byLength := append([]*Scenario(nil), list...)
	sort.SliceStable(byLength, func(a, b int) bool { return secs(byLength[a]) > secs(byLength[b]) })
	load := make([]int, n)
	load[0] = 50 // in CI, part 1 also plays pvpj and border on Flint alone
	part := map[*Scenario]int{}
	for _, s := range byLength {
		least := 0
		for k := range load {
			if load[k] < load[least] {
				least = k
			}
		}
		load[least] += secs(s)
		part[s] = least + 1
	}
	for _, s := range list {
		if part[s] == i {
			mine = append(mine, s)
		}
	}
	return mine
}

// dump writes what each client saw as one JSON object per packet, for looking into a
// difference by hand.
func dump(dir, scn string, res *Result) {
	for name, rec := range res.Recordings {
		f, err := os.Create(filepath.Join(dir, fmt.Sprintf("%s.%s.%s.jsonl", scn, res.Server, name)))
		if err != nil {
			continue
		}
		w := bufio.NewWriter(f)
		r := newRoles()
		for _, x := range rec.Recs {
			if x.FromServer && x.Pk != nil {
				r.learn(x.Pk, x.Phase)
			}
		}
		enc := json.NewEncoder(w)
		for _, x := range rec.Recs {
			line := map[string]any{"ms": x.Ms, "phase": x.Phase, "id": x.ID, "packet": packetName(x), "bytes": len(x.Payload)}
			if !x.FromServer {
				line["from"] = "client"
			}
			if x.Err != "" {
				line["strict"] = x.Err
			}
			if x.Pk != nil {
				line["data"] = toTree(reflect.ValueOf(x.Pk), r, "")
			}
			if x.Reencoded != nil {
				// Not the bytes a standard encoder writes: both, to see where they part.
				line["sent_hex"], line["standard_hex"] = hex.EncodeToString(x.Payload), hex.EncodeToString(x.Reencoded)
			}
			_ = enc.Encode(line)
		}
		fmt.Fprintf(w, "%s\n", mustJSON(map[string]any{"stats": rec.Stats, "chunk_problems": rec.Chunks}))
		w.Flush()
		f.Close()
	}
}

func mustJSON(v any) string {
	b, _ := json.Marshal(v)
	return string(b)
}

func quietBDS(bds *Server) {
	for _, c := range []string{"gamerule domobspawning false", "gamerule dodaylightcycle false", "gamerule doweathercycle false", "gamerule randomtickspeed 0", "time set 1000"} {
		bds.Console(c)
	}
}
