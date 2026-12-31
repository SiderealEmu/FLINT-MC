package main

import (
	"encoding/json"
	"fmt"
	"go/format"
	"slices"
	"strconv"
	"strings"
)

// maker makes the Go code of the plugin API from flint.wit: a type for each type, a function for all a
// plugin can ask for (and a method, where it is about a player or an entity), a function `On...` for each
// event, and what brings all of it across.
type maker struct {
	*api
	abi      *abi
	defaults map[string]map[string]any
	given    map[string]bool
	names    map[string]string
	// For each record the variants that it is a case of.
	caseIn map[string][]string
}

// More numbers than these are handed over in memory.
const most = 16

type missing struct{}

// Functions that would have the name of a type, or of something in the SDK.
var renamed = map[string]string{"held-keys": "KeysHeldBy", "name-tag": "NameTagOf", "reply": "ReplyTo"}

func functionName(name string) string {
	if own, ok := renamed[name]; ok {
		return own
	}
	return pascal(name)
}

// Events that the SDK answers itself, or before the plugin hears of them (package flint, inner.go).
var first = map[string]bool{
	"on-command": true, "on-complete": true, "on-timer": true, "on-form-response": true, "on-place-found": true, "on-http-response": true, "on-job-done": true,
	"on-quit": true, "on-word": true, "on-menu-click": true, "on-menu-close": true, "run-job": true, "make-chunk": true,
}

// Those of them that a plugin can hear of too.
var second = map[string]bool{"on-quit": true, "on-complete": true, "on-menu-click": true, "on-menu-close": true}

// Records that are made in a way of their own (package flint).
var byHand = map[string]bool{"block-area": true}

// generate makes the files of the API: their names and what is in them.
func generate(a *api, defaults string) (files map[string][]byte, layout string, err error) {
	defer func() {
		if e := recover(); e != nil {
			if text, ok := e.(string); ok {
				err = fmt.Errorf("%s", text)
				return
			}
			panic(e)
		}
	}()
	g := &maker{api: a, abi: newABI(a), given: a.given(), names: map[string]string{}, caseIn: map[string][]string{}}
	if err := json.Unmarshal([]byte(defaults), &g.defaults); err != nil {
		return nil, "", fmt.Errorf("defaults.json: %w", err)
	}
	for _, v := range a.types {
		for i, c := range v.members {
			if v.kind == "variant" && c.typ != nil && a.isOwnCase(v, i) {
				g.caseIn[c.typ.name] = append(g.caseIn[c.typ.name], v.name)
			}
		}
	}
	server, host, elsewhere := g.server()
	texts := map[string]string{"api_types.go": g.types(), "api_server.go": server, "api_host.go": host, "api_elsewhere.go": elsewhere, "api_events.go": g.events()}
	// (Last: by now it is known what is needed.)
	texts["api_codec.go"] = "import \"math\"\n\nvar _ = math.Pi\n\n" + g.abi.codec()
	texts["api_version.go"] = fmt.Sprintf("// API is the version of the plugin API that this SDK was made from.\nconst API = %q\n", a.version)
	files = map[string][]byte{}
	for name, text := range texts {
		// (So that a plugin's own tests can run without a server, with `go test`.)
		only := map[string]string{"api_host.go": "//go:build wasip1\n\n", "api_elsewhere.go": "//go:build !wasip1\n\n"}[name]
		made, err := format.Source([]byte("// Code generated from flint.wit by flint-plugin. DO NOT EDIT.\n\n" + only + "package flint\n\n" + text))
		if err != nil {
			return map[string][]byte{name: []byte(text)}, "", fmt.Errorf("%s: %w", name, err)
		}
		files[name] = made
	}
	for _, n := range a.types {
		// (By the names that flint.wit has.)
		layout += strings.Replace(g.abi.layout(&typ{kind: "named", name: n.name}), "server-error ", "error ", 1) + "\n"
	}
	return files, layout, nil
}

// own makes sure that no two things have the same name in Go.
func (g *maker) own(name, what string) string {
	if other, ok := g.names[name]; ok && other != what {
		panic(fmt.Sprintf("%s is called %s in Go, as is %s", what, name, other))
	}
	g.names[name] = what
	return name
}

// ----- comments -----

func doc(lines []string, indent string, before ...string) string {
	lines = slices.DeleteFunc(slices.Clone(lines), func(l string) bool {
		return strings.HasPrefix(l, "@older:") || strings.HasPrefix(l, "@was:") || strings.HasPrefix(l, "-----")
	})
	lines = append(slices.Clone(before), lines...)
	for len(lines) > 0 && lines[0] == "" {
		lines = lines[1:]
	}
	for len(lines) > 0 && lines[len(lines)-1] == "" {
		lines = lines[:len(lines)-1]
	}
	var out strings.Builder
	for _, l := range lines {
		out.WriteString(strings.TrimRight(indent+"// "+l, " ") + "\n")
	}
	return out.String()
}

// ----- the types -----

func (g *maker) types() string {
	var out strings.Builder
	for _, n := range g.api.types {
		name := g.own(pascal(n.name), "the type "+n.name)
		switch n.kind {
		case "enum", "flags":
			g.enum(n, name, &out)
		case "variant":
			g.variant(n, name, &out)
		default:
			g.record(n, name, &out)
		}
	}
	return out.String()
}

func (g *maker) enum(n *named, name string, out *strings.Builder) {
	flags := n.kind == "flags"
	kind := map[int]string{1: "uint8", 2: "uint16", 4: "uint32"}[g.abi.size(&typ{kind: "named", name: n.name})]
	fmt.Fprintf(out, "%stype %s %s\n\nconst (\n", doc(n.doc, ""), name, kind)
	for i, m := range n.members {
		is := strconv.Itoa(i)
		if flags {
			is = fmt.Sprintf("1 << %d", i)
		}
		fmt.Fprintf(out, "%s\t%s %s = %s\n", doc(m.doc, "\t"), g.own(name+pascal(m.name), "a "+n.name), name, is)
	}
	fmt.Fprintf(out, ")\n\n")
	words := make([]string, len(n.members))
	for i, m := range n.members {
		words[i] = strconv.Quote(m.name)
	}
	own := camel(n.name) + "Words"
	fmt.Fprintf(out, "var %s = []string{%s}\n\n", own, strings.Join(words, ", "))
	if flags {
		fmt.Fprintf(out, "func (v %s) String() string { return flagWords(%s, uint32(v)) }\n\n", name, own)
		fmt.Fprintf(out, "// Has says whether all of these are among them.\nfunc (v %s) Has(all %s) bool { return v&all == all }\n\n", name, name)
	} else {
		fmt.Fprintf(out, "func (v %s) String() string { return word(%s, int(v)) }\n\n", name, own)
	}
	if n.name == "outcome" {
		fmt.Fprintf(out, "func (v %s) plain() uint8 { return uint8(v) }\n\n", name)
	}
}

// takesOutcome says whether an event's own kind of answer begins as the common one does, so that
// `flint.Allow` will do there, too.
func takesOutcome(v *named) bool {
	common := []string{"unhandled", "allow", "cancel"}
	return len(v.members) > len(common) && slices.EqualFunc(v.members[:len(common)], common, func(m *member, name string) bool { return m.name == name && m.typ == nil })
}

func plainType(v *named) string { return camel(v.name) + "Plain" }

func (a *api) anyPlain(v *named) bool {
	return slices.ContainsFunc(v.members, func(m *member) bool { return m.typ == nil })
}

// isOwnCase says whether what a case holds says by itself which case it is: a record that no other case
// of the variant holds.
func (a *api) isOwnCase(v *named, i int) bool {
	t := v.members[i].typ
	if !a.is(t, "record") {
		return false
	}
	n := 0
	for _, c := range v.members {
		if c.typ.is("named") && c.typ.name == t.name {
			n++
		}
	}
	return n == 1
}

// caseType is the Go type of a case that holds something, and what it holds of such a value `$`.
func (a *api) caseType(v *named, i int) (own, held string) {
	c := v.members[i]
	if a.isOwnCase(v, i) {
		return pascal(c.typ.name), "$"
	}
	own = pascal(v.name) + pascal(c.name)
	if a.isSimple(c.typ) {
		return own, a.goType(c.typ) + "($)"
	}
	return own, "$.Value"
}

// isSimple says whether a case is a type made of what it holds, such as a text or a list.
func (a *api) isSimple(t *typ) bool { return primitives[t.kind] != "" || t.is("list") }

// caseOf makes such a case of what it holds.
func (a *api) caseOf(v *named, i int, value string) string {
	own, held := a.caseType(v, i)
	switch held {
	case "$":
		return value
	case "$.Value":
		return own + "{" + value + "}"
	}
	return own + "(" + value + ")"
}

func (g *maker) variant(n *named, name string, out *strings.Builder) {
	is := "is" + name
	var cases []string
	for i, c := range n.members {
		if c.typ == nil {
			cases = append(cases, name+pascal(c.name))
		} else {
			own, _ := g.caseType(n, i)
			cases = append(cases, own)
		}
	}
	common := ""
	if takesOutcome(n) {
		common = " (Allow and Cancel will do as well.)"
	}
	fmt.Fprintf(out, "%stype %s interface{ %s() }\n\n", doc(append(slices.Clone(n.doc), "", "It is one of "+strings.Join(cases, ", ")+"."+common), ""), name, is)
	if g.anyPlain(n) {
		plain := plainType(n)
		fmt.Fprintf(out, "type %s uint8\n\nconst (\n", plain)
		for i, c := range n.members {
			if c.typ == nil {
				fmt.Fprintf(out, "%s\t%s %s = %d\n", doc(c.doc, "\t"), g.own(name+pascal(c.name), "a "+n.name), plain, i)
			}
		}
		words := make([]string, len(n.members))
		for i, m := range n.members {
			words[i] = strconv.Quote(m.name)
		}
		fmt.Fprintf(out, ")\n\nvar %sWords = []string{%s}\n\n", plain, strings.Join(words, ", "))
		fmt.Fprintf(out, "func (v %s) String() string { return word(%sWords, int(v)) }\nfunc (%s) %s() {}\nfunc (v %s) plain() uint8 { return uint8(v) }\n\n", plain, plain, plain, is, plain)
	}
	if takesOutcome(n) {
		fmt.Fprintf(out, "func (Outcome) %s() {}\n\n", is)
	}
	for i, c := range n.members {
		if c.typ == nil {
			continue
		}
		own, held := g.caseType(n, i)
		if held != "$" {
			g.own(own, "a "+n.name)
			if held == "$.Value" {
				fmt.Fprintf(out, "%stype %s struct{ Value %s }\n\n", doc(c.doc, ""), own, g.goType(c.typ))
			} else {
				fmt.Fprintf(out, "%stype %s %s\n\n", doc(c.doc, ""), own, g.goType(c.typ))
			}
		}
		fmt.Fprintf(out, "func (%s) %s() {}\n\n", own, is)
	}
}

// left is what a field is when it is left out, as defaults.json says it; missing if it has to be given.
func (g *maker) left(record *named, field *member) any {
	if own, ok := g.defaults[record.name][field.name]; ok {
		return own
	}
	t := field.typ
	switch {
	case t.is("option"):
		return nil
	// (A picture, a file, pixels: nothing that is empty unless one says so.)
	case numbers(t):
		return missing{}
	case t.is("list"), g.is(t, "flags"):
		return []any{}
	case t.is("bool"):
		return false
	}
	// A field that came later says what it is to plugins from before it.
	for _, line := range field.doc {
		if _, older, ok := strings.Cut(line, "@older: "); ok && !strings.Contains(older, " ") {
			if n, err := strconv.ParseFloat(older, 64); err == nil {
				return n
			}
			return older
		}
	}
	return missing{}
}

// said is a value of defaults.json as Go writes it, "" for what a value in Go is from the start.
func (g *maker) said(t *typ, value any) string {
	if list, ok := value.([]any); value == nil || ok && len(list) == 0 && !t.is("tuple") {
		return ""
	}
	if t.is("option") {
		own := g.said(t.of[0], value)
		if own == "" {
			own = g.goType(t.of[0]) + "{}"
		}
		if g.nilable(t.of[0]) {
			return own
		}
		return "Some(" + own + ")"
	}
	full := func(t *typ, value any) string {
		if own := g.said(t, value); own != "" {
			return own
		}
		return g.zero(t)
	}
	switch t.kind {
	case "bool":
		if value == true {
			return "true"
		}
		return ""
	case "string":
		if value == "" {
			return ""
		}
		return strconv.Quote(value.(string))
	case "list", "tuple":
		var of []string
		for i, v := range value.([]any) {
			p := t.of[0]
			if t.is("tuple") {
				p = t.of[i]
			}
			of = append(of, full(p, v))
		}
		return g.goType(t) + "{" + strings.Join(of, ", ") + "}"
	case "named":
		n := g.named(t)
		name := pascal(t.name)
		if flags, ok := value.([]any); ok {
			var of []string
			for _, flag := range flags {
				of = append(of, name+pascal(flag.(string)))
			}
			return strings.Join(of, " | ")
		}
		fields, ok := value.(map[string]any)
		if !ok {
			i := slices.IndexFunc(n.members, func(m *member) bool { return m.name == value })
			if i < 0 {
				panic(fmt.Sprintf("defaults.json: %v is no %s", value, n.name))
			}
			if i == 0 && n.kind == "enum" {
				return ""
			}
			return name + pascal(n.members[i].name)
		}
		var of []string
		for _, m := range n.members {
			v, there := fields[m.name]
			if !there {
				v = g.left(n, m)
			}
			if own := g.said(m.typ, v); own != "" {
				of = append(of, pascal(m.name)+": "+own)
			}
		}
		return name + "{" + strings.Join(of, ", ") + "}"
	}
	if value == 0.0 {
		return ""
	}
	return strconv.FormatFloat(value.(float64), 'f', -1, 64)
}

func (g *maker) zero(t *typ) string {
	switch {
	case t.is("bool"):
		return "false"
	case t.is("string"):
		return `""`
	case primitives[t.kind] != "" || g.is(t, "enum") || g.is(t, "flags"):
		return "0"
	case g.nilable(t), t.is("option"):
		return "nil"
	}
	return g.goType(t) + "{}"
}

func (g *maker) record(n *named, name string, out *strings.Builder) {
	fmt.Fprintf(out, "%stype %s struct {\n", doc(n.doc, ""), name)
	if n.name == "player" || n.name == "entity" {
		// (`playing[player]` would look for one who stands where they stood: Go is to say so when it is built.)
		out.WriteString("\t// (Two of them are never compared as a whole, nor is one the key of a map: compare UUID or ID.)\n\t_ [0]func()\n")
	}
	var needed []*member
	var start strings.Builder
	for _, m := range n.members {
		field, kind := pascal(m.name), g.fieldType(m)
		fmt.Fprintf(out, "%s\t%s %s\n", doc(m.doc, "\t"), field, kind)
		left := g.left(n, m)
		if _, ok := left.(missing); ok {
			needed = append(needed, m)
			fmt.Fprintf(&start, "\t\t%s: %s,\n", field, camel(m.name))
		} else if same, ok := left.(map[string]any); ok && same["same-as"] != nil {
			other := same["same-as"].(string)
			value := camel(other)
			for _, one := range n.members {
				if one.name == other && g.fieldType(one) != kind {
					value = kind + "(" + value + ")"
				}
			}
			fmt.Fprintf(&start, "\t\t%s: %s,\n", field, value)
		} else if own := g.said(m.typ, left); own != "" {
			fmt.Fprintf(&start, "\t\t%s: %s,\n", field, own)
		}
	}
	fmt.Fprintf(out, "}\n\n")
	// (What has nothing that can be left out is written as it is.)
	if g.given[n.name] && len(needed) < len(n.members) && !byHand[n.name] {
		var taken, called []string
		for _, m := range needed {
			taken = append(taken, camel(m.name)+" "+g.fieldType(m))
			called = append(called, m.name)
		}
		about := fmt.Sprintf("New%s makes a %s", name, name)
		if len(called) > 0 {
			about += " of what it needs"
		}
		about += ". Everything else is as it is by itself, unless `set` changes it."
		taken = append(taken, "set ...func(*"+name+")")
		fmt.Fprintf(out, "// %s\nfunc %s(%s) %s {\n\tmade := %s{\n%s\t}\n\treturn changed(made, set)\n}\n\n", about, g.own("New"+name, "what makes a "+n.name), strings.Join(taken, ", "), name, name, start.String())
	}
	if n.name == "player" || n.name == "entity" {
		fmt.Fprintf(out, "// EntityID is the number that all calls know it by.\nfunc (v %s) EntityID() ID { return v.ID }\n\n", name)
		g.methods(n, name, out)
	}
}

// methods writes what the server can do with a player or an entity as methods of it.
func (g *maker) methods(n *named, name string, out *strings.Builder) {
	firsts := []string{"entity", "id"}
	if n.name == "player" {
		firsts = append(firsts, "player")
	}
	for _, f := range g.functions {
		if len(f.params) == 0 || !f.params[0].typ.is("s32") || !slices.Contains(firsts, f.params[0].name) {
			continue
		}
		// (A job, a timer or a line has a number that is called `id`, too.)
		if f.params[0].name == "id" && !strings.Contains(f.name, "entity") {
			continue
		}
		own := pascal(f.name)
		if slices.ContainsFunc(n.members, func(m *member) bool { return pascal(m.name) == own }) {
			continue
		}
		call := g.call(f, "v")
		fmt.Fprintf(out, "%sfunc (v %s) %s(%s) %s { %s }\n\n", doc(f.doc, ""), name, own, g.taken(f.params[1:]), g.back(f), call)
		if f.was != "" {
			fmt.Fprintf(out, "// Deprecated: it is called %s now.\nfunc (v %s) %s(%s) %s { %s }\n\n", own, name, pascal(f.was), g.taken(f.params[1:]), g.back(f), call)
		}
	}
}

// call is a call of a function with its own parameters, or with these instead of the first ones.
func (g *maker) call(f *function, handed ...string) string {
	for _, p := range f.params[len(handed):] {
		name := camel(p.name)
		if areBeings(p) {
			name += "..."
		}
		handed = append(handed, name)
	}
	call := functionName(f.name) + "(" + strings.Join(handed, ", ") + ")"
	if g.back(f) != "" {
		return "return " + call
	}
	return call
}

// ----- what a plugin can ask for -----

// taken is the parameters of a function, as Go writes them.
func (g *maker) taken(params []*member) string {
	var out []string
	for i, p := range params {
		kind := g.goType(p.typ)
		switch {
		case isBeing(p):
			kind = "Being"
		case areBeings(p):
			if i < len(params)-1 {
				panic("`only` is not the last thing that is handed over")
			}
			kind = "...Being"
		}
		out = append(out, camel(p.name)+" "+kind)
	}
	return strings.Join(out, ", ")
}

// Functions that give back the numbers of players or other entities.
var giveIDs = map[string]bool{
	"attack-target": true, "drop-item": true, "killer": true, "lift-structure": true, "passengers": true, "shoot": true, "sitters": true, "spawn-entity": true,
	"spawn-model": true, "spawn-npc": true, "spawn-structure": true, "structure-standing": true, "structures": true, "teleport": true, "vehicle": true,
}

// back is what a function gives back, as Go writes it.
func (g *maker) back(f *function) string {
	switch t := f.result; {
	case t == nil:
		return ""
	case !t.is("result"):
		return g.value(f, t)
	case t.of[0] == nil:
		return "error"
	default:
		return "(" + g.value(f, t.of[0]) + ", error)"
	}
}

// value is the type of what a function gives back, without its error.
func (g *maker) value(f *function, t *typ) string {
	if giveIDs[f.name] {
		return strings.Replace(g.goType(t), "int32", "ID", 1)
	}
	return g.goType(t)
}

// server writes the functions, what they call, and what is there instead of that outside of a server.
func (g *maker) server() (functions, host, elsewhere string) {
	var out, raw, none strings.Builder
	out.WriteString("import \"math\"\n\nvar _ = math.Pi\n\n")
	for _, f := range g.functions {
		name := g.own(functionName(f.name), "the function "+f.name)
		var code strings.Builder
		var types []*typ
		for _, p := range f.params {
			types = append(types, p.typ)
		}
		flat := g.abi.flats(types)
		inMemory := len(flat) > most
		// (What fits into one number comes back as it is.)
		var got []string
		if f.result != nil {
			got = g.abi.flat(f.result)
		}
		far := len(got) > 1
		var given []string
		if inMemory {
			n := &typ{kind: "tuple", of: types}
			fmt.Fprintf(&code, "\tpacked := m.room(%d, %d)\n", g.abi.size(n), g.abi.align(n))
			for i, at := range g.abi.places(types) {
				fmt.Fprintf(&code, "\t%s\n", g.abi.store(types[i], plus("packed", at), g.handed(f.params[i])))
			}
			given = []string{"packed"}
			flat = []string{"uint32"}
		} else {
			for i, p := range f.params {
				given = append(given, g.abi.lower(types[i], g.handed(p), &code, "\t")...)
			}
		}
		if far {
			// (With the `_` it is no name of a value: `back` says which side of a sign.)
			fmt.Fprintf(&code, "\tback_ := m.room(%d, %d)\n", g.abi.size(f.result), g.abi.align(f.result))
			given = append(given, "back_")
			flat = append(slices.Clone(flat), "uint32")
		}
		call := "host" + name + "(" + strings.Join(given, ", ") + ")"
		answer := ""
		switch {
		case f.result == nil:
		case far && f.result.is("result"):
			answer = g.result(f.result)
		case far:
			answer = "\tresult := " + g.abi.load(f.result, "back_") + "\n"
		default:
			call = "a0 := " + call
			answer = "\tresult := " + g.abi.lift(f.result, []string{"a0"}) + "\n"
		}
		fmt.Fprintf(&out, "%sfunc %s(%s) %s {\n", doc(f.doc, ""), name, g.taken(f.params), g.back(f))
		needsRoom := strings.Contains(code.String(), "m.") || strings.Contains(code.String(), "(m,")
		if needsRoom {
			out.WriteString("\tm := begin()\n")
		}
		lists := far && g.holds(f.result)
		if lists {
			code.WriteString("\tbefore := coming()\n")
		}
		out.WriteString(code.String() + "\t" + call + "\n")
		if lists {
			out.WriteString("\tgot := received(before)\n")
		}
		out.WriteString(answer)
		if lists {
			out.WriteString("\tdone(got)\n")
		}
		if needsRoom {
			out.WriteString("\tm.end()\n")
		}
		switch {
		case f.result == nil:
		case f.result.is("result") && f.result.of[0] == nil:
			out.WriteString("\treturn err\n")
		case f.result.is("result"):
			out.WriteString("\treturn " + g.resulting(f, f.result.of[0]) + ", err\n")
		default:
			out.WriteString("\treturn " + g.resulting(f, f.result) + "\n")
		}
		out.WriteString("}\n\n")
		if f.was != "" {
			fmt.Fprintf(&out, "// Deprecated: it is called %s now.\nfunc %s(%s) %s { %s }\n\n", name, g.own(functionName(f.was), "the function "+f.was), g.taken(f.params), g.back(f), g.call(f))
		}
		var kinds []string
		for i, kind := range flat {
			kinds = append(kinds, fmt.Sprintf("a%d %s", i, kind))
		}
		back := ""
		if len(got) == 1 {
			back = got[0]
		}
		head := fmt.Sprintf("func host%s(%s) %s", name, strings.Join(kinds, ", "), back)
		fmt.Fprintf(&raw, "//go:wasmimport flint:plugin/server@%s %s\n%s\n\n", g.version, f.name, head)
		fmt.Fprintf(&none, "%s { panic(noServer) }\n\n", head)
	}
	return out.String(), raw.String(), "const noServer = \"flint: this is only there in a Flint server\"\n\n" + none.String()
}

func (g *maker) resulting(f *function, t *typ) string {
	switch {
	case !giveIDs[f.name]:
		return "result"
	case t.is("s32"):
		return "ID(result)"
	}
	return "as[" + g.value(f, t) + "](result)"
}

// handed is a parameter as what brings it across takes it.
func (g *maker) handed(p *member) string {
	switch {
	case isBeing(p) && p.typ.is("option"):
		return "numberOf(" + camel(p.name) + ")"
	case isBeing(p):
		return "int32(" + camel(p.name) + ".EntityID())"
	case areBeings(p):
		return "numbersOf(" + camel(p.name) + ")"
	}
	return camel(p.name)
}

// holds says whether there is something in a value that lies elsewhere in memory.
func (g *maker) holds(t *typ) bool {
	seen := map[string]bool{}
	var look func(t *typ) bool
	look = func(t *typ) bool {
		switch {
		case t == nil:
			return false
		case t.is("string"), t.is("list"):
			return true
		case t.is("named"):
			if seen[t.name] {
				return false
			}
			seen[t.name] = true
			return slices.ContainsFunc(g.named(t).members, func(m *member) bool { return look(m.typ) })
		}
		return slices.ContainsFunc(t.of, look)
	}
	return look(t)
}

// result writes how what lies in `back` becomes a value and an error.
func (g *maker) result(t *typ) string {
	at := g.abi.payload(t)
	if !t.of[1].is("named") || t.of[1].name != "server-error" {
		panic("a function whose error is no `error`")
	}
	out := ""
	if t.of[0] != nil {
		out = "\tvar result " + g.goType(t.of[0]) + "\n"
	}
	out += "\tvar err error\n\tif get[uint8](back_) != 0 {\n\t\terr = " + g.abi.load(t.of[1], plus("back_", at)) + "\n\t}"
	if t.of[0] != nil {
		out += " else {\n\t\tresult = " + g.abi.load(t.of[0], plus("back_", at)) + "\n\t}"
	}
	return out + "\n"
}

// ----- what a plugin is told -----

func (g *maker) events() string {
	var out strings.Builder
	out.WriteString("import \"math\"\n\nvar _ = math.Pi\n\n")
	for _, e := range g.api.events {
		name := pascal(e.name)
		var types []*typ
		var taken, called []string
		for _, p := range e.params {
			types = append(types, p.typ)
			if p.typ.is("result") {
				taken = append(taken, camel(p.name)+" "+g.goType(p.typ.of[0]), "err error")
				called = append(called, camel(p.name)+".Value", camel(p.name)+".Err")
				continue
			}
			taken = append(taken, camel(p.name)+" "+g.fieldType(p))
			called = append(called, camel(p.name))
		}
		// (Nobody can call it off, so there is nothing to answer.)
		onlyTold := e.result.is("named") && e.result.name == "heard"
		back := g.goType(e.result)
		if onlyTold {
			back = ""
		}
		does := "func(" + strings.Join(taken, ", ") + ") " + back
		list := "do" + name
		fmt.Fprintf(&out, "var %s []%s\n\n", list, does)
		if !strings.HasPrefix(e.name, "on-") {
			name = "On" + name
		}
		if !first[e.name] || second[e.name] {
			fmt.Fprintf(&out, "%sfunc %s(do %s) { %s = append(%s, do) }\n\n", doc(e.doc, "", name+" has a function hear of this event."), g.own(name, "the event "+e.name), does, list, list)
		}

		// How it comes.
		flat := g.abi.flats(types)
		var kinds []string
		var made strings.Builder
		if len(flat) > most {
			kinds = []string{"packed uint32"}
			for i, at := range g.abi.places(types) {
				fmt.Fprintf(&made, "\t%s := %s\n", camel(e.params[i].name), g.told(e.params[i], g.abi.load(types[i], plus("packed", at))))
			}
		} else {
			at := 0
			for i, t := range types {
				n := len(g.abi.flat(t))
				var of []string
				for k := range n {
					of = append(of, fmt.Sprintf("a%d", at+k))
				}
				fmt.Fprintf(&made, "\t%s := %s\n", camel(e.params[i].name), g.told(e.params[i], g.abi.lift(t, of)))
				at += n
			}
			for i, kind := range flat {
				kinds = append(kinds, fmt.Sprintf("a%d %s", i, kind))
			}
		}
		got := g.abi.flat(e.result)
		fmt.Fprintf(&out, "//go:wasmexport flint:plugin/events@%s#%s\nfunc export%s(%s) uint32 {\n\tgot := told()\n%s\ttoldAll(got)\n", g.version, e.name, pascal(e.name), strings.Join(kinds, ", "), made.String())
		// (A plain answer needs no memory.)
		how := "hear"
		none, allow := "nil", "nil"
		if t := e.result; onlyTold {
			how = "tell"
		} else if t.is("named") {
			n := g.named(t)
			for _, c := range n.members {
				switch c.name {
				case "unhandled":
					none = pascal(t.name) + "Unhandled"
				case "allow", "pass":
					allow = pascal(t.name) + pascal(c.name)
				}
			}
			if none == "nil" {
				panic("the answer to " + e.name + " has no `unhandled`")
			}
			if allow == "nil" {
				allow = none
			}
			none, allow = back+"("+none+")", back+"("+allow+")"
		} else {
			how = "hearOpen"
		}
		if first[e.name] {
			fmt.Fprintf(&out, "\tanswer := inner%s(%s)\n", pascal(e.name), strings.Join(called, ", "))
		} else if onlyTold {
			fmt.Fprintf(&out, "\tanswer := tell(%q, %s, func(do %s) { do(%s) })\n", name, list, does, strings.Join(called, ", "))
		} else if how == "hear" {
			fmt.Fprintf(&out, "\tanswer := hear(%q, %s, %s, %s, func(do %s) %s { return do(%s) })\n", name, list, none, allow, does, back, strings.Join(called, ", "))
		} else {
			fmt.Fprintf(&out, "\tanswer := hearOpen(%q, %s, func(do %s) %s { return do(%s) })\n", name, list, does, back, strings.Join(called, ", "))
		}
		if len(got) == 1 {
			var code strings.Builder
			fmt.Fprintf(&out, "\treturn %s\n}\n\n", g.abi.lower(e.result, "answer", &code, "\t")[0])
			if code.Len() > 0 {
				panic("the answer to " + e.name + " is one number that takes more than an expression")
			}
			continue
		}
		fmt.Fprintf(&out, "\tm := answering()\n\tback := m.room(%d, %d)\n\t%s\n\treturn back\n}\n\n", g.abi.size(e.result), g.abi.align(e.result), g.abi.store(e.result, "back", "answer"))
	}
	info, content := &typ{kind: "named", name: "plugin-info"}, &typ{kind: "named", name: "content"}
	for _, w := range []struct {
		t    *typ
		name string
	}{{info, "info"}, {content, "content"}} {
		fmt.Fprintf(&out, "//go:wasmexport %s\nfunc export%s() uint32 {\n\tm := answering()\n\tback := m.room(%d, %d)\n\t%s\n\treturn back\n}\n\n", w.name, pascal(w.name), g.abi.size(w.t), g.abi.align(w.t), g.abi.store(w.t, "back", "inner"+pascal(w.name)+"()"))
	}
	return out.String()
}

// told is a value as an event's function takes it.
func (g *maker) told(p *member, value string) string {
	if g.number(p) == "ID" {
		return asID(p, value)
	}
	return value
}
