//! Items that do what the components given to them say, and not what their item does.

use super::environment_tests::join;
use super::interact_tests::{Rx, block, click, drain, held, survival};
use super::redstone_tests::{TestSim, sim, st, stack};
use super::update::P;
use super::*;

const AT: P = [0, -60, 1];

/// A survival player at the origin with this in hand, as `/item` reads it.
fn with(name: &str, item: &str, count: u8) -> (TestSim, i32, Rx) {
    let mut s = sim(name);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    hold(&mut s, id, item, count);
    drain(&mut rx);
    (s, id, rx)
}

fn hold(s: &mut Sim, id: i32, item: &str, count: u8) {
    let uuid = s.players[&id].snap.uuid;
    s.console_command(&format!("item replace entity {uuid} weapon.mainhand with {item} {count}"), false);
    assert_eq!(held(s, id).1, count, "{item}");
}

/// Let the player's use of an item go on for so many ticks.
fn wait(s: &mut Sim, id: i32, ticks: u64) {
    for _ in 0..ticks {
        s.tick += 1;
        s.tick_player(id);
    }
}

#[test]
fn a_stick_can_be_food() {
    let (mut s, id, mut rx) = with(
        "ways_food",
        r#"stick[food={nutrition:3,saturation:2.0,can_always_eat:true},consumable={consume_seconds:0.5,animation:"drink",sound:"block.anvil.land"},use_remainder={id:"diamond",count:2},use_cooldown={seconds:3,cooldown_group:"test:sticks"}]"#,
        2,
    );
    let (other, mut heard) = join(&mut s, [2.5, -60.0, 0.5]);
    drain(&mut heard);
    s.players.get_mut(&id).unwrap().food = 10;
    s.use_item(id, 0);
    assert!(s.players[&id].using.is_some());
    wait(&mut s, id, 10);
    assert!(s.players[&id].using.is_none());
    assert_eq!((s.players[&id].food, held(&s, id)), (13, ("stick", 1)));
    assert!(s.players[&id].inv.slots.iter().any(|i| i.info().name == "diamond" && i.count == 2), "what is left of one");
    assert!(drain(&mut heard).iter().any(|e| matches!(&**e, Event::MobSound { java: "block.anvil.land", source: 7, .. })));
    let told = drain(&mut rx);
    assert!(told.iter().any(|e| matches!(&**e, Event::Cooldown { group, ticks: 60 } if group == "test:sticks")));
    // The rest of the stack rests, and whatever else is of the group.
    s.use_item(id, 0);
    assert!(s.players[&id].using.is_none());
    hold(&mut s, id, r#"apple[use_cooldown={seconds:1,cooldown_group:"test:sticks"}]"#, 1);
    s.use_item(id, 0);
    assert!(s.players[&id].using.is_none());
    s.tick += 60;
    s.use_item(id, 0);
    assert!(s.players[&id].using.is_some());
    let _ = other;
}

/// `LivingEntity.startUsingItem`, `Consumable.shouldEmitParticlesAndSounds`.
#[test]
fn a_meal_goes_on_under_more_clicks() {
    let (mut s, id, _rx) = with("ways_meal", "bread", 2);
    s.players.get_mut(&id).unwrap().food = 10;
    s.players.get_mut(&id).unwrap().inv.slots[inventory::OFFHAND] = super::redstone_tests::stack("shield", 1);
    let (_other, mut heard) = join(&mut s, [2.5, -60.0, 0.5]);
    s.use_item(id, 0);
    drain(&mut heard);
    let mut bites = Vec::new();
    for t in 1..32 {
        s.use_item(id, (t % 2) as u8);
        wait(&mut s, id, 1);
        if drain(&mut heard).iter().any(|e| matches!(&**e, Event::Bite { .. })) {
            bites.push(t);
        }
    }
    assert_eq!(bites, [9, 13, 17, 21, 25, 29]);
    assert_eq!(s.players[&id].food, 10);
    wait(&mut s, id, 1);
    assert_eq!((s.players[&id].food, held(&s, id)), (15, ("bread", 1)));
}

#[test]
fn what_takes_no_time_is_gone_at_once() {
    let (mut s, id, _rx) = with("ways_instant", r#"stone[consumable={consume_seconds:0,on_consume_effects:[{type:"apply_effects",effects:[{id:"speed",duration:100}]}]}]"#, 1);
    s.use_item(id, 0);
    assert_eq!(held(&s, id).1, 0);
    assert!(s.players[&id].effect(effect::SPEED).is_some() && s.players[&id].using.is_none());
}

/// `BlockItem.useOn`: a Java client that clicks a block with a carrot asks for nothing more.
#[test]
fn what_cannot_be_planted_is_eaten() {
    for item in ["carrot", "sweet_berries", "glow_berries", "potato"] {
        let (mut s, id, _rx) = with(&format!("ways_plant_{item}"), item, 2);
        s.command_setblock(AT, "stone");
        s.players.get_mut(&id).unwrap().food = 20;
        click(&mut s, id, AT);
        assert!(s.players[&id].using.is_none(), "{item}: not hungry");
        s.players.get_mut(&id).unwrap().food = 10;
        click(&mut s, id, AT);
        assert!(s.players[&id].using.is_some(), "{item}");
        wait(&mut s, id, 32);
        assert_eq!((held(&s, id), s.players[&id].food > 10), ((item, 1), true), "{item}");
    }
    let (mut s, id, _rx) = with("ways_planted", "carrot", 2);
    s.command_setblock(AT, "farmland");
    s.players.get_mut(&id).unwrap().food = 10;
    s.handle(ToGame::UseItemOn { id, hand: 0, x: AT[0], y: AT[1], z: AT[2], face: 1, cursor: [0.5; 3], sneaking: false, seq: 1 });
    assert_eq!((block(&s, [AT[0], AT[1] + 1, AT[2]]).split('[').next(), s.players[&id].using.is_some()), (Some("carrots"), false));
}

#[test]
fn a_pearl_rests_as_long_as_it_says() {
    let (mut s, id, mut rx) = with("ways_pearl", "ender_pearl", 2);
    s.use_item(id, 0);
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::Cooldown { group, ticks: 20 } if group == "ender_pearl")));
    hold(&mut s, id, "snowball[use_cooldown={seconds:2}]", 2);
    s.use_item(id, 0);
    s.use_item(id, 0);
    assert_eq!(held(&s, id), ("snowball", 1), "the second has to wait");
    // The end of each rest is told once.
    drain(&mut rx);
    let ends = |rx: &mut Rx| drain(rx).iter().filter_map(|e| if let Event::Cooldown { group, ticks: 0 } = &**e { Some(group.to_string()) } else { None }).collect::<Vec<_>>();
    wait(&mut s, id, 25);
    assert_eq!(ends(&mut rx), ["ender_pearl"]);
    wait(&mut s, id, 25);
    assert_eq!(ends(&mut rx), ["snowball"]);
}

#[test]
fn a_bow_and_a_spyglass_rest_once_let_go() {
    let (mut s, id, mut rx) = with("ways_bow", "bow", 1);
    for (item, held_for, rests) in [("bow", 1, false), ("bow", 20, true), ("spyglass", 1, true)] {
        s.players.get_mut(&id).unwrap().inv.set(9, stack("arrow", 5));
        hold(&mut s, id, &format!("{item}[use_cooldown={{seconds:2}}]"), 1);
        s.use_item(id, 0);
        wait(&mut s, id, held_for);
        drain(&mut rx);
        s.handle(ToGame::ReleaseUse { id });
        assert_eq!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::Cooldown { ticks: 40, .. })), rests, "{item} held for {held_for}");
    }
}

#[test]
fn composters_take_what_says_so() {
    let (mut s, id, _rx) = with("ways_compost", "stick[compostable={layers:3}]", 2);
    s.command_setblock(AT, "composter");
    click(&mut s, id, AT);
    assert_eq!((block(&s, AT).as_str(), held(&s, id).1), ("composter[level=3]", 1));
    hold(&mut s, id, "stick[compostable={layers:0}]", 1);
    click(&mut s, id, AT);
    assert_eq!((block(&s, AT).as_str(), held(&s, id).1), ("composter[level=3]", 0));
    hold(&mut s, id, r#"stick[compostable={layers:"compostable/always_add_one"}]"#, 1);
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "composter[level=4]");
    hold(&mut s, id, "wheat_seeds[!compostable]", 1);
    click(&mut s, id, AT);
    assert_eq!((block(&s, AT).as_str(), held(&s, id).1), ("composter[level=4]", 1));
}

#[test]
fn a_stick_can_mine_burn_and_mend() {
    let (s, id, _rx) = with(
        "ways_tool",
        r##"stick[tool={rules:[{blocks:"#mineable/pickaxe",speed:8,correct_for_drops:true}],damage_per_block:3,can_destroy_blocks_in_creative:false},cooking_fuel={burn_time:77,speed_multiplier:2},brewing_fuel={uses:5,speed_multiplier:4},enchantable={value:30},repairable={items:"dirt"},weapon={item_damage_per_attack:7}]"##,
        1,
    );
    let p = &s.players[&id];
    let stone = st("stone", &[]);
    assert!((destroy_progress(&s.world, p, stone) - 8.0 / 1.5 / 30.0).abs() < 1.0e-6);
    let stick = p.inv.held();
    let tool = stick.tool().unwrap();
    assert_eq!((tool.damage_per_block(), stick.breaks_in_creative(), stick.wear_per_hit()), (3, false, 7));
    assert_eq!((stick.cooking_fuel(false), stick.brewing_fuel(), stick.enchantability()), (Some((77, 2.0)), Some((5, 4.0)), 30));
    assert!(stick.repaired_by(&ItemStack::new(items::item_id("dirt").unwrap(), 1)));
    assert!(crate::game::machine::is_fuel(stick) && crate::game::enchant::is_enchantable(stick));
}

#[test]
fn weapons_reach_as_far_as_they_say() {
    let (mut s, id, _rx) = with("ways_reach", "stick[attack_range={min_reach:2.0,max_reach:12.0,hitbox_margin:0.0}]", 1);
    let pigs = [s.summon("pig", [0.5, -60.0, 13.0]).unwrap(), s.summon("pig", [0.5, -60.0, 17.0]).unwrap()];
    let hurt = |s: &mut Sim, pig: i32| {
        s.players.get_mut(&id).unwrap().attack_ticker = 100;
        s.attack(id, pig);
        s.mobs.list[&pig].health < 10.0
    };
    assert_eq!(pigs.map(|p| hurt(&mut s, p)), [true, false]);
    // One that has to recharge does not strike before.
    hold(&mut s, id, "iron_sword[minimum_attack_charge=1.0]", 1);
    let near = s.summon("pig", [0.5, -60.0, 2.5]).unwrap();
    let p = s.players.get_mut(&id).unwrap();
    p.dress();
    p.attack_ticker = 2;
    s.attack(id, near);
    assert_eq!(s.mobs.list[&near].health, 10.0);
    assert!(hurt(&mut s, near));
}

#[test]
fn a_stick_can_be_a_spear() {
    let (mut s, id, mut rx) = with("ways_spear", r#"stick[damage_type="spear",piercing_weapon={deals_knockback:false,hit_sound:"block.anvil.land"},attack_range={max_reach:6.0}]"#, 1);
    let pig = s.summon("pig", [0.5, -60.0, 5.5]).unwrap();
    let p = s.players.get_mut(&id).unwrap();
    (p.snap.pos.yaw, p.snap.pos.pitch, p.attack_ticker) = (0.0, 10.0, 100);
    s.attack(id, pig);
    assert_eq!(s.mobs.list[&pig].health, 10.0, "it only strikes by jabs");
    s.spear_jab(id);
    assert!(s.mobs.list[&pig].health < 10.0);
    assert_eq!(s.mobs.list[&pig].vel[2], 0.0, "and does not push");
    assert!(drain(&mut rx).iter().any(|e| matches!(**e, Event::MobSound { java: "block.anvil.land", source: PLAYERS, .. })));
    // And an iron spear can be none.
    hold(&mut s, id, "iron_spear[!piercing_weapon,!kinetic_weapon,!minimum_attack_charge]", 1);
    assert!(!spear::jabs(s.players[&id].inv.held()) && spear::kinetic_of(s.players[&id].inv.held()).is_none());
}

/// `MobVisibility`: heads hide who wears them from their own kind.
#[test]
fn heads_hide_from_their_kind() {
    let (mut s, id, _rx) = with("ways_heads", "stick", 1);
    let zombie = mob::types::by_name("zombie").unwrap();
    let skeleton = mob::types::by_name("skeleton").unwrap();
    let seen = |s: &Sim| {
        let e = super::mobs::player_ent(&s.players[&id], 0);
        [zombie, skeleton].map(|t| mob::goals::visibility(&e, t))
    };
    assert_eq!(seen(&s), [1.0, 1.0]);
    let wear = |s: &mut Sim, slot: usize, item: &str| s.players.get_mut(&id).unwrap().inv.set(slot, if item.is_empty() { ItemStack::EMPTY } else { ItemStack::new(items::item_id(item).unwrap(), 1) });
    wear(&mut s, inventory::HEAD, "zombie_head");
    assert_eq!(seen(&s), [0.5, 1.0]);
    wear(&mut s, inventory::HEAD, "");
    wear(&mut s, inventory::OFFHAND, "zombie_head");
    assert_eq!(seen(&s), [1.0, 1.0], "only where it is worn");
    hold(&mut s, id, r##"stick[mob_visibility={targeting_entity_types:"#skeletons",visibility:0.25},equippable={slot:"mainhand"}]"##, 1);
    assert_eq!(seen(&s), [1.0, 0.25]);
}

/// `LivingEntity.onEquippedItemBroken`: everyone sees the splinters.
#[test]
fn others_hear_a_tool_break() {
    let (mut s, id, mut rx) = with("ways_break", "wooden_pickaxe[damage=58]", 1);
    let (_other, mut heard) = join(&mut s, [2.5, -60.0, 0.5]);
    (drain(&mut rx), drain(&mut heard));
    let slot = s.players[&id].inv.selected;
    damage_item(s.players.get_mut(&id).unwrap(), slot, 1);
    s.tick_player(id);
    for rx in [&mut rx, &mut heard] {
        let evs = drain(rx);
        assert_eq!(evs.iter().filter(|e| matches!(***e, Event::ItemBroke { slot: 0, .. })).count(), 1);
        assert_eq!(evs.iter().filter(|e| matches!(***e, Event::LevelSound { name: "break", .. })).count(), 1);
    }
}

/// `LivingEntity.setItemSlot`: what `/item` puts on a mob is heard, as the item says.
#[test]
fn what_a_command_puts_on_a_mob_is_heard() {
    let (mut s, _id, mut rx) = with("ways_equip", "stick", 1);
    let zombie = s.summon("zombie", [2.5, -60.0, 0.5]).unwrap();
    s.mobs.list.get_mut(&zombie).unwrap().age = 5;
    let mut put = |item: &str| {
        s.console_command(&format!("item replace entity @e[type=zombie] armor.head with {item}"), false);
        s.flush();
        drain(&mut rx).iter().filter_map(|e| if let Event::MobSound { java, .. } = &**e { Some(*java) } else { None }).filter(|j| !j.starts_with("entity.zombie")).collect::<Vec<_>>()
    };
    assert_eq!(put("golden_helmet"), ["item.armor.equip_gold"]);
    assert!(put("golden_helmet").is_empty(), "the same again");
    assert_eq!(put(r#"stick[equippable={slot:"head",equip_sound:"block.anvil.land"}]"#), ["block.anvil.land"]);
    assert!(put(r#"stick[equippable={slot:"head"}]"#).is_empty(), "one without a sound");
    assert!(put("stick").is_empty(), "nothing to wear");
}

/// `Consumable.onConsume`: chorus fruit takes its eater off a vehicle, puts them on something
/// that can be stood on and leaves a trail of particles; an own fruit may leave none.
#[test]
fn chorus_fruit_takes_you_off_your_ride() {
    let (mut s, id, mut rx) = with("ways_chorus", "chorus_fruit", 2);
    s.console_command("summon minecart 0.5 -60 0.5 {Tags:[\"ride\"]}", false);
    let uuid = s.players[&id].snap.uuid;
    s.console_command(&format!("ride {uuid} mount @e[tag=ride,limit=1]"), false);
    assert!(s.players[&id].vehicle.is_some());
    let trails = |evs: &[std::sync::Arc<Event>]| evs.iter().filter(|e| matches!(***e, Event::LevelEvent { java: 2017, data, .. } if data != 0)).count();
    // (A try may find a spot with something in it, so eat until one works.)
    let mut told = Vec::new();
    for _ in 0..20 {
        s.consume_effects(id, &ItemStack::new(crate::data::items::item_id("chorus_fruit").unwrap(), 1));
        told = drain(&mut rx);
        if trails(&told) > 0 {
            break;
        }
    }
    assert_eq!(trails(&told), 1);
    let p = &s.players[&id];
    assert!(p.vehicle.is_none());
    let below = s.world.get_block(p.snap.pos.x.floor() as i32, p.snap.pos.y.floor() as i32 - 1, p.snap.pos.z.floor() as i32);
    assert!(below != 0, "stands on something");
    hold(&mut s, id, "chorus_fruit[consumable={on_consume_effects:[{type:\"teleport_randomly\",directional_particles:false}]}]", 1);
    drain(&mut rx);
    let own = s.players[&id].inv.held().clone();
    s.consume_effects(id, &own);
    assert_eq!(trails(&drain(&mut rx)), 0);
}

/// `PotionContents.applyToLivingEntity`: whoever drinks harming hurts themselves, and an
/// amplifier too great for Java's numbers does nothing.
#[test]
fn drinking_harm_is_your_own_doing() {
    use crate::game::effect;
    let (mut s, id, mut rx) = with("ways_harm", "potion[potion_contents=\"harming\"]", 1);
    let own = s.players[&id].inv.held().clone();
    s.players.get_mut(&id).unwrap().health = 5.0;
    s.consume_effects(id, &own);
    let told = drain(&mut rx);
    let died = told.iter().find_map(|e| if let Event::YouDied { message, .. } = &**e { Some(format!("{message:?}")) } else { None }).expect("died");
    assert!(died.contains("death.attack.indirectMagic"), "{died}");
    assert_eq!((effect::heal_amount(0), effect::heal_amount(3), effect::heal_amount(31), effect::harm_amount(32)), (4, 32, 0, 6));
    assert!(effect::heal_amount(29) < 0);
    assert_eq!(effect::pack_difference([0, 0, 0], [1, -2, 300]), 128 << 16 | 125 << 8 | 254);
}

/// `MobEffects`: which effects show particles of their own.
#[test]
fn some_effects_have_their_own_particles() {
    use crate::game::effect::{self, Effect};
    let shown = |name: &str| crate::game::particle::name(effect::look(&[Effect::new(effect::by_name(name).unwrap(), 100, 0)]).particles[0].0);
    for (effect, particle) in [
        ("speed", "entity_effect"),
        ("wind_charged", "small_gust"),
        ("weaving", "item_cobweb"),
        ("oozing", "item_slime"),
        ("infested", "infested"),
        ("freezing", "freezing"),
        ("raid_omen", "raid_omen"),
        ("trial_omen", "trial_omen"),
    ] {
        assert_eq!(shown(effect).trim_start_matches("minecraft:"), particle);
    }
}

/// Obsidian gives way after 188 ticks on Java and after 132 on Bedrock, whose games would
/// otherwise see a dug block come back.
#[test]
fn bedrock_games_dig_obsidian_faster() {
    let (mut s, id, _rx) = with("ways_obsidian", "diamond_pickaxe", 1);
    let ticks = |s: &Sim, name| dig_ticks(destroy_progress(&s.world, &s.players[&id], st(name, &[])));
    let all = |s: &Sim| ["obsidian", "crying_obsidian", "snow_brick_slab", "stone", "bedrock"].map(|n| ticks(s, n));
    assert_eq!(all(&s), [188, 188, 61, 6, 0]);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    assert_eq!(all(&s), [132, 132, 50, 6, 0]);
}

/// A Bedrock game knows neither of tools that data packs make of other things nor of attributes. What gives way sooner than it
/// believes breaks by itself, and what takes longer is there again.
#[test]
fn bedrock_players_dig_with_what_their_game_does_not_know() {
    // How long a block takes whose digger never says that it is through, if it breaks at all.
    let by_itself = |s: &mut Sim, id, block: &str| {
        s.world.set_block(AT[0], AT[1], AT[2], st(block, &[]));
        s.dig(id, Dig::Start, AT[0], AT[1], AT[2]);
        let took = (0..60).find(|_| {
            wait(s, id, 1);
            s.world.get_block(AT[0], AT[1], AT[2]) == 0
        });
        s.dig(id, Dig::Abort, AT[0], AT[1], AT[2]);
        took
    };
    let hammer = r##"stick[tool={rules:[{blocks:"#mineable/pickaxe",speed:8,correct_for_drops:true}]}]"##;
    let (mut s, id, mut rx) = with("ways_hammer", hammer, 1);
    assert_eq!(by_itself(&mut s, id, "stone"), None, "Java's game says so itself");
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    assert_eq!(by_itself(&mut s, id, "stone"), Some(4));
    assert_eq!(by_itself(&mut s, id, "dirt"), None);
    hold(&mut s, id, "diamond_pickaxe", 1);
    assert_eq!(by_itself(&mut s, id, "stone"), None);
    hold(&mut s, id, "diamond_pickaxe[enchantments={efficiency:3}]", 1);
    assert_eq!(by_itself(&mut s, id, "deepslate"), None);
    s.players.get_mut(&id).unwrap().inv.slots[inventory::HEAD] = stack("iron_helmet", 1);
    s.console_command("attribute @a[limit=1] block_break_speed base set 3", false);
    assert_eq!(by_itself(&mut s, id, "deepslate"), Some(0));
    // One that takes longer than their game believes is told of again when they say that it is through.
    s.console_command("attribute @a[limit=1] block_break_speed base set 0.2", false);
    s.world.set_block(AT[0], AT[1], AT[2], st("obsidian", &[]));
    drain(&mut rx);
    s.dig(id, Dig::Start, AT[0], AT[1], AT[2]);
    wait(&mut s, id, 60);
    s.dig(id, Dig::Finish, AT[0], AT[1], AT[2]);
    let there = |e: &std::sync::Arc<Event>| matches!(**e, Event::BlockChanged { x: 0, y: -60, z: 1, state, .. } if state == st("obsidian", &[]));
    assert!(drain(&mut rx).iter().any(there));
}

/// A client answers a teleport with "in the air": it still digs as fast as who stands, for the
/// server moves the player itself and knows.
#[test]
fn who_was_teleported_stands_and_digs_as_fast() {
    let (mut s, id, _rx) = with("ways_teleported", "stick", 1);
    let dirt = st("dirt", &[]);
    let at = s.players[&id].snap.pos;
    let standing = destroy_progress(&s.world, &s.players[&id], dirt);
    s.handle(ToGame::Move { id, pos: Pos { on_ground: false, ..at }, placed: 0, turns: false });
    for _ in 0..3 {
        s.run_tick();
    }
    assert!(!s.players[&id].snap.pos.on_ground);
    assert_eq!(destroy_progress(&s.world, &s.players[&id], dirt), standing);
}
