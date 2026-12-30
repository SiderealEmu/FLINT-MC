package main

import (
	"fmt"
	"strings"
)

// How Go names what flint.wit has: `block-pos` is BlockPos, `player-id` is PlayerID.

var primitives = map[string]string{
	"bool": "bool", "char": "rune", "f32": "float32", "f64": "float64", "string": "string",
	"u8": "uint8", "s8": "int8", "u16": "uint16", "s16": "int16", "u32": "uint32", "s32": "int32", "u64": "uint64", "s64": "int64",
}

// Words that Go writes in capitals.
var initials = map[string]string{
	"id": "ID", "ids": "IDs", "uuid": "UUID", "uuids": "UUIDs", "url": "URL", "http": "HTTP", "tcp": "TCP", "nbt": "NBT", "sql": "SQL", "json": "JSON", "xp": "XP",
}

// Names that parameters can't have: Go's own words, and what the code around them uses.
var kept = map[string]bool{
	"break": true, "case": true, "chan": true, "const": true, "continue": true, "default": true, "defer": true, "else": true, "fallthrough": true, "for": true,
	"func": true, "go": true, "goto": true, "if": true, "import": true, "interface": true, "map": true, "package": true, "range": true, "return": true,
	"select": true, "struct": true, "switch": true, "type": true, "var": true,
	"m": true, "len": true, "string": true, "bool": true, "nil": true, "true": true, "false": true, "error": true, "err": true, "uint8": true, "uint32": true, "result": true, "bit": true,
}

func pascal(name string) string {
	var out strings.Builder
	for word := range strings.SplitSeq(name, "-") {
		if own, ok := initials[word]; ok {
			out.WriteString(own)
		} else {
			out.WriteString(strings.ToUpper(word[:1]) + word[1:])
		}
	}
	return out.String()
}

func camel(name string) string {
	first, rest, more := strings.Cut(name, "-")
	if more {
		first += pascal(rest)
	}
	if kept[first] {
		return first + "_"
	}
	return first
}

// The numbers of players and other entities: these take the player or the entity itself.
var beings = map[string]bool{
	"attacker": true, "entity": true, "id": true, "ignore": true, "only": true, "owner": true, "player": true, "shooter": true, "target": true,
	"vehicle": true, "viewer": true, "who": true,
}

// isBeing says whether a parameter is the number of a player or another entity.
func isBeing(p *member) bool {
	t := p.typ
	if t.is("option") {
		t = t.of[0]
	}
	return t.is("s32") && (beings[p.name] || p.name == "by" && p.typ.is("option"))
}

// areBeings says whether a parameter is the numbers of several, or nothing for everybody.
func areBeings(p *member) bool {
	return p.name == "only" && p.typ.is("option") && p.typ.of[0].is("list") && p.typ.of[0].of[0].is("s32")
}

// These are players or other entities, too, where a type or an event names them.
var others = map[string]bool{
	"by": true, "cloud": true, "hearers": true, "killer": true, "raiders": true, "source": true, "structure": true, "thrower": true,
}

// goType is a type as Go writes it.
func (a *api) goType(t *typ) string {
	if own, ok := primitives[t.kind]; ok {
		return own
	}
	switch t.kind {
	case "named":
		return pascal(t.name)
	case "list":
		return "[]" + a.goType(t.of[0])
	case "option":
		if a.nilable(t.of[0]) {
			return a.goType(t.of[0])
		}
		return "*" + a.goType(t.of[0])
	case "tuple":
		of := make([]string, len(t.of))
		for i, p := range t.of {
			of[i] = a.goType(p)
		}
		return []string{2: "Pair", 3: "Triple"}[len(of)] + "[" + strings.Join(of, ", ") + "]"
	case "result":
		return "Result[" + a.goType(t.of[0]) + "]"
	}
	panic(fmt.Sprintf("flint.wit: %s is not known here", t.kind))
}

// nilable says whether nil can stand for "none" of a type by itself: a list, or one of several (which
// are interfaces).
func (a *api) nilable(t *typ) bool { return t.is("list") || a.is(t, "variant") }

// fieldType is the type of a field, or of what an event tells.
func (a *api) fieldType(m *member) string {
	return strings.Replace(a.goType(m.typ), "int32", a.number(m), 1)
}

// number is what the s32 of a field is: an ID where it is a player's or another entity's.
func (a *api) number(m *member) string {
	t := m.typ
	if t.is("option") || t.is("list") {
		t = t.of[0]
	}
	if t.is("s32") && (beings[m.name] || others[m.name]) {
		return "ID"
	}
	return "int32"
}
