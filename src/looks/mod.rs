//! Looks across editions: a resource pack that gives one edition's players the other's look
//! where the server's rules are the other's. The rules are one set for everyone (`[combat]`),
//! so what shows them should be too: under Java's rules a Bedrock player gets Java's attack
//! indicator, sweeps and damage hearts (`bedrock.rs`).
//!
//! Mojang's pictures are not in this repository. The first start takes the few it needs from
//! Mojang (`vanilla::client`), and the packs are put together from the copies in the cache.
//! Without them the server runs all the same, and players see what they saw before.
//!
//! The packs are separate from the one plugins fill (`plugin::content`): this one is the same
//! on every Flint server of a version, so a player's game downloads it once.

pub mod bedrock;

use crate::config::Config;
use crate::plugin::content::BedrockPack;
use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use uuid::Uuid;

/// Whose look everyone gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Java,
    Bedrock,
}

/// Where a Bedrock player sees Java's attack indicator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwordPlace {
    /// Under the crosshair, as Java does unless told otherwise; beside the hotbar on touch
    /// controls without a crosshair.
    Auto,
    Crosshair,
    Hotbar,
}

static BEDROCK: OnceLock<(BedrockPack, bedrock::Parts)> = OnceLock::new();

/// Puts the packs this server needs together. Blocks: the first time it reads a few pictures
/// from the network.
pub fn prepare(cfg: &Config) {
    let Ok((Some(Style::Java), _)) = cfg.looks.read(&cfg.combat) else { return };
    if !cfg.bedrock.enabled {
        return;
    }
    let from = bedrock::Sources { texture: &crate::vanilla::client::texture, sample: &crate::vanilla::bedrock::sample, sound: &crate::vanilla::bedrock::sound };
    match bedrock::build(&from) {
        Ok((pack, parts)) => {
            log::info!("Bedrock players get Java's look: a resource pack of {} KiB", pack.zip.len().div_ceil(1024));
            // Kept on disk too, for a look inside.
            let dir = folder();
            let saved = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join("java_on_bedrock.mcpack"), &pack.zip));
            if let Err(e) = saved {
                log::debug!("cannot save the look's pack in {}: {e}", dir.display());
            }
            let _ = BEDROCK.set((pack, parts));
        }
        Err(e) => log::warn!("Bedrock players do not get Java's look until the next start: {e}"),
    }
}

fn folder() -> PathBuf {
    crate::vanilla::dir().join("looks")
}

/// The pack that gives Bedrock clients Java's look, if this server sends one.
pub fn bedrock_pack() -> Option<&'static BedrockPack> {
    BEDROCK.get().map(|b| &b.0)
}

/// What is in that pack.
pub fn parts() -> bedrock::Parts {
    BEDROCK.get().map(|b| b.1).unwrap_or_default()
}

/// The players who have downloaded the pack, in a file: its id, then a line each. Only asked
/// where players may decline it: a client that says "ready" without having asked for the pack
/// either has it from before or does not want it.
fn takers_file() -> PathBuf {
    folder().join("java_on_bedrock.players")
}

pub fn has_taken(pack: &BedrockPack, player: Uuid) -> bool {
    takers(&std::fs::read_to_string(takers_file()).unwrap_or_default(), pack.id).contains(&player)
}

pub fn note_taken(pack: &BedrockPack, player: Uuid) {
    let file = takers_file();
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    let same_pack = old.lines().next() == Some(&pack.id.to_string());
    if same_pack && takers(&old, pack.id).contains(&player) {
        return;
    }
    let written = std::fs::create_dir_all(folder()).and_then(|_| {
        let mut f = std::fs::OpenOptions::new().create(true).append(same_pack).write(true).truncate(!same_pack).open(&file)?;
        if !same_pack {
            writeln!(f, "{}", pack.id)?;
        }
        writeln!(f, "{player}")
    });
    if let Err(e) = written {
        log::debug!("cannot write {}: {e}", file.display());
    }
}

fn takers(text: &str, pack: Uuid) -> HashSet<Uuid> {
    let mut lines = text.lines();
    if lines.next() != Some(&pack.to_string()) {
        return HashSet::new();
    }
    lines.filter_map(|l| Uuid::parse_str(l).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_took_the_pack_counts_for_that_pack_only() {
        let (pack, other, a, b) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3), Uuid::from_u128(4));
        let text = format!("{pack}\n{a}\nbroken\n{b}\n");
        assert_eq!(takers(&text, pack), HashSet::from([a, b]));
        assert!(takers(&text, other).is_empty() && takers("", pack).is_empty());
    }
}
