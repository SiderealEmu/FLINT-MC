# The server and its owner

*A chapter of the [guide to Flint's plugins](../README.md).*

## Settings for the server's owner

Name in `info` what an owner can set. Flint does the rest: it writes `plugins/<id>/config.toml` with
what each is for, checks what is put there, tells the owner about mistakes, and makes
[forms](../README.md#settings) for operators in the game.

```rust
impl Plugin for Homes {
    fn info(info: PluginInfo) -> PluginInfo {
        info.settings([
            Setting::toggle("welcome", true, "Greet players who join."),
            Setting::whole("homes.most", 3, 1..=20, "How many homes a player may have."),
            Setting::time("homes.wait", 60, "How long to stand still before going home."),
        ])
    }

    fn on_join(&mut self, player: Player) -> Outcome {
        if settings::toggle("welcome") {
            player.send_message("Welcome!");
        }
        Outcome::Allow
    }
}
```

```toml
# Greet players who join. True or false. At first: true.
welcome = true

[homes]

# How many homes a player may have. A whole number, 1 to 20. At first: 3.
most = 3
```

| | In the file | Read with |
| --- | --- | --- |
| `Setting::toggle` | `true` or `false` | `settings::toggle(name)` |
| `Setting::whole`, `Setting::number` | `5`, `2.5`; a range such as `1..=20` or `0..` says what goes | `settings::whole(name)`, `settings::number(name)` |
| `Setting::text` | `"Hello"` | `settings::text(name)` |
| `Setting::secret` | a password or a token: a text that neither the game nor the log shows | `settings::text(name)` |
| `Setting::choice` | one of the words you name | `settings::text(name)` |
| `Setting::time` | `"30s"`, `"10m"`, `"1h 30m"`, `"7d"` | `settings::time(name)`, in ticks |
| `Setting::texts` | `["give @s diamond"]` | `settings::texts(name)` |
| `Setting::numbers`, `Setting::words` | a table with names and a number or a text each, such as prices or servers | `settings::numbers(name)`, `settings::words(name)`; `number_of(name, entry)` and `word_of(name, entry)` for one entry |

- A name is lowercase, with `-` or `_`; `homes.most` is `most` in the table `[homes]`. The name is what the file
  and the forms show, so take a plain word. What it is for is a sentence to the owner.
- Ask for a setting whenever it matters instead of keeping it: that costs next to nothing, and what the owner
  changes counts at once. Where something has to be done about it, such as opening another port,
  `on_settings_change` has the names of those that changed.
- You never see a value that does not fit. While one in the file does not, it is what it was before.
- `settings::set(name, value)` changes one yourself, for a command or a form of your own. It is in the
  owner's file afterwards. The plugin does not hear of its own changes.
- Settings can be read everywhere but in `info`, also in `content`, in jobs and where land is made. What a plugin
  adds to the game stays as it is while the server runs, so a setting that `content` asks for counts from the next
  start on: say so in what it is for. (JavaScript and Python put `content` together when the plugin is built, without
  settings.)
- A newer version of the plugin may have more settings: Flint adds them to the file. One that is gone stays there, and
  the owner is told that nobody knows it.
- In tests: `console runs /plugins settings homes homes.most 1`.

The [`bank`](../examples/bank/src/lib.rs), [`votes`](../examples/votes/src/lib.rs), [`hub`](../examples/hub/src/lib.rs) and
[`bridge`](../examples/bridge/src/lib.rs) examples have settings. Should these kinds not do, a file of your own does:
`flint_plugin::config_text(default)` reads `config.toml` in the plugin's folder, or writes the default the first time. It is
not for plugins that have settings.

## Permissions

Operator levels decide who may use a plugin's commands by default. Permissions let the
server's owner decide it player by player, and let a plugin ask about any right it
defines:

```rust
fn enable() -> Result<Self, String> {
    // Who may hand out gems: operators of level 2, unless the owner says otherwise.
    permission::declare("gems.give", "Get a magic wand and gems with /gems", 2)?;
    // A command that names a permission: the permission decides, its level is the default.
    Command::new("gemshop").op_level(2).permission("gems.shop").register()?;
    Ok(Gems::default())
}
// Later, for any player:
if p.has_permission("gems.give") { /* ... */ }
```

- A plugin's permissions start with its id and a dot (`gems.give`), then lowercase
  letters, digits, `-` and `_` between dots. Other names are refused.
- `declare(node, description, level)` gives a permission its default: players of that
  operator level and above have it until the owner says otherwise (0 means everyone).
  A command's permission that the plugin does not declare gets the command's level.
- Players see a command in their command list (both editions) only when they may use it,
  and each player's list changes as soon as the owner changes their permissions.

The owner sets them with `/perm` (operators of level 4 and the console), and Flint keeps
them in `permissions.json` in the server's folder:

```
/perm player Steve add gems.give          give one player a permission
/perm player Steve add -gems.give         take it away, even from an operator
/perm group builders add gems.*           a group: every gems permission
/perm player Steve group add builders     put a player in a group
/perm group builders parent add helpers   a group has what another group has
/perm player Steve group add vip for 30d  a rank for a while (45m, 12h, 1w3d; +30d: so much longer)
/perm player Steve add gems.fly for 2h    a permission for a while
/perm check Steve gems.give               see whether a player has it
/perm group builders delete               a group is gone, and nobody is in it
/perm player Steve | group builders | groups | nodes | reload
/perm import                              take over what LuckPerms had on another server
```

A player's own entries count first, then their groups in order (each with the groups it
inherits from), then the group `default`, which every player is in, then the declared
level. Within one of these the most specific entry wins (`gems.give` before `gems.*`
before `*`), and a refusal (`-gems.give`) beats a grant at the same place.

What is given for a while goes by the clock on the wall, also while the player is away or the server
is off, and then it is taken from them and their commands go with it. Given again without a time, it
is theirs for good. `/perm player Steve` says how long they have it still.

**Coming from LuckPerms:** type `/lp export old` on the old server, copy its file `plugins/LuckPerms/old.json.gz` to
the same place here, and type `/perm import`. Groups, what they inherit, prefixes, suffixes, other values, players and
ranks that end come along. Tracks don't, nor what holds in one world only, and Flint says how much that was. What you had
set here already stays.

Vanilla's commands have permissions too, without any plugin: `minecraft.command.<name>`,
whose default is the operator level vanilla asks for. An alias shares its command's
permission (`/tp` is `minecraft.command.teleport`, `/tell` and `/w` are
`minecraft.command.msg`).

```
/perm group helpers add minecraft.command.teleport   helpers may use /tp and /teleport
/perm player Steve add -minecraft.command.stop       an operator who may not stop the server
```

A player sees and may use the vanilla commands their permissions give them, on both
editions, also through `/execute`. Inside a command vanilla's own rules still hold: a
player below level 2 gives names or coordinates, and uses entity selectors such as `@p` only
with the permission `minecraft.command.selector`. A `*` entry covers vanilla's commands as well. The console, RCON, command
blocks and functions keep their own levels.

**What there is to say about a group or a player** is kept there, too: a prefix, a suffix, or anything
else under a name of its own. It gives nobody a right; plugins show it.

```
/perm group vip set prefix "&6[VIP] "     &6 is a colour; the quotes keep the space at the end
/perm player Steve set prefix "&c[Boss] " a player's own comes before their groups'
/perm player Steve unset prefix           and the group's is back
```

Plugins read them with `player.value("prefix")`, which goes by the same order as permissions, or
with `{player.prefix}` in a text (below). `set_value` says something about a player, such as a title
they earned. `player.groups()`, `join_group` and `leave_group` are for shops that sell ranks and
the like, and `join_group_for("vip", true, Duration::from_secs(30 * 86400))` for those that sell them by the
month: who buys it again has it a month longer (`group_ends` says until when). `server::groups`, `set_group`, `remove_group`, `get_member`, `set_member`, `endings` and `set_ending` are all
there is, for players who are away as well. An owner can forbid a plugin to change permissions and
groups (`/plugins forbid shop operators`).

## Running the server

Plugins see and change who may come in, who is an operator and how the server is set. The lists are the
server's own: `/ban`, `/whitelist`, `/op` and tools that manage the server show and change the same ones, and
they are in the same files as a vanilla server's.

```rust
let anna = KnownPlayer::find("Anna").ok_or("never been here")?;
anna.ban("Griefing at spawn", Some(3 * 86_400), "Bodo")?;   // three days; `None` is for good
server::add_ban("203.0.113.7", Some("a proxy"), None, None)?; // everybody at an address
for ban in server::bans() {
    // ban.name, ban.reason, ban.source, ban.created, ban.until, ban.left()
}
server::lift_ban("Anna");

server::set_allowed("Anna", true)?;                          // on the allow list
server::set_operator("Bodo", 3)?;                            // level 1 to 4, 0 for none
server::set_server_setting("use_allowlist", "true")?;
```

- **Who:** a name in any letter case or a UUID, whether they are here or away. Where accounts are checked
  (`online_mode = true`) a name that has never been here is an error: give the UUID. Of two
  [linked accounts](../../docs/cross-save.md) it is always the one that plays.
- **Who is banned** leaves at once and reads the reason and when the ban ends, then and whenever they try
  to come in. A ban with an end is lifted by itself, and nobody is told of that. Banning somebody again
  puts the new ban in the old one's place.
- **`source`** is who does it, as `/banlist` shows it: the name of the player who typed your command,
  say. Left out, it is your plugin's id.
- **`p.address()`** is where a player plays from. It is somebody's private matter: do not show it to
  other players.
- **Hearing of it:** `on_ban`, `on_allow` and `on_operator` tell of every change, whoever made it, your
  own plugin too.

`server::server_setting(name)` reads a setting as text, and `set_server_setting` changes it at once and in
`flint.toml`, so it stays. What the setting cannot be is an error that says what it can.

| Setting | What it is |
| --- | --- |
| `difficulty` | `peaceful`, `easy`, `normal`, `hard` |
| `game_mode`, `force_game_mode` | the mode that new players start in, and whether everybody gets it whenever they join |
| `max_players`, `motd`, `accept_transfers` | |
| `use_allowlist`, `enforce_allowlist` | only who is on the allow list may come in; who is taken off it has to leave |
| `view_distance`, `simulation_distance` | in chunks, 2 to 32 |
| `player_idle_timeout`, `pause_when_empty_seconds` | minutes until who does nothing has to leave, and seconds until an empty server rests; 0 for never |
| `spawn_protection_radius`, `allow_flight`, `operator_user_permission_level`, `entity_broadcast_range` | as in vanilla's `server.properties` |
| `autosave`, `hide_online_players`, `status_replies`, `status_heartbeat_interval` | |

The owner of a server may [forbid](../README.md#what-a-plugin-may-do) your plugin any of this, or commands, or the
network. The calls that give a `Result` say so in their error, so show it to whoever asked for the thing;
the others do nothing.

The [`sheriff`](../examples/sheriff/src/lib.rs) example has warnings that end in a ban, timeouts, a list of
bans to press on, and a server closed to guests.
