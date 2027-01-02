//! Plugins' models on players' bodies (`on_body.rs`).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::game::mob::track::MobUpdate;
use crate::game::on_body::{Held, OnBody};
use crate::game::stance::pose;
use crate::plugin::{self as pl, Host};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;
type Heard = (i32, Option<Arc<OnBody>>);

fn heard(rx: &mut Rx) -> Vec<Heard> {
    std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| if let Event::OnBody { id, on } = &*e { Some((*id, on.clone())) } else { None }).collect()
}

fn pack(model: &str) -> pl::WornModel {
    pl::WornModel { model: model.into(), part: pl::WornOn::Body, offset: pl::Vec3 { x: 0.0, y: 0.1, z: 0.0 }, pose: pl::ModelPose { x: 0.0, y: 0.0 }, scale: 1.0 }
}

fn wears(s: &mut Sim, plugin: &str, id: i32, name: &str, model: Option<&str>) -> Result<(), String> {
    Host::wear_model(s, plugin, id, name, model.map(pack).as_ref())
}

#[test]
fn everybody_sees_what_a_player_wears() {
    let mut s = sim("on-body");
    let (id, mut own) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_other, mut other) = join(&mut s, [2.5, -60.0, 0.5]);
    s.tell_of_players();
    assert!(heard(&mut own).is_empty());
    wears(&mut s, "packs", id, "back", Some("packs:leather")).unwrap();
    wears(&mut s, "wings", id, "back", Some("wings:feather")).unwrap();
    s.tell_of_players();
    let all = [heard(&mut own), heard(&mut other)];
    assert!(all[0] == all[1] && all[0].len() == 1, "once, and its wearer too: {all:?}");
    let on = all[0][0].1.clone().unwrap();
    let models: Vec<&str> = on.models.iter().map(|m| m.model.as_str()).collect();
    assert_eq!((models, on.held, on.size), (vec!["packs:leather", "wings:feather"], Held::Up, 1.0));
    assert_eq!(s.players[&id].snap.on_body.as_ref(), Some(&on), "who comes later sees it along with the body");
    // The same again is no news, and another model is another entity.
    wears(&mut s, "packs", id, "back", Some("packs:leather")).unwrap();
    s.tell_of_players();
    assert!(heard(&mut other).is_empty());
    wears(&mut s, "packs", id, "back", Some("packs:iron")).unwrap();
    s.tell_of_players();
    let now = heard(&mut other).pop().unwrap().1.unwrap();
    assert!(now.models[0].id != on.models[0].id && now.models[1].id == on.models[1].id);
    assert_eq!(Host::worn_models(&*s, "packs", id).iter().map(|(n, w)| (n.as_str(), w.model.as_str())).collect::<Vec<_>>(), [("back", "packs:iron")]);

    // There is an end to it, for each plugin.
    for n in 1..4 {
        wears(&mut s, "packs", id, &format!("more{n}"), Some("packs:iron")).unwrap();
    }
    assert!(wears(&mut s, "packs", id, "fifth", Some("packs:iron")).is_err());
    s.plugin_gone("packs");
    s.tell_of_players();
    let left = heard(&mut other).pop().unwrap().1.unwrap();
    assert_eq!(left.models, now.models[1..]);
    wears(&mut s, "wings", id, "back", None).unwrap();
    s.tell_of_players();
    assert_eq!(heard(&mut other), [(id, None)]);
    assert!(wears(&mut s, "wings", 99_999, "back", None).is_err(), "nobody there");
}

#[test]
fn it_lies_as_the_body_does_and_is_gone_with_it() {
    let mut s = sim("on-body-held");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    wears(&mut s, "packs", id, "back", Some("packs:leather")).unwrap();
    let mut after = |s: &mut Sim, f: &dyn Fn(&mut Player)| {
        f(s.players.get_mut(&id).unwrap());
        s.players.get_mut(&id).unwrap().effects_dirty = true;
        s.tell_of_players();
        heard(&mut rx).pop().map(|(_, on)| on.map(|on| on.held))
    };
    assert_eq!(after(&mut s, &|_| {}), Some(Some(Held::Up)));
    assert_eq!(after(&mut s, &|p| p.stance.pose = pose::CROUCHING), Some(Some(Held::Sneaking)));
    assert_eq!(after(&mut s, &|p| p.stance.pose = pose::SWIMMING), Some(Some(Held::Flat { ahead: 90.0, low: true })), "crawling");
    assert_eq!(after(&mut s, &|p| (p.env.in_water, p.snap.pos.pitch) = (true, 29.0)), Some(Some(Held::Flat { ahead: 120.0, low: true })));
    assert_eq!(after(&mut s, &|p| p.stance.pose = pose::STANDING), Some(Some(Held::Up)));
    assert_eq!(after(&mut s, &|p| p.health = 0.0), Some(None), "dead");
    assert_eq!(after(&mut s, &|p| p.health = 20.0), Some(Some(Held::Up)));
}

#[test]
fn java_clients_hear_of_the_turns_of_a_body() {
    let mut s = sim("on-body-turns");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    wears(&mut s, "packs", id, "back", Some("packs:leather")).unwrap();
    s.tell_of_players();
    let worn = heard(&mut rx).pop().unwrap().1.unwrap().models[0].id;
    let mut turns = |s: &mut Sim, yaw: f32| -> Vec<f32> {
        s.players.get_mut(&id).unwrap().snap.pos.yaw = yaw;
        s.tell_of_players();
        let all: Vec<Arc<Event>> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(!all.iter().any(|e| matches!(**e, Event::OnBody { .. })));
        let java = all.iter().filter_map(|e| if let Event::Moves { java, .. } = &**e { Some(java) } else { None }).flatten();
        java.filter_map(|u| if let MobUpdate::Move { id, yaw, rot: true, pos: false, .. } = u { (*id == worn).then_some(*yaw) } else { None }).collect()
    };
    let yaw = s.players[&id].snap.pos.yaw;
    assert!(turns(&mut s, yaw + 40.0).is_empty(), "the head alone");
    let far = turns(&mut s, yaw + 90.0);
    assert_eq!(far.len(), 1);
    assert!((crate::game::mob::wrap_degrees(far[0] - yaw) - 40.0).abs() < 0.01, "{far:?}");
    assert_eq!(s.players[&id].snap.on_body.as_ref().unwrap().yaw, far[0], "and so who comes later");
}

/// A plugin that has its turn in one area has somebody in another wear something: the level stays in
/// its areas, and it is seen over there, by those around alone.
#[test]
fn worn_in_another_area() {
    use std::sync::Mutex;
    /// In which tick who wears it, and the cow in whose area the plugin has its turn.
    static WHEN: Mutex<(u64, i32, i32)> = Mutex::new((0, 0, 0));
    fn at_turn(s: &mut Sim) {
        let (tick, whom, by) = *WHEN.lock().unwrap();
        if s.tick != tick || !s.mobs.list.contains_key(&by) {
            return;
        }
        assert!(s.apart.is_some(), "the areas tick side by side");
        let place = s.place();
        s.plugins_may_look(|s| {
            s.about_to_touch(whom);
            Host::wear_model(s, "packs", whom, "back", Some(&pack("packs:leather"))).unwrap();
            assert_eq!(Host::worn_models(s, "packs", whom).len(), 1);
            s.has_looked();
            if s.place() != place {
                s.go_back(place);
            }
        });
    }
    // (Whoever does it has its turn before the other area, or after it.)
    for (whom, near, x) in [(2, 3, 6.5), (0, 1, 1206.5)] {
        let mut s = sim("areas-dressed");
        (s.sides.split_small, s.sides.restless) = (true, true);
        (s.s.simulation_distance, s.s.view_distance) = (3, 5);
        s.rules.set("spawn_mobs", 0);
        s.next_id = 5000;
        let mut told: Vec<(i32, Rx)> = [0.5, 4.5, 1200.5, 1204.5].map(|x| join(&mut s, [x, -60.0, 0.5])).into();
        let to = pl::Location { dimension: pl::Dimension::Overworld, x, y: -60.0, z: 8.5, yaw: 0.0, pitch: 0.0 };
        let cow = Host::spawn_entity(&mut *s, "minecraft:cow", to, Some("{NoAI:1b,Silent:1b,PersistenceRequired:1b}")).unwrap();
        for _ in 0..3 {
            s.run_tick();
        }
        told.iter_mut().for_each(|(_, rx)| drop(heard(rx)));
        *WHEN.lock().unwrap() = (s.tick + 1, told[whom].0, cow);
        s.looks.at_turn = Some(at_turn);
        for _ in 0..3 {
            s.run_tick();
            assert!(s.scattered(crate::world::dim::Dim::Overworld), "the areas were put together");
        }
        let id = told[whom].0;
        for (i, (_, rx)) in told.iter_mut().enumerate() {
            let all: Vec<_> = heard(rx).into_iter().filter(|(of, on)| *of == id && on.is_some()).collect();
            assert_eq!(all.len(), usize::from(i == whom || i == near), "{i}");
        }
    }
}
