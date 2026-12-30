//! Skins that plugins give players (`plugin_skins.rs`): what both editions' games are told, and
//! when. There is no skin service in tests, so nothing can be fetched or signed.

use super::environment_tests::join;
use super::interact_tests::{Rx, drain, survival};
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::mob::types_gen::id as ty;
use crate::java::auth::Property;
use crate::plugin::content::tests::with_test_blocks;
use crate::plugin::{self as pl, Host, News, NpcSkin};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

fn textures(name: &str) -> String {
    STANDARD.encode(format!(r#"{{"textures":{{"SKIN":{{"url":"http://textures.minecraft.net/texture/{name}"}}}}}}"#))
}

fn signed(name: &str) -> NpcSkin {
    NpcSkin::Textures((textures(name), Some("c2ln".into())))
}

fn property(name: &str) -> Arc<[Property]> {
    [Property { name: "textures".into(), value: textures(name), signature: Some("c2ln".into()) }].into()
}

/// A Java player with a skin of their own, and a Java and a Bedrock player who see them.
fn world(name: &str) -> (TestSim, (i32, Rx), Rx, (i32, Rx)) {
    let mut s = sim(name);
    let mut a = join(&mut s, [4.5, -60.0, 0.5]);
    let mut v = join(&mut s, [0.5, -60.0, 0.5]);
    let mut b = join(&mut s, [2.5, -60.0, 0.5]);
    for (id, name) in [(a.0, "Anna"), (v.0, "Vera"), (b.0, "Bodo")] {
        survival(&mut s, id);
        s.players.get_mut(&id).unwrap().snap.name = name.into();
    }
    s.players.get_mut(&a.0).unwrap().snap.properties = property("own");
    let bodo = &mut s.players.get_mut(&b.0).unwrap().snap;
    (bodo.edition, bodo.skin) = (Edition::Bedrock, Some(crate::bedrock::skin::SkinData::new(&[7, 7])));
    s.run_tick();
    let _ = [&mut a.1, &mut v.1, &mut b.1].map(drain);
    (s, a, v.1, b)
}

/// What a client hears of players' skins and bodies.
fn heard(rx: &mut Rx) -> Vec<String> {
    let say = |e: &Arc<Event>| match &**e {
        Event::PlayerSkin { player, java, bedrock, .. } => {
            Some(format!("skin of {}{}{}", player.name, if *java { ", java" } else { "" }, if *bedrock { ", bedrock" } else { "" }))
        }
        Event::NewBody => Some("new body".into()),
        Event::PlayerShown(p, _) => Some(format!("shown {}", p.name)),
        Event::MobsShown(l) => Some(format!("shown {}", if l[0].ty == ty::MANNEQUIN { "a person" } else { "a mob" })),
        _ => None,
    };
    drain(rx).iter().filter_map(say).collect()
}

/// What plugins are to be told, as `name: problem`.
fn news(s: &mut Sim) -> Vec<String> {
    let all = std::mem::take(&mut s.plugins.news);
    let say = |n| match n {
        News::Skin(p, plugin, _, problem) => Some(format!("{plugin}, {}: {}", p.name, problem.as_deref().unwrap_or("on"))),
        _ => None,
    };
    all.into_iter().filter_map(say).collect()
}

/// Everybody is told of it, the player's own game too, which then gets a new body to put it on; what
/// they came with is kept for later, with what becomes of it meanwhile.
#[test]
fn a_skin_is_put_on_and_taken_off() {
    let (mut s, (a, mut ra), mut rv, (_, mut rb)) = world("skin_on_off");
    assert_eq!(s.skin_textures(a), Some((textures("own"), Some("c2ln".into()))));
    s.set_skin("closet", a, Some(&signed("knight"))).unwrap();
    assert_eq!(news(&mut s), ["closet, Anna: on"]);
    assert!(matches!(s.skin(a), Some(NpcSkin::Textures((v, _))) if v == textures("knight")));
    assert_eq!(s.skin_textures(a).unwrap().0, textures("knight"));
    assert_eq!(heard(&mut rv), ["skin of Anna, java"]);
    assert_eq!(heard(&mut rb), ["skin of Anna, java"]);
    s.run_tick();
    let told = drain(&mut ra);
    let at = |what: fn(&Event) -> bool| told.iter().position(|e| what(e));
    let body = at(|e| matches!(e, Event::NewBody)).expect("a new body");
    assert!(at(|e| matches!(e, Event::PlayerSkin { .. })).unwrap() < body);
    assert!(at(|e| matches!(e, Event::SelectSlot(_))).unwrap() > body, "with all that is known of the player");
    assert!(at(|e| matches!(e, Event::Inventory { .. })).unwrap() > body);
    s.run_tick();
    assert_eq!(heard(&mut ra).len(), 0, "just once");

    // The same again is no news to anybody else.
    s.set_skin("closet", a, Some(&signed("knight"))).unwrap();
    assert_eq!((heard(&mut rv).len(), news(&mut s).len()), (0, 1));

    // Their own skin comes late or changes: not now.
    s.handle(ToGame::SetSkin { id: a, bedrock: Some(crate::bedrock::skin::SkinData::new(&[1, 2])), java: Some(property("newer")) });
    assert_eq!(heard(&mut rv).len(), 0);
    s.set_skin("closet", a, None).unwrap();
    assert!(s.skin(a).is_none());
    assert_eq!(heard(&mut rv), ["skin of Anna, java, bedrock"]);
    let p = &s.players[&a].snap;
    assert_eq!((&p.properties[..], p.skin.as_ref().map(|s| s.encoded())), (&property("newer")[..], Some(vec![1, 2])));
    s.set_skin("closet", a, None).unwrap();
    assert_eq!(heard(&mut rv).len(), 0);
    assert!(news(&mut s).is_empty(), "nobody asks how taking one off went");
}

/// Somebody who is here lends the skin they came with, whatever they wear, and both editions' forms.
#[test]
fn a_skin_of_another_player() {
    let (mut s, (a, _ra), mut rv, (b, _rb)) = world("skin_of_other");
    s.set_skin("closet", b, Some(&NpcSkin::Player("anna".into()))).unwrap();
    assert_eq!(s.players[&b].snap.properties, property("own"));
    assert_eq!(heard(&mut rv), ["skin of Bodo, java, bedrock"]);
    s.set_skin("closet", a, Some(&NpcSkin::Player("Bodo".into()))).unwrap();
    let p = &s.players[&a].snap;
    assert_eq!((p.properties.len(), p.skin.as_ref().map(|s| s.encoded())), (0, Some(vec![7, 7])), "Bodo's own, not Anna's back");
    s.set_skin("closet", a, Some(&NpcSkin::Default)).unwrap();
    assert_eq!((s.players[&a].snap.properties.len(), s.players[&a].snap.skin.is_none()), (0, true));
    assert_eq!(news(&mut s).len(), 3);

    // Of somebody who is not here, it has to be asked for.
    s.set_skin("closet", a, Some(&NpcSkin::Player("Zoe".into()))).unwrap();
    assert!(news(&mut s).is_empty());
    s.set_skin("closet", b, Some(&NpcSkin::Player("Zoe".into()))).unwrap();
    s.set_skin("closet", b, None).unwrap();
    s.tick_plugin_skins();
    assert_eq!(news(&mut s), ["closet, Anna: Mojang knows no player Zoe, or could not be asked"], "Bodo's was called off");
    assert!(matches!(s.skin(a), Some(NpcSkin::Default)), "they look as before");

    for (skin, why) in [
        (NpcSkin::Player("not a name".into()), "\"not a name\" is no player's name"),
        (NpcSkin::Custom("nobody".into()), "no plugin has a skin closet:nobody"),
        (NpcSkin::Textures(("e30=".into(), None)), "those textures have no skin"),
    ] {
        assert_eq!(s.set_skin("closet", a, Some(&skin)).unwrap_err(), why);
    }
    assert!(s.set_skin("closet", 9999, None).is_err());
}

/// A Java game takes only signed skins for a player's. Until one is, a person with that skin stands
/// in for the player on other Java players' screens; Bedrock's take it as it is.
#[test]
fn a_person_wears_what_nobody_signed() {
    let _content = with_test_blocks();
    let (mut s, (a, mut ra), mut rv, (_, mut rb)) = world("skin_unsigned");
    let v = s.players.values().find(|p| &*p.snap.name == "Vera").unwrap().snap.id;
    s.players.get_mut(&v).unwrap().has_pack = true;
    s.set_skin("flint_test", a, Some(&NpcSkin::Custom("keeper".into()))).unwrap();
    assert!(matches!(s.skin(a), Some(NpcSkin::Custom(id)) if id == "flint_test:keeper"));
    assert_eq!(heard(&mut rb), ["skin of Anna, bedrock"]);
    assert_eq!(heard(&mut rv), ["skin of Anna, bedrock", "shown a person"]);
    assert_eq!(s.skin_textures(a).unwrap().0, textures("own"), "the only one that somebody signed");
    assert!(s.disguise(a).is_none());
    s.run_tick();
    assert_eq!(heard(&mut ra), ["skin of Anna, bedrock"], "their own game shows them as before");

    // A disguise goes before it, and it is there again afterwards.
    let fox = pl::Disguise { kind: "minecraft:fox".into(), data: String::new(), skin: None, name: None };
    s.set_disguise("masks", a, Some(&fox)).unwrap();
    assert_eq!((heard(&mut rv), heard(&mut rb)), (vec!["shown a mob".to_string()], vec!["shown a mob".to_string()]));
    s.set_disguise("masks", a, None).unwrap();
    assert_eq!((heard(&mut rv), heard(&mut rb)), (vec!["shown a person".to_string()], vec!["shown Anna".to_string()]));
    s.set_disguise("masks", a, None).unwrap();
    assert!(heard(&mut rv).is_empty());

    // Somebody whose game has not the plugins' pictures sees the player.
    s.players.get_mut(&v).unwrap().has_pack = false;
    s.set_skin("flint_test", a, None).unwrap();
    assert_eq!((heard(&mut rv), heard(&mut rb)), (vec!["skin of Anna, bedrock".into(), "shown Anna".into()], vec!["skin of Anna, bedrock".to_string()]));
    s.set_skin("flint_test", a, Some(&NpcSkin::Custom("keeper".into()))).unwrap();
    assert_eq!(heard(&mut rv), ["skin of Anna, bedrock", "shown Anna"]);
    // (Other textures come from Mojang's server.)
    s.set_skin("flint_test", a, Some(&NpcSkin::Textures((textures("mine"), None)))).unwrap();
    assert!(heard(&mut rv).ends_with(&["shown a person".into()]));

    // The plugins stop.
    s.plugin_players_clear();
    assert_eq!(s.players[&a].snap.properties, property("own"));
    assert!(heard(&mut rv).ends_with(&["shown Anna".into()]) && s.skin(a).is_none());
}

/// The new body waits for a time when nothing is lost by it, and dying brings one anyway.
#[tokio::test]
async fn a_new_body_waits() {
    let (mut s, (a, mut ra), _rv, _b) = world("skin_waits");
    s.players.get_mut(&a).unwrap().in_scene = true;
    s.set_skin("closet", a, Some(&signed("knight"))).unwrap();
    s.tick_plugin_skins();
    assert_eq!(heard(&mut ra), ["skin of Anna, java"]);
    s.players.get_mut(&a).unwrap().in_scene = false;
    s.tick_plugin_skins();
    assert_eq!(heard(&mut ra), ["new body"]);
    s.set_skin("closet", a, None).unwrap();
    s.hurt(a, 1000.0, DamageKind::Kill, None, 0.0);
    s.tick_plugin_skins();
    s.handle(ToGame::Respawn { id: a });
    s.tick_plugin_skins();
    assert_eq!(heard(&mut ra), ["skin of Anna, java"]);

    s.set_skin("closet", a, Some(&signed("knight"))).unwrap();
    s.handle(ToGame::Leave { id: a });
    s.tick_plugin_skins();
    assert!(s.skin(a).is_none() && s.skin_textures(a).is_none());
}
