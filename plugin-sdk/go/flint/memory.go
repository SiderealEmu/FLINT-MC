package flint

import (
	"fmt"
	"reflect"
	"runtime"
	"slices"
	"strings"
	"unsafe"
)

// How values go between Go and the server: in the plugin's memory, as WebAssembly components lay them
// out there. Go's collector moves nothing, so an address stays what it is as long as something in Go
// points there; that is what the lists called `held` are for.

// shared is memory that `flint-plugin/module.go` knows the parts of. It finds it by the numbers at both
// ends. (Not by texts: of those Go keeps a copy elsewhere.)
var shared = struct {
	begins [4]uint64
	// How much of `came` is taken.
	used uint32
	// Not 0 while Go gets memory for the server, and what the clock said last (for the tool's functions).
	busy  uint32
	clock uint64
	// Where the server puts texts and lists, as long as they are not large.
	came [64 << 10]byte
	// What the functions of WASI that Go's library calls (the clock, files) need for themselves, before
	// Go has begun.
	adapter [2<<16 + 64]byte
	ends    [4]uint64
}{
	begins: [4]uint64{0x68203a746e696c66, 0x7420736920657265, 0x6572616873206568, 0x2e2e6d6f6f722064},
	ends:   [4]uint64{0x74203a746e696c66, 0x6572616873206568, 0x65206d6f6f722064, 0x657265682073646e},
}

func pointer(at uint32) unsafe.Pointer {
	address := uintptr(at)
	return *(*unsafe.Pointer)(unsafe.Pointer(&address))
}

func addressOf[T any](of *T) uint32 { return uint32(uintptr(unsafe.Pointer(of))) }

func get[T any](at uint32) T { return *(*T)(pointer(at)) }

func put[T any](at uint32, value T) { *(*T)(pointer(at)) = value }

func bit(yes bool) uint8 {
	if yes {
		return 1
	}
	return 0
}

// as is a value of which only the name of its type is another: numbers of entities as an ID.
func as[To, From any](value From) To { return *(*To)(unsafe.Pointer(&value)) }

// ----- what comes from the server -----

// Large things that the server has got memory for and nobody has taken over, and how many calls
// go on whose values are being made.
var (
	large [][]uint64
	going int
)

// Pinned, a goroutine goes on without a break: Go's collector does not begin, nor another goroutine.
//
//go:linkname pin runtime.procPin
func pin() int

//go:linkname unpin runtime.procUnpin
func unpin()

// realloc is asked when `shared.came` has no room (see `fit` in flint-plugin/module.go).
//
//go:wasmexport cabi_realloc
func realloc(old, oldSize, align, size uint32) uint32 {
	pin()
	room := make([]uint64, (size+7)/8+1)
	if oldSize > 0 {
		copy(unsafe.Slice((*byte)(unsafe.Pointer(&room[0])), size), unsafe.Slice((*byte)(pointer(old)), oldSize))
	}
	large = append(large, room)
	unpin()
	return addressOf(&room[0])
}

// parcel is what came with one call.
type parcel struct {
	from, to uint32
	large    [][]uint64
}

// coming is said before a call that brings texts or lists.
func coming() (from uint32) {
	going++
	return shared.used
}

// received takes over what came since then, until Go's values are made of it.
func received(from uint32) parcel {
	got := parcel{from, shared.used, large}
	large = nil
	return got
}

// done gives the room back. (Another goroutine may have got something in the meantime.)
func done(got parcel) {
	runtime.KeepAlive(got.large)
	going--
	if shared.used == got.to {
		shared.used = got.from
	}
}

// told is `received` for an event, which nobody has said is coming.
func told() parcel {
	going++
	return received(0)
}

// toldAll gives the room of an event back, and what others may have left behind.
func toldAll(got parcel) {
	runtime.KeepAlive(got.large)
	going--
	if going == 0 {
		shared.used = 0
	}
}

func lent(at uint32) bool { return at-addressOf(&shared.came[0]) < uint32(len(shared.came)) }

func loadText(at, length uint32) string {
	if length == 0 {
		return ""
	}
	text := unsafe.String((*byte)(pointer(at)), length)
	if lent(at) {
		return strings.Clone(text)
	}
	return text
}

func loadSlice[T any](at, length uint32) []T {
	if length == 0 {
		return []T{}
	}
	list := unsafe.Slice((*T)(pointer(at)), length)
	if lent(at) {
		return append(make([]T, 0, length), list...)
	}
	return list
}

// ----- what goes to the server -----

// memory is room for what one call hands over.
type memory struct {
	block []uint64
	used  uint32
	held  []unsafe.Pointer
}

const blockSize = 8 << 10

var (
	free []*memory
	// (What an event answers is read before the next one comes.)
	answers = newMemory()
)

func newMemory() *memory { return &memory{block: make([]uint64, blockSize/8)} }

func begin() *memory {
	if n := len(free); n > 0 {
		m := free[n-1]
		free = free[:n-1]
		return m
	}
	return newMemory()
}

func (m *memory) end() {
	m.reset()
	free = append(free, m)
}

func (m *memory) reset() {
	clear(m.held)
	m.held, m.used = m.held[:0], 0
	if cap(m.held) > 1024 {
		m.held = nil
	}
}

func answering() *memory {
	answers.reset()
	return answers
}

// room is so many bytes. They need not be 0: whatever the server may read is written.
func (m *memory) room(size, align uint32) uint32 {
	at := (m.used + align - 1) &^ (align - 1)
	if at+size <= blockSize {
		m.used = at + size
		return addressOf(&m.block[0]) + at
	}
	own := make([]uint64, (size+7)/8+1)
	m.held = append(m.held, unsafe.Pointer(&own[0]))
	return addressOf(&own[0])
}

func (m *memory) text(value string) (at, length uint32) {
	if value == "" {
		return 1, 0
	}
	data := unsafe.StringData(value)
	m.held = append(m.held, unsafe.Pointer(data))
	return addressOf(data), uint32(len(value))
}

func (m *memory) putText(at uint32, value string) {
	from, length := m.text(value)
	put(at, from)
	put(at+4, length)
}

// placeSlice hands over a list of numbers, which lie in memory as the server reads them.
func placeSlice[T any](m *memory, value []T) (at, length uint32) {
	if len(value) == 0 {
		return 8, 0
	}
	data := unsafe.SliceData(value)
	m.held = append(m.held, unsafe.Pointer(data))
	return addressOf(data), uint32(len(value))
}

func putSlice[T any](m *memory, at uint32, value []T) {
	from, length := placeSlice(m, value)
	put(at, from)
	put(at+4, length)
}

func unknown(what string, value any) {
	if value == nil {
		panic("flint: a " + what + " is missing")
	}
	panic(fmt.Sprintf("flint: a %T is no %s", value, what))
}

// ----- values -----

// ID is the number of a player or another entity, as long as it is loaded.
type ID int32

// Being is a player or another entity: a Player, an Entity, or the ID of one.
type Being interface{ EntityID() ID }

// EntityID is the number itself.
func (id ID) EntityID() ID { return id }

func numberOf(of Being) *int32 {
	if of == nil {
		return nil
	}
	if v := reflect.ValueOf(of); v.Kind() == reflect.Pointer && v.IsNil() {
		return nil
	}
	return Some(int32(of.EntityID()))
}

// Beings is several players or other entities, for calls that take any number of them:
// `flint.PlaySound(sound, at, 1, 1, flint.Beings(near)...)`. Of an empty list it is nobody, not everybody.
func Beings[B Being](of []B) []Being {
	out := make([]Being, 0, len(of))
	for _, one := range of {
		out = append(out, one)
	}
	return out
}

func numbersOf(of []Being) []int32 {
	if of == nil {
		return nil
	}
	out := make([]int32, 0, len(of))
	for _, one := range of {
		if n := numberOf(one); n != nil {
			out = append(out, *n)
		}
	}
	// (A `nil` in its place is everybody, as it always was.)
	if len(of) > 0 && len(out) == 0 {
		return nil
	}
	return out
}

// Some is a pointer to a value, for what can be left out: `item.Name = flint.Some("§cRuby")`.
func Some[T any](value T) *T { return &value }

// Pair is two values that belong together.
type Pair[A, B any] struct {
	First  A
	Second B
}

// Triple is three values that belong together.
type Triple[A, B, C any] struct {
	First  A
	Second B
	Third  C
}

// Result is what came of something, or why nothing did.
type Result[T any] struct {
	Value T
	Err   error
}

// Error is the message.
func (e ServerError) Error() string { return e.Message }

// Is lets errors.Is ask for a kind: `errors.Is(err, flint.ErrorKindGone)`.
func (e ServerError) Is(target error) bool {
	kind, ok := target.(ErrorKind)
	return ok && kind == e.Kind
}

// Error is the name of the kind.
func (v ErrorKind) Error() string { return v.String() }

// Refused is an error of the plugin's own, told as the server tells its own.
func Refused(message string) error { return ServerError{Kind: ErrorKindOther, Message: message} }

func changed[T any](made T, set []func(*T)) T {
	for _, change := range set {
		change(&made)
	}
	return made
}

func word(words []string, i int) string {
	if i < len(words) {
		return words[i]
	}
	return fmt.Sprint(i)
}

func flagWords(words []string, flags uint32) string {
	var out []string
	for i, w := range words {
		if flags&(1<<i) != 0 {
			out = append(out, w)
		}
	}
	return fmt.Sprint(slices.Clip(out))
}
