package main

import (
	"fmt"
	"regexp"
	"strings"
)

// The plugin API as flint.wit describes it: its types, functions and events with their comments. Only
// what that file uses of the WIT language is known here.
type api struct {
	version   string
	types     []*named
	byName    map[string]*named
	functions []*function
	events    []*function
}

// typ is a type: "string", "bool", "u8" and so on; "list" and "option" of one, "tuple" of several,
// "result" of two (nil for nothing), or "named".
type typ struct {
	kind string
	name string
	of   []*typ
}

func (t *typ) is(kind string) bool { return t != nil && t.kind == kind }

// member is a field of a record, a case of a variant or an enum, a flag, or what a function takes.
type member struct {
	name string
	doc  []string
	typ  *typ
}

// named is a record, a variant, an enum or flags.
type named struct {
	kind    string
	name    string
	doc     []string
	members []*member
}

type function struct {
	name string
	// What it was called once ("" if it always had this name).
	was    string
	doc    []string
	params []*member
	result *typ
}

// is says whether a type is a named one of a kind.
func (a *api) is(t *typ, kind string) bool { return t.is("named") && a.named(t).kind == kind }

func (a *api) named(t *typ) *named {
	n := a.byName[t.name]
	if n == nil {
		panic(fmt.Sprintf("flint.wit: there is no type %s", t.name))
	}
	return n
}

var (
	tokens = regexp.MustCompile(`//[^\n]*|->|%?[A-Za-z_][\w-]*|\d[\w.]*|\S`)
	simple = regexp.MustCompile(`^([us](8|16|32|64)|f32|f64|bool|char|string)$`)
)

// typeName is what a type is called here: `flint.Error` writes into the log.
func typeName(name string) string {
	if name == "error" {
		return "server-error"
	}
	return name
}

type reader struct {
	text   string
	tokens [][]int
	at     int
	doc    []string
	// Types that an interface calls something else (`use types.{name-tag as player-name-tag}`).
	others map[string]string
	api    *api
}

// readAPI reads flint.wit.
func readAPI(text string) (a *api, err error) {
	r := &reader{text: text, tokens: tokens.FindAllStringIndex(text, -1), others: map[string]string{}, api: &api{byName: map[string]*named{}}}
	defer func() {
		if e := recover(); e != nil {
			a, err = nil, fmt.Errorf("%v", e)
		}
	}()
	r.all()
	return r.api, nil
}

// peek is the next token that is no comment. The `///` lines before it are kept in doc.
func (r *reader) peek() string {
	for ; r.at < len(r.tokens); r.at++ {
		token := r.text[r.tokens[r.at][0]:r.tokens[r.at][1]]
		if !strings.HasPrefix(token, "//") {
			return token
		}
		if strings.HasPrefix(token, "///") {
			r.doc = append(r.doc, strings.TrimSpace(token[3:]))
		} else {
			r.doc = nil
		}
	}
	return ""
}

func (r *reader) next() string {
	token := r.peek()
	r.at++
	return token
}

func (r *reader) taken() []string {
	doc := r.doc
	r.doc = nil
	return doc
}

func (r *reader) wrong(wanted string) {
	at := r.tokens[min(r.at, len(r.tokens))-1]
	panic(fmt.Sprintf("flint.wit, line %d: %s expected, not %q", 1+strings.Count(r.text[:at[0]], "\n"), wanted, r.text[at[0]:at[1]]))
}

func (r *reader) expect(what string) {
	if r.next() != what {
		r.wrong(fmt.Sprintf("%q", what))
	}
}

func (r *reader) given(what string) bool {
	if r.peek() != what {
		return false
	}
	r.at++
	return true
}

func (r *reader) name() string { return strings.TrimPrefix(r.next(), "%") }

func (r *reader) typ() *typ {
	word := r.name()
	if word == "_" {
		return nil
	}
	if !r.given("<") {
		if simple.MatchString(word) {
			return &typ{kind: word}
		}
		if other, ok := r.others[word]; ok {
			word = other
		}
		return &typ{kind: "named", name: typeName(word)}
	}
	t := &typ{kind: word}
	for !r.given(">") {
		t.of = append(t.of, r.typ())
		r.given(",")
	}
	for word == "result" && len(t.of) < 2 {
		t.of = append(t.of, nil)
	}
	return t
}

func (r *reader) signature(name string, doc []string) *function {
	f := &function{name: name, doc: doc}
	for _, line := range doc {
		if was, ok := strings.CutPrefix(line, "@was: "); ok {
			f.was = was
		}
	}
	r.expect("(")
	for !r.given(")") {
		p := &member{name: r.name()}
		r.expect(":")
		p.typ = r.typ()
		f.params = append(f.params, p)
		r.given(",")
	}
	if r.given("->") {
		f.result = r.typ()
	}
	return f
}

// members is what stands between { and }, one after another.
func (r *reader) members(kind string) (out []*member) {
	r.expect("{")
	for r.peek() != "}" {
		m := &member{doc: r.taken(), name: r.name()}
		if kind == "record" {
			r.expect(":")
			m.typ = r.typ()
		} else if r.given("(") {
			m.typ = r.typ()
			r.expect(")")
		}
		out = append(out, m)
		r.given(",")
	}
	r.expect("}")
	return out
}

func (r *reader) inside(functions *[]*function) {
	r.expect("{")
	for r.peek() != "}" {
		doc := r.taken()
		switch word := r.name(); word {
		// (Every type is known by its name everywhere.)
		case "use":
			last := ""
			for name := r.next(); name != ";"; name = r.next() {
				if name == "as" {
					r.others[r.peek()] = last
				}
				last = name
			}
		case "record", "variant", "enum", "flags":
			name := typeName(r.name())
			n := &named{kind: word, name: name, doc: doc, members: r.members(word)}
			r.api.types = append(r.api.types, n)
			r.api.byName[name] = n
		default:
			r.expect(":")
			r.expect("func")
			*functions = append(*functions, r.signature(word, doc))
			r.expect(";")
		}
	}
	r.expect("}")
}

func (r *reader) all() {
	r.expect("package")
	name := ""
	for word := r.next(); word != ";"; word = r.next() {
		name += word
	}
	r.api.version = name[strings.Index(name, "@")+1:]
	for r.peek() != "" {
		word, name := r.next(), r.name()
		if word == "world" {
			return
		}
		if word != "interface" {
			r.wrong("an interface or a world")
		}
		r.taken()
		clear(r.others)
		if name == "events" {
			r.inside(&r.api.events)
		} else {
			r.inside(&r.api.functions)
		}
	}
}

// given is the names of the types that plugins give the server: those of its functions' parameters and
// of what events answer.
func (a *api) given() map[string]bool {
	seen := map[string]bool{}
	var reach func(t *typ)
	reach = func(t *typ) {
		if t == nil {
			return
		}
		for _, of := range t.of {
			reach(of)
		}
		if t.is("named") && !seen[t.name] {
			seen[t.name] = true
			for _, m := range a.named(t).members {
				reach(m.typ)
			}
		}
	}
	reach(&typ{kind: "named", name: "content"})
	reach(&typ{kind: "named", name: "plugin-info"})
	for _, f := range a.functions {
		for _, p := range f.params {
			reach(p.typ)
		}
	}
	for _, e := range a.events {
		reach(e.result)
	}
	return seen
}

// bare is flint.wit without its comments, which goes into the plugin: by it Flint knows for which API
// the plugin was built.
func bare(text string) string {
	var out strings.Builder
	for line := range strings.Lines(text) {
		line, _, _ = strings.Cut(line, "//")
		if line = strings.TrimSpace(line); line != "" {
			out.WriteString(line)
			out.WriteByte('\n')
		}
	}
	return out.String()
}
