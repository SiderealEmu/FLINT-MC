package main

import (
	"fmt"
	"math"
	"os"
	"sort"
	"strconv"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/nbt"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// mobwatch plays the steps in the MOBWATCH environment variable and lists what a client
// is told about every entity but itself, and what hurts and throws it: for finding out
// what Mojang's server sends for a mob before writing it, and for comparing the two
// afterwards. Steps are separated by ";": a console command ("bds:" or "flint:" in front
// keeps it to one server), "wait N" ticks, "phase name", "hit type" (the player hits the
// nearest one), "use type" (uses what it holds on it), "hold item" (which it was given),
// "throw" (uses that in the air), "goto x z" or "list" (what was seen since the last
// list), "motions" (in how many ways each kind was moved since the last time, and each
// speed that was told) or "paces" (how often, how far away). X, Y and Z in a command are the player's feet, X+3 and Z-2.5 work too. With
// MOBWATCH_TYPES set, the metadata values show their types.
func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "mobwatch", What: "the steps in MOBWATCH, and everything said about the mobs meanwhile (run with -only)",
		Measure: true,
		Spot:    [2]int{1000, 1500},
		Run: func(e *Env) {
			c := e.Join("Watcher")
			x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(c, x, z)
			c.Ticks(20)
			w := &watcher{c: c, mark: c.seq(), spot: [2]float32{float32(x), float32(z)}}
			for _, step := range strings.Split(os.Getenv("MOBWATCH"), ";") {
				step = strings.TrimSpace(step)
				if on, rest, ok := strings.Cut(step, ":"); ok && (on == "bds" || on == "flint") {
					if (on == "flint") != (e.Srv.Kind == "flint") {
						continue
					}
					step = strings.TrimSpace(rest)
				}
				word, arg, _ := strings.Cut(step, " ")
				switch word {
				case "":
				case "wait":
					n, _ := strconv.Atoi(arg)
					c.Ticks(n)
				case "phase":
					e.Phase(arg)
				case "goto":
					var gx, gz float64
					fmt.Sscan(arg, &gx, &gz)
					e.Place(c, x+gx, z+gz)
				case "hit":
					if id := w.nearest(arg); id != 0 {
						c.Attack(id)
					} else {
						e.Check("hit "+arg, false, "there is none")
					}
				case "use":
					if id := w.nearest(arg); id != 0 {
						c.useOn(id)
					} else {
						e.Check("use on "+arg, false, "there is none")
					}
				case "hold":
					if !c.WaitFor(40, func() bool { return c.has("minecraft:"+arg) >= 0 }) {
						e.Fail("no %s", arg)
					}
					c.selectSlot(c.has("minecraft:" + arg))
					c.Ticks(5)
				case "throw":
					c.useInAir()
				case "motions", "paces":
					e.Check(step, true, "%s", strings.Join(w.motions(word == "paces"), "\n       "))
				case "list":
					e.Check("seen", true, "%s", strings.Join(w.list(), "\n       "))
				default:
					e.Console("%s", place(step, x, z))
				}
			}
			e.Check("seen", true, "%s", strings.Join(w.list(), "\n       "))
		},
	})
}

// place puts coordinates into a step: X, Y and Z, each with an offset if one follows.
func place(step string, x, z float64) string {
	words := strings.Split(step, " ")
	for i, w := range words {
		if w == "" {
			continue
		}
		base, ok := map[byte]float64{'X': x, 'Y': -60, 'Z': z}[w[0]]
		if !ok {
			continue
		}
		off := 0.0
		if len(w) > 1 {
			var err error
			if off, err = strconv.ParseFloat(w[1:], 64); err != nil {
				continue
			}
		}
		words[i] = strconv.FormatFloat(base+off, 'f', -1, 64)
	}
	return strings.Join(words, " ")
}

// usual are the values Mojang's server sends for every entity, which say nothing about one.
var usual = map[string]bool{}

func init() {
	for _, v := range strings.Fields(`1=1 2=0 3=0 5=-1 6=0 7=300 10=0 22=0 24=0 36=5 37=0 38=1 39=0 42=300 43=0 44=0 45=0 46=0
		55=-1 57=0 58=0 59=0 60=0 70=0 73=1 74=0 75=0 76=0 77=0 78=-1 81=0 81=255 82=0 91=0 101=0 102=0 103=0 104=0 106=3 107=1
		108=8 109=16 110=ambient 111=1 114=0 115=0 116=0 117=0 118=map[] 119=0 120=0 124=1 125=20 126=620 131=0 134=0 135=0
		136=-1 137=-1 138=-1 139=0 140=64 142=0`) {
		usual[v] = true
	}
	usual["56=[0 0 0]"] = true
	for _, a := range []string{"absorption 0.00 of 16.00", "luck 0.00 of 1024.00", "friction_modifier 1.00 of 256.00",
		"bounciness 0.00 of 1.00", "air_drag_modifier 1.00 of 256.00", "underwater_movement 0.02 of max", "lava_movement 0.02 of max"} {
		usual[a] = true
	}
}

// attribute is an attribute in words, "" if it is as usual.
func (w *watcher) attribute(id uint64, name string, value, max float32) string {
	if w.attrs[id] == nil {
		w.attrs[id] = map[string]string{}
	}
	name = strings.TrimPrefix(name, "minecraft:")
	v := fmt.Sprintf("%s %.2f of %.2f", name, value, max)
	if max > 1e30 {
		v = fmt.Sprintf("%s %.2f of max", name, value)
	}
	old, known := w.attrs[id][name]
	w.attrs[id][name] = v
	if old == v || !known && usual[v] {
		return ""
	}
	return v
}

// watcher turns the packets about entities into lines of text.
type watcher struct {
	c     *Client
	mark  int
	moved int
	spot  [2]float32
	types map[uint64]string
	uniq  map[int64]uint64
	flags map[uint64][2]int64
	keys  map[uint64]map[uint32]string
	attrs map[uint64]map[string]string
}

func (w *watcher) nearest(name string) (best uint64) {
	w.c.State(func() {
		me, d := w.c.Pos, 1e9
		for id, en := range w.c.Ents {
			dx, dz := float64(en.Pos[0])-me[0], float64(en.Pos[2])-me[2]
			if strings.TrimPrefix(en.Type, "minecraft:") == name && dx*dx+dz*dz < d {
				best, d = id, dx*dx+dz*dz
			}
		}
	})
	return best
}

// motions sums up how each kind of entity was moved, or how often at which distance from the spot.
func (w *watcher) motions(paces bool) (out []string) {
	c, seen := w.c, map[string]map[string]int{}
	c.State(func() {
		types, at, last := map[uint64]string{}, map[uint64][3]float32{}, map[uint64]int64{}
		for i, r := range c.recs {
			count := func(id uint64, format string, a ...any) {
				if i < w.moved {
					return
				}
				t := types[id]
				if seen[t] == nil {
					seen[t] = map[string]int{}
				}
				seen[t][fmt.Sprintf(format, a...)]++
			}
			switch pk := r.Pk.(type) {
			case *packet.StartGame:
				types[pk.EntityRuntimeID] = "you"
			case *packet.AddActor:
				types[pk.EntityRuntimeID], at[pk.EntityRuntimeID] = strings.TrimPrefix(pk.EntityType, "minecraft:"), pk.Position
			case *packet.AddItemActor:
				types[pk.EntityRuntimeID], at[pk.EntityRuntimeID] = "item", pk.Position
			case *packet.AddPlayer:
				types[pk.EntityRuntimeID] = "player"
			case *packet.MoveActorAbsolute:
				at[pk.EntityRuntimeID] = pk.Position
				count(pk.EntityRuntimeID, "absolute flags %d", pk.Flags)
			case *packet.MoveActorDelta:
				what, p := "", at[pk.EntityRuntimeID]
				for k, f := range []protocol.Optional[float32]{pk.PositionX, pk.PositionY, pk.PositionZ, pk.RotationX, pk.RotationY, pk.RotationYHead} {
					v, ok := f.Value()
					if ok {
						what += "xyzpwh"[k : k+1]
						if k < 3 {
							p[k] = v
						}
					}
				}
				at[pk.EntityRuntimeID] = p
				if paces {
					after := min(9, (r.Ms-last[pk.EntityRuntimeID]+25)/50)
					far := 5 * math.Round(math.Hypot(float64(p[0]-w.spot[0]), float64(p[2]-w.spot[1]))/5)
					count(pk.EntityRuntimeID, "in %d ticks after %d at %.0f blocks", pk.Ticks, after, far)
				} else {
					count(pk.EntityRuntimeID, "delta %s ground %v force %v %v %v ticks %d", what, pk.OnGround, pk.ForceMove, pk.ForceMoveLocalEntity, pk.ForceCompletion, pk.Ticks)
				}
				last[pk.EntityRuntimeID] = r.Ms
			case *packet.SetActorMotion:
				count(pk.EntityRuntimeID, "motion")
				if i >= w.moved {
					v, p := pk.Velocity, at[pk.EntityRuntimeID]
					if n := len(seen[types[pk.EntityRuntimeID]]); n < 40 {
						count(pk.EntityRuntimeID, "at %d: motion %.3f %.3f %.3f, last seen at %.2f %.2f %.2f", (r.Ms-c.recs[0].Ms)/50, v[0], v[1], v[2], p[0], p[1], p[2])
					}
				}
			}
		}
		w.moved = len(c.recs)
	})
	for t, all := range seen {
		var said []string
		for what, n := range all {
			said = append(said, fmt.Sprintf("%d %s", n, what))
		}
		sort.Strings(said)
		out = append(out, t+": "+strings.Join(said, "; "))
	}
	sort.Strings(out)
	return
}

func (w *watcher) list() (out []string) {
	if w.types == nil {
		w.types, w.uniq = map[uint64]string{}, map[int64]uint64{}
		w.flags, w.keys = map[uint64][2]int64{}, map[uint64]map[uint32]string{}
		w.attrs = map[uint64]map[string]string{}
	}
	c := w.c
	last, times := "", 1
	var start int64
	add := func(r Rec, format string, a ...any) {
		line := fmt.Sprintf(format, a...)
		if line == last {
			times++
			return
		}
		if times > 1 {
			out[len(out)-1] += fmt.Sprintf(" (%d times)", times)
		}
		last, times = line, 1
		out = append(out, fmt.Sprintf("%4d %s", (r.Ms-start)/50, line))
	}
	at := func(p [3]float32) string { return fmt.Sprintf("%.2f %.2f %.2f", p[0], p[1], p[2]) }
	c.State(func() {
		for i, r := range c.recs[w.mark:] {
			if i == 0 {
				start = r.Ms
			}
			var meta protocol.EntityMetadata
			var id uint64
			switch pk := r.Pk.(type) {
			case *packet.LevelSoundEvent:
				who := strings.TrimPrefix(pk.EntityType, "minecraft:")
				if !strings.HasPrefix(fmt.Sprint(pk.SoundType), "step") && who != "player" {
					add(r, "sound %s/%v data %d baby %v", who, pk.SoundType, pk.ExtraData, pk.BabyMob)
				}
			case *packet.PlaySound:
				add(r, "playsound %s volume %.2f pitch %.2f", pk.SoundName, pk.Volume, pk.Pitch)
			case *packet.LevelEvent:
				add(r, "level event %d data %d at %s", pk.EventType, pk.EventData, at(pk.Position))
			case *packet.LevelEventGeneric:
				add(r, "level event %d %s", pk.EventID, genericEvent(pk.SerialisedEventData))
			case *packet.SpawnParticleEffect:
				add(r, "particle %s at %s", pk.ParticleName, at(pk.Position))
			case *packet.ActorEvent:
				if t := w.types[pk.EntityRuntimeID]; t != "" {
					add(r, "%s event %d data %d", t, pk.EventType, pk.EventData)
				} else if pk.EntityRuntimeID == c.RuntimeID && pk.EventType == packet.ActorEventHurt {
					add(r, "you are hurt, cause %d", pk.EventData)
				}
			case *packet.SetActorMotion:
				// How others move shows in where they are.
				if pk.EntityRuntimeID == c.RuntimeID {
					v := pk.Velocity
					add(r, "you are thrown %.3f %.3f %.3f", v[0], v[1], v[2])
				}
			case *packet.Animate:
				if t := w.types[pk.EntityRuntimeID]; t != "" {
					add(r, "%s swing %d", t, pk.ActionType)
				}
			case *packet.AnimateEntity:
				add(r, "animate %s controller %s", pk.Animation, pk.Controller)
			case *packet.MobEquipment:
				if t := w.types[pk.EntityRuntimeID]; t != "" {
					add(r, "%s holds %s", t, c.itemName(pk.NewItem.Stack.NetworkID))
				}
			case *packet.MobEffect:
				add(r, "effect %d on %s for %d amplifier %d", pk.EffectType, w.types[pk.EntityRuntimeID], pk.Duration, pk.Amplifier)
			case *packet.BossEvent:
				add(r, "boss event %d %q health %.2f colour %d overlay %d", pk.EventType, pk.BossBarTitle, pk.HealthPercentage, pk.Colour, pk.Overlay)
			case *packet.UpdateAttributes:
				t := w.types[pk.EntityRuntimeID]
				if t == "" {
					continue
				}
				for _, a := range pk.Attributes {
					if v := w.attribute(pk.EntityRuntimeID, a.Name, a.Value, a.Max); v != "" {
						add(r, "%s %s", t, v)
					}
				}
			case *packet.SyncActorProperty:
				if text := fmt.Sprint(pk.PropertyData); strings.Contains(text, os.Getenv("MOBWATCH_PROPERTIES")) && os.Getenv("MOBWATCH_PROPERTIES") != "" {
					add(r, "properties %s", text)
				}
			case *packet.AddActor:
				t := strings.TrimPrefix(pk.EntityType, "minecraft:")
				w.types[pk.EntityRuntimeID], w.uniq[pk.EntityUniqueID] = t, pk.EntityRuntimeID
				add(r, "add %s at %s", t, at(pk.Position))
				for _, a := range pk.Attributes {
					if v := w.attribute(pk.EntityRuntimeID, a.Name, a.Value, a.Max); v != "" {
						add(r, "%s %s", t, v)
					}
				}
				for _, p := range pk.EntityProperties.IntegerProperties {
					add(r, "%s property %d = %d", t, p.Index, p.Value)
				}
				for _, p := range pk.EntityProperties.FloatProperties {
					add(r, "%s property %d = %.2f", t, p.Index, p.Value)
				}
				meta, id = pk.EntityMetadata, pk.EntityRuntimeID
			case *packet.SetActorData:
				t := w.types[pk.EntityRuntimeID]
				if t == "" {
					continue
				}
				for _, p := range pk.EntityProperties.IntegerProperties {
					add(r, "%s property %d = %d", t, p.Index, p.Value)
				}
				for _, p := range pk.EntityProperties.FloatProperties {
					add(r, "%s property %d = %.2f", t, p.Index, p.Value)
				}
				meta, id = pk.EntityMetadata, pk.EntityRuntimeID
			case *packet.RemoveActor:
				if id, ok := w.uniq[pk.EntityUniqueID]; ok {
					add(r, "remove %s", w.types[id])
				}
			}
			if meta != nil {
				for _, line := range w.changes(id, meta) {
					add(r, "%s", line)
				}
			}
		}
		w.mark = len(c.recs)
	})
	if times > 1 {
		out[len(out)-1] += fmt.Sprintf(" (%d times)", times)
	}
	return out
}

// changes lists the flags and values of an entity that are not what they were.
func (w *watcher) changes(id uint64, meta protocol.EntityMetadata) (out []string) {
	t, old := w.types[id], w.flags[id]
	for i, k := range []uint32{protocol.EntityDataKeyFlags, protocol.EntityDataKeyFlagsTwo} {
		v, ok := meta[k].(int64)
		if !ok {
			continue
		}
		var on, off []string
		for b := 0; b < 64; b++ {
			name := entityDataFlagNames[b+64*i]
			if name == "" {
				name = fmt.Sprint(b + 64*i)
			}
			was, is := old[i]&(1<<b) != 0, v&(1<<b) != 0
			if is && !was {
				on = append(on, "+"+name)
			} else if was && !is {
				off = append(off, "-"+name)
			}
		}
		old[i] = v
		if len(on)+len(off) > 0 {
			out = append(out, fmt.Sprintf("%s flags %s", t, strings.Join(append(on, off...), " ")))
		}
	}
	w.flags[id] = old
	if w.keys[id] == nil {
		w.keys[id] = map[uint32]string{}
	}
	var ks []int
	for k := range meta {
		if k != protocol.EntityDataKeyFlags && k != protocol.EntityDataKeyFlagsTwo {
			ks = append(ks, int(k))
		}
	}
	sort.Ints(ks)
	var changed []string
	for _, k := range ks {
		v := fmt.Sprint(meta[uint32(k)])
		old, known := w.keys[id][uint32(k)]
		w.keys[id][uint32(k)] = v
		if old != v && (known || !usual[fmt.Sprintf("%d=%s", k, v)]) {
			if os.Getenv("MOBWATCH_TYPES") != "" {
				v = fmt.Sprintf("%T:%s", meta[uint32(k)], v)
			}
			changed = append(changed, fmt.Sprintf("%s(%d)=%s", entityDataKeyNames[uint32(k)], k, v))
		}
	}
	if len(changed) > 0 {
		out = append(out, t+" "+strings.Join(changed, " "))
	}
	return out
}

// genericEvent shows the data of a LevelEventGeneric: the tags of a compound, without the
// type and name of the compound itself.
func genericEvent(data []byte) string {
	var m map[string]any
	if err := nbt.UnmarshalEncoding(append([]byte{10, 0}, data...), &m, nbt.NetworkLittleEndian); err != nil {
		return err.Error()
	}
	return fmt.Sprint(m)
}

// useInAir uses the held item on nothing: throws a snowball, drinks a potion.
func (c *Client) useInAir() {
	var tx protocol.UseItemTransactionData
	c.State(func() {
		held := protocol.ItemInstance{}
		if inv := c.Inventory[protocol.WindowIDInventory]; c.HeldSlot < len(inv) {
			held = inv[c.HeldSlot]
		}
		tx = protocol.UseItemTransactionData{
			ActionType: protocol.UseItemActionClickAir, TriggerType: protocol.TriggerTypePlayerInput,
			BlockFace: -1, HotBarSlot: int32(c.HeldSlot), HeldItem: held,
			Position: vec3(c.Pos[0], c.Pos[1]+eyeHeight, c.Pos[2]), ClientPrediction: protocol.ClientPredictionSuccess,
		}
	})
	c.Send(&packet.InventoryTransaction{TransactionData: &tx})
}
