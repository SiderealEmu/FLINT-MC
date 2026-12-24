//! What flint.toml says that Flint does not know: settings nobody reads (a slip of the pen, a
//! setting under the wrong `[section]`, a name of vanilla's server.properties) and values there
//! are not.

use super::file::setting;
use super::{Config, DEFAULT_FILE};

/// Settings that keep people out: misspelled, they would leave the server open to everybody, so
/// it does not start then.
const GUARDS: [&str; 2] = ["white_list", "enforce_whitelist"];

/// Names of vanilla's server.properties that are something else here.
const VANILLA: [(&str, &str); 12] = [
    ("server-port", "bind under [java], with the port after the colon"),
    ("server-ip", "bind under [java]"),
    ("level-name", "world"),
    ("level-seed", "seed"),
    ("gamemode-default", "gamemode"),
    ("enable-rcon", "enabled under [rcon]"),
    ("rcon.port", "bind under [rcon], with the port after the colon"),
    ("rcon.password", "password under [rcon]"),
    ("query.port", "query_port"),
    ("network-compression-threshold", "compression_threshold under [java]"),
    ("require-resource-pack", "require_resource_pack"),
    ("announce-player-achievements", "the game rule show_advancement_messages"),
];

/// Letters and digits alone: how much names look alike does not hang on `-` and `_`.
fn plain(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// How many letters have to be put in, left out, changed or swapped with the next to get from
/// one word to the other.
fn slips(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![(0..=b.len()).collect::<Vec<usize>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let mut best = (rows[i - 1][j] + 1).min(row[j - 1] + 1).min(rows[i - 1][j - 1] + (a[i - 1] != b[j - 1]) as usize);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            row.push(best);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

/// The name of a `[section]` line.
fn section(line: &str) -> Option<&str> {
    Some(line.trim_start().strip_prefix('[')?.split(']').next()?.trim())
}

/// Every setting the default file shows, those behind a `#` too, with its section ("" at the
/// top). (Below `[plugins.network]` and `[plugins.web]` stand names of plugins.)
fn known() -> Vec<(&'static str, &'static str)> {
    let mut at = "";
    let mut out = Vec::new();
    for line in DEFAULT_FILE.lines() {
        if let Some(s) = section(line) {
            at = s;
            out.push((at, ""));
        } else if let Some((key, _)) = setting(line.strip_prefix("# ").unwrap_or(line))
            && !at.contains('.')
        {
            out.push((at, key));
        }
    }
    out
}

/// Where a setting of this name belongs.
fn place(section: &str) -> String {
    if section.is_empty() { "at the top of the file, above the first [section]".into() } else { format!("under [{section}]") }
}

/// What to say about one thing in the file that nothing reads: `path` is `key` or `section.key`.
/// The other text: why the server does not start with it.
fn unknown(text: &str, path: &str) -> (String, Option<String>) {
    let (at, key) = path.rsplit_once('.').unwrap_or(("", path));
    let known = known();
    // Which line it is on.
    let mut now = "";
    let mut line = None;
    let mut value = "";
    let mut whole = false;
    for (i, l) in text.lines().enumerate() {
        if let Some(s) = section(l) {
            now = s;
            if s == path {
                (line, whole) = (Some(i + 1), true);
                break;
            }
        } else if let Some((k, v)) = setting(l)
            && now == at
            && k == key
        {
            (line, value) = (Some(i + 1), v.trim());
            break;
        }
    }
    let line = line.map_or(String::new(), |n| format!("line {n}: "));
    if whole {
        let near = known.iter().filter(|k| k.1.is_empty()).map(|k| (slips(&plain(k.0), &plain(path)), k.0)).min();
        let meant = near.filter(|n| n.0 <= 2).map_or("Flint takes no notice of it.".into(), |n| format!("Did you mean [{}]?", n.1));
        return (format!("{line}there is no section [{path}]. {meant}"), None);
    }
    let settings = || known.iter().filter(|k| !k.1.is_empty());
    // The very name (but for `-`, `_` and capitals), here or in another section; else the nearest.
    let exact = settings().filter(|k| plain(k.1) == plain(key)).max_by_key(|k| k.0 == at).copied();
    let vanilla = VANILLA.iter().find(|v| plain(v.0) == plain(key)).map(|v| v.1);
    let near = || settings().map(|k| (slips(&plain(k.1), &plain(key)), k.0 != at, *k)).min().filter(|n| n.0 <= (key.len() / 4).clamp(1, 3)).map(|n| n.2);
    let (said, meant) = match (exact, vanilla) {
        (Some(k), _) if k.1 == key => (format!("{line}{key} says nothing {}. It belongs {}.", if at.is_empty() { "there".into() } else { format!("under [{at}]") }, place(k.0)), Some(k)),
        (Some(k), _) => (format!("{line}there is no setting {key}. It is called {} here{}.", k.1, if k.0 == at { String::new() } else { format!(" and belongs {}", place(k.0)) }), Some(k)),
        (None, Some(v)) => (format!("{line}there is no setting {key}. Here that is {v}."), None),
        (None, None) => match near() {
            Some(k) => (format!("{line}there is no setting {key}. Did you mean {}{}?", k.1, if k.0 == at { String::new() } else { format!(" ({})", place(k.0)) }), Some(k)),
            None => (format!("{line}there is no setting {key}. Flint takes no notice of it."), None),
        },
    };
    let on = value.trim_start_matches(['"', '\'']).starts_with("true");
    let stop = meant.filter(|k| on && k.0.is_empty() && GUARDS.contains(&k.1));
    let why = stop.map(|_| format!("{said} Flint does not start like this, because everybody could join."));
    (said, why)
}

/// Values that no setting has: (setting, value, what there is, what is taken instead).
fn values(cfg: &Config) -> Vec<String> {
    let mut out = Vec::new();
    let mut one_of = |key: &str, value: &str, names: &[&str], taken: usize| {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(value)) {
            let list = names.join(", ");
            out.push(format!("{key} = \"{value}\": there is no such {key}, only {list}. It is {} now.", names[taken]));
        }
    };
    one_of("gamemode", &cfg.gamemode, &super::GAMEMODES, cfg.gamemode_id() as usize);
    one_of("difficulty", &cfg.difficulty, &super::DIFFICULTIES, cfg.difficulty_id() as usize);
    out
}

/// Read the file's text. `Config::remarks`: what is odd about it. An error: what the server does
/// not start with.
pub(super) fn read(text: &str) -> Result<Config, String> {
    let mut ignored = Vec::new();
    let mut cfg: Config = serde_ignored::deserialize(toml::Deserializer::new(text), |path| ignored.push(path.to_string())).map_err(|e| e.to_string())?;
    let mut stop = Vec::new();
    for path in ignored {
        let (said, why) = unknown(text, &path);
        cfg.remarks.push(said);
        stop.extend(why);
    }
    if !stop.is_empty() {
        return Err(stop.join("\n"));
    }
    cfg.remarks.extend(values(&cfg));
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> String {
        read(text).unwrap().remarks.join("\n")
    }

    #[test]
    fn the_default_file_is_all_known() {
        assert_eq!(said(DEFAULT_FILE), "");
        // (settings behind a # too)
        let all: String = DEFAULT_FILE.lines().map(|l| l.strip_prefix("# ").filter(|r| setting(r).is_some() && !r.contains('[')).unwrap_or(l)).collect::<Vec<_>>().join("\n");
        assert!(all.contains("\nsweep_attacks = true\n"));
        assert_eq!(said(&all), "");
    }

    #[test]
    fn slips_of_the_pen_are_told() {
        assert_eq!(said("motd = \"x\"\nmax_playrs = 5\n"), "line 2: there is no setting max_playrs. Did you mean max_players?");
        assert_eq!(said("view-distance = 5"), "line 1: there is no setting view-distance. It is called view_distance here.");
        assert_eq!(said("[java]\nbnd = \"x\""), "line 2: there is no setting bnd. Did you mean bind?");
        assert_eq!(said("[java]\nonline_mode = false"), "line 2: online_mode says nothing under [java]. It belongs at the top of the file, above the first [section].");
        assert_eq!(said("password = \"x\""), "line 1: password says nothing there. It belongs under [rcon].");
        assert_eq!(said("server-port = 25570"), "line 1: there is no setting server-port. Here that is bind under [java], with the port after the colon.");
        assert_eq!(said("[bedrok]\nenabled = false"), "line 1: there is no section [bedrok]. Did you mean [bedrock]?");
        assert_eq!(said("[shop]\nopen = 1\n[java]\ncolour = 'red'"), "line 1: there is no section [shop]. Flint takes no notice of it.\nline 4: there is no setting colour. Flint takes no notice of it.");
        // names of plugins are not Flint's to know
        assert_eq!(said("[plugins.network]\nshop = [\"example.org\"]\n[plugins.web]\nmaps = \"0.0.0.0:1\""), "");
    }

    #[test]
    fn values_there_are_not_are_told() {
        assert_eq!(said("difficulty = \"medium\""), "difficulty = \"medium\": there is no such difficulty, only peaceful, easy, normal, hard. It is easy now.");
        assert_eq!(said("gamemode = \"Creative\"\ndifficulty = \"HARD\""), "");
        assert_eq!(said("gamemode = \"god\""), "gamemode = \"god\": there is no such gamemode, only survival, creative, adventure, spectator. It is survival now.");
    }

    /// A whitelist that is not one because of its spelling: the server stays down.
    #[test]
    fn a_misspelled_whitelist_keeps_the_server_from_starting() {
        for text in ["whitelist = true", "white-list = true", "whitelst = true", "white_lsit = \"true\"", "enforce-whitelist = true", "[java]\nwhite_list = true", "[plugins]\nWhitelist = true"] {
            let e = read(text).map(|_| ()).unwrap_err();
            assert!(e.contains("does not start") && e.contains("whitelist") | e.contains("white_list"), "{text}: {e}");
        }
        assert!(read("whitelist = false").unwrap().remarks[0].contains("called white_list"));
        assert!(read("white_list = true").unwrap().white_list);
    }
}
