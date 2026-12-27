//! Settings that commands and tools change are written back to flint.toml.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The file `Config::load` read.
pub(super) static READ: OnceLock<PathBuf> = OnceLock::new();

/// Write one top-level setting back to flint.toml, keeping the rest of the file (as vanilla
/// saves server.properties when a command or the management server changes a setting). `value`
/// is TOML text: use `toml_string` for strings.
pub fn save_setting(key: &str, value: &str) {
    let Some(path) = READ.get() else { return };
    if let Err(e) = save_to(path, key, value) {
        log::warn!("Could not write {key} = {value} to {}, so it only counts until the server stops: {e}", path.display());
    }
}

fn save_to(path: &Path, key: &str, value: &str) -> Result<(), String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => super::DEFAULT_FILE.to_string(),
        Err(e) => return Err(e.to_string()),
    };
    let new = set_top_level(&text, key, value);
    if new == text {
        return Ok(());
    }
    // A file that would not start the server any more is worse than a setting that is lost.
    toml::from_str::<super::Config>(&new).map_err(|e| format!("the file would not be right any more: {}", e.message()))?;
    replace(path, new.as_bytes()).map_err(|e| e.to_string())
}

/// flint.toml has a password or a key in it: from now on only its owner and group may read it, not
/// everybody with an account on this machine.
pub fn keep_private() {
    if let Some(path) = READ.get() {
        match close_to_others(path) {
            Ok(true) => log::info!("{} holds a password or a key, so other accounts on this machine can no longer read it", path.display()),
            Ok(false) => {}
            Err(e) => log::warn!("{} holds a password or a key, and every account on this machine can read it: {e}", path.display()),
        }
    }
}

/// Whether that changed anything. (On Windows a file is for those its folder is for.)
fn close_to_others(path: &Path) -> std::io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = match std::fs::metadata(path) {
            Ok(m) => m.permissions().mode(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        if mode & 0o007 != 0 {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & 0o7770))?;
            return Ok(true);
        }
    }
    let _ = path;
    Ok(false)
}

/// Put new content into a file in one go: whatever happens on the way (a full disk, a crash),
/// either the old or the new content is there, whole. It keeps its owner and who may read it.
pub fn replace(path: &Path, content: &[u8]) -> std::io::Result<()> {
    // (What a link leads to is replaced, not the link.)
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    let new = path.with_file_name(name);
    let written = std::fs::File::create(&new).and_then(|mut f| {
        if let Ok(old) = std::fs::metadata(&path) {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                std::os::unix::fs::fchown(&f, Some(old.uid()), Some(old.gid()))?;
            }
            f.set_permissions(old.permissions())?;
        }
        f.write_all(content)?;
        f.sync_all()
    });
    match written.and_then(|()| std::fs::rename(&new, &path)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&new);
            if e.kind() == std::io::ErrorKind::StorageFull {
                return Err(e);
            }
            // A folder nobody may write to, a file mounted by itself (Docker): only its
            // content can be changed.
            std::fs::write(&path, content)
        }
    }
}

/// A TOML basic string.
pub fn toml_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The key a line of the file sets, and what follows its `=`.
pub(super) fn setting(line: &str) -> Option<(&str, &str)> {
    let l = line.trim_start();
    let (key, rest) = match l.chars().next()? {
        q @ ('"' | '\'') => l[1..].split_once(q)?,
        _ => l.split_at(l.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).unwrap_or(l.len())),
    };
    Some((key, rest.trim_start().strip_prefix('=')?)).filter(|(k, _)| !k.is_empty())
}

/// The comment at the end of a line, with the blanks before it. `value`: what follows the `=`.
fn comment(value: &str) -> &str {
    let mut quote = None;
    let mut escaped = false;
    for (i, c) in value.char_indices() {
        match quote {
            Some('"') if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' => return &value[value[..i].trim_end().len()..],
            None => {}
        }
    }
    ""
}

/// `text` with the top-level `key = ...` line (before any `[table]`) replaced, or added after
/// the last top-level setting.
fn set_top_level(text: &str, key: &str, value: &str) -> String {
    set_in(text, "", key, value)
}

/// The same for a setting under a `[section]` that the text has ("": at the top).
pub(super) fn set_in(text: &str, section: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let table = |l: &String| l.trim_start().starts_with('[');
    let from = if section.is_empty() { 0 } else { lines.iter().position(|l| l.trim() == format!("[{section}]")).map_or(lines.len(), |i| i + 1) };
    let to = lines[from..].iter().position(table).map_or(lines.len(), |i| from + i);
    if let Some((i, note)) = lines[from..to].iter().zip(from..).find_map(|(l, i)| setting(l).filter(|s| s.0 == key).map(|s| (i, comment(s.1).to_string()))) {
        lines[i] = format!("{key} = {value}{note}");
    } else {
        let at = lines[from..to].iter().rposition(|l| { let t = l.trim(); !t.is_empty() && !t.starts_with('#') }).map_or(from, |i| from + i + 1);
        lines.insert(at, format!("{key} = {value}"));
    }
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = lines.join(end);
    out.push_str(end);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, DEFAULT_FILE};

    #[test]
    fn settings_are_saved_in_place() {
        let text = "# Flint\nmotd = \"A\"\nmax_players = 20 # as many as we are\n\n[java]\nmax_players = 1\n";
        let t = set_top_level(text, "max_players", "7");
        assert_eq!(t, "# Flint\nmotd = \"A\"\nmax_players = 7 # as many as we are\n\n[java]\nmax_players = 1\n");
        let t = set_top_level(&t, "white_list", "true");
        assert_eq!(t, "# Flint\nmotd = \"A\"\nmax_players = 7 # as many as we are\nwhite_list = true\n\n[java]\nmax_players = 1\n");
        let t = set_top_level(&t, "motd", &toml_string("say \"hi\"\\\n"));
        assert!(t.contains("motd = \"say \\\"hi\\\"\\\\\\n\"\n"), "{t}");
        // every setting the management server changes is in the default file, at the top level
        let mut d = DEFAULT_FILE.to_string();
        for (k, v) in [("view_distance", "5"), ("white_list", "true"), ("motd", "\"x\"")] {
            d = set_top_level(&d, k, v);
        }
        assert_eq!(d.lines().count(), DEFAULT_FILE.lines().count());
        let cfg: Config = toml::from_str(&d).unwrap();
        assert!(cfg.white_list && cfg.motd == "x" && cfg.view_distance == 5);
        // however the line is written, there is one of it afterwards; Windows' line ends stay
        assert_eq!(set_top_level("\"white_list\"=false# on Sundays\r\nmotd = \"#1\"", "white_list", "true"), "white_list = true# on Sundays\r\nmotd = \"#1\"\r\n");
        assert_eq!(set_top_level("motd = \"a \\\" # b\" # c\n", "motd", "'d'"), "motd = 'd' # c\n");
        assert_eq!(set_top_level("white_list_of = 1\n", "white_list", "true"), "white_list_of = 1\nwhite_list = true\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_with_a_password_is_not_for_everybody() {
        use std::os::unix::fs::PermissionsExt;
        let file = std::env::temp_dir().join(format!("flint-private-{}.toml", std::process::id()));
        let mode = |file: &Path| std::fs::metadata(file).unwrap().permissions().mode() & 0o777;
        std::fs::write(&file, DEFAULT_FILE).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(close_to_others(&file).unwrap());
        assert_eq!(mode(&file), 0o640);
        assert!(!close_to_others(&file).unwrap());
        // It stays so when a setting is saved.
        save_to(&file, "white_list", "true").unwrap();
        assert_eq!(mode(&file), 0o640);
        std::fs::remove_file(&file).unwrap();
        assert!(!close_to_others(&file).unwrap(), "no file, no harm");
        assert!(!Config::parse(DEFAULT_FILE).unwrap().holds_secrets());
        assert!(Config::parse("[rcon]\npassword = \"a\"").unwrap().holds_secrets());
    }

    #[test]
    fn a_saved_setting_leaves_the_file_whole() {
        let dir = std::env::temp_dir().join(format!("flint-save-setting-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("flint.toml");
        // no file (somebody took it away): the usual one, with the setting
        save_to(&file, "white_list", "true").unwrap();
        let first = std::fs::read_to_string(&file).unwrap();
        assert_eq!(first.lines().count(), DEFAULT_FILE.lines().count());
        assert!(toml::from_str::<Config>(&first).unwrap().white_list);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        save_to(&file, "difficulty", "\"hard\"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
            // a link stays one
            let link = dir.join("link.toml");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            save_to(&link, "difficulty", "\"normal\"").unwrap();
            assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
            assert!(std::fs::read_to_string(&file).unwrap().contains("difficulty = \"normal\"\n"));
        }
        assert!(!dir.join("flint.toml.new").exists());
        // what cannot be changed in one line is left alone
        let odd = "motd = \"\"\"two\nlines\"\"\"\n";
        std::fs::write(&file, odd).unwrap();
        assert!(save_to(&file, "motd", "\"one\"").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), odd);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
