# Flint plugins

A Flint plugin is one WebAssembly file (`.wasm`). Drop it into the server's `plugins/`
folder and it runs. Plugins run **only on the server**: Java and Bedrock players connect
with their normal, unmodified game and the plugin works for both. Flint turns everything a
plugin does into each edition's own packets. Messages, titles, commands in the command
list, teleports, items and blocks all work this way.

The same `.wasm` file runs on Windows, macOS and Linux, on x86 and ARM. Each plugin runs in
its own sandbox, so a broken or hostile plugin cannot crash the server, read its files or
reach the network (see [Limits](#limits-and-the-sandbox)).

The format is defined in [`wit/flint.wit`](wit/flint.wit) (API version 0.1.0). This folder
also holds the Rust SDK (`flint-plugin`) and example plugins.

## Writing a plugin in Rust

You need Rust 1.85 or newer and the WebAssembly target:

```sh
rustup target add wasm32-wasip2
cargo new --lib my-plugin
```

`Cargo.toml`:

```toml
[package]
name = "my-plugin"          # the plugin's id: lowercase letters, digits, - and _
version = "0.1.0"
edition = "2024"
description = "What it does"
authors = ["You"]

[lib]
crate-type = ["cdylib"]

[dependencies]
flint-plugin = { git = "https://github.com/SiderealEmu/FLINT-MC" }

[profile.release]
opt-level = "s"
lto = true
strip = true
```

`src/lib.rs`:

```rust
use flint_plugin::prelude::*;

struct MyPlugin;

impl Plugin for MyPlugin {
    fn enable() -> Result<Self, String> {
        Command::new("hello").description("Say hello").usage("/hello [name]").register()?;
        flint_plugin::info!("ready");
        Ok(MyPlugin)
    }

    fn on_join(&mut self, player: Player) -> Outcome {
        player.send_message(&format!("§aWelcome, {}!", player.name));
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let who = args.first().map(String::as_str).unwrap_or(sender.name());
        server::reply(&format!("§eHello, {who}!"));
        Outcome::Allow
    }
}

flint_plugin::export!(MyPlugin);
```

Build it and install it:

```sh
cargo build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/my_plugin.wasm /path/to/server/plugins/
```

Then restart the server, or type `/plugins reload` (operator level 4, or the console).
`/plugins` lists what is loaded. The plugin's name, version, description and authors come
from `Cargo.toml`.

## What a plugin can do

**Events.** Implement any of these `Plugin` methods. Leave out the ones you don't need:
Flint stops sending an event that no plugin handles, so unused events cost nothing.

| Method | When | Can cancel |
| --- | --- | --- |
| `on_join`, `on_quit` | a player joined or is leaving | |
| `on_chat` | a chat message | yes, or rewrite it (`ChatOutcome::Rewrite`) |
| `on_command`, `on_complete` | one of your commands is used, or tab-completed (Java) | `Cancel` shows the usage |
| `on_block_break`, `on_block_place` | a player breaks or places a block | yes |
| `on_interact` | a player uses an item or right-clicks a block | yes |
| `on_move` | a player moved (every movement packet, so keep it quick) | yes (they are put back) |
| `on_damage` | a player is about to be hurt (`cause` is the vanilla damage type) | yes |
| `on_death`, `on_respawn` | a player died or came back | |
| `on_timer` | a task from `server::schedule` is due | |

Return `Outcome::Allow` to let it happen or `Outcome::Cancel` to stop it. When several
plugins handle the same event, they are asked in file-name order and the first `Cancel`
wins.

**Calls** (`flint_plugin::server`, plus helpers on `Player`):

- Players: `online_players`, `get_player`, `find_player`, `kick`, `teleport`,
  `set_game_mode`, `set_health`, `set_food`.
- Text: `broadcast`, `send_message`, `send_action_bar`, `send_title`, and `reply` to
  answer whoever ran the current command (a player or the console). Text is a plain string
  with `§` color codes (`flint_plugin::color` has them), which both editions show.
- Items: `give_item`, `inventory` (slots: hotbar 0-8, main 9-35, armor 36-39, offhand 40),
  `set_slot`.
- World: `get_block`, `set_block` with vanilla Java names (`minecraft:oak_stairs[facing=east]`),
  `spawn_location`.
- Commands: `register_command` (or the `Command` builder) adds a command to both editions'
  command lists. `op_level(n)` hides it from players below that operator level. `run_command`
  runs any command as the console and returns its output. `run_command_as` runs one as a player.
- Time: `schedule(delay, period)` in ticks (20 a second), `cancel_task`, `current_tick`.
  Timers also run while nobody is online.
- Files: `std::fs` works inside the plugin's own data folder, `plugins/<id>/`, which the
  plugin sees as `/`. `flint_plugin::config_text(default)` reads `config.toml` there, or
  writes the default the first time.
- Logging: `info!`, `warn!`, `error!` write to the server log, labelled with the plugin's id.

The [`examples/`](examples) folder shows all of this. [`hello`](examples/hello/src/lib.rs)
is the smallest plugin. [`showcase`](examples/showcase/src/lib.rs) has commands with tab
completion, a chat filter, protected blocks, timers, kits and saved data.
[`misbehave`](examples/misbehave/src/lib.rs) breaks the rules on purpose and is used by
Flint's tests. Build them all with:

```sh
cd plugin-sdk
cargo build --release --target wasm32-wasip2 --workspace
```

## Limits and the sandbox

Server owners set these in `flint.toml`:

```toml
[plugins]
enabled = true
folder = "plugins"     # *.wasm files, and each plugin's data folder plugins/<id>/
max_memory_mb = 64     # memory cap per plugin
timeout_ms = 1000      # longest a single event may run
```

- A plugin that panics, runs out of memory or runs longer than `timeout_ms` in one event is
  stopped and disabled. Its commands disappear, the error is logged, and the server and
  other plugins carry on. `/plugins reload` starts it again.
- Plugins see only their own data folder. They have no network access, no environment
  variables and no other files.
- Plugins run on the game thread between ticks and must not wait. `std::thread::sleep`
  returns at once. Use `server::schedule` to do something later.
- A plugin built for a different API version is refused with a message saying which
  version it needs. Before 1.0, a new minor version may change the API.

## Other languages

A plugin is a WebAssembly component (WASI 0.2) that targets the `plugin` world in
[`wit/flint.wit`](wit/flint.wit). Any language with component tooling can produce one, for
example C and C++ (`wit-bindgen c`), Go (TinyGo), JavaScript (`jco componentize`) or
Python (`componentize-py`). The world exports `info`, `enable`, `disable` and the `events`
interface, and imports `server`. Only Rust has been tested so far.
