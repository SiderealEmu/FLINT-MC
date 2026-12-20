//! Plugin runtime tests against the example plugins in `plugin-sdk/examples`, with a mock
//! game. Build the plugins first:
//!   cd plugin-sdk && cargo build --release --target wasm32-wasip2 --workspace
//! Without them these tests are skipped, unless FLINT_REQUIRE_PLUGIN_TESTS is set (CI).

use super::*;
use std::collections::HashMap;
use std::time::Duration;

fn wasm_dir() -> Option<PathBuf> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk/target/wasm32-wasip2/release");
    if ["hello", "showcase", "misbehave"].iter().all(|n| d.join(format!("{n}.wasm")).is_file()) {
        return Some(d);
    }
    let how = "build the example plugins: cd plugin-sdk && cargo build --release --target wasm32-wasip2 --workspace";
    if std::env::var_os("FLINT_REQUIRE_PLUGIN_TESTS").is_some() {
        panic!("{how}");
    }
    eprintln!("skipped ({how})");
    None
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

fn settings(folder: &Path) -> Settings {
    Settings { enabled: true, folder: folder.to_path_buf(), max_memory_mb: 32, timeout_ms: 300 }
}

fn start(folder: &Path, host: &mut Mock) -> Runtime {
    let mut rt = Runtime::load(&settings(folder)).expect("plugins load");
    rt.enable_all(host);
    rt
}

fn player(id: i32, name: &str, edition: Edition) -> Player {
    Player {
        id,
        uuid: format!("00000000-0000-0000-0000-00000000000{id}"),
        name: name.into(),
        edition,
        location: Location { x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 },
        game_mode: GameMode::Survival,
        health: 20.0,
        max_health: 20.0,
        food: 20,
        level: 0,
        op_level: 0,
        held_item: None,
    }
}

/// A game with a few players, which records what plugins do to it.
#[derive(Default)]
struct Mock {
    players: Vec<Player>,
    log: Vec<String>,
    blocks: HashMap<(i32, i32, i32), String>,
    inv: HashMap<i32, Vec<Option<ItemStack>>>,
}

impl Mock {
    fn new() -> Mock {
        Mock { players: vec![player(1, "Steve", Edition::Java), player(2, "Alex", Edition::Bedrock)], ..Default::default() }
    }
    fn take(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }
    fn get(&self, id: i32) -> Option<Player> {
        self.players.iter().find(|p| p.id == id).cloned()
    }
}

impl Host for Mock {
    fn players(&self) -> Vec<Player> {
        self.players.clone()
    }
    fn player(&self, id: i32) -> Option<Player> {
        self.get(id)
    }
    fn find_player(&self, name: &str) -> Option<Player> {
        self.players.iter().find(|p| p.name.eq_ignore_ascii_case(name)).cloned()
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
    fn console_reply(&mut self, msg: &str) {
        self.log.push(format!("console {msg}"));
    }
    fn kick(&mut self, id: i32, reason: &str) {
        self.log.push(format!("kick {id} {reason}"));
    }
    fn teleport(&mut self, id: i32, to: Location) {
        self.log.push(format!("tp {id} {} {} {}", to.x, to.y, to.z));
    }
    fn set_game_mode(&mut self, id: i32, mode: GameMode) {
        self.log.push(format!("mode {id} {mode:?}"));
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
    fn inventory(&self, id: i32) -> Vec<Option<ItemStack>> {
        self.inv.get(&id).cloned().unwrap_or_else(|| vec![None; 41])
    }
    fn set_slot(&mut self, id: i32, slot: u8, item: Option<&ItemStack>) -> Result<(), String> {
        let inv = self.inv.entry(id).or_insert_with(|| vec![None; 41]);
        *inv.get_mut(slot as usize).ok_or("no such slot")? = item.cloned();
        Ok(())
    }
    fn get_block(&self, pos: BlockPos) -> String {
        self.blocks.get(&(pos.x, pos.y, pos.z)).cloned().unwrap_or_else(|| "minecraft:air".into())
    }
    fn set_block(&mut self, pos: BlockPos, block: &str) -> Result<(), String> {
        self.blocks.insert((pos.x, pos.y, pos.z), block.into());
        Ok(())
    }
    fn spawn_location(&self) -> Location {
        Location { x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 }
    }
    fn run_command(&mut self, line: &str) -> Vec<String> {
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

    // Commands: both plugins want /hello and the first one (by file name) keeps it.
    let cmds = rt.take_commands().expect("commands");
    let mut names: Vec<&str> = cmds.iter().map(|c| c.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["hello", "kit", "later", "setblock-here", "spawn", "where", "whereami"]);
    assert_eq!(command(&cmds, "hello").plugin, 0);
    assert_eq!(command(&cmds, "setblock-here").op_level, 2);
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
    assert_eq!(rt.on_chat(&mut g, &steve, "oh darn".into()).as_deref(), Some("oh d*rn"));
    assert_eq!(rt.on_chat(&mut g, &steve, "hi".into()).as_deref(), Some("hi"));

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
    let p = BlockPos { x: 3, y: -61, z: 0 };
    assert!(!rt.on_block_break(&mut g, &steve, p, "minecraft:gold_block"));
    assert_eq!(g.take(), ["bar 1 §cGold blocks are protected"]);
    assert!(rt.on_block_break(&mut g, &steve, p, "minecraft:stone"));
    assert!(!rt.on_block_place(&mut g, &steve, p, "minecraft:tnt[unstable=false]"));
    assert!(rt.on_block_place(&mut g, &steve, p, "minecraft:stone"));
    assert!(!rt.on_damage(&mut g, &steve, 3.0, "minecraft:fall", None));
    assert!(rt.on_damage(&mut g, &steve, 3.0, "minecraft:player_attack", Some(2)));
    g.take();

    // Events no plugin handles stop being sent.
    assert_ne!(rt.wanted() & Ev::Move.bit(), 0);
    let to = Location { x: 1.0, ..steve.location };
    assert!(rt.on_move(&mut g, &steve, steve.location, to));
    assert_eq!(rt.wanted() & Ev::Move.bit(), 0);
    assert_ne!(rt.wanted() & Ev::BlockBreak.bit(), 0);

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
fn sandbox_holds_against_a_misbehaving_plugin() {
    let Some(dir) = folder("sandbox", &["misbehave", "showcase"]) else { return };
    let mut g = Mock::new();
    let mut rt = start(&dir, &mut g);
    let cmds = rt.take_commands().unwrap();
    let mut run = |rt: &mut Runtime, g: &mut Mock, name: &str| {
        let t = Instant::now();
        rt.on_command(g, command(&cmds, name), CommandSender::Console, &[]);
        (g.take(), t.elapsed())
    };

    let (out, _) = run(&mut rt, &mut g, "files");
    assert_eq!(out, ["console files ok"]);
    assert_eq!(std::fs::read_to_string(dir.join("misbehave/note.txt")).unwrap(), "kept");
    let (out, _) = run(&mut rt, &mut g, "escape");
    assert_eq!(out, ["console no /etc/passwd, no ../../etc/passwd, no /../misbehave.wasm, no ../misbehave.wasm, no network"]);
    let (out, _) = run(&mut rt, &mut g, "badcmd");
    assert_eq!(out, ["console all refused"]);
    // Sleeping does not stall the game.
    let (out, took) = run(&mut rt, &mut g, "nap");
    assert!(took < Duration::from_millis(250), "{took:?}");
    assert_eq!(out.len(), 1);
    assert!(out[0].starts_with("console napped "), "{out:?}");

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

    // Running out of memory and panicking also stop only that plugin.
    for cmd in ["hog", "crash"] {
        let mut rt = start(&dir, &mut g);
        let (out, _) = run(&mut rt, &mut g, cmd);
        assert!(out.is_empty(), "{cmd}: {out:?}");
        assert!(!rt.list()[0].2, "{cmd}: still enabled");
        assert!(rt.list()[1].2);
        let steve = g.get(1).unwrap();
        assert_eq!(rt.on_chat(&mut g, &steve, "darn".into()).as_deref(), Some("d*rn"));
        g.take();
    }
    let _ = std::fs::remove_dir_all(&dir);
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
    let (from, to) = (b"flint:plugin/server@0.1.0", b"flint:plugin/server@0.9.0");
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
    let load = |name: &str| load_one(&engine, &linker, &dir, &dir.join(name), 10, 32 << 20).map(|p| p.info.id);
    assert!(load("junk.wasm").unwrap_err().starts_with("not a WebAssembly component"));
    assert!(load("module.wasm").unwrap_err().starts_with("not a WebAssembly component"));
    assert_eq!(load("newer.wasm").unwrap_err(), "built for Flint plugin API 0.9.0, but this server has 0.1.0");
    assert_eq!(load("hello.wasm").unwrap(), "hello");

    // The whole folder: only the first hello loads, and the rest is skipped.
    let mut g = Mock::new();
    let rt = start(&dir, &mut g);
    assert_eq!(rt.list(), vec![("hello".into(), "0.1.0".into(), true)]);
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
