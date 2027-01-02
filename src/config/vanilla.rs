//! Flint started in the folder of a vanilla server: `server.properties` is read once, when there
//! is no flint.toml yet, and what it says stands in flint.toml from then on. (The world, the
//! operators, the whitelist and the bans are read from vanilla's own files anyway.)

use std::collections::BTreeMap;
use std::path::Path;

use super::file::{set_in, toml_string};
use super::{Config, DEFAULT_FILE};

pub const FILE: &str = "server.properties";

/// What came of a `server.properties`.
pub struct Moved {
    /// The text of flint.toml.
    pub text: String,
    /// What there is to say, and what somebody may have to look after.
    pub news: Vec<String>,
    pub remarks: Vec<String>,
}

/// How a value is written in flint.toml.
#[derive(Clone, Copy)]
enum Kind {
    Bool,
    Number,
    Text,
    /// A name out of these; older versions write its number.
    Name(&'static [&'static str; 4]),
}
use Kind::*;

/// Settings that have the same name here, with `_` for `-` and `.`, at the top of the file.
const SAME: [(&str, Kind); 60] = [
    ("motd", Text),
    ("max-players", Number),
    ("view-distance", Number),
    ("simulation-distance", Number),
    ("gamemode", Name(&super::GAMEMODES)),
    ("difficulty", Name(&super::DIFFICULTIES)),
    ("pvp", Bool),
    ("level-type", Text),
    ("generator-settings", Text),
    ("generate-structures", Bool),
    ("online-mode", Bool),
    ("op-permission-level", Number),
    ("function-permission-level", Number),
    ("white-list", Bool),
    ("enforce-whitelist", Bool),
    ("broadcast-console-to-ops", Bool),
    ("broadcast-rcon-to-ops", Bool),
    ("force-gamemode", Bool),
    ("pause-when-empty-seconds", Number),
    ("spawn-protection", Number),
    ("player-idle-timeout", Number),
    ("enable-status", Bool),
    ("hide-online-players", Bool),
    ("enable-legacy-status", Bool),
    ("accepts-transfers", Bool),
    ("allowed-connection-ids", Text),
    ("status-contact-details", Text),
    ("initial-enabled-packs", Text),
    ("initial-disabled-packs", Text),
    ("enable-query", Bool),
    ("query.port", Number),
    ("rate-limit", Number),
    ("max-tick-time", Number),
    ("prevent-proxy-connections", Bool),
    ("enforce-secure-profile", Bool),
    ("text-filtering-config", Text),
    ("text-filtering-version", Number),
    ("max-world-size", Number),
    ("log-ips", Bool),
    ("allow-flight", Bool),
    ("hardcore", Bool),
    ("resource-pack", Text),
    ("resource-pack-sha1", Text),
    ("resource-pack-id", Text),
    ("require-resource-pack", Bool),
    ("resource-pack-prompt", Text),
    ("bug-report-link", Text),
    ("enable-code-of-conduct", Bool),
    ("chat-spam-threshold-seconds", Number),
    ("command-spam-threshold-seconds", Number),
    ("max-chained-neighbor-updates", Number),
    ("entity-broadcast-range-percentage", Number),
    ("region-file-compression", Text),
    ("sync-chunk-writes", Bool),
    ("management-server-enabled", Bool),
    ("management-server-host", Text),
    ("management-server-port", Number),
    ("management-server-secret", Text),
    ("management-server-allowed-origins", Text),
    ("status-heartbeat-interval", Number),
];

/// Settings that are elsewhere here: (vanilla's name, `[section]`, name, how it is written).
const ELSEWHERE: [(&str, &str, &str, Kind); 9] = [
    ("level-name", "", "world", Text),
    ("level-seed", "", "seed", Text),
    ("management-server-tls-enabled", "", "management_server_tls_enabled", Bool),
    ("management-server-tls-keystore", "", "management_server_tls_keystore", Text),
    ("management-server-tls-keystore-password", "", "management_server_tls_keystore_password", Text),
    ("network-compression-threshold", "java", "compression_threshold", Number),
    ("enable-rcon", "rcon", "enabled", Bool),
    ("rcon.password", "rcon", "password", Text),
    // (Its name before `resource-pack-sha1`.)
    ("resource-pack-hash", "", "resource_pack_sha1", Text),
];

/// Settings of older versions that are game rules by now and do something only when they are off.
/// (Vanilla does not move them into the world either.)
const RULES: [(&str, &str); 3] = [
    ("spawn-monsters", "spawn_monsters"),
    ("allow-nether", "allow_entering_nether_using_portals"),
    ("announce-player-achievements", "show_advancement_messages"),
];

/// What needs no word: it is taken together with something else, it is about Java itself, or the
/// newest version does not have it any more. (`enable-command-block` is a game rule, too, but
/// "false" is what every older file says.)
const NOTHING: [&str; 14] = [
    "server-ip",
    "server-port",
    "rcon.port",
    "enable-jmx-monitoring",
    "use-native-transport",
    "key-rotation-period-seconds",
    "snooper-enabled",
    "max-build-height",
    "previews-chat",
    "enable-command-block",
    "spawn-animals",
    "spawn-npcs",
    "debug",
    "texture-pack",
];

/// The logical lines of a properties file, as Java's `Properties` reads them: without comments,
/// and one that ends with `\\` goes on in the next.
fn lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    let mut chars = text.chars().peekable();
    let (mut before, mut goes_on, mut escaped, mut comment) = (true, false, false, false);
    while let Some(c) = chars.next() {
        let end = matches!(c, '\n' | '\r');
        if before {
            if matches!(c, ' ' | '\t' | '\x0c') || (end && !goes_on) {
                continue;
            }
            comment = matches!(c, '#' | '!') && !goes_on;
            (before, goes_on) = (false, false);
        }
        if !end {
            if !comment {
                line.push(c);
                escaped = c == '\\' && !escaped;
            }
            continue;
        }
        if escaped {
            line.pop();
            chars.next_if(|next| c == '\r' && *next == '\n');
            goes_on = true;
        } else if !line.is_empty() {
            out.push(std::mem::take(&mut line));
        }
        (before, escaped) = (true, false);
    }
    if escaped {
        line.pop();
    }
    out.extend(Some(line).filter(|l| !l.is_empty()));
    out
}

/// A key or a value without its `\\`s.
fn plain(text: &str) -> String {
    let mut out: Vec<u16> = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        let c = match c {
            '\\' => match chars.next() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some('r') => '\r',
                Some('f') => '\x0c',
                Some('u') => {
                    let hex: String = chars.clone().take(4).collect();
                    let unit = u16::from_str_radix(&hex, 16).ok().filter(|_| hex.len() == 4 && !hex.starts_with('+'));
                    if let Some(unit) = unit {
                        // (May be half a letter; the other half comes next.)
                        out.push(unit);
                        chars.nth(3);
                        continue;
                    }
                    'u'
                }
                Some(c) => c,
                None => break,
            },
            c => c,
        };
        out.extend_from_slice(c.encode_utf16(&mut [0; 2]));
    }
    String::from_utf16_lossy(&out)
}

fn entries(text: &str) -> BTreeMap<String, String> {
    let blank = |c: char| matches!(c, ' ' | '\t' | '\x0c');
    let split = |line: String| {
        let mut escaped = false;
        let end = line.char_indices().find(|(_, c)| {
            let found = !escaped && (blank(*c) || matches!(c, '=' | ':'));
            escaped = *c == '\\' && !escaped;
            found
        });
        let (key, rest) = line.split_at(end.map_or(line.len(), |e| e.0));
        // (`key value`, `key=value` and `key : value` are all the same.)
        let rest = rest.trim_start_matches(blank);
        let value = rest.strip_prefix(['=', ':']).unwrap_or(rest).trim_start_matches(blank);
        (plain(key), plain(value))
    };
    lines(text).into_iter().map(split).collect()
}

/// A value as flint.toml has it, if it is one that vanilla takes.
fn toml(value: &str, kind: Kind) -> Option<String> {
    match kind {
        Text => Some(toml_string(value)),
        // (Everything else is "no" to vanilla.)
        Bool => Some(value.eq_ignore_ascii_case("true").to_string()),
        Number => value.parse::<i64>().ok().map(|n| n.to_string()),
        Name(names) => {
            let name = value.parse::<usize>().ok().map_or(Some(value), |n| names.get(n).copied())?;
            names.contains(&name).then(|| toml_string(name))
        }
    }
}

/// What of the settings of Mojang's server for Bedrock is a setting here.
const OF_BEDROCK: [(&str, &str, Kind); 9] = [
    ("server-name", "motd", Text),
    ("gamemode", "gamemode", Name(&["survival", "creative", "adventure", "spectator"])),
    ("force-gamemode", "force_gamemode", Bool),
    ("difficulty", "difficulty", Name(&["peaceful", "easy", "normal", "hard"])),
    ("allow-list", "white_list", Bool),
    ("max-players", "max_players", Number),
    ("online-mode", "online_mode", Bool),
    ("player-idle-timeout", "player_idle_timeout", Number),
    ("level-seed", "seed", Text),
];

/// flint.toml for the folder of a Bedrock Dedicated Server. Its world is made one of Java's form when it is
/// opened (`world::crossing`).
fn of_bedrock<'a>(get: &dyn Fn(&str) -> Option<&'a str>) -> Moved {
    let mut out = Moved { text: DEFAULT_FILE.into(), news: Vec::new(), remarks: Vec::new() };
    let mut taken = Vec::new();
    let world = get("level-name").filter(|n| !n.is_empty()).unwrap_or("Bedrock level");
    let port = get("server-port").and_then(|p| p.parse::<u16>().ok()).unwrap_or(19132);
    let more = [("level-name", "", "world", Some(toml_string(&format!("worlds/{world}")))), ("server-port", "bedrock", "bind", Some(toml_string(&format!("0.0.0.0:{port}"))))];
    let same = OF_BEDROCK.into_iter().filter_map(|(key, name, kind)| Some((key, "", name, toml(get(key)?, kind))));
    for (from, section, key, value) in same.chain(more) {
        match value.map(|v| set_in(&out.text, section, key, &v)).filter(|t| Config::parse(t).is_ok()) {
            Some(text) if text == out.text => {}
            Some(text) => {
                out.text = text;
                taken.push(from);
            }
            None => out.remarks.push(format!("{FILE}: {from}={} says nothing to Flint, so {key} in flint.toml is the usual", get(from).unwrap_or_default())),
        }
    }
    out.news.push(format!("Found the settings of a Bedrock Dedicated Server in {FILE}. In flint.toml now: {}. From now on only flint.toml counts", taken.join(", ")));
    out
}

/// Who may join a Bedrock Dedicated Server, and who its operators are, as this server's lists. A list that is
/// there already stays.
pub fn lists_of_bedrock(dir: &Path) -> Vec<String> {
    use serde_json::{Value, json};
    let read = |file: &str| -> Vec<Value> { std::fs::read(dir.join(file)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() };
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_string);
    let id = |xuid: &str| crate::bedrock::auth::uuid_from_xuid(xuid).to_string();
    let allowed = read("allowlist.json");
    let named = |xuid: &str| allowed.iter().find(|a| text(a, "xuid").as_deref() == Some(xuid)).and_then(|a| text(a, "name")).unwrap_or_default();
    let mut out = Vec::new();
    // (Bedrock's server learns their number when they first join.)
    let (known, new): (Vec<_>, Vec<_>) = allowed.iter().partition(|a| text(a, "xuid").is_some());
    let white = known.iter().filter_map(|a| Some(json!({"uuid": id(&text(a, "xuid")?), "name": text(a, "name").unwrap_or_default()}))).collect::<Vec<_>>();
    let operator = |p: &Value| text(p, "xuid").filter(|_| text(p, "permission").as_deref() == Some("operator"));
    let ops = read("permissions.json").iter().filter_map(operator).map(|x| json!({"uuid": id(&x), "name": named(&x), "level": 4, "bypassesPlayerLimit": false})).collect::<Vec<_>>();
    for (file, list, what) in [("whitelist.json", white, "allowlist.json"), ("ops.json", ops, "permissions.json")] {
        if list.is_empty() || dir.join(file).exists() {
            continue;
        }
        match std::fs::write(dir.join(file), serde_json::to_vec_pretty(&list).unwrap_or_default()) {
            Ok(()) => out.push(format!("{} players of {what} are in {file} now", list.len())),
            Err(e) => out.push(format!("Could not write {file}: {e}")),
        }
    }
    if !new.is_empty() {
        let names: Vec<_> = new.iter().filter_map(|a| text(a, "name")).collect();
        out.push(format!("allowlist.json has players who were never on that server, and says no more than their names: {}. Let them in with /whitelist add", names.join(", ")));
    }
    out
}

/// flint.toml for a folder that has a `server.properties` with these bytes.
pub fn take_over(bytes: &[u8]) -> Moved {
    // (As vanilla does it: older versions wrote ISO-8859-1.)
    let text = std::str::from_utf8(bytes).map_or_else(|_| bytes.iter().map(|b| *b as char).collect(), String::from);
    let has = entries(text.strip_prefix('\u{feff}').unwrap_or(&text));
    let get = |key: &str| has.get(key).map(String::as_str);
    if get("server-portv6").is_some() {
        return of_bedrock(&get);
    }
    let mut out = Moved { text: DEFAULT_FILE.into(), news: Vec::new(), remarks: Vec::new() };
    let mut taken = Vec::new();
    let mut set = |out: &mut Moved, from: &str, section: &str, key: &str, value: Option<String>| {
        let text = value.map(|v| set_in(&out.text, section, key, &v));
        match text.filter(|t| Config::parse(t).is_ok()) {
            Some(text) if text == out.text => {}
            Some(text) => {
                out.text = text;
                taken.push(from.to_string());
            }
            None => out.remarks.push(format!("{FILE}: {from}={} says nothing to Flint, so {key} in flint.toml is the usual", get(from).unwrap_or_default())),
        }
    };
    for (key, kind) in SAME {
        let Some(value) = get(key) else { continue };
        let value = match key {
            // What every such file says: Flint fits it to the machine instead.
            "view-distance" if value == "10" => continue,
            // Vanilla makes a secret for everybody.
            "management-server-secret" if get("management-server-enabled") != Some("true") => continue,
            "generator-settings" if value.is_empty() => "{}".to_string(),
            "level-type" => match value.to_lowercase().trim_start_matches("minecraft:") {
                "default" => "normal".into(),
                "largebiomes" => "large_biomes".into(),
                t => t.into(),
            },
            _ => value.to_string(),
        };
        set(&mut out, key, "", &key.replace(['-', '.'], "_"), toml(&value, kind));
    }
    for (key, section, name, kind) in ELSEWHERE {
        let older = key == "resource-pack-hash" && get("resource-pack-sha1").is_some_and(|s| !s.is_empty());
        if let Some(value) = get(key).filter(|_| !older) {
            set(&mut out, key, section, name, toml(value, kind));
        }
    }
    // An address and a port are one setting here. The address counts for Bedrock's port as well:
    // whoever keeps a server behind a proxy wants no second door to it.
    let address = get("server-ip").filter(|ip| !ip.is_empty());
    for (key, section, usual) in [("server-port", "java", 25565), ("rcon.port", "rcon", 25575), ("server-ip", "bedrock", 19132)] {
        let port = get(key).and_then(|p| p.parse::<u16>().ok()).unwrap_or(usual);
        let bind = match address {
            Some(ip) if ip.contains(':') => format!("[{ip}]:{port}"),
            ip => format!("{}:{port}", ip.unwrap_or("0.0.0.0")),
        };
        set(&mut out, key, section, "bind", Some(toml_string(&bind)));
    }
    for (key, rule) in RULES {
        if get(key).is_some_and(|v| v.eq_ignore_ascii_case("false")) {
            out.remarks.push(format!("{FILE}: {key} is a game rule by now. If the world is not that way yet, type: gamerule {rule} false"));
        }
    }
    let known = |k: &str| SAME.iter().any(|s| s.0 == k) || ELSEWHERE.iter().any(|s| s.0 == k) || RULES.iter().any(|s| s.0 == k) || NOTHING.contains(&k);
    let strange: Vec<&str> = has.keys().map(String::as_str).filter(|k| !known(k)).collect();
    if !strange.is_empty() {
        out.remarks.push(format!("{FILE}: Flint does not know {}", strange.join(", ")));
    }
    let what = if taken.is_empty() { "It says nothing that is not Flint's usual".to_string() } else { format!("In flint.toml now: {}", taken.join(", ")) };
    out.news.push(format!("Found the settings of another server in {FILE}. {what}. From now on only flint.toml counts"));
    out
}

/// What else lies in the folder that somebody who moves from Paper or Spigot has to know of.
pub fn beside(dir: &Path) -> Vec<String> {
    let read = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap_or_default();
    let mut out = Vec::new();
    if is_on(&read("config/paper-global.yml"), &["proxies", "velocity", "enabled"]) && secret_of_velocity(dir).is_none() {
        out.push("This server was behind Velocity, and its secret could not be read from config/paper-global.yml: write it into flint.toml, as velocity_secret under [proxy] (docs/proxies.md). Until then nobody can join through the proxy".into());
    } else if is_on(&read("spigot.yml"), &["settings", "bungeecord"]) && secret_of_velocity(dir).is_none() {
        out.push(
            "This server was behind a proxy that uses BungeeCord's old way to vouch for players, which anybody can imitate. Flint does not take it: everybody comes with the proxy's address \
             and another UUID, and with online_mode = false whoever reaches this port joins under any name. Use Velocity with its \"modern\" forwarding (docs/proxies.md)"
                .into(),
        );
    }
    let jars = std::fs::read_dir(dir.join("plugins")).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("jar"))).count();
    if jars > 0 {
        out.push(format!("Plugins for Paper and Spigot do not run here: {jars} .jar files in plugins are left alone. Flint has a kind of its own, files that end in .wasm"));
    }
    out
}

/// The secret that a Paper server behind Velocity shares with it.
fn secret_of_velocity(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("config/paper-global.yml")).ok()?;
    let of = |name| value(&text, &["proxies", "velocity", name]);
    let secret = match of("secret").filter(|_| of("enabled") == Some("true"))? {
        v if v.len() > 1 && v.starts_with('\'') && v.ends_with('\'') => v[1..v.len() - 1].replace("''", "'"),
        v if v.len() > 1 && v.starts_with('"') && v.ends_with('"') && !v.contains('\\') => v[1..v.len() - 1].to_string(),
        v if v.starts_with(['"', '\'', '|', '>', '&', '*', '!']) => return None,
        v => v.to_string(),
    };
    Some(secret).filter(|s| !s.is_empty())
}

/// A Paper server that was behind Velocity stays there: `text`, the new flint.toml, with its secret, and what to
/// say of it.
pub fn behind_velocity(dir: &Path, text: &str) -> Option<(String, String)> {
    let mut text = set_in(text, "proxy", "velocity_secret", &toml_string(&secret_of_velocity(dir)?));
    // Behind a proxy Paper's own online-mode is off; whether accounts were checked its other file says.
    let paper = std::fs::read_to_string(dir.join("config/paper-global.yml")).unwrap_or_default();
    if value(&paper, &["proxies", "velocity", "online-mode"]) != Some("false") {
        text = set_in(&text, "", "online_mode", "true");
    }
    Config::parse(&text).ok()?;
    Some((text, "This server was behind Velocity, and its secret is in flint.toml now: Java players join through the proxy as before, and only through it (docs/proxies.md)".into()))
}

/// Whether a setting in a YAML file is `true`, by the names on the way to it.
fn is_on(text: &str, path: &[&str]) -> bool {
    value(text, path) == Some("true")
}

/// What a setting in a YAML file is, as it stands there.
fn value<'a>(text: &'a str, path: &[&str]) -> Option<&'a str> {
    let mut at: Vec<(usize, &str)> = Vec::new();
    text.lines().find_map(|line| {
        let l = line.trim_start();
        let (key, value) = l.split_once(':').filter(|_| !l.starts_with(['#', '-']))?;
        at.retain(|(depth, _)| *depth < line.len() - l.len());
        at.push((line.len() - l.len(), key.trim_matches(['"', '\''])));
        at.iter().map(|a| a.1).eq(path.iter().copied()).then(|| value.split(" #").next().unwrap_or_default().trim())
    })
}

/// Write flint.toml, for the same eyes as the file its settings (and passwords) are from.
pub fn write(path: &Path, from: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create_new(path)?;
    if let Ok(theirs) = std::fs::metadata(from) {
        file.set_permissions(theirs.permissions())?;
    }
    file.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(text: &str) -> (Config, Moved) {
        let m = take_over(text.as_bytes());
        (Config::parse(&m.text).unwrap(), m)
    }

    #[test]
    fn lines_are_read_as_java_reads_them() {
        let read = |t: &str| entries(t).into_iter().map(|(k, v)| format!("{k}|{v}")).collect::<Vec<_>>().join(";");
        assert_eq!(read("#a=1\n ! b=2\r\n\r\nc=3\r\n  d : 4 \ne 5\nf\n=6"), "|6;c|3;d|4 ;e|5;f|");
        assert_eq!(read("motd=\\u00A7aHi\\!\\nthere\\\\\nlevel-type=minecraft\\:flat\na\\=b=c=d\\q"), "a=b|c=dq;level-type|minecraft:flat;motd|§aHi!\nthere\\");
        // a line that goes on in the next, whose blanks do not count, nor its #
        assert_eq!(read("a=1\\\r\n   2\\\n#3\nb=\\\n\nc=4\\"), "a|12#3;b|;c|4");
        assert_eq!(read("a=\\uD83D\\uDE00 \\u12\\u+123"), "a|\u{1f600} u12u+123");
        assert_eq!(read("a=1\na=2"), "a|2");
    }

    /// A new folder of vanilla's: only what vanilla does otherwise than Flint is changed.
    #[test]
    fn vanillas_own_file_changes_little() {
        let text = "#Minecraft server properties\n#Thu Dec 25 04:00:00 UTC 2026\naccepts-transfers=false\nallow-flight=false\nallowed-connection-ids=\nbroadcast-console-to-ops=true\n\
            broadcast-rcon-to-ops=true\nbug-report-link=\nchat-spam-threshold-seconds=10\ncommand-spam-threshold-seconds=10\ndifficulty=easy\nenable-code-of-conduct=false\n\
            enable-jmx-monitoring=false\nenable-query=false\nenable-rcon=false\nenable-status=true\nenforce-secure-profile=true\nenforce-whitelist=false\n\
            entity-broadcast-range-percentage=100\nforce-gamemode=false\nfunction-permission-level=2\ngamemode=survival\ngenerate-structures=true\ngenerator-settings={}\nhardcore=false\n\
            hide-online-players=false\ninitial-disabled-packs=\ninitial-enabled-packs=vanilla\nkey-rotation-period-seconds=60\nlevel-name=world\nlevel-seed=\nlevel-type=minecraft\\:normal\nlog-ips=true\n\
            management-server-allowed-origins=\nmanagement-server-enabled=false\nmanagement-server-host=localhost\nmanagement-server-port=0\nmanagement-server-secret=abc\n\
            management-server-tls-enabled=true\nmanagement-server-tls-keystore=\nmanagement-server-tls-keystore-password=\nmax-chained-neighbor-updates=1000000\nmax-players=20\n\
            max-tick-time=60000\nmax-world-size=29999984\nmotd=A Minecraft Server\nnetwork-compression-threshold=256\nonline-mode=true\nop-permission-level=4\npause-when-empty-seconds=60\n\
            player-idle-timeout=0\nprevent-proxy-connections=false\nquery.port=25565\nrate-limit=0\nrcon.password=\nrcon.port=25575\nregion-file-compression=deflate\n\
            require-resource-pack=false\nresource-pack=\nresource-pack-id=\nresource-pack-prompt=\nresource-pack-sha1=\nserver-ip=\nserver-port=25565\nsimulation-distance=10\n\
            spawn-protection=16\nstatus-heartbeat-interval=0\nstatus-contact-details=\nsync-chunk-writes=true\ntext-filtering-config=\ntext-filtering-version=0\nuse-native-transport=true\n\
            view-distance=10\nwhite-list=true\n";
        let (cfg, m) = moved(text);
        assert_eq!(m.remarks, [""; 0]);
        assert!(m.news[0].contains("In flint.toml now: motd, max-players, white-list. From"), "{}", m.news[0]);
        assert!(cfg.white_list && cfg.max_players == 20 && cfg.motd == "A Minecraft Server");
        assert_eq!(m.text.lines().count(), DEFAULT_FILE.lines().count());
    }

    #[test]
    fn every_setting_finds_its_place() {
        for (key, kind) in SAME.into_iter().chain(ELSEWHERE.map(|e| (e.0, e.3))) {
            // (one that no file of Flint's has)
            let values: &[&str] = match (key, kind) {
                ("level-type", _) => &["amplified"],
                ("region-file-compression", _) => &["lz4"],
                ("generator-settings", _) => &["{\"layers\":[]}"],
                (_, Bool) => &["true", "false"],
                (_, Number) => &["3"],
                (_, Name(_)) => &["2"],
                _ => &["some \"thing\""],
            };
            let texts: Vec<String> = values.iter().map(|v| moved(&format!("management-server-enabled=true\n{key}={v}\n")).1).map(|m| { assert_eq!(m.remarks, [""; 0], "{key}"); m.text }).collect();
            assert!(texts.iter().any(|t| *t != moved("management-server-enabled=true").1.text) || key == "management-server-enabled", "{key}");
            assert!(texts.iter().all(|t| t.lines().count() == DEFAULT_FILE.lines().count()), "{key} has no line of its own in the default file");
        }
    }

    #[test]
    fn addresses_ports_and_older_names() {
        let (cfg, m) = moved("server-ip=127.0.0.1\nserver-port=25570\nenable-rcon=true\nrcon.port=1234\nrcon.password=a\"b\nresource-pack-hash=77\ndifficulty=3\ngamemode=1\nlevel-type=LARGEBIOMES\nlevel-name=my world\nlevel-seed=-5\nview-distance=12\nonline-mode=FALSE");
        assert_eq!((&*cfg.java.bind, &*cfg.rcon.bind, &*cfg.bedrock.bind), ("127.0.0.1:25570", "127.0.0.1:1234", "127.0.0.1:19132"));
        assert!(cfg.rcon.enabled && cfg.rcon.password == "a\"b" && !cfg.online_mode && cfg.view_distance == 12);
        assert_eq!((&*cfg.difficulty, &*cfg.gamemode, &*cfg.level_type, &*cfg.world, &*cfg.seed, &*cfg.resource_pack_sha1), ("hard", "creative", "large_biomes", "my world", "-5", "77"));
        assert_eq!(m.remarks, [""; 0]);
        assert_eq!(moved("server-ip=::1").0.java.bind, "[::1]:25565");
        assert_eq!(moved("resource-pack-hash=77\nresource-pack-sha1=88").0.resource_pack_sha1, "88");
        // (Latin-1, as versions before 1.20 wrote it.)
        assert_eq!(Config::parse(&take_over(b"motd=caf\xe9").text).unwrap().motd, "café");
    }

    #[test]
    fn what_cannot_be_taken_is_told() {
        let (cfg, m) = moved("max-players=many\ndifficulty=Hard\nallow-nether=false\nspawn-monsters=true\nenable-command-block=false\nsparkles=1\nwhite-list=yes");
        assert_eq!((cfg.max_players, &*cfg.difficulty, cfg.white_list), (Config::default().max_players, "easy", false));
        assert_eq!(m.remarks.len(), 4, "{:?}", m.remarks);
        assert!(m.remarks[0].contains("max-players=many") && m.remarks[1].contains("difficulty=Hard") && m.remarks[2].contains("gamerule allow_entering_nether_using_portals false") && m.remarks[3].ends_with("does not know sparkles"));
        // Mojang's server for Bedrock has a file of this name, too
        let (cfg, m) = moved("server-name=Dedicated Server\nserver-port=19132\nserver-portv6=19133\nallow-list=true");
        assert_eq!((&*cfg.java.bind, &*cfg.bedrock.bind, &*cfg.world, &*cfg.motd, cfg.white_list), ("0.0.0.0:25565", "0.0.0.0:19132", "worlds/Bedrock level", "Dedicated Server", true));
        assert!(m.remarks.is_empty() && m.news[0].contains("Bedrock Dedicated Server"));
        let (cfg, m) = moved("server-name=Ours\nserver-port=19140\nserver-portv6=19133\nlevel-name=my world\ngamemode=creative\ndifficulty=hard\nmax-players=7\nplayer-idle-timeout=30\nlevel-seed=");
        assert_eq!((&*cfg.bedrock.bind, &*cfg.world, &*cfg.gamemode, &*cfg.difficulty, cfg.max_players), ("0.0.0.0:19140", "worlds/my world", "creative", "hard", 7));
        assert!(m.remarks.is_empty(), "{:?}", m.remarks);
    }

    #[test]
    fn a_server_behind_velocity_stays_there() {
        let dir = std::env::temp_dir().join(format!("flint-behind-velocity-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("config")).unwrap();
        let moved = |velocity: &str| {
            std::fs::write(dir.join("config/paper-global.yml"), format!("proxies:\n  velocity:\n{velocity}")).unwrap();
            behind_velocity(&dir, &set_in(DEFAULT_FILE, "", "online_mode", "false")).map(|(text, _)| Config::parse(&text).unwrap()).map(|c| (c.proxy.velocity_secret, c.online_mode))
        };
        let is = |secret: &str, online| Some((secret.to_string(), online));
        assert_eq!(moved("    enabled: true\n    online-mode: true\n    secret: aB3 # ours\n"), is("aB3", true));
        assert_eq!((beside(&dir), moved("    enabled: true\n    online-mode: false\n    secret: 'it''s \"1\"'\n")), (vec![], is("it's \"1\"", false)));
        assert_eq!(moved("    enabled: false\n    secret: aB3\n"), None);
        assert!(beside(&dir).is_empty());
        // Not to be read as it stands there, or not there.
        for secret in ["\"a\\n\"", "''", "", "|"] {
            assert_eq!(moved(&format!("    enabled: true\n    secret: {secret}\n")), None, "{secret}");
            assert!(beside(&dir)[0].contains("velocity_secret"));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn who_may_join_a_bedrock_server_may_join_this_one() {
        let dir = std::env::temp_dir().join(format!("flint-bds-lists-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("allowlist.json"), r#"[{"ignoresPlayerLimit":false,"name":"Steve","xuid":"2535400000000001"},{"ignoresPlayerLimit":false,"name":"Alex"}]"#).unwrap();
        std::fs::write(dir.join("permissions.json"), r#"[{"permission":"operator","xuid":"2535400000000001"},{"permission":"member","xuid":"2535400000000002"}]"#).unwrap();
        let said = lists_of_bedrock(&dir);
        assert!(said.len() == 3 && said[2].contains("Alex"), "{said:?}");
        let id = crate::bedrock::auth::uuid_from_xuid("2535400000000001").to_string();
        for file in ["whitelist.json", "ops.json"] {
            let list: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(dir.join(file)).unwrap()).unwrap();
            assert!(list.len() == 1 && list[0]["uuid"] == *id && list[0]["name"] == "Steve", "{list:?}");
        }
        assert_eq!(lists_of_bedrock(&dir).len(), 1, "written once");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn settings_in_yaml() {
        let paper = "# velocity:\n_version: 31\nproxies:\n  bungee-cord:\n    online-mode: true\n  velocity:\n    enabled: true # yes\n    online-mode: false\n    secret: 'a: true'\nenabled: false\n";
        let velocity = ["proxies", "velocity", "enabled"];
        assert!(is_on(paper, &velocity) && !is_on(paper, &["proxies", "enabled"]) && !is_on(paper, &["proxies", "velocity", "secret"]));
        assert!(!is_on(&paper.replace("enabled: true", "enabled: false"), &velocity));
        assert!(is_on("settings:\r\n  bungeecord: true\r\n", &["settings", "bungeecord"]) && !is_on("bungeecord: true", &["settings", "bungeecord"]));
    }

    #[test]
    fn it_is_read_once() {
        let dir = std::env::temp_dir().join(format!("flint-properties-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (theirs, ours) = (dir.join(FILE), dir.join("flint.toml"));
        std::fs::write(&theirs, "white-list=true\nmotd=One\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&theirs, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let cfg = Config::load(&ours).unwrap();
        assert!(cfg.white_list && cfg.motd == "One" && cfg.news.len() == 1 && cfg.remarks.is_empty());
        assert!(crate::config::file::READ.get().is_none(), "other tests would save their settings here");
        std::fs::remove_file(&ours).unwrap();
        std::fs::create_dir_all(dir.join("plugins")).unwrap();
        std::fs::write(dir.join("plugins/Shop.jar"), "").unwrap();
        std::fs::write(dir.join("spigot.yml"), "settings:\n  bungeecord: true\n").unwrap();
        let cfg = Config::load(&ours).unwrap();
        assert!(cfg.remarks.len() == 2 && cfg.remarks[1].contains("1 .jar files"), "{:?}", cfg.remarks);
        std::fs::write(&theirs, "motd=Two\n").unwrap();
        let cfg = Config::load(&ours).unwrap();
        assert!(cfg.white_list && cfg.motd == "One" && cfg.news.is_empty());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&ours).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
