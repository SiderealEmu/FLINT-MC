//! Mobs at rest (`at_rest.rs`): random courses of a place full of decoration go the same way
//! whether those with nothing to do are left out or not.

use super::decor_tests::{nbt, step};
use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::mob::{Mob, MobType, decor};

const GROUND: i32 = -60;

/// All there is to know of one, but for what a mob that does not live never uses.
fn all_of(m: &Mob) -> String {
    let t = &m.tracker;
    let told = (t.ticks, t.teleport_delay, t.base, t.vel, [t.yaw, t.pitch, t.head], t.force, t.started);
    let kind = decor::hang(m).map(|h| (h.pos, h.since_check, h.indexed));
    let on = (m.vehicle, &m.passengers, m.removed, m.on_ground, m.data.dirty);
    let lives = m.t.has(MobType::LIVING).then(|| {
        let felt = (m.fire_ticks, m.air, m.frozen_ticks, m.water.height, m.fall_distance, m.support, m.extinguish_cooldown);
        format!("{} {felt:?} {:?} {:?} {:?}", m.health, &t.steps, &t.felt, &m.effects)
    });
    format!("{} {} {:?} {:?} {:?} {} {told:?} {kind:?} {on:?} {lives:?}", m.id, m.t.name, m.pos, m.vel, [m.yaw, m.pitch, m.head_yaw], m.age)
}

/// Without the ids drawn by chance.
fn plain(of: String) -> String {
    let mut parts = of.split("uuid: ");
    let first = parts.next().unwrap_or_default().to_string();
    parts.fold(first, |s, p| s + "uuid: " + p.get(36..).unwrap_or(""))
}

/// Where two lines part ways.
fn differ<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    let at = a.bytes().zip(b.bytes()).position(|(a, b)| a != b).unwrap_or(a.len().min(b.len()));
    let part = |s: &'a str| s.get(at.saturating_sub(150)..(at + 150).min(s.len())).unwrap_or(s);
    (part(a), part(b))
}

/// A course: what came to be known of the mobs, and what the players were told. How many turns
/// were left out. `stands`: of a place full of armor stands.
fn course(seed: u64, never: bool, stands: bool) -> (Vec<String>, usize) {
    let mut t = sim(if never { "rest-never" } else { "rest" });
    let s = &mut *t;
    s.rules.set("spawn_mobs", 0);
    s.rules.set("fire_damage", 0);
    s.mobs.list.rest.never = never;
    fastrand::seed(seed);
    let mut rng = fastrand::Rng::with_seed(seed);
    let r = &mut rng;
    let (java, mut heard) = join(s, [8.5, GROUND as f64, 8.5]);
    let (bedrock, mut heard_too) = join(s, [4.5, GROUND as f64, 12.5]);
    let profile = BedrockProfile { xuid: String::new(), skin: crate::bedrock::skin::SkinData::new(&[]), platform: 1, device_id: String::new(), sub: 0 };
    let snap = &mut s.players.get_mut(&bedrock).unwrap().snap;
    (snap.edition, snap.bedrock) = (Edition::Bedrock, Some(Arc::new(profile)));
    // A wall to hang things on, and what may be moved by a piston.
    for x in 0..30 {
        for y in GROUND..GROUND + 3 {
            s.set_block_flags([x, y, 6], st(if r.u8(..6) == 0 { "oak_planks" } else { "stone" }, &[]), 2 | 16);
        }
    }
    let mut lines = Vec::new();
    let (mut left_out, mut worked) = (0, 0);
    let mut came = 0;
    let mut come = |s: &mut Sim, r: &mut fastrand::Rng| {
        came += 1;
        let at = [r.i32(0..30) as f64 + 0.5, (GROUND + r.i32(0..3)) as f64, r.i32(0..20) as f64 + 0.5];
        let kinds: &[&str] = if stands { &["armor_stand"; 14] } else { &["item_frame", "glow_item_frame", "item_frame", "painting", "text_display", "block_display", "item_display", "interaction", "marker", "leash_knot", "pig", "minecart", "armor_stand"] };
        let kind = match r.usize(..16) {
            0 if stands => "minecart",
            1 if stands => "pig",
            n => kinds[(n + 16 * r.usize(..16)) % kinds.len()],
        };
        let (hang, data) = match kind {
            "item_frame" | "glow_item_frame" => (true, format!("{{Facing:{}b,Fixed:{}b,Item:{{id:\"minecraft:stick\",count:1}}}}", if r.u8(..8) == 0 { r.u8(..6) } else { 3 }, (r.u8(..5) == 0) as u8)),
            "painting" => (true, "{facing:0b,variant:\"minecraft:kebab\"}".into()),
            "text_display" => (false, "{text:\"a\"}".into()),
            "block_display" => (false, "{block_state:{Name:\"minecraft:stone\"},teleport_duration:3}".into()),
            "armor_stand" if stands => {
                let more = ["", "Marker:1b,", "NoGravity:1b,Invisible:1b,", "Small:1b,", "equipment:{head:{id:\"iron_helmet\"},feet:{id:\"iron_boots\"}},", "Pose:{Head:[10f,0f,0f]},CustomName:\"a\",CustomNameVisible:1b,", "Fire:60s,", "NoAI:1b,"];
                (false, format!("{{{}Tags:[\"a\"]}}", more[r.usize(..more.len())]))
            }
            "minecart" if stands => (false, format!("{{Motion:[{}d,0d,{}d]}}", r.f64() - 0.5, r.f64() - 0.5)),
            _ => (false, "{Tags:[\"a\"]}".into()),
        };
        let at = if hang { [at[0].floor(), at[1], 7.0] } else { at };
        let data = format!("{{UUID:[I;7,7,7,{came}],{}", &data[1..]);
        s.summon_nbt(kind, at, &nbt(&data));
    };
    for _ in 0..50 {
        come(s, r);
    }
    // (As plugins have it: only these see it, or everybody.)
    let for_some = |s: &mut Sim, r: &mut fastrand::Rng, id: i32| {
        let [a, b] = [java, bedrock].map(|p| s.players[&p].snap.uuid.to_string());
        let who = [None, Some(vec![]), Some(vec![a.clone()]), Some(vec![b.clone()]), Some(vec![a, b])][r.usize(..5)].clone();
        s.plug_set_seen_by(id, who).unwrap();
    };
    for id in s.mobs.list.keys().copied().collect::<Vec<i32>>() {
        if r.u8(..3) == 0 {
            for_some(s, r, id);
        }
    }
    for tick in 0..420 {
        fastrand::seed(seed * 1000 + tick);
        lines.push(format!("tick {tick}"));
        // (In calm stretches only what is due by itself happens.)
        if tick % 140 < 60 && r.u8(..4) == 0 {
            let ids: Vec<i32> = s.mobs.list.keys().copied().collect();
            let id = ids[r.usize(..ids.len())];
            let other = ids[r.usize(..ids.len())];
            let (it, that) = (s.mobs.list[&id].uuid, s.mobs.list[&other].uuid);
            // (Where one stands, or just under or over it.)
            let p = s.mobs.list[&id].pos.map(|v| v.floor() as i32);
            let at = format!("{} {} {}", p[0], p[1] + r.i32(-1..2), p[2]);
            let what = match r.u8(..if stands { 40 } else { 24 }) {
                24..30 => {
                    let blocks = ["air", "water", "fire", "cactus", "magma_block", "sand", "stone", "cobweb", "stone_slab", "shulker_box", "powder_snow", "redstone_ore", "lava", "slime_block", "oak_fence", "stone_pressure_plate", "sculk_sensor", "ladder"];
                    format!("setblock {at} {}", blocks[r.usize(..blocks.len())])
                }
                30 => format!("effect give {it} {} 3", ["levitation", "invisibility", "fire_resistance", "slow_falling"][r.usize(..4)]),
                31 => format!("data merge entity {it} {{NoGravity:{}b}}", r.u8(..2)),
                32 => format!("data merge entity {it} {{Small:{0}b,Marker:{1}b}}", r.u8(..2), r.u8(..2)),
                33 => format!("item replace entity {it} armor.head with {}", ["diamond_helmet", "air"][r.usize(..2)]),
                34 => format!("damage {it} 1 minecraft:{}", ["in_fire", "on_fire", "explosion"][r.usize(..3)]),
                35 => format!("summon minecart {} {} {} {{UUID:[I;7,7,8,{tick}]}}", p[0] as f64 + r.f64() * 3.0 - 1.0, p[1], p[2] as f64 + r.f64() * 3.0 - 1.0),
                36 => format!("attribute {it} {} base set {}", ["gravity", "scale", "max_health"][r.usize(..3)], ["0.05", "0.5", "2"][r.usize(..3)]),
                37 => format!("setblock {at} redstone_block\nsetblock {} {} {} sticky_piston[facing=up]", p[0], p[1] - 2, p[2]),
                38 => format!("waypoint modify {it} color red"),
                39 => format!("summon falling_block {} {} {} {{UUID:[I;7,7,9,{tick}],BlockState:{{Name:\"sand\"}},Time:1}}", p[0] as f64 + 0.5, p[1] + 3, p[2] as f64 + 0.5),
                0 => format!("data merge entity {it} {{Glowing:1b}}"),
                1 => format!("data merge entity {it} {{ItemRotation:{}b,text:\"{tick}\",interpolation_duration:5}}", r.u8(..8)),
                2 => format!("data merge entity {it} {{Facing:{}b}}", r.u8(..6)),
                3 => format!("data merge entity {it} {{Motion:[0.1d,0.0d,0.0d]}}"),
                4 => format!("tp {it} {} {GROUND} {}", r.i32(0..30), r.i32(0..20)),
                5 => format!("rotate {it} {} {}", r.i32(0..360), r.i32(-90..90)),
                6 => format!("kill {it}"),
                7 => format!("ride {it} mount {that}"),
                8 => format!("ride {it} dismount"),
                9 => format!("tag {it} add t{tick}"),
                10 => format!("damage {it} 1 minecraft:generic"),
                11 => format!("damage {it} 1 minecraft:arrow by {that}"),
                12 => format!("data merge entity {it} {{Invulnerable:1b,Fixed:0b,PortalCooldown:9}}"),
                13 => format!("fill {0} {GROUND} 6 {0} {1} 6 {2}", r.i32(0..30), GROUND + 2, ["air", "stone", "water"][r.usize(..3)]),
                14 => format!("setblock {} {GROUND} 7 {}", r.i32(0..30), ["stone", "air", "water", "tnt"][r.usize(..4)]),
                15 => format!("summon tnt {} {GROUND} 8 {{fuse:2}}", r.i32(0..30)),
                16 => format!("tp @a[limit=1] {} {GROUND} {}", r.i32(-30..60), r.i32(-20..40)),
                17 => format!("data modify entity {it} view_range set value 0.5f"),
                18 => format!("data merge entity {it} {{leash:{{UUID:[I;1,2,3,4]}}}}"),
                19 => format!("team add t{tick}\nteam join t{tick} {it}"),
                20 => format!("setblock {0} {GROUND} 10 sticky_piston[facing=north]\nsetblock {0} {GROUND} 9 stone\nsetblock {0} {GROUND} 11 redstone_block", r.i32(0..30)),
                21 => {
                    s.s.simulation_distance = r.i32(0..4);
                    String::new()
                }
                22 => {
                    let m = s.mobs.list.get_mut(&id).unwrap();
                    lines.push(all_of(m));
                    String::new()
                }
                23 if r.bool() => {
                    for_some(s, r, id);
                    String::new()
                }
                _ => {
                    come(s, r);
                    String::new()
                }
            };
            for c in what.lines() {
                let said = s.console_command(c, false).join(" ");
                worked += !["No entity", "Couldn't", "Unknown", "Expected", "Can't", "Invalid", "No block", "Could not", "Incorrect"].iter().any(|no| said.contains(no)) as usize;
                if std::env::var("SAY").is_ok() {
                    println!("{c}: {said}");
                }
                lines.push(format!("{c}: {said}"));
            }
        }
        match r.u8(..12) {
            // Time stands still.
            0 => {
                s.tick += 1;
                s.tick_frozen_entities();
                s.track_mobs();
            }
            _ => step(s, 1),
        }
        s.flush();
        left_out += s.mobs.list.rest.len();
        assert_eq!(s.mobs.list.busy().count(), s.mobs.list.busy_ones());
        for m in s.mobs.list.values() {
            lines.push(format!("{} {:?} {:?} {} {} {:?} {:?}", m.id, m.pos, m.vel, m.yaw, m.removed, m.vehicle, m.passengers));
        }
        for (who, heard) in [(java, &mut heard), (bedrock, &mut heard_too)] {
            while let Ok(ev) = heard.try_recv() {
                lines.push(plain(format!("{who}: {ev:?}")));
            }
        }
    }
    assert!(worked > 15, "seed {seed}: only {worked} commands did something");
    lines.push("tick last".into());
    lines.extend(s.mobs.list.values_mut().map(|m| all_of(m)));
    assert_eq!(s.mobs.list.rest.len(), 0);
    (lines, left_out)
}

/// Whoever is left out misses nothing, and nobody can tell. (`REST=<seed>`: 60 courses from there on.)
fn miss_nothing(stands: bool, least: usize) {
    let mut left_out = 0;
    for seed in std::env::var("REST").map_or(1..7, |s| s.parse::<u64>().map_or(1..7, |n| n..n + 60)) {
        let (a, b) = (course(seed, true, stands), course(seed, std::env::var("AGAIN").is_ok(), stands));
        if let Some(i) = a.0.iter().zip(&b.0).position(|(a, b)| a != b) {
            let tick = a.0[..=i].iter().rposition(|l| l.starts_with("tick")).unwrap();
            let did: Vec<&String> = a.0[tick..=i].iter().filter(|l| l.contains(": ") && !l.starts_with("100")).collect();
            let (one, other) = differ(&a.0[i], &b.0[i]);
            panic!("seed {seed}, {} {did:?}:\n{one}\nagainst\n{other}", a.0[tick]);
        }
        assert_eq!(a.0.len(), b.0.len(), "seed {seed}");
        assert_eq!(a.1, 0);
        left_out += b.1;
    }
    println!("{left_out} turns left out");
    assert!(left_out > least, "hardly any rested: {left_out}");
}

#[test]
fn those_at_rest_miss_nothing() {
    miss_nothing(false, 50_000);
}

/// The same of armor stands, which feel the blocks around them.
#[test]
fn stands_at_rest_miss_nothing() {
    miss_nothing(true, 20_000);
}

/// A cart that rolls through an armor stand is pushed as if the stand had been awake all the time.
#[test]
fn a_cart_meets_a_stand_at_rest() {
    let way = |stand: bool, never: bool| {
        let mut t = sim("rest-cart");
        let s = &mut *t;
        s.rules.set("spawn_mobs", 0);
        s.mobs.list.rest.never = never;
        join(s, [8.5, GROUND as f64, 12.5]);
        s.console_command(&format!("fill 0 {0} 8 24 {0} 8 rail[shape=east_west]", GROUND), false);
        if stand {
            s.summon_nbt("armor_stand", [8.7, GROUND as f64, 8.5], &nbt("{}"));
        }
        step(s, 30);
        assert_eq!(s.mobs.list.rest.len(), (stand && !never) as usize);
        s.summon_nbt("minecart", [2.5, GROUND as f64, 8.5], &nbt("{Motion:[0.4d,0d,0d]}"));
        let mut places = Vec::new();
        for _ in 0..80 {
            step(s, 1);
            places.extend(s.mobs.list.values().map(|m| (m.pos, m.vel)));
        }
        places
    };
    let awake = way(true, true);
    assert_eq!(way(true, false), awake);
    let carts: Vec<_> = awake.iter().filter(|p| p.0[0] != 8.7).copied().collect();
    assert_ne!(way(false, true), carts, "the stand did not push it");
}
