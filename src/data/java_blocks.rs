//! What a plain Java client is shown for each block state.
//!
//! A Java client knows vanilla's block states and nothing else, so a block a plugin adds
//! (`blocks::Custom`) borrows the look of a vanilla state the game does not need: the
//! resource pack Flint sends gives that state the plugin block's model. The server keeps
//! the real states; only what is sent differs.
//!
//! - A solid block borrows one of the note block's states. A note block looks the same in
//!   all of its 1,350 (instrument, note, powered), and the client uses only the note, for
//!   the colour of the particle it draws when the block plays. So real note blocks are
//!   shown as the harp, unpowered, with their note (25 states), and the others are free.
//! - A note block is dark inside and hides what is behind it, whatever its model looks
//!   like, so a block that sight and light go through borrows a state of a block they go
//!   through too: leaves. A leaf block looks the same at every distance from its log and
//!   whether it is persistent, which is the server's business alone, so real leaves are
//!   shown in their default state and the other 13 of each of the 14 kinds are free. The
//!   client draws water in a waterlogged one, so those (13 more of each kind) carry the
//!   plugin blocks that stand in water. What a leaf block
//!   does by itself on a client stays: water drips from it in the rain, and most kinds let
//!   a leaf fall now and then. The kinds are used in the order of how little they do.
//! - The last of those of each kind, dry and in water, is not for plugins: it is what leaves of that
//!   kind are shown as that shake in a storm (`leaves`), so that they are coloured as they are.
//! - A block that is not a full cube borrows a state of a vanilla block of the same shape,
//!   because the client walks its player against the shape it knows. A lightning rod looks
//!   the same waxed and not, so waxed ones are shown as the others and all their states
//!   are free (16 along each axis, and 16 in water). A sculk sensor, half a block high,
//!   looks the same whatever its power, so a resting or cooling one is shown without power
//!   and the other 30 states are free (and 30 in water).
//! - Stairs and slabs borrow those of waxed cut copper, state by state: they look the same as
//!   the ones without wax, which the real ones are shown as. There are four kinds of them (one
//!   for each age of copper).
//! - Doors, trapdoors and fence gates look the same with redstone power and without, so real
//!   ones are shown without and their other states are free. A client opens a door by itself when
//!   its player clicks, and plays its sound, so one is shown as a vanilla one that opens and
//!   sounds like it: of the woods that sound like oak (eight of them), of waxed copper (four, and
//!   all their states: the real ones are shown without wax), or of iron (just the one).
//! - Panes borrow waxed copper bars, as stairs do waxed copper ones: four kinds.
//! - Fences and walls borrow walls without a post that joins nothing, or that joins one side, a
//!   corner, three sides, or two across from each other of which only one is tall: by themselves
//!   walls never stand so (the last but under a block that covers half of them, and such a one
//!   is then shown as tall on both sides). A client goes by the sides alone for what it walks
//!   against, so any of the states that join the same sides will do, of any kind of wall. A wall
//!   alone has one state only, which the real ones need: a fence or wall that joins nothing
//!   borrows a waxed lightning rod that stands.
//! - A plant borrows one of a vanilla plant's: nobody bumps into those either, they break at a
//!   touch, and they are drawn with their holes. A sugar cane and a sapling look the same at
//!   every age and stage, and a tripwire that hangs free (its outline is half a block high)
//!   whether it is powered or disarmed. One two blocks high takes two, for its halves.
//! - What lies flat on the ground (a sheet, a pressure plate, a rail) borrows what nobody bumps
//!   into and lies as low: weighted pressure plates look the same however much they give from 1
//!   to 15, and tripwires that are tied to their hooks whether they are powered or disarmed. In
//!   water the only thing with states to spare is the tip of a kelp, whose age nobody sees. Rails
//!   have many looks and there are few of those, so one past the last of them looks like
//!   vanilla's in water and like itself out of it.
//! - A liquid that fills its block, or all but its top, borrows a kelp's too: whoever is in one is
//!   in water, and swims. The picture around it is a little larger than that water. What flows
//!   and what falls borrows what lies flat, and one wades through it. One past the last of them
//!   looks like water (or vanilla's lava).
//! - A ladder, and a plant one climbs in, borrow what a client climbs in by itself: the tip of a
//!   vine of the Nether or of the caves, whose age nobody sees. Nobody bumps into those. In water a
//!   ladder borrows a kelp's, where a client swims up. A chain and a lantern borrow waxed copper
//!   ones, four kinds each, and a client is told that one climbs on those that carry a chain that
//!   says so (`climbed`).
//! - A board on a wall borrows a shelf without redstone power: which of its neighbours it goes on
//!   to shows only with it.
//! - Of a block that takes several places the first one is drawn, with all of its model, and the
//!   others are shown as barriers: full cubes nobody sees. Those need no state of their own.
//! - A block that is not drawn at all needs one state for all its ways that have one shape
//!   (and one more in water).
//! - Plugins may have more blocks than any of these have states to spare. Where they do, the pack
//!   draws nothing of the first of those states, all blocks past the last one are shown as it, and
//!   each has an entity in its place that is its look (`goes_on`, `java::conn::apart`).
//!
//! - Games older than the newest lack some of these blocks. Where they have others of the kind (leaves,
//!   saplings), they are shown what those carry in the same way, by entities (`LATE_CARRIERS`), and so they are
//!   for rods (`ROD`). Where they have none (panes, chains, lanterns and shelves before 1.21.9, doors of copper
//!   before 1.20.3), they see the game's own block that is most like the carrier.
//!
//! Without plugin blocks nothing is translated.

use super::blocks::{BlockDef, Body, COVERED, Clicks, Look, Opens, Registry, SIDES, Shape, Stand, Turn, registry};
use super::leaves::KINDS;
use crate::net::buf::{DecodeError, Put, Reader};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

/// The vanilla block whose spare states carry solid plugin blocks.
pub const CARRIER: &str = "note_block";

/// The ones whose spare states carry plugin blocks that light goes through. Spruce drops
/// no leaves; cherry drops ten times as many as the rest. (In this list and the others below what
/// came to the game late is late too: players on older versions are shown something else for it.)
const OPEN_CARRIERS: [&str; 14] = [
    "spruce_leaves",
    "azalea_leaves",
    "flowering_azalea_leaves",
    "birch_leaves",
    "oak_leaves",
    "jungle_leaves",
    "acacia_leaves",
    "dark_oak_leaves",
    "mangrove_leaves",
    "pale_oak_leaves",
    "red_poplar_leaves",
    "orange_poplar_leaves",
    "yellow_poplar_leaves",
    "cherry_leaves",
];
/// Those of the carriers that games Flint lets in lack (`java::older`), of kinds that all of them have others
/// of. Older games are shown other blocks for these, which may carry something by themselves: so there an
/// entity is the look of what one of these carries (`Shown::Late`).
const LATE_CARRIERS: [&str; 6] = ["pale_oak_leaves", "red_poplar_leaves", "orange_poplar_leaves", "yellow_poplar_leaves", "pale_oak_sapling", "poplar_sapling"];
/// What a game before 1.21.9 is shown for all `ROD_CARRIERS`, which it lacks. It has no other rods, so what
/// a plugin's rod is shown as there is one with redstone power, of which the pack draws nothing for those
/// games (`plugin::earlier_pack`), and the ones lightning strikes look as if it had not.
const ROD: &str = "lightning_rod";
/// How many states of each of the leaves do, dry and in water: all to spare but one (`Form::Leaves`).
const SPARE_LEAVES: usize = 12;

/// The ones that carry rods, and the one that carries slabs.
const ROD_CARRIERS: [&str; 4] = ["waxed_lightning_rod", "waxed_exposed_lightning_rod", "waxed_weathered_lightning_rod", "waxed_oxidized_lightning_rod"];
const SLAB_CARRIER: &str = "sculk_sensor";

/// The ones that carry stairs, and slabs that can be in either half.
const STAIR_CARRIERS: [&str; 4] =
    ["waxed_cut_copper_stairs", "waxed_exposed_cut_copper_stairs", "waxed_weathered_cut_copper_stairs", "waxed_oxidized_cut_copper_stairs"];
const HALF_CARRIERS: [&str; 4] =
    ["waxed_cut_copper_slab", "waxed_exposed_cut_copper_slab", "waxed_weathered_cut_copper_slab", "waxed_oxidized_cut_copper_slab"];

/// The ones that carry doors, trapdoors and fence gates.
const WOOD_DOORS: [&str; 8] = ["oak_door", "spruce_door", "birch_door", "jungle_door", "acacia_door", "dark_oak_door", "mangrove_door", "pale_oak_door"];
const COPPER_DOORS: [&str; 4] = ["waxed_copper_door", "waxed_exposed_copper_door", "waxed_weathered_copper_door", "waxed_oxidized_copper_door"];
const WOOD_TRAPDOORS: [&str; 8] =
    ["oak_trapdoor", "spruce_trapdoor", "birch_trapdoor", "jungle_trapdoor", "acacia_trapdoor", "dark_oak_trapdoor", "mangrove_trapdoor", "pale_oak_trapdoor"];
const COPPER_TRAPDOORS: [&str; 4] =
    ["waxed_copper_trapdoor", "waxed_exposed_copper_trapdoor", "waxed_weathered_copper_trapdoor", "waxed_oxidized_copper_trapdoor"];
const GATES: [&str; 8] = [
    "oak_fence_gate",
    "spruce_fence_gate",
    "birch_fence_gate",
    "jungle_fence_gate",
    "acacia_fence_gate",
    "dark_oak_fence_gate",
    "mangrove_fence_gate",
    "pale_oak_fence_gate",
];

/// The ones that carry beds: whether somebody is in a bed changes nothing in how it looks. (Not the
/// one of straw, which is lower.)
const BED_CARRIERS: [&str; 16] = [
    "magenta_bed",
    "lime_bed",
    "orange_bed",
    "pink_bed",
    "purple_bed",
    "cyan_bed",
    "green_bed",
    "brown_bed",
    "yellow_bed",
    "light_gray_bed",
    "gray_bed",
    "light_blue_bed",
    "blue_bed",
    "black_bed",
    "white_bed",
    "red_bed",
];

/// The ones that carry panes.
const PANE_CARRIERS: [&str; 4] = ["waxed_copper_bars", "waxed_exposed_copper_bars", "waxed_weathered_copper_bars", "waxed_oxidized_copper_bars"];

/// The walls that carry fences and walls, the ones people build least with first, but for those
/// that came late. (Those of ice and snow are left out: what a client walks over there is not what
/// a wall is.)
const WALL_CARRIERS: [&str; 35] = [
    "prismarine_wall",
    "red_sandstone_wall",
    "red_nether_brick_wall",
    "granite_wall",
    "diorite_wall",
    "andesite_wall",
    "end_stone_brick_wall",
    "polished_blackstone_wall",
    "blackstone_wall",
    "polished_blackstone_brick_wall",
    "polished_deepslate_wall",
    "deepslate_tile_wall",
    "mud_brick_wall",
    "nether_brick_wall",
    "sandstone_wall",
    "deepslate_brick_wall",
    "cobbled_deepslate_wall",
    "mossy_stone_brick_wall",
    "mossy_cobblestone_wall",
    "brick_wall",
    "stone_brick_wall",
    "cobblestone_wall",
    "tuff_wall",
    "polished_tuff_wall",
    "tuff_brick_wall",
    "resin_brick_wall",
    "sulfur_wall",
    "polished_sulfur_wall",
    "sulfur_brick_wall",
    "cinnabar_wall",
    "polished_cinnabar_wall",
    "cinnabar_brick_wall",
    "calcite_wall",
    "polished_calcite_wall",
    "polished_calcite_brick_wall",
];

/// The wooden trapdoors whose picture lies the same whichever way they face, as that of metal
/// ones does. That of the others turns with them.
const PLAIN_TRAPDOORS: [&str; 2] = ["oak_trapdoor", "dark_oak_trapdoor"];

/// The vanilla blocks that carry plugin blocks with the states of a kind of vanilla block, and
/// with which redstone power their states are spare, for a kind that has it.
fn like_carriers(shape: Shape) -> (&'static [&'static str], &'static [bool]) {
    match shape {
        Shape::Stairs => (&STAIR_CARRIERS, &[true]),
        Shape::Halves => (&HALF_CARRIERS, &[true]),
        Shape::Door(Opens::Wood) => (&WOOD_DOORS, &[true]),
        Shape::Door(Opens::Copper) => (&COPPER_DOORS, &[true, false]),
        Shape::Door(Opens::Iron) => (&["iron_door"], &[true]),
        Shape::Trapdoor(Opens::Wood) => (&WOOD_TRAPDOORS, &[true]),
        Shape::Trapdoor(Opens::Copper) => (&COPPER_TRAPDOORS, &[true, false]),
        Shape::Trapdoor(Opens::Iron) => (&["iron_trapdoor"], &[true]),
        Shape::Gate => (&GATES, &[true]),
        Shape::Pane => (&PANE_CARRIERS, &[true]),
        // (Those that somebody is in: `drawn`.)
        Shape::Bed(_) => (&BED_CARRIERS, &[true]),
        Shape::Chain => (&CHAIN_CARRIERS, &[true]),
        Shape::Lantern => (&LANTERN_CARRIERS, &[true]),
        // (The way they face says which of theirs are spare: `drawn`.)
        Shape::Button(Clicks::Wood) => (&WOOD_BUTTONS, &[]),
        Shape::Button(Clicks::Stone) => (&STONE_BUTTONS, &[]),
        Shape::Cube | Shape::Slab | Shape::Rod | Shape::Plant | Shape::TallPlant | Shape::Fence | Shape::Wall => (&[], &[]),
        Shape::Thin | Shape::Plate(_) | Shape::Rail(_) | Shape::Fluid | Shape::Ladder | Shape::Panel | Shape::Lever | Shape::Torch => (&[], &[]),
    }
}

/// The ones that carry plants. A cane comes first: it is as high as a plant, sounds like one,
/// and does nothing when the ground below it changes, while the client takes a sapling away
/// for a moment. A tripwire sounds like stone.
const PLANT_CARRIERS: [&str; 11] = [
    "sugar_cane",
    "oak_sapling",
    "spruce_sapling",
    "birch_sapling",
    "jungle_sapling",
    "acacia_sapling",
    "dark_oak_sapling",
    "cherry_sapling",
    "pale_oak_sapling",
    "poplar_sapling",
    "tripwire",
];

/// The ones that carry what lies flat on the ground, and the one that carries it in water. (The
/// plates come first: a client takes a tripwire for gone at the first tap.)
const FLAT_CARRIERS: [&str; 3] = ["light_weighted_pressure_plate", "heavy_weighted_pressure_plate", "tripwire"];
const WET_FLAT_CARRIER: &str = "kelp";

/// The ones that carry chains and lanterns.
const CHAIN_CARRIERS: [&str; 4] = ["waxed_copper_chain", "waxed_exposed_copper_chain", "waxed_weathered_copper_chain", "waxed_oxidized_copper_chain"];
const LANTERN_CARRIERS: [&str; 4] = ["waxed_copper_lantern", "waxed_exposed_copper_lantern", "waxed_weathered_copper_lantern", "waxed_oxidized_copper_lantern"];

/// The ones that carry what one climbs in, the one that is easiest to point at first. (One of the
/// caves with berries gives off light.)
const VINE_CARRIERS: [&str; 3] = ["cave_vines", "twisting_vines", "weeping_vines"];

/// The ones that carry boards on a wall, those people build least with first.
const SHELF_CARRIERS: [&str; 13] = [
    "crimson_shelf",
    "warped_shelf",
    "pale_oak_shelf",
    "mangrove_shelf",
    "bamboo_shelf",
    "cherry_shelf",
    "acacia_shelf",
    "jungle_shelf",
    "dark_oak_shelf",
    "birch_shelf",
    "spruce_shelf",
    "oak_shelf",
    "poplar_shelf",
];

/// The ones that carry buttons on floors and ceilings, where one that faces north looks as one that
/// faces south does: those that sound the same, as the client makes the sound by itself, and the
/// ones people build least with first.
const WOOD_BUTTONS: [&str; 9] = [
    "acacia_button",
    "jungle_button",
    "dark_oak_button",
    "birch_button",
    "spruce_button",
    "oak_button",
    "mangrove_button",
    "pale_oak_button",
    "poplar_button",
];
const STONE_BUTTONS: [&str; 2] = ["polished_blackstone_button", "stone_button"];

/// The one that carries what is on a wall and small. The game never has one with power that no
/// string is tied to: one state for each way it faces.
const WALL_CARRIER: &str = "tripwire_hook";

/// The one that carries what hangs down from a ceiling, and how many of its states do: the others
/// are for what one climbs in.
const CEILING_CARRIER: &str = "weeping_vines";
const CEILING_STATES: usize = 8;

/// The spare vanilla states that can carry one kind of plugin block state: blocks of a form,
/// dry or in water.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pool {
    pub form: Form,
    pub wet: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    /// Full cubes nothing shows through.
    Solid,
    /// Full cubes light goes through.
    Open,
    /// Lower halves.
    Slab,
    /// Thin rods along an axis (0 x, 1 y, 2 z).
    Rod(usize),
    /// Plants.
    Plant,
    /// One of the states of blocks like a kind of vanilla ones (stairs, doors), by vanilla's
    /// order; with redstone power, for those that look the same with it and without.
    Like(Shape, usize),
    /// Fences and walls that go on to these of the four `SIDES`, one at least.
    Barrier([bool; 4]),
    /// What lies flat on the ground: sheets, pressure plates and rails, and liquids. In water
    /// ladders too.
    Flat,
    /// Ladders, and plants one climbs in.
    Climbed,
    /// Boards on a wall, by the way they face (an index into `Turn::Horizontal`'s).
    Panel(usize),
    /// Buttons, levers and torches on a wall, by the way they face (as for boards).
    OnWall(usize),
    /// Levers on a ceiling.
    Hanging,
    /// What stands in for a kind of leaves (an index into `leaves::KINDS`).
    Leaves(u8),
}

impl Form {
    /// Whether what is on walls has it, which finds a spare state or none apart from what the same
    /// block looks like on the ground (`Room`).
    fn is_on_wall(self) -> bool {
        matches!(self, Form::OnWall(_))
    }
}

/// The state that one of the states of a fence, a wall, a button, a lever or a bed is drawn as. A wall
/// stands without a post only between two sides, or two pairs of them, that are as high as each
/// other. On floors and ceilings a button looks the same from both sides, and a lever that is down
/// as one that is up and faces the other way. A bed looks the same whether somebody is in it or not.
pub fn drawn(shape: Shape, state: usize) -> usize {
    if let Shape::Bed(_) = shape {
        return shape.with(state, "occupied", "true");
    }
    if let Shape::Button(_) | Shape::Lever = shape {
        if shape.says(state, "face") == "wall" {
            return state;
        }
        return match (shape, shape.says(state, "facing")) {
            (Shape::Lever, _) if shape.says(state, "powered") == "false" => state,
            (Shape::Lever, "north") => shape.with(shape.powered(state, false), "facing", "south"),
            (Shape::Lever, "south") => shape.with(shape.powered(state, false), "facing", "north"),
            (Shape::Lever, "west") => shape.with(shape.powered(state, false), "facing", "east"),
            (Shape::Lever, _) => shape.with(shape.powered(state, false), "facing", "west"),
            (_, "north" | "south") => shape.with(state, "facing", "south"),
            _ => shape.with(state, "facing", "west"),
        };
    }
    if shape != Shape::Wall {
        return state;
    }
    let wall = Shape::Wall;
    let [north, east, south, west] = wall.joins(state);
    if north != south || east != west || !(north || east) {
        return wall.with(state, "up", "true");
    }
    [["north", "south"], ["east", "west"]]
        .into_iter()
        .fold(state, |s, [a, b]| if wall.says(s, a) == wall.says(s, b) { s } else { wall.with(wall.with(s, a, "tall"), b, "tall") })
}

impl Pool {
    /// The pool that carries a block in one of its states.
    fn of(body: Body, stand: Stand) -> Pool {
        let form = match (body.look, body.shape) {
            (Look::Solid, _) => Form::Solid,
            (Look::Leaves(kind), _) => Form::Leaves(kind),
            (_, Shape::Cube) => Form::Open,
            (_, Shape::Slab) => Form::Slab,
            (_, Shape::Rod) => Form::Rod(body.axis(stand.way)),
            (_, Shape::Plant) if body.climbs => Form::Climbed,
            (_, Shape::Plant | Shape::TallPlant) => Form::Plant,
            (_, Shape::Ladder) => {
                if stand.wet {
                    Form::Flat
                } else {
                    Form::Climbed
                }
            }
            (_, Shape::Panel) => Form::Panel(stand.way),
            (_, Shape::Torch) => match stand.way {
                0 => Form::Plant,
                way => Form::OnWall(way - 1),
            },
            (_, shape @ (Shape::Button(_) | Shape::Lever)) => match (shape.says(stand.way, "face"), shape) {
                ("wall", _) => Form::OnWall(way_of(shape.says(stand.way, "facing"))),
                (_, Shape::Button(_)) => Form::Like(shape, drawn(shape, stand.way)),
                ("ceiling", _) => Form::Hanging,
                _ => Form::Plant,
            },
            (_, Shape::Thin | Shape::Plate(_) | Shape::Rail(_)) => Form::Flat,
            (_, Shape::Fluid) => return Pool { form: Form::Flat, wet: body.shape.is_deep(stand.way) },
            (_, Shape::Fence | Shape::Wall) => match body.shape.joins(stand.way) {
                [false, false, false, false] => Form::Rod(1),
                sides => Form::Barrier(sides),
            },
            // (Whatever their colour.)
            (_, shape @ Shape::Bed(_)) => Form::Like(Shape::Bed(0), drawn(shape, stand.way)),
            (_, shape) => Form::Like(shape, shape.powered(stand.way, true)),
        };
        Pool { form, wet: stand.wet }
    }

    /// How many states there are in it. (Constants, so that they can be asked before the
    /// block registry is built.)
    pub fn capacity(self) -> usize {
        match self.form {
            Form::Solid if self.wet => 0,
            // The note block's 1,350 less the 25 real note blocks are shown as.
            Form::Solid => 1325,
            Form::Open => OPEN_CARRIERS.len() * SPARE_LEAVES,
            Form::Leaves(_) => 1,
            Form::Slab => 30,
            Form::Plant if self.wet => 0,
            // 15 canes, a sapling of each of nine trees, and the 64 tripwires that hang free
            // less the 16 real ones are shown as.
            Form::Plant => 15 + 9 + 48,
            // The ages of a kelp but one.
            Form::Flat if self.wet => 25,
            // Two plates that give 2 to 15, and the 64 tripwires that are tied less 16.
            Form::Flat => 2 * 14 + 48,
            Form::Climbed if self.wet => 0,
            // The ages of three vines but one of each.
            Form::Climbed => VINE_CARRIERS.len() * 25 - CEILING_STATES,
            Form::OnWall(_) | Form::Hanging if self.wet => 0,
            Form::OnWall(_) => 1,
            Form::Hanging => CEILING_STATES,
            // The ways a shelf can go on to its neighbours, but for the one alone.
            Form::Panel(_) => SHELF_CARRIERS.len() * 3,
            Form::Rod(_) => ROD_CARRIERS.len() * 4,
            Form::Like(shape @ Shape::Button(_), _) => like_carriers(shape).0.len(),
            Form::Like(shape, _) => {
                let (names, powers) = like_carriers(shape);
                names.len() * powers.len()
            }
            // Those without a post, of which there is one for each way its sides can be low or
            // tall, less the ones that stand so by themselves (`drawn`).
            Form::Barrier([north, east, south, west]) => {
                let of_a_kind = match (north != south || east != west, north, east) {
                    (true, ..) => 1 << [north, east, south, west].iter().filter(|side| **side).count(),
                    (false, true, true) => 16 - 4,
                    (false, ..) => 4 - 2,
                };
                WALL_CARRIERS.len() * of_a_kind
            }
        }
    }

    /// How many of its first states are of blocks that every game has (`LATE_CARRIERS`).
    fn early(self) -> usize {
        match self.form {
            Form::Open => 9 * SPARE_LEAVES,
            Form::Plant if !self.wet => 15 + 7,
            _ => self.capacity(),
        }
    }

    /// Its states, in the order they are used.
    fn states(self, reg: &Registry) -> Box<dyn Iterator<Item = u16> + '_> {
        let wet = self.wet;
        match self.form {
            Form::Solid => {
                // (Trumpets last: older versions do not have them.)
                let trumpet = move |&s: &u16| reg.prop(s, "instrument").is_some_and(|i| i.starts_with("trumpet"));
                Box::new(spare(reg, CARRIER, wet).filter(move |s| !trumpet(s)).chain(spare(reg, CARRIER, wet).filter(trumpet)))
            }
            Form::Open => Box::new(OPEN_CARRIERS.iter().flat_map(move |name| spare(reg, name, wet).take(SPARE_LEAVES))),
            Form::Leaves(kind) => Box::new(spare(reg, KINDS[kind as usize].name, wet).skip(SPARE_LEAVES)),
            Form::Slab => Box::new(spare(reg, SLAB_CARRIER, wet)),
            // (A tripwire that is tied lies too low for a plant, and one that is not hangs too high
            // for anything flat.)
            Form::Plant => Box::new(PLANT_CARRIERS.iter().flat_map(move |name| spare(reg, name, wet)).filter(|&s| reg.prop(s, "attached") != Some("true"))),
            Form::Flat if wet => Box::new(spare(reg, WET_FLAT_CARRIER, false)),
            Form::Flat => Box::new(FLAT_CARRIERS.iter().flat_map(move |name| spare(reg, name, wet)).filter(|&s| reg.prop(s, "attached") != Some("false"))),
            Form::Climbed => {
                let vines = VINE_CARRIERS.iter().flat_map(move |name| spare(reg, name, wet));
                Box::new(vines.filter(|&s| reg.prop(s, "berries") != Some("true")).take(self.capacity()))
            }
            // (The last of the vines carries none one climbs in with these.)
            Form::Hanging => Box::new(spare(reg, CEILING_CARRIER, wet).skip(25 - CEILING_STATES)),
            Form::OnWall(way) => {
                let facing = Turn::Horizontal.property().map(|(_, values, _)| values[way]);
                Box::new(spare(reg, WALL_CARRIER, wet).filter(move |&s| reg.prop(s, "facing") == facing))
            }
            Form::Panel(way) => {
                let facing = Turn::Horizontal.property().map(|(_, values, _)| values[way]);
                Box::new(SHELF_CARRIERS.iter().flat_map(move |name| spare(reg, name, wet)).filter(move |&s| reg.prop(s, "facing") == facing))
            }
            Form::Like(shape @ Shape::Button(_), state) => {
                Box::new(like_carriers(shape).0.iter().filter_map(|name| reg.block(name)).map(move |b| b.base + state as u16))
            }
            Form::Like(shape, state) => {
                let (names, powers) = like_carriers(shape);
                let of = move |b: &BlockDef| powers.iter().map(|&p| b.base + shape.powered(state, p) as u16).collect::<Vec<_>>();
                Box::new(names.iter().filter_map(|name| reg.block(name)).flat_map(of))
            }
            Form::Barrier(sides) => {
                let of = move |b: &BlockDef| (0..b.state_count()).filter(|&s| Shape::Wall.joins(s as usize) == sides).map(|s| b.base + s).collect::<Vec<_>>();
                let is_spare = move |s: &u16| kept(reg, reg.block_of(*s), *s) != *s && (reg.prop(*s, "waterlogged") == Some("true")) == wet;
                Box::new(WALL_CARRIERS.iter().filter_map(|name| reg.block(name)).flat_map(of).filter(is_spare))
            }
            Form::Rod(axis) => {
                let ways: [&str; 2] = [["west", "east"], ["down", "up"], ["north", "south"]][axis];
                Box::new(
                    ROD_CARRIERS.iter().flat_map(move |name| spare(reg, name, wet)).filter(move |&s| reg.prop(s, "facing").is_some_and(|f| ways.contains(&f))),
                )
            }
        }
    }
}

/// Which of the looks of its block a state has. Those of one look that take the same pool share
/// a state of it: one for each value of its own properties in a block that is not drawn (which
/// may give off different light), and one for a door with redstone power and without.
fn look_of(body: Body, stand: Stand) -> usize {
    match body.shape {
        _ if body.look == Look::Unseen => stand.value,
        Shape::Fence => 0,
        shape @ (Shape::Wall | Shape::Button(_) | Shape::Lever | Shape::Bed(_)) => drawn(shape, stand.way),
        Shape::Plate(_) => body.shape.is_on(stand.way) as usize,
        // (Levels past that of one with more of it on top are never there.)
        Shape::Fluid => {
            if stand.way > 9 {
                8
            } else {
                stand.way
            }
        }
        shape if shape.has_power() => 0,
        _ => stand.way * body.values.max(1) as usize + stand.value,
    }
}

/// What is shown in the places of a block that takes several, but for its first.
const HIDDEN: &str = "barrier";

/// The pools a plugin block takes a state from: one for each of its looks.
pub fn pools(body: Body) -> Vec<Pool> {
    let seen = (0..body.states()).map(|state| body.stand(state)).filter(|stand| body.part(stand.value) == 0);
    let looks = seen.map(|stand| (Pool::of(body, stand), look_of(body, stand)));
    looks.collect::<std::collections::BTreeSet<_>>().into_iter().map(|(pool, _)| pool).collect()
}

/// Whether a block finds a spare state for each of its looks: for those out of water, for those in
/// it, and for those of buttons, levers and torches on walls. The first two go together for all but
/// ladders and what lies flat, which can have a look of their own on land alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    pub dry: bool,
    pub wet: bool,
    pub walls: bool,
}

/// Which of these blocks find a spare state for each of their looks: the first ones do. The
/// others are shown by entities, or look like vanilla's (`goes_on`).
/// (Fences and walls come after all other blocks, as they can take the last of the rods. So do
/// plates and rails, which can take the last of what sheets lie on, and ladders, which climbing
/// plants need.)
pub fn find_room(blocks: &[Body]) -> Vec<Room> {
    settle(blocks).rooms
}

/// Whether a block is shown to Java players past the last of the spare states, too: all such
/// blocks as the same one, of which nothing is drawn, and each with an entity in its place that
/// only these players are told of (`java::conn::apart`). They bump into it, point at it and walk
/// on it as what they are shown, whatever it looks like. (Not for liquids: those are drawn by how
/// high the ones around them are.)
pub fn goes_on(body: Body) -> bool {
    body.shape != Shape::Fluid && pools(body).into_iter().all(|pool| pool.capacity() > 0)
}

/// How many states of each pool these blocks take, of those that any of them takes from, and how
/// many looks there are beyond them (`goes_on`).
pub fn taken(blocks: &[Body]) -> BTreeMap<Pool, (usize, usize)> {
    let Settled { rooms, used, hollow } = settle(blocks);
    let mut out: BTreeMap<Pool, (usize, usize)> = used.into_iter().map(|(pool, n)| (pool, (n, 0))).collect();
    hollow.into_iter().for_each(|pool| out.entry(pool).or_default().0 += 1);
    for (body, room) in blocks.iter().zip(rooms).filter(|(body, _)| goes_on(**body)) {
        pools(*body).into_iter().filter(|pool| !room.has(*pool)).for_each(|pool| out.entry(pool).or_default().1 += 1);
    }
    out
}

impl Room {
    /// Whether the block has all the states it needs.
    pub fn is_whole(self) -> bool {
        self.dry && self.wet && self.walls
    }

    /// Whether the block has the states of this pool that it needs.
    fn has(self, pool: Pool) -> bool {
        match pool.form {
            form if form.is_on_wall() => self.walls,
            _ if pool.wet => self.wet,
            _ => self.dry,
        }
    }
}

/// Who has which room.
#[derive(Default)]
struct Settled {
    rooms: Vec<Room>,
    /// How many looks have a state of each pool.
    used: BTreeMap<Pool, usize>,
    /// The pools that more blocks go by than there are states, in the newest game or in an older one:
    /// the first state of each is that of all blocks that find none.
    hollow: BTreeSet<Pool>,
}

fn settle(blocks: &[Body]) -> Settled {
    // (Most blocks are like many others.)
    let mut kinds: Vec<(Body, Vec<Pool>)> = Vec::new();
    let of: Vec<usize> = blocks
        .iter()
        .map(|body| {
            kinds.iter().position(|(known, _)| known == body).unwrap_or_else(|| {
                kinds.push((*body, pools(*body)));
                kinds.len() - 1
            })
        })
        .collect();
    let mut out = Settled::default();
    // A pool that is too small loses one of its states, for which another block may have to go.
    loop {
        (out.rooms, out.used) = share(blocks, |k| &kinds[of[k]].1, &out.hollow);
        let before = out.hollow.len();
        for (k, room) in out.rooms.iter().enumerate().filter(|(k, _)| goes_on(blocks[*k])) {
            out.hollow.extend(kinds[of[k]].1.iter().filter(|pool| !room.has(**pool)));
        }
        out.hollow.extend(out.used.iter().filter(|(pool, n)| **n > pool.early()).map(|(pool, _)| *pool));
        if out.hollow.len() == before {
            return out;
        }
    }
}

/// The same with these pools being one state smaller.
fn share<'a>(blocks: &[Body], pools: impl Fn(usize) -> &'a [Pool], hollow: &BTreeSet<Pool>) -> (Vec<Room>, BTreeMap<Pool, usize>) {
    let mut used: BTreeMap<Pool, usize> = BTreeMap::new();
    let mut take = |some: &[Pool]| {
        // (They are in order: those of one pool lie together.)
        let left = |pool: &Pool| pool.capacity() - hollow.contains(pool) as usize - used.get(pool).copied().unwrap_or(0);
        let fits = some.chunk_by(|a, b| a == b).all(|same| same.len() <= left(&same[0]));
        if fits {
            some.iter().for_each(|pool| *used.entry(*pool).or_default() += 1);
        }
        fits
    };
    let mut out = vec![Room::default(); blocks.len()];
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    let last = |body: Body| body.shape.is_barrier() || matches!(body.shape, Shape::Plate(_) | Shape::Rail(_) | Shape::Fluid | Shape::Ladder);
    // (Those that no entity can show are first, then the ones with the fewest looks: that leaves the
    // fewest blocks to entities, and machines with many looks stand about in smaller numbers than
    // stone does. What is not drawn at all needs no entity either, and chains one climbs on need a
    // state that says so.)
    let looks = |k: usize| match blocks[k] {
        body if body.climbs && body.shape == Shape::Chain => 0,
        body if body.look == Look::Unseen => usize::MAX,
        _ => pools(k).len(),
    };
    order.sort_by_key(|&k| (goes_on(blocks[k]), last(blocks[k]), looks(k)));
    for k in order {
        out[k] = if blocks[k].shape.is_flat() || blocks[k].shape == Shape::Ladder {
            let (wet, dry): (Vec<Pool>, Vec<Pool>) = pools(k).iter().partition(|pool| pool.wet);
            let dry = take(&dry);
            Room { dry, wet: dry && take(&wet), walls: true }
        } else if blocks[k].shape.is_fixed() {
            let (walls, others): (Vec<Pool>, Vec<Pool>) = pools(k).iter().partition(|pool| pool.form.is_on_wall());
            Room { dry: take(&others), wet: true, walls: take(&walls) }
        } else {
            let fits = take(pools(k));
            Room { dry: fits, wet: fits, walls: true }
        };
    }
    (out, used)
}

/// The state real blocks of a carrier's kind are shown as, for one of its states: itself
/// for a state that cannot be spared.
fn kept(reg: &Registry, carrier: &BlockDef, state: u16) -> u16 {
    if carrier.name == CARRIER {
        let harp = reg.with_prop(state, "instrument", "harp");
        reg.with_prop(harp, "powered", "false")
    } else if let Some(bare) = carrier.name.strip_prefix("waxed_") {
        // The same rod, stairs, slab, door or bars without wax, which has the same properties.
        reg.block(bare).map_or(state, |bare| bare.base + (state - carrier.base))
    } else if WALL_CARRIERS.contains(&carrier.name) {
        if reg.prop(state, "up") == Some("true") { state } else { carrier.base + drawn(Shape::Wall, (state - carrier.base) as usize) as u16 }
    } else if carrier.name == SLAB_CARRIER {
        // (An active one gives off particles by itself; its states are left alone.)
        if reg.prop(state, "sculk_sensor_phase") == Some("active") { state } else { reg.with_prop(state, "power", "0") }
    } else if carrier.name == "tripwire" {
        reg.with_prop(reg.with_prop(state, "powered", "false"), "disarmed", "false")
    } else if FLAT_CARRIERS.contains(&carrier.name) {
        // A plate that is pressed looks the same however much it gives.
        if reg.prop(state, "power") == Some("0") { state } else { reg.with_prop(state, "power", "1") }
    } else if PLANT_CARRIERS.contains(&carrier.name) || carrier.name == WET_FLAT_CARRIER {
        carrier.default
    } else if VINE_CARRIERS.contains(&carrier.name) {
        reg.with_prop(state, "age", "0")
    } else if SHELF_CARRIERS.contains(&carrier.name) {
        if reg.prop(state, "powered") == Some("true") { state } else { reg.with_prop(state, "side_chain", "unconnected") }
    } else if WOOD_BUTTONS.contains(&carrier.name) || STONE_BUTTONS.contains(&carrier.name) {
        match (reg.prop(state, "face"), reg.prop(state, "facing")) {
            (Some("floor" | "ceiling"), Some("south")) => reg.with_prop(state, "facing", "north"),
            (Some("floor" | "ceiling"), Some("west")) => reg.with_prop(state, "facing", "east"),
            _ => state,
        }
    } else if BED_CARRIERS.contains(&carrier.name) {
        reg.with_prop(state, "occupied", "false")
    } else if carrier.name == WALL_CARRIER {
        if reg.prop(state, "attached") == Some("true") { state } else { reg.with_prop(state, "powered", "false") }
    } else if reg.prop(state, "powered").is_some() {
        // A door, trapdoor or fence gate.
        reg.with_prop(state, "powered", "false")
    } else {
        reg.with_prop(carrier.default, "waterlogged", reg.prop(state, "waterlogged").unwrap_or("false"))
    }
}

fn states_of(b: &BlockDef) -> std::ops::Range<u16> {
    b.base..b.base + b.state_count()
}

/// The states of a carrier that plugin blocks can borrow, in state order: the ones in water,
/// where the client draws the water, or the others.
fn spare<'a>(reg: &'a Registry, name: &str, wet: bool) -> impl Iterator<Item = u16> + 'a {
    let b = reg.block(name);
    b.into_iter().flat_map(move |b| states_of(b).filter(move |&s| kept(reg, b, s) != s && (reg.prop(s, "waterlogged") == Some("true")) == wet))
}

/// How a Java client is shown a plugin state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    /// As a vanilla state that has its look.
    As(u16),
    /// As a vanilla state of which nothing is drawn: its look is an entity's (`goes_on`).
    Apart(u16),
    /// As a vanilla state that has its look, of a block that older games lack: to those it is as if it
    /// were `Apart`, with the second state.
    Late(u16, u16),
    /// As the vanilla state it is like.
    Alike,
}

impl Shown {
    /// The state that carries it.
    fn state(self) -> Option<u16> {
        match self {
            Shown::As(state) | Shown::Late(state, _) | Shown::Apart(state) => Some(state),
            Shown::Alike => None,
        }
    }
}

/// The state that a game without a rod carrier is shown for one (`ROD`).
fn unseen_rod(reg: &Registry, state: u16) -> u16 {
    reg.state(ROD, |k| if k == "powered" { Some("true") } else { reg.prop(state, k) }).unwrap_or(state)
}

/// Whether any of these blocks, given as `assign` takes them, is shown as a rod.
pub fn any_rods(mut blocks: impl Iterator<Item = Body>) -> bool {
    blocks.any(|body| goes_on(body) && pools(body).iter().any(|pool| matches!(pool.form, Form::Rod(_))))
}

/// How each plugin state is shown, in the order of the plugin states, for blocks given as how they
/// stand.
fn assign(reg: &Registry, blocks: impl Iterator<Item = Body>) -> Vec<Shown> {
    let blocks: Vec<Body> = blocks.collect();
    let Settled { rooms, hollow, .. } = settle(&blocks);
    let mut left = BTreeMap::new();
    let first: BTreeMap<Pool, u16> = hollow.into_iter().filter_map(|pool| Some((pool, pool.states(reg).next()?))).collect();
    let mut out = Vec::new();
    for (&body, room) in blocks.iter().zip(rooms) {
        let on = goes_on(body);
        let mut one = BTreeMap::new();
        for stand in (0..body.states()).map(|state| body.stand(state)) {
            if body.part(stand.value) != 0 {
                out.push(Shown::Alike);
                continue;
            }
            let pool = Pool::of(body, stand);
            let next = || {
                let state = match room.has(pool) {
                    true => {
                        let state = left.entry(pool).or_insert_with(|| pool.states(reg).skip(first.contains_key(&pool) as usize)).next();
                        state.map(|state| match (reg.block_of(state).name, first.get(&pool)) {
                            (name, _) if ROD_CARRIERS.contains(&name) => Shown::Late(state, unseen_rod(reg, state)),
                            (name, Some(&none)) if LATE_CARRIERS.contains(&name) => Shown::Late(state, none),
                            _ => Shown::As(state),
                        })
                    }
                    false if on => first.get(&pool).copied().map(Shown::Apart),
                    false => None,
                };
                state.unwrap_or(Shown::Alike)
            };
            out.push(*one.entry((pool, look_of(body, stand))).or_insert_with(next));
        }
    }
    out
}

/// Which of the plugin states, in their order, have an entity for a look in some game, for blocks given
/// as `assign` takes them.
pub fn looks_apart(blocks: impl Iterator<Item = Body>) -> impl Iterator<Item = bool> {
    assign(registry(), blocks).into_iter().map(|shown| matches!(shown, Shown::Apart(_) | Shown::Late(..)))
}

/// What Java clients are sent for the states of blocks.
struct Table {
    /// For every state the state it goes as.
    shown: Box<[u16]>,
    /// For every state whether an entity is its look, if one is for any.
    apart: Option<Box<[bool]>>,
    /// Which plugin states are carried by a block that older games lack, by which state, and the one
    /// that is not drawn (`Shown::Late`).
    late: BTreeMap<u16, (u16, u16)>,
}

/// None when nothing is translated.
fn table() -> Option<&'static Table> {
    static T: OnceLock<Option<Table>> = OnceLock::new();
    T.get_or_init(|| {
        let reg = registry();
        if reg.state_count() == reg.vanilla_states {
            return None;
        }
        let mut shown: Vec<u16> = (0..reg.state_count() as u32).map(|s| s as u16).collect();
        let carried = assign(reg, reg.custom().map(|(c, _, _)| c.body()));
        for (s, carrier) in (reg.vanilla_states..).zip(&carried) {
            let Some(carrier) = carrier.state() else { continue };
            shown[s] = carrier;
            // Real blocks of that kind keep off the states that are borrowed.
            let b = reg.block_of(carrier);
            if shown[carrier as usize] == carrier {
                for s in states_of(b) {
                    shown[s as usize] = kept(reg, b, s);
                }
            }
        }
        // Past the last spare state a plugin block looks like the block it has the form of, as
        // that itself is shown.
        for (s, _) in (reg.vanilla_states..).zip(&carried).filter(|(_, carrier)| **carrier == Shown::Alike) {
            shown[s] = shown[look_alike(reg, s as u16) as usize];
        }
        // (A block that is not drawn at all needs no entity.)
        let drawn = |s: u16| super::blocks::custom_of(s).is_some_and(|c| c.look != Look::Unseen);
        let mut apart = vec![false; shown.len()];
        for (s, _) in (reg.vanilla_states..).zip(&carried).filter(|(_, carrier)| matches!(carrier, Shown::Apart(_))) {
            apart[s] = drawn(s as u16);
        }
        let any = apart.contains(&true);
        let of = |(s, shown): (usize, &Shown)| if let Shown::Late(state, none) = *shown { Some((s as u16, (state, none))) } else { None };
        let late = (reg.vanilla_states..).zip(&carried).filter_map(of).collect();
        Some(Table { shown: shown.into_boxed_slice(), apart: any.then(|| apart.into_boxed_slice()), late })
    })
    .as_ref()
}

/// For every state whether what a Java client sees of it is an entity's look, as the state it is
/// sent is not drawn (`goes_on`). None when there is no such state.
#[inline]
pub fn apart_table() -> Option<&'static [bool]> {
    table()?.apart.as_deref()
}

/// The same for one state.
#[inline]
pub fn is_apart(state: u16) -> bool {
    apart_table().is_some_and(|t| t.get(state as usize) == Some(&true))
}

/// Whether an entity that holds a block in this state holds an item with its look for Java clients: for
/// those that are shown it so in the world, and for those that are in an older game (an entity is the
/// same one to all).
pub fn is_held_apart(state: u16) -> bool {
    is_apart(state) || table().is_some_and(|t| t.late.contains_key(&state)) && super::blocks::custom_of(state).is_some_and(|c| c.look != Look::Unseen)
}

/// What a game has to be sent, and to be told by entities, that lacks some of the carriers: `lacks` says
/// of a state whether it does. The states to be sent as others, one after the other: those that carry a
/// look there is none of go as one that is not drawn. And the table of all that entities show (as `apart_table`).
pub fn apart_without(lacks: impl Fn(u16) -> bool) -> (Vec<(u16, u16)>, Option<Box<[bool]>>) {
    let Some(t) = table() else { return Default::default() };
    let gone: Vec<(u16, (u16, u16))> = t.late.iter().map(|(s, l)| (*s, *l)).filter(|(_, (state, _))| lacks(*state)).collect();
    if gone.is_empty() {
        return (Vec::new(), t.apart.clone());
    }
    let mut apart = t.apart.clone().unwrap_or_else(|| vec![false; t.shown.len()].into_boxed_slice());
    gone.iter().for_each(|(s, _)| apart[*s as usize] = is_held_apart(*s));
    let mut sent: Vec<(u16, u16)> = gone.into_iter().map(|(_, l)| l).collect();
    let reg = registry();
    if sent.iter().any(|(_, none)| reg.block_of(*none).name == ROD) {
        // The rod that is all plugins' past the last one is not drawn there either (`Shown::Apart`).
        let carried = t.shown[reg.vanilla_states as usize..].iter().filter(|&&s| ROD_CARRIERS.contains(&reg.block_of(s).name));
        sent.extend(carried.map(|&s| (s, unseen_rod(reg, s))));
        // And real ones are never shown with power (last, as the others go as one with it).
        let real = [ROD].into_iter().chain(ROD_CARRIERS.map(|name| &name["waxed_".len()..])).filter_map(|name| reg.block(name));
        let on = real.flat_map(states_of).filter(|&s| reg.prop(s, "powered") == Some("true"));
        let off = |s: u16| reg.state(ROD, |k| if k == "powered" { Some("false") } else { reg.prop(s, k) }).unwrap_or(s);
        sent.extend(on.map(|s| (s, off(s))));
    }
    (sent, Some(apart))
}

/// The vanilla state a plugin block's state looks like where it has no look of its own:
/// stairs, doors and the like as vanilla's of about the same material, a torch as vanilla's, and
/// another block as the one it was made from.
pub fn look_alike(reg: &Registry, state: u16) -> u16 {
    if super::places::is_other(state) {
        let wet = reg.prop(state, "waterlogged").unwrap_or("false");
        return reg.state(HIDDEN, |k| (k == "waterlogged").then_some(wet)).unwrap_or(0);
    }
    if super::blocks::custom(reg.block_of(state).name).is_some_and(|c| c.body().shape == Shape::Torch) {
        return reg.form_of(state).unwrap_or(0);
    }
    let like = reg.like(state).or_else(|| reg.template_of(state)).unwrap_or(0);
    // (A client sees by itself that there is more water above.)
    if reg.prop(state, "level") == Some(COVERED) && reg.block_of(like).name == "water" { reg.with_prop(like, "level", "0") } else { like }
}

/// Whether a Java client sees the block's own look for this state of a plugin block. (Not for
/// liquids past the last spare states, and all places but the first of a block with several.)
pub fn has_own_look(state: u16) -> bool {
    let reg = registry();
    reg.is_custom(state) && shown(state) != shown(look_alike(reg, state))
}

/// The state a Java client is sent for one that an entity shows, falling say or about to blow up:
/// where nothing is drawn of that state, stone in its place.
pub fn shown_moving(state: u16) -> u16 {
    static STONE: OnceLock<u16> = OnceLock::new();
    if is_apart(state) { *STONE.get_or_init(|| registry().block("stone").map_or(0, |b| b.default)) } else { shown(state) }
}

/// Whether a Java client can tell a plugin block in this state from all others by the state it is
/// sent. (Not where an entity is its look: those blocks are all the same one to the client.)
pub fn is_known_by_look(state: u16) -> bool {
    has_own_look(state) && !is_apart(state)
}

/// The translation as a table indexed by state, or None when nothing is translated (no
/// plugin blocks): for encoders that go through many states.
#[inline]
pub fn shown_table() -> Option<&'static [u16]> {
    table().map(|t| &*t.shown)
}

/// The state a Java client is sent for `state`.
#[inline]
pub fn shown(state: u16) -> u16 {
    match table() {
        None => state,
        Some(t) => t.shown.get(state as usize).copied().unwrap_or(state),
    }
}

/// The states that carry plugins' beds, each with that of the game's bed which is most like the
/// plugin's: what a Java client is to be shown there that draws every bed by itself.
pub fn carried_beds() -> Vec<(u16, u16)> {
    let reg = registry();
    let is_bed = |s: &u16| super::blocks::custom_of(*s).is_some_and(|c| matches!(c.body().shape, Shape::Bed(_))) && !is_apart(*s);
    let states = (reg.vanilla_states..reg.state_count()).map(|s| s as u16).filter(is_bed);
    states.filter_map(|s| Some((shown(s), reg.with_prop(reg.like(s)?, "occupied", "false")))).collect()
}

/// The light of a plugin block that a Java client has wrong, because the state it is shown gives
/// less (a note block gives none) or more (a lantern gives all there is): the faintest there may be
/// where it stands, and the brightest a client may take it for. None for every other state.
#[inline]
pub fn hidden_glow(state: u16) -> Option<(u8, u8)> {
    let reg = registry();
    if !reg.is_custom(state) {
        return None;
    }
    let (light, taken) = (reg.info(state).emission, reg.info(shown(state)).emission);
    (light != taken).then_some((light.max(1), light.max(taken)))
}

/// The faintest such light among the plugin blocks, or None when there is none of them:
/// then no Java client ever needs light from the server.
pub fn faintest_glow() -> Option<u8> {
    static T: OnceLock<Option<u8>> = OnceLock::new();
    *T.get_or_init(|| {
        let reg = registry();
        (reg.vanilla_states..reg.state_count()).filter_map(|s| hidden_glow(s as u16)).map(|(faintest, _)| faintest).min()
    })
}

/// A state's properties as a resource pack's blockstates file names them.
pub fn variant(reg: &Registry, state: u16) -> String {
    reg.props(state).map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",")
}

/// A vanilla block that carries plugin blocks, for the resource pack.
pub struct Carrier {
    pub name: &'static str,
    /// It is put together from more than one model: a wall, a pane or a shelf.
    pub joined: bool,
    /// Its properties, with their values.
    properties: Vec<(&'static str, Vec<&'static str>)>,
    pub variants: Vec<Variant>,
}

/// One state of a carrier.
pub struct Variant {
    /// Its name in the resource pack.
    pub name: String,
    /// The plugin state it carries, if any (its index among all plugin states; the first,
    /// for a block that is not drawn).
    pub carries: Option<usize>,
    /// Nothing is drawn of it, as entities are the looks of all the blocks it stands for.
    pub hollow: bool,
    /// The models the state has in the game itself: more than one for a wall, which is put
    /// together.
    pub own: Vec<Model>,
}

/// A model, and how it stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    pub name: String,
    /// How far it is turned about x, then about y, in degrees.
    pub turned: (u32, u32),
    /// Its pictures lie as they would if it were not turned.
    pub locked: bool,
}

/// How the game draws a door, trapdoor or fence gate in one of its states: what the name of its
/// model has after the block's own, and how far that is turned. The picture of a trapdoor turns
/// with it, or not (`turns`).
pub fn swing_model(shape: Shape, state: usize, turns: bool) -> (&'static str, (u32, u32)) {
    let is = |name: &str, value: &str| shape.says(state, name) == value;
    let from_north = way_turned(shape.says(state, "facing"));
    let (open, top) = (is("open", "true"), is("half", "top"));
    match shape {
        Shape::Door(_) => {
            let right = is("hinge", "right");
            let model = match (is("half", "upper"), right, open) {
                (false, false, false) => "_bottom_left",
                (false, false, true) => "_bottom_left_open",
                (false, true, false) => "_bottom_right",
                (false, true, true) => "_bottom_right_open",
                (true, false, false) => "_top_left",
                (true, false, true) => "_top_left_open",
                (true, true, false) => "_top_right",
                (true, true, true) => "_top_right_open",
            };
            // (They are made for a door that faces east.)
            let more = match (open, right) {
                (false, _) => 270,
                (true, false) => 0,
                (true, true) => 180,
            };
            (model, (0, (from_north + more) % 360))
        }
        Shape::Trapdoor(_) if open && top && turns => ("_open", (180, (from_north + 180) % 360)),
        Shape::Trapdoor(_) if open => ("_open", (0, from_north)),
        Shape::Trapdoor(_) => (if top { "_top" } else { "_bottom" }, (0, if turns { from_north } else { 0 })),
        Shape::Gate => {
            let model = match (is("in_wall", "true"), open) {
                (false, false) => "",
                (false, true) => "_open",
                (true, false) => "_wall",
                (true, true) => "_wall_open",
            };
            (model, (0, (from_north + 180) % 360))
        }
        _ => ("", (0, 0)),
    }
}

/// How a wall is put together in one of its states: what the names of its models have after the
/// block's own, and how far each is turned about y.
pub fn wall_models(state: usize) -> Vec<(&'static str, u32)> {
    let post = (Shape::Wall.says(state, "up") == "true").then_some(("_post", 0));
    let side = |(side, y)| match Shape::Wall.says(state, side) {
        "low" => Some(("_side", y)),
        "tall" => Some(("_side_tall", y)),
        _ => None,
    };
    post.into_iter().chain(SIDES.into_iter().zip([0, 90, 180, 270]).filter_map(side)).collect()
}

/// The states of a wall, fence or pane in as few conditions as say which they are: in each, the
/// values that some of the properties may have. (The game's `when` in a `multipart`.)
pub fn conditions(shape: Shape, states: impl Iterator<Item = usize>) -> Vec<Vec<(&'static str, Vec<&'static str>)>> {
    conditions_of(shape.properties().unwrap_or_default(), states)
}

/// The same for the states of any block with these properties.
fn conditions_of<'a>(all: &[(&'a str, &[&'a str])], states: impl Iterator<Item = usize>) -> Vec<Vec<(&'a str, Vec<&'a str>)>> {
    let exact = |mut state: usize| {
        let mut one: Vec<Vec<&str>> = all.iter().rev().map(|(_, values)| (vec![values[state % values.len()]], state /= values.len()).0).collect();
        one.reverse();
        one
    };
    let mut out: std::collections::BTreeSet<Vec<Vec<&str>>> = states.map(exact).collect();
    for i in 0..all.len() {
        // Those that differ in this property alone are one.
        let mut by_rest = BTreeMap::new();
        for mut one in out {
            let mine = std::mem::take(&mut one[i]);
            by_rest.entry(one).or_insert_with(Vec::new).extend(mine);
        }
        out = by_rest.into_iter().map(|(rest, values)| [&rest[..i], &[values], &rest[i + 1..]].concat()).collect();
    }
    let said = |one: Vec<Vec<&'a str>>| all.iter().zip(one).filter(|((_, values), some)| some.len() < values.len()).map(|((name, _), some)| (*name, some));
    out.into_iter().map(|one| said(one).collect()).collect()
}

/// One of `Turn::Horizontal`'s ways, as an index into them.
fn way_of(facing: &str) -> usize {
    Turn::Horizontal.property().and_then(|(_, values, _)| values.iter().position(|v| *v == facing)).unwrap_or(0)
}

/// How the game turns a button or a lever (about x, then about y) in one of its states.
pub fn turned_on(face: &str, facing: &str) -> (u32, u32) {
    match face {
        "ceiling" => (180, (way_turned(facing) + 180) % 360),
        "wall" => (90, way_turned(facing)),
        _ => (0, way_turned(facing)),
    }
}

/// How far what faces a way is turned about y, if it faces north by itself.
pub fn way_turned(facing: &str) -> u32 {
    match facing {
        "east" => 90,
        "south" => 180,
        "west" => 270,
        _ => 0,
    }
}

/// The models the game itself draws a carrier's state with. (Waxed rods, chains and bars are never
/// sent as themselves, so which way those point does not matter.)
fn own_models(reg: &Registry, carrier: &BlockDef, state: u16) -> Vec<Model> {
    if WALL_CARRIERS.contains(&carrier.name) {
        let part = |(model, y)| Model { name: format!("{}{model}", carrier.name), turned: (0, y), locked: true };
        return wall_models((state - carrier.base) as usize).into_iter().map(part).collect();
    }
    if PANE_CARRIERS.contains(&carrier.name) {
        return Vec::new();
    }
    if SHELF_CARRIERS.contains(&carrier.name) {
        let is = |k: &str| reg.prop(state, k).unwrap_or_default();
        let turned = (0, way_turned(is("facing")));
        let more = if is("powered") == "true" { is("side_chain") } else { "unpowered" };
        return [String::new(), format!("_{more}")].map(|part| Model { name: format!("{}{part}", carrier.name), turned, locked: false }).to_vec();
    }
    vec![own_model(reg, carrier, state)]
}

/// The one of those that are drawn with a single model.
fn own_model(reg: &Registry, carrier: &BlockDef, state: u16) -> Model {
    let is = |k: &str, v: &str| reg.prop(state, k) == Some(v);
    let doors = [Shape::Door(Opens::Wood), Shape::Door(Opens::Copper), Shape::Door(Opens::Iron)];
    let trapdoors = [Shape::Trapdoor(Opens::Wood), Shape::Trapdoor(Opens::Copper), Shape::Trapdoor(Opens::Iron)];
    let bare = carrier.name.strip_prefix("waxed_").unwrap_or(carrier.name);
    if let Some(shape) = doors.into_iter().chain(trapdoors).chain([Shape::Gate]).find(|&shape| like_carriers(shape).0.contains(&carrier.name)) {
        let turns = WOOD_TRAPDOORS.contains(&carrier.name) && !PLAIN_TRAPDOORS.contains(&carrier.name);
        let (model, turned) = swing_model(shape, (state - carrier.base) as usize, turns);
        return Model { name: format!("{bare}{model}"), turned, locked: shape == Shape::Gate };
    }
    if WOOD_BUTTONS.contains(&carrier.name) || STONE_BUTTONS.contains(&carrier.name) {
        let face = reg.prop(state, "face").unwrap_or_default();
        let turned = turned_on(face, reg.prop(state, "facing").unwrap_or_default());
        return Model { name: format!("{bare}{}", if is("powered", "true") { "_pressed" } else { "" }), turned, locked: face == "wall" };
    }
    let (name, y) = match carrier.name {
        SLAB_CARRIER => (if is("sculk_sensor_phase", "inactive") { "sculk_sensor_inactive" } else { "sculk_sensor_active" }.into(), 0),
        "tripwire" => {
            // The sides it goes on to, clockwise from the north: the game has a model for each
            // way to combine them, and turns it.
            let sides = ["north", "east", "south", "west"].map(|k| is(k, "true"));
            let (model, y) = match sides {
                [false, false, false, false] | [true, false, true, false] => ("ns", 0),
                [false, true, false, true] => ("ns", 90),
                [true, true, true, true] => ("nsew", 0),
                _ => {
                    let (name, first) = match sides.iter().filter(|&&s| s).count() {
                        1 => ("n", [true, false, false, false]),
                        2 => ("ne", [true, true, false, false]),
                        _ => ("nse", [true, true, true, false]),
                    };
                    let turned = |by: usize| std::array::from_fn::<_, 4, _>(|i| first[(i + 4 - by) % 4]) == sides;
                    (name, (0..4).find(|&by| turned(by)).unwrap_or(0) as u32 * 90)
                }
            };
            (format!("tripwire_{}{model}", if is("attached", "true") { "attached_" } else { "" }), y)
        }
        WALL_CARRIER => {
            let tied = if is("attached", "true") { "_attached" } else { "" };
            (format!("{bare}{tied}{}", if is("powered", "true") { "_on" } else { "" }), way_turned(reg.prop(state, "facing").unwrap_or_default()))
        }
        name if BED_CARRIERS.contains(&name) => {
            (format!("{name}_{}", reg.prop(state, "part").unwrap_or_default()), way_turned(reg.prop(state, "facing").unwrap_or_default()))
        }
        "cave_vines" if is("berries", "true") => ("cave_vines_lit".into(), 0),
        name if LANTERN_CARRIERS.contains(&name) && is("hanging", "true") => (format!("{bare}_hanging"), 0),
        name if FLAT_CARRIERS.contains(&name) => (format!("{name}{}", if is("power", "0") { "" } else { "_down" }), 0),
        _ => (bare.into(), 0),
    };
    Model { name, turned: (0, y), locked: false }
}

impl Carrier {
    /// Some of its states as few conditions as say which they are (see `conditions`).
    pub fn conditions(&self, states: impl Iterator<Item = usize>) -> Vec<Vec<(&'static str, Vec<&'static str>)>> {
        let all: Vec<(&'static str, &[&'static str])> = self.properties.iter().map(|(name, values)| (*name, values.as_slice())).collect();
        conditions_of(&all, states)
    }
}

/// The vanilla blocks a Java client is to climb on though it would not by itself: those that carry
/// chains of plugins' that one climbs on. (No real block is shown as one of them.)
pub fn climbed() -> impl Iterator<Item = &'static BlockDef> {
    let reg = registry();
    let ropes = reg.custom().filter(|(c, ..)| c.climbs && c.shape == Shape::Chain).filter_map(|(c, ..)| reg.block(c.name));
    ropes.filter(|b| is_known_by_look(b.base)).map(|b| reg.block_of(shown(b.base)))
}

/// How many of plugins' chains a Java client climbs on at the least. (Not on those past the last
/// one: the state they are sent as is that of chains nobody climbs on, too.)
pub fn climbing_chains() -> usize {
    CHAIN_CARRIERS.len() - 1
}

/// The tags a Java client is told, with those blocks among the ones it climbs on (`body` is that of
/// `ClientboundUpdateTagsPacket`). None: there are no such blocks.
pub fn tags_with_climbed(body: &[u8]) -> Option<Vec<u8>> {
    let reg = registry();
    let mut more: Vec<i32> = climbed().map(|b| reg.network_id(reg.block_index(b.default)) as i32).collect();
    more.sort_unstable();
    more.dedup();
    if more.is_empty() {
        return None;
    }
    with_climbed(body, &more).ok()
}

/// The same for blocks with these ids.
fn with_climbed(body: &[u8], more: &[i32]) -> Result<Vec<u8>, DecodeError> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 8);
    for _ in 0..r.uvar()? {
        let blocks = r.str(256)? == "minecraft:block";
        for _ in 0..r.uvar()? {
            let climbable = r.str(256)? == "minecraft:climbable";
            let count = r.uvar()?;
            if blocks && climbable {
                // (All up to the number of them stays, and so does all from the first of them on.)
                let from = body.len() - r.remaining();
                let mut head = Vec::new();
                head.var(count as i32);
                out.extend_from_slice(&body[..from - head.len()]);
                out.var((count as usize + more.len()) as i32);
                more.iter().for_each(|&id| out.var(id));
                out.extend_from_slice(&body[from..]);
                return Ok(out);
            }
            for _ in 0..count {
                r.uvar()?;
            }
        }
    }
    Ok(body.to_vec())
}

/// The carriers in use for plugin blocks given as `assign` takes them.
pub fn carriers(blocks: impl Iterator<Item = Body>) -> Vec<Carrier> {
    let reg = registry();
    let mut by_state = BTreeMap::new();
    for (i, shown) in assign(reg, blocks).into_iter().enumerate() {
        if let Some(state) = shown.state() {
            by_state.entry(state).or_insert(if matches!(shown, Shown::Apart(_)) { None } else { Some(i) });
        }
        if let Shown::Late(_, none) = shown {
            // (The rods' is drawn in the newest game.)
            if reg.block_of(none).name != ROD {
                by_state.insert(none, None);
            }
        }
    }
    let mut used: Vec<u16> = by_state.keys().map(|&s| reg.block_index(s)).collect();
    used.dedup();
    used.into_iter()
        .map(|b| &reg.blocks[b as usize])
        .map(|b| Carrier {
            name: b.name,
            joined: WALL_CARRIERS.contains(&b.name) || PANE_CARRIERS.contains(&b.name) || SHELF_CARRIERS.contains(&b.name),
            properties: b.props.iter().map(|p| (p.name, p.values.clone())).collect(),
            variants: states_of(b)
                .map(|s| Variant {
                    name: variant(reg, s),
                    carries: by_state.get(&s).copied().flatten(),
                    hollow: by_state.get(&s) == Some(&None),
                    own: own_models(reg, b, s),
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::{Rails, TEST_BOOSTER, TEST_DETECTOR, TEST_PAD, TEST_PLATE, TEST_RAIL, TEST_SCALE, TEST_WALL, TEST_WINDOW, Turn};
    use crate::data::blocks::{TEST_AXLE, TEST_DOOR, TEST_FENCE, TEST_GATE, TEST_HALVES, TEST_HATCH, TEST_HERB, TEST_PANE, TEST_SHAFT, TEST_STAIRS, TEST_STEP};
    use crate::data::blocks::{TEST_BED, TEST_BUTTON, TEST_CHAIN, TEST_LADDER, TEST_LANTERN, TEST_LEVER, TEST_PANEL, TEST_TORCH, TEST_VINE};

    /// The blocks every test build has, as `assign` takes them.
    fn blocks() -> impl Iterator<Item = Body> {
        registry().custom().map(|(c, _, _)| c.body())
    }

    #[test]
    fn there_are_as_many_spare_states_as_plugins_are_told() {
        let reg = registry();
        let dry = |form| Pool { form, wet: false };
        assert_eq!(reg.block(CARRIER).unwrap().state_count(), 1350);
        for form in [
            Form::Solid,
            Form::Open,
            Form::Slab,
            Form::Rod(0),
            Form::Rod(1),
            Form::Rod(2),
            Form::Plant,
            Form::Flat,
            Form::Climbed,
            Form::Panel(0),
            Form::Panel(3),
            Form::OnWall(0),
            Form::OnWall(3),
            Form::Hanging,
            Form::Leaves(0),
            Form::Leaves(13),
            Form::Like(Shape::Button(Clicks::Wood), 2),
            Form::Like(Shape::Button(Clicks::Stone), 5),
        ] {
            for wet in [false, true] {
                let pool = Pool { form, wet };
                assert_eq!(pool.states(reg).count(), pool.capacity(), "{pool:?}");
                assert!(pool.states(reg).all(|s| reg.prop(s, "waterlogged").is_none_or(|w| (w == "true") == wet)), "{pool:?}");
                assert!(pool.states(reg).all(|s| kept(reg, reg.block_of(s), s) != s), "{pool:?}: no real block is shown as that");
            }
        }
        assert_eq!(Pool { form: Form::Solid, wet: true }.capacity(), 0, "no note block stands in water");
        // Every kind of leaves there is, and light goes through every spare state.
        assert_eq!(reg.blocks.iter().filter(|b| b.name.ends_with("_leaves") && b.props.iter().any(|p| p.name == "distance")).count(), OPEN_CARRIERS.len());
        for s in OPEN_CARRIERS.iter().flat_map(|name| spare(reg, name, false)) {
            let i = reg.info(s);
            assert_eq!((i.dampening, i.emission, i.has(crate::data::blocks::flag::CAN_OCCLUDE)), (1, 0, false));
            assert_eq!(reg.prop(s, "waterlogged"), Some("false"));
            assert_eq!(i.shape, reg.info(crate::data::generated::STONE).shape, "a full cube to walk on");
        }
        // The smaller shapes: a carrier is all the block tables say the plugin block is,
        // but for what a client does not go by, dry or in water.
        let stone = reg.info(crate::data::generated::STONE).shape;
        let axle = reg.block(TEST_AXLE).unwrap().default;
        let blocks = [
            (dry(Form::Slab), reg.block(TEST_STEP).unwrap().default),
            (dry(Form::Rod(1)), axle),
            (Pool { form: Form::Rod(1), wet: true }, reg.with_prop(axle, "waterlogged", "true")),
        ];
        for (pool, block) in blocks {
            use crate::data::blocks::flag;
            let of = |s: u16| {
                let i = reg.info(s);
                let flags = i.flags & !(flag::REQUIRES_TOOL | flag::BLOCK_ENTITY | flag::FLAMMABLE_LAVA);
                (i.shape, i.dampening, i.emission, flags, crate::data::outlines::bounds(s, [0; 3]))
            };
            let model = pool.states(reg).next().unwrap();
            assert_ne!(reg.info(model).shape, stone);
            assert!(pool.states(reg).all(|s| of(s) == of(model)), "{pool:?}");
            assert_eq!(of(block), of(model), "{pool:?}");
        }
        // Nothing is given twice, and past the last one entities are the looks.
        let body = |look, turn| Body { look, turn, ..Default::default() };
        let windows = dry(Form::Open).capacity() + 2;
        let many = assign(reg, std::iter::repeat_n(body(Look::SeeThrough, Turn::Fixed), windows).chain([body(Look::Solid, Turn::Axis)]));
        // (Those are shown as the very first one, of which nothing is drawn.)
        let first = dry(Form::Open).states(reg).next().unwrap();
        let apart = |s: &&Shown| matches!(s, Shown::Apart(_));
        assert_eq!(many.iter().filter(apart).collect::<Vec<_>>(), [&Shown::Apart(first); 3]);
        let states: std::collections::BTreeSet<u16> = many.iter().filter_map(|s| s.state()).collect();
        assert_eq!((states.len(), dry(Form::Open).capacity()), (dry(Form::Open).capacity() + 3, 168));
        // Blocks that can stand in water use up as many states in water as dry ones.
        let many = assign(reg, std::iter::repeat_n(Body { wet: true, ..body(Look::SeeThrough, Turn::Fixed) }, windows));
        assert_eq!((many.len(), many.iter().filter(apart).count()), (windows * 2, 6));
        // The pack is told that nothing is drawn of that state, and who has all the others.
        let made = carriers(std::iter::repeat_n(body(Look::SeeThrough, Turn::Fixed), windows));
        let all: Vec<&Variant> = made.iter().flat_map(|c| &c.variants).collect();
        let hollow: Vec<&&Variant> = all.iter().filter(|v| v.hollow).collect();
        assert_eq!((hollow.len(), hollow[0].carries, hollow[0].name.contains("waterlogged=true")), (1, None, false));
        assert_eq!(all.iter().filter_map(|v| v.carries).max(), Some(166));
        assert_eq!(looks_apart(std::iter::repeat_n(body(Look::SeeThrough, Turn::Fixed), windows)).filter(|apart| *apart).count(), 3 + 4 * SPARE_LEAVES);
        // As long as all of them find room in every game, that one is as good as the others.
        let early = dry(Form::Open).early();
        let many = assign(reg, std::iter::repeat_n(body(Look::SeeThrough, Turn::Fixed), early));
        assert!(many.contains(&Shown::As(first)) && many.iter().all(|s| matches!(s, Shown::As(_))));
        // With one more it is the look of nothing, and what comes after is on blocks that some games lack.
        let many = assign(reg, std::iter::repeat_n(body(Look::SeeThrough, Turn::Fixed), early + 1));
        assert_eq!(many.iter().filter(|s| matches!(s, Shown::Late(_, none) if *none == first)).count(), 2);
        assert!(!many.contains(&Shown::As(first)) && !many.iter().any(|s| apart(&s)));
        for form in [Form::Open, Form::Plant] {
            let of: Vec<&str> = dry(form).states(reg).map(|s| reg.block_of(s).name).collect();
            assert_eq!(of.iter().position(|name| LATE_CARRIERS.contains(name)), Some(dry(form).early()));
        }
    }

    /// An older game has no rods with wax: what a plugin's is shown as there is one that is not drawn, and
    /// no real one is ever shown so.
    #[test]
    fn older_games_have_other_rods() {
        let reg = registry();
        let lacks = |s: u16| ROD_CARRIERS.contains(&reg.block_of(s).name);
        let (sent, apart) = apart_without(lacks);
        let axle = reg.block(TEST_AXLE).unwrap().default;
        let to = |s: u16| sent.iter().rev().find(|(from, _)| *from == s).map(|(_, to)| *to);
        let none = to(shown(axle)).unwrap();
        assert_eq!((reg.block_of(none).name, reg.prop(none, "powered"), reg.prop(none, "facing")), (ROD, Some("true"), reg.prop(shown(axle), "facing")));
        assert!(apart.unwrap()[axle as usize] && is_held_apart(axle) && !is_apart(axle));
        assert_eq!(to(none), Some(reg.with_prop(none, "powered", "false")));
        assert!(sent.iter().position(|(s, _)| *s == none) > sent.iter().rposition(|(s, _)| lacks(*s)));
        assert!(apart_without(|_| false).0.is_empty());
    }

    /// Blocks of every shape but liquids are shown past the last spare state, too.
    #[test]
    fn there_is_no_end_to_blocks() {
        use crate::data::blocks::{Presses, Rails};
        let reg = registry();
        let shapes = [
            Shape::Slab,
            Shape::Rod,
            Shape::Thin,
            Shape::Panel,
            Shape::Stairs,
            Shape::Halves,
            Shape::Door(Opens::Wood),
            Shape::Door(Opens::Iron),
            Shape::Trapdoor(Opens::Copper),
            Shape::Gate,
            Shape::Fence,
            Shape::Wall,
            Shape::Pane,
            Shape::Plate(Presses::Anything),
            Shape::Rail(Rails::Plain),
            Shape::Rail(Rails::Powered),
            Shape::Ladder,
            Shape::Chain,
            Shape::Lantern,
            Shape::Plant,
            Shape::TallPlant,
        ];
        for shape in shapes {
            let turn = match shape {
                Shape::Rod => Turn::Axis,
                Shape::Panel => Turn::Horizontal,
                _ => Turn::Fixed,
            };
            let wet = !matches!(shape, Shape::Plant | Shape::TallPlant | Shape::Door(_) | Shape::Gate | Shape::Plate(_));
            let one = Body { look: Look::SeeThrough, shape, turn, wet, ..Default::default() };
            assert!(goes_on(one), "{shape:?}");
            let shown = assign(reg, std::iter::repeat_n(one, 200));
            let hollow: std::collections::BTreeSet<u16> = shown.iter().filter_map(|s| if let Shown::Apart(s) = s { Some(*s) } else { None }).collect();
            let own: std::collections::BTreeSet<u16> = shown.iter().filter_map(|s| if let Shown::As(s) = s { Some(*s) } else { None }).collect();
            assert!(!shown.contains(&Shown::Alike) && !hollow.is_empty() && hollow.is_disjoint(&own), "{shape:?}");
            // What a player bumps into there is what it is for one that has a state.
            let (first, last) = (&shown[..one.states()], &shown[shown.len() - one.states()..]);
            assert!(last.iter().all(|s| matches!(s, Shown::Apart(_))), "{shape:?}");
            for (k, (a, b)) in first.iter().zip(last).enumerate() {
                let form = |s: &Shown| s.state().map(|s| (reg.info(s).shape, reg.prop(s, "waterlogged").unwrap_or("false") == "true"));
                assert_eq!(form(a).map(|f| f.0), form(b).map(|f| f.0), "{shape:?} {k}");
                assert!(a == b || form(a).map(|f| f.1) == form(b).map(|f| f.1) || shape.is_flat(), "{shape:?} {k}");
            }
        }
        // Liquids have no such way out, so they are the first to be given room.
        let liquid = Body { look: Look::SeeThrough, shape: Shape::Fluid, ..Default::default() };
        let plate = Body { look: Look::SeeThrough, shape: Shape::Plate(Presses::Anything), ..Default::default() };
        let rooms = find_room(&[[plate; 60].as_slice(), &[liquid; 3]].concat());
        assert!(rooms[60..].iter().all(|room| room.dry && room.wet) && rooms[..60].iter().any(|room| !room.dry));
        assert!(!goes_on(liquid) && !find_room(&[liquid; 20])[19].dry);
    }

    /// Blocks smaller than a cube borrow vanilla blocks of their shape.
    #[test]
    fn rods_and_slabs_borrow_blocks_of_their_shape() {
        let reg = registry();
        let axle = reg.block(TEST_AXLE).unwrap();
        let rod = "waxed_lightning_rod";
        let way = |s: u16| (reg.block_of(shown(s)).name, reg.prop(shown(s), "facing").unwrap(), reg.prop(shown(s), "waterlogged").unwrap());
        assert_eq!(states_of(axle).step_by(2).map(way).collect::<Vec<_>>(), [(rod, "east", "false"), (rod, "up", "false"), (rod, "north", "false")]);
        assert_eq!(states_of(axle).skip(1).step_by(2).map(way).collect::<Vec<_>>(), [(rod, "east", "true"), (rod, "up", "true"), (rod, "north", "true")]);
        for s in states_of(axle) {
            assert_eq!(reg.info(s).shape, reg.info(shown(s)).shape, "the server walks mobs against what the client sees");
        }
        // Real waxed rods are shown as bare ones, which look the same.
        let real = reg.state(rod, |k| Some(if k == "facing" { "north" } else { "true" })).unwrap();
        assert_eq!((reg.block_of(shown(real)).name, reg.props(shown(real)).collect::<Vec<_>>()), ("lightning_rod", reg.props(real).collect()));
        assert_eq!(shown(reg.block("lightning_rod").unwrap().base), reg.block("lightning_rod").unwrap().base);
        // Four slabs, and real sculk sensors that look as they did.
        let step = reg.block(TEST_STEP).unwrap();
        let sent: std::collections::BTreeSet<u16> = states_of(step).map(shown).collect();
        assert_eq!(sent.len(), 4);
        assert!(sent.iter().all(|&s| reg.block_of(s).name == SLAB_CARRIER && shown(s) != s));
        let real = |phase, power, wet| {
            reg.state(SLAB_CARRIER, |k| {
                Some(match k {
                    "power" => power,
                    "waterlogged" => wet,
                    _ => phase,
                })
            })
            .unwrap()
        };
        for (phase, power, wet) in [("inactive", "0", "false"), ("cooldown", "0", "true"), ("active", "7", "false"), ("active", "3", "true")] {
            assert_eq!(shown(real(phase, power, wet)), real(phase, power, wet), "{phase} {power} {wet}");
        }
        assert_eq!(shown(real("inactive", "3", "true")), real("inactive", "0", "true"), "one in water stays in water");
        // The pack: what is not borrowed keeps the game's own model.
        let all = carriers(blocks());
        assert_eq!(
            all.iter().map(|c| c.name).collect::<std::collections::BTreeSet<_>>(),
            [CARRIER, "spruce_leaves", "oak_leaves", rod, SLAB_CARRIER, "sugar_cane", STAIR_CARRIERS[0], HALF_CARRIERS[0], "oak_door", "oak_fence_gate", "iron_trapdoor"]
                .into_iter()
                .chain([PANE_CARRIERS[0], WET_FLAT_CARRIER, CHAIN_CARRIERS[0], LANTERN_CARRIERS[0], VINE_CARRIERS[0], SHELF_CARRIERS[0]])
                .chain(FLAT_CARRIERS)
                .chain(WALL_CARRIERS[..3].iter().copied())
                .chain([WOOD_BUTTONS[0], WALL_CARRIER, CEILING_CARRIER, BED_CARRIERS[0]])
                .collect()
        );
        let sensor = &all.iter().find(|c| c.name == SLAB_CARRIER).unwrap().variants;
        let own: Vec<_> = ["inactive", "active", "cooldown"]
            .map(|p| sensor.iter().find(|v| v.name.contains(&format!("power=0,sculk_sensor_phase={p}"))).map(|v| (v.own[0].name.as_str(), v.carries)))
            .to_vec();
        assert_eq!(own, [Some(("sculk_sensor_inactive", None)), Some(("sculk_sensor_active", None)), Some(("sculk_sensor_active", None))]);
        // One that is not drawn needs a state for each shape it has: a rod lies three ways.
        let dry = |form| Pool { form, wet: false };
        let unseen = |shape, turn| pools(Body { look: Look::Unseen, shape, turn, ..Default::default() });
        assert_eq!(unseen(Shape::Cube, Turn::Facing), [dry(Form::Open)]);
        assert_eq!(unseen(Shape::Rod, Turn::Facing), [0, 1, 2].map(|axis| dry(Form::Rod(axis))));
        assert_eq!(assign(reg, [Body { look: Look::Unseen, shape: Shape::Rod, turn: Turn::Facing, ..Default::default() }].into_iter()).len(), 6);
        // With a property of its own: one for each value, whatever way it stands.
        let lamp = Body { look: Look::Unseen, turn: Turn::Horizontal, values: 2, ..Default::default() };
        assert_eq!(pools(lamp), [dry(Form::Open), dry(Form::Open)]);
        // One that can stand in water needs one that is in water as well.
        assert_eq!(pools(Body { values: 0, wet: true, ..lamp }), [dry(Form::Open), Pool { form: Form::Open, wet: true }]);
        let lamp = assign(reg, [lamp].into_iter());
        assert!(lamp[0] != lamp[1] && (2..8).all(|i| lamp[i] == lamp[i % 2]), "{lamp:?}");
    }

    /// Stairs and slabs borrow the states of waxed copper ones, each its like.
    #[test]
    fn stairs_and_slabs_borrow_waxed_copper() {
        let reg = registry();
        for (name, carriers, like) in [(TEST_STAIRS, STAIR_CARRIERS, "oak_stairs"), (TEST_HALVES, HALF_CARRIERS, "stone_slab")] {
            let (ours, carrier) = (reg.block(name).unwrap(), reg.block(carriers[0]).unwrap());
            for (i, s) in states_of(ours).enumerate() {
                assert_eq!((shown(s), has_own_look(s)), (carrier.base + i as u16, true));
                assert_eq!(reg.props(s).collect::<Vec<_>>(), reg.props(shown(s)).collect::<Vec<_>>());
                assert_eq!((reg.info(s).shape, reg.info(s).dampening), (reg.info(shown(s)).shape, reg.info(shown(s)).dampening));
            }
            // Real ones are shown without their wax, which looks the same.
            for s in states_of(carrier) {
                assert_eq!(reg.block_of(shown(s)).name, &carriers[0]["waxed_".len()..]);
                assert_eq!(reg.props(s).collect::<Vec<_>>(), reg.props(shown(s)).collect::<Vec<_>>());
            }
            assert_eq!(shown(reg.block(carriers[1]).unwrap().base), reg.block(carriers[1]).unwrap().base, "a kind that carries nothing is not touched");
            // Four blocks have states of their own. With a fifth, one state is what is sent of all that
            // entities show, so there are three and two of those.
            let body = registry().custom().find(|(c, _, _)| c.name == name).unwrap().0.body();
            let states = ours.state_count() as usize;
            let base = |k: usize| reg.block(carriers[k]).unwrap().base;
            let four = assign(reg, std::iter::repeat_n(body, 4));
            assert!((0..4).all(|k| four[k * states] == Shown::As(base(k))));
            let five = assign(reg, std::iter::repeat_n(body, 5));
            assert_eq!(
                [0, 1, 2, 3, 4].map(|k| five[k * states]),
                [Shown::As(base(1)), Shown::As(base(2)), Shown::As(base(3)), Shown::Apart(base(0)), Shown::Apart(base(0))]
            );
            for many in [four, five] {
                assert_eq!(many.iter().filter_map(|s| s.state()).collect::<std::collections::BTreeSet<_>>().len(), 4 * states);
            }
            assert_eq!(look_alike(reg, ours.default), reg.block(like).unwrap().default, "that is what older clients see of a fifth");
        }
        assert!(!has_own_look(reg.block("oak_stairs").unwrap().default));
    }

    /// Doors, trapdoors and fence gates borrow the states that have redstone power, which look
    /// like those without it. A state of ours with power and one without share one.
    #[test]
    fn doors_borrow_the_ones_with_redstone_power() {
        let reg = registry();
        for (name, like, carrier) in
            [(TEST_DOOR, "oak_door", "oak_door"), (TEST_GATE, "oak_fence_gate", "oak_fence_gate"), (TEST_HATCH, "iron_trapdoor", "iron_trapdoor")]
        {
            let (ours, theirs) = (reg.block(name).unwrap(), reg.block(carrier).unwrap());
            for (s, real) in states_of(ours).zip(states_of(theirs)) {
                assert_eq!((shown(s), has_own_look(s)), (reg.with_prop(real, "powered", "true"), true));
                assert_eq!((reg.info(s).shape, reg.info(s).dampening), (reg.info(shown(s)).shape, reg.info(shown(s)).dampening));
                assert_eq!(shown(real), reg.with_prop(real, "powered", "false"));
            }
            assert_eq!(look_alike(reg, ours.default), reg.block(like).unwrap().default);
        }
        assert_eq!(shown(reg.block("spruce_door").unwrap().base), reg.block("spruce_door").unwrap().base, "a kind that carries nothing is not touched");
        // So many have a look of their own. Those that sound like copper have both kinds of
        // state, for real ones are shown without their wax.
        let body = |shape| Body { look: Look::SeeThrough, shape, ..Default::default() };
        for (shape, room, looks) in [
            (Shape::Door(Opens::Wood), 8, 32),
            (Shape::Door(Opens::Copper), 8, 32),
            (Shape::Door(Opens::Iron), 1, 32),
            (Shape::Trapdoor(Opens::Wood), 8, 32),
            (Shape::Trapdoor(Opens::Copper), 8, 32),
            (Shape::Trapdoor(Opens::Iron), 1, 32),
            (Shape::Gate, 8, 16),
        ] {
            let needs = pools(body(shape));
            assert_eq!((needs.len(), needs[0].capacity()), (looks, room), "{shape:?}");
            let states = body(shape).states();
            let many = assign(reg, std::iter::repeat_n(body(shape), room + 1));
            assert!(!many.contains(&Shown::Alike));
            assert_eq!(many.iter().position(|s| matches!(s, Shown::Apart(_))), Some((room - 1) * states), "one state is that of all that have none");
            let given: std::collections::BTreeSet<u16> = many.iter().filter_map(|s| s.state()).collect();
            assert_eq!(given.len(), room * looks);
            for (i, s) in many.iter().enumerate().filter_map(|(i, s)| Some((i, s.state()?))) {
                assert_ne!(kept(reg, reg.block_of(s), s), s, "a real one is not shown as that");
                assert!(reg.props(s).all(|(k, v)| k == "powered" || v == shape.says(i % states, k)), "{shape:?} {i}");
            }
        }
        // The pack keeps the game's own models for the real ones, turned as the game turns them.
        let all = carriers([Shape::Door(Opens::Wood), Shape::Trapdoor(Opens::Wood), Shape::Trapdoor(Opens::Copper), Shape::Gate].map(body).into_iter());
        let own = |name: &str, with: &[(&str, &str)]| {
            let state = reg.state(name, |k| Some(with.iter().find(|w| w.0 == k).map_or("false", |w| w.1))).unwrap();
            let v = all.iter().find(|c| c.name == name).unwrap().variants.iter().find(|v| v.name == variant(reg, state)).unwrap();
            (v.own[0].name.clone(), v.own[0].turned, v.own[0].locked)
        };
        let door = own("oak_door", &[("facing", "south"), ("half", "upper"), ("hinge", "left"), ("open", "true")]);
        assert_eq!(door, ("oak_door_top_left_open".into(), (0, 180), false));
        let open = [("facing", "west"), ("half", "top"), ("open", "true")];
        assert_eq!(own("oak_trapdoor", &open), ("oak_trapdoor_open".into(), (0, 270), false));
        assert_eq!(own("waxed_copper_trapdoor", &open), ("copper_trapdoor_open".into(), (0, 270), false));
        assert_eq!(own("oak_fence_gate", &[("facing", "west"), ("in_wall", "true")]), ("oak_fence_gate_wall".into(), (0, 90), true));
        let two = carriers(std::iter::repeat_n(body(Shape::Trapdoor(Opens::Wood)), 2));
        let spruce = two.iter().find(|c| c.name == "spruce_trapdoor").unwrap();
        let state = reg.state("spruce_trapdoor", |k| Some(open.iter().find(|w| w.0 == k).map_or("false", |w| w.1))).unwrap();
        let v = spruce.variants.iter().find(|v| v.name == variant(reg, state)).unwrap();
        assert_eq!((v.own[0].name.as_str(), v.own[0].turned), ("spruce_trapdoor_open", (180, 90)), "the picture of this one turns with it");
    }

    /// Panes borrow waxed copper bars, state by state. Fences and walls borrow walls that go on to
    /// the same sides without a post, as no real one stands, and rods where they join nothing.
    #[test]
    fn fences_and_walls_borrow_walls_without_a_post() {
        let reg = registry();
        let bars = reg.block(PANE_CARRIERS[0]).unwrap();
        for (i, s) in states_of(reg.block(TEST_PANE).unwrap()).enumerate() {
            assert_eq!((shown(s), has_own_look(s)), (bars.base + i as u16, true));
            assert_eq!((reg.info(s).shape, reg.info(s).dampening), (reg.info(shown(s)).shape, reg.info(shown(s)).dampening));
            assert_eq!(reg.block_of(shown(bars.base + i as u16)).name, "copper_bars");
        }
        let sides = |s: u16| SIDES.map(|side| reg.prop(s, side).is_some_and(|v| v != "none" && v != "false"));
        let water = |s: u16| reg.prop(s, "waterlogged");
        for (name, looks) in [(TEST_FENCE, 32), (TEST_WALL, 146)] {
            let b = reg.block(name).unwrap();
            for s in states_of(b) {
                let sent = shown(s);
                assert!(has_own_look(s) && water(s) == water(sent));
                assert_eq!(
                    (reg.info(s).shape, reg.info(s).dampening),
                    (reg.info(sent).shape, reg.info(sent).dampening),
                    "one walks against what the client sees"
                );
                if sides(s) == [false; 4] {
                    assert_eq!(reg.block_of(sent).name, "waxed_lightning_rod");
                } else {
                    assert!(WALL_CARRIERS.contains(&reg.block_of(sent).name) && reg.prop(sent, "up") == Some("false"));
                    assert_eq!(sides(s), sides(sent));
                }
            }
            assert_eq!(states_of(b).map(shown).collect::<std::collections::BTreeSet<_>>().len(), looks, "{name}");
            assert_ne!(look_alike(reg, b.default), 0);
        }
        // Real walls of those kinds stay what they are, but for the few looks that are borrowed.
        let wall = |props: [&'static str; 5]| {
            let [north, east, south, west, up] = props;
            let of = |k: &str| [("north", north), ("east", east), ("south", south), ("west", west), ("up", up)].iter().find(|p| p.0 == k).map(|p| p.1);
            reg.state(WALL_CARRIERS[0], |k| Some(of(k).unwrap_or("false"))).unwrap()
        };
        for by_itself in [
            ["none", "none", "none", "none", "true"],
            ["low", "none", "low", "none", "false"],
            ["low", "none", "tall", "none", "true"],
            ["low", "tall", "none", "none", "true"],
            ["tall", "low", "tall", "low", "false"],
            ["low", "tall", "low", "low", "true"],
        ] {
            assert_eq!(shown(wall(by_itself)), wall(by_itself), "{by_itself:?}");
        }
        assert_eq!(shown(wall(["low", "tall", "none", "none", "false"])), wall(["low", "tall", "none", "none", "true"]));
        assert_eq!(shown(wall(["low", "low", "tall", "low", "false"])), wall(["tall", "low", "tall", "low", "false"]));
        // There are as many of each as is said, and all of them join the same sides.
        let all: Vec<[bool; 4]> = (1..16).map(|k| [0, 1, 2, 3].map(|i| k >> i & 1 == 1)).collect();
        for &joined in &all {
            for wet in [false, true] {
                let pool = Pool { form: Form::Barrier(joined), wet };
                assert_eq!(pool.states(reg).count(), pool.capacity(), "{pool:?}");
                assert!(pool.states(reg).all(|s| sides(s) == joined && (water(s) == Some("true")) == wet));
            }
        }
        // Sixteen of them find room, whatever they are: that is how many rods stand. With a
        // seventeenth, a state of each kind is that of all that have none of their own.
        let body = |shape| Body { look: Look::SeeThrough, shape, wet: true, ..Default::default() };
        let rod = Body { turn: Turn::Axis, ..body(Shape::Rod) };
        for of in [Shape::Fence, Shape::Wall] {
            let many = vec![body(of); 17];
            assert!(find_room(&many[..16]).iter().all(|room| room.dry && room.wet));
            assert_eq!(find_room(&many), (0..17).map(|i| Room { dry: i < 15, wet: i < 15, walls: true }).collect::<Vec<_>>());
            let given = assign(reg, many.iter().copied());
            let states = body(of).states();
            assert!(given[..15 * states].iter().all(|s| matches!(s, Shown::As(_) | Shown::Late(..))) && given[15 * states..].iter().all(|s| matches!(s, Shown::Apart(_))));
            let distinct: std::collections::BTreeSet<u16> = given.into_iter().filter_map(Shown::state).collect();
            assert_eq!(distinct.len(), 15 * if of == Shape::Fence { 32 } else { 146 } + 32);
            assert!(distinct.iter().all(|&s| kept(reg, reg.block_of(s), s) != s), "a real one is not shown as that");
        }
        let mixed: Vec<Body> = std::iter::repeat_n(body(Shape::Wall), 16).chain([rod, body(Shape::Pane)]).collect();
        assert_eq!(find_room(&mixed).iter().position(|room| !room.dry), Some(14), "the rod comes before the walls");
        assert_eq!([4, 5].map(|n| find_room(&vec![body(Shape::Pane); n]).iter().filter(|room| room.dry && room.wet).count()), [4, 3]);
        // The game's own models for a wall, as its `blockstates` put it together.
        assert_eq!(wall_models(Shape::Wall.with(0, "up", "false")), []);
        let state = (wall(["low", "none", "tall", "none", "true"]) - reg.block(WALL_CARRIERS[0]).unwrap().base) as usize;
        assert_eq!(wall_models(state), [("_post", 0), ("_side", 0), ("_side_tall", 180)]);
        // States as conditions: exactly those that were asked for, and few conditions.
        let count = body(Shape::Wall).states();
        let holds =
            |all: &[Vec<(&str, Vec<&str>)>], s: usize| all.iter().any(|one| one.iter().all(|(name, values)| values.contains(&Shape::Wall.says(s, name))));
        for (wanted, most) in [
            ((0..count).filter(|&s| Shape::Wall.says(s, "north") == "low").collect::<Vec<_>>(), 1),
            ((0..count).filter(|&s| drawn(Shape::Wall, s) != s).collect(), 30),
            ((0..count).collect(), 1),
            (vec![7, 90, 311], 3),
        ] {
            let said = conditions(Shape::Wall, wanted.iter().copied());
            assert!(said.len() <= most, "{} conditions", said.len());
            assert!((0..count).all(|s| holds(&said, s) == wanted.contains(&s)));
        }
    }

    /// What hangs borrows what hangs as it does, and what one climbs in what a client climbs in.
    #[test]
    fn what_hangs_borrows_what_hangs() {
        let reg = registry();
        let sent = |name: &str| -> Vec<(&str, u16)> {
            let b = reg.block(name).unwrap();
            states_of(b).map(|s| (reg.block_of(shown(s)).name, s)).collect()
        };
        let facts = |s: u16| {
            let i = reg.info(s);
            (i.shape, i.dampening, i.has(crate::data::blocks::flag::HAS_FLUID), crate::data::outlines::bounds(s, [0; 3]))
        };
        // Ladders and climbing plants: vines whose age nobody sees, and in water kelp.
        for (carrier, s) in sent(TEST_LADDER) {
            let wet = reg.prop(s, "waterlogged") == Some("true");
            assert_eq!(carrier, if wet { WET_FLAT_CARRIER } else { "cave_vines" });
            assert!(has_own_look(s) && reg.prop(shown(s), "berries") != Some("true"));
            assert_eq!(reg.info(s).shape, reg.info(shown(s)).shape, "nobody bumps into it");
        }
        let looks: std::collections::BTreeSet<u16> = [TEST_LADDER, TEST_VINE].into_iter().flat_map(sent).map(|(_, s)| shown(s)).collect();
        assert_eq!(looks.len(), 8 + 1);
        for s in (Pool { form: Form::Climbed, wet: false }).states(reg) {
            assert!(crate::game::mob::motion::tag_has("climbable", s), "{}", reg.block_of(s).name);
            assert_eq!((reg.info(s).shape, reg.info(s).emission, reg.info(s).hardness), (0, 0, 0.0));
            assert_eq!(reg.prop(kept(reg, reg.block_of(s), s), "age"), Some("0"));
        }
        // Chains and lanterns are all they are shown as, but for its light.
        for (name, carrier) in [(TEST_CHAIN, CHAIN_CARRIERS[0]), (TEST_LANTERN, LANTERN_CARRIERS[0])] {
            for (sent, s) in sent(name) {
                assert_eq!((sent, facts(s)), (carrier, facts(shown(s))), "{:?}", reg.props(s).collect::<Vec<_>>());
                assert!(reg.props(s).eq(reg.props(shown(s))));
            }
            let real = reg.block(carrier).unwrap().default;
            let seen = shown(real);
            assert_eq!(reg.block_of(seen).name, carrier.strip_prefix("waxed_").unwrap(), "a real waxed one looks like a bare one");
        }
        // A board: a shelf without power that goes on to another, which none does by itself.
        for (carrier, s) in sent(TEST_PANEL) {
            let to = shown(s);
            assert_eq!((carrier, reg.prop(to, "powered")), (SHELF_CARRIERS[0], Some("false")));
            assert_ne!(reg.prop(to, "side_chain"), Some("unconnected"));
            assert_eq!((reg.prop(s, "facing"), reg.prop(s, "waterlogged"), facts(s)), (reg.prop(to, "facing"), reg.prop(to, "waterlogged"), facts(to)));
        }
        let real = |powered, chain| {
            reg.state(SHELF_CARRIERS[0], |k| {
                Some(match k {
                    "powered" => powered,
                    "side_chain" => chain,
                    "waterlogged" => "false",
                    _ => "east",
                })
            })
            .unwrap()
        };
        assert_eq!(shown(real("true", "left")), real("true", "left"));
        assert_eq!((shown(real("false", "left")), shown(real("false", "unconnected"))), (real("false", "unconnected"), real("false", "unconnected")));
        // The game's own models for those stay (`blockstates` puts a shelf together from two).
        let own = |s: u16| own_models(reg, reg.block_of(s), s).into_iter().map(|m| (m.name, m.turned.1)).collect::<Vec<_>>();
        assert_eq!(own(real("false", "unconnected")), [("crimson_shelf".into(), 90), ("crimson_shelf_unpowered".into(), 90)]);
        assert_eq!(own(real("true", "center")), [("crimson_shelf".into(), 90), ("crimson_shelf_center".into(), 90)]);

        // There are 67 looks for what one climbs in, 4 chains and lanterns, 39 boards a side: one less
        // of each where there are more, for all that have none of their own.
        let body = |shape, turn, climbs| Body { look: Look::SeeThrough, shape, turn, climbs, wet: !shape.is_plant(), ..Default::default() };
        let missing = |body: Body, n: usize| find_room(&vec![body; n]).iter().filter(|room| !room.dry).count();
        assert_eq!((missing(body(Shape::Ladder, Turn::Fixed, true), 20), missing(body(Shape::Plant, Turn::Fixed, true), 80)), (4, 14));
        assert_eq!((missing(body(Shape::Chain, Turn::Fixed, false), 5), missing(body(Shape::Lantern, Turn::Fixed, false), 6)), (2, 3));
        assert_eq!([39, 40].map(|n| missing(body(Shape::Panel, Turn::Horizontal, false), n)), [0, 2]);
        // (In water only 25 states of ladders are to be seen.)
        assert_eq!(find_room(&vec![body(Shape::Ladder, Turn::Fixed, true); 7]).iter().filter(|room| room.dry && !room.wet).count(), 1);
        // Those with fewer looks come first: climbing plants before ladders.
        let mixed: Vec<Body> = std::iter::repeat_n(body(Shape::Ladder, Turn::Fixed, true), 16).chain([body(Shape::Plant, Turn::Fixed, true); 4]).collect();
        let dry: Vec<bool> = find_room(&mixed).iter().map(|room| room.dry).collect();
        assert!(dry[..15].iter().chain(&dry[16..]).all(|d| *d) && !dry[15]);
    }

    /// Buttons, levers and torches borrow what is put on what they are put on: buttons on floors and
    /// ceilings vanilla's, whose two sides look the same there, torches and levers on the ground small
    /// plants, levers on ceilings vines, and all of them on walls hooks for strings.
    #[test]
    fn what_is_fixed_borrows_buttons_plants_and_hooks() {
        let reg = registry();
        for name in WOOD_BUTTONS.iter().chain(&STONE_BUTTONS).chain([&WALL_CARRIER, &CEILING_CARRIER]) {
            assert!(reg.block(name).is_some(), "{name}");
        }
        let of = |s: u16| (reg.block_of(s).name, reg.prop(s, "face").unwrap_or("-"), reg.prop(s, "facing").unwrap_or("-"));
        let state = |block: &str, all: &[(&str, &'static str)]| {
            let all = all.to_vec();
            reg.state(block, |k| all.iter().find(|(name, _)| *name == k).map(|(_, v)| *v)).unwrap()
        };
        let looks = |name: &str, face: &str| -> BTreeSet<u16> {
            states_of(reg.block(name).unwrap()).filter(|&s| reg.prop(s, "face").or(reg.prop(s, "facing")) == Some(face)).map(shown).collect()
        };
        // On a floor or a ceiling: a state for each thing one can see, and nobody bumps into them.
        for face in ["floor", "ceiling"] {
            for facing in ["north", "south", "west", "east"] {
                for powered in ["true", "false"] {
                    let s = state(TEST_BUTTON, &[("face", face), ("facing", facing), ("powered", powered)]);
                    let seen = if matches!(facing, "north" | "south") { "south" } else { "west" };
                    assert_eq!((of(shown(s)), reg.prop(shown(s), "powered")), ((WOOD_BUTTONS[0], face, seen), Some(powered)));
                    let real = |facing| state(WOOD_BUTTONS[0], &[("face", face), ("facing", facing), ("powered", powered)]);
                    assert_eq!(shown(real(facing)), real(if seen == "south" { "north" } else { "east" }), "a real one shows its other side");
                }
            }
            assert_eq!(looks(TEST_LEVER, face).len(), 4, "a lever that is down is one that is up from behind");
        }
        assert!(looks(TEST_LEVER, "floor").iter().all(|s| of(*s).0 == "sugar_cane"));
        assert!(looks(TEST_LEVER, "ceiling").iter().all(|s| of(*s).0 == CEILING_CARRIER));
        assert_eq!(looks(TEST_TORCH, "up").len(), 2);
        let lever = |face, facing, powered| shown(state(TEST_LEVER, &[("face", face), ("facing", facing), ("powered", powered)]));
        assert_eq!(lever("floor", "east", "true"), lever("floor", "west", "false"));
        // On walls: there is one hook for each way they face, so entities show those three.
        for (name, facing) in [TEST_BUTTON, TEST_LEVER, TEST_TORCH].into_iter().flat_map(|name| ["north", "south", "west", "east"].map(|f| (name, f))) {
            for s in states_of(reg.block(name).unwrap()).filter(|&s| reg.prop(s, "facing") == Some(facing) && reg.prop(s, "face").is_none_or(|f| f == "wall")) {
                assert_eq!((is_apart(s), of(shown(s))), (true, (WALL_CARRIER, "-", facing)));
                assert_eq!((reg.prop(shown(s), "attached"), reg.prop(shown(s), "powered")), (Some("false"), Some("true")));
            }
        }
        for name in [TEST_BUTTON, TEST_LEVER, TEST_TORCH] {
            for s in states_of(reg.block(name).unwrap()) {
                assert!(reg.shapes[reg.info(shown(s)).shape as usize].is_empty() && reg.info(s).shape == reg.info(shown(s)).shape);
                assert_eq!(reg.info(shown(s)).dampening, reg.info(s).dampening);
            }
        }
        // What they are like among the blocks of the game.
        let alike = |s: u16| of(look_alike(reg, s));
        assert_eq!(alike(state(TEST_BUTTON, &[("face", "wall"), ("facing", "west"), ("powered", "true")])), ("oak_button", "wall", "west"));
        assert_eq!(alike(state(TEST_TORCH, &[("facing", "west"), ("lit", "false")])), ("wall_torch", "-", "west"));
        assert_eq!(alike(reg.block(TEST_TORCH).unwrap().default), ("torch", "-", "-"));
        // A hook with power that no string is tied to is shown without it. The game never has one.
        let hook = |attached, powered| state(WALL_CARRIER, &[("attached", attached), ("powered", powered), ("facing", "east")]);
        assert_eq!((shown(hook("false", "true")), shown(hook("true", "true"))), (hook("false", "false"), hook("true", "true")));

        // How many find room, each kind by itself.
        let body = |shape| Body { look: Look::SeeThrough, shape, turn: if shape == Shape::Torch { Turn::Standing } else { Turn::Fixed }, ..Default::default() };
        let rooms = |shape, n: usize| find_room(&vec![body(shape); n]);
        let whole = |shape, n| rooms(shape, n).iter().filter(|room| room.is_whole()).count();
        assert_eq!((whole(Shape::Torch, 1), whole(Shape::Torch, 2)), (1, 0), "of the only hook all are told");
        let dry = |shape, n| rooms(shape, n).iter().filter(|room| room.dry).count();
        assert_eq!((dry(Shape::Button(Clicks::Wood), 9), dry(Shape::Button(Clicks::Wood), 12)), (9, 8));
        assert_eq!((dry(Shape::Button(Clicks::Stone), 2), dry(Shape::Button(Clicks::Stone), 3)), (2, 1));
        assert_eq!((dry(Shape::Lever, 2), dry(Shape::Lever, 3), dry(Shape::Torch, 60)), (2, 1, 60));
        // The game's own models for the real ones stay, turned as its `blockstates` say.
        let own = |s: u16| {
            let m = own_model(reg, reg.block_of(s), s);
            (m.name, m.turned, m.locked)
        };
        let button = |face, facing, powered| state("stone_button", &[("face", face), ("facing", facing), ("powered", powered)]);
        assert_eq!(own(button("ceiling", "east", "false")), ("stone_button".into(), (180, 270), false));
        assert_eq!(own(button("floor", "south", "true")), ("stone_button_pressed".into(), (0, 180), false));
        assert_eq!(own(button("wall", "west", "true")), ("stone_button_pressed".into(), (90, 270), true));
        assert_eq!(own(hook("true", "true")), ("tripwire_hook_attached_on".into(), (0, 90), false));
        assert_eq!(own(hook("false", "false")), ("tripwire_hook".into(), (0, 90), false));
    }

    /// A plugin's bed is a real one that somebody is in, which is how real ones are no longer shown.
    #[test]
    fn beds_borrow_beds() {
        let reg = registry();
        let bed = reg.block(TEST_BED).unwrap();
        let carriers: BTreeSet<u16> = states_of(bed).map(shown).collect();
        assert_eq!((bed.state_count(), carriers.len()), (16, 8), "whether somebody is in it is not seen");
        for s in states_of(bed) {
            let as_what = shown(s);
            assert_eq!(reg.block_of(as_what).name, BED_CARRIERS[0]);
            assert!(has_own_look(s) && !is_apart(s) && reg.prop(as_what, "occupied") == Some("true"));
            assert!(["facing", "part"].iter().all(|p| reg.prop(as_what, p) == reg.prop(s, p)));
            let facts = |s: u16| (reg.info(s).shape, reg.info(s).dampening, crate::data::outlines::bounds(s, [0; 3]));
            assert_eq!(facts(as_what), facts(s));
        }
        // Real ones of that colour look as ever. Others are not touched.
        for s in states_of(reg.block(BED_CARRIERS[0]).unwrap()) {
            assert_eq!(shown(s), reg.with_prop(s, "occupied", "false"));
            let (part, m) = (reg.prop(s, "part").unwrap(), own_model(reg, reg.block_of(s), s));
            assert_eq!((m.name, m.turned), (format!("{}_{part}", BED_CARRIERS[0]), (0, way_turned(reg.prop(s, "facing").unwrap()))));
        }
        assert!(states_of(reg.block("blue_bed").unwrap()).chain(states_of(reg.block("straw_bed").unwrap())).all(|s| shown(s) == s));
        // Clients that draw beds by themselves get the colour that is most like it.
        let like = carried_beds();
        assert_eq!(like.iter().map(|(carrier, _)| *carrier).collect::<BTreeSet<_>>(), carriers);
        for (carrier, bed) in like {
            assert_eq!((reg.block_of(bed).name, reg.prop(bed, "occupied")), ("blue_bed", Some("false")));
            assert!(["facing", "part"].iter().all(|p| reg.prop(bed, p) == reg.prop(carrier, p)));
        }
        // There is room for sixteen, and entities show any more.
        let many = |n: usize| find_room(&vec![Body { look: Look::SeeThrough, shape: Shape::Bed(3), ..Default::default() }; n]);
        let whole = |n| many(n).iter().filter(|room| room.is_whole()).count();
        assert_eq!((whole(16), whole(17)), (16, 15));
    }

    /// Java clients climb on nothing they are not told of: the chains' carriers are put among the
    /// blocks they climb on, and every other tag stays as it is.
    #[test]
    fn clients_are_told_what_one_climbs_on() {
        let reg = registry();
        assert_eq!(climbed().map(|b| b.name).collect::<Vec<_>>(), [CHAIN_CARRIERS[0]]);
        let tags = |body: &[u8]| {
            let mut r = Reader::new(body);
            let mut out = BTreeMap::new();
            for _ in 0..r.uvar().unwrap() {
                let of = r.str(256).unwrap().to_string();
                for _ in 0..r.uvar().unwrap() {
                    let tag = r.str(256).unwrap().to_string();
                    let mut ids: Vec<u32> = (0..r.uvar().unwrap()).map(|_| r.uvar().unwrap()).collect();
                    ids.sort_unstable();
                    out.insert((of.clone(), tag), ids);
                }
            }
            assert_eq!(r.remaining(), 0);
            out
        };
        let vanilla = crate::data::vanilla_java_tags();
        let (before, mut after) = (tags(vanilla), tags(&crate::data::java_tags().unwrap()));
        let climbable = ("minecraft:block".to_string(), "minecraft:climbable".to_string());
        let id = reg.network_id(reg.block_index(reg.block(CHAIN_CARRIERS[0]).unwrap().default));
        let list = after.get_mut(&climbable).unwrap();
        assert!(list.contains(&id) && !before[&climbable].contains(&id));
        list.retain(|i| *i != id);
        assert_eq!(before, after);
        // A tag with so many blocks that their number takes another byte, and no such tag at all.
        let body = |tag: &str, n: i32| {
            let mut b = Vec::new();
            b.var(1);
            b.str("minecraft:block");
            b.var(1);
            b.str(tag);
            b.var(n);
            (0..n).for_each(|i| b.var(i));
            b
        };
        let more = with_climbed(&body("minecraft:climbable", 127), &[500, 501]).unwrap();
        assert_eq!(tags(&more)[&climbable], (0..127).chain([500, 501]).collect::<Vec<u32>>());
        assert_eq!(with_climbed(&body("minecraft:other", 3), &[500]).unwrap(), body("minecraft:other", 3));
    }

    /// Plants borrow vanilla's: nobody bumps into those, they break at a touch, and the real
    /// ones look as they did.
    #[test]
    fn plants_borrow_plants() {
        let reg = registry();
        let herb = reg.block(TEST_HERB).unwrap();
        let sent: Vec<(&str, &str)> = states_of(herb).map(shown).map(|s| (reg.block_of(s).name, reg.prop(s, "age").unwrap())).collect();
        assert_eq!(sent, [("sugar_cane", "1"), ("sugar_cane", "2"), ("sugar_cane", "3")]);
        let of = |s: u16| {
            let i = reg.info(s);
            (i.shape, i.dampening, i.emission, i.hardness, crate::data::outlines::bounds(s, [0; 3]))
        };
        let cane = reg.block("sugar_cane").unwrap().default;
        assert_eq!(of(herb.default), of(cane));
        for s in (Pool { form: Form::Plant, wet: false }).states(reg) {
            let (a, b) = (of(s), of(cane));
            assert_eq!((a.0, a.1, a.2, a.3), (b.0, b.1, b.2, b.3), "{} {:?}", reg.block_of(s).name, reg.props(s).collect::<Vec<_>>());
            assert_ne!(kept(reg, reg.block_of(s), s), s, "a real one is shown as another state");
        }
        // Many plants go on to saplings and to tripwires. The pack keeps the game's models for
        // the states that are not borrowed, turned as the game turns them.
        let many = |n| carriers(std::iter::repeat_n(Body { look: Look::SeeThrough, shape: Shape::Plant, ..Default::default() }, n));
        assert_eq!(many(17).iter().map(|c| c.name).collect::<std::collections::BTreeSet<_>>(), ["oak_sapling", "spruce_sapling", "sugar_cane"].into());
        let all = many(80);
        let used = |c: &Carrier| c.variants.iter().filter(|v| v.carries.is_some()).count();
        assert_eq!(all.iter().map(used).sum::<usize>(), 71);
        let hollow: Vec<(&str, &str)> = all.iter().flat_map(|c| c.variants.iter().filter(|v| v.hollow).map(|v| (c.name, v.name.as_str()))).collect();
        assert_eq!(hollow, [("sugar_cane", "age=1")]);
        let wires = &all.iter().find(|c| c.name == "tripwire").unwrap().variants;
        assert_eq!(wires.len(), 128);
        let wire = |attached: &str, sides: [&str; 4]| {
            let state = reg.state("tripwire", |k| {
                Some(match k {
                    "attached" => attached,
                    "north" => sides[0],
                    "east" => sides[1],
                    "south" => sides[2],
                    "west" => sides[3],
                    _ => "false",
                })
            });
            let v = wires.iter().find(|v| v.name == variant(reg, state.unwrap())).unwrap();
            assert_eq!(v.carries, None);
            (v.own[0].name.as_str(), v.own[0].turned.1)
        };
        // (As the game's own blockstates/tripwire.json has it.)
        let (y, n) = ("true", "false");
        assert_eq!(wire(n, [n, n, n, n]), ("tripwire_ns", 0));
        assert_eq!(wire(n, [n, y, n, n]), ("tripwire_n", 90));
        assert_eq!(wire(n, [y, n, n, y]), ("tripwire_ne", 270));
        assert_eq!(wire(y, [n, y, n, y]), ("tripwire_attached_ns", 90));
        assert_eq!(wire(n, [n, y, y, y]), ("tripwire_nse", 90));
        assert_eq!(wire(y, [y, y, n, y]), ("tripwire_attached_nse", 270));
        assert_eq!(wire(n, [y, y, y, y]), ("tripwire_nsew", 0));
    }

    /// What lies flat borrows plates that are pressed and tied tripwires, and kelp in water.
    /// Nobody bumps into any of them, they lie as low, and the real ones look as they did.
    #[test]
    fn flat_blocks_borrow_plates_and_tied_tripwires() {
        let reg = registry();
        let name = |s: u16| reg.block_of(s).name;
        let mut sent = std::collections::BTreeSet::new();
        for (block, looks) in [(TEST_PAD, 4), (TEST_PLATE, 2), (TEST_SCALE, 2), (TEST_RAIL, 20), (TEST_BOOSTER, 24), (TEST_DETECTOR, 24)] {
            let b = reg.block(block).unwrap();
            let shape = reg.custom().find(|(c, ..)| c.name == block).unwrap().0.shape;
            let own: std::collections::BTreeSet<u16> = states_of(b).filter(|&s| is_known_by_look(s)).map(shown).collect();
            // (There are 25 states in water for the 38 looks that a ladder and these three rails have
            // there. The ladder and the plain rail are first, which leaves too few for the others: entities
            // show those.)
            let in_water = |s: u16| reg.prop(s, "waterlogged") == Some("true");
            let expected = match block {
                TEST_BOOSTER | TEST_DETECTOR => looks / 2,
                _ => looks,
            };
            assert_eq!(own.len(), expected, "{block}");
            assert_eq!(
                sent.len() + own.len(),
                {
                    sent.extend(own.iter().copied());
                    sent.len()
                },
                "none is given twice"
            );
            for (i, s) in states_of(b).enumerate() {
                let is = shown(s);
                if is_apart(s) {
                    assert!([TEST_BOOSTER, TEST_DETECTOR].contains(&block) && in_water(s) && !sent.contains(&is));
                }
                assert_eq!(name(is) == WET_FLAT_CARRIER, in_water(s));
                assert!(reg.shapes[reg.info(is).shape as usize].is_empty(), "nobody bumps into it");
                assert_eq!(reg.info(is).dampening, reg.info(s).dampening);
                let [_, _, _, _, top, _] = crate::data::outlines::bounds(is, [0; 3]).unwrap().map(|v| v as f32);
                assert!(top <= if in_water(s) { 0.5625 } else { 0.15625 }, "{top}");
                if is_apart(s) {
                    continue;
                }
                // Two states of a plate are shown alike if both are pressed or neither is.
                let first = states_of(b).position(|other| shown(other) == is).unwrap();
                assert_eq!(first == i, i == 0 || !matches!(shape, Shape::Plate(_)) || shape.is_on(i) != shape.is_on(i - 1), "{block} {i}");
            }
        }
        let real = |name: &str, props: &[(&str, &str)]| reg.state(name, |k| props.iter().find(|p| p.0 == k).map(|p| p.1)).unwrap();
        for (power, looks) in [("0", "0"), ("1", "1"), ("2", "1"), ("15", "1")] {
            let plate = |power| real("light_weighted_pressure_plate", &[("power", power)]);
            assert_eq!(shown(plate(power)), plate(looks));
        }
        let wire = |attached, powered| real("tripwire", &[("attached", attached), ("powered", powered), ("north", "true")]);
        assert_eq!((shown(wire("true", "true")), shown(wire("false", "true"))), (wire("true", "false"), wire("false", "false")));
        assert_eq!(shown(real("kelp", &[("age", "7")])), real("kelp", &[("age", "0")]));
        // The pack keeps the game's own models for the real ones.
        let all = carriers(blocks());
        let own = |state: u16| {
            let v = all.iter().find(|c| c.name == name(state)).unwrap().variants.iter().find(|v| v.name == variant(reg, state)).unwrap();
            (v.own[0].name.clone(), v.own[0].turned)
        };
        assert_eq!(own(real("light_weighted_pressure_plate", &[("power", "0")])), ("light_weighted_pressure_plate".into(), (0, 0)));
        assert_eq!(own(real("heavy_weighted_pressure_plate", &[("power", "1")])), ("heavy_weighted_pressure_plate_down".into(), (0, 0)));
        assert_eq!(own(real("kelp", &[])), ("kelp".into(), (0, 0)));
        // Sheets come before plates and rails, and past the last look entities show a rail.
        let body = |shape, wet| Body { look: Look::SeeThrough, shape, wet, ..Default::default() };
        let rail = body(Shape::Rail(Rails::Powered), true);
        assert_eq!(pools(rail).len(), 24);
        let many: Vec<Body> = std::iter::repeat_n(rail, 6).chain(std::iter::repeat_n(body(Shape::Thin, false), 6)).collect();
        let room = |dry, wet| Room { dry, wet, walls: true };
        let expected = [[room(true, true); 2].as_slice(), &[room(true, false); 3], &[room(false, false)], &[room(true, true); 6]].concat();
        assert_eq!(find_room(&many), expected, "76 less the six sheets are five times twelve");
    }

    /// Real note blocks keep their note and lose what the client does not need; solid
    /// plugin blocks each get a spare note block state of their own.
    #[test]
    fn plugin_blocks_borrow_spare_note_block_states() {
        let reg = registry();
        let note = reg.block(CARRIER).unwrap();
        let t = shown_table().expect("test builds have plugin blocks");
        assert_eq!(t.len(), reg.state_count());

        // every vanilla state but the carriers' is sent as it is
        for s in 0..reg.vanilla_states as u16 {
            let carry =
                [CARRIER, "spruce_leaves", "oak_leaves", "waxed_lightning_rod", SLAB_CARRIER, "sugar_cane", STAIR_CARRIERS[0], HALF_CARRIERS[0], WOOD_DOORS[0], GATES[0]];
            let others = ["iron_trapdoor", PANE_CARRIERS[0], WALL_CARRIERS[0], WALL_CARRIERS[1], WALL_CARRIERS[2], WET_FLAT_CARRIER];
            let hung = [CHAIN_CARRIERS[0], LANTERN_CARRIERS[0], VINE_CARRIERS[0], SHELF_CARRIERS[0]];
            let fixed = [WOOD_BUTTONS[0], WALL_CARRIER, CEILING_CARRIER, BED_CARRIERS[0]];
            if !carry.iter().chain(&others).chain(&hung).chain(&fixed).chain(&FLAT_CARRIERS).any(|name| *name == reg.block_of(s).name) {
                assert_eq!(shown(s), s);
            }
        }
        // a note block: same note, harp, unpowered
        let real = reg
            .state("note_block", |k| {
                Some(match k {
                    "instrument" => "bass",
                    "note" => "7",
                    _ => "true",
                })
            })
            .unwrap();
        let sent = shown(real);
        assert_eq!((reg.prop(sent, "instrument"), reg.prop(sent, "note"), reg.prop(sent, "powered")), (Some("harp"), Some("7"), Some("false")));
        assert_eq!(shown(sent), sent);

        // plugin blocks: distinct note block states that no real note block is shown as
        // (the test crate turns six ways and the bin four, dark or lit: each state has a
        // carrier of its own; two slabs in one place are full too, but are on a slab's state)
        let full = |s: &u16| reg.info(*s).dampening == 15 && reg.prop(*s, "type") != Some("double");
        let custom: Vec<u16> = (reg.vanilla_states as u16..reg.state_count() as u16).filter(full).collect();
        assert_eq!(custom.len(), 16);
        let sent: Vec<u16> = custom.iter().map(|&s| shown(s)).collect();
        assert_eq!(sent.iter().collect::<std::collections::BTreeSet<_>>().len(), 16);
        let all = carriers(blocks());
        let all = &all.iter().find(|c| c.name == CARRIER).unwrap().variants;
        assert_eq!(all.len(), 1350);
        assert_eq!(all.iter().filter(|v| v.carries.is_some()).count(), 16);
        for (&state, &s) in custom.iter().zip(&sent) {
            let k = state as usize - reg.vanilla_states;
            assert_eq!(reg.block_of(s).name, CARRIER);
            assert_ne!(kept(reg, note, s), s);
            // the pack gives the plugin block's model to the state the block is sent as
            assert_eq!(all.iter().find(|v| v.carries == Some(k)).unwrap().name, variant(reg, s));
        }
        assert!(all.iter().any(|v| v.name == "instrument=harp,note=0,powered=false" && v.carries.is_none() && v.own[0].name == CARRIER));
    }

    /// Blocks that light goes through borrow leaves; one that is not drawn needs a single
    /// state for all its ways. Real leaves of that kind are shown in their default state.
    #[test]
    fn open_plugin_blocks_borrow_spare_leaves() {
        let reg = registry();
        let leaves = reg.block("spruce_leaves").unwrap();
        let state = |distance: &'static str, persistent: &'static str, wet: &'static str| {
            reg.state("spruce_leaves", |k| Some([distance, persistent, wet][["distance", "persistent", "waterlogged"].iter().position(|p| *p == k).unwrap()]))
                .unwrap()
        };
        let shaft = reg.block(TEST_SHAFT).unwrap();
        let window = reg.block(TEST_WINDOW).unwrap().default;
        let carrier = shown(shaft.default);
        assert!(states_of(shaft).all(|s| shown(s) == carrier));
        assert_ne!(shown(window), carrier);
        for s in [carrier, shown(window)] {
            assert_eq!(reg.block_of(s).name, "spruce_leaves");
            assert_eq!(shown(s), leaves.default, "real leaves keep off it");
        }
        assert_eq!(shown(state("3", "true", "false")), leaves.default);
        assert_eq!(shown(leaves.default), leaves.default);
        let wet = state("7", "false", "true");
        assert_eq!((shown(state("3", "true", "true")), shown(wet)), (wet, wet), "real leaves in water stay in water");
        let flooded = reg.with_prop(window, "waterlogged", "true");
        assert_eq!((reg.block_of(shown(flooded)).name, reg.prop(shown(flooded), "waterlogged")), ("spruce_leaves", Some("true")));
        assert_ne!(shown(flooded), wet);
        assert_eq!(shown(reg.block("jungle_leaves").unwrap().base), reg.block("jungle_leaves").unwrap().base, "a kind that carries nothing is not touched");
        // The pack: the shaft's first state, the window's two, and the two of a tree's leaves.
        let all = carriers(blocks());
        let leaf = &all.iter().find(|c| c.name == "spruce_leaves").unwrap().variants;
        assert_eq!(leaf.len(), 28);
        let mut carried: Vec<_> = leaf.iter().filter_map(|v| Some((v.name.clone(), v.carries?))).collect();
        let k = |s: u16| s as usize - reg.vanilla_states;
        // (Of a block that takes several places the first is drawn, whichever way it faces, and the
        // others are what looks like nothing.)
        let bench = reg.block(crate::data::blocks::TEST_BENCH).unwrap();
        let all_of_it = states_of(bench).map(k).collect::<Vec<_>>();
        let (drawn, others): (Vec<_>, Vec<_>) = states_of(bench).partition(|&s| !crate::data::places::is_other(s));
        assert_eq!(carried.iter().filter(|(_, s)| drawn.iter().any(|&d| k(d) == *s)).count(), drawn.len());
        assert_eq!((drawn.len(), others.len()), (16, 32));
        for s in others {
            assert_eq!((reg.block_of(shown(s)).name, reg.prop(shown(s), "waterlogged")), ("barrier", reg.prop(s, "waterlogged")));
        }
        carried.retain(|(_, s)| !all_of_it.contains(s));
        let yew = reg.block(crate::data::blocks::TEST_LEAVES).unwrap().base;
        assert_eq!(
            carried,
            [
                (variant(reg, shown(flooded)), k(flooded)),
                (variant(reg, carrier), k(shaft.base)),
                (variant(reg, shown(window)), k(window)),
                (variant(reg, shown(yew)), k(yew)),
                (variant(reg, shown(yew + 1)), k(yew + 1)),
            ]
        );
        assert_eq!(variant(reg, carrier), "distance=1,persistent=true,waterlogged=false");
    }
}

#[cfg(test)]
mod older_versions {
    use super::*;
    use crate::data::items::item_id;
    use crate::java::older::{of, protocols};

    /// The first version that has a block, by its protocol.
    fn since(name: &str) -> i32 {
        let item = item_id(&format!("minecraft:{name}")).or_else(|| item_id(name)).unwrap_or_else(|| panic!("no item {name}")) as i32;
        protocols().find(|&p| of(p).unwrap().exact("item", item).is_some()).unwrap_or(i32::MAX)
    }

    /// Players on older versions see something else for a block their game does not have, and
    /// what they see for one of a plugin's then is that. So such blocks are used last.
    #[test]
    fn what_came_late_is_used_last() {
        let lists = [
            &OPEN_CARRIERS[..13],
            &STAIR_CARRIERS,
            &HALF_CARRIERS,
            &WOOD_DOORS,
            &COPPER_DOORS,
            &WOOD_TRAPDOORS,
            &COPPER_TRAPDOORS,
            &GATES,
            &PANE_CARRIERS,
            &WALL_CARRIERS,
            &PLANT_CARRIERS[..10],
            &SHELF_CARRIERS,
        ];
        for list in lists {
            assert!(list.is_sorted_by_key(|name| since(name)), "{list:?}");
        }
        let reg = registry();
        let solid: Vec<u16> = Pool { form: Form::Solid, wet: false }.states(reg).collect();
        assert_eq!(solid.len(), 1325);
        for t in protocols().filter_map(of) {
            let theirs = |states: &[u16]| states.iter().map(|&s| t.state(s as i32)).collect::<BTreeSet<_>>().len();
            assert_eq!(theirs(&solid[..1125]), 1125, "{}: a look for each", t.protocol);
        }
    }
}
