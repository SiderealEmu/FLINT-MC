package main

import "strings"

// `/event entity`: what Mojang's mobs do when an operator stirs them. Each line is a mob and the
// events it is told, one after the other.
var stirred = [][]string{
	{"creeper", "minecraft:become_charged", "minecraft:start_exploding", "minecraft:stop_exploding", "minecraft:nothing", "nothing"},
	{"creeper", "minecraft:start_exploding_forced"},
	{"cow<minecraft:entity_born>", "minecraft:ageable_grow_up"},
	{"sheep", "minecraft:on_sheared", "minecraft:on_eat_block", "wololo", "minecraft:ageable_grow_up"},
	{"pig", "minecraft:on_saddled", "minecraft:on_unsaddled", "become_zombie"},
	{"zombie", "minecraft:as_baby", "minecraft:convert_to_drowned"},
	{"husk", "minecraft:convert_to_zombie"},
	{"skeleton", "got_in_powder_snow", "got_out_of_powder_snow", "become_stray_event"},
	{"hoglin", "start_zombification_event", "stop_zombification_event", "become_zombie_event"},
	{"piglin", "start_zombification_event", "stop_zombification_event", "become_zombie_event"},
	{"villager_v2", "minecraft:become_farmer", "minecraft:become_cleric", "become_witch"},
	{"villager_v2", "become_zombie"},
	{"zombie_villager_v2", "villager_converted"},
	{"wolf", "minecraft:become_angry", "minecraft:on_calm", "minecraft:on_tame", "minecraft:ageable_set_baby", "minecraft:ageable_grow_up"},
	{"cat", "minecraft:on_tame"},
	{"parrot", "minecraft:on_tame"},
	{"horse", "minecraft:make_white", "minecraft:make_black", "minecraft:on_tame", "minecraft:horse_saddled", "minecraft:horse_unsaddled"},
	{"donkey", "minecraft:on_tame", "minecraft:on_chest", "minecraft:donkey_saddled"},
	{"llama", "minecraft:on_tame", "minecraft:on_chest", "minecraft:become_angry", "minecraft:on_calm"},
	{"mooshroom", "minecraft:become_brown", "minecraft:ate_poppy", "minecraft:flowerless", "minecraft:become_red", "become_cow"},
	{"pillager", "minecraft:promote_to_illager_captain"},
	{"vindicator", "minecraft:start_johnny", "minecraft:promote_to_illager_captain"},
	{"pufferfish", "minecraft:start_half_puff", "minecraft:start_full_puff", "minecraft:on_deflate", "minecraft:on_normal_puff"},
	{"ravager", "minecraft:become_stunned", "minecraft:start_roar", "minecraft:end_roar"},
	{"shulker", "minecraft:turn_red", "minecraft:turn_white"},
	{"snow_golem", "minecraft:on_sheared"},
	{"bogged", "be_sheared"},
	{"strider", "start_suffocating", "stop_suffocating", "minecraft:on_saddled"},
	{"tnt_minecart", "minecraft:on_prime"},
	{"tnt_minecart", "minecraft:on_instant_prime"},
	{"ender_crystal", "minecraft:crystal_explode"},
	{"tadpole", "ageable_grow_up"},
	{"bee", "collected_nectar", "minecraft:exited_hive", "attacked", "calmed_down", "countdown_to_perish_event", "perish_event"},
	{"panda", "minecraft:panda_lazy", "minecraft:panda_aggressive"},
	{"rabbit", "in_desert", "in_snow"},
	{"frog", "spawn_warm", "spawn_cold"},
	{"goat", "minecraft:born_screamer", "minecraft:born_default"},
	{"armadillo", "minecraft:roll_up", "minecraft:start_peeking", "minecraft:start_unrolling", "minecraft:unroll"},
	{"copper_golem", "minecraft:oxidize_copper", "minecraft:remove_oxidation_layer", "minecraft:wax_on", "minecraft:wax_off", "minecraft:on_take_flower", "minecraft:on_sheared", "minecraft:become_statue"},
	{"creaking", "minecraft:become_hostile", "minecraft:become_neutral", "minecraft:crumble"},
	{"sulfur_cube", "minecraft:become_bouncy", "minecraft:become_hot", "minecraft:on_block_ejected", "minecraft:try_priming"},
	{"tropicalfish", "minecraft:become_clownfish", "minecraft:become_blue_dory"},
	{"turtle", "minecraft:become_pregnant", "minecraft:go_lay_egg", "minecraft:laid_egg"},
	{"sniffer", "on_pregnant", "on_egg_spawned", "on_digging_start"},
	{"wandering_trader", "minecraft:become_scared", "minecraft:start_despawn"},
	{"enderman", "minecraft:become_angry", "minecraft:on_calm"},
	{"zombie_pigman", "minecraft:become_angry", "minecraft:on_calm"},
	{"polar_bear", "minecraft:on_anger", "minecraft:on_calm"},
	{"evocation_illager", "minecraft:start_celebrating", "minecraft:stop_celebrating"},
	{"stray", "change_to_skeleton"},
	{"happy_ghast", "minecraft:on_harnessed", "minecraft:on_unharnessed"},
	{"warden", "on_digging_event"},
	{"slime", "spawn_large", "spawn_small"},
	{"camel", "minecraft:start_sitting", "minecraft:stop_sitting", "minecraft:camel_saddled"},
	{"skeleton_horse", "minecraft:set_trap", "minecraft:spring_trap"},
	{"boat", "minecraft:sink"},
	{"ravager", "minecraft:start_celebrating", "minecraft:stop_celebrating"},
	{"wolf", "minecraft:spawn_wild_striped", "minecraft:spawn_tame_baby"},
	{"villager_v2", "minecraft:start_celebrating", "minecraft:stop_celebrating"},
	{"zombie", "minecraft:start_transforming_into_drowned", "minecraft:stop_transforming"},
	{"blaze", "minecraft:entity_spawned", "minecraft:on_hurt_event"},
	{"fox", "minecraft:ambient_sleep", "minecraft:ageable_grow_up"},
	{"iron_golem", "minecraft:from_player"},
	{"command_block_minecart", "minecraft:command_block_activate"},
	{"player", "minecraft:gain_raid_omen", "minecraft:clear_add_raid_omen", "minecraft:nothing"},
}

// What Java calls some of them.
var stirredJava = map[string]string{
	"villager_v2": "villager", "zombie_villager_v2": "zombie_villager", "ender_crystal": "end_crystal", "tropicalfish": "tropical_fish",
	"zombie_pigman": "zombified_piglin", "evocation_illager": "evoker", "boat": "oak_boat",
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "stirred", What: "an operator stirs mobs with /event: they are charged, shorn, grow up, turn into others",
		Spot:    [2]int{2700, 300},
		Measure: true,
		Run: func(e *Env) {
			o, c := e.Join("Bystander"), e.Join("Typist")
			x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(o, x+3, z)
			e.Place(c, x, z)
			e.Console("op %s", c.Name)
			e.Console("gamemode creative @a")
			c.Ticks(15)
			flint := e.Srv.Kind == "flint"
			for _, l := range stirred {
				if !partOf(l[0]) {
					continue
				}
				mob, spawn, _ := strings.Cut(strings.TrimSuffix(l[0], ">"), "<")
				e.Phase(l[0] + " comes")
				if flint {
					if java, ok := stirredJava[mob]; ok {
						mob = java
					}
					if spawn = " "; strings.Contains(l[0], "born") {
						spawn = " {Age:-24000}"
					}
					if mob != "player" {
						c.Command("summon " + mob + " ~ ~ ~4" + spawn)
					}
				} else if mob != "player" {
					c.Command("summon " + strings.TrimSuffix(mob, "_v2") + " ~ ~ ~4 0 0 " + spawn)
				}
				c.Ticks(8)
				for _, ev := range l[1:] {
					e.Phase(l[0] + " " + strings.TrimPrefix(ev, "minecraft:"))
					near := "r=20"
					if flint {
						near = "distance=..20"
					}
					c.Command("event entity @e[type=" + mob + "," + near + "] " + ev)
					c.Ticks(16)
				}
				e.Phase("between")
				e.Console("kill @e[type=!player]")
				c.Ticks(3)
				e.Console("kill @e[type=!player]")
				e.Console("fill %d -63 %d %d -61 %d dirt", int(x)-4, int(z), int(x)+4, int(z)+9)
				e.Console("fill %d -60 %d %d -56 %d air", int(x)-4, int(z), int(x)+4, int(z)+9)
				c.Ticks(8)
			}
			e.Phase("the end")
			c.Ticks(5)
		},
	})
}
