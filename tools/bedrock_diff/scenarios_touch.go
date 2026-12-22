package main

import (
	"fmt"
	"strings"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// touchCase is one look at an entity: what the player holds, what is summoned, and the text
// the interact button should show (the player's own InteractText data).
type touchCase struct {
	what   string
	item   string // given to the player and held ("" for an empty hand)
	summon string // the entity, as Mojang's server names it
	flint  string // the same for Flint ("" when the name is the same)
	event  string // Mojang's server: the spawn event (grown up, a farmer)
	calls  string // Mojang's server: an event run on it once it stands there
	tag    string // Flint: more data for the summoned mob
	hurt   int    // damage dealt to it after it appears (an iron golem to mend)
	want   string
}

// Mojang's server spawns some animals as babies on /summon: the grown-up spawn event keeps
// them adults. Its camels have buttons Flint does not have yet (they are not in Flint), and
// its villagers are not summoned from the console.
var touchCases = []touchCase{
	{what: "a boat", summon: "boat", flint: "oak_boat", want: "action.interact.ride.boat"},
	{what: "a chest boat", summon: "chest_boat", flint: "oak_chest_boat", want: "action.interact.ride.boat"},
	{what: "a minecart", summon: "minecart", want: "action.interact.ride.minecart"},
	{what: "a chest minecart", summon: "chest_minecart", want: "action.interact.opencontainer"},
	{what: "a hopper minecart", summon: "hopper_minecart", want: "action.interact.opencontainer"},
	{what: "a cushion", summon: "cushion", want: "action.interact.ride.cushion"},
	{what: "a pig with a lead", item: "lead", summon: "pig", event: "minecraft:spawn_adult", want: "action.interact.leash"},
	{what: "a pig with nothing", summon: "pig", event: "minecraft:spawn_adult", want: ""},
	{what: "a pig with a saddle", item: "saddle", summon: "pig", event: "minecraft:spawn_adult", want: "action.interact.saddle"},
	{what: "a cow with a bucket", item: "bucket", summon: "cow", event: "minecraft:spawn_adult", want: "action.interact.milk"},
	{what: "a cow with wheat", item: "wheat", summon: "cow", event: "minecraft:spawn_adult", want: "action.interact.feed"},
	{what: "a wandering trader", summon: "wandering_trader", want: "action.interact.trade"},
	{what: "a parrot with seeds", item: "wheat_seeds", summon: "parrot", want: "action.interact.tame"},
	{what: "an armor stand with a helmet", item: "iron_helmet", summon: "armor_stand", want: "action.interact.armorstand.equip"},
	{what: "an armor stand with nothing", summon: "armor_stand", want: ""},
	{what: "a pig with a blank name tag", item: "name_tag", summon: "pig", event: "minecraft:spawn_adult", want: ""},
	{what: "a hurt iron golem with an iron ingot", item: "iron_ingot", summon: "iron_golem", hurt: 40, want: "action.interact.repair"},
	{what: "an unhurt iron golem with an iron ingot", item: "iron_ingot", summon: "iron_golem", want: ""},
	{what: "a dolphin with a cod", item: "cod", summon: "dolphin", want: "action.interact.feed"},
	{what: "a squid with a lead", item: "lead", summon: "squid", want: "action.interact.leash"},
	{what: "a wild horse with nothing", summon: "horse", event: "minecraft:spawn_adult", want: "action.interact.mount"},
	{what: "a tame horse with nothing", summon: "horse", event: "minecraft:spawn_tame_adult", tag: ",Tame:1b", want: "action.interact.ride.horse"},
	{what: "a tame horse with a saddle", item: "saddle", summon: "horse", event: "minecraft:spawn_tame_adult", tag: ",Tame:1b", want: "action.interact.saddle"},
	{what: "a tame horse with horse armour", item: "iron_horse_armor", summon: "horse", event: "minecraft:spawn_tame_adult", tag: ",Tame:1b", want: "action.interact.equiphorsearmor"},
	{what: "a tame horse with a golden carrot", item: "golden_carrot", summon: "horse", event: "minecraft:spawn_tame_adult", tag: ",Tame:1b", want: "action.interact.feed"},
	{what: "a wild llama with nothing", summon: "llama", event: "minecraft:spawn_adult", want: "action.interact.mount"},
	{what: "a tame llama with nothing", summon: "llama", event: "minecraft:spawn_adult", calls: "minecraft:on_tame", tag: ",Tame:1b", want: "action.interact.ride.horse"},
	{what: "a tame llama with a carpet", item: "white_carpet", summon: "llama", event: "minecraft:spawn_adult", calls: "minecraft:on_tame", tag: ",Tame:1b", want: "action.interact.equipcarpet"},
	{what: "a tame llama with a chest", item: "chest", summon: "llama", event: "minecraft:spawn_adult", calls: "minecraft:on_tame", tag: ",Tame:1b", want: "action.interact.attachchest"},
	{what: "a tame llama with a hay bale", item: "hay_block", summon: "llama", event: "minecraft:spawn_adult", calls: "minecraft:on_tame", tag: ",Tame:1b", want: "action.interact.feed"},
	{what: "a tame donkey with a chest", item: "chest", summon: "donkey", event: "minecraft:spawn_tame_adult", tag: ",Tame:1b", want: "action.interact.attachchest"},
	{what: "a camel with nothing", summon: "camel", event: "minecraft:spawn_adult", want: "action.interact.ride.horse"},
	{what: "a camel with a saddle", item: "saddle", summon: "camel", event: "minecraft:spawn_adult", want: "action.interact.saddle"},
	{what: "a camel with a cactus", item: "cactus", summon: "camel", event: "minecraft:spawn_adult", want: "action.interact.feed"},
	{what: "a happy ghast with nothing", summon: "happy_ghast", event: "minecraft:spawn_adult", want: ""},
	{what: "a happy ghast with a harness", item: "white_harness", summon: "happy_ghast", event: "minecraft:spawn_adult", want: "action.interact.equipharness"},
	{what: "a wild nautilus with nothing", summon: "nautilus", event: "minecraft:spawn_wild_adult", want: ""},
	{what: "a wild nautilus with a pufferfish", item: "pufferfish", summon: "nautilus", event: "minecraft:spawn_wild_adult", want: "action.interact.tame"},
	{what: "a tame nautilus with nothing", summon: "nautilus", event: "minecraft:spawn_tame_adult", tag: ",Owner:[I;0,0,0,1]", want: "action.interact.ride.horse"},
	{what: "a tame nautilus with a saddle", item: "saddle", summon: "nautilus", event: "minecraft:spawn_tame_adult", tag: ",Owner:[I;0,0,0,1]", want: "action.interact.saddle"},
	{what: "a tame nautilus with nautilus armour", item: "iron_nautilus_armor", summon: "nautilus", event: "minecraft:spawn_tame_adult", tag: ",Owner:[I;0,0,0,1]", want: "action.interact.equipnautilusarmor"},
	{what: "a tame nautilus with a cod", item: "cod", summon: "nautilus", event: "minecraft:spawn_tame_adult", tag: ",Owner:[I;0,0,0,1]", want: "action.interact.feed"},
	{what: "a snow golem with shears", item: "shears", summon: "snow_golem", want: "action.interact.shear"},
	{what: "a mooshroom with a bowl", item: "bowl", summon: "mooshroom", event: "minecraft:become_red_adult", want: "action.interact.moostew"},
	{what: "a mooshroom with shears", item: "shears", summon: "mooshroom", event: "minecraft:become_red_adult", want: "action.interact.mooshear"},
	{what: "a panda with bamboo", item: "bamboo", summon: "panda", event: "minecraft:ageable_grow_up", want: "action.interact.feed"},
	{what: "a rabbit with a carrot", item: "carrot", summon: "rabbit", want: "action.interact.feed"},
	{what: "a bee with a poppy", item: "poppy", summon: "bee", event: "minecraft:spawn_adult", want: "action.interact.feed"},
	{what: "an axolotl with a bucket of tropical fish", item: "tropical_fish_bucket", summon: "axolotl", want: "action.interact.feed"},
	{what: "an allay with dirt", item: "dirt", summon: "allay", want: "action.interact.allay"},
	{what: "a frog with a slime ball", item: "slime_ball", summon: "frog", want: "action.interact.feed"},
	{what: "a tadpole with a slime ball", item: "slime_ball", summon: "tadpole", want: "action.interact.feed"},
	{what: "a goat with a bucket", item: "bucket", summon: "goat", event: "minecraft:ageable_grow_up", want: "action.interact.milk"},
	{what: "a goat with wheat", item: "wheat", summon: "goat", event: "minecraft:ageable_grow_up", want: "action.interact.feed"},
	{what: "an armadillo with a brush", item: "brush", summon: "armadillo", event: "minecraft:spawn_adult", want: "action.interact.brush"},
	{what: "an armadillo with a spider eye", item: "spider_eye", summon: "armadillo", event: "minecraft:spawn_adult", want: "action.interact.feed"},
	{what: "a copper golem with honeycomb", item: "honeycomb", summon: "copper_golem", want: "action.interact.wax_on"},
	{what: "a rusty copper golem with an axe", item: "iron_axe", summon: "copper_golem", calls: "minecraft:oxidize_copper", tag: `,weather_state:"exposed"`, want: "action.interact.scrape"},
	{what: "a waxed copper golem with an axe", item: "iron_axe", summon: "copper_golem", calls: "minecraft:wax_on", tag: `,next_weather_age:-2L`, want: "action.interact.wax_off"},
	{what: "a copper golem's flower with shears", item: "shears", summon: "copper_golem", calls: "minecraft:on_take_flower", tag: `,equipment:{saddle:{id:"minecraft:poppy",count:1}}`, want: "action.interact.shear"},
	{what: "a sniffer with torchflower seeds", item: "torchflower_seeds", summon: "sniffer", event: "minecraft:spawn_adult", want: "action.interact.feed"},
	{what: "a sheep with red dye", item: "red_dye", summon: "sheep", want: "action.interact.dye"},
	{what: "a stray cat with a cod", item: "cod", summon: "cat", event: "minecraft:spawn_wild_adult", want: "action.interact.tame"},
	{what: "a bogged with shears", item: "shears", summon: "bogged", want: "action.interact.shear"},
	{what: "a piglin with a gold ingot", item: "gold_ingot", summon: "piglin", want: "action.interact.barter"},
	{what: "a cow with a cow spawn egg", item: "cow_spawn_egg", summon: "cow", event: "minecraft:spawn_adult", want: "action.interact.spawn_egg_baby"},
	{what: "a zombie with a zombie spawn egg", item: "zombie_spawn_egg", summon: "zombie", want: "action.interact.spawn_egg_baby"},
	{what: "a cow with a pig spawn egg", item: "pig_spawn_egg", summon: "cow", event: "minecraft:spawn_adult", want: ""},
	{what: "a bee with a wither rose", item: "wither_rose", summon: "bee", event: "minecraft:spawn_adult", want: "action.interact.feed"},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "touch", What: "the interact button touch screens show when the player looks at a vehicle, a cushion or a mob",
		Mobs: []string{"boat", "chest_boat", "minecart", "chest_minecart", "hopper_minecart", "cushion", "pig", "cow", "wandering_trader", "parrot", "armor_stand", "iron_golem", "snow_golem", "dolphin", "squid", "horse", "donkey", "llama", "camel", "happy_ghast", "nautilus", "mooshroom", "panda", "rabbit", "bee", "axolotl", "frog", "tadpole", "allay", "sheep", "cat", "bogged", "piglin", "zombie"},
		// The checks compare the button; the mobs themselves move on Mojang's server and stand
		// still on Flint (NoAI), so no packet is compared field by field ("Interact" is one
		// no server sends).
		Packets: []string{"Interact"},
		Spot:    [2]int{640, 360},
		Run: func(e *Env) {
			c := e.Join("Toucher")
			sx, sz := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(c, sx, sz)
			c.Ticks(20)
			flint := e.Srv.Kind == "flint"
			e.Cmd("gamerule domobspawning false")
			for i, tc := range touchCases {
				e.Phase(fmt.Sprintf("t%d", i))
				e.Console("clear Toucher")
				if tc.item != "" {
					e.Console("give Toucher %s", tc.item)
					c.WaitFor(40, func() bool { return c.has("minecraft:"+tc.item) >= 0 })
					if s := c.has("minecraft:" + tc.item); s >= 0 {
						c.selectSlot(s)
					}
				}
				name := tc.summon
				if flint && tc.flint != "" {
					name = tc.flint
				}
				// Each one a little to the east, two blocks in front of the player.
				ex := sx + 2
				if flint {
					e.Console("summon %s %.1f -60 %.1f {NoAI:1b,Tags:[\"touch\"]%s}", name, ex, sz, tc.tag)
				} else {
					if tc.event != "" {
						e.Console("summon %s %.1f -60 %.1f 0 0 %s", name, ex, sz, tc.event)
					} else {
						e.Console("summon %s %.1f -60 %.1f", name, ex, sz)
					}
				}
				var target uint64
				var tpos mgl32.Vec3
				seen := c.WaitFor(40, func() bool {
					for id, en := range c.Ents {
						if strings.TrimPrefix(en.Type, "minecraft:") == tc.summon || strings.TrimPrefix(en.Type, "minecraft:") == name {
							target, tpos = id, en.Pos
							return true
						}
					}
					return false
				})
				if !seen {
					e.Check(tc.what+": appears", false, "")
					continue
				}
				if tc.hurt > 0 {
					if flint {
						e.Console("damage @e[tag=touch,limit=1] %d", tc.hurt)
					} else {
						e.Console("damage @e[type=%s] %d", tc.summon, tc.hurt)
					}
				}
				if tc.calls != "" && !flint {
					e.Console("event entity @e[type=%s] %s", tc.summon, tc.calls)
				}
				c.Ticks(5)
				c.Send(&packet.Interact{ActionType: packet.InteractActionMouseOverEntity, TargetEntityRuntimeID: target,
					Position: protocol.Option(mgl32.Vec3{tpos[0], tpos[1] + 0.3, tpos[2]})})
				var got any
				c.WaitFor(20, func() bool {
					got = c.Meta[protocol.EntityDataKeyInteractText]
					return got == tc.want || (tc.want == "" && (got == nil || got == ""))
				})
				c.Ticks(2)
				if got == nil {
					got = ""
				}
				// Beside the text Mojang's server sends key 141 (a byte): 0 with a button,
				// 2 without one.
				var beside any
				c.State(func() { beside = c.Meta[141] })
				wantBeside := uint8(0)
				if tc.want == "" {
					wantBeside = 2
				}
				e.Check(tc.what+": the button says "+fmt.Sprintf("%q", tc.want), got == tc.want && (beside == nil || beside == wantBeside), "got %q (key 141: %v)", got, beside)
				// Looking away clears it.
				c.Send(&packet.Interact{ActionType: packet.InteractActionMouseOverEntity, TargetEntityRuntimeID: 0})
				c.Ticks(3)
				if flint {
					e.Console("kill @e[tag=touch]")
				} else {
					e.Console("kill @e[type=%s]", tc.summon)
				}
				c.WaitFor(20, func() bool { _, ok := c.Ents[target]; return !ok })
				e.Console("kill @e[type=item]")
				c.Ticks(3)
			}
		},
	})
}
