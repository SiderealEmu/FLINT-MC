package main

// The commands that Bedrock has and Java has not, as an operator types them, with somebody
// standing by.
var ownCommands = [][2]string{
	{"shake", "camerashake add @s 0.5 1.5 rotational"},
	{"shake all", "camerashake add @a 1 2"},
	{"shake much", "camerashake add @s 9 1"},
	{"shake plain", "camerashake add @s"},
	{"shake stop", "camerashake stop @s"},
	{"shake stop all", "camerashake stop"},
	{"fog", "fog @s push minecraft:fog_hell mine"},
	{"fog two", "fog @a push minecraft:fog_ocean two"},
	{"fog wrong", "fog @s push fog_hell mine"},
	{"fog pop", "fog @s pop two"},
	{"fog remove", "fog @s remove mine"},
	{"fog none", "fog @s remove nothing"},
	{"fog end", "fog @a remove two"},
	{"hud", "hud @s hide hotbar"},
	{"hud more", "hud @s hide health"},
	{"hud all", "hud @s hide all"},
	{"hud bare", "hud @s hide"},
	{"hud reset", "hud @s reset all"},
	{"hud reset one", "hud @s reset paperdoll"},
	{"input off", "inputpermission set @s jump disabled"},
	{"input off two", "inputpermission set @s camera disabled"},
	{"input ask", "inputpermission query @s jump"},
	{"input ask state", "inputpermission query @s jump enabled"},
	{"input on", "inputpermission set @s jump enabled"},
	{"input on two", "inputpermission set @s camera enabled"},
	{"input move", "inputpermission set @s movement disabled"},
	{"input move on", "inputpermission set @s movement enabled"},
	{"music", "music play music.game 0.5 1 loop"},
	{"music queue", "music queue music.game.end"},
	{"music volume", "music volume 0.3"},
	{"music stop", "music stop 2"},
	{"animation", "playanimation @s animation.player.sleeping"},
	{"animation full", "playanimation @s animation.creeper.swelling walk 0.5 query.is_sneaking mine"},
	{"raw title", `titleraw @s title {"rawtext":[{"text":"Hello "},{"selector":"@s"}]}`},
	{"raw subtitle", `titleraw @s subtitle {"rawtext":[{"text":"there"}]}`},
	{"raw bar", `titleraw @s actionbar {"rawtext":[{"translate":"item.apple.name"}]}`},
	{"raw times", "titleraw @s times 5 20 5"},
	{"raw clear", "titleraw @s clear"},
	{"raw reset", "titleraw @s reset"},
	{"rain", "toggledownfall"},
	{"rain ends", "toggledownfall"},
	{"day locked", "daylock true"},
	{"day goes on", "daylock false"},
	{"always day", "alwaysday"},
	{"always day ends", "alwaysday false"},
	{"spawn point", "spawnpoint @s ~ ~ ~"},
	{"no spawn point", "clearspawnpoint @s"},
	{"no spawn point again", "clearspawnpoint"},
	{"test for", "testfor @a"},
	{"test for none", "testfor @e[type=wither]"},
	{"test block", "testforblock ~ ~-1 ~ grass_block"},
	{"test block wrong", "testforblock ~ ~-1 ~ stone"},
	{"test blocks", "testforblocks ~ ~-1 ~ ~1 ~-1 ~1 ~ ~-1 ~"},
	{"test blocks wrong", "testforblocks ~ ~-1 ~ ~1 ~-1 ~1 ~ ~ ~"},
	{"replace", "replaceitem entity @s slot.hotbar 2 apple 3"},
	{"replace keep", "replaceitem entity @s slot.hotbar 2 keep stick 1"},
	{"replace armour", "replaceitem entity @s slot.armor.head 0 iron_helmet"},
	{"replace off", "replaceitem entity @s slot.weapon.offhand 0 shield"},
	{"replace nothing", "replaceitem entity @s slot.armor.head 0 air"},
	{"area", "tickingarea add ~ ~ ~ ~16 ~ ~16 here"},
	{"area circle", "tickingarea add circle ~ ~ ~ 2 round"},
	{"areas", "tickingarea list"},
	{"area gone", "tickingarea remove here"},
	{"areas gone", "tickingarea remove_all"},
	{"areas none", "tickingarea list"},
	{"mob event", "mobevent minecraft:pillager_patrols_event false"},
	{"mob event told", "mobevent minecraft:pillager_patrols_event"},
	{"mob event back", "mobevent minecraft:pillager_patrols_event true"},
	{"most players", "setmaxplayers 12"},
	{"camera", "camera @s set minecraft:free pos ~ ~5 ~ rot 30 90"},
	{"camera eased", "camera @s set minecraft:free ease 1 linear pos ~2 ~5 ~ facing @s"},
	{"camera third", "camera @s set minecraft:third_person"},
	{"camera fade", "camera @s fade time 0.5 1 0.5 color 255 0 0"},
	{"camera clear", "camera @s clear"},
	{"camera angle", "camera @s fov_set 40 1 linear"},
	{"camera angle back", "camera @s fov_clear"},
	{"no sneaking", "inputpermission set @s sneak disabled"},
	{"sneaking", "inputpermission set @s sneak enabled"},
	{"no mounting", "inputpermission set @s mount disabled"},
	{"mounting", "inputpermission set @s mount enabled"},
	{"no dismounting", "inputpermission set @s dismount disabled"},
	{"dismounting", "inputpermission set @s dismount enabled"},
	{"no steps", "inputpermission set @s lateral_movement disabled"},
	{"steps", "inputpermission set @s lateral_movement enabled"},
	{"no way on", "inputpermission set @s move_forward disabled"},
	{"no way back", "inputpermission set @s move_backward disabled"},
	{"no way left", "inputpermission set @s move_left disabled"},
	{"no way right", "inputpermission set @s move_right disabled"},
	{"way on", "inputpermission set @s move_forward enabled"},
	{"way back", "inputpermission set @s move_backward enabled"},
	{"way left", "inputpermission set @s move_left enabled"},
	{"way right", "inputpermission set @s move_right enabled"},
	{"raw line", `tellraw @s {"rawtext":[{"text":"Hello "},{"selector":"@s"},{"translate":"item.apple.name"}]}`},
	{"raw parts", `tellraw @s {"rawtext":[{"translate":"%%s and %%s","with":["one",{"rawtext":[{"text":"two"}]}]}]}`},
	{"scheme", "controlscheme @s set player_relative"},
	{"scheme clear", "controlscheme @s clear"},
}

func init() {
	scenarios = append(scenarios, &Scenario{
		Name: "own", What: "the commands only Bedrock has, typed by an operator: camera shakes, fog, music, tests, ticking areas",
		Spot:    [2]int{2460, 300},
		Measure: true,
		Run: func(e *Env) {
			o, c := e.Join("Bystander"), e.Join("Typist")
			x, z := float64(e.Scn.Spot[0])+0.5, float64(e.Scn.Spot[1])+0.5
			e.Place(o, x+3, z)
			e.Place(c, x, z)
			e.Console("op %s", c.Name)
			c.Ticks(15)
			for _, l := range ownCommands {
				e.Phase(l[0])
				c.Command(l[1])
				c.Ticks(8)
			}
			e.Phase("the end")
			c.Ticks(5)
		},
	})
}
