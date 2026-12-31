//! Which of its groups of components a creature of Bedrock's is made of. A creature that says none of them is
//! loaded as well there, but a wild cat cannot be tamed then, and a pig neither bred nor ridden.

use crate::nbt::{Compound, Tag};

/// By their kinds: when, and the names (`m:` for `minecraft:`). More than one `when` with `+` have to be so
/// together. `v`, `k`, `c` and `s` are lists of what comes with a Variant, a MarkVariant, a Color and a Strength
/// (`-`: nothing, `+`: several).
const GROUPS: &str = "
allay | all pickup_item
armadillo | adult m:adult m:adult_unrolled | baby m:baby m:baby_unrolled | all m:unrolled
axolotl | adult axolotl_adult | baby axolotl_baby | all axolotl_in_water | v axolotl_lucy axolotl_cyan axolotl_gold axolotl_wild axolotl_blue
bee | adult bee_adult | baby bee_baby | all shelter_detection track_attacker look_for_food
blaze | all mode_switcher
boat | all m:can_ride_default
chest_boat | all m:can_ride_default
bogged | all m:ranged_attack
parched | all m:ranged_attack
pillager | all m:ranged_attack
skeleton | all m:ranged_attack
stray | all m:ranged_attack
camel | adult m:camel_adult m:camel_standing | baby m:camel_baby m:camel_baby_standing | saddled m:camel_saddled
camel_husk | all m:camel_husk_standing m:camel_husk_with_no_hostile_rider | saddled m:camel_husk_saddled
cat | adult m:cat_adult | baby m:cat_baby | wild m:cat_wild | tame m:cat_tame | v m:cat_white m:cat_tuxedo m:cat_red m:cat_siamese m:cat_british m:cat_calico m:cat_persian m:cat_ragdoll m:cat_tabby m:cat_black m:cat_jellie
cave_spider | all m:spider_neutral
spider | all m:spider_neutral
chicken | adult m:chicken_adult | baby m:chicken_baby
copper_golem | all m:copper_oxidizing
cow | adult m:cow_adult | baby m:cow_baby
creaking | all m:spawned_by_player m:neutral m:mobile
creeper | powered m:charged_creeper
dolphin | adult dolphin_adult | baby dolphin_baby | all dolphin_swimming_navigation
donkey | adult m:donkey_adult | baby m:donkey_baby | adult+wild m:donkey_wild | tame m:donkey_tamed | tame+bare m:donkey_unchested | chested m:donkey_chested | saddled m:donkey_saddled
drowned | adult m:adult_drowned | baby m:baby_drowned | all m:melee_equipment m:melee_mode m:wander_mode m:look_to_start_transformations
enderman | all m:enderman_calm m:not_riding
fox | adult m:fox_adult | baby m:fox_baby | all m:docile_fox m:fox_day m:fox_ambient_normal | v m:fox_red m:fox_arctic
frog | v temperate_frog cold_frog warm_frog
frostbite | adult m:adult_frostbite | baby m:frostbite_baby | all m:melee_mode
glow_squid | adult m:squid_adult | baby m:squid_baby
squid | adult m:squid_adult | baby m:squid_baby
goat | adult goat_adult | baby goat_baby | v goat_default+ram_default+interact_default goat_screamer+ram_screamer+interact_screamer
happy_ghast | baby m:baby | adult m:adult m:adult_mobile m:adult_without_passengers | adult+harnessed m:adult_harnessed | adult+unharnessed m:adult_unharnessed
hoglin | adult m:hoglin_adult huntable_adult | baby m:hoglin_baby | all zombification_sensor
hopper_minecart | all m:hopper_active
horse | adult m:horse_adult | baby m:horse_baby | adult+wild m:horse_wild | tame m:horse_tamed | saddled m:horse_saddled | v m:base_white m:base_creamy m:base_chestnut m:base_brown m:base_black m:base_gray m:base_darkbrown | k m:markings_none m:markings_white_details m:markings_white_fields m:markings_white_dots m:markings_black_dots
husk | adult m:zombie_husk_adult | baby m:zombie_husk_baby | all m:not_on_camel_husk m:look_to_start_transformations
iron_golem | built m:player_created | born m:village_created
llama | adult m:llama_adult | baby m:llama_baby | adult+wild m:llama_wild | tame m:llama_tamed | tame+bare m:llama_unchested | chested m:llama_chested | all m:llama_unleashed | s - m:strength_1 m:strength_2 m:strength_3 m:strength_4 m:strength_5 | v m:llama_creamy m:llama_white m:llama_brown m:llama_gray
trader_llama | adult m:llama_adult | baby m:llama_baby | adult+wild m:llama_wild | tame m:llama_tamed | tame+bare m:llama_unchested | chested m:llama_chested | all m:llama_unleashed | s - m:strength_1 m:strength_2 m:strength_3 m:strength_4 m:strength_5 | v m:llama_creamy m:llama_white m:llama_brown m:llama_gray
magma_cube | all m:slime_calm | small m:slime_small | medium m:slime_medium | large m:slime_large
slime | all m:slime_calm | small m:slime_small | medium m:slime_medium | large m:slime_large
mooshroom | adult m:cow_adult | baby m:cow_baby | v m:mooshroom_red m:mooshroom_brown
mule | adult m:mule_adult | baby m:mule_baby | adult+wild m:mule_wild | tame m:mule_tamed | tame+bare m:mule_unchested | chested m:mule_chested | saddled m:mule_saddled
nautilus | adult m:nautilus_adult | baby m:nautilus_baby | adult+wild m:nautilus_wild_adult_calm | tame m:nautilus_tame | adult+tame m:nautilus_tame_adult | tame+unsaddled m:nautilus_tame_unsaddled | saddled m:nautilus_tame_saddled | all m:nautilus_leashable m:nautilus_ai_controlled
zombie_nautilus | wild m:zombie_nautilus_wild m:zombie_nautilus_wild_unmounted m:zombie_nautilus_wild_calm m:zombie_nautilus_tameable m:zombie_nautilus_ai_controlled | tame m:zombie_nautilus_tame | tame+unsaddled m:zombie_nautilus_tame_unsaddled | saddled m:zombie_nautilus_tame_saddled | all m:zombie_nautilus_leashable
ocelot | adult m:ocelot_adult | baby m:ocelot_baby | shy m:ocelot_wild | trusting m:ocelot_trusting
panda | adult m:panda_adult | baby m:panda_baby | v - m:panda_lazy m:panda_worried m:panda_playful m:panda_brown m:panda_weak m:panda_aggressive
parrot | all m:parrot_adult m:parrot_not_riding_player | wild m:parrot_wild | tame m:parrot_tame | v m:parrot_red m:parrot_blue m:parrot_green m:parrot_cyan m:parrot_silver
pig | adult m:pig_adult | adult+unsaddled m:pig_unsaddled | baby m:pig_baby | saddled m:pig_saddled
piglin | adult piglin_adult | baby piglin_baby | all alert_for_attack_targets attack_cooldown interactable_piglin hunter zombification_sensor | crossbow ranged_unit | melee melee_unit
piglin_brute | all melee_unit alert_for_attack_targets zombification_sensor
polar_bear | adult m:adult m:adult_wild | baby m:baby m:baby_wild
pufferfish | all m:normal_puff
rabbit | adult adult | baby baby | v coat_brown coat_white coat_black coat_splotched coat_desert coat_salt
salmon | all scale_normal
sheep | adult m:sheep_adult | baby m:sheep_baby | all m:sheep_dyeable | adult+woolly m:rideable_wooly m:loot_wooly | sheared m:sheep_sheared m:rideable_sheared m:loot_sheared | c m:sheep_white m:sheep_orange - m:sheep_light_blue m:sheep_yellow - m:sheep_pink m:sheep_gray m:sheep_light_gray m:sheep_cyan - m:sheep_blue m:sheep_brown - m:sheep_red m:sheep_black
shulker | v m:shulker_black m:shulker_red m:shulker_green m:shulker_brown m:shulker_blue m:shulker_purple m:shulker_cyan m:shulker_silver m:shulker_gray m:shulker_pink m:shulker_lime m:shulker_yellow m:shulker_light_blue m:shulker_magenta m:shulker_orange m:shulker_white m:shulker_undyed
silverfish | all m:silverfish_calm
skeleton_horse | adult m:skeleton_horse_adult | baby m:skeleton_horse_baby
sniffer | adult sniffer_adult | baby sniffer_baby | all pushable
snow_golem | sheared m:snowman_sheared
strider | adult m:strider_adult | adult+unsaddled m:strider_unsaddled | baby m:strider_baby | saddled m:strider_saddled | all m:strider_pathing_behaviors m:detect_suffocating
sulfur_cube | all m:sulfur_cube_ai m:sulfur_cube_without_target | small m:sulfur_cube_small | medium m:sulfur_cube_medium m:sulfur_cube_medium_without_block m:sulfur_cube_medium_without_block_can_pickup
tnt_minecart | all m:inactive
tropicalfish | v m:tropicalfish_variant_a m:tropicalfish_variant_b | k m:tropicalfish_variant_pattern_1 m:tropicalfish_variant_pattern_2 m:tropicalfish_variant_pattern_3 m:tropicalfish_variant_pattern_4 m:tropicalfish_variant_pattern_5 m:tropicalfish_variant_pattern_6
turtle | adult m:adult | baby m:baby | pregnant m:pregnant
villager_v2 | adult adult make_and_receive_love basic_schedule wander_schedule_villager | baby baby child_schedule | v unskilled farmer+behavior_peasant fisherman+behavior_peasant shepherd+behavior_peasant fletcher+behavior_peasant librarian+behavior_non_peasant cartographer+behavior_non_peasant cleric+behavior_non_peasant armorer+behavior_non_peasant weaponsmith+behavior_non_peasant toolsmith+behavior_non_peasant butcher+behavior_non_peasant leatherworker+behavior_non_peasant mason+behavior_non_peasant nitwit | k - desert_villager jungle_villager savanna_villager snow_villager swamp_villager taiga_villager
zombie_villager_v2 | adult adult | baby baby | v unskilled farmer fisherman shepherd fletcher librarian cartographer cleric armorer weaponsmith toolsmith butcher leatherworker mason nitwit | k - desert_villager jungle_villager savanna_villager snow_villager swamp_villager taiga_villager
vindicator | all m:default_targeting
wolf | adult m:wolf_adult | baby m:wolf_baby | wild m:wolf_wild | tame m:wolf_tame m:wolf_increased_max_health m:wolf_armorable | all m:wolf_leashable | v m:wolf_pale m:wolf_ashen m:wolf_black m:wolf_chestnut m:wolf_rusty m:wolf_snowy m:wolf_spotted m:wolf_striped m:wolf_woods
zoglin | adult zoglin_adult | baby zoglin_baby
zombie | adult m:zombie_adult | baby m:zombie_baby | all m:zombie_default m:not_on_zombie_horse m:can_have_equipment m:look_to_start_transformations
zombie_horse | adult m:horse_adult | baby m:horse_baby | adult+wild m:horse_wild | tame m:horse_tamed | saddled m:horse_saddled | all m:horse_can_be_leashed
zombie_pigman | adult m:pig_zombie_adult | baby m:pig_zombie_baby | all m:pig_zombie_calm
";

/// How creatures get along: `s`peed on land, in `w`ater and in `l`ava, how little blows `k`nock them about and how
/// far they `f`ollow. Bedrock's file has to say it: one that says nothing runs at 0.7, three times as fast as a cow.
/// (What comes later counts.)
const PACES: &str = "
allay | all s.1 f1024
armadillo | all s.14
armor_stand | all k1
axolotl | all s.1 w.2
bat | all s.1
bee | all s.3 f1024
blaze | all s.23 f48
bogged chicken cow endermite mooshroom parched pig sheep silverfish skeleton stray wither wither_skeleton | all s.25
breeze | all s.4 f32
camel camel_husk | all s.09
cat cave_spider fox ocelot rabbit spider wolf | all s.3
cod tadpole | all s.1 w.1
copper_golem creeper glow_squid snow_golem squid | all s.2
creaking | all f32 | all s.4
dolphin | all s.1 w.15 f48
donkey mule | all s.175
drowned | all s.23 w.06 | baby s.35 w.08
elder_guardian | all s.3 w.3 f16
ender_dragon | all s.3 k100
enderman | all f64 | all s.3
evocation_illager | all s.5 f64
frog | all s.1 w.15
frostbite | all s.21 | baby s.35
ghast | all s.03 f64
goat parrot | all s.4
guardian | all s.12 w.12 f16
happy_ghast | all f16 | baby s.3 | adult s.016
hoglin | all k.6 | baby s.36 | adult s.3
horse | all s.225
husk zombie zombie_villager_v2 | adult s.23 | baby s.35
iron_golem | all s.25 k1 f64
llama trader_llama | all s.25 f40
magma_cube | small s.6 | medium s.66 | large s.75
nautilus | all k.3 | adult s.15 w.07 | baby s.15 w.15
panda | all s.15
phantom | all s1.8 f64
piglin | all f64 | adult s.35 | baby s.42
piglin_brute pillager vindicator | all s.35 f64
polar_bear | all s.25 f48
pufferfish | all s.13 w.13
ravager | all s0 k.75 f64 | all s.4
salmon tropicalfish | all s.12 w.12
shulker | all s0
skeleton_horse | all s.2 w.08
slime | small s.3 | medium s.4 | large s.6
sniffer | all s.09 f64
strider | all s.16 l.32
sulfur_cube | small s.3 | medium s.4
turtle | all s.1 f1024 | adult w.12 | baby w.06
vex | all s1
villager_v2 | all s.5 f128
wandering_trader | all s.5
warden | all s.3 k1 f30
witch | all s.25 f64
zoglin | all s.25 k.6
zombie_horse | all s.24
zombie_nautilus | all k.3 | all s.15 w.1
zombie_pigman | all s.23
";

/// The attributes of a creature of the kind `id` that all of its kind have alike.
pub fn paces(id: &str, is: &[&str]) -> Vec<(&'static str, f32)> {
    let kind = id.trim_start_matches("minecraft:");
    let mut all: Vec<(&str, f32)> = Vec::new();
    let line = PACES.lines().find(|l| l.split(" | ").next().is_some_and(|names| names.split(' ').any(|n| n == kind)));
    for part in line.into_iter().flat_map(|l| l.split(" | ").skip(1)) {
        let mut words = part.split(' ');
        if !words.next().is_some_and(|when| when == "all" || is.contains(&when)) {
            continue;
        }
        for word in words {
            let name = match &word[..1] {
                "s" => "movement",
                "w" => "underwater_movement",
                "l" => "lava_movement",
                "k" => "knockback_resistance",
                _ => "follow_range",
            };
            let value = word[1..].parse().expect("a number of the table");
            all.retain(|a| a.0 != name);
            all.push((name, value));
        }
    }
    all
}

/// The `definitions` of a creature of the kind `id`, of which `is` holds, and `c` is told already.
pub fn definitions(id: &str, is: &[&str], c: &Compound) -> Tag {
    let mut all = vec![format!("+{id}")];
    let kind = id.trim_start_matches("minecraft:");
    let mut lines = GROUPS.lines().map(|l| l.split(" | "));
    let Some(line) = lines.find_map(|mut l| (l.next() == Some(kind)).then_some(l)) else {
        return Tag::List(8, vec![Tag::String(all.remove(0))]);
    };
    let mut add = |names: &str| {
        for name in names.split('+').filter(|n| *n != "-") {
            all.push(name.strip_prefix("m:").map_or_else(|| format!("+{name}"), |n| format!("+minecraft:{n}")));
        }
    };
    for part in line {
        let (when, names) = part.split_once(' ').unwrap_or((part, ""));
        let mut names = names.split(' ');
        let number = match when {
            "v" => "Variant",
            "k" => "MarkVariant",
            "c" => "Color",
            "s" => "Strength",
            _ => {
                if when.split('+').all(|w| w == "all" || is.contains(&w)) {
                    names.for_each(&mut add);
                }
                continue;
            }
        };
        if let Some(name) = c.int(number).and_then(|n| names.nth(usize::try_from(n).ok()?)) {
            add(name);
        }
    }
    Tag::List(8, all.into_iter().map(Tag::String).collect())
}
