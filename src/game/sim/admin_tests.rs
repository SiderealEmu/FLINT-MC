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
        std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| if let Event::Distances { view, sim } = *e { Some((view, sim)) } else { None }).collect::<Vec<_>>()
    };
    assert_eq!(told(&mut ra), []);
    let mut set = |s: &mut Sim, name: &str, v: i32| s.management(&format!("serversettings/{name}_distance/set"), Some(serde_json::json!(v)), 1).unwrap();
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
fn join_saved(s: &mut Sim, name: &str, c: crate::nbt::Compound) -> (JoinInfo, EventRx) {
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
        (told.flying, s.players[&told.id].is_flying())
    };
    assert_eq!([0, 1, 2, 3].map(&mut back), [(false, false), (true, true), (false, false), (true, true)]);
    s.handle(ToGame::Flying { id: p, on: false });
    assert_eq!(flies(&s.players[&p].to_nbt()), Some(0));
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
