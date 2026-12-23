//! Shields of plugins' own (`plugin::shields`): they block as vanilla's do, by numbers of their
//! own, and plugins hear of what a shield stops.

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, stack};
use super::*;
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::id as ty;
use crate::plugin::content::{self, tests::png};
use crate::plugin::{self as pl, ItemBehaviour, ShieldSpec};

const VANILLA: ShieldSpec = ShieldSpec { texture: Vec::new(), durability: None, delay: 5, arc: 180, stops: 1.0, disabled: 100 };

fn shield(name: &str, spec: ShieldSpec) -> (String, pl::CustomItem) {
    let item = pl::CustomItem {
        name: name.into(),
        display_name: name.into(),
        texture: png(16, [200, 30, 60, 255]),
        max_stack: 64,
        handheld: false,
        glint: false,
        behaviour: ItemBehaviour::Shield(ShieldSpec { texture: png(64, [200, 30, 60, 255]), ..spec }),
        repaired_by: None,
        enchanting: None,
        in_hand: None,
        traits: None,
        song: None,
    };
    ("gems".to_string(), item)
}

/// A buckler that is small, slow and thin, and a tower all round its holder; there until the
/// guard goes.
fn shields() -> impl Drop {
    let items = vec![
        shield("buckler", ShieldSpec { durability: Some(20), delay: 10, arc: 90, stops: 0.5, disabled: 0, ..VANILLA }),
        shield("tower", ShieldSpec { delay: 0, arc: 360, disabled: 40, ..VANILLA }),
    ];
    content::tests::with_content(content::Registry::build(content::check(content::Declared { items, ..Default::default() }), 900).unwrap())
}

fn own(name: &str) -> ItemStack {
    let c = content::get().unwrap();
    c.stack(c.item(&format!("gems:{name}")).unwrap_or_else(|| panic!("{name} was refused")), 1)
}

/// An arrow (6 damage) comes at a player at `[0.5, -60, 0.5]` from this side: degrees to the
/// left of south. How much it hurts.
fn shot(s: &mut TestSim, id: i32, side: f64) -> f32 {
    let p = s.players.get_mut(&id).unwrap();
    (p.invulnerable, p.health) = (0, 20.0);
    let (x, z) = side.to_radians().sin_cos();
    let mut a = pj::new(ty::ARROW, [0.5 + x * 5.0, -59.0, 0.5 + z * 5.0]);
    a.no_gravity = true;
    pj::shoot(&mut a, [-x, 0.0, -z], 3.0, 0.0);
    s.add_mob(a);
    for _ in 0..6 {
        s.tick += 1;
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
    20.0 - s.players[&id].health
}

#[test]
fn a_plugin_shield_blocks_by_numbers_of_its_own() {
    let mut s = sim("plugin_shield");
    let _content = shields();
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let slot = s.players[&id].inv.selected;
    let up = |s: &mut TestSim, name: &str| {
        s.stop_using(id);
        s.players.get_mut(&id).unwrap().inv.set(slot, own(name));
        s.use_item(id, 0);
        assert!(s.players[&id].using.is_some(), "raised, not put into the other hand");
    };
    up(&mut s, "buckler");
    s.tick += 9;
    assert!(!s.is_blocking(id));
    s.tick += 1;
    assert!(s.is_blocking(id));
    // Half of it is stopped, and that wears: 1 + 3.
    assert_eq!(shot(&mut s, id, 0.0), 3.0);
    assert_eq!(s.players[&id].inv.held().damage(), 4);
    assert_eq!((shot(&mut s, id, 40.0), shot(&mut s, id, -40.0)), (3.0, 3.0));
    assert_eq!((shot(&mut s, id, 50.0), shot(&mut s, id, 180.0)), (6.0, 6.0), "past its edge");
    // It breaks once it took 20.
    for _ in 0..2 {
        shot(&mut s, id, 0.0);
    }
    assert!(s.players[&id].inv.held().is_empty() && !s.is_blocking(id));

    up(&mut s, "tower");
    assert!(s.is_blocking(id), "at once");
    assert_eq!([0.0, 90.0, 180.0].map(|side| shot(&mut s, id, side)), [0.0; 3]);
}

/// An axe puts each out of use for as long as it says, and none but it.
#[test]
fn axes_disable_plugin_shields_for_their_own_time() {
    let mut s = sim("plugin_shield_axe");
    let _content = shields();
    let (a, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, _rxb) = join(&mut s, [0.5, -60.0, 2.5]);
    s.players.get_mut(&b).unwrap().snap.pos.yaw = 180.0;
    s.players.get_mut(&b).unwrap().inv.set(0, stack("iron_axe", 1));
    let mut hit = |s: &mut TestSim, name: &str| {
        s.players.get_mut(&a).unwrap().inv.set(inventory::OFFHAND, own(name));
        s.players.get_mut(&a).unwrap().invulnerable = 0;
        s.use_item(a, 1);
        s.tick += 10;
        assert!(s.is_blocking(a));
        while rx.try_recv().is_ok() {}
        s.players.get_mut(&b).unwrap().attack_ticker = 100;
        s.attack(b, a);
        let told: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        let rests = told.iter().find_map(|e| if let Event::Cooldown { group, ticks } = &**e { Some((group.to_string(), *ticks)) } else { None });
        (s.players[&a].using.is_some(), rests)
    };
    assert_eq!(hit(&mut s, "tower"), (false, Some(("gems:tower".into(), 40))));
    assert!(s.on_cooldown(a, &own("tower")) && !s.on_cooldown(a, &own("buckler")) && !s.on_cooldown(a, &stack("shield", 1)));
    assert_eq!(hit(&mut s, "buckler"), (true, None));
}

/// Bedrock clients raise nothing but vanilla's shield: a plugin's is up while they sneak, too.
#[test]
fn bedrock_players_raise_plugin_shields_by_sneaking() {
    let mut s = sim("plugin_shield_bedrock");
    let _content = shields();
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, own("tower"));
    s.bedrock_shield_sneak(id, true);
    assert_eq!((s.players[&id].using.as_ref().map(|u| u.hand), s.is_blocking(id)), (Some(1), true));
    assert_eq!(shot(&mut s, id, 0.0), 0.0);
    s.bedrock_shield_sneak(id, false);
    assert!(s.players[&id].using.is_none());
}

/// Plugins hear of a hit a shield is about to stop, and may let it past: `gems` sets whoever
/// strikes its ruby shield alight, `showcase` lets no shield stop a ravager.
#[test]
fn plugins_hear_what_a_shield_stops() {
    let mut s = sim("plugin_shield_event");
    let Some(mut rt) = pl::runtime_tests::load("sim-shield", &["gems", "showcase"]) else { return };
    let declared = content::Declared { items: rt.content().items, ..Default::default() };
    let _content = content::tests::with_content(content::Registry::build(content::check(declared), 900).unwrap());
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let [zombie, ravager] = ["zombie", "ravager"].map(|kind| s.summon(kind, [0.5, -60.0, 2.5]).unwrap());
    let mut struck = |s: &mut TestSim, shield: ItemStack, by: Option<i32>| {
        s.stop_using(id);
        let p = s.players.get_mut(&id).unwrap();
        (p.invulnerable, p.health) = (0, 20.0);
        p.inv.set(inventory::OFFHAND, shield);
        s.use_item(id, 1);
        s.tick += 5;
        assert!(s.is_blocking(id));
        // (6 of a mob's are 4 where the game is easy.)
        s.hurt(id, 6.0, DamageKind::MobAttack, by, 0.0);
        let p = &s.players[&id];
        (20.0 - p.health, p.inv.slots[inventory::OFFHAND].damage(), s.mobs.list[&zombie].fire_ticks)
    };
    assert_eq!(struck(&mut s, stack("shield", 1), Some(zombie)), (0.0, 5, 0), "vanilla's burns nobody");
    assert_eq!(struck(&mut s, own("ruby_shield"), Some(zombie)), (0.0, 5, 60));
    assert_eq!(struck(&mut s, own("ruby_shield"), Some(ravager)).0, 4.0);
    assert_eq!(struck(&mut s, stack("shield", 1), Some(ravager)), (4.0, 0, 60), "past the shield, which takes no harm");
}
