//! Cross-save: which Bedrock account belongs to which Java account. A linked Bedrock player
//! plays as the Java player (their UUID and name), so everything kept of a player is theirs on
//! both editions: the file with items and place, statistics, advancements, rights, scores.
//!
//! Neither edition's login says anything of the other's account, so players link theirs
//! themselves (`sim/cross_save.rs`). The links are in `linked-accounts.json`, next to `ops.json`.

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

pub const FILE: &str = "linked-accounts.json";

#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Account {
    pub uuid: Uuid,
    pub name: Arc<str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Link {
    pub java: Account,
    pub bedrock: Account,
}

/// Read by the connections and the game, changed by the game alone.
#[derive(Default)]
pub struct Links {
    on: AtomicBool,
    file: parking_lot::Mutex<Option<PathBuf>>,
    /// By the Bedrock account.
    list: parking_lot::RwLock<BTreeMap<Uuid, Link>>,
}

impl Links {
    /// Read the links kept in `dir`. `on`: the setting `cross_save`.
    pub fn load(&self, dir: &Path, on: bool) {
        let file = dir.join(FILE);
        let list = match std::fs::read(&file) {
            Ok(text) => read(&text).unwrap_or_else(|| {
                // (The next link would write over it.)
                let aside = file.with_extension("json.bad");
                log::error!("{} is not readable: nobody's accounts are linked. It is kept as {}", file.display(), aside.display());
                let _ = std::fs::rename(&file, &aside);
                BTreeMap::new()
            }),
            Err(_) => BTreeMap::new(),
        };
        *self.list.write() = list;
        *self.file.lock() = Some(file);
        self.set_on(on);
    }

    pub fn on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    pub fn set_on(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }

    /// Whom a Bedrock account plays as, if it is linked and cross-save is on.
    pub fn plays_as(&self, bedrock: Uuid) -> Option<Account> {
        if !self.on() {
            return None;
        }
        self.list.read().get(&bedrock).map(|l| l.java.clone())
    }

    /// The link an account is part of, whichever edition's it is.
    pub fn of(&self, uuid: Uuid) -> Option<Link> {
        let list = self.list.read();
        list.get(&uuid).or_else(|| list.values().find(|l| l.java.uuid == uuid)).cloned()
    }

    pub fn all(&self) -> Vec<Link> {
        self.list.read().values().cloned().collect()
    }

    /// At a door: what the machine behind it says.
    pub fn know(&self, all: Vec<Link>, on: bool) {
        *self.list.write() = all.into_iter().map(|l| (l.bedrock.uuid, l)).collect();
        self.set_on(on);
    }

    pub fn add(&self, link: Link) -> std::io::Result<()> {
        let mut list = self.list.write();
        let id = link.bedrock.uuid;
        list.insert(id, link);
        // A link that is not on the disk would be gone after a restart, and with it the save.
        self.save(&list).inspect_err(|_| _ = list.remove(&id))
    }

    pub fn remove(&self, bedrock: Uuid) -> std::io::Result<()> {
        let mut list = self.list.write();
        let Some(old) = list.remove(&bedrock) else { return Ok(()) };
        self.save(&list).inspect_err(|_| _ = list.insert(bedrock, old))
    }

    /// A Java player joined: Bedrock's goes by the name they have now.
    pub fn java_name(&self, java: Uuid, name: &str) {
        let mut list = self.list.write();
        let Some(l) = list.values_mut().find(|l| l.java.uuid == java && *l.java.name != *name) else { return };
        l.java.name = name.into();
        if let Err(e) = self.save(&list) {
            log::warn!("Could not save {FILE}: {e}");
        }
    }

    fn save(&self, list: &BTreeMap<Uuid, Link>) -> std::io::Result<()> {
        let Some(file) = self.file.lock().clone() else { return Ok(()) };
        let one = |a: &Account| json!({ "uuid": a.uuid.to_string(), "name": &*a.name });
        let all: Vec<Value> = list.values().map(|l| json!({ "java": one(&l.java), "bedrock": one(&l.bedrock) })).collect();
        crate::files::replace(&file, serde_json::to_string_pretty(&all)?.as_bytes())
    }
}

fn read(text: &[u8]) -> Option<BTreeMap<Uuid, Link>> {
    let one = |v: &Value| Some(Account { uuid: Uuid::parse_str(v.get("uuid")?.as_str()?).ok()?, name: v.get("name")?.as_str()?.into() });
    let all: Vec<Value> = serde_json::from_slice(text).ok()?;
    all.iter()
        .map(|v| {
            let l = Link { java: one(v.get("java")?)?, bedrock: one(v.get("bedrock")?)? };
            Some((l.bedrock.uuid, l))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(n: u128, name: &str) -> Account {
        Account { uuid: Uuid::from_u128(n), name: name.into() }
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flint-links-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn links_are_kept() {
        let dir = folder("kept");
        let links = Links::default();
        links.load(&dir, true);
        links.add(Link { java: account(1, "Ann"), bedrock: account(2, "Ann of B") }).unwrap();
        links.java_name(Uuid::from_u128(1), "Anna");
        let again = Links::default();
        again.load(&dir, true);
        assert_eq!(again.plays_as(Uuid::from_u128(2)), Some(account(1, "Anna")));
        assert_eq!(again.plays_as(Uuid::from_u128(1)), None, "a Java account plays as itself");
        assert_eq!(again.of(Uuid::from_u128(1)), again.of(Uuid::from_u128(2)));
        again.set_on(false);
        assert_eq!(again.plays_as(Uuid::from_u128(2)), None);
        again.set_on(true);
        again.remove(Uuid::from_u128(2)).unwrap();
        links.load(&dir, true);
        assert!(links.all().is_empty());
    }

    #[test]
    fn a_file_nobody_can_read_is_put_aside() {
        let dir = folder("bad");
        std::fs::write(dir.join(FILE), r#"[{"java": {"uuid": "what"}}]"#).unwrap();
        let links = Links::default();
        links.load(&dir, true);
        assert!(links.all().is_empty());
        assert!(!dir.join(FILE).exists() && dir.join("linked-accounts.json.bad").exists());
    }
}
