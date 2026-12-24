package main

import (
	"fmt"
	"os"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Items used in the air: thrown, shot, eaten, worn, blown. A bystander hears and sees most of
// it from the server; the player's own game plays much of it by itself.

// wieldCase is one use of an item.
type wieldCase struct {
	item  string // "java=bedrock" where the names differ
	data  int    // Bedrock's number for what Java's `with` says
	with  string // Java components in brackets
	also  string // another item in the inventory
	hold  int    // so many ticks until the hand lets go
	bites bool   // it is eaten or drunk: the game says so itself every 4 ticks
	times int    // used so many times, 10 ticks apart
	count int    // how many are given
	enchs string // an enchantment, "name level"
}

var wieldCases = []wieldCase{
	{item: "egg", count: 2}, {item: "snowball", count: 2}, {item: "ender_pearl", count: 3, times: 2}, {item: "experience_bottle"}, {item: "wind_charge", count: 3, times: 2},
	{item: "splash_potion", with: "[potion_contents=water]"}, {item: "splash_potion", data: 21, with: "[potion_contents=healing]"},
	{item: "splash_potion", data: 14, with: "[potion_contents=swiftness]"}, {item: "lingering_potion", data: 14, with: "[potion_contents=swiftness]"},
	{item: "bow", also: "arrow", hold: 25}, {item: "bow", also: "arrow", hold: 6}, {item: "bow", also: "arrow", hold: 1}, {item: "bow", hold: 25},
	{item: "bow", also: "arrow", hold: 25, enchs: "flame 1"},
	{item: "crossbow", also: "arrow", hold: 30, times: 2}, {item: "crossbow", also: "arrow", hold: 10}, {item: "crossbow", also: "arrow", hold: 30, times: 2, enchs: "multishot 1"},
	{item: "trident", hold: 15}, {item: "trident", hold: 4}, {item: "trident", hold: 15, enchs: "loyalty 3"},
	{item: "fishing_rod", times: 2}, {item: "ender_eye"}, {item: "goat_horn"}, {item: "spyglass", hold: 10}, {item: "firework_rocket"},
	{item: "apple", bites: true}, {item: "dried_kelp", bites: true}, {item: "potion", data: 14, with: "[potion_contents=swiftness]", bites: true},
	{item: "potion", bites: true, with: "[potion_contents=water]"}, {item: "milk_bucket", bites: true}, {item: "honey_bottle", bites: true}, {item: "mushroom_stew", bites: true},
	{item: "chorus_fruit", bites: true}, {item: "ominous_bottle", bites: true}, {item: "golden_apple", bites: true}, {item: "suspicious_stew", bites: true},
	{item: "iron_helmet"}, {item: "elytra"}, {item: "leather_boots"}, {item: "netherite_chestplate", times: 2}, {item: "turtle_helmet"}, {item: "carved_pumpkin"}, {item: "shield"},
	{item: "map=empty_map"}, {item: "writable_book"}, {item: "bundle"}, {item: "brush"}, {item: "warped_fungus_on_a_stick"}, {item: "lead"}, {item: "saddle"}, {item: "stick"},
	{item: "iron_spear", hold: 20}, {item: "mace"}, {item: "totem_of_undying"}, {item: "bucket"}, {item: "glass_bottle"}, {item: "music_disc_13"}, {item: "fire_charge"},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "wield", What: "items used in the air: thrown, shot, eaten, worn: what the player and a bystander hear and see (run with -only; WIELD=\"bow egg\" picks some)",
		Measure: true,
		Spot:    [2]int{1700, 900},
		Run: func(e *Env) {
			flint := e.Srv.Kind == "flint"
			a := e.Join("Wielder")
			b := e.Join("Bystander")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Console("gamemode survival Wielder")
			only := os.Getenv("WIELD")
			for i, t := range wieldCases {
				name, _, _ := strings.Cut(t.item, "=")
				if only != "" && !strings.Contains(" "+only+" ", " "+name+" ") {
					continue
				}
				what := fmt.Sprintf("%d. %s", i+1, name)
				if t.with != "" {
					what += " " + strings.Trim(t.with[strings.IndexByte(t.with, '=')+1:], "]")
				}
				if t.enchs != "" {
					what += " " + t.enchs
				}
				e.Phase("set up " + what)
				e.Console("kill @e[type=!player]")
				e.Console("kill @e[type=!player]")
				e.Console("clear Wielder")
				e.Console("effect %s", map[bool]string{true: "clear Wielder", false: "Wielder clear"}[flint])
				e.Console("fill %d -60 %d %d -57 %d air", sx-4, sz-2, sx+4, sz+7)
				e.Console("fill %d -60 %d %d -57 %d stone", sx-3, sz+7, sx+3, sz+7)
				e.Place(a, x, z)
				e.Place(b, x-3, z)
				a.Look(0, 10)
				if t.bites {
					// Hungry enough to eat anything.
					if flint {
						e.Console("effect give Wielder hunger 3 255 true")
					} else {
						e.Console("effect Wielder hunger 3 255 true")
					}
					a.Ticks(66)
				}
				n := max(t.count, 1)
				java, bedrock, two := strings.Cut(t.item, "=")
				if flint {
					e.Console("give Wielder %s%s %d", java, t.with, n)
				} else {
					if !two {
						bedrock = java
					}
					e.Console("give Wielder %s %d %d", bedrock, n, t.data)
				}
				if t.also != "" {
					e.Console("give Wielder %s 5", t.also)
				}
				slot := -1
				a.WaitFor(40, func() bool {
					if slot = a.has("minecraft:" + java); slot < 0 && two {
						slot = a.has("minecraft:" + bedrock)
					}
					return slot >= 0
				})
				if slot < 0 {
					e.Check(what+": has it", false, "")
					continue
				}
				a.selectSlot(slot)
				a.Ticks(4)
				if t.enchs != "" {
					e.Console("enchant Wielder %s", t.enchs)
				}
				a.Ticks(10)
				var seen uint64
				var before protocol.EntityMetadata
				b.State(func() {
					for id, en := range b.Ents {
						if en.Type == "minecraft:player" || en.Type == "player" {
							seen, before = id, protocol.EntityMetadata{}
							for k, v := range en.Meta {
								before[k] = v
							}
						}
					}
				})
				for try := range max(t.times, 1) {
					ma, mb := a.seq(), b.seq()
					step := what
					if try > 0 {
						step += " again"
					}
					e.Phase(step)
					a.useHeld(t.hold > 0 || t.bites)
					switch {
					case t.bites:
						var id int32
						a.State(func() { id = a.held().Stack.NetworkID })
						for bite := range 8 {
							a.Ticks(4)
							if bite < 7 {
								a.Send(&packet.ActorEvent{EntityRuntimeID: a.RuntimeID, EventType: packet.ActorEventFeed, EventData: id << 16})
							}
						}
						a.useHeld(false)
					case t.hold > 0 && try == 0:
						a.Ticks(t.hold / 2)
						e.Check(step+", meanwhile", true, "%s", b.saidOf(mb, seen, before))
						a.Ticks(t.hold - t.hold/2)
						a.letGo()
					}
					a.Ticks(14)
					e.Check(step+", hand", true, "%s", a.inHand())
					e.Check(step+", itself", true, "%s", a.saidOf(ma, 0, nil))
					e.Check(step+", bystander", true, "%s", b.saidOf(mb, seen, before))
				}
			}
			e.Console("clear Wielder")
		},
	})
}

// letGo ends the use of the held item (a bow shoots).
func (c *Client) letGo() {
	var tx protocol.ReleaseItemTransactionData
	c.State(func() {
		tx = protocol.ReleaseItemTransactionData{
			ActionType: protocol.ReleaseItemActionRelease, HotBarSlot: int32(c.HeldSlot), HeldItem: c.held(),
			HeadPosition: vec3(c.Pos[0], c.Pos[1]+eyeHeight, c.Pos[2]),
		}
	})
	c.Send(&packet.InventoryTransaction{TransactionData: &tx})
}
