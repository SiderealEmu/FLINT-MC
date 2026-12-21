//! The management protocol's methods and data shapes, as vanilla 26.4.1 describes them in
//! `rpc.discover` (an OpenRPC document): the dispatcher reads parameter names from here, and
//! `discover()` writes the document in vanilla's order.

/// One method or notification: its name, description, its one parameter (name and schema)
/// and its result (name and schema). Notifications have no result.
pub struct Method {
    pub name: &'static str,
    pub description: &'static str,
    pub param: Option<(&'static str, &'static str)>,
    pub result: Option<(&'static str, &'static str)>,
}

const fn m(name: &'static str, description: &'static str, param: Option<(&'static str, &'static str)>, result: Option<(&'static str, &'static str)>) -> Method {
    Method { name, description, param, result }
}

const PLAYER_LIST: &str = r##"{"type":"array","items":{"$ref":"#/components/schemas/player"}}"##;
const USER_BAN_LIST: &str = r##"{"type":"array","items":{"$ref":"#/components/schemas/user_ban"}}"##;
const IP_BAN_LIST: &str = r##"{"type":"array","items":{"$ref":"#/components/schemas/ip_ban"}}"##;
const INCOMING_IP_BAN_LIST: &str = r##"{"type":"array","items":{"$ref":"#/components/schemas/incoming_ip_ban"}}"##;
const STRING_LIST: &str = r##"{"type":"array","items":{"type":"string"}}"##;
const KICK_PLAYER_LIST: &str = r##"{"type":"array","items":{"$ref":"#/components/schemas/kick_player"}}"##;
const OPERATOR_LIST: &str = r##"{"type":"array","items":{"$ref":"#/components/schemas/operator"}}"##;
const SERVER_STATE: &str = r##"{"$ref":"#/components/schemas/server_state"}"##;
const BOOLEAN: &str = r##"{"type":"boolean"}"##;
const SYSTEM_MESSAGE: &str = r##"{"$ref":"#/components/schemas/system_message"}"##;
const DIFFICULTY: &str = r##"{"$ref":"#/components/schemas/difficulty"}"##;
const INTEGER: &str = r##"{"type":"integer"}"##;
const STRING: &str = r##"{"type":"string"}"##;
const GAME_TYPE: &str = r##"{"$ref":"#/components/schemas/game_type"}"##;
const TYPED_GAME_RULE_LIST: &str = r##"{"type":"array","items":{"$ref":"#/components/schemas/typed_game_rule"}}"##;
const UNTYPED_GAME_RULE: &str = r##"{"$ref":"#/components/schemas/untyped_game_rule"}"##;
const TYPED_GAME_RULE: &str = r##"{"$ref":"#/components/schemas/typed_game_rule"}"##;
const NUMBER: &str = r##"{"type":"number"}"##;
const PLAYER: &str = r##"{"$ref":"#/components/schemas/player"}"##;
const OPERATOR: &str = r##"{"$ref":"#/components/schemas/operator"}"##;
const IP_BAN: &str = r##"{"$ref":"#/components/schemas/ip_ban"}"##;
const USER_BAN: &str = r##"{"$ref":"#/components/schemas/user_ban"}"##;

/// Every method, in vanilla's order: the incoming ones, then the notifications.
pub const METHODS: &[Method] = &[
    m("minecraft:allowlist", "Get the allowlist", None, Some(("allowlist", PLAYER_LIST))),
    m("minecraft:allowlist/set", "Set the allowlist", Some(("players", PLAYER_LIST)), Some(("allowlist", PLAYER_LIST))),
    m("minecraft:allowlist/add", "Add players to allowlist", Some(("add", PLAYER_LIST)), Some(("allowlist", PLAYER_LIST))),
    m("minecraft:allowlist/remove", "Remove players from allowlist", Some(("remove", PLAYER_LIST)), Some(("allowlist", PLAYER_LIST))),
    m("minecraft:allowlist/clear", "Clear all players in allowlist", None, Some(("allowlist", PLAYER_LIST))),
    m("minecraft:bans", "Get the ban list", None, Some(("banlist", USER_BAN_LIST))),
    m("minecraft:bans/set", "Set the banlist", Some(("bans", USER_BAN_LIST)), Some(("banlist", USER_BAN_LIST))),
    m("minecraft:bans/add", "Add players to ban list", Some(("add", USER_BAN_LIST)), Some(("banlist", USER_BAN_LIST))),
    m("minecraft:bans/remove", "Remove players from ban list", Some(("remove", PLAYER_LIST)), Some(("banlist", USER_BAN_LIST))),
    m("minecraft:bans/clear", "Clear all players in ban list", None, Some(("banlist", USER_BAN_LIST))),
    m("minecraft:ip_bans", "Get the ip ban list", None, Some(("banlist", IP_BAN_LIST))),
    m("minecraft:ip_bans/set", "Set the ip banlist", Some(("banlist", IP_BAN_LIST)), Some(("banlist", IP_BAN_LIST))),
    m("minecraft:ip_bans/add", "Add ip to ban list", Some(("add", INCOMING_IP_BAN_LIST)), Some(("banlist", IP_BAN_LIST))),
    m("minecraft:ip_bans/remove", "Remove ip from ban list", Some(("ip", STRING_LIST)), Some(("banlist", IP_BAN_LIST))),
    m("minecraft:ip_bans/clear", "Clear all ips in ban list", None, Some(("banlist", IP_BAN_LIST))),
    m("minecraft:players", "Get all connected players", None, Some(("players", PLAYER_LIST))),
    m("minecraft:players/kick", "Kick players", Some(("kick", KICK_PLAYER_LIST)), Some(("kicked", PLAYER_LIST))),
    m("minecraft:operators", "Get all oped players", None, Some(("operators", OPERATOR_LIST))),
    m("minecraft:operators/set", "Set all oped players", Some(("operators", OPERATOR_LIST)), Some(("operators", OPERATOR_LIST))),
    m("minecraft:operators/add", "Op players", Some(("add", OPERATOR_LIST)), Some(("operators", OPERATOR_LIST))),
    m("minecraft:operators/remove", "Deop players", Some(("remove", PLAYER_LIST)), Some(("operators", OPERATOR_LIST))),
    m("minecraft:operators/clear", "Deop all players", None, Some(("operators", OPERATOR_LIST))),
    m("minecraft:server/status", "Get server status", None, Some(("status", SERVER_STATE))),
    m("minecraft:server/save", "Save server state", Some(("flush", BOOLEAN)), Some(("saving", BOOLEAN))),
    m("minecraft:server/stop", "Stop server", None, Some(("stopping", BOOLEAN))),
    m("minecraft:server/system_message", "Send a system message", Some(("message", SYSTEM_MESSAGE)), Some(("sent", BOOLEAN))),
    m("minecraft:serversettings/autosave", "Get whether automatic world saving is enabled on the server", None, Some(("enabled", BOOLEAN))),
    m("minecraft:serversettings/autosave/set", "Enable or disable automatic world saving on the server", Some(("enable", BOOLEAN)), Some(("enabled", BOOLEAN))),
    m("minecraft:serversettings/difficulty", "Get the current difficulty level of the server", None, Some(("difficulty", DIFFICULTY))),
    m("minecraft:serversettings/difficulty/set", "Set the difficulty level of the server", Some(("difficulty", DIFFICULTY)), Some(("difficulty", DIFFICULTY))),
    m("minecraft:serversettings/enforce_allowlist", "Get whether allowlist enforcement is enabled (kicks players immediately when removed from allowlist)", None, Some(("enforced", BOOLEAN))),
    m("minecraft:serversettings/enforce_allowlist/set", "Enable or disable allowlist enforcement (when enabled, players are kicked immediately upon removal from allowlist)", Some(("enforce", BOOLEAN)), Some(("enforced", BOOLEAN))),
    m("minecraft:serversettings/use_allowlist", "Get whether the allowlist is enabled on the server", None, Some(("used", BOOLEAN))),
    m("minecraft:serversettings/use_allowlist/set", "Enable or disable the allowlist on the server (controls whether only allowlisted players can join)", Some(("use", BOOLEAN)), Some(("used", BOOLEAN))),
    m("minecraft:serversettings/max_players", "Get the maximum number of players allowed to connect to the server", None, Some(("max", INTEGER))),
    m("minecraft:serversettings/max_players/set", "Set the maximum number of players allowed to connect to the server", Some(("max", INTEGER)), Some(("max", INTEGER))),
    m("minecraft:serversettings/pause_when_empty_seconds", "Get the number of seconds before the game is automatically paused when no players are online", None, Some(("seconds", INTEGER))),
    m("minecraft:serversettings/pause_when_empty_seconds/set", "Set the number of seconds before the game is automatically paused when no players are online", Some(("seconds", INTEGER)), Some(("seconds", INTEGER))),
    m("minecraft:serversettings/player_idle_timeout", "Get the number of seconds before idle players are automatically kicked from the server", None, Some(("seconds", INTEGER))),
    m("minecraft:serversettings/player_idle_timeout/set", "Set the number of seconds before idle players are automatically kicked from the server", Some(("seconds", INTEGER)), Some(("seconds", INTEGER))),
    m("minecraft:serversettings/allow_flight", "Get whether flight is allowed for players in Survival mode", None, Some(("allowed", BOOLEAN))),
    m("minecraft:serversettings/allow_flight/set", "Allow or disallow flight for players in Survival mode", Some(("allow", BOOLEAN)), Some(("allowed", BOOLEAN))),
    m("minecraft:serversettings/motd", "Get the server's message of the day displayed to players", None, Some(("message", STRING))),
    m("minecraft:serversettings/motd/set", "Set the server's message of the day displayed to players", Some(("message", STRING)), Some(("message", STRING))),
    m("minecraft:serversettings/spawn_protection_radius", "Get the spawn protection radius in blocks (only operators can edit within this area)", None, Some(("radius", INTEGER))),
    m("minecraft:serversettings/spawn_protection_radius/set", "Set the spawn protection radius in blocks (only operators can edit within this area)", Some(("radius", INTEGER)), Some(("radius", INTEGER))),
    m("minecraft:serversettings/force_game_mode", "Get whether players are forced to use the server's default game mode", None, Some(("forced", BOOLEAN))),
    m("minecraft:serversettings/force_game_mode/set", "Enable or disable forcing players to use the server's default game mode", Some(("force", BOOLEAN)), Some(("forced", BOOLEAN))),
    m("minecraft:serversettings/game_mode", "Get the server's default game mode", None, Some(("mode", GAME_TYPE))),
    m("minecraft:serversettings/game_mode/set", "Set the server's default game mode", Some(("mode", GAME_TYPE)), Some(("mode", GAME_TYPE))),
    m("minecraft:serversettings/view_distance", "Get the server's view distance in chunks", None, Some(("distance", INTEGER))),
    m("minecraft:serversettings/view_distance/set", "Set the server's view distance in chunks", Some(("distance", INTEGER)), Some(("distance", INTEGER))),
    m("minecraft:serversettings/simulation_distance", "Get the server's simulation distance in chunks", None, Some(("distance", INTEGER))),
    m("minecraft:serversettings/simulation_distance/set", "Set the server's simulation distance in chunks", Some(("distance", INTEGER)), Some(("distance", INTEGER))),
    m("minecraft:serversettings/accept_transfers", "Get whether the server accepts player transfers from other servers", None, Some(("accepted", BOOLEAN))),
    m("minecraft:serversettings/accept_transfers/set", "Enable or disable accepting player transfers from other servers", Some(("accept", BOOLEAN)), Some(("accepted", BOOLEAN))),
    m("minecraft:serversettings/status_heartbeat_interval", "Get the interval in seconds between server status heartbeats", None, Some(("seconds", INTEGER))),
    m("minecraft:serversettings/status_heartbeat_interval/set", "Set the interval in seconds between server status heartbeats", Some(("seconds", INTEGER)), Some(("seconds", INTEGER))),
    m("minecraft:serversettings/operator_user_permission_level", "Get default operator permission level", None, Some(("level", INTEGER))),
    m("minecraft:serversettings/operator_user_permission_level/set", "Set default operator permission level", Some(("level", INTEGER)), Some(("level", INTEGER))),
    m("minecraft:serversettings/hide_online_players", "Get whether the server hides online player information from status queries", None, Some(("hidden", BOOLEAN))),
    m("minecraft:serversettings/hide_online_players/set", "Enable or disable hiding online player information from status queries", Some(("hide", BOOLEAN)), Some(("hidden", BOOLEAN))),
    m("minecraft:serversettings/status_replies", "Get whether the server responds to connection status requests", None, Some(("enabled", BOOLEAN))),
    m("minecraft:serversettings/status_replies/set", "Enable or disable the server responding to connection status requests", Some(("enable", BOOLEAN)), Some(("enabled", BOOLEAN))),
    m("minecraft:serversettings/entity_broadcast_range", "Get the entity broadcast range as a percentage", None, Some(("percentage_points", INTEGER))),
    m("minecraft:serversettings/entity_broadcast_range/set", "Set the entity broadcast range as a percentage", Some(("percentage_points", INTEGER)), Some(("percentage_points", INTEGER))),
    m("minecraft:gamerules", "Get the available game rule keys and their current values", None, Some(("gamerules", TYPED_GAME_RULE_LIST))),
    m("minecraft:gamerules/update", "Update game rule value", Some(("gamerule", UNTYPED_GAME_RULE)), Some(("gamerule", TYPED_GAME_RULE))),
    m("minecraft:notification/server/started", "Server started", None, None),
    m("minecraft:notification/server/stopping", "Server shutting down", None, None),
    m("minecraft:notification/server/saving", "Server save started", None, None),
    m("minecraft:notification/server/saved", "Server save completed", None, None),
    m("minecraft:notification/server/activity", "Server activity occurred. Rate limited to 1 notification per 30 seconds", None, None),
    m("minecraft:notification/world/upgrade_started", "World upgrade started", None, None),
    m("minecraft:notification/world/upgrade_progress", "World upgrade progress. Rate limited to 1 notification per second", Some(("progress", NUMBER)), None),
    m("minecraft:notification/world/upgrade_finished", "World upgrade finished", None, None),
    m("minecraft:notification/world/upgrade_failed", "World upgrade failed", Some(("reason", STRING)), None),
    m("minecraft:notification/players/joined", "Player joined", Some(("player", PLAYER)), None),
    m("minecraft:notification/players/left", "Player left", Some(("player", PLAYER)), None),
    m("minecraft:notification/operators/added", "Player was oped", Some(("player", OPERATOR)), None),
    m("minecraft:notification/operators/removed", "Player was deoped", Some(("player", OPERATOR)), None),
    m("minecraft:notification/allowlist/added", "Player was added to allowlist", Some(("player", PLAYER)), None),
    m("minecraft:notification/allowlist/removed", "Player was removed from allowlist", Some(("player", PLAYER)), None),
    m("minecraft:notification/ip_bans/added", "Ip was added to ip ban list", Some(("player", IP_BAN)), None),
    m("minecraft:notification/ip_bans/removed", "Ip was removed from ip ban list", Some(("player", STRING)), None),
    m("minecraft:notification/bans/added", "Player was added to ban list", Some(("player", USER_BAN)), None),
    m("minecraft:notification/bans/removed", "Player was removed from ban list", Some(("player", PLAYER)), None),
    m("minecraft:notification/gamerules/updated", "Gamerule was changed", Some(("gamerule", TYPED_GAME_RULE)), None),
    m("minecraft:notification/server/status", "Server status heartbeat, including before the server has spun up", Some(("status", SERVER_STATE)), None),
];

/// The data shapes the methods name, in the order vanilla writes them (a Java `HashMap`).
pub const COMPONENTS: &[(&str, &str)] = &[
    ("untyped_game_rule", r##"{"type":"object","properties":{"value":{"type":["boolean","integer"]},"key":{"type":"string"}}}"##),
    ("incoming_ip_ban", r##"{"type":"object","properties":{"reason":{"type":"string"},"expires":{"type":"string"},"ip":{"type":"string"},"source":{"type":"string"},"player":{"$ref":"#/components/schemas/player"}}}"##),
    ("system_message", r##"{"type":"object","properties":{"receivingPlayers":{"type":"array","items":{"$ref":"#/components/schemas/player"}},"overlay":{"type":"boolean"},"message":{"$ref":"#/components/schemas/message"}}}"##),
    ("kick_player", r##"{"type":"object","properties":{"message":{"$ref":"#/components/schemas/message"},"player":{"$ref":"#/components/schemas/player"}}}"##),
    ("game_type", r##"{"type":"string","enum":["survival","creative","adventure","spectator"]}"##),
    ("message", r##"{"type":"object","properties":{"translatable":{"type":"string"},"translatableParams":{"type":"array","items":{"type":"string"}},"literal":{"type":"string"}}}"##),
    ("version", r##"{"type":"object","properties":{"protocol":{"type":"integer"},"name":{"type":"string"}}}"##),
    ("operator", r##"{"type":"object","properties":{"permissionLevel":{"type":"integer"},"bypassesPlayerLimit":{"type":"boolean"},"player":{"$ref":"#/components/schemas/player"}}}"##),
    ("difficulty", r##"{"type":"string","enum":["peaceful","easy","normal","hard"]}"##),
    ("ip_ban", r##"{"type":"object","properties":{"reason":{"type":"string"},"expires":{"type":"string"},"ip":{"type":"string"},"source":{"type":"string"}}}"##),
    ("typed_game_rule", r##"{"type":"object","properties":{"type":{"type":"string","enum":["integer","boolean"]},"value":{"type":["boolean","integer"]},"key":{"type":"string"}}}"##),
    ("user_ban", r##"{"type":"object","properties":{"reason":{"type":"string"},"expires":{"type":"string"},"source":{"type":"string"},"player":{"$ref":"#/components/schemas/player"}}}"##),
    ("server_state", r##"{"type":"object","properties":{"players":{"type":"array","items":{"$ref":"#/components/schemas/player"}},"started":{"type":"boolean"},"version":{"$ref":"#/components/schemas/version"}}}"##),
    ("player", r##"{"type":"object","properties":{"name":{"type":"string"},"id":{"type":"string"}}}"##),
];
