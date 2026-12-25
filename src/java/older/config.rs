//! What a client is told before it plays: registries, tags, packs.

use super::turn::{NOTHING, Turn};
use super::*;
use crate::java::packets::{cb, sb};
use crate::net::buf::DResult;

pub(super) const REGISTRY_DATA: i32 = 7;

/// `update_enabled_features`, which only 1.20.1 has in play.
const FEATURES: i32 = -1;

/// The question that stands for the end of a batch of chunks.
pub(super) const BATCH_DONE: i32 = 0x464c_4e54;

impl Older {
    pub(super) fn configure(&mut self, id: i32, p: &mut Turn) -> DResult<bool> {
        match id {
            cb::CFG_DISCONNECT => p.text()?,
            REGISTRY_DATA => return self.registry(p),
            cb::CFG_UPDATE_TAGS => tags(p)?,
            cb::CFG_SELECT_KNOWN_PACKS => {
                // The game's own data pack, as the versions that speak this protocol call it.
                let versions = VERSIONS.iter().find(|v| v.0 == p.v).ok_or(NOTHING)?.1;
                p.r.rest();
                p.w.var(versions.len() as i32);
                for v in versions {
                    p.w.str("minecraft");
                    p.w.str("core");
                    p.w.str(v);
                }
            }
            cb::CFG_SERVER_LINKS => p.list(|p| {
                if p.bool()? { p.var().map(drop)? } else { p.text()? }
                p.str().map(drop)
            })?,
            cb::CFG_RESOURCE_PACK_PUSH => self.pack_push(p)?,
            cb::CFG_FINISH => self.out = Phase::Play,
            _ => {}
        }
        p.rest();
        Ok(true)
    }

    /// Packets the version has no number for. Some want an answer all the same.
    pub(super) fn unknown(&mut self, id: i32) {
        match (self.out, id) {
            (Phase::Configuration, cb::CFG_CODE_OF_CONDUCT) => self.waiting.push_back((sb::CFG_ACCEPT_CODE_OF_CONDUCT, Vec::new())),
            // Until 1.20.5 a client was told all there is, and had nothing of its own.
            (Phase::Configuration, cb::CFG_SELECT_KNOWN_PACKS) => {
                let mut b = Vec::new();
                b.var(1);
                b.str("minecraft");
                b.str("core");
                b.str(crate::java::VERSION_NAME);
                self.waiting.push_back((sb::CFG_SELECT_KNOWN_PACKS, b));
            }
            // How fast a client takes chunks in was not asked: it hears a question instead that
            // it answers when it has done all before it.
            (Phase::Play, cb::CHUNK_BATCH_FINISHED) => {
                if let Some(n) = self.t.outgoing(Phase::Play, cb::PING) {
                    let mut b = Vec::new();
                    b.var(n);
                    b.i32_be(BATCH_DONE);
                    self.more.push(b);
                }
            }
            _ => {}
        }
    }

    /// 1.20.1 had no configuration state: it plays from the login on. What cannot wait goes out
    /// as in play, what can comes after the first packet of play (`held`).
    pub(super) fn configure_playing(&mut self, id: i32, data: &[u8]) -> DResult<Vec<Vec<u8>>> {
        let (as_play, now) = match id {
            cb::CFG_KEEP_ALIVE => (cb::KEEP_ALIVE, true),
            cb::CFG_DISCONNECT => (cb::DISCONNECT, true),
            cb::CFG_RESOURCE_PACK_PUSH => (cb::PLAY_RESOURCE_PACK_PUSH, true),
            cb::CFG_UPDATE_TAGS => (cb::UPDATE_TAGS, false),
            cb::CFG_CUSTOM_PAYLOAD => (cb::CUSTOM_PAYLOAD, false),
            cb::CFG_UPDATE_ENABLED_FEATURES => (FEATURES, false),
            cb::CFG_FINISH => {
                self.waiting.push_back((sb::CFG_FINISH, Vec::new()));
                (self.out, self.inn) = (Phase::Play, Phase::Play);
                return Ok(Vec::new());
            }
            _ => {
                self.unknown(id);
                return Ok(Vec::new());
            }
        };
        if !now {
            self.held.push((as_play, data.to_vec()));
            return Ok(Vec::new());
        }
        self.out = Phase::Play;
        let l = self.turned_out(as_play, data);
        self.out = Phase::Configuration;
        l
    }

    /// What was held until the client plays.
    pub(super) fn held_back(&mut self) -> DResult<Vec<Vec<u8>>> {
        let mut out = Vec::new();
        for (id, data) in std::mem::take(&mut self.held) {
            if id == FEATURES {
                out.push(self.packet("update_enabled_features", |b| b.bytes(&data))?);
            } else {
                out.extend(self.turned_out(id, &data)?);
            }
        }
        Ok(out)
    }

    /// The entries of a registry, by their names alone: the client has them in its own pack.
    fn registry(&mut self, p: &mut Turn) -> DResult<bool> {
        if p.v < V1_20_5 {
            // All at once, in the first packet.
            p.r.rest();
            if std::mem::replace(&mut self.filled, true) {
                return Ok(false);
            }
            nbt(p.t, &Tag::Compound(registries::all(p.t)), &mut p.w);
            return Ok(true);
        }
        if !std::mem::replace(&mut self.filled, true) {
            // Registries that are gone today: all that the version has.
            for (name, f) in &p.t.filled {
                if !f.numbered && crate::data::java_registry(name).is_empty() {
                    let mut b = Vec::new();
                    b.var(self.t.outgoing(Phase::Configuration, REGISTRY_DATA).ok_or(NOTHING)?);
                    b.str(&format!("minecraft:{name}"));
                    b.var(f.entries.len() as i32);
                    for e in &f.entries {
                        b.str(&format!("minecraft:{e}"));
                        b.bool(false);
                    }
                    self.more.push(b);
                }
            }
        }
        let name = p.str()?;
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        let Some(f) = p.t.filled.get(short).filter(|f| !f.numbered) else {
            p.r.rest();
            return Ok(false);
        };
        p.some(|p| {
            let entry = p.str()?;
            // (What Flint has added itself no version has in its own pack.)
            let own = short == "dialog" && entry.starts_with("flint:");
            if p.r.bool()? {
                let mut v = crate::game::item::read_nbt(&mut p.r)?;
                if own {
                    super::text::dialog(p.t, &mut v);
                    p.w.bool(true);
                    crate::nbt::write_network(&v, &mut p.w);
                    return Ok(true);
                }
            }
            p.w.bool(false);
            Ok(f.entries.contains(&entry.strip_prefix("minecraft:").unwrap_or(entry)))
        })?;
        Ok(true)
    }

    /// A pack to load: its id came with 1.20.3.
    pub(super) fn pack_push(&mut self, p: &mut Turn) -> DResult<()> {
        self.pack = p.r.take(16)?.try_into().unwrap();
        if p.v >= V1_20_3 {
            p.w.bytes(&self.pack);
        }
        p.str()?;
        p.str()?;
        p.bool()?;
        p.opt(Turn::text)?;
        Ok(())
    }
}

/// The number of a dialog of Flint's own, which come after all others (conn/server_menu.rs).
fn own_dialog(t: &'static Tables, n: i32) -> Option<i32> {
    let ours = crate::data::java_registry("dialog");
    let own = n.checked_sub(ours.len() as i32).filter(|&i| i >= 0)?;
    let theirs = &t.filled.get("dialog")?.entries;
    Some(ours.iter().filter(|&name| theirs.contains(name)).count() as i32 + own)
}

/// Which entries are in which tags: of what the version has, and what it had besides.
pub(super) fn tags(p: &mut Turn) -> DResult<()> {
    let mut out = Vec::new();
    let mut registries = 0;
    for _ in 0..p.r.var()? {
        let registry = p.r.str(32767)?;
        let short = registry.strip_prefix("minecraft:").unwrap_or(registry);
        let known = p.t.numbers(short).is_some();
        let (mut body, mut count) = (Vec::new(), 0);
        for _ in 0..p.r.var()? {
            let tag = p.r.str(32767)?;
            let mut l = Vec::new();
            for _ in 0..p.r.var()? {
                let n = p.r.var()?;
                l.extend(if short == "dialog" { own_dialog(p.t, n) } else { None }.or_else(|| p.t.exact(short, n)));
            }
            if known {
                put(&mut body, tag, &l);
                count += 1;
            }
        }
        if !known {
            continue;
        }
        for g in p.t.gone_tags.iter().filter(|g| g.registry == short) {
            let sent = p.t.filled.get(short).filter(|f| !f.numbered);
            let ours = crate::data::java_registry(short);
            let l: Vec<i32> = g
                .entries
                .iter()
                .filter_map(|e| match sent {
                    None => e.parse().ok(),
                    Some(_) => p.t.exact(short, ours.iter().position(|o| o == e)? as i32),
                })
                .collect();
            put(&mut body, &format!("minecraft:{}", g.name), &l);
            count += 1;
        }
        out.str(registry);
        out.var(count);
        out.bytes(&body);
        registries += 1;
    }
    // Registries that no tag of today is for.
    for (name, f) in &p.t.filled {
        if f.numbered || !crate::data::java_registry(name).is_empty() {
            continue;
        }
        let (mut body, mut count) = (Vec::new(), 0);
        for g in p.t.gone_tags.iter().filter(|g| g.registry == *name) {
            put(&mut body, &format!("minecraft:{}", g.name), &g.entries.iter().filter_map(|e| Some(f.entries.iter().position(|o| o == e)? as i32)).collect::<Vec<_>>());
            count += 1;
        }
        if count > 0 {
            out.str(&format!("minecraft:{name}"));
            out.var(count);
            out.bytes(&body);
            registries += 1;
        }
    }
    p.w.var(registries);
    p.w.bytes(&out);
    Ok(())
}

fn put(b: &mut Vec<u8>, tag: &str, l: &[i32]) {
    b.str(tag);
    b.var(l.len() as i32);
    l.iter().for_each(|&n| b.var(n));
}

/// The first packet of play as 1.20.1 reads it: with all the registries.
pub(super) fn login_then(o: &mut Older, p: &mut Turn) -> DResult<bool> {
    let levels = (0..p.r.var()?).map(|_| p.r.str(32767)).collect::<DResult<Vec<_>>>()?;
    let numbers = [p.r.var()?, p.r.var()?, p.r.var()?];
    let (reduced, screen, _limited) = (p.r.bool()?, p.r.bool()?, p.r.bool()?);
    let (kind, name) = (p.r.var()?, p.r.str(32767)?);
    let kind = crate::data::java_registry("dimension_type").get(kind as usize).copied().unwrap_or("overworld");
    let (mode, before) = (p.r.var()?, p.r.var()?);
    let flat = p.r.bool()?;
    o.enter(name);
    o.spectates = mode == 3;
    p.w.u8(mode as u8);
    p.w.u8((before - 1) as i8 as u8);
    p.w.var(levels.len() as i32);
    levels.iter().for_each(|l| p.w.str(l));
    nbt(p.t, &Tag::Compound(registries::all(p.t)), &mut p.w);
    p.w.str(&format!("minecraft:{kind}"));
    p.w.str(name);
    p.w.i64_be(o.seed);
    numbers.iter().for_each(|&n| p.w.var(n));
    p.w.bool(reduced);
    p.w.bool(screen);
    p.w.bool(false); // no debug world
    p.w.bool(flat);
    p.opt(|p| {
        p.str()?;
        p.bytes(8).map(drop)
    })?;
    p.var()?;
    p.r.rest();
    Ok(true)
}
