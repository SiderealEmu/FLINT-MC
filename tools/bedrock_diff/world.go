package main

import (
	"bytes"
	"encoding/binary"
	"fmt"
	"math"
	"slices"
	"strings"

	"github.com/cespare/xxhash/v2"
	"github.com/sandertv/gophertunnel/minecraft/nbt"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// World is the client's copy of the blocks around it, filled from LevelChunk, SubChunk and
// UpdateBlock. Chunk payloads are decoded strictly (gophertunnel leaves them as raw bytes):
// any problem is kept in Problems.
type World struct {
	subs map[[3]int32]*[4096]uint32 // by sub chunk position (x, y, z); nil = all air
	// The second block layer of each sub chunk (the water of waterlogged blocks, kelp and
	// the like); no entry = nothing in it.
	extra  map[[3]int32]*[4096]uint32
	chunks map[[2]int32]bool
	// The middle of what the client is shown and how far that goes, in chunks.
	middle [2]int32
	around int32
	// What the server told of blocks with data of their own, by position. What was told of a
	// block that is gone stays.
	Actors  map[[3]int32]map[string]any
	biomes  map[[2]int32]uint64 // what the biomes of each chunk hash to
	pending map[[2]int32]int    // sub chunks asked for and not yet answered, per chunk
	// Sub chunks still to ask the server for (servers that send chunks without blocks).
	want     []wanted
	Problems []string
	// Counts for the report.
	LevelChunks, SubChunkReplies, Requested int
	BlockEntities                           int
	// The land the player's device keeps (nil: none), and what waits for parts it lacks.
	keep    *Keep
	landing []*landing
}

type wanted struct {
	dim int32
	pos protocol.SubChunkPos
}

// requests builds the SubChunkRequests for everything not asked for yet, the way the game
// does: positions relative to the sub chunk the player is in, many per packet.
func (w *World) requests(px, py, pz int) []packet.Packet {
	if len(w.want) == 0 {
		return nil
	}
	base := protocol.SubChunkPos{int32(px >> 4), int32(py >> 4), int32(pz >> 4)}
	var out []packet.Packet
	var cur *packet.SubChunkRequest
	var later []wanted
	for _, q := range w.want {
		dx, dy, dz := q.pos[0]-base[0], q.pos[1]-base[1], q.pos[2]-base[2]
		if dx < -127 || dx > 127 || dy < -127 || dy > 127 || dz < -127 || dz > 127 {
			later = append(later, q)
			continue
		}
		if cur == nil || cur.Dimension != q.dim || len(cur.Offsets) >= 256 {
			cur = &packet.SubChunkRequest{Dimension: q.dim, Position: base}
			out = append(out, cur)
		}
		cur.Offsets = append(cur.Offsets, protocol.SubChunkOffset{int8(dx), int8(dy), int8(dz)})
	}
	w.want = later
	return out
}

var knownBlocks = map[uint32]string{}

func init() {
	for _, n := range []string{"air", "grass_block", "dirt", "stone", "cobblestone", "oak_planks", "glass", "sand"} {
		knownBlocks[blockHash("minecraft:"+n)] = n
	}
}

// Column describes the blocks from y0 to y1 at x, z, for messages.
func (w *World) Column(x, z, y0, y1 int) string {
	var parts []string
	for y := y0; y <= y1; y++ {
		id := w.Block(x, y, z)
		name, ok := knownBlocks[id]
		if !ok {
			name = fmt.Sprintf("#%d", int32(id))
		}
		parts = append(parts, fmt.Sprintf("%d:%s", y, name))
	}
	return strings.Join(parts, " ")
}

func NewWorld() *World {
	return &World{subs: map[[3]int32]*[4096]uint32{}, extra: map[[3]int32]*[4096]uint32{}, chunks: map[[2]int32]bool{}, pending: map[[2]int32]int{}, biomes: map[[2]int32]uint64{}, Actors: map[[3]int32]map[string]any{}}
}

var airHash = blockHash("minecraft:air")

// blockHash is the network id of a block without states (FNV-1a of its little-endian NBT).
func blockHash(name string) uint32 {
	var d []byte
	str := func(s string) {
		d = binary.LittleEndian.AppendUint16(d, uint16(len(s)))
		d = append(d, s...)
	}
	d = append(d, 10, 0, 0, 8)
	str("name")
	str(name)
	d = append(d, 10)
	str("states")
	d = append(d, 0, 0)
	h := uint32(0x811c9dc5)
	for _, b := range d {
		h ^= uint32(b)
		h *= 0x01000193
	}
	return h
}

func (w *World) problem(format string, a ...any) {
	if len(w.Problems) < 50 {
		w.Problems = append(w.Problems, fmt.Sprintf(format, a...))
	}
}

// Loaded reports whether the chunk holding block column x, z has arrived.
func (w *World) Loaded(x, z int) bool {
	return w.chunks[[2]int32{int32(x >> 4), int32(z >> 4)}]
}

// Block returns the network id of the block at x, y, z (air where nothing is loaded).
func (w *World) Block(x, y, z int) uint32 {
	s, ok := w.subs[[3]int32{int32(x >> 4), int32(y >> 4), int32(z >> 4)}]
	if !ok || s == nil {
		return airHash
	}
	return s[(x&15)<<8|(z&15)<<4|(y&15)]
}

// Extra returns the network id of what the second block layer holds at x, y, z: the water
// of a waterlogged block, of kelp and the like, or air.
func (w *World) Extra(x, y, z int) uint32 {
	s := w.extra[[3]int32{int32(x >> 4), int32(y >> 4), int32(z >> 4)}]
	if s == nil {
		return airHash
	}
	return s[(x&15)<<8|(z&15)<<4|(y&15)]
}

// Set changes one block.
func (w *World) Set(x, y, z int, id uint32) {
	w.set(w.subs, x, y, z, id)
}

// SetExtra changes what the second block layer holds in one spot.
func (w *World) SetExtra(x, y, z int, id uint32) {
	w.set(w.extra, x, y, z, id)
}

func (w *World) set(layer map[[3]int32]*[4096]uint32, x, y, z int, id uint32) {
	k := [3]int32{int32(x >> 4), int32(y >> 4), int32(z >> 4)}
	s := layer[k]
	if s == nil {
		s = new([4096]uint32)
		for i := range s {
			s[i] = airHash
		}
		layer[k] = s
	}
	s[(x&15)<<8|(z&15)<<4|(y&15)] = id
}

// store keeps the two layers of a sub chunk that arrived.
func (w *World) store(pos [3]int32, blocks, extra *[4096]uint32) {
	w.subs[pos] = blocks
	if extra == nil {
		delete(w.extra, pos)
	} else {
		w.extra[pos] = extra
	}
}

// Solid reports whether the block stops the player. Everything but air and water does in the
// flat test worlds the scenarios run in.
func (w *World) Solid(x, y, z int) bool {
	b := w.Block(x, y, z)
	return b != airHash && !waterHashes[b]
}

// dimension height in sub chunks and lowest sub chunk.
func dimRange(dim int32) (minSub, count int32) {
	switch dim {
	case 1:
		return 0, 8
	case 2:
		return 0, 16
	}
	return -4, 24
}

func (w *World) onLevelChunk(c *Client, pk *packet.LevelChunk) {
	w.LevelChunks++
	cx, cz := pk.Position[0], pk.Position[1]
	minSub, height := dimRange(pk.Dimension)
	if pk.CacheEnabled {
		if w.keep == nil {
			w.problem("LevelChunk %d,%d uses the blob cache although the client did not enable it", cx, cz)
			return
		}
		w.named(c, &landing{chunk: pk, cols: map[[2]int32]bool{{cx, cz}: true}}, pk.BlobHashes)
		return
	}
	buf := bytes.NewBuffer(pk.RawPayload)
	requested := 0
	if limit, requestMode := pk.SubChunkLimit.Value(); requestMode {
		// Sub chunks are fetched with SubChunkRequest; the payload holds biomes only.
		n := int32(limit)
		if n <= 0 || n > height {
			n = height
		}
		for i := int32(0); i < n; i++ {
			w.want = append(w.want, wanted{pk.Dimension, protocol.SubChunkPos{cx, minSub + i, cz}})
		}
		w.Requested += int(n)
		requested = int(n)
	} else {
		// A chunk that comes as a whole takes the place of what was there or was to come.
		for y := minSub; y < minSub+height; y++ {
			delete(w.subs, [3]int32{cx, y, cz})
			delete(w.extra, [3]int32{cx, y, cz})
		}
		w.landing = slices.DeleteFunc(w.landing, func(l *landing) bool { return l.chunk != nil && l.chunk.Position == pk.Position })
		for i := uint32(0); i < pk.SubChunkCount; i++ {
			blocks, extra, y, err := decodeSubChunk(buf, minSub+int32(i))
			if err != nil {
				w.problem("LevelChunk %d,%d sub chunk %d: %v", cx, cz, i, err)
				return
			}
			w.store([3]int32{cx, y, cz}, blocks, extra)
		}
	}
	// 3D biomes: one paletted storage per sub chunk of the dimension.
	biomes := buf.Bytes()
	stores := make([]*[4096]uint32, height)
	for i := range stores {
		var err error
		if stores[i], err = decodePaletted(buf, i > 0); err != nil {
			w.problem("LevelChunk %d,%d biome storage %d: %v", cx, cz, i, err)
			return
		}
	}
	if Borders != nil {
		Borders(cx, cz, max(requested, int(pk.SubChunkCount)), stores)
	}
	w.biomes[[2]int32{cx, cz}] = xxhash.Sum64(biomes[:len(biomes)-buf.Len()])
	border, err := buf.ReadByte()
	if err != nil {
		w.problem("LevelChunk %d,%d: payload ends before the border block count", cx, cz)
		return
	}
	if border != 0 {
		w.problem("LevelChunk %d,%d: %d border blocks (Education Edition only)", cx, cz, border)
		return
	}
	w.blockEntities(buf, fmt.Sprintf("LevelChunk %d,%d", cx, cz))
	if requested > 0 {
		w.pending[[2]int32{cx, cz}] = requested
		delete(w.chunks, [2]int32{cx, cz})
	} else {
		w.chunks[[2]int32{cx, cz}] = true
	}
}

// setActor keeps a block's own data (a sign's text, a chest's other half).
func (w *World) setActor(m map[string]any) {
	x, ok1 := m["x"].(int32)
	y, ok2 := m["y"].(int32)
	z, ok3 := m["z"].(int32)
	if ok1 && ok2 && ok3 {
		w.Actors[[3]int32{x, y, z}] = m
	}
}

func (w *World) blockEntities(buf *bytes.Buffer, what string) {
	for buf.Len() > 0 {
		var m map[string]any
		before := buf.Len()
		if err := nbt.NewDecoderWithEncoding(buf, nbt.NetworkLittleEndian).Decode(&m); err != nil {
			w.problem("%s: %d trailing bytes are not block entity NBT: %v", what, before, err)
			return
		}
		if _, ok := m["id"].(string); !ok {
			w.problem("%s: block entity without an id: %v", what, m)
		}
		w.BlockEntities++
		w.setActor(m)
	}
}

func (w *World) onSubChunk(c *Client, pk *packet.SubChunk) {
	if pk.CacheEnabled {
		if w.keep == nil {
			w.problem("SubChunk uses the blob cache although the client did not enable it")
			return
		}
		l := &landing{subs: pk, cols: map[[2]int32]bool{}}
		var hashes []uint64
		for _, e := range pk.SubChunkEntries {
			if h, ok := e.BlobHash.Value(); ok && h != 0 {
				hashes = append(hashes, h)
				l.cols[[2]int32{pk.Position[0] + int32(e.Offset[0]), pk.Position[2] + int32(e.Offset[2])}] = true
			}
		}
		w.named(c, l, hashes)
		return
	}
	for _, e := range pk.SubChunkEntries {
		w.SubChunkReplies++
		pos := [3]int32{pk.Position[0] + int32(e.Offset[0]), pk.Position[1] + int32(e.Offset[1]), pk.Position[2] + int32(e.Offset[2])}
		col := [2]int32{pos[0], pos[2]}
		if n, ok := w.pending[col]; ok {
			if n <= 1 {
				delete(w.pending, col)
				w.chunks[col] = true
			} else {
				w.pending[col] = n - 1
			}
		}
		switch e.Result {
		case protocol.SubChunkResultSuccessAllAir:
			w.store(pos, nil, nil)
		case protocol.SubChunkResultSuccess:
			raw, _ := e.RawPayload.Value()
			buf := bytes.NewBuffer(raw)
			blocks, extra, _, err := decodeSubChunk(buf, pos[1])
			if err != nil {
				w.problem("SubChunk %v: %v", pos, err)
				continue
			}
			w.store(pos, blocks, extra)
			w.blockEntities(buf, fmt.Sprintf("SubChunk %v", pos))
		default:
			w.problem("SubChunk %v: result %d", pos, e.Result)
		}
	}
}

// decodeSubChunk reads one sub chunk in network form and returns its two block layers (the
// second is nil when the sub chunk has only one).
func decodeSubChunk(buf *bytes.Buffer, wantY int32) (first, second *[4096]uint32, y int32, err error) {
	fail := func(format string, a ...any) (*[4096]uint32, *[4096]uint32, int32, error) {
		return nil, nil, 0, fmt.Errorf(format, a...)
	}
	ver, err := buf.ReadByte()
	if err != nil {
		return fail("missing")
	}
	y = wantY
	var layers byte
	switch ver {
	case 1:
		layers = 1
	case 8, 9:
		if layers, err = buf.ReadByte(); err != nil {
			return fail("missing layer count")
		}
		if ver == 9 {
			b, err := buf.ReadByte()
			if err != nil {
				return fail("missing y index")
			}
			y = int32(int8(b))
			if y != wantY {
				return fail("y index %d, expected %d", y, wantY)
			}
		}
	default:
		return fail("unknown sub chunk version %d", ver)
	}
	if layers > 2 {
		return fail("%d block layers", layers)
	}
	for l := byte(0); l < layers; l++ {
		s, err := decodePaletted(buf, false)
		if err != nil {
			return fail("layer %d: %v", l, err)
		}
		if l == 0 {
			first = s
		} else {
			second = s
		}
	}
	if first == nil {
		first = new([4096]uint32)
		for i := range first {
			first[i] = airHash
		}
	}
	return first, second, y, nil
}

// decodePaletted reads a paletted storage in network form (palette entries are varints).
// copyOK allows the "same as the storage before" marker used by biome storages.
func decodePaletted(buf *bytes.Buffer, copyOK bool) (*[4096]uint32, error) {
	h, err := buf.ReadByte()
	if err != nil {
		return nil, fmt.Errorf("missing header")
	}
	if h == 0xff {
		if !copyOK {
			return nil, fmt.Errorf("copy-previous marker where none is allowed")
		}
		return nil, nil
	}
	if h&1 == 0 {
		return nil, fmt.Errorf("storage header %#x is the disk format (network flag not set)", h)
	}
	bits := int(h >> 1)
	out := new([4096]uint32)
	var idx [4096]uint32
	switch bits {
	case 0:
	case 1, 2, 3, 4, 5, 6, 8, 16:
		per := 32 / bits
		words := int(math.Ceil(4096 / float64(per)))
		if buf.Len() < words*4 {
			return nil, fmt.Errorf("%d bits per entry needs %d bytes, %d left", bits, words*4, buf.Len())
		}
		mask := uint32(1)<<bits - 1
		for wi := 0; wi < words; wi++ {
			word := binary.LittleEndian.Uint32(buf.Next(4))
			for j := 0; j < per && wi*per+j < 4096; j++ {
				idx[wi*per+j] = word >> (j * bits) & mask
			}
		}
	default:
		return nil, fmt.Errorf("%d bits per entry is not a valid palette size", bits)
	}
	size := int32(1)
	if bits != 0 {
		if size, err = varint32(buf); err != nil {
			return nil, fmt.Errorf("missing palette size")
		}
		if size <= 0 || size > 4096 {
			return nil, fmt.Errorf("palette size %d", size)
		}
	}
	pal := make([]uint32, size)
	for i := range pal {
		v, err := varint32(buf)
		if err != nil {
			return nil, fmt.Errorf("palette ends early (entry %d of %d)", i, size)
		}
		pal[i] = uint32(v)
	}
	for i, v := range idx {
		if int(v) >= len(pal) {
			return nil, fmt.Errorf("index %d outside the %d-entry palette", v, len(pal))
		}
		out[i] = pal[v]
	}
	return out, nil
}

func varint32(buf *bytes.Buffer) (int32, error) {
	var v uint32
	for i := uint(0); i < 35; i += 7 {
		b, err := buf.ReadByte()
		if err != nil {
			return 0, err
		}
		v |= uint32(b&0x7f) << i
		if b&0x80 == 0 {
			return int32(v>>1) ^ -int32(v&1), nil
		}
	}
	return 0, fmt.Errorf("varint too long")
}
