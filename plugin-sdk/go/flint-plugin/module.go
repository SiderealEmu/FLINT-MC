package main

import (
	"bytes"
	"errors"
	"fmt"
	"strings"
)

// What is changed in the WebAssembly module that Go makes: sections are added, and a few functions
// that have to do with memory (see `fit`).

// uleb is a number as WebAssembly writes it.
func uleb(n int) (out []byte) {
	for n >= 0x80 {
		out = append(out, byte(n)|0x80)
		n >>= 7
	}
	return append(out, byte(n))
}

func sleb(n int) (out []byte) {
	for n < -0x40 || n > 0x3f {
		out = append(out, byte(n)|0x80)
		n >>= 7
	}
	return append(out, byte(n)&0x7f)
}

func sized(data []byte) []byte { return append(uleb(len(data)), data...) }

// section adds a section of a plugin's own.
func section(module []byte, name string, data []byte) []byte {
	return append(append(module, 0), sized(append(sized([]byte(name)), data...))...)
}

// cursor reads what a module is made of.
type cursor struct {
	data []byte
	at   int
}

func (c *cursor) byte() byte {
	c.at++
	return c.data[c.at-1]
}

func (c *cursor) number() (n int) {
	for shift := 0; ; shift += 7 {
		b := c.byte()
		n |= int(b&0x7f) << shift
		if b < 0x80 {
			return n
		}
	}
}

func (c *cursor) signed() (n int) {
	for shift := 0; ; {
		b := c.byte()
		n |= int(b&0x7f) << shift
		shift += 7
		if b < 0x80 {
			if b&0x40 != 0 {
				n -= 1 << shift
			}
			return n
		}
	}
}

func (c *cursor) bytes(n int) []byte {
	c.at += n
	return c.data[c.at-n : c.at]
}

// The numbers of the sections.
const (
	ofTypes     = 1
	ofImports   = 2
	ofFunctions = 3
	ofGlobals   = 6
	ofExports   = 7
	ofCode      = 10
	ofData      = 11
)

// Where things are in `shared` of the SDK (memory.go), counted from behind what it begins with.
const (
	begins      = "flint: here is the shared room.."
	ends        = "flint: the shared room ends here"
	usedAt      = 0
	busyAt      = 4
	clockAt     = 8
	cameAt      = 16
	cameSize    = 64 << 10
	adapterAt   = cameAt + cameSize
	adapterSize = 2<<16 + 64
)

// A few of WebAssembly's instructions.
const (
	numI32, numI64 = 0x7f, 0x7e

	ifSo, end, giveBack, stop = "\x04\x40", "\x0b", "\x0f", "\x00"
	isZero, equal, atMost     = "\x45", "\x46", "\x4d"
	adds, subtracts, bothBits = "\x6a", "\x6b", "\x71"
	load, load64              = "\x28\x02\x00", "\x29\x03\x00"
	store, store64            = "\x36\x02\x00", "\x37\x03\x00"
)

func local(n int) string    { return "\x20" + string(uleb(n)) }
func setLocal(n int) string { return "\x21" + string(uleb(n)) }
func number(n int) string   { return "\x41" + string(sleb(n)) }
func call(n int) string     { return "\x10" + string(uleb(n)) }

// written is a function's body with some locals more, all i32.
func written(locals int, steps ...string) []byte {
	head := []byte{0}
	if locals > 0 {
		head = append(append([]byte{1}, uleb(locals)...), numI32)
	}
	return sized(append(append(head, strings.Join(steps, "")...), end...))
}

type part struct {
	id   byte
	data []byte
}

type parts []part

func (p parts) find(id byte) *part {
	for i := range p {
		if p[i].id == id {
			return &p[i]
		}
	}
	panic("a section is missing")
}

// add puts one more to the end of what a section lists, and says which one it is.
func (p parts) add(id byte, one []byte) int {
	of := p.find(id)
	c := &cursor{data: of.data}
	n := c.number()
	of.data = append(append(uleb(n+1), of.data[c.at:]...), one...)
	return n
}

// fit adds what Go's module needs to run in a component:
//
//   - `cabi_realloc`, by which the server gets memory for what it hands over: from the shared room, and
//     only for large things from Go, as nothing of Go's may call the server just then. (Go's memory may
//     want to know what time it is, so `clock_time_get` tells it what it said the last time.)
//   - `cabi_realloc_adapter`. Go's functions that read the clock or a file go through an adapter, which
//     needs 128 KB of the plugin's memory before Go itself has begun. Without this it would take new
//     memory at the end, which Go takes for its own.
func fit(module []byte) (out []byte, err error) {
	defer func() {
		if recover() != nil {
			out, err = nil, errors.New("the module that Go made cannot be read")
		}
	}()
	c := &cursor{data: module, at: 8}
	var all parts
	for c.at < len(module) {
		id := c.byte()
		all = append(all, part{id, c.bytes(c.number())})
	}
	room, err := roomAt(all.find(ofData).data)
	if err != nil {
		return nil, err
	}
	imported, clock := importedFunctions(all.find(ofImports).data)
	takesMemory := all.add(ofTypes, []byte{0x60, 4, numI32, numI32, numI32, numI32, 1, numI32})
	add := func(kind int, body []byte) int {
		all.add(ofCode, body)
		return imported + all.add(ofFunctions, uleb(kind))
	}

	// (old, its size, align, size) and `at`, which is where the next one can be: (used + align - 1) & -align
	next := func(used string) string {
		return used + local(2) + adds + number(1) + subtracts + number(0) + local(2) + subtracts + bothBits + setLocal(4)
	}
	upTo := local(4) + local(3) + adds

	export := all.find(ofExports)
	made := exchanged(export.data, "cabi_realloc", func(gos int) int {
		used := number(room + usedAt)
		return add(takesMemory, written(1,
			// if old size == 0 && size <= the room's {
			local(1), isZero, local(3), number(cameSize), atMost, bothBits, ifSo,
			next(used+load),
			// if there is as much left { used = at + size; return the room + at }
			upTo, number(cameSize), atMost, ifSo,
			used, upTo, store, number(room+cameAt), local(4), adds, giveBack, end, end,
			// busy = 1; at = Go's own (...); busy = 0; return at
			number(room+busyAt), number(1), store,
			local(0), local(1), local(2), local(3), call(gos), setLocal(4),
			number(room+busyAt), number(0), store, local(4)))
	})
	export.data = made

	taken := all.add(ofGlobals, []byte(string([]byte{numI32, 1})+number(room+adapterAt)+end))
	getTaken, setTaken := "\x23"+string(uleb(taken)), "\x24"+string(uleb(taken))
	adapters := add(takesMemory, written(1,
		// taken = at + size; if it is not within the room { stop }; return at
		next(getTaken), upTo, setTaken,
		getTaken, number(room+adapterAt+adapterSize), atMost, isZero, ifSo, stop, end, local(4)))
	all.add(ofExports, append(append(sized([]byte("cabi_realloc_adapter")), 0), uleb(adapters)...))

	if clock >= 0 {
		// (which clock, how exactly, where to)
		tellsTime := all.add(ofTypes, []byte{0x60, 3, numI32, numI64, numI32, 1, numI32})
		last := number(room + clockAt)
		careful := add(tellsTime, written(1,
			// if busy { *to = the last time; return 0 }
			number(room+busyAt), load, ifSo, local(2), last, load64, store64, number(0), giveBack, end,
			local(0), local(1), local(2), call(clock), setLocal(3),
			// if it is the one that never goes back { the last time = *to }
			local(0), number(1), equal, ifSo, last, local(2), load64, store64, end, local(3)))
		if err := callInstead(all.find(ofCode), clock, careful-imported, careful); err != nil {
			return nil, err
		}
	}

	out = append(out, module[:8]...)
	for _, p := range all {
		out = append(append(out, p.id), sized(p.data)...)
	}
	return out, nil
}

// exchanged is a list of exports in which another function has this name.
func exchanged(exports []byte, name string, by func(old int) int) []byte {
	c := &cursor{data: exports}
	out := uleb(c.number())
	for c.at < len(exports) {
		from := c.at
		is := string(c.bytes(c.number())) == name
		c.byte()
		upTo := c.at
		which := c.number()
		if is {
			which = by(which)
		}
		out = append(append(out, exports[from:upTo]...), uleb(which)...)
	}
	return out
}

// callInstead has the one small function that calls an imported one (Go makes one for each) call
// another. Those from `but` on are not looked at.
func callInstead(code *part, imported, but, other int) error {
	c := &cursor{data: code.data}
	n := c.number()
	out := uleb(n)
	found := 0
	for i := range n {
		body := c.bytes(c.number())
		if i < but && len(body) < 200 && strings.Count(string(body), load[:2]+"\x18"+call(imported)) == 1 {
			body = []byte(strings.Replace(string(body), load[:2]+"\x18"+call(imported), load[:2]+"\x18"+call(other), 1))
			found++
		}
		out = append(append(out, uleb(len(body))...), body...)
	}
	if found != 1 {
		return errors.New("this version of Go tells the time in a way that the SDK does not know yet. A newer Flint may have a newer SDK: `flint --new-plugin <this folder>`")
	}
	code.data = out
	return nil
}

// roomAt is the address of the shared room, behind what it begins with.
func roomAt(data []byte) (int, error) {
	c := &cursor{data: data}
	var first, last []int
	for range c.number() {
		if c.number() != 0 || c.byte() != 0x41 {
			panic("a kind of data that Go does not make")
		}
		from := c.signed()
		c.byte()
		inside := c.bytes(c.number())
		find := func(mark string, all []int) []int {
			for i := 0; ; i++ {
				next := bytes.Index(inside[i:], []byte(mark))
				if next < 0 {
					return all
				}
				i += next
				all = append(all, from+i)
			}
		}
		first, last = find(begins, first), find(ends, last)
	}
	if len(first)+len(last) == 0 {
		return 0, errors.New("the plugin does not use the SDK's package flint")
	}
	// Anywhere else it would be written over what is the plugin's own.
	if len(first) != 1 || len(last) != 1 || last[0]-first[0] != len(begins)+adapterAt+adapterSize {
		return 0, fmt.Errorf("the SDK's shared room is not where it should be: it begins at %v and ends at %v", first, last)
	}
	return first[0] + len(begins), nil
}

// importedFunctions is how many there are, and which one tells the time (or -1).
func importedFunctions(data []byte) (functions, clock int) {
	c := &cursor{data: data}
	clock = -1
	for range c.number() {
		c.bytes(c.number())
		if string(c.bytes(c.number())) == "clock_time_get" {
			clock = functions
		}
		if c.byte() != 0 {
			panic("something is imported that is no function")
		}
		c.number()
		functions++
	}
	return functions, clock
}
