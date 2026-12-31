//! Whose deed is it when they are in another dimension by now, or dead and gone?
//! (`EntityReference.getLivingEntity`, `LivingEntity.getKillCredit`; tools/parity/far_deeds.py plays
//! the same beside vanilla.)

use super::commands::Holder;
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};
use super::*;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn cmd(s: &mut Sim, c: &str) -> String {
    s.enter(Dim::Overworld);
    s.console_command(c, false).join("\n")
}

/// Two players beside each other in the Overworld, the second one's UUID as data has it.
fn two(name: &str) -> (TestSim, [i32; 2], [Rx; 2], String) {
    let mut s = sim(name);
    let (near, ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (far, rb) = join(&mut s, [6.5, -60.0, 6.5]);
    for (name, by) in [
        ("all", "totalKillCount"),
        ("mobs", "minecraft.custom:minecraft.mob_kills"),
        ("players", "minecraft.custom:minecraft.player_kills"),
        ("pig", "minecraft.killed:minecraft.pig"),
        ("player", "minecraft.killed:minecraft.player"),
        ("bred", "minecraft.custom:minecraft.animals_bred"),
        ("asked", "dummy"),
    ] {
        cmd(&mut s, &format!("scoreboard objectives add {name} {by}"));
    }
    s.players.get_mut(&near).unwrap().spawn_protection = 0;
    s.players.get_mut(&far).unwrap().spawn_protection = 0;
    s.run_tick();
    let u = s.players[&far].snap.uuid.as_u128();
    let owner = format!("[I;{},{},{},{}]", (u >> 96) as i32, (u >> 64) as i32, (u >> 32) as i32, u as i32);
    (s, [near, far], [ra, rb], owner)
}

fn to_the_nether(s: &mut Sim, id: i32) {
    s.change_dimension(id, Dim::Nether, Pos { x: 8.5, y: 70.0, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    s.enter(Dim::Overworld);
}

/// What the second player has on these objectives, and that begins anew.
fn scores<const N: usize>(s: &mut Sim, of: [&str; N]) -> [i32; N] {
    let n = of.map(|o| s.cmd.scores.score(&Holder::of("p1001"), o).unwrap_or(0));
    cmd(s, "scoreboard players reset *");
    n
}

const PIG: &str = "summon pig 3.5 -60 3.5 {Health:1f,NoAI:1b,Tags:[t]}";

/// Each way to kill a pig that somebody else may be behind.
fn deadly(owner: &str) -> [String; 8] {
    let potion = r#"potion_contents:{potion:"strong_harming"}"#;
    [
        format!("summon arrow 3.5 -58 3.5 {{Owner:{owner},Motion:[0d,-1d,0d],damage:5d}}"),
        format!("summon trident 3.5 -58 3.5 {{Owner:{owner},Motion:[0d,-1d,0d]}}"),
        format!("summon tnt 3.5 -60 5.5 {{owner:{owner},fuse:2s}}"),
        format!("summon fireball 3.5 -58 3.5 {{Owner:{owner},Motion:[0d,-1d,0d]}}"),
        format!("summon splash_potion 3.5 -58 3.5 {{Owner:{owner},Motion:[0d,-1d,0d],Item:{{id:\"splash_potion\",components:{{{potion}}}}}}}"),
        format!("summon area_effect_cloud 3.5 -60 3.5 {{Owner:{owner},Radius:2f,Duration:40,WaitTime:0,{potion}}}"),
        format!("summon firework_rocket 3.5 -59.5 3.5 {{Owner:{owner},LifeTime:2,FireworksItem:{{id:\"firework_rocket\",components:{{fireworks:{{explosions:[{{shape:\"large_ball\",colors:[1]}}]}}}}}}}}"),
        format!("summon evoker_fangs 3.5 -60 3.5 {{Owner:{owner},Warmup:0}}"),
    ]
}

/// Play one of them until the pig is dead.
fn play(s: &mut TestSim, what: &str) {
    cmd(s, "kill @e[type=!player]");
    cmd(s, "fill 0 -60 0 8 -56 8 air");
    cmd(s, "fill 0 -61 0 8 -61 8 bedrock");
    for _ in 0..25 {
        s.run_tick();
    }
    scores(s, []);
    cmd(s, PIG);
    cmd(s, what);
    for _ in 0..60 {
        s.run_tick();
        // (`@e` finds nobody who is dying.)
        if !cmd(s, "execute if entity @e[tag=t]").starts_with("Test passed") {
            return;
        }
    }
    panic!("the pig lives: {what}");
}

#[test]
fn deeds_of_players_in_another_dimension_count() {
    let (mut s, [_, far], _rx, owner) = two("afar-nether");
    to_the_nether(&mut s, far);
    for what in deadly(&owner) {
        play(&mut s, &what);
        assert_eq!(scores(&mut s, ["all", "mobs", "pig"]), [1; 3], "{what}");
    }
}

#[test]
fn nobody_whose_body_is_gone_gets_a_kill() {
    let (mut s, [_, far], _rx, owner) = two("afar-dead");
    assert!(s.hurt(far, 1000.0, DamageKind::Generic, None, 0.0));
    // They lie there for a second yet.
    play(&mut s, &deadly(&owner)[0]);
    assert!(s.players[&far].dead && s.players[&far].body_gone());
    for what in deadly(&owner) {
        play(&mut s, &what);
        assert_eq!(scores(&mut s, ["all", "mobs", "pig"]), [0; 3], "{what}");
    }
}

#[test]
fn a_kill_after_a_blow_is_not_the_last_blow() {
    let (mut s, [near, far], _rx, owner) = two("afar-blow");
    for there in [false, true] {
        if there {
            to_the_nether(&mut s, far);
        }
        // Whoever hurt it lately gets the kill, but `killed:pig` only counts one's own last blow.
        cmd(&mut s, "summon pig 3.5 -60 3.5 {NoAI:1b,Tags:[t]}");
        cmd(&mut s, "damage @e[tag=t,limit=1] 1 player_attack by p1001");
        for _ in 0..12 {
            s.run_tick();
        }
        cmd(&mut s, "damage @e[tag=t,limit=1] 100 fall");
        s.run_tick();
        assert_eq!(scores(&mut s, ["all", "mobs", "pig"]), [1, 1, 0], "in the Nether: {there}");
        // So it is with what their wolf kills.
        cmd(&mut s, "kill @e[type=!player]");
        cmd(&mut s, &format!("summon wolf 5.5 -60 3.5 {{Owner:{owner},Sitting:1b,NoAI:1b,Tags:[w]}}"));
        cmd(&mut s, "summon pig 3.5 -60 3.5 {NoAI:1b,Tags:[p]}");
        cmd(&mut s, "damage @e[tag=p,limit=1] 100 mob_attack by @e[tag=w,limit=1]");
        s.run_tick();
        assert_eq!(scores(&mut s, ["all", "mobs", "pig"]), [1, 1, 0], "in the Nether: {there}");
        cmd(&mut s, "kill @e[type=!player]");
        s.run_tick();
    }
    // Nobody ever killed any of `minecraft:player`.
    cmd(&mut s, &format!("summon arrow 0.5 -56 0.5 {{Owner:{owner},Motion:[0d,-1d,0d],damage:50d}}"));
    for _ in 0..10 {
        s.run_tick();
    }
    assert!(s.players[&near].dead);
    assert_eq!(scores(&mut s, ["all", "players", "mobs", "player"]), [1, 1, 0, 0]);
}

#[test]
fn execute_on_finds_owners_in_other_dimensions() {
    let (mut s, [_, far], _rx, owner) = two("afar-on");
    cmd(&mut s, &format!("summon wolf 3.5 -60 3.5 {{Owner:{owner},Sitting:1b,NoAI:1b,Tags:[t]}}"));
    cmd(&mut s, &format!("summon arrow 5.5 -50 3.5 {{Owner:{owner},NoGravity:1b,Tags:[a]}}"));
    cmd(&mut s, &format!("summon tnt 5.5 -60 1.5 {{owner:{owner},fuse:900s,Tags:[l]}}"));
    let ask = |s: &mut Sim| {
        cmd(s, "execute as @e[tag=t] on owner run scoreboard players add @s asked 1");
        cmd(s, "execute as @e[tag=a] on origin run scoreboard players add @s asked 10");
        cmd(s, "execute as @e[tag=l] on origin run scoreboard players add @s asked 100");
        scores(s, ["asked"])
    };
    s.run_tick();
    assert_eq!(ask(&mut s), [111]);
    to_the_nether(&mut s, far);
    s.run_tick();
    assert_eq!(ask(&mut s), [111]);
    // Not when their body is gone.
    s.enter(Dim::Nether);
    s.hurt(far, 1000.0, DamageKind::Generic, None, 0.0);
    s.run_tick();
    assert_eq!(ask(&mut s), [111]);
    for _ in 0..22 {
        s.run_tick();
    }
    assert_eq!(ask(&mut s), [0]);
    // A mob in another dimension that shot it.
    cmd(&mut s, "execute in the_nether run forceload add 0 0");
    s.run_tick();
    cmd(&mut s, "execute in the_nether run summon pig 3 70 3 {UUID:[I;1,2,3,4],NoAI:1b,NoGravity:1b,Tags:[n]}");
    cmd(&mut s, "summon arrow 5.5 -50 5.5 {Owner:[I;1,2,3,4],NoGravity:1b,Tags:[b]}");
    assert!(cmd(&mut s, "execute as @e[tag=b] on origin run data get entity @s Tags").contains("\"n\""));
}

#[test]
fn calves_are_put_down_to_whoever_fed_the_cows() {
    let (mut s, [_, far], _rx, owner) = two("afar-calves");
    to_the_nether(&mut s, far);
    for x in [3.5, 4.5] {
        cmd(&mut s, &format!("summon cow {x} -60 3.5 {{InLove:600,LoveCause:{owner}}}"));
    }
    for _ in 0..200 {
        s.run_tick();
        if cmd(&mut s, "execute if entity @e[type=cow]").ends_with("Count: 3") {
            break;
        }
    }
    assert_eq!(scores(&mut s, ["bred"]), [1]);
}

#[test]
fn anger_out_of_data_goes_for_its_target_at_once() {
    let (mut s, [near, far], _rx, owner) = two("afar-anger");
    let target = |s: &mut Sim, tag: &str| {
        s.enter(Dim::Overworld);
        s.mobs.list.values().find(|m| m.tags.iter().any(|t| &**t == tag)).unwrap().target
    };
    cmd(&mut s, &format!("summon zombified_piglin 3.5 -60 3.5 {{angry_at:{owner},NoAI:1b,Tags:[a]}}"));
    assert_eq!(target(&mut s, "a"), Some(far));
    cmd(&mut s, "summon bee 3.5 -60 3.5 {NoAI:1b,Tags:[b]}");
    assert_eq!(target(&mut s, "b"), None);
    cmd(&mut s, "data modify entity @e[tag=b,limit=1] angry_at set from entity p1000 UUID");
    assert_eq!(target(&mut s, "b"), Some(near));
    cmd(&mut s, "data remove entity @e[tag=b,limit=1] angry_at");
    assert_eq!(target(&mut s, "b"), None);
}

#[test]
fn neutral_mobs_forgive_who_died() {
    for forgive in [true, false] {
        let (mut s, [_, far], _rx, owner) = two(&format!("afar-forgive-{forgive}"));
        cmd(&mut s, &format!("gamerule forgive_dead_players {forgive}"));
        let at = s.players.get(&far).unwrap().snap.pos;
        for (tag, x) in [("near", 30.0), ("beyond", 40.0)] {
            cmd(&mut s, &format!("summon bee {} {} {} {{angry_at:{owner},anger_end_time:100000L,NoAI:1b,Tags:[{tag}]}}", at.x + x, at.y, at.z));
        }
        cmd(&mut s, "kill p1001");
        let angry = |s: &Sim, tag: &str| s.mobs.list.values().find(|m| m.tags.has(tag)).unwrap().angry_at.is_some();
        s.enter(Dim::Overworld);
        assert_eq!((angry(&s, "near"), angry(&s, "beyond")), (!forgive, true));
    }
}

#[test]
fn a_burning_arrow_that_is_nobodys_blows_a_cart_up_itself() {
    let (mut s, _, _rx, _) = two("afar-cart");
    cmd(&mut s, "summon pig 3.5 -60 3.5 {NoAI:1b,Tags:[t]}");
    cmd(&mut s, "summon tnt_minecart 3.5 -60 5.5");
    cmd(&mut s, "summon arrow 3.5 -58 5.5 {Motion:[0d,-1d,0d],Fire:100s}");
    let hurt = (0..20).find_map(|_| {
        s.run_tick();
        s.mobs.list.values().find(|m| m.tags.has("t"))?.last_damage
    });
    let hurt = hurt.expect("the cart blew up");
    assert_eq!(hurt.kind, DamageKind::PlayerExplosion);
    assert!(hurt.attacker.is_some() && hurt.attacker != hurt.direct);
}

/// A body that is gone is in nobody's way or sight.
#[test]
fn mobs_do_not_see_bodies_that_are_gone() {
    let (mut s, [near, far], _rx, owner) = two("afar-scene");
    cmd(&mut s, &format!("summon wolf 3.5 -60 3.5 {{Owner:{owner},Sitting:1b,NoAI:1b,Tags:[t]}}"));
    cmd(&mut s, &format!("summon interaction 3.5 -60 3.5 {{Tags:[i],attack:{{player:{owner},timestamp:0L}}}}"));
    s.hurt(far, 1000.0, DamageKind::Generic, None, 0.0);
    let there = |s: &mut Sim| {
        let mut sees: Vec<i32> = s.scene_now().players().map(|p| p.id).collect();
        sees.sort_unstable();
        let hit = cmd(s, "execute as @e[tag=i] on attacker run scoreboard players add @s asked 1").lines().count();
        (sees, hit)
    };
    s.run_tick();
    assert_eq!(there(&mut s), (vec![near, far], 1));
    for _ in 0..22 {
        s.run_tick();
    }
    assert_eq!(there(&mut s), (vec![near], 0));
    s.respawn(far);
    s.run_tick();
    assert_eq!(there(&mut s).0.len(), 2);
}
