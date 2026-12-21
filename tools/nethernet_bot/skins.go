// nethernet_bot skins <url> [seconds]: joins with a skin of its own and reports every skin
// the server shows it (tools/skin_bot.py drives it and checks the report).
//
//	SKIN_NAME=<name>              the bot's name (default SkinBot)
//	SKIN_PNG=<file>               its skin (any size Bedrock allows)
//	SKIN_SLIM=1                   slim arms
//	SKIN_GEOMETRY=<file>          its model's JSON, with SKIN_GEOMETRY_NAME=<geometry name>
//	SKIN_PERSONA=1                a character creator skin: marked as one, with three pieces
//	                              (skin, eyes, facial hair) and tints for two of them
//	SKIN_CHANGE_PNG=<file>        change to this skin while playing ...
//	SKIN_CHANGE_AFTER=<ms>        ... this long after spawning (default 3000)
//
// One line per player list entry: "LIST <ms> name=… uuid=… skin=<w>x<h>:<sha256 of the
// pixels> slim=… patch=<geometry name> cape=<w>x<h>:<sha256> id=<full skin id> xuid=…",
// "UNLIST <ms> uuid=…" for removals and "BODY <ms> name=… uuid=…" for a player's body.
// `<url>` is http://host:port (NetherNet) or raknet:host:port.
package main

import (
	"context"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"image"
	"image/draw"
	"image/png"
	"os"
	"strconv"
	"strings"
	"time"

	"github.com/df-mc/go-nethernet"
	"github.com/df-mc/go-nethernet/endpoint"
	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// loadPixels reads a PNG as raw RGBA rows.
func loadPixels(path string) (w, h int, pix []byte, err error) {
	f, err := os.Open(path)
	if err != nil {
		return 0, 0, nil, err
	}
	defer f.Close()
	img, err := png.Decode(f)
	if err != nil {
		return 0, 0, nil, err
	}
	b := img.Bounds()
	out := image.NewNRGBA(image.Rect(0, 0, b.Dx(), b.Dy()))
	draw.Draw(out, out.Bounds(), img, b.Min, draw.Src)
	return b.Dx(), b.Dy(), out.Pix, nil
}

func pixelSum(w, h uint32, pix []byte) string {
	if len(pix) == 0 {
		return "none"
	}
	sum := sha256.Sum256(pix)
	return fmt.Sprintf("%dx%d:%s", w, h, hex.EncodeToString(sum[:]))
}

func patchName(patch []byte) string {
	var v struct {
		Geometry struct {
			Default string `json:"default"`
		} `json:"geometry"`
	}
	if json.Unmarshal(patch, &v) != nil {
		return "?"
	}
	return v.Geometry.Default
}

func skins(url string, stay time.Duration) error {
	name := os.Getenv("SKIN_NAME")
	if name == "" {
		name = "SkinBot"
	}
	slim := os.Getenv("SKIN_SLIM") != ""
	geometryName := "geometry.humanoid.custom"
	if slim {
		geometryName += "Slim"
	}
	if n := os.Getenv("SKIN_GEOMETRY_NAME"); n != "" {
		geometryName = n
	}
	patch := []byte(fmt.Sprintf(`{"geometry":{"default":%q}}`, geometryName))
	var geometry []byte
	if path := os.Getenv("SKIN_GEOMETRY"); path != "" {
		g, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		geometry = g
	}

	d := dialer()
	d.IdentityData = login.IdentityData{DisplayName: name}
	cd := login.ClientData{SkinResourcePatch: base64.StdEncoding.EncodeToString(patch)}
	if geometry != nil {
		cd.SkinGeometry = base64.StdEncoding.EncodeToString(geometry)
	}
	if slim {
		cd.ArmSize = "slim"
	}
	if os.Getenv("SKIN_PERSONA") != "" {
		cd.PersonaSkin = true
		cd.PersonaPieces = []login.PersonaPiece{
			{Default: true, PackID: "c18e65aa-7b21-4637-9b63-8ad63622ef01", PieceID: "8f96d1f8-e9bb-40d2-acc8-eb79746c5d7c", PieceType: "persona_skin"},
			{Default: false, PackID: "0948e089-6f9c-40c1-886b-cd37add03f69", PieceID: "a2c4a9d6-bd88-4a67-9d5c-6f0a3d3d5d0b", PieceType: "persona_eyes", ProductID: "3d0ae4bb-6b62-46e9-a4b0-7dc2e9e0e3a1"},
			{Default: true, PackID: "c18e65aa-7b21-4637-9b63-8ad63622ef01", PieceID: "17428c4c-3813-4ea1-b3a9-d6a32f83afca", PieceType: "persona_facial_hair"},
		}
		cd.PieceTintColours = []login.PersonaPieceTintColour{
			{PieceType: "persona_eyes", Colours: [4]string{"#ffa12722", "#ff2f1f0f", "#ff3aafd9", "#0"}},
			{PieceType: "persona_facial_hair", Colours: [4]string{"#ff2f1f0f", "#0", "#0", "#0"}},
		}
	}
	if path := os.Getenv("SKIN_PNG"); path != "" {
		w, h, pix, err := loadPixels(path)
		if err != nil {
			return fmt.Errorf("%s: %w", path, err)
		}
		cd.SkinData, cd.SkinImageWidth, cd.SkinImageHeight = base64.StdEncoding.EncodeToString(pix), w, h
	}
	d.ClientData = cd

	ctx, cancel := context.WithTimeout(context.Background(), 40*time.Second)
	defer cancel()
	var conn *minecraft.Conn
	var err error
	if addr, ok := strings.CutPrefix(url, "raknet:"); ok {
		conn, err = d.DialContext(ctx, "raknet", addr)
	} else {
		conn, err = d.DialContextNetwork(ctx, minecraft.NetherNet{Signaling: wrap(endpoint.NewClient()), Dialer: nethernet.Dialer{DisableTrickleICE: true}}, url)
	}
	if err != nil {
		return fmt.Errorf("dial: %w", err)
	}
	// Leave properly: the goodbye has to be on the wire before the process ends, or the
	// server keeps the player until the connection times out.
	defer func() {
		_ = conn.Close()
		time.Sleep(500 * time.Millisecond)
	}()
	if err := conn.DoSpawn(); err != nil {
		return fmt.Errorf("spawn: %w", err)
	}
	start := time.Now()
	fmt.Printf("SPAWNED name=%s uuid=%s\n", name, conn.IdentityData().Identity)

	if path := os.Getenv("SKIN_CHANGE_PNG"); path != "" {
		after := 3000
		if ms, err := strconv.Atoi(os.Getenv("SKIN_CHANGE_AFTER")); err == nil {
			after = ms
		}
		w, h, pix, err := loadPixels(path)
		if err != nil {
			return fmt.Errorf("%s: %w", path, err)
		}
		own, err := uuid.Parse(conn.IdentityData().Identity)
		if err != nil {
			return err
		}
		go func() {
			time.Sleep(time.Duration(after) * time.Millisecond)
			id := uuid.NewString()
			skin := protocol.Skin{
				SkinID: id, FullID: id, SkinResourcePatch: patch,
				SkinImageWidth: uint32(w), SkinImageHeight: uint32(h), SkinData: pix,
				SkinGeometry: geometry, GeometryDataEngineVersion: []byte("0.0.0"),
				ArmSize: protocol.ArmSizeWide, Trusted: protocol.Option(true),
			}
			if slim {
				skin.ArmSize = protocol.ArmSizeSlim
			}
			if err := conn.WritePacket(&packet.PlayerSkin{UUID: own, Skin: skin}); err == nil {
				_ = conn.Flush()
				fmt.Printf("CHANGED %d skin=%s\n", time.Since(start).Milliseconds(), pixelSum(uint32(w), uint32(h), pix))
			}
		}()
	}

	deadline := time.Now().Add(stay)
	_ = conn.SetReadDeadline(deadline)
	listed := 0
	for {
		pk, err := conn.ReadPacket()
		if err != nil {
			if time.Now().After(deadline.Add(-100 * time.Millisecond)) {
				break
			}
			return fmt.Errorf("read: %w", err)
		}
		ms := time.Since(start).Milliseconds()
		switch p := pk.(type) {
		case *packet.PlayerList:
			for _, e := range p.Entries {
				if e.ActionType == protocol.PlayerListActionRemove {
					fmt.Printf("UNLIST %d uuid=%s\n", ms, e.UUID)
					continue
				}
				listed++
				s := e.Skin
				trusted, _ := s.Trusted.Value()
				fmt.Printf("LIST %d name=%s uuid=%s skin=%s slim=%v patch=%s cape=%s id=%s xuid=%s geometry=%d premium=%v persona=%v override=%v trusted=%v primary=%v pieces=%s tints=%s\n",
					ms, e.Username, e.UUID, pixelSum(s.SkinImageWidth, s.SkinImageHeight, s.SkinData), s.ArmSize == protocol.ArmSizeSlim,
					patchName(s.SkinResourcePatch), pixelSum(s.CapeImageWidth, s.CapeImageHeight, s.CapeData), s.FullID, e.XUID, len(s.SkinGeometry), s.PremiumSkin,
					s.PersonaSkin, s.OverrideAppearance, trusted, s.PrimaryUser, pieceList(s.PersonaPieces), tintList(s.PieceTintColours))
			}
		case *packet.PlayerSkin:
			s := p.Skin
			fmt.Printf("PLAYERSKIN %d uuid=%s skin=%s\n", ms, p.UUID, pixelSum(s.SkinImageWidth, s.SkinImageHeight, s.SkinData))
		case *packet.AddPlayer:
			fmt.Printf("BODY %d name=%s uuid=%s\n", ms, p.Username, p.UUID)
		}
	}
	if listed == 0 {
		return fmt.Errorf("no player list entries received")
	}
	fmt.Println("PASS skins")
	return nil
}

// pieceList is a skin's persona pieces on one line: type number, default flag and ids of each.
func pieceList(pieces []protocol.PersonaPiece) string {
	if len(pieces) == 0 {
		return "-"
	}
	var out []string
	for _, p := range pieces {
		out = append(out, fmt.Sprintf("%d:%v:%s:%s:%s", p.PieceType, p.Default, p.PieceID, p.PackID, p.ProductID))
	}
	return strings.Join(out, ",")
}

// tintList is a skin's tint colours on one line: the piece type and its four colours as AARRGGBB.
func tintList(tints []protocol.PersonaPieceTintColour) string {
	if len(tints) == 0 {
		return "-"
	}
	var out []string
	for _, t := range tints {
		item := t.PieceType
		for _, c := range t.Colours {
			item += fmt.Sprintf(":%02x%02x%02x%02x", c.A, c.R, c.G, c.B)
		}
		out = append(out, item)
	}
	return strings.Join(out, ",")
}
