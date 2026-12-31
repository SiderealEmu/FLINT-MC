//! What plugins add to attributes for the moment (`plugin_bonuses.rs`), how many a selector finds, and
//! what an entity's data says of who keeps and who sees it.

use super::environment_tests::join;
use super::interact_tests::survival;
use super::plugin_mob_tests::new;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::plugin::{self as pl, AttributeChange, Host};

const REACH: &str = "block_interaction_range";
const HEALTH: &str = "minecraft:max_health";

fn bonus(id: &str, change: AttributeChange, amount: f64) -> pl::AttributeBonus {
    pl::AttributeBonus { id: id.into(), change, amount }
}

fn there(dimension: pl::Dimension) -> pl::Location {
    pl::Location { dimension, x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 }
}

fn someone(name: &str) -> (TestSim, i32) {
    let mut s = sim(name);
    super::brain_tests::calm(&mut s);
    let (a, _) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, a);
    (s, a)
}

/// Two plugins add to one attribute of a player and of a mob, and each takes away only its own.
#[test]
fn bonuses_come_and_go_by_their_names() {
    let (mut s, a) = someone("bonus-names");
    let zombie = new(&mut s, "zombie", 3.5, 0.5, Some("{NoAI:1b}"));
    for id in [a, zombie] {
        let usual = s.attribute(id, HEALTH).unwrap();
        assert_eq!(usual, 20.0);
        s.add_bonus(id, HEALTH, &bonus("one:heart", AttributeChange::Add, 10.0)).unwrap();
        s.add_bonus(id, "max_health", &bonus("two:heart", AttributeChange::AddShare, 0.5)).unwrap();
        assert_eq!(s.attribute(id, HEALTH), Some(45.0));
        // One of the same name takes its place, and what others added stays.
        s.add_bonus(id, HEALTH, &bonus("one:heart", AttributeChange::Multiply, -0.5)).unwrap();
        assert_eq!(s.attribute(id, HEALTH), Some(15.0));
        let mut all: Vec<_> = s.bonuses(id, HEALTH).into_iter().map(|b| (b.id, b.change, b.amount)).collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(all, [("one:heart".into(), AttributeChange::Multiply, -0.5), ("two:heart".into(), AttributeChange::AddShare, 0.5)]);
        assert_eq!(s.remove_bonus(id, HEALTH, "one:heart"), Ok(true));
        assert_eq!(s.remove_bonus(id, HEALTH, "one:heart"), Ok(false));
        assert_eq!(s.attribute(id, HEALTH), Some(30.0));
        assert!(s.add_bonus(id, "max_helth", &bonus("one:heart", AttributeChange::Add, 1.0)).unwrap_err().contains("max_health"));
        assert!(s.remove_bonus(id, "max_helth", "one:heart").is_err() && s.bonuses(id, "max_helth").is_empty());
    }
    // A plugin that stops leaves nobody with what it gave, and nobody with more health than there is room for.
    s.add_bonus(zombie, "scale", &bonus("two:big", AttributeChange::Add, 1.0)).unwrap();
    s.add_bonus(zombie, "scale", &bonus("twosome:big", AttributeChange::Add, 1.0)).unwrap();
    s.mob_mut(zombie).unwrap().set_health(30.0);
    s.plugin_gone("two");
    assert_eq!([a, zombie].map(|id| s.attribute(id, HEALTH)), [Some(20.0); 2]);
    assert_eq!((s.attribute(zombie, "scale"), s.mob(zombie).unwrap().health), (Some(2.0), 20.0));
    // What is not alive has none.
    let tnt = new(&mut s, "tnt", 5.5, 0.5, None);
    assert!(s.add_bonus(tnt, HEALTH, &bonus("one:heart", AttributeChange::Add, 1.0)).is_err());
    assert_eq!(s.add_bonus(-7, HEALTH, &bonus("one:heart", AttributeChange::Add, 1.0)), Err(pl::fails::NO_ENTITY.into()));
}

/// The world keeps none, also not one that `/attribute` had given under that name; and a plugin cannot
/// pile them up.
#[test]
fn bonuses_are_not_kept() {
    let (mut s, a) = someone("bonus-kept");
    let zombie = new(&mut s, "zombie", 3.5, 0.5, Some("{NoAI:1b}"));
    let uuid = s.api_entity(zombie).unwrap().uuid;
    for (id, who) in [(a, s.players[&a].snap.name.to_string()), (zombie, uuid)] {
        s.console_command(&format!("attribute {who} {REACH} modifier add old:grip 2 add_value"), false);
        s.console_command(&format!("attribute {who} minecraft:scale modifier add old:big 1 add_value"), false);
        assert_eq!(s.attribute(id, "scale"), Some(2.0));
        s.add_bonus(id, "scale", &bonus("old:big", AttributeChange::Add, 1.0)).unwrap();
        s.add_bonus(id, "scale", &bonus("old:more", AttributeChange::Add, 1.0)).unwrap();
        assert_eq!(s.attribute(id, "scale"), Some(3.0));
        let kept = match s.players.get(&id) {
            Some(p) => format!("{:?}", p.extra),
            None => s.entity_data(id).unwrap(),
        };
        assert!(!kept.contains("old:big") && !kept.contains("old:more"), "{kept}");
        assert_eq!(s.remove_bonus(id, "scale", "old:big"), Ok(true));
    }
    // One of `/attribute`'s own goes by the plugin's word, too.
    assert_eq!(s.attribute(a, REACH), Some(6.5));
    assert_eq!(s.remove_bonus(a, REACH, "old:grip"), Ok(true));
    assert_eq!(s.attribute(a, REACH), Some(4.5));
    for id in [a, zombie] {
        for n in 0..63 {
            s.add_bonus(id, "armor", &bonus(&format!("old:n{n}"), AttributeChange::Add, 0.1)).unwrap();
        }
        assert!(s.add_bonus(id, "armor", &bonus("old:n63", AttributeChange::Add, 0.1)).is_err());
        s.add_bonus(id, "armor", &bonus("old:n62", AttributeChange::Add, 0.2)).unwrap();
        s.add_bonus(id, "armor", &bonus("new:n1", AttributeChange::Add, 0.2)).unwrap();
    }
}

/// Clients are told, and nobody is without the health they left with when a plugin gives more room for it as they join.
#[test]
fn bonuses_reach_the_player() {
    let mut s = sim("bonus-told");
    let (a, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, a);
    s.players.get_mut(&a).unwrap().health = 30.0;
    s.add_bonus(a, HEALTH, &bonus("skills:heart", AttributeChange::Add, 20.0)).unwrap();
    s.add_bonus(a, REACH, &bonus("skills:arm", AttributeChange::Add, 3.0)).unwrap();
    s.player_food_tick(a);
    s.tell_of_players();
    assert_eq!(s.players[&a].health, 30.0);
    let told: Vec<_> = super::interact_tests::drain(&mut rx)
        .iter()
        .filter_map(|e| if let Event::Attributes { id, list, .. } = &**e { (*id == a).then(|| list.clone()) } else { None })
        .flatten()
        .filter(|l| l.mods.iter().any(|m| m.id == "skills:arm"))
        .map(|l| l.value())
        .collect();
    assert_eq!(told, [7.5]);
    // It is still there for who comes back to life.
    s.players.get_mut(&a).unwrap().snap.gamemode = 0;
    let p = s.players.get_mut(&a).unwrap();
    (p.invulnerable, p.spawn_protection) = (0, 0);
    assert!(s.hurt(a, 1000.0, DamageKind::Generic, None, 0.0) && s.players[&a].dead);
    s.handle(ToGame::Respawn { id: a });
    assert_eq!(s.attribute(a, REACH), Some(7.5));
    // Who left with more than 20 has it again if they are given the room for it as they join.
    let mut c = crate::nbt::Compound::new();
    c.insert("Health", crate::nbt::Tag::Float(30.0));
    let [with, without] = ["With", "Without"].map(|name| {
        let id = super::admin_tests::join_saved(&mut s, name, c.clone()).0.id;
        if name == "With" {
            s.add_bonus(id, HEALTH, &bonus("skills:heart", AttributeChange::Add, 20.0)).unwrap();
        }
        s.player_food_tick(id);
        s.players[&id].health
    });
    assert_eq!((with, without), (30.0, 20.0));
}

/// How many `select` would find, in all levels where that is what is asked.
#[test]
fn counted_as_selected() {
    let (mut s, a) = someone("bonus-count");
    s.console_command("forceload add 0 0", false);
    s.console_command("execute in the_nether run forceload add 0 0", false);
    for x in 2..7 {
        new(&mut s, "zombie", x as f64, 0.5, Some("{NoAI:1b}"));
    }
    let here = there(pl::Dimension::Overworld);
    Host::spawn_entity(&mut *s, "zombie", there(pl::Dimension::Nether), Some("{NoAI:1b}")).unwrap();
    for (line, by, n) in [
        ("@e[type=zombie]", None, 6),
        ("@e[type=zombie,distance=..4]", None, 3),
        ("@e[type=zombie,limit=2]", None, 2),
        ("@a", None, 1),
        ("@s", Some(a), 1),
        ("@s", None, 0),
        ("@e[type=cow]", None, 0),
    ] {
        assert_eq!(s.count_entities(line, here, by), Ok(n), "{line}");
        assert_eq!(Host::select(&mut *s, line, here, by).unwrap().len(), n as usize, "{line}");
    }
    assert_eq!(s.count_entities("@e[type=", here, None), Host::select(&mut *s, "@e[type=", here, None).map(|_| 0));
}

/// `saved: false` and `seenBy` in the data say what `set-saved` and `set-seen-by` say.
#[test]
fn made_in_one_go() {
    let (mut s, a) = someone("bonus-one-go");
    let uuid = s.players[&a].snap.uuid.to_string();
    let data = format!("{{text:'hi',saved:false,seenBy:['{uuid}']}}");
    for (kind, data) in [("text_display", data.as_str()), ("item", &format!("{{Item:{{id:'stone',count:1}},saved:0b,seen_by:'{uuid}'}}")), ("zombie", "{saved:false,seenBy:[]}")] {
        let e = new(&mut s, kind, 3.5, 0.5, Some(data));
        assert!(!s.is_saved(e), "{kind}");
        assert_eq!(s.seen_by(e), Some(if kind == "zombie" { Vec::new() } else { vec![uuid.clone()] }), "{kind}");
        s.merge_entity_data(e, "{saved:true}").unwrap();
        assert!(s.is_saved(e) && s.seen_by(e).is_some(), "{kind}");
    }
    let plain = new(&mut s, "text_display", 3.5, 0.5, Some("{text:'hi'}"));
    assert!(s.is_saved(plain) && s.seen_by(plain).is_none());
    let before = s.count_entities("@e", there(pl::Dimension::Overworld), None);
    let wrong = Host::spawn_entity(&mut *s, "zombie", there(pl::Dimension::Overworld), Some("{seenBy:['Alex']}"));
    assert!(wrong.unwrap_err().contains("UUID"));
    assert_eq!(s.count_entities("@e", there(pl::Dimension::Overworld), None), before);
}

/// The tags of structures are asked as those of blocks are.
#[test]
fn villages_are_a_family() {
    let is = |id: &str| crate::game::predicate::in_tag("worldgen/structure", "minecraft:village", id);
    assert!(is("minecraft:village_plains") && is("minecraft:village_taiga") && !is("minecraft:mansion"));
    assert!(crate::command::suggest::registry_tags("worldgen/structure").iter().any(|t| t.ends_with("village")));
}
