//! Plugin runtime tests against the example plugins in `plugin-sdk/examples`, with a mock
//! game. Build the plugins first:
//!   cd plugin-sdk && cargo build --release --target wasm32-wasip2 --workspace
//! Without them these tests are skipped, unless FLINT_REQUIRE_PLUGIN_TESTS is set (CI).

use super::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use crate::plugin::times::Spent;

fn wasm_dir() -> Option<PathBuf> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk/target/wasm32-wasip2/release");
    if ["hello", "showcase", "misbehave", "warden", "gems", "menus", "bank", "atlas", "staff", "flood", "herald", "arena", "bridge", "hunt", "scout", "duel"].iter().all(|n| d.join(format!("{n}.wasm")).is_file()) {
        return Some(d);
    }
    let how = "build the example plugins: cd plugin-sdk && cargo build --release --target wasm32-wasip2 --workspace";
    if std::env::var_os("FLINT_REQUIRE_PLUGIN_TESTS").is_some() {
        panic!("{how}");
    }
    eprintln!("skipped ({how})");
    None
}

/// An example plugin's file (None: they are not built).
pub(crate) fn built(plugin: &str) -> Option<PathBuf> {
    Some(wasm_dir()?.join(format!("{plugin}.wasm")))
}

/// A fresh plugins folder holding copies of the named example plugins.
fn folder(test: &str, plugins: &[&str]) -> Option<PathBuf> {
    let src = wasm_dir()?;
    let dir = std::env::temp_dir().join(format!("flint-plugins-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for p in plugins {
        std::fs::copy(src.join(format!("{p}.wasm")), dir.join(format!("{p}.wasm"))).unwrap();
    }
    Some(dir)
}

/// Where the tests keep the plugins' machine code: each is made once for all of them.
pub(crate) fn code_folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk/target/compiled-for-tests")
}

fn settings(folder: &Path) -> Settings {
    Settings { enabled: true, folder: folder.to_path_buf(), code_folder: code_folder(), max_memory_mb: 32, timeout_ms: 3000, ..Default::default() }
}

/// Settings for the real game with the named example plugins (None: they are not built).
pub(crate) fn settings_with(test: &str, plugins: &[&str]) -> Option<Settings> {
    Some(settings(&folder(test, plugins)?))
}

/// The named example plugins, loaded but not yet enabled, for tests of the real game (None:
/// they are not built).
pub(crate) fn load(test: &str, plugins: &[&str]) -> Option<Box<Runtime>> {
    let rt = Runtime::load(&settings(&folder(test, plugins)?)).expect("plugins load");
    Some(Box::new(rt))
}

fn start(folder: &Path, host: &mut Mock) -> Runtime {
    let mut rt = Runtime::load(&settings(folder)).expect("plugins load");
    rt.enable_all(host);
    rt
}

/// A plugin's data pack files come out of its content, each plugin's as a pack.
#[test]
fn world_files_are_collected() {
    let Some(dir) = folder("world-files", &["flood", "hello"]) else { return };
    let mut rt = Runtime::load(&settings(&dir)).expect("plugins load");
    let packs = rt.content().world_files;
    assert_eq!(packs.len(), 1, "hello brings none");
    assert_eq!((packs[0].id.as_str(), packs[0].name.as_str(), packs[0].files.len()), ("plugin/flood", "flood", 0));
    assert_eq!(packs[0].merges, [("minecraft/worldgen/noise_settings/overworld.json".to_string(), br#"{"sea_level": 100}"#.to_vec())]);
    assert!(content_differs(&mut rt).restart, "how high the sea is only counts at the start");
    // One that is switched off shapes no land.
    std::fs::write(dir.join("off.txt"), "flood\n").unwrap();
    let mut rt = Runtime::load(&settings(&dir)).expect("plugins load");
    assert_eq!(rt.content().world_files, []);
}

/// What a plugin's memory holds from a step of its start takes none of the server's own once that step
/// is done: at once while nobody is on, else in the next ticks.
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[test]
fn what_the_start_took_makes_way() {
    let Some(dir) = folder("start-memory", &["flood"]) else { return };
    for players in [vec![], vec![player(1, "Ana", Edition::Java)]] {
        let mut rt = Runtime::load(&settings(&dir)).expect("plugins load");
        rt.content();
        assert_eq!(rt.own_memory(), 0);
        let mut host = Mock { players, ..Default::default() };
        let alone = host.players.is_empty();
        rt.enable_all(&mut host);
        assert_eq!(rt.own_memory() == 0, alone);
        for _ in 0..200 {
            rt.put_away();
        }
        assert_eq!(rt.own_memory(), 0);
        // And they still know all they knew.
        assert_eq!(rt.content().world_files.len(), 1);
    }
}

fn player(id: i32, name: &str, edition: Edition) -> Player {
    Player {
        id,
        uuid: format!("00000000-0000-0000-0000-00000000000{id}"),
        name: name.into(),
        edition,
        location: at(0.5, -60.0, 0.5),
        game_mode: GameMode::Survival,
        health: 20.0,
        max_health: 20.0,
        food: 20,
        level: 0,
        op_level: 0,
        held_item: None,
        sneaking: false,
    }
}

fn at(x: f64, y: f64, z: f64) -> Location {
    Location { dimension: Dimension::Overworld, x, y, z, yaw: 0.0, pitch: 0.0 }
}

fn block(x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos { dimension: Dimension::Overworld, x, y, z }
}

fn stack(id: &str, count: u8) -> ItemStack {
    ItemStack { id: id.into(), count, name: None, lore: Vec::new(), enchantments: Vec::new(), damage: 0, components: None }
}

fn entity(id: i32, kind: &str, name: Option<&str>) -> Entity {
    Entity {
        id,
        uuid: format!("10000000-0000-0000-0000-0000000000{id:02}"),
        kind: kind.into(),
        location: at(4.5, -60.0, 0.5),
        health: 20.0,
        max_health: 20.0,
        name: name.map(Into::into),
        item: None,
    }
}

/// A game with a few players, which records what plugins do to it.
#[derive(Default)]
struct Mock {
    players: Vec<Player>,
    log: Vec<String>,
    blocks: HashMap<(i32, i32, i32), String>,
    inv: HashMap<i32, Vec<Option<ItemStack>>>,
    tag: Option<NameTag>,
    /// The forms shown, in order (a form's number is its place here, from 1).
    forms: Vec<(String, i32, Form)>,
    menus: Vec<(String, i32, ItemMenu)>,
    /// Permissions the owner set: (player, node, allowed). Anything else needs level 2.
    perms: Vec<(i32, String, bool)>,
    /// Models put into the world: (entity id, model, where).
    models: Vec<(i32, String, Location)>,
    /// Who sees pictures, and the last picture and map drawn.
    pack: Vec<i32>,
    picture: Option<ScreenPicture>,
    map: Vec<u32>,
    flight: HashMap<i32, Flight>,
    /// Items lying in the world: (entity id, stack, where).
    lying: Vec<(i32, ItemStack, Location)>,
    /// What a line meets, whoever draws it.
    ahead: Option<RayHit>,
    /// Where a player clicks.
    clicked: Option<BlockClick>,
    /// What blocks hold, by where they are.
    held: HashMap<(i32, i32, i32), Vec<Option<ItemStack>>>,
    /// Who gets the credit when someone dies.
    killer: Option<i32>,
    /// The number of a data pack's dimension, `mypack:moon`, if the world has it.
    moon: Option<u32>,
    /// The worlds plugins made.
    worlds: Vec<String>,
    /// Scores by objective and name, and who is on which team.
    scores: std::collections::BTreeMap<(String, String), i32>,
    teams: std::collections::BTreeMap<String, String>,
    /// The hour, for plugins that wait for days.
    now: u64,
    /// What jobs read of the world.
    land: Option<Arc<dyn jobs::Reads>>,
    /// How long the machine stands still whenever a plugin asks who the server is.
    still: Duration,
}

impl Mock {
    fn new() -> Mock {
        Mock { players: vec![player(1, "Steve", Edition::Java), player(2, "Alex", Edition::Bedrock)], moon: Some(3), ..Default::default() }
    }
    fn take(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }
    fn get(&self, id: i32) -> Option<Player> {
        self.players.iter().find(|p| p.id == id).cloned()
    }
}

impl Host for Mock {
    fn reads(&mut self) -> Option<Arc<dyn jobs::Reads>> {
        self.land.clone()
    }
    fn send_to_mod(&mut self, player: i32, channel: &str, data: Vec<u8>) -> Result<(), String> {
        self.log.push(format!("mod {player} {channel} {} bytes {:?}", data.len(), &data[..data.len().min(10)]));
        Ok(())
    }
    fn server_info(&self) -> ServerInfo {
        std::thread::sleep(self.still);
        ServerInfo {
            version: "9.9.9".into(),
            java_version: "26.4.1".into(),
            bedrock_version: "1.26.70".into(),
            max_players: 20,
            seed: 42,
            view_distance: 10,
            online_mode: false,
        }
    }
    fn create_world(&mut self, plugin: &str, w: &NewWorld) -> Result<Dimension, String> {
        let id = format!("{plugin}:{}", w.name);
        self.log.push(format!("world {id} {:?} {:?}", w.ground, w.seed));
        if !self.worlds.contains(&id) {
            self.worlds.push(id.clone());
        }
        Ok(Dimension::Other(50 + self.worlds.iter().position(|w| *w == id).unwrap() as u32))
    }
    fn remove_world(&mut self, plugin: &str, d: Dimension) -> Result<(), String> {
        let info = self.dimensions().into_iter().find(|i| i.dimension == d).ok_or("no such world")?;
        self.log.push(format!("{plugin} removes {}", info.id));
        self.worlds.retain(|w| *w != info.id);
        Ok(())
    }
    fn hold_chunks(&mut self, plugin: &str, chunks: &[ChunkPos]) -> Result<(), String> {
        self.log.push(format!("{plugin} holds {}", chunks.len()));
        Ok(())
    }
    fn release_chunks(&mut self, plugin: &str, chunks: &[ChunkPos]) {
        self.log.push(format!("{plugin} releases {}", chunks.len()));
    }
    fn fill_blocks(&mut self, from: BlockPos, to: BlockPos, block: &str) -> Result<u32, String> {
        self.log.push(format!("fill {} {} {} to {} {} {} {block}", from.x, from.y, from.z, to.x, to.y, to.z));
        Ok(1)
    }
    fn read_blocks(&mut self, from: BlockPos, to: BlockPos) -> Result<BlockArea, String> {
        let [width, height, depth] = [(from.x, to.x), (from.y, to.y), (from.z, to.z)].map(|(a, b)| a.abs_diff(b) + 1);
        let blocks = (0..width * height * depth).map(|i| (i % 7 == 0) as u16).collect();
        Ok(BlockArea { width, height, depth, palette: vec!["minecraft:air".into(), "minecraft:stone".into()], blocks, data: vec![(0, "{Items:[]}".into())] })
    }
    fn set_blocks(&mut self, at: BlockPos, area: &BlockArea, how: AreaPlacing) -> Result<u32, String> {
        let (n, names) = (area.blocks.iter().filter(|b| !area.palette[**b as usize].is_empty()).count(), area.palette.join(" "));
        self.log.push(format!("set {n} of {}x{}x{} at {} {} {} ({names}) {:?} {}", area.width, area.height, area.depth, at.x, at.y, at.z, how.turn, area.data.len()));
        Ok(n as u32)
    }
    fn copy_building(&mut self, from: BlockPos, to: BlockPos, _: bool) -> Result<Building, String> {
        let area = self.read_blocks(from, to)?;
        Ok(Building { area, entities: Vec::new(), offset: (0, 0, 0), name: String::new(), author: String::new(), unknown: Vec::new() })
    }
    fn place_building(&mut self, at: BlockPos, what: &Building, how: AreaPlacing) -> Result<u32, String> {
        self.set_blocks(at, &what.area, how)
    }
    fn dimensions(&self) -> Vec<DimensionInfo> {
        let moon = self.moon.map(|n| (Dimension::Other(n), "mypack:moon"));
        let made = self.worlds.iter().enumerate().map(|(i, w)| (Dimension::Other(50 + i as u32), w.as_str()));
        let info = |(dimension, id): (Dimension, &str)| DimensionInfo { dimension, id: id.into(), lowest: 0, highest: 255, skylight: true, ceiling: false, scale: 1.0 };
        [(Dimension::Overworld, "minecraft:overworld"), (Dimension::Nether, "minecraft:the_nether")].into_iter().chain(moon).chain(made).map(info).collect()
    }
    fn players(&self) -> Vec<Player> {
        self.players.clone()
    }
    fn player(&self, id: i32) -> Option<Player> {
        self.get(id)
    }
    fn find_player(&self, name: &str) -> Option<Player> {
        self.players.iter().find(|p| p.name.eq_ignore_ascii_case(name)).cloned()
    }
    fn known_player(&self, who: &str) -> Option<KnownPlayer> {
        let known = |uuid: &str, name: &str, online| KnownPlayer { uuid: uuid.into(), name: name.into(), online };
        match who.eq_ignore_ascii_case("Gone") {
            true => Some(known("gone", "Gone", None)),
            false => self.find_player(who).map(|p| known(&p.uuid, &p.name, Some(p.id))),
        }
    }
    fn away_player(&mut self, uuid: &str) -> Option<AwayPlayer> {
        let location = Location { x: -7.4, ..self.players[0].location };
        (uuid == "gone").then(|| AwayPlayer { uuid: uuid.into(), name: "Gone".into(), location, game_mode: GameMode::Survival, health: 20.0, food: 20, level: 9, last_seen: 86_400 })
    }
    fn open_away_items(&mut self, viewer: i32, uuid: &str, items: PlayerItems, can_change: bool) -> Result<(), String> {
        self.log.push(format!("peek {viewer} {uuid} {items:?} {can_change}"));
        Ok(())
    }
    fn move_away_player(&mut self, uuid: &str, to: Location) -> Result<(), String> {
        self.log.push(format!("{uuid} comes back at {} {} {}", to.x, to.y, to.z));
        Ok(())
    }
    fn has_permission(&self, id: i32, node: &str) -> bool {
        match self.perms.iter().find(|(p, n, _)| *p == id && n == node) {
            Some(&(_, _, allowed)) => allowed,
            None => self.get(id).is_some_and(|p| p.op_level >= 2),
        }
    }
    fn killer(&mut self, _id: i32) -> Option<i32> {
        self.killer
    }
    fn entity(&mut self, id: i32) -> Option<Entity> {
        self.get(id).map(|p| entity(id, "minecraft:player", Some(&p.name)))
    }
    fn broadcast(&mut self, msg: &str) {
        self.log.push(format!("broadcast {msg}"));
    }
    fn send_message(&mut self, id: i32, msg: &str) {
        self.log.push(format!("msg {id} {msg}"));
    }
    fn send_action_bar(&mut self, id: i32, msg: &str) {
        self.log.push(format!("bar {id} {msg}"));
    }
    fn send_title(&mut self, id: i32, title: &str, subtitle: &str, _times: [u32; 3]) {
        self.log.push(format!("title {id} {title} / {subtitle}"));
    }
    fn reply(&mut self, to: &CommandSender, msg: &str) {
        match to {
            CommandSender::Player(p) => self.send_message(p.id, msg),
            CommandSender::Console => self.log.push(format!("console {msg}")),
        }
    }
    fn refuse(&mut self, why: &str) {
        self.log.push(format!("refused: {why}"));
    }
    fn kick(&mut self, id: i32, reason: &str) {
        self.log.push(format!("kick {id} {reason}"));
    }
    fn teleport(&mut self, id: i32, to: Location) -> Result<i32, String> {
        let other = if let Dimension::Other(_) = to.dimension { format!(" in {:?}", to.dimension) } else { String::new() };
        self.log.push(format!("tp {id} {} {} {}{other}", to.x, to.y, to.z));
        Ok(id)
    }
    fn set_game_mode(&mut self, id: i32, mode: GameMode) {
        self.log.push(format!("mode {id} {mode:?}"));
    }
    fn set_flight(&mut self, id: i32, f: Flight) {
        self.log.push(format!("flight {id} {} {} {}", f.allowed, f.flying, f.speed));
        self.flight.insert(id, f);
    }
    fn flight(&self, id: i32) -> Option<Flight> {
        self.flight.get(&id).copied()
    }
    fn hold_still(&mut self, _: &str, id: i32, still: bool) {
        self.log.push(format!("still {id} {still}"));
    }
    fn hide_player(&mut self, id: i32, seen_by: Option<Viewers>) {
        self.log.push(format!("hide {id} {seen_by:?}"));
    }
    fn set_unnoticed_by(&mut self, id: i32, by: Onlookers) {
        self.log.push(format!("unnoticed {id} {by:?}"));
    }
    fn unnoticed_by(&self, _id: i32) -> Onlookers {
        Onlookers::MOBS
    }
    fn show_player(&mut self, id: i32) {
        self.log.push(format!("show {id}"));
    }
    fn ping(&self, id: i32) -> Option<u32> {
        (id == 1).then_some(42)
    }
    fn set_player_time(&mut self, id: i32, time: Option<PlayerTime>) {
        self.log.push(format!("time {id} {:?}", time.map(|t| (t.ticks, t.moving))));
    }
    fn set_player_weather(&mut self, id: i32, weather: Option<Weather>) {
        self.log.push(format!("weather {id} {weather:?}"));
    }
    fn set_on_fire(&mut self, id: i32, ticks: u32) -> bool {
        self.log.push(format!("fire {id} {ticks}"));
        true
    }
    fn set_frozen_ticks(&mut self, id: i32, ticks: u32) {
        self.log.push(format!("frost {id} {ticks}"));
    }
    fn set_list_name(&mut self, id: i32, name: Option<&str>) {
        self.log.push(format!("list name {id} {name:?}"));
    }
    fn set_list_order(&mut self, id: i32, order: i32) {
        self.log.push(format!("list order {id} {order}"));
    }
    fn set_name_tag(&mut self, id: i32, tag: Option<NameTag>) -> Result<(), String> {
        self.log.push(format!("name tag {id} {:?}", tag.as_ref().map(|t| (&*t.prefix, t.colour, t.hidden))));
        self.tag = tag;
        Ok(())
    }
    fn name_tag(&self, _id: i32) -> Option<NameTag> {
        self.tag.clone()
    }
    fn set_objective(&mut self, o: &Objective) -> Result<(), String> {
        self.log.push(format!("objective {} {} {} {}", o.name, o.display, o.criteria, o.hearts));
        Ok(())
    }
    fn remove_objective(&mut self, name: &str) -> bool {
        self.log.push(format!("no objective {name}"));
        self.scores.retain(|k, _| k.0 != name);
        true
    }
    fn show_objective(&mut self, place: ScorePlace, objective: Option<&str>) -> Result<(), String> {
        self.log.push(format!("show {objective:?} {place:?}"));
        Ok(())
    }
    fn set_score(&mut self, holder: &str, objective: &str, value: i32, add: bool) -> Result<i32, String> {
        let s = self.scores.entry((objective.into(), holder.into())).or_default();
        *s = if add { *s + value } else { value };
        self.log.push(format!("score {holder} {objective} {s}"));
        Ok(*s)
    }
    fn scores(&self, objective: &str) -> Vec<(String, i32)> {
        self.scores.iter().filter(|(k, _)| k.0 == objective).map(|(k, v)| (k.1.clone(), *v)).collect()
    }
    fn set_team(&mut self, t: &Team) -> Result<(), String> {
        self.log.push(format!("team {} {} {:?} {} {:?}", t.name, t.display, t.colour, t.friendly_fire, t.name_tags));
        Ok(())
    }
    fn remove_team(&mut self, name: &str) -> bool {
        self.log.push(format!("no team {name}"));
        self.teams.retain(|_, t| t != name);
        true
    }
    fn team_members(&self, name: &str) -> Vec<String> {
        self.teams.iter().filter(|(_, t)| *t == name).map(|(who, _)| who.clone()).collect()
    }
    fn join_team(&mut self, holder: &str, team: &str) -> Result<(), String> {
        self.log.push(format!("{holder} joins {team}"));
        self.teams.insert(holder.into(), team.into());
        Ok(())
    }
    fn set_server_list(&mut self, listing: Option<crate::game::Listing>) {
        self.log.push(format!("server list {:?}", listing.map(|l| (l.motd, l.hover))));
    }
    fn broadcast_parts(&mut self, parts: &[MessagePart]) {
        self.log.push(format!("broadcast {}", words::plain(parts)));
    }
    fn open_workstation(&mut self, id: i32, station: Workstation) -> Result<(), String> {
        self.log.push(format!("open {id} {station:?}"));
        Ok(())
    }
    fn open_inventory(&mut self, viewer: i32, owner: i32, items: PlayerItems, can_change: bool) -> Result<(), String> {
        if viewer == owner {
            return Err("that is your own".into());
        }
        self.log.push(format!("peek {viewer} {owner} {items:?} {can_change}"));
        Ok(())
    }
    fn open_disposal(&mut self, id: i32, title: &str, rows: u8) -> Result<(), String> {
        self.log.push(format!("disposal {id} {title} {rows}"));
        Ok(())
    }
    fn load_chunk(&mut self, chunk: ChunkPos) -> bool {
        self.log.push(format!("chunk {} {}", chunk.x, chunk.z));
        self.log.iter().filter(|l| l.starts_with("chunk")).count() > 1
    }
    fn set_health(&mut self, id: i32, health: f32) {
        self.log.push(format!("health {id} {health}"));
    }
    fn set_food(&mut self, id: i32, food: u8) {
        self.log.push(format!("food {id} {food}"));
    }
    fn give_item(&mut self, id: i32, item: &ItemStack) -> Result<(), String> {
        self.log.push(format!("give {id} {} {}", item.id, item.count));
        let inv = self.inv.entry(id).or_insert_with(|| vec![None; 41]);
        let slot = inv.iter_mut().find(|s| s.is_none()).ok_or("full")?;
        *slot = Some(item.clone());
        Ok(())
    }
    fn clicked(&self) -> Option<BlockClick> {
        self.clicked.clone()
    }
    fn take_item(&mut self, id: i32, item: &str, count: u32) -> u32 {
        let mut left = count;
        for slot in self.inv.entry(id).or_default().iter_mut() {
            let Some(s) = slot.as_mut().filter(|s| s.id == item) else { continue };
            let n = (s.count as u32).min(left);
            s.count -= n as u8;
            left -= n;
            if s.count == 0 {
                *slot = None;
            }
        }
        count - left
    }
    fn inventory(&self, id: i32) -> Vec<Option<ItemStack>> {
        self.inv.get(&id).cloned().unwrap_or_else(|| vec![None; 41])
    }
    fn set_slot(&mut self, id: i32, slot: u8, item: Option<&ItemStack>) -> Result<(), String> {
        let inv = self.inv.entry(id).or_insert_with(|| vec![None; 41]);
        *inv.get_mut(slot as usize).ok_or("no such slot")? = item.cloned();
        Ok(())
    }
    fn game_time(&self) -> u64 {
        self.now
    }
    fn get_block(&mut self, pos: BlockPos) -> String {
        self.blocks.get(&(pos.x, pos.y, pos.z)).cloned().unwrap_or_else(|| "minecraft:air".into())
    }
    fn set_block(&mut self, pos: BlockPos, block: &str) -> Result<(), String> {
        self.blocks.insert((pos.x, pos.y, pos.z), block.into());
        Ok(())
    }
    /// (Its crusher and the gauge are the only blocks here with a property.)
    fn set_block_property(&mut self, pos: BlockPos, name: &str, value: &str) -> Result<(), String> {
        if let Some(gauge) = self.blocks.get_mut(&(pos.x, pos.y, pos.z)).filter(|b| b.starts_with("rigging:gauge")) {
            *gauge = format!("rigging:gauge[facing=north,{name}={value}]");
            self.log.push(format!("{name}={value}"));
            return Ok(());
        }
        let block = self.blocks.get_mut(&(pos.x, pos.y, pos.z)).filter(|b| b.starts_with("gems:crusher")).ok_or("no such property")?;
        let new = format!("gems:crusher[{name}={value}]");
        if *block != new {
            *block = new;
            self.log.push(format!("{name}={value}"));
        }
        Ok(())
    }
    fn spawn_location(&self) -> Location {
        at(0.5, -60.0, 0.5)
    }
    fn redstone_power(&mut self, pos: BlockPos) -> u8 {
        if self.blocks.contains_key(&(pos.x, pos.y - 1, pos.z)) { 15 } else { 0 }
    }
    fn set_redstone_output(&mut self, pos: BlockPos, power: u8) -> Result<(), String> {
        self.log.push(format!("output {} {} {} {power}", pos.x, pos.y, pos.z));
        Ok(())
    }
    fn spawn_model(&mut self, model: &str, at: Location, pose: ModelPose) -> Result<i32, String> {
        let id = 700 + self.models.len() as i32;
        self.log.push(format!("model {id} {model} at {} {} {} pose {} {}", at.x, at.y, at.z, pose.x, pose.y));
        self.models.push((id, model.into(), at));
        Ok(id)
    }
    fn model_of(&mut self, id: i32) -> Option<String> {
        self.models.iter().find(|m| m.0 == id).map(|m| m.1.clone())
    }
    fn spin_model(&mut self, id: i32, axis: ModelAxis, degrees: f32) -> Result<(), String> {
        self.log.push(format!("spin {id} {axis:?} {degrees}"));
        Ok(())
    }
    fn play_animation(&mut self, id: i32, name: Option<&str>) -> Result<(), String> {
        self.log.push(format!("play {id} {name:?}"));
        Ok(())
    }
    fn entities_near(&mut self, center: Location, radius: f64) -> Vec<Entity> {
        let near = |l: &Location| (l.x - center.x).powi(2) + (l.y - center.y).powi(2) + (l.z - center.z).powi(2) <= radius * radius;
        let models = self.models.iter().filter(|m| near(&m.2)).map(|m| Entity { location: m.2, ..entity(m.0, "minecraft:item_display", None) });
        let items = self.lying.iter().filter(|i| near(&i.2)).map(|i| Entity { location: i.2, item: Some(i.1.clone()), ..entity(i.0, "minecraft:item", None) });
        models.chain(items).collect()
    }
    fn block_info(&mut self, block: &str) -> Option<BlockInfo> {
        let hardness = match block {
            "minecraft:stone" => 1.5,
            "minecraft:bedrock" => -1.0,
            "minecraft:air" => 0.0,
            _ => return None,
        };
        let air = block == "minecraft:air";
        let (tool, needs) = (Some(ToolKind::Pickaxe), ToolLevel::Wood);
        Some(BlockInfo { hardness, blast_resistance: 6.0, light: 0, tool, needs, solid: !air, full_cube: !air, replaceable: air })
    }
    fn show_cracks(&mut self, pos: BlockPos, progress: Option<f32>) -> Result<(), String> {
        self.log.push(format!("cracks {} {} {} {progress:.2?}", pos.x, pos.y, pos.z));
        Ok(())
    }
    fn break_block_as(&mut self, plugin: &str, player: i32, pos: BlockPos) -> Result<(), String> {
        self.log.push(format!("{plugin}: {player} breaks {} {} {}", pos.x, pos.y, pos.z));
        Ok(())
    }
    /// Every block drops itself.
    fn break_block(&mut self, pos: BlockPos, drops: bool) -> bool {
        self.log.push(format!("break {} {} {} {drops}", pos.x, pos.y, pos.z));
        let Some(block) = self.blocks.remove(&(pos.x, pos.y, pos.z)) else { return false };
        self.lying.push((800 + self.lying.len() as i32, stack(&block, 1), at(pos.x as f64 + 0.5, pos.y as f64 + 0.2, pos.z as f64 + 0.5)));
        true
    }
    /// A chest holds one of everything put into it.
    fn insert_item(&mut self, pos: BlockPos, item: &ItemStack, side: Option<Direction>) -> Result<Option<ItemStack>, String> {
        self.log.push(format!("insert {} {} {} {} {} {side:?}", pos.x, pos.y, pos.z, item.id, item.count));
        match self.blocks.get(&(pos.x, pos.y, pos.z)).map(String::as_str) {
            Some("minecraft:chest") => Ok(None),
            _ => Err("nothing there holds items".into()),
        }
    }
    fn extract_item(&mut self, pos: BlockPos, id: Option<&str>, count: u8, side: Option<Direction>) -> Result<Option<ItemStack>, String> {
        self.log.push(format!("extract {} {} {} {id:?} {count} {side:?}", pos.x, pos.y, pos.z));
        Ok(None)
    }
    fn container(&mut self, pos: BlockPos) -> Option<Vec<Option<ItemStack>>> {
        self.held.get(&(pos.x, pos.y, pos.z)).cloned()
    }
    fn set_container_slot(&mut self, pos: BlockPos, slot: u32, item: Option<&ItemStack>) -> Result<(), String> {
        self.log.push(format!("slot {slot} {}", item.map_or("-".into(), |i| format!("{} {}", i.id, i.count))));
        self.held.get_mut(&(pos.x, pos.y, pos.z)).ok_or("nothing there holds items")?[slot as usize] = item.cloned();
        Ok(())
    }
    fn set_item_entity(&mut self, id: i32, item: &ItemStack) -> Result<(), String> {
        self.log.push(format!("lying {id} {} {}", item.id, item.count));
        self.lying.retain(|i| i.0 != id || item.count > 0);
        Ok(())
    }
    fn lift_structure(&mut self, blocks: &[BlockPos], middle: BlockPos) -> Result<i32, String> {
        self.log.push(format!("lift {} round {} {} {}", blocks.len(), middle.x, middle.y, middle.z));
        Ok(600)
    }
    fn move_structure(&mut self, id: i32, to: Vec3, turn: Turn, ticks: u32) -> Result<(), String> {
        self.log.push(format!("send {id} to {} {} {} turned {:.2} {:.2} {:.2} {:.2} in {ticks}", to.x, to.y, to.z, turn.x, turn.y, turn.z, turn.w));
        Ok(())
    }
    fn land_structure(&mut self, id: i32) -> Result<(), String> {
        self.log.push(format!("land {id}"));
        if self.blocks.contains_key(&(0, 0, 0)) { Err("no room".into()) } else { Ok(()) }
    }
    fn structure(&mut self, id: i32) -> Option<Structure> {
        let at = Location { dimension: Dimension::Overworld, x: 0.0, y: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0 };
        (id == 600).then_some(Structure { at, turn: Turn { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }, moving: true, blocks: 3, solid: false, hoppers: false })
    }
    fn spawn_structure(&mut self, blocks: &[StructureBlock], at: Location) -> Result<i32, String> {
        self.log.push(format!("build {} at {} {} {}", blocks.len(), at.x, at.y, at.z));
        Ok(610)
    }
    fn drive_structure(&mut self, id: i32, motion: StructureMotion) -> Result<(), String> {
        self.log.push(format!("drive {id} by {} {} {}", motion.velocity.x, motion.velocity.y, motion.velocity.z));
        Ok(())
    }
    fn set_structure_clicks(&mut self, id: i32, blocks: &StructureClicks) -> Result<(), String> {
        let StructureClicks::These(these) = blocks else { return Err("all or none".into()) };
        self.log.push(format!("clicks {id} {:?}", these.iter().map(|p| (p.x, p.y, p.z)).collect::<Vec<_>>()));
        Ok(())
    }
    fn set_structure_solid(&mut self, id: i32, solid: bool) -> Result<(), String> {
        self.log.push(format!("solid {id} {solid}"));
        Ok(())
    }
    fn set_structure_hoppers(&mut self, id: i32, reach: bool) -> Result<(), String> {
        self.log.push(format!("hoppers {id} {reach}"));
        Ok(())
    }
    fn set_structure_block(&mut self, pos: StructurePos, block: Option<&str>) -> Result<(), String> {
        self.log.push(format!("change {} {} {} {} to {block:?}", pos.structure, pos.x, pos.y, pos.z));
        Ok(())
    }
    fn structure_container(&mut self, pos: StructurePos) -> Option<Vec<Option<ItemStack>>> {
        self.held.get(&(pos.x, pos.y, pos.z)).cloned()
    }
    fn structure_insert(&mut self, pos: StructurePos, item: &ItemStack, side: Option<Direction>) -> Result<Option<ItemStack>, String> {
        self.log.push(format!("load {} {} {} {} {} {side:?}", pos.x, pos.y, pos.z, item.id, item.count));
        self.held.insert((pos.x, pos.y, pos.z), vec![None, Some(item.clone())]);
        Ok(None)
    }
    fn structure_extract(&mut self, pos: StructurePos, id: Option<&str>, count: u8, side: Option<Direction>) -> Result<Option<ItemStack>, String> {
        self.log.push(format!("unload {} {} {} {id:?} {count} {side:?}", pos.x, pos.y, pos.z));
        Ok(self.held.remove(&(pos.x, pos.y, pos.z)).and_then(|slots| slots.into_iter().flatten().next()))
    }
    fn fluid(&mut self, pos: BlockPos) -> Option<Fluid> {
        let id = self.blocks.get(&(pos.x, pos.y, pos.z)).filter(|b| ["minecraft:water", "minecraft:lava"].contains(&b.as_str()))?;
        Some(Fluid { id: id.clone(), source: true, falling: false, height: 8.0 / 9.0, flow: Vec3 { x: 0.0, y: 0.0, z: -1.0 } })
    }
    fn take_fluid(&mut self, pos: BlockPos) -> Option<String> {
        let id = self.fluid(pos)?.id;
        self.log.push(format!("take {} {} {}", pos.x, pos.y, pos.z));
        self.blocks.remove(&(pos.x, pos.y, pos.z));
        Some(id)
    }
    fn place_fluid(&mut self, pos: BlockPos, fluid: &str) -> Result<bool, String> {
        self.log.push(format!("pour {fluid} {} {} {}", pos.x, pos.y, pos.z));
        let at = (pos.x, pos.y, pos.z);
        Ok(!self.blocks.contains_key(&at) && self.blocks.insert(at, fluid.into()).is_none())
    }
    fn eye_location(&mut self, id: i32) -> Option<Location> {
        let p = self.get(id)?.location;
        Some(Location { y: p.y + 1.62, ..p })
    }
    fn raycast(&mut self, start: Location, d: Vec3, distance: f64, stops: RayStops, ignore: Option<i32>) -> Option<RayHit> {
        let n = |v: f64| (v * 100.0).round() / 100.0 + 0.0;
        self.log.push(format!("ray from {} {} {} to {} {} {} for {distance}, {stops:?}, not {ignore:?}", start.x, start.y, start.z, n(d.x), n(d.y), n(d.z)));
        self.ahead.clone()
    }
    fn remove_entity(&mut self, id: i32) -> bool {
        self.log.push(format!("remove {id}"));
        self.models.retain(|m| m.0 != id);
        true
    }
    fn drop_item(&mut self, item: &ItemStack, at: Location) -> Result<i32, String> {
        self.log.push(format!("drop {} {} at {} {} {}", item.id, item.name.as_deref().unwrap_or("-"), at.x, at.y, at.z));
        Ok(900)
    }
    fn damage(&mut self, id: i32, amount: f32, _attacker: Option<i32>, kind: Option<&str>) -> Result<bool, String> {
        self.log.push(format!("hurt {id} by {amount}{}", kind.map(|k| format!(" ({k})")).unwrap_or_default()));
        Ok(true)
    }
    fn add_effect(&mut self, id: i32, effect: &Effect) -> bool {
        self.log.push(format!("effect {id} {} {}", effect.id, effect.amplifier));
        true
    }
    fn play_sound(&mut self, _category: Option<SoundCategory>, sound: &str, _at: Location, _volume: f32, _pitch: f32, only: Option<&[i32]>) {
        self.log.push(format!("sound {sound} {only:?}"));
    }
    fn stop_sound(&mut self, player: i32, sound: Option<&str>) {
        self.log.push(format!("quiet {player} {sound:?}"));
    }
    fn spawn_particle(&mut self, shown: Particles, _only: Option<&[i32]>) -> Result<(), String> {
        self.log.push(format!("particle {} x{}{}", shown.particle, shown.count, if shown.far { " from afar" } else { "" }));
        Ok(())
    }
    fn set_game_rule(&mut self, name: &str, value: Option<&str>, of: Option<Dimension>) -> Result<(), String> {
        self.log.push(format!("rule {name} {value:?} {of:?}"));
        Ok(())
    }
    fn set_time_of_day(&mut self, ticks: Option<u32>, of: Option<Dimension>) -> Result<(), String> {
        self.log.push(format!("time {ticks:?} {of:?}"));
        Ok(())
    }
    fn game_rule(&self, name: &str, _of: Option<Dimension>) -> Option<String> {
        (name == "keep_inventory").then(|| "false".into())
    }
    /// Grass at y 64 under glass at 65, all of one chunk; no other chunk was ever made.
    fn read_chunk(&mut self, c: ChunkPos) -> Option<ChunkBlocks> {
        (c.x == 0 && c.z == 0).then(|| ChunkBlocks {
            min_y: 64,
            palette: ["air", "grass_block[snowy=false]", "glass"].map(|b| format!("minecraft:{b}")).to_vec(),
            map_colors: vec![0, 0x7f_b238, 0],
            blocks: (0..4096).map(|i| if i < 256 { 1 } else if i < 512 { 2 } else { 0 }).collect(),
            light: vec![0xf0; 4096],
            surface: vec![65; 256],
            biomes: vec!["minecraft:plains".into()],
            surface_biomes: vec![0; 256],
        })
    }
    fn can_show_pictures(&self, id: i32) -> bool {
        self.pack.contains(&id)
    }
    fn show_picture(&mut self, plugin: &str, id: i32, name: &str, picture: &ScreenPicture) -> Result<(), String> {
        self.log.push(format!("picture {id} {plugin}/{name} {}x{}", picture.width, picture.height));
        self.picture = Some(picture.clone());
        Ok(())
    }
    fn hide_picture(&mut self, plugin: &str, id: i32, name: &str) {
        self.log.push(format!("hide {id} {plugin}/{name}"));
    }
    fn new_map(&mut self, plugin: &str) -> Result<i32, String> {
        self.log.push(format!("new map {plugin}"));
        Ok(7)
    }
    fn draw_map(&mut self, plugin: &str, map: i32, x: u8, y: u8, width: u8, pixels: &[u32]) -> Result<(), String> {
        self.log.push(format!("draw {plugin} {map} {x},{y} {width}"));
        self.map = pixels.to_vec();
        Ok(())
    }
    fn set_map_markers(&mut self, _plugin: &str, map: i32, markers: &[MapMarker]) -> Result<(), String> {
        self.log.push(format!("markers {map} {} {},{}", markers[0].icon, markers[0].x, markers[0].y));
        Ok(())
    }
    fn show_form(&mut self, plugin: &str, id: i32, form: Form) -> Result<u32, String> {
        self.forms.push((plugin.to_string(), id, form));
        Ok(self.forms.len() as u32)
    }
    fn close_form(&mut self, plugin: &str, id: i32) {
        self.log.push(format!("close form {plugin} {id}"));
    }
    fn show_menu(&mut self, plugin: &str, id: i32, menu: ItemMenu) -> Result<u32, String> {
        self.menus.push((plugin.to_string(), id, menu));
        Ok(100 + self.menus.len() as u32)
    }
    fn set_menu_item(&mut self, plugin: &str, id: i32, slot: u32, item: Option<ItemStack>) {
        self.log.push(format!("menu item {plugin} {id} {slot}: {}", item.map_or("nothing".into(), |i| format!("{} {}", i.id, i.name.unwrap_or_default()))));
    }
    fn close_menu(&mut self, plugin: &str, id: i32) {
        self.log.push(format!("close menu {plugin} {id}"));
    }
    fn set_boss_bar(&mut self, plugin: &str, id: i32, bar: &str, look: &BossBar) {
        self.log.push(format!("boss bar {plugin} {id} {bar}: {} {} {:?} {:?}", look.title, look.progress, look.color, look.style));
    }
    fn remove_boss_bar(&mut self, plugin: &str, id: i32, bar: &str) {
        self.log.push(format!("no boss bar {plugin} {id} {bar}"));
    }
    fn set_sidebar(&mut self, plugin: &str, id: i32, title: &str, lines: &[String]) {
        self.log.push(format!("sidebar {plugin} {id} {title}: {}", lines.join(" | ")));
    }
    fn clear_sidebar(&mut self, plugin: &str, id: i32) {
        self.log.push(format!("no sidebar {plugin} {id}"));
    }
    fn set_tab_list(&mut self, id: i32, header: &str, footer: &str) {
        self.log.push(format!("tab list {id} {header} / {footer}"));
    }
    fn show_toast(&mut self, id: i32, toast: &Toast) -> Result<(), String> {
        if toast.icon.as_deref() == Some("minecraft:nothing") {
            return Err("unknown item minecraft:nothing".into());
        }
        self.log.push(format!("toast {id} {} | {} | {}", toast.title, toast.message, toast.icon.as_deref().unwrap_or("-")));
        Ok(())
    }
    fn show_book(&mut self, id: i32, book: &Book) -> Result<(), String> {
        self.log.push(format!("book {id} {} by {}: {}", book.title, book.author, book.pages.join(" // ").replace('\n', "/")));
        Ok(())
    }
    fn run_command(&mut self, line: &str) -> Vec<String> {
        // One that takes long.
        if line == "locate structure rare" {
            std::thread::sleep(Duration::from_millis(600));
        }
        self.log.push(format!("run {line}"));
        Vec::new()
    }
    fn run_command_as(&mut self, id: i32, line: &str) {
        self.log.push(format!("run-as {id} {line}"));
    }
}

fn command<'a>(cmds: &'a [CommandInfo], name: &str) -> &'a CommandInfo {
    cmds.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no /{name}"))
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn plugins_handle_events_and_commands() {
    let Some(dir) = folder("events", &["hello", "showcase"]) else { return };
    let mut g = Mock::new();
    let mut rt = start(&dir, &mut g);
    assert_eq!(rt.list(), vec![("hello".into(), "0.1.0".into(), true), ("showcase".into(), "0.1.0".into(), true)]);

    // Commands: both plugins want /hello and the first one keeps it. Each also goes by its
    // plugin's name, and that is shown where it is needed.
    let cmds = rt.take_commands().expect("commands");
    let mut names: Vec<&str> = cmds.iter().filter(|c| c.shown).map(|c| c.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["ask", "hello", "kit", "later", "setblock-here", "showcase:hello", "spawn", "where", "whereami"]);
    assert_eq!(command(&cmds, "hello").plugin, 0);
    assert_eq!((command(&cmds, "hello:hello").plugin, command(&cmds, "showcase:hello").plugin, command(&cmds, "showcase:whereami").plugin), (0, 1, 1));
    assert_eq!(rt.notes(), ["hello and showcase both have the command /hello: it is hello's, and /showcase:hello is showcase's"]);
    // (A plugin hears its own name for it either way.)
    assert!(rt.on_command(&mut g, command(&cmds, "showcase:hello"), CommandSender::Console, &args(&["Alex"])));
    let said = g.take();
    assert!(said.len() == 1 && said[0].contains("Hello, Alex!"), "{said:?}");
    assert_eq!(command(&cmds, "setblock-here").op_level, 2);
    // A command that names a permission declares it, with the command's level as its default.
    assert_eq!(command(&cmds, "setblock-here").permission.as_deref(), Some("showcase.setblock"));
    assert_eq!(command(&cmds, "where").permission, None);
    let declared = rt.declared_permissions();
    assert_eq!(declared.keys().collect::<Vec<_>>(), ["showcase.setblock"]);
    assert_eq!((declared["showcase.setblock"].plugin.as_str(), declared["showcase.setblock"].level), ("showcase", 2));
    assert_eq!(command(&cmds, "where").description, "Show where you are");
    assert!(rt.take_commands().is_none(), "commands are sent again only when they change");

    // Join: both welcome the player, each in their own words, for either edition.
    let alex = g.get(2).unwrap();
    rt.on_join(&mut g, &alex);
    let log = g.take();
    assert!(log.contains(&"msg 2 §aWelcome, Alex! §7You joined from Bedrock Edition.".to_string()), "{log:?}");
    assert!(log.iter().any(|l| l.starts_with("msg 2 §aWelcome, Alex! §7You joined from Bedrock Edition (join #1)")), "{log:?}");
    assert!(log.contains(&"title 2 §6Hi Alex / Have fun".to_string()), "{log:?}");

    // Chat: cancelled, rewritten, or left alone.
    let steve = g.get(1).unwrap();
    assert_eq!(rt.on_chat(&mut g, &steve, "!psst".into()), None);
    assert_eq!(g.take(), ["msg 1 §7(only you can see this) psst"]);
    assert_eq!(rt.on_chat(&mut g, &steve, "oh darn".into()), Some(("oh d*rn".into(), None)));
    assert_eq!(rt.on_chat(&mut g, &steve, "hi".into()), Some(("hi".into(), None)));

    // Commands, from a player and from the console.
    assert!(rt.on_command(&mut g, command(&cmds, "hello"), CommandSender::Player(steve.clone()), &args(&[])));
    assert_eq!(g.take(), ["msg 1 §eHello, Steve!"]);
    assert!(rt.on_command(&mut g, command(&cmds, "hello"), CommandSender::Console, &args(&["Alex"])));
    assert_eq!(g.take(), ["console §eHello, Alex!"]);
    assert!(rt.on_command(&mut g, command(&cmds, "kit"), CommandSender::Player(steve.clone()), &[]));
    assert_eq!(g.take(), ["give 1 minecraft:diamond 3", "give 1 minecraft:bread 5", "msg 1 You now have 3 diamonds"]);
    assert!(rt.on_command(&mut g, command(&cmds, "whereami"), CommandSender::Console, &[]));
    assert_eq!(g.take(), ["console 2 player(s) online"]);
    assert!(rt.on_command(&mut g, command(&cmds, "spawn"), CommandSender::Player(steve.clone()), &[]));
    assert_eq!(g.take(), ["tp 1 0.5 -60 0.5", "msg 1 Whoosh!"]);
    // A command the plugin rejects (missing argument) shows its usage.
    assert!(!rt.on_command(&mut g, command(&cmds, "setblock-here"), CommandSender::Player(steve.clone()), &[]));
    assert!(rt.on_command(&mut g, command(&cmds, "setblock-here"), CommandSender::Player(steve.clone()), &args(&["minecraft:glass"])));
    assert_eq!(g.take(), ["msg 1 Now minecraft:glass"]);
    assert_eq!(g.blocks.get(&(0, -61, 0)).map(String::as_str), Some("minecraft:glass"));
    let sugg = rt.on_complete(&mut g, command(&cmds, "setblock-here"), CommandSender::Player(steve.clone()), &args(&["minecraft:g"]));
    assert_eq!(sugg, ["minecraft:stone", "minecraft:gold_block", "minecraft:glass"]);

    // Cancellable events.
    let p = block(3, -61, 0);
    assert!(!rt.on_block_break(&mut g, &steve, p, "minecraft:gold_block", None));
    assert_eq!(g.take(), ["bar 1 §cGold blocks are protected"]);
    assert!(rt.on_block_break(&mut g, &steve, p, "minecraft:stone", None));
    assert!(!rt.on_block_place(&mut g, &steve, p, "minecraft:tnt[unstable=false]", Direction::Up));
    assert!(rt.on_block_place(&mut g, &steve, p, "minecraft:stone", Direction::Up));
    assert_eq!(rt.on_damage(&mut g, &steve, 3.0, "minecraft:fall", None), None);
    assert_eq!(rt.on_damage(&mut g, &steve, 3.0, "minecraft:player_attack", Some(2)), Some(3.0));
    g.take();

    // Damage and catches a plugin changes.
    assert_eq!(rt.on_damage(&mut g, &steve, 3.0, "minecraft:cactus", None), Some(1.5));
    assert_eq!(rt.on_damage(&mut g, &steve, 0.0, "minecraft:cactus", None), Some(0.0), "half of nothing is no cancel");
    let bobber = at(4.0, -60.5, 0.5);
    let Catch::Other(caught) = rt.on_fish(&mut g, &steve, bobber, &stack("minecraft:cod", 1)) else { panic!() };
    assert_eq!((caught.id.as_str(), caught.count), ("minecraft:cooked_cod", 2));
    assert!(matches!(rt.on_fish(&mut g, &steve, bobber, &stack("minecraft:pufferfish", 1)), Catch::Nothing));
    assert_eq!(g.take(), ["bar 1 §eThe pufferfish got away"]);
    assert!(matches!(rt.on_fish(&mut g, &steve, bobber, &stack("minecraft:salmon", 1)), Catch::Keep));
    assert_eq!(rt.on_fish_wait(&mut g, &steve, bobber, 300), 150);
    assert_eq!(rt.on_fish_wait(&mut g, &steve, bobber, 1), 1, "never less than a tick");

    // Events no plugin handles stop being sent.
    assert!(rt.wanted().has(Ev::Move));
    let to = Location { x: 1.0, ..steve.location };
    assert!(rt.on_move(&mut g, &steve, steve.location, to));
    assert!(!rt.wanted().has(Ev::Move));
    assert!(rt.wanted().has(Ev::BlockBreak));

    // Timers run on the server's clock.
    assert!(!rt.has_timers());
    assert!(rt.on_command(&mut g, command(&cmds, "later"), CommandSender::Player(steve.clone()), &[]));
    assert!(rt.has_timers());
    g.take();
    rt.tick(&mut g);
    assert!(g.take().is_empty(), "not due yet");
    std::thread::sleep(Duration::from_millis(600));
    rt.tick(&mut g);
    assert_eq!(g.take(), ["msg 1 §bLater!"]);
    assert!(!rt.has_timers());

    // Plugins keep their data in their own folder.
    rt.disable_all(&mut g);
    assert_eq!(std::fs::read_to_string(dir.join("showcase/joins.txt")).unwrap(), "1");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn plugins_rule_on_entities_blocks_and_items() {
    let Some(dir) = folder("world", &["showcase", "warden"]) else { return };
    let mut g = Mock::new();
    let mut rt = start(&dir, &mut g);
    let cmds = rt.take_commands().expect("commands");
    let steve = g.get(1).unwrap();
    let alex = g.get(2).unwrap();
    g.take();

    // Logins: refused with the plugin's reason, for either edition.
    let (why, _) = rt.on_login(&mut g, "Griefer99", "u-1", Edition::Bedrock, Some("10.0.0.9"));
    assert_eq!(why.as_deref(), Some("The warden does not let griefers in"));
    assert_eq!(rt.on_login(&mut g, "Alex", "u-2", Edition::Java, None), (None, false));
    // (Who hears of logins has seen the addresses, and the owner reads that.)
    let seen: Vec<(String, bool)> = rt.standings().into_iter().map(|p| (p.info.id, p.done.has(powers::Power::Addresses))).collect();
    assert!(seen.contains(&("warden".into(), true)), "{seen:?}");

    // Any command a player types, vanilla ones too.
    assert!(!rt.on_player_command(&mut g, &steve, "me likes spam"));
    assert_eq!(g.take(), ["msg 1 §cThe warden frowns at spam"]);
    assert!(rt.on_player_command(&mut g, &steve, "me waves"));

    // Items.
    assert!(!rt.on_drop_item(&mut g, &steve, &stack("minecraft:bedrock", 1)));
    assert_eq!(g.take(), ["bar 1 §cBedrock stays with you"]);
    assert!(rt.on_drop_item(&mut g, &steve, &stack("minecraft:stone", 64)));
    assert!(!rt.on_pickup_item(&mut g, &alex, &stack("minecraft:barrier", 1), 77));
    assert!(rt.on_pickup_item(&mut g, &alex, &stack("minecraft:stone", 1), 78));
    assert!(!rt.on_consume(&mut g, &alex, &stack("minecraft:rotten_flesh", 1)));
    assert_eq!(g.take(), ["msg 2 §cBetter not eat that"]);
    assert!(rt.on_consume(&mut g, &alex, &stack("minecraft:bread", 1)));
    assert!(!rt.on_swap_hands(&mut g, &alex));
    assert_eq!(g.take(), ["msg 2 §bWarden menu: /home /pet /heal /report"]);
    rt.on_toggle_sneak(&mut g, &steve, true);
    rt.on_toggle_sneak(&mut g, &steve, false);
    assert_eq!(g.take(), ["bar 1 Sneaking"]);

    // Game modes: only operators may spectate.
    assert!(!rt.on_game_mode_change(&mut g, &steve, GameMode::Spectator));
    assert!(rt.on_game_mode_change(&mut g, &steve, GameMode::Creative));
    assert!(rt.on_game_mode_change(&mut g, &Player { op_level: 4, ..steve.clone() }, GameMode::Spectator));
    g.take();
    rt.on_change_dimension(&mut g, &Player { location: Location { dimension: Dimension::Nether, ..steve.location }, ..steve.clone() }, Dimension::Overworld);
    assert_eq!(g.take(), ["msg 1 You went from overworld to the_nether"]);

    // Entities: spawning, damage and death.
    assert!(!rt.on_entity_spawn(&mut g, &entity(10, "minecraft:creeper", None)));
    assert!(rt.on_entity_spawn(&mut g, &entity(11, "minecraft:zombie", None)));
    let pet = entity(12, "minecraft:wolf", Some("Steve's pet"));
    assert_eq!(rt.on_entity_damage(&mut g, &pet, 4.0, "minecraft:player_attack", Some(2)), None);
    assert_eq!(g.take(), ["bar 2 §cPets cannot be hurt"]);
    assert_eq!(rt.on_entity_damage(&mut g, &entity(11, "minecraft:zombie", None), 4.0, "minecraft:player_attack", Some(2)), Some(4.0));
    assert_eq!(rt.on_entity_damage(&mut g, &entity(11, "minecraft:iron_golem", None), 4.0, "minecraft:player_attack", Some(2)), Some(1.0));
    // The warden, which wants to be asked first, sees the whole hit and lets no scratch
    // through; then the showcase halves what a cactus does.
    assert_eq!(rt.on_damage(&mut g, &steve, 4.0, "minecraft:cactus", None), Some(2.0));
    assert_eq!(rt.on_damage(&mut g, &steve, 1.0, "minecraft:cactus", None), Some(0.5));
    assert_eq!(rt.on_damage(&mut g, &steve, 0.5, "minecraft:cactus", None), None);
    assert_eq!(rt.on_damage(&mut g, &steve, 1.0, "minecraft:generic", None), Some(1.0));
    assert!(rt.on_interact_entity(&mut g, &steve, &pet, Hand::MainHand));
    assert_eq!(g.take(), ["bar 1 §aSteve's pet is happy to see you"]);
    rt.on_entity_death(&mut g, &entity(11, "minecraft:zombie", None), Some(2));
    assert_eq!(g.take(), ["msg 2 §6Bounty for the zombie", "drop minecraft:emerald §aBounty at 4.5 -60 0.5"]);
    rt.on_entity_death(&mut g, &entity(13, "minecraft:cow", None), None);
    assert!(g.take().is_empty());

    // Explosions: TNT keeps the blocks, the rest goes ahead.
    let tnt = entity(14, "minecraft:tnt", None);
    assert_eq!(rt.on_explode(&mut g, at(0.5, -60.0, 0.5), 4.0, Some(&tnt)), Blast::KeepBlocks);
    assert_eq!(rt.on_explode(&mut g, at(0.5, -60.0, 0.5), 3.0, Some(&entity(10, "minecraft:creeper", None))), Blast::Allow);
    assert_eq!(rt.on_explode(&mut g, at(0.5, -60.0, 0.5), 5.0, None), Blast::Allow);

    // Blocks changing by themselves: fire does not spread, liquids stay off gold.
    let p = block(8, -60, 8);
    assert!(!rt.on_block_change(&mut g, None, p, "minecraft:air", "minecraft:fire[age=0]", BlockCause::RandomTick));
    assert!(rt.on_block_change(&mut g, None, p, "minecraft:air", "minecraft:fire[age=0]", BlockCause::Other));
    assert!(rt.on_block_change(&mut g, None, p, "minecraft:air", "minecraft:water[level=7]", BlockCause::Fluid));
    g.blocks.insert((8, -61, 8), "minecraft:gold_block".into());
    assert!(!rt.on_block_change(&mut g, None, p, "minecraft:air", "minecraft:water[level=7]", BlockCause::Fluid));

    // Pistons do not move emerald blocks; dispensers keep their TNT.
    g.blocks.insert((9, -60, 8), "minecraft:emerald_block".into());
    assert!(!rt.on_piston(&mut g, p, Direction::East, true, &[block(9, -60, 8), block(10, -60, 8)]));
    assert!(rt.on_piston(&mut g, p, Direction::East, true, &[block(10, -60, 8)]));
    assert!(rt.on_piston(&mut g, p, Direction::West, false, &[]));
    assert!(!rt.on_dispense(&mut g, p, &stack("minecraft:tnt", 1)));
    assert!(rt.on_dispense(&mut g, p, &stack("minecraft:arrow", 1)));
    // Projectiles hitting things, chunks coming and going.
    rt.on_projectile_hit(&mut g, &entity(15, "minecraft:arrow", None), Some(1), &ProjectileHit::Block(p));
    rt.on_projectile_hit(&mut g, &entity(16, "minecraft:snowball", None), Some(1), &ProjectileHit::Entity(entity(11, "minecraft:zombie", None)));
    let c = ChunkPos { dimension: Dimension::Overworld, x: 3, z: -2 };
    rt.on_chunk_load(&mut g, c, true);
    rt.on_chunk_load(&mut g, ChunkPos { x: 4, ..c }, false);
    rt.on_chunk_unload(&mut g, c);
    // Portals: dropped items stay on this side.
    assert!(!rt.on_portal(&mut g, &entity(17, "minecraft:item", None), Dimension::Nether));
    assert!(rt.on_portal(&mut g, &entity(1, "minecraft:player", Some("Steve")), Dimension::Nether));
    // Signs and books.
    let lines = args(&["oh darn", "", "darn it", "fine"]);
    assert_eq!(rt.on_sign_change(&mut g, &steve, p, true, lines), Some(args(&["oh d*rn", "", "d*rn it", "fine"])));
    assert_eq!(rt.on_sign_change(&mut g, &steve, p, false, args(&["hello", "", "", ""])), Some(args(&["hello", "", "", ""])));
    assert!(!rt.on_book_sign(&mut g, &alex, "My Secret Diary", &args(&["dear diary"])));
    assert_eq!(g.take(), ["msg 2 §cSecrets stay unsigned"]);
    assert!(rt.on_book_sign(&mut g, &alex, "Stories", &args(&["once upon a time"])));

    assert!(rt.on_command(&mut g, command(&cmds, "counters"), CommandSender::Player(steve.clone()), &[]));
    assert_eq!(g.take(), ["msg 1 spawns=1 deaths=2 hits=2 pistons=2 chunks=2/1 changes: fluid=2 other=1 random-tick=1"]);

    // Events nobody handles stop being asked about, one by one.
    assert!(rt.wanted().has(Ev::BlockChange));
    assert!(rt.wanted().has(Ev::Move));
    assert!(rt.on_move(&mut g, &steve, steve.location, at(1.0, -60.0, 0.5)));
    assert!(!rt.wanted().has(Ev::Move));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn plugins_bring_their_own_items() {
    let Some(dir) = folder("items", &["gems", "hello"]) else { return };
    let mut rt = Runtime::load(&settings(&dir)).expect("plugins load");

    // What the plugins add is asked before they are enabled, with no server there yet.
    let declared = rt.content();
    let names: Vec<(&str, &str, &str)> = declared.items.iter().map(|(plugin, it)| (plugin.as_str(), it.name.as_str(), it.display_name.as_str())).collect();
    assert_eq!(
        names,
        [
            ("gems", "ruby", "Ruby"),
            ("gems", "wand", "Magic Wand"),
            ("gems", "ruby_pickaxe", "Ruby Pickaxe"),
            ("gems", "ruby_axe", "Ruby Axe"),
            ("gems", "ruby_sword", "Ruby Sword"),
            ("gems", "ruby_helmet", "Ruby Helmet"),
            ("gems", "ruby_shield", "Ruby Shield"),
            ("gems", "ruby_crown", "Ruby Crown"),
            ("gems", "candied_ruby", "Candied Ruby"),
            ("gems", "ruby_bow", "Ruby Bow"),
            ("gems", "ruby_upgrade", "Ruby Upgrade"),
            ("gems", "ruby_tonic", "Ruby Tonic"),
            ("gems", "strong_ruby_tonic", "Strong Ruby Tonic")
        ]
    );
    // It changes three of the game's loot tables (or folders of them).
    let tables: Vec<&str> = declared.loot.iter().map(|(_, c)| c.table.as_str()).collect();
    assert_eq!(tables, ["minecraft:chests/*", "minecraft:chests/buried_treasure", "minecraft:entities/zombie"]);
    // It puts ore into the overworld's stone and into netherrack, and pillars on the End.
    let land = super::land::check(declared.land.clone());
    let land: Vec<(&str, &str, usize, &str)> = land.iter().map(|l| (l.id.as_str(), l.dim.as_str(), l.step, l.feature["feature"]["type"].as_str().or(l.feature["feature"].as_str()).unwrap())).collect();
    assert_eq!(
        land,
        [
            ("gems:ruby_ore", "minecraft:overworld", 6, "minecraft:ore"),
            ("gems:nether_ruby_ore", "minecraft:the_nether", 6, "minecraft:ore"),
            ("gems:ruby_beds", "minecraft:overworld", 6, "flint:layered_ore"),
            ("gems:ruby_pillar", "minecraft:the_end", 9, "minecraft:block_column"),
            ("gems:ruby_roses", "minecraft:overworld", 9, "minecraft:simple_block"),
            ("gems:ruby_trees", "minecraft:overworld", 9, "gems:ruby_tree")
        ]
    );
    // and its blocks: an ore that drops rubies to an iron pickaxe, a block that glows
    let blocks: Vec<(&str, &str, BlockMaterial, f32, u8, ToolLevel)> =
        declared.blocks.iter().map(|(_, b)| (b.name.as_str(), b.display_name.as_str(), b.material, b.hardness, b.light, b.needs)).collect();
    assert_eq!(
        blocks,
        [
            ("ruby_ore", "Ruby Ore", BlockMaterial::Stone, 3.0, 0, ToolLevel::Iron),
            ("ruby_block", "Block of Ruby", BlockMaterial::Metal, 5.0, 6, ToolLevel::Stone),
            ("ruby_pillar", "Ruby Pillar", BlockMaterial::Stone, 1.5, 0, ToolLevel::Hand),
            ("gem_cutter", "Gem Cutter", BlockMaterial::Metal, 5.0, 0, ToolLevel::Hand),
            ("ruby_grate", "Ruby Grate", BlockMaterial::Metal, 5.0, 0, ToolLevel::Hand),
            ("drive_shaft", "Drive Shaft", BlockMaterial::Metal, 2.0, 0, ToolLevel::Hand),
            ("ruby_rod", "Ruby Rod", BlockMaterial::Metal, 0.5, 14, ToolLevel::Hand),
            ("pedestal", "Pedestal", BlockMaterial::Stone, 1.5, 0, ToolLevel::Hand),
            ("crusher", "Gem Crusher", BlockMaterial::Stone, 3.5, 0, ToolLevel::Wood),
            ("wind_rose", "Wind Rose", BlockMaterial::Stone, 1.5, 0, ToolLevel::Hand),
            ("ruby_rose", "Ruby Rose", BlockMaterial::Stone, 0.0, 3, ToolLevel::Hand),
            ("ruby_rose_bush", "Ruby Rose Bush", BlockMaterial::Stone, 0.0, 5, ToolLevel::Hand),
            ("ruby_wheat", "Ruby Seeds", BlockMaterial::Stone, 0.0, 0, ToolLevel::Hand),
            ("ruby_bricks", "Ruby Bricks", BlockMaterial::Stone, 2.0, 0, ToolLevel::Wood),
            ("ruby_brick_stairs", "Ruby Brick Stairs", BlockMaterial::Stone, 2.0, 0, ToolLevel::Wood),
            ("ruby_brick_slab", "Ruby Brick Slab", BlockMaterial::Stone, 2.0, 0, ToolLevel::Wood),
            ("ruby_door", "Ruby Door", BlockMaterial::Metal, 5.0, 0, ToolLevel::Hand),
            ("ruby_trapdoor", "Ruby Trapdoor", BlockMaterial::Metal, 5.0, 0, ToolLevel::Hand),
            ("ruby_gate", "Ruby Gate", BlockMaterial::Wood, 2.0, 0, ToolLevel::Hand),
            ("ruby_fence", "Ruby Fence", BlockMaterial::Wood, 2.0, 0, ToolLevel::Hand),
            ("ruby_brick_wall", "Ruby Brick Wall", BlockMaterial::Stone, 2.0, 0, ToolLevel::Wood),
            ("ruby_pane", "Ruby Pane", BlockMaterial::Stone, 0.3, 0, ToolLevel::Hand),
            ("ruby_rug", "Ruby Rug", BlockMaterial::Wool, 0.1, 0, ToolLevel::Hand),
            ("ruby_plate", "Ruby Pressure Plate", BlockMaterial::Stone, 0.5, 0, ToolLevel::Hand),
            ("ruby_rail", "Ruby Rail", BlockMaterial::Metal, 0.7, 0, ToolLevel::Hand),
            ("ruby_booster", "Ruby Powered Rail", BlockMaterial::Metal, 0.7, 0, ToolLevel::Hand),
            ("ruby_log", "Ruby Log", BlockMaterial::Wood, 2.0, 0, ToolLevel::Hand),
            ("ruby_leaves", "Ruby Leaves", BlockMaterial::Leaves, 0.2, 0, ToolLevel::Hand),
            ("ruby_sapling", "Ruby Sapling", BlockMaterial::Stone, 0.0, 0, ToolLevel::Hand)
        ]
    );
    // the pillar lies along an axis as a log does; the cutter faces the player, with a front
    assert_eq!((declared.blocks[2].1.turns, declared.blocks[3].1.turns), (BlockTurn::Axis, BlockTurn::Facing));
    assert_eq!(
        declared.blocks.iter().map(|(_, b)| b.look).collect::<Vec<_>>(),
        [
            BlockLook::Solid,
            BlockLook::Solid,
            BlockLook::Solid,
            BlockLook::Solid,
            BlockLook::SeeThrough,
            BlockLook::Unseen,
            BlockLook::Solid,
            BlockLook::Solid,
            BlockLook::Solid,
            BlockLook::Solid,
            BlockLook::SeeThrough,
            BlockLook::SeeThrough,
            BlockLook::SeeThrough,
            BlockLook::Solid,
            BlockLook::Solid,
            BlockLook::Solid,
            BlockLook::SeeThrough,
            BlockLook::SeeThrough,
            BlockLook::SeeThrough,
            BlockLook::SeeThrough,
            // (That of the bricks: one that is no full cube lets light through all the same.)
            BlockLook::Solid,
            BlockLook::SeeThrough,
            BlockLook::SeeThrough,
            BlockLook::SeeThrough,
            BlockLook::SeeThrough,
            BlockLook::SeeThrough,
            BlockLook::Solid,
            BlockLook::SeeThrough,
            BlockLook::SeeThrough
        ]
    );
    // the log is one to the game's rules, and the trees come as a data pack's files
    let [leaves, sapling] = [&declared.blocks[27].1, &declared.blocks[28].1];
    assert!(leaves.decays && matches!(&leaves.drops, BlockDrops::Several(d) if d.iter().map(|d| d.chance).eq([Some(0.05), Some(0.01)])));
    let trees = sapling.sapling.as_ref().unwrap();
    assert_eq!((trees.trees.len(), trees.big_trees.len(), trees.one_in, trees.light, trees.bone_meal), (1, 1, 14, 9, true));
    let files: Vec<_> = declared.world_files.iter().flat_map(|p| p.files.keys()).collect();
    assert_eq!(files, ["gems/worldgen/feature/big_ruby_tree.json", "gems/worldgen/feature/ruby_tree.json", "minecraft/tags/block/logs_that_burn.json", "minecraft/tags/item/logs_that_burn.json"]);
    assert_eq!(declared.world_files[0].files["minecraft/tags/block/logs_that_burn.json"].read().unwrap(), br#"{"values":["gems:ruby_log"]}"#);
    assert_eq!(
        declared.blocks[4..8].iter().map(|(_, b)| (b.shape, b.model.as_deref())).collect::<Vec<_>>(),
        [(BlockShape::Cube, None), (BlockShape::Rod, Some("shaft")), (BlockShape::Rod, None), (BlockShape::Slab, Some("pedestal"))]
    );
    // the bricks come with stairs and a slab of the same make, and the recipes for those
    assert_eq!(declared.blocks[13..16].iter().map(|(_, b)| b.shape).collect::<Vec<_>>(), [BlockShape::Cube, BlockShape::Stairs, BlockShape::Halves]);
    assert!(declared.blocks[13..16].iter().all(|(_, b)| b.texture == declared.blocks[13].1.texture));
    // a door of two pictures, a trapdoor only redstone opens and a gate
    assert_eq!(
        declared.blocks[16..26].iter().map(|(_, b)| (b.shape, b.redstone_only, b.top.is_some(), b.waterlogs)).collect::<Vec<_>>(),
        [
            (BlockShape::Door, false, true, false),
            (BlockShape::Trapdoor, true, false, true),
            (BlockShape::Gate, false, false, false),
            // and a fence, a wall of the bricks and a pane with a picture for its edge
            (BlockShape::Fence, false, false, true),
            (BlockShape::Wall, false, false, true),
            (BlockShape::Pane, false, true, true),
            // and what lies flat
            (BlockShape::Thin, false, false, false),
            (BlockShape::MobPlate, false, true, false),
            (BlockShape::Rail, false, true, true),
            (BlockShape::PoweredRail, false, true, true)
        ]
    );
    for (name, count) in [("ruby_brick_stairs", 4), ("ruby_brick_slab", 6)] {
        let (_, made) = declared.recipes.iter().find(|(_, r)| r.name == name).unwrap();
        assert_eq!((made.output.as_str(), made.count), (format!("gems:{name}").as_str(), count));
    }
    // the crusher holds two rows of items: hoppers fill the upper one and empty the lower one
    let held: Vec<&str> = declared.blocks.iter().filter(|(_, b)| b.holds.is_some()).map(|(_, b)| b.name.as_str()).collect();
    assert_eq!(held, ["crusher"]);
    let holds = declared.blocks[8].1.holds.as_ref().unwrap();
    assert_eq!((holds.slots, holds.opens), (18, true));
    assert_eq!((holds.takes.as_deref(), holds.gives.as_deref()), (Some(&[0, 1, 2, 3, 4, 5, 6, 7, 8][..]), Some(&[9, 10, 11, 12, 13, 14, 15, 16, 17][..])));
    assert!(declared.blocks[3].1.front.is_some() && declared.blocks[2].1.front.is_none());
    assert!(matches!(&declared.blocks[0].1.drops, BlockDrops::Items(d) if (d.item.as_str(), d.min, d.max) == ("gems:ruby", 1, 2)));
    assert!(matches!(declared.blocks[1].1.drops, BlockDrops::Itself));
    assert!(declared.blocks[1].1.top.is_some() && declared.blocks[1].1.bottom.is_none());
    let reg = content::Registry::build(content::check(declared), 900).expect("the items and blocks are good");
    let (ruby, wand) = (reg.item("gems:ruby").unwrap(), reg.item("gems:wand").unwrap());
    assert_eq!((ruby.max_stack, ruby.handheld, ruby.glint), (64, false, false));
    assert_eq!((wand.max_stack, wand.handheld, wand.glint), (1, true, true));
    assert!(ruby.uses.is_none() && wand.uses.is_none(), "plain items do nothing of their own");
    // Items that do things: what the server knows of them, made from the vanilla item
    // they are like and the plugin's own numbers.
    let info = |id: &str| reg.item(id).and_then(|it| it.uses.as_ref()).map(|u| u.info).expect(id);
    let pick = info("gems:ruby_pickaxe");
    let iron_pick = crate::data::items::item(crate::data::items::item_id("iron_pickaxe").unwrap());
    assert_eq!((pick.max_damage, pick.max_stack, pick.attack_damage), (800, 1, iron_pick.attack_damage));
    assert!(pick.tool.is_some() && reg.item("gems:ruby_pickaxe").unwrap().handheld);
    assert_eq!(pick.repairable, "gems:ruby");
    let bow = reg.item("gems:ruby_bow").unwrap().uses.as_ref().unwrap();
    assert_eq!((bow.enchants_as, bow.info.enchantable), (crate::data::items::item_id("bow").unwrap(), 1));
    let sword = info("gems:ruby_sword");
    assert_eq!((sword.attack_damage, sword.max_damage), (8.0, 1561));
    let helmet = info("gems:ruby_helmet");
    assert_eq!((helmet.armor, helmet.equip_slot, helmet.max_damage), (3.0, crate::data::items::slot::HEAD, 165));
    let sweet = info("gems:candied_ruby");
    let food = sweet.food.as_ref().unwrap();
    assert_eq!((food.nutrition, food.saturation, food.always, sweet.consume_ticks, sweet.max_stack), (6, 9.6, true, 24, 64));
    assert!(sweet.on_consume.contains("minecraft:speed"));
    assert_eq!(
        reg.blocks.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
        [
            "gems:crusher",
            "gems:drive_shaft",
            "gems:gem_cutter",
            "gems:pedestal",
            "gems:ruby_block",
            "gems:ruby_booster",
            "gems:ruby_brick_slab",
            "gems:ruby_brick_stairs",
            "gems:ruby_brick_wall",
            "gems:ruby_bricks",
            "gems:ruby_door",
            "gems:ruby_fence",
            "gems:ruby_gate",
            "gems:ruby_grate",
            "gems:ruby_leaves",
            "gems:ruby_log",
            "gems:ruby_ore",
            "gems:ruby_pane",
            "gems:ruby_pillar",
            "gems:ruby_plate",
            "gems:ruby_rail",
            "gems:ruby_rod",
            "gems:ruby_rose",
            "gems:ruby_rose_bush",
            "gems:ruby_rug",
            "gems:ruby_sapling",
            "gems:ruby_trapdoor",
            "gems:ruby_wheat",
            "gems:wind_rose"
        ]
    );
    assert_eq!(
        content::plugin_states(&reg.blocks).len(),
        2 + 3 + 6 + 4 * 2 + 1 + (6 + 80 + 324 + 1) + (64 + 32 + 32) + 2 + 1 + 32 + 3 + 3 * 2 + 1 + 64 + 3 + 4 * 2 + (24 + 2 + 20 + 4) + (3 + 2 + 1) + 2,
        "a state for each way a block turns, two of the crusher, as many in water, three of the wheat, and one for each way the wind rose points, lit or not; vanilla's for the stairs, the slab, the door, the gate, the trapdoor and what lies flat; the log's three ways, the leaves that stay and those that go, the sapling, the bush's halves"
    );
    // The wind rose has a letter on each side, and what its two properties say goes together.
    let rose = reg.block("gems:wind_rose").unwrap();
    assert_eq!(rose.values_in(3).collect::<Vec<_>>(), [("points", "east"), ("lit", "true")]);
    assert_eq!(rose.drawn.iter().map(|d| d.light).collect::<Vec<_>>(), [0, 10, 0, 10, 0, 10, 0, 10]);
    let ends = rose.drawn[3].textures.each_ref().map(|t| t.trim_start_matches("flint_gems_wind_rose"));
    assert_eq!(ends, ["", "-1_top", "", "_front", "_back", "_left", "_right"]);
    // The rod and the pedestal are smaller than a cube, so light goes through them.
    let of = |id: &str| reg.block(id).map(|b| (b.look, b.shape, b.drawn[0].geometry.as_str(), b.drawn[0].render)).unwrap();
    use crate::data::blocks::{Look, Opens, Shape};
    assert_eq!(of("gems:ruby_rod"), (Look::SeeThrough, Shape::Rod, "geometry.flint_rod", "opaque"));
    assert_eq!(of("gems:pedestal"), (Look::SeeThrough, Shape::Slab, "geometry.flint_gems_pedestal", "opaque"));
    assert_eq!(of("gems:ruby_brick_stairs"), (Look::SeeThrough, Shape::Stairs, "geometry.flint_stairs3low", "opaque"));
    assert_eq!(of("gems:ruby_brick_slab"), (Look::SeeThrough, Shape::Halves, "geometry.flint_slab", "opaque"));
    assert_eq!(of("gems:ruby_door"), (Look::SeeThrough, Shape::Door(Opens::Copper), "geometry.flint_doorlowleft", "alpha_test_single_sided"));
    assert_eq!(of("gems:ruby_trapdoor"), (Look::SeeThrough, Shape::Trapdoor(Opens::Iron), "geometry.flint_trapdoorlow", "alpha_test_single_sided"));
    assert_eq!(of("gems:ruby_gate"), (Look::SeeThrough, Shape::Gate, "geometry.flint_gate", "opaque"));
    assert_eq!(of("gems:ruby_fence"), (Look::SeeThrough, Shape::Fence, "geometry.flint_fence", "opaque"));
    assert_eq!(of("gems:ruby_brick_wall"), (Look::SeeThrough, Shape::Wall, "geometry.flint_wall", "opaque"));
    assert_eq!(of("gems:ruby_pane"), (Look::SeeThrough, Shape::Pane, "geometry.flint_pane", "alpha_test_single_sided"));
    assert_eq!(of("gems:drive_shaft"), (Look::Unseen, Shape::Rod, "geometry.flint_gems_shaft", "opaque"));
    // The grate's picture has holes; the drive shaft's (on its item) has none.
    assert_eq!(
        (reg.block("gems:ruby_grate").unwrap().drawn[0].render, reg.block("gems:drive_shaft").unwrap().drawn[0].render),
        ("alpha_test_single_sided", "opaque")
    );
    assert!(reg.item("gems:ruby_ore").unwrap().block.is_some(), "a block comes with its item");
    // A plant is two pictures that cross, and its item has a number and a picture of its own.
    assert_eq!(of("gems:ruby_rose"), (Look::SeeThrough, Shape::Plant, "minecraft:geometry.cross", "alpha_test_single_sided"));
    let seeds = reg.item("gems:ruby_wheat").unwrap();
    assert!(seeds.block.is_some() && seeds.bedrock_id > 0 && reg.item("gems:ruby_ore").unwrap().bedrock_id < 0);
    // The pictures the plugin carries end up in each edition's pack.
    let java = zip::read(&reg.java.zip);
    let bedrock = zip::read(&reg.bedrock.zip);
    let picture = |files: &[(String, Vec<u8>)], name: &str| files.iter().find(|(n, _)| n == name).map(|(_, d)| d.starts_with(b"\x89PNG"));
    assert_eq!(picture(&java, "assets/gems/textures/item/ruby.png"), Some(true));
    assert_eq!(picture(&java, "assets/gems/textures/item/wand.png"), Some(true));
    assert_eq!(picture(&bedrock, "textures/items/gems/ruby.png"), Some(true));
    assert_eq!(picture(&bedrock, "textures/items/gems/wand.png"), Some(true));
    assert_eq!(picture(&java, "assets/gems/textures/block/ruby_ore.png"), Some(true));
    assert_eq!(picture(&java, "assets/gems/textures/block/ruby_block_top.png"), Some(true));
    assert_eq!(picture(&bedrock, "textures/blocks/gems/ruby_ore.png"), Some(true));
    assert_eq!(picture(&bedrock, "textures/blocks/gems/ruby_block_top.png"), Some(true));
    // An icon is a character with a picture: a font file for Java, a glyph sheet for Bedrock.
    assert_eq!(reg.icons.iter().map(|i| (i.id.as_str(), i.ch)).collect::<Vec<_>>(), [("gems:gem", '\u{E300}')]);
    assert_eq!(picture(&java, "assets/gems/textures/font/gem.png"), Some(true));
    // Its model: the cog's shape and pictures for Java, an entity of its own for Bedrock.
    assert_eq!(
        reg.models.iter().map(|m| (m.id.as_str(), m.keys.join(","))).collect::<Vec<_>>(),
        [("gems:cog", "ruby,axle".to_string()), ("gems:pedestal", "stone,ruby".to_string()), ("gems:shaft", "iron,ruby".to_string())]
    );
    assert!(java.iter().any(|(n, _)| n == "assets/gems/models/model/cog.json"));
    assert_eq!(picture(&java, "assets/gems/textures/block/model/cog/axle.png"), Some(true));
    assert!(bedrock.iter().any(|(n, _)| n == "entity/flint_gems_cog.entity.json"));
    assert_eq!(picture(&bedrock, "textures/entity/flint/gems_cog.png"), Some(true));
    assert!(java.iter().any(|(n, _)| n == "assets/minecraft/font/default.json"));
    assert_eq!(picture(&bedrock, "font/glyph_E3.png"), Some(true));
    // Bedrock draws the helmet on the head with vanilla's iron helmet.
    let attachable = bedrock.iter().find(|(n, _)| n == "attachables/flint_gems_ruby_helmet.json").expect("the helmet's attachable");
    let attachable: serde_json::Value = serde_json::from_slice(&attachable.1).unwrap();
    assert_eq!(attachable["minecraft:attachable"]["description"]["identifier"], "gems:ruby_helmet");
    assert_eq!(attachable["minecraft:attachable"]["description"]["textures"]["default"], "textures/models/armor/iron_1");
    // The crown has a worn picture of its own, for both.
    assert!(!reg.item("gems:ruby_crown").unwrap().uses.as_ref().unwrap().shades);
    assert_eq!(picture(&java, "assets/gems/textures/entity/equipment/humanoid/ruby_crown.png"), Some(true));
    assert!(java.iter().any(|(n, _)| n == "assets/gems/equipment/ruby_crown.json"));
    assert_eq!(picture(&bedrock, "textures/models/armor/flint_gems_ruby_crown.png"), Some(true));

    // From then on the plugin uses its items by id like any other.
    let _content = content::tests::with_content(reg);
    // (The rest is as Mojang's server writes a pickaxe and a helmet of an add-on.)
    let not_on_vanillas = crate::bedrock::plugin_items_are_written_as_vanillas();
    let kinds = |tags: &[(&str, u8)]| tags.iter().map(|&(at, kind)| (format!("/minecraft:{at}"), kind)).collect::<Vec<_>>();
    assert_eq!(
        not_on_vanillas,
        kinds(&[
            ("digger", 10),
            ("digger/destroy_speeds", 9),
            ("digger/destroy_speeds/[]", 10),
            ("digger/destroy_speeds/[]/block", 10),
            ("digger/destroy_speeds/[]/block/name", 8),
            ("digger/destroy_speeds/[]/block/states", 10),
            ("digger/destroy_speeds/[]/block/tags", 8),
            ("digger/destroy_speeds/[]/speed", 3),
            ("digger/use_efficiency", 1),
            ("food/using_converts_to/name", 8),
            ("glint", 10),
            ("glint/value", 1),
            ("rarity", 10),
            ("rarity/value", 8),
            ("wearable", 10),
            ("wearable/hides_player_location", 1),
            ("wearable/protection", 3),
            ("wearable/slot", 8),
        ])
    );
    // A stack of the pickaxe is that pickaxe to the server, and a Java client is told so
    // with the stack (the components are not saved with it).
    let c = content::get().unwrap();
    let pick = c.stack(c.item("gems:ruby_pickaxe").unwrap(), 1);
    assert_eq!((pick.info().max_damage, pick.max_damage(), pick.max_stack()), (800, 800, 1));
    assert!(pick.to_nbt().compound("components").is_some_and(|comp| comp.get("minecraft:tool").is_none()));
    let mut wire = Vec::new();
    pick.write_java(&mut wire);
    assert!(wire.windows(26).any(|w| w == b"minecraft:mineable/pickaxe"));
    let ruby = c.stack(c.item("gems:ruby").unwrap(), 1);
    assert_eq!(ruby.info().name, "recovery_compass");
    let mut g = Mock::new();
    g.players[0].op_level = 2;
    rt.enable_all(&mut g);
    assert_eq!(rt.list(), vec![("gems".into(), "0.1.0".into(), true), ("hello".into(), "0.1.0".into(), true)]);
    let cmds = rt.take_commands().expect("commands");
    let steve = g.get(1).unwrap();
    assert!(rt.on_command(&mut g, command(&cmds, "gems"), CommandSender::Player(steve.clone()), &[]));
    let log = g.take();
    assert!(log.contains(&"give 1 gems:wand 1".to_string()) && log.contains(&"give 1 gems:ruby 8".to_string()), "{log:?}");
    assert!(log.contains(&"give 1 gems:ruby_ore 4".to_string()) && log.contains(&"give 1 gems:ruby_block 4".to_string()), "{log:?}");
    // The plugin asks for the text of its icon and puts it into a chat line.
    assert!(rt.on_command(&mut g, command(&cmds, "gems"), CommandSender::Player(steve.clone()), &args(&["count"])));
    let log = g.take();
    assert!(log.iter().any(|l| l.starts_with("msg 1 §dYou hold ") && l.ends_with(" rubies §f\u{E300}")), "{log:?}");
    // Someone who is not an operator mines for them instead...
    let alex = g.get(2).unwrap();
    assert!(rt.on_command(&mut g, command(&cmds, "gems"), CommandSender::Player(alex.clone()), &[]));
    assert_eq!(g.take(), ["msg 2 §cYou may not hand out gems (that takes the permission gems.give). Mine redstone ore for rubies."]);
    // ...unless the owner gives them the plugin's permission, and an operator can lose it.
    let declared = rt.declared_permissions();
    assert_eq!(declared.keys().collect::<Vec<_>>(), ["gems.give"]);
    assert_eq!((declared["gems.give"].plugin.as_str(), declared["gems.give"].level), ("gems", 2));
    g.perms = vec![(2, "gems.give".into(), true), (1, "gems.give".into(), false)];
    assert!(rt.on_command(&mut g, command(&cmds, "gems"), CommandSender::Player(alex.clone()), &[]));
    assert!(g.take().contains(&"give 2 gems:wand 1".to_string()));
    assert!(rt.on_command(&mut g, command(&cmds, "gems"), CommandSender::Player(steve.clone()), &[]));
    assert!(g.take().iter().all(|l| !l.starts_with("give")));
    g.perms.clear();
    g.inv.remove(&2);
    assert!(rt.on_block_break(&mut g, &alex, block(3, -50, 3), "minecraft:redstone_ore[lit=false]", None));
    assert_eq!(g.take(), ["drop gems:ruby - at 3.5 -49.5 3.5"]);
    assert!(rt.on_block_break(&mut g, &alex, block(3, -50, 3), "minecraft:stone", None));
    assert!(g.take().is_empty());

    // A ruby axe takes the trunk above, branches and all, while its owner sneaks.
    for (x, y, z, b) in [(3, -50, 3, "oak_log[axis=y]"), (3, -49, 3, "oak_log[axis=y]"), (4, -48, 3, "oak_log[axis=x]"), (3, -51, 3, "oak_log[axis=y]"), (2, -50, 3, "birch_log[axis=y]")] {
        g.blocks.insert((x, y, z), format!("minecraft:{b}"));
    }
    let axe = |sneaking| Player { held_item: Some(stack("gems:ruby_axe", 1)), sneaking, ..alex.clone() };
    assert!(rt.on_block_break(&mut g, &axe(false), block(3, -50, 3), "minecraft:oak_log[axis=y]", None));
    assert!(g.take().is_empty());
    assert!(rt.on_block_break(&mut g, &axe(true), block(3, -50, 3), "minecraft:oak_log[axis=y]", None));
    assert_eq!(g.take(), ["gems: 2 breaks 3 -49 3", "gems: 2 breaks 4 -48 3"]);
    // It does not hear of the blocks it asked for itself, others do.
    assert!(rt.on_block_break(&mut g, &axe(true), block(3, -50, 3), "minecraft:oak_log[axis=y]", Some("gems")));
    assert!(g.take().is_empty());
    assert!(rt.on_block_break(&mut g, &axe(true), block(3, -50, 3), "minecraft:oak_log[axis=y]", Some("showcase")));
    assert_eq!(g.take().len(), 2);
    g.blocks.clear();

    // The wand spends a ruby (the click itself is cancelled: it does nothing else).
    let held = stack("gems:wand", 1);
    assert!(!rt.on_interact(&mut g, &steve, Hand::MainHand, Some(&held), None));
    let log = g.take();
    assert!(log.contains(&"bar 1 §dRubies left: 7".to_string()), "{log:?}");
    assert!(log.iter().any(|l| l.starts_with("sound gems:chime")), "{log:?}");
    // Another item in the hand is none of its business.
    assert!(rt.on_interact(&mut g, &steve, Hand::MainHand, Some(&stack("minecraft:stick", 1)), None));
    // Without rubies the wand does nothing.
    assert!(!rt.on_interact(&mut g, &alex, Hand::MainHand, Some(&held), None));
    assert_eq!(g.take(), ["bar 2 §cThe wand needs a ruby"]);
    // Hitting a block with it digs nothing: the wand tells what it taps.
    let armed = Player { held_item: Some(held.clone()), sneaking: true, ..steve.clone() };
    assert!(!rt.on_block_hit(&mut g, &armed, block(1, 2, 3), "minecraft:oak_log[axis=y]", Direction::North));
    assert!(!rt.on_block_hit(&mut g, &armed, block(1, 2, 3), "minecraft:stone", Direction::East));
    assert_eq!(g.take(), ["msg 1 §dThe wand taps the north side of minecraft:oak_log[axis=y], a log", "msg 1 §dThe wand taps the east side of minecraft:stone"]);
    let bare = Player { held_item: None, ..steve.clone() };
    assert!(rt.on_block_hit(&mut g, &bare, block(1, 2, 3), "minecraft:stone", Direction::East));
    // A sneaking player learns where on the block they clicked.
    g.clicked = Some(BlockClick { pos: block(1, 2, 3), face: Direction::West, at: Vec3 { x: 0.0, y: 0.25, z: 0.5 } });
    assert!(!rt.on_interact(&mut g, &armed, Hand::MainHand, Some(&held), Some(block(1, 2, 3))));
    assert_eq!(g.take(), ["msg 1 §dThe wand points at the west side, 0.00 0.25 0.50 into the block"]);
    g.clicked = None;

    // A plugin's block is named in events and calls like any other: a block of ruby
    // stood on another one sparkles.
    assert!(rt.on_block_place(&mut g, &steve, block(5, -60, 5), "gems:ruby_block", Direction::Up));
    assert!(g.take().is_empty(), "one block alone is just a block");
    g.blocks.insert((5, -60, 5), "gems:ruby_block".into());
    assert!(rt.on_block_place(&mut g, &steve, block(5, -59, 5), "gems:ruby_block", Direction::Up));
    let log = g.take();
    assert!(log.iter().any(|l| l.starts_with("particle minecraft:firework")), "{log:?}");
    assert!(log.contains(&"bar 1 §dA ruby pillar!".to_string()), "{log:?}");
    // Against the side of one, or on something else beside one.
    g.blocks.insert((5, -60, 5), "gems:ruby_block".into());
    assert!(rt.on_block_place(&mut g, &steve, block(6, -60, 5), "gems:ruby_block", Direction::East));
    let log = g.take();
    assert!(log.contains(&"bar 1 §dA ruby wall!".to_string()), "{log:?}");
    assert!(rt.on_block_place(&mut g, &steve, block(6, -60, 5), "gems:ruby_block", Direction::Up));
    assert!(g.take().is_empty());
    assert!(rt.on_block_place(&mut g, &steve, block(5, -58, 5), "gems:ruby_ore", Direction::Up));
    assert!(g.take().is_empty());

    // A cog over a player's head, standing on its edge and spinning a turn a second.
    assert!(rt.on_command(&mut g, command(&cmds, "gems"), CommandSender::Player(steve.clone()), &args(&["cog"])));
    assert_eq!(g.take(), ["model 700 gems:cog at 0.5 -57.5 0.5 pose 90 90", "spin 700 ModelAxis::Y 18", "msg 1 §dA spinning cog (entity 700)"]);

    // Redstone: the gem cutter hears the power it gets. On a rising edge it drops a ruby
    // in front, gives off a signal, and stops giving it a second later; the cog it got
    // on its front when it was placed spins meanwhile.
    let cutter = block(8, -60, 8);
    g.blocks.insert((8, -60, 8), "gems:gem_cutter[facing=east]".into());
    assert!(rt.on_block_place(&mut g, &steve, cutter, "gems:gem_cutter[facing=east]", Direction::Up));
    assert_eq!(g.take(), ["model 701 gems:cog at 9.0625 -59.5 8.5 pose 90 90"]);
    rt.on_redstone(&mut g, cutter, "gems:gem_cutter[facing=east]", 15, 0);
    let log = g.take();
    assert!(log.contains(&"drop gems:ruby - at 9.5 -59.8 8.5".to_string()), "{log:?}");
    assert!(log.contains(&"output 8 -60 8 15".to_string()), "{log:?}");
    assert!(log.contains(&"spin 701 ModelAxis::Y 18".to_string()), "{log:?}");
    rt.on_redstone(&mut g, cutter, "gems:gem_cutter[facing=east]", 9, 15);
    assert!(g.take().is_empty(), "power that stays on cuts nothing");
    rt.tick(&mut g);
    assert!(g.take().is_empty(), "not a second yet");
    std::thread::sleep(Duration::from_millis(1100));
    rt.tick(&mut g);
    assert_eq!(g.take(), ["output 8 -60 8 0", "spin 701 ModelAxis::Y 0"]);
    // Other blocks of the plugin are left alone.
    rt.on_redstone(&mut g, cutter, "gems:ruby_block", 15, 0);
    assert!(g.take().is_empty());
    // A cutter that is broken takes its cog with it (and only its own).
    assert!(rt.on_block_break(&mut g, &steve, cutter, "gems:gem_cutter[facing=east]", None));
    assert_eq!(g.take(), ["remove 701"]);
    assert_eq!(g.models.iter().map(|m| m.0).collect::<Vec<_>>(), [700]);
    // With a block in front of it, a gem cutter digs it: cracks that grow, then the drops go
    // into the chest behind it, through the side the cutter is on.
    g.models.clear();
    g.blocks.insert((9, -60, 8), "minecraft:stone".into());
    g.blocks.insert((7, -60, 8), "minecraft:chest".into());
    rt.on_redstone(&mut g, cutter, "gems:gem_cutter[facing=east]", 15, 0);
    assert_eq!(g.take(), ["sound minecraft:ui.stonecutter.take_result None", "output 8 -60 8 15"]);
    // Again while it digs: it goes on with the one block.
    rt.on_redstone(&mut g, cutter, "gems:gem_cutter[facing=east]", 15, 0);
    g.take();
    let dig = |rt: &mut Runtime, g: &mut Mock| {
        let mut log = Vec::new();
        for _ in 0..16 {
            std::thread::sleep(Duration::from_millis(50));
            rt.tick(g);
            log.extend(g.take().into_iter().filter(|l| !l.starts_with("output")));
        }
        log
    };
    let log = dig(&mut rt, &mut g);
    assert_eq!(
        log,
        ["cracks 9 -60 8 Some(0.53)", "break 9 -60 8 true", "insert 7 -60 8 minecraft:stone 1 Some(Direction::East)", "lying 800 minecraft:stone 0"]
    );
    assert!(g.lying.is_empty());
    // No chest behind it: the drops stay where they are. A block that goes away meanwhile
    // is let go of, and what cannot be dug is left alone.
    g.blocks.remove(&(7, -60, 8));
    g.blocks.insert((9, -60, 8), "minecraft:stone".into());
    rt.on_redstone(&mut g, cutter, "gems:gem_cutter[facing=east]", 15, 0);
    g.take();
    assert_eq!(dig(&mut rt, &mut g).len(), 3);
    assert_eq!(g.lying.len(), 1);
    g.blocks.insert((9, -60, 8), "minecraft:stone".into());
    rt.on_redstone(&mut g, cutter, "gems:gem_cutter[facing=east]", 15, 0);
    g.blocks.remove(&(9, -60, 8));
    g.take();
    assert_eq!(dig(&mut rt, &mut g), ["cracks 9 -60 8 None"]);
    g.blocks.insert((9, -60, 8), "minecraft:bedrock".into());
    rt.on_redstone(&mut g, cutter, "gems:gem_cutter[facing=east]", 15, 0);
    g.take();
    assert!(dig(&mut rt, &mut g).is_empty());
    g.models.push((700, "gems:cog".into(), at(0.5, -57.5, 0.5)));
    // A gem crusher with ore in its upper row makes three rubies of each, one at a time,
    // while there is room for them in the lower row.
    let crusher = block(4, -60, 4);
    g.blocks.insert((4, -60, 4), "gems:crusher".into());
    let mut slots = vec![None; 18];
    slots[2] = Some(stack("gems:ruby_ore", 2));
    slots[3] = Some(stack("minecraft:dirt", 1));
    for s in &mut slots[9..17] {
        *s = Some(stack("minecraft:dirt", 64));
    }
    slots[17] = Some(stack("gems:ruby", 59));
    g.held.insert((4, -60, 4), slots);
    let work = |rt: &mut Runtime, g: &mut Mock, ticks: u32| {
        for _ in 0..ticks {
            std::thread::sleep(Duration::from_millis(50));
            rt.tick(g);
        }
        g.take().into_iter().filter(|l| l.starts_with("slot") || l.starts_with("lit")).collect::<Vec<_>>()
    };
    rt.on_contents_change(&mut g, crusher, "gems:crusher");
    rt.on_contents_change(&mut g, crusher, "gems:crusher"); // (it is at work already)
    assert_eq!(work(&mut rt, &mut g, 45), ["lit=true", "slot 2 gems:ruby_ore 1", "slot 17 gems:ruby 62", "lit=false"], "and then it is full");
    // Someone takes the rubies out: it goes on. With no ore left it stops.
    g.held.get_mut(&(4, -60, 4)).unwrap()[17] = None;
    rt.on_contents_change(&mut g, crusher, "gems:crusher");
    assert_eq!(work(&mut rt, &mut g, 45), ["lit=true", "slot 2 -", "slot 17 gems:ruby 3", "lit=false"]);
    // It is dark again too when somebody takes the ore out while it works.
    g.held.get_mut(&(4, -60, 4)).unwrap()[2] = Some(stack("gems:ruby_ore", 1));
    rt.on_contents_change(&mut g, crusher, "gems:crusher[lit=false]");
    g.held.get_mut(&(4, -60, 4)).unwrap()[2] = None;
    assert_eq!(work(&mut rt, &mut g, 25), ["lit=true", "lit=false"]);
    // Another block's items are none of its business.
    rt.on_contents_change(&mut g, crusher, "other:crate");
    assert!(work(&mut rt, &mut g, 3).is_empty());
    // What a player points at: from the eyes, the way they look, through themselves.
    let look = |rt: &mut Runtime, g: &mut Mock| {
        assert!(rt.on_command(g, command(&cmds, "gems"), CommandSender::Player(steve.clone()), &args(&["look"])));
        g.take()
    };
    let ray = "ray from 0.5 -58.38 0.5 to 0 0 1 for 20, (BLOCKS|ENTITIES), not Some(1)";
    assert_eq!(look(&mut rt, &mut g), [ray, "msg 1 §dNothing within 20 blocks"]);
    let seen = RayBlock { pos: block(0, -59, 4), block: "minecraft:stone".into(), face: Direction::North };
    g.ahead = Some(RayHit { target: RayTarget::Block(seen), x: 0.5, y: -58.38, z: 4.0, distance: 3.5 });
    assert_eq!(look(&mut rt, &mut g), [ray, "msg 1 §dminecraft:stone 3.5 blocks away, its north side, hardness 1.5"]);
    g.ahead = Some(RayHit { target: RayTarget::Entity(entity(5, "minecraft:pig", None)), x: 0.5, y: -58.38, z: 2.5, distance: 2.0 });
    assert_eq!(look(&mut rt, &mut g), [ray, "msg 1 §dminecraft:pig 2.0 blocks away"]);
    // What they stand in, and the water they look at brought to them.
    let run = |rt: &mut Runtime, g: &mut Mock, what: &str| {
        assert!(rt.on_command(g, command(&cmds, "gems"), CommandSender::Player(steve.clone()), &args(&[what])));
        g.take()
    };
    assert_eq!(run(&mut rt, &mut g, "water"), ["msg 1 §dYou stand on dry ground"]);
    let ray = "ray from 0.5 -58.38 0.5 to 0 0 1 for 20, (BLOCKS|FLUIDS), not Some(1)";
    let seen = |block: &str| {
        Some(RayHit {
            target: RayTarget::Block(RayBlock { pos: self::block(0, -59, 4), block: block.into(), face: Direction::Up }),
            x: 0.5,
            y: -58.2,
            z: 4.0,
            distance: 3.5,
        })
    };
    g.ahead = seen("minecraft:stone");
    assert_eq!(run(&mut rt, &mut g, "pump"), [ray, "msg 1 §dNo source of water or lava in minecraft:stone"]);
    g.ahead = seen("minecraft:water");
    g.blocks.insert((0, -59, 4), "minecraft:water".into());
    assert_eq!(run(&mut rt, &mut g, "pump"), [ray, "take 0 -59 4", "pour minecraft:water 0 -60 0", "msg 1 §dPumped minecraft:water from 0 -59 4"]);
    assert_eq!(run(&mut rt, &mut g, "water"), ["msg 1 §dminecraft:water, 0.89 high, flowing 0.0 0.0 -1.0, a source"]);
    // Where there is no room for it, it goes back.
    g.blocks.extend([((0, -59, 4), "minecraft:water".to_string()), ((0, -60, 0), "minecraft:stone".into())]);
    let back = ["take 0 -59 4", "pour minecraft:water 0 -60 0", "pour minecraft:water 0 -59 4", "msg 1 §dThere is no room for it here"];
    assert_eq!(run(&mut rt, &mut g, "pump")[1..], back);
    g.blocks.remove(&(0, -60, 0));

    // The blocks of one kind they look at, on their way as one: up, or over (they look south,
    // so round the line from west to east), and back when there is no room.
    g.blocks.extend([(4, 0, 4), (4, 1, 4), (5, 1, 4), (7, 0, 4)].map(|p| (p, "minecraft:oak_log[axis=y]".to_string())));
    g.blocks.insert((4, 2, 4), "minecraft:oak_planks".into());
    g.ahead = Some(RayHit {
        target: RayTarget::Block(RayBlock { pos: block(4, 1, 4), block: "minecraft:oak_log[axis=y]".into(), face: Direction::Up }),
        x: 4.5,
        y: 1.5,
        z: 4.0,
        distance: 3.5,
    });
    let on_way = "msg 1 §d3 blocks are on their way";
    assert_eq!(run(&mut rt, &mut g, "lift")[1..], ["lift 3 round 4 1 4", "solid 600 true", "send 600 to 4.5 6.5 4.5 turned 0.00 0.00 0.00 1.00 in 40", on_way]);
    rt.on_structure_arrive(&mut g, 601);
    assert!(g.take().is_empty(), "not one it sent");
    rt.on_structure_arrive(&mut g, 600);
    rt.on_structure_arrive(&mut g, 600);
    assert_eq!(g.take(), ["land 600"], "once");
    assert_eq!(run(&mut rt, &mut g, "swing")[1..], ["lift 3 round 4 1 4", "solid 600 true", "send 600 to 4.5 1.5 4.5 turned 0.71 0.00 0.00 0.71 in 40", on_way]);
    g.blocks.insert((0, 0, 0), "minecraft:stone".into());
    rt.on_structure_arrive(&mut g, 600);
    g.blocks.remove(&(0, 0, 0));
    rt.on_structure_arrive(&mut g, 600);
    assert_eq!(g.take(), ["land 600", "send 600 to 4.5 1.5 4.5 turned 0.00 0.00 0.00 1.00 in 40", "land 600"]);
    // A cart: a click on its lever sets it off and another stops it; its barrel takes what
    // they hold, and gives it back to an empty hand.
    let made = ["build 5 at 0.5 -59.5 2.5", "clicks 610 [(-1, 1, 0), (1, 1, 0)]", "solid 610 true", "msg 1 §dA cart (entity 610): use its lever and its barrel"];
    assert_eq!(run(&mut rt, &mut g, "cart"), made);
    let click = |structure: i32, x: i32, block: &str, attack: bool| {
        let at = Vec3 { x: 0.5, y: -58.5, z: 2.0 };
        let target = StructureHit { pos: StructurePos { structure, x, y: 1, z: 0 }, block: block.into(), face: Direction::North, at, distance: 1.5 };
        StructureClick { target, attack, hand: Hand::MainHand }
    };
    let lever = |on: bool| format!("minecraft:lever[face=floor,facing=east,powered={on}]");
    rt.on_structure_click(&mut g, &steve, &click(611, 1, &lever(false), false));
    assert!(g.take().is_empty(), "not one of its carts");
    rt.on_structure_click(&mut g, &steve, &click(610, 1, &lever(false), false));
    assert_eq!(g.take(), [&format!("change 610 1 1 0 to Some({:?})", lever(true)), "drive 610 by 0.1 0 0", "msg 1 §dOff it goes"]);
    rt.on_structure_click(&mut g, &steve, &click(610, 1, &lever(true), false));
    assert_eq!(g.take(), [&format!("change 610 1 1 0 to Some({:?})", lever(false)), "drive 610 by 0 0 0", "msg 1 §dIt stops"]);
    let barrel = "minecraft:barrel[facing=up,open=false]";
    rt.on_structure_click(&mut g, &steve, &click(610, -1, barrel, false));
    assert_eq!(g.take(), ["unload -1 1 0 None 1 None", "msg 1 §dThe barrel is empty"]);
    let bread = ItemStack { id: "minecraft:bread".into(), count: 5, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None };
    let fed = Player { held_item: Some(bread), ..steve.clone() };
    rt.on_structure_click(&mut g, &fed, &click(610, -1, barrel, false));
    assert_eq!(g.take(), ["load -1 1 0 minecraft:bread 1 None", "msg 1 §dIn goes one minecraft:bread"]);
    rt.on_structure_click(&mut g, &steve, &click(610, 1, &lever(false), true));
    assert_eq!(g.take(), ["msg 1 §dIn the barrel: 1 minecraft:bread"]);
    rt.on_structure_click(&mut g, &steve, &click(610, -1, barrel, false));
    assert_eq!(g.take(), ["unload -1 1 0 None 1 None", "give 1 minecraft:bread 1", "msg 1 §dOut comes one minecraft:bread"]);
    // A drive shaft is not drawn itself: a rod that lies along it turns in its place, and
    // goes with it.
    let shaft = block(12, -60, 8);
    assert!(rt.on_block_place(&mut g, &steve, shaft, "gems:drive_shaft[axis=x]", Direction::Up));
    assert_eq!(g.take(), ["model 701 gems:shaft at 12.5 -59.5 8.5 pose 90 90", "spin 701 ModelAxis::Y 6"]);
    assert!(rt.on_block_break(&mut g, &steve, shaft, "gems:drive_shaft[axis=x]", None));
    assert_eq!(g.take(), ["remove 701"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Worlds of a plugin's own: made when asked for, built when their chunks are there, thrown
/// away and made anew.
#[test]
fn a_plugin_has_worlds_of_its_own() {
    let Some(dir) = folder("arena", &["arena"]) else { return };
    let mut g = Mock::new();
    let mut rt = start(&dir, &mut g);
    let cmds = rt.take_commands().expect("commands");
    let steve = g.get(1).unwrap();
    let run = |rt: &mut Runtime, g: &mut Mock, name: &str, a: &[&str]| {
        assert!(rt.on_command(g, command(&cmds, name), CommandSender::Player(steve.clone()), &args(a)));
        g.take()
    };
    // Nobody loses anything there, and it is noon.
    let made = [
        "world arena:arena WorldGround::Empty None",
        "rule advance_time Some(\"false\") Some(Dimension::Other(50))",
        "rule keep_inventory Some(\"true\") Some(Dimension::Other(50))",
        "rule spawn_mobs Some(\"false\") Some(Dimension::Other(50))",
        "time Some(6000) Some(Dimension::Other(50))",
        "arena holds 16",
    ];
    // Nothing is built, and nobody sent there, before the chunks are ready.
    assert_eq!(run(&mut rt, &mut g, "arena", &[]), made);
    let chunk = ChunkPos { dimension: Dimension::Other(50), x: 0, z: 0 };
    rt.on_chunks_ready(&mut g, "warden", &[chunk]);
    assert!(g.take().is_empty(), "only the plugin that asked hears");
    rt.on_chunks_ready(&mut g, "arena", &[chunk]);
    let there = g.take();
    assert_eq!(there[..2], ["fill -20 64 -20 to 20 64 20 minecraft:glass", "arena releases 1"]);
    assert_eq!(there.len(), 3, "{there:?}");
    // The next time there is a floor.
    g.blocks.insert((0, 64, 0), "minecraft:glass".into());
    assert_eq!(run(&mut rt, &mut g, "arena", &[]), made);
    rt.on_chunks_ready(&mut g, "arena", &[chunk]);
    assert_eq!(g.take(), ["arena releases 1", &there[2]]);
    // A fresh one, once the old one is gone.
    assert_eq!(run(&mut rt, &mut g, "arena", &["new"]), ["arena removes arena:arena", "msg 1 The arena is swept clean."]);
    std::thread::sleep(Duration::from_millis(60));
    rt.tick(&mut g);
    assert_eq!(g.take(), made);
    let wild = run(&mut rt, &mut g, "wild", &["7"]);
    assert!(wild.iter().any(|l| l == "world arena:wild WorldGround::Like(Dimension::Overworld) Some(7)"), "{wild:?}");
    assert!(run(&mut rt, &mut g, "wild", &["end"])[0] == "arena removes arena:wild");
    assert_eq!(run(&mut rt, &mut g, "wild", &["end"]), ["msg 1 §cthere is no wild world"]);

    // A match: in a copy of the arena, for whoever is in it and whoever asked.
    g.players[1].location.dimension = Dimension::Other(50);
    let begun = run(&mut rt, &mut g, "match", &[]);
    assert_eq!(
        begun,
        [
            "world arena:match-1 WorldGround::Copy(Dimension::Other(50)) None",
            "arena holds 16",
            "team arena.red Red Some(TextColour::Red) false TeamSide::Everyone",
            "team arena.blue Blue Some(TextColour::Blue) false TeamSide::Everyone",
            "objective arena.kills §6Kills playerKillCount false",
            "show Some(\"arena.kills\") ScorePlace::Sidebar",
            "msg 1 A match for 2.",
        ]
    );
    assert_eq!(run(&mut rt, &mut g, "match", &[]), ["msg 1 §cThere is a match already: /match end"]);
    let there = Dimension::Other(51);
    rt.on_chunks_ready(&mut g, "arena", &[ChunkPos { dimension: there, x: 0, z: 0 }]);
    assert_eq!(
        g.take(),
        [
            "Alex joins arena.red",
            "score Alex arena.kills 0",
            "tp 2 -8 65 0.5 in Dimension::Other(51)",
            "Steve joins arena.blue",
            "score Steve arena.kills 0",
            "tp 1 8 65 0.5 in Dimension::Other(51)",
            "arena releases 1",
        ]
    );
    g.players[0].location.dimension = there;
    g.scores.insert(("arena.kills".into(), "Steve".into()), 3);
    assert_eq!(
        run(&mut rt, &mut g, "match", &["end"]),
        ["no team arena.red", "no team arena.blue", "no objective arena.kills", "tp 1 0.5 -60 0.5", "arena removes arena:match-1", "msg 1 Blue wins, 0 to 3."]
    );
    assert_eq!(run(&mut rt, &mut g, "match", &["end"]), ["msg 1 §cThere is no match"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a plugin does to one player: flying, hiding, screens over others' items, a sky of
/// their own, and the lines said about them.
#[test]
fn plugins_look_after_single_players() {
    let Some(dir) = folder("staff", &["staff"]) else { return };
    let mut g = Mock::new();
    let mut rt = start(&dir, &mut g);
    let cmds = rt.take_commands().expect("commands");
    let steve = g.get(1).unwrap();
    let run = |rt: &mut Runtime, g: &mut Mock, name: &str, a: &[&str]| {
        assert!(rt.on_command(g, command(&cmds, name), CommandSender::Player(steve.clone()), &args(a)));
        g.take()
    };
    assert_eq!(run(&mut rt, &mut g, "fly", &[]), ["flight 1 true false 1", "msg 1 You can fly: jump twice."]);
    // More than ten times creative's speed is cut to that, and a speed that is no number is 1.
    assert_eq!(run(&mut rt, &mut g, "fly", &["99"]), ["flight 1 true true 10", "msg 1 Flying at speed 10."]);
    assert_eq!(run(&mut rt, &mut g, "fly", &["NaN"]), ["flight 1 true true 1", "msg 1 Flying at speed 1."]);
    assert_eq!(run(&mut rt, &mut g, "fly", &[]), ["flight 1 false true 1", "msg 1 Back on your feet."]);
    assert_eq!(run(&mut rt, &mut g, "peek", &["Alex"]), ["peek 1 2 PlayerItems::Inventory true"]);
    assert_eq!(run(&mut rt, &mut g, "peek", &["Alex", "ender", "look"]), ["peek 1 2 PlayerItems::EnderChest false"]);
    assert_eq!(run(&mut rt, &mut g, "peek", &["Steve"]), ["msg 1 §cthat is your own"]);
    // Who is away is looked after the same way.
    assert_eq!(run(&mut rt, &mut g, "peek", &["gone", "ender"]), ["peek 1 gone PlayerItems::EnderChest true"]);
    let seen = run(&mut rt, &mut g, "seen", &["gone"]);
    assert!(seen[0].starts_with("msg 1 Gone was here ") && seen[0].ends_with(", at level 9.") && seen[0].contains(" days ago, at -7 "), "{seen:?}");
    assert!(run(&mut rt, &mut g, "seen", &["alex"])[0].starts_with("msg 1 Alex is online, at "));
    let at = steve.location;
    assert_eq!(run(&mut rt, &mut g, "bring", &["gone"]), [format!("gone comes back at {} {} {}", at.x, at.y, at.z), "msg 1 Gone will come back here.".into()]);
    assert_eq!(run(&mut rt, &mut g, "bring", &["Alex"]), [format!("tp 2 {} {} {}", at.x, at.y, at.z), "msg 1 Alex is here.".into()]);
    assert_eq!(run(&mut rt, &mut g, "seen", &["Nobody"]), ["msg 1 §cNobody has never been here"]);
    assert_eq!(run(&mut rt, &mut g, "bench", &["loom"]), ["open 1 Workstation::Loom"]);
    assert_eq!(run(&mut rt, &mut g, "trash", &[]), ["disposal 1 Trash 3"]);
    assert_eq!(run(&mut rt, &mut g, "sky", &["18000"]), ["time 1 Some((18000, false))", "msg 1 Your sky: 18000."]);
    assert_eq!(run(&mut rt, &mut g, "sky", &["rain"]), ["weather 1 Some(Weather::Rain)", "msg 1 Your sky: rain."]);
    assert_eq!(run(&mut rt, &mut g, "sky", &["reset"])[..2], ["time 1 None", "weather 1 None"]);
    assert_eq!(run(&mut rt, &mut g, "burn", &["Alex", "3"]), ["fire 2 60", "msg 1 Alex burns."]);
    assert_eq!(run(&mut rt, &mut g, "chill", &["Alex", "999999"]), ["frost 2 72000", "msg 1 Alex shivers."]);
    assert_eq!(run(&mut rt, &mut g, "far", &[]), ["msg 1 42 ms"]);
    assert_eq!(run(&mut rt, &mut g, "tag", &["&6Boss"]), ["list name 1 Some(\"§6Boss\")", "msg 1 Changed."]);
    assert_eq!(
        run(&mut rt, &mut g, "rank", &["Alex", "red", "[Mod]"]),
        ["name tag 2 Some((\"[Mod] \", Some(TextColour::Red), false))", "list order 2 1", "msg 1 Alex is [Mod] Alex now."]
    );
    assert_eq!(run(&mut rt, &mut g, "rank", &["Alex", "pink", "[Mod]"]), ["msg 1 §cpink is not a colour"]);
    let long = "x".repeat(200);
    assert_eq!(run(&mut rt, &mut g, "rank", &["Alex", "red", &long]), ["msg 1 §cwhat stands before a name is at most 128 characters long, not 201"]);
    assert_eq!(run(&mut rt, &mut g, "rank", &["Alex", "off"]), ["name tag 2 None", "list order 2 0", "msg 1 Alex has no rank."]);
    assert_eq!(
        run(&mut rt, &mut g, "call", &["over", "here"]),
        ["broadcast §eSteve needs help: §fover here §r§a[Go there]§r §7(/tp Steve)§r §r§b[Answer]§r §7(/msg Steve)§r"]
    );
    assert_eq!(
        run(&mut rt, &mut g, "listing", &["&6Tonight|at", "eight"]),
        ["server list Some((Some(\"§6Tonight\\nat eight\"), [\"§6Steve\", \"§6Alex\"]))", "msg 1 The server list says so."]
    );
    assert_eq!(run(&mut rt, &mut g, "listing", &["a|b|c"]), ["msg 1 §cthe text in the server list is at most two lines long"]);
    assert_eq!(run(&mut rt, &mut g, "listing", &["reset"])[0], "server list None");

    // The lines about players: the plugin's words, and nothing at all about the vanished.
    let say = |t: &str| Announce::Say(t.into());
    assert_eq!(rt.on_announce(&mut g, &steve, Announcement::Join, "Steve joined the game"), say("§a+ §7Steve"));
    assert_eq!(rt.on_announce(&mut g, &steve, Announcement::Death, "Steve drowned"), say("§4Steve drowned"));
    assert!(g.take().is_empty());
    let gone = run(&mut rt, &mut g, "vanish", &[]);
    let away = [format!("unnoticed 1 {:?}", Onlookers::all()), "hide 1 Some(Viewers::WithPermission(\"staff.vanish\"))".into()];
    assert_eq!(gone[..2], away);
    assert_eq!(rt.on_announce(&mut g, &steve, Announcement::Quit, "Steve left the game"), Announce::Silent);
    assert_eq!(rt.on_announce(&mut g, &steve, Announcement::Join, "Steve joined the game"), Announce::Silent);
    assert_eq!(g.take(), away, "hidden again before anyone sees them");
    let back = format!("unnoticed 1 {:?}", Onlookers::empty());
    assert_eq!(run(&mut rt, &mut g, "vanish", &[]), ["show 1", back.as_str(), "msg 1 Everyone sees you again."]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Forms, boss bars and the sidebar: the plugin says what it wants on a player's screen,
/// and hears the answer to a form whichever game the player has.
#[test]
fn plugins_put_forms_and_bars_on_screens() {
    let Some(dir) = folder("screens", &["menus", "hello"]) else { return };
    let mut g = Mock::new();
    let mut rt = start(&dir, &mut g);
    let cmds = rt.take_commands().expect("commands");
    let steve = g.get(1).unwrap();
    let run = |rt: &mut Runtime, g: &mut Mock, name: &str, a: &[&str]| {
        assert!(rt.on_command(g, command(&cmds, name), CommandSender::Player(steve.clone()), &args(a)))
    };

    // A menu of buttons, and what picking one does.
    run(&mut rt, &mut g, "kits", &[]);
    let (plugin, to, form) = g.forms.last().unwrap();
    assert_eq!((plugin.as_str(), *to), ("menus", 1));
    let Form::Buttons(menu) = form else { panic!("{form:?}") };
    assert_eq!((menu.title.as_str(), menu.body.as_str()), ("Starter kits", "Pick the kit you want."));
    assert_eq!(menu.buttons, ["Miner", "Farmer", "Builder"]);
    rt.on_form_response(&mut g, "menus", &steve, 1, &FormResponse::Button(1));
    assert_eq!(g.take(), ["give 1 minecraft:wheat_seeds 16", "msg 1 §aYou picked the Farmer kit"]);
    // The answer is heard once, and only by the plugin that asked.
    rt.on_form_response(&mut g, "menus", &steve, 1, &FormResponse::Button(0));
    rt.on_form_response(&mut g, "hello", &steve, 1, &FormResponse::Button(0));
    rt.on_form_response(&mut g, "nobody", &steve, 1, &FormResponse::Button(0));
    assert!(g.take().is_empty());

    // A question.
    run(&mut rt, &mut g, "leave-kit", &[]);
    let Form::Confirm(ask) = &g.forms.last().unwrap().2 else { panic!() };
    assert_eq!((ask.title.as_str(), ask.yes.as_str(), ask.no.as_str()), ("Leave your kit?", "Yes, take them", "No, keep them"));
    rt.on_form_response(&mut g, "menus", &steve, 2, &FormResponse::Confirmed(true));
    assert_eq!(g.take(), ["msg 1 Took 16 kit items back"]);
    run(&mut rt, &mut g, "leave-kit", &[]);
    rt.on_form_response(&mut g, "menus", &steve, 3, &FormResponse::Confirmed(false));
    assert_eq!(g.take(), ["msg 1 You keep your kit"]);

    // Fields to fill in.
    run(&mut rt, &mut g, "profile", &[]);
    let Form::Input(input) = &g.forms.last().unwrap().2 else { panic!() };
    assert_eq!((input.title.as_str(), input.submit.as_str(), input.fields.len()), ("Your profile", "Save", 5));
    assert!(matches!(&input.fields[0], FormField::Label(l) if l == "Tell the others who you are."));
    assert!(
        matches!(&input.fields[1], FormField::Text(t) if (t.label.as_str(), t.placeholder.as_str(), t.initial.as_str(), t.max_length) == ("Nickname", "Steve", "", 64))
    );
    assert!(matches!(&input.fields[2], FormField::Toggle(t) if t.label == "Show my nickname" && t.initial));
    assert!(matches!(&input.fields[3], FormField::Dropdown(d) if d.options == ["Red", "Green", "Blue"] && d.initial == 1));
    assert!(matches!(&input.fields[4], FormField::Slider(s) if (s.min, s.max, s.step, s.initial) == (1.0, 10.0, 1.0, 3.0)));
    let values = vec![FormValue::Empty, FormValue::Text("Stevie".into()), FormValue::Toggle(false), FormValue::Choice(2), FormValue::Number(7.0)];
    rt.on_form_response(&mut g, "menus", &steve, 4, &FormResponse::Values(values));
    assert_eq!(g.take(), ["msg 1 Saved: Stevie, hidden, Blue, level 7"]);
    // What was filled in is kept: the next form starts out with it.
    run(&mut rt, &mut g, "profile", &[]);
    let Form::Input(input) = &g.forms.last().unwrap().2 else { panic!() };
    assert!(matches!(&input.fields[1], FormField::Text(t) if t.initial == "Stevie"));
    rt.on_form_response(&mut g, "menus", &steve, 5, &FormResponse::Closed);
    assert_eq!(g.take(), ["msg 1 §7Never mind then"]);

    // A boss bar, a sidebar and the text around the player list; a timer keeps them moving.
    run(&mut rt, &mut g, "hud", &[]);
    assert_eq!(
        g.take(),
        [
            "boss bar menus 1 charge: §bCharging: 00% 0 BarColor::Blue BarStyle::Notched10",
            "sidebar menus 1 §6§lFlint: Player: §aSteve | Charge: 00% |  | play.example.org",
            "tab list 1 §6Flint example server / §7/hud off hides this",
            "msg 1 HUD on",
        ]
    );
    run(&mut rt, &mut g, "hud", &["off"]);
    assert_eq!(g.take(), ["no boss bar menus 1 charge", "no sidebar menus 1", "tab list 1  / ", "msg 1 HUD off"]);

    // An item menu: a chest-like screen whose items are buttons.
    run(&mut rt, &mut g, "shop", &[]);
    let (plugin, to, menu) = g.menus.last().unwrap();
    assert_eq!((plugin.as_str(), *to, menu.title.as_str(), menu.rows, menu.items.len()), ("menus", 1, "§8Shop", 3, 27));
    let at =
        |slot: u32| menu.items.iter().find(|i| i.slot == slot).map(|i| (i.item.id.as_str(), i.item.name.as_deref().unwrap_or(""), i.item.lore.len())).unwrap();
    assert_eq!(at(11), ("minecraft:bread", "§eFree bread", 2));
    assert_eq!(at(13), ("minecraft:torch", "§eFree torches", 2));
    assert_eq!(at(15), ("minecraft:clock", "§bClicks: 0", 0));
    assert_eq!(at(26), ("minecraft:barrier", "§cClose", 0));
    assert_eq!(at(0), ("minecraft:gray_stained_glass_pane", " ", 0));
    // Clicks reach the plugin that showed the menu with the slot and the kind of click.
    rt.on_menu_click(&mut g, "menus", &steve, 101, 11, MenuClick::Primary);
    assert_eq!(g.take(), ["give 1 minecraft:bread 1", "msg 1 §aYou took 1 bread", "menu item menus 1 15: minecraft:clock §bClicks: 1"]);
    rt.on_menu_click(&mut g, "menus", &steve, 101, 13, MenuClick::Shift);
    assert_eq!(g.take(), ["give 1 minecraft:torch 16", "msg 1 §aYou took 16 torches", "menu item menus 1 15: minecraft:clock §bClicks: 2"]);
    rt.on_menu_click(&mut g, "menus", &steve, 101, 0, MenuClick::Secondary);
    assert_eq!(g.take(), ["menu item menus 1 15: minecraft:clock §bClicks: 3"]);
    // A menu the plugin does not know, and a plugin that showed none.
    rt.on_menu_click(&mut g, "menus", &steve, 7, 11, MenuClick::Primary);
    rt.on_menu_click(&mut g, "hello", &steve, 101, 11, MenuClick::Primary);
    assert!(g.take().is_empty());
    rt.on_menu_click(&mut g, "menus", &steve, 101, 26, MenuClick::Primary);
    assert_eq!(g.take(), ["menu item menus 1 15: minecraft:clock §bClicks: 4", "close menu menus 1"]);
    rt.on_menu_close(&mut g, "menus", &steve, 101, &[]);
    assert_eq!(g.take(), ["msg 1 §7Come again (4 clicks)"]);
    rt.on_menu_close(&mut g, "menus", &steve, 101, &[]);
    assert!(g.take().is_empty());

    // A toast, with the item the plugin wants pictured; what the server says is wrong
    // with one reaches the player.
    run(&mut rt, &mut g, "toast", &[]);
    assert_eq!(g.take(), ["toast 1 §6Kit ready | Type /kits to pick it | minecraft:chest"]);
    run(&mut rt, &mut g, "toast", &["minecraft:nothing"]);
    assert_eq!(g.take(), ["refused: unknown item minecraft:nothing"]);
    // A book to read: its pages, nothing given.
    run(&mut rt, &mut g, "rules", &[]);
    assert_eq!(
        g.take(),
        ["book 1 Server rules by Flint: §lRules§r//1. Be kind./2. No griefing./3. Have fun. // Kits//\
          /kits hands out a starter kit.//leave-kit gives it back. // That is all.//§2Close the book to play."]
    );
}

/// A plugin reads whole chunks and shows what it drew on the screen of a player who can see
/// pictures, on a map for anyone else, and on its web site.
#[test]
fn plugins_draw_the_land() {
    let Some(dir) = folder("atlas", &["atlas"]) else { return };
    let mut g = Mock::new();
    let mut rt = start(&dir, &mut g);
    assert!(rt.content().pictures, "the plugin says it shows pictures");
    let cmds = rt.take_commands().expect("commands");
    let (steve, alex) = (g.get(1).unwrap(), g.get(2).unwrap());
    let mut run = |g: &mut Mock, who: &Player, a: &[&str]| {
        g.take();
        assert!(rt.on_command(g, command(&cmds, "atlas"), CommandSender::Player(who.clone()), &args(a)));
        g.take()
    };
    g.pack.push(1);
    assert_eq!(run(&mut g, &steve, &[]), ["picture 1 atlas/atlas 64x64"]);
    let drawn = g.picture.take().unwrap().pixels;
    let grass = drawn.iter().filter(|c| **c == 0xff7f_b238).count();
    assert!((200..=256).contains(&grass), "one chunk, seen through the glass: {grass}");
    assert_eq!(drawn[32 * 64 + 32], 0xffff_ffff);
    assert_eq!(run(&mut g, &steve, &["off"]), ["hide 1 atlas/atlas"]);
    // The map is made once.
    let log = run(&mut g, &alex, &[]);
    assert_eq!(log[..3], ["new map atlas", "draw atlas 7 0,0 128", "markers 7 minecraft:player 64,64"]);
    assert!(log[3].starts_with("give 2 minecraft:filled_map"), "{log:?}");
    assert_eq!(g.map.len(), 128 * 128);
    assert_eq!(run(&mut g, &alex, &[])[0], "draw atlas 7 0,0 128");
    assert_eq!(web::site("atlas").page_body("/map.bmp").map(|b| b.len()), Some(54 + 64 * 64 * 4));
    rt.disable_all(&mut g);
    assert!(web::site("atlas").page_body("/").is_none(), "the site ends with the plugin");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn storage_survives_restarts_and_plugins_talk() {
    let Some(dir) = folder("storage", &["showcase", "warden"]) else { return };
    let mut g = Mock::new();
    let mut rt = start(&dir, &mut g);
    let cmds = rt.take_commands().expect("commands");
    let steve = g.get(1).unwrap();
    let run = |rt: &mut Runtime, g: &mut Mock, name: &str, who: &Player| {
        g.take();
        assert!(rt.on_command(g, command(&cmds, name), CommandSender::Player(who.clone()), &[]));
        g.take()
    };

    // A home nobody set, then one saved in the plugin's store.
    assert_eq!(run(&mut rt, &mut g, "home", &steve), ["msg 1 §cYou have no home yet: use /sethome"]);
    let away = Player { location: at(100.5, 70.0, -30.5), ..steve.clone() };
    assert_eq!(run(&mut rt, &mut g, "sethome", &away), ["msg 1 Home set"]);
    assert!(rt.has_timers(), "a changed store keeps the plugin clock running until it is saved");
    assert_eq!(run(&mut rt, &mut g, "home", &steve), ["tp 1 100.5 70 -30.5", "sound minecraft:entity.enderman.teleport Some([1])", "msg 1 Welcome home"]);
    // One in a data pack's dimension is kept by the dimension's id: its number may be another
    // the next time, and the dimension may be gone.
    let moon = Player { location: Location { dimension: Dimension::Other(3), ..at(8.5, 40.0, 8.5) }, ..steve.clone() };
    assert_eq!(run(&mut rt, &mut g, "sethome", &moon), ["msg 1 Home set"]);
    g.moon = Some(5);
    assert_eq!(run(&mut rt, &mut g, "home", &steve)[0], "tp 1 8.5 40 8.5 in Dimension::Other(5)");
    g.moon = None;
    assert_eq!(run(&mut rt, &mut g, "home", &steve), ["msg 1 §cYour home is in a dimension this world no longer has"]);
    assert_eq!(run(&mut rt, &mut g, "sethome", &away), ["msg 1 Home set"]);

    // Plugins send each other messages: showcase answers the warden's ping.
    assert!(!rt.has_mail());
    assert_eq!(run(&mut rt, &mut g, "ping-plugins", &steve), ["msg 1 Pinged"]);
    assert!(rt.has_mail());
    rt.deliver(&mut g);
    assert_eq!(g.take(), ["broadcast §7Pong from showcase to warden (Steve)"]);
    assert!(!rt.has_mail());

    // The store is written when the server stops and read back when it starts.
    rt.disable_all(&mut g);
    let saved = std::fs::read_to_string(dir.join("warden/storage.json")).expect("storage.json");
    assert!(saved.contains("\"starts\":\"1\"") && saved.contains("home/00000000-0000-0000-0000-000000000001"), "{saved}");
    drop(rt);
    let mut rt = start(&dir, &mut g);
    let cmds = rt.take_commands().expect("commands");
    let run = |rt: &mut Runtime, g: &mut Mock, name: &str, who: &Player| {
        g.take();
        assert!(rt.on_command(g, command(&cmds, name), CommandSender::Player(who.clone()), &[]));
        g.take()
    };
    assert_eq!(run(&mut rt, &mut g, "home", &steve)[0], "tp 1 100.5 70 -30.5");
    // What the server tells a plugin about itself.
    assert_eq!(
        run(&mut rt, &mut g, "report", &steve),
        [
            "msg 1 Flint 9.9.9 for Java 26.4.1 and Bedrock 1.26.70; time 0 weather Weather::Clear keep_inventory=false; biome minecraft:plains top y=?; plugins: showcase,warden; start #2"
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The bridge says over its web socket what is said and who comes, goes and dies, says in the
/// chat what comes back, and opens a line that broke off again after a while.
#[test]
fn a_plugin_keeps_a_line_to_a_service() {
    use sockets::tests::{Said, service};
    let Some(dir) = folder("bridge", &["bridge"]) else { return };
    let (port, said) = service(false);
    std::fs::create_dir_all(dir.join("bridge")).unwrap();
    std::fs::write(dir.join("bridge/config.toml"), format!("address = \"ws://127.0.0.1:{port}/room\"\ntoken = \"s3cret\"\n")).unwrap();
    let allowed: std::collections::BTreeMap<String, Vec<String>> = [("bridge".to_string(), vec![format!("127.0.0.1:{port}")])].into();
    let mut g = Mock::new();
    let mut rt = Runtime::load(&Settings { network: Arc::new(net::Policy::parse(&allowed)), ..settings(&dir) }).expect("plugins load");
    rt.enable_all(&mut g);
    let cmds = rt.take_commands().expect("commands");
    // (What is said in the chat meanwhile stays to be looked at.)
    let bridge = |rt: &mut Runtime, g: &mut Mock, a: &[&str]| -> Vec<String> {
        assert!(rt.on_command(g, command(&cmds, "bridge"), CommandSender::Console, &args(a)));
        let (answer, rest) = g.take().into_iter().partition(|l| l.starts_with("console"));
        g.log = rest;
        answer
    };
    // Turns of the plugin clock until the other side heard something, or the chat did.
    let turn = |rt: &mut Runtime, g: &mut Mock| {
        std::thread::sleep(Duration::from_millis(5));
        rt.tick(g);
    };
    let hears = |rt: &mut Runtime, g: &mut Mock| {
        for _ in 0..2000 {
            if let Ok(s) = said.try_recv() {
                return s;
            }
            turn(rt, g);
        }
        panic!("the service hears nothing");
    };
    assert!(rt.has_timers(), "an open socket keeps the plugin clock running");
    let hello = || Said::Hello(["/room".into(), format!("127.0.0.1:{port}"), "Flint-plugin/bridge".into(), "Bearer s3cret".into()]);
    assert_eq!(hears(&mut rt, &mut g), hello());
    assert_eq!(hears(&mut rt, &mut g), Said::Text("+ 2 players are here".into()));
    assert_eq!(bridge(&mut rt, &mut g, &[]), [format!("console The bridge to ws://127.0.0.1:{port}/room is open")]);
    let (steve, alex) = (g.get(1).unwrap(), g.get(2).unwrap());
    assert_eq!(rt.on_chat(&mut g, &steve, "hello there".into()), Some(("hello there".into(), None)));
    assert_eq!(hears(&mut rt, &mut g), Said::Text("<Steve> hello there".into()));
    g.killer = Some(2);
    rt.on_death(&mut g, &steve, "Steve hit the ground too hard");
    assert_eq!(hears(&mut rt, &mut g), Said::Text("x Steve hit the ground too hard (the work of Alex)".into()));
    // The service says it all back, which is chat here.
    let mut chat = Vec::new();
    for _ in 0..2000 {
        chat.extend(g.take());
        if chat.len() == 3 {
            break;
        }
        turn(&mut rt, &mut g);
    }
    assert_eq!(chat, ["+ 2 players are here", "<Steve> hello there", "x Steve hit the ground too hard (the work of Alex)"].map(|l| format!("broadcast §b[bridge]§r {l}")));
    // It hangs up: the plugin knows why, and calls again five seconds later.
    rt.on_chat(&mut g, &alex, "bye".into());
    assert_eq!(hears(&mut rt, &mut g), Said::Text("<Alex> bye".into()));
    let mut told: Vec<String> = Vec::new();
    for _ in 0..2000 {
        told = bridge(&mut rt, &mut g, &[]);
        if !told[0].ends_with("is open") {
            break;
        }
        turn(&mut rt, &mut g);
    }
    assert_eq!(told, ["console The bridge broke off (as you wish, code 4001). Next try in 5 seconds"]);
    assert_eq!(hears(&mut rt, &mut g), Said::Left(4001, "as you wish".into()));
    assert_eq!(hears(&mut rt, &mut g), hello());
    // And it says goodbye when the plugin stops.
    assert_eq!(hears(&mut rt, &mut g), Said::Text("+ 2 players are here".into()));
    rt.disable_all(&mut g);
    assert_eq!(said.recv_timeout(Duration::from_secs(10)).unwrap(), Said::Left(1001, String::new()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Lists of servers tell the votes plugin about votes on a port of its own: what is signed with its
/// token counts, once, and who is away gets the reward when they are back.
#[test]
fn a_plugin_listens_for_whoever_calls() {
    use base64::Engine;
    use hmac::Mac;
    use std::io::{Read, Write};
    let Some(dir) = folder("votes", &["votes"]) else { return };
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    std::fs::create_dir_all(dir.join("votes")).unwrap();
    std::fs::write(dir.join("votes/config.toml"), format!("port = {port}\nrewards = [\"give @s diamond\"]\nsay = \"{{player}}, {{service}}, {{votes}}\"\n")).unwrap();
    let allowed = |entry: String| [("votes".to_string(), vec![entry])].into();
    let start = |g: &mut Mock, network: &std::collections::BTreeMap<String, Vec<String>>| {
        let mut rt = Runtime::load(&Settings { network: Arc::new(net::Policy::parse(network)), ..settings(&dir) }).expect("plugins load");
        rt.enable_all(g);
        let cmds = rt.take_commands().expect("commands");
        g.take();
        (rt, cmds)
    };
    let mut g = Mock::new();
    let votes = |rt: &mut Runtime, g: &mut Mock, cmds: &[CommandInfo]| {
        rt.on_command(g, command(cmds, "votes"), CommandSender::Console, &[]);
        g.take()
    };
    // Not where the owner did not say so.
    let (mut rt, cmds) = start(&mut g, &allowed(format!("127.0.0.1:{port}")));
    let told = votes(&mut rt, &mut g, &cmds);
    assert!(told[0].ends_with("Nobody has voted yet") && told[1].contains(&format!("votes = [\"listen {port}\"]")), "{told:?}");
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
    rt.disable_all(&mut g);
    drop(rt);

    let (mut rt, cmds) = start(&mut g, &allowed(format!("listen 127.0.0.1:{port}")));
    assert!(votes(&mut rt, &mut g, &cmds)[1].contains(&format!("Votes come in on port {port}")));
    let token = std::fs::read_to_string(dir.join("votes/token.txt")).unwrap().trim().to_string();
    assert_eq!(token.len(), 32);
    // A list of servers, on a thread of its own: what it is answered.
    let vote = |rt: &mut Runtime, g: &mut Mock, name: &str, token: &str| {
        let (name, token) = (name.to_string(), token.to_string());
        let list = std::thread::spawn(move || {
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let mut greeting = [0; 36];
            s.read_exact(&mut greeting).unwrap();
            let challenge = std::str::from_utf8(&greeting).unwrap().strip_prefix("VOTIFIER 2 ").unwrap().trim_end().to_string();
            let payload = serde_json::json!({"username": name, "serviceName": "a list", "challenge": challenge, "timestamp": 1, "address": "::1"}).to_string();
            let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(token.as_bytes()).unwrap();
            mac.update(payload.as_bytes());
            let signature = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
            let said = serde_json::json!({"payload": payload, "signature": signature}).to_string();
            let mut message = vec![0x73, 0x3a];
            message.extend((said.len() as u16).to_be_bytes());
            message.extend(said.as_bytes());
            // In two pieces, as it can happen on the way.
            s.write_all(&message[..50]).unwrap();
            std::thread::sleep(Duration::from_millis(20));
            s.write_all(&message[50..]).unwrap();
            let mut answer = String::new();
            s.read_to_string(&mut answer).unwrap();
            answer
        });
        while !list.is_finished() {
            std::thread::sleep(Duration::from_millis(5));
            rt.tick(g);
        }
        (list.join().unwrap(), g.take())
    };
    let ok = "{\"status\":\"ok\"}\r\n";
    let reward = |uuid: &str, id: i32| [format!("run execute as {uuid} at @s run give @s diamond"), format!("sound minecraft:entity.player.levelup Some([{id}])")];
    let steve = g.get(1).unwrap();
    let (answer, log) = vote(&mut rt, &mut g, "steve", &token);
    assert_eq!((answer.as_str(), &log[0][..], &log[1..]), (ok, "broadcast steve, a list, 1", &reward(&steve.uuid, 1)[..]));
    let (answer, log) = vote(&mut rt, &mut g, "Steve", "a guess");
    assert!(answer.contains("is it the right token?") && log.is_empty(), "{answer} {log:?}");
    // Somebody who comes later.
    let (answer, log) = vote(&mut rt, &mut g, "Late", &token);
    assert_eq!((answer.as_str(), &log[..]), (ok, &["broadcast Late, a list, 1".to_string()][..]));
    let late = player(3, "Late", Edition::Bedrock);
    g.players.push(late.clone());
    rt.on_join(&mut g, &late);
    let log = g.take();
    assert!(log[0].ends_with("Thank you for 1 vote while you were away!") && log[1..] == reward(&late.uuid, 3), "{log:?}");
    rt.on_join(&mut g, &late);
    assert_eq!(g.take(), [""; 0]);
    // The dead would lose it.
    g.players[1].health = 0.0;
    assert_eq!(vote(&mut rt, &mut g, "Alex", &token).1, ["broadcast Alex, a list, 1"]);
    g.players[1].health = 20.0;
    let alex = g.get(2).unwrap();
    rt.on_respawn(&mut g, &alex);
    assert_eq!(g.take()[1..], reward(&alex.uuid, 2));
    // The port goes with the plugin.
    rt.disable_all(&mut g);
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A web server for one request: answers 204 and hands back what it was sent.
fn hook_server() -> (u16, std::thread::JoinHandle<String>) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let h = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut got = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = s.read(&mut buf).unwrap_or(0);
            got.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&got).to_ascii_lowercase();
            if let Some(end) = text.find("\r\n\r\n") {
                let want: usize = text.split("content-length: ").nth(1).and_then(|t| t.split("\r\n").next()).and_then(|t| t.trim().parse().ok()).unwrap_or(0);
                if got.len() >= end + 4 + want {
                    break;
                }
            }
            if n == 0 {
                break;
            }
        }
        s.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n").unwrap();
        String::from_utf8_lossy(&got).into_owned()
    });
    (port, h)
}

#[test]
fn plugins_keep_a_database_and_reach_only_the_hosts_they_are_allowed() {
    let Some(dir) = folder("bank", &["bank"]) else { return };
    let (port, hook) = hook_server();
    std::fs::create_dir_all(dir.join("bank")).unwrap();
    std::fs::write(dir.join("bank/config.toml"), format!("start = 100\nwebhook = \"http://127.0.0.1:{port}/hook\"\n")).unwrap();
    let allowed: std::collections::BTreeMap<String, Vec<String>> = [("bank".to_string(), vec![format!("127.0.0.1:{port}")])].into();
    let with_network = Settings { network: Arc::new(net::Policy::parse(&allowed)), ..settings(&dir) };
    let mut g = Mock::new();
    let mut rt = Runtime::load(&with_network).expect("plugins load");
    rt.enable_all(&mut g);
    assert_eq!(rt.list(), vec![("bank".into(), "0.1.0".into(), true)]);
    let cmds = rt.take_commands().expect("commands");
    let (steve, alex) = (g.get(1).unwrap(), g.get(2).unwrap());
    let run = |rt: &mut Runtime, g: &mut Mock, who: Option<&Player>, a: &[&str]| {
        g.take();
        let sender = who.map_or(CommandSender::Console, |p| CommandSender::Player(p.clone()));
        assert!(rt.on_command(g, command(&cmds, "bank"), sender, &args(a)));
        g.take()
    };

    // Accounts open with the starting coins; a payment moves coins on both sides at once.
    assert_eq!(run(&mut rt, &mut g, Some(&steve), &[]), ["msg 1 §6You have 100 coins"]);
    assert!(!rt.has_timers());
    let paid = run(&mut rt, &mut g, Some(&steve), &["pay", "alex", "30"]);
    assert_eq!(paid, ["msg 2 §aSteve paid you 30 coins", "msg 1 §aYou paid Alex 30 coins (payment #1)"]);
    assert!(rt.has_timers(), "a request under way keeps the plugin clock running");
    assert_eq!(run(&mut rt, &mut g, Some(&alex), &[]), ["msg 2 §6You have 130 coins"]);
    // A payment that cannot happen changes nothing: the transaction is undone.
    assert_eq!(run(&mut rt, &mut g, Some(&steve), &["pay", "Alex", "1000"]), ["msg 1 §cYou do not have 1000 coins"]);
    assert_eq!(run(&mut rt, &mut g, Some(&steve), &[]), ["msg 1 §6You have 70 coins"]);
    assert_eq!(run(&mut rt, &mut g, Some(&steve), &["pay", "Nobody", "1"]), ["msg 1 §cNobody is not online"]);
    assert_eq!(run(&mut rt, &mut g, None, &["top"]), ["console §61. §eAlex §f130", "console §62. §eSteve §f70"]);
    assert_eq!(run(&mut rt, &mut g, Some(&steve), &["history"]), ["msg 1 §c-30 §7to Alex"]);
    assert_eq!(run(&mut rt, &mut g, Some(&alex), &["history"]), ["msg 2 §a+30 §7from Steve"]);

    // The payment was posted to the web address while the game went on; the answer comes
    // back through the plugin clock.
    let started = std::time::Instant::now();
    let mut log = Vec::new();
    while !log.iter().any(|l: &String| l.contains("posted")) && started.elapsed() < Duration::from_secs(15) {
        std::thread::sleep(Duration::from_millis(20));
        rt.tick(&mut g);
        log.extend(g.take());
    }
    assert_eq!(log, ["msg 1 §7(The payment was posted: 204)"]);
    assert!(!rt.has_timers());
    let sent = hook.join().unwrap();
    assert!(sent.starts_with("POST /hook HTTP/1.1\r\n"), "{sent}");
    assert!(sent.to_ascii_lowercase().contains("content-type: application/json"), "{sent}");
    assert!(sent.ends_with("{\"content\": \"Steve paid Alex 30 coins\"}"), "{sent}");

    // The database outlives the plugin, in a folder of its own outside the plugin's.
    rt.disable_all(&mut g);
    drop(rt);
    assert!(dir.join("sqlite.databases/bank.sqlite").is_file());
    assert!(!dir.join("bank/bank.sqlite").exists());

    // Without [plugins.network] the same plugin reaches nothing: the payment works, the
    // post is refused before it leaves, and the plugin says why in the log.
    let mut rt = Runtime::load(&settings(&dir)).expect("plugins load");
    rt.enable_all(&mut g);
    let cmds = rt.take_commands().expect("commands");
    let run = |rt: &mut Runtime, g: &mut Mock, who: &Player, a: &[&str]| {
        g.take();
        assert!(rt.on_command(g, command(&cmds, "bank"), CommandSender::Player(who.clone()), &args(a)));
        g.take()
    };
    assert_eq!(run(&mut rt, &mut g, &steve, &[]), ["msg 1 §6You have 70 coins"]);
    assert_eq!(run(&mut rt, &mut g, &steve, &["pay", "Alex", "5"]), ["msg 2 §aSteve paid you 5 coins", "msg 1 §aYou paid Alex 5 coins (payment #2)"]);
    assert!(!rt.has_timers(), "nothing went out");
    rt.disable_all(&mut g);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Who runs and why the others do not, by id.
fn doing(rt: &Runtime) -> Vec<(String, Option<String>)> {
    rt.standings().into_iter().map(|p| (p.info.id, if p.runs { None } else { Some(p.why.unwrap_or_else(|| if p.off { "off".into() } else { "?".into() })) })).collect()
}

#[test]
fn plugins_start_after_what_they_need() {
    let Some(dir) = folder("needs", &["bakery", "bank", "gems", "showcase"]) else { return };
    let mut g = Mock::new();
    let mut rt = start(&dir, &mut g);
    // The bakery needs an economy, which the bank offers.
    let runs = |id: &str| (id.to_string(), None);
    assert_eq!(doing(&rt), [runs("bank"), runs("bakery"), runs("gems"), runs("showcase")]);
    let cmds = rt.take_commands().unwrap();
    let steve = g.get(1).unwrap();
    let bread = |rt: &mut Runtime, g: &mut Mock, loaves: &str| {
        g.take();
        assert!(rt.on_command(g, command(&cmds, "bread"), CommandSender::Player(steve.clone()), &args(&[loaves])));
        g.take()
    };
    let got = bread(&mut rt, &mut g, "2");
    assert!(got.len() == 2 && got[0].contains("minecraft:bread"), "{got:?}");
    assert_eq!(got[1], "msg 1 §a2 bread for 6 coins, 94 are left. Enjoy!");
    assert_eq!(bread(&mut rt, &mut g, "64"), ["msg 1 §cYou do not have 192 coins for 64 bread"]);

    // Who did not allow something is known.
    assert!(rt.stopped().is_empty());
    let at = BlockPos { dimension: Dimension::Overworld, x: 1, y: 2, z: 3 };
    for _ in 0..2 {
        assert!(!rt.on_block_break(&mut g, &steve, at, "minecraft:gold_block", None));
    }
    assert_eq!(rt.stopped().iter().map(|s| (s.ev, s.plugin.as_str(), s.times)).collect::<Vec<_>>(), [(Ev::BlockBreak, "showcase", 2)]);

    // Nothing changed in the folder, and then the bank is taken out and gems switched off.
    let look = |now: &Runtime| Ready::make(&settings(&dir)).unwrap().compare(Some(now));
    assert_eq!(look(&rt), Vec::<String>::new());
    std::fs::rename(dir.join("bank.wasm"), dir.join("bank.txt")).unwrap();
    switch(&settings(&dir), "gems", false).unwrap();
    let missing = "it needs economy. Put it into the plugins folder";
    assert_eq!(
        look(&rt),
        [
            "§ebank 0.1.0 is gone: its file is not there any more or cannot be loaded".to_string(),
            format!("§cbakery cannot run: {missing}"),
            "§egems is switched off".into()
        ]
    );
    rt.disable_all(&mut g);
    // (Here and below: let go of, as at a reload. Windows does not delete a database that an
    // earlier start still has open.)
    drop(rt);
    let mut rt = start(&dir, &mut g);
    let held = |id: &str, why: &str| (id.to_string(), Some(why.to_string()));
    assert_eq!(doing(&rt), [runs("showcase"), held("bakery", missing), held("gems", "off")]);
    assert!(rt.take_commands().unwrap().iter().all(|c| !c.name.contains("bread") && !c.name.contains("gems")));
    // What a plugin that is held back put into the world stays there: its blocks and items
    // are still known, but nobody makes new ones.
    let c = rt.content();
    assert!(c.items.len() > 3 && c.blocks.len() > 3 && c.recipes.is_empty() && c.loot.is_empty() && c.land.is_empty());
    rt.disable_all(&mut g);
    drop(rt);

    // An economy that is switched off, and one that cannot start.
    std::fs::rename(dir.join("bank.txt"), dir.join("bank.wasm")).unwrap();
    switch(&settings(&dir), "gems", true).unwrap();
    switch(&settings(&dir), "bank", false).unwrap();
    let rt = start(&dir, &mut g);
    let off = "it needs economy, and bank is switched off. Switch it on with /plugins on bank";
    assert_eq!(doing(&rt), [runs("gems"), runs("showcase"), held("bakery", off), held("bank", "off")]);
    drop(rt);
    switch(&settings(&dir), "bank", true).unwrap();
    let file = dir.join("sqlite.databases/bank.sqlite");
    // (Linux would let it be deleted while it is open, and a branch is only tried there.)
    #[cfg(target_os = "linux")]
    assert!(!std::fs::read_dir("/proc/self/fd").unwrap().flatten().any(|f| std::fs::read_link(f.path()).is_ok_and(|open| open.starts_with(dir.join("sqlite.databases")))));
    for ext in ["", "-wal", "-shm"] {
        let part = dir.join(format!("sqlite.databases/bank.sqlite{ext}"));
        if part.exists() {
            std::fs::remove_file(part).unwrap();
        }
    }
    std::fs::create_dir_all(&file).unwrap();
    let rt = start(&dir, &mut g);
    let now = doing(&rt);
    assert!(now[0].0 == "bank" && now[0].1.as_ref().unwrap().starts_with("it did not start: "), "{now:?}");
    assert_eq!(now[1], held("bakery", "it needs economy, and bank did not start"));
    assert_eq!(now[2..], [runs("gems"), runs("showcase")]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What `/ask` says, and how many plugins run afterwards.
fn ask_showcase(rt: &mut Runtime, g: &mut Mock, cmds: &[CommandInfo], question: &str) -> (String, usize) {
    g.take();
    let words: Vec<&str> = question.split(' ').collect();
    assert!(rt.on_command(g, command(cmds, "ask"), CommandSender::Console, &args(&words)));
    let said: Vec<String> = g.take().iter().map(|l| l.replacen("console ", "", 1)).collect();
    (said.join(", "), rt.list().iter().filter(|p| p.2).count())
}

/// One plugin asks another and has the answer at once: by its id or by what it offers. None of
/// this can hang or stop the one that asks.
#[test]
fn plugins_answer_each_other() {
    let Some(dir) = folder("ask", &["bank", "misbehave", "showcase"]) else { return };
    let mut g = Mock::new();
    let mut rt = Runtime::load(&Settings { timeout_ms: 400, ..settings(&dir) }).unwrap();
    rt.enable_all(&mut g);
    let cmds = rt.take_commands().unwrap();
    let steve = g.get(1).unwrap().uuid;
    let mut ask = |question: &str| ask_showcase(&mut rt, &mut g, &cmds, question);
    let all = |said: &str| (said.to_string(), 3);
    assert_eq!(ask(&format!("bank balance {steve}")), all("bank: 100"));
    assert_eq!(ask(&format!("economy take {steve} 30 a hat")), all("economy: 70"));
    assert_eq!(ask(&format!("economy take {steve} 71 a hat")), all("§cYou do not have 71 coins for a hat"));
    assert_eq!(ask(&format!("economy give {steve} 5")), all("economy: 75"));
    assert_eq!(ask("economy show 5"), all("economy: 5 coins"));
    assert_eq!(ask("economy weather"), all("economy has no answer to that"));
    assert_eq!(ask("nobody balance"), all("nobody has no answer to that"));
    // Not itself, and not one that waits.
    assert_eq!(ask("showcase joins"), all("showcase has no answer to that"));
    assert_eq!(ask("misbehave back"), all("misbehave: showcase waits for an answer itself"));
    // The time an answer takes is not that of the one who asks: these are 750 ms in one call
    // that may take 400.
    assert_eq!(ask("misbehave,misbehave,misbehave slow 250"), all("misbehave: at last, misbehave: at last, misbehave: at last"));
    // The clocks see it the same way.
    let (loads, ticks) = rt.loads();
    let load = |id: &str| Spent::sum(&loads.iter().find(|l| l.id == id).unwrap().game);
    assert_eq!((ticks, load("showcase").calls, load("bank").calls), (0, 10, 6));
    assert!(load("misbehave").time >= Duration::from_millis(750) && load("misbehave").longest < Duration::from_millis(700), "{:?}", load("misbehave"));
    assert!(load("showcase").time < Duration::from_millis(400), "{:?}", load("showcase"));
    let mut ask = |question: &str| ask_showcase(&mut rt, &mut g, &cmds, question);
    // One that breaks stops alone.
    assert_eq!(ask("misbehave crash"), ("§cmisbehave stopped over it".to_string(), 2));
    assert_eq!(ask("misbehave slow 1"), ("misbehave has no answer to that".to_string(), 2));
    assert_eq!(ask(&format!("bank balance {steve}")), ("bank: 75".to_string(), 2));
}

/// Land with a chunk like any other wherever x is not negative.
struct Plains;

impl jobs::Reads for Plains {
    fn read_chunk(&self, at: ChunkPos) -> Option<ChunkBlocks> {
        (at.x >= 0).then(|| ChunkBlocks {
            min_y: 0,
            palette: vec!["minecraft:air".into(), "minecraft:oak_log[axis=y]".into(), "minecraft:oak_log[axis=x]".into(), "gems:ruby_ore".into(), "minecraft:wheat[age=7]".into()],
            map_colors: vec![0; 5],
            blocks: (0..4096).map(|i| [(2000, 1), (3000, 2), (3010, 3), (3020, 4)].iter().find(|(to, _)| i < *to).map_or(0, |(_, b)| *b)).collect(),
            light: vec![0; 4096],
            surface: vec![15; 256],
            biomes: vec!["minecraft:plains".into()],
            surface_biomes: vec![0; 256],
        })
    }
    fn look_from_afar(&self, _: Dimension, chunks: &[ChunkPos], step: u32, _: &dyn Fn() -> bool) -> Result<Vec<ChunkBlocks>, String> {
        chunks.iter().map(|c| self.read_chunk(ChunkPos { x: (c.x * step as i32).max(0), ..*c }).ok_or("no land".into())).collect()
    }
    fn saved_regions(&self, _: Dimension) -> Vec<(i32, i32)> {
        Vec::new()
    }
    fn saved_chunks(&self, _: Dimension, _: i32, _: i32) -> Vec<ChunkPos> {
        Vec::new()
    }
    fn changed_chunks(&self, _: Dimension, _: u64) -> ChunkChanges {
        ChunkChanges { upto: 0, chunks: Vec::new() }
    }
    fn name_of(&self, _: Named, id: &str, _: &str) -> String {
        id.into()
    }
    fn stack_name(&self, item: &ItemStack, _: &str) -> String {
        item.id.clone()
    }
}

/// Tick until the plugins have said this many things, or for ten seconds.
fn wait_for(rt: &mut Runtime, g: &mut Mock, lines: usize) -> Vec<String> {
    let until = Instant::now() + Duration::from_secs(10);
    while g.log.len() < lines && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
        rt.tick(g);
    }
    g.take()
}

/// The world editor: areas go from the server to the plugin and back, piece by piece.
#[test]
fn a_plugin_changes_many_blocks_at_once() {
    let Some(dir) = folder("mason", &["mason"]) else { return };
    let mut g = Mock::new();
    let mut rt = Runtime::load(&settings(&dir)).unwrap();
    rt.enable_all(&mut g);
    let cmds = rt.take_commands().unwrap();
    let mut steve = player(1, "Steve", Edition::Java);
    g.players = vec![steve.clone()];
    (steve.location.x, steve.location.y, steve.location.z) = (30.5, 64.0, 5.5);
    let run = |rt: &mut Runtime, g: &mut Mock, p: &Player, what: &str| {
        g.take();
        let words: Vec<&str> = what.split(' ').collect();
        rt.on_command(g, command(&cmds, "mason"), CommandSender::Player(p.clone()), &args(&words));
        g.take()
    };
    run(&mut rt, &mut g, &steve, "1");
    assert!(run(&mut rt, &mut g, &steve, "set stone").iter().any(|l| l.contains("Mark two corners first")));
    steve.location.x = 33.5;
    steve.location.y = 65.0;
    run(&mut rt, &mut g, &steve, "2");
    let sets = |log: Vec<String>| log.into_iter().filter(|l| l.starts_with("set ")).collect::<Vec<_>>();
    // It is cut where chunks meet.
    assert_eq!(sets(run(&mut rt, &mut g, &steve, "set stone")), ["set 4 of 2x2x1 at 30 64 5 ( minecraft:stone) TemplateTurn::None 0", "set 4 of 2x2x1 at 32 64 5 ( minecraft:stone) TemplateTurn::None 0"]);
    // Back as it was, from the last to the first, with what was in the chests.
    let was = ["set 4 of 2x2x1 at 32 64 5 (minecraft:air minecraft:stone) TemplateTurn::None 1", "set 4 of 2x2x1 at 30 64 5 (minecraft:air minecraft:stone) TemplateTurn::None 1"];
    assert_eq!(sets(run(&mut rt, &mut g, &steve, "undo")), was);
    assert!(run(&mut rt, &mut g, &steve, "copy").iter().any(|l| l.contains("8 blocks copied")));
    // It turns round whoever pastes it: 3 to the west is 3 to the north.
    assert_eq!(sets(run(&mut rt, &mut g, &steve, "paste right noair")), ["set 2 of 4x2x1 at 33 64 2 (minecraft:stone ) TemplateTurn::Right 1"]);
}

#[test]
fn mods_in_players_games_are_answered() {
    let Some(dir) = folder("mods", &["outlook", "misbehave"]) else { return };
    let mut g = Mock { land: Some(Arc::new(Plains)), ..Mock::new() };
    let mut rt = Runtime::load(&Settings { job_threads: 2, ..settings(&dir) }).unwrap();
    rt.enable_all(&mut g);
    let open = || mods::open_channels().is_some_and(|c| c.split(|b| *b == 0).any(|c| c == b"outlook:land"));
    assert!(open());
    g.take();
    let steve = g.get(1).unwrap();
    // Something that is no question, and a channel nobody opened.
    rt.on_mod_message(&mut g, &steve, "outlook:land", b"what?");
    rt.on_mod_message(&mut g, &steve, "outlook:sea", &[0; 8]);
    rt.on_mod_message(&mut g, &steve, "outlook:land", &[0, 0, 0, 7, 0, 0, 0, 0]);
    // The chunk's two numbers, and 256 heights.
    assert_eq!(wait_for(&mut rt, &mut g, 1), ["mod 1 outlook:land 520 bytes [0, 0, 0, 7, 0, 0, 0, 0, 0, 15]"]);
    let cmds = rt.take_commands().unwrap();
    rt.on_command(&mut g, command(&cmds, "outlook"), CommandSender::Player(steve), &[]);
    let said = wait_for(&mut rt, &mut g, 4);
    assert!(said.len() == 4 && said[1].contains("East: minecraft:plains, "), "{said:?}");
    drop(rt);
    assert!(!open());
}

#[test]
fn jobs_are_done_beside_the_game() {
    let Some(dir) = folder("jobs", &["misbehave", "survey"]) else { return };
    let mut g = Mock { land: Some(Arc::new(Plains)), ..Mock::new() };
    let mut rt = Runtime::load(&Settings { job_seconds: 1, job_threads: 2, ..settings(&dir) }).unwrap();
    rt.enable_all(&mut g);
    let cmds = rt.take_commands().unwrap();
    let work = |rt: &mut Runtime, g: &mut Mock, what: &str| {
        rt.on_command(g, command(&cmds, "work"), CommandSender::Console, &args(&[what]));
        g.take()
    };

    // One that says something on the way, and then what it came to.
    assert!(!rt.has_timers());
    assert_eq!(work(&mut rt, &mut g, "sum"), ["console Ok(1)"]);
    assert!(rt.has_timers());
    assert_eq!(wait_for(&mut rt, &mut g, 2), ["broadcast 1 sum: half way", "broadcast 1 sum is done: Ok(\"5050\")"]);
    assert!(!rt.has_timers());
    // What it did beside the game is counted apart from what it did in it.
    let (loads, _) = rt.loads();
    let l = loads.iter().find(|l| l.id == "misbehave").unwrap();
    let names = |all: &[(For, Spent)]| all.iter().map(|(w, s)| format!("{} {}", w.name(), s.calls)).collect::<BTreeSet<_>>();
    assert_eq!(names(&l.game), ["on_command 1", "on_job_done 1", "on_job_progress 1"].map(String::from).into());
    assert_eq!(names(&l.away), ["run_job 1".to_string()].into());
    // It cannot do what only the plugin can, but has the plugin's folder.
    work(&mut rt, &mut g, "reach");
    assert_eq!(wait_for(&mut rt, &mut g, 1), ["broadcast 2 reach is done: Ok(\"0 of 4 allowed, 0 players\")"]);
    assert_eq!(std::fs::read_to_string(dir.join("misbehave/job.txt")).unwrap(), "was here");
    work(&mut rt, &mut g, "nothing");
    assert_eq!(wait_for(&mut rt, &mut g, 1), ["broadcast 3 nothing is done: Err(\"what is nothing?\")"]);
    // One that crashes or takes too much takes nobody with it.
    for (i, bad) in ["crash", "hog"].iter().enumerate() {
        work(&mut rt, &mut g, bad);
        let said = wait_for(&mut rt, &mut g, 1);
        assert!(said.len() == 1 && said[0].starts_with(&format!("broadcast {} {bad} is done: Err(", i + 4)), "{said:?}");
    }
    // Nor does one that never ends, and the game goes on beside it.
    let began = Instant::now();
    work(&mut rt, &mut g, "spin");
    work(&mut rt, &mut g, "spin");
    work(&mut rt, &mut g, "sum");
    assert!(began.elapsed() < Duration::from_millis(500), "{:?}", began.elapsed());
    // The third has to wait for a thread, until the first of them is cancelled.
    std::thread::sleep(Duration::from_millis(100));
    rt.tick(&mut g);
    assert_eq!(g.take(), [""; 0]);
    rt.on_command(&mut g, command(&cmds, "quit"), CommandSender::Console, &args(&["6"]));
    rt.on_command(&mut g, command(&cmds, "quit"), CommandSender::Console, &args(&["6"]));
    assert_eq!(g.take(), ["console true", "console false"]);
    assert_eq!(wait_for(&mut rt, &mut g, 2)[1], "broadcast 8 sum is done: Ok(\"5050\")");
    assert_eq!(wait_for(&mut rt, &mut g, 1), ["broadcast 7 spin is done: Err(\"it ran for too long\")"]);
    assert!(rt.list().iter().all(|p| p.2), "both run on");

    // Many at once, which read the world.
    let steve = g.players[0].clone();
    rt.on_command(&mut g, command(&cmds, "survey"), CommandSender::Player(steve.clone()), &args(&["32"]));
    g.take();
    let until = Instant::now() + Duration::from_secs(20);
    let mut said = Vec::new();
    while said.len() < 3 && Instant::now() < until {
        said.extend(wait_for(&mut rt, &mut g, 1).into_iter().filter(|l| l.starts_with("msg")));
    }
    // (Half of the 4096 chunks are there.)
    assert!(said[0].contains(&format!("{} blocks in 4096 chunks", "6,184,960")), "{said:?}");
    assert!(said[1].contains("gems:ruby_ore") && said[1].ends_with("20,480") && said[2].contains("oak_log §b6,144,000"), "{said:?}");

    // They end with their plugin.
    work(&mut rt, &mut g, "spin");
    std::thread::sleep(Duration::from_millis(50));
    let began = Instant::now();
    rt.disable_all(&mut g);
    assert!(began.elapsed() < Duration::from_millis(500), "{:?}", began.elapsed());
}

#[test]
fn plugins_make_land_on_other_threads() {
    let Some(dir) = folder("land", &["misbehave", "realms", "bank"]) else { return };
    let mut g = Mock::new();
    let mut rt = Runtime::load(&settings(&dir)).unwrap();
    rt.enable_all(&mut g);
    let makes = |id: &str| rt.plugins.iter().find(|p| p.info.id == id).unwrap().land.as_ref().unwrap().0.clone();
    let wanted = |land: &str, x: i32, z: i32| Wanted { world: "a:b".into(), land: land.into(), seed: 5, x, z, min_y: -64, height: 384, biomes: 5 };
    assert!(!rt.has_timers());

    // Several threads ask for the same chunks, each in its own order, and hear the same.
    let realms = makes("realms");
    let maze: Vec<Vec<Land>> = std::thread::scope(|s| {
        let hands: Vec<_> = (0..3)
            .map(|t| {
                let (realms, wanted) = (&realms, &wanted);
                s.spawn(move || {
                    let mut got: Vec<(i32, Land)> = (0..36).map(|i| (i * 7 + t * 11) % 36).map(|i| (i, realms.make(&wanted("maze", i % 6, i / 6)).unwrap())).collect();
                    got.sort_by_key(|(i, _)| *i);
                    got.into_iter().map(|(_, l)| l).collect()
                })
            })
            .collect();
        hands.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert!(maze[0] == maze[1] && maze[1] == maze[2]);
    assert!((1..=3).contains(&realms.idle.lock().len()));
    // There is a way from one corner of the maze to all of it.
    let free = |x: i32, z: i32| (0..96).contains(&x) && (0..96).contains(&z) && maze[0][(z / 16 * 6 + x / 16) as usize].blocks[(129 * 256 + z % 16 * 16 + x % 16) as usize] == 0;
    let (mut seen, mut next) = (std::collections::BTreeSet::from([(2, 1)]), vec![(2, 1)]);
    while let Some((x, z)) = next.pop() {
        for to in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
            if free(to.0, to.1) && seen.insert(to) {
                next.push(to);
            }
        }
    }
    let all = (0..96 * 96).filter(|i| free(i % 96, i / 96)).count();
    assert!(all > 5000 && all < 7500 && seen.len() == all, "{} of {all}", seen.len());
    let barrels: usize = maze[0].iter().map(|l| l.contents.len()).sum();
    assert!((5..60).contains(&barrels), "{barrels}");
    let isles = realms.make(&wanted("islands", 0, 0)).unwrap();
    assert!(isles.dressed && isles.biomes.len() == 16 && isles.blocks.len() > 100 * 256);
    assert_eq!(realms.make(&wanted("moon", 0, 0)), Err(Trouble::Mistake("there is no land moon".into())));
    assert_eq!(makes("bank").make(&wanted("maze", 0, 0)), Err(Trouble::Hopeless("the plugin makes no land".into())));

    // What goes wrong stays with the copy it goes wrong in.
    let bad = makes("misbehave");
    let ask = |land: &str| bad.make(&wanted(land, 0, 0));
    let stone = crate::data::generated::STONE;
    assert_eq!(ask("reach").unwrap().blocks[0], stone, "nothing there is to be done but land");
    assert_eq!(ask("blocks"), Err(Trouble::Mistake("unknown block mud_brick: did you mean minecraft:mud_bricks?".into())));
    assert_eq!(ask("tired"), Err(Trouble::Mistake("no more".into())), "it is the same copy as before");
    let began = Instant::now();
    assert_eq!(ask("spin"), Err(Trouble::Mistake("it ran for too long".into())));
    // (A second of its own work, which takes longer on a machine that has too much to do.)
    assert!((900..25_000).contains(&began.elapsed().as_millis()), "{:?}", began.elapsed());
    assert!(ask("tired").is_ok(), "a new one");
    assert!(matches!(ask("crash"), Err(Trouble::Mistake(_))));
    assert!(ask("tired").is_ok() && rt.list().iter().all(|p| p.2));
    // They are let go when they have had nothing to do for a while.
    assert!(rt.has_timers());
    for land in ["misbehave", "realms", "bank"].map(makes) {
        for (since, ..) in land.idle.lock().iter_mut() {
            *since -= ground::IDLE * 2;
        }
    }
    rt.tick(&mut g);
    assert!(!rt.has_timers());
}

#[test]
fn sandbox_holds_against_a_misbehaving_plugin() {
    let Some(dir) = folder("sandbox", &["misbehave", "showcase"]) else { return };
    let mut g = Mock::new();
    let mut rt = Runtime::load(&Settings { timeout_ms: 300, ..settings(&dir) }).unwrap();
    rt.enable_all(&mut g);
    let cmds = rt.take_commands().unwrap();
    let run = |rt: &mut Runtime, g: &mut Mock, name: &str| {
        let t = Instant::now();
        rt.on_command(g, command(&cmds, name), CommandSender::Console, &[]);
        (g.take(), t.elapsed())
    };

    let (out, _) = run(&mut rt, &mut g, "files");
    assert_eq!(out, ["console files ok"]);
    assert_eq!(std::fs::read_to_string(dir.join("misbehave/note.txt")).unwrap(), "kept");
    let (out, _) = run(&mut rt, &mut g, "escape");
    assert_eq!(out, ["console no /etc/passwd, no ../../etc/passwd, no /../misbehave.wasm, no ../misbehave.wasm, no network, no links"]);
    let (out, _) = run(&mut rt, &mut g, "badcmd");
    assert_eq!(out, ["console all refused"]);
    let (out, _) = run(&mut rt, &mut g, "tune");
    let heard = ["minecraft:", "minecraft:block.bell.use", "gems:chime"].map(|n| [format!("sound {n} None"), format!("quiet 1 Some({n:?})")]);
    assert_eq!(out, [heard.concat(), vec!["quiet 1 None".into()]].concat());
    // Sleeping does not stall the game.
    let (out, took) = run(&mut rt, &mut g, "nap");
    assert!(took < Duration::from_millis(250), "{took:?}");
    assert_eq!(out.len(), 1);
    assert!(out[0].starts_with("console napped "), "{out:?}");

    // A command that takes longer than a call may is not the plugin's fault.
    let (out, took) = run(&mut rt, &mut g, "order");
    assert!(took >= Duration::from_millis(600), "{took:?}");
    assert_eq!(out, ["run locate structure rare", "console found"]);
    assert!(rt.list()[0].2, "still enabled");

    // An endless loop is stopped after the time limit and the plugin is disabled.
    let (out, took) = run(&mut rt, &mut g, "spin");
    assert!(out.is_empty());
    assert!(took < Duration::from_millis(1500), "{took:?}");
    assert_eq!(rt.list()[0], ("misbehave".into(), "0.1.0".into(), false));
    // Its commands go away, and the other plugin keeps working.
    let cmds2 = rt.take_commands().expect("commands changed");
    assert!(cmds2.iter().all(|c| c.plugin == 1), "{cmds2:?}");
    assert!(rt.on_command(&mut g, command(&cmds2, "where"), CommandSender::Console, &[]));
    assert_eq!(g.take(), ["console 2 player(s) online"]);
    // A disabled plugin is not called again.
    let (out, took) = run(&mut rt, &mut g, "spin");
    assert!(out.is_empty() && took < Duration::from_millis(50));

    // Nor may it have the server work for it without end.
    let mut patient = Runtime::load(&Settings { timeout_ms: 100, ..settings(&dir) }).unwrap();
    patient.enable_all(&mut g);
    patient.take_commands();
    let (out, took) = run(&mut patient, &mut g, "orders");
    assert!((3..6).contains(&out.len()), "{out:?}");
    assert!((1800..3500).contains(&took.as_millis()), "{took:?}");
    assert!(!patient.list()[0].2);

    // Running out of memory and panicking also stop only that plugin.
    for cmd in ["hog", "crash"] {
        let mut rt = start(&dir, &mut g);
        let (out, _) = run(&mut rt, &mut g, cmd);
        assert!(out.is_empty(), "{cmd}: {out:?}");
        assert!(!rt.list()[0].2, "{cmd}: still enabled");
        assert!(rt.list()[1].2);
        let steve = g.get(1).unwrap();
        assert_eq!(rt.on_chat(&mut g, &steve, "darn".into()), Some(("d*rn".into(), None)));
        g.take();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What its database waits for is not the plugin's fault: a disk that is slow, or here another
/// program that has the file for longer than a call may take.
#[test]
#[cfg(unix)]
fn a_plugin_is_not_stopped_for_what_its_database_waits_for() {
    let Some(dir) = folder("bank-waits", &["bank"]) else { return };
    let mut g = Mock::new();
    let mut rt = Runtime::load(&Settings { timeout_ms: 50, ..settings(&dir) }).expect("plugins load");
    rt.enable_all(&mut g);
    let cmds = rt.take_commands().expect("commands");
    let steve = g.get(1).unwrap();
    let mut pay = |rt: &mut Runtime| {
        g.take();
        let began = Instant::now();
        rt.on_command(&mut g, command(&cmds, "bank"), CommandSender::Player(steve.clone()), &args(&["pay", "alex", "30"]));
        (g.take(), began.elapsed())
    };
    let other = rusqlite::Connection::open(dir.join("sqlite.databases/bank.sqlite")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (said, took) = pay(&mut rt);
    assert!(took > Duration::from_millis(80), "{took:?}");
    assert!(said.len() == 1 && said[0].contains("locked"), "{said:?}");
    assert!(rt.list()[0].2, "still enabled");
    other.execute_batch("ROLLBACK").unwrap();
    assert_eq!(pay(&mut rt).0.len(), 2);
    drop(rt);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Nor for a machine that stands still, or lets others work first: a plugin that hardly did anything
/// in all that time goes on. But not without an end.
#[test]
fn a_plugin_is_not_stopped_for_a_machine_that_stands_still() {
    let Some(dir) = folder("stands", &["misbehave"]) else { return };
    let mut g = Mock::new();
    let mut rt = Runtime::load(&Settings { timeout_ms: 100, ..settings(&dir) }).expect("plugins load");
    rt.enable_all(&mut g);
    let cmds = rt.take_commands().expect("commands");
    let mut stand = |g: &mut Mock, still: u64, times: &str| {
        g.still = Duration::from_millis(still);
        let began = Instant::now();
        rt.on_command(g, command(&cmds, "stand"), CommandSender::Console, &args(&[times]));
        (g.take(), began.elapsed(), rt.list()[0].2)
    };
    let (said, took, runs) = stand(&mut g, 80, "6");
    assert!(took > Duration::from_millis(480), "{took:?}");
    assert_eq!((said, runs), (vec!["console still here (252)".to_string()], true));
    // All at once, before the clock has looked at it the first time.
    let (said, _, runs) = stand(&mut g, 700, "1");
    assert_eq!((said, runs), (vec!["console still here (42)".to_string()], true));
    // Twenty times as long as a call may take, and what is its own.
    let (said, took, runs) = stand(&mut g, 80, "1000");
    assert!((2000..10_000).contains(&took.as_millis()), "{took:?}");
    assert_eq!((said, runs), (vec![], false));
    let _ = std::fs::remove_dir_all(&dir);
}

/// But one that is stuck in its database is stopped: whether it computes there without end, or waits
/// again and again.
#[test]
fn a_plugin_stuck_in_its_database_is_stopped() {
    let Some(dir) = folder("db-stuck", &["misbehave"]) else { return };
    let mut g = Mock::new();
    let file = dir.join("sqlite.databases/misbehave.sqlite");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let other = rusqlite::Connection::open(&file).unwrap();
    other.execute_batch("PRAGMA journal_mode=WAL; BEGIN IMMEDIATE").unwrap();
    for (cmd, most) in [("sums", 10_000), ("queue", 10_000)] {
        let mut rt = Runtime::load(&Settings { timeout_ms: 100, ..settings(&dir) }).expect("plugins load");
        rt.enable_all(&mut g);
        let cmds = rt.take_commands().expect("commands");
        let began = Instant::now();
        rt.on_command(&mut g, command(&cmds, cmd), CommandSender::Console, &[]);
        assert!(began.elapsed() < Duration::from_millis(most), "{cmd}: {:?}", began.elapsed());
        assert!(!rt.list()[0].2, "{cmd}: still enabled");
    }
    drop(other);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder with a plugin that is kept as it was built for an older API (`plugin-sdk/older/<file>.wasm.gz`).
fn folder_of_an_older(file: &str, plugin: &str) -> PathBuf {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("plugin-sdk/older/{file}.wasm.gz"));
    let mut wasm = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(std::fs::File::open(file).unwrap()), &mut wasm).unwrap();
    let dir = std::env::temp_dir().join(format!("flint-plugins-older-{plugin}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{plugin}.wasm")), wasm).unwrap();
    dir
}

/// A plugin in Java that was built for API 0.105 and never since, with the SDK as it was at first. (What the others
/// in Java and Kotlin do is in their own tests, which `the_examples_pass_their_tests` plays.)
#[test]
fn a_plugin_in_java_of_an_older_api_runs() {
    let dir = folder_of_an_older("hello-java-0.105.0", "hello-java");
    let mut rt = Runtime::load(&settings(&dir)).expect("plugins load");
    let mut g = Mock::new();
    rt.enable_all(&mut g);
    assert_eq!(rt.list(), vec![("hello-java".into(), "0.1.0".into(), true)]);
    assert_eq!(rt.standings()[0].older.as_deref(), Some("0.105.0"));
    let cmds = rt.take_commands().expect("commands");
    let steve = g.get(1).unwrap();
    assert!(rt.on_command(&mut g, command(&cmds, "hello"), CommandSender::Player(steve.clone()), &[]));
    assert!(rt.on_command(&mut g, command(&cmds, "hello"), CommandSender::Player(steve.clone()), &args(&["wörld"])));
    assert_eq!(g.take(), ["msg 1 §eHello, Steve!", "msg 1 §eHello, wörld!"]);
    rt.on_join(&mut g, &steve);
    assert_eq!(g.take(), ["msg 1 §aWelcome, Steve! §7You joined from Java Edition."]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plugin that was built for API 0.51 and never since: `gems`, as it was on that day.
#[test]
fn a_plugin_of_an_older_api_runs() {
    let dir = folder_of_an_older("gems-0.51.0", "gems");

    // The second time its code is there already.
    for _ in 0..2 {
        let mut rt = Runtime::load(&settings(&dir)).expect("plugins load");
        let declared = rt.content();
        let blocks: Vec<_> = declared.blocks.iter().map(|(_, b)| b).collect();
        assert_eq!((declared.items.len(), blocks.len(), declared.loot.len(), declared.land.len()), (10, 15, 3, 4));
        let named = |name: &str| *blocks.iter().find(|b| b.name == name).unwrap();
        // The picture of the seeds was a part of the plant then.
        assert!(named("ruby_wheat").item_texture.as_ref().is_some_and(|t| t.starts_with(b"\x89PNG")));
        assert!(named("ruby_rose").plant.is_some() && named("ruby_rose").item_texture.is_none());
        assert!(named("ruby_brick_stairs").shape == BlockShape::Stairs && !named("ruby_brick_stairs").redstone_only);
        let (_, pick) = declared.items.iter().find(|(_, i)| i.name == "ruby_pickaxe").unwrap();
        assert!(pick.repaired_by.is_none() && pick.enchanting.is_none() && matches!(&pick.behaviour, ItemBehaviour::Tool(t) if t.durability == Some(800)), "{:?}", pick.behaviour);

        let mut g = Mock::new();
        g.players[0].op_level = 2;
        rt.enable_all(&mut g);
        assert_eq!(rt.list(), vec![("gems".into(), "0.1.0".into(), true)]);
        assert_eq!(rt.standings()[0].older.as_deref(), Some("0.51.0"));
        let cmds = rt.take_commands().expect("commands");
        let (steve, alex) = (g.get(1).unwrap(), g.get(2).unwrap());
        assert!(rt.on_command(&mut g, command(&cmds, "gems"), CommandSender::Player(steve.clone()), &[]));
        let log = g.take();
        assert!(log.contains(&"give 1 gems:wand 1".to_string()) && log.contains(&"give 1 gems:ruby 8".to_string()), "{log:?}");
        assert!(rt.on_block_break(&mut g, &alex, block(3, -50, 3), "minecraft:redstone_ore[lit=false]", None));
        assert_eq!(g.take(), ["drop gems:ruby - at 3.5 -49.5 3.5"]);
        let held = stack("gems:wand", 1);
        assert!(!rt.on_interact(&mut g, &steve, Hand::MainHand, Some(&held), None));
        assert!(g.take().contains(&"bar 1 §dRubies left: 7".to_string()));
        let armed = Player { held_item: Some(held.clone()), sneaking: true, ..steve.clone() };
        assert!(!rt.on_block_hit(&mut g, &armed, block(1, 2, 3), "minecraft:stone", Direction::East));
        assert_eq!(g.take(), ["msg 1 §dThe wand taps the east side of minecraft:stone"]);
        // What there was not yet goes by without it.
        assert!(rt.on_shield_block(&mut g, &steve, &stack("minecraft:shield", 1), 4.0, "minecraft:mob_attack", None));
        assert!(g.take().is_empty());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What plugins may not do is still called what it was when that was written (`no_links`).
#[test]
fn the_sandbox_is_put_together() {
    linker(&engine().unwrap()).map(|_| ()).unwrap();
}

#[test]
fn bad_plugin_files_are_refused() {
    let Some(dir) = folder("refused", &["hello"]) else { return };
    let src = wasm_dir().unwrap();
    std::fs::write(dir.join("junk.wasm"), b"not webassembly").unwrap();
    // A plain WebAssembly module (not a component).
    std::fs::write(dir.join("module.wasm"), b"\0asm\x01\0\0\0").unwrap();
    // The same plugin twice.
    std::fs::copy(src.join("hello.wasm"), dir.join("hello2.wasm")).unwrap();
    // Built for an API version this server does not have (same-length edit of the names).
    let bytes = std::fs::read(src.join("showcase.wasm")).unwrap();
    let mut newer = bytes.clone();
    let (from, to) = (format!("flint:plugin/server@{API_VERSION}"), format!("flint:plugin/server@{}9", API_VERSION.strip_suffix('0').unwrap()));
    let (from, to) = (from.as_bytes(), to.as_bytes());
    let mut n = 0;
    for i in 0..newer.len().saturating_sub(from.len()) {
        if &newer[i..i + from.len()] == from {
            newer[i..i + from.len()].copy_from_slice(to);
            n += 1;
        }
    }
    assert!(n > 0);
    std::fs::write(dir.join("newer.wasm"), &newer).unwrap();

    let engine = engine().unwrap();
    let linker = linker(&engine).unwrap();
    let load = |name: &str| {
        let code = compiled::component(&engine, &dir.join(name), &code_folder(), || ())?;
        identify(&engine, &linker, &code, &settings(&dir), None).map(|(_, info, _)| info.id)
    };
    assert!(load("junk.wasm").unwrap_err().starts_with("not a WebAssembly component"));
    assert!(load("module.wasm").unwrap_err().starts_with("not a WebAssembly component"));
    let why = load("newer.wasm").unwrap_err();
    assert!(why.starts_with("built for Flint plugin API ") && why.ends_with(&format!(", which is newer than this server's {API_VERSION}: it needs a newer Flint")), "{why}");
    assert_eq!(load("hello.wasm").unwrap(), "hello");

    // The whole folder: only one hello runs, and the rest is skipped and accounted for.
    let mut g = Mock::new();
    let rt = start(&dir, &mut g);
    assert_eq!(rt.list(), vec![("hello".into(), "0.1.0".into(), true)]);
    let files: Vec<&str> = rt.unused().iter().map(|(f, _)| f.as_str()).collect();
    assert!(files.len() == 4 && ["junk.wasm", "module.wasm", "newer.wasm"].iter().all(|f| files.contains(f)), "{:?}", rt.unused());
    assert!(rt.unused()[3].1.contains("which is the one in use. You can delete it"), "{:?}", rt.unused());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The graves example: what a player leaves goes into a gravestone, which is theirs for an hour.
#[test]
fn graves_keep_what_the_dead_had() {
    let Some(dir) = folder("graves", &["graves"]) else { return };
    let mut g = Mock::new();
    let mut rt = start(&dir, &mut g);
    assert_eq!(rt.content().blocks.iter().map(|(_, b)| b.name.as_str()).collect::<Vec<_>>(), ["grave"]);
    let cmds = rt.take_commands().expect("commands");
    let (steve, alex) = (g.get(1).unwrap(), g.get(2).unwrap());
    let sword = stack("minecraft:diamond_sword", 1);

    // A bond takes something in the hand, and three levels.
    let bind = |rt: &mut Runtime, g: &mut Mock, held_item: Option<ItemStack>, level: i32| {
        let who = Player { held_item, level, ..steve.clone() };
        assert!(rt.on_command(g, command(&cmds, "soulbound"), CommandSender::Player(who), &[]));
        (g.take().join("|"), g.inv.get(&1).and_then(|inv| inv[0].clone()))
    };
    assert_eq!(bind(&mut rt, &mut g, None, 9).0, "msg 1 §cHold what you want to keep.");
    let (said, item) = bind(&mut rt, &mut g, Some(sword.clone()), 2);
    assert!(said == "msg 1 §cA bond takes 3 levels." && item.is_none());
    let (said, bound) = bind(&mut rt, &mut g, Some(sword.clone()), 3);
    let bound = bound.unwrap();
    assert!(said.ends_with("msg 1 §aNot even death will part you."), "{said}");
    assert_eq!((bound.id.as_str(), bound.lore.as_slice()), ("minecraft:diamond_sword", &["§7Soulbound".to_string()][..]));
    assert_eq!(bind(&mut rt, &mut g, Some(bound.clone()), 9).0, "msg 1 §cThat is yours for good already.");

    // Where they stood something is in the way: the grave is next to it.
    let ids = |items: &[ItemStack]| items.iter().map(|s| (s.id.clone(), s.count)).collect::<Vec<_>>();
    let died = |rt: &mut Runtime, g: &mut Mock| {
        let drops = PlayerDrops { items: vec![stack("minecraft:dirt", 64), bound.clone(), stack("minecraft:bread", 3)], keep: vec![], experience: 35, keep_levels: false };
        match rt.on_player_drops(g, &steve, drops) {
            Parting::Changed(d) => d,
            other => panic!("{other:?}"),
        }
    };
    g.blocks.insert((0, -60, 0), "minecraft:stone".into());
    let here = (1, -60, 0);
    g.held.insert(here, vec![None; 54]);
    let left = died(&mut rt, &mut g);
    assert_eq!((ids(&left.items), ids(&left.keep), left.experience, left.keep_levels), (vec![], vec![("minecraft:diamond_sword".into(), 1)], 0, false));
    assert!(g.blocks[&here].starts_with("graves:grave[facing="), "{:?}", g.blocks);
    assert_eq!(ids(&g.held[&here].iter().flatten().cloned().collect::<Vec<_>>()), [("minecraft:dirt".into(), 64), ("minecraft:bread".into(), 3)]);
    assert_eq!(g.take().pop().unwrap(), "msg 1 §eYour things wait for you at 1 -60 0.");

    // Without room, or where no grave can stand, they drop as ever; the bond still holds.
    for (x, z) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
        for y in -60..-56 {
            g.blocks.entry((x, y, z)).or_insert_with(|| "minecraft:stone".into());
        }
    }
    let left = died(&mut rt, &mut g);
    assert_eq!((left.items.len(), ids(&left.keep), left.experience), (2, vec![("minecraft:diamond_sword".into(), 1)], 35));
    g.blocks.remove(&(0, -58, 0));
    let left = died(&mut rt, &mut g);
    assert_eq!((left.items.len(), left.experience, g.get_block(block(0, -58, 0)).as_str()), (2, 35, "minecraft:air"), "it holds nothing here");
    g.take();

    // Alex may not look into it, nor break it; an hour later both. It is still known after a
    // restart.
    let at = block(1, -60, 0);
    let closed = |rt: &mut Runtime, g: &mut Mock, who: &Player| {
        let shut = [!rt.on_interact(g, who, Hand::MainHand, None, Some(at)), !rt.on_block_break(g, who, at, "graves:grave[facing=north]", None)];
        assert_eq!(shut[0], shut[1]);
        assert_eq!(g.take(), vec!["bar 2 §7Here lies Steve. Let them rest."; if shut[0] { 2 } else { 0 }]);
        shut[0]
    };
    assert!(closed(&mut rt, &mut g, &alex) && !closed(&mut rt, &mut g, &steve));
    assert!(!closed(&mut rt, &mut g, &Player { op_level: 2, ..alex.clone() }));
    rt.disable_all(&mut g);
    drop(rt);
    let mut rt = start(&dir, &mut g);
    assert!(closed(&mut rt, &mut g, &alex));
    g.now = 72_000;
    assert!(!closed(&mut rt, &mut g, &alex));

    // No tree near it, and the undead leave a candle.
    let grows = |rt: &mut Runtime, g: &mut Mock, x: i32| rt.on_tree_grow(g, Some(&steve), block(x, -60, 0), "minecraft:oak_sapling[stage=1]", &[block(x, -59, 0)]);
    assert!(!grows(&mut rt, &mut g, 5) && grows(&mut rt, &mut g, 6));
    assert_eq!(g.take(), ["bar 1 §7Nothing grows near a grave."]);
    let some = || Drops { items: vec![stack("minecraft:bone", 2)], experience: 5 };
    let mut skeleton = entity(9, "minecraft:skeleton", None);
    skeleton.location = at_grave(8.5);
    let now = rt.on_entity_drops(&mut g, &skeleton, Some(1), some()).unwrap();
    assert_eq!((ids(&now.items), now.experience), (vec![("minecraft:bone".into(), 2), ("minecraft:candle".into(), 1)], 10));
    skeleton.location = at_grave(10.5);
    assert!(rt.on_entity_drops(&mut g, &skeleton, Some(1), some()).is_none(), "nobody touched it");

    // Broken, it gives back the experience, once.
    let nothing = || Drops { items: vec![], experience: 0 };
    assert!(rt.on_block_drops(&mut g, Some(&steve), block(1, -61, 0), "graves:grave[facing=north]", nothing()).is_none());
    assert_eq!(rt.on_block_drops(&mut g, Some(&steve), at, "graves:grave[facing=north]", nothing()).unwrap().experience, 35);
    assert!(rt.on_block_drops(&mut g, Some(&steve), at, "graves:grave[facing=north]", nothing()).is_none());
    assert!(grows(&mut rt, &mut g, 5));

    // One that a command took away is forgotten.
    g.blocks.insert(here, "minecraft:air".into());
    g.held.insert(here, vec![None; 54]);
    died(&mut rt, &mut g);
    assert!(!grows(&mut rt, &mut g, 5));
    g.blocks.insert(here, "minecraft:stone".into());
    assert!(grows(&mut rt, &mut g, 5));
    g.take();
    g.now = 0;
    assert!(!closed(&mut rt, &mut g, &alex));
    let _ = std::fs::remove_dir_all(&dir);
}

fn at_grave(x: f64) -> Location {
    at(x, -60.0, 0.5)
}

/// The vats example: what its two liquids do to who is in them.
#[test]
fn vats_hurt_hold_and_refine() {
    let Some(dir) = folder("vats", &["vats"]) else { return };
    let mut g = Mock::new();
    let mut rt = start(&dir, &mut g);
    let (_, honey) = rt.content().blocks.iter().find(|(_, b)| b.name == "honey").unwrap().clone();
    let flows = honey.fluid.unwrap();
    assert_eq!((flows.pace, flows.reach, flows.renews, flows.hardens.len(), flows.bucket_name), (20, 3, false, 2, None));
    let mut touch = |g: &mut Mock, who: &Entity, liquid: &str, eyes: bool| {
        rt.on_fluid_touch(g, who, block(0, -60, 0), liquid, eyes);
        g.take()
    };
    let cow = entity(9, "minecraft:cow", None);
    assert_eq!(touch(&mut g, &cow, "vats:acid", false), ["hurt 9 by 2"]);
    assert_eq!(touch(&mut g, &cow, "vats:acid", true), ["hurt 9 by 4"]);
    assert_eq!(touch(&mut g, &cow, "vats:honey", false), ["effect 9 minecraft:slowness 2", "effect 9 minecraft:regeneration 0"]);
    // What is thrown into the acid is gone, and raw ore comes back as twice as many ingots.
    let thrown = |item: ItemStack| Entity { item: Some(item), ..entity(7, "minecraft:item", None) };
    assert_eq!(touch(&mut g, &thrown(stack("minecraft:dirt", 5)), "vats:acid", true).len(), 2, "gone, with a sound");
    let made = touch(&mut g, &thrown(stack("minecraft:raw_iron", 64)), "vats:acid", true);
    assert_eq!(made.iter().filter(|l| l.starts_with("drop minecraft:iron_ingot")).count(), 2, "{made:?}");
    for kept in ["minecraft:iron_ingot", "minecraft:netherite_scrap"] {
        assert!(touch(&mut g, &thrown(stack(kept, 1)), "vats:acid", true).is_empty(), "{kept}");
    }
    assert!(touch(&mut g, &thrown(stack("minecraft:dirt", 1)), "vats:honey", true).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The rigging example: what its blocks are, a rope that is let down and cut, and a gauge.
#[test]
fn rigging_lets_ropes_down_and_reads_chests() {
    let Some(dir) = folder("rigging", &["rigging"]) else { return };
    let mut g = Mock::new();
    let mut rt = start(&dir, &mut g);
    let blocks = rt.content().blocks.clone();
    let of = |name: &str| blocks.iter().find(|(_, b)| b.name == name).unwrap().1.clone();
    let shapes = ["rope", "iron_ladder", "ember_lantern", "gauge"].map(|n| (of(n).shape, of(n).climbable, of(n).waterlogs));
    let want = [(BlockShape::Chain, true, true), (BlockShape::Ladder, false, true), (BlockShape::Lantern, false, true), (BlockShape::Panel, false, false)];
    assert_eq!(shapes, want);
    let (creak, hiss) = (of("rope").sounds.unwrap(), of("ember_lantern").sounds.unwrap());
    assert_eq!((creak.breaks.as_deref(), creak.steps, creak.volume), (Some("rigging:creak"), None, 1.0));
    assert_eq!((hiss.breaks.as_deref(), hiss.places, hiss.pitch), (Some("minecraft:block.fire.extinguish"), None, 1.4));

    // Rope used on rope: let down until it is at the ground.
    let (mut steve, rope) = (g.get(1).unwrap(), "rigging:rope[axis=y,waterlogged=false]");
    steve.game_mode = GameMode::Survival;
    g.inv.insert(1, vec![Some(stack("rigging:rope", 8))]);
    g.blocks.insert((0, 4, 0), rope.into());
    g.blocks.insert((0, 1, 0), "minecraft:stone".into());
    g.take();
    let held = stack("rigging:rope", 8);
    let mut on = |g: &mut Mock, who: &Player, y: i32| rt.on_interact(g, who, Hand::MainHand, Some(&held), Some(block(0, y, 0)));
    assert!((0..3).all(|_| !on(&mut g, &steve, 4)), "nothing is placed against it, but when they sneak");
    g.blocks.remove(&(0, 2, 0));
    steve.sneaking = true;
    assert!(on(&mut g, &steve, 4));
    assert_eq!((g.blocks[&(0, 3, 0)].as_str(), g.inv[&1][0].as_ref().unwrap().count), (rope, 6));
    g.blocks.insert((0, 2, 0), rope.into());
    // Cut at the top: the rest comes down, unless it is still there. (Timers run on the clock.)
    let later = |rt: &mut Runtime, g: &mut Mock, ms: u64| {
        std::thread::sleep(Duration::from_millis(ms));
        rt.tick(g);
        g.take()
    };
    g.take();
    assert!(rt.on_block_break(&mut g, &steve, block(0, 4, 0), rope, None));
    assert_eq!(later(&mut rt, &mut g, 110), Vec::<String>::new());
    assert!(rt.on_block_break(&mut g, &steve, block(0, 4, 0), rope, None));
    g.blocks.remove(&(0, 4, 0));
    assert_eq!(later(&mut rt, &mut g, 110), ["break 0 3 0 true", "break 0 2 0 true"]);

    // A gauge reads the chest behind it, twice a second, for as long as it hangs there.
    assert!(rt.on_block_place(&mut g, &steve, block(9, 0, 8), "rigging:gauge[facing=north,level=empty]", Direction::North));
    g.blocks.insert((9, 0, 8), "rigging:gauge[facing=north,level=empty]".into());
    let slots = |full: usize| (0..27).map(|i| (i < full).then(|| stack("minecraft:dirt", 1))).collect::<Vec<_>>();
    for (full, level) in [(1, Some("some")), (13, None), (14, Some("most")), (27, Some("full")), (0, Some("empty"))] {
        g.held.insert((9, 0, 9), slots(full));
        assert_eq!(later(&mut rt, &mut g, 600), level.map(|l| format!("level={l}")).into_iter().collect::<Vec<_>>(), "{full}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The example written in JavaScript, whose engine comes along in its file:
///   cd plugin-sdk/js && npm install && npm run examples
/// Skipped where it is not built, unless FLINT_REQUIRE_JS_PLUGIN is set (CI).
#[test]
fn a_plugin_in_javascript_runs_as_any_other() {
    if !wasm_dir().is_some_and(|d| d.join("fortune.wasm").is_file()) {
        assert!(std::env::var_os("FLINT_REQUIRE_JS_PLUGIN").is_none(), "build the JavaScript example: cd plugin-sdk/js && npm install && npm run examples");
        return;
    }
    let dir = folder("javascript", &["fortune"]).unwrap();
    assert_eq!(super::impact::of_file(&dir.join("fortune.wasm")), Some(1));
    let mut g = Mock { land: Some(Arc::new(Plains)), ..Mock::new() };
    let mut rt = Runtime::load(&settings(&dir)).expect("plugins load");
    assert_eq!(rt.standings()[0].wants, Some(Powers::NONE), "its file names only what it calls");
    let declared = rt.content();
    let (plugin, cookie) = &declared.items[0];
    assert_eq!((plugin.as_str(), cookie.name.as_str(), cookie.max_stack), ("fortune", "cookie", 16));
    assert!(cookie.texture.starts_with(b"\x89PNG") && matches!(&cookie.behaviour, ItemBehaviour::Food(f) if f.nutrition == 2 && f.eat_ticks == 16));
    assert!(matches!(&declared.recipes[0].1.input, RecipeInput::Shapeless(from) if from.len() == 3));
    rt.enable_all(&mut g);
    assert_eq!(rt.list(), vec![("Fortune Cookies".into(), "0.1.0".into(), true)]);
    let cmds = rt.take_commands().expect("commands");
    let (steve, alex) = (g.get(1).unwrap(), g.get(2).unwrap());
    let run = |rt: &mut Runtime, g: &mut Mock, who: &Player, words: &[&str]| {
        assert!(rt.on_command(g, command(&cmds, "fortune"), CommandSender::Player(who.clone()), &args(words)));
        g.take()
    };
    let steve = Player { op_level: 2, ..steve };
    assert_eq!(run(&mut rt, &mut g, &steve, &[]), ["give 1 fortune:cookie 4"]);
    assert_eq!(run(&mut rt, &mut g, &alex, &[]), ["msg 2 §cBake them: wheat, cocoa beans and paper."]);

    // Eating one: a line at once, and what is on the paper a second later, out of the same function.
    assert!(rt.on_consume(&mut g, &steve, &stack("fortune:cookie", 1)));
    assert_eq!(g.take(), ["bar 1 §7There is a paper in it..."]);
    rt.tick(&mut g);
    assert!(g.take().is_empty(), "not a second yet");
    std::thread::sleep(Duration::from_millis(1100));
    rt.tick(&mut g);
    let log = g.take();
    assert!(log.len() == 1 && log[0].starts_with("msg 1 §o\"") && log[0].ends_with('"'), "{log:?}");
    assert_eq!(run(&mut rt, &mut g, &steve, &["eaters"]), ["msg 1 §6Steve§r ate 1"]);

    // A form it waits for.
    assert!(run(&mut rt, &mut g, &steve, &["write"]).is_empty());
    let answer = FormResponse::Values(vec![FormValue::Text("You are being tested.".into()), FormValue::Toggle(true)]);
    rt.on_form_response(&mut g, "fortune", &steve, 1, &answer);
    assert_eq!(g.take(), ["msg 1 §6Somebody will find it in a cookie."]);

    // Work on another core, in a copy of the plugin. (Three of the five rows of chunks are there.)
    let steve = Player { location: Location { x: 3.0, z: -20.0, ..steve.location.clone() }, ..steve };
    assert!(run(&mut rt, &mut g, &steve, &["wheat"]).is_empty());
    assert_eq!(wait_for(&mut rt, &mut g, 1), ["msg 1 §6The ripe wheat around is good for 600 cookies."]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `storage.homes ??= {}` at the top of a script's file, where nothing runs yet: each copy of the script does that,
/// and only what the one that is enabled does stays.
#[test]
fn a_script_keeps_things_at_the_top_of_its_file() {
    if !super::scripts::tests::can_run() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("flint-plugins-keeps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let code = "storage.homes ??= { first: 1 }
const homes = storage.homes, before = storage.starts ?? 0
storage.starts = before + 1
storage.list ??= []
storage.list.push(storage.starts)
const visits = storage.table('visits', 0)
visits.all++
db.run('CREATE TABLE IF NOT EXISTS seen (n INTEGER)')
db.run('INSERT INTO seen VALUES (?)', storage.starts)
if (homes.broken) homes.broken.gone.away
const says = () => JSON.stringify([homes, storage.starts, storage.list, visits.all, db.all('SELECT n FROM seen').map(row => row.n)])
export default {
  jobs: { count: given => given + 1 },
  commands: {
    async keeps({ reply, args }) {
      if (args[0]) homes[args[0]] = await job('count', 6)
      reply(says())
    },
  },
}";
    std::fs::write(dir.join("keeps.js"), code).unwrap();
    let load = || {
        let mut rt = Runtime::load(&settings(&dir)).expect("plugins load");
        rt.content();
        rt
    };
    let says = |rt: &mut Runtime, g: &mut Mock, words: &[&str]| {
        let cmds = rt.take_commands().unwrap_or_else(|| panic!("no commands"));
        let steve = g.get(1).unwrap();
        assert!(rt.on_command(g, command(&cmds, "keeps"), CommandSender::Player(steve), &args(words)));
        wait_for(rt, g, 1)
    };
    let mut g = Mock { land: Some(Arc::new(Plains)), ..Mock::new() };
    let mut first = load();
    first.enable_all(&mut g);
    g.take();
    assert_eq!(says(&mut first, &mut g, &["cave"]), [r#"msg 1 [{"first":1,"cave":7},1,[1],1,[1]]"#]);
    // (As in a live update: the next server's plugins are ready while those of the old one still run and keep things.)
    let mut second = load();
    first.disable_all(&mut g);
    drop(first);
    second.enable_all(&mut g);
    g.take();
    assert_eq!(says(&mut second, &mut g, &[]), [r#"msg 1 [{"first":1,"cave":7},2,[1,2],2,[1,2]]"#]);
    second.disable_all(&mut g);
    drop(second);
    // What is wrong with it only now, with what is there, is told as anything else.
    let kept = dir.join("keeps").join("storage.json");
    let text = std::fs::read_to_string(&kept).unwrap();
    std::fs::write(&kept, text.replace("cave", "broken")).unwrap();
    let mut third = load();
    third.enable_all(&mut g);
    assert!(!third.list()[0].2);
    let why = third.standings()[0].why.clone();
    assert!(why.as_ref().is_some_and(|why| why.contains("away")), "{why:?}");
    assert!(std::fs::read_to_string(&kept).unwrap().contains(r#""starts":"2""#));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The example written in Python, which comes along in its file:
///   pip install ./plugin-sdk/python
///   flint-plugin build plugin-sdk/python/examples/quiz --out plugin-sdk/target/wasm32-wasip2/release/quiz.wasm
/// Skipped where it is not built, unless FLINT_REQUIRE_PYTHON_PLUGIN is set (CI).
#[test]
fn a_plugin_in_python_runs_as_any_other() {
    if !wasm_dir().is_some_and(|d| d.join("quiz.wasm").is_file()) {
        assert!(std::env::var_os("FLINT_REQUIRE_PYTHON_PLUGIN").is_none(), "build the Python example: see plugin-sdk/python/README.md");
        return;
    }
    let dir = folder("python", &["quiz"]).unwrap();
    assert_eq!(super::impact::of_file(&dir.join("quiz.wasm")), Some(1));
    let mut g = Mock { land: Some(Arc::new(Plains)), ..Mock::new() };
    let mut rt = Runtime::load(&settings(&dir)).expect("plugins load");
    assert_eq!(rt.standings()[0].wants, Some(Powers::NONE), "its file names only what it calls");
    let declared = rt.content();
    let (plugin, trophy) = &declared.items[0];
    assert_eq!((plugin.as_str(), trophy.name.as_str(), trophy.max_stack, trophy.glint), ("quiz", "trophy", 16, true));
    assert!(trophy.texture.starts_with(b"\x89PNG") && matches!(&trophy.traits, Some(t) if t.rarity == Rarity::Rare && t.description == ["For somebody who knew"]));
    rt.enable_all(&mut g);
    assert_eq!(rt.list(), vec![("quiz".into(), "0.1.0".into(), true)]);
    let cmds = rt.take_commands().expect("commands");
    let (steve, alex) = (g.get(1).unwrap(), g.get(2).unwrap());
    // (Its one part is `what`: the server reads what is typed and hands it over by that name.)
    let run = |rt: &mut Runtime, g: &mut Mock, who: &Player, words: &[&str]| {
        let values = words.iter().map(|w| CommandGiven { name: "what".into(), value: CommandValue::Text(w.to_string()) }).collect();
        let used = Used { values, ..CommandSender::Player(who.clone()).into() };
        let known = rt.on_command(g, command(&cmds, "quiz"), used, &args(words));
        (known, g.take())
    };
    assert_eq!(run(&mut rt, &mut g, &steve, &["top"]), (true, vec!["msg 1 Nobody has won yet.".into()]));

    // A question for everybody, and the first who knows it: a function that waits for the chat.
    let (_, asked) = run(&mut rt, &mut g, &steve, &[]);
    let question = asked[0].strip_prefix("broadcast §eQuiz: ").unwrap_or_else(|| panic!("{asked:?}"));
    let known = include_str!("../../plugin-sdk/python/examples/quiz/questions.txt").lines().find_map(|l| l.strip_prefix(question)).expect("a question of its own");
    let answers: Vec<&str> = known.trim_start_matches(" |").split('|').map(str::trim).collect();
    assert_eq!(run(&mut rt, &mut g, &alex, &[]).1, ["msg 2 §cOne question at a time."]);
    rt.on_chat(&mut g, &steve, "I have no idea".into());
    assert!(g.take().is_empty());
    rt.on_chat(&mut g, &alex, format!(" {}", answers.last().unwrap().to_uppercase()));
    assert_eq!(g.take(), [format!("broadcast §6Alex§r knew it: {}", answers[0]), "give 2 quiz:trophy 1".into()]);
    assert_eq!(run(&mut rt, &mut g, &steve, &["top"]).1, ["msg 1 §6Alex§r knew 1"]);

    // A form it waits for, kept in its store.
    assert_eq!(run(&mut rt, &mut g, &steve, &["add"]).1, ["msg 1 §cOnly operators in the game write questions."]);
    let steve = Player { op_level: 2, ..steve };
    assert!(run(&mut rt, &mut g, &steve, &["add"]).1.is_empty());
    let answer = FormResponse::Values(vec![FormValue::Text("Who?".into()), FormValue::Text("Me, I".into())]);
    rt.on_form_response(&mut g, "quiz", &steve, 1, &answer);
    assert_eq!(g.take(), ["msg 1 §aIt will be asked."]);

    // Work on another core, in a copy of the plugin.
    let steve = Player { location: Location { x: 3.0, z: 3.0, ..steve.location.clone() }, ..steve };
    assert!(run(&mut rt, &mut g, &steve, &["land"]).1.is_empty());
    let asked = wait_for(&mut rt, &mut g, 1);
    assert_eq!(asked, ["broadcast §eQuiz: how high is the highest place around Steve? You have 20 seconds to guess"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_plugins_means_no_runtime() {
    let dir = std::env::temp_dir().join(format!("flint-plugins-empty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(Runtime::load(&settings(&dir)).is_none());
    assert!(dir.is_dir(), "the folder is made for the server owner");
    let p = Plugins::load(&settings(&dir));
    assert!(!p.subscribed(Ev::Join) && !p.timers);
    // Only the built-in /plugins command is added to the tree.
    assert!(p.command("plugins").is_none() && p.tree().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_log_says_what_takes_long_at_the_first_start() {
    let dir = std::env::temp_dir().join(format!("flint-being-made-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files: Vec<PathBuf> = (0..3).map(|i| dir.join(format!("{i}.wasm"))).collect();
    for f in &files {
        std::fs::write(f, vec![0; 800 << 10]).unwrap();
    }
    assert!(being_made(&files, 0).unwrap().starts_with("Making 3 plugin(s) ready"));
    assert_eq!(being_made(&files, 1), None, "the rest is soon done");
    std::fs::write(&files[2], vec![0; 4 << 20]).unwrap();
    assert!(being_made(&files, 1).unwrap().ends_with("1 of 3 are ready"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What comes of what waits for the plugins, `each` times over.
fn worked_off(queue: &mut Queue, each: usize, more: fn() -> Queued) -> usize {
    let mut n = 0;
    while queue.next().is_some() {
        n += 1;
        for _ in 0..each {
            let q = more();
            if !q.is_command() || queue.takes_command() {
                queue.push(q);
            }
        }
    }
    n
}

#[test]
fn what_sets_itself_off_ends() {
    let (death, command) = (|| Queued::Respawn(1), || Queued::Command(None, "again".into()));
    let mut queue = Queue::default();
    // One after the other, and as many as come of one command: all of them are done at once.
    (0..5000).for_each(|_| queue.push(death()));
    assert_eq!((worked_off(&mut queue, 0, death), queue.done()), (5000, (0, 0)));
    (0..5000).for_each(|_| queue.push(command()));
    assert_eq!((worked_off(&mut queue, 0, command), queue.done()), (5000, (0, 0)));

    // A chain of commands comes to an end, and one of events waits for the next tick.
    queue.push(command());
    assert_eq!((worked_off(&mut queue, 1, command), queue.done()), (Chain::COMMANDS as usize, (0, 0)));
    queue.push(death());
    for _ in 0..3 {
        assert_eq!((worked_off(&mut queue, 1, death), queue.done()), (Chain::EVENTS as usize, (1, 0)));
        assert!(queue.go_on());
    }
    assert_eq!((worked_off(&mut queue, 0, death), queue.done(), queue.go_on()), (1, (0, 0), false));

    // Three for each: neither takes forever, or all the memory there is.
    queue.push(command());
    let n = worked_off(&mut queue, 3, command);
    assert!((4000..4100).contains(&n) && queue.done() == (0, 0), "{n}");
    queue.push(death());
    for _ in 0..50 {
        let n = worked_off(&mut queue, 3, death);
        let (waiting, _) = queue.done();
        assert!(n <= Chain::EVENTS_AT_ONCE as usize + 1 && waiting <= Chain::WAITING, "{n} {waiting}");
        queue.go_on();
    }
}

/// One of the packs in plugin-sdk/packs in a plugins folder of its own, and what players get of it.
fn pack_of(name: &str) -> (PathBuf, PathBuf, crate::plugin::pack_files::Extra, Vec<crate::game::plugin_packs::PluginPack>) {
    let dir = std::env::temp_dir().join(format!("flint-plugins-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pack = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk/packs").join(name);
    for file in crate::plugin::packs::files_of(&pack) {
        let to = dir.join(name).join(file.strip_prefix(&pack).unwrap());
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(file, to).unwrap();
    }
    let mut rt = Runtime::load(&Settings { max_memory_mb: 64, ..settings(&dir) }).expect("it loads");
    let content = rt.content();
    (dir, pack, crate::plugin::pack_files::check(content.pack_files, Vec::new()), content.world_files)
}

/// A resource pack for Java is a plugin too, of which Bedrock players see what their game has too.
#[test]
fn a_resource_pack_for_java_is_for_players_of_both_editions() {
    if !crate::plugin::scripts_run_here() {
        return;
    }
    let (dir, pack, extra, _) = pack_of("frostfall.zip");
    for name in ["minecraft/textures/block/oak_planks.png", "minecraft/textures/block/glowstone.png.mcmeta", "frostfall/textures/font/signs.png", "frostfall/sounds/chime.ogg"] {
        assert_eq!(extra.java.get(&format!("assets/{name}")), Some(&std::fs::read(pack.join("assets").join(name)).unwrap()), "{name}: {:?}", extra.java.keys());
    }
    // (Of its overlays the one that is for this version of the game.)
    let lang: serde_json::Value = serde_json::from_slice(&extra.java["assets/minecraft/lang/en_us.json"]).unwrap();
    assert_eq!(lang["item.minecraft.apple"], "Frost Apple");
    let there = |name: &str| extra.bedrock.get(name).unwrap_or_else(|| panic!("{name}: {:?}", extra.bedrock.keys()));
    assert_eq!(there("textures/blocks/planks_oak.png"), &std::fs::read(pack.join("assets/minecraft/textures/block/oak_planks.png")).unwrap());
    for name in ["textures/blocks/grass_side.tga", "textures/items/leather_helmet.tga", "textures/entity/chest/double_normal.png", "textures/entity/chest/normal.png"] {
        there(name);
    }
    // Its signs: two for all texts, which keep their numbers, and three in a font of their own.
    let mut with_signs = extra.clone();
    let fonts = super::fonts::make(&mut with_signs, 0..0, &Default::default(), &|_| None).unwrap();
    let mut told = String::new();
    fonts.write("abc", Some("frostfall:icons"), &mut told);
    assert_eq!(told, "\u{e202}\u{e203}\u{e204}");
    let signs = crate::skin::image::Image::decode_png(&with_signs.bedrock["font/glyph_E2.png"]).unwrap();
    let drawn = |c: u32| (0..256).any(|i| signs.get(c * 16 + i % 16, i / 16)[3] > 0);
    assert_eq!((signs.w, signs.h, drawn(0), drawn(1), drawn(4), drawn(5)), (256, 256, true, true, true, false));
    let sounds: serde_json::Value = serde_json::from_slice(there("sounds/sound_definitions.json")).unwrap();
    assert_eq!(sounds["sound_definitions"]["frostfall:chime"]["sounds"], serde_json::json!([{ "name": "sounds/frostfall/chime" }]));
    assert_eq!(there("sounds/frostfall/chime.ogg"), &extra.java["assets/frostfall/sounds/chime.ogg"]);
    // What needs Mojang's own files is not there without a network.
    if crate::plugin::samples::game_file("textures/entity/sheep/sheep.tga").is_some() {
        there("textures/entity/sheep/sheep.tga");
        let texts = String::from_utf8(there("texts/en_US.lang").clone()).unwrap();
        assert!(texts.contains("item.apple.name=Frost Apple\n") && texts.contains("entity.sheep.name=Curly Sheep\n"), "{texts}");
        assert!(String::from_utf8(there("texts/de_DE.lang").clone()).unwrap().contains("=Bereifte Bretter\n"));
        assert_eq!(sounds["sound_definitions"]["mob.sheep.say"]["sounds"][1], serde_json::json!({ "name": "sounds/frostfall/bleat2", "volume": 0.8 }));
        let books: serde_json::Value = serde_json::from_slice(there("textures/flipbook_textures.json")).unwrap();
        assert_eq!(books[0]["frames"], serde_json::json!([0, 1, 2, 3, 3]), "{books}");
        // The lamp's own light moves, so that there are as many of the new ones as of its own.
        let lamp = crate::skin::image::Image::decode_png(there("textures/blocks/sea_lantern.png")).unwrap();
        assert!(lamp.w == 16 && lamp.h > 16 && (0..256).all(|i| lamp.get(i % 16, i / 16) == lamp.get(i % 16, i / 16 + 16)));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
