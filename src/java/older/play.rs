//! What the server tells a client while it plays, packet by packet.

use super::turn::{NOTHING, Turn, item_there, put_shorts};
use super::*;
use crate::java::conn::read_lp_vec3;
use crate::java::packets::{JavaPut, cb};
use crate::net::buf::{DResult, Put};

const POS: i32 = crate::java::mobs::id::MOVE_ENTITY_POS;
const POS_ROT: i32 = crate::java::mobs::id::MOVE_ENTITY_POS_ROT;
const ROT: i32 = crate::java::mobs::id::MOVE_ENTITY_ROT;
const MOTION: i32 = cb::SET_ENTITY_MOTION;
const TELEPORT: i32 = crate::java::mobs::id::TELEPORT_ENTITY;

impl Older {
    /// Turn one packet: `p.w` holds its number there (`ANIMATE` and the like are ours). False:
    /// nothing is to be sent, or all of it is in `more`.
    pub(super) fn play(&mut self, id: i32, p: &mut Turn) -> DResult<bool> {
        match id {
            cb::ADD_ENTITY => return self.add_entity(p),
            cb::START_CONFIGURATION => self.start_over(),
            cb::SET_ENTITY_DATA => return self.entity_data(p),
            cb::REMOVE_ENTITIES => {
                p.list(|p| {
                    let id = p.var()?;
                    self.kinds.remove(&id);
                    self.orbs.remove(&id);
                    Ok(())
                })?;
            }
            cb::BUNDLE_DELIMITER => {}
            POS | POS_ROT | ROT => self.moved(id, p)?,
            cb::ENTITY_POSITION_SYNC => self.synced(p)?,
            TELEPORT => {
                if p.v < V1_21_2 {
                    p.var()?;
                    p.bytes(24)?;
                    p.r.skip(24)?;
                    let (yaw, pitch) = (p.r.f32_be()?, p.r.f32_be()?);
                    p.w.u8(crate::java::packets::angle(yaw));
                    p.w.u8(crate::java::packets::angle(pitch));
                    p.r.skip(4)?;
                }
            }
            MOTION => {
                p.var()?;
                p.velocity()?;
            }
            cb::SWING_ANIMATION if p.v < V26_3 => {
                p.var()?;
                let hand = p.r.var()?;
                p.r.rest();
                p.w.u8(if hand == 0 { 0 } else { 3 });
            }
            cb::BLOCK_UPDATE => {
                p.bytes(8)?;
                p.state()?;
            }
            cb::SECTION_BLOCKS_UPDATE => {
                p.bytes(8)?;
                p.list(|p| {
                    let v = p.r.uvar64()?;
                    p.w.uvar64((p.t.state((v >> 12) as i32) as u64) << 12 | v & 0xfff);
                    Ok(())
                })?;
            }
            cb::BLOCK_EVENT => {
                p.bytes(10)?;
                p.reg("block")?;
            }
            cb::BLOCK_ENTITY_DATA => {
                p.bytes(8)?;
                let kind = p.reg("block_entity_type")?;
                let mut v = crate::game::item::read_nbt(&mut p.r)?;
                blocks::entity(p.t, kind, &mut v);
                nbt(p.t, &v, &mut p.w);
            }
            cb::LEVEL_CHUNK_WITH_LIGHT => blocks::chunk(self, p)?,
            cb::CHUNKS_BIOMES => blocks::biomes(p)?,
            cb::LIGHT_UPDATE => {
                p.var()?;
                p.var()?;
                blocks::light(p)?;
            }
            cb::LEVEL_EVENT => return self.level_event(p),
            cb::LEVEL_PARTICLES => return self.particles(p),
            cb::EXPLODE => return self.explode(p),
            cb::ADD_ENTITY_MOTION => return self.push(p),
            cb::SOUND | cb::SOUND_ENTITY => p.sound()?,
            cb::STOP_SOUND => {
                let f = p.u8()?;
                if f & 1 != 0 {
                    p.var()?;
                }
                if f & 2 != 0 {
                    let name = p.r.str(32767)?;
                    let name = p.sound_name(name);
                    p.w.str(&name);
                }
            }
            cb::LOGIN => return self.login(p),
            cb::RESPAWN => {
                self.spawn_info(p)?;
                self.loaded = false;
                if p.v < V1_20_2 {
                    p.r.rest();
                }
            }
            cb::SET_TIME => return self.set_time(p),
            cb::SET_DEFAULT_SPAWN_POSITION if p.v < V1_21_9 => {
                p.r.str(32767)?;
                p.bytes(12)?;
                p.r.rest();
            }
            cb::PLAYER_ROTATION if p.v < V1_21_9 => {
                p.bytes(4)?;
                p.r.bool()?;
                p.bytes(4)?;
                p.r.bool()?;
            }
            cb::PLAYER_POSITION if p.v < V1_21_2 => {
                let teleport = p.r.var()?;
                p.bytes(24)?;
                p.r.skip(24)?;
                p.bytes(8)?;
                let relative = p.r.i32_be()?;
                p.w.u8(relative as u8 & 0x1f);
                p.w.var(teleport);
            }
            cb::CHANGE_DIFFICULTY => {
                // (A byte or a VarInt: the same for 0 to 3.)
            }
            cb::TRANSFER if p.v < V26_4 => {
                p.str()?;
                p.var()?;
                p.r.rest();
            }
            crate::java::mobs::id::PROJECTILE_POWER if p.v < V1_21 => {
                p.var()?;
                let power = p.r.f64_be()?;
                (0..3).for_each(|_| p.w.f64_be(power));
            }

            // ---------------- the player's things ----------------
            cb::CONTAINER_CLOSE => drop(p.window()?),
            cb::CONTAINER_SET_DATA => {
                let window = p.window()?;
                if self.mute == Some(window) {
                    return Ok(false);
                }
                if let Some(cuts) = self.cuts(window) {
                    // Which cut was chosen, by its place there.
                    p.bytes(2)?;
                    let chosen = p.r.i16_be()? as i32;
                    p.w.i16_be(cuts.iter().position(|&c| c == chosen).map_or(-1, |n| n as i16));
                }
            }
            cb::CONTAINER_SET_CONTENT => {
                let window = p.window()?;
                p.var()?;
                let mut slot = 0;
                p.list(|p| {
                    let s = p.item()?;
                    self.in_slot(window, slot, &s);
                    slot += 1;
                    Ok(())
                })?;
                p.item()?;
            }
            cb::CONTAINER_SET_SLOT => {
                let window = p.window()?;
                p.var()?;
                let slot = i16::from_be_bytes(p.bytes(2)?.try_into().unwrap());
                let s = p.item()?;
                self.in_slot(window, slot as i32, &s);
            }
            cb::SET_CURSOR_ITEM => {
                if p.v < V1_21_2 {
                    // Slot -1 of window -1.
                    let s = crate::game::ItemStack::read_java(&mut p.r)?;
                    let b = self.packet("container_set_slot", |b| {
                        b.u8(0xff);
                        b.var(0);
                        b.i16_be(-1);
                        items::stack(self.t, &s, b);
                    })?;
                    self.more.push(b);
                    return Ok(false);
                }
                p.item()?;
            }
            cb::SET_PLAYER_INVENTORY => {
                if p.v < V1_21_2 {
                    // Window -2 is the inventory itself.
                    let slot = p.r.var()?;
                    let s = crate::game::ItemStack::read_java(&mut p.r)?;
                    let b = self.packet("container_set_slot", |b| {
                        b.u8(0xfe);
                        b.var(0);
                        b.i16_be(slot as i16);
                        items::stack(self.t, &s, b);
                    })?;
                    self.more.push(b);
                    return Ok(false);
                }
                p.var()?;
                p.item()?;
            }
            cb::SET_EQUIPMENT => {
                p.var()?;
                // Slots a version lacks: the body until 1.20.5, the saddle until 1.21.5.
                let slots = if p.v < V1_20_5 { 6 } else if p.v < V1_21_5 { 7 } else { 8 };
                let mut last = None;
                loop {
                    let slot = p.r.u8()?;
                    let s = crate::game::ItemStack::read_java(&mut p.r)?;
                    if slot & 0x7f < slots {
                        if let Some(at) = last.replace(p.w.len()) {
                            let at: usize = at;
                            p.w[at] |= 0x80;
                        }
                        p.w.u8(slot & 0x7f);
                        items::stack(p.t, &s, &mut p.w);
                    }
                    if slot & 0x80 == 0 {
                        break;
                    }
                }
                return Ok(last.is_some());
            }
            cb::COOLDOWN => {
                let group = item_there(p.t, p.r.str(32767)?);
                if p.v < V1_21_2 {
                    let item = group.strip_prefix("minecraft:").and_then(crate::data::items::item_id).ok_or(NOTHING)?;
                    p.w.var(p.t.number("item", item as i32).ok_or(NOTHING)?);
                } else {
                    p.w.str(&group);
                }
            }
            cb::OPEN_SCREEN => {
                use crate::game::menu::MenuKind;
                let window = p.var()?;
                let menu = p.r.var()?;
                let is = |kind: MenuKind| kind.java_type() == Some(menu);
                // The chest on a jukebox, which has a screen of its own since 26.4, is a chest.
                let number = |menu: i32| p.t.number("menu", menu);
                let there = number(menu).or_else(|| number(MenuKind::Chest(3).java_type().filter(|_| is(MenuKind::Playlist))?));
                let there = there.ok_or(NOTHING)?;
                p.w.var(there);
                self.cutter = is(MenuKind::Stonecutter).then_some((window, crate::game::ItemStack::EMPTY));
                // A value past those a screen has is an error there. Until 1.21.2 a smithing table
                // had none, and another screen that stands in for one has not this one's.
                let itself = p.t.our_number("menu", there) == Some(menu);
                self.mute = (!itself || (is(MenuKind::Smithing) && p.v < V1_21_2)).then_some(window);
                p.text()?;
            }
            cb::MOUNT_SCREEN_OPEN => {
                p.window()?;
                if p.v < V1_21 {
                    // How many slots there are, not how many columns: the saddle's, the armour's
                    // (which is not counted since 1.20.5) and the chest's.
                    let columns = p.r.var()?;
                    p.w.var(3 * columns + if p.v < V1_20_5 { 2 } else { 1 });
                }
            }
            cb::FORGET_LEVEL_CHUNK if p.v < V1_20_2 => {
                // Two numbers, and x comes first; as one number z does.
                let at = p.r.i64_be()?;
                p.w.i32_be(at as i32);
                p.w.i32_be((at >> 32) as i32);
            }
            cb::MERCHANT_OFFERS => screens::offers(p)?,
            cb::UPDATE_RECIPES => return screens::recipes(p),
            cb::RECIPE_BOOK_ADD | cb::RECIPE_BOOK_SETTINGS | cb::RECIPE_BOOK_REMOVE if p.v < V1_21_2 => return self.old_book(id, p),
            cb::PLACE_GHOST_RECIPE if p.v < V1_21_2 => return self.old_ghost(p),
            cb::RECIPE_BOOK_ADD => return screens::book_add(p),
            cb::PLACE_GHOST_RECIPE => return screens::ghost(p),
            cb::RECIPE_BOOK_SETTINGS | cb::RECIPE_BOOK_REMOVE => {}
            cb::UPDATE_ADVANCEMENTS => screens::advancements(p)?,
            cb::MAP_ITEM_DATA => {
                p.var()?;
                p.bytes(2)?;
                p.opt(|p| {
                    p.some(|p| {
                        let n = p.r.var()?;
                        let there = p.t.number("map_decoration_type", n);
                        p.w.var(there.unwrap_or(0));
                        p.bytes(3)?;
                        p.opt(Turn::text)?;
                        Ok(there.is_some())
                    })
                    .map(drop)
                })?;
            }
            cb::AWARD_STATS => {
                p.some(stat)?;
            }

            // ---------------- what mobs are and have ----------------
            cb::UPDATE_ATTRIBUTES => {
                let id = p.var()?;
                let _ = id;
                p.some(|p| {
                    let n = p.r.var()?;
                    let there = p.t.number("attribute", n);
                    match there {
                        Some(n) if p.v < V1_20_5 => {
                            let name = p.t.their_name("attribute", &crate::game::attribute::NAMES, n).ok_or(NOTHING)?;
                            p.w.str(&format!("minecraft:{name}"));
                        }
                        n => p.w.var(n.unwrap_or(0)),
                    }
                    p.bytes(8)?;
                    p.list(|p| {
                        if p.v < V1_21 {
                            let id = p.r.str(32767)?;
                            p.w.bytes(&modifier_uuid(id));
                        } else {
                            p.str()?;
                        }
                        p.bytes(8)?;
                        p.var()?;
                        Ok(())
                    })?;
                    Ok(there.is_some())
                })?;
            }
            cb::UPDATE_MOB_EFFECT => {
                p.var()?;
                p.effect()?;
                if p.v < V1_20_5 {
                    let amplifier = p.r.var()?;
                    p.w.u8(amplifier.clamp(0, 127) as u8);
                    p.var()?;
                    p.u8()?;
                    p.w.bool(false);
                }
            }
            cb::REMOVE_MOB_EFFECT => {
                p.var()?;
                p.effect()?;
            }
            cb::DAMAGE_EVENT => {
                p.var()?;
                p.reg("damage_type")?;
            }

            // ---------------- words ----------------
            cb::SYSTEM_CHAT | cb::DISCONNECT | cb::SET_TITLE_TEXT | cb::SET_SUBTITLE_TEXT | cb::SET_ACTION_BAR_TEXT => p.text()?,
            cb::TEST_INSTANCE_BLOCK_STATUS => p.text()?,
            cb::SERVER_DATA => {
                p.text()?;
                p.rest();
                if p.v < V1_20_5 {
                    p.w.bool(crate::java::services::enforce_secure_chat());
                }
            }
            cb::TAB_LIST => {
                p.text()?;
                p.text()?;
            }
            cb::PLAYER_COMBAT_KILL => {
                p.var()?;
                p.text()?;
            }
            cb::DISGUISED_CHAT => {
                p.text()?;
                p.chat_type()?;
            }
            cb::PLAYER_CHAT => {
                let index = p.r.var()?;
                if p.v >= V1_21_5 {
                    p.w.var(index);
                }
                p.bytes(16)?;
                p.var()?;
                p.opt(|p| p.bytes(256).map(drop))?;
                p.str()?;
                p.bytes(16)?;
                p.list(|p| {
                    if p.var()? == 0 {
                        p.bytes(256)?;
                    }
                    Ok(())
                })?;
                p.opt(Turn::text)?;
                if p.var()? == 2 {
                    let n = p.var()?;
                    p.bytes(usize::try_from(n).map_err(|_| NOTHING)? * 8)?;
                }
                p.chat_type()?;
            }
            cb::COMMAND_SUGGESTIONS => {
                (0..3).try_for_each(|_| p.var().map(drop))?;
                p.list(|p| {
                    p.str()?;
                    p.opt(Turn::text).map(drop)
                })?;
            }
            cb::BOSS_EVENT => {
                p.bytes(16)?;
                if matches!(p.var()?, 0 | 3) {
                    p.text()?;
                }
            }
            cb::PLAY_RESOURCE_PACK_PUSH => self.pack_push(p)?,
            cb::PLAYER_INFO_UPDATE => self.player_info(p)?,
            cb::SET_OBJECTIVE => {
                p.str()?;
                if p.u8()? != 1 {
                    p.text()?;
                    p.var()?;
                    p.number_format()?;
                }
            }
            cb::SET_SCORE => {
                if p.v < V1_20_3 {
                    p.str()?;
                    let objective = p.r.str(32767)?;
                    p.w.var(0);
                    p.w.str(objective);
                    p.var()?;
                    p.r.rest();
                } else {
                    p.str()?;
                    p.str()?;
                    p.var()?;
                    p.opt(Turn::text)?;
                    p.number_format()?;
                }
            }
            cb::RESET_SCORE if p.v < V1_20_3 => {
                let owner = p.r.str(32767)?.to_string();
                let objective = if p.r.bool()? { p.r.str(32767)? } else { "" };
                let b = self.packet("set_score", |b| {
                    b.str(&owner);
                    b.var(1);
                    b.str(objective);
                })?;
                self.more.push(b);
                return Ok(false);
            }
            cb::SET_PLAYER_TEAM => team(p)?,
            cb::COMMANDS => commands::tree(p)?,
            cb::UPDATE_TAGS => config::tags(p)?,
            cb::SHOW_DIALOG => {
                if p.v < V1_21_6 {
                    return Ok(false);
                }
                p.holder("dialog", |p| {
                    let mut v = crate::game::item::read_nbt(&mut p.r)?;
                    text::dialog(p.t, &mut v);
                    crate::nbt::write_network(&v, &mut p.w);
                    Ok(())
                })?;
            }
            cb::CUSTOM_PAYLOAD if p.v < V1_20_5 && p.r.remaining() > 1 << 20 => return Ok(false),
            cb::TAG_QUERY if p.v < V1_20_2 => {
                p.var()?;
                let v = crate::game::item::read_nbt(&mut p.r)?;
                nbt(p.t, &v, &mut p.w);
            }
            cb::INITIALIZE_BORDER if p.v < V1_21_11 => {
                p.bytes(32)?;
                p.ticks_as_millis()?;
            }
            cb::SET_BORDER_LERP_SIZE if p.v < V1_21_11 => {
                p.bytes(16)?;
                p.ticks_as_millis()?;
            }
            _ => {}
        }
        p.rest();
        Ok(true)
    }

    /// A step of a mob. Until 26.3 there was one step a packet, and the ground came last.
    fn moved(&mut self, id: i32, p: &mut Turn) -> DResult<()> {
        if p.v >= V26_4 {
            return Ok(());
        }
        p.var()?;
        if id == ROT {
            if p.v < V26_3 {
                let ground = p.r.u8()?;
                p.bytes(2)?;
                p.w.u8(ground);
            }
            return Ok(());
        }
        let flags = p.r.var()?;
        let steps = flags >> 1;
        if p.v >= V26_3 {
            p.w.var(flags);
            if steps > 0 {
                p.r.bool()?;
            }
            return Ok(());
        }
        let mut sum = [0i16; 3];
        if steps > 0 {
            p.r.bool()?;
        }
        for _ in 0..steps.max(1) {
            if steps > 0 {
                p.r.var()?;
            }
            for c in &mut sum {
                *c = c.wrapping_add(p.r.i16_be()?);
            }
        }
        sum.iter().for_each(|c| p.w.i16_be(*c));
        if id == POS_ROT {
            p.bytes(2)?;
        }
        p.w.bool(flags & 1 != 0);
        Ok(())
    }

    /// Where a mob is, for good.
    fn synced(&mut self, p: &mut Turn) -> DResult<()> {
        if p.v >= V26_4 {
            return Ok(());
        }
        let id = p.var()?;
        let steps = p.r.var()? != 0;
        let mut place: &[u8] = &[];
        if p.v >= V26_3 {
            p.w.var(steps as i32);
        }
        if !steps {
            place = p.r.take(24)?;
            if p.v >= V26_3 {
                p.w.bytes(place);
            }
        } else {
            let n = p.r.var()?;
            if p.v >= V26_3 {
                p.w.var(n);
            }
            for _ in 0..n {
                place = p.r.take(24)?;
                let ticks = p.r.var()?;
                if p.v >= V26_3 {
                    p.w.bytes(place);
                    p.w.var(ticks);
                }
            }
            p.r.bool()?;
        }
        let (yaw, pitch, head) = (p.r.f32_be()?, p.r.f32_be()?, p.r.f32_be()?);
        let ground = p.r.u8()?;
        if p.v < V1_21_2 {
            let b = self.packet("teleport_entity", |b| {
                b.var(id);
                b.bytes(place);
                b.u8(crate::java::packets::angle(yaw));
                b.u8(crate::java::packets::angle(pitch));
                b.u8(ground);
            })?;
            p.w = b;
        } else {
            if p.v < V26_3 {
                p.w.bytes(place);
                p.w.bytes(&[0; 24]);
            }
            p.w.f32_be(yaw);
            p.w.f32_be(pitch);
            p.w.u8(ground);
        }
        // The head came by itself.
        let b = self.packet("rotate_head", |b| {
            b.var(id);
            b.u8(crate::java::packets::angle(head));
        })?;
        self.more.push(b);
        Ok(())
    }

    /// A push of what the client moves itself.
    fn push(&mut self, p: &mut Turn) -> DResult<bool> {
        let id = p.r.var()?;
        let v = read_lp_vec3(&mut p.r)?;
        if id != self.me {
            // (A mount: the push is all of its motion there.)
            let b = self.packet("set_entity_motion", |b| {
                b.var(id);
                if self.v >= V1_21_9 { b.lp_vec3(v) } else { put_shorts(v, b) }
            })?;
            self.more.push(b);
            return Ok(false);
        }
        // Only a blast could add to how fast a player goes: one that is neither seen nor heard.
        let b = self.blast(p.t, [0.0, -4096.0, 0.0], Some(v), 0.0, 0, None, None, &[0], false)?;
        self.more.push(b);
        Ok(false)
    }

    /// A blast as it was before 26.4. `particle` and `sound` are bytes of the version.
    #[allow(clippy::too_many_arguments)]
    fn blast(&self, t: &'static Tables, at: [f64; 3], push: Option<[f64; 3]>, radius: f32, blocks: i32, particle: Option<&[u8]>, sound: Option<&[u8]>, list: &[u8], loud: bool) -> DResult<Vec<u8>> {
        let v = self.v;
        // Crumbs of air: nothing.
        let mut nothing = Vec::new();
        nothing.var(t.number("particle_type", crate::game::particle::by_name("minecraft:block").unwrap_or(0) as i32).ok_or(NOTHING)?);
        nothing.var(0);
        let mut silence = Vec::new();
        silence.var(0);
        silence.str("minecraft:intentionally_empty");
        silence.bool(false);
        // Before 1.20.3 a blast always was loud and full of smoke: one that only pushes is
        // somewhere far below.
        let at = if v < V1_20_3 && sound.is_none() { [at[0], -100_000.0, at[2]] } else { at };
        let (particle, sound) = (particle.unwrap_or(&nothing), sound.unwrap_or(&silence));
        // And until 1.20.5 its sound went by name.
        let mut named = Vec::new();
        if v < V1_20_5 {
            let mut r = Reader::new(sound);
            match r.var()? {
                0 => named.bytes(r.rest()),
                n => {
                    named.str(&format!("minecraft:{}", t.their_name("sound_event", crate::game::wire::sound_names(), n - 1).ok_or(NOTHING)?));
                    named.bool(false);
                }
            }
        }
        let sound = if v < V1_20_5 { &named } else { sound };
        self.packet("explode", |b| {
            at.iter().for_each(|c| b.f64_be(*c));
            if v < V1_21_2 {
                b.f32_be(radius);
                b.var(0); // no blocks: they come by themselves
                push.unwrap_or([0.0; 3]).iter().for_each(|c| b.f32_be(*c as f32));
                if v >= V1_20_3 {
                    b.var(0); // keeps blocks
                    b.bytes(particle);
                    b.bytes(particle);
                    b.bytes(sound);
                }
                return;
            }
            if v >= V1_21_9 {
                b.f32_be(radius);
                b.i32_be(blocks);
            }
            b.bool(push.is_some());
            push.iter().flatten().for_each(|c| b.f64_be(*c));
            b.bytes(particle);
            b.bytes(sound);
            if v >= V1_21_9 {
                b.bytes(list);
            }
            if v >= V26_3 {
                b.bool(loud);
            }
        })
    }

    fn explode(&mut self, p: &mut Turn) -> DResult<bool> {
        if p.v >= V26_4 {
            p.bytes(32)?;
            p.opt(Turn::particle)?;
            p.opt(Turn::sound)?;
            p.explosion_particles()?;
            return Ok(true);
        }
        let mut at = [0.0; 3];
        for c in &mut at {
            *c = p.r.f64_be()?;
        }
        let (radius, blocks) = (p.r.f32_be()?, p.r.i32_be()?);
        let part = |p: &mut Turn, f: for<'x, 'y> fn(&'x mut Turn<'y>) -> DResult<()>| -> DResult<Option<Vec<u8>>> {
            if !p.r.bool()? {
                return Ok(None);
            }
            p.w.clear();
            f(p)?;
            Ok(Some(std::mem::take(&mut p.w)))
        };
        let particle = part(p, |p| p.particle())?;
        let mut named = p.r.clone();
        let sound = part(p, |p| p.sound())?;
        if p.v < V1_20_3 && sound.is_some() {
            // Any other blast than the usual: what it sounds and looks like by itself.
            named.bool()?;
            let usual = match named.var()? {
                0 => named.str(32767)? == "minecraft:entity.generic.explode",
                n => crate::game::wire::sound_names().get(n as usize - 1) == Some(&"entity.generic.explode"),
            };
            if !usual {
                p.r.rest();
                if let Some(b) = &sound {
                    let l = self.packet("sound", |w| {
                        w.bytes(b);
                        w.var(4); // blocks
                        at.iter().for_each(|c| w.i32_be((c * 8.0) as i32));
                        w.f32_be(4.0);
                        w.f32_be(1.0);
                        w.i64_be(0);
                    })?;
                    self.more.push(l);
                }
                if let Some(b) = &particle {
                    let mut r = Reader::new(b);
                    let n = r.var()?;
                    let l = self.packet("level_particles", |w| {
                        w.var(n);
                        w.bool(true);
                        at.iter().for_each(|c| w.f64_be(*c));
                        w.f32_be(1.0);
                        w.f32_be(0.0);
                        w.f32_be(0.0);
                        w.f32_be(0.0);
                        w.i32_be(1);
                        w.bytes(r.rest());
                    })?;
                    self.more.push(l);
                }
                return Ok(false);
            }
        }
        p.w.clear();
        p.explosion_particles()?;
        let b = self.blast(p.t, at, None, radius, blocks, particle.as_deref(), sound.as_deref(), &p.w, sound.is_some())?;
        self.more.push(b);
        Ok(false)
    }

    fn particles(&mut self, p: &mut Turn) -> DResult<bool> {
        let q = turn::Particle::read(&mut p.r)?;
        let (there, name) = p.particle_there(q.ty)?;
        if p.v >= V26_3 {
            p.w.var(there);
            p.particle_data(&q, name)?;
            p.rest();
            return Ok(true);
        }
        let head = std::mem::take(&mut p.w);
        p.particle_data(&q, name)?;
        let data = std::mem::replace(&mut p.w, head);
        let (far, always) = (p.r.u8()?, p.r.u8()?);
        let mut at = [0.0; 3];
        for c in &mut at {
            *c = p.r.f64_be()?;
        }
        let mut f = [0f32; 6];
        for c in &mut f {
            *c = p.r.f32_be()?;
        }
        let (spread, speed) = ([f[0], f[1], f[2]], [f[3], f[4], f[5]]);
        let (count, random) = (p.r.var()?, p.r.var()?);
        let v = p.v;
        let put = |b: &mut Vec<u8>, at: [f64; 3], spread: [f32; 3], speed: f32, count: i32| {
            if v < V1_20_5 {
                b.var(there);
            }
            b.u8(far);
            if v >= V1_21_4 {
                b.u8(always);
            }
            at.iter().for_each(|c| b.f64_be(*c));
            // (A bubble of an effect had its colour for a speed.)
            let color = (v < V1_20_5 && name == "entity_effect").then(|| [16, 8, 0].map(|s| (q.numbers[0] >> s & 0xff) as f32 / 255.0));
            color.unwrap_or(spread).iter().for_each(|c| b.f32_be(*c));
            b.f32_be(if color.is_some() { 1.0 } else { speed });
            b.i32_be(if color.is_some() { 0 } else { count });
            if v >= V1_20_5 {
                b.var(there);
            }
            b.bytes(&data);
        };
        if count == 0 {
            put(&mut p.w, at, [0, 1, 2].map(|i| spread[i] * speed[i]), 1.0, 0);
            return Ok(true);
        }
        if random == 0 {
            put(&mut p.w, at, spread, speed.iter().fold(0.0, |m, s| if s.abs() > f32::abs(m) { *s } else { m }), count);
            return Ok(true);
        }
        // Evenly in a box, with a speed of their own: only one at a time could be told so.
        for _ in 0..count.min(100) {
            let mut b = p.w.clone();
            let spot = [0, 1, 2].map(|i| at[i] + fastrand::f64() * spread[i] as f64);
            let way = speed.map(|s| if random == 2 { s * fastrand::f32() } else { s });
            put(&mut b, spot, way, 1.0, 0);
            self.more.push(b);
        }
        Ok(false)
    }

    fn level_event(&mut self, p: &mut Turn) -> DResult<bool> {
        let event = p.r.i32_be()?;
        let pos = p.r.take(8)?;
        let data = p.r.i32_be()?;
        let global = p.r.u8()?;
        // Sounds that came with an event of their own later on.
        let sound = match event {
            1052 if p.v < V26_2 => Some(("block.pointed_dripstone.land", 2.0)),
            1053 | 1054 if p.v < V26_4 => Some(("entity.splash_potion.break", 1.0)),
            1055 if p.v < V26_4 => Some(("block.pointed_dripstone.land", 2.0)),
            1056..=1058 if p.v < V26_4 => Some(("entity.zombie.converted_to_drowned", 2.0)),
            _ => None,
        };
        if let Some((name, volume)) = sound {
            let n = crate::game::wire::sound_id(name).ok_or(NOTHING)?;
            let (x, y, z) = crate::java::packets::unpack_block_pos(i64::from_be_bytes(pos.try_into().unwrap()));
            let b = self.packet("sound", |b| {
                super::sound(self.t, n, b);
                b.var(4); // blocks
                [x, y, z].iter().for_each(|c| b.i32_be(c * 8 + 4));
                b.f32_be(volume);
                b.f32_be(1.0);
                b.i64_be(fastrand::i64(..));
            })?;
            self.more.push(b);
            return Ok(false);
        }
        let data = match event {
            2001 | 3008 => p.t.state(data),
            2014 if p.v < V26_3 => return Ok(false),
            // A record: by its song, before 1.21 by its item.
            1010 if p.v < V1_21 => {
                let song = crate::data::java_registry("jukebox_song").get(data as usize).ok_or(NOTHING)?;
                let item = crate::data::items::item_id(&format!("music_disc_{song}")).ok_or(NOTHING)?;
                let there = p.t.number("item", item as i32).ok_or(NOTHING)?;
                if p.t.our_number("item", there) != Some(item as i32) {
                    return Ok(false);
                }
                there
            }
            1010 => match p.t.number("jukebox_song", data).filter(|&n| p.t.our_number("jukebox_song", n) == Some(data)) {
                Some(n) => n,
                None => return Ok(false),
            },
            _ => data,
        };
        p.w.i32_be(event);
        p.w.bytes(pos);
        p.w.i32_be(data);
        p.w.u8(global);
        Ok(true)
    }

    fn login(&mut self, p: &mut Turn) -> DResult<bool> {
        self.me = i32::from_be_bytes(p.bytes(4)?.try_into().unwrap());
        p.u8()?;
        if p.v < V1_20_2 {
            return config::login_then(self, p);
        }
        p.list(|p| p.str().map(drop))?;
        (0..3).try_for_each(|_| p.var().map(drop))?;
        p.bytes(3)?;
        self.spawn_info(p)?;
        if p.v >= V26_4 {
            p.rest();
            return Ok(true);
        }
        let (online, secure) = (p.r.bool()?, p.r.bool()?);
        if p.v >= V26_2 {
            p.w.bool(online);
        }
        if p.v >= V1_20_5 {
            p.w.bool(secure);
        }
        Ok(true)
    }

    fn spawn_info(&mut self, p: &mut Turn) -> DResult<()> {
        let kind = p.r.var()?;
        let name = p.r.str(32767)?;
        let kind_name = crate::data::java_registry("dimension_type").get(kind as usize).copied().unwrap_or("overworld");
        self.enter(name);
        if p.v < V1_20_5 {
            p.w.str(&format!("minecraft:{kind_name}"));
        } else {
            p.w.var(p.t.number("dimension_type", kind).ok_or(NOTHING)?);
        }
        p.w.str(name);
        if p.v >= V26_4 {
            return Ok(());
        }
        p.w.i64_be(self.seed);
        let (mode, before) = (p.r.var()?, p.r.var()?);
        self.spectates = mode == 3;
        p.w.u8(mode as u8);
        p.w.u8(if p.v >= V26_3 { before as u8 } else { (before - 1) as i8 as u8 });
        p.w.bool(false); // no debug world
        p.bool()?; // flat
        if p.v < V1_20_2 {
            // What the player keeps came before the place of the last death.
            p.w.u8(p.r.peek_rest().last().copied().unwrap_or(0));
        }
        p.opt(|p| {
            p.str()?;
            p.bytes(8).map(drop)
        })?;
        p.var()?;
        let sea = p.r.var()?;
        if p.v >= V1_21_2 {
            p.w.var(sea);
        }
        Ok(())
    }

    /// The time: one of day for all, before each dimension had a clock.
    fn set_time(&mut self, p: &mut Turn) -> DResult<bool> {
        self.time = p.r.i64_be()?;
        p.w.i64_be(self.time);
        if p.v >= V26_1 {
            p.some(|p| {
                let n = p.r.var()?;
                let there = p.t.number("world_clock", n);
                p.w.var(there.unwrap_or(0));
                let total = p.r.uvar64()?;
                p.w.uvar64(total);
                p.bytes(8)?;
                Ok(there.is_some())
            })?;
            return Ok(true);
        }
        let names = crate::data::java_registry("world_clock");
        for _ in 0..p.r.var()? {
            let n = p.r.var()?;
            let total = p.r.uvar64()? as i64;
            p.r.skip(4)?;
            let rate = p.r.f32_be()?;
            if let Some(name) = names.get(n as usize) {
                self.clocks.insert(name, (total, rate != 0.0));
            }
        }
        let own = self.clocks.get(self.dim.strip_prefix("minecraft:").unwrap_or(&self.dim)).or_else(|| self.clocks.get("overworld"));
        let (day, goes) = own.copied().unwrap_or((self.time, true));
        if p.v >= V1_21_2 {
            p.w.i64_be(day);
            p.w.bool(goes);
        } else {
            // (A time that stands still was a negative one.)
            p.w.i64_be(if goes { day } else { -day.max(1) });
        }
        Ok(true)
    }

    fn player_info(&mut self, p: &mut Turn) -> DResult<()> {
        let actions = p.r.u8()?;
        let known = if p.v < V1_21_2 { 0x3f } else if p.v < V1_21_4 { 0x7f } else { 0xff };
        p.w.u8(actions & known);
        p.list(|p| {
            p.bytes(16)?;
            if actions & 1 != 0 {
                p.str()?;
                p.list(|p| {
                    p.str()?;
                    p.str()?;
                    p.opt(|p| p.str().map(drop)).map(drop)
                })?;
            }
            if actions & 2 != 0 {
                p.opt(|p| {
                    p.bytes(24)?;
                    for _ in 0..2 {
                        let n = p.var()?;
                        p.bytes(usize::try_from(n).map_err(|_| NOTHING)?)?;
                    }
                    Ok(())
                })?;
            }
            if actions & 4 != 0 {
                p.var()?;
            }
            if actions & 8 != 0 {
                p.bool()?;
            }
            if actions & 16 != 0 {
                p.var()?;
            }
            if actions & 32 != 0 {
                p.opt(Turn::text)?;
            }
            if actions & 64 != 0 {
                let order = p.r.var()?;
                if known & 64 != 0 {
                    p.w.var(order);
                }
            }
            if actions & 128 != 0 {
                let hat = p.r.u8()?;
                if known & 128 != 0 {
                    p.w.u8(hat);
                }
            }
            Ok(())
        })
    }
}

/// One statistic with its count, if the version has it.
fn stat(p: &mut Turn) -> DResult<bool> {
    let (kind, value) = (p.r.var()?, p.r.var()?);
    let registry = match crate::game::stats::TYPES.get(kind as usize).copied().unwrap_or("") {
        "mined" => "block",
        "killed" | "killed_by" => "entity_type",
        "custom" => "custom_stat",
        _ => "item",
    };
    let there = p.t.number(registry, value).filter(|&n| p.t.our_number(registry, n) == Some(value));
    p.w.var(p.t.number("stat_type", kind).unwrap_or(0));
    p.w.var(there.unwrap_or(0));
    p.var()?;
    Ok(there.is_some())
}

/// A team: until 26.2 its flags stood second and the names around a player's last.
fn team(p: &mut Turn) -> DResult<()> {
    p.str()?;
    let method = p.u8()?;
    if !matches!(method, 0 | 2) {
        return Ok(());
    }
    p.text()?;
    if p.v >= V26_2 {
        p.text()?;
        return p.text();
    }
    let head = std::mem::take(&mut p.w);
    p.text()?;
    p.text()?;
    let names = std::mem::replace(&mut p.w, head);
    let (seen, bumps) = (p.r.var()?, p.r.var()?);
    let color = if p.r.bool()? { p.r.var()? } else { 21 };
    let flags = p.r.u8()?;
    p.w.u8(flags);
    if p.v >= V1_21_5 {
        p.w.var(seen);
        p.w.var(bumps);
    } else {
        p.w.str(["always", "never", "hideForOtherTeams", "hideForOwnTeam"].get(seen as usize).ok_or(NOTHING)?);
        p.w.str(["always", "never", "pushOtherTeams", "pushOwnTeam"].get(bumps as usize).ok_or(NOTHING)?);
    }
    p.w.var(color);
    p.w.bytes(&names);
    Ok(())
}

impl Turn<'_> {
    /// How a line of chat is dressed up: its kind, who said it, and to whom.
    fn chat_type(&mut self) -> DResult<()> {
        if self.v >= V1_21 {
            self.holder("chat_type", |p| {
                for _ in 0..2 {
                    p.str()?;
                    p.list(|p| p.var().map(drop))?;
                    p.text()?;
                }
                Ok(())
            })?;
        } else {
            let n = self.r.var()?;
            self.w.var(self.t.number("chat_type", n - 1).ok_or(NOTHING)?);
        }
        self.text()?;
        self.opt(Turn::text)?;
        Ok(())
    }

    fn number_format(&mut self) -> DResult<()> {
        if self.v < V1_20_3 {
            self.r.rest();
            return Ok(());
        }
        self.opt(|p| {
            // (Blank, styled, fixed.)
            match p.reg("number_format_type")? {
                1 => {
                    let v = crate::game::item::read_nbt(&mut p.r)?;
                    text::style(p.t, &v, &mut p.w);
                    Ok(())
                }
                2 => p.text(),
                _ => Ok(()),
            }
        })?;
        Ok(())
    }

    fn effect(&mut self) -> DResult<()> {
        self.reg("mob_effect").map(drop)
    }

    /// The number of a window where it was a VarInt all along.
    fn explosion_particles(&mut self) -> DResult<()> {
        self.some(|p| {
            let q = turn::Particle::read(&mut p.r)?;
            let there = p.particle_there(q.ty).ok();
            if let Some((n, name)) = there {
                p.w.var(n);
                p.particle_data(&q, name)?;
            }
            p.bytes(8)?;
            p.var()?;
            Ok(there.is_some())
        })
        .map(drop)
    }

    fn ticks_as_millis(&mut self) -> DResult<()> {
        let ticks = self.r.uvar64()?;
        self.w.uvar64(ticks * 50);
        Ok(())
    }
}
