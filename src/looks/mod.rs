//! Looks across editions: a resource pack that gives one edition's players the other's look
//! where the server's rules are the other's. The rules are one set for everyone (`[combat]`),
//! so what shows them should be too: under Java's rules a Bedrock player gets Java's attack
//! indicator, sweeps and damage hearts (`bedrock.rs`), and under Bedrock's a Java player gets
//! Bedrock's buttons, tooltips and water (`java.rs`).
//!
//! Mojang's pictures are not in this repository. The first start takes the few it needs from
//! Mojang (`vanilla::client`), and the packs are put together from the copies in the cache.
//! Without them the server runs all the same, and players see what they saw before.
//!
//! The packs are separate from the one plugins fill (`plugin::content`): this one is the same
//! on every Flint server of a version, so a player's game downloads it once.

pub mod bedrock;
pub mod java;

use crate::config::Config;
use crate::game::combat::Flavor;
use crate::plugin::content::{BedrockPack, JavaPack};
use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{LazyLock, OnceLock};
use tokio::sync::watch;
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
static JAVA: OnceLock<JavaPack> = OnceLock::new();
/// The look of this server, and whose numbers its weapons go by.
static STYLE: OnceLock<(Style, Flavor)> = OnceLock::new();

/// Whether the packs are put together, or will not be (`settled`).
static SETTLED: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::Sender::new(true));

/// Puts the packs this server needs together: at once, or `aside` on a thread of its own
/// (players wait for it in `settled`). The first time it reads a few pictures from the
/// network.
pub fn prepare(cfg: &Config, aside: bool) {
    let Ok((Some(style), _)) = cfg.looks.read(&cfg.combat) else { return };
    let _ = STYLE.set((style, cfg.combat.rules().map_or(Flavor::Java, |r| r.damage)));
    let build = match style {
        Style::Java if cfg.bedrock.enabled => prepare_bedrock,
        Style::Java => return,
        Style::Bedrock => prepare_java,
    };
    if !aside {
        return build();
    }
    SETTLED.send_replace(false);
    std::thread::Builder::new()
        .name("looks".into())
        .spawn(move || {
            build();
            SETTLED.send_replace(true);
        })
        .expect("a thread for the looks");
}

/// Waits until it is known which packs there are. Every player who logs in comes by here
/// before anything asks for a pack.
pub async fn settled() {
    let _ = SETTLED.subscribe().wait_for(|done| *done).await;
}

/// Whether this server gives everyone that edition's look.
pub fn is(style: Style) -> bool {
    STYLE.get().is_some_and(|s| s.0 == style)
}

/// Whose numbers the tooltips Java players see go by, where they are Bedrock's.
pub fn tooltips() -> Option<Flavor> {
    STYLE.get().filter(|s| s.0 == Style::Bedrock).map(|s| s.1)
}

fn prepare_java() {
    match java::build(&crate::vanilla::bedrock::picture) {
        Ok(pack) => {
            log::info!("Java players get Bedrock's look: a resource pack of {} KiB", pack.zip.len().div_ceil(1024));
            save("bedrock_on_java.zip", &pack.zip);
            let _ = JAVA.set(pack);
        }
        Err(e) => log::warn!("Java players do not get Bedrock's buttons and tooltips until the next start: {e}"),
    }
}

/// Kept on disk too, for a look inside.
fn save(name: &str, zip: &crate::memory::Cold) {
    let dir = folder();
    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(name), zip.read()?)) {
        log::debug!("cannot save the look's pack in {}: {e}", dir.display());
    }
}

fn prepare_bedrock() {
    let from = bedrock::Sources { texture: &crate::vanilla::client::texture, sample: &crate::vanilla::bedrock::sample, sound: &crate::vanilla::bedrock::sound };
    match bedrock::build(&from) {
        Ok((pack, parts)) => {
            log::info!("Bedrock players get Java's look: a resource pack of {} KiB", pack.zip.len().div_ceil(1024));
            save("java_on_bedrock.mcpack", &pack.zip);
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

/// The pack that gives Java clients Bedrock's look, if this server sends one.
pub fn java_pack() -> Option<&'static JavaPack> {
    JAVA.get()
}

/// What is in Bedrock's pack.
pub fn parts() -> bedrock::Parts {
    BEDROCK.get().map(|b| b.1).unwrap_or_default()
}

/// The players who have downloaded a pack (the look's, or the one that draws pictures), in a
/// file named for it: its id, then a line each. Only asked where players may decline it: a
/// client that says "ready" without having asked for the pack either has it from before or
/// does not want it.
fn takers_file(name: &str) -> PathBuf {
    folder().join(format!("{name}.players"))
}

pub fn has_taken(name: &str, pack: &BedrockPack, player: Uuid) -> bool {
    takers(&std::fs::read_to_string(takers_file(name)).unwrap_or_default(), pack.id).contains(&player)
}

pub fn note_taken(name: &str, pack: &BedrockPack, player: Uuid) {
    let file = takers_file(name);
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
