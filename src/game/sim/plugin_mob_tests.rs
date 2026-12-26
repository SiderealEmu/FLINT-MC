//! Mobs of a plugin's own in a world (`mob::own`), and what plugins tell mobs to do
//! (`mob::errand`). On the flat test world (grass top at y = -61).

use super::brain_tests::{calm, run};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::game::mob::types_gen::{attr, id as ty};
use crate::game::mob::{self, own, save, spawn, track};
use crate::nbt::{Compound, Tag};
use crate::plugin::content::{self, tests::png};
use crate::plugin::{self as pl, Host};

pub(super) fn mob_like(name: &str, shown: &str, like: &str) -> pl::CustomMob {
    pl::CustomMob {
        name: name.into(),
        display_name: shown.into(),
        made_like: like.into(),
        look: pl::MobLook::Same,
        attributes: Vec::new(),
        data: None,
        drops: None,
        experience: None,
        fireproof: false,
        burns_in_daylight: None,
        sounds: pl::MobSounds { ambient: None, hurt: None, death: None },
        spawns: Vec::new(),
        egg: None,
    }
}

/// A guard (a zombie with a skin), a doe (a cow) and a blob (a slime).
fn declared() -> Vec<(String, pl::CustomMob)> {
    let guard = pl::CustomMob {
        look: pl::MobLook::Person(png(64, [90, 90, 110, 255])),
        attributes: vec![("minecraft:max_health".into(), 40.0), ("attack_damage".into(), 7.0)],
        data: Some(r#"{IsBaby:0b,equipment:{mainhand:{id:"minecraft:iron_sword",count:1}},drop_chances:{mainhand:0.0f}}"#.into()),
        drops: Some(vec![pl::BlockDrop { item: "minecraft:emerald".into(), min: 2, max: 2, chance: None }]),
        experience: Some(12),
        burns_in_daylight: Some(false),
        sounds: pl::MobSounds { ambient: Some(String::new()), hurt: Some("entity.iron_golem.hurt".into()), death: None },
        spawns: vec![pl::MobSpawn { biomes: vec!["minecraft:plains".into()], weight: 40, min: 1, max: 2 }],
        egg: Some(png(16, [90, 90, 110, 255])),
        ..mob_like("guard", "Town Guard", "minecraft:zombie")
    };
    let all = [guard, mob_like("doe", "Doe", "cow"), mob_like("blob", "Blob", "minecraft:slime")];
    all.into_iter().map(|m| ("town".to_string(), m)).collect()
}

/// A world with the three, with nothing else in it.
fn town(name: &str) -> (TestSim, impl Drop) {
    let mut s = sim(name);
    calm(&mut s);
    let registry = content::Registry::build(content::check(content::Declared { mobs: declared(), ..Default::default() }), 900).unwrap();
    (s, content::tests::with_content(registry))
}

fn at(x: f64, z: f64) -> pl::Location {
    pl::Location { dimension: pl::Dimension::Overworld, x, y: -60.0, z, yaw: 0.0, pitch: 0.0 }
}

fn to(x: f64, z: f64) -> pl::Vec3 {
    pl::Vec3 { x, y: -60.0, z }
}

pub(super) fn new(s: &mut Sim, kind: &str, x: f64, z: f64, data: Option<&str>) -> i32 {
    Host::spawn_entity(s, kind, at(x, z), data).unwrap()
}

fn drops(s: &Sim) -> Vec<(&'static str, u8)> {
    let mut out: Vec<_> =
        s.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some((stack.info().name, stack.count)) } else { None }).collect();
    out.sort();
    out
}

/// It has its plugin's name, strengths and gear, events and calls know it by its id, and it
/// drops what its plugin says, with that much experience.
#[test]
fn a_plugins_mob_is_what_its_plugin_says() {
    let (mut s, _content) = town("own_mob");
    let id = new(&mut s, "town:guard", 0.5, 0.5, None);
    let seen = Host::entity(&mut *s, id).unwrap();
    assert_eq!((seen.kind.as_str(), seen.health, seen.max_health, seen.name), ("town:guard", 40.0, 40.0, None));
    assert_eq!(s.display_name(id).to_plain(), "Town Guard");
    let m = &s.mobs.list[&id];
    assert_eq!((m.ty, m.is_baby(), m.attrs.base(attr::ATTACK_DAMAGE)), (ty::ZOMBIE, false, 7.0));
    assert_eq!(m.equipment[mob::slot::MAINHAND].info().name, "iron_sword");
    // What the one who summons it says goes before what its plugin gives all of them.
    let special = new(&mut s, "town:guard", 3.5, 0.5, Some(r#"{equipment:{mainhand:{id:"minecraft:stone_axe",count:1}},Health:5.0f}"#));
    let m = &s.mobs.list[&special];
    assert_eq!((m.equipment[mob::slot::MAINHAND].info().name, m.health), ("stone_axe", 5.0));

    let (p, _rx) = join(&mut s, [0.5, -60.0, 3.5]);
    s.players.get_mut(&p).unwrap().gamemode = 1;
    assert!(s.hurt_mob(id, 1000.0, DamageKind::PlayerAttack, Some(p)));
    run(&mut s, 25);
    assert!(!s.mobs.list.contains_key(&id));
    assert_eq!(drops(&s), [("emerald", 2)]);
    let points: i32 = s.entities.values().filter_map(|e| if let Body::Xp { value, count } = e.body { Some(value as i32 * count as i32) } else { None }).sum();
    assert_eq!(points, 12);
}

/// Clients see one with a skin as a mannequin that wears it, with nothing in it that a
/// mannequin does not have; one without is the mob it is made like.
#[test]
fn a_person_is_shown_as_a_mannequin() {
    use crate::game::mob::data::Value;
    use crate::game::mob::types_gen::meta;
    let (mut s, _content) = town("own_mob_shown");
    let (guard, doe) = (new(&mut s, "town:guard", 0.5, 0.5, None), new(&mut s, "town:doe", 4.5, 0.5, None));
    let shown = track::spawn(&s.mobs.list[&guard]);
    assert_eq!((shown.ty, shown.health, shown.max_health), (ty::MANNEQUIN, 40.0, 40.0));
    let Value::Profile(profile) = shown.data.get(meta::MANNEQUIN_PROFILE) else { panic!("no profile") };
    let profile = profile.as_compound().unwrap();
    assert_eq!((profile.str("texture"), profile.str("model")), (Some("town:entity/guard"), Some("wide")));
    let known = mob::types::get(ty::MANNEQUIN);
    assert!(shown.attrs.iter().all(|(a, ..)| known.attr(*a).is_some()));
    assert_eq!(shown.equipment[mob::slot::MAINHAND].info().name, "iron_sword");
    assert_eq!(track::spawn(&s.mobs.list[&doe]).ty, ty::COW);
}

/// A saved one is a saved mob of the base type with the plugin's id beside it. A world without
/// the plugin has a plain mob, that is saved as the plugin's again.
#[test]
fn a_plugins_mob_is_kept_with_the_world() {
    let (mut s, content) = town("own_mob_saved");
    let id = new(&mut s, "town:guard", 0.5, 0.5, None);
    let saved = save::save(&s.mobs.list[&id]);
    assert_eq!((saved.str("id"), saved.str(own::KEY)), (Some("minecraft:zombie"), Some("town:guard")));
    let back = save::load(&saved, id).unwrap();
    assert_eq!((back.kind_id(), back.max_health(), back.missing_own.is_none()), ("town:guard", 40.0, true));
    drop(content);
    let plain = save::load(&saved, id).unwrap();
    assert_eq!((plain.kind_id(), plain.own.is_none()), ("minecraft:zombie", true));
    assert_eq!(save::save(&plain).str(own::KEY), Some("town:guard"));
}

/// `/summon`, `type=` and the spawn egg know it.
#[test]
fn commands_and_its_egg_know_a_plugins_mob() {
    let (mut s, _content) = town("own_mob_egg");
    let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&p).unwrap().gamemode = 1;
    let mut say = |line: &str| Host::run_command(&mut *s, line).join(" ");
    assert_eq!(say("summon town:guard 4 -60 0"), "Summoned new Town Guard");
    say("summon minecraft:zombie 6 -60 0");
    assert_eq!([say("execute if entity @e[type=town:guard]"), say("execute if entity @e[type=zombie]")], ["Test passed. Count: 1"; 2]);
    assert!(!say("summon town:nobody 4 -60 0").contains("Summoned"));

    let reg = content::get().unwrap();
    s.players.get_mut(&p).unwrap().inv.slots[0] = reg.stack(reg.item("town:guard_spawn_egg").unwrap(), 1);
    let before: Vec<i32> = s.mobs.list.keys().copied().collect();
    s.use_spawn_egg(p, 0, [0, -61, 2], st("grass_block", &[]), 1);
    // (Never on a chicken's back, as one zombie in 400 is.)
    let hatched: Vec<_> = s.mobs.list.values().filter(|m| !before.contains(&m.id)).map(|m| (m.kind_id(), m.spawn_reason.name(), m.id)).collect();
    assert_eq!(hatched, [("town:guard", "spawn_item_use", hatched[0].2)]);
    let guard = s.mobs.list.get_mut(&hatched[0].2).unwrap();
    guard.jockey = Some(crate::game::mob::Jockey::Ride(1));
    own::settle(guard);
    assert!(guard.jockey.is_none());

    // Used on a spawner, it sets what comes out of it.
    s.set_block_flags([0, -60, 6], st("spawner", &[]), fl::ALL);
    run(&mut s, 1);
    s.use_spawn_egg(p, 0, [0, -60, 6], st("spawner", &[]), 1);
    let place = pl::BlockPos { dimension: pl::Dimension::Overworld, x: 0, y: -60, z: 6 };
    let data = Host::block_data(&mut *s, place).unwrap();
    assert!(data.contains("town:guard") && data.contains("minecraft:zombie"), "{data}");
}

/// Data that names a plugin's item by its id (a mob's equipment, a chest's contents) means
/// that item, with what else is said of it.
#[test]
fn data_may_name_a_plugins_item() {
    let (mut s, _content) = town("mob-equipment");
    let held = r#"{IsBaby:0b,equipment:{mainhand:{id:"town:guard_spawn_egg",components:{custom_data:{quest:3,"flint:item":"town:other"},"damage":2}}}}"#;
    let id = new(&mut s, "minecraft:zombie", 0.5, 0.5, Some(held));
    let hand = s.mobs.list[&id].equipment[mob::slot::MAINHAND].clone();
    let item = content::get().unwrap().of(&hand).expect("a plugin's item");
    assert_eq!((item.id.as_str(), hand.count), ("town:guard_spawn_egg", 1));
    assert!(matches!(hand.component("custom_data"), Some(Tag::Compound(d)) if d.int("quest") == Some(3)), "{hand:?}");
    // Saved and read again it is the same.
    assert_eq!(ItemStack::from_nbt(&hand.to_nbt()), hand);
    let mut none = crate::nbt::Compound::new();
    none.insert("id", Tag::String("town:nothing".into()));
    assert!(ItemStack::from_nbt(&none).is_empty());
}

/// The egg's own name and data go to its mob (not which plugin's item it was), any egg can name
/// a plugin's mob in its data, and one used on a mob of its kind makes a young one.
#[test]
fn what_an_egg_says_goes_to_a_plugins_mob() {
    let (mut s, _content) = town("own_mob_egg_parts");
    let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let named = |n: &str| Tag::Compound(crate::nbt::Compound::of(vec![("id".into(), Tag::String(n.into()))]));
    let reg = content::get().unwrap();
    let guard = reg.stack(reg.item("town:guard_spawn_egg").unwrap(), 4);
    let mut hatch = |stack: ItemStack| {
        s.mobs.list.clear();
        s.players.get_mut(&p).unwrap().inv.slots[0] = stack;
        s.use_spawn_egg(p, 0, [0, -61, 2], st("grass_block", &[]), 1);
        let id = *s.mobs.list.keys().next().unwrap();
        let m = &s.mobs.list[&id];
        (id, m.kind_id(), m.custom_name.is_some(), m.custom_data.as_ref().map(|d| d.0.len()), m.max_health())
    };
    let plain = hatch(guard.clone());
    assert_eq!((plain.1, plain.2, plain.3, plain.4), ("town:guard", false, None, 40.0));
    let mut bob = guard.clone();
    bob.set_component("custom_name", Tag::String("Bob".into()));
    let Some(Tag::Compound(mut data)) = bob.component("custom_data").cloned() else { panic!() };
    data.insert("quest", Tag::Int(3));
    bob.set_component("custom_data", Tag::Compound(data));
    let bob = hatch(bob);
    assert_eq!((bob.1, bob.2, bob.3), ("town:guard", true, Some(1)));
    let mut other = ItemStack::new(crate::data::items::item_id("pig_spawn_egg").unwrap(), 1);
    other.set_component("entity_data", named("town:guard"));
    assert_eq!(hatch(other).1, "town:guard");
    let mut other = guard.clone();
    other.set_component("entity_data", named("minecraft:pig"));
    assert_eq!(hatch(other).1, "minecraft:pig");

    let zombie = ItemStack::new(crate::data::items::item_id("zombie_spawn_egg").unwrap(), 1);
    let (id, ..) = hatch(guard.clone());
    let m = &s.mobs.list[&id];
    assert_eq!([&guard, &zombie].map(|egg| mob::from_item::egg_has_baby(m, egg)), [true, false]);
    s.players.get_mut(&p).unwrap().inv.slots[0] = guard;
    s.interact_mob(p, id, 0);
    s.tick_mobs();
    // (Not the animals that chunks bring along when they are ready.)
    let young: Vec<_> = s.mobs.list.values().filter(|m| m.id != id && !m.kind_id().starts_with("minecraft:")).map(|m| (m.kind_id(), m.is_baby())).collect();
    assert_eq!(young, [("town:guard", true)]);
}

/// A dispenser throws one out of its egg.
#[test]
fn dispensers_know_the_eggs_of_plugins_mobs() {
    let (mut s, _content) = town("own_mob_dispenser");
    let reg = content::get().unwrap();
    let place = pl::BlockPos { dimension: pl::Dimension::Overworld, x: 0, y: -60, z: 0 };
    s.set_block_flags([0, -60, 0], st("dispenser", &[("facing", "east")]), fl::ALL);
    let egg =
        pl::ItemStack { id: "town:guard_spawn_egg".into(), count: 1, name: None, lore: Vec::new(), enchantments: Vec::new(), damage: 0, components: None };
    Host::set_container_slot(&mut *s, place, 0, Some(&egg)).unwrap();
    assert!(reg.item("town:guard_spawn_egg").is_some());
    s.set_block_flags([0, -60, 1], st("redstone_block", &[]), fl::ALL);
    s.run(8);
    let out: Vec<_> = s.mobs.list.values().map(|m| (m.kind_id(), m.spawn_reason.name(), m.pos[0] > 1.0)).collect();
    assert_eq!(out, [("town:guard", "dispenser", true)]);
}

/// It is picked among the mobs of the biomes its plugin names, and nowhere else.
#[test]
fn a_plugins_mob_turns_up_where_it_says() {
    let (_s, _content) = town("own_mob_spawns");
    let biome = |name: &str| crate::data::blocks::registry().biomes.iter().position(|b| b.0 == name).unwrap() as u8;
    let has = |name: &str| {
        spawn::biome_settings(crate::world::dim::Dim::Overworld, None)[biome(name) as usize]
            .mobs(mob::types::Category::Monster)
            .entries
            .iter()
            .filter(|e| e.own.is_some_and(|o| o.id == "town:guard"))
            .count()
    };
    assert_eq!((has("plains"), has("desert")), (1, 0));
}

/// Two of a kind have a young one of their kind.
#[test]
fn the_young_are_of_the_same_kind() {
    let (mut s, _content) = town("own_mob_young");
    let (a, b) = (new(&mut s, "town:doe", 0.5, 0.5, Some("{InLove:600}")), new(&mut s, "town:doe", 2.5, 0.5, Some("{InLove:600}")));
    let (p, _rx) = join(&mut s, [0.5, -60.0, 5.5]);
    s.players.get_mut(&p).unwrap().gamemode = 1;
    for _ in 0..40 {
        run(&mut s, 10);
        if s.mobs.list.len() > 2 {
            break;
        }
    }
    let young: Vec<_> = s.mobs.list.values().filter(|m| m.id != a && m.id != b).map(|m| (m.kind_id(), m.is_baby())).collect();
    assert_eq!(young, [("town:doe", true)]);
}

/// A mob sent somewhere goes there, round a wall, and then does as it likes again. So does one
/// that thinks with a brain. Slimes find no ways.
#[test]
fn mobs_go_where_they_are_sent() {
    let (mut s, _content) = town("own_mob_sent");
    let (p, _rx) = join(&mut s, [0.5, -60.0, 20.5]);
    s.players.get_mut(&p).unwrap().gamemode = 3;
    for z in -3..=3 {
        for y in -60..-57 {
            s.set_block_flags([5, y, z], st("stone", &[]), fl::ALL);
        }
    }
    for kind in ["town:guard", "town:doe", "minecraft:villager", "minecraft:goat"] {
        let id = new(&mut s, kind, 0.5, 0.5, None);
        assert_eq!(Host::walk_to(&mut *s, id, to(10.5, 0.5), 1.0), Ok(true), "{kind}");
        assert!(Host::is_walking(&mut *s, id));
        let mut ticks = 0;
        while Host::is_walking(&mut *s, id) && ticks < 1200 {
            run(&mut s, 1);
            ticks += 1;
        }
        let pos = s.mobs.list[&id].pos;
        assert!((pos[0] - 10.5).hypot(pos[2] - 0.5) < 1.0, "{kind} is at {pos:?} after {ticks} ticks");
        s.mobs.list.remove(&id);
    }
    let blob = new(&mut s, "town:blob", 0.5, 0.5, None);
    assert!(Host::walk_to(&mut *s, blob, to(3.5, 0.5), 1.0).is_err());
    assert!(Host::walk_to(&mut *s, p, to(3.5, 0.5), 1.0).is_err());
    let still = new(&mut s, "town:guard", 0.5, 0.5, Some("{NoAI:1b}"));
    assert!(Host::walk_to(&mut *s, still, to(3.5, 0.5), 1.0).is_err());
}

/// It gives up on a place there is no way to, and stops when it is told to.
#[test]
fn errands_end() {
    let (mut s, _content) = town("own_mob_gives_up");
    let (p, _rx) = join(&mut s, [0.5, -60.0, 20.5]);
    s.players.get_mut(&p).unwrap().gamemode = 3;
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))).filter(|c| *c != (0, 0)) {
        for y in -60..-57 {
            s.set_block_flags([10 + x, y, z], st("stone", &[]), fl::ALL);
        }
    }
    let id = new(&mut s, "town:guard", 0.5, 0.5, None);
    assert_eq!(Host::walk_to(&mut *s, id, to(10.5, 0.5), 1.0), Ok(false));
    run(&mut s, 700);
    assert!(!Host::is_walking(&mut *s, id));
    let pos = s.mobs.list[&id].pos;
    assert!(pos[0] > 6.0, "it went as near as it could: {pos:?}");
    assert_eq!(Host::walk_to(&mut *s, id, to(-10.5, 0.5), 1.0), Ok(true));
    run(&mut s, 20);
    assert!(Host::is_walking(&mut *s, id));
    Host::stop_walking(&mut *s, id);
    assert!(!Host::is_walking(&mut *s, id));
}

/// A mob set on another goes after it, and lets go when told to.
#[test]
fn mobs_go_after_whom_they_are_set_on() {
    let (mut s, _content) = town("own_mob_target");
    let (p, _rx) = join(&mut s, [0.5, -60.0, 20.5]);
    s.players.get_mut(&p).unwrap().gamemode = 3;
    for kind in ["town:guard", "minecraft:hoglin", "minecraft:piglin", "minecraft:warden"] {
        let id = new(&mut s, kind, 0.5, 0.5, Some("{IsImmuneToZombification:1b,PersistenceRequired:1b}"));
        let pig = new(&mut s, "minecraft:pig", 6.5, 0.5, Some("{NoAI:1b}"));
        assert_eq!(Host::attack_target(&mut *s, id), None, "{kind}");
        assert_eq!(Host::set_attack_target(&mut *s, id, Some(pig)), Ok(()), "{kind}");
        assert_eq!(Host::attack_target(&mut *s, id), Some(pig), "{kind}");
        for _ in 0..40 {
            run(&mut s, 10);
            if s.mobs.list.get(&pig).is_none_or(|m| m.health < 10.0) {
                break;
            }
        }
        assert!(s.mobs.list.get(&pig).is_none_or(|m| m.health < 10.0), "{kind} did not touch the pig");
        assert_eq!(Host::set_attack_target(&mut *s, id, None), Ok(()));
        assert_eq!(Host::attack_target(&mut *s, id), None, "{kind}");
        s.mobs.list.clear();
    }
    let id = new(&mut s, "town:guard", 0.5, 0.5, None);
    assert!(Host::set_attack_target(&mut *s, id, Some(12345)).is_err());
    assert!(Host::set_attack_target(&mut *s, id, Some(id)).is_err());
}

/// Attributes of mobs and players, by name, with and without `minecraft:`; the world keeps
/// what is set.
#[test]
fn plugins_read_and_set_attributes() {
    let (mut s, _content) = town("own_mob_attributes");
    let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let id = new(&mut s, "town:guard", 3.5, 0.5, None);
    assert_eq!(Host::attribute(&mut *s, id, "max_health"), Some(40.0));
    // The sword counts too, once it is in the hand.
    run(&mut s, 1);
    assert_eq!(Host::attribute(&mut *s, id, "minecraft:attack_damage"), Some(7.0 + 5.0));
    Host::set_attribute(&mut *s, id, "minecraft:max_health", 10.0).unwrap();
    assert_eq!((s.mobs.list[&id].health, s.mobs.list[&id].max_health()), (10.0, 10.0));
    let saved = save::save(&s.mobs.list[&id]);
    assert_eq!(save::load(&saved, id).unwrap().max_health(), 10.0);
    Host::set_attribute(&mut *s, p, "minecraft:scale", 2.0).unwrap();
    assert_eq!(Host::attribute(&mut *s, p, "scale"), Some(2.0));
    assert!(Host::set_attribute(&mut *s, id, "minecraft:charm", 1.0).is_err());
    assert_eq!(Host::attribute(&mut *s, id, "minecraft:charm"), None);
    assert!(s.players[&p].extra.list("attributes").is_some_and(|l| l.iter().any(|t| matches!(t, Tag::Compound(_)))));
}

fn change(mob: &str) -> pl::MobChange {
    let sounds = pl::MobSounds { ambient: None, hurt: None, death: None };
    pl::MobChange { mob: mob.into(), attributes: Vec::new(), experience: None, fireproof: None, burns_in_daylight: None, sounds, spawns: Vec::new() }
}

/// Stronger zombies, blazes that burn, slimes and wolves with another health, all of them by two plugins.
fn changed() -> Vec<(String, pl::MobChange)> {
    let health = |v: f64| vec![("minecraft:max_health".to_string(), v)];
    let by = |plugin: &str, c: pl::MobChange| (plugin.to_string(), c);
    vec![
        by(
            "hard",
            pl::MobChange {
                attributes: vec![("max_health".into(), 30.0), ("minecraft:movement_speed".into(), 0.3)],
                experience: Some(9),
                fireproof: Some(true),
                ..change("minecraft:zombie")
            },
        ),
        by("harder", pl::MobChange { attributes: health(44.0), ..change("zombie") }),
        by("hard", pl::MobChange { fireproof: Some(false), ..change("minecraft:blaze") }),
        by("hard", pl::MobChange { attributes: health(50.0), ..change("minecraft:slime") }),
        by("hard", pl::MobChange { attributes: health(50.0), ..change("minecraft:horse") }),
        by("hard", pl::MobChange { attributes: health(12.0), ..change("minecraft:wolf") }),
        by("hard", pl::MobChange { attributes: vec![("minecraft:attack_damage".into(), 9.0)], ..change("minecraft:hoglin") }),
        // Neither of these is anything.
        by("hard", pl::MobChange { attributes: health(1.0), ..change("minecraft:minecart") }),
        by("hard", pl::MobChange { attributes: vec![("minecraft:attack_damage".into(), 9.0)], ..change("minecraft:cow") }),
    ]
}

fn hard(name: &str) -> (TestSim, impl Drop) {
    let mut s = sim(name);
    calm(&mut s);
    let declared = content::Declared { mobs: declared(), mob_changes: changed(), ..Default::default() };
    (s, content::tests::with_content(content::Registry::build(content::check(declared), 900).unwrap()))
}

/// All mobs of a kind are as plugins say, in what they are, give and suffer.
#[test]
fn plugins_change_the_games_own_mobs() {
    let (mut s, _content) = hard("changed_mobs");
    let zombie = new(&mut s, "minecraft:zombie", 0.5, 0.5, Some("{IsBaby:0b}"));
    let m = &s.mobs.list[&zombie];
    assert_eq!((m.health, m.max_health(), m.attrs.base(attr::MOVEMENT_SPEED)), (44.0, 44.0, 0.3), "the later plugin's word on its health");
    assert!(m.fire_immune() && m.told_burning() == Some(false));
    // Clients are told what is not as their game has it.
    let told = track::spawn(m);
    assert_eq!((told.health, told.max_health), (44.0, 44.0));
    assert!(told.attrs.iter().any(|(a, v, _)| (*a, *v) == (attr::MOVEMENT_SPEED, 0.3)));
    let blaze = new(&mut s, "minecraft:blaze", 4.5, 0.5, None);
    assert!(!s.mobs.list[&blaze].fire_immune());
    // A horse has just this, a slime what its size gives it, a tame wolf at least what it has in the game.
    let horse = new(&mut s, "minecraft:horse", 8.5, 0.5, None);
    assert_eq!(s.mobs.list[&horse].max_health(), 50.0);
    let slime = new(&mut s, "minecraft:slime", 12.5, 0.5, Some("{Size:1}"));
    assert_eq!(s.mobs.list[&slime].max_health(), 4.0);
    let wolf = new(&mut s, "minecraft:wolf", 0.5, 8.5, None);
    assert_eq!(s.mobs.list[&wolf].max_health(), 12.0);
    // (Where nobody is, no time goes by.)
    let (p, _rx) = join(&mut s, [0.5, -60.0, 3.5]);
    s.players.get_mut(&p).unwrap().gamemode = 1;
    let hoglin = new(&mut s, "minecraft:hoglin", 6.5, 8.5, Some("{Age:-3}"));
    assert_eq!(s.mobs.list[&hoglin].attrs.base(attr::ATTACK_DAMAGE), 0.5, "a young one");
    run(&mut s, 5);
    assert_eq!(s.mobs.list[&hoglin].attrs.base(attr::ATTACK_DAMAGE), 9.0, "grown up");
    // One that a plugin made like it has it too, but for what is said of itself.
    let guard = new(&mut s, "town:guard", 12.5, 8.5, None);
    let m = &s.mobs.list[&guard];
    assert_eq!((m.max_health(), m.attrs.base(attr::MOVEMENT_SPEED), m.told_experience()), (40.0, 0.3, Some(12)));

    assert!(s.hurt_mob(zombie, 1000.0, DamageKind::PlayerAttack, Some(p)));
    run(&mut s, 25);
    let points: i32 = s.entities.values().filter_map(|e| if let Body::Xp { value, count } = e.body { Some(value as i32 * count as i32) } else { None }).sum();
    assert_eq!(points, 9);
}

/// Where the game's own mobs turn up is as plugins say, in the biomes they name; of two that name one, the later counts.
#[test]
fn plugins_say_where_the_games_mobs_turn_up() {
    use crate::game::mob::spawn::{biome_settings, games_own};
    use crate::game::mob::types::Category;
    let _s = sim("where_mobs_are");
    let place = |biomes: &[&str], weight, min, max| pl::MobSpawn { biomes: biomes.iter().map(|b| b.to_string()).collect(), weight, min, max };
    let says = |plugin: &str, mob: &str, spawns: Vec<pl::MobSpawn>| (plugin.to_string(), pl::MobChange { spawns, ..change(mob) });
    let mob_changes = vec![
        says("calm", "minecraft:zombie", vec![place(&["*"], 0, 1, 1), place(&["minecraft:desert", "minecraft:plains"], 7, 2, 3)]),
        says("wild", "zombie", vec![place(&["minecraft:plains"], 300, 5, 5)]),
        says(
            "wild",
            "minecraft:cow",
            vec![place(&["minecraft:desert"], 8, 4, 4), place(&["minecraft:nowhere"], 8, 4, 4), place(&["minecraft:plains"], 8, 9, 4)],
        ),
        // Villagers are of no group that turns up by itself.
        says("wild", "minecraft:villager", vec![place(&["minecraft:desert"], 8, 4, 4)]),
    ];
    let usual = biome_settings(Dim::Overworld, None);
    let declared = content::Declared { mobs: declared(), mob_changes, ..Default::default() };
    let _content = content::tests::with_content(content::Registry::build(content::check(declared), 900).unwrap());
    let told = biome_settings(Dim::Overworld, None);
    let r = crate::data::blocks::registry();
    let find = |all: &crate::game::mob::spawn::Biomes, biome: &str, c: Category, mob: &str| {
        let list = all[r.biome(biome.strip_prefix("minecraft:").unwrap()).unwrap() as usize].mobs(c).clone();
        assert_eq!(list.total, list.entries.iter().map(|e| e.weight).sum::<i32>());
        let ty = mob::own::type_named(mob).unwrap();
        list.entries.iter().filter(|e| e.ty == ty && e.own.is_none()).map(|e| (e.weight, format!("{:?}", e.count))).collect::<Vec<_>>()
    };
    let zombies = |biome| find(&told, biome, Category::Monster, "minecraft:zombie");
    assert_eq!(zombies("minecraft:plains"), [(300, "Const(5)".into())]);
    assert_eq!(zombies("minecraft:desert"), [(7, "Uniform(2, 3)".into())]);
    assert!(zombies("minecraft:forest").is_empty() && !find(&usual, "minecraft:forest", Category::Monster, "minecraft:zombie").is_empty());
    assert_eq!(find(&told, "minecraft:desert", Category::Creature, "minecraft:cow"), [(8, "Const(4)".into())]);
    for (biome, c, mob) in [("minecraft:plains", Category::Creature, "minecraft:cow"), ("minecraft:forest", Category::Monster, "minecraft:creeper")] {
        assert_eq!(find(&told, biome, c, mob), find(&usual, biome, c, mob));
    }
    assert!(find(&told, "minecraft:desert", Category::Misc, "minecraft:villager").is_empty());
    // What the game has itself, as add-ons are told.
    let own = games_own();
    let line = |mob: &str, biome: &str| own.iter().find(|l| l.0 == mob && l.1 == biome).map(|l| (l.2, l.3, l.4));
    assert_eq!(line("minecraft:zombie", "minecraft:plains"), Some((90, 4, 4)));
    assert_eq!(line("minecraft:enderman", "minecraft:plains"), Some((10, 1, 4)));
    assert_eq!(line("minecraft:villager", "minecraft:plains"), None);
}

/// Nothing of it stays with the mobs of a world: without the plugin they are as before, and those
/// that were there before it are as it says. What somebody gave one of them is its own.
#[test]
fn changes_to_mobs_come_and_go_with_the_plugin() {
    let mut s = sim("changed_mobs_saved");
    calm(&mut s);
    let set = |s: &mut Sim, id: i32, v: f64| s.mobs.list.get_mut(&id).unwrap().attrs.set_base(attr::MAX_HEALTH, v);
    let strength = |m: &mob::Mob| (m.max_health(), m.attrs.base(attr::MOVEMENT_SPEED));
    let before = [new(&mut s, "zombie", 0.5, 0.5, None), new(&mut s, "zombie", 3.5, 0.5, None)];
    set(&mut s, before[1], 25.0);
    run(&mut s, 2);
    let saved = before.map(|id| save::save(&s.mobs.list[&id]));
    let vanilla = strength(&s.mobs.list[&before[0]]);
    assert_eq!(vanilla.0, 20.0);

    let (mut s, content) = hard("changed_mobs_saved_too");
    let read = |c: &Compound| strength(&save::read(c, 9).unwrap());
    assert_eq!((read(&saved[0]), read(&saved[1])), ((44.0, 0.3), (25.0, 0.3)));
    let now = [(); 3].map(|_| new(&mut s, "zombie", 0.5, 0.5, None));
    set(&mut s, now[1], 25.0);
    // (Just what it is in the game, but by somebody's word.)
    set(&mut s, now[2], 20.0);
    run(&mut s, 2);
    let saved = now.map(|id| save::save(&s.mobs.list[&id]));
    assert_eq!(saved.each_ref().map(read), [(44.0, 0.3), (25.0, 0.3), (20.0, 0.3)]);
    // `/data merge` and the like read a mob anew.
    Host::run_command(&mut *s, "execute as @e[type=zombie] run data merge entity @s {CustomName:\"x\"}");
    assert!(now.iter().all(|id| s.mobs.list[id].custom_name.is_some()));
    let mut all: Vec<_> = now.iter().map(|id| strength(&s.mobs.list[id]).0).collect();
    all.sort_by(f32::total_cmp);
    assert_eq!(all, [20.0, 25.0, 44.0]);
    drop(content);
    assert_eq!(saved.each_ref().map(read), [vanilla, (25.0, vanilla.1), (20.0, vanilla.1)]);
}
