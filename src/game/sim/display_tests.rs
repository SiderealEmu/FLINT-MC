//! Display, interaction and marker entities (mob/decor/display.rs, sim/display.rs). Their
//! saved data follows vanilla 26.4.1 value for value (tools/parity/entities/displays.txt);
//! these tests cover what players are told and what their clicks do.

use super::decor_tests::{nbt, step, there};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::mob::decor::display;
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::{id as ty, meta};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A flat world with one player at 8.5 -60 8.5.
fn world(name: &str) -> (TestSim, i32, Rx) {
    let mut t = sim(name);
    let (id, rx) = join(&mut t, [8.5, -60.0, 8.5]);
    (t, id, rx)
}

fn summon(s: &mut Sim, kind: &str, data: &str) -> i32 {
    s.summon_nbt(kind, [10.5, -60.0, 8.5], &nbt(data)).unwrap()
}

/// What players were told since the last look: entities shown, hidden, and the data
/// updates (with which values changed).
struct Told {
    shown: Vec<(i32, u16)>,
    hidden: Vec<i32>,
    data: Vec<(i32, u64)>,
    swings: Vec<i32>,
}

fn told(s: &mut Sim, rx: &mut Rx) -> Told {
    s.track_mobs();
    let mut t = Told { shown: Vec::new(), hidden: Vec::new(), data: Vec::new(), swings: Vec::new() };
    while let Ok(ev) = rx.try_recv() {
        match &*ev {
            Event::MobsShown(list) => t.shown.extend(list.iter().map(|m| (m.id, m.ty))),
            Event::MobsHidden(list) => t.hidden.extend(list),
            Event::MobUpdates(list) => t.data.extend(list.iter().filter_map(|u| match u {
                MobUpdate::Data { id, dirty, .. } => Some((*id, *dirty)),
                _ => None,
            })),
            Event::Cmd(c) => {
                if let CmdEvent::SwingArm { id, .. } = &**c {
                    t.swings.push(*id);
                }
            }
            _ => {}
        }
    }
    t
}

/// What something new looks like comes with it, and not a second time; what changes then is told alone.
#[test]
fn what_is_new_is_described_once() {
    let (mut s, _player, mut rx) = world("display_once");
    let id = summon(&mut s, "item_display", "{item:{id:\"stone\"},view_range:3f,transformation:[2f,0f,0f,0f,0f,2f,0f,0f,0f,0f,2f,0f,0f,0f,0f,1f]}");
    let cow = summon(&mut s, "cow", "{NoAI:1b,Glowing:1b,attributes:[{id:\"scale\",base:2d}]}");
    let t = told(&mut s, &mut rx);
    assert!([id, cow].iter().all(|id| t.shown.iter().any(|(i, _)| i == id)));
    // (Without a value: what only Bedrock is told.)
    assert!(t.data.iter().all(|(_, dirty)| *dirty == 0), "{:?}", t.data);
    let m = s.mobs.list.get_mut(&id).unwrap();
    assert!(m.data.snapshot().set >> meta::DISPLAY_SCALE & 1 == 1, "who comes now is told of all of it");
    m.data.set_float(meta::DISPLAY_VIEW_RANGE, 2.0);
    assert_eq!(told(&mut s, &mut rx).data, [(id, 1 << meta::DISPLAY_VIEW_RANGE)]);
    assert!(told(&mut s, &mut rx).data.is_empty());
}

#[test]
fn an_interaction_remembers_who_hit_and_who_clicked_it() {
    let (mut s, player, _rx) = world("display_clicks");
    let it = summon(&mut s, "interaction", "{}");
    let uuid = s.players[&player].snap.uuid;
    step(&mut s, 3);
    s.attack_mob(player, it);
    let now = s.world.game_time() as i64;
    let c = display::clicks(&s.mobs.list[&it]).unwrap().clone();
    assert_eq!(c.attack, Some((uuid, now)));
    assert_eq!(c.interaction, None);
    assert!(there(&s, it), "a hit does not break it");
    step(&mut s, 2);
    s.interact_mob_at(player, it, 0, [0.0; 3]);
    let c = display::clicks(&s.mobs.list[&it]).unwrap().clone();
    assert_eq!(c.interaction, Some((uuid, now + 2)));
    // `/execute on attacker` and `on target` find the player.
    assert_eq!(s.interaction_player(it, true), Some(player));
    assert_eq!(s.interaction_player(it, false), Some(player));
    let out = s.console_command("execute as @e[type=interaction] on attacker run tag @s add hitter", false);
    assert!(s.ent_tags(player).contains(&"hitter".into()), "{out:?}");
    // Both are saved with the entity.
    let saved = s.ent_nbt(it).unwrap();
    assert_eq!(saved.compound("attack").and_then(|a| a.long("timestamp")), Some(now));
    assert_eq!(saved.compound("interaction").and_then(|a| a.long("timestamp")), Some(now + 2));
}

#[test]
fn a_bedrock_player_is_shown_the_swing_only_when_the_interaction_responds() {
    let (mut s, player, mut rx) = world("display_swing");
    s.players.get_mut(&player).unwrap().snap.edition = Edition::Bedrock;
    let quiet = summon(&mut s, "interaction", "{}");
    let loud = summon(&mut s, "interaction", "{response:1b}");
    told(&mut s, &mut rx);
    s.interact_mob_at(player, quiet, 0, [0.0; 3]);
    assert!(told(&mut s, &mut rx).swings.is_empty());
    s.interact_mob_at(player, loud, 0, [0.0; 3]);
    assert_eq!(told(&mut s, &mut rx).swings, [player]);
    // A Java client swings its own arm: nothing is sent for it.
    s.players.get_mut(&player).unwrap().snap.edition = Edition::Java;
    s.interact_mob_at(player, loud, 0, [0.0; 3]);
    assert!(told(&mut s, &mut rx).swings.is_empty());
}

#[test]
fn merging_data_into_a_display_keeps_it_shown_and_sends_only_what_changed() {
    let (mut s, _player, mut rx) = world("display_merge");
    let d = summon(&mut s, "block_display", "{block_state:\"minecraft:stone\"}");
    let first = told(&mut s, &mut rx);
    assert_eq!(first.shown, [(d, ty::BLOCK_DISPLAY)]);
    // At spawn the client hears only what is not its default: the block.
    let set = s.mobs.list[&d].data.snapshot().set;
    assert_eq!(set >> 8, 1 << (meta::BLOCK_DISPLAY_BLOCK_STATE - 8));
    s.console_command("data merge entity @e[type=block_display,limit=1] {view_range:2f,interpolation_duration:10}", false);
    let after = told(&mut s, &mut rx);
    assert!(after.hidden.is_empty() && after.shown.is_empty(), "the viewers keep the entity they have");
    let changed: u64 = after.data.iter().filter(|(id, _)| *id == d).map(|(_, b)| b).fold(0, |a, b| a | b);
    let expect = 1 << meta::DISPLAY_VIEW_RANGE
        | 1 << meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION
        | 1 << meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS;
    assert_eq!(changed, expect, "view range, duration and the forced interpolation start: {changed:b}");
    assert_eq!(s.mobs.list[&d].data.float(meta::DISPLAY_VIEW_RANGE), 2.0);
    // A number stored where it was already changes nothing, but the glide begins anew.
    for line in ["execute store result entity @e[type=block_display,limit=1] Rotation[0] float 1 run data get entity @e[type=block_display,limit=1] Rotation[0]", "help"] {
        s.console_command(line, false);
        let after = told(&mut s, &mut rx);
        let changed: u64 = after.data.iter().filter(|(id, _)| *id == d).map(|(_, b)| b).fold(0, |a, b| a | b);
        assert_eq!(changed, if line == "help" { 0 } else { 1 << meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS }, "{line}");
    }
}

#[test]
fn a_marker_is_never_sent_to_players() {
    let (mut s, _player, mut rx) = world("display_marker");
    let m = summon(&mut s, "marker", "{data:{a:1}}");
    let i = summon(&mut s, "interaction", "{}");
    let shown = told(&mut s, &mut rx).shown;
    assert!(!shown.iter().any(|(id, _)| *id == m), "{shown:?}");
    assert!(shown.iter().any(|(id, _)| *id == i));
    // It is there for commands all the same.
    assert_eq!(s.ent_nbt(m).unwrap().compound("data").and_then(|d| d.int("a")), Some(1));
}

#[test]
fn an_interaction_has_its_eyes_at_its_feet_until_it_is_resized() {
    let (mut s, _player, _rx) = world("display_eyes");
    let plain = summon(&mut s, "interaction", "{}");
    let tall = summon(&mut s, "interaction", "{width:2f,height:3f}");
    assert_eq!(s.mobs.list[&plain].eye_height(), 0.0);
    assert!((s.mobs.list[&tall].eye_height() - 3.0 * 0.85).abs() < 1e-6);
    // (So has who sits on it its feet.)
    let riders = [plain, tall].map(|on| {
        let pig = s.summon("pig", [0.5, -60.0, 0.5]).unwrap();
        assert!(s.start_riding(pig, on, true));
        s.seat_position(on, pig).unwrap()[1] - s.mobs.list[&on].pos[1]
    });
    assert_eq!(riders, [0.0, 3.0]);
    // Resizing it later measures the eyes too.
    s.console_command("data merge entity @e[type=interaction,limit=1,sort=nearest,nbt={width:1f}] {height:2f}", false);
    assert!((s.mobs.list[&plain].eye_height() - 2.0 * 0.85).abs() < 1e-6);
}

#[test]
fn displays_stay_where_they_are_put() {
    let (mut s, _player, _rx) = world("display_still");
    // In the air, with motion: nothing moves them, and they never age into despawning.
    let d = s.summon_nbt("item_display", [10.5, -50.0, 8.5], &nbt("{Motion:[0.0d,1.0d,0.0d]}")).unwrap();
    step(&mut s, 20);
    let m = &s.mobs.list[&d];
    assert_eq!(m.pos, [10.5, -50.0, 8.5]);
    assert_eq!(m.vel, [0.0, 1.0, 0.0]);
}

#[test]
fn a_text_display_fills_in_its_text_once_when_it_is_made() {
    let (mut s, _player, _rx) = world("display_text");
    s.console_command("scoreboard objectives add t dummy", false);
    s.console_command("scoreboard players set holder t 42", false);
    let d = summon(&mut s, "text_display", "{text:{score:{name:\"holder\",objective:\"t\"},color:\"red\"}}");
    let text = display::text(&s.mobs.list[&d]).cloned().unwrap();
    let c = text.as_compound().unwrap();
    assert_eq!(c.str("text"), Some("42"));
    assert_eq!(c.str("color"), Some("red"));
    // A later change of the score does not change the text.
    s.console_command("scoreboard players set holder t 7", false);
    step(&mut s, 2);
    assert_eq!(display::text(&s.mobs.list[&d]).unwrap().as_compound().unwrap().str("text"), Some("42"));
}

#[test]
fn a_text_that_comes_out_empty_is_the_one_a_display_has_anyway() {
    let told = |s: &Sim, d: i32| s.mobs.list[&d].data.snapshot().set >> meta::TEXT_DISPLAY_TEXT & 1;
    let (mut s, _player, _rx) = world("display_no_text");
    s.console_command("scoreboard objectives add t dummy", false);
    for data in ["{text:{score:{name:\"nobody\",objective:\"t\"}}}", "{text:\"\"}", "{text:{text:\"\"}}", "{}"] {
        let d = summon(&mut s, "text_display", data);
        assert_eq!(told(&s, d), 0, "{data}");
    }
    // One with a style of its own is told, and when it loses it, those who see the display hear of that.
    let d = summon(&mut s, "text_display", "{text:{text:\"\",color:\"red\"}}");
    assert_eq!(told(&s, d), 1);
    step(&mut s, 1);
    s.console_command("data merge entity @e[type=text_display,limit=1,sort=arbitrary,nbt={text:{color:\"red\"}}] {text:\"\"}", false);
    assert_eq!((told(&s, d), s.mobs.list[&d].data.dirty >> meta::TEXT_DISPLAY_TEXT & 1), (0, 1));
}
