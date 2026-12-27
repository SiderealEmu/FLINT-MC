//! Heads as things to carry. A head in the world gets its skin whenever somebody comes near (`bedrock::heads`), but the picture
//! of an item lies in the pack that Bedrock's game loads as its player joins. So the server has to know a head as it starts:
//! those that data packs give out, and those that were sent to Bedrock's players while it ran before, which it writes down.

use super::{BUILT_IN, Service, service, write_file};
use crate::bedrock::mannequin::{self, Lookup, Source};
use crate::game::ItemStack;
use crate::game::mob::decor::mannequin::read_profile;
use crate::skin::image::Image;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write;
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

/// So many skins have an item of their own at most.
const MOST: usize = 1024;
/// So long the start waits for skins that it does not have yet, and so many are fetched at a time.
const PATIENCE: Duration = Duration::from_secs(4);
const AT_ONCE: usize = 16;
/// So many heads one run of the server writes down at most.
const MOST_MET: usize = 4096;

/// The heads that were met, a line each: whose, and the skin's address; the newest last. And those that the server which runs
/// now has told of, which its successor in a live update has to tell of just so.
const MET: &str = "heads.txt";
const TOLD: &str = "heads-told.txt";

/// The heads that Bedrock's players are told of.
#[derive(Default)]
pub struct Known {
    /// Their skins, 64x64.
    pub pictures: Vec<Image>,
    /// Which of them it is, by whose head it is (`mannequin::whose`).
    pub whose: HashMap<String, usize>,
}

/// The profile of a stack that is a player's head with one.
pub fn profile(s: &ItemStack) -> Option<Lookup> {
    // (Whatever has the look of one shows the head of whom it names.)
    let looks_like_one = || s.component("item_model").and_then(crate::nbt::Tag::as_str).is_some_and(|m| matches!(m, "minecraft:player_head" | "player_head"));
    let profile = s.component("profile").filter(|_| s.info().name == "player_head" || looks_like_one())?;
    Some(mannequin::lookup(&*read_profile(profile)?, u8::MAX))
}

/// Those known at the start, once and for all. `given`: what data packs give out.
pub fn known(given: Vec<Lookup>) -> &'static Known {
    #[cfg(test)]
    if let Some(known) = tests::IN_TEST.get() {
        return known;
    }
    static KNOWN: OnceLock<Known> = OnceLock::new();
    KNOWN.get_or_init(|| service().filter(|s| s.java_to_bedrock()).map(|s| s.known_heads(given)).unwrap_or_default())
}

/// What was met since the start, and what of it still has to be looked up.
#[derive(Default)]
struct New {
    met: HashSet<String>,
    left: VecDeque<(String, Lookup)>,
    busy: bool,
}

/// A player on Bedrock is sent this head: from the next start on it looks like itself there.
pub fn met(s: &ItemStack) {
    static NEW: OnceLock<Mutex<New>> = OnceLock::new();
    let Some(service) = service().filter(|s| s.java_to_bedrock()) else { return };
    // (Those of plugins are known.)
    let Some(lookup) = profile(s).filter(|l| !matches!(l.source, Source::Own(_))) else { return };
    let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
    let Some(whose) = mannequin::whose(&lookup) else { return };
    let new = NEW.get_or_init(Default::default);
    let mut n = new.lock();
    if n.met.len() >= MOST_MET || !n.met.insert(whose.clone()) {
        return;
    }
    n.left.push_back((whose, lookup));
    if !std::mem::replace(&mut n.busy, true) {
        runtime.spawn_blocking(move || {
            loop {
                let mut n = new.lock();
                let Some((whose, lookup)) = n.left.pop_front() else { return n.busy = false };
                drop(n);
                if let Some(address) = service.head_fetched(&lookup) {
                    service.write_down(&whose, &address);
                }
            }
        });
    }
}

type Line = (String, String);

fn read(text: &str) -> Vec<Line> {
    text.lines().filter_map(|l| l.split_once(' ')).filter(|(a, b)| !a.is_empty() && !b.is_empty()).map(|(a, b)| (a.into(), b.into())).collect()
}

fn written(lines: &[Line]) -> Vec<u8> {
    lines.iter().map(|(whose, address)| format!("{whose} {address}\n")).collect::<String>().into_bytes()
}

/// Each head once, as it was met last, the newest first.
fn newest(lines: Vec<Line>) -> Vec<Line> {
    let mut seen = HashSet::new();
    let mut lines: Vec<Line> = lines.into_iter().rev().filter(|(whose, _)| seen.insert(whose.clone())).collect();
    lines.truncate(MOST);
    lines
}

impl Service {
    fn known_heads(&'static self, given: Vec<Lookup>) -> Known {
        let from = |file: &str| read(&std::fs::read_to_string(self.dir.join(file)).unwrap_or_default());
        if crate::upgrade::taking_over() {
            return self.pictures(from(TOLD));
        }
        let had = from(MET);
        let many = had.len();
        let met = newest(had);
        let addresses: HashMap<&str, &str> = met.iter().map(|(whose, address)| (whose.as_str(), address.as_str())).collect();
        // What data packs give out comes first: of those the look is known to be wanted.
        let mut seen = HashSet::new();
        let mut all: Vec<(String, Option<String>)> = Vec::new();
        let mut missing = Vec::new();
        for lookup in given {
            let Some(whose) = mannequin::whose(&lookup).filter(|w| all.len() < MOST && seen.insert(w.clone())) else { continue };
            let address = if mannequin::is_asked_for(&whose) { addresses.get(whose.as_str()).map(|a| a.to_string()) } else { Some(whose.clone()) };
            let address = address.filter(|a| self.has_texture(a));
            if address.is_none() {
                missing.push((all.len(), lookup));
            }
            all.push((whose, address));
        }
        let wanted = missing.len();
        let mut late = wanted;
        for (i, address) in self.heads_fetched(missing) {
            late -= 1;
            if mannequin::is_asked_for(&all[i].0) {
                self.write_down(&all[i].0, &address);
            }
            all[i].1 = Some(address);
        }
        if late > 0 {
            log::warn!(
                "{late} of the heads that data packs give out have a skin that could not be fetched yet; to Bedrock players they are plain heads until the server starts again"
            );
        }
        let mut lines: Vec<Line> = all.into_iter().filter_map(|(whose, address)| Some((whose, address?))).collect();
        lines.extend(met.iter().filter(|(whose, address)| !seen.contains(whose) && self.has_texture(address)).cloned());
        if many > 2 * MOST {
            write_file(&self.dir.join(MET), &written(&met.into_iter().rev().collect::<Vec<_>>()));
        }
        if !lines.is_empty() || self.dir.join(TOLD).exists() {
            write_file(&self.dir.join(TOLD), &written(&lines));
        }
        self.pictures(lines)
    }

    /// The pictures of these skins, each once.
    fn pictures(&self, lines: Vec<Line>) -> Known {
        let mut order: Vec<&str> = Vec::new();
        let mut at: HashMap<&str, usize> = HashMap::new();
        for (_, address) in &lines {
            if !at.contains_key(address.as_str()) && order.len() < MOST {
                at.insert(address, order.len());
                order.push(address);
            }
        }
        let read = crate::plugin::item_looks::in_parts(&order, &|address| self.whole_picture(address).ok());
        let mut known = Known::default();
        let places: Vec<Option<usize>> = read
            .into_iter()
            .map(|picture| {
                known.pictures.push(picture?);
                Some(known.pictures.len() - 1)
            })
            .collect();
        known.whose = lines.iter().filter_map(|(whose, address)| Some((whose.clone(), places[*at.get(address.as_str())?]?))).collect();
        known
    }

    /// Fetch skins that the start would like to have, as far as they come soon. The others go on coming, for the next one.
    fn heads_fetched(&'static self, missing: Vec<(usize, Lookup)>) -> Vec<(usize, String)> {
        let (many, until) = (missing.len(), Instant::now() + PATIENCE);
        let left = Arc::new(Mutex::new(missing.into_iter()));
        let (tell, told) = mpsc::channel();
        for _ in 0..many.min(AT_ONCE) {
            let (left, tell) = (left.clone(), tell.clone());
            let work = move || {
                loop {
                    let Some((i, lookup)) = left.lock().next() else { return };
                    if let Some(address) = self.head_fetched(&lookup) {
                        let _ = tell.send((i, address));
                    }
                }
            };
            if let Err(e) = std::thread::Builder::new().name("heads".into()).spawn(work) {
                log::debug!("no thread for heads: {e}");
            }
        }
        drop(tell);
        let mut out = Vec::new();
        while let Ok(one) = told.recv_timeout(until.saturating_duration_since(Instant::now())) {
            out.push(one);
        }
        out
    }

    /// Where a head's skin is from; it lies on the disk then. Blocks. (`None` as well if nobody knows whose it is.)
    fn head_fetched(&self, lookup: &Lookup) -> Option<String> {
        let address = mannequin::look(lookup)?.skin;
        if address.starts_with(BUILT_IN) && mannequin::is_asked_for(&mannequin::whose(lookup)?) {
            return None;
        }
        match self.texture(&address) {
            Ok(_) => Some(address),
            Err(e) => {
                log::debug!("the skin of a head: {e}");
                None
            }
        }
    }

    fn has_texture(&self, address: &str) -> bool {
        address.starts_with(BUILT_IN) || self.texture_url(address).is_some_and(|url| self.texture_file(&url).exists())
    }

    fn write_down(&self, whose: &str, address: &str) {
        let path = self.dir.join(MET);
        let line = || {
            std::fs::create_dir_all(&self.dir)?;
            std::fs::OpenOptions::new().create(true).append(true).open(&path)?.write_all(format!("{whose} {address}\n").as_bytes())
        };
        if let Err(e) = line() {
            log::debug!("skin cache: {}: {e}", path.display());
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        /// The heads known to a test.
        pub static IN_TEST: Cell<Option<&'static Known>> = const { Cell::new(None) };
    }

    #[test]
    fn heads_are_written_down_and_known_at_the_next_start() {
        let line = |a: &str, b: &str| (a.to_string(), b.to_string());
        let had = read("http://t/1 http://t/1\n@Friend http://t/2\n\nnonsense\n http://t/9\nhttp://t/1 http://t/1\n@Friend http://t/3\n");
        assert_eq!(had.len(), 4);
        // Each as it was met last, and those first.
        assert_eq!(newest(had), [line("@Friend", "http://t/3"), line("http://t/1", "http://t/1")]);
        let many: Vec<Line> = (0..MOST + 5).map(|n| line(&format!("@p{n}"), "http://t/1")).collect();
        let kept = newest(read(&String::from_utf8(written(&many)).unwrap()));
        assert_eq!((kept.len(), kept[0].0.as_str()), (MOST, "@p1028"));
    }

    #[test]
    fn whose_head_it_is() {
        let of = |text: &str| mannequin::whose(&profile(&crate::command::args::item_stack(text).unwrap())?);
        // {"textures":{"SKIN":{"url":"http://textures.minecraft.net/texture/abc"}}}
        let value = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvYWJjIn19fQ==";
        let own = format!("player_head[profile={{properties:[{{name:\"textures\",value:\"{value}\"}}]}}]");
        assert_eq!(of(&own).as_deref(), Some("http://textures.minecraft.net/texture/abc"));
        assert_eq!(of("player_head[profile=Friend]").as_deref(), Some("@friend"));
        assert_eq!(of("player_head[profile={id:[I;0,0,0,7]}]").as_deref(), Some("#00000000-0000-0000-0000-000000000007"));
        assert_eq!(of("player_head[profile={texture:\"entity/player/wide/kai\"}]").as_deref(), Some("minecraft:entity/player/wide/kai"));
        assert_eq!((of("player_head"), of("stick")), (None, None));
    }
}
