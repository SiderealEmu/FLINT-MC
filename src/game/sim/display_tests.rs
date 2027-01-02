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

/// A Java client's displays, by the number it has for each: where, how it is turned, and its data. It lets
/// one take over from another as `conn::shown` does, and keeps which number is whose.
#[derive(Default)]
struct Client {
    bodies: HashMap<i32, Body>,
    whose: HashMap<i32, i32>,
    /// Those that are not drawn and wait for others to take over.
    waiting: HashMap<i32, i32>,
    took_over: usize,
    after_a_wait: usize,
}

struct Body {
    uuid: uuid::Uuid,
    at: [i64; 3],
    turn: [u8; 2],
    vals: Vec<crate::game::mob::data::Value>,
}

/// As clients keep places that they are moved to (`VecDeltaCodec`).
fn steps(at: [f64; 3]) -> [i64; 3] {
    at.map(|v| (v * 4096.0 + 0.5).floor() as i64)
}

impl Client {
    fn hears(&mut self, rx: &mut Rx) {
        while let Ok(ev) = rx.try_recv() {
            match &*ev {
                Event::MobsShown(list) => {
                    for m in list {
                        if self.whose.contains_key(&m.id) {
                            continue;
                        }
                        let waited = m.instead.and_then(|(old, _)| self.waiting.remove(&old));
                        if let Some((old, at)) = m.instead
                            && let Some(body) = waited.or_else(|| self.whose.remove(&old))
                        {
                            let b = self.bodies.get_mut(&body).unwrap();
                            if waited.is_some() {
                                b.vals[meta::DISPLAY_VIEW_RANGE as usize] = m.data.get(meta::DISPLAY_VIEW_RANGE).clone();
                                self.after_a_wait += 1;
                            }
                            assert_eq!(b.at, steps(at), "it is moved from where it is");
                            assert!((0..3).all(|k| (steps(m.pos)[k] - b.at[k]).abs() <= 32767), "a short way");
                            b.at = steps(m.pos);
                            self.whose.insert(m.id, body);
                            self.took_over += 1;
                            continue;
                        }
                        let turn = [m.yaw, m.pitch].map(crate::game::mob::track::pack_degrees);
                        assert!(self.bodies.insert(m.id, Body { uuid: m.uuid, at: steps(m.pos), turn, vals: m.data.vals.iter().cloned().collect() }).is_none(), "two with one number");
                        self.whose.insert(m.id, m.id);
                    }
                }
                Event::MobsWait(list) => {
                    for id in list {
                        if let Some(body) = self.whose.remove(id) {
                            self.waiting.insert(*id, body);
                        }
                    }
                }
                Event::MobsHidden(list) => {
                    for body in list.iter().filter_map(|id| self.whose.remove(id)) {
                        self.bodies.remove(&body).unwrap();
                    }
                }
                Event::MobUpdates(list) => {
                    for u in list.iter() {
                        let Some(b) = self.whose.get(&u.id()).and_then(|b| self.bodies.get_mut(b)) else { continue };
                        match u {
                            MobUpdate::Move { to, pos, rot, sync, yaw, pitch, .. } => {
                                if *pos || *sync {
                                    b.at = steps(*to);
                                }
                                if *rot || *sync {
                                    b.turn = [*yaw, *pitch].map(crate::game::mob::track::pack_degrees);
                                }
                            }
                            MobUpdate::Data { data, dirty, .. } => (0..b.vals.len()).filter(|i| dirty >> i & 1 != 0).for_each(|i| b.vals[i] = data.get(i as u8).clone()),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// Displays come and go by the dozen, move, change, get on things and into teams: a client to which some are
/// old ones put elsewhere draws just what there is, each where it is.
#[test]
fn displays_that_take_over_look_like_new_ones() {
    let (mut s, player, rx) = world("display_stand_in");
    // (Who sees only some of them.)
    let (other, rx2) = join(&mut s, [190.5, -60.0, 8.5]);
    s.console_command("team add smoke", false);
    let mut clients = [(player, rx, Client::default()), (other, rx2, Client::default())];
    let mut rng = fastrand::Rng::with_seed(28);
    let looks = [
        "{item:{id:stone}}",
        "{item:{id:stone},Rotation:[90f,0f]}",
        "{item:{id:dirt},transformation:{left_rotation:[0f,1f,0f,0f],right_rotation:[0f,0f,0f,1f],translation:[0f,0f,0f],scale:[3f,3f,3f]}}",
        "{item:{id:stone},interpolation_duration:4}",
        "{item:{id:stone},teleport_duration:2}",
    ];
    let mut live: Vec<i32> = Vec::new();
    let mut apart = 0;
    for tick in 0..400 {
        for _ in 0..rng.usize(0..14) {
            if !live.is_empty() {
                let id = live.swap_remove(rng.usize(..live.len()));
                // (Changed in the tick it goes: nobody heard.)
                if rng.u8(..8) == 0 {
                    s.mobs.list.get_mut(&id).unwrap().data.set_float(meta::DISPLAY_VIEW_RANGE, 5.0);
                }
                s.mobs.list.get_mut(&id).unwrap().removed = true;
            }
        }
        for _ in 0..rng.usize(0..15) {
            let at = [rng.f64() * 90.0 - 10.0, -60.0 + rng.f64() * 4.0, rng.f64() * 14.0];
            let kind = if rng.u8(..6) == 0 { ("block_display", "{block_state:{Name:stone}}") } else { ("item_display", looks[rng.usize(..looks.len())]) };
            live.push(s.summon_nbt(kind.0, at, &nbt(kind.1)).unwrap());
        }
        for &id in &live {
            let m = s.mobs.list.get_mut(&id).unwrap();
            match rng.u8(..40) {
                0 => m.pos[0] += rng.f64() * 12.0,
                1 => m.yaw = rng.f32() * 360.0,
                2 => m.data.set_float(meta::DISPLAY_VIEW_RANGE, 1.0 + rng.u8(..2) as f32),
                _ => {}
            }
        }
        if live.len() > 3 && tick % 9 == 0 {
            let (a, b) = (live[0], live[1]);
            match tick % 27 {
                0 => _ = s.start_riding(a, b, true),
                9 => {
                    let name = s.mobs.list[&a].uuid.to_string();
                    s.join_team(&name, "smoke");
                }
                _ => _ = s.start_riding(player, b, true),
            }
        }
        s.track_mobs();
        for (p, rx, c) in &mut clients {
            c.hears(rx);
            let seen = &s.mobs.seen[p];
            let has: std::collections::BTreeSet<i32> = c.whose.keys().copied().collect();
            assert!(has.iter().eq(seen.iter()), "tick {tick}: {has:?} {seen:?}");
            assert_eq!(c.bodies.len(), seen.len() + c.waiting.len(), "nobody stays behind");
            for id in seen {
                let (m, b) = (&s.mobs.list[id], &c.bodies[&c.whose[id]]);
                // (Clients find out by themselves where a rider is.)
                if m.vehicle.is_none() {
                    assert_eq!(b.at, steps(m.tracker.base), "tick {tick}: {id}");
                }
                assert_eq!(b.turn, [m.tracker.yaw, m.tracker.pitch]);
                let now = m.data.snapshot();
                assert!(b.vals.iter().zip(now.vals.iter()).all(|(a, b)| a.same(b)), "tick {tick}: {id} looks like something else");
                // Whoever is known by more than its looks has its own number.
                if m.vehicle.is_some() || !m.passengers.is_empty() || m.team.is_some() {
                    assert_eq!((c.whose[id], b.uuid), (*id, m.uuid));
                    apart += 1;
                }
            }
        }
    }
    assert!(s.mobs.seen[&other].len() < s.mobs.seen[&player].len());
    let n = clients.iter().map(|c| [c.2.took_over - c.2.after_a_wait, c.2.after_a_wait]).collect::<Vec<_>>();
    assert!(n.iter().flatten().all(|&n| n > 50) && apart > 50, "{n:?} took over at once and after a wait, {apart} by themselves");
}

/// Who comes where another just went has the other's place on the client, and where somebody sits down on it, its
/// own again before that is told.
#[test]
fn one_to_sit_on_is_itself_again() {
    let (mut s, player, mut rx) = world("display_itself");
    let mut c = Client::default();
    let old = summon(&mut s, "item_display", "{item:{id:stone}}");
    step(&mut s, 2);
    c.hears(&mut rx);
    s.mobs.list.get_mut(&old).unwrap().removed = true;
    let new = summon(&mut s, "item_display", "{item:{id:stone}}");
    s.track_mobs();
    c.hears(&mut rx);
    assert_eq!(c.whose, HashMap::from([(new, old)]));
    s.start_riding(player, new, true);
    let mut itself = false;
    while let Ok(ev) = rx.try_recv() {
        match &*ev {
            Event::MobsShown(l) => itself |= l.iter().any(|m| m.id == new && m.instead.is_none()),
            Event::Riders { vehicle, .. } => assert!(itself || *vehicle != new, "it is told who sits there before it is itself"),
            _ => {}
        }
    }
    assert!(itself && !s.mobs.list[&new].tracker.stands_in);
}
