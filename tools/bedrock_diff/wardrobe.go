package main

import (
	"encoding/base64"
	"encoding/json"
	"fmt"
	"hash/fnv"
	"math/rand"

	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
)

// Wardrobe gives the players of this run a skin before they join; nil for gophertunnel's black one.
var Wardrobe func(d *login.ClientData, name string)

// wardrobes are the skins a load test can dress its players in, by size: real ones are far larger
// than gophertunnel's. Each player's is their own.
var wardrobes = map[string]func(d *login.ClientData, name string){
	"plain": nil,
	// A picture as players draw it, on the game's own model.
	"classic": func(d *login.ClientData, name string) { dress(d, name, 64, 0, 0) },
	// One in the largest size the game takes for those.
	"fine": func(d *login.ClientData, name string) { dress(d, name, 128, 0, 0) },
	// What the character creator makes: a large picture, three moving ones for the face, and a
	// model of a few dozen parts.
	"creator": func(d *login.ClientData, name string) { dress(d, name, 256, 3, 36) },
}

func dress(d *login.ClientData, name string, size, faces, parts int) {
	h := fnv.New64()
	h.Write([]byte(name))
	r := rand.New(rand.NewSource(int64(h.Sum64())))
	b64 := base64.StdEncoding.EncodeToString
	d.SkinID = name + "_" + fmt.Sprint(size)
	d.SkinData = b64(painted(r, size, size))
	d.SkinImageWidth, d.SkinImageHeight = size, size
	d.AnimatedImageData = []login.SkinAnimation{}
	for i := range faces {
		w := []int{32, 32, 128}[i%3]
		d.AnimatedImageData = append(d.AnimatedImageData, login.SkinAnimation{Frames: 1, Image: b64(painted(r, w, w)), ImageWidth: w, ImageHeight: w, Type: i%3 + 1})
	}
	if parts > 0 {
		d.PersonaSkin = true
		d.SkinResourcePatch = b64([]byte(`{"geometry":{"default":"geometry.persona_` + name + `"}}`))
		d.SkinGeometry = b64(model(r, "geometry.persona_"+name, parts))
	}
}

// painted is a picture as skins are: patches of a colour in a few shades, and nothing between.
func painted(r *rand.Rand, w, h int) []byte {
	out := make([]byte, w*h*4)
	for range 40 {
		x0, y0 := r.Intn(w), r.Intn(h)
		pw, ph := w/16+r.Intn(w/6+1), h/16+r.Intn(h/6+1)
		colour := [3]int{r.Intn(200), r.Intn(200), r.Intn(200)}
		for y := y0; y < min(h, y0+ph); y++ {
			for x := x0; x < min(w, x0+pw); x++ {
				shade := r.Intn(5) * 8
				i := (y*w + x) * 4
				out[i], out[i+1], out[i+2], out[i+3] = byte(colour[0]+shade), byte(colour[1]+shade), byte(colour[2]+shade), 255
			}
		}
	}
	return out
}

// model is a character's model: bones with a few boxes each, every side with its place in the picture.
func model(r *rand.Rand, name string, parts int) []byte {
	num := func(n int) float64 { return float64(r.Intn(n*16)-n*8) / 16 }
	var bones []any
	for i := range parts {
		var cubes []any
		for range 6 {
			uv := map[string]any{}
			for _, side := range []string{"north", "south", "east", "west", "up", "down"} {
				uv[side] = map[string]any{"uv": []float64{num(128) + 64, num(128) + 64}, "uv_size": []float64{num(8), num(8)}}
			}
			cubes = append(cubes, map[string]any{
				"origin": []float64{num(16), num(32), num(16)}, "size": []float64{num(8) + 4, num(8) + 4, num(8) + 4},
				"pivot": []float64{num(8), num(8), num(8)}, "rotation": []float64{num(90), 0, num(90)}, "inflate": num(1), "uv": uv,
			})
		}
		bones = append(bones, map[string]any{"name": fmt.Sprintf("part_%d", i), "parent": "body", "pivot": []float64{num(8), num(24), num(8)}, "cubes": cubes})
	}
	out, _ := json.Marshal(map[string]any{
		"format_version": "1.12.0",
		"minecraft:geometry": []any{map[string]any{
			"description": map[string]any{"identifier": name, "texture_width": 256, "texture_height": 256, "visible_bounds_width": 3, "visible_bounds_height": 3},
			"bones":       bones,
		}},
	})
	return out
}
