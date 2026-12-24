//! What a client is told before it plays: registries, tags, packs.

use super::turn::{NOTHING, Turn};
use super::*;
use crate::java::packets::{cb, sb};
use crate::net::buf::DResult;

pub(super) const REGISTRY_DATA: i32 = 7;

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
        if self.out == Phase::Configuration && id == cb::CFG_CODE_OF_CONDUCT {
            self.waiting.push_back((sb::CFG_ACCEPT_CODE_OF_CONDUCT, Vec::new()));
        }
    }

    /// The entries of a registry, by their names alone: the client has them in its own pack.
    fn registry(&mut self, p: &mut Turn) -> DResult<bool> {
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
            if p.r.bool()? {
                crate::game::item::read_nbt(&mut p.r)?;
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
                l.extend(p.t.exact(short, p.r.var()?));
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
pub(super) fn login_then(_o: &mut Older, _p: &mut Turn) -> DResult<bool> {
    Err(NOTHING)
}
