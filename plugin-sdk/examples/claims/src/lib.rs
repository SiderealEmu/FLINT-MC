//! Land that belongs to somebody.
//!
//! - `/claim [radius]`: the square around you is yours, from the bottom of the world to the top.
//! - `/claim show`: where it ends, for you alone. `/claim remove`: it is nobody's again.
//! - `/claim trust <player>` and `/claim untrust <player>`: who else may do things there.
//!
//! Nobody else can change anything in it, whichever way they try: with their hands, with a bow from
//! afar, with water, fire, TNT, a piston or a dispenser from next door. Flint's own tests try every
//! item on every kind of block and creature in such a claim (`plugin_claim_tests.rs`), so this is
//! a good place to start from for a plugin of your own that protects land.

use flint_plugin::prelude::*;
use flint_plugin::{color, storage};

/// How far a claim reaches at most, and without a word about it.
const FAR: i32 = 64;
const USUAL: i32 = 8;
/// Whose players may do things in every claim: operators.
const EVERYWHERE: &str = "claims.everywhere";
/// Those whose work on blocks harms nobody: they open doors, tend fields, lay eggs.
const HARMLESS: [&str; 3] = ["minecraft:villager", "minecraft:bee", "minecraft:turtle"];
/// What kills cattle without anybody's hand in it, in the names of damage.
const HARM: [&str; 4] = ["explosion", "fireball", "skull", "lightning"];

/// Somebody with their UUID and name.
#[derive(Clone, PartialEq)]
struct Who {
    uuid: String,
    name: String,
}

struct Claim {
    dimension: Dimension,
    /// The first and the last column.
    west: i32,
    north: i32,
    east: i32,
    south: i32,
    owner: Who,
    friends: Vec<Who>,
}

impl Claim {
    fn holds(&self, pos: BlockPos) -> bool {
        self.dimension == pos.dimension && (self.west..=self.east).contains(&pos.x) && (self.north..=self.south).contains(&pos.z)
    }
    fn lets(&self, uuid: &str) -> bool {
        self.owner.uuid == uuid || self.friends.iter().any(|f| f.uuid == uuid)
    }
    fn meets(&self, o: &Claim) -> bool {
        self.dimension == o.dimension && self.west <= o.east && o.west <= self.east && self.north <= o.south && o.north <= self.south
    }
    /// One line of the plugin's storage. (A name may have spaces in it, but no tabs.)
    fn line(&self) -> String {
        let mut parts = vec![self.dimension.id()];
        parts.extend([self.west, self.north, self.east, self.south].map(|n| n.to_string()));
        for who in [&self.owner].into_iter().chain(&self.friends) {
            parts.extend([who.uuid.clone(), who.name.clone()]);
        }
        parts.join("\t")
    }
    fn read(line: &str) -> Option<Claim> {
        let parts: Vec<&str> = line.split('\t').collect();
        let n = |i: usize| parts.get(i)?.parse().ok();
        let mut people = parts.get(5..)?.chunks_exact(2).map(|p| Who { uuid: p[0].into(), name: p[1].into() });
        let (west, north, east, south) = (n(1)?, n(2)?, n(3)?, n(4)?);
        Some(Claim { dimension: Dimension::named(parts[0])?, west, north, east, south, owner: people.next()?, friends: people.collect() })
    }
}

#[derive(Default)]
struct Claims {
    all: Vec<Claim>,
    /// Whom a border is shown to, by the timer that ends it.
    shown: Vec<(u32, i32)>,
}

impl Claims {
    fn at(&self, pos: BlockPos) -> Option<&Claim> {
        self.all.iter().find(|c| c.holds(pos))
    }

    /// Whether a player may do something here. If not, they are told whose land it is.
    fn may(&self, player: &Player, pos: BlockPos) -> bool {
        let Some(claim) = self.at(pos).filter(|c| !c.lets(&player.uuid) && !player.has_permission(EVERYWHERE)) else { return true };
        player.send_action_bar(&format!("{}This is {}'s land", color::GOLD, claim.owner.name));
        false
    }

    /// The same for a block that may have another half: a bed across the border, a large chest.
    fn may_both(&self, player: &Player, pos: BlockPos, block: &str) -> bool {
        self.may(player, pos) && server::other_half(pos, block).is_none_or(|o| self.may(player, o))
    }

    /// The same for an entity that may be a player, or have been sent by one. Mobs do as they
    /// like, but for the blocks (`on_block_change`).
    fn may_by(&self, who: Option<i32>, pos: BlockPos) -> bool {
        who.and_then(server::get_player).is_none_or(|p| self.may(&p, pos))
    }

    /// Whether something that happens here may reach there: not into a claim from outside.
    fn reaches(&self, from: BlockPos, to: BlockPos) -> bool {
        self.at(to).is_none_or(|c| self.at(from).is_some_and(|f| f.owner == c.owner))
    }

    /// Whether what comes from there may do something here: a player who may, or a block that is
    /// not across a border. None: nobody knows where it comes from.
    fn may_come(&self, from: &Origin, pos: BlockPos) -> Option<bool> {
        match from.entity.as_ref().and_then(|e| server::get_player(e.id)) {
            Some(player) => Some(self.may(&player, pos)),
            None => from.block.map(|b| self.reaches(b, pos)),
        }
    }

    /// Which changes of blocks to be asked about (`on_block_change`): those on somebody's land, and none of
    /// the many elsewhere, for which the game then does not have to wait.
    fn listen(&self) -> Result<(), String> {
        let on_land = |rule: ChangeRule, c: &Claim| {
            let corner = |x, y, z| BlockPos::in_dimension(c.dimension, x, y, z);
            rule.within(corner(c.west, i32::MIN, c.north), corner(c.east, i32::MAX, c.south))
        };
        let rule = self.all.iter().fold(ChangeRule::any().with_turns(), on_land);
        // (A rule without a place would be about every place.)
        server::hear_changes(if self.all.is_empty() { &[] } else { std::slice::from_ref(&rule) })
    }

    fn save(&self) -> Result<(), String> {
        storage::set("claims", self.all.iter().map(Claim::line).collect::<Vec<_>>().join("\n"))
    }

    /// The claim a player stands in, if it is theirs.
    fn mine(&mut self, p: &Player) -> Result<usize, String> {
        let here = p.block_pos();
        self.all.iter().position(|c| c.holds(here) && c.owner.uuid == p.uuid).ok_or("This is not your land".into())
    }

    fn claim(&mut self, p: &Player, radius: i32) -> Result<String, String> {
        let (at, owner) = (p.block_pos(), Who { uuid: p.uuid.clone(), name: p.name.clone() });
        let (west, north, east, south) = (at.x - radius, at.z - radius, at.x + radius, at.z + radius);
        let new = Claim { dimension: at.dimension, west, north, east, south, owner, friends: Vec::new() };
        if let Some(near) = self.all.iter().find(|c| c.meets(&new)) {
            return Err(format!("Some of this is {}'s already", near.owner.name));
        }
        self.all.push(new);
        self.save()?;
        self.listen()?;
        self.show(p)?;
        Ok(format!("This is your land now, {0} by {0} blocks", 2 * radius + 1))
    }

    /// The border, as light on the ground that nobody else sees.
    fn show(&mut self, p: &Player) -> Result<String, String> {
        let c = self.at(p.block_pos()).ok_or("This is nobody's land")?;
        let edge = (c.west..=c.east).flat_map(|x| [(x, c.north), (x, c.south)]).chain((c.north..=c.south).flat_map(|z| [(c.west, z), (c.east, z)]));
        let ground = edge.map(|(x, z)| BlockPos::in_dimension(c.dimension, x, server::highest_block(c.dimension, x, z).unwrap_or(0), z));
        p.show_blocks(ground, Some("minecraft:glowstone"))?;
        let whose = format!("This is {}'s land", c.owner.name);
        self.shown.push((server::schedule(200, 0), p.id));
        Ok(whose)
    }

    fn trust(&mut self, p: &Player, name: &str, on: bool) -> Result<String, String> {
        let i = self.mine(p)?;
        let friends = &mut self.all[i].friends;
        if !on {
            let known = friends.iter().position(|f| f.name.eq_ignore_ascii_case(name)).ok_or(format!("You do not trust {name}"))?;
            friends.remove(known);
        } else {
            let k = server::get_known_player(name).ok_or(format!("Nobody called {name} has been here"))?;
            let who = Who { uuid: k.uuid, name: k.name };
            if !friends.contains(&who) {
                friends.push(who);
            }
        }
        self.save()?;
        Ok(if on { format!("{name} may do things on this land now") } else { format!("{name} may not do things here any more") })
    }
}

impl Plugin for Claims {
    fn enable() -> Result<Self, String> {
        permission::declare(EVERYWHERE, "Do things on everybody's land", 2)?;
        Command::new("claim")
            .description("Land of your own")
            .form([])
            .form([part::whole("radius", 1..=FAR)])
            .form([part::word("show")])
            .form([part::word("remove")])
            .form([part::word("trust"), part::text("player")])
            .form([part::word("untrust"), part::text("player")])
            .register()?;
        let all = storage::get("claims").unwrap_or_default().lines().filter_map(Claim::read).collect();
        let claims = Claims { all, ..Claims::default() };
        claims.listen()?;
        Ok(claims)
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        let given = Command::given();
        let done = sender.player().ok_or("Only players have land".to_string()).and_then(|p| {
            if given.has("show") {
                self.show(p)
            } else if given.has("remove") {
                self.mine(p).map(|i| self.all.remove(i)).and_then(|_| self.save()).and_then(|()| self.listen()).map(|()| "This is nobody's land again".into())
            } else if let Some(name) = given.text("player") {
                self.trust(p, name, given.has("trust"))
            } else {
                self.claim(p, given.whole("radius").unwrap_or(USUAL))
            }
        });
        match done {
            Ok(done) => server::reply(&format!("{}{done}", color::GREEN)),
            Err(why) => server::refuse(&why),
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, timer: u32) -> Outcome {
        self.shown.retain(|(t, who)| {
            if *t == timer
                && let Some(p) = server::get_player(*who)
            {
                p.show_real_blocks();
            }
            *t != timer
        });
        Outcome::Allow
    }

    // ---------- what players do with their hands ----------

    fn on_block_break(&mut self, player: Player, pos: BlockPos, block: String) -> Outcome {
        Outcome::allow_if(self.may_both(&player, pos, &block))
    }
    fn on_block_hit(&mut self, player: Player, pos: BlockPos, _block: String, _face: Direction) -> Outcome {
        Outcome::allow_if(self.may(&player, pos))
    }
    fn on_block_place(&mut self, player: Player, pos: BlockPos, block: String, _face: Direction) -> Outcome {
        Outcome::allow_if(self.may_both(&player, pos, &block))
    }
    fn on_interact(&mut self, player: Player, _hand: Hand, _item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
        // What is put against a block outside may stand inside: a boat, a painting, fire.
        let next = server::clicked().map(|c| c.pos.next(c.face));
        Outcome::allow_if(block.is_none_or(|b| self.may_both(&player, b, &server::get_block(b))) && next.is_none_or(|n| self.may(&player, n)))
    }
    fn on_interact_entity(&mut self, player: Player, entity: Entity, _hand: Hand) -> Outcome {
        // (Whose dog runs onto the land of somebody else may call it off.)
        Outcome::allow_if(entity.belongs_to(&player) || self.may(&player, entity.location.block()))
    }
    fn on_plate_press(&mut self, pos: BlockPos, _block: String, by: Entity) -> Outcome {
        Outcome::allow_if(self.may_by(Some(by.id), pos))
    }
    fn on_mount(&mut self, rider: Entity, vehicle: Entity) -> Outcome {
        let own = server::get_player(rider.id).is_some_and(|p| vehicle.belongs_to(&p));
        Outcome::allow_if(own || self.may_by(Some(rider.id), vehicle.location.block()))
    }

    // ---------- what they do from afar ----------

    fn on_entity_damage(&mut self, entity: Entity, _amount: f32, cause: String, attacker: Option<i32>) -> DamageOutcome {
        let pos = entity.location.block();
        // (Magic of nobody's: the skull of a wither that is gone, for one.)
        let harm = (cause == "minecraft:magic" || HARM.iter().any(|h| cause.contains(h))) && self.at(pos).is_some();
        if harm || !self.may_by(attacker, pos) { DamageOutcome::Cancel } else { DamageOutcome::Allow }
    }
    fn on_push(&mut self, entity: Entity, _push: Vec3, _blast: Location) -> Outcome {
        // (Players look after themselves.)
        let pos = entity.location.block();
        let stays = entity.kind != "minecraft:player" && self.at(pos).is_some();
        Outcome::allow_if(!stays || self.may_come(&server::get_origin(), pos).unwrap_or(false))
    }
    fn on_projectile_hit(&mut self, _projectile: Entity, shooter: Option<i32>, hit: ProjectileHit) -> Outcome {
        let pos = match hit {
            ProjectileHit::Block(pos) => pos,
            ProjectileHit::Entity(e) => e.location.block(),
        };
        Outcome::allow_if(self.may_by(shooter, pos))
    }

    // ---------- what the world does ----------

    fn on_block_change(&mut self, pos: BlockPos, old: String, new: String, cause: BlockCause) -> Outcome {
        if self.at(pos).is_none() {
            return Outcome::Allow;
        }
        if cause == BlockCause::Explosion {
            return Outcome::Cancel;
        }
        let from = server::get_origin();
        // Fire does not get about, not even from one block of the claim to the next.
        let burns = |b: &str| b.starts_with("minecraft:fire") || b.starts_with("minecraft:lava");
        if new.starts_with("minecraft:fire") && !burns(&old) && from.block.is_some_and(|b| burns(&server::get_block(b))) {
            return Outcome::Cancel;
        }
        // Water stays on its side of the border, and so does whatever else spreads: from a block that
        // is outside nothing comes in. Nor may a stranger jump on the crops or use bone meal.
        Outcome::allow_if(self.may_come(&from, pos).unwrap_or_else(|| {
            // Sand that lands where it fell from, but not what somebody shoots over the border, and no
            // endermen, ravagers, silverfish.
            let straight = |at: &Location| at.x.rem_euclid(1.0) == 0.5 && at.z.rem_euclid(1.0) == 0.5;
            let harmless = |e: &Entity| HARMLESS.contains(&e.kind.as_str()) || e.kind == "minecraft:falling_block" && straight(&e.location);
            cause != BlockCause::Entity || from.entity.is_some_and(|e| harmless(&e))
        }))
    }
    fn on_lightning(&mut self, at: Location, _cause: BoltCause, by: Option<Entity>) -> Outcome {
        // A storm turns villagers to witches and pigs to worse. What a rod draws is as somebody wants it.
        let pos = at.block();
        let rod = [pos, pos.offset(0, -1, 0)].iter().any(|b| server::get_block(*b).contains("lightning_rod"));
        Outcome::allow_if(match by {
            Some(by) => self.may_by(Some(by.id), pos),
            None => rod || self.at(pos).is_none(),
        })
    }
    fn on_portal_open(&mut self, _way: PortalWay, blocks: Vec<BlockPos>) -> Outcome {
        let from = server::get_origin();
        Outcome::allow_if(blocks.iter().all(|b| self.at(*b).is_none() || self.may_come(&from, *b).unwrap_or(false)))
    }
    fn on_piston(&mut self, pos: BlockPos, direction: Direction, extending: bool, blocks: Vec<BlockPos>) -> Outcome {
        let to = if extending { direction } else { direction.opposite() };
        // (Its own head comes out as well, also when there is nothing to push.)
        Outcome::allow_if(self.reaches(pos, pos.next(direction)) && blocks.iter().all(|b| self.reaches(pos, *b) && self.reaches(pos, b.next(to))))
    }
    fn on_dispense(&mut self, pos: BlockPos, _item: ItemStack) -> Outcome {
        let block = server::get_block(pos);
        let front = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East]
            .into_iter()
            .find(|d| block.contains(&format!("facing={}", d.name())));
        Outcome::allow_if(front.is_none_or(|f| self.reaches(pos, pos.next(f))))
    }
    fn on_hopper_move(&mut self, from: DataHolder, to: DataHolder, _item: ItemStack) -> Outcome {
        let place = |h: DataHolder| match h {
            DataHolder::Block(pos) => Some(pos),
            DataHolder::Entity(id) => server::get_entity(id).map(|e| e.location.block()),
            DataHolder::Structure(_) => None,
        };
        Outcome::allow_if(place(from).zip(place(to)).is_none_or(|(a, b)| self.reaches(a, b) && self.reaches(b, a)))
    }
    fn on_tree_grow(&mut self, _player: Option<Player>, pos: BlockPos, _block: String, blocks: Vec<BlockPos>) -> Outcome {
        Outcome::allow_if(blocks.iter().all(|b| self.reaches(pos, *b)))
    }
}

flint_plugin::export!(Claims);
