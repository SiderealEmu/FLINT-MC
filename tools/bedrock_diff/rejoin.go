package main

import (
	"context"
	"flag"
	"fmt"
	"log/slog"
	"math"
	"os"
	"os/exec"
	"slices"
	"sort"
	"strings"
	"time"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// rejoin asks whether a Bedrock player was told of all that changed about themselves and what
// their screen shows. Something happens to the player while a command runs (a data pack's
// functions, say); then they leave and join again, and what they are told on joining is held
// against what they knew: the sidebar, boss bars, bag, attributes, effects, abilities, game
// rules, weather, players, names for commands. The server must run already, with Bedrock and
// RCON on.
//
//	bedrock_diff rejoin -rcon 127.0.0.1:28412 -password parity -name Player python3 play.py ...
func rejoin(args []string) int {
	fs := flag.NewFlagSet("rejoin", flag.ExitOnError)
	url := fs.String("url", "http://"+localIP()+":19132", "where the server listens for Bedrock")
	console := fs.String("rcon", "127.0.0.1:25575", "its RCON")
	password := fs.String("password", "", "its RCON password")
	name := fs.String("name", "Player", "the player's name")
	_ = fs.Parse(args)
	rc, err := dialRcon(*console, *password)
	if err != nil {
		fmt.Println("FAIL: rcon:", err)
		return 2
	}
	log := slog.New(slog.NewTextHandler(os.Stderr, &slog.HandlerOptions{Level: slog.LevelError + 4}))
	join := func() (*Client, *Hud, error) {
		h := NewHud()
		Huds[*name] = h
		c, err := Dial(context.Background(), "flint", *url, *name, log)
		if err != nil {
			return nil, nil, err
		}
		c.State(func() { c.forget, c.recs, c.still = true, nil, true })
		c.Ticks(60)
		return c, h, nil
	}
	before, had, err := join()
	if err != nil {
		fmt.Println("FAIL:", err)
		return 2
	}
	defer before.Close()
	if fs.NArg() > 0 {
		run := exec.Command(fs.Arg(0), fs.Args()[1:]...)
		run.Stdout, run.Stderr = os.Stdout, os.Stderr
		if err := run.Run(); err != nil {
			fmt.Println("(the command ended with", err, "\b)")
		}
	}
	rc.cmd("tick rate 20")
	rc.cmd("tick freeze")
	before.Ticks(40)
	knew := had.known(before)
	gone := before.Disconnect
	before.Close()
	for range 50 {
		time.Sleep(100 * time.Millisecond)
		if !strings.Contains(rc.cmd("list"), *name) {
			break
		}
	}
	after, has, err := join()
	if err != nil {
		fmt.Println("FAIL:", err)
		return 2
	}
	defer after.Close()
	knows := has.known(after)
	rc.cmd("tick unfreeze")
	keys := map[string]bool{}
	for k := range knew {
		keys[k] = true
	}
	for k := range knows {
		keys[k] = true
	}
	var order []string
	for k := range keys {
		order = append(order, k)
	}
	sort.Strings(order)
	// An effect that ran out while nobody was there to be told.
	var late []string
	for kind, end := range had.ends {
		if k := fmt.Sprint("effect ", kind); knows[k] == "" && time.Now().After(end) {
			late = append(late, k)
		}
	}
	differ := 0
	for _, k := range order {
		if slices.Contains(late, k) || len(late) > 0 && (k == fmt.Sprint("data ", protocol.EntityDataKeyVisibleMobEffects) || k == "attribute minecraft:movement") {
			continue
		}
		if knew[k] != knows[k] {
			differ++
			fmt.Printf("%s: knew %q, is told on joining %q\n", k, cut(knew[k]), cut(knows[k]))
		}
	}
	if gone != "" {
		fmt.Println("was thrown out:", gone)
	}
	fmt.Printf("%d things known: %d differ\n", len(knows), differ)
	if differ > 0 {
		return 1
	}
	return 0
}

func cut(s string) string {
	if len(s) > 300 {
		return s[:300] + "..."
	}
	return s
}

// Huds are filled by the clients of these names.
var Huds = map[string]*Hud{}

// Hud is what a player knows of the game round them, apart from the world.
type Hud struct {
	rules   map[string]string
	bars    map[int64]*packet.BossEvent
	shown   map[string]string           // display slot: objective
	titles  map[string]string           // objective: title and order
	scores  map[string]map[int64]string // objective: lines
	effects map[int32]string
	ends    map[int32]time.Time // when an effect runs out
	enums   map[string]map[string]bool
	recipes map[string]bool
	hidden  map[int32]bool
	players map[string]string
	other   map[string]string
}

func NewHud() *Hud {
	return &Hud{
		rules: map[string]string{}, bars: map[int64]*packet.BossEvent{}, shown: map[string]string{}, titles: map[string]string{},
		scores: map[string]map[int64]string{}, effects: map[int32]string{}, ends: map[int32]time.Time{}, enums: map[string]map[string]bool{},
		recipes: map[string]bool{}, hidden: map[int32]bool{}, players: map[string]string{}, other: map[string]string{},
	}
}

func (h *Hud) setRules(l []protocol.GameRule) {
	for _, r := range l {
		h.rules[strings.ToLower(r.Name)] = fmt.Sprint(r.Value)
	}
}

func (h *Hud) names(kind string, values []string, on bool) {
	if h.enums[kind] == nil {
		h.enums[kind] = map[string]bool{}
	}
	for _, v := range values {
		if on {
			h.enums[kind][v] = true
		} else {
			delete(h.enums[kind], v)
		}
	}
}

func (h *Hud) take(c *Client, p packet.Packet) {
	switch pk := p.(type) {
	case *packet.StartGame:
		h.setRules(pk.GameRules)
		h.other["difficulty"] = fmt.Sprint(pk.Difficulty)
		h.other["rain"], h.other["thunder"] = level(pk.RainLevel), level(pk.LightningLevel)
		h.other["spawn 1"] = fmt.Sprint(pk.WorldSpawn, 0)
	case *packet.GameRulesChanged:
		h.setRules(pk.GameRules)
	case *packet.SetDifficulty:
		h.other["difficulty"] = fmt.Sprint(pk.Difficulty)
	case *packet.LevelEvent:
		switch pk.EventType {
		case packet.LevelEventStartRaining:
			h.other["rain"] = level(1)
		case packet.LevelEventStopRaining:
			h.other["rain"] = level(0)
		case packet.LevelEventStartThunderstorm:
			h.other["thunder"] = level(1)
		case packet.LevelEventStopThunderstorm:
			h.other["thunder"] = level(0)
		}
	case *packet.SetSpawnPosition:
		h.other[fmt.Sprint("spawn ", pk.SpawnType)] = fmt.Sprint(pk.Position, pk.Dimension)
	case *packet.UpdateAbilities:
		if pk.AbilityData.EntityUniqueID == c.UniqueID {
			d := pk.AbilityData
			d.EntityUniqueID = 0
			h.other["abilities"] = fmt.Sprintf("%+v", d)
		}
	case *packet.UpdateAdventureSettings:
		h.other["adventure"] = fmt.Sprintf("%+v", *pk)
	case *packet.PlayerFog:
		h.other["fog"] = fmt.Sprint(pk.Stack)
	case *packet.SetHud:
		for _, e := range pk.Elements {
			h.hidden[e] = pk.Visibility == 0
		}
	case *packet.MobEffect:
		if pk.EntityRuntimeID != c.RuntimeID {
			return
		}
		if pk.Operation == packet.MobEffectRemove {
			delete(h.effects, pk.EffectType)
		} else {
			h.effects[pk.EffectType] = fmt.Sprint(pk.Amplifier, pk.Particles, pk.Duration < 0)
			h.ends[pk.EffectType] = time.Now().Add(time.Duration(pk.Duration) * 50 * time.Millisecond)
			if pk.Duration < 0 {
				h.ends[pk.EffectType] = time.Now().Add(time.Hour)
			}
		}
	case *packet.PlayerList:
		for _, e := range pk.Entries {
			if e.Username != "" {
				h.players[e.UUID.String()] = e.Username
			} else {
				delete(h.players, e.UUID.String())
			}
		}
	case *packet.AvailableCommands:
		h.enums = map[string]map[string]bool{}
		for _, e := range pk.DynamicEnums {
			h.names(e.Type, e.Values, true)
		}
		var l []string
		for _, cmd := range pk.Commands {
			l = append(l, cmd.Name)
		}
		sort.Strings(l)
		h.other["commands"] = strings.Join(l, " ")
	case *packet.UpdateSoftEnum:
		if pk.ActionType == packet.SoftEnumActionSet {
			delete(h.enums, pk.EnumType)
		}
		h.names(pk.EnumType, pk.Options, pk.ActionType != packet.SoftEnumActionRemove)
	case *packet.UnlockedRecipes:
		switch pk.UnlockType {
		case packet.UnlockedRecipesTypeRemoveAllUnlocked:
			h.recipes = map[string]bool{}
		case packet.UnlockedRecipesTypeRemoveUnlocked:
			for _, r := range pk.Recipes {
				delete(h.recipes, r)
			}
		default:
			for _, r := range pk.Recipes {
				h.recipes[r] = true
			}
		}
	case *packet.BossEvent:
		b := h.bars[pk.BossEntityUniqueID]
		if b == nil {
			b = &packet.BossEvent{}
		}
		switch pk.EventType {
		case packet.BossEventShow:
			h.bars[pk.BossEntityUniqueID] = pk
		case packet.BossEventHide:
			delete(h.bars, pk.BossEntityUniqueID)
		case packet.BossEventHealthPercentage:
			b.HealthPercentage = pk.HealthPercentage
		case packet.BossEventTitle:
			b.BossBarTitle = pk.BossBarTitle
		case packet.BossEventAppearanceProperties, packet.BossEventTexture:
			b.Colour, b.Overlay = pk.Colour, pk.Overlay
		}
	case *packet.SetDisplayObjective:
		h.shown[pk.DisplaySlot] = pk.ObjectiveName
		h.titles[pk.ObjectiveName] = fmt.Sprint(pk.DisplayName, " order ", pk.SortOrder)
	case *packet.RemoveObjective:
		delete(h.scores, pk.ObjectiveName)
		for slot, o := range h.shown {
			if o == pk.ObjectiveName {
				delete(h.shown, slot)
			}
		}
	case *packet.SetScore:
		for _, e := range pk.Entries {
			if e.IdentityType == protocol.ScoreboardIdentityRemove && e.ObjectiveName == "" {
				for _, l := range h.scores {
					delete(l, e.EntryID)
				}
				continue
			}
			l := h.scores[e.ObjectiveName]
			if l == nil {
				l = map[int64]string{}
				h.scores[e.ObjectiveName] = l
			}
			switch e.IdentityType {
			case protocol.ScoreboardIdentityRemove:
				delete(l, e.EntryID)
			case protocol.ScoreboardIdentityFakePlayer:
				l[e.EntryID] = fmt.Sprintf("%s=%d", e.DisplayName, e.Score)
			default:
				l[e.EntryID] = fmt.Sprintf("(player or entity)=%d", e.Score)
			}
		}
	}
}

func level(f float32) string {
	if f > 0 {
		return "on"
	}
	return "off"
}

func sorted[K comparable](m map[K]string) string {
	var l []string
	for _, v := range m {
		l = append(l, v)
	}
	sort.Strings(l)
	return strings.Join(l, " | ")
}

// known is all that as text.
func (h *Hud) known(c *Client) map[string]string {
	c.mu.Lock()
	defer c.mu.Unlock()
	out := map[string]string{"mode": fmt.Sprint(c.GameMode), "dimension": fmt.Sprint(c.Dimension), "held": fmt.Sprint(c.HeldSlot)}
	out["at"] = fmt.Sprintf("%.0f %.0f %.0f", c.Pos[0], c.Pos[1], c.Pos[2])
	for k, v := range h.other {
		out[k] = v
	}
	out["rides"] = "nothing"
	if on := c.Rides[c.UniqueID]; on != 0 {
		for _, e := range c.Ents {
			if e.UniqueID == on {
				out["rides"] = e.Type
			}
		}
	}
	for k, v := range h.rules {
		out["rule "+k] = v
	}
	for k, v := range h.effects {
		out[fmt.Sprint("effect ", k)] = v
	}
	for k, v := range h.enums {
		var l []string
		for n := range v {
			l = append(l, n)
		}
		sort.Strings(l)
		out["names "+k] = strings.Join(l, " ")
	}
	for k, v := range h.hidden {
		if v {
			out[fmt.Sprint("hidden ", k)] = "yes"
		}
	}
	bars := map[int64]string{}
	for k, b := range h.bars {
		bars[k] = fmt.Sprintf("%s %.3f colour %d overlay %d", b.BossBarTitle, b.HealthPercentage, b.Colour, b.Overlay)
	}
	out["bars"] = sorted(bars)
	out["players"] = sorted(h.players)
	out["recipes"] = fmt.Sprint(len(h.recipes))
	for slot, o := range h.shown {
		if o != "" {
			out["board "+slot] = h.titles[o] + ": " + sorted(h.scores[o])
		}
	}
	for k, a := range c.Attributes {
		at := fmt.Sprintf("%.3f", a.Value)
		switch k {
		case "minecraft:health", "minecraft:player.saturation", "minecraft:player.exhaustion", "minecraft:player.hunger":
			at = "any" // these move while the world stands still
		}
		out["attribute "+k] = fmt.Sprintf("%s of %.3f to %.3f", at, math.Max(float64(a.Min), -1e9), math.Min(float64(a.Max), 1e9))
	}
	for k, v := range c.Meta {
		if k == protocol.EntityDataKeyScore || out["rides"] == "nothing" && k >= protocol.EntityDataKeySeatOffset && k < protocol.EntityDataKeySeatOffset+5 {
			continue // stands under their own name, which they do not see; or where they sat
		}
		if k == protocol.EntityDataKeyVisibleMobEffects && fmt.Sprint(v) == "0" {
			continue // as good as never told
		}
		out[fmt.Sprint("data ", k)] = fmt.Sprint(v)
	}
	for w, l := range c.Inventory {
		for i, it := range l {
			if it.Stack.NetworkID != 0 && it.Stack.Count > 0 {
				out[fmt.Sprintf("bag %d/%d", w, i)] = fmt.Sprintf("%d:%d x%d %v", it.Stack.NetworkID, it.Stack.MetadataValue, it.Stack.Count, it.Stack.NBTData)
			}
		}
	}
	return out
}
