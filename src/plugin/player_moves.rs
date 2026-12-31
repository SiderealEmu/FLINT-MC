//! Animations of plugins for the bodies of players (`content.player-animations` in the plugin
//! API): files as Blockbench exports them, with the bones of the game's player.
//!
//! - **Bedrock**: an animation of the resource pack that `AnimateEntity` plays. The game's own
//!   animations have moved the bones by then, so every number is written as the way there from
//!   where they are (`x - this`), and fades in and out. The arm a player sees through their own
//!   eyes is a bone of the same body, so nothing of it is played to them there.
//! - **Java**: the companion mod is sent the animations as a player joins (`flint:animations`)
//!   and which one plays (`flint:animate`), and moves the bones itself. Without it the body
//!   makes one of the movements every game knows (`plain-move`).

use super::formula::Facts;
use super::shapes::{self, Animation, Bone, Channels, End, Key};
use super::{PlainMove, PlayerAnimations};
use crate::game::command_out::CmdEvent;
use crate::game::mob::ride;
use crate::net::buf::Put;
use serde_json::json;
use std::collections::BTreeMap;
use std::fmt::Write;

/// All plugins' together.
const MAX_MOVES: usize = 1024;
const MAX_PAYLOAD: usize = 1 << 20;
/// The longest one, in seconds.
const MAX_LENGTH: f32 = 60.0;
/// The bones, in the order of their numbers on the wire.
const BONES: [&str; 8] = ["root", "waist", "head", "rightArm", "leftArm", "rightLeg", "leftLeg", "view"];
const HEAD: u16 = 2;
/// The one Bedrock has not.
const VIEW: u16 = 7;
/// Where each of them turns, on which other one it is, and after them the points things are held at: what an animation gives
/// off comes from there. The way the game draws a person, they are a little smaller than their file.
const BODY: [(&str, Option<u16>, [f32; 3]); 10] = [
    ("root", None, [0.0, 0.0, 0.0]),
    ("waist", Some(0), [0.0, 12.0, 0.0]),
    ("head", Some(1), [0.0, 24.0, 0.0]),
    ("rightArm", Some(1), [-5.0, 22.0, 0.0]),
    ("leftArm", Some(1), [5.0, 22.0, 0.0]),
    ("rightLeg", Some(0), [-1.9, 12.0, 0.0]),
    ("leftLeg", Some(0), [1.9, 12.0, 0.0]),
    ("view", Some(0), [0.0, 24.0, 0.0]),
    ("rightItem", Some(3), [-6.0, 12.0, -2.0]),
    ("leftItem", Some(4), [6.0, 12.0, -2.0]),
];
const DRAWN: f64 = 0.9375 / 16.0;
/// Seconds an animation takes to take the body over, and to give it back before its end.
const FADE_IN: f32 = 0.08;
const FADE_OUT: f32 = 0.15;
pub const CHANNEL: &str = "flint:animations";
const PLAY_CHANNEL: &str = "flint:animate";
/// The channel the companion mod answers on that it plays them, with the version it read.
const ANSWER_CHANNEL: &str = "flint:animated";
const VERSION: i32 = 1;
/// The Bedrock animation that leaves everything alone, which ends another one.
const REST: &str = "animation.flint.player.rest";

/// The one for who stands still on something that takes them along. Bedrock's game moves the limbs by how far
/// somebody gets, so this takes away what its own walking (`animation.player.move.arms` and `.legs`) gave
/// them, and nothing else: they still hold things, look round and swing. (Half of it is left of an arm that
/// holds something, by `animation.player.holding`.)
pub const ABOARD: &str = "animation.flint.player.aboard";

fn aboard() -> serde_json::Value {
    let turn = |x: &str| json!({ "rotation": [x, 0.0, 0.0] });
    json!({
        "loop": true,
        "blend_weight": "(variable.is_first_person ?? 0) ? 0 : 1",
        "bones": {
            "leftLeg": turn("(variable.tcos0 ?? 0) * 1.4"),
            "rightLeg": turn("(variable.tcos0 ?? 0) * -1.4"),
            "leftArm": turn("(variable.tcos0 ?? 0) * ((variable.is_holding_left ?? 0) ? -0.5 : -1)"),
            "rightArm": turn("(variable.tcos0 ?? 0) * ((variable.is_holding_right ?? 0) ? 0.5 : 1)"),
        }
    })
}

/// One animation, by its id (`blades:slash`).
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub id: String,
    animation: Animation,
    instead: Option<PlainMove>,
}

/// One that a player's body plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playing {
    /// Which of all.
    pub play: usize,
    /// The tick it is over. None: when a plugin says so.
    pub until: Option<u64>,
    /// For how many ticks players have been told of what it gives off.
    pub told: u32,
}

impl Move {
    /// How long it goes on, in ticks. None: until it is stopped.
    pub fn ticks(&self) -> Option<u32> {
        (self.animation.end == End::Over).then(|| self.length_ticks())
    }

    /// How long it takes once.
    pub fn length_ticks(&self) -> u32 {
        (self.animation.length * 20.0).ceil().max(1.0) as u32
    }

    pub fn instead(&self) -> Option<PlainMove> {
        self.instead
    }

    /// What is wrong with what it gives off (`shapes::Shape::wrong_cues`).
    pub fn wrong_cues(&self, theirs: impl Fn(&str, bool) -> bool) -> Vec<String> {
        self.animation.wrong_cues(self.plugin(), theirs)
    }

    fn plugin(&self) -> &str {
        self.id.split(':').next().unwrap_or("")
    }

    /// What it gives off in the tick after it went on for so many, for one who stands there with their body turned to `yaw`
    /// and is this much larger than others: what players are told, where, and how far away it is seen or heard.
    pub fn given_off(&self, ticks: u32, feet: [f64; 3], yaw: f32, size: f64, mut seed: impl FnMut() -> i64) -> Vec<(CmdEvent, [f64; 3], f64)> {
        let time = |ticks: u32| ticks as f64 / 20.0;
        let cues: Vec<_> = self.animation.due(time(ticks), time(ticks + 1)).collect();
        if cues.is_empty() {
            return Vec::new();
        }
        let bones = BODY.map(|(name, parent, pivot)| Bone::bare(name, parent, pivot));
        let now = time(ticks) as f32;
        let (facts, mut stand) = (Facts { life_time: now, ..Default::default() }, Vec::new());
        shapes::stand(&bones, None, std::iter::once((&self.animation, now)), &facts, 0.0, &mut stand);
        let one = |c: &super::cues::Cue| {
            let away = c.spot.map_or([0.0; 3], |spot| ride::rotate(shapes::point(&bones, &stand, spot).map(|v| v as f64 * DRAWN * size), yaw));
            let at = [0, 1, 2].map(|i| feet[i] + away[i]);
            let (event, range) = c.event(self.plugin(), facts, at, super::sounds::category(super::SoundCategory::Player), seed())?;
            Some((event, at, range))
        };
        cues.into_iter().filter_map(one).collect()
    }

    /// What Bedrock's pack calls it.
    pub fn bedrock_name(&self) -> String {
        format!("animation.flint.player.{}", self.id.replace(':', "."))
    }
}

/// What a Bedrock client plays to be done with one.
pub fn bedrock_rest() -> &'static str {
    REST
}

/// The animations with nothing wrong, by id.
pub fn check(declared: Vec<(String, PlayerAnimations)>) -> Vec<Move> {
    let mut out: BTreeMap<String, Move> = BTreeMap::new();
    for (plugin, d) in declared {
        let list = match shapes::animations(&d.file, &BONES) {
            Ok(list) => list,
            Err(why) => {
                log::error!("plugin {plugin}: its animations for players are left out: {}", why.strip_prefix("its animations ").unwrap_or(&why));
                continue;
            }
        };
        for (name, _) in &d.instead {
            if !list.iter().any(|a| a.name == *name) {
                log::warn!("plugin {plugin}: it says what is seen instead of the animation \"{name}\", which is not in the file");
            }
        }
        for a in list {
            let id = format!("{plugin}:{}", a.name);
            // (The companion mod wants numbers, and so does the way there from where the bones are.)
            let name = a.name.clone();
            let numbers = if a.length > MAX_LENGTH { Ok(a) } else { a.plain() };
            let a = match numbers.and_then(|mut a| settle(&mut a).map(|()| a)) {
                Ok(a) => a,
                Err(why) => {
                    log::error!("plugin {plugin}: the animation \"{name}\" for players is left out: it {why}");
                    continue;
                }
            };
            let why = if !a.name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
                Some("its name must be of small letters, digits and _".to_string())
            } else if out.contains_key(&id) {
                Some("there is one of that name already".into())
            } else if out.len() >= MAX_MOVES {
                Some(format!("the server holds at most {MAX_MOVES}"))
            } else if a.length > MAX_LENGTH {
                Some(format!("it must take no more than {MAX_LENGTH} seconds"))
            } else {
                None
            };
            match why {
                Some(why) => log::error!("plugin {plugin}: the animation \"{}\" for players is left out: {why}", a.name),
                None => {
                    let instead = d.instead.iter().find(|(n, _)| *n == a.name).map(|(_, m)| *m);
                    out.insert(id.clone(), Move { id, animation: a, instead });
                }
            }
        }
    }
    out.into_values().collect()
}

/// Find the points that it gives something off at.
fn settle(a: &mut Animation) -> Result<(), String> {
    for c in &mut a.cues {
        let Some(on) = &c.on else { continue };
        let at = BODY.iter().position(|b| b.0.eq_ignore_ascii_case(on)).ok_or_else(|| {
            let all: Vec<_> = BODY.iter().map(|b| b.0).collect();
            format!("gives something off at \"{on}\", which players do not have: there are {}", all.join(", "))
        })?;
        c.spot = Some((at as u16, BODY[at].2));
    }
    Ok(())
}

/// A number as Bedrock's expressions have it.
fn num(v: f32) -> String {
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// One channel for Bedrock. `over`: from where the bone is by then, not on top of it.
fn bedrock_channel(name: &str, keys: &[Key], over: bool) -> Option<String> {
    if keys.is_empty() {
        return None;
    }
    let list =
        |v: [f32; 3]| if over { json!(v.map(|v| format!("{} - this", num(v)))) } else { json!(v.map(|v| num(v).parse::<f64>().unwrap_or(0.0))) }.to_string();
    let mut out = format!("\"{name}\":{{");
    for (i, k) in keys.iter().enumerate() {
        let comma = if i == 0 { "" } else { "," };
        let [before, after] = k.plain();
        let curve = if k.smooth { ",\"lerp_mode\":\"catmullrom\"" } else { "" };
        let _ =
            write!(out, "{comma}\"{}\":{{\"pre\":{},\"post\":{}{curve}}}", num(k.at) + if k.at.fract() == 0.0 { ".0" } else { "" }, list(before), list(after));
    }
    out.push('}');
    Some(out)
}

/// The file with all of them in Bedrock's pack. (Written by hand: the moments must stay in
/// order.)
pub fn bedrock_files(moves: &[Move], files: &mut Vec<(String, Vec<u8>)>) {
    let aboard = aboard();
    let mut out =
        format!("{{\"format_version\":\"1.8.0\",\"animations\":{{\"{REST}\":{{\"loop\":false,\"animation_length\":0.05}},\"{ABOARD}\":{aboard}");
    for m in moves {
        let a = &m.animation;
        let length = a.length.max(0.05);
        let end = match a.end {
            End::Over => "false",
            End::Stays => "\"hold_on_last_frame\"",
            End::Again => "true",
        };
        // (One that begins again would fade in again.)
        let mut weight = String::from("(variable.is_first_person ?? 0) ? 0 : 1");
        if a.end != End::Again {
            let _ = write!(weight, " * math.clamp(q.anim_time / {}, 0, 1)", num(FADE_IN));
        }
        if a.end == End::Over {
            let _ = write!(weight, " * math.clamp(({} - q.anim_time) / {}, 0, 1)", num(length), num(FADE_OUT));
        }
        let weight = weight.replacen("0 : 1", "0 : (1", 1) + ")";
        let _ = write!(out, ",\"{}\":{{\"loop\":{end},\"animation_length\":{:?},\"blend_weight\":{},\"bones\":{{", m.bedrock_name(), length, json!(weight));
        let bones: Vec<String> = a
            .bones
            .iter()
            .filter(|(bone, _)| *bone != VIEW)
            .map(|(bone, c)| {
                let parts = [bedrock_channel("position", &c.place, true), bedrock_channel("rotation", &c.turn, *bone != HEAD)];
                format!("\"{}\":{{{}}}", BONES[*bone as usize], parts.into_iter().flatten().collect::<Vec<_>>().join(","))
            })
            .collect();
        out.push_str(&bones.join(","));
        out.push_str("}}");
    }
    out.push_str("}}");
    files.push(("animations/flint_player.animation.json".into(), out.into_bytes()));
}

fn put_keys(b: &mut Vec<u8>, keys: &[Key]) {
    b.var(keys.len() as i32);
    for k in keys {
        b.f32_be(k.at);
        for v in k.plain().into_iter().flatten() {
            b.f32_be(v);
        }
        b.bool(k.smooth);
    }
}

/// The body of the configuration custom payload with all of them: the version, how many there
/// are, and of each its length in seconds, its end (0 over, 1 stays, 2 again), and its bones
/// with the moments of their turn (degrees) and place (sixteenths of a block). None when no
/// plugin has any.
pub fn payload(moves: &[Move]) -> Option<Vec<u8>> {
    if moves.is_empty() {
        return None;
    }
    let mut b = Vec::new();
    b.str(CHANNEL);
    b.var(VERSION);
    b.var(moves.len() as i32);
    for m in moves {
        let a = &m.animation;
        b.f32_be(a.length.max(0.05));
        b.u8(match a.end {
            End::Over => 0,
            End::Stays => 1,
            End::Again => 2,
        });
        b.var(a.bones.len() as i32);
        for (bone, Channels { turn, place, .. }) in &a.bones {
            b.u8(*bone as u8);
            put_keys(&mut b, turn);
            put_keys(&mut b, place);
        }
    }
    if b.len() > MAX_PAYLOAD {
        log::error!(
            "plugins: the animations for players are too much for Java's companion mod together ({} KiB of {}): it plays none",
            b.len() >> 10,
            MAX_PAYLOAD >> 10
        );
        return None;
    }
    Some(b)
}

/// The custom payload by which the companion mod begins one on player `id`, or ends it.
pub fn play_payload(id: i32, play: Option<usize>) -> Vec<u8> {
    let mut b = Vec::new();
    b.str(PLAY_CHANNEL);
    b.var(id);
    b.var(play.map_or(-1, |i| i as i32));
    b
}

/// The payload that says there are none any more.
pub fn no_moves() -> Vec<u8> {
    let mut b = Vec::new();
    b.str(CHANNEL);
    b.var(VERSION);
    b.var(0);
    b
}

/// Whether a custom payload is the companion mod's answer that it plays them.
pub fn answers(data: &[u8]) -> bool {
    let mut r = crate::net::buf::Reader::new(data);
    matches!((r.str(64), r.var()), (Ok(ANSWER_CHANNEL), Ok(VERSION)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{ "format_version": "1.8.0", "animations": {
        "animation.player.slash": { "animation_length": 0.5, "bones": {
            "rightArm": { "rotation": { "0.0": [0, 0, 0], "0.25": { "post": [-90, 10.5, 0], "lerp_mode": "catmullrom" } }, "position": [0, 1, 0] },
            "head": { "rotation": [5, 0, 0] },
            "view": { "rotation": [0, 0, 30] } } },
        "animation.player.guard": { "loop": true, "animation_length": 1, "bones": { "waist": { "rotation": [0, 20, 0] } } },
        "animation.player.Bad": { "bones": {} }
    } }"#;

    fn moves() -> Vec<Move> {
        check(vec![("blades".into(), PlayerAnimations { file: FILE.into(), instead: vec![("slash".into(), PlainMove::Whack)] })])
    }

    #[test]
    fn a_file_is_read_and_goes_to_both_editions() {
        let moves = moves();
        assert_eq!(
            moves.iter().map(|m| (m.id.as_str(), m.ticks(), m.instead())).collect::<Vec<_>>(),
            [("blades:guard", None, None), ("blades:slash", Some(10), Some(PlainMove::Whack))]
        );
        let mut files = Vec::new();
        bedrock_files(&moves, &mut files);
        let v: serde_json::Value = serde_json::from_slice(&files[0].1).unwrap();
        let aboard = &v["animations"][ABOARD];
        assert_eq!((&aboard["loop"], &aboard["bones"]["leftLeg"]["rotation"][0]), (&json!(true), &json!("(variable.tcos0 ?? 0) * 1.4")));
        let mut without = Vec::new();
        bedrock_files(&[], &mut without);
        let v0: serde_json::Value = serde_json::from_slice(&without[0].1).unwrap();
        assert!(v0["animations"][REST].is_object() && v0["animations"][ABOARD] == *aboard, "ships need no plugin with animations");
        let slash = &v["animations"]["animation.flint.player.blades.slash"];
        assert_eq!(slash["bones"]["rightArm"]["rotation"]["0.25"]["post"], json!(["-90 - this", "10.5 - this", "0 - this"]));
        assert_eq!(slash["bones"]["head"]["rotation"]["0.0"]["post"], json!([5.0, 0.0, 0.0]), "the head still looks");
        assert!(slash["bones"].get("view").is_none());
        assert_eq!(
            slash["blend_weight"],
            "(variable.is_first_person ?? 0) ? 0 : (1 * math.clamp(q.anim_time / 0.08, 0, 1) * math.clamp((0.5 - q.anim_time) / 0.15, 0, 1))"
        );
        assert_eq!(v["animations"]["animation.flint.player.blades.guard"]["blend_weight"], "(variable.is_first_person ?? 0) ? 0 : (1)");
        let sent = payload(&moves).unwrap();
        let mut r = crate::net::buf::Reader::new(&sent);
        assert_eq!((r.str(64).unwrap(), r.var().unwrap(), r.var().unwrap()), (CHANNEL, 1, 2));
        assert_eq!((r.f32_be().unwrap(), r.u8().unwrap(), r.var().unwrap(), r.u8().unwrap()), (1.0, 2, 1, 1));
        assert!(payload(&[]).is_none());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_out() {
        let of = |file: &str| check(vec![("blades".into(), PlayerAnimations { file: file.into(), instead: vec![] })]).len();
        assert_eq!(of("no"), 0);
        assert_eq!(of(r#"{"animations":{"a":{"bones":{"tail":{"rotation":[0,0,0]}}}}}"#), 0, "a player has no such bone");
        let nods = |formula: &str| of(&format!(r#"{{"animations":{{"a":{{"animation_length":1,"bones":{{"head":{{"rotation":["{formula}",0,0]}}}}}}}}}}"#));
        assert_eq!(["q.anim_time * 20", "q.health", "q.no_such"].map(nods), [1, 0, 0], "formulas can go by the time alone");
        assert_eq!(of(r#"{"animations":{"a":{"bones":{"head":{"rotation":[0,0,0]}}}}}"#), 1);
    }

    #[test]
    fn the_mod_answers() {
        let mut b = Vec::new();
        b.str(ANSWER_CHANNEL);
        b.var(VERSION);
        assert!(answers(&b));
        assert!(!answers(&b[..b.len() - 1]) && !answers(b""));
    }
}
