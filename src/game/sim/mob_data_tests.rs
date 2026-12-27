//! What mobs save, and what damage and lightning do to things that are not mobs, where a
//! comparison of every type with vanilla (over RCON) found Flint different.

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};
use crate::game::damage::DamageKind;
use crate::game::effect::{self, Effect};
use crate::game::mob::combat::can_be_affected;
use crate::game::mob::types;
use crate::game::mob::types_gen::attr;
use crate::nbt::{Tag, Want};

#[test]
fn mobs_save_what_vanilla_saves() {
    let mut t = sim("mob-data");
    let speed = |t: &TestSim, id: i32| {
        let c = t.mob_nbt(id).unwrap();
        let l = c.list("attributes").unwrap();
        l.iter()
            .filter_map(|a| a.as_compound())
            .map(|a| (a.str("id").unwrap()["minecraft:".len()..].to_string(), a.get("base").and_then(Tag::as_f64).unwrap()))
            .collect::<Vec<_>>()
    };
    let g = t.summon_nbt("ravager", [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    assert_eq!(speed(&t, g), [], "nobody looked at it before its first tick");
    t.mobs.list.get_mut(&g).unwrap().age = 1;
    assert_eq!(speed(&t, g), [("movement_speed".to_string(), 0.3)], "the speed, as the double it is, and no other default");
    let z = t.summon_nbt("husk", [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    t.mobs.list.get_mut(&z).unwrap().age = 1;
    assert_eq!(speed(&t, z), [("movement_speed".to_string(), 0.23_f32 as f64)]);
    // Every living thing has a brain, only those that can be babies an age.
    let c = t.mob_nbt(z).unwrap();
    assert_eq!(c.compound("Brain").and_then(|b| b.compound("memories")).map(|m| m.0.len()), Some(0));
    for (name, ages) in [("slime", false), ("parrot", false), ("camel_husk", false), ("zombie_nautilus", false), ("camel", true), ("nautilus", true)] {
        let id = t.summon_nbt(name, [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
        assert_eq!(t.mob_nbt(id).unwrap().get("Age").is_some(), ages, "{name}");
    }
    // Data is read before the mob is put in its place.
    let turtle = t.summon_nbt("turtle", [40.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    assert_eq!(t.mob_nbt(turtle).unwrap().get("home_pos"), Some(&Tag::IntArray(vec![0, 0, 0])));
    // A wild wolf's health is its own, whatever its data says; a tame one keeps it.
    let wild = t.summon_nbt("wolf", [0.5, -60.0, 0.5], &nbt("{attributes:[{id:\"minecraft:max_health\",base:100d}]}")).unwrap();
    assert_eq!(t.mobs.list[&wild].attr(attr::MAX_HEALTH), 8.0);
    let tame = t.summon_nbt("wolf", [0.5, -60.0, 0.5], &nbt("{Owner:[I;1,2,3,4],attributes:[{id:\"minecraft:max_health\",base:100d}]}")).unwrap();
    assert_eq!(t.mobs.list[&tame].attr(attr::MAX_HEALTH), 100.0);
}

#[test]
fn lightning_breaks_boats_but_not_paintings() {
    let mut t = sim("mob-data-bolt");
    let (_p, _rx) = join(&mut t, [12.5, -60.0, 0.5]);
    let boat = t.summon("oak_boat", [0.5, -60.0, 0.5]).unwrap();
    let cart = t.summon("minecart", [1.5, -60.0, 1.5]).unwrap();
    let knot = t.summon_nbt("leash_knot", [0.5, -60.0, 2.5], &nbt("{Tags:[\"a\"]}")).expect("knots come from data too");
    t.summon_nbt("lightning_bolt", [0.5, -60.0, 0.5], &nbt("{Tags:[\"a\"]}")).expect("and so do bolts");
    for _ in 0..3 {
        t.tick += 1;
        t.tick_projectiles();
    }
    let there = |id: i32| t.mobs.list.get(&id).is_some_and(|m| !m.removed);
    assert_eq!([boat, cart, knot].map(there), [false, false, true]);
}

#[test]
fn a_shulker_bullet_breaks_at_any_hurt() {
    let mut t = sim("mob-data-bullet");
    let b = t.summon_nbt("shulker_bullet", [0.5, -58.0, 0.5], &nbt("{NoGravity:1b}")).unwrap();
    assert!(t.hurt_mob(b, 0.5, DamageKind::Generic, None));
    assert!(t.mobs.list.get(&b).is_none_or(|m| m.removed));
}

/// `EnderDragon.hurt`: whatever no player is behind counts as a hit and takes nothing, but
/// for blasts.
#[test]
fn dragons_shrug_off_what_no_player_does() {
    let mut t = sim("mob-data-dragon");
    let d = t.summon_nbt("ender_dragon", [0.5, -40.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    let mut hit = |kind| {
        t.mobs.list.get_mut(&d).unwrap().invulnerable_time = 0;
        let counts = t.hurt_mob(d, 10.0, kind, None);
        (counts, t.mobs.list[&d].health)
    };
    assert_eq!(hit(DamageKind::Magic), (true, 200.0));
    assert_eq!(hit(DamageKind::Fall), (true, 200.0));
    // A quarter and one, on the body.
    assert_eq!(hit(DamageKind::Explosion), (true, 196.5));
}

/// `canBeAffected`: what each kind shrugs off comes from the tags.
#[test]
fn some_effects_never_take_hold_of_some_mobs() {
    let mut t = sim("mob-data-immune");
    let immune = [
        ("wither_skeleton", "wither"),
        ("zombie", "poison"),
        ("zombie", "regeneration"),
        ("spider", "poison"),
        ("nautilus", "poison"),
        ("parched", "weakness"),
        ("polar_bear", "freezing"),
        ("slime", "oozing"),
        ("silverfish", "infested"),
    ];
    for (i, (ty, effect)) in immune.into_iter().enumerate() {
        let m = t.summon_nbt(ty, [i as f64 * 3.0 + 0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
        let pig = t.summon_nbt("pig", [i as f64 * 3.0 + 0.5, -60.0, 4.5], &nbt("{NoAI:1b}")).unwrap();
        let e = Effect::new(effect::by_name(effect).unwrap(), 100, 0);
        let takes = |id: i32| can_be_affected(&t.mobs.list[&id], &e);
        assert_eq!((takes(m), takes(pig)), (false, true), "{effect} on {ty}");
    }
}

/// `getTarget`: who may not be attacked is no target, and is one again once it may be.
#[test]
fn a_target_out_of_bounds_is_none_until_it_is_back() {
    let mut t = sim("mob-data-target");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [6.5, -60.0, 0.5]);
    let cow = t.summon_nbt("cow", [0.5, -60.0, 0.5], &nbt("{}")).unwrap();
    let husk = t.summon_nbt("husk", [0.5, -60.0, 6.5], &nbt("{NoAI:1b}")).unwrap();
    for target in [p, husk] {
        // What the cow goes for, once its target can (not) be attacked.
        let after = |t: &mut TestSim, safe: bool| {
            match t.players.get_mut(&target) {
                Some(p) => p.gamemode = safe as u8,
                None => t.mobs.list.get_mut(&target).unwrap().invulnerable = safe,
            }
            run(t, 2);
            t.mobs.list[&cow].target
        };
        t.mobs.list.get_mut(&cow).unwrap().set_target(Some(target));
        assert_eq!([after(&mut t, false), after(&mut t, true), after(&mut t, false)], [Some(target), None, Some(target)]);
        // Told to let go meanwhile, it does.
        after(&mut t, true);
        t.mobs.list.get_mut(&cow).unwrap().set_target(None);
        assert_eq!(after(&mut t, false), None);
    }
}

/// `checkTotemDeathProtection`: whatever has the `death_protection` component saves its holder,
/// but not from `/kill`.
#[test]
fn totems_save_mobs_from_blows_but_not_from_kill() {
    let mut t = sim("mob-totem");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [6.5, -60.0, 0.5]);
    let holding = |item: &str| nbt(&format!("{{NoAI:1b,PersistenceRequired:1b,equipment:{{offhand:{item}}}}}"));
    let totem = "{id:\"minecraft:totem_of_undying\",count:1}";
    let charm = "{id:\"minecraft:stick\",count:2,components:{\"minecraft:death_protection\":{}}}";
    let dud = "{id:\"minecraft:totem_of_undying\",count:1,components:{\"!minecraft:death_protection\":{}}}";
    for (item, kill, effects, left) in [(totem, false, Some(3), 0), (charm, false, Some(0), 1), (dud, false, None, 1), (totem, true, None, 1)] {
        let m = t.summon_nbt("cow", [0.5, -60.0, 0.5], &holding(item)).unwrap();
        run(&mut t, 1);
        t.console_command(if kill { "kill @e[type=cow]" } else { "damage @e[type=cow,limit=1] 100" }, false);
        let c = &t.mobs.list[&m];
        assert_eq!((c.health == 1.0).then_some(c.effects.len()), effects, "{item}");
        assert_eq!(c.equipment[crate::game::mob::slot::OFFHAND].count, left, "{item}");
        t.console_command("kill @e[type=cow]", false);
        run(&mut t, 25);
    }
    // The same for players, who also count it among the things they used.
    t.console_command("item replace entity @p weapon.offhand with stick[death_protection={}] 2", false);
    t.console_command("damage @p 100", false);
    assert_eq!(t.players[&p].health, 1.0);
    assert_eq!(t.players[&p].inv.slots[crate::game::inventory::OFFHAND].count, 1);
    let used = crate::game::stats::Stat::item(crate::game::stats::USED, crate::data::items::item_id("stick").unwrap());
    assert_eq!(t.stat_value(p, used), 1);
}

/// Mobs and one player live on.
fn live(t: &mut TestSim, player: i32, ticks: usize) {
    for _ in 0..ticks {
        t.tick_effects(player);
        run(t, 1);
    }
}

/// `MobEffect.addAttributeModifiers`: what an effect changes is saved with the attributes, and
/// an effect that comes from data alone changes nothing.
#[test]
fn effects_change_attributes_as_long_as_they_last() {
    let mut t = sim("mob-effect-attributes");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [6.5, -60.0, 0.5]);
    let z = t.summon_nbt("zombie", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,PersistenceRequired:1b}")).unwrap();
    let saved = |t: &TestSim, id: i32| {
        let c = if id == p { t.players[&p].to_nbt() } else { t.mob_nbt(id).unwrap() };
        let of = |a: &Tag| Some(a.as_compound()?.list("modifiers")?.iter().filter_map(|m| Some(m.as_compound()?.str("id")?.to_string())).collect::<Vec<_>>());
        c.list("attributes").unwrap_or(&[]).iter().filter_map(of).flatten().filter(|id| id.starts_with("minecraft:effect.")).collect::<Vec<_>>()
    };
    let speed = |t: &TestSim| t.mobs.list[&z].attr(attr::MOVEMENT_SPEED);
    let usual = speed(&t);
    for id in [z, p] {
        let who = if id == p { "@p" } else { "@e[type=zombie,limit=1]" };
        t.console_command(&format!("effect give {who} speed 1 1"), false);
        t.console_command(&format!("effect give {who} absorption 1 1"), false);
        let mut got = saved(&t, id);
        got.sort();
        assert_eq!(got, ["minecraft:effect.absorption", "minecraft:effect.speed"]);
    }
    assert!((speed(&t) / usual - 1.4).abs() < 1e-6, "two fifths faster");
    assert_eq!((t.mobs.list[&z].absorption, t.players[&p].absorption), (8.0, 8.0));
    // A player's come back with the effects, and go with them.
    let again = t.players[&p].to_nbt();
    t.players.get_mut(&p).unwrap().load_nbt(again);
    assert_eq!(saved(&t, p).len(), 2);
    live(&mut t, p, 25);
    assert_eq!((saved(&t, z), saved(&t, p)), (vec![], vec![]));
    assert_eq!((speed(&t), t.mobs.list[&z].absorption, t.players[&p].absorption), (usual, 0.0, 0.0));
    // What was changed once is saved, also back at its usual value.
    let c = t.mob_nbt(z).unwrap();
    let mut names: Vec<_> = c.list("attributes").unwrap().iter().filter_map(|a| a.as_compound()?.str("id")).collect();
    names.sort();
    assert_eq!(names, ["minecraft:max_absorption", "minecraft:movement_speed"]);
    let fast = t.summon_nbt("zombie", [0.5, -60.0, 4.5], &nbt("{NoAI:1b,active_effects:[{id:\"minecraft:speed\",duration:100,amplifier:4}]}")).unwrap();
    assert_eq!((t.mobs.list[&fast].effects.len(), t.mobs.list[&fast].attr(attr::MOVEMENT_SPEED)), (1, usual));
}

/// Instant effects given with a duration act on every tick of it, as far as a mob can be hurt.
#[test]
fn instant_effects_with_a_duration_act_as_long() {
    let mut t = sim("mob-instant-effects");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [6.5, -60.0, 0.5]);
    let cow = t.summon_nbt("cow", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,Health:10f}")).unwrap();
    let z = t.summon_nbt("zombie", [0.5, -60.0, 4.5], &nbt("{NoAI:1b,PersistenceRequired:1b,Health:20f}")).unwrap();
    t.console_command("effect give @e[type=cow] instant_damage 1 0", false);
    t.console_command("effect give @e[type=zombie] instant_health 15 0", false);
    t.console_command("effect give @p instant_damage 1 0", false);
    assert_eq!((t.mobs.list[&cow].health, t.players[&p].health), (10.0, 20.0), "from the next tick on");
    live(&mut t, p, 2);
    assert_eq!((t.mobs.list[&cow].health, t.mobs.list[&z].health, t.players[&p].health), (4.0, 14.0, 14.0));
    live(&mut t, p, 18);
    assert_eq!((t.mobs.list[&cow].health, t.mobs.list[&z].health, t.players[&p].health.floor()), (4.0, 8.0, 14.0));
}

/// Once an animal walks to its mate, only the mate's love counts (`BreedGoal.canContinueToUse`):
/// one that was hurt on the way, or is still resting from the last time, breeds all the same.
#[test]
fn an_animal_out_of_love_breeds_when_already_on_its_way() {
    let mut t = sim("mob-breed-on");
    calm(&mut t);
    let _p = join(&mut t, [0.5, -60.0, 16.5]);
    let a = t.summon_nbt("cow", [0.5, -60.0, 0.5], &nbt("{InLove:600,Age:100}")).unwrap();
    let b = t.summon_nbt("cow", [2.5, -60.0, 0.5], &nbt("{InLove:600}")).unwrap();
    // Neither wants anything of these two.
    let c = t.summon_nbt("sheep", [0.5, -60.0, 9.5], &nbt("{InLove:600}")).unwrap();
    let d = t.summon_nbt("sheep", [2.5, -60.0, 9.5], &nbt("{}")).unwrap();
    run(&mut t, 4);
    assert_eq!((t.mobs.list[&a].in_love, t.mobs.list[&b].in_love > 0), (0, true));
    run(&mut t, 80);
    let calves = t.mobs.list.values().filter(|m| m.baby_age < 0).count();
    assert_eq!(calves, 1);
    assert!([a, b].iter().all(|id| t.mobs.list[id].baby_age > 5900 && t.mobs.list[id].in_love == 0), "both rest");
    assert_eq!((t.mobs.list[&c].baby_age, t.mobs.list[&d].baby_age), (0, 0));
}

/// A llama goes to a trader's llama, never the other way round: their young one is a llama.
#[test]
fn a_llama_and_a_traders_llama_have_a_llama() {
    let mut t = sim("mob-breed-llamas");
    calm(&mut t);
    let _p = join(&mut t, [0.5, -60.0, 16.5]);
    for i in 0..4 {
        // Either first, on even and on odd ticks.
        let (a, b) = if i < 2 { ("trader_llama", "llama") } else { ("llama", "trader_llama") };
        for (ty, x) in [(a, 0.5), (b, 2.5)] {
            t.summon_nbt(ty, [x + i as f64 * 20.0 - 30.0, -60.0, 0.5], &nbt("{Tame:1b,InLove:600}")).unwrap();
        }
        t.summon_nbt("marker", [0.5, -60.0, 0.5], &nbt("{}")).unwrap();
    }
    run(&mut t, 80);
    let young: Vec<_> = t.mobs.list.values().filter(|m| m.baby_age < 0).map(|m| m.ty).collect();
    assert_eq!(young, [crate::game::mob::types_gen::id::LLAMA; 4]);
}

/// `/summon` reads even a mob without data from data, so what a type has on by itself is off.
/// What comes from an egg or a spawner has it.
#[test]
fn summoned_mobs_lack_what_their_type_has_by_itself() {
    let mut t = sim("mob-summoned-bare");
    calm(&mut t);
    let took = |t: &TestSim, id: i32| (t.mobs.list[&id].can_pick_up_loot, t.mobs.list[&id].persistent);
    for (name, summoned, spawned) in [
        ("villager", (false, false), (true, false)),
        ("fox", (false, false), (true, false)),
        ("elder_guardian", (false, false), (false, true)),
        ("pillager", (true, false), (false, false)),
    ] {
        let a = t.summon_nbt(name, [0.5, -60.0, 0.5], &nbt("{}")).unwrap();
        let ty = t.mobs.list[&a].ty;
        let b = t.spawn_mob(ty, [4.5, -60.0, 0.5], crate::game::mob::SpawnReason::SpawnItemUse, None);
        assert_eq!((took(&t, a), took(&t, b)), (summoned, spawned), "{name}");
    }
}

#[test]
fn who_hurt_a_mob_is_saved() {
    let mut t = sim("mob-hurt-by");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [2.5, -60.0, 0.5]);
    let uuid = t.players[&p].snap.uuid;
    let cow = t.summon_nbt("cow", [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    assert!(t.mob_nbt(cow).unwrap().get("last_hurt_by_mob").is_none());
    t.hurt_mob(cow, 1.0, DamageKind::PlayerAttack, Some(p));
    run(&mut t, 5);
    let mut data = t.mob_nbt(cow).unwrap();
    assert_eq!(data.int("last_hurt_by_player_memory_time"), Some(95));
    assert_eq!(data.int("ticks_since_last_hurt_by_mob"), Some(5));
    // Another one made from the data knows them again, and for as long.
    data.remove("UUID");
    data.remove("Pos");
    let twin = t.summon_nbt("cow", [0.5, -60.0, 4.5], &data).unwrap();
    run(&mut t, 1);
    let m = &t.mobs.list[&twin];
    assert_eq!((m.last_hurt_by_mob, m.last_hurt_by_player, m.last_hurt_by_player_time), (Some(p), Some((p, uuid)), 94));
    run(&mut t, 100);
    let m = &t.mobs.list[&twin];
    assert!(m.last_hurt_by_mob.is_none() && m.last_hurt_by_player.is_none());
    assert!(t.mob_nbt(twin).unwrap().get("last_hurt_by_player").is_none());
}

/// The same of a player, who may have done it themselves (`/damage @p 1 dry_out by @s`).
#[test]
fn who_hurt_a_player_is_saved() {
    let mut t = sim("player-hurt-by");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [2.5, -60.0, 0.5]);
    let zombie = t.summon_nbt("zombie", [0.5, -60.0, 4.5], &nbt("{NoAI:1b}")).unwrap();
    let (me, it) = (t.players[&p].snap.uuid, t.mobs.list[&zombie].uuid);
    let run = |t: &mut TestSim, n: u32| {
        for _ in 0..n {
            run(t, 1);
            t.player_base_tick(p);
            t.players.get_mut(&p).unwrap().invulnerable = 0;
        }
    };
    let said = |t: &TestSim| {
        let c = t.ent_nbt(p).unwrap();
        let who = |k: &str| c.get(k).and_then(crate::game::mob::save::uuid_of);
        (who("last_hurt_by_mob").zip(c.int("ticks_since_last_hurt_by_mob")), who("last_hurt_by_player").zip(c.int("last_hurt_by_player_memory_time")))
    };
    assert_eq!(said(&t), (None, None));
    assert!(t.hurt(p, 1.0, DamageKind::MobAttack, Some(zombie), 0.0));
    run(&mut t, 5);
    assert_eq!(said(&t), (Some((it, 5)), None));
    assert!(t.hurt(p, 2.0, DamageKind::DryOut, Some(p), 0.0));
    run(&mut t, 5);
    assert_eq!(said(&t), (Some((me, 5)), Some((me, 95))));
    // Who leaves and comes back still knows it, for as long as it would have been.
    let saved = t.players[&p].to_nbt();
    let pl = t.players.get_mut(&p).unwrap();
    (pl.hurt_by, pl.hurt_by_player) = (None, None);
    pl.load_nbt(saved);
    run(&mut t, 20);
    assert_eq!((said(&t), t.kill_credit(p)), ((Some((me, 25)), Some((me, 75))), Some(p)));
    run(&mut t, 75);
    assert_eq!(said(&t), (Some((me, 100)), Some((me, 0))));
    run(&mut t, 1);
    assert_eq!(said(&t), (None, None));
    // A dead mob is forgotten at once, one that is just gone never.
    assert!(t.hurt(p, 1.0, DamageKind::MobAttack, Some(zombie), 0.0));
    t.mobs.list.get_mut(&zombie).unwrap().removed = true;
    run(&mut t, 120);
    assert_eq!((said(&t), t.kill_credit(p)), ((Some((it, 120)), None), None));
    let cow = t.summon_nbt("cow", [0.5, -60.0, 4.5], &nbt("{NoAI:1b}")).unwrap();
    assert!(t.hurt(p, 1.0, DamageKind::MobAttack, Some(cow), 0.0));
    t.hurt_mob(cow, 100.0, DamageKind::Generic, None);
    run(&mut t, 2);
    assert_eq!(said(&t), (None, None));
}

#[test]
fn anger_lasts_as_long_as_the_data_says() {
    let mut t = sim("mob-anger-data");
    calm(&mut t);
    let ends = |t: &mut TestSim, ty: &str, data: &str| {
        let id = t.summon_nbt(ty, [0.5, -60.0, 0.5], &nbt(data)).unwrap();
        t.mob_nbt(id).unwrap().int("anger_end_time").unwrap()
    };
    let now = t.world.game_time() as i64;
    for ty in ["wolf", "bee", "enderman", "iron_golem", "polar_bear", "zombified_piglin"] {
        assert_eq!(ends(&mut t, ty, "{NoAI:1b}"), -1, "{ty}");
        assert_eq!(ends(&mut t, ty, "{NoAI:1b,AngerTime:300}"), now + 300, "{ty}");
        assert_eq!(ends(&mut t, ty, "{NoAI:1b,anger_end_time:77L,AngerTime:300}"), 77, "{ty}");
    }
    // One that was made and not read is calm in its own way.
    let (_p, _rx) = join(&mut t, [2.5, -60.0, 0.5]);
    let piglin = t.summon_nbt("piglin", [0.5, -60.0, 0.5], &nbt("{TimeInOverworld:299}")).unwrap();
    run(&mut t, 5);
    let (id, _) = t.mobs.list.iter().find(|(id, m)| m.t.name == "zombified_piglin" && **id > piglin).expect("turned");
    assert_eq!(t.mob_nbt(*id).unwrap().int("anger_end_time"), Some(0));
}

/// What kinds of ground cost each kind of mob on its way, where kinds differ from most others.
#[test]
fn mobs_mind_fire_water_and_lava_as_in_vanilla() {
    use crate::game::mob::blocks::PathType::*;
    let mut t = sim("mob-ground");
    calm(&mut t);
    for (kind, want) in [
        ("cow", [-1.0, 16.0, 8.0, -1.0]),
        ("frog", [-1.0, 16.0, 4.0, -1.0]),
        ("polar_bear", [-1.0, 16.0, 8.0, -1.0]),
        ("camel_husk", [-1.0, 16.0, 8.0, -1.0]),
        ("chicken", [-1.0, 16.0, 0.0, -1.0]),
        ("parrot", [-1.0, -1.0, 8.0, -1.0]),
        ("strider", [0.0, 0.0, -1.0, 0.0]),
        ("nautilus", [-1.0, 16.0, 0.0, -1.0]),
        ("zombie", [16.0, 8.0, 8.0, -1.0]),
        ("zombified_piglin", [16.0, 8.0, 8.0, 8.0]),
        ("piglin", [-1.0, 16.0, 8.0, -1.0]),
        ("wither_skeleton", [16.0, 8.0, 8.0, 8.0]),
    ] {
        let id = t.summon(kind, [0.5, -60.0, 0.5]).unwrap();
        let ai = &t.mobs.list[&id].ai;
        assert_eq!([Fire, FireInNeighbor, Water, Lava].map(|p| ai.malus(p)), want, "{kind}");
    }
}

#[test]
fn of_data_that_is_partly_wrong_mobs_take_the_rest() {
    let mut t = sim("mob-data-wrong");
    // What `/data merge entity` does, and a field of what the mob then has.
    let mut merged = |kind: &str, data: &[&str], key: &str| {
        let id = t.summon_nbt(kind, [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
        for d in data {
            let mut c = t.mob_nbt(id).unwrap();
            crate::game::spawner::merge(&mut c, &nbt(d));
            crate::game::container::settle_entity(&mut c);
            assert!(t.load_mob_nbt(id, &c));
        }
        t.mob_nbt(id).unwrap().get(key).cloned()
    };
    let is = |s: &str| Some(crate::command::snbt::parse_str(s).ok().unwrap());
    // A modifier stays until another takes its place, and one of no known operation is none.
    let first = r#"{attributes:[{id:"max_health",base:30,modifiers:[{id:"a:b",amount:2,operation:"add_value"},{id:"c",amount:1,operation:"nope"}]}]}"#;
    let then = r#"{attributes:[{id:"max_health",base:10,modifiers:[{id:"a:d",amount:3,operation:"add_value"},{amount:4,operation:"add_value"}]}]}"#;
    let has = merged("cow", &[first, then], "attributes").unwrap();
    let health = has.as_list().unwrap().iter().find(|a| a.as_compound().unwrap().str("id") == Some("minecraft:max_health")).cloned();
    assert_eq!(
        health,
        is(r#"{id:"minecraft:max_health",base:10d,modifiers:[{id:"a:b",amount:2d,operation:"add_value"},{id:"a:d",amount:3d,operation:"add_value"}]}"#)
    );
    assert_eq!(merged("allay", &[r#"{Inventory:[{count:3},{id:"bread",count:4},{id:"bread",count:2}]}"#], "Inventory"), is(r#"[{id:"minecraft:bread",count:6}]"#));
    assert_eq!(merged("warden", &[r#"{anger:{suspects:[{uuid:[I;1,2,3,4],anger:5}]}}"#], "anger"), is("{suspects:[{uuid:[I;1,2,3,4],anger:5}]}"));
    assert_eq!(merged("warden", &[r#"{anger:{suspects:[{uuid:[I;1,2,3,4],anger:5},{anger:6}]}}"#], "anger"), is("{}"));
    // Lists of numbers that are too long count as far as they go, but for what is heard.
    let heard = |pos: &str| format!(r#"{{listener:{{event:{{game_event:"step",distance:1f,pos:{pos}}},selector:{{tick:-1L}},event_delay:3}}}}"#);
    let event = |t: Option<Tag>| t.unwrap().as_compound().unwrap().get("event").is_some();
    assert!(event(merged("allay", &[&heard("[1d,2d,3d]")], "listener")));
    assert!(!event(merged("allay", &[&heard("[1d,2d,3d,4d]")], "listener")));
    let shape = merged("text_display", &["{transformation:{translation:[1,2,3,4],scale:[2,2,2],left_rotation:[0,0,0,1],right_rotation:[0,0,0,1,5]}}"], "transformation");
    assert_eq!(shape.unwrap().as_compound().unwrap().get("translation").cloned(), is("[1f,2f,3f]"));
    assert_eq!(merged("text_display", &[r#"{text:"a"}"#, "{text:{text:{b:1}}}"], "text"), is(r#""a""#));
    let block = r#"{block_state:{id:"oak_stairs",properties:{facing:"west",half:[1,2],waterlogged:"true"}}}"#;
    let block = merged("block_display", &[block], "block_state").unwrap();
    let props = block.as_compound().unwrap().compound("properties").unwrap().clone();
    assert_eq!(["facing", "half", "waterlogged"].map(|k| props.str(k)), [Some("west"), Some("bottom"), Some("true")]);
    assert_eq!(merged("enderman", &[r#"{carriedBlockState:{Name:"minecraft:stone"}}"#], "carriedBlockState"), None);
    // A cube is given what its size makes of it before the attributes in the data are read.
    let mut health = |kind: &str, then: &str| {
        let has = merged(kind, &[r#"{Size:1,attributes:[{id:"max_health",base:30}]}"#, then], "attributes").unwrap();
        has.as_list().unwrap().iter().find_map(|a| a.as_compound().filter(|a| a.str("id") == Some("minecraft:max_health"))?.float("base"))
    };
    for (kind, by_size) in [("slime", 4.0), ("magma_cube", 4.0), ("sulfur_cube", 8.0)] {
        assert_eq!(health(kind, "{Health:3f}"), Some(30.0), "{kind}");
        assert_eq!(health(kind, r#"{attributes:[{id:"cow",base:5}]}"#), Some(by_size), "{kind}");
    }
    // Any new data settles what kind of villager one is, since it says so.
    for (kind, data, settled) in [("villager", None, "0b"), ("villager", Some("{Health:5f}"), "1b"), ("zombie_villager", Some("{Health:5f}"), "1b")] {
        assert_eq!(merged(kind, data.as_slice(), "VillagerDataFinalized"), is(settled), "{kind}");
    }
}

/// A goat's head goes no further than 15 degrees from its body, also when it is summoned, turned
/// and changed by commands. Camels say they are tame, and hold themselves to be once that was read.
#[test]
fn goats_keep_their_heads_and_camels_their_word() {
    use crate::game::mob::{kinds::horse, types_gen::id as ty};
    let mut t = sim("mob-data-heads");
    let goat = t.summon_nbt("goat", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,Rotation:[-124f,0f]}")).unwrap();
    let head = |t: &TestSim| t.mobs.list[&goat].head_yaw;
    assert_eq!(head(&t), -15.0, "its body still pointed south as it was read");
    t.mobs.list.get_mut(&goat).unwrap().body_yaw = -30.0;
    let c = t.mob_nbt(goat).unwrap();
    assert!(t.load_mob_nbt(goat, &c));
    assert_eq!((head(&t), t.mobs.list[&goat].body_yaw), (-45.0, -124.0));
    t.turn_ent(goat, [160.0, 0.0]);
    assert_eq!(head(&t), -139.0);
    let camel = t.summon_nbt("camel", [4.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    assert!(!horse::flagged_tame(&t.mobs.list[&camel]));
    let c = t.mob_nbt(camel).unwrap();
    assert!(t.load_mob_nbt(camel, &c));
    assert!(t.mobs.list[&camel].ty == ty::CAMEL && horse::flagged_tame(&t.mobs.list[&camel]));
}

/// What `/data merge` leaves as it was, because vanilla reads it only if it knows it, or tells
/// nobody that it is gone.
#[test]
fn what_data_does_not_know_stays() {
    use crate::game::mob::data::{Value, flag};
    use crate::game::mob::kinds::animal::variant_id;
    use crate::game::mob::types_gen::meta;
    let mut t = sim("mob-data-unread");
    let (_a, _rx) = join(&mut t, [4.5, -60.0, 0.5]);
    let merge = |t: &mut TestSim, id: i32, s: &str| {
        let mut c = t.mob_nbt(id).unwrap();
        for (k, v) in nbt(s).0 {
            c.insert(&k, v);
        }
        assert!(t.load_mob_nbt(id, &c));
    };
    let cat = t.summon_nbt("cat", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,variant:\"red\"}")).unwrap();
    merge(&mut t, cat, "{variant:\"none\"}");
    assert_eq!(t.mobs.list[&cat].data.int(meta::CAT_VARIANT), variant_id("cat_variant", "red").unwrap());
    merge(&mut t, cat, "{variant:\"jellie\"}");
    assert_eq!(t.mobs.list[&cat].data.int(meta::CAT_VARIANT), variant_id("cat_variant", "jellie").unwrap());
    // Clients see the swirls of effects that data took away till there is another effect.
    let swirls = |t: &TestSim| matches!(t.mobs.list[&cat].data.get(meta::LIVING_ENTITY_EFFECT_PARTICLES), Value::Particles(l) if !l.is_empty());
    let hidden = |t: &TestSim| t.mobs.list[&cat].data.flag(meta::ENTITY_SHARED_FLAGS, flag::INVISIBLE);
    merge(&mut t, cat, "{active_effects:[{id:\"minecraft:invisibility\",duration:100}]}");
    run(&mut t, 1);
    assert!(swirls(&t) && hidden(&t));
    merge(&mut t, cat, "{active_effects:[]}");
    run(&mut t, 2);
    assert!(t.mobs.list[&cat].effects.is_empty() && swirls(&t) && hidden(&t));
    // Not so the glow, once data is read again.
    let glows = |t: &TestSim| t.mobs.list[&cat].data.flag(meta::ENTITY_SHARED_FLAGS, flag::GLOWING);
    merge(&mut t, cat, "{active_effects:[{id:\"minecraft:glowing\",duration:100}]}");
    run(&mut t, 1);
    merge(&mut t, cat, "{active_effects:[]}");
    assert!(glows(&t));
    merge(&mut t, cat, "{Air:200s}");
    assert!(!glows(&t));
    // Nobody glides without wings.
    merge(&mut t, cat, "{FallFlying:1b}");
    let glides = |t: &TestSim| t.mobs.list[&cat].data.flag(meta::ENTITY_SHARED_FLAGS, flag::FALL_FLYING);
    assert!(glides(&t));
    run(&mut t, 1);
    assert!(!glides(&t));
}

/// A frame that data turns to another wall stays the entity it was to clients: they hear which way it hangs.
#[test]
fn a_frame_is_turned_by_data() {
    use crate::game::mob::track::MobUpdate;
    use crate::game::mob::types_gen::meta;
    let mut t = sim("mob-data-frame");
    let (_a, mut rx) = join(&mut t, [4.5, -60.0, 0.5]);
    let frame = t.summon_nbt("item_frame", [0.5, -60.0, 0.5], &nbt("{Fixed:1b,Facing:3b}")).unwrap();
    run(&mut t, 2);
    while rx.try_recv().is_ok() {}
    let mut c = t.mob_nbt(frame).unwrap();
    c.insert("Facing", Tag::Byte(4));
    assert!(t.load_mob_nbt(frame, &c));
    run(&mut t, 2);
    let mut turned = false;
    while let Ok(e) = rx.try_recv() {
        match &*e {
            crate::game::Event::MobsHidden(l) => assert!(!l.contains(&frame)),
            crate::game::Event::MobUpdates(l) => {
                turned |= l.iter().any(|u| matches!(u, MobUpdate::Data { id, data, .. } if *id == frame && data.get(meta::HANGING_ENTITY_DIRECTION).as_int() == 4));
            }
            _ => {}
        }
    }
    assert!(turned);
}

/// A command that looks at one field of an entity gets what the whole save has there, of every type
/// (`ent_compare_nbt` compares the two in tests).
#[test]
fn only_what_is_asked_for() {
    let mut t = sim("mob-data-asked");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    for c in ["effect give @p speed 100 1", "item replace entity @p weapon.mainhand with stick", "item replace entity @p armor.head with stone", "xp add @p 5 levels"] {
        t.console_command(c, false);
    }
    let rich = "CustomName:x,CustomNameVisible:1b,Silent:1b,NoGravity:1b,Glowing:1b,TicksFrozen:5,HasVisualFire:1b,Tags:[a,b,c],data:{a:1},Invulnerable:1b,invulnerable_time:7,\
        NoAI:1b,PersistenceRequired:1b,LeftHanded:1b,DeathLootTable:\"minecraft:blocks/stone\",DeathLootTableSeed:4L,drop_chances:{head:1f},equipment:{mainhand:{id:stick,count:1}},\
        active_effects:[{id:\"minecraft:speed\",duration:99}],InLove:5,Age:-100,Owner:[I;1,2,3,4],LoveCause:[I;1,2,3,4],leash:[I;1,-60,1],home_pos:[I;1,-60,1],home_radius:3,\
        anger_end_time:500L,angry_at:[I;1,2,3,4],Passengers:[{id:\"minecraft:marker\"}],Item:{id:\"minecraft:stone\",count:2},Value:3,fuse:50,explosion_power:3f,PatrolLeader:1b";
    let mut all = vec![p];
    for ty in 0..types::get_count() {
        let name = types::get(ty).name;
        for (k, data) in ["", rich].iter().enumerate() {
            t.console_command(&format!("summon {name} 0.5 -60 0.5 {{UUID:[I;7,7,{k},{ty}],{data}}}"), false);
            all.extend(t.ent_by_uuid(uuid::Uuid::from_u128(7 << 96 | 7 << 64 | (k as u128) << 32 | ty as u128)));
        }
    }
    assert!(all.len() > 280, "{}", all.len());
    let names: std::collections::BTreeSet<String> = all.iter().flat_map(|&id| t.ent_compare_nbt(id, Want::ALL).unwrap().0).map(|e| e.0).chain(["nothing".into()]).collect();
    assert!(names.len() > 200, "{}", names.len());
    for &id in &all {
        for name in &names {
            t.ent_compare_nbt(id, Want::only(&[name]));
        }
        t.ent_compare_nbt(id, Want::only(&["Pos", "Health", "nothing"]));
    }
    // What it is asked whether it has, it is asked in many ways (`ent_has_nbt` compares as well).
    for &id in &all {
        let whole = t.ent_compare_nbt(id, Want::ALL).unwrap();
        for (k, v) in &whole.0 {
            let ask = |v: Tag| crate::nbt::Compound::of(vec![(k.clone(), v)]);
            assert!(t.ent_has_nbt(id, &ask(v.clone())) || matches!(v, Tag::Float(f) if f.is_nan()), "{k}: {v:?}");
            let mut others = vec![Tag::Int(1), Tag::String("a".into()), Tag::Compound(Default::default()), Tag::List(0, vec![])];
            match v {
                Tag::Compound(c) => others.extend(c.0.iter().flat_map(|(n, x)| {
                    let one = |x: Tag| Tag::Compound(crate::nbt::Compound::of(vec![(n.clone(), x)]));
                    [one(x.clone()), one(Tag::Int(7)), one(Tag::Compound(Default::default())), one(Tag::Compound(nbt("{id:\"minecraft:stone\"}")))]
                })),
                Tag::List(ty, l) => others.extend(l.iter().map(|x| Tag::List(*ty, vec![x.clone()])).chain([Tag::List(8, vec![Tag::String("q".into())]), Tag::List(10, vec![Tag::Compound(nbt("{Slot:0b}"))])])),
                _ => {}
            }
            for o in others {
                t.ent_has_nbt(id, &ask(o));
            }
        }
        t.ent_has_nbt(id, &nbt("{}"));
        t.ent_has_nbt(id, &nbt("{Tags:[b],Item:{count:2},item:{},equipment:{mainhand:{id:\"minecraft:stick\"}},OnGround:0b,SelectedItem:{}}"));
    }
    let mut told = |c: &str| t.console_command(c, false).concat();
    assert!(told("data get entity @p SelectedItem.id").contains("minecraft:stick"));
    assert!(told("data get entity @p equipment.head.id").contains("minecraft:stone"));
    assert!(told("execute if entity @a[nbt={XpLevel:5,SelectedItem:{id:\"minecraft:stick\"}}]").contains("passed"));
    assert!(told("execute if entity @a[nbt={XpLevel:4,SelectedItem:{id:\"minecraft:stick\"}}]").contains("failed"));
}

/// A child that data makes grow up walks as the grown-up ones do.
#[test]
fn data_makes_a_child_grow_up() {
    use crate::game::mob::types_gen::attr::MOVEMENT_SPEED;
    let mut t = sim("mob-data-child");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    for kind in ["zombie", "husk", "drowned", "zombie_villager", "zombified_piglin", "piglin"] {
        let id = t.summon_nbt(kind, [0.5, -60.0, 0.5], &nbt("{IsBaby:1b,NoAI:1b}")).unwrap();
        run(&mut t, 1);
        let mut c = t.mob_nbt(id).unwrap();
        let speeds: Vec<f64> = [None, Some(0), Some(1)]
            .into_iter()
            .map(|baby| {
                if let Some(baby) = baby {
                    c.insert("IsBaby", Tag::Byte(baby));
                    assert!(t.load_mob_nbt(id, &c));
                }
                t.mobs.list[&id].attrs.get(MOVEMENT_SPEED)
            })
            .collect();
        assert!(speeds[1] < speeds[0] && speeds[2] == speeds[0], "{kind}: {speeds:?}");
    }
}

/// Growing up through data is growing up, and a phantom of another size bites as hard as that size does.
#[test]
fn data_grows_one_up_as_time_does() {
    use crate::game::mob::types_gen::attr::ATTACK_DAMAGE;
    let mut t = sim("mob-data-age");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    let write = |t: &mut TestSim, id: i32, key: &str, to: i64| {
        let mut c = t.mob_nbt(id).unwrap();
        c.insert(key, Tag::Int(to as i32));
        assert!(t.load_mob_nbt(id, &c));
    };
    let bite = |t: &TestSim, id: i32| t.mobs.list[&id].attrs.base(ATTACK_DAMAGE);
    for (kind, small, big) in [("goat", 1.0, 2.0), ("hoglin", 0.5, 6.0)] {
        let id = t.summon_nbt(kind, [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
        run(&mut t, 1);
        write(&mut t, id, "Age", -500);
        assert_eq!(bite(&t, id), small, "{kind}");
        write(&mut t, id, "Age", 0);
        assert_eq!(bite(&t, id), big, "{kind}");
    }
    let cube = t.summon_nbt("sulfur_cube", [4.5, -60.0, 0.5], &nbt("{NoAI:1b,Age:-500}")).unwrap();
    run(&mut t, 1);
    write(&mut t, cube, "Age", 0);
    let c = t.mob_nbt(cube).unwrap();
    assert_eq!((c.int("Size"), c.float("Health")), (Some(1), Some(8.0)), "it is as big as they get, and well");

    let phantom = t.summon_nbt("phantom", [0.5, -50.0, 0.5], &nbt("{NoAI:1b,size:8}")).unwrap();
    run(&mut t, 1);
    write(&mut t, phantom, "size", 0);
    assert_eq!(bite(&t, phantom), 6.0);
    write(&mut t, phantom, "size", 3);
    assert_eq!(bite(&t, phantom), 9.0);
}

/// Absorption out of data stays until something is done to how much of it there may be, or it takes a blow.
#[test]
fn data_gives_absorption_that_does_not_fit() {
    let mut t = sim("mob-data-absorption");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    let pig = t.summon_nbt("pig", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,AbsorptionAmount:4f}")).unwrap();
    run(&mut t, 2);
    assert_eq!(t.mobs.list[&pig].absorption, 4.0);
    t.mobs.list.get_mut(&pig).unwrap().attrs.set_base(crate::game::mob::types_gen::attr::MAX_ABSORPTION, 3.0);
    run(&mut t, 1);
    assert_eq!(t.mobs.list[&pig].absorption, 3.0);
}

/// Fields that count around, and what data never takes back.
#[test]
fn data_is_read_as_the_smallest_numbers() {
    let mut t = sim("mob-data-fields");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    for (kind, given, key, is) in [
        ("wolf", "{CollarColor:300}", "CollarColor", 0),
        ("cat", "{CollarColor:260}", "CollarColor", 4),
        ("text_display", "{text_opacity:300}", "text_opacity", 44),
        ("shulker", "{AttachFace:8b}", "AttachFace", 2),
    ] {
        let id = t.summon_nbt(kind, [0.5, -60.0, 0.5], &nbt(given)).unwrap();
        assert_eq!(t.mob_nbt(id).unwrap().int(key), Some(is), "{kind}{given}");
    }
    let cloud = t.summon_nbt("area_effect_cloud", [0.5, -60.0, 0.5], &nbt("{potion_contents:{custom_effects:[]}}")).unwrap();
    assert!(t.mob_nbt(cloud).unwrap().get("potion_contents").is_none(), "nothing in it is no potion");
    let creeper = t.summon_nbt("creeper", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,ignited:1b}")).unwrap();
    let mut c = t.mob_nbt(creeper).unwrap();
    c.insert("ignited", Tag::Byte(0));
    assert!(t.load_mob_nbt(creeper, &c));
    assert!(t.mob_nbt(creeper).unwrap().flag("ignited"), "lit once, lit for good");
    let cart = t.summon_nbt("spawner_minecart", [0.5, -60.0, 0.5], &nbt("{SpawnData:{entity:{id:\"minecraft:pig\"}}}")).unwrap();
    let mut c = t.mob_nbt(cart).unwrap();
    c.remove("SpawnData");
    assert!(t.load_mob_nbt(cart, &c));
    assert_eq!(t.mob_nbt(cart).unwrap().compound("SpawnData"), Some(&nbt("{entity:{id:\"minecraft:pig\"}}")));
}

/// Who is there already and reads that it sleeps lies in its bed at once, or gets up if there is none.
#[test]
fn data_puts_nobody_to_sleep_without_a_bed() {
    use crate::game::mob;
    let mut t = sim("mob-data-bed");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    t.console_command("setblock 3 -60 3 red_bed[part=head]", false);
    let cat = t.summon_nbt("cat", [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    run(&mut t, 1);
    let state = |t: &TestSim| {
        let m = &t.mobs.list[&cat];
        (m.pose(), mob::sleep::bed(m), m.pos)
    };
    let was = state(&t);
    t.console_command("data merge entity @e[type=cat,limit=1] {sleeping_pos:[I;0,-60,3]}", false);
    assert_eq!(state(&t), was);
    t.console_command("data merge entity @e[type=cat,limit=1] {sleeping_pos:[I;3,-60,3]}", false);
    let there = (mob::data::pose::SLEEPING, Some([3, -60, 3]), [3.5, -59.3125, 3.5]);
    assert_eq!(state(&t), there);
    // Without the bed in its data it lies there still.
    t.console_command("data remove entity @e[type=cat,limit=1] sleeping_pos", false);
    assert_eq!(state(&t), (there.0, None, there.2));
}

/// Data that keeps the lead of a mob is no news to those who see it; data that takes it away is, and its knot goes.
#[test]
fn data_leaves_the_lead_on() {
    use crate::game::mob::track::MobUpdate;
    let mut t = sim("mob-data-lead");
    calm(&mut t);
    let (_p, mut rx) = join(&mut t, [5.5, -60.0, 5.5]);
    t.console_command("setblock 2 -60 0 oak_fence", false);
    let pig = t.summon_nbt("pig", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,leash:[I;2,-60,0]}")).unwrap();
    run(&mut t, 4);
    let mut leads = |t: &mut TestSim| {
        run(t, 4);
        let mut out = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if let crate::game::Event::MobUpdates(l) = &*e {
                out.extend(l.iter().filter_map(|u| if let MobUpdate::Leash { id, holder } = u { (*id == pig).then_some(holder.is_some()) } else { None }));
            }
        }
        (out, t.mobs.list.values().filter(|m| m.ty == crate::game::mob::types_gen::id::LEASH_KNOT && !m.removed).count())
    };
    leads(&mut t);
    t.console_command("data merge entity @e[type=pig,limit=1] {Silent:1b}", false);
    assert_eq!(leads(&mut t), (vec![true], 1));
    t.console_command("data remove entity @e[type=pig,limit=1] leash", false);
    assert_eq!(leads(&mut t), (vec![false], 0));
}

/// Data that says nothing new of a mob (`/data merge entity @s {data:{..}}`, as packs do it every tick)
/// leaves it at what it was doing: whatever it does not save stays, too.
#[test]
fn data_leaves_a_mob_at_what_it_does() {
    macro_rules! told {
        ($m:expr; $($f:ident),* $(,)?) => { [$((stringify!($f), format!("{:?}", $m.$f))),*] };
    }
    let look = |t: &super::Sim, id: i32| {
        let m = &t.mobs.list[&id];
        told!(m; pos, old_pos, last_known_pos, known_speed, vel, yaw, pitch, old_yaw, old_look, head_yaw, body_yaw, on_ground, h_collision, v_collision,
            v_collision_below, minor_h_collision, fall_distance, support, on_ground_no_blocks, stuck, water, lava, in_powder_snow, move_dist, fly_dist, next_step,
            crystal_intensity, last_crystal_tick, was_in_powder_snow, swimming, sprinting, crouching, moves, no_physics, fitted, solid, jumping, no_jump_delay,
            xxa, yya, zza, speed, health, absorption, dead, death_time, hurt_time, hurt_duration, invulnerable_time, last_hurt, last_hurt_by_mob, last_hurt_by_mob_time,
            fire_ticks, extinguish_cooldown, air, frozen_ticks, age, no_action_time, effects, persistent, visual_fire, no_ai, left_handed, can_pick_up_loot,
            silent, no_gravity, glowing, invulnerable, custom_name, target, passengers, controller, vehicle, controlled_by_mob, portal, ambient_sound_time,
            xp_reward, spawn_reason, unheard, unsaved, baby_age, stuck_things, sitting, anger_end, data, viewers, removed, fresh, kind, raider, boots_at,
            errand, duty, hunt, stays_until, no_jumps_until, keeps_job_until, last_hurt_by_uuid, last_hurt_by_player, last_hurt_by_player_time, last_hurt_mob,
            last_hurt_mob_time, last_damage, last_damage_tick, drop_chances, swing, death_loot, spared, impulse, locator_icon, team, unfit_target, home,
            leash, glided, boarding_cooldown, using, stabbed, in_boat, dry_below, came_as, seen_by, forced_age, forced_age_timer, age_lock_timer,
            in_love, love_cause, owner, vibration, angry_at)
    };
    // What reading changes in vanilla, too: it faces ahead, with nothing before this place, its target and
    // what its brain had in mind are forgotten (of those that rode, the place is their vehicle's).
    let anew = |f: &str| {
        ["old_pos", "yaw", "old_yaw", "head_yaw", "body_yaw", "old_look", "target", "vibration", "last_hurt_by_mob_time", "data"].contains(&f)
    };
    let mut bad = std::collections::BTreeSet::new();
    let mut t = sim("mob-data-busy");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    for ty in 0..types::get_count() {
        let name = types::get(ty).name;
        let at = [(ty % 12) as f64 * 3.0 + 0.5, -60.0, (ty / 12) as f64 * 3.0 + 0.5];
        t.console_command(&format!("summon {name} {} -60 {} {{UUID:[I;7,7,7,{ty}],Fire:40s,fuse:900}}", at[0], at[2]), false);
    }
    run(&mut t, 7);
    t.console_command("damage @r 1 generic", false);
    for step in 0..12 {
        for ty in 0..types::get_count() {
            let Some(id) = t.ent_by_uuid(uuid::Uuid::from_u128(7 << 96 | 7 << 64 | 7 << 32 | ty as u128)) else { continue };
            if !t.mobs.list.contains_key(&id) {
                continue;
            }
            let was = look(&t, id);
            let mut c = t.mob_nbt(id).unwrap();
            c.insert("data", Tag::Compound(nbt(&format!("{{x:{step}}}"))));
            assert!(t.load_mob_nbt(id, &c));
            let now = look(&t, id);
            for ((f, a), (_, b)) in was.iter().zip(&now) {
                // (A shulker that opens has its new size at once.)
                let rides = *f == "pos" && t.mobs.list[&id].vehicle.is_some() || *f == "fitted" && types::get(ty).name == "shulker";
                if a.replace("-0.0", "0.0") != b.replace("-0.0", "0.0") && !anew(f) && !rides && bad.insert((*f, types::get(ty).name)) {
                    println!("{} {f}: {} -> {}", types::get(ty).name, &a[..a.len().min(300)], &b[..b.len().min(300)]);
                }
            }
        }
        t.console_command("execute as @e[type=!player,sort=random,limit=20] run damage @s 1 player_attack by @p", false);
        run(&mut t, 5);
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Data that says something new of one thing leaves the others at what they are: a creeper goes on
/// swelling with a shorter fuse, a cloud knows whom it has touched.
#[test]
fn data_changes_only_what_it_says() {
    let mut t = sim("mob-data-goes-on");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    let creeper = t.summon_nbt("creeper", [0.5, -60.0, 0.5], &nbt("{ignited:1b,Fuse:30s,ExplosionRadius:0b,NoGravity:1b}")).unwrap();
    let cloud = t.summon_nbt("area_effect_cloud", [20.5, -60.0, 20.5], &nbt("{potion_contents:{potion:\"minecraft:poison\"},WaitTime:0,Duration:900,ReapplicationDelay:100}")).unwrap();
    run(&mut t, 10);
    let merge = |t: &mut TestSim, id: i32, more: &str| {
        let mut c = t.mob_nbt(id).unwrap();
        nbt(more).0.iter().for_each(|(k, v)| c.insert(k, v.clone()));
        assert!(t.load_mob_nbt(id, &c));
    };
    merge(&mut t, creeper, "{Fuse:14s}");
    run(&mut t, 3);
    assert!(t.mobs.list.contains_key(&creeper));
    run(&mut t, 3);
    assert!(!t.mobs.list.contains_key(&creeper));
    let touched = |t: &TestSim| crate::game::mob::cloud::cloud(&t.mobs.list[&cloud]).unwrap().victims.clone();
    let was = touched(&t);
    assert_eq!(was.iter().map(|v| v.0).collect::<Vec<_>>(), [p]);
    merge(&mut t, cloud, "{Duration:600}");
    assert_eq!(touched(&t), was);
}

/// Who has died and is given health by data can be found again, but goes all the same, once its
/// second is over (`dead` is not in the data).
#[test]
fn data_brings_nobody_back() {
    let mut t = sim("mob-data-dead");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    let cow = t.summon_nbt("cow", [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    run(&mut t, 1);
    t.console_command("damage @e[type=cow,limit=1] 100", false);
    run(&mut t, 3);
    let found = |t: &mut TestSim| t.console_command("execute if entity @e[type=cow]", false).concat().contains("passed");
    assert!(!found(&mut t));
    let mut c = t.mob_nbt(cow).unwrap();
    c.insert("Health", Tag::Float(8.0));
    assert!(t.load_mob_nbt(cow, &c));
    assert!(found(&mut t));
    run(&mut t, 10);
    assert!(found(&mut t));
    run(&mut t, 10);
    assert!(!t.mobs.list.contains_key(&cow));
}

/// What a mob turns into, and what a cube falls apart into, has more of the old one than its name.
#[test]
fn what_it_turns_into_keeps_its_data_and_effects() {
    let mut t = sim("mob-data-turned");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    let about = "data:{x:1},active_effects:[{id:speed,duration:400,amplifier:1b}],last_hurt_by_player:[I;1,2,3,4],last_hurt_by_player_memory_time:60,Fire:90s";
    let slime = t.summon_nbt("slime", [0.5, -60.0, 0.5], &nbt(&format!("{{NoAI:1b,Size:3,{about}}}"))).unwrap();
    let piglin = t.summon_nbt("piglin", [5.5, -60.0, 0.5], &nbt(&format!("{{TimeInOverworld:300,FallFlying:1b,Rotation:[33f,0f],{about}}}"))).unwrap();
    t.console_command("damage @e[type=piglin,limit=1] 1", false);
    run(&mut t, 2);
    assert!(!t.mobs.list.contains_key(&piglin));
    let new = t.mobs.list.values().find(|m| m.t.name == "zombified_piglin").unwrap();
    assert!(new.hurt_time > 0 && new.invulnerable_time == 0, "it still shows the blow, but the next one hits in full");
    t.console_command("kill @e[type=slime]", false);
    run(&mut t, 21);
    assert!(!t.mobs.list.contains_key(&slime));
    let mut seen = [0, 0];
    for m in t.mobs.list.values().filter(|m| matches!(m.t.name, "slime" | "zombified_piglin")) {
        let c = crate::game::mob::save::save(m);
        assert_eq!(c.compound("data"), Some(&nbt("{x:1}")), "{}", m.t.name);
        assert!(m.has_effect(effect::SPEED) && m.attr(attr::MOVEMENT_SPEED) > m.attrs.base(attr::MOVEMENT_SPEED), "{}", m.t.name);
        assert!(m.last_hurt_by_player.is_none(), "nobody knows by whom");
        seen[(m.t.name == "slime") as usize] += 1;
    }
    assert!(seen[0] == 1 && (2..=4).contains(&seen[1]), "{seen:?}");
}

/// Who breathes under water gets its breath back there.
#[test]
fn zombies_breathe_under_water() {
    let mut t = sim("mob-data-breath");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    for c in ["fill 0 -60 0 8 -58 8 water"] {
        t.console_command(c, false);
    }
    let zombie = t.summon_nbt("zombie", [2.5, -60.0, 2.5], &nbt("{NoAI:1b,Air:100s}")).unwrap();
    let held = t.summon_nbt("zombie", [5.5, -60.0, 2.5], &nbt("{NoAI:1b,Air:100s,active_effects:[{id:breath_of_the_nautilus,duration:900}]}")).unwrap();
    let pig = t.summon_nbt("pig", [2.5, -60.0, 5.5], &nbt("{NoAI:1b,Air:100s,active_effects:[{id:breath_of_the_nautilus,duration:900}]}")).unwrap();
    run(&mut t, 5);
    assert_eq!([zombie, held, pig].map(|id| t.mobs.list[&id].air), [120, 100, 100]);
}

/// A mob that data makes glide falls from no height, and wears its elytra down.
#[test]
fn a_gliding_mob_wears_its_elytra_down() {
    let mut t = sim("mob-data-glide");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    let given = nbt("{NoAI:1b,NoGravity:1b,FallFlying:1b,fall_distance:9d,equipment:{chest:{id:elytra}}}");
    let zombie = t.summon_nbt("zombie", [2.5, -40.0, 2.5], &given).unwrap();
    run(&mut t, 1);
    assert_eq!(t.mobs.list[&zombie].fall_distance, 1.0);
    run(&mut t, 41);
    let m = &t.mobs.list[&zombie];
    assert_eq!((m.equipment[crate::game::mob::slot::CHEST].damage(), m.glided), (2, 42));
}

/// Whoever is cured, drowns or is struck by lightning in a cart goes on riding in it, with who sat on it.
#[test]
fn what_it_turns_into_takes_its_seat() {
    let mut t = sim("mob-data-seats");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [20.5, -60.0, 20.5]);
    let cart = nbt("{Passengers:[{id:zombie_villager,ConversionTime:3,Passengers:[{id:chicken,NoAI:1b},{id:pig,NoAI:1b}]}]}");
    let cart = t.summon_nbt("minecart", [0.5, -60.0, 0.5], &cart).unwrap();
    run(&mut t, 6);
    let villager = t.passengers_of(cart)[0];
    assert_eq!(t.mobs.list[&villager].t.name, "villager");
    let on: Vec<_> = t.passengers_of(villager).iter().map(|id| t.mobs.list[id].t.name).collect();
    assert_eq!(on, ["chicken"], "only the first goes over");
    // One that is led gets off.
    t.console_command("setblock 8 -60 8 oak_fence", false);
    let cart = nbt("{Passengers:[{id:piglin,TimeInOverworld:290,leash:[I;8,-60,8]}]}");
    let cart = t.summon_nbt("minecart", [5.5, -60.0, 5.5], &cart).unwrap();
    run(&mut t, 15);
    assert!(t.passengers_of(cart).is_empty());
    let new = t.mobs.list.values().find(|m| m.t.name == "zombified_piglin").expect("it turned");
    assert!(new.leash.is_some_and(|l| l.holder().is_some()));
    // One whose lead is too short gets off, too, and the lead lies where it stands then.
    let cart = t.summon_nbt("minecart", [-9.5, -60.0, -9.5], &nbt("{Passengers:[{id:pig,NoAI:1b,Tags:[far],leash:[I;8,-60,8]}]}")).unwrap();
    run(&mut t, 2);
    assert!(t.passengers_of(cart).is_empty());
    let pig = t.mobs.list.values().find(|m| m.tags.has("far")).unwrap();
    assert!(pig.leash.is_none() && pig.pos != [-9.5, -60.0, -9.5]);
    let lead = t.entities.values().find(|e| matches!(e.body, super::Body::Item { .. })).expect("the lead");
    assert!((0..3).step_by(2).all(|a| (lead.pos[a] - pig.pos[a]).abs() < 0.3), "{:?} {:?}", lead.pos, pig.pos);
    // The dying step down as well.
    let cart = t.summon_nbt("minecart", [-9.5, -60.0, 5.5], &nbt("{Passengers:[{id:pig,NoAI:1b,Tags:[dying]}]}")).unwrap();
    t.console_command("damage @e[tag=dying,limit=1] 100", false);
    let dying = t.passengers_of(cart)[0];
    t.stop_riding(dying);
    assert!(t.mobs.list[&dying].dead && t.mobs.list[&dying].pos[1] == -60.0 && t.mobs.list[&dying].pos != [-9.5, -60.0, 5.5]);
    // Off a cube that falls apart one steps onto where its top was.
    let cube = nbt("{Size:3,NoAI:1b,Health:0f,Passengers:[{id:zombie,NoAI:1b,Tags:[z]}]}");
    t.summon_nbt("slime", [0.5, -60.0, 8.5], &cube).unwrap();
    run(&mut t, 25);
    let zombie = t.mobs.list.values().find(|m| m.tags.has("z")).unwrap();
    assert!(zombie.vehicle.is_none() && (zombie.pos[1] - (-60.0 + 4.0 * 0.52)).abs() < 1e-4, "{}", zombie.pos[1]);
}
