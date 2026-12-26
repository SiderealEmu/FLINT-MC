package flint

import (
	"cmp"
	"slices"
	"strings"
)

// Boxes of blocks that are read and put down all at once, thousands at a time:
//
//	before, err := flint.ReadBlocks(corner, otherCorner)
//	after := before.Clone()
//	after.Replace("minecraft:dirt", "stone")
//	after.Place(corner)
//	// and back:
//	before.Place(corner)
//
// Places are counted from its own corner with the smallest x, y and z.

// MostBlocks is how many blocks go at a time.
const MostBlocks = 1 << 20

// fullName is a block's name with its namespace: `stone` and `minecraft:stone` are the same.
func fullName(block string) string {
	if block == "" || strings.Contains(block, ":") {
		return block
	}
	return "minecraft:" + block
}

func kindOf(block string) string {
	name, _, _ := strings.Cut(block, "[")
	return name
}

// NewBlockArea is an area in which no block is said yet: put down like this it changes nothing.
func NewBlockArea(width, height, depth uint32) BlockArea {
	return BlockArea{Width: width, Height: height, Depth: depth, Palette: []string{""}, Blocks: make([]uint16, int(width)*int(height)*int(depth))}
}

// Clone is another one with the same blocks.
func (a *BlockArea) Clone() BlockArea {
	return BlockArea{a.Width, a.Height, a.Depth, slices.Clone(a.Palette), slices.Clone(a.Blocks), slices.Clone(a.Data)}
}

func (a *BlockArea) place(x, y, z uint32) (at int, inside bool) {
	if x >= a.Width || y >= a.Height || z >= a.Depth {
		return 0, false
	}
	return int(x) + (int(z)+int(y)*int(a.Depth))*int(a.Width), true
}

// Position is the place of block `i` of `Blocks`.
func (a *BlockArea) Position(i int) (x, y, z uint32) {
	w, d := max(int(a.Width), 1), max(int(a.Depth), 1)
	return uint32(i % w), uint32(i / (w * d)), uint32(i / w % d)
}

// Kind is the number a block has in it, for [BlockArea.FillWith]: looking up a name takes longer than
// putting down a number.
func (a *BlockArea) Kind(block string) uint16 {
	name := fullName(block)
	at := slices.Index(a.Palette, name)
	if at < 0 {
		at = len(a.Palette)
		a.Palette = append(a.Palette, name)
	}
	return uint16(at)
}

// Get is the block at a place, "" where none is said or outside.
func (a *BlockArea) Get(x, y, z uint32) string {
	if at, inside := a.place(x, y, z); inside && int(a.Blocks[at]) < len(a.Palette) {
		return a.Palette[a.Blocks[at]]
	}
	return ""
}

func (a *BlockArea) forget(at int) {
	a.Data = slices.DeleteFunc(a.Data, func(d Pair[uint32, string]) bool { return int(d.First) == at })
}

// Set puts a block at a place: `stone`, `oak_stairs[facing=east]`. `""` leaves what the world has there.
// Nothing happens outside the area.
func (a *BlockArea) Set(x, y, z uint32, block string) {
	if at, inside := a.place(x, y, z); inside {
		a.Blocks[at] = a.Kind(block)
		a.forget(at)
	}
}

// FillWith says every block anew: `block` gets x, y and z, and the number the block has now, and says the
// new one (see [BlockArea.Kind]).
func (a *BlockArea) FillWith(block func(x, y, z uint32, now uint16) uint16) {
	changed := map[uint32]bool{}
	for _, d := range a.Data {
		changed[d.First] = false
	}
	i := 0
	for y := range a.Height {
		for z := range a.Depth {
			for x := range a.Width {
				now := block(x, y, z, a.Blocks[i])
				if now != a.Blocks[i] {
					if len(changed) > 0 {
						changed[uint32(i)] = true
					}
					a.Blocks[i] = now
				}
				i++
			}
		}
	}
	a.Data = slices.DeleteFunc(a.Data, func(d Pair[uint32, string]) bool { return changed[d.First] })
}

// Fill makes one block of all.
func (a *BlockArea) Fill(block string) {
	n := a.Kind(block)
	a.FillWith(func(_, _, _ uint32, _ uint16) uint16 { return n })
}

// Replace puts another block in the place of some. `old` names them all (`minecraft:oak_stairs`) or only
// those that are just so (`minecraft:oak_stairs[facing=east,half=bottom,...]`). It says how many there were.
func (a *BlockArea) Replace(old, by string) (count int) {
	old = fullName(old)
	olds := make([]bool, len(a.Palette))
	for i, name := range a.Palette {
		olds[i] = name == old || !strings.Contains(old, "[") && kindOf(name) == old
	}
	if !slices.Contains(olds, true) {
		return 0
	}
	n := a.Kind(by)
	a.FillWith(func(_, _, _ uint32, now uint16) uint16 {
		if int(now) < len(olds) && olds[now] {
			count++
			return n
		}
		return now
	})
	return count
}

// Count is how many there are of each block, by its name without its properties, the most first.
func (a *BlockArea) Count() []Pair[string, int] {
	each := make([]int, len(a.Palette))
	for _, b := range a.Blocks {
		each[b]++
	}
	sums := map[string]int{}
	for i, name := range a.Palette {
		if each[i] > 0 && name != "" {
			sums[kindOf(name)] += each[i]
		}
	}
	var list []Pair[string, int]
	for name, n := range sums {
		list = append(list, Pair[string, int]{name, n})
	}
	slices.SortFunc(list, func(a, b Pair[string, int]) int {
		return cmp.Or(cmp.Compare(b.Second, a.Second), cmp.Compare(a.First, b.First))
	})
	return list
}

// Contents is what a chest holds, a sign says and the like, as SNBT, "" if nothing.
func (a *BlockArea) Contents(x, y, z uint32) string {
	if at, inside := a.place(x, y, z); inside {
		for _, d := range a.Data {
			if int(d.First) == at {
				return d.Second
			}
		}
	}
	return ""
}

// SetContents says what is in the chest at a place, as SNBT: `{Items:[{Slot:0b,id:"minecraft:bread",count:3}]}`.
func (a *BlockArea) SetContents(x, y, z uint32, data string) {
	if at, inside := a.place(x, y, z); inside {
		a.forget(at)
		a.Data = append(a.Data, Pair[uint32, string]{uint32(at), data})
	}
}

// Part is a piece of it, from a corner of so many blocks along x, y and z. What would be outside is left out.
func (a *BlockArea) Part(from, size [3]uint32) BlockArea {
	for i, whole := range [3]uint32{a.Width, a.Height, a.Depth} {
		from[i] = min(from[i], whole)
		size[i] = min(size[i], whole-from[i])
	}
	out := BlockArea{Width: size[0], Height: size[1], Depth: size[2], Blocks: make([]uint16, 0, int(size[0])*int(size[1])*int(size[2]))}
	// Only the names it needs, each with its new number.
	numbers := map[uint16]uint16{}
	for y := range out.Height {
		for z := range out.Depth {
			row := int(from[0]) + (int(from[2]+z)+int(from[1]+y)*int(a.Depth))*int(a.Width)
			for _, b := range a.Blocks[row : row+int(out.Width)] {
				n, known := numbers[b]
				if !known {
					n = uint16(len(out.Palette))
					out.Palette = append(out.Palette, a.Palette[b])
					numbers[b] = n
				}
				out.Blocks = append(out.Blocks, n)
			}
		}
	}
	for _, d := range a.Data {
		x, y, z := a.Position(int(d.First))
		// (What is before the corner comes out far outside.)
		if at, inside := out.place(x-from[0], y-from[1], z-from[2]); inside {
			out.Data = append(out.Data, Pair[uint32, string]{uint32(at), d.Second})
		}
	}
	return out
}

// Place puts it into the world, its corner with the smallest x, y and z at `at`, and says how many blocks
// changed. All stays just as it was put (water does not flow) until something touches it.
func (a *BlockArea) Place(at BlockPos) (uint32, error) { return SetBlocks(at, *a, AreaPlacing{}) }

// PlaceAs does the same, turned, mirrored or with updates.
func (a *BlockArea) PlaceAs(at BlockPos, how AreaPlacing) (uint32, error) {
	return SetBlocks(at, *a, how)
}

// SizeTurned is how far it goes along x, y and z once it is turned.
func (a *BlockArea) SizeTurned(turn TemplateTurn) [3]uint32 {
	if turn == TemplateTurnRight || turn == TemplateTurnLeft {
		return [3]uint32{a.Depth, a.Height, a.Width}
	}
	return [3]uint32{a.Width, a.Height, a.Depth}
}
