//! Mobs of a plugin's own with a shape and movements of their own (`mob::body`): what
//! players of each edition are shown of them. On the flat test world (grass top at y = -61).

use super::brain_tests::{calm, run};
use super::environment_tests::join;
use super::plugin_mob_tests::{mob_like, new};
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::game::mob::data::Value;
use crate::game::mob::track::{MobSpawn, MobUpdate};
use crate::game::mob::types_gen::{attr, id as ty, meta};
use crate::game::mob::{body, save};
use crate::nbt::Tag;
use crate::plugin::content;
use crate::plugin::shapes::{Placed, tests as shapes};
use crate::plugin::{self as pl, Host};
use std::collections::BTreeMap;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// Of the beetle: thirteen with boxes, and the one it holds things in.
const BONES: i32 = 14;
/// With the two that make its shadow.
const ALL: i32 = BONES + 2;

/// A world that knows a beetle (a spider underneath) and a crab (a zombie) of the same
/// shape, a strider (a husk) that holds things and moves by formulas, a knight (a husk) that wears armour,
/// a cow with no shape, and an elder (a villager) who looks like the knight.
fn zoo(name: &str) -> (TestSim, impl Drop) {
    let mut s = sim(name);
    calm(&mut s);
    let look = || pl::MobLook::Shape(shapes::beetle());
    let beetle = pl::CustomMob { look: look(), ..mob_like("beetle", "Beetle", "minecraft:spider") };
    let crab = pl::CustomMob { look: look(), ..mob_like("crab", "Crab", "minecraft:zombie") };
    let strider = pl::CustomMob { look: pl::MobLook::Shape(shapes::strider()), ..mob_like("strider", "Strider", "minecraft:husk") };
    let knight = pl::CustomMob { look: pl::MobLook::Shape(shapes::knight()), ..mob_like("knight", "Knight", "minecraft:husk") };
    let elder = pl::CustomMob { look: pl::MobLook::Shape(shapes::knight()), ..mob_like("elder", "Elder", "minecraft:villager") };
    let mobs = [beetle, crab, strider, knight, mob_like("doe", "Doe", "cow"), elder].map(|m| ("zoo".to_string(), m)).into();
    let registry = content::Registry::build(content::check(content::Declared { mobs, ..Default::default() }), 900).unwrap();
    (s, content::tests::with_content(registry))
}

/// A player of Bedrock.
fn join_bedrock(s: &mut Sim, at: [f64; 3]) -> (i32, Rx) {
    let (p, rx) = join(s, at);
    let profile = BedrockProfile { xuid: String::new(), skin: crate::bedrock::skin::SkinData::new(&[]), platform: 1, device_id: String::new(), sub: 0 };
    let snap = &mut s.players.get_mut(&p).unwrap().snap;
    (snap.edition, snap.bedrock) = (Edition::Bedrock, Some(Arc::new(profile)));
    (p, rx)
}

/// What a Java client has of the bones: each glides from one place to another.
struct Client {
    rx: Rx,
    now: u32,
    shown: Vec<MobSpawn>,
    hidden: Vec<i32>,
    bones: BTreeMap<i32, (Placed, Placed, u32, u32)>,
    /// The data of its entities, as it was told of them bit by bit, and which values those were.
    data: BTreeMap<i32, (Vec<Value>, u64)>,
    /// How many times a bone was moved.
    sent: usize,
    events: Vec<Arc<Event>>,
}

/// `Display.RENDER_STATE_IDS` as far as bones have them, and what `ItemDisplay` adds.
const AFRESH: u64 = 1 << meta::DISPLAY_TRANSLATION
    | 1 << meta::DISPLAY_SCALE
    | 1 << meta::DISPLAY_LEFT_ROTATION
    | 1 << meta::DISPLAY_RIGHT_ROTATION
    | 1 << meta::DISPLAY_BRIGHTNESS_OVERRIDE
    | 1 << meta::ITEM_DISPLAY_ITEM_STACK
    | 1 << meta::ITEM_DISPLAY_ITEM_DISPLAY;

impl Client {
    fn new(rx: Rx) -> Client {
        Client { rx, now: 0, shown: Vec::new(), hidden: Vec::new(), bones: BTreeMap::new(), data: BTreeMap::new(), sent: 0, events: Vec::new() }
    }

    fn bone(&self, id: i32) -> Placed {
        let (from, to, start, ticks) = self.bones[&id];
        if self.now >= start + ticks { to } else { body::between(&from, &to, (self.now - start) as f32 / ticks as f32) }
    }

    /// One tick: what the server tells comes in, as `Display` takes it.
    fn tick(&mut self) {
        self.now += 1;
        (self.shown, self.hidden, self.events) = Default::default();
        let at = |d: &Vec<Value>, id: u8| d[id as usize].clone();
        let placed = |d: &Vec<Value>| match (&at(d, meta::DISPLAY_TRANSLATION), &at(d, meta::DISPLAY_LEFT_ROTATION), &at(d, meta::DISPLAY_SCALE)) {
            (Value::Vec3(at), Value::Quat(turn), Value::Vec3(size)) => Placed { at: *at, turn: *turn, size: *size },
            _ => panic!("no transformation"),
        };
        while let Ok(ev) = self.rx.try_recv() {
            match &*ev {
                Event::MobsShown(list) => {
                    for m in list.iter() {
                        self.data.insert(m.id, (all_of(&m.data), m.data.set));
                        if m.ty == ty::ITEM_DISPLAY && !is_shadow(m) {
                            let to = placed(&self.data[&m.id].0);
                            self.bones.insert(m.id, (to, to, self.now, 0));
                        }
                    }
                    self.shown.extend(list.iter().cloned());
                }
                Event::MobsHidden(list) => {
                    self.bones.retain(|id, _| !list.contains(id));
                    self.data.retain(|id, _| !list.contains(id));
                    self.hidden.extend(list);
                }
                Event::MobUpdates(list) => {
                    for u in list.iter() {
                        let MobUpdate::Data { id, data, dirty, .. } = u else { continue };
                        let Some((has, told)) = self.data.get_mut(id) else { continue };
                        *told |= dirty;
                        for i in (0..has.len()).filter(|i| dirty >> i & 1 != 0) {
                            has[i] = data.get(i as u8).clone();
                        }
                        if !self.bones.contains_key(id) {
                            continue;
                        }
                        // `Display.onSyncedDataUpdated` and `tick`: the clock starts when it is told to, how
                        // long it runs is a value like others, and with any of `AFRESH` the bone goes from
                        // where it is to where it is to stand, by that clock.
                        let to = placed(has);
                        let Value::Int(ticks) = at(has, meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION) else { panic!("not a number") };
                        let is = self.bone(*id);
                        let b = self.bones.get_mut(id).unwrap();
                        if dirty & 1 << meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS != 0 {
                            b.2 = self.now;
                            self.sent += 1;
                        }
                        b.3 = ticks as u32;
                        if dirty & AFRESH != 0 {
                            (b.0, b.1) = (if ticks == 0 { to } else { is }, to);
                        }
                        let jump = body::apart(&is, &self.bone(*id), 1.0);
                        assert!(jump < 0.01, "tick {}, bone {id}: jumps {jump} blocks, told {dirty:b}", self.now);
                    }
                }
                _ => {}
            }
            self.events.push(ev);
        }
    }

    /// What it was told this tick of mobs it has.
    fn updates(&self) -> impl Iterator<Item = &MobUpdate> {
        self.events.iter().flat_map(|e| if let Event::MobUpdates(list) = &**e { &list[..] } else { &[] })
    }

    /// The farthest a bone of this mob is from where it should be (blocks).
    fn off(&self, m: &mob::Mob) -> f32 {
        let shape = m.own.unwrap().shape.as_ref().unwrap();
        let reach = |k: usize| shape.drawn.get(k).map_or(16.0, |&b| shape.reach(b)) / 16.0;
        body::stands(m).iter().enumerate().map(|(k, p)| body::apart(p, &self.bone(m.id + 1 + k as i32), reach(k))).fold(0.0, f32::max)
    }
}

/// The values a client has that is told of an entity: the others are what its kind begins with.
fn all_of(d: &mob::data::Synced) -> Vec<Value> {
    let mut new = mob::data::Data::new(d.ty);
    if mob::types::get(d.ty).is_a(crate::game::mob::types_gen::base::DISPLAY) {
        mob::decor::display::define(&mut new, d.ty);
    }
    let new = new.snapshot();
    (0..d.vals.len() as u8).map(|i| if d.set >> i & 1 != 0 { d.get(i).clone() } else { new.get(i).clone() }).collect()
}

/// Who was told bit by bit has the same as who comes now and is told all at once.
fn as_told_anew(s: &Sim, c: &Client) {
    for m in s.mobs.list.values().filter(|m| c.data.contains_key(&m.id)) {
        let mut anew = vec![mob::track::spawn(m)];
        body::show(m, m.pos, &mut anew);
        for m in anew.iter().skip(1) {
            let ((has, told), new) = (&c.data[&m.id], all_of(&m.data));
            for (i, (a, b)) in has.iter().zip(&new).enumerate() {
                assert!(a.same(b) || (told | m.data.set) >> i & 1 == 0, "tick {}, entity {}, value {i}: {a:?}, a newcomer has {b:?}", c.now, m.id);
            }
        }
    }
}

/// Whether it is what makes a mob's shadow: a display that shows nothing.
fn is_shadow(m: &MobSpawn) -> bool {
    m.vehicle_passengers[..] == [m.id]
}

fn float(d: &mob::data::Synced, id: u8) -> f32 {
    if let Value::Float(v) = d.get(id) { *v } else { panic!("not a number") }
}

fn int(d: &mob::data::Synced, id: u8) -> i32 {
    if let Value::Int(v) = d.get(id) { *v } else { panic!("not a number") }
}

/// What Bedrock players are told of its shape.
fn shape(s: &Sim, id: i32) -> body::Shown {
    s.mobs.list[&id].data.snapshot().shape.unwrap()
}

fn step(s: &mut Sim, c: &mut Client, n: u32) {
    for _ in 0..n {
        run(s, 1);
        c.tick();
        as_told_anew(s, c);
    }
}

/// Java players have a mob nobody sees with a display on it for every bone; Bedrock players
/// have one entity of a type of its own.
#[test]
fn a_shape_is_bones_on_java_and_a_type_on_bedrock() {
    let (mut s, _content) = zoo("shape_shown");
    let (_, rx) = join(&mut s, [0.5, -60.0, 3.5]);
    let (_, rx_b) = join_bedrock(&mut s, [1.5, -60.0, 3.5]);
    let (mut java, mut bedrock) = (Client::new(rx), Client::new(rx_b));
    let doe = new(&mut s, "zoo:doe", 6.5, 0.5, Some("{NoAI:1b}"));
    let id = new(&mut s, "zoo:beetle", 0.5, 0.5, Some("{NoAI:1b}"));
    // The next one is numbered after its bones.
    let after = new(&mut s, "zoo:doe", 9.5, 0.5, Some("{NoAI:1b}"));
    assert_eq!((doe < id, after), (true, id + ALL + 1));
    step(&mut s, &mut java, 1);
    bedrock.tick();

    let of = |c: &Client, id: i32| c.shown.iter().find(|m| m.id == id).cloned();
    let bones: Vec<i32> = (id + 1..=id + BONES).collect();
    assert_eq!(java.bones.keys().copied().collect::<Vec<_>>(), bones);
    let first = of(&java, id + 1).unwrap();
    assert_eq!((first.vehicle, first.passengers.is_empty()), (Some(id), true));
    // They ride it from the moment the last one is there, and one more, which the shadow rides.
    let ride: Vec<i32> = (id + 1..id + ALL).collect();
    assert_eq!(of(&java, id + ALL - 1).unwrap().vehicle_passengers[..], ride[..]);
    let shadow = of(&java, id + ALL).unwrap();
    assert_eq!((shadow.vehicle, is_shadow(&shadow)), (Some(id + ALL - 1), true));
    let Value::Item(item) = first.data.get(meta::ITEM_DISPLAY_ITEM_STACK) else { panic!("no item") };
    assert_eq!(item.component("item_model").and_then(Tag::as_str), Some("zoo:mob/beetle/0"));
    let mob = of(&java, id).unwrap();
    assert!(mob.data.shape.is_some_and(|b| b.own.id == "zoo:beetle" && b.size == 1.0));
    let off = java.off(&s.mobs.list[&id]);
    assert!(off < 0.03, "{off}");

    assert!(bedrock.bones.is_empty());
    assert_eq!(bedrock.shown.len(), 3);
    assert!(of(&bedrock, id).unwrap().data.shape.is_some() && of(&bedrock, doe).unwrap().data.shape.is_none());

    // A rider comes before the bones.
    let rider = new(&mut s, "zoo:doe", 0.5, 0.5, Some("{NoAI:1b}"));
    assert!(s.start_riding(rider, id, true));
    step(&mut s, &mut java, 1);
    let list = java.updates().find_map(|u| if let MobUpdate::Passengers { id: i, list, .. } = u { (*i == id).then(|| list.clone()) } else { None });
    let all: Vec<i32> = [rider].into_iter().chain(ride).collect();
    assert_eq!(list, Some(all));
    // Where they sit changes nothing about where they are.
    step(&mut s, &mut java, 8);
    let off = java.off(&s.mobs.list[&id]);
    assert!(off < 0.03, "{off}");

    // It goes with all of them.
    assert!(s.hurt_mob(id, 1000.0, DamageKind::Kill, None));
    let mut gone = Vec::new();
    for _ in 0..30 {
        step(&mut s, &mut java, 1);
        gone.append(&mut java.hidden);
    }
    gone.sort();
    assert_eq!(gone, (id..=id + ALL).collect::<Vec<_>>());
    assert!(s.mobs.bodies.is_empty() && java.bones.is_empty());
}

/// One that is carried to somebody's side from far off brings its bones along: they come where it
/// is, not where those who saw it before had it.
#[test]
fn a_shape_brings_its_bones_from_afar() {
    let (mut s, _content) = zoo("shape_afar");
    let (_there, _rx) = join(&mut s, [300.5, -60.0, 303.5]);
    let (_, rx) = join(&mut s, [0.5, -60.0, 3.5]);
    let id = new(&mut s, "zoo:beetle", 300.5, 300.5, Some("{NoAI:1b}"));
    let mut c = Client::new(rx);
    step(&mut s, &mut c, 3);
    assert!(c.shown.iter().all(|m| m.id != id));
    s.teleport(id, pl::Location { dimension: pl::Dimension::Overworld, x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 }).unwrap();
    let mut bones = Vec::new();
    for _ in 0..3 {
        step(&mut s, &mut c, 1);
        bones.extend(c.shown.iter().filter(|m| m.id > id && m.id <= id + ALL).map(|m| m.pos));
    }
    assert_eq!(bones, [[0.5, -60.0, 0.5]; ALL as usize]);
}

/// Clients let bones glide in straight lines: those stay close to the real movement, and
/// most ticks nothing has to be said about most bones.
#[test]
fn bones_follow_the_movement() {
    let (mut s, _content) = zoo("shape_glides");
    let (_, rx) = join(&mut s, [0.5, -60.0, 8.5]);
    let mut c = Client::new(rx);
    let id = new(&mut s, "zoo:beetle", 0.5, 0.5, Some("{NoAI:1b}"));
    let go = |s: &mut Sim, c: &mut Client, ticks: u32, by: f64| {
        let (mut worst, sent) = (0.0f32, c.sent);
        for k in 0..ticks {
            s.mobs.list.get_mut(&id).unwrap().pos[2] += by;
            step(s, c, 1);
            // (It takes a few ticks to come from one movement to another.)
            if k >= 10 {
                worst = worst.max(c.off(&s.mobs.list[&id]));
            }
        }
        (worst, (c.sent - sent) as f32 / ticks as f32)
    };
    let (off, a_tick) = go(&mut s, &mut c, 200, 0.0);
    assert!(off < 0.03 && a_tick < 1.0, "standing: {off} blocks off, {a_tick} bones a tick");
    let (off, a_tick) = go(&mut s, &mut c, 100, 0.12);
    assert!(shape(&s, id).walks);
    assert!(off < 0.05 && a_tick < 4.0, "walking: {off} blocks off, {a_tick} bones a tick");
    // It is put down somewhere else: that is no walk.
    go(&mut s, &mut c, 10, 0.0);
    s.mobs.list.get_mut(&id).unwrap().pos[2] = 0.5;
    step(&mut s, &mut c, 1);
    assert!(!shape(&s, id).walks);
}

/// One whose movements are formulas moves as clients of Bedrock work them out: by how far it went and
/// how fast, and by how it is.
#[test]
fn formulas_are_followed() {
    let (mut s, _content) = zoo("shape_formulas");
    let (_, rx) = join(&mut s, [0.5, -60.0, 8.5]);
    let mut c = Client::new(rx);
    let id = new(&mut s, "zoo:strider", 0.5, 0.5, Some("{NoAI:1b}"));
    // (How far a bone's lower end is swung, in degrees.)
    let swing = |p: Placed| shapes::ahead(p.turn).to_degrees();
    let go = |s: &mut Sim, c: &mut Client, ticks: u32, by: f64| {
        let (mut worst, sent, mut widest) = (0.0f32, c.sent, 0.0f32);
        for k in 0..ticks {
            s.mobs.list.get_mut(&id).unwrap().pos[2] += by;
            step(s, c, 1);
            if k >= 20 {
                worst = worst.max(c.off(&s.mobs.list[&id]));
                widest = widest.max(swing(c.bone(id + 2)).abs());
            }
        }
        (worst, (c.sent - sent) as f32 / ticks as f32, widest)
    };
    let (off, a_tick, widest) = go(&mut s, &mut c, 60, 0.0);
    assert!(off < 0.001 && a_tick < 0.1 && widest < 0.1, "standing: {off} blocks off, {a_tick} bones a tick, {widest} degrees");
    // Vanilla's own rule: 0.05 blocks a tick are a fifth of the widest swing, a quarter of a block all of it.
    let (off, a_tick, widest) = go(&mut s, &mut c, 120, 0.05);
    assert!(off < 0.05 && a_tick < 3.0 && (13.0..17.0).contains(&widest), "slowly: {off} blocks off, {a_tick} bones a tick, {widest} degrees");
    let (off, a_tick, widest) = go(&mut s, &mut c, 120, 0.15);
    // (That is the tip of what it could hold, at a stride and a half a second, told of every other tick.)
    assert!(off < 0.12 && a_tick < 4.0 && (43.0..49.0).contains(&widest), "faster: {off} blocks off, {a_tick} bones a tick, {widest} degrees");
    go(&mut s, &mut c, 20, 0.0);
    assert!(swing(c.bone(id + 3)).abs() < 0.5);
    // It burns, and up goes its arm.
    s.mobs.list.get_mut(&id).unwrap().fire_ticks = 200;
    step(&mut s, &mut c, 6);
    assert!((swing(c.bone(id + 3)) - 90.0).abs() < 0.5, "{}", swing(c.bone(id + 3)));
}

/// A hit colours its bones at once, and those on their way go on from where they are.
#[test]
fn a_hit_on_the_way_moves_nothing() {
    let (mut s, _content) = zoo("shape_hit_on_the_way");
    let (_, rx) = join(&mut s, [0.5, -60.0, 8.5]);
    let mut c = Client::new(rx);
    let id = new(&mut s, "zoo:strider", 0.5, 0.5, Some("{NoAI:1b}"));
    step(&mut s, &mut c, 20);
    let (mut worst, mut coloured) = (0.0f32, 0);
    for k in 0..200 {
        let m = s.mobs.list.get_mut(&id).unwrap();
        m.pos[2] += 0.05;
        if k % 11 == 0 {
            m.hurt_time = 5;
        }
        step(&mut s, &mut c, 1);
        let item = |u: &&MobUpdate| matches!(u, MobUpdate::Data { dirty, .. } if dirty >> meta::ITEM_DISPLAY_ITEM_STACK & 1 != 0);
        coloured += c.updates().filter(item).count();
        if k >= 20 {
            worst = worst.max(c.off(&s.mobs.list[&id]));
        }
    }
    assert!(coloured > 30 && worst < 0.05, "{coloured} bones coloured, {worst} blocks off");
}

/// What it holds is in the hands its shape has: of displays for Java clients, which are told
/// nothing they would draw twice, and Bedrock clients do that by themselves.
#[test]
fn it_holds_things() {
    let (mut s, _content) = zoo("shape_holds");
    let (_, rx) = join(&mut s, [0.5, -60.0, 3.5]);
    let (_, rx_b) = join_bedrock(&mut s, [1.5, -60.0, 3.5]);
    let (mut java, mut bedrock) = (Client::new(rx), Client::new(rx_b));
    let id = new(&mut s, "zoo:strider", 0.5, 0.5, Some(r#"{NoAI:1b,LeftHanded:1b,equipment:{mainhand:{id:"iron_sword"},head:{id:"iron_helmet"}}}"#));
    let beetle = new(&mut s, "zoo:beetle", 4.5, 0.5, Some(r#"{NoAI:1b,equipment:{offhand:{id:"torch"}}}"#));
    step(&mut s, &mut java, 1);
    bedrock.tick();
    let holds = |d: &mob::data::Synced| match d.get(meta::ITEM_DISPLAY_ITEM_STACK) {
        Value::Item(i) => (d.get(meta::ITEM_DISPLAY_ITEM_DISPLAY).as_byte(), (!i.is_empty()).then(|| i.info().name)),
        _ => panic!("no item"),
    };
    let hand = |c: &Client, id: i32| holds(&c.shown.iter().find(|m| m.id == id).unwrap().data);
    // (Three bones have boxes. `ItemDisplayContext`: 2 is a right hand seen from outside, 1 a left one.)
    assert_eq!([4, 5].map(|k| hand(&java, id + k)), [(2, Some("iron_sword")), (1, None)]);
    assert_eq!(hand(&java, beetle + BONES), (2, None));
    // As a zombie holds it whose arm hangs down: three quarters of a block up, before its right side, and
    // pointing ahead. (It looks south, so its right is the west.)
    let sword = body::stands(&s.mobs.list[&id])[3];
    let seat = body::stands(&s.mobs.list[&id])[0].at[1] - 12.0 / 16.0;
    let at = [sword.at[0] * 16.0, (sword.at[1] - seat) * 16.0, sword.at[2] * 16.0];
    assert!((0..3).all(|i| (at[i] - [-6.0, 12.0, 2.0][i]).abs() < 0.01), "{at:?}");
    assert!((shapes::ahead(sword.turn).to_degrees() + 90.0).abs() < 0.1);
    // Bedrock's are told what is in hands there are, and nobody of the helmet, which this shape does not show.
    let gear = |id: i32| bedrock.shown.iter().find(|m| m.id == id).unwrap().equipment.clone().map(|i| (!i.is_empty()).then(|| i.info().name));
    assert_eq!((gear(id)[..2].to_vec(), gear(id)[2..].iter().flatten().count()), (vec![Some("iron_sword"), None], 0));
    assert!(gear(beetle).iter().flatten().next().is_none());

    // It takes something else into its hand.
    let torch = pl::ItemStack { id: "minecraft:torch".into(), count: 1, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None };
    Host::set_equipment(&mut *s, id, pl::EquipmentSlot::OffHand, Some(&torch), None).unwrap();
    let mut takes = Vec::new();
    for _ in 0..2 {
        step(&mut s, &mut java, 1);
        for u in java.updates() {
            match u {
                MobUpdate::Data { id: i, data, dirty, .. } if dirty & 1 << meta::ITEM_DISPLAY_ITEM_STACK != 0 && *i == id + 5 => takes.push(holds(data)),
                _ => {}
            }
        }
    }
    bedrock.tick();
    let mut seen = Vec::new();
    for u in bedrock.updates() {
        match u {
            MobUpdate::OnShape { id: i, slots } => seen.push((*i, slots.iter().map(|(at, i)| (*at, i.info().name)).collect::<Vec<_>>())),
            MobUpdate::Equipment { .. } => panic!("Java clients would draw it in the air"),
            _ => {}
        }
    }
    assert_eq!(seen, [(id, vec![(1, "torch")])]);
    assert_eq!(takes, [(1, Some("torch"))]);
}

/// The armour it wears is part of what its limbs show on Java, whose clients are told nothing they would
/// draw round a mob nobody sees. Bedrock's draw it by themselves.
#[test]
fn it_wears_armour() {
    let (mut s, _content) = zoo("shape_wears");
    let (_, rx) = join(&mut s, [0.5, -60.0, 3.5]);
    let (_, rx_b) = join_bedrock(&mut s, [1.5, -60.0, 3.5]);
    let (mut java, mut bedrock) = (Client::new(rx), Client::new(rx_b));
    let id = new(&mut s, "zoo:knight", 0.5, 0.5, Some(r#"{NoAI:1b,equipment:{head:{id:"iron_helmet"},chest:{id:"leather_chestplate"}}}"#));
    step(&mut s, &mut java, 1);
    bedrock.tick();
    let looks = |d: &mob::data::Synced| {
        let Value::Item(i) = d.get(meta::ITEM_DISPLAY_ITEM_STACK) else { panic!("no item") };
        let Some(Tag::Compound(c)) = i.component("custom_model_data") else { return (vec![], vec![]) };
        let words = c.get("strings").and_then(Tag::as_list).unwrap().iter().map(|t| t.as_str().unwrap().to_string()).collect::<Vec<_>>();
        let Some(Tag::IntArray(colors)) = c.get("colors") else { panic!("no colors") };
        (words, colors.clone())
    };
    let first = |k: i32| looks(&java.shown.iter().find(|m| m.id == id + 1 + k).unwrap().data);
    let words = |a: &str, b: &str| vec![a.to_string(), b.to_string()];
    let leather = 0xa06540;
    assert_eq!(first(0), (words("minecraft:leather", ""), vec![0xffffff, leather, leather]));
    assert_eq!(first(1).0, words("minecraft:iron", ""));
    assert_eq!((first(3).0, first(4).0), (words("minecraft:leather", ""), words("", "")));
    // (A tail wears nothing.)
    assert_eq!(first(5), (vec![], vec![]));
    let gear = bedrock.shown.iter().find(|m| m.id == id).unwrap().equipment.clone().map(|i| (!i.is_empty()).then(|| i.info().name));
    assert_eq!(gear.iter().flatten().copied().collect::<Vec<_>>(), ["leather_chestplate", "iron_helmet"]);

    // It puts on leggings: they are seen on the body and the leg.
    let legs = pl::ItemStack { id: "minecraft:golden_leggings".into(), count: 1, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None };
    Host::set_equipment(&mut *s, id, pl::EquipmentSlot::Legs, Some(&legs), None).unwrap();
    let mut told = BTreeMap::new();
    for _ in 0..2 {
        step(&mut s, &mut java, 1);
        for u in java.updates() {
            if let MobUpdate::Data { id: i, data, dirty, .. } = u
                && dirty & 1 << meta::ITEM_DISPLAY_ITEM_STACK != 0
            {
                told.insert(*i - id - 1, looks(data).0);
            }
        }
    }
    assert_eq!((&told[&0], &told[&4]), (&words("minecraft:leather", "minecraft:gold"), &words("", "minecraft:gold")));
    bedrock.tick();
    let of_gear = |u: &MobUpdate| match u {
        MobUpdate::OnShape { id: i, slots } if *i == id => slots.iter().map(|(_, i)| i.info().name).collect(),
        MobUpdate::Equipment { .. } => panic!("Java clients would draw it in the air"),
        _ => vec![],
    };
    assert_eq!(bedrock.updates().flat_map(of_gear).collect::<Vec<_>>(), ["golden_leggings"]);
}

/// Its shadow on Java: of a display that stands at its feet, as what it rides goes as far down as the seat on the mob
/// is up. It has none while nobody sees it.
#[test]
fn it_has_a_shadow() {
    let (mut s, _content) = zoo("shape_shadow");
    let (_, rx) = join(&mut s, [0.5, -60.0, 3.5]);
    let mut c = Client::new(rx);
    let id = new(&mut s, "zoo:beetle", 0.5, 0.5, Some("{NoAI:1b}"));
    step(&mut s, &mut c, 1);
    let of = |id: i32| c.shown.iter().find(|m| m.id == id).unwrap();
    let seat = |s: &Sim| body::seat(&s.mobs.list[&id], BONES as usize)[1];
    let (rides, shadow) = (of(id + ALL - 1), of(id + ALL));
    assert_eq!((rides.ty, float(&rides.data, meta::INTERACTION_WIDTH)), (ty::INTERACTION, 0.0));
    let told = [&rides.data, &shadow.data].map(|d| d.set);
    assert!(told[0] >> meta::INTERACTION_WIDTH & 1 == 1 && told[0] >> meta::INTERACTION_HEIGHT & 1 == 1 && told[1] >> meta::DISPLAY_SHADOW_RADIUS & 1 == 1);
    let down = float(&rides.data, meta::INTERACTION_HEIGHT);
    // (A little above its feet: clients draw none for one that is only a hair below the ground's top.)
    assert!(down < -0.3 && (down + seat(&s) - 0.05).abs() < 1e-3, "{down}");
    let wide = float(&shadow.data, meta::DISPLAY_SHADOW_RADIUS);
    // (A spider is 1.4 wide.)
    assert!((0.7..1.1).contains(&wide), "{wide}");

    Host::run_command(&mut *s, "effect give @e[type=zoo:beetle] invisibility 1000");
    let mut now = None;
    for _ in 0..3 {
        step(&mut s, &mut c, 1);
        now = c
            .updates()
            .find_map(|u| match u {
                MobUpdate::Data { id: i, data, .. } if *i == id + ALL => Some(float(data, meta::DISPLAY_SHADOW_RADIUS)),
                _ => None,
            })
            .or(now);
    }
    assert_eq!(now, Some(0.0));
}

/// What it does is played over standing and walking, the more important first, and Bedrock
/// clients are told by a number that is another one each time.
#[test]
fn what_it_does_is_played() {
    let (mut s, _content) = zoo("shape_plays");
    let (p, rx) = join(&mut s, [0.5, -60.0, 3.5]);
    let mut c = Client::new(rx);
    let id = new(&mut s, "zoo:beetle", 0.5, 0.5, Some("{NoAI:1b,Health:16.0f}"));
    let doe = new(&mut s, "zoo:doe", 5.5, 0.5, Some("{NoAI:1b}"));
    step(&mut s, &mut c, 2);
    // Which of its animations, or none.
    let plays = |s: &Sim| {
        let shown = shape(s, id);
        (shown.plays > 0).then(|| shown.own.shape.as_ref().unwrap().animations[(shown.plays as usize - 1) / 2].name.clone())
    };
    let number = |s: &Sim| shape(s, id).plays;
    assert_eq!(plays(&s), None);

    assert!(s.hurt_mob(id, 1.0, DamageKind::PlayerAttack, Some(p)));
    step(&mut s, &mut c, 1);
    assert_eq!(plays(&s).as_deref(), Some("hurt"));
    // Java clients see it in red.
    let red = |c: &Client| {
        c.updates().find_map(|u| match u {
            MobUpdate::Data { id: i, data, dirty, .. } if *i == id + 1 && dirty & 1 << meta::ITEM_DISPLAY_ITEM_STACK != 0 => {
                match data.get(meta::ITEM_DISPLAY_ITEM_STACK) {
                    Value::Item(i) => Some(i.component("custom_model_data").is_some()),
                    _ => None,
                }
            }
            _ => None,
        })
    };
    assert_eq!(red(&c), Some(true));
    // A blow goes before being hurt, not the other way round.
    body::swung(s.mobs.list.get_mut(&id).unwrap());
    step(&mut s, &mut c, 1);
    assert_eq!(plays(&s).as_deref(), Some("attack"));
    let mut pale = None;
    for _ in 0..12 {
        step(&mut s, &mut c, 1);
        pale = pale.or(red(&c));
    }
    assert_eq!(pale, Some(false));
    step(&mut s, &mut c, 20);
    assert_eq!(plays(&s), None);

    // What its plugin wants goes before both, starts again when asked again, and ends.
    Host::play_animation(&mut *s, id, Some("flutter")).unwrap();
    step(&mut s, &mut c, 1);
    let once = number(&s);
    assert_eq!(plays(&s).as_deref(), Some("flutter"));
    body::swung(s.mobs.list.get_mut(&id).unwrap());
    step(&mut s, &mut c, 1);
    assert_eq!(number(&s), once);
    Host::play_animation(&mut *s, id, Some("flutter")).unwrap();
    step(&mut s, &mut c, 1);
    assert_eq!((plays(&s).as_deref(), number(&s) != once), (Some("flutter"), true));
    Host::play_animation(&mut *s, id, None).unwrap();
    step(&mut s, &mut c, 1);
    assert_eq!(plays(&s), None);
    Host::play_animation(&mut *s, id, Some("flutter")).unwrap();
    step(&mut s, &mut c, 60);
    assert_eq!(plays(&s), None);

    let why = |r: Result<(), String>| r.unwrap_err();
    assert!(why(Host::play_animation(&mut *s, id, Some("sing"))).contains("no animation \"sing\""));
    assert!(why(Host::play_animation(&mut *s, doe, Some("walk"))).contains("no shape"));
    assert!(why(Host::play_animation(&mut *s, p, Some("walk"))).contains("no animation for players"));
    assert!(Host::play_animation(&mut *s, 99999, None).is_err());

    // Nothing goes before death.
    Host::play_animation(&mut *s, id, Some("flutter")).unwrap();
    assert!(s.hurt_mob(id, 1000.0, DamageKind::PlayerAttack, Some(p)));
    step(&mut s, &mut c, 1);
    assert_eq!(plays(&s).as_deref(), Some("death"));
    let _ = Host::play_animation(&mut *s, id, Some("flutter"));
    step(&mut s, &mut c, 1);
    assert_eq!(plays(&s).as_deref(), Some("death"));
}

/// A mob whose client draws or sounds something even when it is unseen is another one for
/// Java clients, as large; and a size of its own makes the bones larger.
#[test]
fn a_shape_has_the_size_of_its_mob() {
    let (mut s, _content) = zoo("shape_size");
    let (_, rx) = join(&mut s, [0.5, -60.0, 6.5]);
    let mut c = Client::new(rx);
    let big = Some(r#"{NoAI:1b,attributes:[{id:"minecraft:scale",base:2.0d}]}"#);
    let (beetle, crab) = (new(&mut s, "zoo:beetle", 0.5, 0.5, big), new(&mut s, "zoo:crab", 6.5, 0.5, Some("{NoAI:1b,IsBaby:1b}")));
    step(&mut s, &mut c, 1);
    let shown = |id: i32| shape(&s, id).size;
    assert_eq!(shown(beetle), 2.0);
    assert!((shown(crab) - 0.5).abs() < 0.02, "{}", shown(crab));
    assert_eq!(c.bone(beetle + 1).size, [2.0; 3]);
    let scale = |id: i32| c.shown.iter().find(|m| m.id == id).unwrap().attrs.iter().find(|a| a.0 == attr::SCALE).map(|a| a.1);
    let (_, larger) = body::stand_in(ty::SPIDER).unwrap();
    assert!((scale(beetle).unwrap() - 2.0 * larger).abs() < 1e-6);
    assert_eq!(body::stand_in(ty::ZOMBIE), None);
    // Bedrock is told of the attribute by the entity's data.
    assert_eq!(c.shown.iter().find(|m| m.id == beetle).unwrap().data.grown, 2.0);

    // It is seen as it grows.
    Host::set_attribute(&mut *s, beetle, "scale", 1.0).unwrap();
    step(&mut s, &mut c, 6);
    assert_eq!((c.bone(beetle + 1).size, s.mobs.list[&beetle].data.snapshot().grown), ([1.0; 3], 1.0));
}

/// Displays take their light from where they sit: a mob under a low ceiling is lit as it
/// itself would be, not as the inside of the ceiling.
#[test]
fn a_shape_under_a_ceiling_is_not_dark() {
    let (mut s, _content) = zoo("shape_light");
    let (_, rx) = join(&mut s, [0.5, -60.0, 6.5]);
    let mut c = Client::new(rx);
    let id = new(&mut s, "zoo:beetle", 0.5, 0.5, Some("{NoAI:1b,attributes:[{id:\"minecraft:scale\",base:1.3d}]}"));
    step(&mut s, &mut c, 1);
    let light = |c: &Client| {
        c.updates()
            .filter_map(|u| match u {
                MobUpdate::Data { id: i, data, dirty, .. } if *i == id + 1 && dirty & 1 << meta::DISPLAY_BRIGHTNESS_OVERRIDE != 0 => {
                    Some(int(data, meta::DISPLAY_BRIGHTNESS_OVERRIDE))
                }
                _ => None,
            })
            .last()
    };
    assert_eq!(int(&c.shown.iter().find(|m| m.id == id + 1).unwrap().data, meta::DISPLAY_BRIGHTNESS_OVERRIDE), -1);
    s.set_block_flags([0, -59, 0], st("stone", &[]), fl::ALL);
    s.set_block_flags([2, -60, 0], st("glowstone", &[]), fl::ALL);
    let mut found = None;
    for _ in 0..40 {
        step(&mut s, &mut c, 1);
        found = light(&c).or(found);
    }
    assert!(found.is_some_and(|l| l > 0 && l >> 4 & 15 >= 12), "{found:?}");
    s.set_block_flags([0, -59, 0], st("air", &[]), fl::ALL);
    for _ in 0..40 {
        step(&mut s, &mut c, 1);
        found = light(&c).or(found);
    }
    assert_eq!(found, Some(-1));
}

/// Who sleeps lies on its back in its bed, the head on the pillow, whichever way the bed stands: Java clients have
/// the bones there, and Bedrock clients are told of the animation that lays it down, and from where.
#[test]
fn a_sleeper_with_a_shape_lies_in_its_bed() {
    use crate::game::mob::ride::rotate;
    let (mut s, _content) = zoo("shape_sleeps");
    let (_, rx) = join(&mut s, [0.5, -60.0, 8.5]);
    let mut c = Client::new(rx);
    // The head's box, which is the second of the bones with boxes, and the middle of its leg's.
    let (head, leg) = ([0.0, 4.0 / 16.0, 0.0], [0.0, -6.0 / 16.0, 0.0]);
    let beds = [("north", [0, -1]), ("south", [0, 1]), ("west", [-1, 0]), ("east", [1, 0])];
    for (i, (facing, [dx, dz])) in beds.into_iter().enumerate() {
        for (k, size) in [(0, 1.0f32), (1, 0.5)] {
            let at = [i as i32 * 4 - 6, -60, k * 4];
            s.set_block_flags(at, st("red_bed", &[("part", "head"), ("facing", facing)]), fl::ALL);
            s.set_block_flags([at[0] - dx, at[1], at[2] - dz], st("red_bed", &[("part", "foot"), ("facing", facing)]), fl::ALL);
            let data = if k == 1 { "{NoAI:1b,Age:-24000}" } else { "{NoAI:1b}" };
            let id = new(&mut s, "zoo:elder", at[0] as f64 + 0.5, at[2] as f64 + 1.5, Some(data));
            step(&mut s, &mut c, 2);
            let told = |s: &Sim, id: i32| {
                let mut b = Vec::new();
                crate::bedrock::properties::write(&mut b, &s.mobs.list[&id].data.snapshot());
                b
            };
            let stands = told(&s, id);
            assert!(s.mob_start_sleeping(id, at));
            let sleeps = shape(&s, id).own.shape.as_ref().unwrap().sleeps().unwrap();
            // (Before its next tick: whoever is shown one that is far from everybody sees no other.)
            let mut lies = stands.clone();
            lies[2] = (sleeps * 2) as u8;
            assert_eq!(told(&s, id), lies);
            step(&mut s, &mut c, 8);

            let m = &s.mobs.list[&id];
            assert!((shape(&s, id).size - size).abs() < 0.03, "{}", shape(&s, id).size);
            let mut anew = Vec::new();
            body::show(m, m.pos, &mut anew);
            // What rides a sleeper sits this far up on Java (`LivingEntity.SLEEPING_DIMENSIONS`).
            let java = |bone: i32, mid: [f32; 3]| {
                let b = c.bone(id + 1 + bone);
                let mid = crate::plugin::shapes::turned(b.turn, mid.map(|v| v * b.size[0]));
                let away = rotate([0, 1, 2].map(|i| (b.at[i] + mid[i]) as f64), anew[0].yaw);
                [0, 1, 2].map(|i| m.pos[i] + away[i] + if i == 1 { 0.2 } else { 0.0 })
            };
            // (`lay_down` is what the animation does, from where Bedrock has it.)
            let (from, yaw) = crate::bedrock::mobs::in_bed(&m.data.snapshot()).unwrap();
            let bedrock = |up: f32| {
                let size = shape(&s, id).size;
                let mut p = [Placed { at: [0.0, up, 0.0], turn: [0.0, 0.0, 0.0, 1.0], size: [1.0; 3] }];
                crate::plugin::shapes::lay_down(&mut p, crate::plugin::shapes::MIDDLE);
                let away = rotate(p[0].at.map(|v| (v / 16.0 * size) as f64), yaw);
                [0, 1, 2].map(|i| from[i] + away[i])
            };
            // (Its leg is two pixels to the side.)
            for (a, b, by) in [(java(1, head), bedrock(28.0), 0.02), (java(4, leg), bedrock(6.0), 0.15)] {
                assert!((0..3).all(|i| (a[i] - b[i]).abs() < by), "{facing} {size}: {a:?} on Java, {b:?} on Bedrock");
            }
            let on = |p: [f64; 3]| [p[0].floor() as i32, p[2].floor() as i32];
            let (top, toes) = (java(1, head), java(4, leg));
            assert_eq!(on(top), [at[0], at[2]], "{facing} {size}: {top:?}");
            assert!((-59.5..-59.0).contains(&top[1]) && (top[1] - toes[1]).abs() < 0.01, "{facing} {size}: {top:?}, {toes:?}");
            if k == 0 {
                assert_eq!(on(toes), [at[0] - dx, at[2] - dz], "{facing}: {toes:?}");
            }

            // Read from a save it lies there before its first tick, as large as it is.
            let read_size = shape(&s, id).size;
            let (was, saved) = (crate::bedrock::mobs::in_bed(&m.data.snapshot()), save::save(m));
            s.mobs.list.remove(&id);
            let id = s.load_with_passengers(&saved).unwrap();
            assert_eq!((shape(&s, id).size, crate::bedrock::mobs::in_bed(&s.mobs.list[&id].data.snapshot())), (read_size, was));
            step(&mut s, &mut c, 8);

            // It gets up again.
            s.mob_stop_sleeping(id);
            step(&mut s, &mut c, 8);
            assert_eq!(told(&s, id), stands);
            let m = &s.mobs.list[&id];
            let b = c.bone(id + 2);
            assert!((crate::plugin::shapes::turned(b.turn, [0.0, 1.0, 0.0])[1] - 1.0).abs() < 1e-3, "{b:?}");
            assert!(m.pos[1] + body::seat(m, 0)[1] as f64 + b.at[1] as f64 > -59.5);
        }
    }
}

/// It keeps its shape over a save, and `/data merge` makes it no other mob.
#[test]
fn a_shape_is_kept() {
    let (mut s, _content) = zoo("shape_kept");
    let id = new(&mut s, "zoo:beetle", 0.5, 0.5, Some("{NoAI:1b}"));
    let back = save::load(&save::save(&s.mobs.list[&id]), id).unwrap();
    assert!(back.body.is_some() && back.data.snapshot().shape.is_some());
    let (_, rx) = join(&mut s, [0.5, -60.0, 3.5]);
    let mut c = Client::new(rx);
    step(&mut s, &mut c, 1);
    let said = Host::run_command(&mut *s, r#"data merge entity @e[type=zoo:beetle,limit=1] {Glowing:1b,"flint:mob":"zoo:doe"}"#).join(" ");
    assert!(said.contains("Modified"), "{said}");
    step(&mut s, &mut c, 4);
    let m = &s.mobs.list[&id];
    assert_eq!((m.kind_id(), m.body.is_some(), c.bones.len()), ("zoo:beetle", true, BONES as usize));
}

/// Whoever is taken along by a ship does not walk because of that, but by what they do themselves.
#[test]
fn sailors_stand_still_on_a_ship_that_sails() {
    let (mut s, _content) = zoo("shape_sails");
    let (_, rx) = join(&mut s, [0.5, -60.0, 8.5]);
    let mut c = Client::new(rx);
    let raft = super::structure_solid_tests::raft(&mut s, [0.5, -57.5, 0.5], 6);
    let id = new(&mut s, "zoo:crab", 0.5, 0.5, Some("{NoAI:1b}"));
    s.mobs.list.get_mut(&id).unwrap().pos[1] = -57.0;
    let sail = |s: &mut Sim, degrees: f64| {
        let v = |x, y, z| pl::Vec3 { x, y, z };
        s.drive_structure(raft, pl::StructureMotion { velocity: v(0.2, 0.0, 0.1), axis: v(0.0, 1.0, 0.0), degrees }).unwrap();
    };
    let ticks = |s: &mut Sim, c: &mut Client, n: u32, by: f64| {
        let mut walked = 0;
        for _ in 0..n {
            s.structures_tick();
            s.mobs.list.get_mut(&id).unwrap().pos[2] += by;
            step(s, c, 1);
            walked += shape(s, id).walks as u32;
        }
        walked
    };
    ticks(&mut s, &mut c, 5, 0.0);
    let from = s.mobs.list[&id].pos;
    for degrees in [0.0, 1.0] {
        sail(&mut s, degrees);
        assert_eq!(ticks(&mut s, &mut c, 40, 0.0), 0, "{degrees} degrees");
    }
    assert!(s.mobs.list[&id].pos[0] > from[0] + 10.0, "it went along");
    sail(&mut s, 0.0);
    assert!(ticks(&mut s, &mut c, 20, -0.1) > 15, "it walks aft");
}
