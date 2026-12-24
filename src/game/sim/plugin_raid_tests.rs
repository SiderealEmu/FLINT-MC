//! Bells, note blocks, raids and the button of touch screens, as plugins hear of them and have
//! their say (`plugin_raids.rs`, `touch.rs`).

use super::decor_tests::nbt;
use super::environment_tests::join;
use super::interact_tests::{drain, survival};
use super::raid_tests::{start_raid, step, village};
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::plugin::{self as pl, Ev, Host, RaidState, RaidStep, runtime_tests};

const OVERWORLD: pl::Dimension = pl::Dimension::Overworld;

/// What the button says to a player who points at somebody.
fn button(s: &mut Sim, who: i32, at: i32) -> String {
    s.touch_look(who, at);
    s.players[&who].touch.text.to_string()
}

#[test]
fn phones_have_a_button_for_what_plugins_make_of_a_click() {
    let mut s = sim("plugin_button");
    let (me, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (other, _rx2) = join(&mut s, [4.5, -60.0, 0.5]);
    let person = s.summon_nbt("mannequin", [2.5, -60.0, 0.5], &nbt("{}")).unwrap();
    let cow = s.summon_nbt("cow", [2.5, -60.0, 2.5], &nbt("{NoAI:1b}")).unwrap();
    // The game does nothing with a click on a person; some plugin may.
    assert_eq!(button(&mut s, me, person), "");
    s.plugins.want(Ev::InteractEntity);
    assert_eq!(button(&mut s, me, person), "action.interact.talk");
    assert_eq!(button(&mut s, me, cow), "");
    for who in [person, cow, other] {
        s.set_touch_button(who, Some("Ask".into())).unwrap();
        assert_eq!((button(&mut s, me, who), s.touch_button(who)), ("Ask".into(), Some("Ask".into())));
    }
    assert_eq!(button(&mut s, me, 0), "");
    // It takes the place of the game's own word, and can be none at all.
    let p = s.players.get_mut(&me).unwrap();
    let slot = p.inv.selected;
    p.inv.slots[slot] = ItemStack::new(crate::data::items::item_id("bucket").unwrap(), 1);
    assert_eq!(button(&mut s, me, cow), "Ask");
    s.set_touch_button(cow, Some(String::new())).unwrap();
    assert_eq!(button(&mut s, me, cow), "");
    // It is saved with the mob, and leaves nothing behind.
    assert_eq!(s.mobs.list[&cow].custom_data.as_ref().unwrap().0.len(), 1);
    s.set_touch_button(cow, None).unwrap();
    assert_eq!((button(&mut s, me, cow).as_str(), s.touch_button(cow)), ("action.interact.milk", None));
    assert!(s.mobs.list[&cow].custom_data.is_none());
    s.set_touch_button(other, None).unwrap();
    assert_eq!(button(&mut s, me, other), "");
    // Who only watches has no buttons.
    s.players.get_mut(&me).unwrap().gamemode = 3;
    assert_eq!(button(&mut s, me, person), "");
    assert!(s.set_touch_button(-7, Some("Ask".into())).is_err());
}

/// The sounds of a kind that were heard since the last time.
fn heard(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>, what: &str) -> usize {
    drain(rx).iter().filter(|e| matches!(&***e, Event::Sound { java, .. } if *java == what)).count()
}

fn guarded(name: &str) -> Option<TestSim> {
    let mut s = sim(name);
    s.plugins.replace(Some(runtime_tests::load(name, &["watchman"])?));
    s.rules.set("spawn_mobs", 0);
    s.with_plugins(|rt, h| rt.enable_all(h));
    Some(s)
}

#[test]
fn plugins_keep_bells_and_note_blocks_silent() {
    let Some(mut s) = guarded("plugin_bell") else { return };
    let (me, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, me);
    let (bell, note) = ([3, -60, 0], [3, -60, 3]);
    s.set_and_update(bell, st("bell", &[]));
    s.set_and_update(note, st("note_block", &[("note", "3")]));
    drain(&mut rx);
    let ring = |s: &mut TestSim| {
        s.eng.actor = Some(me);
        let state = s.bs(bell);
        assert!(s.bell_hit(state, bell, 2, 0.4));
        s.eng.actor = None;
    };
    ring(&mut s);
    let said = drain(&mut rx).iter().any(|e| matches!(&**e, Event::Chat(line) if line.contains("rings the bell!")));
    assert!(said, "the plugin calls everybody");
    ring(&mut s);
    assert_eq!(heard(&mut rx, "block.bell.use"), 0, "not again so soon");
    // Redstone may, and at noon everybody may play a note.
    s.set_and_update([4, -60, 0], st("redstone_block", &[]));
    assert_eq!(heard(&mut rx, "block.bell.use"), 1);
    let play = |s: &mut TestSim, hour: i64| {
        s.set_clock(crate::game::time::OVERWORLD, hour);
        s.set_and_update([4, -60, 3], st("air", &[]));
        s.set_and_update([4, -60, 3], st("redstone_block", &[]));
        s.run(2);
    };
    let played = |rx: &mut _| drain(rx).iter().filter(|e| matches!(&***e, Event::BlockAction { z: 3, .. })).count();
    drain(&mut rx);
    play(&mut s, 6000);
    let noon = played(&mut rx);
    play(&mut s, 18000);
    assert_eq!((noon, played(&mut rx)), (1, 0));
    assert!(crate::game::kind::get_bool(s.bs(note), "powered"), "it has its power all the same");
}

#[test]
fn plugins_hear_of_raids_and_bring_them() {
    let mut s = village("plugin_raid");
    s.plugins.want(Ev::Raid);
    let steps = |s: &mut TestSim| {
        std::mem::take(&mut s.plugins.news)
            .into_iter()
            .filter_map(|n| match n {
                pl::News::Raid(r, step) => Some((r.wave, step)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let at = pl::BlockPos { dimension: OVERWORLD, x: 1, y: -60, z: 1 };
    assert!(s.raids(OVERWORLD).is_empty());
    assert!(s.start_raid(pl::BlockPos { x: 1, z: 1, y: -60, dimension: pl::Dimension::Nether }, 1).is_err());
    assert!(s.start_raid(at, 0).is_err() && s.start_raid(at, 6).is_err());
    let raid = s.start_raid(at, 2).unwrap();
    assert_eq!((raid.wave, raid.omen, raid.state, raid.raiders.len()), (0, 2, RaidState::Ongoing, 0));
    // Five waves on normal, and one for the omen.
    assert_eq!(raid.waves, 6);
    assert_eq!(steps(&mut s), [(0, RaidStep::Starts)]);
    assert!(s.start_raid(at, 1).unwrap_err().contains("goes on"));
    let mut waves = Vec::new();
    for _ in 0..700 {
        step(&mut s, 1);
        waves.extend(steps(&mut s));
        if !waves.is_empty() {
            break;
        }
    }
    assert_eq!(waves, [(1, RaidStep::Wave)]);
    let now = &s.raids(OVERWORLD)[0];
    assert_eq!((now.wave, now.id), (1, raid.id));
    assert!(now.raiders.len() >= 4 && now.raiders.iter().all(|r| s.mobs.list.contains_key(r)), "{now:?}");
    assert!(s.stop_raid(OVERWORLD, raid.id) && !s.stop_raid(OVERWORLD, raid.id));
    assert_eq!(steps(&mut s), [(1, RaidStep::Stopped)]);
    step(&mut s, 1);
    assert!(s.raids(OVERWORLD).is_empty());
    // One that a player's omen brings.
    let (_, _, id) = start_raid(&mut s, 0);
    assert_eq!(s.raids(OVERWORLD)[0].id, id);
}
