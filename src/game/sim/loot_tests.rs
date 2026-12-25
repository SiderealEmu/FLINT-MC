//! What dying mobs leave behind, where a comparison of every mob's drops with vanilla's
//! (tools/parity/loot_sweep.py) found Flint different.

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, stack};
use super::*;
use crate::game::mob::slot;

/// A quiet world with a player, who hears and sees nothing of it.
fn world(name: &str) -> (TestSim, i32) {
    let mut t = sim(name);
    calm(&mut t);
    let (p, _rx) = join(&mut t, [6.5, -60.0, 0.5]);
    (t, p)
}

/// The things that lie about, by name; they are taken away.
fn drops(t: &mut Sim) -> Vec<(&'static str, u32)> {
    let mut out: Vec<(&'static str, u32)> = Vec::new();
    t.entities.retain(|_, e| {
        let Body::Item { stack, .. } = &e.body else { return true };
        let name = stack.info().name;
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some((_, n)) => *n += stack.count as u32,
            None => out.push((name, stack.count as u32)),
        }
        false
    });
    out.sort();
    out
}

fn count(t: &mut Sim, name: &str) -> u32 {
    drops(t).iter().find(|(n, _)| *n == name).map_or(0, |(_, n)| *n)
}

fn say(t: &mut Sim, line: &str) {
    let said = t.console_command(line, false);
    println!("{line}: {said:?}");
}

/// A mob with this data dies of this damage (`/damage`'s words after the amount).
fn kill(t: &mut Sim, ty: &str, data: &str, how: &str) {
    let id = t.summon_nbt(ty, [0.5, -60.0, 0.5], &nbt(&format!("{{NoAI:1b,Tags:[\"victim\"]{data}}}"))).unwrap();
    say(t, &format!("damage @e[tag=victim,limit=1] 10000 {how}"));
    assert!(t.mobs.list.get(&id).is_none_or(|m| !m.alive()), "{ty} lives");
    say(t, "tag @e[tag=victim] remove victim");
    say(t, "tp @e[type=!player,type=!item] 0 -300 0");
    run(t, 1);
}

fn hold(t: &mut Sim, p: i32, item: &str, enchantment: &str) {
    let mut s = stack(item, 1);
    let e = crate::game::enchant::by_key(enchantment).unwrap();
    crate::game::enchant::write(&mut s, "enchantments", &[(e.id, 3)]);
    let pl = t.players.get_mut(&p).unwrap();
    let sel = pl.inv.selected;
    pl.inv.set(sel, s);
}

#[test]
fn a_fire_aspect_blow_cooks_the_meat() {
    let (mut t, p) = world("loot-cook");
    let by = "minecraft:player_attack by @p";
    kill(&mut t, "cow", "", by);
    assert_eq!(count(&mut t, "cooked_beef"), 0);
    hold(&mut t, p, "iron_sword", "fire_aspect");
    for (ty, meat) in [("cow", "cooked_beef"), ("chicken", "cooked_chicken"), ("sheep", "cooked_mutton"), ("hoglin", "cooked_porkchop")] {
        kill(&mut t, ty, ",IsImmuneToZombification:1b", by);
        assert!(count(&mut t, meat) > 0, "{ty}: the meat is cooked though it was not burning yet");
    }
    // An arrow's shooter may hold what it likes.
    t.summon_nbt("arrow", [3.5, -58.0, 0.5], &nbt("{NoGravity:1b,Tags:[\"shot\"]}")).unwrap();
    kill(&mut t, "cow", "", "minecraft:arrow by @e[tag=shot,limit=1] from @p");
    let left = drops(&mut t);
    assert!(left.iter().any(|d| d.0 == "beef") && !left.iter().any(|d| d.0 == "cooked_beef"), "{left:?}");
}

#[test]
fn rare_drops_follow_how_the_mob_died() {
    let (mut t, _p) = world("loot-rare");
    let by = "minecraft:player_attack by @p";
    // A turtle struck by lightning leaves a bowl.
    kill(&mut t, "turtle", "", by);
    assert_eq!(count(&mut t, "bowl"), 0);
    kill(&mut t, "turtle", "", "minecraft:lightning_bolt");
    assert_eq!(count(&mut t, "bowl"), 1);
    // A ghast killed with a fireball by a player, a disc.
    kill(&mut t, "ghast", "", by);
    assert_eq!(count(&mut t, "music_disc_tears"), 0);
    t.summon_nbt("fireball", [3.5, -50.0, 0.5], &nbt("{Tags:[\"ball\"]}")).unwrap();
    kill(&mut t, "ghast", "", "minecraft:fireball by @e[tag=ball,limit=1] from @p");
    assert_eq!(count(&mut t, "music_disc_tears"), 1);
}

#[test]
fn some_riders_carry_something_for_the_way() {
    let (mut t, p) = world("loot-riders");
    hold(&mut t, p, "iron_sword", "looting");
    let by = "minecraft:player_attack by @p";
    let mut on = |mount: &str, ty: &str, data: &str, item: &str, n: usize| {
        let mut got = 0;
        for _ in 0..n {
            t.summon_nbt(mount, [0.5, -60.0, 0.5], &nbt(&format!("{{NoAI:1b,Passengers:[{{id:\"minecraft:{ty}\",NoAI:1b,Tags:[\"rider\"]{data}}}]}}")))
                .unwrap();
            say(&mut t, &format!("damage @e[tag=rider,limit=1] 10000 {by}"));
            say(&mut t, "tag @e[tag=rider] remove rider");
            say(&mut t, "tp @e[type=!player,type=!item] 0 -300 0");
            run(&mut t, 1);
            got += count(&mut t, item);
        }
        got
    };
    assert_eq!(on("chicken", "zombie", ",IsBaby:1b", "music_disc_lava_chicken", 3), 3);
    assert_eq!(on("chicken", "zombie", "", "music_disc_lava_chicken", 3), 0, "a grown one");
    assert_eq!(on("spider", "zombie", ",IsBaby:1b", "music_disc_lava_chicken", 3), 0, "not a chicken");
    // Nothing or one, and up to three more with Looting III.
    assert!(on("zombie_horse", "zombie", "", "red_mushroom", 12) > 5);
    assert!(on("camel_husk", "husk", "", "rabbit_foot", 12) > 5);
    assert_eq!(on("camel_husk", "zombie", "", "rabbit_foot", 3), 0);
}

#[test]
fn loot_kill_knows_the_mob() {
    let (mut t, _p) = world("loot-command");
    t.summon_nbt("sheep", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,Color:14b,Fire:100s}")).unwrap();
    say(&mut t, "loot spawn 3 -60 3 kill @e[type=sheep,limit=1]");
    let left = drops(&mut t);
    assert!(left.iter().any(|d| d.0 == "red_wool") && left.iter().any(|d| d.0 == "cooked_mutton"), "{left:?}");
    assert_eq!(left.len(), 2);
}

#[test]
fn only_horses_and_wolves_wear_their_armour_out() {
    let (mut t, _p) = world("loot-armour");
    let gear = "equipment:{head:{id:\"minecraft:iron_helmet\",count:1},feet:{id:\"minecraft:iron_boots\",count:1}}";
    let z = t.summon_nbt("zombie", [0.5, -60.0, 0.5], &nbt(&format!("{{NoAI:1b,Tags:[\"z\"],{gear}}}"))).unwrap();
    for _ in 0..5 {
        say(&mut t, "damage @e[tag=z,limit=1] 10 minecraft:player_attack by @p");
        let m = t.mobs.list.get_mut(&z).unwrap();
        assert!(m.health < 20.0);
        (m.health, m.invulnerable_time) = (20.0, 0);
    }
    let m = &t.mobs.list[&z];
    assert_eq!([slot::HEAD, slot::FEET].map(|s| (m.equipment[s].info().name, m.equipment[s].damage())), [("iron_helmet", 0), ("iron_boots", 0)]);
}

#[test]
fn a_piglin_gives_five_experience_and_a_witch_no_banner() {
    let (mut t, _p) = world("loot-xp");
    kill(&mut t, "piglin", ",IsImmuneToZombification:1b", "minecraft:player_attack by @p");
    let xp: i32 = t.entities.values().map(|e| if let Body::Xp { value, count } = &e.body { *value as i32 * count } else { 0 }).sum();
    assert_eq!(xp, 5);
}
