package flint

import (
	"fmt"
	"reflect"
	"slices"
	"testing"
)

func equal(t *testing.T, got, want any) {
	t.Helper()
	if !reflect.DeepEqual(got, want) {
		t.Errorf("got %v, not %v", got, want)
	}
}

func TestBlocksGoWhereTheyAreSaid(t *testing.T) {
	a := NewBlockArea(3, 2, 4)
	a.Set(2, 1, 3, "stone")
	a.Set(3, 0, 0, "dirt")
	x, y, z := a.Position(23)
	equal(t, []any{len(a.Blocks), a.Get(0, 0, 0), a.Get(9, 0, 0), a.Get(2, 1, 3), x, y, z}, []any{24, "", "", "minecraft:stone", uint32(2), uint32(1), uint32(3)})
	equal(t, a.Palette, []string{"", "minecraft:stone"})
	a.SetContents(1, 0, 0, "{a:1}")
	a.SetContents(1, 0, 0, "{a:2}")
	equal(t, []any{a.Contents(1, 0, 0), len(a.Data)}, []any{"{a:2}", 1})
	air := a.Kind("air")
	a.FillWith(func(x, _, _ uint32, now uint16) uint16 {
		if x == 1 {
			return now
		}
		return air
	})
	equal(t, []string{a.Contents(1, 0, 0), a.Get(1, 0, 0), a.Get(0, 0, 0)}, []string{"{a:2}", "", "minecraft:air"})
	b := a.Clone()
	b.Fill("minecraft:stone")
	equal(t, []any{len(b.Data), len(a.Data), b.Count()}, []any{0, 1, []Pair[string, int]{{"minecraft:stone", 24}}})
	equal(t, a.SizeTurned(TemplateTurnLeft), [3]uint32{4, 2, 3})
}

func TestBlocksAreReplacedByTheirNames(t *testing.T) {
	a := NewBlockArea(4, 1, 1)
	for x, b := range []string{"minecraft:oak_stairs[facing=east]", "minecraft:oak_stairs[facing=west]", "minecraft:oak_planks", ""} {
		a.Set(uint32(x), 0, 0, b)
	}
	b := a.Clone()
	equal(t, a.Replace("oak_stairs", "stone"), 2)
	equal(t, []string{a.Get(0, 0, 0), a.Get(1, 0, 0), a.Get(2, 0, 0)}, []string{"minecraft:stone", "minecraft:stone", "minecraft:oak_planks"})
	equal(t, b.Replace("oak_stairs[facing=west]", "stone"), 1)
	equal(t, []string{b.Get(0, 0, 0), b.Get(1, 0, 0)}, []string{"minecraft:oak_stairs[facing=east]", "minecraft:stone"})
	equal(t, []int{b.Replace("glass", "stone"), b.Replace("stone", "dirt"), len(b.Palette)}, []int{0, 1, 6})
}

// goes is where a block of an area goes, by the way of the game.
func goes(a *BlockArea, x, y, z uint32, how AreaPlacing) [3]int32 {
	w, d, px, pz := int32(a.Width), int32(a.Depth), int32(x), int32(z)
	switch how.Mirror {
	case TemplateMirrorLeftRight:
		pz = d - 1 - pz
	case TemplateMirrorFrontBack:
		px = w - 1 - px
	}
	switch how.Turn {
	case TemplateTurnRight:
		px, pz = d-1-pz, px
	case TemplateTurnAround:
		px, pz = w-1-px, d-1-pz
	case TemplateTurnLeft:
		px, pz = pz, w-1-px
	}
	return [3]int32{px, int32(y), pz}
}

func TestPartsLieWhereTheWholeWould(t *testing.T) {
	area := NewBlockArea(70, 3, 41)
	for i := range area.Blocks {
		area.Blocks[i] = area.Kind(fmt.Sprint("b", i%977))
	}
	area.SetContents(69, 2, 40, "{a:1}")
	b := NewBuilding(area)
	b.Entities = []BuildingEntity{{X: 33.5, Y: 2, Z: 40.9, Data: `{id:"cow"}`}}
	at := BlockPos{DimensionOverworld, -5, 31, 100}
	put := func(list []BuildingPart, how AreaPlacing) map[[3]int32]string {
		world := map[[3]int32]string{}
		for _, part := range list {
			area := &part.What.Area
			for i := range area.Blocks {
				x, y, z := area.Position(i)
				if block := area.Get(x, y, z); block != "" {
					to := goes(area, x, y, z, how)
					to = [3]int32{to[0] + part.At.X, to[1] + part.At.Y, to[2] + part.At.Z}
					if world[to] != "" {
						t.Fatal("two blocks in one place")
					}
					world[to] = block + area.Contents(x, y, z)
				}
			}
		}
		return world
	}
	for _, turn := range []TemplateTurn{TemplateTurnNone, TemplateTurnRight, TemplateTurnAround, TemplateTurnLeft} {
		for _, mirror := range []TemplateMirror{TemplateMirrorNone, TemplateMirrorLeftRight, TemplateMirrorFrontBack} {
			how := AreaPlacing{Turn: turn, Mirror: mirror}
			parts := b.Parts(at, how)
			if !reflect.DeepEqual(put(parts, how), put([]BuildingPart{{at, b}}, how)) {
				t.Errorf("%v %v: the parts are not the whole", turn, mirror)
			}
			living := 0
			for _, p := range parts {
				size := p.What.Area.SizeTurned(turn)
				for i, from := range []int32{p.At.X, p.At.Y, p.At.Z} {
					if from>>5 != (from+int32(size[i])-1)>>5 {
						t.Errorf("%v %v: a part goes over a border", turn, mirror)
					}
				}
				living += len(p.What.Entities)
			}
			// The cow stands in the last one, over the block it stood over.
			last := parts[len(parts)-1]
			cow := last.What.Entities[0]
			cell, whole := goes(&last.What.Area, uint32(cow.X), 0, uint32(cow.Z), how), goes(&b.Area, 33, 2, 40, how)
			equal(t, []int32{last.At.X + cell[0], last.At.Y + int32(cow.Y), last.At.Z + cell[2]}, []int32{at.X + whole[0], at.Y + 2, at.Z + whole[2]})
			equal(t, living, 1)
		}
	}
}

func TestFormatsGoByTheNamesOfFiles(t *testing.T) {
	for name, want := range map[string]BuildingFormat{"big/House.SCHEM": BuildingFormatSchematic, "a.mcstructure": BuildingFormatBedrock} {
		if got, known := BuildingFormatOf(name); !known || got != want {
			t.Errorf("%s is %v", name, got)
		}
	}
	if _, known := BuildingFormatOf("schem"); known {
		t.Error("a name without an ending has no format")
	}
}

func TestLandGoesWhereItBelongs(t *testing.T) {
	c := newLandChunk(WantedChunk{World: "a:b", Land: "hills", Seed: 7, X: -1, Z: 2, MinY: -64, Height: 384})
	c.Set(-1, -64, 32, "stone")
	c.Set(0, -64, 32, "gold_block")
	c.Set(-1, -65, 32, "gold_block")
	c.Set(-16, 400, 32, "gold_block")
	equal(t, []string{c.Get(-1, -64, 32), c.Get(-2, -64, 32), c.Get(0, -64, 32)}, []string{"stone", "minecraft:air", ""})
	c.Fill(-16, 47, c.MinY, -61, "dirt")
	c.Fill(-16, 47, -60, -60, "grass_block")
	top := func(x, z int32) int32 {
		if y, found := c.Top(x, z); found {
			return y
		}
		return -999
	}
	equal(t, []int32{top(-16, 47), top(-1, 32), top(-5, 40), top(5, 40)}, []int32{-60, -64, -999, -999})
	c.FillBox([3]int32{-3, 10, 60}, [3]int32{30, 8, 46}, "bricks")
	bricks := 0
	for x, z := range c.Columns() {
		if top(x, z) == 10 {
			bricks++
		}
	}
	equal(t, bricks, 3*2)
	c.SetContents(-3, 9, 46, "{a:1}")
	c.SetContents(-3, 9, 48, "{a:1}")
	c.SetContents(-3, 300, 46, "{a:1}")
	c.Fill(-9, 40, 500, 300, "minecraft:air")
	c.Fill(16, 40, 0, 300, "dirt")
	m := c.made()
	equal(t, m.Palette, []string{"minecraft:air", "stone", "dirt", "grass_block", "bricks"})
	equal(t, []any{len(m.Blocks), m.Blocks[15], m.Contents}, []any{(10 + 64 + 1) * 256, uint16(1), []Pair[uint32, string]{{(9+64)*256 + 14*16 + 13, "{a:1}"}}})

	c = newLandChunk(WantedChunk{MinY: -64, Height: 384})
	c.SetBiome(5, 15, 2)
	c.SetBiome(16, 0, 3)
	equal(t, c.biomes, []uint8{0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0})
	c.SetBiomeAt(0, -57, 0, 1)
	equal(t, []uint8{c.biomes[16], c.biomes[0], c.biomes[13], c.biomes[95*16+13]}, []uint8{1, 0, 2, 2})
	c.SetBiome(0, 0, 4)
	equal(t, []uint8{c.biomes[0], c.biomes[16], c.biomes[95*16]}, []uint8{4, 4, 4})
}

func TestNoiseAndDiceAreThoseOfTheOtherSDKs(t *testing.T) {
	equal(t, fmt.Sprintf("%.12f", NewNoise(1<<40|99, 3).At3(1.25, -7.5, 1000.125)), "-0.156054760729")
	equal(t, NewNoise(3, 1).At3(4, -2, 9), 0.0)
	n := NewNoise(-5, 4)
	equal(t, n.At(1.3, 2.6), n.At3(1.3, 0, 2.6))
	// What the noise remembers of other places makes no difference.
	for i := range 3000 {
		x, y, z := float64(i*37%101)/7-5, float64(i%29)/5-2, float64(i*53%97)/9
		if i%3 == 0 {
			y = 0
		}
		equal(t, n.At3(x, y, z), NewNoise(-5, 4).At3(x, y, z))
	}
	d := DiceAt(-1, 3, -4, 9)
	equal(t, []uint32{d.Throw(), d.Throw(), d.Throw()}, []uint32{3_256_867_271, 1_349_137_909, 1_475_694_183})
	for range 100 {
		if v := d.Between(-2, 2); v < -2 || v > 2 {
			t.Error(v)
		}
	}
	if d.Chance(0) || !d.Chance(1) || !slices.Contains([]int{4, 5}, Pick(d, []int{4, 5})) {
		t.Error("the dice are loaded")
	}
}
