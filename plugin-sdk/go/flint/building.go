package flint

import (
	"slices"
	"strings"
)

// Whole buildings: the files of other programs, and pieces of the world with what lives in them.
//
//	file, err := os.ReadFile("/house.schem")
//	house, err := flint.ReadBuilding(file)
//	house.Place(corner)
//	file, err = house.Write(flint.BuildingFormatBedrock)

// buildingPart is how wide, high and deep a part of something large is at most: chunks and their sections
// are 16 wide, so no part cuts one in two.
const buildingPart = 32

// Ending is how the names of such files end: `schem`.
func (f BuildingFormat) Ending() string {
	switch f {
	case BuildingFormatSchematic:
		return "schem"
	case BuildingFormatLitematic:
		return "litematic"
	case BuildingFormatBedrock:
		return "mcstructure"
	}
	return "nbt"
}

// BuildingFormatOf goes by how the name of a file ends: `house.schem`, `.litematic`, `.nbt` or `.mcstructure`.
func BuildingFormatOf(name string) (format BuildingFormat, known bool) {
	ending := strings.ToLower(name[strings.LastIndexByte(name, '.')+1:])
	for _, f := range []BuildingFormat{BuildingFormatStructure, BuildingFormatSchematic, BuildingFormatLitematic, BuildingFormatBedrock} {
		if f.Ending() == ending && len(ending) < len(name) {
			return f, true
		}
	}
	return 0, false
}

// Write is the bytes of a file with it.
func (b *Building) Write(format BuildingFormat) ([]byte, error) { return WriteBuilding(*b, format) }

// Save keeps it as the template `<plugin>:<name>`.
func (b *Building) Save(name string) error { return SaveBuilding(name, *b) }

// Place puts it into the world, its corner with the smallest x, y and z at `at`, and says how many blocks
// changed. One of more than [MostBlocks] blocks goes in [Building.Parts].
func (b *Building) Place(at BlockPos) (uint32, error) { return PlaceBuilding(at, *b, AreaPlacing{}) }

// PlaceAs does the same, turned, mirrored or with updates.
func (b *Building) PlaceAs(at BlockPos, how AreaPlacing) (uint32, error) {
	return PlaceBuilding(at, *b, how)
}

// BuildingPart is a piece of a large building, and where its lowest corner goes.
type BuildingPart struct {
	At   BlockPos
	What Building
}

// Parts is a large one cut into parts to put down over several ticks, so that the game goes on smoothly:
// each with the place where its own lowest corner goes when the whole is put down at `at` like this.
// Place them all in this order with the same `how`: the last ones hold what lives in it, which needs its
// walls.
//
//	flint.Go(func() {
//		for _, part := range house.Parts(at, how) {
//			part.What.PlaceAs(part.At, how)
//			flint.Sleep(1)
//		}
//	})
func (b *Building) Parts(at BlockPos, how AreaPlacing) []BuildingPart {
	var out, living []BuildingPart
	// (What hangs over the edge is of the edge.)
	lies := func(v float64, from, size, whole uint32) bool {
		cell := min(uint32(max(v, 0)), max(whole, 1)-1)
		return cell >= from && cell < from+size
	}
	for _, c := range cuts(&b.Area, at, how) {
		out = append(out, BuildingPart{c.to, NewBuilding(b.Area.Part(c.from, c.size))})
		if c.from[1] > 0 {
			continue
		}
		// What lives above this piece of its floor.
		var entities []BuildingEntity
		for _, e := range b.Entities {
			if lies(e.X, c.from[0], c.size[0], b.Area.Width) && lies(e.Z, c.from[2], c.size[2], b.Area.Depth) {
				e.X -= float64(c.from[0])
				e.Z -= float64(c.from[2])
				entities = append(entities, e)
			}
		}
		if len(entities) > 0 {
			nothing := NewBuilding(NewBlockArea(c.size[0], 1, c.size[2]))
			nothing.Entities = entities
			to := c.to
			to.Y = at.Y
			living = append(living, BuildingPart{to, nothing})
		}
	}
	return slices.Concat(out, living)
}

type cut struct {
	to         BlockPos
	from, size [3]uint32
}

// cuts is where each part of an area goes that is put down at `at`, its lowest corner in the area and its
// size there.
func cuts(area *BlockArea, at BlockPos, how AreaPlacing) (out []cut) {
	if len(area.Blocks) == 0 {
		return nil
	}
	// The pieces of one side: where each begins, counted from the start of the side, and how long it is.
	pieces := func(from int32, long uint32) (all [][2]int32) {
		end := from + int32(long)
		for start := from; start < end; {
			next := min((start>>5+1)*buildingPart, end)
			all = append(all, [2]int32{start - from, next - start})
			start = next
		}
		return all
	}
	turned := area.SizeTurned(how.Turn)
	width, depth := int32(area.Width), int32(area.Depth)
	for _, y := range pieces(at.Y, turned[1]) {
		for _, z := range pieces(at.Z, turned[2]) {
			for _, x := range pieces(at.X, turned[0]) {
				// Back to how it lies in the area: turned first, then mirrored.
				fx, fz, fw, fd := x[0], z[0], x[1], z[1]
				switch how.Turn {
				case TemplateTurnRight:
					fx, fz, fw, fd = z[0], depth-x[0]-x[1], z[1], x[1]
				case TemplateTurnAround:
					fx, fz = width-x[0]-x[1], depth-z[0]-z[1]
				case TemplateTurnLeft:
					fx, fz, fw, fd = width-z[0]-z[1], x[0], z[1], x[1]
				}
				switch how.Mirror {
				case TemplateMirrorLeftRight:
					fz = depth - fz - fd
				case TemplateMirrorFrontBack:
					fx = width - fx - fw
				}
				out = append(out, cut{at.Offset(x[0], y[0], z[0]), [3]uint32{uint32(fx), uint32(y[0]), uint32(fz)}, [3]uint32{uint32(fw), uint32(y[1]), uint32(fd)}})
			}
		}
	}
	return out
}
