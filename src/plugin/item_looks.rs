//! Items with a look of their own from a resource pack of Java's (`assets/<pack>/items/*.json`), as data packs, plugins and
//! commands give them out: `minecraft:stick[item_model="pack:wand"]`, or one of the game's own items with
//! `custom_model_data`. A Java client finds the look by itself. Bedrock's game knows no such thing: there a look belongs to an
//! item, and the items are told a client when it joins. So for each look that a pack has, players on Bedrock are told an item of
//! its own at the start, with the picture, the shape and the ways of the item it stands for, and a stack that has the look is
//! sent to them as that item.
//!
//! What a definition asks the server knows for the most part (numbers, words, wear, how many there are). What only the client
//! knows (the time, whether it is being used) is as it is when nothing happens.

mod bottles;
pub mod given;
pub mod shape;
#[cfg(test)]
mod tests;

use super::content::{self, Item};
use super::item_uses::{self, Kind};
use super::pack_files::{Extra, joined};
use super::pictured::{Picture, flat_picture};
use super::skins::OwnSkin;
use super::{ArmourPiece, HeldPose, wings};
use crate::bedrock::hand::{self, Thing};
use crate::bedrock::mannequin;
use crate::data::items::{self, slot};
use crate::game::predicate::{self, ItemPred};
use crate::game::{ItemStack, component_format, component_tests};
use crate::nbt::{Compound, Tag};
use crate::skin::{heads, image::Image};
use crate::vanilla::languages::Words;
use parking_lot::Mutex;
use serde_json::{Map, Value as Json, json};
use shape::{Files, Shape, Tints, full};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::BuildHasher;
use std::sync::{Arc, OnceLock};

/// More looks, and more items that have them, are not told to clients.
const MOST_LOOKS: usize = 4096;
const MOST_ITEMS: usize = 4096;
/// How deep a definition may go.
const DEEPEST: usize = 32;

/// What of a stack a definition asks for.
#[derive(Clone, Debug, PartialEq)]
enum Asks {
    /// `custom_model_data`: the numbers, words or yes-and-noes in it, and which of them.
    Number(usize),
    Word(usize),
    Flag(usize),
    /// How worn it is: as a share of the most, or counted.
    Damage(bool),
    Damaged,
    Broken,
    /// Whether it says something, and whether only what is said of this very one counts.
    Has(String, bool),
    /// What it says of something, as JSON.
    Says(String),
    /// Whether that is as a test wants it (`stored_enchantments`), of which this is the text.
    Fits(String, Test),
    /// What a crossbow is loaded with, and what armour is trimmed with.
    Charge,
    Trim,
}

/// A test as data packs have them too.
#[derive(Clone, Debug)]
struct Test {
    text: String,
    ready: Arc<ItemPred>,
}

impl PartialEq for Test {
    fn eq(&self, other: &Test) -> bool {
        self.text == other.text
    }
}

/// A definition: what it asks, until it comes to a `T`.
#[derive(Clone, Debug, PartialEq)]
enum Node<T> {
    Is(T),
    /// The last step that is not above the number, times `f32`.
    Steps(Asks, f32, Vec<(f32, Node<T>)>, Box<Node<T>>),
    Cases(Asks, Vec<(Vec<String>, Node<T>)>, Box<Node<T>>),
    Either(Asks, Box<[Node<T>; 2]>),
}

impl<T: Clone> Node<T> {
    fn map<U>(&self, f: &mut dyn FnMut(&T) -> U) -> Node<U> {
        match self {
            Node::Is(t) => Node::Is(f(t)),
            Node::Steps(asks, by, steps, other) => {
                let steps = steps.iter().map(|(from, n)| (*from, n.map(f))).collect();
                Node::Steps(asks.clone(), *by, steps, Box::new(other.map(f)))
            }
            Node::Cases(asks, cases, other) => {
                let cases = cases.iter().map(|(when, n)| (when.clone(), n.map(f))).collect();
                Node::Cases(asks.clone(), cases, Box::new(other.map(f)))
            }
            Node::Either(asks, both) => Node::Either(asks.clone(), Box::new([both[0].map(f), both[1].map(f)])),
        }
    }

    /// What is left of it once it is known what another one has heard.
    fn knowing(&self, asks: &Asks, answer: &Answer) -> &Node<T> {
        match (self, answer) {
            (Node::Steps(a, by, steps, other), Answer::Number(n)) if a == asks => step(steps, n * by).unwrap_or(other).knowing(asks, answer),
            (Node::Cases(a, cases, other), Answer::Word(word)) if a == asks => case(cases, word).unwrap_or(other).knowing(asks, answer),
            (Node::Either(a, both), Answer::Yes(yes)) if a == asks => both[usize::from(!yes)].knowing(asks, answer),
            _ => self,
        }
    }

    /// Two definitions as one of both their ends.
    fn with<U: Clone>(&self, other: &Node<U>) -> Node<(T, U)> {
        match self {
            Node::Is(t) => other.map(&mut |u| (t.clone(), u.clone())),
            Node::Steps(asks, by, steps, rest) => {
                let at = |n: f32| Answer::Number(if *by == 0.0 { 0.0 } else { n / by });
                let below = steps.first().map_or(0.0, |(from, _)| from - 1.0);
                Node::Steps(
                    asks.clone(),
                    *by,
                    steps.iter().map(|(from, n)| (*from, n.with(other.knowing(asks, &at(*from))))).collect(),
                    Box::new(rest.with(other.knowing(asks, &at(below)))),
                )
            }
            Node::Cases(asks, cases, rest) => {
                let answer = |when: &[String]| Answer::Word(when.first().cloned().unwrap_or_default());
                let cases = cases.iter().map(|(when, n)| (when.clone(), n.with(other.knowing(asks, &answer(when))))).collect();
                Node::Cases(asks.clone(), cases, Box::new(rest.with(other)))
            }
            Node::Either(asks, both) => {
                let of = |yes: bool| both[usize::from(!yes)].with(other.knowing(asks, &Answer::Yes(yes)));
                Node::Either(asks.clone(), Box::new([of(true), of(false)]))
            }
        }
    }

    fn of(&self, s: &ItemStack) -> &T {
        let mut at = self;
        loop {
            at = match at {
                Node::Is(t) => return t,
                Node::Steps(asks, by, steps, other) => step(steps, asks.number(s) * by).unwrap_or(other),
                Node::Cases(asks, cases, other) => case(cases, &asks.word(s)).unwrap_or(other),
                Node::Either(asks, both) => &both[usize::from(!asks.yes(s))],
            };
        }
    }

    /// What it asks of a stack.
    fn about(&self, out: &mut BTreeSet<String>) {
        let (asks, next): (&Asks, Vec<&Node<T>>) = match self {
            Node::Is(_) => return,
            Node::Steps(asks, _, steps, other) => (asks, steps.iter().map(|(_, n)| n).chain([&**other]).collect()),
            Node::Cases(asks, cases, other) => (asks, cases.iter().map(|(_, n)| n).chain([&**other]).collect()),
            Node::Either(asks, both) => (asks, both.iter().collect()),
        };
        out.insert(asks.about().to_string());
        next.into_iter().for_each(|n| n.about(out));
    }

    /// Everything it can come to.
    fn ends<'a>(&'a self, out: &mut Vec<&'a T>) {
        match self {
            Node::Is(t) => out.push(t),
            Node::Steps(_, _, steps, other) => {
                steps.iter().for_each(|(_, n)| n.ends(out));
                other.ends(out);
            }
            Node::Cases(_, cases, other) => {
                cases.iter().for_each(|(_, n)| n.ends(out));
                other.ends(out);
            }
            Node::Either(_, both) => both.iter().for_each(|n| n.ends(out)),
        }
    }
}

impl Node<Models> {
    /// How many ends it has, and how many models there are at all of them.
    fn size(&self) -> [usize; 2] {
        let mut ends = Vec::new();
        self.ends(&mut ends);
        [ends.len(), ends.iter().map(|models| models.len()).sum()]
    }
}

enum Answer {
    Number(f32),
    Word(String),
    Yes(bool),
}

fn step<T>(steps: &[(f32, Node<T>)], n: f32) -> Option<&Node<T>> {
    steps.iter().rev().find(|(from, _)| *from <= n).map(|(_, node)| node)
}

fn case<'a, T>(cases: &'a [(Vec<String>, Node<T>)], word: &str) -> Option<&'a Node<T>> {
    cases.iter().find(|(when, _)| when.iter().any(|w| w == word)).map(|(_, node)| node)
}

/// One of the lists in `custom_model_data`.
fn told(s: &ItemStack, list: &str, index: usize) -> Option<Tag> {
    match s.component("custom_model_data")? {
        Tag::Compound(c) => match c.get(list)? {
            Tag::List(_, l) => l.get(index).cloned(),
            Tag::ByteArray(l) => l.get(index).map(|v| Tag::Byte(*v as i8)),
            Tag::IntArray(l) => l.get(index).map(|v| Tag::Int(*v)),
            _ => None,
        },
        _ => None,
    }
}

impl Asks {
    fn number(&self, s: &ItemStack) -> f32 {
        let share = |n: f32, most: f32, share: bool| if share { (n / most.max(1.0)).clamp(0.0, 1.0) } else { n };
        match self {
            Asks::Number(i) => told(s, "floats", *i).and_then(|t| t.as_f64()).unwrap_or(0.0) as f32,
            Asks::Damage(as_share) => share(s.damage() as f32, s.max_damage() as f32, *as_share),
            _ => 0.0,
        }
    }

    fn word(&self, s: &ItemStack) -> String {
        match self {
            Asks::Word(i) => told(s, "strings", *i).and_then(|t| t.as_str().map(str::to_string)).unwrap_or_default(),
            Asks::Charge => match s.component("charged_projectiles") {
                Some(Tag::List(_, l)) if !l.is_empty() => {
                    let rocket = |t: &Tag| t.as_compound().and_then(|c| c.str("id")).is_some_and(|id| id.ends_with("firework_rocket"));
                    if l.iter().any(rocket) { "rocket" } else { "arrow" }.into()
                }
                _ => "none".into(),
            },
            Asks::Trim => s.component("trim").and_then(|t| t.as_compound()?.str("material")).map(full).unwrap_or_default(),
            Asks::Says(name) => s.whole(name).map(|have| predicate::tag_json(&have).to_string()).unwrap_or_default(),
            _ => String::new(),
        }
    }

    fn yes(&self, s: &ItemStack) -> bool {
        match self {
            Asks::Flag(i) => told(s, "flags", *i).and_then(|t| t.as_i64()).is_some_and(|v| v != 0),
            Asks::Damaged => s.max_damage() > 0 && s.damage() > 0,
            Asks::Broken => s.max_damage() > 0 && s.damage() + 1 >= s.max_damage(),
            Asks::Has(name, own) => {
                if *own {
                    s.component(name).is_some()
                } else {
                    s.whole(name).is_some()
                }
            }
            Asks::Fits(_, test) => component_tests::item(&test.ready, s),
            _ => false,
        }
    }

    /// What a stack must say for the answer to be another than for a new one.
    fn about(&self) -> &str {
        match self {
            Asks::Number(_) | Asks::Word(_) | Asks::Flag(_) => "custom_model_data",
            Asks::Damage(_) | Asks::Damaged | Asks::Broken => "damage",
            Asks::Has(name, _) | Asks::Says(name) | Asks::Fits(name, _) => name,
            Asks::Charge => "charged_projectiles",
            Asks::Trim => "trim",
        }
    }
}

/// How many looks parts that are drawn together may make of one item, and how many models all of these may have.
const MOST_WAYS: usize = 1024;
const MOST_MODELS: usize = 16_384;

/// Models that are drawn together, each with its colours. Empty: as the game has it.
type Models = Vec<(String, Tints)>;

fn plain(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn colour(v: &Json) -> Option<[u8; 3]> {
    if let Some(rgb) = v.as_i64() {
        let [_, r, g, b] = (rgb as u32).to_be_bytes();
        return Some([r, g, b]);
    }
    let a = v.as_array().filter(|a| a.len() >= 3)?;
    Some([0, 1, 2].map(|i| (a[i].as_f64().unwrap_or(1.0) * 255.0).clamp(0.0, 255.0) as u8))
}

/// What an item says of `name` when it says this, as [`Asks::Says`] has it.
fn as_said(name: &str, value: &Json) -> Option<String> {
    let patch = Tag::Compound(Compound::of(vec![(name.to_string(), predicate::json_tag(value))]));
    let read = component_format::patch(&patch).result().ok()?;
    read.as_compound()?.0.first().map(|(_, v)| predicate::tag_json(v).to_string())
}

fn test(name: &str, value: &Json) -> Option<Asks> {
    let text = json!({ "predicates": { (name): value } });
    let ready = Arc::new(predicate::item_pred(&predicate::json_tag(&text)).ok()?);
    Some(Asks::Fits(name.into(), Test { text: text.to_string(), ready }))
}

/// Read a definition as it is where the item is shown (`display_context`).
fn read(v: &Json, place: &str, deep: usize) -> Node<Models> {
    let nothing = || Node::Is(Vec::new());
    if deep > DEEPEST || !v.is_object() {
        return nothing();
    }
    let next = |v: &Json| read(v, place, deep + 1);
    let index = v["index"].as_u64().unwrap_or(0) as usize;
    let share = v["normalize"].as_bool().unwrap_or(true);
    let property = plain(v["property"].as_str().unwrap_or_default());
    match plain(v["type"].as_str().unwrap_or_default()) {
        "model" => {
            let tint = |t: &Json| colour(&t["value"]).or_else(|| colour(&t["default"])).unwrap_or([255; 3]);
            let tints = v["tints"].as_array().map_or(Vec::new(), |t| t.iter().map(tint).collect());
            v["model"].as_str().map_or_else(nothing, |id| Node::Is(vec![(full(id), tints)]))
        }
        "composite" => {
            let mut all: Node<Models> = nothing();
            for one in v["models"].as_array().into_iter().flatten() {
                let mut one = next(one);
                // (A painting with a choice of colours for each of its dots: nobody can draw all there are beforehand, so
                // the dots are what they are on a new one.)
                let ([ways, models], [more, others]) = (all.size(), one.size());
                if ways * more > MOST_WAYS || ways * others + models * more > MOST_MODELS {
                    let new = ItemStack::new(items::item_id("stick").unwrap_or_default(), 1);
                    one = Node::Is(one.of(&new).clone());
                }
                all = all.with(&one).map(&mut |(a, b)| [a.as_slice(), b.as_slice()].concat());
            }
            all
        }
        "condition" => {
            let asks = match property {
                "custom_model_data" => Asks::Flag(index),
                "damaged" => Asks::Damaged,
                "broken" => Asks::Broken,
                "has_component" => Asks::Has(plain(v["component"].as_str().unwrap_or_default()).to_string(), v["ignore_default"] == true),
                "component" => match test(plain(v["predicate"].as_str().unwrap_or_default()), &v["value"]) {
                    Some(asks) => asks,
                    None => return next(&v["on_false"]),
                },
                // (Being used, chosen, looked at: not now.)
                _ => return next(&v["on_false"]),
            };
            Node::Either(asks, Box::new([next(&v["on_true"]), next(&v["on_false"])]))
        }
        "select" => {
            let when = |c: &Json| match &c["when"] {
                Json::Array(all) => all.iter().filter_map(Json::as_str).map(str::to_string).collect(),
                one => one.as_str().map(str::to_string).into_iter().collect::<Vec<_>>(),
            };
            let cases = v["cases"].as_array().map(Vec::as_slice).unwrap_or_default();
            if property == "component" {
                let name = plain(v["component"].as_str().unwrap_or_default());
                let when =
                    |c: &Json| c["when"].as_array().map_or(vec![&c["when"]], |all| all.iter().collect()).into_iter().filter_map(|w| as_said(name, w)).collect();
                return Node::Cases(Asks::Says(name.into()), cases.iter().map(|c| (when(c), next(&c["model"]))).collect(), Box::new(next(&v["fallback"])));
            }
            let asks = match property {
                "custom_model_data" => Asks::Word(index),
                "charge_type" => Asks::Charge,
                "trim_material" => Asks::Trim,
                _ => {
                    let now = match property {
                        "display_context" => place,
                        "main_hand" => "right",
                        "context_dimension" => "minecraft:overworld",
                        _ => "",
                    };
                    let case = cases.iter().find(|c| when(c).iter().any(|w| w == now));
                    return next(case.map_or(&v["fallback"], |c| &c["model"]));
                }
            };
            Node::Cases(asks, cases.iter().map(|c| (when(c), next(&c["model"]))).collect(), Box::new(next(&v["fallback"])))
        }
        "range_dispatch" => {
            let number = |v: &Json| v.as_f64().unwrap_or(0.0) as f32;
            let mut steps: Vec<(f32, Node<Models>)> =
                v["entries"].as_array().into_iter().flatten().map(|e| (number(&e["threshold"]), next(&e["model"]))).collect();
            steps.sort_by(|a, b| a.0.total_cmp(&b.0));
            let asks = match property {
                "custom_model_data" => Asks::Number(index),
                "damage" => Asks::Damage(share),
                // (Not how many there are: Bedrock's game would not lay one more to them.)
                _ => return step(&steps, 0.0).cloned().unwrap_or_else(|| next(&v["fallback"])),
            };
            let by = v["scale"].as_f64().unwrap_or(1.0) as f32;
            Node::Steps(asks, by, steps, Box::new(next(&v["fallback"])))
        }
        // (What the game draws by itself: chests, shields, heads.)
        _ => nothing(),
    }
}

/// What Bedrock's game has to know of an item besides its look, which it is told once for all stacks of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct Ways {
    pub base: u16,
    pub most: u8,
    pub wear: u16,
    /// Where it is worn, and the picture of a pack that is seen there.
    pub worn: u8,
    asset: Option<String>,
    pub food: Option<Meal>,
}

/// How an item is eaten or drunk. (`saturation`: its bits.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct Meal {
    pub nutrition: u8,
    pub saturation: u32,
    pub always: bool,
    pub ticks: u16,
    pub drink: bool,
    /// Neither, but held all the while (`consumable`, its `animation`), as wands are: how, of [`HELD`].
    held: Option<u8>,
}

/// How things may be held.
const HELD: [HeldPose; 6] = [HeldPose::Still, HeldPose::Bow, HeldPose::Block, HeldPose::Spear, HeldPose::Crossbow, HeldPose::Brush];

impl Meal {
    /// How it is held, if it is neither eaten nor drunk.
    pub fn held(&self) -> Option<HeldPose> {
        HELD.get(usize::from(self.held?)).copied()
    }
}

/// The layers of what is worn that people show, as the files of Java's packs name them.
const LAYERS: [&str; 3] = ["humanoid", "humanoid_leggings", "wings"];
const WINGS: usize = 2;

/// The picture of a layer of what the game's own things look like when they are worn, in Bedrock's own pack.
fn the_games_picture(asset: &str, layer: usize) -> Option<String> {
    let name = match (asset.strip_prefix("minecraft:")?, layer) {
        ("elytra", WINGS) => return Some(wings::ELYTRA.into()),
        (_, WINGS) => return None,
        ("chainmail", _) => "chain",
        ("turtle_scute", 0) => "turtle",
        (name @ ("leather" | "copper" | "iron" | "gold" | "diamond" | "netherite"), _) => name,
        _ => return None,
    };
    Some(format!("textures/models/armor/{name}_{}", layer + 1))
}

/// Whether something is worn that looks as the game's own does, though its item does not by itself.
fn borrows(s: &ItemStack, asset: &str) -> bool {
    let usual = ItemStack::new(s.id, 1);
    let usual = usual.whole("equippable").and_then(|e| Some(full(e.as_compound()?.str("asset_id")?)));
    (0..LAYERS.len()).any(|layer| the_games_picture(asset, layer).is_some()) && usual.is_none_or(|usual| usual != asset)
}

impl Ways {
    fn of(s: &ItemStack, assets: &BTreeMap<String, [bool; 3]>) -> Ways {
        let (worn, asset) = match s.own_equippable() {
            Ok(c) => (slot_named(c.str("slot").unwrap_or_default()), c.str("asset_id").map(full)),
            Err(true) => (s.info().equip_slot, None),
            Err(false) => (slot::NONE, None),
        };
        // (What takes no time at all is gone with the click, of which Bedrock's game tells the server anyway.)
        let food = s.consume_ticks().filter(|ticks| *ticks > 0).map(|ticks| {
            let (nutrition, saturation, always) = s.food().map_or((0, 0, true), |f| (f.nutrition, f.saturation.to_bits(), f.always));
            Meal { nutrition, saturation, always, ticks: ticks.min(u16::MAX as u32) as u16, drink: s.is_drunk(), held: held_as(s) }
        });
        Ways { base: s.id, most: s.max_stack(), wear: s.max_damage(), worn, asset: asset.filter(|a| assets.contains_key(a) || borrows(s, a)), food }
    }
}

/// How something is held that is used up without being eaten or drunk, if the stack says so.
fn held_as(s: &ItemStack) -> Option<u8> {
    let pose = match s.component("consumable")?.as_compound()?.str("animation")? {
        "eat" | "drink" => return None,
        "bow" => HeldPose::Bow,
        "block" => HeldPose::Block,
        "trident" | "spear" => HeldPose::Spear,
        "crossbow" => HeldPose::Crossbow,
        "brush" => HeldPose::Brush,
        _ => HeldPose::Still,
    };
    HELD.iter().position(|p| *p == pose).map(|i| i as u8)
}

/// Whether Bedrock's players have to be told of a plain thing for what is done with it: it is eaten or held or worn, or wears
/// out, and others of its kind do not.
fn is_unusual(s: &ItemStack, ways: &Ways) -> bool {
    let told = ways.food.is_some() || ways.worn != slot::NONE || ways.wear > 0;
    told && item_uses::does_nothing(s.info().name) && {
        let usual = Ways::of(&ItemStack::new(s.id, 1), &BTreeMap::new());
        ways.food.is_some() && usual.food.is_none() || ways.worn != slot::NONE && usual.worn == slot::NONE || ways.wear > 0 && usual.wear == 0
    }
}

/// Which of the game's own items a stack has the look of, though it is none, if that is what it says.
fn looks_like(s: &ItemStack) -> Option<&str> {
    let model = plain(s.component("item_model")?.as_str()?);
    (!model.contains(':') && model != s.info().name).then_some(model)
}

/// The look of the game's own that has to be drawn so that Bedrock's players see a stack as it is, by the name of its definition.
fn needs(s: &ItemStack) -> Option<&str> {
    let name = s.info().name;
    if item_uses::is_the_games_alone(name) {
        return None;
    }
    if let Some(other) = looks_like(s) {
        return instead(s).is_none().then_some(other);
    }
    // (A flat one has its picture on Bedrock too. It is only on heads that it has to be told how it lies there.)
    let ways = Ways::of(s, &BTreeMap::new());
    (is_unusual(s, &ways) && (ways.worn == slot::HEAD || flat_picture(name).is_none())).then_some(name)
}

/// Whether Bedrock's players have to be told of a stack for what it says itself, whatever looks packs bring.
fn is_to_be_told(s: &ItemStack) -> bool {
    let ways = Ways::of(s, &BTreeMap::new());
    needs(s).is_some() || ways.asset.is_some() || is_unusual(s, &ways)
}

/// Whether data packs give out any such.
pub fn any_given() -> bool {
    given::stacks().iter().any(is_to_be_told)
}

/// Whether Bedrock's players are told of one of the game's own as nothing but itself. (Its elytra are left as they are, but
/// there may be others.)
fn is_itself(name: &str) -> bool {
    item_uses::is_the_games_alone(name) && name != "elytra"
}

fn slot_named(name: &str) -> u8 {
    match name {
        "head" => slot::HEAD,
        "chest" => slot::CHEST,
        "legs" => slot::LEGS,
        "feet" => slot::FEET,
        _ => slot::NONE,
    }
}

/// What the pictures of the looks in slots are called, before their numbers.
const ICON: &str = "flint_look_icon_";

/// The looks of a pack's items, and the items by which Bedrock's players are told of them.
#[derive(Debug, Default)]
pub struct Looks {
    /// The definitions by their names (`minecraft:stick`): which look a stack has.
    definitions: HashMap<String, Node<Option<u16>>>,
    /// Those of the game's own (`diamond_block`) that data packs give to other things, or whose items they have used otherwise.
    of_the_games: HashMap<String, Node<Option<u16>>>,
    /// What things look like when they are worn (`assets/<pack>/equipment/*.json`), and for which of the `LAYERS` there is a picture.
    assets: BTreeMap<String, [bool; 3]>,
    /// With the item of the game's each stands for.
    items: Vec<Item>,
    bases: Vec<u16>,
    /// The item for a look with these ways.
    by: HashMap<(Option<u16>, Ways), usize>,
    /// The first item for a look, whatever its ways are.
    first: HashMap<Option<u16>, usize>,
    /// The looks that items of the game's own have as they are, which Bedrock's pack gives them too.
    usual: HashMap<u16, u16>,
    /// Bottles by what they are: the colours there are, and the look of each.
    bottles: BTreeMap<u16, Vec<([u8; 3], u16)>>,
    /// And those of players' heads, by whose they are.
    heads: HashMap<String, u16>,
    /// The same by what their profiles say, of those that were asked for lately.
    lately: Mutex<HashMap<u64, Option<u16>>>,
    /// What a stack has to say to look otherwise than it always does.
    about: BTreeSet<String>,
    /// How each look is shown by a display.
    shown: Vec<OnDisplay>,
    /// How many of them are things of an entity of Flint's own.
    pub things: usize,
}

/// How a display shows a look.
#[derive(Debug)]
pub struct OnDisplay {
    pub ways: shape::Ways,
    /// Which thing of Flint's own entity it is, if it is made of boxes (`bedrock::hand`).
    pub thing: Option<u16>,
    /// Else it is a picture, held like a tool or not.
    pub handheld: bool,
}

/// What of a stack always has to do with looks.
const SAYS: [&str; 3] = ["item_model", "custom_model_data", "equippable"];

impl Looks {
    /// Whether nobody has to be told of anything.
    fn is_empty(&self) -> bool {
        self.items.is_empty() && self.things == 0
    }

    /// What Bedrock's players are told of, called as the game's own items are in their language.
    pub fn items<'a>(&'a self, language: &str) -> impl ExactSizeIterator<Item = (&'a Item, String)> + use<'a> {
        let words = crate::vanilla::languages::words(language);
        self.items.iter().zip(&self.bases).map(move |(it, base)| {
            let name = items::item(*base).name;
            let own = |w: &Words| ["item", "block"].iter().find_map(|kind| w.get(&format!("{kind}.minecraft.{name}")).map(str::to_string));
            (it, words.as_deref().and_then(own).unwrap_or_else(|| it.display.clone()))
        })
    }

    /// The look of a stack, if it has one of its own.
    fn look(&self, s: &ItemStack) -> Option<u16> {
        let other = looks_like(s);
        let own = || {
            let node = self.of_the_games.get(s.info().name)?;
            is_unusual(s, &Ways::of(s, &self.assets)).then(|| *node.of(s))?
        };
        self.look_of_packs(s)
            .or_else(|| *self.of_the_games.get(other?)?.of(s))
            .or_else(|| self.bottle(s))
            .or_else(|| self.head(s).filter(|_| other.unwrap_or(s.info().name) == "player_head"))
            .or_else(|| own().filter(|_| other.is_none()))
    }

    /// The one of a player's head with a skin that the server knew as it started.
    fn head(&self, s: &ItemStack) -> Option<u16> {
        if self.heads.is_empty() {
            return None;
        }
        let find = || self.heads.get(&mannequin::whose(&heads::profile(s)?)?).copied();
        // (Where its skin is from is written in a long word, and things on displays are asked for all the time.)
        let says = s.component("profile")?.as_compound();
        let word = says.filter(|c| c.get("texture").is_none()).and_then(|c| c.list("properties")?.iter().find_map(|p| p.as_compound()?.str("value")));
        let Some(word) = word else { return find() };
        let word = rustc_hash::FxBuildHasher.hash_one(word);
        if let Some(known) = self.lately.lock().get(&word) {
            return *known;
        }
        let found = find();
        let mut lately = self.lately.lock();
        if lately.len() >= MOST_LOOKS {
            lately.clear();
        }
        lately.insert(word, found);
        found
    }

    /// The one that it has from a pack.
    fn look_of_packs(&self, s: &ItemStack) -> Option<u16> {
        let model = s.component("item_model").and_then(Tag::as_str);
        let node = match model {
            Some(model) if model.contains(':') => self.definitions.get(model),
            Some(model) => self.definitions.get(&full(model)),
            None => self.definitions.get(&full(s.info().name)),
        };
        *node?.of(s)
    }

    /// How a display shows a stack, if a pack has a look for it.
    fn on_display(&self, s: &ItemStack) -> Option<&OnDisplay> {
        self.shown.get(self.look(s)? as usize)
    }

    /// The item as which Bedrock's players are sent a stack, if it is not the stack's own.
    pub fn of(&self, s: &ItemStack) -> Option<&Item> {
        let says = &s.components.as_ref()?.0;
        if self.items.is_empty() || !says.iter().any(|(name, _)| self.about.contains(plain(name))) || is_itself(s.info().name) {
            return None;
        }
        let look = self.look(s).filter(|l| self.usual.get(&s.id) != Some(l));
        let ways = Ways::of(s, &self.assets);
        if look.is_none() && ways.asset.is_none() && !is_unusual(s, &ways) {
            return None;
        }
        let key = (look, ways);
        let at = self.by.get(&key).or_else(|| {
            // (Another item of the look. Without one there is only what is worn, which it goes without.)
            let same = |(l, w): &(Option<u16>, Ways)| *l == look && w.base == key.1.base;
            let near = self.by.iter().filter(|(k, _)| same(k) && look.is_some()).min_by_key(|(_, i)| **i).map(|(_, i)| i);
            near.or_else(|| self.first.get(&look).filter(|_| look.is_some()))
        })?;
        self.items.get(*at)
    }
}

/// What a look is drawn as in a slot, and in a hand or on a head if that is something else.
struct Look {
    slot: Shape,
    held: Option<Shape>,
}

impl Look {
    /// Whether Bedrock's players have to be told how it is held.
    fn needs_telling(&self) -> bool {
        self.held.is_some() || self.slot.needs_telling()
    }

    fn held(&self) -> &Shape {
        self.held.as_ref().unwrap_or(&self.slot)
    }
}

/// What the packs' definitions and pictures come to, before the items are known.
pub struct Found<'a> {
    files: Files<'a>,
    looks: Looks,
    shapes: Vec<Look>,
}

impl<'a> Found<'a> {
    /// Read what the resource packs of all plugins have, by their path in the pack. `stacks`: what the data packs are known to
    /// give out, for some of which that takes looks of the game's own.
    pub fn read(packs: &'a BTreeMap<String, Vec<u8>>, games: &'a (dyn Fn(&str) -> Option<Vec<u8>> + Sync), stacks: &[ItemStack]) -> Found<'a> {
        let files = Files::of(packs, games);
        let mut looks = Looks::default();
        let mut models: Vec<[Models; 2]> = Vec::new();
        let mut known: HashMap<[Models; 2], Option<u16>> = HashMap::new();
        let mut read_all: Vec<(String, Node<Option<u16>>)> = Vec::new();
        let mut read_own: Vec<(String, Node<Option<u16>>)> = Vec::new();
        // (An item without a word on it is drawn with the model of its name.)
        let unsaid = packs.keys().filter_map(|path| {
            let name = path.strip_prefix("assets/minecraft/models/item/")?.strip_suffix(".json")?;
            let known = flat_picture(name).is_some() && items::item_id(name).is_some() && !packs.contains_key(&format!("assets/minecraft/items/{name}.json"));
            known.then(|| {
                (
                    format!("assets/minecraft/items/{name}.json"),
                    json!({ "model": { "type": "model", "model": format!("item/{name}") } }).to_string().into_bytes(),
                )
            })
        });
        let unsaid: Vec<(String, Vec<u8>)> = unsaid.collect();
        let needed: BTreeSet<&str> =
            stacks.iter().filter_map(needs).filter(|name| !packs.contains_key(&format!("assets/minecraft/items/{name}.json"))).collect();
        let needed: Vec<(String, Vec<u8>)> =
            needed.into_iter().filter_map(|name| Some((format!("{GAMES}{name}.json"), games(&format!("items/{name}.json"))?))).collect();
        for (path, bytes) in packs.iter().chain(unsaid.iter().chain(&needed).map(|(path, bytes)| (path, bytes))) {
            let (path, of_the_games) = path.strip_prefix(GAMES).map_or((path.as_str(), false), |name| (name, true));
            let path = if of_the_games { &format!("assets/minecraft/items/{path}") } else { path };
            let Some((ns, rest)) = path.strip_prefix("assets/").and_then(|p| p.split_once('/')) else { continue };
            let Some((kind, name)) = rest.strip_suffix(".json").and_then(|r| r.split_once('/')) else { continue };
            let id = format!("{ns}:{name}");
            let json = || serde_json::from_slice::<Json>(bytes).unwrap_or_default();
            if kind == "equipment" {
                looks.assets.extend(worn(&json(), &files).map(|have| (id, have)));
                continue;
            }
            // (What the game draws by itself stays as it is on Bedrock.)
            if kind != "items" || !of_the_games && ns == "minecraft" && item_uses::is_the_games_alone(name) {
                continue;
            }
            let v = json();
            let (slots, hands) = (read(&v["model"], "gui", 0), read(&v["model"], "thirdperson_righthand", 0));
            let both = if slots == hands { slots.map(&mut |m| (m.clone(), m.clone())) } else { slots.with(&hands) };
            let node = both.map(&mut |(slot, hand)| {
                // (The game's own look of this very item, or none.)
                let own = |m: &Models| {
                    let same = |id: &str| {
                        let Some(rest) = ["minecraft:item/", "minecraft:block/"].iter().find_map(|of| id.strip_prefix(of)?.strip_prefix(name)) else {
                            return false;
                        };
                        // (Fences, walls, buttons and mushrooms have one of their own for slots; armour has one for each trim.)
                        let its_own = rest.is_empty() || rest == "_inventory" || rest.starts_with('_') && rest.ends_with("_trim");
                        ns == "minecraft" && its_own && !files.has_model(id)
                    };
                    !of_the_games && m.iter().all(|(id, _)| same(id))
                };
                if own(slot) {
                    return None;
                }
                let key = [slot.clone(), if own(hand) { slot.clone() } else { hand.clone() }];
                if let Some(n) = known.get(&key) {
                    return *n;
                }
                let n = (models.len() < MOST_LOOKS).then_some(models.len() as u16);
                models.push(key.clone());
                known.insert(key, n);
                n
            });
            match of_the_games {
                true => read_own.push((name.to_string(), node)),
                false => read_all.push((id, node)),
            }
        }
        if models.len() > MOST_LOOKS {
            log::warn!("plugins: the resource packs have {} looks of items; Bedrock players are told of the first {MOST_LOOKS}", models.len());
            models.truncate(MOST_LOOKS);
        }
        // What of them can be drawn, with new numbers.
        let drawn = in_parts(&models, &|[slot, hand]: &[Models; 2]| {
            let shape = |models: &Models| {
                let all = models.iter().map(|(id, tints)| Shape::read(id, tints, &files)).collect::<Result<Vec<_>, _>>()?;
                Shape::together(all).ok_or_else(|| "it shows nothing".to_string())
            };
            Ok::<_, String>(Look { slot: shape(slot)?, held: if slot == hand { None } else { shape(hand).ok() } })
        });
        let mut notes: BTreeSet<String> = BTreeSet::new();
        let mut shapes = Vec::new();
        let mut now: Vec<Option<u16>> = Vec::new();
        for one in drawn {
            match one {
                Ok(look) => {
                    now.push(Some(shapes.len() as u16));
                    shapes.push(look);
                }
                Err(why) => {
                    now.push(None);
                    notes.insert(why);
                }
            }
        }
        notes.remove("");
        for why in notes.iter().take(5) {
            log::warn!("plugins: Bedrock players see an item of a resource pack as the game has it: {why}");
        }
        if notes.len() > 5 {
            log::warn!("plugins: and {} more like these", notes.len() - 5);
        }
        let mut drawn = |all: Vec<(String, Node<Option<u16>>)>| all.into_iter().map(|(id, node)| (id, node.map(&mut |n| now[(*n)? as usize]))).collect();
        (looks.definitions, looks.of_the_games) = (drawn(read_all), drawn(read_own));
        looks.about = SAYS.map(str::to_string).into();
        looks.definitions.values().chain(looks.of_the_games.values()).for_each(|node| node.about(&mut looks.about));
        Found { files, looks, shapes }
    }

    /// Give them items from `first_id` on. `stacks`: what the data packs are known to give out. `heads`: those of players, and
    /// those with the skins of plugins. The files of Bedrock's pack go to `into`.
    pub fn items(self, stacks: &[ItemStack], heads: [&heads::Known; 2], first_id: i32, into: &mut BTreeMap<String, Vec<u8>>) -> Looks {
        let Found { files, mut looks, mut shapes } = self;
        // What is in bottles, in a colour that the game has no potion of.
        let filled = |s: &ItemStack| looks.look_of_packs(s).is_none().then(|| Some((s.id, bottles::colour(s)?))).flatten();
        let colours: BTreeSet<(u16, [u8; 3])> = stacks.iter().filter_map(filled).collect();
        for (bottle, colour) in colours {
            let model = format!("minecraft:item/{}", items::item(bottle).name);
            match Shape::read(&model, &vec![colour], &files) {
                Ok(slot) if shapes.len() < MOST_LOOKS => {
                    looks.bottles.entry(bottle).or_default().push((colour, shapes.len() as u16));
                    looks.about.insert("potion_contents".into());
                    shapes.push(Look { slot, held: None });
                }
                _ => {}
            }
        }
        let first_head = shapes.len();
        for heads in heads {
            let first = shapes.len();
            shapes.extend(heads.pictures.iter().take(MOST_LOOKS.saturating_sub(first)).map(|skin| Look { slot: Shape::head(skin), held: None }));
            looks.heads.extend(heads.whose.iter().filter(|(_, at)| first + **at < shapes.len()).map(|(whose, at)| (whose.clone(), (first + at) as u16)));
        }
        if first_head < shapes.len() {
            looks.about.insert("profile".into());
        }
        // Which look goes with which ways: those of the packs' own items first, by the order of their names.
        let mut wanted: Vec<(Option<u16>, Ways)> = Vec::new();
        let mut seen = BTreeSet::new();
        let mut want = |key: (Option<u16>, Ways)| {
            if seen.insert(key.clone()) {
                wanted.push(key);
            }
        };
        let mut ids: Vec<&String> = looks.definitions.keys().collect();
        ids.sort();
        let its_base = |id: &str| id.strip_prefix("minecraft:").and_then(items::item_id).filter(|&i| i != 0);
        for id in &ids {
            let Some(base) = its_base(id).filter(|&b| !item_uses::is_the_games_alone(items::item(b).name)) else { continue };
            if let (Some(look), Some(_)) = (looks.definitions[*id].of(&ItemStack::new(base, 1)), flat_picture(items::item(base).name)) {
                looks.usual.insert(base, *look);
            }
        }
        let mut based: BTreeSet<u16> = BTreeSet::new();
        for s in stacks {
            let key = (looks.look(s).filter(|l| looks.usual.get(&s.id) != Some(l)), Ways::of(s, &looks.assets));
            let unusual = is_unusual(s, &key.1);
            if unusual {
                looks.about.extend(["consumable", "max_damage"].map(str::to_string));
            }
            if key.0.is_some() || key.1.asset.is_some() || unusual {
                based.extend(key.0);
                want(key);
            }
        }
        let mut rest: BTreeSet<u16> = BTreeSet::new();
        for id in ids {
            let mut ends = Vec::new();
            looks.definitions[id].ends(&mut ends);
            let base = its_base(id);
            for look in ends.into_iter().flatten() {
                match base {
                    Some(base) if looks.usual.get(&base) == Some(look) => {}
                    Some(base) => {
                        based.insert(*look);
                        want((Some(*look), Ways::of(&ItemStack::new(base, 1), &looks.assets)));
                    }
                    None => _ = rest.insert(*look),
                }
            }
        }
        let head = items::item_id("player_head").map(|i| ItemStack::new(i, 1)).unwrap_or(ItemStack::EMPTY);
        for look in first_head..shapes.len() {
            want((Some(look as u16), Ways::of(&head, &looks.assets)));
        }
        // (A look that is known to belong to nothing may be anything's: a plain thing's.)
        let paper = items::item_id("paper").map(|i| ItemStack::new(i, 1));
        for look in rest.difference(&based) {
            want((Some(*look), Ways::of(paper.as_ref().unwrap_or(&ItemStack::EMPTY), &looks.assets)));
        }
        let mut pictures: Map<String, Json> = Map::new();
        let mut made: BTreeSet<String> = BTreeSet::new();
        let icons = in_parts(&shapes, &|l: &Look| l.slot.icon());
        let sheet = |look: usize| format!("textures/items/flint_look_sheet_{look}");
        let mut things = Vec::new();
        for (look, thing) in in_parts(&shapes, &|l: &Look| l.held().stands(String::new())).into_iter().enumerate() {
            let held = shapes[look].held();
            looks.shown.push(OnDisplay { ways: held.ways(), thing: thing.as_ref().map(|_| things.len() as u16), handheld: held.handheld });
            things.extend(thing.map(|t| Thing { picture: sheet(look), ..t }));
        }
        looks.things = things.len();
        // The looks whose pictures are needed in one file.
        let mut sheets: BTreeSet<usize> = (0..shapes.len()).filter(|l| looks.shown[*l].thing.is_some()).collect();
        into.extend(hand::thing_files(&things));
        for (base, look) in &looks.usual {
            let (info, look) = (items::item(*base), *look as usize);
            let (Some(path), Some(own_id)) = (flat_picture(info.name), crate::bedrock::item_name(*base)) else { continue };
            into.insert(format!("{path}.png"), icons[look].clone());
            // (Several of Java's may be one of Bedrock's.)
            if shapes[look].needs_telling() && info.bedrock_meta == 0 {
                let mut files = Vec::new();
                shapes[look].held().bedrock_files(&format!("flint_look_of_{}", info.name), own_id, &sheet(look), &mut files);
                into.extend(files);
                sheets.insert(look);
            }
        }
        let mut left_out = 0;
        for (look, ways) in wanted {
            let info = items::item(ways.base);
            let id = match i16::try_from(first_id + looks.items.len() as i32) {
                Ok(id) if looks.items.len() < MOST_ITEMS => id,
                _ => {
                    left_out += 1;
                    continue;
                }
            };
            let Some(uses) = item_uses::of_the_games(&ways) else { continue };
            let n = looks.items.len();
            let (name, own_id) = (format!("flint_look_{n}"), format!("flint:look_{n}"));
            let mut files_of_it = Vec::new();
            let shape = look.map(|l| &shapes[l as usize]);
            let held = shape.map(Look::held);
            let icon = match look {
                Some(l) => {
                    let icon = format!("{ICON}{l}");
                    if made.insert(icon.clone()) {
                        into.insert(format!("textures/items/{icon}.png"), icons[l as usize].clone());
                        pictures.insert(icon.clone(), json!({ "textures": format!("textures/items/{icon}") }));
                    }
                    icon
                }
                None => {
                    let icon = format!("flint_own_icon_{}", info.name);
                    let Some(path) = Picture::Item(format!("minecraft:{}", info.name)).bedrock() else { continue };
                    pictures.insert(icon.clone(), json!({ "textures": path }));
                    icon
                }
            };
            // The picture of a layer of what is worn.
            let mut picture = |asset: &str, layer: usize| {
                let Some(have) = looks.assets.get(asset) else { return the_games_picture(asset, layer) };
                // (By a number: consoles take no long paths.)
                let path = format!("textures/models/armor/flint_{}_{}", looks.assets.keys().position(|k| k == asset).unwrap_or(0), layer + 1);
                if have[layer] && made.insert(path.clone()) {
                    into.insert(format!("{path}.png"), worn_picture(asset, layer, &files)?);
                }
                have[layer].then_some(path)
            };
            let asset = ways.asset.as_deref().or((info.name == "elytra").then_some("minecraft:elytra"));
            let worn = match (uses.kind, item_uses::piece_of(ways.worn), asset) {
                (Kind::Armour(piece, look), _, None) => Some((piece, Some(item_uses::bedrock_picture(piece, look)), None)),
                (_, Some(piece), Some(asset)) => {
                    let wings = matches!(piece, ArmourPiece::Chestplate).then(|| picture(asset, WINGS)).flatten();
                    Some((piece, picture(asset, usize::from(matches!(piece, ArmourPiece::Leggings))), wings))
                }
                _ => None,
            };
            match worn {
                Some((_, None, None)) => {}
                Some((piece, armour, on_back)) => {
                    let attachable = wings::attachable(&own_id, piece, armour.as_deref(), on_back.as_deref());
                    files_of_it.push((format!("attachables/{name}.json"), attachable.to_string().into_bytes()));
                    if armour.is_some() && on_back.is_some() {
                        files_of_it.push((wings::LOOKS_CONTROLLER_FILE.into(), wings::controller().to_string().into_bytes()));
                    }
                }
                None => {
                    let telling = |l: &&Look| l.needs_telling() || ways.worn == slot::HEAD;
                    if let (Some(shape), Some(look)) = (shape.filter(telling), look) {
                        shape.held().bedrock_files(&name, &own_id, &sheet(look as usize), &mut files_of_it);
                        sheets.insert(look as usize);
                    }
                }
            }
            into.extend(files_of_it);
            looks.first.entry(look).or_insert(n);
            looks.items.push(Item {
                id: own_id,
                display: info.display.to_string(),
                max_stack: ways.most,
                handheld: held.map_or_else(|| shape::is_held(info.name), |s| s.handheld),
                glint: false,
                bedrock_id: id,
                icon,
                plant: false,
                bucket: false,
                block: None,
                uses: Some(uses),
                java: Vec::new(),
                song: None,
                disc: OnceLock::new(),
                behaviour: String::new(),
            });
            looks.bases.push(ways.base);
            looks.by.insert((look, ways), n);
        }
        if left_out > 0 {
            log::warn!("plugins: {left_out} looks of items are not told to Bedrock players: there are more than {MOST_ITEMS}");
        }
        let sheets: Vec<usize> = sheets.into_iter().collect();
        let drawn = in_parts(&sheets, &|l: &usize| shapes[*l].held().sheet());
        into.extend(sheets.iter().zip(drawn).map(|(l, png)| (format!("{}.png", sheet(*l)), png)));
        if !pictures.is_empty() {
            let list = json!({ "resource_pack_name": "vanilla", "texture_name": "atlas.items", "texture_data": pictures }).to_string().into_bytes();
            let path = "textures/item_texture.json";
            let both = into.get(path).and_then(|have| joined(path, have, &list));
            into.insert(path.into(), both.unwrap_or(list));
        }
        looks
    }
}

/// The same done with each on several cores, in their order.
pub fn in_parts<T: Sync, R: Send>(all: &[T], f: &(dyn Fn(&T) -> R + Sync)) -> Vec<R> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let part = all.len().div_ceil(cores).max(1);
    std::thread::scope(|scope| {
        let parts: Vec<_> = all.chunks(part).map(|part| scope.spawn(move || part.iter().map(f).collect::<Vec<R>>())).collect();
        parts.into_iter().flat_map(|p| p.join().expect("a look is drawn")).collect()
    })
}

/// Which layers of what is worn have pictures, if any.
fn worn(v: &Json, files: &Files) -> Option<[bool; 3]> {
    let have = LAYERS.map(|layer| v["layers"][layer][0]["texture"].as_str().is_some_and(|t| files.picture(&drawn(layer, t)).is_some()));
    have.contains(&true).then_some(have)
}

fn drawn(layer: &str, texture: &str) -> String {
    let texture = full(texture);
    let (ns, name) = texture.split_once(':').unwrap_or_default();
    format!("{ns}:entity/equipment/{layer}/{name}")
}

/// The picture of one of the `LAYERS` of what is worn, what is drawn over one another in one.
fn worn_picture(asset: &str, layer: usize, files: &Files) -> Option<Vec<u8>> {
    let layer = LAYERS[layer];
    let (ns, name) = asset.split_once(':')?;
    let v: Json = serde_json::from_slice(files.packs.get(&format!("assets/{ns}/equipment/{name}.json"))?).ok()?;
    let mut out = None;
    for one in v["layers"][layer].as_array()? {
        let Some(picture) = one["texture"].as_str().and_then(|t| files.picture(&drawn(layer, t))) else { continue };
        out = Some(match out {
            None => picture,
            Some(under) => shape::over(under, &picture),
        });
    }
    out.map(|i| i.encode_png())
}

/// Whether a file of a resource pack of Java's says what items or what is worn look like, by its path below `assets/`.
pub fn is_told_of(path: &str) -> bool {
    (matches!(path.split('/').nth(1), Some("items" | "equipment")) || path.starts_with("minecraft/models/item/")) && path.ends_with(".json")
}

/// What the names of definitions of the game's own begin with, among the files of the packs.
const GAMES: &str = "game:";

/// The game's own pictures by their name (`item/stick`), each asked for once, its models (`block/anvil.json`) and the definitions
/// of its items (`items/anvil.json`).
pub fn games() -> impl Fn(&str) -> Option<Vec<u8>> + Sync {
    let known: Mutex<HashMap<String, Option<Vec<u8>>>> = Mutex::default();
    let (models, definitions) = (OnceLock::<HashMap<String, String>>::new(), OnceLock::<HashMap<String, String>>::new());
    move |id| {
        if let Some(name) = id.strip_suffix(".json") {
            let read = |all: Result<Vec<(String, String)>, String>| {
                all.map_err(|e| log::warn!("plugins: what packs make from the game's own models and items may look wrong to Bedrock players: {e}"))
                    .unwrap_or_default()
                    .into_iter()
                    .collect()
            };
            let all = match name.strip_prefix("items/") {
                Some(name) => (definitions.get_or_init(|| read(crate::vanilla::client::items())), name),
                None => (models.get_or_init(|| read(crate::vanilla::client::models())), name),
            };
            return Some(all.0.get(all.1)?.clone().into_bytes());
        }
        if let Some(have) = known.lock().get(id) {
            return have.clone();
        }
        let found = crate::vanilla::client::find(id, true).ok().flatten();
        known.lock().insert(id.to_string(), found.clone());
        found
    }
}

/// The looks that the plugins' resource packs have, if any; their items get the ids from `first_id` on. `sent`: players on
/// Bedrock get a pack anyway.
pub fn make(packs: &mut Extra, skins: &[OwnSkin], first_id: i32, sent: bool) -> Option<Looks> {
    let mut stacks = given::stacks();
    if given::plugins_fill() {
        stacks.extend(bottles::usual());
    }
    let has_looks = packs.java.keys().filter_map(|path| path.strip_prefix("assets/")).any(is_told_of) || stacks.iter().any(is_to_be_told);
    // (Heads that data packs give out are worth a pack; those of players come along with one.)
    let given: Vec<mannequin::Lookup> = stacks.iter().filter_map(heads::profile).collect();
    let none = heads::Known::default();
    let heads = if sent || has_looks || !given.is_empty() { heads::known(given) } else { &none };
    let mut own = heads::Known::default();
    for s in skins.iter().filter(|_| sent || has_looks || !heads.pictures.is_empty()) {
        if let Some(whole) = Image::decode_png(&s.skin.png).ok().and_then(|i| crate::skin::image::java_skin(&i)) {
            own.whose.insert(s.skin.texture.clone(), own.pictures.len());
            own.pictures.push(whole);
        }
    }
    if !has_looks && heads.pictures.is_empty() && own.pictures.is_empty() && !(sent && stacks.iter().any(|s| bottles::colour(s).is_some())) {
        return None;
    }
    let games = games();
    let found = Found::read(&packs.java, &games, &stacks);
    let looks = found.items(&stacks, [heads, &own], first_id, &mut packs.bedrock);
    (!looks.is_empty()).then_some(looks)
}

/// The game's own item that a stack looks like by its `item_model` alone (`stick[item_model="minecraft:diamond"]`), if
/// Bedrock's players can be sent that one in its place: neither does anything that their game has to know of.
pub fn instead(s: &ItemStack) -> Option<u16> {
    s.components.as_ref()?;
    let name = s.component("item_model")?.as_str()?.strip_prefix("minecraft:")?;
    let other = items::item_id(name).filter(|&i| i != 0 && i != s.id)?;
    let info = items::item(other);
    let quiet = info.class == "Item" && info.block == items::NONE && info.food.is_none() && info.equip_slot == slot::NONE && info.max_damage == 0;
    (quiet && item_uses::does_nothing(s.info().name) && s.consume_ticks().is_none() && Ways::of(s, &BTreeMap::new()).worn == slot::NONE).then_some(other)
}

/// How a display shows a stack that looks like none of the game's own items.
pub fn on_display(s: &ItemStack) -> Option<&'static OnDisplay> {
    content::get()?.item_looks.as_ref()?.on_display(s)
}

/// How many things of Flint's own entity there are (`bedrock::hand`).
pub fn things() -> usize {
    content::get().and_then(|c| c.item_looks.as_ref()).map_or(0, |l| l.things)
}

/// Where Bedrock's pack has the picture of such an item, if it is not that of the item of the game's.
pub fn own_picture(look: &Item) -> Option<String> {
    look.icon.starts_with(ICON).then(|| format!("textures/items/{}", look.icon))
}

/// As what Bedrock's players are sent a stack that looks like none of the game's own items.
pub fn of(s: &ItemStack) -> Option<&'static Item> {
    s.components.as_ref()?;
    content::get()?.item_looks.as_ref()?.of(s)
}
