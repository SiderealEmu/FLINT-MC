//! Running plugins with wasmtime: loading, the server functions plugins call, and calling
//! their events.

use super::*;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Engine, Store, StoreLimits, StoreLimitsBuilder};
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxView, WasiView};

pub mod bindings {
    wasmtime::component::bindgen!({
        path: "plugin-sdk/wit",
        world: "plugin",
    });
}

use bindings::Plugin as Bindings;
use bindings::flint::plugin::server;

/// The plugin API version this server runs (the WIT package version).
pub const API_VERSION: &str = "0.1.0";

/// How often the engine's epoch moves on; a call may run `timeout_ms` worth of epochs.
const EPOCH_MS: u64 = 50;

/// Ticks (50 ms) since the server started: plugin timers run on this clock, also while
/// nobody is online and the game does not tick.
fn now_tick() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    (START.get_or_init(Instant::now).elapsed().as_millis() / 50) as u64
}

/// A plugin's store data: its sandbox, and what it registered.
pub struct State {
    id: String,
    host: HostPtr,
    /// Who ran the command being handled (for `reply`).
    sender: Option<CommandSender>,
    wasi: WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
    commands: Vec<CommandSpec>,
    commands_dirty: bool,
    timers: Vec<Timer>,
    next_task: u32,
}

struct Timer {
    id: u32,
    due: u64,
    period: u32,
}

impl State {
    fn new(id: &str, wasi: WasiCtx, max_memory: usize) -> State {
        State {
            id: id.to_string(),
            host: HostPtr::default(),
            sender: None,
            wasi,
            table: ResourceTable::new(),
            limits: StoreLimitsBuilder::new().memory_size(max_memory).instances(64).tables(64).memories(64).build(),
            commands: Vec::new(),
            commands_dirty: false,
            timers: Vec::new(),
            next_task: 1,
        }
    }
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

struct Loaded {
    info: PluginInfo,
    store: Store<State>,
    bindings: Bindings,
    /// Events this plugin handles (bits of `Ev`); cleared as it answers `unhandled`.
    wanted: u32,
    enabled: bool,
    /// It trapped and is not called again.
    failed: bool,
}

/// The loaded plugins.
pub struct Runtime {
    plugins: Vec<Loaded>,
    /// Epochs a call may run for.
    deadline: u64,
    commands_dirty: bool,
}

fn engine() -> wasmtime::Result<Engine> {
    let mut cfg = wasmtime::Config::new();
    cfg.epoch_interruption(true);
    let engine = Engine::new(&cfg)?;
    // Moves the epoch on while the engine lives; a call past its deadline traps.
    let weak = engine.weak();
    let _ = std::thread::Builder::new().name("flint-plugin-clock".into()).spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(EPOCH_MS));
            match weak.upgrade() {
                Some(e) => e.increment_epoch(),
                None => break,
            }
        }
    });
    Ok(engine)
}

/// What plugins can import: WASI (files in their folder only, no network) and the server.
fn linker(engine: &Engine) -> wasmtime::Result<Linker<State>> {
    let mut linker = Linker::<State>::new(engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    Bindings::add_to_linker::<State, HasSelf<State>>(&mut linker, |s| s)?;
    no_sleep(&mut linker)?;
    Ok(linker)
}

/// Plugins run on the game thread, so they must never wait: `wasi:clocks` timers are
/// replaced by ones that are already due. A plugin that sleeps (`std::thread::sleep`)
/// carries on at once instead of stalling the game; waiting is what `schedule` is for.
fn no_sleep(linker: &mut Linker<State>) -> wasmtime::Result<()> {
    use wasmtime_wasi::clocks::{WasiClocksCtxView, WasiClocksView};
    use wasmtime_wasi::p2::bindings::clocks::monotonic_clock::{self, Duration, Instant};
    struct NoSleep;
    struct View<'a>(WasiClocksCtxView<'a>);
    impl wasmtime::component::HasData for NoSleep {
        type Data<'a> = View<'a>;
    }
    impl monotonic_clock::Host for View<'_> {
        fn now(&mut self) -> wasmtime::Result<Instant> {
            monotonic_clock::Host::now(&mut self.0)
        }
        fn resolution(&mut self) -> wasmtime::Result<Duration> {
            monotonic_clock::Host::resolution(&mut self.0)
        }
        fn subscribe_instant(&mut self, _when: Instant) -> wasmtime::Result<wasmtime::component::Resource<wasmtime_wasi::p2::DynPollable>> {
            monotonic_clock::Host::subscribe_duration(&mut self.0, 0)
        }
        fn subscribe_duration(&mut self, _wait: Duration) -> wasmtime::Result<wasmtime::component::Resource<wasmtime_wasi::p2::DynPollable>> {
            monotonic_clock::Host::subscribe_duration(&mut self.0, 0)
        }
    }
    linker.allow_shadowing(true);
    monotonic_clock::add_to_linker::<State, NoSleep>(linker, |s| View(s.clocks()))?;
    linker.allow_shadowing(false);
    Ok(())
}

/// The `flint:plugin` interfaces a component uses, and their versions.
fn api_versions(c: &Component, engine: &Engine) -> Vec<String> {
    let ty = c.component_type();
    let mut v: Vec<String> = ty
        .imports(engine)
        .map(|(n, _)| n.to_string())
        .chain(ty.exports(engine).map(|(n, _)| n.to_string()))
        .filter_map(|n| n.strip_prefix("flint:plugin/").and_then(|r| r.split_once('@')).map(|(_, v)| v.to_string()))
        .collect();
    v.sort();
    v.dedup();
    v
}

impl Runtime {
    /// Compile and instantiate every plugin in the folder. None when there are none.
    pub fn load(s: &Settings) -> Option<Runtime> {
        if let Err(e) = std::fs::create_dir_all(&s.folder) {
            log::warn!("cannot make the plugins folder {}: {e}", s.folder.display());
            return None;
        }
        let mut files: Vec<PathBuf> = std::fs::read_dir(&s.folder)
            .ok()?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wasm")))
            .collect();
        if files.is_empty() {
            return None;
        }
        files.sort();
        let started = Instant::now();
        let engine = match engine() {
            Ok(e) => e,
            Err(e) => {
                log::error!("plugins are off: cannot start the WebAssembly engine: {e}");
                return None;
            }
        };
        let linker = match linker(&engine) {
            Ok(l) => l,
            Err(e) => {
                log::error!("plugins are off: {e}");
                return None;
            }
        };
        let deadline = (s.timeout_ms as u64).div_ceil(EPOCH_MS).max(1) + 1;
        let max_memory = (s.max_memory_mb.max(1) as usize) << 20;
        let mut plugins: Vec<Loaded> = Vec::new();
        for f in files {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match load_one(&engine, &linker, &s.folder, &f, deadline, max_memory) {
                Ok(p) if plugins.iter().any(|o| o.info.id == p.info.id) => log::error!("plugin {name}: another plugin already has the id \"{}\"", p.info.id),
                Ok(p) => plugins.push(p),
                Err(e) => log::error!("plugin {name}: {e}"),
            }
        }
        // Compiling is a burst of allocation on this thread (one thread: plugins are small,
        // and worker threads would keep their freed memory); give it back.
        crate::release_free_memory();
        if plugins.is_empty() {
            return None;
        }
        log::info!("Loaded {} plugin(s) in {:.0} ms", plugins.len(), started.elapsed().as_secs_f64() * 1000.0);
        Some(Runtime { plugins, deadline, commands_dirty: true })
    }

    /// Call every plugin's `enable` (once, after loading).
    pub fn enable_all(&mut self, host: &mut (dyn Host + 'static)) {
        let deadline = self.deadline;
        for p in &mut self.plugins {
            match call(p, host, deadline, None, |b, s| b.call_enable(s)) {
                Some(Ok(())) => {
                    p.enabled = true;
                    log::info!("Enabled plugin {} {}", p.info.name, p.info.version);
                }
                Some(Err(e)) => {
                    log::error!("plugin {} did not start: {e}", p.info.id);
                    p.failed = true;
                }
                None => {}
            }
            if p.store.data().commands_dirty {
                self.commands_dirty = true;
            }
        }
    }

    /// Call every running plugin's `disable` (shutdown or reload).
    pub fn disable_all(&mut self, host: &mut (dyn Host + 'static)) {
        let deadline = self.deadline;
        for p in &mut self.plugins {
            if p.enabled && !p.failed {
                call(p, host, deadline, None, |b, s| b.call_disable(s));
                p.enabled = false;
            }
        }
    }

    pub fn wanted(&self) -> u32 {
        self.plugins.iter().filter(|p| p.enabled && !p.failed).fold(0, |m, p| m | p.wanted)
    }

    pub fn has_timers(&self) -> bool {
        self.plugins.iter().any(|p| p.enabled && !p.failed && !p.store.data().timers.is_empty())
    }

    /// The commands of running plugins, if they changed since last asked.
    pub fn take_commands(&mut self) -> Option<Vec<CommandInfo>> {
        let dirty =
            std::mem::take(&mut self.commands_dirty) | self.plugins.iter_mut().fold(false, |d, p| d | std::mem::take(&mut p.store.data_mut().commands_dirty));
        if !dirty {
            return None;
        }
        let mut out: Vec<CommandInfo> = Vec::new();
        for (i, p) in self.plugins.iter().enumerate() {
            if !p.enabled || p.failed {
                continue;
            }
            for c in &p.store.data().commands {
                for name in std::iter::once(&c.name).chain(c.aliases.iter()) {
                    if out.iter().any(|o| &o.name == name) {
                        log::warn!("plugin {}: the command /{name} is already taken by another plugin", p.info.id);
                        continue;
                    }
                    out.push(CommandInfo {
                        name: name.clone(),
                        plugin: i,
                        usage: c.usage.clone(),
                        description: c.description.clone(),
                        op_level: c.op_level.min(4),
                    });
                }
            }
        }
        Some(out)
    }

    pub fn list(&self) -> Vec<(String, String, bool)> {
        self.plugins.iter().map(|p| (p.info.name.clone(), p.info.version.clone(), p.enabled && !p.failed)).collect()
    }

    /// Call `f` on each running plugin that wants `ev`, until it says to stop. A plugin
    /// answering `unhandled` is not sent this kind of event again.
    fn each<R>(
        &mut self,
        host: &mut (dyn Host + 'static),
        ev: Ev,
        mut f: impl FnMut(&Bindings, &mut Store<State>) -> wasmtime::Result<R>,
        mut seen: impl FnMut(&R) -> Answer,
    ) {
        let deadline = self.deadline;
        for p in &mut self.plugins {
            if !p.enabled || p.failed || p.wanted & ev.bit() == 0 {
                continue;
            }
            let Some(r) = call(p, host, deadline, None, &mut f) else { continue };
            match seen(&r) {
                Answer::Unhandled => p.wanted &= !ev.bit(),
                Answer::Go => {}
                Answer::Stop => break,
            }
        }
    }

    pub fn on_join(&mut self, host: &mut (dyn Host + 'static), player: &Player) {
        self.each(host, Ev::Join, |b, s| b.flint_plugin_events().call_on_join(s, player), |o| answer(*o));
    }

    pub fn on_quit(&mut self, host: &mut (dyn Host + 'static), player: &Player) {
        self.each(host, Ev::Quit, |b, s| b.flint_plugin_events().call_on_quit(s, player), |o| answer(*o));
    }

    /// The message to send (None: cancelled).
    pub fn on_chat(&mut self, host: &mut (dyn Host + 'static), player: &Player, message: String) -> Option<String> {
        let mut msg = Some(message);
        let deadline = self.deadline;
        for p in &mut self.plugins {
            let Some(m) = &msg else { break };
            if !p.enabled || p.failed || p.wanted & Ev::Chat.bit() == 0 {
                continue;
            }
            match call(p, host, deadline, None, |b, s| b.flint_plugin_events().call_on_chat(s, player, m)) {
                Some(ChatOutcome::Unhandled) => p.wanted &= !Ev::Chat.bit(),
                Some(ChatOutcome::Cancel) => msg = None,
                Some(ChatOutcome::Rewrite(t)) => msg = Some(t),
                Some(ChatOutcome::Allow) | None => {}
            }
        }
        msg
    }

    /// Run a plugin command. False when the plugin wants its usage shown.
    pub fn on_command(&mut self, host: &mut (dyn Host + 'static), cmd: &CommandInfo, sender: CommandSender, args: &[String]) -> bool {
        let deadline = self.deadline;
        let Some(p) = self.plugins.get_mut(cmd.plugin) else { return true };
        if !p.enabled || p.failed {
            return true;
        }
        let name = cmd.name.clone();
        let s2 = sender.clone();
        !matches!(
            call(p, host, deadline, Some(sender), |b, s| b.flint_plugin_events().call_on_command(s, &s2, &name, args)),
            Some(Outcome::Cancel | Outcome::Unhandled)
        )
    }

    /// Tab completion candidates for a plugin command.
    pub fn on_complete(&mut self, host: &mut (dyn Host + 'static), cmd: &CommandInfo, sender: CommandSender, args: &[String]) -> Vec<String> {
        let deadline = self.deadline;
        let Some(p) = self.plugins.get_mut(cmd.plugin) else { return Vec::new() };
        if !p.enabled || p.failed || p.wanted & Ev::Complete.bit() == 0 {
            return Vec::new();
        }
        let name = cmd.name.clone();
        match call(p, host, deadline, None, |b, s| b.flint_plugin_events().call_on_complete(s, &sender, &name, args)) {
            Some(Some(list)) => list,
            Some(None) => {
                p.wanted &= !Ev::Complete.bit();
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    /// Cancellable events: false when a plugin cancelled.
    pub fn on_block_break(&mut self, host: &mut (dyn Host + 'static), player: &Player, pos: BlockPos, block: &str) -> bool {
        let mut ok = true;
        self.each(host, Ev::BlockBreak, |b, s| b.flint_plugin_events().call_on_block_break(s, player, pos, block), |o| cancel(*o, &mut ok));
        ok
    }

    pub fn on_block_place(&mut self, host: &mut (dyn Host + 'static), player: &Player, pos: BlockPos, block: &str) -> bool {
        let mut ok = true;
        self.each(host, Ev::BlockPlace, |b, s| b.flint_plugin_events().call_on_block_place(s, player, pos, block), |o| cancel(*o, &mut ok));
        ok
    }

    pub fn on_interact(&mut self, host: &mut (dyn Host + 'static), player: &Player, hand: Hand, item: Option<&ItemStack>, block: Option<BlockPos>) -> bool {
        let mut ok = true;
        let item = item.cloned();
        self.each(host, Ev::Interact, |b, s| b.flint_plugin_events().call_on_interact(s, player, hand, item.as_ref(), block), |o| cancel(*o, &mut ok));
        ok
    }

    pub fn on_move(&mut self, host: &mut (dyn Host + 'static), player: &Player, from: Location, to: Location) -> bool {
        let mut ok = true;
        self.each(host, Ev::Move, |b, s| b.flint_plugin_events().call_on_move(s, player, from, to), |o| cancel(*o, &mut ok));
        ok
    }

    pub fn on_damage(&mut self, host: &mut (dyn Host + 'static), player: &Player, amount: f32, cause: &str, attacker: Option<i32>) -> bool {
        let mut ok = true;
        self.each(host, Ev::Damage, |b, s| b.flint_plugin_events().call_on_damage(s, player, amount, cause, attacker), |o| cancel(*o, &mut ok));
        ok
    }

    pub fn on_death(&mut self, host: &mut (dyn Host + 'static), player: &Player, message: &str) {
        self.each(host, Ev::Death, |b, s| b.flint_plugin_events().call_on_death(s, player, message), |o| answer(*o));
    }

    pub fn on_respawn(&mut self, host: &mut (dyn Host + 'static), player: &Player) {
        self.each(host, Ev::Respawn, |b, s| b.flint_plugin_events().call_on_respawn(s, player), |o| answer(*o));
    }

    /// Run the timers that are due.
    pub fn tick(&mut self, host: &mut (dyn Host + 'static)) {
        let now = now_tick();
        let deadline = self.deadline;
        for p in &mut self.plugins {
            if !p.enabled || p.failed {
                continue;
            }
            let due: Vec<u32> = {
                let st = p.store.data_mut();
                let mut due = Vec::new();
                st.timers.retain_mut(|t| {
                    if t.due > now {
                        return true;
                    }
                    due.push(t.id);
                    t.due = now + t.period as u64;
                    t.period > 0
                });
                due
            };
            for task in due {
                if call(p, host, deadline, None, |b, s| b.flint_plugin_events().call_on_timer(s, task)).is_none() {
                    break;
                }
            }
        }
    }
}

enum Answer {
    Unhandled,
    Go,
    Stop,
}

fn answer(o: Outcome) -> Answer {
    if o == Outcome::Unhandled { Answer::Unhandled } else { Answer::Go }
}

/// A cancellable event: the first plugin to cancel stops it.
fn cancel(o: Outcome, ok: &mut bool) -> Answer {
    match o {
        Outcome::Unhandled => Answer::Unhandled,
        Outcome::Allow => Answer::Go,
        Outcome::Cancel => {
            *ok = false;
            Answer::Stop
        }
    }
}

/// One call into a plugin, with the simulation lent to it. A trap disables the plugin.
fn call<R>(
    p: &mut Loaded,
    host: &mut (dyn Host + 'static),
    deadline: u64,
    sender: Option<CommandSender>,
    f: impl FnOnce(&Bindings, &mut Store<State>) -> wasmtime::Result<R>,
) -> Option<R> {
    if p.failed {
        return None;
    }
    {
        let st = p.store.data_mut();
        st.host.set(host);
        st.sender = sender;
    }
    p.store.set_epoch_deadline(deadline);
    let r = f(&p.bindings, &mut p.store);
    let st = p.store.data_mut();
    st.host.clear();
    st.sender = None;
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            let why = if e.downcast_ref::<wasmtime::Trap>() == Some(&wasmtime::Trap::Interrupt) { "it ran for too long".to_string() } else { format!("{e:?}") };
            log::error!("plugin {} stopped and is now disabled: {why}", p.info.id);
            p.failed = true;
            p.store.data_mut().commands_dirty = true;
            None
        }
    }
}

fn load_one(engine: &Engine, linker: &Linker<State>, folder: &Path, path: &Path, deadline: u64, max_memory: usize) -> Result<Loaded, String> {
    let component = Component::from_file(engine, path).map_err(|e| format!("not a WebAssembly component: {e}"))?;
    let versions = api_versions(&component, engine);
    if versions.is_empty() {
        return Err("not a Flint plugin (it does not use the flint:plugin API)".into());
    }
    if let Some(v) = versions.iter().find(|v| *v != API_VERSION) {
        return Err(format!("built for Flint plugin API {v}, but this server has {API_VERSION}"));
    }
    let pre = linker.instantiate_pre(&component).map_err(|e| format!("cannot be linked: {e}"))?;
    let pre = bindings::PluginPre::new(pre).map_err(|e| format!("does not export what a plugin must: {e}"))?;
    // A first instance with no data folder says who the plugin is.
    let mut probe = Store::new(engine, State::new("?", WasiCtx::builder().build(), max_memory));
    probe.limiter(|s| &mut s.limits);
    probe.set_epoch_deadline(deadline);
    let b = pre.instantiate(&mut probe).map_err(|e| format!("failed to start: {e}"))?;
    let info = b.call_info(&mut probe).map_err(|e| format!("failed to say who it is: {e}"))?;
    drop(probe);
    if !valid_name(&info.id) {
        return Err(format!("its id \"{}\" must be lowercase letters, digits, - and _", info.id));
    }
    let data = folder.join(&info.id);
    std::fs::create_dir_all(&data).map_err(|e| format!("cannot make its folder {}: {e}", data.display()))?;
    let mut wasi = WasiCtx::builder();
    wasi.inherit_stdout().inherit_stderr().allow_blocking_current_thread(true);
    wasi.preopened_dir(&data, "/", FsPerms::ReadWrite).map_err(|e| format!("cannot open its folder {}: {e}", data.display()))?;
    let mut store = Store::new(engine, State::new(&info.id, wasi.build(), max_memory));
    store.limiter(|s| &mut s.limits);
    store.set_epoch_deadline(deadline);
    let bindings = pre.instantiate(&mut store).map_err(|e| format!("failed to start: {e}"))?;
    Ok(Loaded { info, store, bindings, wanted: ALL_EVENTS, enabled: false, failed: false })
}

impl State {
    fn host(&mut self) -> &mut dyn Host {
        self.host.get()
    }
}

/// The server functions a plugin calls (its imports).
impl server::Host for State {
    fn log(&mut self, level: LogLevel, message: String) {
        let level = match level {
            LogLevel::Trace => log::Level::Trace,
            LogLevel::Debug => log::Level::Debug,
            LogLevel::Info => log::Level::Info,
            LogLevel::Warn => log::Level::Warn,
            LogLevel::Error => log::Level::Error,
        };
        log::log!(level, "[{}] {message}", self.id);
    }

    fn online_players(&mut self) -> Vec<Player> {
        self.host().players()
    }

    fn get_player(&mut self, id: i32) -> Option<Player> {
        self.host().player(id)
    }

    fn find_player(&mut self, name: String) -> Option<Player> {
        self.host().find_player(&name)
    }

    fn broadcast(&mut self, message: String) {
        self.host().broadcast(&message)
    }

    fn send_message(&mut self, player: i32, message: String) {
        self.host().send_message(player, &message)
    }

    fn send_action_bar(&mut self, player: i32, message: String) {
        self.host().send_action_bar(player, &message)
    }

    fn send_title(&mut self, player: i32, title: String, subtitle: String, fade_in: u32, stay: u32, fade_out: u32) {
        self.host().send_title(player, &title, &subtitle, [fade_in, stay, fade_out])
    }

    fn reply(&mut self, message: String) {
        match self.sender.clone() {
            Some(CommandSender::Player(p)) => self.host().send_message(p.id, &message),
            Some(CommandSender::Console) => self.host().console_reply(&message),
            None => {}
        }
    }

    fn kick(&mut self, player: i32, reason: String) {
        self.host().kick(player, &reason)
    }

    fn teleport(&mut self, player: i32, to: Location) {
        if [to.x, to.y, to.z].iter().all(|v| v.is_finite() && v.abs() < 30_000_000.0) {
            self.host().teleport(player, to)
        }
    }

    fn set_game_mode(&mut self, player: i32, mode: GameMode) {
        self.host().set_game_mode(player, mode)
    }

    fn set_health(&mut self, player: i32, health: f32) {
        if health.is_finite() {
            self.host().set_health(player, health)
        }
    }

    fn set_food(&mut self, player: i32, food: u8) {
        self.host().set_food(player, food.min(20))
    }

    fn give_item(&mut self, player: i32, item: ItemStack) -> Result<(), String> {
        self.host().give_item(player, &item)
    }

    fn inventory(&mut self, player: i32) -> Vec<Option<ItemStack>> {
        self.host().inventory(player)
    }

    fn set_slot(&mut self, player: i32, slot: u8, item: Option<ItemStack>) -> Result<(), String> {
        self.host().set_slot(player, slot, item.as_ref())
    }

    fn get_block(&mut self, pos: BlockPos) -> String {
        self.host().get_block(pos)
    }

    fn set_block(&mut self, pos: BlockPos, block: String) -> Result<(), String> {
        self.host().set_block(pos, &block)
    }

    fn spawn_location(&mut self) -> Location {
        self.host().spawn_location()
    }

    fn register_command(&mut self, spec: CommandSpec) -> Result<(), String> {
        let spec = CommandSpec { name: spec.name.to_ascii_lowercase(), aliases: spec.aliases.iter().map(|a| a.to_ascii_lowercase()).collect(), ..spec };
        for n in std::iter::once(&spec.name).chain(spec.aliases.iter()) {
            if !valid_name(n) {
                return Err(format!("\"{n}\" is not a valid command name (lowercase letters, digits, - and _)"));
            }
            if n == "plugins" {
                return Err("/plugins belongs to the server".into());
            }
        }
        self.commands.retain(|c| c.name != spec.name);
        self.commands.push(spec);
        self.commands_dirty = true;
        Ok(())
    }

    fn run_command(&mut self, line: String) -> Vec<String> {
        self.host().run_command(&line)
    }

    fn run_command_as(&mut self, player: i32, line: String) {
        self.host().run_command_as(player, &line)
    }

    fn schedule(&mut self, delay: u32, period: u32) -> u32 {
        let id = self.next_task;
        self.next_task = self.next_task.wrapping_add(1).max(1);
        self.timers.push(Timer { id, due: now_tick() + delay.max(1) as u64, period });
        id
    }

    fn cancel_task(&mut self, task: u32) {
        self.timers.retain(|t| t.id != task);
    }

    fn current_tick(&mut self) -> u64 {
        now_tick()
    }
}

impl bindings::flint::plugin::types::Host for State {}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
