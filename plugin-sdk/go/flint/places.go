package flint

import (
	"math"
	"strings"
)

// ----- places -----

// At is a place in the overworld. (`flint.BlockPos{Dimension: ..., X: ...}` says another dimension.)
func At(x, y, z int32) BlockPos { return BlockPos{DimensionOverworld, x, y, z} }

// Offset is the same place, moved by this much.
func (p BlockPos) Offset(dx, dy, dz int32) BlockPos {
	p.X, p.Y, p.Z = p.X+dx, p.Y+dy, p.Z+dz
	return p
}

// Next is the place beside it.
func (p BlockPos) Next(to Direction) BlockPos { return p.Offset(to.Step()) }

// Center is the middle of the block.
func (p BlockPos) Center() Location {
	return Location{Dimension: p.Dimension, X: float64(p.X) + 0.5, Y: float64(p.Y) + 0.5, Z: float64(p.Z) + 0.5}
}

// Block is the block that is there, such as `minecraft:oak_stairs[facing=east,...]`.
func (p BlockPos) Block() string { return GetBlock(p) }

// SetBlock puts a block there.
func (p BlockPos) SetBlock(block string) error { return SetBlock(p, block) }

// Offset is the same place, moved by this much.
func (l Location) Offset(dx, dy, dz float64) Location {
	l.X, l.Y, l.Z = l.X+dx, l.Y+dy, l.Z+dz
	return l
}

// Point is the place without its dimension and without where it looks.
func (l Location) Point() Vec3 { return Vec3{l.X, l.Y, l.Z} }

// Block is the block it is in.
func (l Location) Block() BlockPos {
	return BlockPos{l.Dimension, int32(math.Floor(l.X)), int32(math.Floor(l.Y)), int32(math.Floor(l.Z))}
}

// Direction is the way its yaw and pitch look, one block long.
func (l Location) Direction() Vec3 {
	turn, tilt := float64(l.Yaw)*math.Pi/180, float64(l.Pitch)*math.Pi/180
	return Vec3{-math.Sin(turn) * math.Cos(tilt), -math.Sin(tilt), math.Cos(turn) * math.Cos(tilt)}
}

// Facing is the same place, turned to look at a point (of the same dimension).
func (l Location) Facing(at Vec3) Location {
	d := at.Minus(l.Point())
	l.Yaw, l.Pitch = float32(math.Atan2(-d.X, d.Z)*180/math.Pi), float32(math.Atan2(-d.Y, math.Hypot(d.X, d.Z))*180/math.Pi)
	return l
}

// Distance is how far away another place is, in blocks: endlessly far if it is in another dimension.
func (l Location) Distance(other Location) float64 {
	if l.Dimension != other.Dimension {
		return math.Inf(1)
	}
	return other.Point().Minus(l.Point()).Length()
}

// Plus is both together.
func (v Vec3) Plus(other Vec3) Vec3 { return Vec3{v.X + other.X, v.Y + other.Y, v.Z + other.Z} }

// Minus is the way from the other to this one.
func (v Vec3) Minus(other Vec3) Vec3 { return Vec3{v.X - other.X, v.Y - other.Y, v.Z - other.Z} }

// Times is so many times as long.
func (v Vec3) Times(by float64) Vec3 { return Vec3{v.X * by, v.Y * by, v.Z * by} }

// Length is how long it is.
func (v Vec3) Length() float64 { return math.Sqrt(v.X*v.X + v.Y*v.Y + v.Z*v.Z) }

// Normalized is the same way, one block long. (Nothing at all stays as it is.)
func (v Vec3) Normalized() Vec3 {
	if length := v.Length(); length > 0 {
		return v.Times(1 / length)
	}
	return v
}

// Step is what one block this way adds to x, y and z.
func (d Direction) Step() (x, y, z int32) {
	switch d {
	case DirectionDown:
		return 0, -1, 0
	case DirectionUp:
		return 0, 1, 0
	case DirectionNorth:
		return 0, 0, -1
	case DirectionSouth:
		return 0, 0, 1
	case DirectionWest:
		return -1, 0, 0
	}
	return 1, 0, 0
}

// Opposite is the other way.
func (d Direction) Opposite() Direction {
	switch d {
	case DirectionDown:
		return DirectionUp
	case DirectionUp:
		return DirectionDown
	case DirectionNorth:
		return DirectionSouth
	case DirectionSouth:
		return DirectionNorth
	case DirectionWest:
		return DirectionEast
	}
	return DirectionWest
}

// DimensionID is the id of a dimension, such as `minecraft:the_nether`.
func DimensionID(of Dimension) string {
	for _, one := range Dimensions() {
		if one.Dimension == of {
			return one.ID
		}
	}
	return "minecraft:overworld"
}

// DimensionNamed is the dimension with this id, `minecraft:` left out or not; nil if the world has none.
func DimensionNamed(id string) Dimension {
	for _, one := range Dimensions() {
		if one.ID == id || one.ID == "minecraft:"+id {
			return one.Dimension
		}
	}
	return nil
}

// ----- items -----

// Item is a stack of so many of an item.
func Item(id string, count uint8) ItemStack {
	return NewItemStack(id, func(item *ItemStack) { item.Count = count })
}

// ----- the web -----

// With is the same request with one more header.
func (r HTTPRequest) With(header, value string) HTTPRequest {
	r.Headers = append(r.Headers[:len(r.Headers):len(r.Headers)], Pair[string, string]{header, value})
	return r
}

// JSON is the same request with JSON to send.
func (r HTTPRequest) JSON(body []byte) HTTPRequest {
	r = r.With("content-type", "application/json")
	r.Body = body
	return r
}

// OK says whether it is a success (200 to 299).
func (r HTTPResponse) OK() bool { return r.Status >= 200 && r.Status < 300 }

// Header is what a header says, or "".
func (r HTTPResponse) Header(name string) string {
	for _, h := range r.Headers {
		if strings.EqualFold(h.First, name) {
			return h.Second
		}
	}
	return ""
}
