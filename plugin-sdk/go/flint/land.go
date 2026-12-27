package flint

import (
	"fmt"
	"iter"
	"math"
	"slices"
)

// What a plugin makes land with: a chunk to put blocks into, smooth random numbers for hills, and dice
// that fall the same way each time. (The SDKs for the other languages have the same, and make the same
// land of the same seed.)

const landAir = "minecraft:air"

// LandChunk is a chunk of a world whose land the plugin makes ([OnMakeChunk]). Blocks go by their place
// in the world; what lies in another chunk is left out, so a tower at the edge can be built by each of
// the chunks it stands in, whole.
type LandChunk struct {
	WantedChunk
	palette  []string
	places   map[string]uint16
	blocks   []uint16
	contents []Pair[uint32, string]
	biomes   []uint8
	dressed  bool
}

var makesLand func(chunk *LandChunk) error

// OnMakeChunk says how a chunk of a world is made whose land is this plugin's (a [NewWorld] whose
// ground is an [OwnLand]). Say it in an `init`: this is not the plugin that was enabled but one of
// several fresh copies of it, on other cores, which are asked for one chunk after another in any order.
// So a chunk has to come from what is in it (its place, the seed, the name of the land) alone, and be the
// same whenever it is made; a copy may keep in memory what it needs for all of them. There is no game
// to ask or to change anything in, as in a job.
//
// Chunks are made once and saved. One that fails, or takes longer than ten seconds, is empty for now and
// not saved, and made after all another time. After 16 failures in a row the plugin is not asked again
// until it is loaded anew.
func OnMakeChunk(do func(chunk *LandChunk) error) { makesLand = do }

func innerMakeChunk(wanted WantedChunk) (outcome ChunkOutcome) {
	if makesLand == nil {
		return ChunkOutcomeUnhandled
	}
	defer func() {
		if e := recover(); e != nil {
			outcome = ChunkOutcomeFailed(fmt.Sprint(e) + trace())
		}
	}()
	chunk := newLandChunk(wanted)
	if err := makesLand(chunk); err != nil {
		return ChunkOutcomeFailed(err.Error())
	}
	return chunk.made()
}

func newLandChunk(wanted WantedChunk) *LandChunk {
	return &LandChunk{WantedChunk: wanted, palette: []string{landAir}, places: map[string]uint16{landAir: 0, "air": 0}}
}

func (c *LandChunk) made() MadeChunk {
	return MadeChunk{Palette: c.palette, Blocks: c.blocks, Contents: c.contents, Biomes: c.biomes, Dressed: c.dressed}
}

// Columns are the x and z of all its 256 columns, in the world: `for x, z := range chunk.Columns()`.
func (c *LandChunk) Columns() iter.Seq2[int32, int32] {
	return func(yield func(int32, int32) bool) {
		for i := range int32(256) {
			if !yield(c.X*16+i&15, c.Z*16+i>>4) {
				return
			}
		}
	}
}

// Dice for this chunk, which fall the same way whenever it is made. Another `salt` for other things, so
// that one more tree does not move the treasure.
func (c *LandChunk) Dice(salt uint32) *Dice { return DiceAt(c.Seed, c.X, c.Z, salt) }

func (c *LandChunk) kind(block string) uint16 {
	kind, known := c.places[block]
	if !known {
		kind = uint16(len(c.palette))
		c.palette = append(c.palette, block)
		c.places[block] = kind
	}
	return kind
}

// place is where a block is in `blocks`, if it is in this chunk.
func (c *LandChunk) place(x, y, z int32) (at int, mine bool) {
	layer := y - c.MinY
	if x>>4 != c.X || z>>4 != c.Z || layer < 0 || layer >= int32(c.Height) {
		return 0, false
	}
	return int(layer)*256 + int(z&15)*16 + int(x&15), true
}

// upTo makes room for the blocks of so many layers.
func (c *LandChunk) upTo(layers int) {
	if c.blocks == nil {
		// (For all there can be at once: what grows bit by bit is copied each time.)
		c.blocks = make([]uint16, 0, int(c.Height)*256)
	}
	if layers*256 > len(c.blocks) {
		c.blocks = c.blocks[:layers*256]
	}
}

// Set puts a block somewhere in the world, as [SetBlock] takes it (`oak_stairs[facing=east]`,
// `gems:ruby_ore`). What is not in this chunk is left out.
func (c *LandChunk) Set(x, y, z int32, block string) {
	at, mine := c.place(x, y, z)
	if !mine {
		return
	}
	kind := c.kind(block)
	if kind != 0 {
		c.upTo(at/256 + 1)
	}
	if at < len(c.blocks) {
		c.blocks[at] = kind
	}
}

// Fill fills a column, from one y to another, both included: `chunk.Fill(x, z, chunk.MinY, 60, "stone")`.
func (c *LandChunk) Fill(x, z, from, to int32, block string) {
	low, high := max(min(from, to), c.MinY), min(max(from, to), c.MinY+int32(c.Height)-1)
	at, mine := c.place(x, low, z)
	if low > high || !mine {
		return
	}
	kind := c.kind(block)
	if kind != 0 {
		c.upTo(int(high-c.MinY) + 1)
	}
	for end := min(at+int(high-low)*256+1, len(c.blocks)); at < end; at += 256 {
		c.blocks[at] = kind
	}
}

// FillBox fills all from one corner to the other, both included.
func (c *LandChunk) FillBox(from, to [3]int32, block string) {
	span := func(i int, least, most int32) (int32, int32) {
		return max(min(from[i], to[i]), least), min(max(from[i], to[i]), most)
	}
	x0, x1 := span(0, c.X*16, c.X*16+15)
	y0, y1 := span(1, c.MinY, c.MinY+int32(c.Height)-1)
	z0, z1 := span(2, c.Z*16, c.Z*16+15)
	if x0 > x1 || y0 > y1 || z0 > z1 {
		return
	}
	kind := c.kind(block)
	if kind != 0 {
		c.upTo(int(y1-c.MinY) + 1)
	}
	for y := y0; y <= y1; y++ {
		for z := z0; z <= z1; z++ {
			at, _ := c.place(x0, y, z)
			for i := at; i <= at+int(x1-x0) && i < len(c.blocks); i++ {
				c.blocks[i] = kind
			}
		}
	}
}

// Get is what was put there, "" if that is in another chunk.
func (c *LandChunk) Get(x, y, z int32) string {
	at, mine := c.place(x, y, z)
	switch {
	case !mine:
		return ""
	case at >= len(c.blocks):
		return landAir
	}
	return c.palette[c.blocks[at]]
}

// Top is the highest block of a column that is not air. There may be none.
func (c *LandChunk) Top(x, z int32) (y int32, found bool) {
	at, mine := c.place(x, c.MinY, z)
	if !mine {
		return 0, false
	}
	for layer := len(c.blocks)/256 - 1; layer >= 0; layer-- {
		if c.blocks[layer*256+at] != 0 {
			return c.MinY + int32(layer), true
		}
	}
	return 0, false
}

// SetContents says what is in a block that was put there, or written on it, as `/data` shows it:
// `{LootTable: "minecraft:chests/simple_dungeon"}`.
func (c *LandChunk) SetContents(x, y, z int32, data string) {
	if at, mine := c.place(x, y, z); mine && at < len(c.blocks) {
		c.contents = append(c.contents, Pair[uint32, string]{uint32(at), data})
	}
}

// SetBiome says the biome of a column, by its place in the list the plugin gave with the world. (Each
// four by four columns have one: what is said last counts.)
func (c *LandChunk) SetBiome(x, z int32, biome uint8) {
	if _, mine := c.place(x, c.MinY, z); !mine {
		return
	}
	if c.biomes == nil {
		c.biomes = make([]uint8, 16)
	}
	for at := int(z&15>>2*4 + x&15>>2); at < len(c.biomes); at += 16 {
		c.biomes[at] = biome
	}
}

// SetBiomeAt says the biome at one height, as in a cave. (Each four by four by four blocks have one.)
func (c *LandChunk) SetBiomeAt(x, y, z int32, biome uint8) {
	if _, mine := c.place(x, y, z); !mine {
		return
	}
	if c.biomes == nil {
		c.biomes = make([]uint8, 16)
	}
	if len(c.biomes) == 16 {
		c.biomes = slices.Repeat(c.biomes, int(c.Height)/4)
	}
	c.biomes[(y-c.MinY)>>2*16+z&15>>2*4+x&15>>2] = biome
}

// Dress has the game put the ground on the `stone` that belongs to the biome: grass and earth, sand,
// snow, deepslate and bedrock far below. Everything that is not stone stays as it is.
func (c *LandChunk) Dress() { c.dressed = true }

// ----- numbers -----

// mix is the last step of a hash: every bit of `h` counts for all of what comes out.
func mix(h uint32) uint32 {
	h = (h ^ h>>16) * 0x85eb_ca6b
	h = (h ^ h>>13) * 0xc2b2_ae35
	return h ^ h>>16
}

// hash is a place and a seed as one number.
func hash(seed uint32, x, y, z int32) uint32 {
	return mix(seed ^ uint32(x)*0x8da6_b343 ^ uint32(y)*0xd816_3841 ^ uint32(z)*0xcb1a_b31f)
}

func fold(seed int64) uint32 { return uint32(seed) ^ mix(uint32(seed>>32)) }

// Noise is numbers between -1 and 1 that change smoothly from place to place, the same for the same seed:
// for hills, caves, and whatever else has no edges (Perlin's noise).
//
//	hills := flint.NewNoise(chunk.Seed, 4)
//	for x, z := range chunk.Columns() {
//		// Hills about 200 blocks wide and up to 40 high.
//		top := 70 + int32(hills.At(float64(x)/200, float64(z)/200)*40)
//		chunk.Fill(x, z, chunk.MinY, top, "stone")
//	}
type Noise struct {
	seeds []uint32
	// The cubes of the noise that were asked for last, sixteen for each octave. (Land is asked for block by
	// block, and hundreds of them lie in the same cube.)
	cubes []cube
}

// cube is one of the noise's, from one whole number to the next: where its eight corners point.
type cube struct {
	at [3]int32
	// How many corners are known: none, the four below, or all eight.
	known uint32
	// Four bits for each, by dy*4 + dz*2 + dx: which of `directions`.
	corners uint32
}

// The twelve directions from the middle of a cube to its edges, four of them twice.
var directions = [16][3]float64{
	{1, 1, 0}, {-1, 1, 0}, {1, -1, 0}, {-1, -1, 0}, {1, 0, 1}, {-1, 0, 1}, {1, 0, -1}, {-1, 0, -1},
	{0, 1, 1}, {0, -1, 1}, {0, 1, -1}, {0, -1, -1}, {1, 1, 0}, {0, -1, 1}, {-1, 1, 0}, {0, -1, -1},
}

// NewNoise makes one. `octaves` is how fine it gets: each next one is twice as fine as the one before
// and counts half as much. One is round hills, four or five are rough ones.
func NewNoise(seed int64, octaves int) Noise {
	first := fold(seed)
	seeds := make([]uint32, max(octaves, 1))
	for i := range seeds {
		seeds[i] = mix(first + uint32(i)*0x9e37_79b9)
	}
	return Noise{seeds, make([]cube, 16*len(seeds))}
}

// At is the number at a place on a plane. From one whole number to the next is about half a hill.
func (n Noise) At(x, z float64) float64 { return n.At3(x, 0, z) }

// At3 is the number at a place in space: caves are where it is near 0, or higher than something.
func (n Noise) At3(x, y, z float64) float64 {
	sum, most, weight, fine := 0.0, 0.0, 1.0, 1.0
	for i, seed := range n.seeds {
		sum += float64(weight * perlin((*[16]cube)(n.cubes[i*16:]), seed, x*fine, y*fine, z*fine))
		most += weight
		weight /= 2
		fine *= 2
	}
	return min(max(sum/most, -1), 1)
}

// (A product that is added to something is rounded first, with `float64`: else some machines would
// come to other numbers than the rest.)
func perlin(cubes *[16]cube, seed uint32, x, y, z float64) float64 {
	x0, y0, z0 := math.Floor(x), math.Floor(y), math.Floor(z)
	fx, fy, fz := x-x0, y-y0, z-z0
	at := [3]int32{int32(int64(x0)), int32(int64(y0)), int32(int64(z0))}
	// (On a plane there is nothing above to go towards.)
	known := uint32(8)
	if fy == 0 {
		known = 4
	}
	cube := &cubes[(at[0]+at[1]*2)&3|(at[2]+at[1])&3<<2]
	if cube.at != at || cube.known < known {
		cube.look(seed, at, known)
	}
	ease := func(t float64) float64 {
		return t * t * t * (float64(t*(float64(t*6)-15)) + 10)
	}
	mid := func(a, b, t float64) float64 { return a + float64((b-a)*t) }
	u, w := ease(fx), ease(fz)
	floor := func(corners uint32, y float64) float64 {
		corner := func(i uint32, x, z float64) float64 {
			to := &directions[corners>>(i*4)&15]
			return float64(to[0]*x) + float64(to[1]*y) + float64(to[2]*z)
		}
		return mid(mid(corner(0, fx, fz), corner(1, fx-1, fz), u), mid(corner(2, fx, fz-1), corner(3, fx-1, fz-1), u), w)
	}
	low := floor(cube.corners, fy)
	if known == 4 {
		return low
	}
	return mid(low, floor(cube.corners>>16, fy-1), ease(fy))
}

// look gets to know so many corners.
func (c *cube) look(seed uint32, at [3]int32, known uint32) {
	*c = cube{at: at, known: known}
	for i := range int32(known) {
		c.corners |= hash(seed, at[0]+i&1, at[1]+i>>2, at[2]+i>>1&1) & 15 << (i * 4)
	}
}

// Dice fall the same way each time they are thrown in the same place of the same world.
type Dice struct{ now uint32 }

// DiceAt are dice for a place: a chunk, a block, a cell of a maze.
func DiceAt(seed int64, x, z int32, salt uint32) *Dice {
	return &Dice{hash(fold(seed), x, int32(salt), z)}
}

// Throw is any number there is.
func (d *Dice) Throw() uint32 {
	d.now += 0x6d2b_79f5
	t := (d.now ^ d.now>>15) * (d.now | 1)
	t ^= t + (t^t>>7)*(t|61)
	return t ^ t>>14
}

// Below is a number from 0 to below `n`.
func (d *Dice) Below(n int) int { return int(uint64(d.Throw()) * uint64(uint32(n)) >> 32) }

// Between is a number from one to another, both included.
func (d *Dice) Between(low, high int) int { return low + d.Below(max(high-low, 0)+1) }

// Chance is true this often: 0.25 is one time in four.
func (d *Dice) Chance(often float64) bool { return float64(d.Throw()) < often*(1<<32) }

// Pick is one of several things.
func Pick[T any](d *Dice, of []T) T { return of[d.Below(len(of))] }
