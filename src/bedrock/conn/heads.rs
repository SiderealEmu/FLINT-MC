//! Which heads with a skin of their own this client is shown (`bedrock::heads`): the nearest ones.

use super::*;
use crate::bedrock::heads::{self, FAR, MOST};
use crate::bedrock::mannequin;
use crate::bedrock::mobs;
use crate::game::mob::decor::mannequin::read_profile;
use crate::nbt::Tag;

/// The stand-ins' numbers: far from those of the world's entities and what goes with them.
const FIRST: i32 = 0x7000_0000;
/// So many of the client's turns pass at least between two looks, and until the next one if some
/// block's data changed anywhere.
const PAUSE: u8 = 4;
const CALM: u8 = 20;
/// How far the player walks until it is worth another look.
const STEP: f64 = 2.0;
/// Skins sent in one turn.
const AT_ONCE: usize = 8;
/// How long after its skin a stand-in is seen (Geyser's delay: before, it is a whole player).
const UNTIL_SEEN: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(super) struct Heads {
    shown: HashMap<[i32; 3], Head>,
    /// Where the player was at the last look, and what `World::block_entity_epoch` said.
    looked: Option<([f64; 3], u32)>,
    turns: u8,
    /// Something came or went where a head may be.
    pub(super) changed: bool,
    next: i32,
    due: Vec<(Instant, i32, Step)>,
    found: Option<(mpsc::UnboundedSender<Found>, mpsc::UnboundedReceiver<Found>)>,
}

type Found = (i32, Option<SkinData>);

struct Head {
    id: i32,
    state: u16,
    profile: Arc<Tag>,
    /// The client has a body for it.
    there: bool,
}

enum Step {
    Skin(Uuid, SkinData),
    Seen,
}

impl Heads {
    /// The bodies the client has.
    pub(super) fn actors(&self) -> impl Iterator<Item = i64> + '_ {
        self.shown.values().filter(|h| h.there).map(|h| h.id as i64)
    }

    /// The client has forgotten them all, or is about to.
    pub(super) fn clear(&mut self) {
        let next = self.next;
        *self = Heads { next, ..Default::default() };
    }

    /// Whether it is time to look which ones are near.
    fn is_time(&mut self, pos: [f64; 3], epoch: u32) -> bool {
        self.turns = self.turns.saturating_add(1);
        let walked = self.looked.is_none_or(|(at, _)| (0..3).any(|i| (at[i] - pos[i]).abs() >= STEP));
        let news = self.turns >= CALM && self.looked.is_some_and(|(_, had)| had != epoch);
        let time = news || self.turns >= PAUSE && (walked || self.changed);
        if time {
            (self.looked, self.turns, self.changed) = (Some((pos, epoch)), 0, false);
        }
        time
    }
}

impl Conn {
    /// Once in each turn of the client.
    pub(super) fn heads_turn(&mut self) {
        if self.heads.is_time([self.pos.x, self.pos.y, self.pos.z], self.world.block_entity_epoch()) {
            self.look_for_heads();
        }
        while let Some((id, skin)) = self.heads.found.as_mut().and_then(|f| f.1.try_recv().ok()) {
            self.head_found(id, skin);
        }
        if self.heads.due.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut skins = 0;
        let (due, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.heads.due).into_iter().partition(|(at, _, step)| {
            let skin = matches!(step, Step::Skin(..));
            skins += usize::from(skin && *at <= now);
            *at <= now && !(skin && skins > AT_ONCE)
        });
        self.heads.due = wait;
        for (_, id, step) in due {
            match step {
                Step::Skin(uuid, skin) => {
                    let (entry, remove) = mannequin::skin_entry(&uuid, id, &skin);
                    self.send_listed(vec![entry]);
                    self.send(PLAYER_LIST, |b| b.extend_from_slice(&remove));
                    self.heads.due.push((now + UNTIL_SEEN, id, Step::Seen));
                }
                Step::Seen => self.send_all(vec![mobs::show_head(id)]),
            }
        }
    }

    fn look_for_heads(&mut self) {
        let mut near = self.heads_near();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        near.truncate(MOST * self.tune.tuner.profile().particles as usize / 100);
        let mut had = std::mem::take(&mut self.heads.shown);
        let mut new = Vec::new();
        for (_, pos, state, profile) in near {
            match had.remove(&pos) {
                Some(head) if head.state == state && head.profile == profile => drop(self.heads.shown.insert(pos, head)),
                old => {
                    old.into_iter().for_each(|h| self.head_goes(h));
                    let id = FIRST + self.heads.next;
                    self.heads.next = (self.heads.next + 1) % (i32::MAX - FIRST);
                    new.push((id, mannequin::lookup(&profile, u8::MAX)));
                    self.heads.shown.insert(pos, Head { id, state, profile, there: false });
                }
            }
        }
        had.into_values().for_each(|h| self.head_goes(h));
        self.look_up_heads(new);
    }

    /// The heads with a profile in the chunks the client has: how far away (squared), where, which block, whose.
    fn heads_near(&self) -> Vec<(f64, [i32; 3], u16, Arc<Tag>)> {
        let mut near = Vec::new();
        let at = [self.pos.x, self.pos.y + EYE, self.pos.z];
        let [x, z] = [at[0], at[2]].map(|v| [((v - FAR).floor() as i32) >> 4, ((v + FAR).floor() as i32) >> 4]);
        for p in (z[0]..=z[1]).flat_map(|z| (x[0]..=x[1]).map(move |x| ChunkPos { x, z })) {
            if !self.loaded.contains(&p) {
                continue;
            }
            let _ = self.world.with_loaded_chunk(p, |c| {
                for (key, be) in &c.block_entities {
                    let Some(profile) = be.str("id").filter(|id| *id == "minecraft:skull").and_then(|_| read_profile(be.get("profile")?)) else { continue };
                    let pos = [p.x * 16 + (key & 15) as i32, (key >> 8) as i32 + crate::world::min_y(), p.z * 16 + (key >> 4 & 15) as i32];
                    let d2: f64 = (0..3).map(|i| (pos[i] as f64 + 0.5 - at[i]).powi(2)).sum();
                    if d2 <= FAR * FAR {
                        near.push((d2, pos, 0, profile));
                    }
                }
            });
        }
        near.retain_mut(|(_, pos, state, _)| {
            *state = self.shown_at(*pos, self.world.get_block(pos[0], pos[1], pos[2]));
            heads::is_head(*state)
        });
        near
    }

    /// Whose skins they are takes the network or the disk the first time.
    fn look_up_heads(&mut self, new: Vec<(i32, mannequin::Lookup)>) {
        let (wait, here): (Vec<_>, Vec<_>) = new.into_iter().partition(|(_, l)| mannequin::needs_service(l));
        for (id, lookup) in here {
            let skin = if matches!(lookup.source, mannequin::Source::Own(_)) { mannequin::resolve_head(&lookup) } else { None };
            self.head_found(id, skin);
        }
        if wait.is_empty() {
            return;
        }
        let tx = self.heads.found.get_or_insert_with(mpsc::unbounded_channel).0.clone();
        // (Several at a time, nearest first, or a hall full of heads would come one by one.)
        let wait = Arc::new(parking_lot::Mutex::new(wait.into_iter()));
        for _ in 0..wait.lock().len().min(8) {
            let (tx, wait) = (tx.clone(), wait.clone());
            tokio::task::spawn_blocking(move || {
                loop {
                    let Some((id, lookup)) = wait.lock().next() else { return };
                    if tx.send((id, mannequin::resolve_head(&lookup))).is_err() {
                        return;
                    }
                }
            });
        }
    }

    /// The skin for a head is there: now it gets its stand-in. Without one the block's own face has to do.
    fn head_found(&mut self, id: i32, skin: Option<SkinData>) {
        let (Some(skin), Some((pos, head))) = (skin, self.heads.shown.iter_mut().find(|(_, h)| h.id == id)) else { return };
        head.there = true;
        let (at, yaw) = heads::place(head.state, *pos);
        let uuid = Uuid::new_v4();
        self.heads.due.push((Instant::now() + mannequin::SKIN_DELAY, id, Step::Skin(uuid, skin)));
        self.send_all(vec![mobs::add_head(&uuid, id, at, yaw)]);
    }

    fn head_goes(&mut self, head: Head) {
        self.heads.due.retain(|d| d.1 != head.id);
        if head.there {
            self.send(REMOVE_ACTOR, |b| b.zz64(head.id as i64));
        }
    }

    /// A block changed, which may be a head or have been one.
    pub(super) fn head_changed(&mut self, pos: [i32; 3], state: u16) {
        self.heads.changed |= heads::is_head(state) || self.heads.shown.contains_key(&pos);
    }
}
