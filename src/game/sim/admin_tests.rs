//! Small things of the commands and the management server.

use super::brain_tests::nbt;
use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;

fn run(s: &mut Sim, c: &str) -> String {
    s.console_command(c, false).join("\n")
}

/// `Entity.load`: `Team` in typed data puts the entity in a team, whichever kind it is, riders
/// too; one that is not there is passed over.
#[test]
fn typed_data_names_a_team() {
    let mut s = sim("typed-team");
    run(&mut s, "team add red");
    run(&mut s, "team add blue");
    run(&mut s, "summon pig 0 -60 0 {Tags:[a],Team:red,Passengers:[{id:zombie,Tags:[b],Team:blue}]}");
    run(&mut s, "summon armor_stand 4 -60 0 {Tags:[c],Team:red}");
    run(&mut s, "summon item 8 -60 0 {Tags:[d],Team:blue,Item:{id:stone}}");
    run(&mut s, "summon cow 12 -60 0 {Tags:[e],Team:green}");
    let team = |s: &mut Sim, tag: &str| ["red", "blue", "green"].into_iter().find(|t| run(s, &format!("execute if entity @e[tag={tag},team={t}]")).contains("passed"));
    assert_eq!(["a", "b", "c", "d", "e"].map(|tag| team(&mut s, tag)), [Some("red"), Some("blue"), Some("red"), Some("blue"), None]);
    run(&mut s, "data merge entity @e[tag=a,limit=1] {Team:blue}");
    run(&mut s, "data merge entity @e[tag=d,limit=1] {Team:red}");
    run(&mut s, "data merge entity @e[tag=c,limit=1] {Team:green}");
    assert_eq!(["a", "c", "d"].map(|tag| team(&mut s, tag)), [Some("blue"), Some("red"), Some("red")]);
    // It is not kept with the entity.
    assert!(!run(&mut s, "data get entity @e[tag=a,limit=1]").contains("Team"));
    assert!(nbt("{Team:red}").str("Team").is_some());
}

/// `BlockPosArgument.getSpawnablePos`.
#[test]
fn the_world_spawn_stays_in_the_world() {
    let mut s = sim("spawn-bounds");
    for (at, ok) in [("0 -20000001 0", false), ("0 -20000000 0", true), ("0 19999999 0", true), ("0 20000000 0", false), ("30000000 0 0", false), ("29999999 0 0", true), ("0 0 -30000001", false), ("0 0 -30000000", true)] {
        let said = run(&mut s, &format!("setworldspawn {at}"));
        assert_eq!(said.starts_with("Set the world spawn point to"), ok, "{at}: {said}");
        assert_eq!(said == "That position is outside the allowed boundaries", !ok, "{at}: {said}");
    }
}

/// The management server's view and simulation distance: everyone hears of them, wherever they
/// are.
#[test]
fn distances_change_while_players_are_there() {
    let mut s = sim("live-distances");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    s.change_dimension(a, Dim::End, Pos { x: 100.5, y: 60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: true }, false);
    let told = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>| {
        std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| if let Event::Distances { view, sim, own: None, .. } = *e { Some((view, sim)) } else { None }).collect::<Vec<_>>()
    };
    assert_eq!(told(&mut ra), []);
    let set = |s: &mut Sim, name: &str, v: i32| s.management(&format!("serversettings/{name}_distance/set"), Some(serde_json::json!(v)), 1).unwrap();
    assert_eq!(set(&mut s, "view", 12), "12");
    assert_eq!(set(&mut s, "simulation", 40), "40");
    // What was asked for is what is told back; the game keeps within its limits.
    assert_eq!((s.s.view_distance, s.s.simulation_distance), (12, 12));
    assert_eq!(set(&mut s, "view", 1), "1");
    assert_eq!((s.s.view_distance, s.s.simulation_distance), (2, 2));
    assert_eq!(set(&mut s, "view", 50), "50");
    assert_eq!((s.s.view_distance, s.s.simulation_distance), (32, 32));
    assert_eq!(told(&mut ra).last(), Some(&(32, 32)));
}

/// Who joins the team they are on is counted, and blocks may move onto the place they came from.
#[test]
fn joining_twice_and_moving_onto_itself_count() {
    let mut s = sim("twice");
    run(&mut s, "team add red");
    for _ in 0..2 {
        assert_eq!(run(&mut s, "team join red Ann"), "Added Ann to team [red]");
    }
    assert_eq!(run(&mut s, "team list red"), "Team [red] has 1 member(s): Ann");
    run(&mut s, "forceload add 0 0");
    run(&mut s, "fill 1 -50 1 3 -50 1 stone");
    run(&mut s, "setblock 2 -50 1 gold_block");
    assert_eq!(run(&mut s, "clone 1 -50 1 3 -50 1 2 -50 1"), "The source and destination areas cannot overlap");
    assert_eq!(run(&mut s, "clone 1 -50 1 3 -50 1 2 -50 1 replace move"), "Successfully cloned 3 block(s)");
    let there = |s: &Sim, x: i32| crate::data::blocks::registry().block_of(s.world.get_block(x, -50, 1)).name;
    assert_eq!([1, 2, 3, 4].map(|x| there(&s, x)), ["air", "stone", "gold_block", "stone"]);
}

/// Somebody turned further than once around is back within it a tick later.
#[test]
fn a_turn_of_more_than_a_circle_is_taken_back() {
    let mut s = sim("far-turn");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.run_tick();
    for (turn, left) in [("400", 40.0), ("-400", -40.0), ("200", 200.0)] {
        run(&mut s, &format!("rotate p{id} {turn} 10"));
        assert_eq!(s.players[&id].snap.pos.yaw, turn.parse::<f32>().unwrap());
        s.run_tick();
        assert_eq!(s.players[&id].snap.pos.yaw, left);
    }
}

/// Joins with the save `c`, and what the connection is told.
pub(super) fn join_saved(s: &mut Sim, name: &str, c: crate::nbt::Compound) -> (JoinInfo, EventRx) {
    let ((tx, rx), (reply, mut told)) = (super::super::post::post(), tokio::sync::oneshot::channel());
    s.handle(ToGame::Join {
        uuid: crate::game::ids::new_uuid(),
        name: name.into(),
        edition: Edition::Java,
        properties: Arc::new([]),
        bedrock: None,
        skin: None,
        ip: None,
        saved: Some(c),
        resume: None,
        tx,
        reply,
    });
    (told.try_recv().unwrap().expect("in"), rx)
}

/// Numbers of different kinds in one list are read as numbers all the same (`execute store` and
/// `/data` write whole numbers into places).
#[test]
fn numbers_of_several_kinds_make_a_place() {
    let mut s = sim("mixed-lists");
    let mut run = |c: &str| self::run(&mut s, c).rsplit(": ").next().unwrap().to_string();
    for (what, pos) in [("cow", "minecraft:cow"), ("item", "minecraft:item")] {
        let more = if what == "item" { ",Item:{id:stone}" } else { "" };
        run(&format!("summon {pos} 2 -50 2 {{Tags:[{what}],NoGravity:1b,NoAI:1b,Motion:[0,0.5,1b]{more}}}"));
        let at = format!("@e[tag={what},limit=1]");
        assert_eq!(run(&format!("data get entity {at} Motion")), "[0.0d, 0.5d, 1.0d]");
        run(&format!("execute store result entity {at} Pos[1] long 10.5 run data get storage a:b"));
        run(&format!("data modify entity {at} Pos[1] set value 30"));
        assert_eq!(run(&format!("data get entity {at} Pos")), "[2.5d, 30.0d, 2.5d]");
    }
    run("data modify storage a:b l set value [1, 'two', {three: 3}, 4b]");
    run("data modify storage a:b l append from storage a:b l[1]");
    run("data remove storage a:b l[0]");
    assert_eq!(run("data get storage a:b l[-1]"), "\"two\"");
    assert_eq!(run("execute if data storage a:b {l: [4b, 'two']}"), "1");
}

/// Fields that do not fit are read the way vanilla does it (tools/parity/typed_data.py; the
/// answers are those of Mojang's server).
#[test]
fn data_that_does_not_fit() {
    /// `what` is `block 0 -50 0` or `entity @e[..]`; "" for what is not there.
    fn get(s: &mut Sim, what: &str, keys: &[&str]) -> Vec<String> {
        let one = |k: &&str| run(s, &format!("data get {what} {k}")).split_once("data: ").map_or(String::new(), |a| a.1.to_string());
        keys.iter().map(one).collect()
    }
    let mut s = sim("unfit-data");
    let s = &mut s;
    let at = "block 0 -50 0";
    run(s, "setblock 0 -50 0 furnace{cooking_time_spent:3.9d,lit_time_remaining:-1.5f,cooking_total_time:70000L,CustomName:[1]}");
    let burn = ["cooking_time_spent", "lit_time_remaining", "cooking_total_time", "lit_total_time", "CustomName"];
    assert_eq!(get(s, at, &burn), ["3", "-2", "70000", "0", ""]);
    run(s, "data merge block 0 -50 0 {cooking_time_spent:[],lit_total_time:99999L}");
    assert_eq!(get(s, at, &burn), ["0", "-2", "70000", "99999", ""]);
    run(s, "setblock 0 -50 0 trial_spawner{required_player_range:500,target_cooldown_length:100.9d,total_mobs_spawned:'a'}");
    assert_eq!(get(s, at, &["required_player_range", "target_cooldown_length"]), ["", "100"]);
    run(s, "setblock 0 -50 0 potent_sulfur{countdown:5}");
    run(s, "data merge block 0 -50 0 {countdown:'x'}");
    assert_eq!(get(s, at, &["countdown"]), ["5"], "this one keeps what it had");
    run(s, "setblock 0 -50 0 air");

    let villager = "entity @e[type=villager,limit=1]";
    let gossip = |of: u8, kind: &str, value: &str| format!("{{Target:[I;1,2,3,{of}],Type:{kind},Value:{value}}}");
    let known = |of: u8| format!("[{{Target: [I; 1, 2, 3, {of}], Type: \"trading\", Value: 3}}]");
    let all = [gossip(4, "trading", "3.7d"), gossip(4, "nope", "3"), "{Type:trading}".into()].join(",");
    run(s, &format!("summon villager 0 -50 0 {{NoAI:1b,NoGravity:1b,Gossips:[{all}],HasVisualFire:1b,FoodLevel:300,Xp:7}}"));
    assert_eq!(get(s, villager, &["Gossips", "HasVisualFire", "FoodLevel", "Xp"]), [&known(4), "1b", "44b", "7"]);
    run(s, &format!("data merge {villager} {{Gossips:[{}],Xp:x}}", gossip(5, "trading", "3")));
    assert_eq!(get(s, villager, &["Gossips", "Xp"]), [&known(5), "0"], "the old ones go");
    run(s, &format!("data merge {villager} {{Gossips:5}}"));
    assert_eq!(get(s, villager, &["Gossips"]), ["[]"]);

    let (arrow, chicken) = ("entity @e[type=arrow,limit=1]", "entity @e[type=chicken,limit=1]");
    run(s, "summon arrow 0 -50 0 {NoGravity:1b,life:1e9f,shake:-1.5d}");
    assert_eq!(get(s, arrow, &["life", "shake", "can_break"]), ["32767s", "-2b", ""]);
    run(s, "summon chicken 2 -50 0 {NoAI:1b,NoGravity:1b,EggLayTime:5000}");
    run(s, &format!("data merge {chicken} {{EggLayTime:[]}}"));
    assert_eq!(get(s, chicken, &["EggLayTime"]), ["5000"], "read only if it is a number");
    // Longs lose what an int cannot hold, flags are the last byte.
    run(s, "setblock 0 -50 0 structure_block{sizeX:4294967297L,sizeZ:1e10d}");
    run(s, "setblock 0 -50 1 jigsaw{selection_priority:-1e10f}");
    run(s, "setblock 0 -50 2 crafter{disabled_slots:[1,2],triggered:4294967297L}");
    assert_eq!((get(s, at, &["sizeX", "sizeZ"]), get(s, "block 0 -50 1", &["selection_priority"])), (vec!["1".into(), "48".into()], vec!["-2147483648".to_string()]));
    assert_eq!(get(s, "block 0 -50 2", &["disabled_slots", "triggered"]), ["[I;]", "1"]);
    run(s, "summon hopper_minecart 4 -50 0 {NoGravity:1b,Enabled:256s,FlippedRotation:257s}");
    assert_eq!(get(s, "entity @e[type=hopper_minecart,limit=1]", &["Enabled", "FlippedRotation"]), ["0b", "1b"]);
    // An animal's owner by name.
    s.cmd.admin.settings.online_mode = false;
    run(s, "summon wolf 6 -50 0 {NoAI:1b,NoGravity:1b,Owner:Bob}");
    let id = s.mobs.list.values().find(|m| m.t.name == "wolf").unwrap();
    assert_eq!(id.owner, Some(crate::game::sim::commands::admin::offline_uuid("bob")));
}

/// What `/waypoint modify` made of a mob's mark on the locator bar is saved with the mob.
#[test]
fn a_mob_keeps_its_mark_on_the_locator_bar() {
    let mut s = sim("mob-icon");
    run(&mut s, "summon cow 0 -60 0 {Tags:[a],NoAI:1b}");
    let icon = |s: &mut Sim, tag: &str| run(s, &format!("data get entity @e[tag={tag},limit=1] locator_bar_icon"));
    assert!(icon(&mut s, "a").starts_with("Found no elements"));
    run(&mut s, "waypoint modify @e[tag=a,limit=1] color dark_aqua");
    let said = icon(&mut s, "a");
    assert!(said.contains("color: 43690") && said.contains("style: \"minecraft:default\""), "{said}");
    run(&mut s, "summon armor_stand 4 -60 0 {Tags:[b],locator_bar_icon:{style:'minecraft:bowtie'}}");
    assert!(icon(&mut s, "b").contains("{style: \"minecraft:bowtie\"}"));
    // It is read as a whole: a style has a namespace, a colour may be written as three numbers, and
    // what is none is not kept.
    for (n, (typed, kept)) in [
        ("{style:'1'}", "{style: \"minecraft:1\"}"),
        ("{style:x,color:[1f,0.5f,0f]}", "{color: -33024, style: \"minecraft:x\"}"),
        ("{style:x,color:3.7d}", "{color: 3, style: \"minecraft:x\"}"),
        ("{style:x,color:'red'}", "{style: \"minecraft:x\"}"),
        ("{style:'default'}", "Found no elements"),
        ("{style:'A b',color:1}", "Found no elements"),
        ("{color:5}", "Found no elements"),
    ]
    .into_iter()
    .enumerate()
    {
        run(&mut s, &format!("summon armor_stand 4 -60 0 {{Tags:[c{n}],locator_bar_icon:{typed}}}"));
        let said = icon(&mut s, &format!("c{n}"));
        assert!(said.contains(kept), "{typed}: {said}");
    }
    run(&mut s, "waypoint modify @e[tag=a,limit=1] color reset");
    assert!(icon(&mut s, "a").starts_with("Found no elements"));
}

/// `abilities.flying` is saved and comes back in a mode that may fly.
#[test]
fn who_left_in_the_air_is_still_flying() {
    let mut s = sim("fly-rejoin");
    let (p, _rx) = join(&mut s, [8.5, -60.0, 8.5]);
    s.set_gamemode(p, 1);
    s.handle(ToGame::Flying { id: p, on: true });
    let save = s.players[&p].to_nbt();
    let flies = |c: &crate::nbt::Compound| c.compound("abilities").unwrap().int("flying");
    assert_eq!(flies(&save), Some(1));
    let mut back = |mode: i32| {
        let mut c = save.clone();
        c.insert("playerGameType", crate::nbt::Tag::Int(mode));
        let (told, _rx) = join_saved(&mut s, &format!("Back{mode}"), c);
        (told.flight.flying, s.players[&told.id].is_flying())
    };
    assert_eq!([0, 1, 2, 3].map(&mut back), [(false, false), (true, true), (false, false), (true, true)]);
    s.handle(ToGame::Flying { id: p, on: false });
    assert_eq!(flies(&s.players[&p].to_nbt()), Some(0));
    // Speeds that another server gave them (`Player.setFlySpeed`) last too.
    let mut c = save.clone();
    let mut able = c.compound("abilities").unwrap().clone();
    able.insert("flySpeed", crate::nbt::Tag::Float(0.2));
    able.insert("walkSpeed", crate::nbt::Tag::Float(0.15));
    c.insert("abilities", crate::nbt::Tag::Compound(able.clone()));
    let (told, _rx) = join_saved(&mut s, "Swift", c);
    assert_eq!((told.flight.wire_speed(), told.flight.wire_walk()), (0.2, 0.15));
    let kept = s.players[&told.id].to_nbt();
    let kept = kept.compound("abilities").unwrap();
    assert_eq!([kept.get("flySpeed"), kept.get("walkSpeed")], [able.get("flySpeed"), able.get("walkSpeed")]);
}

/// `ServerPlayer.calculateGameModeForNewPlayer`: force-gamemode counts for who comes back.
#[test]
fn a_forced_game_mode_meets_who_joins() {
    let mut s = sim("force-gamemode");
    let mut c = crate::nbt::Compound::new();
    c.insert("playerGameType", crate::nbt::Tag::Int(1));
    s.s.gamemode = 2;
    assert_eq!(join_saved(&mut s, "Free", c.clone()).0.gamemode, 1);
    s.cmd.admin.settings.force_gamemode = true;
    assert_eq!(join_saved(&mut s, "Forced", c).0.gamemode, 2);
}

/// An item with nothing in it is gone before it is there; who rides it comes all the same.
#[test]
fn riders_of_nothing_come_alone() {
    let mut s = sim("riders-of-nothing");
    run(&mut s, "forceload add 0 0 15 15");
    let count = |s: &mut Sim| run(s, "execute if entity @e[tag=mm]");
    run(&mut s, "summon item 2.5 -60 5 {Tags:[mm],Passengers:[{id:pig,Tags:[mm],NoAI:1b,Passengers:[{id:marker,Tags:[mm]}]}]}");
    assert_eq!(count(&mut s), "Test passed. Count: 2");
    run(&mut s, "summon pig 2.5 -60 9 {Tags:[mm],NoAI:1b,Passengers:[{id:item,Tags:[mm],Passengers:[{id:marker,Tags:[mm]}]}]}");
    assert_eq!(count(&mut s), "Test passed. Count: 4");
    assert_eq!(run(&mut s, "execute if entity @e[tag=mm,x=2.5,y=-60,z=9.5,distance=..0.1]"), "Test passed. Count: 2");
}

/// `updatePlayerAbilities` in a new body: it starts in the world's default mode, a spectator's
/// flies, and going on in a creative one does not end that.
#[test]
fn who_is_reborn_does_not_fly() {
    let mut s = sim("reborn-flight");
    let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let mut again = |default: u8, mode: u8, flying: bool| {
        s.s.gamemode = default;
        let pl = s.players.get_mut(&p).unwrap();
        (pl.gamemode, pl.flying, pl.dead) = (mode, flying, true);
        s.respawn(p);
        s.players[&p].flying
    };
    assert_eq!([again(0, 1, true), again(1, 0, false), again(0, 3, false), again(3, 1, false), again(3, 0, false)], [false, false, true, true, false]);
}

/// A new body: the arm of the old one, its glide and what it had to wait for are gone with it.
#[test]
fn who_is_reborn_is_done_with_everything() {
    let mut s = sim("reborn-idle");
    let (p, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let horn = ItemStack::new(items::item_id("goat_horn").unwrap(), 1);
    s.start_cooldown(p, &horn, 140);
    let mut swings = |s: &mut Sim| {
        drain(&mut rx);
        run(s, "swing @p mainhand whack 1d");
        drain(&mut rx).iter().any(|e| matches!(&**e, Event::Cmd(c) if matches!(&**c, crate::game::command_out::CmdEvent::SwingArm { .. })))
    };
    assert!(swings(&mut s));
    s.tick += 2;
    assert!(!swings(&mut s), "still at it");
    let pl = s.players.get_mut(&p).unwrap();
    (pl.fall_flying, pl.portal.cooldown, pl.inv.selected, pl.dead) = (true, 200, 3, true);
    s.respawn(p);
    let pl = &s.players[&p];
    assert_eq!((pl.fall_flying, pl.portal.cooldown, pl.inv.selected), (false, 0, 0));
    assert!(!s.on_cooldown(p, &horn));
    assert!(swings(&mut s));
}

/// `/effect give` works on the dead: until the body goes 20 ticks later, and from then on until
/// they are reborn. Nothing heals them.
#[test]
fn the_dead_take_effects() {
    let mut s = sim("dead-effects");
    let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let has = |s: &Sim| s.players[&p].effects.iter().map(|e| (e.id, e.duration)).collect::<Vec<_>>();
    let vision = crate::game::effect::NIGHT_VISION;
    run(&mut s, "kill @a");
    assert!(s.players[&p].dead);
    run(&mut s, "effect give @a night_vision 11");
    run(&mut s, "effect give @a instant_health 1");
    s.run_tick();
    assert_eq!(has(&s), [(vision, 219)]);
    assert_eq!(s.players[&p].health, 0.0);
    for _ in 0..20 {
        s.run_tick();
    }
    assert_eq!(has(&s), []);
    run(&mut s, "effect give @a night_vision 11");
    s.run_tick();
    assert_eq!(has(&s), [(vision, 219)]);
    s.respawn(p);
    assert_eq!(has(&s), []);
}

/// `execute unless score`: nobody to compare with is a mistake, also when the first has no score.
#[test]
fn a_score_is_compared_with_somebody() {
    let mut s = sim("compared-with-nobody");
    run(&mut s, "scoreboard objectives add a dummy");
    run(&mut s, "scoreboard players set c a 5");
    assert_eq!(run(&mut s, "execute unless score b a = c a"), "Test passed");
    assert_eq!(run(&mut s, "execute unless score b a = @e[tag=nobody,limit=1] a"), "No entity was found");
    run(&mut s, "summon marker 0 -60 0");
    assert_eq!(run(&mut s, "execute as @e[type=marker] unless score @s a = @e[tag=nobody,limit=1] a"), "");
}

/// Something summoned without data is read from data that says nothing.
#[test]
fn a_cloud_without_data_has_a_colour() {
    use crate::game::mob::{data::{Particle, Value}, types_gen::meta};
    let mut s = sim("plain-cloud");
    run(&mut s, "summon area_effect_cloud 0 -60 0");
    let m = s.mobs.list.values().next().unwrap();
    assert_eq!(m.data.get(meta::AREA_EFFECT_CLOUD_PARTICLE), &Value::Particle(Particle { ty: 28, color: 0xff385dc6u32 as i32 }));
}

/// Health above a lower maximum goes at the end of the tick, not with the command.
#[test]
fn a_lower_maximum_takes_health_in_the_tick() {
    let mut s = sim("lower-maximum");
    let (_p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let cow = s.summon("cow", [0.5, -60.0, 4.5]).unwrap();
    run(&mut s, "attribute @n[type=cow] max_health base set 4");
    assert_eq!(s.mobs.list[&cow].health, 10.0);
    run(&mut s, "attribute @n[type=cow] max_health base set 10");
    s.run_tick();
    assert_eq!(s.mobs.list[&cow].health, 10.0);
    run(&mut s, "attribute @n[type=cow] max_health base set 4");
    s.run_tick();
    assert_eq!(s.mobs.list[&cow].health, 4.0);
    assert!(run(&mut s, "data get entity @n[type=cow] attributes").contains("movement_speed"));
    s.summon("pig", [0.5, -60.0, 8.5]).unwrap();
    assert!(!run(&mut s, "data get entity @n[type=pig] attributes").contains("movement_speed"), "nobody looked at its speed yet");
}

/// Clients hear of a block's data once a tick, after the blocks, and not of a block that is gone.
#[test]
fn stored_data_is_told_once_a_tick() {
    let mut s = sim("data-once");
    let (_p, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    run(&mut s, "setblock 2 -60 0 oak_sign");
    run(&mut s, "setblock 3 -60 0 oak_sign");
    s.run_tick();
    drain(&mut rx);
    let told = |rx: &mut Rx| {
        let list = drain(rx);
        let at = |e: &Arc<Event>| matches!(&**e, Event::BlockEntityData { .. });
        list.iter()
            .filter(|e| at(e))
            .map(|e| match &**e {
                Event::BlockEntityData { x, data, .. } => (*x, data.get("is_waxed").and_then(|t| t.as_i64())),
                _ => unreachable!(),
            })
            .collect::<Vec<_>>()
    };
    run(&mut s, "data merge block 2 -60 0 {is_waxed:1b}");
    run(&mut s, "data merge block 2 -60 0 {is_waxed:0b}");
    run(&mut s, "data merge block 2 -60 0 {is_waxed:1b}");
    run(&mut s, "data merge block 3 -60 0 {is_waxed:1b}");
    run(&mut s, "setblock 3 -60 0 stone");
    s.run_tick();
    assert_eq!(told(&mut rx), [(2, Some(1))]);
    s.run_tick();
    assert_eq!(told(&mut rx), []);
    // A sign that is new tells its data with itself.
    run(&mut s, "setblock 3 -60 0 oak_sign");
    run(&mut s, "data merge block 3 -60 0 {is_waxed:1b}");
    s.run_tick();
    assert_eq!(told(&mut rx), [(3, Some(1))]);
    // Nor of one that commands put there with its data, or cloned, and took away again.
    run(&mut s, "setblock 4 -60 0 oak_sign{is_waxed:1b}");
    run(&mut s, "clone 4 -60 0 4 -60 0 5 -60 0");
    run(&mut s, "setblock 4 -60 0 air strict");
    s.run_tick();
    assert_eq!(told(&mut rx), [(5, Some(1))]);
    run(&mut s, "setblock 4 -60 0 oak_sign{is_waxed:1b}");
    run(&mut s, "clone 6 -60 0 7 -60 0 4 -60 0 strict");
    s.run_tick();
    assert_eq!(told(&mut rx), []);
}

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

fn said(rx: &mut Rx) -> Vec<crate::text::Text> {
    drain(rx).iter().filter_map(|e| if let Event::Message { text, .. } = &**e { Some((**text).clone()) } else { None }).collect()
}

/// `ComponentUtils.resolve`: whose score is meant, notes under the pointer, separators, and
/// stored values that are no texts.
#[test]
fn texts_are_filled_in() {
    let mut s = sim("filled-in");
    let (_a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [3.5, -60.0, 0.5]);
    for c in ["scoreboard objectives add n dummy", "scoreboard players set p1000 n 5", "scoreboard players set p1001 n 7"] {
        run(&mut s, c);
    }
    let mut both = |s: &mut Sim, text: &str| {
        (drain(&mut ra), drain(&mut rb));
        run(s, &format!("execute as p1000 run tellraw @a {text}"));
        [&mut ra, &mut rb].map(|rx| said(rx).pop().unwrap())
    };
    // `@s` runs the command, `*` reads the text; an entity may be named by its UUID.
    let mut plain = |s: &mut Sim, text: &str| both(s, text).map(|t| t.to_plain());
    assert_eq!(plain(&mut s, "{score:{name:'@s',objective:n}}"), ["5", "5"]);
    assert_eq!(plain(&mut s, "{score:{name:'*',objective:n}}"), ["5", "7"]);
    let uuid = s.players[&b].snap.uuid;
    assert_eq!(plain(&mut s, &format!("{{score:{{name:'{uuid}',objective:n}}}}")), ["7", "7"]);
    for text in [
        "{text:x,hover_event:{action:show_text,value:{score:{name:'*',objective:n}}}}",
        "{selector:'@a',separator:{score:{name:'*',objective:n}}}",
        "{object:atlas,sprite:x,fallback:{score:{name:'*',objective:n}}}",
    ] {
        let [a, b] = both(&mut s, text).map(|t| format!("{:?}", t.0));
        assert!(a != b && !a.contains("score") && !b.contains("score"), "{a}\n{b}");
    }
    let mut shown = |s: &mut Sim, text: &str| {
        said(&mut ra);
        run(s, &format!("tellraw p1000 {text}"));
        said(&mut ra).iter().map(|t| t.to_plain()).collect::<String>()
    };
    run(&mut s, "data merge storage s:a {l:[a,{text:b,color:red},5,{selector:'@q'},{},[],[u,v],{nbt:'l[0]',storage:'s:a'}],o:{a:1}}");
    assert_eq!(shown(&mut s, "{nbt:'l[]',storage:'s:a',interpret:true}"), "a, b, uv, \"a\"");
    assert_eq!(shown(&mut s, "{nbt:'l[]',storage:'s:a',interpret:true,separator:{selector:p1001}}"), "ap1001bp1001uvp1001\"a\"");
    assert_eq!(shown(&mut s, "{nbt:o,storage:'s:a',interpret:true}"), "");
    // A text that names itself twice comes to an end.
    run(&mut s, "data modify storage s:a me set value [{nbt:'me[]',storage:'s:a',interpret:true},{nbt:'me[]',storage:'s:a',interpret:true}]");
    assert!(shown(&mut s, "{nbt:'me[]',storage:'s:a',interpret:true}").contains(", "));
}

/// A rider of what is moved by a command hears of it (`Entity.teleportSpectators` and the
/// passengers' own `teleport`), and sits by their size.
#[test]
fn riders_are_told_of_a_teleport() {
    let mut s = sim("rider-teleport");
    let (p, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    run(&mut s, "summon pig 0.5 -60 0.5 {Tags:[m],NoAI:1b}");
    run(&mut s, "ride p1000 mount @e[tag=m,limit=1]");
    let mut trip = |s: &mut Sim, x: f64| {
        drain(&mut rx);
        run(s, &format!("tp @e[tag=m] {x} -60 0.5"));
        let told: Vec<Pos> = drain(&mut rx).iter().filter_map(|e| if let Event::TeleportBy { pos, .. } = &**e { Some(*pos) } else { None }).collect();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].x, x);
        told[0].y
    };
    let small = trip(&mut s, 5.5);
    run(&mut s, "attribute p1000 scale base set 2");
    // (Its size changes at the end of its turn, its seat with the next one of the mount.)
    s.whole_player_tick(p);
    super::decor_tests::step(&mut s, 1);
    let large = trip(&mut s, 7.5);
    assert!(s.players[&p].vehicle.is_some());
    assert!((small - large - 0.6).abs() < 1e-6, "{small} {large}");
}

/// Who is moved by some steps goes them from the seat, not from the spot beside the mount
/// (`ServerPlayer.teleport` only takes the vehicle away).
#[test]
fn a_rider_is_moved_from_the_seat() {
    let mut s = sim("rider-from-seat");
    let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    run(&mut s, "summon pig 0.5 -60 0.5 {Tags:[m],NoAI:1b}");
    run(&mut s, "ride p1000 mount @e[tag=m,limit=1]");
    let at = |s: &Sim| s.players[&p].snap.pos;
    let seat = at(&s);
    run(&mut s, "execute as p1000 at @s run tp @s ~ ~1 ~ 30 0");
    assert!(s.players[&p].vehicle.is_none());
    let now = at(&s);
    assert_eq!((now.x, now.y, now.z), (seat.x, seat.y + 1.0, seat.z));
}

/// What a function lets the server say and what it tells stay in order.
#[test]
fn chat_keeps_its_place_among_messages() {
    let mut s = sim("chat-order");
    let (_p, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    drain(&mut rx);
    for c in ["say one", "tellraw @a two", "say three", "title @a times 1 2 3"] {
        run(&mut s, c);
    }
    let kinds: Vec<&str> = drain(&mut rx)
        .iter()
        .filter_map(|e| match &**e {
            Event::ChatLine(_) => Some("chat"),
            Event::Message { .. } => Some("message"),
            Event::Cmd(_) => Some("title"),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, ["chat", "message", "chat", "title"]);
}

/// `Inventory.add`: a full inventory takes everything in creative mode, and a part of a stack
/// taken from the ground makes no sound and counts for nothing.
#[test]
fn full_inventories_take_what_they_can() {
    let mut s = sim("full-inventory");
    let (p, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    run(&mut s, "forceload add 0 0");
    for i in 0..36 {
        run(&mut s, &format!("item replace entity p1000 container.{i} with stone 64"));
    }
    s.set_gamemode(p, 1);
    run(&mut s, "give p1000 potion 3");
    run(&mut s, "give p1000 stone 3");
    run(&mut s, "loot give p1000 loot minecraft:gameplay/panda_sneeze");
    // (What is given flies to the player for a tick.)
    super::decor_tests::step(&mut s, 2);
    assert_eq!(run(&mut s, "execute if entity @e[type=item]"), "Test failed");
    s.set_gamemode(p, 0);
    run(&mut s, "item replace entity p1000 container.4 with stone 60");
    run(&mut s, "summon item 0.5 -60 0.5 {Item:{id:stone,count:10}}");
    drain(&mut rx);
    super::decor_tests::step(&mut s, 3);
    let count = |s: &Sim| s.players[&p].inv.slots.iter().filter(|s| s.id == crate::data::items::item_id("stone").unwrap()).map(|s| s.count as u32).sum::<u32>();
    assert_eq!(count(&s), 36 * 64);
    assert!(!drain(&mut rx).iter().any(|e| matches!(**e, Event::TakeItem { .. })));
    assert!(run(&mut s, "data get entity @e[type=item,limit=1] Item.count").ends_with(": 6"));
    run(&mut s, "clear p1000 stone 64");
    super::decor_tests::step(&mut s, 3);
    assert_eq!(count(&s), 35 * 64 + 6);
    assert!(drain(&mut rx).iter().any(|e| matches!(**e, Event::TakeItem { count: 6, .. })));
}
