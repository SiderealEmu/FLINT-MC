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
	case name == "small_dripleaf_block":
		return "clay"
	case name == "end_crystal":
		return "obsidian"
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
	way := func(name, what string, yaw float32, side string) *Scenario {
		return &Scenario{
			Name: name, What: "every item that places a block is placed " + what + " (run with -only; BUILD=\"stairs|door\" picks some, PART=0/4 a quarter of them)",
			Measure: true,
			Spot:    [2]int{2100, 900},
			Run:     func(e *Env) { buildAll(e, yaw, side, map[string]string{"unbuild": "break", "digpace": "dig"}[name]) },
		}
	}
	scenarios = append(scenarios,
		way("build", "on the ground", 0, "ground"),
		way("buildeast", "on the ground, looking east", -90, "ground"),
		way("buildwall", "against a wall", 0, "wall"),
		way("buildceiling", "against a ceiling", 0, "ceiling"),
		way("buildwater", "in water", 0, "water"),
		way("unbuild", "on the ground and broken again in creative mode", 0, "ground"),
		way("digpace", "on the ground and dug at for a moment with seven tools, to see how fast it would give way", 0, "ground"))
}

type creative struct {
	name, label string
	id          uint32
	item        protocol.ItemStack
}

func buildAll(e *Env, yaw float32, side string, then string) {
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
	for _, it := range a.creativeItems() {
		if it.item.BlockRuntimeID == 0 && notPlaced.MatchString(it.name) || !pick.MatchString(it.name) {
			continue
		}
		items = append(items, it)
	}
	// Where things are placed: two rows of four, each with room around it.
	spots := []protocol.BlockPos{{-3, 0, 2}, {-1, 0, 2}, {1, 0, 2}, {3, 0, 2}, {-3, 0, 4}, {-1, 0, 4}, {1, 0, 4}, {3, 0, 4}}
	if side == "wall" {
		spots = spots[:4]
	}
	for i, p := range spots {
		if yaw != 0 {
			spots[i] = protocol.BlockPos{sx + p[2], -60, sz + p[0]}
		} else {
			spots[i] = protocol.BlockPos{sx + p[0], -60, sz + p[2]}
		}
	}
	if then != "" && os.Getenv("BUILD") == "" {
		items = withoutKin(items)
	}
	request := int32(-101)
	from, to := len(items)*part/parts, len(items)*(part+1)/parts
	for i := from; i < to; i += len(spots) {
		some := items[i:min(i+len(spots), to)]
		e.Phase(fmt.Sprintf("set up %d", i))
		e.Console("fill %d -60 %d %d -56 %d air", sx-4, sz-5, sx+6, sz+6)
		e.Console("fill %d -61 %d %d -61 %d grass_block", sx-4, sz-5, sx+6, sz+6)
		switch side {
		case "wall":
			e.Console("fill %d -60 %d %d -57 %d stone", sx-4, sz+3, sx+4, sz+3)
		case "ceiling":
			e.Console("fill %d -57 %d %d -57 %d stone", sx-4, sz+1, sx+4, sz+5)
		case "water":
			e.Console("fill %d -62 %d %d -62 %d dirt", sx-4, sz-5, sx+6, sz+6)
		}
		e.Console("clear Builder")
		e.Console("kill @e[type=!player]")
		a.Ticks(4)
		e.Console("kill @e[type=!player]")
		for n, it := range some {
			on := needs(it.name)
			switch {
			case side == "water":
				if on != "" {
					e.Console("setblock %d -62 %d %s", spots[n][0], spots[n][2], on)
				}
				e.Console("setblock %d -61 %d water", spots[n][0], spots[n][2])
			case side == "wall" && it.name == "cocoa_beans":
				e.Console("setblock %d -59 %d jungle_log", spots[n][0], spots[n][2]+1)
			case side == "ground" && on != "":
				e.Console("setblock %d -61 %d %s", spots[n][0], spots[n][2], on)
			}
		}
		request = a.takeCreative(some, request)
		if then == "dig" {
			digAll(e, a, b, some, spots)
			continue
		}
		for n, it := range some {
			at := spots[n]
			a.selectSlot(n)
			a.Ticks(2)
			has := a.inHand()
			ma, mb := a.seq(), b.seq()
			if then == "break" {
				e.Phase("put down " + it.label)
				a.useBlock(protocol.BlockPos{at[0], at[1] - 1, at[2]}, 1, [3]float32{0.5, 1, 0.5})
				a.Ticks(3)
				ma, mb := a.seq(), b.seq()
				e.Phase(it.label)
				// (Mojang's server does not take a break for real that comes with its start.)
				a.QueueBlockAction(protocol.PlayerActionStartBreak, at, 1)
				a.Ticks(1)
				a.QueueBlockAction(protocol.PlayerActionContinueDestroyBlock, at, 1)
				a.predictBreak(at, 1)
				a.Ticks(5)
				e.Check(it.label+", itself", true, "%s", a.saidOf(ma, 0, nil))
				e.Check(it.label+", bystander", true, "%s", b.saidOf(mb, 0, nil))
				e.Check(it.label+", blocks", true, "%s", b.madeOf(mb, at))
				continue
			}
			e.Phase(it.label)
			switch side {
			case "wall":
				at[1]++
				a.useBlock(protocol.BlockPos{at[0], at[1], at[2] + 1}, 2, [3]float32{0.5, 0.75, 0})
			case "ceiling":
				at[1] = -58
				a.useBlock(protocol.BlockPos{at[0], at[1] + 1, at[2]}, 0, [3]float32{0.5, 0, 0.5})
			default:
				if side == "water" {
					at[1] = -61
				}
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
	e.Console("fill %d -62 %d %d -62 %d dirt", sx-4, sz-5, sx+6, sz+6)
	e.Console("kill @e[type=!player]")
}

// takeCreative takes one of each of these items (nine at most) from the creative list into the
// hotbar, from its first slot on. Requests are numbered down from `request`; the number of the
// last one is returned.
func (c *Client) takeCreative(some []creative, request int32) int32 {
	c.Send(&packet.Interact{ActionType: packet.InteractActionOpenInventory, TargetEntityRuntimeID: c.RuntimeID})
	c.Ticks(3)
	for n, it := range some {
		request -= 2
		place := &protocol.PlaceStackRequestAction{}
		place.Count = 1
		place.Source = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerCreatedOutput}, Slot: 50, StackNetworkID: request}
		place.Destination = protocol.StackRequestSlotInfo{Container: protocol.FullContainerName{ContainerID: protocol.ContainerHotBar}, Slot: byte(n)}
		c.Send(&packet.ItemStackRequest{Requests: []protocol.ItemStackRequest{{RequestID: request, Actions: []protocol.StackRequestAction{
			&protocol.CraftCreativeStackRequestAction{CreativeItemNetworkID: it.id, NumberOfCrafts: 1},
			&protocol.CraftResultsDeprecatedStackRequestAction{ResultItems: []protocol.StackRequestItem{{Identifier: "minecraft:" + it.name, MetadataValue: it.item.MetadataValue, BlockRuntimeID: it.item.BlockRuntimeID, Count: 1}}, TimesCrafted: 1},
			place,
		}}}})
	}
	// The game puts the item into the slot itself, once the server says which number it has.
	got := 0
	c.WaitFor(40, func() bool {
		got = 0
		inv := c.Inventory[protocol.WindowIDInventory]
		for _, r := range c.Responses {
			n := len(some) - 1 - int(r.RequestID-request)/2
			if r.RequestID > -101 || n < 0 || n >= len(some) || r.RequestID < request {
				continue
			}
			got++
			for _, box := range r.ContainerInfo {
				for _, s := range box.SlotInfo {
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
	c.Send(&packet.ContainerClose{WindowID: 0xff, ContainerType: 0xff})
	c.Ticks(3)
	return request
}

// creativeItems is the list the server sent of what a creative player may take.
func (c *Client) creativeItems() (items []creative) {
	c.State(func() {
		seen := map[string]int{}
		for _, r := range c.recs {
			pk, ok := r.Pk.(*packet.CreativeContent)
			if !ok {
				continue
			}
			for _, it := range pk.Items {
				name := strings.TrimPrefix(c.itemName(it.Item.NetworkID), "minecraft:")
				label := name
				if it.Item.MetadataValue != 0 {
					label += fmt.Sprintf(" %d", it.Item.MetadataValue)
				}
				if seen[label]++; seen[label] > 1 {
					label += fmt.Sprintf(" (%d)", seen[label])
				}
				items = append(items, creative{name: name, label: label, id: it.CreativeItemNetworkID, item: it.Item})
			}
		}
	})
	return items
}
