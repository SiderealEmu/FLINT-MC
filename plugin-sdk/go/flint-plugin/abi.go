package main

import (
	"fmt"
	"slices"
	"strings"
)

// abi writes the Go code that brings a plugin's values into the memory the server reads and back: the
// "canonical ABI" of WebAssembly components. What a value is made of there is a list of plain numbers
// (flat), or bytes in memory (size). For each type that is needed a function is written, once (codec).
type abi struct {
	*api
	asked  map[string]bool
	wanted []func()
	out    strings.Builder
	count  int
}

func newABI(a *api) *abi { return &abi{api: a, asked: map[string]bool{}} }

// ----- how values are laid out -----

// cases is the payloads of what is one of several, nil where there is none.
func (a *abi) cases(t *typ) []*typ {
	if t.is("option") {
		return []*typ{nil, t.of[0]}
	}
	if t.is("result") {
		return t.of
	}
	return a.parts(t)
}

func (a *abi) oneOf(t *typ) bool { return t.is("option") || t.is("result") || a.is(t, "variant") }

func (a *abi) parts(t *typ) []*typ {
	if t.is("tuple") {
		return t.of
	}
	members := a.named(t).members
	out := make([]*typ, len(members))
	for i, m := range members {
		out[i] = m.typ
	}
	return out
}

func up(n, align int) int { return (n + align - 1) / align * align }

func (a *abi) align(t *typ) int {
	switch t.kind {
	case "bool", "u8", "s8":
		return 1
	case "u16", "s16":
		return 2
	case "u64", "s64", "f64":
		return 8
	case "u32", "s32", "f32", "char", "string", "list":
		return 4
	}
	if a.is(t, "enum") || a.is(t, "flags") {
		return a.size(t)
	}
	most := 1
	of := a.cases
	if !a.oneOf(t) {
		of = a.parts
	}
	for _, p := range of(t) {
		if p != nil {
			most = max(most, a.align(p))
		}
	}
	return most
}

func (a *abi) size(t *typ) int {
	switch t.kind {
	case "string", "list":
		return 8
	case "tuple", "option", "result", "named":
	default:
		return a.align(t)
	}
	if a.is(t, "enum") {
		return 1
	}
	if a.is(t, "flags") {
		switch n := len(a.named(t).members); {
		case n <= 8:
			return 1
		case n <= 16:
			return 2
		case n <= 32:
			return 4
		}
		panic("more than 32 flags in " + t.name)
	}
	if a.oneOf(t) {
		most := 0
		for _, p := range a.cases(t) {
			if p != nil {
				most = max(most, a.size(p))
			}
		}
		return up(a.payload(t)+most, a.align(t))
	}
	at := 0
	for _, p := range a.parts(t) {
		at = up(at, a.align(p)) + a.size(p)
	}
	return up(at, a.align(t))
}

// payload is where in one of several what it holds begins.
func (a *abi) payload(t *typ) int {
	if len(a.cases(t)) > 256 {
		panic("more than 256 cases in " + t.name)
	}
	return a.align(t)
}

func (a *abi) places(parts []*typ) []int {
	out, at := make([]int, len(parts)), 0
	for i, p := range parts {
		at = up(at, a.align(p))
		out[i] = at
		at += a.size(p)
	}
	return out
}

// flat is the numbers a value is made of when it is handed over without memory, as Go types.
func (a *abi) flat(t *typ) (out []string) {
	switch t.kind {
	case "u64", "s64":
		return []string{"uint64"}
	case "f32":
		return []string{"float32"}
	case "f64":
		return []string{"float64"}
	case "string", "list":
		return []string{"uint32", "uint32"}
	case "tuple", "option", "result", "named":
	default:
		return []string{"uint32"}
	}
	if a.is(t, "enum") || a.is(t, "flags") {
		return []string{"uint32"}
	}
	if !a.oneOf(t) {
		return a.flats(a.parts(t))
	}
	out = []string{"uint32"}
	for _, p := range a.cases(t) {
		if p == nil {
			continue
		}
		for i, own := range a.flat(p) {
			switch {
			case i+1 == len(out):
				out = append(out, own)
			case out[i+1] == own:
			case out[i+1] == "uint32" && own == "float32", out[i+1] == "float32" && own == "uint32":
				out[i+1] = "uint32"
			default:
				out[i+1] = "uint64"
			}
		}
	}
	return out
}

func (a *abi) flats(types []*typ) (out []string) {
	for _, t := range types {
		out = append(out, a.flat(t)...)
	}
	return out
}

// layout is how a type lies in memory, for Flint's own check (src/plugin/golang.rs): size, alignment,
// where its parts are and its numbers.
func (a *abi) layout(t *typ) string {
	var parts []int
	if a.oneOf(t) {
		parts = []int{a.payload(t)}
	} else if !a.is(t, "enum") && !a.is(t, "flags") {
		parts = a.places(a.parts(t))
	}
	numbers := ""
	for _, n := range a.flat(t) {
		numbers += map[string]string{"uint32": "i", "uint64": "l", "float32": "f", "float64": "d"}[n]
	}
	return fmt.Sprintf("%s %d %d %s %s", t.name, a.size(t), a.align(t), strings.ReplaceAll(fmt.Sprint(parts), " ", ","), numbers)
}

// joined is a number where one of another kind has its place, as different cases share theirs.
func joined(value, from, to string) string {
	if from == to {
		return value
	}
	switch from {
	case "float32":
		value = "math.Float32bits(" + value + ")"
	case "float64":
		value = "math.Float64bits(" + value + ")"
	}
	if to == "uint64" && from != "float64" {
		return "uint64(" + value + ")"
	}
	return value
}

func parted(value, from, to string) string {
	if from == to {
		return value
	}
	if from == "uint64" && to != "float64" {
		value = "uint32(" + value + ")"
	}
	switch to {
	case "float32":
		return "math.Float32frombits(" + value + ")"
	case "float64":
		return "math.Float64frombits(" + value + ")"
	}
	return value
}

// ----- the functions -----

// called is the name of a type in the names of functions.
func called(t *typ) string {
	if t == nil {
		return "Nothing"
	}
	own := pascal(t.kind)
	if t.is("named") {
		own = pascal(t.name)
	}
	for _, p := range t.of {
		own += called(p)
	}
	return own
}

// function is the name of a function, which is written if it is not there yet.
func (a *abi) function(doing string, t *typ, write func()) string {
	name := doing + called(t)
	if !a.asked[name] {
		a.asked[name] = true
		a.wanted = append(a.wanted, write)
	}
	return name
}

func (a *abi) fresh(stem string) string {
	a.count++
	return fmt.Sprintf("%s%d", stem, a.count)
}

// codec is all the functions that were asked for.
func (a *abi) codec() string {
	for len(a.wanted) > 0 {
		write := a.wanted[0]
		a.wanted = a.wanted[1:]
		write()
	}
	return a.out.String()
}

func (a *abi) line(format string, args ...any) {
	fmt.Fprintf(&a.out, format, args...)
	a.out.WriteByte('\n')
}

// Lists whose memory is the same as that of a slice in Go.
func numbers(t *typ) bool {
	return t.is("list") && slices.Contains([]string{"u8", "s8", "u16", "s16", "u32", "s32", "u64", "s64", "f32", "f64"}, t.of[0].kind)
}

func plus(at string, n int) string {
	if n == 0 {
		return at
	}
	return fmt.Sprintf("%s+%d", at, n)
}

// load is an expression for the value of this type at an address.
func (a *abi) load(t *typ, at string) string {
	switch t.kind {
	case "bool":
		return "get[uint8](" + at + ") != 0"
	case "string":
		return "loadText(get[uint32](" + at + "), get[uint32](" + plus(at, 4) + "))"
	case "list":
		return a.list(t, "get[uint32]("+at+")", "get[uint32]("+plus(at, 4)+")")
	case "tuple", "option", "result":
	case "named":
		if a.is(t, "enum") || a.is(t, "flags") {
			return "get[" + pascal(t.name) + "](" + at + ")"
		}
	default:
		return "get[" + primitives[t.kind] + "](" + at + ")"
	}
	return a.function("load", t, func() { a.writeLoad(t) }) + "(" + at + ")"
}

func (a *abi) list(t *typ, at, length string) string {
	if numbers(t) {
		return "loadSlice[" + a.goType(t.of[0]) + "](" + at + ", " + length + ")"
	}
	return a.function("load", t, func() {
		of := t.of[0]
		a.line("func load%s(at, length uint32) %s {", called(t), a.goType(t))
		a.line("\tall := make(%s, length)", a.goType(t))
		a.line("\tfor i := range all {\n\t\tall[i] = %s\n\t\tat += %d\n\t}\n\treturn all\n}\n", a.load(of, "at"), a.size(of))
	}) + "(" + at + ", " + length + ")"
}

func (a *abi) writeLoad(t *typ) {
	a.line("func load%s(at uint32) %s {", called(t), a.goType(t))
	if a.oneOf(t) {
		inside := plus("at", a.payload(t))
		a.lifted(t, "get[uint8](at)", func(p *typ) string { return a.load(p, inside) })
	} else {
		parts := a.parts(t)
		places := a.places(parts)
		a.made(t, func(i int) string { return a.load(parts[i], plus("at", places[i])) })
	}
	a.line("}\n")
}

// lifted writes what makes one of several of its tag and what it holds.
func (a *abi) lifted(t *typ, tag string, held func(p *typ) string) {
	switch {
	case t.is("option"):
		a.line("\tif %s == 0 {\n\t\treturn nil\n\t}", tag)
		if a.nilable(t.of[0]) {
			a.line("\treturn %s", held(t.of[0]))
		} else {
			a.line("\treturn Some(%s)", held(t.of[0]))
		}
	case t.is("result"):
		if t.of[0] == nil || !t.of[1].is("string") {
			panic("a result that is not of something or a text")
		}
		a.line("\tif %s != 0 {\n\t\treturn %s{Err: Refused(%s)}\n\t}", tag, a.goType(t), held(t.of[1]))
		a.line("\treturn %s{Value: %s}", a.goType(t), held(t.of[0]))
	default:
		v := a.named(t)
		a.line("\tswitch tag := %s; tag {", tag)
		for i, c := range v.members {
			if c.typ != nil {
				a.line("\tcase %d:\n\t\treturn %s", i, a.caseOf(v, i, held(c.typ)))
			}
		}
		if a.anyPlain(v) {
			a.line("\tdefault:\n\t\treturn %s(tag)\n\t}", plainType(v))
		} else {
			a.line("\t}\n\tpanic(\"flint: a %s that is not known\")", v.name)
		}
	}
}

func (a *abi) made(t *typ, part func(i int) string) {
	a.line("\treturn %s{", a.goType(t))
	if t.is("tuple") {
		for i := range t.of {
			a.line("\t\t%s,", part(i))
		}
	} else {
		for i, m := range a.named(t).members {
			value := part(i)
			if a.number(m) == "ID" {
				value = asID(m, value)
			}
			a.line("\t\t%s: %s,", pascal(m.name), value)
		}
	}
	a.line("\t}")
}

func asID(m *member, value string) string {
	switch m.typ.kind {
	case "option":
		return "(*ID)(" + value + ")"
	case "list":
		return "as[[]ID](" + value + ")"
	}
	return "ID(" + value + ")"
}

// lift is an expression for the value of this type that these numbers are.
func (a *abi) lift(t *typ, of []string) string {
	switch t.kind {
	case "bool":
		return of[0] + " != 0"
	case "string":
		return "loadText(" + of[0] + ", " + of[1] + ")"
	case "list":
		return a.list(t, of[0], of[1])
	case "f32", "f64", "u32", "u64":
		return of[0]
	case "tuple", "option", "result":
	case "named":
		if a.is(t, "enum") || a.is(t, "flags") {
			return pascal(t.name) + "(" + of[0] + ")"
		}
	default:
		return primitives[t.kind] + "(" + of[0] + ")"
	}
	return a.function("lift", t, func() { a.writeLift(t) }) + "(" + strings.Join(of, ", ") + ")"
}

func (a *abi) writeLift(t *typ) {
	flat := a.flat(t)
	taken, given := make([]string, len(flat)), make([]string, len(flat))
	for i, kind := range flat {
		given[i] = fmt.Sprintf("a%d", i)
		taken[i] = given[i] + " " + kind
	}
	a.line("func lift%s(%s) %s {", called(t), strings.Join(taken, ", "), a.goType(t))
	if a.oneOf(t) {
		a.lifted(t, "a0", func(p *typ) string {
			own := a.flat(p)
			parts := make([]string, len(own))
			for i, kind := range own {
				parts[i] = parted(given[i+1], flat[i+1], kind)
			}
			return a.lift(p, parts)
		})
	} else {
		parts, at := a.parts(t), 0
		var each [][]string
		for _, p := range parts {
			n := len(a.flat(p))
			each = append(each, given[at:at+n])
			at += n
		}
		a.made(t, func(i int) string { return a.lift(parts[i], each[i]) })
	}
	a.line("}\n")
}

// store is a statement that puts a value of this type at an address.
func (a *abi) store(t *typ, at, value string) string {
	switch t.kind {
	case "bool":
		return "put(" + at + ", bit(" + value + "))"
	case "string":
		return "m.putText(" + at + ", " + value + ")"
	case "list":
		if numbers(t) {
			return "putSlice(m, " + at + ", " + value + ")"
		}
	case "tuple", "option", "result":
	case "named":
		if a.is(t, "enum") || a.is(t, "flags") {
			return "put(" + at + ", " + value + ")"
		}
	default:
		return "put(" + at + ", " + value + ")"
	}
	return "m." + a.function("put", t, func() { a.writeStore(t) }) + "(" + at + ", " + value + ")"
}

func (a *abi) writeStore(t *typ) {
	a.line("func (m *memory) put%s(at uint32, value %s) {", called(t), a.goType(t))
	switch {
	case t.is("list"):
		a.line("\tput(at, m.%s(value))\n\tput(at+4, uint32(len(value)))", a.place(t))
	case t.is("option"):
		of := t.of[0]
		held := "value"
		if !a.nilable(of) {
			held = "*value"
		}
		a.line("\tput(at, bit(value != nil))\n\tif value != nil {\n\t\t%s\n\t}", a.store(of, plus("at", a.payload(t)), held))
	case t.is("result"):
		panic("plugins say no results but `result<_, string>`, which the exports do themselves")
	case a.oneOf(t):
		v := a.named(t)
		a.byCase(v, "value", "\t", func(i int, held string) string {
			c := v.members[i]
			if held == "nil" {
				return "put(at, uint8(0))"
			}
			if c.typ == nil {
				return "put(at, uint8(value))"
			}
			return fmt.Sprintf("put(at, uint8(%d))\n\t\t%s", i, a.store(c.typ, plus("at", a.payload(t)), held))
		}, a.line)
	default:
		parts := a.parts(t)
		for i, at := range a.places(parts) {
			a.line("\t%s", a.store(parts[i], plus("at", at), a.part(t, i, "value")))
		}
	}
	a.line("}\n")
}

// byCase writes a switch over what a variant is. nil is the first case, where that holds nothing: all that
// can be left out of a type is that by itself.
func (a *abi) byCase(v *named, value, indent string, do func(i int, held string) string, line func(string, ...any)) {
	line("%sswitch value := %s.(type) {", indent, value)
	if a.anyPlain(v) {
		plain := do(slices.IndexFunc(v.members, func(m *member) bool { return m.typ == nil }), "")
		line("%scase %s:\n%s\t%s", indent, plainType(v), indent, plain)
		if takesOutcome(v) {
			line("%scase Outcome:\n%s\t%s", indent, indent, plain)
		}
	}
	if v.members[0].typ == nil {
		line("%scase nil:\n%s\t%s", indent, indent, do(0, "nil"))
	}
	for i, c := range v.members {
		if c.typ != nil {
			own, held := a.caseType(v, i)
			line("%scase %s:\n%s\t%s", indent, own, indent, do(i, strings.ReplaceAll(held, "$", "value")))
		}
	}
	line("%sdefault:\n%s\tunknown(%q, value)\n%s}", indent, indent, pascal(v.name), indent)
}

// part is the value of a field.
func (a *abi) part(t *typ, i int, value string) string {
	if t.is("tuple") {
		return value + "." + []string{"First", "Second", "Third"}[i]
	}
	m := a.named(t).members[i]
	own := value + "." + pascal(m.name)
	if a.number(m) == "ID" {
		switch m.typ.kind {
		case "option":
			return "(*int32)(" + own + ")"
		case "list":
			return "as[[]int32](" + own + ")"
		}
		return "int32(" + own + ")"
	}
	return own
}

// place is the function that puts what is in a list into memory, and says where.
func (a *abi) place(t *typ) string {
	return a.function("place", t, func() {
		of := t.of[0]
		a.line("func (m *memory) place%s(all %s) uint32 {", called(t), a.goType(t))
		a.line("\tfirst := m.room(uint32(len(all))*%d, %d)\n\tat := first", a.size(of), a.align(of))
		a.line("\tfor _, one := range all {\n\t\t%s\n\t\tat += %d\n\t}\n\treturn first\n}\n", a.store(of, "at", "one"), a.size(of))
	})
}

// lower writes the statements that make numbers of a value, and says what those are called.
func (a *abi) lower(t *typ, value string, code *strings.Builder, indent string) []string {
	say := func(format string, args ...any) { fmt.Fprintf(code, indent+format+"\n", args...) }
	switch t.kind {
	case "bool":
		return []string{"uint32(bit(" + value + "))"}
	case "f32", "f64", "u32", "u64":
		return []string{value}
	case "s64":
		return []string{"uint64(" + value + ")"}
	case "string":
		at := a.fresh("s")
		say("%s, %sn := m.text(%s)", at, at, value)
		return []string{at, at + "n"}
	case "list":
		at := a.fresh("l")
		if numbers(t) {
			say("%s, %sn := placeSlice(m, %s)", at, at, value)
		} else {
			say("%s, %sn := m.%s(%s), uint32(len(%s))", at, at, a.place(t), value, value)
		}
		return []string{at, at + "n"}
	case "tuple", "option", "result", "named":
	default:
		return []string{"uint32(" + value + ")"}
	}
	if a.is(t, "enum") || a.is(t, "flags") {
		return []string{"uint32(" + value + ")"}
	}
	// (So that what makes the value is only done once.)
	own := a.fresh("v")
	say("%s := %s", own, value)
	var out []string
	if !a.oneOf(t) {
		for i, p := range a.parts(t) {
			out = append(out, a.lower(p, a.part(t, i, own), code, indent)...)
		}
		return out
	}
	flat, stem := a.flat(t), a.fresh("f")
	for i, kind := range flat {
		out = append(out, fmt.Sprintf("%sp%d", stem, i))
		say("var %s %s", out[i], kind)
	}
	put := func(p *typ, held string, code *strings.Builder, indent string) {
		kinds := a.flat(p)
		for k, number := range a.lower(p, held, code, indent) {
			fmt.Fprintf(code, "%s%s = %s\n", indent, out[k+1], joined(number, kinds[k], flat[k+1]))
		}
	}
	if t.is("option") {
		say("if %s != nil {\n%s\t%s = 1", own, indent, out[0])
		if !a.nilable(t.of[0]) {
			own = "*" + own
		}
		put(t.of[0], own, code, indent+"\t")
		say("}")
		return out
	}
	v := a.named(t)
	a.byCase(v, own, indent, func(i int, held string) string {
		if held == "nil" {
			return out[0] + " = 0"
		}
		if v.members[i].typ == nil {
			return out[0] + " = uint32(value)"
		}
		var inside strings.Builder
		fmt.Fprintf(&inside, "%s = %d\n", out[0], i)
		put(v.members[i].typ, held, &inside, indent+"\t")
		return strings.TrimRight(inside.String(), "\n")
	}, func(format string, args ...any) { fmt.Fprintf(code, format+"\n", args...) })
	return out
}
