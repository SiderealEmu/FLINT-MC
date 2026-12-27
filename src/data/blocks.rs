//! Block state and biome registries, decoded once from the embedded assets.
#![allow(dead_code)] // registry data used by later gameplay milestones

use std::collections::HashMap;
use std::sync::OnceLock;

static BLOCKS_BIN: &[u8] = include_bytes!("../../assets/blocks.bin");
static BLOCKINFO_BIN: &[u8] = include_bytes!("../../assets/blockinfo.bin");
static BIOMES_BIN: &[u8] = include_bytes!("../../assets/biomes.bin");

pub struct Property {
    pub name: &'static str,
    pub values: Vec<&'static str>,
}

/// Where a property's value stands among its values, which `values` are all of (vanilla
/// `Property.getValue` and the order of what it gives). None if it is no value of it.
fn value_place(values: &[&str], v: &str) -> Option<i32> {
    // `Direction`'s own order, whatever the property's is.
    const DIRECTIONS: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
    let at = |l: &[&str]| l.iter().position(|x| *x == v).map(|i| i as i32);
    if let (Ok(low), Ok(high)) = (values[0].parse::<i32>(), values[values.len() - 1].parse::<i32>()) {
        return v.parse().ok().filter(|v| (low..=high).contains(v));
    }
    let place = at(values)?;
    Some(match values {
        ["true", "false"] => 1 - place,
        _ if values.iter().all(|v| DIRECTIONS.contains(v)) => at(&DIRECTIONS)?,
        _ => place,
    })
}

/// Whether a property has value `v` (vanilla `StatePropertiesPredicate.ExactMatcher`).
pub fn value_is(values: &[&str], have: &str, v: &str) -> bool {
    have == v || value_place(values, v).is_some_and(|p| Some(p) == value_place(values, have))
}

/// Whether a property's value is from `low` to `high` (vanilla
/// `StatePropertiesPredicate.RangedMatcher`): never, if one of them is no value of it.
pub fn value_between(values: &[&str], have: &str, low: Option<&str>, high: Option<&str>) -> bool {
    let Some(have) = value_place(values, have) else { return false };
    low.is_none_or(|v| value_place(values, v).is_some_and(|v| have >= v)) && high.is_none_or(|v| value_place(values, v).is_some_and(|v| have <= v))
}

pub struct BlockDef {
    /// Without the `minecraft:` prefix.
    pub name: &'static str,
    pub base: u16,
    pub default: u16,
    /// In state-id radix order (the last property varies fastest).
    pub props: Vec<Property>,
}

impl BlockDef {
    pub fn state_count(&self) -> u16 {
        self.props.iter().map(|p| p.values.len() as u16).product()
    }

    /// The state with the given properties; those not given are as in the default state.
    pub fn state<'a>(&self, props: impl Fn(&str) -> Option<&'a str>) -> u16 {
        let mut idx: u32 = 0;
        let default_idx = (self.default - self.base) as u32;
        let mut radix: u32 = self.state_count() as u32;
        for p in &self.props {
            radix /= p.values.len() as u32;
            let def_val = (default_idx / radix) % p.values.len() as u32;
            let v = props(p.name).and_then(|v| p.values.iter().position(|x| *x == v)).map(|i| i as u32).unwrap_or(def_val);
            idx += v * radix;
        }
        self.base + idx as u16
    }

    /// The block's full id: `minecraft:stone`, or a plugin block's own `gems:ruby_block`.
    pub fn id(&self) -> std::borrow::Cow<'static, str> {
        if self.name.contains(':') { self.name.into() } else { format!("minecraft:{}", self.name).into() }
    }
}

/// A block a plugin adds (`plugin::content`). It is a block of its own in every table:
/// its rows start as copies of a vanilla block's, its template, and then take the facts
/// given here. It comes after every vanilla block, and its states (one, or one for each
/// way it can be turned and each value its own property has) after every vanilla state.
#[derive(Clone, Debug)]
pub struct Custom {
    /// The full id with its namespace: `gems:ruby_block`.
    pub name: &'static str,
    /// The vanilla block it starts as a copy of: one without properties, such as `stone`.
    pub template: &'static str,
    /// Its own hardness (the template's when None).
    pub hardness: Option<f32>,
    /// How well it stands up to explosions (the template's when None).
    pub blast_resistance: Option<f32>,
    /// The light it gives off, 0 to 15 (the template's when None).
    pub emission: Option<u8>,
    /// The tool that mines it fast: `pickaxe`, `axe`, `shovel` or `hoe` (None: no tool
    /// helps). It is in that tool's `mineable/` tag and in none of its template's tags.
    pub tool: Option<&'static str>,
    /// The least tool material that mines it: 0 any, 1 stone, 2 iron, 3 diamond.
    pub tier: u8,
    /// It drops nothing unless mined with a fitting tool.
    pub requires_tool: bool,
    /// Its loot table, a data-pack path like vanilla's `blocks/stone` ("" drops nothing).
    pub loot: &'static str,
    /// Whether it can be turned, and so which property its states have. (Stairs, doors, rails and
    /// the like have vanilla's properties in place of that and of any of their own.)
    pub turn: Turn,
    /// Whether it is a solid cube to look at, or lets sight and light through.
    pub look: Look,
    /// What one walks against and points at. Only a block light goes through can be
    /// anything but a cube.
    pub shape: Shape,
    /// Fire and lava never set it alight, though its template burns.
    pub fireproof: bool,
    /// The items it holds, if it holds any.
    pub holds: Option<Holds>,
    /// It has a block entity though it holds no items: plugins keep data on it.
    pub keeps_data: bool,
    /// The properties of its own it has.
    pub own: &'static [OwnProperty],
    /// The places it takes besides its own, if it takes more than one (see `places`). The last of
    /// `own` is then the property that says which of them a state stands in.
    pub places: &'static [[i8; 3]],
    /// Where one sits on it: how far from the corner of its own place, in blocks, and by how many
    /// degrees whoever sits there is turned from the block's front.
    pub seats: &'static [[f64; 4]],
    /// The light it gives off with each way to combine their values (see `Stand::value`),
    /// where that is not the block's own. Empty when it is always that.
    pub lights: &'static [Option<u8>],
    /// Water can fill the rest of its place, as it does with a vanilla slab (never of a
    /// solid cube).
    pub waterlogs: bool,
    /// How it lives, if it is a plant (its shape is then `Shape::Plant` or `Shape::TallPlant`).
    pub plant: Option<Plant>,
    /// How it grows by itself, if it does.
    pub growth: Option<Growth>,
    /// The tree it turns into once it has grown, if it is a sapling.
    pub sapling: Option<Sapling>,
    /// It is leaves, which go away far from any trunk. One whose own property `persistent`
    /// says `true` stays: so do those a player places.
    pub decays: bool,
    /// How it flows, if it is a liquid (its shape is then `Shape::Fluid`).
    pub fluid: Option<Fluid>,
    /// One climbs up and down in it, as on a ladder: a chain or a plant can say so, and a ladder
    /// need not.
    pub climbs: bool,
    /// What it sounds like, if not like its template.
    pub sounds: Option<&'static super::sounds::Said>,
}

/// The vanilla block a plugin's plants start as copies of: with its class they stand, break
/// and are washed away as flowers do.
pub const PLANT_TEMPLATE: &str = "dandelion";

/// The one its leaves start as copies of: it has no properties, and sounds, burns and is cut as
/// leaves are.
pub const LEAVES_TEMPLATE: &str = "dried_kelp_block";

/// What there is to say of a plugin block that is a plant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plant {
    /// The blocks and `#tags` it can stand on, with their namespaces. Empty: what flowers
    /// stand on.
    pub grows_on: &'static [&'static str],
    /// Another block can be put in its place, as in that of short grass.
    pub replaceable: bool,
    /// What bone meal does to one that neither grows nor is a sapling.
    pub bone_meal: Option<Fed>,
}

/// What bone meal makes of a plugin's plant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fed {
    /// Its item drops once more, as with vanilla's rose bush.
    Another,
    /// It turns into another plant, by its id, as short grass into tall grass.
    Into(&'static str),
}

/// How a plugin block grows: at random ticks a property of its own goes from one of its
/// values to the next, until it has the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Growth {
    pub property: &'static str,
    /// One in this many random ticks lets it grow.
    pub one_in: u32,
    /// The least light it grows in.
    pub light: u8,
    /// Bone meal helps.
    pub bone_meal: bool,
}

/// What a plugin's sapling turns into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sapling {
    /// Its trees, and how often each is taken next to the others.
    pub trees: &'static [(Tree, i32)],
    /// What four of them in a square turn into.
    pub big: &'static [(Tree, i32)],
    /// One in this many random ticks makes it grow.
    pub one_in: u32,
    /// The least light it grows in.
    pub light: u8,
    /// Bone meal helps.
    pub bone_meal: bool,
}

/// How a plugin's liquid flows, and what becomes of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fluid {
    /// How many ticks pass before it flows on by a block.
    pub pace: u16,
    /// How many blocks it flows away from a source on level ground, 0 to 7.
    pub reach: u8,
    /// A place between two sources becomes one, as with water.
    pub renews: bool,
    /// What it turns into where it meets other fluids: those by their ids, with a block's.
    pub hardens: &'static [(&'static str, &'static str)],
}

/// A plugin's liquid that has more of itself on top says so with its `level`, one that vanilla's
/// liquids never have: it is then drawn as high as a block.
pub const COVERED: &str = "9";

/// The plugins' liquids by their ids, each with its first state (a source).
pub fn fluids() -> &'static [(&'static Custom, u16)] {
    static T: OnceLock<Vec<(&'static Custom, u16)>> = OnceLock::new();
    T.get_or_init(|| {
        let r = registry();
        let base = |c: &Custom| r.block(c.name).map(|b| b.base);
        r.custom().filter(|(c, ..)| c.body().shape == Shape::Fluid).filter_map(|(c, ..)| Some((c, base(c)?))).collect()
    })
}

/// A tree, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tree {
    /// A feature of the game's or of a data pack's: `minecraft:cherry`.
    Feature(&'static str),
    /// A template: `gems:ruby_tree`.
    Template(&'static str),
}

/// The plugin block of this state (None for vanilla's blocks).
pub fn custom_of(state: u16) -> Option<&'static Custom> {
    let r = registry();
    if r.is_custom(state) { custom(r.block_of(state).name) } else { None }
}

/// The property that says whether a plugin's leaves stay where they are.
pub const PERSISTENT: &str = "persistent";

/// Whether these are a plugin's leaves that go away far from a trunk.
pub fn may_decay(state: u16) -> bool {
    custom_of(state).is_some_and(|c| c.decays) && registry().prop(state, PERSISTENT) != Some("true")
}

/// How the plugin block of this state grows, if it does (None for vanilla's blocks).
pub fn growth_of(state: u16) -> Option<&'static Growth> {
    custom_of(state)?.growth.as_ref()
}

/// The values a plugin block of this state grows through, and which of them it has. None when
/// it does not grow by itself.
fn growing(state: u16) -> Option<(&'static Growth, &'static [&'static str], usize)> {
    let (g, r) = (growth_of(state)?, registry());
    let values = &r.block_of(state).props.iter().find(|p| p.name == g.property)?.values[..];
    let now = r.prop(state, g.property)?;
    Some((g, values, values.iter().position(|v| *v == now)?))
}

/// How many steps such a block has to grow in all.
pub fn steps_to_grow(state: u16) -> Option<usize> {
    growing(state).map(|(_, values, _)| values.len() - 1)
}

/// The state it has when it has grown some steps on, at most to its last value. None when it
/// has that already, or does not grow.
pub fn grown(state: u16, steps: usize) -> Option<u16> {
    let (g, values, at) = growing(state)?;
    let to = (at + steps).min(values.len() - 1);
    (to != at).then(|| registry().with_prop(state, g.property, values[to]))
}

/// Whether the plugin plant of this state can stand on `ground`. None for every other block,
/// and for a plant that stands where flowers do.
pub fn stands_on(state: u16, ground: u16) -> Option<bool> {
    let r = registry();
    if !r.is_custom(state) {
        return None;
    }
    let on = custom(r.block_of(state).name)?.plant.filter(|p| !p.grows_on.is_empty())?.grows_on;
    let block = r.block_index(ground);
    Some(on.iter().any(|what| match what.strip_prefix('#') {
        Some(tag) => super::items::tags().block(tag).is_some_and(|members| members.contains(block)),
        None => r.blocks[block as usize].name == strip(what),
    }))
}

/// A property of a plugin block's own, beside the way it is turned: `lit`, `age`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnProperty {
    pub name: &'static str,
    /// Its values. A block is placed with the first.
    pub values: &'static [&'static str],
}

/// The most slots a plugin block can have for items.
pub const MAX_SLOTS: usize = 54;

/// The items a plugin block holds. Its block entity's type is the block's own id
/// (`gems:crusher`), which no client is told of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holds {
    /// How many slots it has (1 to `MAX_SLOTS`).
    pub slots: u8,
    /// Whoever uses the block sees its slots, in rows of nine.
    pub opens: bool,
    /// The slots hoppers put items in and take them from, one bit each.
    pub takes: u64,
    pub gives: u64,
}

impl Holds {
    pub fn takes_in(&self, slot: usize) -> bool {
        slot < MAX_SLOTS && self.takes >> slot & 1 != 0
    }

    pub fn gives_from(&self, slot: usize) -> bool {
        slot < MAX_SLOTS && self.gives >> slot & 1 != 0
    }
}

/// The items the plugin block of this name holds, with its name for as long as the server
/// runs. None for vanilla's blocks, whose names here have no namespace.
pub fn holds(name: &str) -> Option<(&'static str, &'static Holds)> {
    let c = custom(name)?;
    Some((c.name, c.holds.as_ref()?))
}

/// The type of the block entity the plugin block of this name has (its own id), if it has one.
pub fn block_entity_of(name: &str) -> Option<&'static str> {
    custom(name).filter(|c| c.holds.is_some() || c.keeps_data).map(|c| c.name)
}

pub fn custom(name: &str) -> Option<&'static Custom> {
    if !name.contains(':') {
        return None;
    }
    let list = custom_list();
    Some(&list[list.binary_search_by(|c| c.name.cmp(name)).ok()?])
}

impl Custom {
    /// The way its values are combined (`Stand::value`) once a property of its own has the
    /// value after the one it has with `value`. None when that is the last one.
    fn next_value(&self, value: usize, property: &str) -> Option<usize> {
        let at = self.own.iter().position(|p| p.name == property)?;
        let follow: usize = self.own[at + 1..].iter().map(|p| p.values.len()).product();
        (value / follow % self.own[at].values.len() + 1 < self.own[at].values.len()).then_some(value + follow)
    }

    /// What a property of its own says where its values are combined this way.
    fn own_value(&self, value: usize, property: &str) -> Option<&'static str> {
        let at = self.own.iter().position(|p| p.name == property)?;
        let follow: usize = self.own[at + 1..].iter().map(|p| p.values.len()).product();
        Some(self.own[at].values[value / follow % self.own[at].values.len()])
    }

    pub fn body(&self) -> Body {
        Body {
            look: self.look,
            shape: if self.look.open() { self.shape } else { Shape::Cube },
            turn: self.turn,
            values: self.own.iter().map(|p| p.values.len() as u16).product(),
            parts: 1 + self.places.len() as u8,
            wet: self.waterlogs && self.look.open(),
            climbs: self.climbs || self.shape == Shape::Ladder,
        }
    }
}

/// How a plugin block stands in the world: what decides which vanilla state it has the form
/// of, and which one a Java client is shown for it (`java_blocks`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Body {
    pub look: Look,
    pub shape: Shape,
    pub turn: Turn,
    /// How many ways there are to combine the values of its own properties (none: 1, or 0), its
    /// places among them.
    pub values: u16,
    /// How many places it takes (1, or 0 for one).
    pub parts: u8,
    /// Whether it can stand in water.
    pub wet: bool,
    /// Whether one climbs in it.
    pub climbs: bool,
}

/// What one state of a plugin block says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stand {
    /// The way the block is turned (an index into its turn's values).
    pub way: usize,
    /// The values its own properties have, as one number: those of the last property follow
    /// each other, then the one before it goes on by one (0 without any).
    pub value: usize,
    /// Whether it stands in water.
    pub wet: bool,
}

impl Body {
    /// How many states a block has that stands so: one for each way and value, and each of
    /// those in water too if it can stand in it.
    pub fn states(self) -> usize {
        match self.shape.properties() {
            Some(all) => all.iter().map(|(_, values)| values.len()).product(),
            None => self.turn.states() * self.values.max(1) as usize * self.waters(),
        }
    }

    /// What one of its states says. The states of a way follow each other, and in them
    /// those of a value: dry, then in water. (Each state of a block with the states of
    /// vanilla's is a way of its own, by vanilla's order.)
    pub fn stand(self, state: usize) -> Stand {
        if self.shape.properties().is_some() {
            return Stand { way: state, value: 0, wet: self.shape.says(state, "waterlogged") == "true" };
        }
        let (rest, water) = (state / self.waters(), state % self.waters());
        let values = self.values.max(1) as usize;
        Stand { way: rest / values, value: rest % values, wet: water == 1 }
    }

    fn waters(self) -> usize {
        1 + self.wet as usize
    }

    /// Which of its places it stands in with one of the values (`Stand::value`): the property that
    /// says so is the last of its own. 0 is the place it was put at, where all of it is drawn on
    /// Java.
    pub fn part(self, value: usize) -> usize {
        value % self.parts.max(1) as usize
    }

    /// The axis (0 x, 1 y, 2 z) a block runs along in one of its ways: a log's, or the line
    /// a block faces along. Upright for one that does not turn.
    pub fn axis(self, way: usize) -> usize {
        match self.turn.property().map_or("y", |(_, values, _)| values[way]) {
            "x" | "east" | "west" => 0,
            "z" | "north" | "south" => 2,
            _ => 1,
        }
    }

    /// The vanilla state with the form of one of the states of a fence, wall or pane, whatever that
    /// is made of. (It asks the registry.)
    pub fn form_state(self, state: usize) -> u16 {
        let r = registry();
        if !self.shape.is_formed_apart() {
            let kin = self.shape.kin("stone").and_then(|name| r.block(name));
            return kin.map_or(0, |kin| kin.base + state as u16);
        }
        let (name, props) = self.form(self.stand(state));
        r.state(name, |k| props.iter().find(|p| p.0 == k).map(|p| p.1)).unwrap_or(0)
    }

    /// The vanilla block, and the properties of its state, with the form a block that light
    /// goes through has in one of its states. A smaller shape has the form of the very block
    /// a Java client is shown for it, so that both ends agree on every edge of it.
    fn form(self, stand: Stand) -> (&'static str, Vec<(&'static str, &'static str)>) {
        let wet = ("waterlogged", if stand.wet { "true" } else { "false" });
        match self.shape {
            // (Glass cannot stand in water: `registry` and the tables of fluids add it.)
            Shape::Cube => (WINDOW, Vec::new()),
            Shape::Slab => ("sculk_sensor", vec![("sculk_sensor_phase", "inactive"), ("power", "0"), wet]),
            Shape::Rod => ("lightning_rod", vec![("facing", ["east", "up", "south"][self.axis(stand.way)]), ("powered", "false"), wet]),
            Shape::Plant => ("sugar_cane", vec![("age", "0")]),
            Shape::Thin => (FLAT, vec![("power", "0")]),
            // As the vine a Java client is shown, which nobody bumps into: one leans on the wall
            // behind it.
            Shape::Ladder => ("cave_vines", vec![("age", "0"), ("berries", "false")]),
            Shape::Panel => {
                let facing = self.turn.property().map_or("north", |(_, values, _)| values[stand.way]);
                ("oak_shelf", vec![("facing", facing), ("powered", "false"), ("side_chain", "unconnected"), wet])
            }
            Shape::Fence | Shape::Wall => {
                // As the walls without a post that a Java client is shown for them, and one that
                // joins nothing as a rod that stands: only real walls can be a post by themselves.
                if self.shape.joins(stand.way) == [false; 4] {
                    return ("lightning_rod", vec![("facing", "up"), ("powered", "false"), wet]);
                }
                let height = |side| match self.shape.says(stand.way, side) {
                    "true" => "low",
                    "false" => "none",
                    height => height,
                };
                let mut props = vec![("up", "false"), wet];
                props.extend(SIDES.map(|side| (side, height(side))));
                ("cobblestone_wall", props)
            }
            // (Theirs is that of `Shape::kin`, state by state.)
            Shape::Stairs
            | Shape::Halves
            | Shape::Door(_)
            | Shape::Trapdoor(_)
            | Shape::Gate
            | Shape::Pane
            | Shape::Plate(_)
            | Shape::Rail(_)
            | Shape::TallPlant
            | Shape::Fluid
            | Shape::Chain
            | Shape::Lantern
            | Shape::Button(_)
            | Shape::Lever
            | Shape::Bed(_) => ("air", Vec::new()),
            Shape::Torch => match self.turn.property().map_or("up", |(_, values, _)| values[stand.way]) {
                "up" => ("torch", Vec::new()),
                facing => ("wall_torch", vec![("facing", facing)]),
            },
        }
    }
}

/// What a plugin block that light goes through takes up of its place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Shape {
    #[default]
    Cube,
    /// The lower half.
    Slab,
    /// A quarter of a block thick, through the middle, along the way the block stands.
    Rod,
    /// A plant: two crossed sheets that nobody bumps into.
    Plant,
    /// A plant two blocks high, with the states of vanilla's.
    TallPlant,
    /// Stairs with the states of vanilla's, which decide by themselves how they stand and
    /// which corners they make.
    Stairs,
    /// A slab with the states of vanilla's: the lower half, the upper, or both.
    Halves,
    /// A door with the states of vanilla's: two blocks high, on a hinge.
    Door(Opens),
    /// A trapdoor with the states of vanilla's.
    Trapdoor(Opens),
    /// A fence gate with the states of vanilla's.
    Gate,
    /// A fence with the states of vanilla's: which of the four sides it goes on to.
    Fence,
    /// A wall with the states of vanilla's: how high it goes on to each side, and whether it
    /// has a post.
    Wall,
    /// A pane, as of glass or iron bars, with the states of vanilla's.
    Pane,
    /// A sheet on the ground, a sixteenth of a block high, that nobody bumps into: a pad, a cloth.
    Thin,
    /// A pressure plate with the states of vanilla's.
    Plate(Presses),
    /// A rail with the states of vanilla's.
    Rail(Rails),
    /// A liquid with the states of vanilla's.
    Fluid,
    /// A ladder with the states of vanilla's.
    Ladder,
    /// A chain with the states of vanilla's: it runs along an axis.
    Chain,
    /// A lantern with the states of vanilla's: it stands or hangs.
    Lantern,
    /// A board on a wall, as deep as vanilla's shelves, that turns as any block may.
    Panel,
    /// A button with the states of vanilla's.
    Button(Clicks),
    /// A lever with the states of vanilla's.
    Lever,
    /// A torch that stands on the ground or leans from a wall, by the way it faces
    /// (`Turn::Standing`): one block, where vanilla has two.
    Torch,
    /// A bed with the states of vanilla's, which has two halves. It is like vanilla's of a colour,
    /// by the number both editions give that (white is 0).
    Bed(u8),
}

/// The four sides a fence, a wall or a pane can go on to, clockwise from the north.
pub const SIDES: [&str; 4] = ["north", "east", "south", "west"];

/// Which of vanilla's doors and trapdoors a plugin's one opens and sounds like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Opens {
    /// By hand, as wood does.
    Wood,
    /// By hand, as copper does.
    Copper,
    /// By redstone alone, as iron does.
    Iron,
}

/// Which of vanilla's pressure plates a plugin's one is pressed like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Presses {
    /// By anything at all, as one of wood.
    Anything,
    /// By players and mobs, as one of stone.
    Beings,
    /// By anything, with a signal as strong as there is much on it, as the one of gold.
    Count,
}

/// Which of vanilla's buttons a plugin's one works and sounds like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Clicks {
    /// As one of wood: it stays in for a second and a half, and arrows press it.
    Wood,
    /// As one of stone: for a second, by hand alone.
    Stone,
}

/// Which of vanilla's rails a plugin's one works like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rails {
    /// The plain one, which goes round corners.
    Plain,
    Powered,
    Activator,
    Detector,
}

/// The properties of vanilla's stairs, with their values, in the order of their states.
const STAIRS: &[(&str, &[&str])] = &[
    ("facing", &["north", "south", "west", "east"]),
    ("half", &["top", "bottom"]),
    ("shape", &["straight", "inner_left", "inner_right", "outer_left", "outer_right"]),
    ("waterlogged", &["true", "false"]),
];

/// Those of vanilla's slabs.
const HALVES: &[(&str, &[&str])] = &[("type", &["top", "bottom", "double"]), ("waterlogged", &["true", "false"])];

/// Those of its doors, trapdoors and fence gates.
const DOOR: &[(&str, &[&str])] = &[
    ("facing", &["north", "south", "west", "east"]),
    ("half", &["upper", "lower"]),
    ("hinge", &["left", "right"]),
    ("open", &["true", "false"]),
    ("powered", &["true", "false"]),
];
const TRAPDOOR: &[(&str, &[&str])] = &[
    ("facing", &["north", "south", "west", "east"]),
    ("half", &["top", "bottom"]),
    ("open", &["true", "false"]),
    ("powered", &["true", "false"]),
    ("waterlogged", &["true", "false"]),
];
const GATE: &[(&str, &[&str])] =
    &[("facing", &["north", "south", "west", "east"]), ("in_wall", &["true", "false"]), ("open", &["true", "false"]), ("powered", &["true", "false"])];

/// Those of its fences and panes, and of its walls.
const FENCE: &[(&str, &[&str])] = &[
    ("east", &["true", "false"]),
    ("north", &["true", "false"]),
    ("south", &["true", "false"]),
    ("waterlogged", &["true", "false"]),
    ("west", &["true", "false"]),
];
const WALL: &[(&str, &[&str])] = &[
    ("east", &["none", "low", "tall"]),
    ("north", &["none", "low", "tall"]),
    ("south", &["none", "low", "tall"]),
    ("up", &["true", "false"]),
    ("waterlogged", &["true", "false"]),
    ("west", &["none", "low", "tall"]),
];

/// The one of its liquids: 0 is a source, 1 to 7 is how far it has flowed, and 8 falls.
const FLUID: &[(&str, &[&str])] = &[("level", &["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"])];

/// Those of its ladders, chains and lanterns.
const LADDER: &[(&str, &[&str])] = &[("facing", &["north", "south", "west", "east"]), ("waterlogged", &["true", "false"])];
const CHAIN: &[(&str, &[&str])] = &[("axis", &["x", "y", "z"]), ("waterlogged", &["true", "false"])];
const LANTERN: &[(&str, &[&str])] = &[("hanging", &["true", "false"]), ("waterlogged", &["true", "false"])];

/// Those of its buttons and levers.
const BUTTON: &[(&str, &[&str])] =
    &[("face", &["floor", "wall", "ceiling"]), ("facing", &["north", "south", "west", "east"]), ("powered", &["true", "false"])];

/// Those of its beds.
const BED: &[(&str, &[&str])] = &[("facing", &["north", "south", "west", "east"]), ("occupied", &["true", "false"]), ("part", &["head", "foot"])];

/// Its beds, by the number of their colour.
const BEDS: [&str; 16] = [
    "white_bed",
    "orange_bed",
    "magenta_bed",
    "light_blue_bed",
    "yellow_bed",
    "lime_bed",
    "pink_bed",
    "gray_bed",
    "light_gray_bed",
    "cyan_bed",
    "purple_bed",
    "blue_bed",
    "brown_bed",
    "green_bed",
    "red_bed",
    "black_bed",
];

/// The one of its plants two blocks high.
const TALL_PLANT: &[(&str, &[&str])] = &[("half", &["upper", "lower"])];

/// Those of its pressure plates, and of the ones that count.
const PLATE: &[(&str, &[&str])] = &[("powered", &["true", "false"])];
const COUNTING_PLATE: &[(&str, &[&str])] = &[("power", &["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"])];

/// Those of its plain rails, and of the others, which go round no corners.
const RAIL: &[(&str, &[&str])] = &[
    (
        "shape",
        &[
            "north_south",
            "east_west",
            "ascending_east",
            "ascending_west",
            "ascending_north",
            "ascending_south",
            "south_east",
            "south_west",
            "north_west",
            "north_east",
        ],
    ),
    ("waterlogged", &["true", "false"]),
];
const STRAIGHT_RAIL: &[(&str, &[&str])] = &[
    ("powered", &["true", "false"]),
    ("shape", &["north_south", "east_west", "ascending_east", "ascending_west", "ascending_north", "ascending_south"]),
    ("waterlogged", &["true", "false"]),
];

impl Shape {
    /// The properties, with their values, of a shape whose blocks have the very states of a
    /// kind of vanilla block, and with them behave as that kind does. None for the others.
    pub fn properties(self) -> Option<&'static [(&'static str, &'static [&'static str])]> {
        match self {
            Shape::Stairs => Some(STAIRS),
            Shape::Halves => Some(HALVES),
            Shape::Door(_) => Some(DOOR),
            Shape::Trapdoor(_) => Some(TRAPDOOR),
            Shape::Gate => Some(GATE),
            Shape::Fence | Shape::Pane => Some(FENCE),
            Shape::Wall => Some(WALL),
            Shape::Plate(Presses::Count) => Some(COUNTING_PLATE),
            Shape::Plate(_) => Some(PLATE),
            Shape::Rail(Rails::Plain) => Some(RAIL),
            Shape::Rail(_) => Some(STRAIGHT_RAIL),
            Shape::TallPlant => Some(TALL_PLANT),
            Shape::Fluid => Some(FLUID),
            Shape::Ladder => Some(LADDER),
            Shape::Chain => Some(CHAIN),
            Shape::Lantern => Some(LANTERN),
            Shape::Button(_) | Shape::Lever => Some(BUTTON),
            Shape::Bed(_) => Some(BED),
            Shape::Cube | Shape::Slab | Shape::Rod | Shape::Plant | Shape::Thin | Shape::Panel | Shape::Torch => None,
        }
    }

    /// How many states follow each other with the same value of a property, and its values.
    fn place_of(self, name: &str) -> Option<(usize, &'static [&'static str])> {
        let mut follow = 1;
        for (property, values) in self.properties()?.iter().rev() {
            if *property == name {
                return Some((follow, values));
            }
            follow *= values.len();
        }
        None
    }

    /// What one of the states of such a block says of a property ("" for one it has not).
    pub fn says(self, state: usize, name: &str) -> &'static str {
        self.place_of(name).map_or("", |(follow, values)| values[state / follow % values.len()])
    }

    /// Whether its blocks have a property for redstone power that changes nothing in how they
    /// look: doors, trapdoors and fence gates.
    pub fn has_power(self) -> bool {
        matches!(self, Shape::Door(_) | Shape::Trapdoor(_) | Shape::Gate)
    }

    /// Whether a Bedrock client is told what its blocks' states say of a property
    /// (`Registry::bedrock_props`).
    pub fn told_to_bedrock(self, name: &str) -> bool {
        match name {
            "waterlogged" => false,
            "powered" => !self.has_power(),
            "occupied" => !matches!(self, Shape::Bed(_)),
            _ => true,
        }
    }

    /// Whether its blocks are plants.
    pub fn is_plant(self) -> bool {
        matches!(self, Shape::Plant | Shape::TallPlant)
    }

    /// Whether its blocks lie flat on the ground, where nobody bumps into them.
    pub fn is_flat(self) -> bool {
        matches!(self, Shape::Thin | Shape::Plate(_) | Shape::Rail(_))
    }

    /// Whether it is a ladder, a chain or a lantern.
    pub fn is_hung(self) -> bool {
        matches!(self, Shape::Ladder | Shape::Chain | Shape::Lantern)
    }

    /// Whether it is a button, a lever or a torch, which nobody bumps into.
    pub fn is_fixed(self) -> bool {
        matches!(self, Shape::Button(_) | Shape::Lever | Shape::Torch)
    }

    /// Whether its blocks have the states of a kind of vanilla block, but the form of another one:
    /// the one a Java client is shown.
    pub fn is_formed_apart(self) -> bool {
        self.is_barrier() || self == Shape::Ladder
    }

    /// Whether a plate is pressed in one of its states, or a rail has power.
    pub fn is_on(self, state: usize) -> bool {
        self.says(state, "powered") == "true" || !matches!(self.says(state, "power"), "" | "0")
    }

    /// Whether a liquid fills its block in one of its states, or all but its top: such a one is
    /// water to whoever is in it. What flows is too shallow for that, and what falls too thin.
    pub fn is_deep(self, state: usize) -> bool {
        self == Shape::Fluid && matches!(self.says(state, "level"), "0" | COVERED)
    }

    /// The same state with redstone power or without; itself for a shape that has none.
    pub fn powered(self, state: usize, powered: bool) -> usize {
        self.with(state, "powered", if powered { "true" } else { "false" })
    }

    /// The sides (as `SIDES` has them) that a fence, wall or pane goes on to in one of its
    /// states. None of them for every other shape.
    pub fn joins(self, state: usize) -> [bool; 4] {
        SIDES.map(|side| !matches!(self.says(state, side), "" | "none" | "false"))
    }

    /// Whether its blocks have the form of walls without a post (`Body::form`), and are shown as
    /// such on Java.
    pub fn is_barrier(self) -> bool {
        matches!(self, Shape::Fence | Shape::Wall)
    }

    /// The same state with another value of a property; itself for a shape that has none of that
    /// name.
    pub fn with(self, state: usize, name: &str, value: &str) -> usize {
        let Some((follow, values)) = self.place_of(name) else { return state };
        let is = state / follow % values.len();
        let want = values.iter().position(|v| *v == value).unwrap_or(is);
        state - is * follow + want * follow
    }

    /// The vanilla block a block of such a shape is like, for one made of what `template` is:
    /// it has its class and the form of its states, and a Java client is shown it when there
    /// is nothing left to show the block's own look on.
    fn kin(self, template: &str) -> Option<&'static str> {
        let [stairs, slab] = match template {
            "oak_planks" => ["oak_stairs", "oak_slab"],
            "iron_block" => ["polished_andesite_stairs", "polished_andesite_slab"],
            "dirt" => ["mud_brick_stairs", "mud_brick_slab"],
            "white_wool" => ["smooth_quartz_stairs", "smooth_quartz_slab"],
            _ => ["stone_stairs", "stone_slab"],
        };
        match self {
            Shape::Stairs => Some(stairs),
            Shape::Halves => Some(slab),
            Shape::Door(Opens::Wood) => Some("oak_door"),
            Shape::Door(Opens::Copper) => Some("waxed_copper_door"),
            Shape::Door(Opens::Iron) => Some("iron_door"),
            Shape::Trapdoor(Opens::Wood) => Some("oak_trapdoor"),
            Shape::Trapdoor(Opens::Copper) => Some("waxed_copper_trapdoor"),
            Shape::Trapdoor(Opens::Iron) => Some("iron_trapdoor"),
            Shape::Gate => Some("oak_fence_gate"),
            // (Those of wood join each other, and those that are not.)
            Shape::Fence => Some(if template == "oak_planks" { "oak_fence" } else { "nether_brick_fence" }),
            Shape::Wall => Some("cobblestone_wall"),
            Shape::Pane => Some("iron_bars"),
            Shape::Plate(Presses::Anything) => Some("oak_pressure_plate"),
            Shape::Plate(Presses::Beings) => Some("stone_pressure_plate"),
            Shape::Plate(Presses::Count) => Some("light_weighted_pressure_plate"),
            Shape::Rail(Rails::Plain) => Some("rail"),
            Shape::Rail(Rails::Powered) => Some("powered_rail"),
            Shape::Rail(Rails::Activator) => Some("activator_rail"),
            Shape::Rail(Rails::Detector) => Some("detector_rail"),
            // (The one that nothing can be put in the place of. What bone meal does to it is the
            // plugin's word.)
            Shape::TallPlant => Some("pitcher_plant"),
            Shape::Fluid => Some("water"),
            Shape::Ladder => Some("ladder"),
            Shape::Chain => Some("iron_chain"),
            Shape::Lantern => Some("lantern"),
            Shape::Button(Clicks::Wood) => Some("oak_button"),
            Shape::Button(Clicks::Stone) => Some("stone_button"),
            Shape::Lever => Some("lever"),
            Shape::Bed(color) => Some(BEDS[color as usize & 15]),
            Shape::Cube | Shape::Slab | Shape::Rod | Shape::Plant | Shape::Thin | Shape::Panel | Shape::Torch => None,
        }
    }
}

/// Whether a plugin block lets sight and light through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// A cube nothing shows through, dark inside.
    #[default]
    Solid,
    /// A cube with holes in its pictures: what is behind and inside it shows.
    SeeThrough,
    /// Nothing is drawn where it stands (a plugin's model stands there instead).
    Unseen,
    /// As a kind of the game's leaves (an index into `leaves::KINDS`): the blocks that stand in for
    /// those in a storm.
    Leaves(u8),
}

impl Look {
    /// Light and sight go through the block. To the game it is then a full cube like
    /// glass (its form is `WINDOW`), though it takes one level from the light as leaves
    /// do: a Java client is shown a leaf block and works the light out itself.
    pub fn open(self) -> bool {
        self != Look::Solid
    }
}

/// The vanilla block whose form (what light, support, mobs and suffocation make of it) a
/// plugin block has when light goes through it.
const WINDOW: &str = "glass";

/// The one whose form a sheet on the ground has.
const FLAT: &str = "light_weighted_pressure_plate";

/// How a plugin block can stand. A turned block has one state for each way, under the
/// property vanilla's blocks of that kind have, with vanilla's values in vanilla's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Turn {
    /// One state: it always stands the same way.
    #[default]
    Fixed,
    /// Like a log: `axis` x, y or z.
    Axis,
    /// Like a furnace: `facing` north, south, west or east.
    Horizontal,
    /// Like a dispenser: `facing` any of the six ways.
    Facing,
    /// Like a torch: `facing` up for one that stands on the ground, or away from the wall that one
    /// leans from. (Only for those: `Shape::Torch`.)
    Standing,
}

impl Turn {
    /// The property, its values, and the value a block has by default.
    pub fn property(self) -> Option<(&'static str, &'static [&'static str], usize)> {
        match self {
            Turn::Fixed => None,
            Turn::Axis => Some(("axis", &["x", "y", "z"], 1)),
            Turn::Horizontal => Some(("facing", &["north", "south", "west", "east"], 0)),
            Turn::Facing => Some(("facing", &["north", "east", "south", "west", "up", "down"], 0)),
            Turn::Standing => Some(("facing", &["up", "north", "south", "west", "east"], 0)),
        }
    }

    /// How many states a block turned so has.
    pub fn states(self) -> usize {
        self.property().map_or(1, |(_, values, _)| values.len())
    }
}

/// The most states plugins' blocks can have: state ids are 16 bits, and vanilla uses 37,840 of them.
/// (The last one stands for none in many places, `world::bulk::KEEP` say.)
pub const MAX_CUSTOM: usize = u16::MAX as usize - super::generated::JAVA_STATE_COUNT;

static CUSTOM: OnceLock<Vec<Custom>> = OnceLock::new();
static BUILT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Say which blocks plugins add. This has to happen before the registry is first used,
/// because every table is built once from it: false when that is too late, or when it
/// was said before.
pub fn install_custom(list: Vec<Custom>) -> bool {
    !BUILT.load(std::sync::atomic::Ordering::SeqCst) && CUSTOM.set(list).is_ok()
}

/// The blocks plugins add. Tests always run with a few of them, so that every table and
/// every test meets states beyond vanilla's (but for one that is a whole server).
fn custom_list() -> &'static [Custom] {
    #[cfg(test)]
    if !crate::playtest::is_told() {
        /// What the flat ones have in common.
        const FLAT_ONE: Custom = Custom {
            name: "",
            template: "stone",
            hardness: Some(0.5),
            blast_resistance: None,
            emission: None,
            tool: Some("pickaxe"),
            tier: 0,
            requires_tool: false,
            loot: "",
            plant: None,
            growth: None,
            sapling: None,
            decays: false,
            fluid: None,
            climbs: false,
            sounds: None,
            turn: Turn::Fixed,
            look: Look::SeeThrough,
            shape: Shape::Thin,
            fireproof: false,
            holds: None,
            keeps_data: false,
            own: &[],
            places: &[],
            seats: &[],
            lights: &[],
            waterlogs: false,
        };
        static TEST: [Custom; 40] = [
            // In the order of their ids, as plugin content is.
            Custom {
                name: "flint:storm_in_oak_leaves",
                template: LEAVES_TEMPLATE,
                hardness: Some(0.2),
                tool: Some("hoe"),
                look: Look::Leaves(8),
                shape: Shape::Cube,
                waterlogs: true,
                ..FLAT_ONE
            },
            Custom {
                name: TEST_AXLE,
                template: "iron_block",
                hardness: Some(2.0),
                blast_resistance: None,
                emission: None,
                tool: Some("pickaxe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/axle",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Axis,
                look: Look::SeeThrough,
                shape: Shape::Rod,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: true,
            },
            Custom {
                name: TEST_CRATE,
                template: "oak_planks",
                hardness: Some(2.5),
                blast_resistance: None,
                emission: None,
                tool: Some("axe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/crate",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Facing,
                look: Look::Solid,
                shape: Shape::Cube,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: false,
            },
            Custom {
                name: TEST_STONE,
                template: "stone",
                hardness: Some(3.0),
                blast_resistance: Some(9.0),
                emission: Some(7),
                tool: Some("pickaxe"),
                tier: 2,
                requires_tool: true,
                loot: "flint_test:blocks/glow_stone",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Fixed,
                look: Look::Solid,
                shape: Shape::Cube,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: false,
            },
            Custom {
                name: TEST_HERB,
                template: PLANT_TEMPLATE,
                hardness: Some(0.0),
                blast_resistance: None,
                emission: None,
                tool: None,
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/herb",
                plant: Some(Plant { grows_on: &["minecraft:sand", "#minecraft:supports_vegetation"], replaceable: false, bone_meal: None }),
                growth: Some(Growth { property: "age", one_in: 2, light: 9, bone_meal: true }),
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Fixed,
                look: Look::SeeThrough,
                shape: Shape::Plant,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[OwnProperty { name: "age", values: &["0", "1", "2"] }],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: false,
            },
            Custom {
                name: TEST_PLANKS,
                template: "oak_planks",
                hardness: None,
                blast_resistance: None,
                emission: None,
                tool: Some("axe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/planks",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Fixed,
                look: Look::Solid,
                shape: Shape::Cube,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: false,
            },
            Custom {
                name: TEST_SHAFT,
                template: "oak_planks",
                hardness: None,
                blast_resistance: None,
                emission: None,
                tool: Some("axe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/shaft",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Axis,
                look: Look::Unseen,
                shape: Shape::Cube,
                fireproof: true,
                holds: None,
                keeps_data: true,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: false,
            },
            Custom {
                name: TEST_STEP,
                template: "oak_planks",
                hardness: None,
                blast_resistance: None,
                emission: None,
                tool: Some("axe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/step",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Horizontal,
                look: Look::SeeThrough,
                shape: Shape::Slab,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: false,
            },
            Custom {
                name: TEST_WINDOW,
                template: "iron_block",
                hardness: None,
                blast_resistance: None,
                emission: None,
                tool: Some("pickaxe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/window",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Fixed,
                look: Look::SeeThrough,
                shape: Shape::Cube,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: true,
            },
            Custom {
                name: TEST_BIN,
                template: "oak_planks",
                hardness: None,
                blast_resistance: None,
                emission: None,
                tool: Some("axe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/wood_bin",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Horizontal,
                look: Look::Solid,
                shape: Shape::Cube,
                // Two rows: hoppers fill the upper one and empty the lower one.
                holds: Some(Holds { slots: 18, opens: true, takes: 0x1ff, gives: 0x1ff << 9 }),
                keeps_data: false,
                own: &[OwnProperty { name: "lit", values: &["false", "true"] }],
                places: &[],
                seats: &[],
                lights: &[Some(0), Some(9)],
                waterlogs: false,
                fireproof: false,
            },
            Custom {
                name: TEST_BED,
                template: "oak_planks",
                hardness: Some(0.2),
                tool: None,
                shape: Shape::Bed(11),
                loot: "flint_test:blocks/yard_bed",
                ..FLAT_ONE
            },
            Custom { name: TEST_BUTTON, template: "oak_planks", tool: Some("axe"), shape: Shape::Button(Clicks::Wood), loot: "flint_test:blocks/yard_button", ..FLAT_ONE },
            Custom { name: TEST_CHAIN, template: "iron_block", shape: Shape::Chain, climbs: true, waterlogs: true, loot: "flint_test:blocks/yard_chain", ..FLAT_ONE },
            Custom {
                name: TEST_DOOR,
                template: "oak_planks",
                hardness: Some(3.0),
                blast_resistance: None,
                emission: None,
                tool: Some("axe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/yard_door",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Fixed,
                look: Look::SeeThrough,
                shape: Shape::Door(Opens::Wood),
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: false,
            },
            Custom {
                name: TEST_FENCE,
                template: "oak_planks",
                hardness: Some(2.0),
                blast_resistance: None,
                emission: None,
                tool: Some("axe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/yard_fence",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Fixed,
                look: Look::SeeThrough,
                shape: Shape::Fence,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: true,
            },
            Custom {
                name: TEST_GATE,
                template: "oak_planks",
                hardness: Some(3.0),
                blast_resistance: None,
                emission: None,
                tool: Some("axe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/yard_gate",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Fixed,
                look: Look::SeeThrough,
                shape: Shape::Gate,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: false,
            },
            Custom {
                name: TEST_HATCH,
                template: "iron_block",
                hardness: Some(5.0),
                blast_resistance: None,
                emission: None,
                tool: Some("pickaxe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/yard_hatch",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Fixed,
                look: Look::SeeThrough,
                shape: Shape::Trapdoor(Opens::Iron),
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: true,
            },
            Custom { name: TEST_LADDER, template: "oak_planks", tool: Some("axe"), shape: Shape::Ladder, waterlogs: true, loot: "flint_test:blocks/yard_ladder", ..FLAT_ONE },
            Custom {
                name: TEST_LANTERN,
                template: "iron_block",
                shape: Shape::Lantern,
                emission: Some(4),
                waterlogs: true,
                sounds: Some(&super::sounds::Said {
                    names: [Some("flint_test:clink"), None, None, Some(""), Some("block.bell.use")],
                    volume: 0.5,
                    pitch: 1.2,
                }),
                loot: "flint_test:blocks/yard_lantern",
                ..FLAT_ONE
            },
            Custom { name: TEST_LEVER, shape: Shape::Lever, loot: "flint_test:blocks/yard_lever", ..FLAT_ONE },
            Custom { name: TEST_PAD, template: "white_wool", tool: None, turn: Turn::Horizontal, loot: "flint_test:blocks/yard_pad", ..FLAT_ONE },
            Custom {
                name: TEST_PANE,
                template: "iron_block",
                hardness: Some(1.0),
                blast_resistance: None,
                emission: None,
                tool: Some("pickaxe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/yard_pane",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Fixed,
                look: Look::SeeThrough,
                shape: Shape::Pane,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: true,
            },
            Custom {
                name: TEST_PANEL,
                shape: Shape::Panel,
                turn: Turn::Horizontal,
                own: &[OwnProperty { name: "shows", values: &["low", "high"] }],
                places: &[],
                seats: &[],
                lights: &[Some(0), Some(6)],
                waterlogs: true,
                loot: "flint_test:blocks/yard_panel",
                ..FLAT_ONE
            },
            Custom { name: TEST_PLATE, shape: Shape::Plate(Presses::Beings), loot: "flint_test:blocks/yard_plate", ..FLAT_ONE },
            Custom { name: TEST_RAIL, shape: Shape::Rail(Rails::Plain), waterlogs: true, loot: "flint_test:blocks/yard_rail", ..FLAT_ONE },
            Custom { name: TEST_BOOSTER, shape: Shape::Rail(Rails::Powered), waterlogs: true, loot: "flint_test:blocks/yard_rail_booster", ..FLAT_ONE },
            Custom { name: TEST_DETECTOR, shape: Shape::Rail(Rails::Detector), waterlogs: true, loot: "flint_test:blocks/yard_rail_detector", ..FLAT_ONE },
            Custom { name: TEST_SCALE, template: "iron_block", shape: Shape::Plate(Presses::Count), loot: "flint_test:blocks/yard_scale", ..FLAT_ONE },
            Custom {
                name: TEST_HALVES,
                template: "stone",
                hardness: Some(1.5),
                blast_resistance: None,
                emission: None,
                tool: Some("pickaxe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/yard_slab",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Fixed,
                look: Look::SeeThrough,
                shape: Shape::Halves,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: true,
            },
            Custom {
                name: TEST_STAIRS,
                template: "oak_planks",
                hardness: Some(2.0),
                blast_resistance: None,
                emission: None,
                tool: Some("axe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/yard_stairs",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Fixed,
                look: Look::SeeThrough,
                shape: Shape::Stairs,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: true,
            },
            Custom {
                name: TEST_TORCH,
                template: "oak_planks",
                hardness: Some(0.0),
                tool: None,
                shape: Shape::Torch,
                turn: Turn::Standing,
                own: &[OwnProperty { name: "lit", values: &["true", "false"] }],
                lights: &[Some(12), Some(0)],
                loot: "flint_test:blocks/yard_torch",
                ..FLAT_ONE
            },
            Custom {
                name: TEST_WALL,
                template: "stone",
                hardness: Some(1.5),
                blast_resistance: None,
                emission: None,
                tool: Some("pickaxe"),
                tier: 0,
                requires_tool: false,
                loot: "flint_test:blocks/yard_wall",
                plant: None,
                growth: None,
                sapling: None,
                decays: false,
                fluid: None,
                climbs: false,
                sounds: None,
                turn: Turn::Fixed,
                look: Look::SeeThrough,
                shape: Shape::Wall,
                fireproof: false,
                holds: None,
                keeps_data: false,
                own: &[],
                places: &[],
                seats: &[],
                lights: &[],
                waterlogs: true,
            },
            Custom {
                name: TEST_LEAVES,
                template: LEAVES_TEMPLATE,
                hardness: Some(0.2),
                blast_resistance: Some(0.2),
                tool: Some("hoe"),
                loot: "flint_test:blocks/yew_leaves",
                shape: Shape::Cube,
                own: &[OwnProperty { name: PERSISTENT, values: &["false", "true"] }],
                decays: true,
                fluid: None,
                climbs: false,
                sounds: None,
                ..FLAT_ONE
            },
            Custom {
                name: TEST_SAPLING,
                template: PLANT_TEMPLATE,
                hardness: Some(0.0),
                tool: None,
                loot: "flint_test:blocks/yew_sapling",
                shape: Shape::Plant,
                plant: Some(Plant { grows_on: &[], replaceable: false, bone_meal: None }),
                sapling: Some(Sapling {
                    trees: &[(Tree::Feature("minecraft:birch"), 1)],
                    big: &[(Tree::Feature("minecraft:mega_spruce"), 1)],
                    one_in: 3,
                    light: 9,
                    bone_meal: true,
                }),
                ..FLAT_ONE
            },
            Custom {
                name: TEST_SHRUB,
                template: PLANT_TEMPLATE,
                hardness: Some(0.0),
                tool: None,
                loot: "flint_test:blocks/yew_shrub",
                shape: Shape::TallPlant,
                plant: Some(Plant { grows_on: &["minecraft:sand", "#minecraft:supports_vegetation"], replaceable: false, bone_meal: Some(Fed::Another) }),
                ..FLAT_ONE
            },
            Custom {
                name: TEST_SPROUT,
                template: PLANT_TEMPLATE,
                hardness: Some(0.0),
                tool: None,
                loot: "flint_test:blocks/yew_sprout",
                shape: Shape::Plant,
                plant: Some(Plant { grows_on: &[], replaceable: true, bone_meal: Some(Fed::Into(TEST_SHRUB)) }),
                ..FLAT_ONE
            },
            Custom {
                name: TEST_VINE,
                template: PLANT_TEMPLATE,
                hardness: Some(0.0),
                tool: None,
                loot: "flint_test:blocks/yew_vine",
                shape: Shape::Plant,
                plant: Some(Plant { grows_on: &["#minecraft:leaves", TEST_VINE], replaceable: false, bone_meal: None }),
                climbs: true,
                ..FLAT_ONE
            },
            Custom {
                name: TEST_SYRUP,
                hardness: Some(100.0),
                blast_resistance: Some(100.0),
                tool: None,
                fireproof: true,
                shape: Shape::Fluid,
                fluid: Some(Fluid { pace: 10, reach: 3, renews: false, hardens: &[("minecraft:lava", "minecraft:sandstone"), (TEST_BRINE, "minecraft:clay")] }),
                ..FLAT_ONE
            },
            Custom {
                name: TEST_BRINE,
                hardness: Some(100.0),
                blast_resistance: Some(100.0),
                emission: Some(7),
                tool: None,
                fireproof: true,
                shape: Shape::Fluid,
                fluid: Some(Fluid { pace: 5, reach: 5, renews: true, hardens: &[] }),
                ..FLAT_ONE
            },
            Custom {
                name: TEST_BENCH,
                template: "oak_planks",
                hardness: Some(2.0),
                tool: Some("axe"),
                loot: "flint_test:blocks/zinc_bench",
                turn: Turn::Horizontal,
                shape: Shape::Cube,
                own: &[OwnProperty { name: "used", values: &["false", "true"] }, OwnProperty { name: "part", values: &["0", "1", "2"] }],
                places: &[[1, 0, 0], [1, 1, 0]],
                seats: &[[0.5, 0.5, 0.5, 0.0], [1.5, 0.5, 0.5, 90.0]],
                keeps_data: true,
                waterlogs: true,
                ..FLAT_ONE
            },
        ];
        return &TEST;
    }
    CUSTOM.get().map_or(&[], |v| v.as_slice())
}

/// The plugin blocks every test build has: a stone-like one that glows, a copy of oak
/// planks, and a crate that faces the way it was placed.
#[cfg(test)]
pub const TEST_STONE: &str = "flint_test:glow_stone";
#[cfg(test)]
pub const TEST_PLANKS: &str = "flint_test:planks";
/// And one that turns six ways, as a dispenser does.
#[cfg(test)]
pub const TEST_CRATE: &str = "flint_test:crate";
/// One that lies along an axis and is not drawn itself.
#[cfg(test)]
pub const TEST_SHAFT: &str = "flint_test:shaft";
/// And a metal one that can be seen through, and stand in water.
#[cfg(test)]
pub const TEST_WINDOW: &str = "flint_test:window";
/// One that holds items.
#[cfg(test)]
pub const TEST_BIN: &str = "flint_test:wood_bin";
/// One as thin as a rod, drawn with a model, along an axis. It can stand in water.
#[cfg(test)]
pub const TEST_AXLE: &str = "flint_test:axle";
/// A plant that grows, on sand too.
#[cfg(test)]
pub const TEST_HERB: &str = "flint_test:herb";
/// And one half a block high.
#[cfg(test)]
pub const TEST_STEP: &str = "flint_test:step";
/// A slab and stairs with the states of vanilla's.
#[cfg(test)]
pub const TEST_HALVES: &str = "flint_test:yard_slab";
#[cfg(test)]
pub const TEST_STAIRS: &str = "flint_test:yard_stairs";
/// A wooden door, a fence gate, and a trapdoor that only redstone opens.
#[cfg(test)]
pub const TEST_DOOR: &str = "flint_test:yard_door";
#[cfg(test)]
pub const TEST_GATE: &str = "flint_test:yard_gate";
#[cfg(test)]
pub const TEST_HATCH: &str = "flint_test:yard_hatch";
/// A wooden fence, a wall, and a metal pane.
#[cfg(test)]
pub const TEST_FENCE: &str = "flint_test:yard_fence";
#[cfg(test)]
pub const TEST_WALL: &str = "flint_test:yard_wall";
#[cfg(test)]
pub const TEST_PANE: &str = "flint_test:yard_pane";
/// A cloth on the ground that turns, a plate that beings press and one that counts, and rails: a
/// plain one, a powered one and one that notices carts.
#[cfg(test)]
pub const TEST_PAD: &str = "flint_test:yard_pad";
#[cfg(test)]
pub const TEST_PLATE: &str = "flint_test:yard_plate";
#[cfg(test)]
pub const TEST_SCALE: &str = "flint_test:yard_scale";
#[cfg(test)]
pub const TEST_RAIL: &str = "flint_test:yard_rail";
#[cfg(test)]
pub const TEST_BOOSTER: &str = "flint_test:yard_rail_booster";
#[cfg(test)]
pub const TEST_DETECTOR: &str = "flint_test:yard_rail_detector";
/// A ladder, a chain one climbs on, a dim lantern with sounds of its own, and a board that hangs on
/// a wall, turns and shines with one of its values.
#[cfg(test)]
pub const TEST_LADDER: &str = "flint_test:yard_ladder";
#[cfg(test)]
pub const TEST_CHAIN: &str = "flint_test:yard_chain";
#[cfg(test)]
pub const TEST_LANTERN: &str = "flint_test:yard_lantern";
#[cfg(test)]
pub const TEST_PANEL: &str = "flint_test:yard_panel";
/// A button of wood, a lever, and a torch that can be out.
#[cfg(test)]
pub const TEST_BUTTON: &str = "flint_test:yard_button";
#[cfg(test)]
pub const TEST_LEVER: &str = "flint_test:yard_lever";
#[cfg(test)]
pub const TEST_TORCH: &str = "flint_test:yard_torch";
/// A bed with a blue cover.
#[cfg(test)]
pub const TEST_BED: &str = "flint_test:yard_bed";
/// Leaves that go away far from a trunk, and a sapling that turns into one of the game's trees.
#[cfg(test)]
pub const TEST_LEAVES: &str = "flint_test:yew_leaves";
#[cfg(test)]
pub const TEST_SAPLING: &str = "flint_test:yew_sapling";
/// A plant two blocks high, on sand too, that bone meal makes more of, and a small one that it
/// turns into the other.
#[cfg(test)]
pub const TEST_SHRUB: &str = "flint_test:yew_shrub";
#[cfg(test)]
pub const TEST_SPROUT: &str = "flint_test:yew_sprout";
/// A plant one climbs in, which stands on leaves and on itself.
#[cfg(test)]
pub const TEST_VINE: &str = "flint_test:yew_vine";
/// Two liquids: one that flows three blocks and hardens where it meets others, and one that flows
/// five, gives light and makes sources of its own.
#[cfg(test)]
pub const TEST_SYRUP: &str = "flint_test:yolk";
#[cfg(test)]
pub const TEST_BRINE: &str = "flint_test:zest";
/// One that takes three places: its own, the one beside it (to the left of who looks at its front)
/// and the one above that. Two can sit on it.
#[cfg(test)]
pub const TEST_BENCH: &str = "flint_test:zinc_bench";

pub mod flag {
    pub const AIR: u32 = 1;
    pub const SOLID: u32 = 1 << 1;
    pub const SKYLIGHT_DOWN: u32 = 1 << 2;
    pub const SOLID_RENDER: u32 = 1 << 3;
    pub const CAN_OCCLUDE: u32 = 1 << 4;
    pub const REPLACEABLE: u32 = 1 << 5;
    pub const BLOCK_ENTITY: u32 = 1 << 6;
    pub const RANDOM_TICKS: u32 = 1 << 7;
    pub const LIQUID: u32 = 1 << 8;
    pub const REQUIRES_TOOL: u32 = 1 << 9;
    pub const HAS_FLUID: u32 = 1 << 10;
    pub const SHAPE_OCCLUSION: u32 = 1 << 11;
    pub const CONDUCTOR: u32 = 1 << 12;
    pub const FLAMMABLE_LAVA: u32 = 1 << 13;
    /// The collision shape depends on who runs into it (crate::game::collide).
    pub const SHAPE_BY_ENTITY: u32 = 1 << 14;
    /// The collision shape stands a bit to the side, by its position (`collide::shape_at`).
    pub const SHAPE_BY_PLACE: u32 = 1 << 15;
    /// Who has the eyes in it suffocates (`isSuffocating`): full blocks, but not glass or
    /// leaves; also some that do not conduct redstone.
    pub const SUFFOCATES: u32 = 1 << 16;
    /// It is one of the places of a plugin's block that takes several (`data::places`).
    pub const WHOLE: u32 = 1 << 17;
}

#[derive(Clone, Copy, Debug)]
pub struct StateInfo {
    pub emission: u8,
    pub dampening: u8,
    pub flags: u32,
    pub hardness: f32,
    pub shape: u16,
}

impl StateInfo {
    #[inline]
    pub fn has(&self, f: u32) -> bool {
        self.flags & f != 0
    }
}

pub struct Registry {
    /// Vanilla's blocks, then the ones plugins add.
    pub blocks: Vec<BlockDef>,
    /// How many of `blocks` are vanilla's, and how many states those have.
    pub vanilla_blocks: usize,
    pub vanilla_states: usize,
    /// For each plugin state, in order: its template's state.
    state_templates: Vec<u16>,
    /// And the vanilla state it has the form of: its template's, or `WINDOW`'s when light
    /// goes through it, or that of the vanilla block with its shape.
    state_forms: Vec<u16>,
    /// For each plugin block, in order: its template's block index.
    block_templates: Vec<u16>,
    /// And the index of the vanilla block it is like, if its states are that one's.
    block_kins: Vec<Option<u16>>,
    by_name: HashMap<&'static str, u16>,
    state_block: Vec<u16>,
    pub info: Vec<StateInfo>,
    pub shapes: Vec<Vec<[f32; 6]>>,
    /// (name without `minecraft:`, Bedrock's id for it or -1), in Java's registry order.
    pub biomes: Vec<(&'static str, i16)>,
    biome_by_name: HashMap<&'static str, u8>,
}

struct Rd {
    b: &'static [u8],
    i: usize,
}
impl Rd {
    fn u8(&mut self) -> u8 {
        self.i += 1;
        self.b[self.i - 1]
    }
    fn u16(&mut self) -> u16 {
        self.i += 2;
        u16::from_le_bytes([self.b[self.i - 2], self.b[self.i - 1]])
    }
    fn u32(&mut self) -> u32 {
        self.i += 4;
        u32::from_le_bytes(self.b[self.i - 4..self.i].try_into().unwrap())
    }
    fn f32(&mut self) -> f32 {
        f32::from_bits(self.u32())
    }
    fn s(&mut self) -> &'static str {
        let n = self.u8() as usize;
        self.i += n;
        std::str::from_utf8(&self.b[self.i - n..self.i]).unwrap()
    }
}

#[inline]
/// Whether the game itself has a block of this name (without `minecraft:`). This does not build
/// the registry, so it may be asked before plugins' blocks are in (`install_custom`).
pub fn is_games(name: &str) -> bool {
    let mut r = Rd { b: BLOCKS_BIN, i: 0 };
    (0..r.u16()).any(|_| {
        let own = r.s();
        r.i += 4;
        for _ in 0..r.u8() {
            r.s();
            (0..r.u8()).for_each(|_| _ = r.s());
        }
        own == name
    })
}

pub fn registry() -> &'static Registry {
    static R: OnceLock<Registry> = OnceLock::new();
    R.get_or_init(|| {
        let mut r = Rd { b: BLOCKS_BIN, i: 0 };
        let n = r.u16() as usize;
        let mut blocks = Vec::with_capacity(n);
        for _ in 0..n {
            let name = r.s();
            let base = r.u16();
            let default = r.u16();
            let np = r.u8();
            let mut props = Vec::with_capacity(np as usize);
            for _ in 0..np {
                let pname = r.s();
                let nv = r.u8();
                props.push(Property { name: pname, values: (0..nv).map(|_| r.s()).collect() });
            }
            blocks.push(BlockDef { name, base, default, props });
        }
        let mut r = Rd { b: BLOCKINFO_BIN, i: 0 };
        let ns = r.u32() as usize;
        let mut info = Vec::with_capacity(ns);
        for _ in 0..ns {
            info.push(StateInfo { emission: r.u8(), dampening: r.u8(), flags: r.u16() as u32, hardness: r.f32(), shape: r.u16() });
        }
        let nsh = r.u32() as usize;
        let mut shapes: Vec<Vec<[f32; 6]>> = Vec::with_capacity(nsh);
        for _ in 0..nsh {
            let nb = r.u8();
            shapes.push((0..nb).map(|_| [r.f32(), r.f32(), r.f32(), r.f32(), r.f32(), r.f32()]).collect());
        }
        let mut state_block = vec![0u16; ns];
        let mut by_name = HashMap::with_capacity(n);
        for (bi, b) in blocks.iter().enumerate() {
            by_name.insert(b.name, bi as u16);
            for s in b.base..b.base + b.state_count() {
                state_block[s as usize] = bi as u16;
            }
        }
        let by_place = ["bamboo", "pointed_dripstone", "sulfur_spike", "icicle"].map(|n| (n, flag::SHAPE_BY_PLACE));
        for (name, by) in [("scaffolding", flag::SHAPE_BY_ENTITY), ("powder_snow", flag::SHAPE_BY_ENTITY)].into_iter().chain(by_place) {
            let b = &blocks[by_name[name] as usize];
            info[b.base as usize..(b.base + b.state_count()) as usize].iter_mut().for_each(|i| i.flags |= by);
        }
        let full = |i: &StateInfo| matches!(shapes[i.shape as usize].as_slice(), [b] if *b == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
        for (i, &b) in info.iter_mut().zip(&state_block) {
            let name = blocks[b as usize].name;
            let more = match name {
                "farmland" | "dirt_path" => true,
                "tnt" | "ice" | "frosted_ice" | "brittle_ice" | "glowstone" | "beacon" | "redstone_block" | "sea_lantern" | "observer" | "piston" | "sticky_piston" => full(i),
                _ => name.ends_with("copper_bulb"),
            };
            // (Mangrove roots conduct, and let breathe.)
            if more || i.flags & flag::CONDUCTOR != 0 && name != "mangrove_roots" {
                i.flags |= flag::SUFFOCATES;
            }
        }
        // The blocks plugins add: their states after vanilla's, each starting as a copy of
        // their template's.
        BUILT.store(true, std::sync::atomic::Ordering::SeqCst);
        let (vanilla_blocks, vanilla_states) = (blocks.len(), ns);
        let (mut state_templates, mut state_forms, mut block_templates) = (Vec::new(), Vec::new(), Vec::new());
        let mut block_kins = Vec::new();
        for c in custom_list() {
            let template = by_name.get(c.template).map(|&i| &blocks[i as usize]).filter(|b| (b.base as usize) < vanilla_states && b.props.is_empty());
            let Some(template) = template else {
                log::error!("Block {} is left out: its template {} is not a vanilla block with one state", c.name, c.template);
                continue;
            };
            if by_name.contains_key(c.name) || !c.name.contains(':') || state_templates.len() + c.body().states() > MAX_CUSTOM {
                log::error!("Block {} is left out: its name is taken or has no namespace, or there are too many blocks", c.name);
                continue;
            }
            let (base, t_state, t_block) = (info.len() as u16, template.base, by_name[c.template]);
            let mut facts = info[t_state as usize];
            facts.hardness = c.hardness.unwrap_or(facts.hardness);
            facts.emission = c.emission.unwrap_or(facts.emission).min(15);
            if c.fireproof {
                // As the behaviour table has it: lava does not set it alight.
                facts.flags &= !flag::FLAMMABLE_LAVA;
            }
            let body = c.body();
            let kin = body.shape.kin(c.template).map(|name| by_name[name]);
            block_kins.push(kin);
            let kin = kin.map(|kin| (body.shape.properties().unwrap_or_default(), &blocks[kin as usize]));
            let kin = kin.map(|(props, b)| (props, b.base, b.default - b.base));
            for state in 0..body.states() {
                let stand = body.stand(state);
                let mut form = t_state;
                let mut facts = facts;
                if let Some(light) = c.lights.get(stand.value).copied().flatten() {
                    facts.emission = light.min(15);
                }
                if c.look.open() {
                    form = match kin {
                        Some((_, first, _)) if !body.shape.is_formed_apart() => first + state as u16,
                        // (Pistons break them, nothing stands on their sides, mobs know them.)
                        _ if c.decays => blocks[by_name["oak_leaves"] as usize].default,
                        _ => {
                            let (name, props) = body.form(stand);
                            blocks[by_name[name] as usize].state(|k| props.iter().find(|p| p.0 == k).map(|p| p.1))
                        }
                    };
                    let f = info[form as usize];
                    let own = facts.flags & flag::FLAMMABLE_LAVA;
                    (facts.flags, facts.dampening, facts.shape) = (f.flags & !(flag::BLOCK_ENTITY | flag::RANDOM_TICKS) | own, f.dampening, f.shape);
                    // (A Java client takes a sculk sensor's faint light for granted.)
                    if !matches!(body.shape, Shape::Lantern | Shape::Torch) {
                        facts.emission = facts.emission.max(f.emission);
                    }
                    if body.shape == Shape::Cube {
                        // As leaves, which a Java client is shown.
                        (facts.flags, facts.dampening) = (facts.flags & !flag::SKYLIGHT_DOWN, 1);
                    }
                    if stand.wet {
                        facts.flags |= flag::HAS_FLUID;
                    }
                    if body.shape == Shape::Fluid && !body.shape.is_deep(state) {
                        // (A Java client is shown something dry.)
                        facts.flags &= !flag::HAS_FLUID;
                    }
                }
                facts.flags = if c.requires_tool { facts.flags | flag::REQUIRES_TOOL } else { facts.flags & !flag::REQUIRES_TOOL };
                if c.holds.is_some() || c.keeps_data {
                    facts.flags |= flag::BLOCK_ENTITY;
                }
                if c.plant.is_some_and(|p| p.replaceable) {
                    facts.flags |= flag::REPLACEABLE;
                }
                let stays = || c.own_value(stand.value, PERSISTENT) == Some("true");
                if c.growth.is_some_and(|g| c.next_value(stand.value, g.property).is_some()) || c.sapling.is_some() || c.decays && !stays() {
                    facts.flags |= flag::RANDOM_TICKS;
                }
                if !c.places.is_empty() {
                    facts.flags |= flag::WHOLE;
                    if body.part(stand.value) != 0 {
                        // (What it holds and how it grows is a matter of its first place.)
                        facts.flags &= !(flag::BLOCK_ENTITY | flag::RANDOM_TICKS);
                    }
                }
                info.push(facts);
                state_block.push(blocks.len() as u16);
                state_templates.push(t_state);
                state_forms.push(form);
            }
            let (mut props, mut default) = match (kin, c.turn.property()) {
                (Some((props, _, default)), _) => (props.iter().map(|(name, values)| Property { name, values: values.to_vec() }).collect(), default),
                (_, Some((name, values, default))) => (vec![Property { name, values: values.to_vec() }], default as u16),
                _ => (Vec::new(), 0),
            };
            if kin.is_none() {
                for own in c.own {
                    default *= own.values.len() as u16;
                    props.push(Property { name: own.name, values: own.values.to_vec() });
                }
                if body.wet {
                    default *= 2;
                    props.push(Property { name: "waterlogged", values: vec!["false", "true"] });
                }
            }
            by_name.insert(c.name, blocks.len() as u16);
            blocks.push(BlockDef { name: c.name, base, default: base + default, props });
            block_templates.push(t_block);
        }
        let mut r = Rd { b: BIOMES_BIN, i: 0 };
        let nb = r.u16() as usize;
        let mut biomes: Vec<(&'static str, i16)> = Vec::with_capacity(nb);
        for _ in 0..nb {
            let name = r.s();
            biomes.push((name, r.u16() as i16));
        }
        // (Those that a pack takes away are none. Someone has to live somewhere, though.)
        let gone = |b: &(&str, i16)| super::start_files::gone(&format!("worldgen/biome/{}", b.0));
        if !biomes.iter().all(gone) {
            biomes.retain(|b| !gone(b));
        }
        // The data packs' own biomes, in the order vanilla's registry has them all.
        let mut own: Vec<&'static str> = super::start_files::ids("worldgen/biome").filter(|id| !biomes.iter().any(|b| b.0 == *id)).collect();
        if !own.is_empty() {
            own.sort_by(|a, b| super::start_files::id_order(a, b));
            own.truncate(MAX_BIOMES - biomes.len());
            biomes.extend(own.iter().enumerate().map(|(i, id)| (*id, FIRST_BEDROCK_PACK_BIOME + i as i16)));
            biomes.sort_by(|a, b| super::start_files::id_order(a.0, b.0));
        }
        let biome_by_name = biomes.iter().enumerate().map(|(i, b)| (b.0, i as u8)).collect();
        Registry {
            blocks,
            vanilla_blocks,
            vanilla_states,
            state_templates,
            state_forms,
            block_templates,
            block_kins,
            by_name,
            state_block,
            info,
            shapes,
            biomes,
            biome_by_name,
        }
    })
}

fn strip(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

/// The most biomes a world can have, vanilla's included: chunks hold them as bytes.
pub const MAX_BIOMES: usize = 256;
/// Bedrock's ids for the biomes of data packs start here, as for its own custom biomes.
pub const FIRST_BEDROCK_PACK_BIOME: i16 = 30000;

impl Registry {
    /// A block's id in vanilla's block registry, which is what the Java protocol means by a
    /// block (block events, the mined statistics). The registry is in state id order;
    /// `blocks` is in name order.
    pub fn network_id(&self, block: u16) -> u32 {
        static IDS: OnceLock<Vec<u16>> = OnceLock::new();
        let ids = IDS.get_or_init(|| {
            let mut order: Vec<u16> = (0..self.blocks.len() as u16).collect();
            order.sort_by_key(|&i| self.blocks[i as usize].base);
            let mut ids = vec![0; order.len()];
            for (rank, i) in order.into_iter().enumerate() {
                ids[i as usize] = rank as u16;
            }
            ids
        });
        ids.get(block as usize).copied().unwrap_or(0) as u32
    }

    #[inline]
    pub fn info(&self, state: u16) -> &StateInfo {
        &self.info[state as usize]
    }

    /// Every state there is: vanilla's and one for each block plugins add.
    #[inline]
    pub fn state_count(&self) -> usize {
        self.info.len()
    }

    /// Whether a state belongs to a block a plugin added.
    #[inline]
    pub fn is_custom(&self, state: u16) -> bool {
        state as usize >= self.vanilla_states
    }

    /// The blocks plugins added, in order (block index `vanilla_blocks + i`; their states
    /// follow each other from `vanilla_states` on), each with its template's state and
    /// block index.
    pub fn custom(&self) -> impl Iterator<Item = (&'static Custom, u16, u16)> + '_ {
        // Left-out entries keep the two lists apart, so pair them by name.
        self.blocks[self.vanilla_blocks..].iter().zip(&self.block_templates).map(|(b, &t)| {
            let custom = custom_list().iter().find(|c| c.name == b.name).expect("a plugin block");
            (custom, self.state_templates[b.base as usize - self.vanilla_states], t)
        })
    }

    /// The vanilla state a plugin block's state was copied from (None for vanilla states).
    #[inline]
    pub fn template_of(&self, state: u16) -> Option<u16> {
        self.state_templates.get((state as usize).checked_sub(self.vanilla_states)?).copied()
    }

    /// The vanilla block (its index) a plugin's stairs, slab, door, fence or the like is like,
    /// by the plugin block's index: it has its class. None for every other block.
    #[inline]
    pub fn kin_of(&self, block: u16) -> Option<u16> {
        *self.block_kins.get((block as usize).checked_sub(self.vanilla_blocks)?)?
    }

    /// The state of that vanilla block that says the same as this state of a plugin's.
    pub fn like(&self, state: u16) -> Option<u16> {
        let block = self.block_index(state);
        let kin = self.kin_of(block)?;
        Some(self.blocks[kin as usize].base + (state - self.blocks[block as usize].base))
    }

    /// What a Bedrock client is told that a plugin block's state says. Not the water it stands
    /// in, which is a block of its own there, nor whether a door has redstone power, which
    /// changes nothing in how it looks, nor whether somebody is in a bed (`for_bedrock`).
    pub fn bedrock_props(&self, state: u16) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        let shape = custom(self.block_of(state).name).map(|c| c.body().shape).unwrap_or_default();
        self.props(state).filter(move |(k, _)| shape.told_to_bedrock(k))
    }

    /// The vanilla state a Bedrock client is shown in place of a plugin block's: a vanilla bed of
    /// about the same colour for one that somebody is in, as its game lays sleepers down in its own
    /// beds alone. None for every other state.
    pub fn for_bedrock(&self, state: u16) -> Option<u16> {
        let bed = self.is_custom(state) && matches!(custom(self.block_of(state).name)?.body().shape, Shape::Bed(_));
        if bed && self.prop(state, "occupied") == Some("true") { self.like(state) } else { None }
    }

    /// The name of the vanilla block a state's block behaves as: its own, or for a plugin's
    /// stairs, slab, door, fence or the like that of the one it is like (`kin_of`).
    pub fn acts_as(&self, state: u16) -> &'static str {
        let block = self.block_index(state);
        let kin = if self.is_custom(state) { self.kin_of(block) } else { None };
        self.blocks[kin.unwrap_or(block) as usize].name
    }

    /// The vanilla state a plugin block's state has the form of (None for vanilla
    /// states): what light, support, mobs and suffocation make of it.
    #[inline]
    pub fn form_of(&self, state: u16) -> Option<u16> {
        self.state_forms.get((state as usize).checked_sub(self.vanilla_states)?).copied()
    }

    /// Give a table with one row per vanilla state a row for each plugin state too: a
    /// copy of its template's. Every such table needs this once, where it is built.
    pub fn extend_states<T: Clone>(&self, rows: &mut Vec<T>) {
        self.extend_by(&self.state_templates, rows);
    }

    /// The same for a table about the form of blocks (see `form_of`).
    pub fn extend_forms<T: Clone>(&self, rows: &mut Vec<T>) {
        self.extend_by(&self.state_forms, rows);
    }

    fn extend_by<T: Clone>(&self, from: &[u16], rows: &mut Vec<T>) {
        debug_assert_eq!(rows.len(), self.vanilla_states, "a per-state table of another size");
        rows.truncate(self.vanilla_states);
        for &state in from {
            let row = rows[state as usize].clone();
            rows.push(row);
        }
    }

    /// The same for a table with one row per vanilla block.
    pub fn extend_blocks<T: Clone>(&self, rows: &mut Vec<T>) {
        debug_assert_eq!(rows.len(), self.vanilla_blocks, "a per-block table of another size");
        rows.truncate(self.vanilla_blocks);
        for &block in &self.block_templates {
            let row = rows[block as usize].clone();
            rows.push(row);
        }
    }

    /// Index of the block a state belongs to (registry order of `blocks.bin`).
    #[inline]
    pub fn block_index(&self, state: u16) -> u16 {
        self.state_block[state as usize]
    }

    #[inline]
    pub fn block_of(&self, state: u16) -> &BlockDef {
        &self.blocks[self.state_block[state as usize] as usize]
    }

    pub fn block(&self, name: &str) -> Option<&BlockDef> {
        self.by_name.get(strip(name)).map(|&i| &self.blocks[i as usize])
    }

    /// Resolve a block name and (possibly partial) properties to a state id. Missing or
    /// unknown property values fall back to the block's default state values.
    pub fn state<'a>(&self, name: &str, props: impl Fn(&str) -> Option<&'a str>) -> Option<u16> {
        Some(self.block(name)?.state(props))
    }

    /// Property (name, value) pairs of a state.
    pub fn props(&self, state: u16) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        let b = self.block_of(state);
        let mut rem = (state - b.base) as u32;
        let mut radix: u32 = b.state_count() as u32;
        b.props.iter().map(move |p| {
            radix /= p.values.len() as u32;
            let v = rem / radix;
            rem %= radix;
            (p.name, p.values[v as usize])
        })
    }

    pub fn prop(&self, state: u16, name: &str) -> Option<&'static str> {
        self.props(state).find(|(k, _)| *k == name).map(|(_, v)| v)
    }

    /// The values the property `name` of a block can have.
    pub fn values(&self, state: u16, name: &str) -> &[&'static str] {
        self.block_of(state).props.iter().find(|p| p.name == name).map_or(&[], |p| &p.values)
    }

    /// Same block with one property changed. (A value it cannot have: that of the default state.)
    pub fn with_prop(&self, state: u16, name: &str, value: &str) -> u16 {
        let b = self.block_of(state);
        // How many states lie between two values of the property: those of all after it.
        let mut step = 1;
        for p in b.props.iter().rev() {
            let n = p.values.len() as u16;
            if p.name == name {
                let now = |state: u16| (state - b.base) / step % n;
                let new = p.values.iter().position(|v| *v == value).map_or_else(|| now(b.default), |i| i as u16);
                return state - now(state) * step + new * step;
            }
            step *= n;
        }
        state
    }

    pub fn biome(&self, name: &str) -> Option<u8> {
        self.biome_by_name.get(strip(name)).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::generated as ids;

    #[test]
    fn names_and_props_roundtrip() {
        let r = registry();
        assert_eq!(r.state("minecraft:stone", |_| None), Some(ids::STONE));
        assert_eq!(r.state("grass_block", |_| None), Some(ids::GRASS_BLOCK));
        for s in 0..ids::JAVA_STATE_COUNT as u16 {
            let b = r.block_of(s);
            let props: Vec<_> = r.props(s).collect();
            let back = r.state(b.name, |k| props.iter().find(|(n, _)| *n == k).map(|(_, v)| *v));
            assert_eq!(back, Some(s), "{} {:?}", b.name, props);
            for p in &b.props {
                for value in p.values.iter().copied().chain(["no such value"]) {
                    let slowly = r.state(b.name, |k| if k == p.name { Some(value) } else { props.iter().find(|(n, _)| *n == k).map(|(_, v)| *v) });
                    assert_eq!(Some(r.with_prop(s, p.name, value)), slowly, "{} {props:?} with {} {value}", b.name, p.name);
                }
            }
            assert_eq!(r.with_prop(s, "no such property", "true"), s);
        }
        assert!(r.info(ids::AIR).has(flag::AIR));
        assert_eq!(r.info(ids::STONE).dampening, 15);
        let torch = r.state("torch", |_| None).unwrap();
        assert_eq!(r.info(torch).emission, 14);
        assert_eq!(r.biomes[r.biome("plains").unwrap() as usize].1, 1);
    }

    /// The companion mod's look lets the bright parts of a lit block shine
    /// (companion/.../flint_look/block.properties, kinds 3 and 4). It has to know every block
    /// that gives light, and none that is dark, so a new Minecraft's lamps are not forgotten.
    #[test]
    fn the_companion_look_knows_the_blocks_that_give_light() {
        // Light without a flame or a lamp to show for it: their picture stays as it is, only
        // what is around them is lit.
        const NO_LAMP: &[&str] = &[
            "amethyst_cluster", "large_amethyst_bud", "medium_amethyst_bud", "small_amethyst_bud", "ice_crystal", // stones that shine as gems do
            "brown_mushroom", "firefly_bush", "brewing_stand", "enchanting_table", "ender_chest", "dragon_egg", "end_portal_frame", // too faint
            "redstone_ore", "deepslate_redstone_ore", "sculk_catalyst", "sculk_sensor", "calibrated_sculk_sensor", // pale stone and bone would shine, not the ore
            "nether_portal", "end_portal", "end_gateway", "light", // not drawn as blocks are
        ];
        let r = registry();
        let list = include_str!("../../companion/src/main/resources/flint_look/block.properties");
        let mut shines = std::collections::HashSet::new();
        for line in list.lines() {
            let Some((kind, names)) = line.strip_prefix("block.").and_then(|l| l.split_once('=')) else { continue };
            for name in names.split(' ') {
                let mut parts = name.split(':');
                let block = r.block(parts.next().unwrap()).unwrap_or_else(|| panic!("no block {name}"));
                let props: Vec<(&str, &str)> = parts.map(|p| p.split_once('=').unwrap()).collect();
                let states: Vec<u16> = (block.base..block.base + block.state_count()).filter(|&s| props.iter().all(|(k, v)| r.prop(s, k) == Some(v))).collect();
                assert!(!states.is_empty(), "no state is {name}");
                if matches!(kind, "10003" | "10004") {
                    // (Glow lichen on no side at all is dark, and not there to be seen.)
                    assert!(block.name == "glow_lichen" || states.iter().all(|&s| r.info(s).emission > 0), "{name} shines but gives no light");
                    shines.extend(states);
                }
            }
        }
        for s in (0..r.vanilla_states as u16).filter(|&s| r.info(s).emission > 0 && !shines.contains(&s)) {
            let name = r.block_of(s).name;
            let faint = NO_LAMP.contains(&name) || name.ends_with("candle_cake") || (name == "vault" && r.prop(s, "vault_state") == Some("inactive"));
            assert!(faint, "{name} {:?} gives light {} but does not shine in the look", r.props(s).collect::<Vec<_>>(), r.info(s).emission);
        }
    }

    /// A block with a property of its own has a state for each value in each way it can be
    /// turned: here four ways, dark or lit.
    #[test]
    fn a_plugin_block_can_have_a_property_of_its_own() {
        let r = registry();
        let bin = r.block(TEST_BIN).unwrap();
        assert_eq!((bin.state_count(), bin.default), (8, bin.base));
        let props = |s: u16| r.props(s).map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",");
        assert_eq!((props(bin.base), props(bin.base + 7)), ("facing=north,lit=false".into(), "facing=east,lit=true".into()));
        for s in bin.base..bin.base + 8 {
            let lit = r.prop(s, "lit") == Some("true");
            assert_eq!(r.info(s).emission, if lit { 9 } else { 0 }, "{}", props(s));
            assert_eq!((r.info(s).flags, r.info(s).hardness), (r.info(bin.base).flags, r.info(bin.base).hardness));
        }
        // The two properties do not touch each other.
        let west = r.with_prop(bin.default, "facing", "west");
        assert_eq!(props(r.with_prop(west, "lit", "true")), "facing=west,lit=true");
        let body = r.custom().find(|(c, _, _)| c.name == TEST_BIN).unwrap().0.body();
        assert_eq!((body.states(), body.stand(5)), (8, Stand { way: 2, value: 1, wet: false }));
    }

    #[test]
    fn plugin_blocks_come_after_vanilla_as_copies_of_their_template() {
        let r = registry();
        // The axle lies three ways, dry or in water, and the crate turns six: twelve states,
        // before the others' (ids in order). What lies flat comes near the end, then leaves (with a
        // property of their own), a sapling, a plant of two halves and one that becomes that, two
        // liquids, and what hangs: a chain, a ladder, a lantern, a board with a property and a vine.
        // The bench turns four ways, dry or wet, with a property and three places. The button and the
        // lever have 24 states each, the torch stands five ways, lit or out, the bed has 16 states,
        // and oak leaves in a storm, before all others, are dry or wet.
        let flat = 4 + 2 + 16 + 20 + 24 + 24;
        let bench = 4 * 2 * 2 * 3;
        assert_eq!((r.vanilla_states, r.state_count()), (ids::JAVA_STATE_COUNT, ids::JAVA_STATE_COUNT + 34 + 6 + 80 + 160 + 32 + 32 + 324 + flat + 2 + 1 + 2 + 1 + 2 * 16 + 6 + 8 + 4 + 16 + 1 + bench + 2 * 24 + 10 + 16 + 2));
        let glow = r.state(TEST_STONE, |_| None).unwrap();
        let planks = r.state(TEST_PLANKS, |_| None).unwrap();
        assert_eq!((glow as usize, planks as usize), (ids::JAVA_STATE_COUNT + 14, ids::JAVA_STATE_COUNT + 18));
        assert!(r.is_custom(glow) && !r.is_custom(ids::STONE));
        assert_eq!(r.template_of(glow), Some(ids::STONE));
        assert_eq!(r.template_of(ids::STONE), None);
        // Its own name, hardness and light; the rest is the template's.
        let (b, stone) = (r.block_of(glow), r.info(ids::STONE));
        assert_eq!((b.name, b.id().as_ref(), b.state_count()), (TEST_STONE, TEST_STONE, 1));
        assert_eq!(r.block_of(ids::STONE).id(), "minecraft:stone");
        assert_eq!((r.info(glow).hardness, r.info(glow).emission), (3.0, 7));
        assert_eq!((r.info(glow).flags, r.info(glow).shape, r.info(glow).dampening), (stone.flags | flag::REQUIRES_TOOL, stone.shape, stone.dampening));
        assert!(!r.info(planks).has(flag::REQUIRES_TOOL));
        let (oak, iron) = (r.block("oak_planks").unwrap().default, r.block("iron_block").unwrap().default);
        assert_eq!(
            r.custom().map(|(c, s, _)| (c.name, s)).collect::<Vec<_>>(),
            [
                ("flint:storm_in_oak_leaves", r.block(LEAVES_TEMPLATE).unwrap().default),
                (TEST_AXLE, iron),
                (TEST_CRATE, oak),
                (TEST_STONE, ids::STONE),
                (TEST_HERB, r.block("dandelion").unwrap().default),
                (TEST_PLANKS, oak),
                (TEST_SHAFT, oak),
                (TEST_STEP, oak),
                (TEST_WINDOW, iron),
                (TEST_BIN, oak),
                (TEST_BED, oak),
                (TEST_BUTTON, oak),
                (TEST_CHAIN, iron),
                (TEST_DOOR, oak),
                (TEST_FENCE, oak),
                (TEST_GATE, oak),
                (TEST_HATCH, iron),
                (TEST_LADDER, oak),
                (TEST_LANTERN, iron),
                (TEST_LEVER, ids::STONE),
                (TEST_PAD, r.block("white_wool").unwrap().default),
                (TEST_PANE, iron),
                (TEST_PANEL, ids::STONE),
                (TEST_PLATE, ids::STONE),
                (TEST_RAIL, ids::STONE),
                (TEST_BOOSTER, ids::STONE),
                (TEST_DETECTOR, ids::STONE),
                (TEST_SCALE, iron),
                (TEST_HALVES, ids::STONE),
                (TEST_STAIRS, oak),
                (TEST_TORCH, oak),
                (TEST_WALL, ids::STONE),
                (TEST_LEAVES, r.block(LEAVES_TEMPLATE).unwrap().default),
                (TEST_SAPLING, r.block(PLANT_TEMPLATE).unwrap().default),
                (TEST_SHRUB, r.block(PLANT_TEMPLATE).unwrap().default),
                (TEST_SPROUT, r.block(PLANT_TEMPLATE).unwrap().default),
                (TEST_VINE, r.block(PLANT_TEMPLATE).unwrap().default),
                (TEST_SYRUP, ids::STONE),
                (TEST_BRINE, ids::STONE),
                (TEST_BENCH, oak)
            ]
        );
        assert_eq!(r.props(glow).count(), 0);
        assert_eq!(r.block_index(planks) as usize, r.vanilla_blocks + 5);
        // A block that turns has vanilla's property for it, with vanilla's values in
        // vanilla's order, so commands, saves and the placing code know it.
        let values = |name: &str, prop: &str| r.block(name).unwrap().props.iter().find(|p| p.name == prop).unwrap().values.clone();
        assert_eq!(Turn::Facing.property().unwrap().1, values("dispenser", "facing"));
        assert_eq!(Turn::Horizontal.property().unwrap().1, values("furnace", "facing"));
        assert_eq!(Turn::Axis.property().unwrap().1, values("oak_log", "axis"));
        let krate = r.block(TEST_CRATE).unwrap();
        assert_eq!((krate.base as usize, krate.state_count(), krate.default), (ids::JAVA_STATE_COUNT + 8, 6, krate.base));
        assert_eq!(r.prop(krate.default, "facing"), Some("north"));
        let up = r.state(TEST_CRATE, |k| (k == "facing").then_some("up")).unwrap();
        assert_eq!((up - krate.base, r.block_of(up).name, r.template_of(up)), (4, TEST_CRATE, Some(oak)));
        assert_eq!(r.info(up).hardness, 2.5);
        // A block light goes through has glass's form, and takes from light what leaves do.
        let glass = r.block("glass").unwrap().default;
        // (The shaft copies oak planks, but it is fireproof, so lava does not light it, and it
        // keeps data.)
        for (name, more) in [(TEST_SHAFT, flag::BLOCK_ENTITY), (TEST_WINDOW, 0)] {
            let s = r.block(name).unwrap().default;
            let i = r.info(s);
            assert_eq!((r.form_of(s), i.dampening, i.shape), (Some(glass), 1, stone.shape), "{name}");
            assert_eq!(i.flags, flag::SOLID | more, "{name}");
        }
        assert_eq!((r.form_of(glow), r.form_of(glass)), (Some(ids::STONE), None));
        // A smaller one has the form of the vanilla block of its shape that a Java client is
        // shown, each way it lies.
        let axle = r.block(TEST_AXLE).unwrap();
        let rod = |facing, wet| {
            r.block("lightning_rod").unwrap().state(|k| {
                Some(match k {
                    "facing" => facing,
                    "waterlogged" => wet,
                    _ => "false",
                })
            })
        };
        for (i, (facing, wet)) in ["east", "up", "south"].into_iter().flat_map(|f| [(f, "false"), (f, "true")]).enumerate() {
            let (s, rod) = (axle.base + i as u16, rod(facing, wet));
            // (Water takes a level of light, as it does anywhere.)
            let water = wet == "true";
            assert_eq!((r.form_of(s), r.info(s).shape, r.info(s).dampening), (Some(rod), r.info(rod).shape, water as u8), "{facing} {wet}");
            assert_eq!((r.prop(s, "waterlogged"), r.info(s).has(flag::HAS_FLUID)), (Some(wet), water));
        }
        assert_eq!((r.info(axle.default).hardness, r.prop(axle.default, "axis")), (2.0, Some("y")));
        assert_eq!(r.prop(axle.default, "waterlogged"), Some("false"), "dry unless it is put into water");
        assert_eq!(r.prop(r.block(TEST_STEP).unwrap().default, "waterlogged"), None, "a block has to ask for it");
        let step = r.info(r.block(TEST_STEP).unwrap().default);
        assert_eq!((step.dampening, step.emission), (0, 1), "as bright as the sculk sensor it is shown as");
        assert!(step.has(flag::FLAMMABLE_LAVA) && !step.has(flag::BLOCK_ENTITY));
        assert_eq!(r.info(r.block(TEST_WINDOW).unwrap().default).hardness, 5.0, "the template's");
        // One that holds items has a block entity named after it.
        let bin = r.block(TEST_BIN).unwrap();
        assert!(r.info(bin.default).has(flag::BLOCK_ENTITY) && !r.info(krate.default).has(flag::BLOCK_ENTITY));
        assert_eq!(crate::data::block_entities::of_block(bin.name), Some(TEST_BIN));
        let (name, held) = holds(TEST_BIN).unwrap();
        assert_eq!((name, held.slots, held.opens), (TEST_BIN, 18, true));
        assert_eq!(
            [0, 8, 9, 17, 18, 64].map(|i| (held.takes_in(i), held.gives_from(i))),
            [(true, false), (true, false), (false, true), (false, true), (false, false), (false, false)]
        );
        assert!([TEST_CRATE, "flint_test:nothing", "chest", "oak_planks"].iter().all(|b| holds(b).is_none()));
        // One that only keeps data has a block entity too, but no items.
        let shaft = r.block(TEST_SHAFT).unwrap().default;
        assert!(r.info(shaft).has(flag::BLOCK_ENTITY) && holds(TEST_SHAFT).is_none());
        assert_eq!((block_entity_of(TEST_SHAFT), block_entity_of(TEST_BIN), block_entity_of(TEST_CRATE)), (Some(TEST_SHAFT), Some(TEST_BIN), None));
        // Tables grow by a copy of the template's row.
        let mut rows: Vec<u32> = (0..r.vanilla_states as u32).collect();
        r.extend_states(&mut rows);
        assert_eq!(rows[glow as usize], ids::STONE as u32);
        assert!((krate.base..krate.base + 6).all(|s| rows[s as usize] == oak as u32));
        let mut per_block: Vec<u32> = (0..r.vanilla_blocks as u32).collect();
        r.extend_blocks(&mut per_block);
        assert_eq!(per_block.len(), r.blocks.len());
        assert_eq!(per_block[r.block_index(glow) as usize], r.block_index(ids::STONE) as u32);
        // Too late to add blocks once the registry is built.
        assert!(!install_custom(Vec::new()));
    }

    /// So do its fences, walls and panes. Panes have the form of vanilla's too. Fences and walls
    /// have that of a wall without a post that goes on to the same sides, which is what one walks
    /// against on Java, and those that join nothing that of a rod.
    #[test]
    fn fences_walls_and_panes_have_vanillas_states() {
        let r = registry();
        for (name, like) in [(TEST_FENCE, "oak_fence"), (TEST_WALL, "cobblestone_wall"), (TEST_PANE, "iron_bars")] {
            let (ours, theirs) = (r.block(name).unwrap(), r.block(like).unwrap());
            assert_eq!((ours.state_count(), ours.default - ours.base), (theirs.state_count(), theirs.default - theirs.base), "{name}");
            let shape = custom(name).unwrap().shape;
            for i in 0..ours.state_count() {
                let (a, b) = (ours.base + i, theirs.base + i);
                assert_eq!(r.props(a).collect::<Vec<_>>(), r.props(b).collect::<Vec<_>>());
                assert_eq!((r.like(a), r.like(b)), (Some(b), None));
                let form = r.form_of(a).unwrap();
                let sides = |s: u16| SIDES.map(|side| r.prop(s, side).is_some_and(|v| v != "none" && v != "false"));
                assert_eq!(shape.joins(i as usize), sides(a));
                if shape == Shape::Pane {
                    assert_eq!(form, b);
                } else if sides(a) == [false; 4] {
                    assert_eq!((r.block_of(form).name, r.prop(form, "facing")), ("lightning_rod", Some("up")));
                } else {
                    assert_eq!((r.block_of(form).name, r.prop(form, "up"), sides(form)), ("cobblestone_wall", Some("false"), sides(a)));
                    // As high as vanilla's, which nobody jumps over.
                    assert!(r.shapes[r.info(a).shape as usize].iter().all(|b| b[4] == 1.5));
                }
                assert_eq!(r.info(a).shape, r.info(form).shape);
                assert_eq!((r.prop(form, "waterlogged"), r.info(a).has(flag::HAS_FLUID)), (r.prop(a, "waterlogged"), r.prop(a, "waterlogged") == Some("true")));
            }
            use crate::data::items::block_extra;
            assert_eq!(block_extra(r.block_index(ours.base)).class, block_extra(r.block_index(theirs.base)).class);
            assert_eq!(r.acts_as(ours.default), like);
        }
        let is_in = |tag: &str, n: &str| crate::data::items::tags().block(tag).unwrap().contains(r.block_index(r.block(n).unwrap().base));
        assert!(is_in("fences", TEST_FENCE) && is_in("wooden_fences", TEST_FENCE) && is_in("walls", TEST_WALL) && !is_in("walls", TEST_FENCE));
        assert_eq!(Shape::Fence.kin("iron_block"), Some("nether_brick_fence"), "one that is not of wood joins those");
    }

    /// Plates and rails have vanilla's states, form, class and tags, and give off redstone as those
    /// do. A sheet on the ground has the form of a plate that nothing presses.
    #[test]
    fn plates_and_rails_have_vanillas_states() {
        use crate::data::{behavior, items};
        let r = registry();
        for (name, like) in [
            (TEST_PLATE, "stone_pressure_plate"),
            (TEST_SCALE, "light_weighted_pressure_plate"),
            (TEST_RAIL, "rail"),
            (TEST_BOOSTER, "powered_rail"),
            (TEST_DETECTOR, "detector_rail"),
            (TEST_BUTTON, "oak_button"),
            (TEST_LEVER, "lever"),
        ] {
            let (ours, theirs) = (r.block(name).unwrap(), r.block(like).unwrap());
            assert_eq!((ours.state_count(), ours.default - ours.base), (theirs.state_count(), theirs.default - theirs.base), "{name}");
            assert_eq!((r.acts_as(ours.default), r.info(ours.default).hardness), (like, 0.5));
            let shape = custom(name).unwrap().shape;
            for i in 0..ours.state_count() {
                let (a, b) = (ours.base + i, theirs.base + i);
                assert_eq!(r.props(a).collect::<Vec<_>>(), r.props(b).collect::<Vec<_>>());
                assert_eq!((r.form_of(a), r.info(a).shape), (Some(b), r.info(b).shape));
                assert!(r.shapes[r.info(a).shape as usize].is_empty(), "nobody bumps into one");
                assert_eq!(shape.is_on(i as usize), r.prop(b, "powered").map_or(!matches!(r.prop(b, "power"), None | Some("0")), |v| v == "true"));
                let facts = |s: u16| (behavior::signal_source(s), behavior::analog_output(s), behavior::push(s), behavior::fluid(s));
                assert_eq!(facts(a), facts(b));
            }
            let index = |b: &BlockDef| r.block_index(b.base);
            assert_eq!(items::block_extra(index(ours)).class, items::block_extra(index(theirs)).class);
            assert_eq!(behavior::ignite_odds(index(ours)), behavior::ignite_odds(index(theirs)));
            let kind = match shape {
                Shape::Rail(_) => "rails",
                Shape::Button(_) => "buttons",
                Shape::Lever => continue,
                _ => "pressure_plates",
            };
            assert!(items::tags().block(kind).unwrap().contains(index(ours)), "{name}");
        }
        // A torch is one block where vanilla has two, and has none of their light by itself.
        let torch = r.block(TEST_TORCH).unwrap();
        for s in torch.base..torch.base + torch.state_count() {
            let (facing, lit) = (r.prop(s, "facing").unwrap(), r.prop(s, "lit").unwrap());
            let like = if facing == "up" { r.block("torch").unwrap().default } else { r.state("wall_torch", |_| Some(facing)).unwrap() };
            assert_eq!((r.form_of(s), r.info(s).shape, r.info(s).emission), (Some(like), r.info(like).shape, if lit == "true" { 12 } else { 0 }));
            assert_eq!((behavior::push(s), behavior::signal_source(s)), (behavior::Push::Destroy, false));
        }
        assert_eq!((r.props(torch.default).collect::<Vec<_>>(), torch.state_count()), (vec![("facing", "up"), ("lit", "true")], 10));
        assert_eq!(items::block_extra(r.block_index(torch.base)).class, items::TORCH);
        for (presses, like) in [(Presses::Anything, "oak_pressure_plate"), (Presses::Beings, "stone_pressure_plate")] {
            assert_eq!(Shape::Plate(presses).kin("stone"), Some(like));
        }
        assert_eq!(Shape::Rail(Rails::Activator).kin("stone"), Some("activator_rail"));
        assert_eq!(Shape::Rail(Rails::Activator).properties().unwrap().len(), r.block("activator_rail").unwrap().props.len());
        let pad = r.block(TEST_PAD).unwrap();
        assert_eq!((pad.state_count(), r.acts_as(pad.default), r.like(pad.default)), (4, TEST_PAD, None));
        assert_eq!(r.form_of(pad.default), r.block(FLAT).map(|b| b.base));
        assert_eq!(items::block_extra(r.block_index(pad.base)).class, "CarpetBlock");
        assert!(!behavior::signal_source(pad.default) && r.shapes[r.info(pad.default).shape as usize].is_empty());
        assert_eq!(behavior::push(pad.default), behavior::Push::Destroy);
        let wool = r.block("white_wool").unwrap();
        assert_eq!(behavior::ignite_odds(r.block_index(pad.base)), behavior::ignite_odds(r.block_index(wool.base)), "it burns as what it is made of");
    }

    /// A plugin's stairs and slabs have the states of vanilla's, and to all tables they are
    /// what those are.
    #[test]
    fn stairs_and_slabs_have_vanillas_states() {
        let r = registry();
        for (name, like, template, hardness) in [(TEST_STAIRS, "oak_stairs", "oak_planks", 2.0), (TEST_HALVES, "stone_slab", "stone", 1.5)] {
            let (ours, theirs) = (r.block(name).unwrap(), r.block(like).unwrap());
            assert_eq!((ours.state_count(), ours.default - ours.base), (theirs.state_count(), theirs.default - theirs.base), "{name}");
            for i in 0..ours.state_count() {
                let (a, b) = (ours.base + i, theirs.base + i);
                assert_eq!(r.props(a).collect::<Vec<_>>(), r.props(b).collect::<Vec<_>>());
                assert_eq!(r.form_of(a), Some(b));
                let of = |s: u16| {
                    let i = r.info(s);
                    (i.shape, i.dampening, i.emission, i.flags & !(flag::REQUIRES_TOOL | flag::FLAMMABLE_LAVA))
                };
                assert_eq!(of(a), of(b), "{:?}", r.props(a).collect::<Vec<_>>());
                assert_eq!(r.info(a).hardness, hardness);
            }
            let (ours, theirs) = (r.block_index(ours.base), r.block_index(theirs.base));
            assert_eq!((r.kin_of(ours), r.kin_of(theirs)), (Some(theirs), None));
            use crate::data::items::block_extra;
            assert_eq!(block_extra(ours).class, block_extra(theirs).class);
            assert_eq!(block_extra(ours).blast_resistance, block_extra(r.block_index(r.block(template).unwrap().base)).blast_resistance);
        }
        for (tag, name) in [("stairs", TEST_STAIRS), ("slabs", TEST_HALVES)] {
            let members = crate::data::items::tags().block(tag).unwrap();
            let is_in = |n: &str| members.contains(r.block_index(r.block(n).unwrap().base));
            assert_eq!([TEST_STAIRS, TEST_HALVES, TEST_STEP].map(is_in), [TEST_STAIRS, TEST_HALVES, TEST_STEP].map(|n| n == name), "{tag}");
        }
    }

    /// Ranges of values go by vanilla's order of them, and a bound that is no value of the
    /// property lets nothing pass.
    #[test]
    fn ranges_of_values() {
        let r = registry();
        let furnace = r.state("furnace", |k| (k == "facing").then_some("west")).unwrap();
        let facing = |low, high| value_between(r.values(furnace, "facing"), "west", low, high);
        assert!(facing(None, None) && facing(Some("south"), None) && facing(Some("north"), Some("west")) && facing(None, Some("east")));
        assert!(!facing(Some("east"), None) && !facing(None, Some("south")) && !facing(Some("a"), Some("z")));
        let wheat = r.state("wheat", |k| (k == "age").then_some("5")).unwrap();
        let ages = r.values(wheat, "age");
        assert!(value_between(ages, "5", Some("3"), Some("7")) && value_is(ages, "5", "05") && !value_is(ages, "5", "5.0"));
        assert!(!value_between(ages, "5", Some("3"), Some("8")) && !value_between(ages, "5", Some("6"), None));
        let lit = r.values(furnace, "lit");
        assert!(value_between(lit, "true", Some("false"), None) && !value_between(lit, "false", Some("true"), None));
    }

    #[test]
    fn what_suffocates() {
        let r = registry();
        let does = |name: &str| r.info(r.block(name).unwrap().default).has(flag::SUFFOCATES);
        for name in ["stone", "ice", "frosted_ice", "tnt", "glowstone", "sea_lantern", "redstone_block", "observer", "beacon", "piston", "waxed_copper_bulb", "farmland", "dirt_path", "soul_sand", "mud", "shulker_box"] {
            assert!(does(name), "{name}");
        }
        for name in ["glass", "oak_leaves", "tinted_glass", "copper_grate", "mangrove_roots", "moving_piston", "oak_slab", "chest", "air", "powder_snow"] {
            assert!(!does(name), "{name}");
        }
        let out = r.with_prop(r.block("piston").unwrap().default, "extended", "true");
        assert!(!r.info(out).has(flag::SUFFOCATES));
    }
}
