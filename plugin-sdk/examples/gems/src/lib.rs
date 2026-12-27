//! Items and blocks of a plugin's own: a ruby, a magic wand, ruby tools, a ruby helmet and shield, a
//! sweet, a smithing template, a tonic, a ruby bow, ruby ore, a block of ruby, a ruby pillar, a gem
//! cutter, a ruby grate, a drive shaft, a ruby rod, a pedestal and a gem crusher.
//!
//! The plugin says what its items and blocks are once, in `content`: a name, a picture
//! and a few traits each. Flint does the rest for both editions: it builds a resource
//! pack for Java and one for Bedrock, sends them to players as they join, and shows each
//! client the item or block in its own way. Players install nothing.
//!
//! In the game they are ordinary. The items stack, drop, sit in chests and survive
//! restarts. The ruby pickaxe digs, the ruby axe strips logs, the ruby sword fights, the
//! ruby helmet is worn (and trimmed at a smithing table), the ruby shield is raised and the
//! candied ruby is eaten like the vanilla items they are modelled on, with numbers of their own. An enchanting table and books enchant them, and an anvil
//! repairs them with rubies (`repaired_by`). The blocks are placed with their items, dug with the right tool, pushed by
//! pistons, blown up by TNT and kept by the world: ruby ore needs an iron pickaxe and
//! drops rubies, the block of ruby glows a little, the ruby pillar lies along the face it
//! is placed against as a log does, the gem cutter's front faces the player who placed it,
//! as a dispenser's does, and one can see through the ruby grate. Not all of them are
//! cubes: the ruby rod is a thin rod that sticks out of what it is placed on and glows, and
//! the pedestal is half a block high and drawn with a model made in Blockbench. The drive
//! shaft is a thin rod too, but is not drawn itself: what one sees is a turning model that
//! stands in its place. What else they *do* is up to the plugin, through the usual events:
//!
//! - redstone ore drops a ruby when a player breaks it;
//! - the ruby axe takes a tree's whole trunk while its owner sneaks (`Player::break_block`);
//! - using the wand spends a ruby for ten seconds of speed and high jumps; hitting a block
//!   with it digs nothing but tells which side was hit (`on_block_hit`, `has_tag`), and a
//!   click while sneaking tells where on the block it landed (`clicked`);
//! - the ruby bow is drawn like a bow and shoots without arrows when it is let go
//!   (`HeldSpec`, `on_item_release`, `shoot`), harder the longer it was drawn. It takes a
//!   bow's enchantments (`enchanting`), of which Power makes it stronger. It wears
//!   (`wear_item`) and rests for a second after each shot (`set_item_cooldown`). An arrow
//!   from a full draw carries a mark (`set_data`) that makes it burst into sparks where it
//!   hits (`on_projectile_hit`); `/gems bow` tells what the player has in use;
//! - whoever strikes the ruby shield while it is raised burns for three seconds
//!   (`on_shield_block`, `set_on_fire`);
//! - putting a block of ruby against another one sets off a small firework of particles
//!   where they meet (`on_block_place` names the block like any other, and the side it
//!   goes against);
//! - a gem cutter that gets a redstone signal digs the block in front of it, with cracks
//!   everyone sees, and puts what it drops into the chest behind it (`get_block_info`,
//!   `show_cracks`, `insert_item`); with nothing in front it cuts a ruby. It gives off a
//!   signal for a second (`on_redstone`, `set_redstone_output`), while the ruby cog on its
//!   front spins;
//! - a gem crusher holds items, as a furnace does: use it to look into it, or let hoppers
//!   fill and empty it. It crushes the ruby ore in its upper row into three rubies each,
//!   which come out in the lower row (`BlockHolds`, `on_contents_change`);
//! - `/gems` hands out a wand, rubies and the two blocks (operators), `/gems count`
//!   counts rubies, `/gems cog` puts a spinning cog over the player's head, `/gems look`
//!   tells what the player points at (`Player::looking_at`), `/gems water` what water or
//!   lava they stand in and which way it flows (`get_fluid`), and `/gems pump` brings the
//!   water they look at to where they stand (`take_fluid`, `place_fluid`);
//! - newly made land holds ruby ore, in the overworld's stone and in netherrack, and pillars
//!   of ruby stand on the End's outer islands, and ruby trees in birch forests (`Content::land`);
//!   those grow from ruby saplings too (`CustomBlock::sapling`, `leaves`). `/gems ore` tells where the
//!   nearest ore in the chunk is (`read_chunk`);
//! - `/gems note <words>` leaves a note on the block or the mob the player looks at, and
//!   `/gems note` reads it (`set_data`, `get_data`): a pedestal, a gem crusher, a chest or a
//!   sign keeps it wherever it goes, also with `/gems lift`, until it is broken;
//! - `/gems lift` picks up the blocks of one kind the player looks at, takes them five
//!   blocks up as one and puts them down there; `/gems swing` tips them over a quarter turn,
//!   away from the player, as a drawbridge (`lift_structure`, `move_structure`,
//!   `on_structure_arrive`, `land_structure`). Whoever stands on them goes along
//!   (`set_structure_solid`);
//! - `/gems cart` makes a cart out of blocks in front of the player, to stand on and ride: a
//!   click on its lever sets it off or stops it, a click on its barrel puts in what the player holds, or takes
//!   something out with an empty hand, while it drives too, and a blow at either tells what is
//!   in it (`set_structure_clicks`, `on_structure_click`, `StructurePos`);
//! - `/gems ride` seats the player on a cog they steer with the movement keys
//!   (`server::mount`, `held_keys`), and `/gems keys` tells which of those keys they hold;
//! - `/gems steer` lets the player steer a cog ahead of them from where they stand: the same
//!   keys move the cog, not the player (`hold_still`), until they give the command again.
//!
//! The cog is a model of the plugin's own (`content`): a shape made in Blockbench, put
//! into the world on its own, standing any way and spinning round its axle
//! (`server::spawn_model`, `pose_model`, `spin_model`). Each gem cutter a player places
//! gets one on its front, and a spinning one keeps spinning by itself; Bedrock clients
//! spin it themselves, Java clients are told where it will be a few ticks on. Each drive
//! shaft gets a rod that lies along it and turns; light goes through the block, so the rod
//! is lit and what is behind it shows.
//!
//! Its recipes work at the game's own crafting table, furnaces, stonecutter, smithing
//! table and brewing stand: rubies and blocks of ruby turn into each other, ruby ore
//! smelts into a ruby, a ruby on a stick is a wand, rubies and sticks make the tools and
//! the helmet, a ruby and sugar make candied rubies, a block of redstone cuts into
//! rubies, blocks of ruby stack into pillars, iron around a ruby makes a gem cutter, iron
//! bars and a ruby make a grate, cobblestone and rubies around a hopper a gem crusher, iron on both sides of a ruby makes a drive shaft, a ruby on
//! iron makes ruby rods and on a smooth stone slab a pedestal, a
//! ruby upgrade turns a diamond pickaxe into a ruby one (enchantments kept),
//! and a ruby brewed into an awkward potion makes a ruby tonic.
//!
//! It changes the game's loot too: rubies turn up in chests, buried treasure always
//! holds a block of ruby, and zombies drop rubies for players instead of rotten flesh.
//!
//! The plugin also declares an icon: a small picture that goes into text. `icon` gives
//! the text that shows it, and `/gems count` ends its answer with it.

use flint_plugin::prelude::*;
use std::collections::HashMap;

const RUBY: &str = "gems:ruby";
const WAND: &str = "gems:wand";
const BOW: &str = "gems:ruby_bow";
const RUBY_ORE: &str = "gems:ruby_ore";
const RUBY_BLOCK: &str = "gems:ruby_block";
const GEM_ICON: &str = "gems:gem";
const RUBY_PICKAXE: &str = "gems:ruby_pickaxe";
const RUBY_AXE: &str = "gems:ruby_axe";
const RUBY_SWORD: &str = "gems:ruby_sword";
const RUBY_HELMET: &str = "gems:ruby_helmet";
const RUBY_SHIELD: &str = "gems:ruby_shield";
const RUBY_CROWN: &str = "gems:ruby_crown";
const CANDIED_RUBY: &str = "gems:candied_ruby";
const RUBY_UPGRADE: &str = "gems:ruby_upgrade";
const RUBY_TONIC: &str = "gems:ruby_tonic";
const COG: &str = "gems:cog";
const CHIME: &str = "gems:chime";
const RUBY_KNIGHT: &str = "gems:ruby_knight";
const RUBY_BEETLE: &str = "gems:ruby_beetle";
const GUARD: &str = "gems:clockwork_guard";
/// A full turn a second.
const COG_SPIN: f32 = 18.0;
/// The model that stands in a drive shaft's place, turning once in three seconds.
const SHAFT_ROD: &str = "gems:shaft";
const SHAFT_SPIN: f32 = 6.0;

#[derive(Default)]
struct Gems {
    /// The tick each player last used the wand: one click can arrive as two events
    /// (the block that was clicked, then the item), and it should count once.
    last_use: HashMap<i32, u64>,
    /// Gem cutters giving off redstone, by the timer that stops them.
    cutting: HashMap<u32, BlockPos>,
    /// Cogs that spin while their cutter cuts, by the timer that stops them.
    spinning: HashMap<u32, i32>,
    /// Cogs players ride or steer from afar, by the timer that moves them.
    rides: HashMap<u32, Ride>,
    /// Gem cutters digging the block in front of them, by the timer that keeps them going.
    digging: HashMap<u32, Dig>,
    /// Gem crushers with an ore in the works, by the timer that finishes it.
    crushing: HashMap<u32, BlockPos>,
    /// Where the structures on their way came from: they go back when there is no room.
    moving: HashMap<i32, Vec3>,
    /// The carts made since the server started.
    carts: Vec<i32>,
}

impl Gems {
    /// Set a gem crusher to work on its next ore, unless it is at work already or has none.
    /// It glows while it works.
    fn crush(&mut self, pos: BlockPos) {
        if self.crushing.values().any(|p| *p == pos) {
            return;
        }
        let ready = server::container(pos).is_some_and(|slots| next_ore(&slots).is_some());
        if ready {
            self.crushing.insert(server::schedule(CRUSH, 0), pos);
        }
        let _ = server::set_block_property(pos, "lit", if ready { "true" } else { "false" });
    }

    /// An ore is crushed (if it is still there): its rubies take its place, one row down.
    fn crushed(&mut self, pos: BlockPos) {
        let Some(slots) = server::container(pos).filter(|_| server::get_block(pos).starts_with(CRUSHER)) else { return };
        if let Some((ore, out)) = next_ore(&slots) {
            let left = slots[ore].clone().map(|s| ItemStack { count: s.count - 1, ..s }).filter(|s| s.count > 0);
            let rubies = slots[out].as_ref().map_or(0, |s| s.count) + CRUSHED;
            let _ = server::set_container_slot(pos, ore as u32, left.as_ref());
            let _ = server::set_container_slot(pos, out as u32, Some(&ItemStack::new(RUBY, rubies)));
            let top = Location { y: pos.y as f64 + 1.1, ..middle(pos) };
            server::play_sound("minecraft:block.grindstone.use", top, 0.5, 1.4, None);
            let _ = server::spawn_particle("minecraft:crit", top, 8, Vec3 { x: 0.25, y: 0.1, z: 0.25 }, 0.1, None);
        }
        self.crush(pos);
    }
}

/// A gem cutter at work on a block.
struct Dig {
    cutter: BlockPos,
    /// The way its front faces.
    facing: Direction,
    /// The block it digs, as it was when it began.
    block: String,
    /// How far it is, 0 to 1, and how much further it gets with each timer.
    progress: f32,
    step: f32,
}

/// Ticks from one bite of a gem cutter to the next.
const BITE: u32 = 4;

impl Dig {
    /// Digs on; false when it is done or there is nothing left to dig.
    fn bite(&mut self) -> bool {
        let front = self.cutter.next(self.facing);
        if server::get_block(front) != self.block || !server::get_block(self.cutter).starts_with(GEM_CUTTER) {
            let _ = server::show_cracks(front, None);
            return false;
        }
        self.progress += self.step;
        if self.progress < 1.0 {
            // Everyone near sees the cracks grow, as when a player digs.
            return server::show_cracks(front, Some(self.progress)).is_ok();
        }
        if server::break_block(front, true) {
            // What lies there now goes into the chest behind it, if there is one: through
            // the side the cutter is on, as a hopper there would put it in.
            for lying in server::entities_near(middle(front), 0.8) {
                let Some(item) = lying.item else { continue };
                if let Ok(left) = server::insert_item(self.cutter.next(self.facing.opposite()), &item, Some(self.facing)) {
                    let _ = server::set_item_entity(lying.id, &left.unwrap_or(ItemStack { count: 0, ..item }));
                }
            }
        }
        false
    }
}

const GEM_CUTTER: &str = "gems:gem_cutter";
const DRIVE_SHAFT: &str = "gems:drive_shaft";
const CRUSHER: &str = "gems:crusher";
const WIND_ROSE: &str = "gems:wind_rose";
/// Ticks a gem crusher takes for an ore, and the rubies in it.
const CRUSH: u32 = 20;
const CRUSHED: u8 = 3;

/// How much ruby ore the chunk the player is in holds, and where the nearest of it is.
fn nearest_ore(p: &Player) -> Option<(usize, BlockPos)> {
    let me = p.block_pos();
    let chunk = server::read_chunk(ChunkPos { dimension: me.dimension, x: me.x >> 4, z: me.z >> 4 })?;
    let ore = chunk.palette.iter().position(|b| b == RUBY_ORE)? as u16;
    // Layer upon layer from the bottom up, each with 16 rows of 16 blocks.
    let places = chunk.blocks.iter().enumerate().filter(|(_, b)| **b == ore).map(|(i, _)| {
        let i = i as i32;
        BlockPos { dimension: me.dimension, x: (me.x & !15) + i % 16, y: chunk.min_y + i / 256, z: (me.z & !15) + i / 16 % 16 }
    });
    let places: Vec<BlockPos> = places.collect();
    let nearest = places.iter().min_by_key(|at| (at.x - me.x).pow(2) + (at.y - me.y).pow(2) + (at.z - me.z).pow(2))?;
    Some((places.len(), *nearest))
}

/// The next ore in a gem crusher and the slot its rubies go to, if it has both. Its upper row
/// (slots 0 to 8) is for ore, its lower row (9 to 17) for rubies.
fn next_ore(slots: &[Option<ItemStack>]) -> Option<(usize, usize)> {
    let ore = slots.iter().take(9).position(|s| s.as_ref().is_some_and(|s| s.id == RUBY_ORE))?;
    let room = |s: &Option<ItemStack>| s.as_ref().is_none_or(|s| s.id == RUBY && s.count + CRUSHED <= 64);
    let out = slots.iter().skip(9).position(room)?;
    Some((ore, 9 + out))
}

/// The way a gem cutter's front faces, from its state.
fn facing(block: &str) -> Direction {
    Direction::facing(block).unwrap_or(Direction::North)
}

/// The block in front of a gem cutter.
fn in_front(pos: BlockPos, block: &str) -> BlockPos {
    pos.next(facing(block))
}

/// Where the cog on a gem cutter's front goes: against the middle of its front face, its
/// axle pointing out (the cog is made lying flat, turning round the vertical).
fn cog_place(pos: BlockPos, block: &str) -> (Location, ModelPose) {
    let out = in_front(pos, block);
    let step = |a: i32, b: i32| (b - a) as f64 * 0.5625;
    let at = Location {
        dimension: pos.dimension,
        x: pos.x as f64 + 0.5 + step(pos.x, out.x),
        y: pos.y as f64 + 0.5 + step(pos.y, out.y),
        z: pos.z as f64 + 0.5 + step(pos.z, out.z),
        yaw: 0.0,
        pitch: 0.0,
    };
    let axis = match facing(block) {
        Direction::East | Direction::West => ModelAxis::X,
        Direction::North | Direction::South => ModelAxis::Z,
        _ => ModelAxis::Y,
    };
    (at, ModelPose::along(axis))
}

/// The cog on a gem cutter's front, if it has one.
fn cog_of(pos: BlockPos, block: &str) -> Option<i32> {
    let (at, _) = cog_place(pos, block);
    server::entities_near(at, 0.1).into_iter().find(|e| e.kind == "minecraft:item_display").map(|e| e.id)
}

/// A cog somebody rides, or steers from the ground.
struct Ride {
    cog: i32,
    at: Location,
    /// Who steers it from where they stand, held still meanwhile. None: its rider does.
    pilot: Option<i32>,
}

impl Ride {
    /// One tick: where the keys held say, a fifth of a block along each way (forward is
    /// where they look), jump up and sprint down.
    fn steer(&mut self, p: &Player) {
        let Some(k) = server::held_keys(p.id) else { return };
        let way = |plus: bool, minus: bool| (plus as i32 - minus as i32) as f64 * 0.2;
        let (ahead, left, up) = (way(k.forward, k.backward), way(k.left, k.right), way(k.jump, k.sprint));
        if (ahead, left, up) == (0.0, 0.0, 0.0) {
            return;
        }
        let (sin, cos) = (p.location.yaw as f64).to_radians().sin_cos();
        self.at.x += left * cos - ahead * sin;
        self.at.z += left * sin + ahead * cos;
        self.at.y += up;
        server::teleport(self.cog, self.at);
    }
}

/// The middle of a block.
fn middle(pos: BlockPos) -> Location {
    Location { dimension: pos.dimension, x: pos.x as f64 + 0.5, y: pos.y as f64 + 0.5, z: pos.z as f64 + 0.5, yaw: 0.0, pitch: 0.0 }
}

/// A ruby axe takes the whole trunk while its owner sneaks: every log of that kind that hangs
/// together with the one being broken, from there up. The player breaks each of them, so that
/// a plugin that protects land is asked about them all, and the axe wears.
fn fell(player: &Player, first: BlockPos, log: &str) {
    if !server::has_tag(TagKind::Block, log, "minecraft:logs") {
        return;
    }
    let kind = |block: &str| block.split('[').next().unwrap_or("").to_string();
    let (mut trunk, mut next) = (vec![first], 0);
    while next < trunk.len() && trunk.len() < 128 {
        let at = trunk[next];
        next += 1;
        for (y, x, z) in (0..=1).flat_map(|y| (-1..=1).flat_map(move |x| (-1..=1).map(move |z| (y, x, z)))) {
            let beside = BlockPos { x: at.x + x, y: at.y + y, z: at.z + z, ..at };
            if !trunk.contains(&beside) && kind(&server::get_block(beside)) == kind(log) {
                trunk.push(beside);
            }
        }
    }
    for &at in &trunk[1..] {
        let _ = player.break_block(at);
    }
}

/// The way a drive shaft lies, from its state (`gems:drive_shaft[axis=x]`).
fn axis(block: &str) -> ModelAxis {
    match block.split("axis=").nth(1).and_then(|s| s.chars().next()) {
        Some('x') => ModelAxis::X,
        Some('z') => ModelAxis::Z,
        _ => ModelAxis::Y,
    }
}

/// A clockwork guard beside a player, on that player's side.
fn guard(p: &Player) -> Result<i32, String> {
    let id = server::spawn_entity(GUARD, p.location.offset(-4.0, 0.0, 0.0), None)?;
    server::set_fighter(id, Some(&Fighter::against(["#flint:monsters"]).guarding(&p.uuid).blows(5.0)))?;
    server::set_task(id, Some(&FollowTask::after(&p.uuid).jumping(16.0).into()))?;
    Ok(id)
}

/// Where a piece of armour is worn, by its name.
fn worn_in(item: &str) -> Option<EquipmentSlot> {
    let slots = [
        ("_helmet", EquipmentSlot::Head),
        ("_crown", EquipmentSlot::Head),
        ("_chestplate", EquipmentSlot::Chest),
        ("_leggings", EquipmentSlot::Legs),
        ("_boots", EquipmentSlot::Feet),
    ];
    slots.into_iter().find(|(name, _)| item.ends_with(name)).map(|(_, slot)| slot)
}

fn rubies(player: i32) -> u32 {
    server::inventory(player).iter().flatten().filter(|s| s.id == RUBY).map(|s| s.count as u32).sum()
}

/// Take the source of water or lava a player looks at and pour it out where they stand; what
/// to tell them.
fn pump(p: &Player) -> String {
    let eyes = p.eyes();
    let hit = server::raycast(eyes, eyes.direction(), 20.0, RayStops::BLOCKS | RayStops::FLUIDS, Some(p.id));
    let Some(RayHit { target: RayTarget::Block(b), .. }) = hit else { return "§dNothing within 20 blocks".into() };
    let Some(fluid) = server::take_fluid(b.pos) else { return format!("§dNo source of water or lava in {}", b.block) };
    match server::place_fluid(p.block_pos(), &fluid) {
        Ok(true) => format!("§dPumped {fluid} from {} {} {}", b.pos.x, b.pos.y, b.pos.z),
        // No room here: back where it was.
        _ => {
            let _ = server::place_fluid(b.pos, &fluid);
            "§dThere is no room for it here".into()
        }
    }
}

/// Put what a player holds into the block they look at, as a mechanical arm would, or take
/// something out of it; what to tell them.
fn serve(p: &Player, take: bool) -> Result<String, String> {
    let Some(RayHit { target: RayTarget::Block(b), .. }) = p.looking_at(20.0) else { return Err("Nothing within 20 blocks".into()) };
    if take {
        let Some(item) = server::extract_item(b.pos, None, 64, None)? else { return Ok(format!("There is nothing in {}", b.block)) };
        let told = format!("Took {} {} out of {}", item.count, item.id, b.block);
        return server::give_item(p.id, &item).map(|_| told);
    }
    let held = p.held_item.clone().ok_or("Your hand is empty")?;
    let left = server::insert_item(b.pos, &held, None)?;
    let put = held.count - left.as_ref().map_or(0, |l| l.count);
    server::take_item(p.id, &held.id, put as u32);
    Ok(format!("Put {put} {} into {}", held.id, b.block))
}

/// The blocks of one kind that hang together with the one at `start`, 64 at most.
fn same_kind(start: BlockPos) -> Vec<BlockPos> {
    let kind = |p: BlockPos| server::get_block(p).split('[').next().unwrap_or("").to_string();
    let wanted = kind(start);
    let mut found = vec![start];
    let mut next = 0;
    while next < found.len() && found.len() < 64 {
        for side in Direction::ALL {
            let p = found[next].next(side);
            if !found.contains(&p) && found.len() < 64 && kind(p) == wanted {
                found.push(p);
            }
        }
        next += 1;
    }
    found
}

/// Pick up what the player looks at and send it on its way: five blocks up in two seconds,
/// or a quarter turn over in as long. Its entity id, and the middle it turns round.
fn set_off(p: &Player, swing: bool) -> Result<(i32, Vec3), String> {
    let Some(at) = p.target_block(20.0) else { return Err("Nothing within 20 blocks".into()) };
    let id = server::lift_structure(&same_kind(at.pos), at.pos)?;
    // Whoever stands on it goes along.
    server::set_structure_solid(id, true)?;
    let from = at.pos.center();
    let from = Vec3::new(from.x, from.y, from.z);
    if swing {
        // Round the line that goes from the player's right to their left: over, away from
        // them.
        let left = match p.facing() {
            Direction::North => Direction::West,
            Direction::South => Direction::East,
            Direction::West => Direction::South,
            _ => Direction::North,
        };
        server::move_structure(id, from, Turn::about(left, 90.0), 40)?;
    } else {
        server::move_structure(id, Vec3 { y: from.y + 5.0, ..from }, Turn::NONE, 40)?;
    }
    Ok((id, from))
}

/// A cart of planks with a barrel and a lever on it, which stands in front of the player at
/// the height of their feet. Its entity id.
fn build_cart(p: &Player) -> Result<i32, String> {
    let to = Vec3::from(p.facing());
    let at = Location { x: p.location.x.floor() + 0.5 + 2.0 * to.x, y: p.location.y.floor() + 0.5, z: p.location.z.floor() + 0.5 + 2.0 * to.z, ..p.location };
    let planks = (-1..=1).map(|x| StructureBlock::new(x, 0, 0, "minecraft:oak_planks"));
    let on_it = [StructureBlock::new(-1, 1, 0, "minecraft:barrel[facing=up]"), StructureBlock::new(1, 1, 0, LEVER)];
    let cart = server::spawn_structure(&planks.chain(on_it).collect::<Vec<_>>(), at)?;
    server::set_structure_clicks(cart, &StructureClicks::These(vec![StructurePos::new(cart, -1, 1, 0), StructurePos::new(cart, 1, 1, 0)]))?;
    server::set_structure_solid(cart, true)?;
    Ok(cart)
}

/// The lever of a cart, as it is made.
const LEVER: &str = "minecraft:lever[face=floor,facing=east,powered=false]";

/// A click on a cart: the lever and the barrel do what they do in the world.
fn use_cart(p: &Player, click: &StructureClick) -> Result<String, String> {
    let at = click.target.pos;
    if click.attack {
        let held = at.offset(if at.x > 0 { -2 } else { 0 }, 0, 0).items().unwrap_or_default();
        let held: Vec<String> = held.into_iter().flatten().map(|i| format!("{} {}", i.count, i.id)).collect();
        return Ok(format!("In the barrel: {}", if held.is_empty() { "nothing".to_string() } else { held.join(", ") }));
    }
    if click.target.block.starts_with("minecraft:lever") {
        let off = block_property(&click.target.block, "powered") == Some("false");
        at.set_block(&if off { LEVER.replace("powered=false", "powered=true") } else { LEVER.to_string() })?;
        server::drive_structure(at.structure, if off { StructureMotion::going(Direction::East, 0.1) } else { StructureMotion::STILL })?;
        return Ok(if off { "Off it goes" } else { "It stops" }.to_string());
    }
    match &p.held_item {
        Some(held) => {
            let one = ItemStack { count: 1, ..held.clone() };
            if at.insert(&one)?.is_some() {
                return Err("The barrel is full".into());
            }
            server::take_item(p.id, &one.id, 1);
            Ok(format!("In goes one {}", one.id))
        }
        None => match at.extract(None, 1)? {
            Some(one) => {
                p.give_stack(&one)?;
                Ok(format!("Out comes one {}", one.id))
            }
            None => Ok("The barrel is empty".into()),
        },
    }
}

/// A click on a wind rose: its arrow turns to the side that was clicked, and a click on the
/// top lights it or puts it out. False when the block is something else.
fn turn_wind_rose(click: BlockClick) -> bool {
    let block = server::get_block(click.pos);
    if !block.starts_with(WIND_ROSE) {
        return false;
    }
    let (name, value) = match click.face {
        Direction::Up | Direction::Down => ("lit", if block_property(&block, "lit") == Some("true") { "false" } else { "true" }),
        side => ("points", side.name()),
    };
    let _ = server::set_block_property(click.pos, name, value);
    server::play_sound("minecraft:block.grindstone.use", click.pos.center(), 0.5, 1.6, None);
    true
}

impl Plugin for Gems {
    fn content() -> Content {
        let bricks = CustomBlock::new("ruby_bricks", "Ruby Bricks", include_bytes!("../assets/ruby_bricks.png")).hardness(2.0).needs(ToolLevel::Wood);
        Content::new()
            .item(CustomItem::new("ruby", "Ruby", include_bytes!("../assets/ruby.png")))
            .item(CustomItem::new("wand", "Magic Wand", include_bytes!("../assets/wand.png")).max_stack(1).handheld().glint())
            // Items that do things on their own, with no events: a pickaxe that digs like
            // an iron one but lasts longer, an axe, a sword that hits harder than diamond, a
            // helmet that protects like iron and looks like it, and a sweet that fills
            // you up and makes you quick. They take the enchantments of those, and an anvil
            // repairs them with rubies.
            .item(
                CustomItem::new("ruby_pickaxe", "Ruby Pickaxe", include_bytes!("../assets/ruby_pickaxe.png"))
                    .tool(ToolSpec::new(ToolKind::Pickaxe, ToolTier::Iron).durability(800))
                    .repaired_by(&[RUBY])
                    // (It splits ore in a crafting grid, which wears it as eight blocks would.)
                    .leaves(Leftover::Worn(8)),
            )
            .item(
                CustomItem::new("ruby_axe", "Ruby Axe", include_bytes!("../assets/ruby_axe.png"))
                    .tool(ToolSpec::new(ToolKind::Axe, ToolTier::Iron).durability(800))
                    .repaired_by(&[RUBY]),
            )
            .item(
                CustomItem::new("ruby_sword", "Ruby Sword", include_bytes!("../assets/ruby_sword.png"))
                    .tool(ToolSpec::new(ToolKind::Sword, ToolTier::Diamond).attack_damage(9.0))
                    .repaired_by(&[RUBY]),
            )
            .item(
                CustomItem::new("ruby_helmet", "Ruby Helmet", include_bytes!("../assets/ruby_helmet.png"))
                    .armour(ArmourSpec::new(ArmourPiece::Helmet, ArmourLook::Iron).protection(3))
                    .repaired_by(&[RUBY]),
            )
            // A shield that covers a little less than vanilla's and lasts longer, with a
            // picture of its own on the arm.
            .item(
                CustomItem::new("ruby_shield", "Ruby Shield", include_bytes!("../assets/ruby_shield.png"))
                    .shield(ShieldSpec::new(include_bytes!("../assets/ruby_shield_worn.png")).durability(500).arc(150).disabled_for(60))
                    .repaired_by(&[RUBY]),
            )
            // A crown with a picture of its own when worn. It is open at the top, so a
            // zombie that wears it still burns in the sun. Its tooltip says so, under a name
            // in pink, and lava does not take it.
            .item(
                CustomItem::new("ruby_crown", "Ruby Crown", include_bytes!("../assets/ruby_crown.png"))
                    .armour(
                        ArmourSpec::new(ArmourPiece::Helmet, ArmourLook::Gold).protection(1).worn(include_bytes!("../assets/ruby_crown_worn.png")).no_shade(),
                    )
                    .description("Fit for a king of the hill.\n§cOpen at the top: no shade.")
                    .rarity(Rarity::Epic)
                    .fireproof(),
            )
            .item(
                CustomItem::new("candied_ruby", "Candied Ruby", include_bytes!("../assets/candied_ruby.png"))
                    .food(FoodSpec::new(6, 9.6).eat_ticks(24).always_edible().effect(Effect::new("minecraft:speed", 10, 0), 1.0)),
            )
            // A bow: held as one, with a picture for each part of the draw (Java). It takes
            // a bow's enchantments; what they do is up to `on_item_release`.
            .item(
                CustomItem::new("ruby_bow", "Ruby Bow", include_bytes!("../assets/ruby_bow.png"))
                    .held(
                        HeldSpec::bow()
                            .stage(0, include_bytes!("../assets/ruby_bow_1.png"))
                            .stage(13, include_bytes!("../assets/ruby_bow_2.png"))
                            .stage(18, include_bytes!("../assets/ruby_bow_3.png"))
                            .durability(500),
                    )
                    .enchanting("minecraft:bow", 1)
                    .repaired_by(&[RUBY]),
            )
            // A smithing template, and a tonic to drink that makes you dig faster.
            .item(CustomItem::new("ruby_upgrade", "Ruby Upgrade", include_bytes!("../assets/ruby_upgrade.png")))
            .item(
                CustomItem::new("ruby_tonic", "Ruby Tonic", include_bytes!("../assets/ruby_tonic.png"))
                    .max_stack(1)
                    .food(FoodSpec::new(0, 0.0).drink().always_edible().effect(Effect::new("minecraft:haste", 60, 1), 1.0))
                    .leaves_eaten("minecraft:glass_bottle"),
            )
            .item(
                CustomItem::new("strong_ruby_tonic", "Strong Ruby Tonic", include_bytes!("../assets/ruby_tonic.png"))
                    .max_stack(1)
                    .glint()
                    .food(FoodSpec::new(0, 0.0).drink().always_edible().effect(Effect::new("minecraft:haste", 60, 3), 1.0))
                    .leaves_eaten("minecraft:glass_bottle"),
            )
            // Like vanilla's ores: hardness 3, an iron pickaxe or better, and it drops
            // its gems rather than itself.
            .block(
                CustomBlock::new("ruby_ore", "Ruby Ore", include_bytes!("../assets/ruby_ore.png"))
                    .hardness(3.0)
                    .blast_resistance(3.0)
                    .needs(ToolLevel::Iron)
                    .drops(RUBY, 1, 2),
            )
            // Like a block of iron, with a top of its own and a faint glow.
            .block(
                CustomBlock::new("ruby_block", "Block of Ruby", include_bytes!("../assets/ruby_block.png"))
                    .material(BlockMaterial::Metal)
                    .top(include_bytes!("../assets/ruby_block_top.png"))
                    .light(6)
                    .needs(ToolLevel::Stone),
            )
            // A pillar that lies along the face it is placed against, as a log does: its
            // ends show rings.
            .block(
                CustomBlock::new("ruby_pillar", "Ruby Pillar", include_bytes!("../assets/ruby_pillar.png"))
                    .top(include_bytes!("../assets/ruby_pillar_top.png"))
                    .bottom(include_bytes!("../assets/ruby_pillar_top.png"))
                    .turns(BlockTurn::Axis),
            )
            // A machine whose front (a saw blade) faces the player who placed it, up and
            // down too, as a dispenser's does. Redstone runs it, and it gives off redstone
            // while it works.
            .block(
                CustomBlock::new("gem_cutter", "Gem Cutter", include_bytes!("../assets/gem_cutter.png"))
                    .material(BlockMaterial::Metal)
                    .front(include_bytes!("../assets/gem_cutter_front.png"))
                    .turns(BlockTurn::Facing)
                    .emits_redstone(),
            )
            // One can see through this one where its picture has holes, and light goes
            // through it. It can stand in water, as the rod and the pedestal below can.
            .block(
                CustomBlock::new("ruby_grate", "Ruby Grate", include_bytes!("../assets/ruby_grate.png"))
                    .material(BlockMaterial::Metal)
                    .see_through()
                    .waterlogs(),
            )
            // And this one is not drawn at all: a turning rod stands in its place (see
            // `on_block_place`). Its item shows the model, players walk against a thin rod,
            // and its picture is for the bits when it breaks.
            .block(
                CustomBlock::new("drive_shaft", "Drive Shaft", include_bytes!("../assets/gem_cutter.png"))
                    .material(BlockMaterial::Metal)
                    .hardness(2.0)
                    .turns(BlockTurn::Axis)
                    .model("shaft")
                    .shape(BlockShape::Rod)
                    .unseen(),
            )
            // A thin rod with a block's picture on it, which lies along the face it is placed
            // against, as an end rod does, and glows as one.
            .block(
                CustomBlock::new("ruby_rod", "Ruby Rod", include_bytes!("../assets/ruby_block.png"))
                    .material(BlockMaterial::Metal)
                    .hardness(0.5)
                    .light(14)
                    .turns(BlockTurn::Axis)
                    .shape(BlockShape::Rod)
                    .waterlogs(),
            )
            // Half a block high, drawn with a model whose front faces the player who
            // placed it.
            .block(
                CustomBlock::new("pedestal", "Pedestal", include_bytes!("../assets/gem_cutter.png"))
                    .turns(BlockTurn::Horizontal)
                    .model("pedestal")
                    .shape(BlockShape::Slab)
                    .waterlogs()
                    .keeps_data(),
            )
            // It holds items: two rows of slots that open like a chest. Hoppers put items in
            // the upper row only and take them from the lower row only. While it works it is
            // `lit=true`, with pictures of its own and some light.
            .block(
                CustomBlock::new("crusher", "Gem Crusher", include_bytes!("../assets/crusher.png"))
                    .top(include_bytes!("../assets/crusher_top.png"))
                    .hardness(3.5)
                    .needs(ToolLevel::Wood)
                    .holds(BlockHolds::chest(2).takes(0..9).gives(9..18))
                    .property(
                        "lit",
                        [
                            BlockValue::new("false"),
                            BlockValue::new("true")
                                .texture(include_bytes!("../assets/crusher_lit.png"))
                                .top(include_bytes!("../assets/crusher_top_lit.png"))
                                .light(7),
                        ],
                    ),
            )
            // A letter on each of its sides, which stand still, and an arrow on the top. It has
            // two properties: which way the arrow points, and whether it glows.
            .block(
                CustomBlock::new("wind_rose", "Wind Rose", include_bytes!("../assets/wind_rose.png"))
                    .front(include_bytes!("../assets/wind_rose_n.png"))
                    .back(include_bytes!("../assets/wind_rose_s.png"))
                    .left(include_bytes!("../assets/wind_rose_e.png"))
                    .right(include_bytes!("../assets/wind_rose_w.png"))
                    .property(
                        "points",
                        [
                            BlockValue::new("north").top(include_bytes!("../assets/wind_rose_to_n.png")),
                            BlockValue::new("east").top(include_bytes!("../assets/wind_rose_to_e.png")),
                            BlockValue::new("south").top(include_bytes!("../assets/wind_rose_to_s.png")),
                            BlockValue::new("west").top(include_bytes!("../assets/wind_rose_to_w.png")),
                        ],
                    )
                    .property("lit", [BlockValue::new("false"), BlockValue::new("true").light(10)]),
            )
            // A flower that glows a little, and stands where the game's own flowers do.
            // Bone meal turns it into a bush, two blocks high, if it has room above it, and makes
            // the bush drop another one.
            .block(CustomBlock::plant("ruby_rose", "Ruby Rose", include_bytes!("../assets/ruby_rose.png")).light(3).bone_meal_turns_into("gems:ruby_rose_bush"))
            .block(
                CustomBlock::tall_plant(
                    "ruby_rose_bush",
                    "Ruby Rose Bush",
                    include_bytes!("../assets/ruby_rose_bush.png"),
                    include_bytes!("../assets/ruby_rose_bush_top.png"),
                )
                .light(5)
                .bone_meal_multiplies(),
            )
            // A crop: its seeds go on farmland, it ripens in the light or with bone meal, and
            // what a ripe one gives is rubies and more seeds. Its id is its seeds'.
            .block(
                CustomBlock::plant("ruby_wheat", "Ruby Seeds", include_bytes!("../assets/ruby_wheat_0.png"))
                    .item_texture(include_bytes!("../assets/ruby_seeds.png"))
                    .grows_on(["minecraft:farmland"])
                    .property(
                        "age",
                        [
                            BlockValue::new("0"),
                            BlockValue::new("1").texture(include_bytes!("../assets/ruby_wheat_1.png")),
                            BlockValue::new("2").texture(include_bytes!("../assets/ruby_wheat_2.png")).drops(RUBY, 1, 2).drops("gems:ruby_wheat", 1, 3),
                        ],
                    )
                    .grows("age", 8)
                    .least_light(9)
                    .bone_meal(),
            )
            // Bricks with stairs and a slab of their own, which are placed, joined at corners
            // and laid two in one place as vanilla's are, and the recipes for those two.
            .block_with_cuts("gems", bricks.clone(), "ruby_brick", "Ruby Brick")
            // A door, a trapdoor that only redstone opens and a fence gate. The door has a
            // picture for each half, with the hinge on the left.
            .block(
                CustomBlock::door("ruby_door", "Ruby Door", include_bytes!("../assets/ruby_door_bottom.png"), include_bytes!("../assets/ruby_door_top.png"))
                    .material(BlockMaterial::Metal),
            )
            .block(
                CustomBlock::trapdoor("ruby_trapdoor", "Ruby Trapdoor", include_bytes!("../assets/ruby_trapdoor.png"))
                    .material(BlockMaterial::Metal)
                    .redstone_only(),
            )
            .block(CustomBlock::gate("ruby_gate", "Ruby Gate", include_bytes!("../assets/ruby_planks.png")).hardness(2.0))
            // A fence to go with the gate, a wall of the bricks, and a pane one sees through.
            .block(CustomBlock::fence("ruby_fence", "Ruby Fence", include_bytes!("../assets/ruby_planks.png")))
            .block(bricks.wall("ruby_brick_wall", "Ruby Brick Wall"))
            .block(CustomBlock::pane("ruby_pane", "Ruby Pane", include_bytes!("../assets/ruby_pane.png"), include_bytes!("../assets/ruby_pane_edge.png")))
            // What lies flat: a rug that turns with who lays it, a pressure plate that shines while
            // it is pressed (`on_plate_press` says by whom), and rails that go on to the game's own.
            .block(CustomBlock::thin("ruby_rug", "Ruby Rug", include_bytes!("../assets/ruby_rug.png")).turns(BlockTurn::Horizontal))
            .block(
                CustomBlock::pressure_plate("ruby_plate", "Ruby Pressure Plate", include_bytes!("../assets/ruby_plate.png"), PressedBy::Mobs)
                    .pressed(include_bytes!("../assets/ruby_plate_on.png")),
            )
            .block(CustomBlock::rail("ruby_rail", "Ruby Rail", include_bytes!("../assets/ruby_rail.png"), include_bytes!("../assets/ruby_rail_corner.png")))
            .block(CustomBlock::powered_rail(
                "ruby_booster",
                "Ruby Powered Rail",
                include_bytes!("../assets/ruby_booster.png"),
                include_bytes!("../assets/ruby_booster_on.png"),
            ))
            // Ruby trees: a log that lies along what it is placed against, leaves that go away
            // when the last log is felled (they hold on to blocks in `minecraft:logs`) and now and
            // then drop a sapling, and the sapling, which turns into such a tree, or into a large
            // one where four stand in a square. The trees are written as a data pack would.
            .block(
                CustomBlock::new("ruby_log", "Ruby Log", include_bytes!("../assets/ruby_log.png"))
                    .top(include_bytes!("../assets/ruby_log_top.png"))
                    .bottom(include_bytes!("../assets/ruby_log_top.png"))
                    .turns(BlockTurn::Axis)
                    .material(BlockMaterial::Wood)
                    .item_traits(ItemTraits::new().burns(300)),
            )
            // (`logs_that_burn` is in `logs`: the item makes campfires, smokers and charcoal too.)
            .tag(TagKind::Block, "minecraft:logs_that_burn", &["gems:ruby_log"])
            .tag(TagKind::Item, "minecraft:logs_that_burn", &["gems:ruby_log"])
            .block(
                CustomBlock::leaves("ruby_leaves", "Ruby Leaves", include_bytes!("../assets/ruby_leaves.png"))
                    .may_drop("gems:ruby_sapling", 0.05)
                    .may_drop(RUBY, 0.01)
                    .item_traits(ItemTraits::new().composts(0.3)),
            )
            .block(
                CustomBlock::sapling("ruby_sapling", "Ruby Sapling", include_bytes!("../assets/ruby_sapling.png"), Tree::feature("gems:ruby_tree"))
                    .big_tree(Tree::feature("gems:big_ruby_tree"), 1)
                    .item_traits(ItemTraits::new().burns(100).composts(0.3)),
            )
            .world_file("gems/worldgen/feature/ruby_tree.json", include_str!("../assets/ruby_tree.json"))
            .world_file("gems/worldgen/feature/big_ruby_tree.json", include_str!("../assets/big_ruby_tree.json"))
            // A picture for text: the ruby again, as tall as a line.
            .icon(CustomIcon::new("gem", include_bytes!("../assets/ruby.png")))
            .sound(CustomSound::new("chime", include_bytes!("../assets/chime.ogg")).subtitle("A gem rings").range(24).category(SoundCategory::Player))
            // A mob: a grown zombie underneath, but it looks like a knight in armour, walks
            // about by day, hits hard with a ruby sword and gives rubies. Forests have some.
            .mob(
                CustomMob::new("ruby_knight", "Ruby Knight", "minecraft:zombie")
                    .person(include_bytes!("../assets/ruby_knight.png"))
                    .health(40.0)
                    .damage(4.0)
                    .speed(0.26)
                    .burns_in_daylight(false)
                    .data(r#"{IsBaby:0b,CanPickUpLoot:0b,equipment:{mainhand:{id:"gems:ruby_sword"}},drop_chances:{mainhand:0.0f}}"#)
                    .drops(RUBY, 1, 3)
                    .experience(12)
                    .sounds(CHIME, "minecraft:entity.iron_golem.hurt", "minecraft:entity.iron_golem.death")
                    .spawns(&["#minecraft:is_forest"], 15, 1, 2)
                    .egg(include_bytes!("../assets/ruby_knight_egg.png")),
            )
            // A mob with a shape of its own, made in Blockbench: a spider underneath, but it
            // looks and moves like a beetle. It stands, walks, strikes, is hurt and dies by
            // the animations of these names; it spreads its wings when it is given a ruby.
            .mob(
                CustomMob::new("ruby_beetle", "Ruby Beetle", "minecraft:spider")
                    .shape(
                        MobShape::new(include_str!("../assets/ruby_beetle.geo.json"), include_bytes!("../assets/ruby_beetle.png"))
                            .animations(include_str!("../assets/ruby_beetle.animation.json"))
                            .head("head"),
                    )
                    .health(24.0)
                    .drops(RUBY, 0, 2)
                    .sounds("minecraft:entity.silverfish.ambient", "minecraft:entity.turtle.hurt", "minecraft:entity.turtle.death")
                    .egg(include_bytes!("../assets/ruby_beetle_egg.png")),
            )
            // Another, of brass: its arms and legs have the names and the size of a person's, so the
            // armour it is given is seen on it. The key in its back turns, faster as it walks.
            .mob(
                CustomMob::new("clockwork_guard", "Clockwork Guard", "minecraft:zombie")
                    .shape(
                        MobShape::new(include_str!("../assets/clockwork_guard.geo.json"), include_bytes!("../assets/clockwork_guard.png"))
                            .animations(include_str!("../assets/clockwork_guard.animation.json"))
                            .head("head")
                            .armour(),
                    )
                    .health(30.0)
                    .burns_in_daylight(false)
                    .data(r#"{IsBaby:0b,CanPickUpLoot:0b,PersistenceRequired:1b,equipment:{feet:{id:"iron_boots"}}}"#)
                    .drops("minecraft:copper_ingot", 1, 3)
                    .sounds("minecraft:block.copper_bulb.turn_on", "minecraft:entity.copper_golem.hurt", "minecraft:entity.copper_golem.death"),
            )
            // A model: a ruby cog on an iron axle, as a Java block model (Blockbench's
            // export), with the pictures its faces name.
            .model(
                CustomModel::new("cog", include_str!("../assets/cog.json"))
                    .texture("ruby", include_bytes!("../assets/ruby_block.png"))
                    .texture("axle", include_bytes!("../assets/gem_cutter.png")),
            )
            .model(
                CustomModel::new("shaft", include_str!("../assets/shaft.json"))
                    .texture("iron", include_bytes!("../assets/gem_cutter.png"))
                    .texture("ruby", include_bytes!("../assets/ruby_block.png")),
            )
            .model(
                CustomModel::new("pedestal", include_str!("../assets/pedestal.json"))
                    .texture("stone", include_bytes!("../assets/gem_cutter.png"))
                    .texture("ruby", include_bytes!("../assets/ruby_block.png")),
            )
            // Newly made land has ruby in it: ore in the overworld's stone, most of it around
            // height 8, and in the Nether's netherrack; and here and there a pillar of ruby
            // on the End's outer islands, written as a data pack would.
            .land(LandAddition::ore("ruby_ore").replaces("#minecraft:stone_ore_replaceables", RUBY_ORE).size(6).veins(4.0).heights_around_middle(-32, 48))
            .land(
                LandAddition::ore("nether_ruby_ore")
                    .replaces("minecraft:netherrack", RUBY_ORE)
                    .dimension(Dimension::Nether)
                    .size(9)
                    .veins(6.0)
                    .heights(10, 117),
            )
            // Here and there under the overworld a lump of calcite in beds, with ruby in some.
            .land(
                LandAddition::layers("ruby_beds")
                    .size(20)
                    .veins(0.05)
                    .heights(-20, 50)
                    .bed(OreBed::new(1, 3).weight(3).block("minecraft:calcite"))
                    .bed(OreBed::new(1, 2).weight(2).stone())
                    .bed(OreBed::new(1, 1).block(RUBY_ORE).block("minecraft:diorite")),
            )
            .land(
                LandAddition::surface("ruby_pillar", include_str!("../assets/ruby_pillar.json"))
                    .dimension(Dimension::TheEnd)
                    .biomes(&["minecraft:end_highlands"]),
            )
            // Ruby roses in the plains, in patches as the game's own flowers grow in.
            .land(LandAddition::surface("ruby_roses", include_str!("../assets/ruby_roses.json")).biomes(&["minecraft:plains", "minecraft:sunflower_plains"]))
            // And ruby trees in birch forests, one now and then.
            .land(
                LandAddition::surface("ruby_trees", include_str!("../assets/ruby_trees.json"))
                    .biomes(&["minecraft:birch_forest", "minecraft:old_growth_birch_forest"]),
            )
            // Recipes, at the game's own crafting table, furnaces and stonecutter: nine
            // rubies make a block and a block makes nine rubies again; ruby ore smelts
            // into a ruby; a ruby on a stick makes the wand; a block of redstone cuts
            // into rubies.
            .recipe(CustomRecipe::shaped("ruby_block", &["###", "###", "###"]).key('#', RUBY).makes(RUBY_BLOCK, 1))
            .recipe(CustomRecipe::shaped("ruby_bricks", &["#R", "R#"]).key('#', "minecraft:bricks").key('R', RUBY).makes("gems:ruby_bricks", 4))
            .recipe(CustomRecipe::shaped("ruby_door", &["##", "##", "##"]).key('#', RUBY).makes("gems:ruby_door", 3))
            .recipe(CustomRecipe::shaped("ruby_trapdoor", &["#I#", "#I#"]).key('#', RUBY).key('I', "minecraft:iron_ingot").makes("gems:ruby_trapdoor", 2))
            .recipe(CustomRecipe::shaped("ruby_gate", &["/#/", "/#/"]).key('#', RUBY).key('/', "minecraft:stick").makes("gems:ruby_gate", 1))
            .recipe(CustomRecipe::shaped("ruby_fence", &["#/#", "#/#"]).key('#', RUBY).key('/', "minecraft:stick").makes("gems:ruby_fence", 3))
            .recipe(CustomRecipe::shaped("ruby_brick_wall", &["###", "###"]).key('#', "gems:ruby_bricks").makes("gems:ruby_brick_wall", 6))
            .recipe(CustomRecipe::shaped("ruby_pane", &["GGG", "GRG", "GGG"]).key('G', "minecraft:glass_pane").key('R', RUBY).makes("gems:ruby_pane", 8))
            .recipe(CustomRecipe::shaped("ruby_rug", &["###"]).key('#', "minecraft:red_carpet").makes("gems:ruby_rug", 3))
            .recipe(CustomRecipe::shaped("ruby_plate", &["##"]).key('#', "gems:ruby_bricks").makes("gems:ruby_plate", 1))
            .recipe(CustomRecipe::shaped("ruby_rail", &["# #", "#/#", "# #"]).key('#', RUBY).key('/', "minecraft:stick").makes("gems:ruby_rail", 16))
            .recipe(
                CustomRecipe::shaped("ruby_booster", &["# #", "#/#", "#R#"])
                    .key('#', "minecraft:gold_ingot")
                    .key('/', "minecraft:stick")
                    .key('R', RUBY)
                    .makes("gems:ruby_booster", 6),
            )
            .recipe(CustomRecipe::shaped("ruby_pillar", &["#", "#"]).key('#', RUBY_BLOCK).makes("gems:ruby_pillar", 2))
            .recipe(CustomRecipe::shaped("gem_cutter", &["III", "IRI", "III"]).key('I', "minecraft:iron_ingot").key('R', RUBY).makes("gems:gem_cutter", 1))
            .recipe(CustomRecipe::shaped("ruby_grate", &[" B ", "BRB", " B "]).key('B', "minecraft:iron_bars").key('R', RUBY).makes("gems:ruby_grate", 4))
            .recipe(CustomRecipe::shaped("drive_shaft", &["I", "R", "I"]).key('I', "minecraft:iron_ingot").key('R', RUBY).makes(DRIVE_SHAFT, 4))
            .recipe(CustomRecipe::shaped("ruby_rod", &["R", "I"]).key('I', "minecraft:iron_ingot").key('R', RUBY).makes("gems:ruby_rod", 4))
            .recipe(CustomRecipe::shaped("pedestal", &["R", "S"]).key('S', "minecraft:smooth_stone_slab").key('R', RUBY).makes("gems:pedestal", 1))
            .recipe(
                CustomRecipe::shaped("crusher", &["R R", "CHC", "CCC"])
                    .key('R', RUBY)
                    .key('C', "minecraft:cobblestone")
                    .key('H', "minecraft:hopper")
                    .makes(CRUSHER, 1),
            )
            .recipe(CustomRecipe::shapeless("ruby", &[RUBY_BLOCK]).makes(RUBY, 9))
            // Ore split by hand gives more than a furnace does, and the pickaxe stays.
            .recipe(CustomRecipe::shapeless("ruby_split", &[RUBY_PICKAXE, RUBY_ORE]).makes(RUBY, 2))
            .recipe(
                CustomRecipe::cooking("ruby_from_ore", RUBY_ORE)
                    .stations(&[CookingStation::Furnace, CookingStation::BlastFurnace])
                    .cook_ticks(100)
                    .experience(1.0)
                    .makes(RUBY, 1),
            )
            .recipe(CustomRecipe::shaped("wand", &[" #", "/ "]).key('#', RUBY).key('/', "minecraft:stick").makes(WAND, 1))
            .recipe(CustomRecipe::stonecutting("ruby_from_redstone", "minecraft:redstone_block").makes(RUBY, 2))
            .recipe(CustomRecipe::shaped("ruby_pickaxe", &["###", " / ", " / "]).key('#', RUBY).key('/', "minecraft:stick").makes(RUBY_PICKAXE, 1))
            .recipe(CustomRecipe::shaped("ruby_axe", &["##", "#/", " /"]).key('#', RUBY).key('/', "minecraft:stick").makes(RUBY_AXE, 1))
            .recipe(CustomRecipe::shaped("ruby_sword", &["#", "#", "/"]).key('#', RUBY).key('/', "minecraft:stick").makes(RUBY_SWORD, 1))
            .recipe(CustomRecipe::shaped("ruby_helmet", &["###", "# #"]).key('#', RUBY).makes(RUBY_HELMET, 1))
            .recipe(CustomRecipe::shaped("ruby_shield", &["W#W", "WWW", " W "]).key('#', RUBY).key('W', "#minecraft:planks").makes(RUBY_SHIELD, 1))
            .recipe(CustomRecipe::shapeless("candied_ruby", &[RUBY, "minecraft:sugar"]).makes(CANDIED_RUBY, 2))
            // The smithing table: a ruby upgrade (rubies around paper) and a ruby turn a
            // diamond pickaxe into a ruby one, which keeps its enchantments and name.
            .recipe(CustomRecipe::shaped("ruby_upgrade", &["###", "#P#", "###"]).key('#', RUBY).key('P', "minecraft:paper").makes(RUBY_UPGRADE, 1))
            .recipe(CustomRecipe::smithing("ruby_pickaxe_upgrade", Some(RUBY_UPGRADE), "minecraft:diamond_pickaxe", Some(RUBY)).makes(RUBY_PICKAXE, 1))
            // The brewing stand: a ruby brewed into an awkward potion makes a ruby tonic.
            .recipe(CustomRecipe::brewing("ruby_tonic", "minecraft:potion", Some("minecraft:awkward"), RUBY).makes(RUBY_TONIC, 1))
            // And glowstone brewed into the tonic a stronger one.
            .recipe(CustomRecipe::brewing("strong_ruby_tonic", RUBY_TONIC, None, "minecraft:glowstone_dust").makes("gems:strong_ruby_tonic", 1))
            // Loot: a chest anywhere may hold a few rubies, buried treasure always holds a
            // block of ruby, and zombies a player kills drop rubies now and then instead of
            // rotten flesh.
            .loot(LootChange::table("minecraft:chests/*").add(LootPool::new().item(RUBY, 1..=3, 1).chance(0.3)))
            .loot(LootChange::table("minecraft:chests/buried_treasure").add(LootPool::new().item(RUBY_BLOCK, 1..=1, 1)))
            .loot(
                LootChange::table("minecraft:entities/zombie")
                    .remove(&["minecraft:rotten_flesh"])
                    .add(LootPool::new().item(RUBY, 1..=2, 1).chance(0.5).killed_by_player()),
            )
            // Silverfish live in the rock beside the rubies, and it does them good.
            .mob_change(MobChange::new("minecraft:silverfish").health(20.0).damage(3.0).size(1.5).experience(12))
    }

    fn enable() -> Result<Self, String> {
        Command::new("gems")
            .description("Get a magic wand and rubies, count your rubies, see a cog spin, or meet a knight, a beetle or a guard")
            .usage("/gems [count|cog|look|water|pump|serve|take|ore|recipe|note|bow|lift|swing|ride|steer|keys|crown|knight|beetle|guard|duel|chime|hush]")
            .register()?;
        // Who may hand out gems: operators of level 2, unless the server's owner says
        // otherwise (`/perm player Steve add gems.give`).
        permission::declare("gems.give", "Get a magic wand and gems with /gems", 2)?;
        Ok(Gems::default())
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let CommandSender::Player(p) = sender else {
            server::reply("§cOnly a player can hold gems");
            return Outcome::Allow;
        };
        match args.first().map(String::as_str) {
            // An icon takes the colour of the text around it: white shows it as drawn.
            Some("count") => server::reply(&format!("§dYou hold {} rubies §f{}", rubies(p.id), flint_plugin::icon(GEM_ICON))),
            // What the player points at, up to 20 blocks away: a block or a mob.
            Some("look") => server::reply(&match p.looking_at(20.0) {
                Some(RayHit { target: RayTarget::Block(b), distance, .. }) => {
                    let hardness = server::get_block_info(&b.block).map_or(0.0, |i| i.hardness);
                    format!("§d{} {distance:.1} blocks away, its {} side, hardness {hardness}", b.block, b.face.name())
                }
                Some(RayHit { target: RayTarget::Entity(e), distance, .. }) => format!("§d{} {distance:.1} blocks away", e.kind),
                None => "§dNothing within 20 blocks".to_string(),
            }),
            // The water or lava the player stands in, and which way it pushes.
            Some("water") => server::reply(&match server::get_fluid(p.block_pos()) {
                Some(f) => format!(
                    "§d{}, {:.2} high, flowing {:.1} {:.1} {:.1}{}",
                    f.id,
                    f.height,
                    f.flow.x,
                    f.flow.y,
                    f.flow.z,
                    if f.source { ", a source" } else { "" }
                ),
                None => "§dYou stand on dry ground".to_string(),
            }),
            // Bring the water or lava the player looks at to where they stand.
            Some("pump") if p.has_permission("gems.give") => server::reply(&pump(&p)),
            // Food onto a campfire, a disc into a jukebox, a book onto a lectern, or out.
            Some(how @ ("serve" | "take")) if p.has_permission("gems.give") => {
                server::reply(&serve(&p, how == "take").map_or_else(|e| format!("§c{e}"), |done| format!("§d{done}")))
            }
            // The ruby ore in the chunk the player is in, and the nearest of it.
            Some("ore") => server::reply(&match nearest_ore(&p) {
                Some((n, at)) => format!("§d{n} ruby ore in this chunk, the nearest at {} {} {}", at.x, at.y, at.z),
                None => "§dNo ruby ore in this chunk".to_string(),
            }),
            // Forget how a wand is made, and learn it again.
            Some("recipe") => {
                let done = if p.knows_recipe(WAND) { p.forget_recipe(WAND).map(|_| "You forgot") } else { p.learn_recipe(WAND).map(|_| "You learned") };
                server::reply(&done.map_or_else(|e| format!("§c{e}"), |what| format!("§d{what} how a wand is made")));
            }
            // Leave a note on the block or the entity the player looks at, or read it.
            // What is in use right now, and how long the ruby bow rests.
            Some("bow") => {
                let used = server::item_in_use(p.id).map_or("nothing".to_string(), |u| format!("{} for {} ticks", u.item.id, u.ticks));
                server::reply(&format!("§dIn use: {used}. The ruby bow rests for {} ticks", server::item_cooldown(p.id, BOW)));
            }
            Some("note") => {
                let words = args[1..].join(" ");
                let on = p.looking_at(20.0).map(|hit| match hit.target {
                    RayTarget::Block(b) => DataHolder::Block(b.pos),
                    RayTarget::Entity(e) => DataHolder::Entity(e.id),
                });
                server::reply(&match on {
                    None => "§dNothing within 20 blocks".to_string(),
                    Some(on) if words.is_empty() => server::get_data(on, "note").map_or("§dNo note there".to_string(), |note| format!("§dIt says: {note}")),
                    Some(on) => server::set_data(on, "note", Some(&words)).map_or_else(|e| format!("§c{e}"), |()| "§dNoted".to_string()),
                });
            }
            // Move the blocks the player looks at as one.
            Some(how @ ("lift" | "swing")) if p.has_permission("gems.give") => match set_off(&p, how == "swing") {
                Ok((id, from)) => {
                    self.moving.insert(id, from);
                    let blocks = server::get_structure(id).map_or(0, |s| s.blocks);
                    server::reply(&format!("§d{blocks} blocks are on their way"));
                }
                Err(e) => server::reply(&format!("§c{e}")),
            },
            Some("cart") if p.has_permission("gems.give") => match build_cart(&p) {
                Ok(id) => {
                    self.carts.push(id);
                    server::reply(&format!("§dA cart (entity {id}): use its lever and its barrel"));
                }
                Err(e) => server::reply(&format!("§c{e}")),
            },
            // A cog two blocks over the player's head, standing on its edge (its axle
            // east-west) and spinning.
            Some("cog") if p.has_permission("gems.give") => {
                let at = Location { y: p.location.y.floor() + 2.5, x: p.location.x.floor() + 0.5, z: p.location.z.floor() + 0.5, ..p.location };
                let spun =
                    server::spawn_model(COG, at, ModelPose::along(ModelAxis::X)).and_then(|id| server::spin_model(id, ModelAxis::Y, COG_SPIN).map(|_| id));
                match spun {
                    Ok(id) => server::reply(&format!("§dA spinning cog (entity {id})")),
                    Err(e) => server::reply(&format!("§c{e}")),
                }
            }
            // The same cog lying flat, to ride: `on_timer` moves it, its rider goes along.
            Some("ride") if p.has_permission("gems.give") => {
                let at = Location { y: p.location.y + 1.0, yaw: 0.0, pitch: 0.0, ..p.location };
                let seated = server::spawn_model(COG, at, ModelPose::along(ModelAxis::Y)).and_then(|id| server::mount(p.id, id).map(|_| id));
                match seated {
                    Ok(cog) => {
                        self.rides.insert(server::schedule(1, 1), Ride { cog, at, pilot: None });
                        server::reply(&format!("§dYou ride a cog (entity {cog}): steer it with the movement keys, jump and sprint"));
                    }
                    Err(e) => server::reply(&format!("§c{e}")),
                }
            }
            // A cog three blocks ahead that the player steers with the same keys while they
            // stand still; the command once more lets them go.
            Some("steer") if p.has_permission("gems.give") => {
                if let Some(ride) = self.rides.values_mut().find(|r| r.pilot == Some(p.id)) {
                    ride.pilot = None;
                    p.hold_still(false);
                    server::reply("§dYou let go of the cog");
                    return Outcome::Allow;
                }
                let (sin, cos) = (p.location.yaw as f64).to_radians().sin_cos();
                let at = Location { yaw: 0.0, pitch: 0.0, ..p.location.offset(-3.0 * sin, 1.0, 3.0 * cos) };
                match server::spawn_model(COG, at, ModelPose::along(ModelAxis::Y)) {
                    Ok(cog) => {
                        p.hold_still(true);
                        self.rides.insert(server::schedule(1, 1), Ride { cog, at, pilot: Some(p.id) });
                        server::reply(&format!("§dYou steer a cog (entity {cog}) from here; /gems steer lets go of it"));
                    }
                    Err(e) => server::reply(&format!("§c{e}")),
                }
            }
            // The plugin's own sound, for everyone near; or silence for the player.
            Some("chime") => server::play_sound(CHIME, p.location, 1.0, 1.0, None),
            Some("hush") => p.stop_sound(CHIME),
            Some("keys") => {
                let Some(k) = server::held_keys(p.id) else { return Outcome::Allow };
                let all = [("forward", k.forward), ("backward", k.backward), ("left", k.left), ("right", k.right), ("jump", k.jump), ("sprint", k.sprint)];
                let held: Vec<&str> = all.iter().filter(|k| k.1).map(|k| k.0).collect();
                server::reply(&format!("§dKeys: {}", if held.is_empty() { "none".to_string() } else { held.join(" ") }));
            }
            // A zombie that stands still three blocks south of the player, wearing the crown.
            Some("crown") if p.has_permission("gems.give") => {
                let zombie = server::spawn_entity("minecraft:zombie", p.location.offset(0.0, 0.0, 3.0), Some("{NoAI:1b}"));
                let crowned = zombie.and_then(|id| server::set_equipment(id, EquipmentSlot::Head, Some(&ItemStack::new(RUBY_CROWN, 1)), Some(0.0)).map(|_| id));
                match crowned {
                    Ok(id) => server::reply(&format!("§dThe king of zombies (entity {id})")),
                    Err(e) => server::reply(&format!("§c{e}")),
                }
            }
            // A ruby knight eight blocks east, who comes to where the player stands.
            Some("knight") if p.has_permission("gems.give") => {
                let knight = server::spawn_entity(RUBY_KNIGHT, p.location.offset(8.0, 0.0, 0.0), None);
                let sent = knight.and_then(|id| server::walk_to(id, p.location.point(), 1.2).map(|there| (id, there)));
                match sent {
                    Ok((id, true)) => server::reply(&format!("§dA ruby knight (entity {id}) is on the way to you")),
                    Ok((id, false)) => server::reply(&format!("§dA ruby knight (entity {id}) comes as near as it can")),
                    Err(e) => server::reply(&format!("§c{e}")),
                }
            }
            // A ruby beetle four blocks east; one that is near already spreads its wings.
            Some("beetle") if p.has_permission("gems.give") => {
                let near = server::entities_near(p.location, 16.0).into_iter().find(|e| e.kind == RUBY_BEETLE);
                let done = match near {
                    Some(beetle) => beetle.play("flutter").map(|_| format!("§dThe ruby beetle (entity {}) spreads its wings", beetle.id)),
                    None => server::spawn_entity(RUBY_BEETLE, p.location.offset(4.0, 0.0, 0.0), None).map(|id| format!("§dA ruby beetle (entity {id})")),
                };
                server::reply(&done.unwrap_or_else(|e| format!("§c{e}")));
            }
            // A clockwork guard four blocks west, who goes with the player and fights for them, or a
            // salute of the one that is near.
            Some("guard") if p.has_permission("gems.give") => {
                let near = server::entities_near(p.location, 16.0).into_iter().find(|e| e.kind == GUARD);
                let done = match near {
                    Some(guard) => guard.play("salute").map(|_| format!("§6The clockwork guard (entity {}) salutes", guard.id)),
                    None => guard(&p).map(|id| format!("§6A clockwork guard (entity {id}). Give it armour!")),
                };
                server::reply(&done.unwrap_or_else(|e| format!("§c{e}")));
            }
            // The nearest knight goes after the nearest other mob, twice as strong.
            Some("duel") if p.has_permission("gems.give") => {
                let near = server::entities_near(p.location, 24.0);
                let far = |e: &Entity| (e.location.x - p.location.x).hypot(e.location.z - p.location.z);
                let nearest = |wanted: &dyn Fn(&str) -> bool| {
                    let of = near.iter().filter(|e| e.health > 0.0 && e.kind != "minecraft:player" && wanted(&e.kind));
                    of.min_by(|a, b| far(a).total_cmp(&far(b)))
                };
                let (Some(knight), Some(foe)) = (nearest(&|kind| kind == RUBY_KNIGHT), nearest(&|kind| kind != RUBY_KNIGHT)) else {
                    server::reply("§cThat takes a ruby knight and another mob near you");
                    return Outcome::Allow;
                };
                let strength = server::attribute(knight.id, "minecraft:attack_damage").unwrap_or(4.0);
                let set = server::set_attribute(knight.id, "minecraft:attack_damage", strength * 2.0)
                    .and_then(|_| server::set_attack_target(knight.id, Some(foe.id)));
                match set {
                    Ok(()) => server::reply(&format!("§dThe knight goes after {} (entity {})", foe.kind, foe.id)),
                    Err(e) => server::reply(&format!("§c{e}")),
                }
            }
            None if p.has_permission("gems.give") => {
                let given = p.give(WAND, 1).and_then(|_| p.give(RUBY, 8)).and_then(|_| p.give(RUBY_ORE, 4)).and_then(|_| p.give(RUBY_BLOCK, 4));
                match given {
                    Ok(()) => server::reply("§dA magic wand, 8 rubies, ruby ore and blocks of ruby. Use the wand!"),
                    Err(e) => server::reply(&format!("§c{e}")),
                }
            }
            None => server::reply("§cYou may not hand out gems (that takes the permission gems.give). Mine redstone ore for rubies."),
            Some(_) => return Outcome::Cancel,
        }
        Outcome::Allow
    }

    /// A ruby beetle that is given a ruby spreads its wings, and carries the ruby from then on. A
    /// clockwork guard puts on the armour it is given, and gives back what it wore there.
    fn on_interact_entity(&mut self, player: Player, entity: Entity, hand: Hand) -> Outcome {
        if entity.kind == GUARD && hand == Hand::MainHand {
            let Some((slot, armour)) = player.held_item.as_ref().and_then(|i| Some((worn_in(&i.id)?, i))) else { return Outcome::Allow };
            let before = server::equipment(entity.id).get(slot as usize).cloned().flatten();
            if entity.set_equipment(slot, Some(armour)).is_ok() {
                server::take_item(player.id, &armour.id, 1);
                let _ = before.map(|i| player.give_stack(&i));
                let _ = entity.play("salute");
            }
            return Outcome::Cancel;
        }
        if entity.kind == RUBY_BEETLE && hand == Hand::MainHand && player.held_item.as_ref().is_some_and(|i| i.id == RUBY) && entity.play("flutter").is_ok() {
            server::take_item(player.id, RUBY, 1);
            let _ = entity.set_equipment(EquipmentSlot::MainHand, Some(&ItemStack::new(RUBY, 1)));
            return Outcome::Cancel;
        }
        Outcome::Allow
    }

    /// Blocks on their way are there: down they go, or back when something is in the way.
    /// (Not this plugin's own, or from before a restart: it does not know where from.)
    fn on_structure_arrive(&mut self, id: i32) -> Outcome {
        if let Some(from) = self.moving.remove(&id) {
            if let Err(e) = server::land_structure(id) {
                server::log(flint_plugin::LogLevel::Info, &format!("back again: {e}"));
                self.moving.insert(id, from);
                let _ = server::move_structure(id, from, Turn::NONE, 40);
            }
        }
        Outcome::Allow
    }

    /// The ruby plate goes down under players who carry a ruby, and nobody else.
    fn on_plate_press(&mut self, _pos: BlockPos, block: String, by: Entity) -> Outcome {
        if block != "gems:ruby_plate" || by.kind == "minecraft:player" && rubies(by.id) > 0 {
            return Outcome::Allow;
        }
        if let Some(player) = server::get_player(by.id).filter(|_| by.kind == "minecraft:player") {
            player.send_action_bar("§dIt gives way to rubies only");
        }
        Outcome::Cancel
    }

    fn on_structure_click(&mut self, player: Player, click: StructureClick) -> Outcome {
        if self.carts.contains(&click.target.pos.structure) {
            player.send_message(&use_cart(&player, &click).map_or_else(|e| format!("§c{e}"), |s| format!("§d{s}")));
        }
        Outcome::Allow
    }

    fn on_complete(&mut self, _sender: CommandSender, _command: String, args: Vec<String>) -> Option<Vec<String>> {
        Some(if args.len() == 1 {
            [
                "count", "cog", "look", "water", "pump", "serve", "take", "ore", "recipe", "note", "bow", "lift", "swing", "cart", "ride", "steer", "keys",
                "crown", "knight", "beetle", "guard", "duel", "chime", "hush",
            ]
            .map(String::from)
            .to_vec()
        } else {
            Vec::new()
        })
    }

    /// Redstone ore holds rubies; a gem cutter takes its cog with it, a drive shaft its rod.
    fn on_block_break(&mut self, player: Player, pos: BlockPos, block: String) -> Outcome {
        if block.starts_with(GEM_CUTTER) {
            if let Some(cog) = cog_of(pos, &block) {
                server::remove_entity(cog);
            }
        }
        if block.starts_with(DRIVE_SHAFT) {
            for rod in server::entities_near(middle(pos), 0.1).into_iter().filter(|e| e.kind == "minecraft:item_display") {
                server::remove_entity(rod.id);
            }
        }
        if player.sneaking && player.held_item.as_ref().is_some_and(|i| i.id == RUBY_AXE) {
            fell(&player, pos, &block);
        }
        if player.game_mode != GameMode::Creative && (block.starts_with("minecraft:redstone_ore") || block.starts_with("minecraft:deepslate_redstone_ore")) {
            let at = Location { dimension: pos.dimension, x: pos.x as f64 + 0.5, y: pos.y as f64 + 0.5, z: pos.z as f64 + 0.5, yaw: 0.0, pitch: 0.0 };
            let _ = server::drop_item(&ItemStack::new(RUBY, 1), at);
        }
        Outcome::Allow
    }

    /// A block of ruby put against another one sparkles where they meet; a gem cutter gets
    /// a cog on its front, a drive shaft a turning rod along it.
    fn on_block_place(&mut self, player: Player, pos: BlockPos, block: String, face: Direction) -> Outcome {
        if block.starts_with(GEM_CUTTER) {
            let (at, pose) = cog_place(pos, &block);
            if let Err(e) = server::spawn_model(COG, at, pose) {
                flint_plugin::warn!("no cog for the gem cutter at {} {} {}: {e}", pos.x, pos.y, pos.z);
            }
        }
        if block.starts_with(DRIVE_SHAFT) {
            // The rod is made standing up, so it turns round its own Y whichever way it lies.
            let rod = server::spawn_model(SHAFT_ROD, middle(pos), ModelPose::along(axis(&block)));
            if let Err(e) = rod.and_then(|rod| server::spin_model(rod, ModelAxis::Y, SHAFT_SPIN)) {
                flint_plugin::warn!("no rod for the drive shaft at {} {} {}: {e}", pos.x, pos.y, pos.z);
            }
        }
        // `face` is the side of the clicked block: that block is one step back.
        if block == RUBY_BLOCK && server::get_block(pos.next(face.opposite())) == RUBY_BLOCK {
            let (x, y, z) = face.step();
            let mid = middle(pos);
            let at = Location { x: mid.x - x as f64 * 0.5, y: mid.y - y as f64 * 0.5, z: mid.z - z as f64 * 0.5, ..mid };
            let _ = server::spawn_particle("minecraft:firework", at, 30, Vec3 { x: 0.5, y: 0.5, z: 0.5 }, 0.1, None);
            player.send_action_bar(if face == Direction::Up { "§dA ruby pillar!" } else { "§dA ruby wall!" });
        }
        Outcome::Allow
    }

    /// A gem cutter that gets a redstone signal digs the block in front of it, or cuts a
    /// ruby out of thin air when there is none, and gives off a signal of its own for a
    /// second.
    fn on_redstone(&mut self, pos: BlockPos, block: String, power: u8, was: u8) -> Outcome {
        if block.starts_with(GEM_CUTTER) && was == 0 && power > 0 {
            let out = in_front(pos, &block);
            let at = Location { y: out.y as f64 + 0.2, ..middle(out) };
            let there = server::get_block(out);
            match server::get_block_info(&there) {
                Some(info) if !info.replaceable => {
                    let dug = self.digging.values().any(|d| d.cutter == pos);
                    if info.hardness >= 0.0 && !dug {
                        // As fast as an iron pickaxe in stone: 5 ticks for each point.
                        let step = BITE as f32 / (info.hardness * 5.0).max(1.0);
                        let dig = Dig { cutter: pos, facing: facing(&block), block: there, progress: 0.0, step };
                        self.digging.insert(server::schedule(BITE, 0), dig);
                    }
                }
                _ => {
                    let _ = server::drop_item(&ItemStack::new(RUBY, 1), at);
                }
            }
            server::play_sound("minecraft:ui.stonecutter.take_result", at, 1.0, 1.0, None);
            if server::set_redstone_output(pos, 15).is_ok() {
                self.cutting.insert(server::schedule(20, 0), pos);
            }
            // Its cog spins while it cuts (round its own axle, which the pose turned to
            // point out of the front).
            if let Some(cog) = cog_of(pos, &block) {
                if server::spin_model(cog, ModelAxis::Y, COG_SPIN).is_ok() {
                    self.spinning.insert(server::schedule(20, 0), cog);
                }
            }
        }
        Outcome::Allow
    }

    /// Whoever strikes the ruby shield burns for it.
    fn on_shield_block(&mut self, _player: Player, shield: ItemStack, _amount: f32, _cause: String, attacker: Option<i32>) -> Outcome {
        if let (true, Some(foe)) = (shield.id == RUBY_SHIELD, attacker) {
            server::set_on_fire(foe, 60);
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, task: u32) -> Outcome {
        if let Some(ride) = self.rides.get_mut(&task) {
            let rider = ride.pilot.or_else(|| server::passengers(ride.cog).first().copied());
            match rider.and_then(server::get_player) {
                Some(p) => ride.steer(&p),
                // Whoever rode it got off, or let go of it.
                None => {
                    server::remove_entity(ride.cog);
                    self.rides.remove(&task);
                    server::cancel_task(task);
                }
            }
        }
        if let Some(pos) = self.cutting.remove(&task) {
            let _ = server::set_redstone_output(pos, 0);
        }
        if let Some(mut dig) = self.digging.remove(&task) {
            if dig.bite() {
                self.digging.insert(server::schedule(BITE, 0), dig);
            }
        }
        if let Some(pos) = self.crushing.remove(&task) {
            self.crushed(pos);
        }
        if let Some(cog) = self.spinning.remove(&task) {
            let _ = server::spin_model(cog, ModelAxis::Y, 0.0);
        }
        Outcome::Allow
    }

    /// Something was put into a gem crusher or taken out of it, or it is back in play with its
    /// chunk: it may have an ore to crush now, or room for rubies.
    fn on_contents_change(&mut self, pos: BlockPos, block: String) -> Outcome {
        if block.starts_with(CRUSHER) {
            self.crush(pos);
        }
        Outcome::Allow
    }

    /// The wand turns a ruby into a burst of speed.
    fn on_interact(&mut self, player: Player, hand: Hand, item: Option<ItemStack>, _block: Option<BlockPos>) -> Outcome {
        if hand == Hand::MainHand && !player.sneaking && server::clicked().is_some_and(turn_wind_rose) {
            return Outcome::Cancel;
        }
        if hand != Hand::MainHand || item.is_none_or(|i| i.id != WAND) {
            return Outcome::Allow;
        }
        // A sneaking player measures with it: where on the block did they click?
        if let Some(click) = server::clicked().filter(|_| player.sneaking) {
            let Vec3 { x, y, z } = click.at;
            player.send_message(&format!("§dThe wand points at the {} side, {x:.2} {y:.2} {z:.2} into the block", click.face.name()));
            return Outcome::Cancel;
        }
        let now = server::current_tick();
        if self.last_use.insert(player.id, now).is_some_and(|last| now < last + 5) {
            return Outcome::Cancel;
        }
        if server::take_item(player.id, RUBY, 1) == 0 {
            player.send_action_bar("§cThe wand needs a ruby");
            return Outcome::Cancel;
        }
        player.add_effect("minecraft:speed", 10, 1);
        player.add_effect("minecraft:jump_boost", 10, 1);
        player.play_sound(CHIME);
        let _ = server::spawn_particle("minecraft:end_rod", player.location, 20, Vec3 { x: 0.4, y: 0.8, z: 0.4 }, 0.02, None);
        player.send_action_bar(&format!("§dRubies left: {}", rubies(player.id)));
        // Nothing else happens with the click (no door opens, nothing is placed).
        Outcome::Cancel
    }

    /// The ruby bow shoots when it is let go.
    fn on_item_release(&mut self, player: Player, item: ItemStack, hand: Hand, ticks: u32, _finished: bool) -> Outcome {
        if item.id != BOW {
            return Outcome::Allow;
        }
        // As a bow: all of its power after a second, and none for a quick tug.
        let drawn = (ticks as f32 / 20.0).min(1.0);
        let power = (drawn * drawn + 2.0 * drawn) / 3.0;
        if power < 0.1 {
            return Outcome::Allow;
        }
        // Power: a quarter more and another for each level, as with the game's own bow.
        let strength = match item.enchantment("minecraft:power") {
            0 => 1.0,
            level => 1.25 + 0.25 * level as f32,
        };
        let mut shot = Shot::new("minecraft:arrow", 3.0 * power).damage(9.0 * power * strength).no_pickup();
        if drawn == 1.0 {
            shot = shot.critical();
        }
        let Ok(arrow) = player.shoot(&shot) else { return Outcome::Allow };
        if drawn == 1.0 {
            let _ = server::set_data(DataHolder::Entity(arrow), "burst", Some("yes"));
        }
        server::play_sound("minecraft:entity.arrow.shoot", player.location, 1.0, 0.8 + power * 0.5, None);
        let _ = server::wear_item(player.id, hand, 1);
        let _ = server::set_item_cooldown(player.id, BOW, 20);
        Outcome::Allow
    }

    /// An arrow from a full draw of the ruby bow bursts into sparks.
    fn on_projectile_hit(&mut self, projectile: Entity, _shooter: Option<i32>, _hit: ProjectileHit) -> Outcome {
        if projectile.data("burst").is_some() {
            let _ = server::spawn_particle("minecraft:crit", projectile.location, 30, Vec3 { x: 0.2, y: 0.2, z: 0.2 }, 0.3, None);
            server::play_sound("minecraft:block.amethyst_block.break", projectile.location, 1.0, 1.2, None);
        }
        Outcome::Allow
    }

    /// The wand digs nothing: it tells what it taps.
    fn on_block_hit(&mut self, player: Player, _pos: BlockPos, block: String, face: Direction) -> Outcome {
        if player.held_item.as_ref().is_none_or(|i| i.id != WAND) {
            return Outcome::Allow;
        }
        let wood = if server::has_tag(TagKind::Block, &block, "minecraft:logs") { ", a log" } else { "" };
        player.send_message(&format!("§dThe wand taps the {} side of {block}{wood}", face.name()));
        Outcome::Cancel
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.last_use.remove(&player.id);
        Outcome::Allow
    }
}

flint_plugin::export!(Gems);
flint_plugin::impact!(1);
