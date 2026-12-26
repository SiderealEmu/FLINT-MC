//! What the movements of a plugin's own mobs give off, as players of each edition are told of it.

use super::brain_tests::{calm, run};
use super::environment_tests::join;
use super::plugin_mob_tests::{mob_like, new};
use super::redstone_tests::sim;
use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::mob::body;
use crate::plugin::{self as pl, Host, content};
use serde_json::json;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A mob of one box with a nose that breathes as it stands, and roars and stamps when it is told to.
fn stamper() -> pl::CustomMob {
    let bones = json!([{ "name": "body", "pivot": [0, 4, 0], "cubes": [{ "origin": [-4, 0, -8], "size": [8, 8, 16], "uv": [0, 0] }], "locators": { "nose": [2, 8, -8] } }]);
    let moves = json!({
        "a.idle": { "loop": true, "animation_length": 1.0, "particle_effects": { "0.5": { "effect": "smoke", "locator": "nose" } } },
        "a.stamp": { "animation_length": 1.0, "bones": { "body": { "position": { "0.0": [0, 0, 0], "0.2": [0, 16, 0], "0.4": [0, 16, 0], "0.5": [0, 0, 0] } } },
            "particle_effects": { "0.3": { "effect": "crit", "locator": "nose", "pre_effect_script": "variable.count = 4;" } },
            "sound_effects": { "0.0": { "effect": "entity.ravager.roar" }, "0.5": { "effect": "entity.generic.explode", "pre_effect_script": "variable.volume = 0.5;" } } },
    });
    let twice = json!({ "loop": true, "animation_length": 1.0, "anim_time_update": "query.anim_time + query.delta_time * 2", "sound_effects": { "0.5": "block.anvil.land" } });
    let moves = [moves, json!({ "a.twice": twice })].iter().flat_map(|m| m.as_object().unwrap().clone()).collect::<serde_json::Map<_, _>>();
    let about = json!({ "identifier": "geometry.x", "texture_width": 64, "texture_height": 64 });
    let shape = pl::MobShape {
        geometry: json!({ "format_version": "1.12.0", "minecraft:geometry": [{ "description": about, "bones": bones }] }).to_string(),
        texture: content::tests::png(64, [90, 90, 90, 255]),
        animations: Some(json!({ "format_version": "1.8.0", "animations": moves }).to_string()),
        head: None,
        armour: false,
    };
    pl::CustomMob { look: pl::MobLook::Shape(shape), ..mob_like("stamper", "Stamper", "minecraft:cow") }
}

/// What came to a player of particles and sounds: its name, how many and where.
fn told(rx: &mut Rx) -> Vec<(String, i32, [f64; 3])> {
    let mut all = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        match &*ev {
            Event::Cmd(e) => match &**e {
                CmdEvent::Particle { particle, pos, count, .. } => all.push((crate::game::particle::name(particle.ty).to_string(), *count, *pos)),
                CmdEvent::Sound { id, pos, .. } => all.push((id.clone(), 0, *pos)),
                _ => {}
            },
            _ => {}
        }
    }
    all
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
}

#[test]
fn movements_give_off_sounds_and_particles() {
    let mut s = sim("cues");
    calm(&mut s);
    let mobs = vec![("zoo".to_string(), stamper())];
    let _content = content::tests::with_content(content::Registry::build(content::check(content::Declared { mobs, ..Default::default() }), 900).unwrap());
    let (_, mut rx) = join(&mut s, [0.5, -60.0, 6.5]);
    let (_, mut far) = join(&mut s, [0.5, -60.0, 26.5]);
    let id = new(&mut s, "zoo:stamper", 0.5, 0.5, Some("{NoAI:1b,Silent:1b}"));
    // It looks west.
    let west = |s: &mut Sim| {
        let m = s.mobs.list.get_mut(&id).unwrap();
        (m.yaw, m.body_yaw, m.head_yaw) = (90.0, 90.0, 90.0);
    };
    let step = |s: &mut Sim| {
        west(s);
        run(s, 1);
    };
    // Once in a second a breath, from its nose: two sixteenths to its left, which is south.
    let mut breaths = Vec::new();
    for t in 0..100 {
        step(&mut s);
        for (name, count, at) in told(&mut rx) {
            assert_eq!((name.as_str(), count), ("smoke", 1));
            assert!(near(at, [0.0, -59.5, 0.625]), "{at:?}");
            breaths.push(t);
        }
    }
    assert_eq!(breaths.len(), 5, "{breaths:?}");
    assert!(breaths.windows(2).all(|w| w[1] - w[0] == 20));
    assert_eq!(told(&mut far).len(), 5);

    // The rest comes at its moment, from where the body is by then, and only to who is near enough to hear it.
    s.play_animation(id, Some("stamp")).unwrap();
    let mut seen = Vec::new();
    for t in 0..30 {
        step(&mut s);
        seen.extend(told(&mut rx).into_iter().filter(|(name, ..)| name != "smoke").map(|(name, count, at)| (t, name, count, at)));
    }
    let names: Vec<_> = seen.iter().map(|(t, name, count, _)| (*t - seen[0].0, name.as_str(), *count)).collect();
    assert_eq!(names, [(0, "minecraft:entity.ravager.roar", 0), (6, "crit", 4), (10, "minecraft:entity.generic.explode", 0)]);
    assert!(near(seen[0].3, [0.5, -60.0, 0.5]) && near(seen[1].3, [0.0, -58.5, 0.625]), "{seen:?}");
    let far: Vec<String> = told(&mut far).into_iter().map(|t| t.0).filter(|name| name != "smoke").collect();
    assert_eq!(far, ["crit"]);

    // One whose time goes by twice as fast gives off twice as much.
    s.play_animation(id, Some("twice")).unwrap();
    let mut anvils = 0;
    for _ in 0..40 {
        step(&mut s);
        anvils += told(&mut rx).iter().filter(|(name, ..)| name == "minecraft:block.anvil.land").count();
    }
    assert_eq!(anvils, 4);

    // Told once each: nobody hears more of it when the mob is asked again.
    assert!(body::given_off(s.mobs.list.get_mut(&id).unwrap(), || 0).is_empty());
}

/// A player bows, and something rings in their hand.
#[test]
fn animations_of_players_give_things_off_too() {
    let mut s = sim("cues_players");
    calm(&mut s);
    let file = json!({ "animations": {
        "a.bow": { "animation_length": 0.5, "bones": { "rightArm": { "rotation": [-90, 0, 0] } },
            "particle_effects": { "0.2": { "effect": "crit", "locator": "rightItem" } }, "sound_effects": { "0.0": { "effect": "block.bell.use" } } },
        "a.hum": { "loop": true, "animation_length": 0.5, "sound_effects": { "0.0": { "effect": "block.beacon.ambient" } } },
        "a.wrong": { "animation_length": 0.5, "sound_effects": { "0.0": { "effect": "block.bell.use", "locator": "tail" } } },
    } });
    let player_animations = vec![("zoo".to_string(), pl::PlayerAnimations { file: file.to_string(), instead: Vec::new() })];
    let _content =
        content::tests::with_content(content::Registry::build(content::check(content::Declared { player_animations, ..Default::default() }), 900).unwrap());
    let (id, mut own) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_, mut other) = join(&mut s, [0.5, -60.0, 6.5]);
    run(&mut s, 2);
    (told(&mut own), told(&mut other));
    assert!(s.play_move(id, Some("zoo:wrong")).unwrap_err().contains("there is no animation"));
    s.play_move(id, Some("zoo:bow")).unwrap();
    let mut seen = Vec::new();
    for t in 0..20 {
        s.run_tick();
        let one = told(&mut own);
        assert_eq!(told(&mut other), one);
        seen.extend(one.into_iter().map(|(name, _, at)| (t, name, at)));
    }
    assert_eq!(seen.iter().map(|(t, name, _)| (*t, name.as_str())).collect::<Vec<_>>(), [(0, "minecraft:block.bell.use"), (4, "crit")]);
    // (They look south, and their arm points there: from the shoulder, five sixteenths to the west, a whole arm's length.)
    let out = 0.9375 / 16.0;
    assert!(near(seen[1].2, [0.5 - 6.0 * out, -60.0 + 24.0 * out, 0.5 + 10.0 * out]), "{seen:?}");

    // One that goes on does so until it is stopped.
    s.play_move(id, Some("zoo:hum")).unwrap();
    let hums = |s: &mut Sim, own: &mut Rx| (0..25).map(|_| (s.run_tick(), told(own).len()).1).sum::<usize>();
    assert_eq!(hums(&mut s, &mut own), 3);
    s.play_move(id, None).unwrap();
    assert_eq!(hums(&mut s, &mut own), 0);
}
