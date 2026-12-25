package main

import (
	"fmt"
	"os"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Items used on blocks that do something with them: what the player and a bystander hear and
// see, what becomes of the blocks and what is left in the hand.

// tinkerCase is one block and the items used on it, one after another.
type tinkerCase struct {
	java, bedrock string // how each server's setblock spells it ("" for bedrock: the same)
	below         string // what it stands on, when that is not the ground
	items         string // "nothing" is an empty hand; "java=bedrock" where the names differ
	side          bool   // clicked from the side, at its face to the player, not from above
	low           bool   // looks as high as a carpet
}

var tinkerCases = []tinkerCase{
	{java: "campfire", items: "beef beef iron_shovel flint_and_steel"},
	{java: "candle", items: "candle candle flint_and_steel nothing"},
	{java: "cake", items: "candle flint_and_steel"},
	{java: "composter", items: "cake pumpkin_pie wheat_seeds wheat_seeds"},
	{java: "composter[level=8]", bedrock: `composter ["composter_fill_level"=8]`, items: "nothing"},
	{java: "respawn_anchor", items: "glowstone glowstone"},
	{java: "jukebox", items: "music_disc_13 nothing"},
	{java: "beehive[honey_level=5]", bedrock: `beehive ["honey_level"=5]`, items: "shears"},
	{java: "beehive[honey_level=5]", bedrock: `beehive ["honey_level"=5]`, items: "glass_bottle"},
	{java: "sweet_berry_bush[age=3]", bedrock: `sweet_berry_bush ["growth"=3]`, items: "nothing"},
	{java: "lectern", items: "writable_book"},
	{java: "flower_pot", items: "poppy nothing"},
	{java: "bell", items: "nothing", side: true},
	{java: "note_block", bedrock: "noteblock", items: "nothing nothing"},
	{java: "chiseled_bookshelf[facing=north]", bedrock: `chiseled_bookshelf ["direction"=2]`, items: "book nothing", side: true},
	{java: "decorated_pot", items: "stick stick dirt nothing", side: true},
	{java: "oak_shelf[facing=north]", bedrock: `oak_shelf ["minecraft:cardinal_direction"="north"]`, items: "stick nothing", side: true},
	{java: "tnt", items: "flint_and_steel"},
	{java: "tnt", items: "fire_charge"},
	{java: "campfire[lit=false]", bedrock: `campfire ["extinguished"=true]`, items: "fire_charge"},
	{java: "candle[lit=false]", bedrock: "candle", items: "fire_charge"},
	{java: "end_portal_frame", items: "ender_eye"},
	{java: "repeater", bedrock: "unpowered_repeater", items: "nothing nothing", low: true},
	{java: "comparator", bedrock: "unpowered_comparator", items: "nothing nothing", low: true},
	{java: "daylight_detector", items: "nothing nothing", low: true},
	{java: "sea_pickle[waterlogged=false]", bedrock: `sea_pickle ["dead_bit"=true]`, items: "sea_pickle", low: true},
	{java: "snow", bedrock: "snow_layer", items: "snow=snow_layer snow=snow_layer", low: true},
	{java: "turtle_egg", items: "turtle_egg", low: true},
	{java: "pink_petals", items: "pink_petals", low: true},
	{java: "leaf_litter", items: "leaf_litter", low: true},
	{java: "oak_slab", items: "oak_slab", low: true},
	{java: "moss_block", items: "bone_meal"},
	{java: "oak_sapling", below: "dirt", items: "bone_meal"},
	{java: "farmland", items: "wheat_seeds"},
	{java: "farmland", items: "carrot"},
	{java: "soul_sand", items: "nether_wart"},
	{java: "obsidian", items: "end_crystal"},
	{java: "stone", items: "cow_spawn_egg"},
	{java: "stone", items: "water_bucket bucket"},
	{java: "stone", items: "lava_bucket bucket"},
	{java: "stone", items: "powder_snow_bucket"},
	{java: "spawner", bedrock: "mob_spawner", items: "pig_spawn_egg nothing nothing"},
	{java: "spawner", bedrock: "mob_spawner", items: "cave_spider_spawn_egg nothing nothing"},
	{java: "spawner", bedrock: "mob_spawner", items: "spider_spawn_egg nothing nothing"},
	{java: "spawner", bedrock: "mob_spawner", items: "zombie_spawn_egg nothing nothing"},
	{java: "powder_snow", items: "bucket"},
	{java: "stone", items: "cod_bucket"},
	{java: "stone", items: "red_bed=bed"},
	{java: "stone", items: "oak_door=wooden_door"},
	{java: "stone", items: "torch"},
	{java: "stone", items: "redstone"},
	{java: "stone", items: "rail"},
	{java: "stone", items: "lantern"},
	{java: "stone", items: "white_carpet"},
	{java: "stone", items: "scaffolding"},
	{java: "stone", items: "skeleton_skull"},
	{java: "stone", items: "oak_sign"},
	{java: "stone", items: "white_banner=banner"},
	{java: "stone", items: "flint_and_steel"},
	{java: "stone", items: "fire_charge"},
	{java: "stone", items: "ladder", side: true},
	{java: "stone", items: "torch", side: true},
	{java: "stone", items: "anvil"},
	{java: "stone", items: "sand"},
	{java: "stone", items: "slime_block=slime"},
	{java: "stone", items: "amethyst_cluster"},
	{java: "stone", items: "conduit"},
	{java: "dirt", items: "oak_sapling"},
	{java: "dirt", items: "sunflower"},
	{java: "rooted_dirt", bedrock: "dirt_with_roots", items: "iron_hoe"},
	{java: "coarse_dirt", items: "iron_hoe"},
	{java: "cauldron", items: "potion"},
	{java: "loom", items: "nothing"},
	{java: "stonecutter", bedrock: "stonecutter_block", items: "nothing"},
	{java: "ender_chest", items: "nothing"},
	{java: "barrel", items: "nothing"},
	{java: "crafter", items: "nothing"},
	{java: "oak_trapdoor", bedrock: "trapdoor", items: "nothing", low: true},
	{java: "iron_trapdoor", items: "nothing", low: true},
	{java: "copper_trapdoor", items: "nothing", low: true},
	{java: "dragon_egg", items: "nothing"},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "tinker", What: "items used on blocks of all kinds: what is heard, seen, and becomes of them (run with -only)",
		Measure: true,
		Spot:    [2]int{1300, 900},
		Run: func(e *Env) {
			flint := e.Srv.Kind == "flint"
			a := e.Join("Tinker")
			b := e.Join("Onlooker")
			sx, sz := int32(e.Scn.Spot[0]), int32(e.Scn.Spot[1])
			x, z := float64(sx)+0.5, float64(sz)+0.5
			e.Place(a, x, z)
			e.Place(b, x-3, z)
			a.Look(0, 30)
			only := os.Getenv("TINKER")
			on := protocol.BlockPos{sx, -60, sz + 2}
			for _, t := range tinkerCases {
				name, _, _ := strings.Cut(t.java, "[")
				if only != "" && !strings.Contains(" "+only+" ", " "+name+" ") {
					continue
				}
				spec := t.bedrock
				if flint || spec == "" {
					spec = t.java
				}
				y := on[1]
				e.Phase("set up " + name)
				e.Console("fill %d -60 %d %d -57 %d air", on[0]-1, on[2]-1, on[0]+1, on[2]+1)
				if t.below != "" {
					e.Console("setblock %d %d %d %s", on[0], y, on[2], t.below)
					y++
				}
				e.Console("setblock %d %d %d %s", on[0], y, on[2], spec)
				at := protocol.BlockPos{on[0], y, on[2]}
				for i, item := range strings.Fields(t.items) {
					java, bedrock, two := strings.Cut(item, "=")
					give, have := java, java
					if two && !flint {
						give = bedrock
					}
					if two {
						have = bedrock
					}
					e.Console("clear Tinker")
					if item != "nothing" {
						if give == "potion" && flint {
							give = "potion[potion_contents=water]"
						}
						e.Console("give Tinker %s", give)
						got := func() bool { return a.has("minecraft:"+have) >= 0 || a.has("minecraft:"+java) >= 0 }
						a.WaitFor(40, got)
						slot := -1
						a.State(func() {
							if slot = a.has("minecraft:" + have); slot < 0 {
								slot = a.has("minecraft:" + java)
							}
						})
						if slot < 0 {
							e.Check(name+": has "+java, false, "")
							continue
						}
						a.selectSlot(slot)
					}
					a.Ticks(8)
					ma, mb := a.seq(), b.seq()
					e.Phase(fmt.Sprintf("%s %d", name, i+1))
					face, cursor := int32(1), [3]float32{0.5, 1, 0.5}
					switch {
					case t.side:
						face, cursor = 2, [3]float32{0.5, 0.5, 0}
					case t.low:
						cursor[1] = 0.125
					}
					a.useBlock(at, face, cursor)
					a.Ticks(10)
					what := fmt.Sprintf("%s, %d. %s", name, i+1, java)
					e.Check(what+", hand", true, "%s", a.inHand())
					e.Check(what+", itself", true, "%s", a.saidOf(ma, 0, nil))
					e.Check(what+", bystander", true, "%s", b.saidOf(mb, 0, nil))
					e.Check(what+", blocks", true, "%s", b.madeOf(mb, at))
					var window byte
					open := false
					a.State(func() {
						if n := len(a.Opened); n > 0 {
							window, open = a.Opened[n-1].WindowID, true
						}
					})
					if open {
						a.Send(&packet.ContainerClose{WindowID: window})
						a.Ticks(4)
						a.State(func() { a.Opened = nil })
					}
				}
				e.Phase("clean up")
				e.Console("kill @e[type=!player]")
				e.Console("kill @e[type=!player]")
			}
		},
	})
}

// madeOf lists the blocks and block actors a client was told of since mark, by where they
// are from `at`.
func (c *Client) madeOf(mark int, at protocol.BlockPos) string {
	c.mu.Lock()
	defer c.mu.Unlock()
	made := map[string]string{}
	var order []string
	put := func(p protocol.BlockPos, what, is string) {
		k := fmt.Sprintf("%s %d %d %d", what, p[0]-at[0], p[1]-at[1], p[2]-at[2])
		if _, old := made[k]; !old {
			order = append(order, k)
		}
		made[k] = is
	}
	for _, r := range c.recs[mark:] {
		if !r.FromServer {
			continue
		}
		switch p := r.Pk.(type) {
		case *packet.UpdateBlock:
			put(p.Position, fmt.Sprintf("block%d", p.Layer), fmt.Sprintf("%08x", p.NewBlockRuntimeID))
		case *packet.UpdateBlockSynced:
			put(p.Position, "block0", fmt.Sprintf("%08x by %d", p.NewBlockRuntimeID, p.TransitionType))
		case *packet.UpdateSubChunkBlocks:
			for _, u := range p.Blocks {
				is := fmt.Sprintf("%08x", u.BlockRuntimeID)
				if u.SyncedUpdateType != 0 {
					is += fmt.Sprintf(" by %d", u.SyncedUpdateType)
				}
				put(u.BlockPos, "block0", is)
			}
		case *packet.BlockActorData:
			m := map[string]any{}
			for k, v := range p.NBTData {
				if k != "x" && k != "y" && k != "z" {
					m[k] = v
				}
			}
			put(p.Position, "actor", fmt.Sprint(m))
		case *packet.BlockEvent:
			put(p.Position, "event", fmt.Sprintf("%d/%d", p.EventType, p.EventData))
		}
	}
	var out []string
	for _, k := range order {
		out = append(out, k+"="+made[k])
	}
	return strings.Join(out, ", ")
}
