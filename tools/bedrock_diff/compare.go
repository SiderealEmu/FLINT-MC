package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	"reflect"
	"regexp"
	"slices"
	"sort"
	"strconv"
	"strings"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Check is something a scenario verified about how the game went for its player.
type Check struct {
	Name   string
	OK     bool
	Detail string
}

// Metric is a number a scenario measured (a distance walked, a health value): the two
// servers' values must agree within Tol. AtMost metrics only fail when Flint's is higher.
type Metric struct {
	Name   string
	Value  float64
	Tol    float64
	AtMost bool
}

// Recording is what one scripted player saw on one server during one scenario.
type Recording struct {
	Server, Client string
	Recs           []Rec
	Chunks         []string // problems found decoding chunk payloads
	Stats          string
}

// Result is one scenario's outcome on one server.
type Result struct {
	Server     string
	Recordings map[string]*Recording
	Checks     []Check
	Metrics    []Metric
	Err        string
}

// inst is one packet instance prepared for comparison.
type inst struct {
	name, key, phase string
	tree             any
	wild             bool
}

// noisy packets come at a rate or in numbers that depend on timing: only the first of each
// kind is compared, not how many came.
var noisy = map[string]bool{
	"LevelChunk": true, "SubChunk": true, "NetworkChunkPublisherUpdate": true,
	"MoveActorDelta": true, "MoveActorAbsolute": true, "SetActorMotion": true, "SetTime": true,
	"NetworkStackLatency": true, "SyncWorldClocks": true, "CurrentStructureFeature": true,
	"MovementEffect": true, "ServerStats": true, "LevelSoundEvent": true, "MovePlayer": true,
}

// background packets stream in whenever the player's surroundings load, in any phase: they
// are compared in the join scenario only.
var background = map[string]bool{
	"LevelChunk": true, "SubChunk": true, "NetworkChunkPublisherUpdate": true, "CurrentStructureFeature": true,
}

func packetName(r Rec) string {
	if r.Pk == nil {
		return fmt.Sprintf("UnknownPacket%d", r.ID)
	}
	return strings.TrimPrefix(fmt.Sprintf("%T", r.Pk), "*packet.")
}

var numbered = regexp.MustCompile(`#\d+(@.*)?$`)

// prepare turns a recording into comparable instances. mobs lists the entity types the
// scenario itself brings in: other mobs (animals that were simply there) are left out, and so
// are sounds and level events farther than 16 blocks from `near`, if that is set.
func prepare(rec *Recording, mobs []string, near *mgl32.Vec3) []inst {
	// Who is who is learned first: some packets name an entity before the one introducing it.
	r := newRoles()
	for _, x := range rec.Recs {
		if x.FromServer && x.Pk != nil && x.Err == "" {
			r.learn(x.Pk, x.Phase)
		}
	}
	seenEnt := map[string]bool{}
	wild := map[string]bool{}
	var out []inst
	for _, x := range rec.Recs {
		if !x.FromServer || x.Pk == nil || x.Err != "" {
			continue
		}
		if near != nil && farther(x.Pk, *near, 16) {
			continue
		}
		name := packetName(x)
		tree, _ := toTree(reflect.ValueOf(x.Pk), r, "").(map[string]any)
		key := instanceKey(name, tree)
		_, isAdd := x.Pk.(*packet.AddActor)
		if isAdd && !seenEnt[key] && numbered.MatchString(key) {
			seenEnt[key] = true
			kind := numbered.ReplaceAllString(key, "")
			expected := x.Phase != "join"
			named := false
			for _, m := range mobs {
				named = named || strings.TrimPrefix(m, "minecraft:") == kind
			}
			expected = expected && named
			if !expected {
				wild[key] = true // animals and such that were simply there
			}
		}
		ent := key
		if i := strings.Index(ent, " "); i >= 0 {
			ent = ent[:i]
		}
		out = append(out, inst{name: name, key: key, phase: x.Phase, tree: tree, wild: wild[ent] || ent == "unknown-entity"})
		if lists := itemBlockLists[name]; lists != "" && x.Phase == "join" {
			// The two servers' item lists differ too much to compare entry by entry, but
			// one thing in them must be the same: the block id each item carries.
			blocks := map[string]any{}
			itemBlocks(tree, blocks)
			out = append(out, inst{name: "ItemBlocks", key: lists, phase: x.Phase, tree: blocks})
			if name == "CraftingData" {
				out = append(out, inst{name: "Recipes", key: "made", phase: x.Phase, tree: recipesMade(tree)})
			}
		}
	}
	return out
}

// farther is whether pk is a sound or an effect of the land more than r blocks from there.
func farther(pk packet.Packet, from mgl32.Vec3, r float32) bool {
	switch pk := pk.(type) {
	case *packet.LevelSoundEvent:
		return pk.Position.Sub(from).Len() > r
	case *packet.LevelEvent:
		return pk.Position.Sub(from).Len() > r
	}
	return false
}

// itemBlockLists are the packets that list items for the game's own use, and what the
// comparison of their block ids is called.
var itemBlockLists = map[string]string{"CreativeContent": "creative", "CraftingData": "recipes"}

// itemBlocks collects the block runtime id of every item stack in a packet tree, by item
// name ("@minecraft:chest"). The game takes a block item for the item it knows only when
// it carries the block id Mojang's server gives it: with another state's id (a chest
// facing south, not north) the chest recipe is missing from the recipe book.
func itemBlocks(t any, out map[string]any) {
	switch x := t.(type) {
	case map[string]any:
		name, named := x["NetworkID"].(string)
		if block, ok := x["BlockRuntimeID"]; ok && named {
			k := "@" + name
			if old, seen := out[k]; seen && !reflect.DeepEqual(old, block) {
				block = fmt.Sprintf("%v and %v", old, block)
			}
			out[k] = block
			return
		}
		for _, v := range x {
			itemBlocks(v, out)
		}
	case []any:
		for _, v := range x {
			itemBlocks(v, out)
		}
	}
}

// recipesMade says what the recipe list lets a player make: each result with the block it is
// made at, each brew, and the recipes built into the game that are turned on. (Which items a
// recipe takes, and in how many entries that is said, differs between the editions.)
func recipesMade(t map[string]any) map[string]any {
	out := map[string]any{}
	each := func(list string, f func(r map[string]any)) {
		switch l := t[list].(type) {
		case []any:
			for _, r := range l {
				f(r.(map[string]any))
			}
		case map[string]any:
			for _, r := range l {
				f(r.(map[string]any))
			}
		}
	}
	made := func(kind string) func(r map[string]any) {
		return func(r map[string]any) {
			outputs, _ := r["Output"].([]any)
			if one, ok := r["Result"].(map[string]any); ok {
				outputs = []any{one}
			}
			for _, o := range outputs {
				m := o.(map[string]any)
				out[fmt.Sprintf("%s %v: %v/%v x%v %v", kind, r["Block"], m["NetworkID"], m["MetadataValue"], m["Count"], nbtText(m["NBTData"]))] = true
			}
		}
	}
	each("ShapedRecipes", made("make at"))
	each("ShapelessRecipes", made("make at"))
	each("UserDataShapelessRecipes", made("keep at"))
	each("SmithingTransformRecipes", made("smith at"))
	each("PotionRecipes", func(r map[string]any) {
		out[fmt.Sprintf("brew %v/%v with %v/%v", r["InputPotionID"], r["InputPotionMetadata"], r["ReagentItemID"], r["ReagentItemMetadata"])] =
			fmt.Sprintf("%v/%v", r["OutputPotionID"], r["OutputPotionMetadata"])
	})
	each("PotionContainerChangeRecipes", func(r map[string]any) {
		out[fmt.Sprintf("rebottle %v with %v", r["InputItemID"], r["ReagentItemID"])] = r["OutputItemID"]
	})
	each("MultiRecipes", func(r map[string]any) { out[fmt.Sprintf("built in %v", r["UUID"])] = true })
	return out
}

// nbtText is an item's data in one line, "" without any.
func nbtText(v any) string {
	if m, ok := v.(map[string]any); !ok || len(m) == 0 {
		return ""
	}
	b, _ := json.Marshal(v)
	return strings.ReplaceAll(string(b), `"`, "")
}

// instanceKey says which of several packets of one type a packet is, so that both servers'
// packets about the same thing are compared with each other.
func instanceKey(name string, t map[string]any) string {
	get := func(m map[string]any, k string) string {
		if v, ok := m[k]; ok && v != nil {
			return fmt.Sprint(v)
		}
		return ""
	}
	ent := get(t, "EntityRuntimeID")
	if ent == "" {
		ent = get(t, "EntityUniqueID")
	}
	switch name {
	case "AddPlayer":
		return "player:" + get(t, "Username")
	case "UpdateAbilities":
		if a, ok := t["AbilityData"].(map[string]any); ok {
			return get(a, "EntityUniqueID")
		}
	case "InventoryContent":
		return "window " + get(t, "WindowID")
	case "InventorySlot":
		return "window " + get(t, "WindowID") + " slot " + get(t, "Slot")
	case "UpdateBlock":
		return get(t, "Position") + " layer " + get(t, "Layer")
	case "BlockActorData":
		return get(t, "Position")
	case "SyncWorldClocks":
		return "type " + get(t, "PayloadType")
	case "SyncActorProperty":
		if d, ok := t["PropertyData"].(map[string]any); ok {
			return get(d, "type")
		}
	case "PlayStatus":
		return "status " + get(t, "Status")
	case "Respawn":
		return "state " + get(t, "State")
	case "LevelEvent":
		return "event " + get(t, "EventType")
	case "LevelSoundEvent":
		if e := get(t, "EntityUniqueID"); e != "" && e != "none" {
			return e + " " + get(t, "SoundType")
		}
		return get(t, "SoundType")
	case "ActorEvent":
		return ent + " event " + get(t, "EventType")
	case "Animate":
		return ent + " action " + get(t, "ActionType")
	case "AnimateEntity":
		if ids, ok := t["EntityRuntimeIDs"].([]any); ok && len(ids) > 0 {
			return fmt.Sprint(ids[0]) + " controller " + get(t, "Controller")
		}
	case "MobEffect":
		return ent + " effect " + get(t, "EffectType")
	case "Text":
		return "type " + get(t, "TextType")
	case "TakeItemActor":
		return get(t, "ItemEntityRuntimeID")
	case "RemoveActor":
		return ent
	case "PlayerList":
		return "action " + get(t, "ActionType")
	case "LevelChunk", "SubChunk", "NetworkChunkPublisherUpdate":
		return ""
	}
	return ent
}

// Compare lists the differences between the reference server's and Flint's results.
func Compare(s *Scenario, bds, flint *Result) (diffs []Diff, warnings []string) {
	scn := s.Name
	if bds.Err != "" {
		warnings = append(warnings, fmt.Sprintf("%s: the scenario failed on the reference server (a problem with the scenario, not Flint): %s", scn, bds.Err))
	}
	if flint.Err != "" {
		diffs = append(diffs, Diff{Scenario: scn, Phase: "-", Packet: "scenario", Kind: "check", BDS: "ran", Flint: flint.Err})
	}
	// Checks: what the simulated player experienced.
	ref := map[string]Check{}
	for _, c := range bds.Checks {
		ref[c.Name] = c
		if !c.OK {
			warnings = append(warnings, fmt.Sprintf("%s: check %q fails on the reference server too (%s): fix the scenario", scn, c.Name, c.Detail))
		}
	}
	for _, c := range flint.Checks {
		if c.OK {
			continue
		}
		if rc, ok := ref[c.Name]; ok && !rc.OK {
			continue
		}
		diffs = append(diffs, Diff{Scenario: scn, Phase: "-", Packet: "check", Key: c.Name, Kind: "check", BDS: "ok " + ref[c.Name].Detail, Flint: "FAILED " + c.Detail})
	}
	refMetric := map[string]Metric{}
	for _, m := range bds.Metrics {
		refMetric[m.Name] = m
	}
	for _, m := range flint.Metrics {
		r, ok := refMetric[m.Name]
		if !ok {
			continue
		}
		if m.Value > r.Value+m.Tol || !m.AtMost && m.Value < r.Value-m.Tol {
			diffs = append(diffs, Diff{Scenario: scn, Phase: "-", Packet: "measure", Key: m.Name, Kind: "check", BDS: fmt.Sprintf("%.4g", r.Value), Flint: fmt.Sprintf("%.4g", m.Value)})
		}
	}
	clients := make([]string, 0, len(bds.Recordings))
	for name := range bds.Recordings {
		clients = append(clients, name)
	}
	sort.Strings(clients)
	for _, cl := range clients {
		br, fr := bds.Recordings[cl], flint.Recordings[cl]
		if fr == nil {
			continue
		}
		view := scn
		if len(clients) > 1 {
			view = scn + "@" + cl
		}
		// Strict decoding.
		seen := map[string]bool{}
		refStrict := map[string]bool{}
		for _, x := range br.Recs {
			if x.FromServer && x.Err != "" {
				refStrict[packetName(x)] = true
				if !seen["w"+packetName(x)] {
					seen["w"+packetName(x)] = true
					warnings = append(warnings, fmt.Sprintf("%s: the reference server's %s does not decode strictly (%s): the decoder is out of date for it", view, packetName(x), x.Err))
				}
			}
		}
		canonical := map[string]bool{}
		for _, x := range br.Recs {
			if x.FromServer && x.Err == "" {
				n := packetName(x)
				if _, ok := canonical[n]; !ok {
					canonical[n] = true
				}
				canonical[n] = canonical[n] && x.Canonical
			}
		}
		for _, x := range fr.Recs {
			if !x.FromServer {
				continue
			}
			n := packetName(x)
			if x.Phase == "join" && scn != "join" {
				continue
			}
			if pk, ok := x.Pk.(*packet.LevelSoundEvent); ok && !levelSoundNames[string(pk.SoundType)] && !seen["n"+string(pk.SoundType)] {
				seen["n"+string(pk.SoundType)] = true
				diffs = append(diffs, Diff{Scenario: view, Phase: x.Phase, Packet: n, Kind: "strict", BDS: "a sound clients know", Flint: fmt.Sprintf("%q", pk.SoundType)})
			}
			if x.Err != "" && !refStrict[n] {
				if k := "s" + n + x.Err[:min(len(x.Err), 30)]; !seen[k] {
					seen[k] = true
					diffs = append(diffs, Diff{Scenario: view, Phase: x.Phase, Packet: n, Kind: "strict", BDS: "decodes", Flint: x.Err})
				}
			} else if x.Err == "" && !x.Canonical && canonical[n] && !seen["c"+n] {
				seen["c"+n] = true
				diffs = append(diffs, Diff{Scenario: view, Phase: x.Phase, Packet: n, Kind: "encoding", BDS: "re-encodes to the same bytes", Flint: "decodes, but not from the bytes a standard encoder writes"})
			}
		}
		for _, p := range fr.Chunks {
			if k := "k" + p[:min(len(p), 40)]; !seen[k] {
				seen[k] = true
				diffs = append(diffs, Diff{Scenario: view, Phase: "-", Packet: "chunk data", Kind: "strict", BDS: "decodes", Flint: p})
			}
		}
		for _, p := range br.Chunks {
			warnings = append(warnings, fmt.Sprintf("%s: reference chunk data: %s", view, p))
		}
		// Packets, phase by phase.
		type slot struct{ b, f []any }
		slots := map[string]*slot{}
		var order []string
		only := s.Packets
		put := func(list []inst, isRef bool) {
			for _, in := range list {
				if in.wild || (in.phase == "join" || background[in.name]) && scn != "join" {
					continue // the join itself is compared once, in the join scenario
				}
				if len(only) > 0 && !slices.Contains(only, in.name) {
					continue
				}
				k := in.phase + "\x00" + in.name + "\x00" + in.key
				s := slots[k]
				if s == nil {
					s = &slot{}
					slots[k] = s
					order = append(order, k)
				}
				if isRef {
					s.b = append(s.b, in.tree)
				} else {
					s.f = append(s.f, in.tree)
				}
			}
		}
		put(prepare(br, s.Mobs, s.Near), true)
		put(prepare(fr, s.Mobs, s.Near), false)
		for _, k := range order {
			parts := strings.Split(k, "\x00")
			s := slots[k]
			base := Diff{Scenario: view, Phase: parts[0], Packet: parts[1], Key: parts[2]}
			if showSlot(base.ID()) {
				warnings = append(warnings, fmt.Sprintf("SHOW %s\n  mojang: %s\n  flint:  %s", base.ID(), compact(s.b), compact(s.f)))
			}
			switch {
			case len(s.f) == 0:
				d := base
				d.Kind, d.BDS, d.Flint = "never-sent", fmt.Sprintf("sent %d", len(s.b)), "never sent"
				diffs = append(diffs, d)
				continue
			case len(s.b) == 0:
				d := base
				d.Kind, d.BDS, d.Flint = "only-flint", "never sent", fmt.Sprintf("sent %d", len(s.f))
				diffs = append(diffs, d)
				continue
			case len(s.b) != len(s.f) && !noisy[parts[1]]:
				d := base
				d.Kind, d.BDS, d.Flint = "count", fmt.Sprintf("sent %d", len(s.b)), fmt.Sprintf("sent %d", len(s.f))
				diffs = append(diffs, d)
			}
			n := min(len(s.b), len(s.f))
			if noisy[parts[1]] {
				n = 1
			}
			for i := 0; i < n; i++ {
				b := base
				if i > 0 {
					b.Key = strings.TrimSpace(fmt.Sprintf("%s #%d", base.Key, i+1))
				}
				diffTrees(s.b[i], s.f[i], "", b, &diffs)
			}
		}
	}
	return sameClock(diffs), warnings
}

// sameClock drops clock readings that differ by less than a second. The two servers are
// never on the same tick when a client reads the time, so a tick or two of difference says
// nothing about either of them; a wrong time of day is off by far more.
func sameClock(diffs []Diff) []Diff {
	out := diffs[:0]
	for _, d := range diffs {
		if d.Kind == "value" && d.Packet == "SyncWorldClocks" && strings.HasSuffix(d.Path, ".Time") {
			a, errA := strconv.ParseInt(d.BDS, 10, 64)
			b, errB := strconv.ParseInt(d.Flint, 10, 64)
			if errA == nil && errB == nil && a-b < 20 && b-a < 20 {
				continue
			}
		}
		out = append(out, d)
	}
	return out
}

// Expected is the list of differences that are understood and accepted, each with the
// reason it is fine (expected_diffs.txt).
type Expected struct {
	patterns []*regexp.Regexp
	lines    []string
	used     []int
}

// LoadExpected reads lines of the form "pattern   # reason". A pattern is matched against a
// difference's full name and its grouped name; * stands for any text.
func LoadExpected(path string) (*Expected, error) {
	e := &Expected{}
	if path == "" {
		return e, nil
	}
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	sc := bufio.NewScanner(f)
	for n := 1; sc.Scan(); n++ {
		line := strings.TrimSpace(sc.Text())
		if line == "" || strings.HasPrefix(line, "#") {
			continue
		}
		pat, reason, ok := strings.Cut(line, "  #")
		if !ok || strings.TrimSpace(reason) == "" {
			return nil, fmt.Errorf("%s:%d: every expected difference needs a reason after two spaces and #", path, n)
		}
		pat = strings.TrimSpace(pat)
		re := "^" + strings.ReplaceAll(regexp.QuoteMeta(pat), `\*`, ".*") + "$"
		e.patterns = append(e.patterns, regexp.MustCompile(re))
		e.lines = append(e.lines, pat)
		e.used = append(e.used, 0)
	}
	return e, sc.Err()
}

// Match reports whether a difference is expected.
func (e *Expected) Match(d Diff) bool {
	id, group := d.ID(), d.Group()
	for i, p := range e.patterns {
		if p.MatchString(id) || p.MatchString(group) {
			e.used[i]++
			return true
		}
	}
	return false
}

// Unused lists patterns that matched nothing: the difference they excuse is gone.
func (e *Expected) Unused() []string {
	var out []string
	for i, n := range e.used {
		if n == 0 {
			out = append(out, e.lines[i])
		}
	}
	return out
}

// Report prints the differences grouped, and returns how many groups are unexpected.
func Report(w *bufio.Writer, diffs []Diff, exp *Expected, verbose bool) int {
	type group struct {
		name     string
		examples []Diff
		all      []Diff
		n        int
	}
	groups := map[string]*group{}
	var order []string
	expected := 0
	for _, d := range diffs {
		if exp.Match(d) {
			expected++
			continue
		}
		g := groups[d.Group()]
		if g == nil {
			g = &group{name: d.Group()}
			groups[d.Group()] = g
			order = append(order, d.Group())
		}
		g.n++
		g.all = append(g.all, d)
		if len(g.examples) < 3 {
			g.examples = append(g.examples, d)
		}
	}
	for _, name := range order {
		g := groups[name]
		fmt.Fprintf(w, "DIFF %s", g.name)
		if g.n > 1 {
			fmt.Fprintf(w, "  x%d", g.n)
		}
		fmt.Fprintln(w)
		if strings.Contains(g.name, "<keys not sent>") {
			var keys []string
			for _, d := range g.all {
				keys = append(keys, d.Path[strings.LastIndex(d.Path, ".")+1:]+"="+d.BDS)
			}
			sort.Strings(keys)
			fmt.Fprintf(w, "     mojang sends: %s\n", strings.Join(uniq(keys), ", "))
			continue
		}
		for _, d := range g.examples {
			where := ""
			if d.ID() != g.name {
				where = d.Path + ": "
			}
			fmt.Fprintf(w, "     %smojang %s | flint %s\n", where, d.BDS, d.Flint)
		}
	}
	fmt.Fprintf(w, "%d unexpected difference(s) in %d group(s); %d expected difference(s) accepted\n", len(diffs)-expected, len(order), expected)
	return len(order)
}

func uniq(sorted []string) []string {
	var out []string
	for i, s := range sorted {
		if i == 0 || s != sorted[i-1] {
			out = append(out, s)
		}
	}
	return out
}

// show.txt (beside the sources, optional): patterns, as in expected_diffs.txt, of packet
// slots whose packets from both servers the run prints in full. The report itself only
// lists differences; this shows what Mojang's server sends where the CI report cannot be
// downloaded.
var showPatterns = func() []*regexp.Regexp {
	var out []*regexp.Regexp
	raw, err := os.ReadFile("show.txt")
	if err != nil {
		return nil
	}
	for _, line := range strings.Split(string(raw), "\n") {
		line = strings.TrimSpace(line)
		if line == "" || strings.HasPrefix(line, "#") {
			continue
		}
		out = append(out, regexp.MustCompile("^"+strings.ReplaceAll(regexp.QuoteMeta(line), `\*`, ".*")+"$"))
	}
	return out
}()

func showSlot(id string) bool {
	for _, p := range showPatterns {
		if p.MatchString(id) {
			return true
		}
	}
	return false
}

// compact writes packet trees as one line of JSON each, numbered.
func compact(trees []any) string {
	var b strings.Builder
	for i, t := range trees {
		raw, _ := json.Marshal(t)
		fmt.Fprintf(&b, "#%d %s ", i+1, raw)
	}
	if len(trees) == 0 {
		return "(none)"
	}
	return b.String()
}
