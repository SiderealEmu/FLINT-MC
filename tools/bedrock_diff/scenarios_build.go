package main

import (
	"fmt"
	"os"
	"regexp"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Every item of the creative inventory that places something is placed: which block (and block
// actor) comes of it, and what the player and a bystander hear and see. The items are taken from
// the creative inventory as the game does, so both servers get the same ones.

// notPlaced are items that place nothing, or what `summon` and `meddle` look at.
var notPlaced = regexp.MustCompile(`(_spawn_egg|_pickaxe|_axe|_shovel|_hoe|_sword|_spear|_helmet|_chestplate|_leggings|_boots|_ingot|_nugget|_dye|_sherd|_template|_banner_pattern|_boat|_raft|minecart|_bundle|_horse_armor|_harness|_nautilus_armor|_bottle|_potion|_disc_.*|_bucket|arrow|potion|enchanted_book|goat_horn|firework_.*|bundle|cushion|_cushion)$`)

// needs is what must be under a plant for it to stay.
func needs(name string) string {
	switch {
	case strings.Contains(name, "seeds") || name == "carrot" || name == "potato" || name == "pitcher_pod":
		return "farmland"
	case name == "nether_wart" || name == "soul_torch":
		return "soul_sand"
	case name == "cactus" || name == "dead_bush" || name == "deadbush" || name == "sugar_cane":
		return "sand"
	case strings.HasPrefix(name, "chorus"):
		return "end_stone"
	case strings.HasPrefix(name, "crimson_") || strings.HasPrefix(name, "warped_") || name == "nether_sprouts":
		return "crimson_nylium"
	case strings.Contains(name, "mushroom"):
		return "mycelium"
	case strings.HasPrefix(name, "mangrove_propagule"):
		return "mud"
	}
	return ""
}

func init() {
	// (Yaw, pitch and how the block is tapped.)
	way := func(name, what string, yaw float32, wall bool) *Scenario {
		return &Scenario{
			Name: name, What: "every item that places a block is placed " + what + " (run with -only; BUILD=\"stairs|door\" picks some, PART=0/4 a quarter of them)",
			Measure: true,
			Spot:    [2]int{2100, 900},
			Run:     func(e *Env) { buildAll(e, yaw, wall, name == "unbuild") },
		}
	}
	scenarios = append(scenarios, way("build", "on the ground", 0, false), way("buildwall", "against a wall", 0, true), way("buildeast", "on the ground, looking east", -90, false), way("unbuild", "on the ground and broken again in creative mode", 0, false))
}

type creative struct {
	name, label string
	id          uint32
	item        protocol.ItemStack
}

func buildAll(e *Env, yaw float32, wall, unbuild bool) {
	a := e.Join("Builder")
	b := e.Join("Bystander")
	sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
	e.Console("gamemode creative Builder")
	e.Console("gamemode creative Bystander")
	e.Place(a, float64(sx)+0.5, float64(sz)+0.5)
	e.Place(b, float64(sx)-5.5, float64(sz)+0.5)
	a.Look(yaw, 30)
	var items []creative
	pick := regexp.MustCompile(os.Getenv("BUILD"))
	part, parts := 0, 1
	fmt.Sscanf(os.Getenv("PART"), "%d/%d", &part, &parts)
	a.State(func() {
		seen := map[string]int{}
		for _, r := range a.recs {
			pk, ok := r.Pk.(*packet.CreativeContent)
			if !ok {
				continue
			}
			for _, it := range pk.Items {
				name := strings.TrimPrefix(a.itemName(it.Item.NetworkID), "minecraft:")
				label := name
				if it.Item.MetadataValue != 0 {
					label += fmt.Sprintf(" %d", it.Item.MetadataValue)
				}
				if seen[label]++; seen[label] > 1 {
					label += fmt.Sprintf(" (%d)", seen[label])
				}
				if it.Item.BlockRuntimeID == 0 && notPlaced.MatchString(name) || !pick.MatchString(name) {
					continue
				}
				items = append(items, creative{name: name, label: label, id: it.CreativeItemNetworkID, item: it.Item})
			}
		}
	})
	// Where things are placed: two rows of four, each with room around it.
	spots := []protocol.BlockPos{{-3, 0, 2}, {-1, 0, 2}, {1, 0, 2}, {3, 0, 2}, {-3, 0, 4}, {-1, 0, 4}, {1, 0, 4}, {3, 0, 4}}
	if wall {
		spots = spots[:4]
	}
	for i, p := range spots {
		if yaw != 0 {
			spots[i] = protocol.BlockPos{sx + p[2], -60, sz + p[0]}
		} else {
			spots[i] = protocol.BlockPos{sx + p[0], -60, sz + p[2]}
		}
	}
	request := int32(-101)
	from, to := len(items)*part/parts, len(items)*(part+1)/parts
	for i := from; i < to; i += len(spots) {
		some := items[i:min(i+len(spots), to)]
		e.Phase(fmt.Sprintf("set up %d", i))
		e.Console("fill %d -60 %d %d -56 %d air", sx-4, sz-5, sx+6, sz+6)
		e.Console("fill %d -61 %d %d -61 %d grass_block", sx-4, sz-5, sx+6, sz+6)
		if wall {
			e.Console("fill %d -60 %d %d -57 %d stone", sx-4, sz+3, sx+4, sz+3)
		}
		e.Console("clear Builder")
		e.Console("kill @e[type=!player]")
		a.Ticks(4)
		e.Console("kill @e[type=!player]")
		a.Send(&packet.Interact{ActionType: packet.InteractActionOpenInventory, TargetEntityRuntimeID: a.RuntimeID})
		a.Ticks(3)
		for n, it := range some {
			if on := needs(it.name); on != "" && !wall {
				e.Console("setblock %d -61 %d %s", spots[n][0], spots[n][2], on)
			}
			request -= 2
			place := &protocol.PlaceStackRequestAction{}
			place.Count = 1
			place.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerCreatedOutput}, Slot: 50, StackNetworkID: request}
			place.Destination = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerHotBar}, Slot: byte(n)}
			a.Send(&packet.ItemStackRequest{Requests: []protocol.ItemStackRequest{{RequestID: request, Actions: []protocol.StackRequestAction{
				&protocol.CraftCreativeStackRequestAction{CreativeItemNetworkID: it.id, NumberOfCrafts: 1},
				&protocol.CraftResultsDeprecatedStackRequestAction{ResultItems: []protocol.StackRequestItem{{Identifier: "minecraft:" + it.name, MetadataValue: it.item.MetadataValue, BlockRuntimeID: it.item.BlockRuntimeID, Count: 1}}, TimesCrafted: 1},
				place,
			}}}})
		}
		// The game puts the item into the slot itself, once the server says which number it has.
		got := 0
		a.WaitFor(40, func() bool {
			got = 0
			inv := a.Inventory[protocol.WindowIDInventory]
			for _, r := range a.Responses {
				n := len(some) - 1 - int(r.RequestID-request)/2
				if r.RequestID > -101 || n < 0 || n >= len(some) || r.RequestID < request {
					continue
				}
				got++
				for _, c := range r.ContainerInfo {
					for _, s := range c.SlotInfo {
						if int(s.Slot) == n && n < len(inv) && s.Count > 0 {
							it := some[n].item
							it.Count = 1
							inv[n] = protocol.ItemInstance{StackNetworkID: s.StackNetworkID, Stack: it}
						}
					}
				}
			}
			return got == len(some)
		})
		a.Send(&packet.ContainerClose{WindowID: 0xff, ContainerType: 0xff})
		a.Ticks(3)
		for n, it := range some {
			at := spots[n]
			a.selectSlot(n)
			a.Ticks(2)
			has := a.inHand()
			ma, mb := a.seq(), b.seq()
			if unbuild {
				if wall {
					panic("not against a wall")
				}
				e.Phase("put down " + it.label)
				a.useBlock(protocol.BlockPos{at[0], at[1] - 1, at[2]}, 1, [3]float32{0.5, 1, 0.5})
				a.Ticks(3)
				ma, mb := a.seq(), b.seq()
				e.Phase(it.label)
				a.QueueBlockAction(protocol.PlayerActionStartBreak, at, 1)
				a.QueueBlockAction(protocol.PlayerActionPredictDestroyBlock, at, 1)
				a.Ticks(5)
				e.Check(it.label+", itself", true, "%s", a.saidOf(ma, 0, nil))
				e.Check(it.label+", bystander", true, "%s", b.saidOf(mb, 0, nil))
				e.Check(it.label+", blocks", true, "%s", b.madeOf(mb, at))
				continue
			}
			e.Phase(it.label)
			if wall {
				a.useBlock(protocol.BlockPos{at[0], at[1] + 1, at[2] + 1}, 2, [3]float32{0.5, 0.75, 0})
				at[1]++
			} else {
				a.useBlock(protocol.BlockPos{at[0], at[1] - 1, at[2]}, 1, [3]float32{0.5, 1, 0.5})
			}
			a.Ticks(4)
			if has == "nothing" {
				e.Check(it.label+", has", true, "%s", has)
			}
			e.Check(it.label+", itself", true, "%s", a.saidOf(ma, 0, nil))
			e.Check(it.label+", bystander", true, "%s", b.saidOf(mb, 0, nil))
			e.Check(it.label+", blocks", true, "%s", b.madeOf(mb, at))
			if strings.Contains(it.name, "fence_gate") || strings.HasSuffix(it.name, "trapdoor") || strings.HasSuffix(it.name, "_door") {
				// (Which way a gate opens shows which way it was put down.)
				mb := b.seq()
				a.useBlock(at, 2, [3]float32{0.5, 0.5, 0})
				a.Ticks(4)
				e.Check(it.label+", clicked", true, "%s", b.madeOf(mb, at))
			}
		}
	}
	e.Phase("clean up")
	e.Console("fill %d -60 %d %d -56 %d air", sx-4, sz-5, sx+6, sz+6)
	e.Console("fill %d -61 %d %d -61 %d grass_block", sx-4, sz-5, sx+6, sz+6)
	e.Console("kill @e[type=!player]")
}
