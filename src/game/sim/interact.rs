//! Right-clicks a block answers itself (vanilla `BlockBehaviour.useItemOn` and
//! `useWithoutItem`) for the blocks of this area: signs and hanging signs (signs.rs), cake
//! and candle cake (cake.rs), composters (composter.rs), flower pots (flower_pot.rs),
//! jukeboxes (jukebox.rs), decorated pots (pot.rs), chiseled bookshelves (bookshelf.rs),
//! shelves (shelf.rs) and lecterns (lectern.rs). Requests about books (books.rs) come in
//! here too, suspicious sand and gravel (brush.rs) show what they hide through here, and
//! conduits (conduit.rs) their target.
//! One table lookup by block tells whether a block has such a behaviour, so the common
//! click (placing a block against stone) costs an array read here.

use super::update::P;
use super::*;
use crate::game::blockfx::{Act, Fx};
use crate::game::container::BlockInv;
use std::sync::OnceLock;

/// What a block makes of a right-click.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Use {
    /// The block took the click with what is in the hand (vanilla `useItemOn` with `SUCCESS`
    /// or `CONSUME`): nothing else happens.
    Done,
    /// The block took the click, whatever the hand holds (vanilla `useWithoutItem`).
    Bare,
    /// The block passes (vanilla `PASS`): the held item is used on it.
    Pass,
}

/// Blocks with an interaction of their own, by vanilla block class.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ib {
    None,
    StandingSign,
    WallSign,
    CeilingHangingSign,
    WallHangingSign,
    Cake,
    CandleCake,
    Composter,
    FlowerPot,
    Jukebox,
    Pot,
    Bookshelf,
    Shelf,
    Lectern,
    /// Test blocks (commands/gametest.rs).
    Test,
    /// Suspicious sand and gravel (brush.rs).
    Brushable,
    /// Conduits (conduit.rs).
    Conduit,
    /// Creaking hearts (creaking_heart.rs).
    CreakingHeart,
    // item_use.rs
    Cauldron,
    /// Beehives and bee nests (hives.rs).
    Hive,
    Pumpkin,
    Light,
    Sponge,
    WetSponge,
    // ice.rs
    FrostedIce,
    BrittleIce,
    /// Copper golem statues (copper_golem.rs).
    GolemStatue,
    // coral.rs
    CoralBlock,
    /// Coral, coral fans on floors and on walls.
    Coral,
    SnifferEgg,
    // block_touch.rs
    DragonEgg,
    MossCarpet,
    DriedGhast,
    MovingPiston,
    /// Mob heads, on floors and walls.
    Skull,
    Banner,
    Campfire,
    /// Chests of all kinds and barrels, which count who looks into them.
    Chest,
    /// Potent sulfur (springs.rs).
    Spring,
    Beacon,
}

impl Ib {
    /// Blocks whose items are a live inventory that leaves with the block (a jukebox looks
    /// after its own disc).
    #[inline]
    pub(super) fn stores(self) -> bool {
        matches!(self, Ib::Pot | Ib::Bookshelf | Ib::Shelf | Ib::Lectern)
    }

    #[inline]
    pub(super) fn is_sign(self) -> bool {
        matches!(self, Ib::StandingSign | Ib::WallSign | Ib::CeilingHangingSign | Ib::WallHangingSign)
    }
}

fn table() -> &'static [Ib] {
    static T: OnceLock<Vec<Ib>> = OnceLock::new();
    T.get_or_init(|| {
        let r = registry();
        (0..r.blocks.len())
            .map(|i| match block_extra(i as u16).class {
                "StandingSignBlock" => Ib::StandingSign,
                "WallSignBlock" => Ib::WallSign,
                "CeilingHangingSignBlock" => Ib::CeilingHangingSign,
                "WallHangingSignBlock" => Ib::WallHangingSign,
                "CakeBlock" => Ib::Cake,
                "CandleCakeBlock" => Ib::CandleCake,
                "ComposterBlock" => Ib::Composter,
                "FlowerPotBlock" => Ib::FlowerPot,
                "JukeboxBlock" => Ib::Jukebox,
                "DecoratedPotBlock" => Ib::Pot,
                "ChiseledBookShelfBlock" => Ib::Bookshelf,
                "ShelfBlock" => Ib::Shelf,
                "LecternBlock" => Ib::Lectern,
                "TestBlock" => Ib::Test,
                "BrushableBlock" => Ib::Brushable,
                "ConduitBlock" => Ib::Conduit,
                "CreakingHeartBlock" => Ib::CreakingHeart,
                "CauldronBlock" | "LayeredCauldronBlock" | "LavaCauldronBlock" => Ib::Cauldron,
                "BeehiveBlock" => Ib::Hive,
                "PumpkinBlock" => Ib::Pumpkin,
                "LightBlock" => Ib::Light,
                "SpongeBlock" => Ib::Sponge,
                "WetSpongeBlock" => Ib::WetSponge,
                "FrostedIceBlock" => Ib::FrostedIce,
                "BrittleIceBlock" => Ib::BrittleIce,
                "CopperGolemStatueBlock" | "WeatheringCopperGolemStatueBlock" => Ib::GolemStatue,
                "CoralBlock" => Ib::CoralBlock,
                "CoralPlantBlock" | "CoralFanBlock" | "CoralWallFanBlock" => Ib::Coral,
                "SnifferEggBlock" => Ib::SnifferEgg,
                "DragonEggBlock" => Ib::DragonEgg,
                "MossyCarpetBlock" => Ib::MossCarpet,
                "DriedGhastBlock" => Ib::DriedGhast,
                "MovingPistonBlock" => Ib::MovingPiston,
                "PistonHeadBlock" => Ib::None,
                c if c.ends_with("SkullBlock") || c.ends_with("HeadBlock") => Ib::Skull,
                "BannerBlock" | "WallBannerBlock" => Ib::Banner,
                "CampfireBlock" => Ib::Campfire,
                "ChestBlock" | "TrappedChestBlock" | "EnderChestBlock" | "BarrelBlock" | "CopperChestBlock" | "WeatheringCopperChestBlock" => Ib::Chest,
                "PotentSulfurBlock" => Ib::Spring,
                "BeaconBlock" => Ib::Beacon,
                _ => Ib::None,
            })
            .collect()
    })
}

/// The interaction a state's block has.
#[inline]
pub(super) fn ib(state: u16) -> Ib {
    table()[registry().block_index(state) as usize]
}

/// Whether a block is a conduit (its block entity ticks in conduit.rs).
#[inline]
pub(super) fn is_conduit(state: u16) -> bool {
    ib(state) == Ib::Conduit
}

/// Vanilla `SelectableSlotContainer.getHitSlot`: the slot of a front made of `rows` by
/// `cols` slots that a click at `cursor` (inside the block) on `face` points at. Only the
/// front (the side the block faces) has slots.
pub(super) fn hit_slot(state: u16, face: u8, cursor: [f32; 3], rows: i32, cols: i32) -> Option<usize> {
    if kind::get_dir(state, "facing") != Some(face) {
        return None;
    }
    let [cx, cy, cz] = cursor.map(|c| c as f64);
    let (x, y) = match face {
        2 => ((1.0 - cx) as f32, cy as f32),
        3 => (cx as f32, cy as f32),
        4 => (cz as f32, cy as f32),
        5 => ((1.0 - cz) as f32, cy as f32),
        _ => return None,
    };
    let section = |v: f32, n: i32| ((v * 16.0 / (16.0 / n as f32)).floor() as i64).clamp(0, n as i64 - 1) as i32;
    let row = section(1.0 - y, rows);
    let col = section(x, cols);
    Some((col + row * cols) as usize)
}

/// What these features keep between ticks, for one dimension (it lives in the `Level`).
#[derive(Default)]
pub(super) struct State {
    /// Signs being edited: who may send their text (vanilla `playerWhoMayEdit`), and the
    /// side their editor opened on (true: the front). Only looked up by position.
    pub sign_editors: HashMap<P, (i32, bool)>,
    /// The pot that wobbled last: where, Bedrock's animation and the tick. The block sent
    /// again to the player who clicked it carries the wobble (pot.rs).
    pub pot_wobble: Option<(P, i8, u64)>,
    /// Java lectern screens that are open: the reader, the window and the lectern
    /// (lectern.rs). A handful at most; only ever searched by player or by position.
    pub lectern_viewers: Vec<(i32, u8, P)>,
    /// Suspicious blocks being brushed (brush.rs). Only looked up by position.
    pub brushed: HashMap<P, super::brush::Brushed>,
    /// Bedrock players and the tick of their last brushing sound. A handful at most.
    pub brush_sound_of: Vec<(i32, u64)>,
    /// Chests a copper golem holds open: the golem and the chest (copper_golem.rs). A few
    /// at most, in the order they were opened.
    pub golem_lids: Vec<(i32, P)>,
    /// Conduits that were checked (conduit.rs). Only looked up by position.
    pub conduits: HashMap<P, super::conduit::Conduit>,
    /// Creaking hearts in range, and those of creakings in range (creaking_heart.rs). Only
    /// looked up by position.
    pub hearts: HashMap<P, super::creaking_heart::Heart>,
    /// Springs that wait or erupt (springs.rs). Only looked up by position.
    pub springs: HashMap<P, super::springs::Spring>,
}

impl State {
    /// What is on land that others have now, and what players do who are there, goes to them.
    pub(super) fn hand_over(&mut self, deal: &Deal, to: &mut Levels) {
        deal.map(&mut self.sign_editors, to, |l| &mut l.bx.sign_editors);
        deal.ids(&mut self.lectern_viewers, |v| v.0, to, |l| &mut l.bx.lectern_viewers);
        deal.map(&mut self.brushed, to, |l| &mut l.bx.brushed);
        deal.ids(&mut self.brush_sound_of, |v| v.0, to, |l| &mut l.bx.brush_sound_of);
        deal.ids(&mut self.golem_lids, |v| v.0, to, |l| &mut l.bx.golem_lids);
        deal.map(&mut self.conduits, to, |l| &mut l.bx.conduits);
        deal.map(&mut self.hearts, to, |l| &mut l.bx.hearts);
        deal.map(&mut self.springs, to, |l| &mut l.bx.springs);
        if let Some(a) = self.pot_wobble.and_then(|w| deal.at(w.0)) {
            to[a].as_mut().expect("it is here").bx.pot_wobble = self.pot_wobble.take();
        }
    }
}

impl Sim {
    /// A right-click on `state` at `pos` with the stack in `slot` (vanilla `useItemOn`,
    /// then `useWithoutItem` for the main hand).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn block_use(&mut self, id: i32, hand: u8, slot: usize, pos: P, state: u16, face: u8, cursor: [f32; 3]) -> Use {
        match ib(state) {
            Ib::None | Ib::Test => Use::Pass,
            k @ (Ib::StandingSign | Ib::WallSign | Ib::CeilingHangingSign | Ib::WallHangingSign) => self.sign_use(id, hand, slot, pos, state, k, face),
            Ib::Cake => self.cake_use(id, hand, slot, pos, state),
            Ib::CandleCake => self.candle_cake_use(id, hand, slot, pos, state, cursor),
            Ib::Composter => self.composter_use(id, hand, slot, pos, state),
            Ib::FlowerPot => self.flower_pot_use(id, hand, slot, pos, state),
            Ib::Jukebox => self.jukebox_use(id, hand, slot, pos, state),
            Ib::Pot => self.pot_use(id, hand, slot, pos, state),
            Ib::Bookshelf => self.bookshelf_use(id, hand, slot, pos, state, face, cursor),
            Ib::Shelf => self.shelf_use(id, hand, slot, pos, state, face, cursor),
            Ib::Lectern => self.lectern_use(id, hand, slot, pos, state),
            // A suspicious block has no click of its own: the brush does the work.
            Ib::Brushable | Ib::Conduit | Ib::CreakingHeart | Ib::Sponge | Ib::WetSponge | Ib::FrostedIce | Ib::BrittleIce | Ib::CoralBlock | Ib::Coral | Ib::SnifferEgg | Ib::Spring | Ib::Beacon | Ib::MossCarpet | Ib::DriedGhast | Ib::Skull | Ib::Banner | Ib::Campfire | Ib::Chest => Use::Pass,
            Ib::Cauldron => self.cauldron_use(id, slot, pos, state),
            // One left behind without its block entity goes at a touch.
            Ib::MovingPiston if hand == 0 && self.world.block_entity(pos[0], pos[1], pos[2]).is_none() => {
                self.remove_block(pos, false);
                Use::Bare
            }
            Ib::MovingPiston => Use::Pass,
            Ib::DragonEgg | Ib::Light if hand != 0 => Use::Pass,
            Ib::DragonEgg => self.dragon_egg_use(id, pos, state),
            Ib::Hive => self.hive_use(id, slot, pos, state),
            Ib::Pumpkin => self.pumpkin_use(id, slot, pos, state, face),
            Ib::Light => self.light_use(id, pos, state),
            Ib::GolemStatue => self.statue_use(id, slot, pos, state),
        }
    }

    /// A player starts digging a block (vanilla `attack`), for the blocks of this area.
    #[inline]
    pub(super) fn block_attack(&mut self, id: i32, pos: P, state: u16) {
        match ib(state) {
            Ib::Lectern => self.lectern_attack(id, pos, state),
            // (Creative players break it at once.)
            Ib::DragonEgg if self.players.get(&id).is_some_and(|p| p.gamemode != 1) => self.dragon_egg_teleport(pos, state),
            _ => {}
        }
    }

    /// A scheduled tick of a block of these features; false for every other block.
    #[inline]
    pub(super) fn block_tick(&mut self, state: u16, pos: P) -> bool {
        match ib(state) {
            Ib::Chest => {
                self.lid_tick(pos, state);
                true
            }
            Ib::Composter => {
                self.composter_tick(state, pos);
                true
            }
            Ib::FrostedIce => {
                self.frosted_ice_tick(state, pos);
                true
            }
            Ib::CreakingHeart => {
                self.creaking_heart_updated(pos, state);
                true
            }
            Ib::CoralBlock | Ib::Coral => {
                self.coral_tick(state, pos);
                true
            }
            Ib::SnifferEgg => {
                self.sniffer_egg_tick(state, pos);
                true
            }
            // Only the pause between two steps.
            Ib::BrittleIce => true,
            _ => false,
        }
    }

    /// What a neighbour's change does to these blocks (`updateShape`, once the common part
    /// left the block standing).
    #[inline]
    pub(super) fn block_shape(&mut self, state: u16, pos: P) -> u16 {
        match ib(state) {
            Ib::CoralBlock | Ib::Coral => {
                self.coral_dries(state, pos);
                state
            }
            Ib::Spring => self.spring_update_shape(state, pos),
            _ => state,
        }
    }

    /// A block of these features was put into the world (vanilla `onPlace`).
    #[inline]
    pub(super) fn block_on_place(&mut self, state: u16, pos: P, old: u16) {
        match ib(state) {
            Ib::Composter => self.composter_on_place(state, pos),
            Ib::Sponge if kind::block(old) != kind::block(state) => self.sponge_absorb(pos),
            Ib::WetSponge => self.wet_sponge_placed(pos),
            Ib::FrostedIce => self.frosted_ice_on_place(state, pos),
            Ib::Coral => self.coral_dries(state, pos),
            Ib::SnifferEgg => self.sniffer_egg_on_place(state, pos),
            Ib::Spring => self.spring_on_place(state, pos),
            _ => {}
        }
    }

    /// A request from a client of these features.
    pub(super) fn block_act(&mut self, id: i32, act: Act) {
        match act {
            Act::SignText { pos, front, lines } => self.sign_update(id, pos, front, lines),
            Act::BedrockSign { pos, front, back } => self.sign_update_bedrock(id, pos, &front, &back),
            Act::EditBook { slot, pages, title } => self.book_edit(id, slot, pages, title),
            Act::BedrockBook { slot, edit } => self.book_edit_bedrock(id, slot, edit),
            Act::LecternPage { pos, page } => self.lectern_page_bedrock(id, pos, page),
            Act::BundleSelect { slot, index } => self.bundle_select(id, slot, index),
        }
    }

    /// A block was placed by a player (vanilla `setPlacedBy`).
    pub(super) fn block_placed_by(&mut self, id: i32, pos: P, stack: &ItemStack) {
        let state = self.bs(pos);
        match ib(state) {
            Ib::Jukebox => self.jukebox_placed(pos, stack),
            Ib::Pot => self.pot_placed(pos, stack),
            Ib::Bookshelf | Ib::Shelf => self.storage_placed(pos, stack),
            Ib::Lectern => self.lectern_placed(pos, stack),
            Ib::CoralBlock => self.coral_block_placed(pos),
            Ib::MossCarpet => self.moss_carpet_placed(pos),
            Ib::DriedGhast => {
                let wet = kind::get_bool(state, "waterlogged");
                self.play(pos, if wet { "block.dried_ghast.place_in_water" } else { "block.dried_ghast.place" }, "", 1.0, 1.0);
            }
            k if k.is_sign() => self.sign_placed(id, pos, stack),
            _ => {}
        }
    }

    // ---------- blocks that keep items (pots, bookshelves, shelves) ----------

    /// The live inventory of a pot, bookshelf or shelf, read from its block entity on first
    /// use (a pot with a loot table rolls it). It is let go again like a chest a hopper
    /// touched.
    pub(super) fn stored(&mut self, pos: P) -> Option<&mut BlockInv> {
        if !self.containers.contains_key(&pos) {
            if !ib(self.bs(pos)).stores() {
                return None;
            }
            self.load_container(pos);
        }
        self.unpack_loot(pos, None);
        self.hopper_used.insert(pos, self.tick);
        self.containers.get_mut(&pos)
    }

    /// Vanilla `setChanged` for these blocks: the change is written to the world at once
    /// (so every other reader of the block entity sees it) and comparators look again.
    pub(super) fn stored_changed(&mut self, pos: P) {
        if let Some(c) = self.containers.get_mut(&pos) {
            c.version = c.version.wrapping_add(1);
        }
        self.store_container(pos, false);
        self.contents_changed(pos);
    }

    /// A bookshelf or shelf placed from an item that carries its contents (the `container`
    /// component, `applyImplicitComponents`). As in vanilla a bookshelf's state is not
    /// touched: it shows the books its item's block state says.
    fn storage_placed(&mut self, pos: P, stack: &ItemStack) {
        let Some(c) = stack.component("container") else { return };
        let Some(inv) = self.stored(pos) else { return };
        let n = inv.items.len();
        inv.items = crate::game::container::items_from_component(Some(c), n);
        self.stored_changed(pos);
    }

    /// A block is about to be removed with its side effects (`removeBlock`, `destroyBlock`):
    /// what it keeps must be at hand to spill, also when nobody had touched it for a while.
    #[inline]
    pub(super) fn block_leaving(&mut self, state: u16, pos: P) {
        match ib(state) {
            Ib::Jukebox => self.jukebox_leaving(state, pos),
            k if k.stores() => {
                self.stored(pos);
            }
            _ => {}
        }
    }

    /// A block of these features was replaced by another block (from `set_block`: the new
    /// block is in the world already). Vanilla `preRemoveSideEffects` spills what the block
    /// kept unless the change skips such effects, then comparators look again
    /// (`Containers.updateNeighboursAfterDestroy`).
    #[inline]
    pub(super) fn block_replaced(&mut self, pos: P, old: u16, new: u16, flags: u32) {
        let k = ib(old);
        if k == Ib::Jukebox {
            self.jukebox_replaced(pos, old, new, flags);
        } else if k == Ib::Lectern {
            if kind::block(old) != kind::block(new) {
                self.lectern_replaced(pos, old, flags);
            }
        } else if k == Ib::Brushable {
            if kind::block(old) != kind::block(new) {
                self.brush_replaced(pos);
            }
        } else if k == Ib::Conduit {
            if kind::block(old) != kind::block(new) {
                self.conduit_replaced(pos);
            }
        } else if k == Ib::CreakingHeart {
            if kind::block(old) != kind::block(new) {
                self.creaking_heart_replaced(pos, old);
            }
        } else if k == Ib::Spring {
            if kind::block(old) != kind::block(new) {
                self.spring_replaced(pos);
            }
        } else if k == Ib::Beacon {
            // `BeaconBlockEntity.setRemoved`, lit or not.
            if kind::block(old) != kind::block(new) {
                self.broadcast_near(pos_f(pos), 16.0, beacon::sound(pos, beacon::DEACTIVATE));
            }
        } else if k == Ib::Test {
            if kind::block(old) != kind::block(new) {
                self.test_block_gone(pos);
            }
        } else if k.is_sign() {
            // Whoever wrote on the old sign does not write on one that comes in its place.
            if kind::block(old) != kind::block(new) {
                self.bx.sign_editors.remove(&pos);
            }
        } else if k.stores() && kind::block(old) != kind::block(new) {
            if let Some(c) = self.containers.remove(&pos) {
                if flags & super::update::fl::SKIP_BE_SIDE_EFFECTS == 0 {
                    self.drop_contents(pos, c.items);
                }
            }
            self.hopper_used.remove(&pos);
            if k != Ib::Shelf {
                self.update_neighbour_for_output_signal(pos, kind::block(old));
            }
        }
    }

    /// Give a player a stack, or drop it at their feet when it does not fit (vanilla
    /// `Inventory.add`, then `Player.drop`; `own`: see `lets_go`).
    pub(super) fn give_or_drop(&mut self, id: i32, stack: ItemStack, own: bool) {
        if stack.is_empty() {
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let left = p.add_item(stack);
        if !left.is_empty() {
            self.lets_go(id, left, own);
        }
    }

    /// Vanilla `BlockItem.updateCustomBlockEntityTag`: block entity data on the item of a
    /// command block, lectern, sign or spawner only counts for operators in creative
    /// (`canUseGameMasterBlocks`), so nobody else can place a sign that runs commands.
    pub(super) fn placed_item_data(&self, id: i32, pos: P, mut stack: ItemStack) -> ItemStack {
        if stack.component("block_entity_data").is_some() {
            let name = registry().block_of(self.bs(pos)).name;
            let op_only = matches!(crate::data::block_entities::of_block(name), Some("command_block" | "lectern" | "sign" | "hanging_sign" | "mob_spawner" | "trial_spawner"));
            let game_master = self.players.get(&id).is_some_and(|p| p.gamemode == 1) && self.level_of(id) >= 2;
            if op_only && !game_master {
                stack.remove_component("block_entity_data");
            }
        }
        stack
    }

    /// A block is being sent to clients: the block entity that goes out after it, for the
    /// blocks of this area (an array read for every other block).
    #[inline]
    pub(super) fn block_entity_event(&self, pos: P, state: u16) -> Option<Event> {
        match ib(state) {
            Ib::None => None,
            k if k.is_sign() => self.sign_block_event(pos, state),
            // A pot shows its sherds and a shelf its items from the block entity.
            k @ (Ib::Pot | Ib::Shelf) => {
                let be = self.world.block_entity(pos[0], pos[1], pos[2])?;
                Some(Event::BlockEntityData { x: pos[0], y: pos[1], z: pos[2], state, ty: if k == Ib::Pot { "decorated_pot" } else { "shelf" }, data: Arc::new(be) })
            }
            // A suspicious block shows its find, pushed out of the face it is brushed from.
            Ib::Brushable => Some(Event::BlockEntityData { x: pos[0], y: pos[1], z: pos[2], state, ty: "brushable_block", data: Arc::new(self.brush_shown(pos)) }),
            // A conduit names the mob it hunts.
            Ib::Conduit => Some(Event::BlockEntityData { x: pos[0], y: pos[1], z: pos[2], state, ty: "conduit", data: Arc::new(self.conduit_shown(pos)) }),
            _ => None,
        }
    }

    /// A block is being sent again to one player: what Bedrock needs after it.
    #[inline]
    pub(super) fn block_resent_event(&self, pos: P, state: u16) -> Option<Event> {
        match ib(state) {
            Ib::Lectern => return self.lectern_actor_event(pos, state),
            Ib::Jukebox => return self.jukebox_actor_event(pos, state),
            // Mojang's Bedrock server sends a tapped conduit again without its block actor.
            Ib::Conduit => return None,
            _ => {}
        }
        match self.block_entity_event(pos, state)? {
            Event::BlockEntityData { mut data, .. } => {
                if let Some((_, animation, _)) = self.bx.pot_wobble.filter(|w| w.0 == pos && w.2 == self.tick) {
                    // The pot's block actor arriving after its wobble must not stop it.
                    let mut wobbling = (*data).clone();
                    wobbling.insert("animation", crate::nbt::Tag::Byte(animation));
                    data = Arc::new(wobbling);
                }
                Some(Event::Fx(Fx::BlockActor { pos, state, data }))
            }
            _ => None,
        }
    }

    /// A block change just went out to everyone.
    #[inline]
    pub(super) fn block_sent(&mut self, pos: P, state: u16) {
        let ev = if ib(state) == Ib::Lectern { self.lectern_actor_event(pos, state) } else { self.block_entity_event(pos, state) };
        if let Some(ev) = ev {
            self.broadcast(ev);
        } else if let k @ (Ib::Campfire | Ib::Shelf | Ib::Pot | Ib::Skull | Ib::Banner) = ib(state) {
            // It may stand where another of its kind stood: a Java client keeps what it knew of
            // that one until it is told, be there nothing to tell.
            let ty = match k {
                Ib::Campfire => "campfire",
                Ib::Shelf => "shelf",
                Ib::Pot => "decorated_pot",
                Ib::Skull => "skull",
                _ => "banner",
            };
            let data = Arc::new(self.world.block_entity(pos[0], pos[1], pos[2]).unwrap_or_default());
            let ev = Arc::new(Event::BlockEntityData { x: pos[0], y: pos[1], z: pos[2], state, ty, data });
            self.players.overhear(&ev);
            for p in self.players.values().filter(|p| p.snap.edition == Edition::Java) {
                let _ = p.tx.send(ev.clone());
            }
        }
    }

    /// A player left: nothing of theirs stays behind.
    pub(super) fn block_player_left(&mut self, id: i32) {
        if !self.bx.sign_editors.is_empty() {
            self.bx.sign_editors.retain(|_, e| e.0 != id);
        }
        self.lectern_closed(id);
        self.brush_player_left(id);
    }

    /// Take one item off the stack in `slot` unless the player is in creative (vanilla
    /// `ItemStack.consume`).
    pub(super) fn consume_one(&mut self, id: i32, slot: usize) {
        if let Some(p) = self.players.get_mut(&id) {
            if p.gamemode != 1 {
                let mut s = p.inv.slots[slot].clone();
                s.shrink(1);
                p.inv.set(slot, s);
            }
        }
    }

    /// A sound at a block: Java's sound event and Bedrock's resource pack sound name.
    pub(super) fn play_named(&self, p: P, java: &'static str, bedrock: &'static str, volume: f32, pitch: f32) {
        let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        let range = 16.0 * volume.max(1.0) as f64;
        self.broadcast_near(at, range, Event::Sound { java, bedrock: "", pos: at, volume, pitch });
        if !bedrock.is_empty() {
            self.broadcast_near(at, range, Event::Fx(Fx::BedrockSound { name: bedrock, pos: at, volume, pitch }));
        }
    }
}
