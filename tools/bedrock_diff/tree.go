package main

import (
	"fmt"
	"hash/fnv"
	"math"
	"reflect"
	"regexp"
	"sort"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Packets are compared as trees: maps (struct fields, keyed lists), lists and scalars.

// roles turns the entity ids of one recording into names that mean the same on both servers:
// "self" for the client's own player, the user name for other players, "cow#1" for the first
// cow shown, and so on.
type roles struct {
	names  map[uint64]string // by runtime id
	unique map[int64]string  // by unique id
	count  map[string]int
	items  map[int32]string // item names by network id
}

func newRoles() *roles {
	return &roles{names: map[uint64]string{}, unique: map[int64]string{}, count: map[string]int{}, items: map[int32]string{}}
}

// Numbered entities are counted per phase of the script ("cow#1@summon cow" is the first cow
// shown during that phase), so that animals that were around earlier do not shift the numbers.
func (r *roles) add(runtime uint64, unique int64, kind string, numbered bool, phase string) {
	name := kind
	if numbered {
		r.count[kind+"@"+phase]++
		name = fmt.Sprintf("%s#%d", strings.TrimPrefix(kind, "minecraft:"), r.count[kind+"@"+phase])
		if phase != "join" {
			name += "@" + phase
		}
	}
	r.names[runtime] = name
	r.unique[unique] = name
}

// learn notes the entities a packet introduces.
func (r *roles) learn(p packet.Packet, phase string) {
	switch pk := p.(type) {
	case *packet.StartGame:
		r.add(pk.EntityRuntimeID, pk.EntityUniqueID, "self", false, phase)
	case *packet.ItemRegistry:
		for _, it := range pk.Items {
			r.items[int32(it.RuntimeID)] = it.Name
		}
	case *packet.AddPlayer:
		r.add(pk.EntityRuntimeID, pk.AbilityData.EntityUniqueID, "player:"+pk.Username, false, phase)
	case *packet.AddActor:
		r.add(pk.EntityRuntimeID, pk.EntityUniqueID, pk.EntityType, true, phase)
	case *packet.AddItemActor:
		r.add(pk.EntityRuntimeID, pk.EntityUniqueID, "item", true, phase)
	}
}

func (r *roles) runtime(id uint64) string {
	if n, ok := r.names[id]; ok {
		return n
	}
	if id == 0 {
		return "none"
	}
	return "unknown-entity"
}

func (r *roles) uniqueID(id int64) string {
	if n, ok := r.unique[id]; ok {
		return n
	}
	if id == 0 || id == -1 {
		return "none"
	}
	return "unknown-entity"
}

var entityIDField = regexp.MustCompile(`^(Entity|Actor|Player|Target|Owner|Rider|Ridden|Riding|Leash|Attacker|Collector|Taker|Item|Vehicle|From|To|Villager)\w*(RuntimeID|UniqueID)$|^(EntityRuntimeIDs?|EntityUniqueID|ActorUniqueID|UniqueID)$`)

var optionalType = regexp.MustCompile(`^Optional\[`)

// toTree converts a decoded packet (or any value in it) to a tree.
func toTree(v reflect.Value, r *roles, field string) any {
	if !v.IsValid() {
		return nil
	}
	t := v.Type()
	switch m := v.Interface().(type) {
	case protocol.EntityMetadata:
		return metadataTree(m, r)
	case fmt.Stringer:
		if t.Kind() == reflect.Array && t.Elem().Kind() == reflect.Uint8 {
			if field == "GroupHandle" {
				return "a-waypoint" // the server makes these up
			}
			return m.String() // UUIDs
		}
	}
	switch t.Kind() {
	case reflect.Bool:
		return v.Bool()
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64:
		if entityIDField.MatchString(field) && t.Kind() == reflect.Int64 {
			return r.uniqueID(v.Int())
		}
		return v.Int()
	case reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64:
		if entityIDField.MatchString(field) && t.Kind() == reflect.Uint64 {
			return r.runtime(v.Uint())
		}
		return int64(v.Uint())
	case reflect.Float32, reflect.Float64:
		return v.Float()
	case reflect.String:
		return v.String()
	case reflect.Pointer, reflect.Interface:
		if v.IsNil() {
			return nil
		}
		return toTree(v.Elem(), r, field)
	case reflect.Slice, reflect.Array:
		if t.Elem().Kind() == reflect.Uint8 {
			b := make([]byte, v.Len())
			reflect.Copy(reflect.ValueOf(b), v)
			return bytesTree(b)
		}
		out := make([]any, v.Len())
		for i := range out {
			out[i] = toTree(v.Index(i), r, field)
		}
		return keyed(out)
	case reflect.Map:
		out := map[string]any{}
		for _, k := range v.MapKeys() {
			out[fmt.Sprint(k.Interface())] = toTree(v.MapIndex(k), r, "")
		}
		return out
	case reflect.Struct:
		if optionalType.MatchString(t.Name()) {
			res := v.MethodByName("Value").Call(nil)
			if !res[1].Bool() {
				return nil
			}
			return toTree(res[0], r, field)
		}
		out := map[string]any{}
		exported := 0
		for i := 0; i < t.NumField(); i++ {
			f := t.Field(i)
			if !f.IsExported() {
				continue
			}
			exported++
			sub := toTree(v.Field(i), r, f.Name)
			if f.Anonymous {
				if m, ok := sub.(map[string]any); ok {
					for k, x := range m {
						out[k] = x
					}
					continue
				}
			}
			out[f.Name] = sub
		}
		if exported == 0 && t.NumField() > 0 {
			return fmt.Sprint(v.Interface())
		}
		if t.Name() == "ItemType" || t.Name() == "ItemStack" {
			// Items are compared by name: the numeric ids are each server's own.
			if id, ok := out["NetworkID"].(int64); ok {
				if name, known := r.items[int32(id)]; known {
					out["NetworkID"] = name
				} else if id != 0 {
					out["NetworkID"] = fmt.Sprintf("unknown item %d", id)
				}
			}
		}
		return out
	}
	return fmt.Sprint(v.Interface())
}

func bytesTree(b []byte) any {
	if len(b) <= 48 {
		return fmt.Sprintf("0x%x", b)
	}
	h := fnv.New32a()
	h.Write(b)
	return fmt.Sprintf("%d bytes (hash %08x)", len(b), h.Sum32())
}

// keyed turns a list of structs that all carry a distinct name-like field into a map keyed
// by it, so that lists such as attributes, game rules or item entries are compared entry by
// entry whatever their order.
func keyed(list []any) any {
	if len(list) == 0 {
		return list
	}
	// Creative inventory entries: by item, in the order the same item repeats.
	if first, ok := list[0].(map[string]any); ok {
		if _, creative := first["CreativeItemNetworkID"]; creative && first["Item"] != nil {
			out := map[string]any{}
			for _, e := range list {
				m, _ := e.(map[string]any)
				it, _ := m["Item"].(map[string]any)
				base := fmt.Sprintf("@%v/%v", it["NetworkID"], it["MetadataValue"])
				k := base
				for n := 2; ; n++ {
					if _, dup := out[k]; !dup {
						break
					}
					k = fmt.Sprintf("%s~%d", base, n)
				}
				// The order is part of the list: the ids count up from one.
				m["Place"] = m["CreativeItemNetworkID"]
				delete(m, "CreativeItemNetworkID")
				out[k] = m
			}
			return out
		}
	}
	// Creative groups: in the order the items name them by.
	if first, ok := list[0].(map[string]any); ok && first["Category"] != nil && first["Icon"] != nil {
		for i, e := range list {
			if m, isMap := e.(map[string]any); isMap {
				m["Place"] = int64(i)
			}
		}
	}
	for _, key := range []string{"Name", "Identifier", "Username", "RecipeID", "Type"} {
		out := map[string]any{}
		ok := true
		for _, e := range list {
			m, isMap := e.(map[string]any)
			if !isMap {
				ok = false
				break
			}
			k, has := m[key]
			if !has {
				ok = false
				break
			}
			ks := "@" + fmt.Sprint(k)
			for n := 2; ; n++ {
				if _, dup := out[ks]; !dup {
					break
				}
				if key != "Name" {
					ok = false
					break
				}
				ks = fmt.Sprintf("@%v~%d", k, n)
			}
			if !ok {
				break
			}
			out[ks] = e
		}
		if ok {
			return out
		}
	}
	return list
}

// metadataTree names entity data keys and spells out the flags.
func metadataTree(m protocol.EntityMetadata, r *roles) any {
	out := map[string]any{}
	for k, v := range m {
		name, ok := entityDataKeyNames[k]
		if !ok {
			name = fmt.Sprintf("Key%d", k)
		}
		switch k {
		case protocol.EntityDataKeyFlags, protocol.EntityDataKeyFlagsTwo:
			bits, _ := v.(int64)
			flags := map[string]any{}
			for i := 0; i < 64; i++ {
				if bits&(1<<i) == 0 {
					continue
				}
				n := i
				if k == protocol.EntityDataKeyFlagsTwo {
					n += 64
				}
				fn, ok := entityDataFlagNames[n]
				if !ok {
					fn = fmt.Sprintf("Flag%d", n)
				}
				flags[fn] = true
			}
			for fk, fv := range flags {
				out["Flag."+fk] = fv
			}
			continue
		case protocol.EntityDataKeyOwner, protocol.EntityDataKeyTarget, protocol.EntityDataKeyLeashHolder:
			if id, ok := v.(int64); ok {
				out[name] = r.uniqueID(id)
				continue
			}
		}
		out[name] = toTree(reflect.ValueOf(v), r, "")
	}
	return out
}

// Diff is one difference between what the reference server and Flint sent.
type Diff struct {
	Scenario, Phase, Packet, Key string
	Path                         string
	Kind                         string // value, missing (not on Flint), extra (only on Flint), count, strict, check, order
	BDS, Flint                   string
}

// ID is the full name of the difference, which expected_diffs.txt patterns match.
func (d Diff) ID() string {
	s := d.Scenario + "/" + d.Phase + "/" + d.Packet
	if d.Key != "" {
		s += "[" + d.Key + "]"
	}
	if d.Path != "" {
		s += ":" + d.Path
	}
	return s + " (" + d.Kind + ")"
}

// In group names every summoned mob is "mob" and every inventory slot "slot *".
var mobKey = regexp.MustCompile(`[a-z_0-9]+#\d+(@[^ \]]*( [a-z_0-9]+)?)?( #\d+)?`)
var slotKey = regexp.MustCompile(`slot \d+`)
var indexSeg = regexp.MustCompile(`\[\d+\]`)
var keySeg = regexp.MustCompile(`@[^./]+(\.[0-9]+)*`)

// Group is the difference with list indexes and keys blanked, so that the same difference in
// 300 item entries reads as one line.
func (d Diff) Group() string {
	p := indexSeg.ReplaceAllString(d.Path, "[*]")
	p = keySeg.ReplaceAllString(p, "@*")
	if d.Kind == "missing" {
		// Mojang's server sends every entity its whole data table; the keys Flint leaves
		// out read as one difference per packet.
		if i := strings.Index(p, "EntityMetadata."); i >= 0 && !strings.HasPrefix(p[i:], "EntityMetadata.Flag.") {
			p = p[:i] + "EntityMetadata.<keys not sent>"
		}
	}
	phase := d.Phase
	if i := strings.Index(phase, " "); i > 0 {
		phase = phase[:i] + " *" // "give stone", "give bow", ... read as one
	}
	s := d.Scenario + "/" + phase + "/" + d.Packet
	if d.Key != "" {
		s += "[" + mobKey.ReplaceAllString(slotKey.ReplaceAllString(d.Key, "slot *"), "mob$2") + "]"
	}
	if p != "" {
		s += ":" + p
	}
	return s + " (" + d.Kind + ")"
}

func show(v any) string {
	if v == nil {
		return "<none>"
	}
	var s string
	switch x := v.(type) {
	case map[string]any:
		keys := make([]string, 0, len(x))
		for k := range x {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		parts := make([]string, 0, len(keys))
		for _, k := range keys {
			parts = append(parts, k+"="+show(x[k]))
		}
		s = "{" + strings.Join(parts, " ") + "}"
	case []any:
		parts := make([]string, 0, len(x))
		for _, e := range x {
			parts = append(parts, show(e))
		}
		s = "[" + strings.Join(parts, " ") + "]"
	case float64:
		s = fmt.Sprintf("%.5g", x)
	case string:
		s = fmt.Sprintf("%q", x)
	default:
		s = fmt.Sprint(x)
	}
	if len(s) > 160 {
		s = s[:157] + "..."
	}
	return s
}

// diffTrees appends the differences between two trees to out.
func diffTrees(a, b any, path string, base Diff, out *[]Diff) {
	add := func(kind string, x, y any) {
		d := base
		d.Path, d.Kind, d.BDS, d.Flint = path, kind, show(x), show(y)
		*out = append(*out, d)
	}
	switch x := a.(type) {
	case map[string]any:
		y, ok := b.(map[string]any)
		if !ok {
			add("value", a, b)
			return
		}
		keys := map[string]bool{}
		for k := range x {
			keys[k] = true
		}
		for k := range y {
			keys[k] = true
		}
		sorted := make([]string, 0, len(keys))
		for k := range keys {
			sorted = append(sorted, k)
		}
		sort.Strings(sorted)
		for _, k := range sorted {
			sub := k
			if path != "" {
				sub = path + "." + k
			}
			xv, xok := x[k]
			yv, yok := y[k]
			d := base
			d.Path = sub
			switch {
			case !yok:
				d.Kind, d.BDS, d.Flint = "missing", show(xv), "<absent>"
				*out = append(*out, d)
			case !xok:
				d.Kind, d.BDS, d.Flint = "extra", "<absent>", show(yv)
				*out = append(*out, d)
			default:
				diffTrees(xv, yv, sub, base, out)
			}
		}
	case []any:
		y, ok := b.([]any)
		if !ok {
			add("value", a, b)
			return
		}
		if len(x) != len(y) {
			d := base
			d.Path, d.Kind, d.BDS, d.Flint = path+".len", "value", fmt.Sprint(len(x)), fmt.Sprint(len(y))
			*out = append(*out, d)
		}
		for i := 0; i < len(x) && i < len(y); i++ {
			diffTrees(x[i], y[i], fmt.Sprintf("%s[%d]", path, i), base, out)
		}
	case float64:
		y, ok := b.(float64)
		if !ok || !(x == y || math.Abs(x-y) <= 1e-4*math.Max(1, math.Max(math.Abs(x), math.Abs(y))) || math.IsNaN(x) && math.IsNaN(y)) {
			add("value", a, b)
		}
	default:
		if !reflect.DeepEqual(a, b) {
			add("value", a, b)
		}
	}
}
