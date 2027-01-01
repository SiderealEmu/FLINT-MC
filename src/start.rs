//! What the server is started with: Flint's own arguments, and those of Minecraft's own server
//! (`net.minecraft.server.Main`), so that scripts and hosting panels made for that one work.

use std::path::PathBuf;

/// Vanilla's option to start with its own data pack only.
pub const SAFE_MODE: &str = "--safeMode";
/// Makes the folder of a new plugin.
pub const NEW_PLUGIN: &str = "--new-plugin";

/// Vanilla's options, and whether a value follows.
const VANILLA: [(&str, bool); 15] = [
    ("nogui", false),
    ("initSettings", false),
    ("demo", false),
    ("bonusChest", false),
    ("forceUpgrade", false),
    ("eraseCache", false),
    ("recreateRegionFiles", false),
    ("safeMode", false),
    ("help", false),
    ("universe", true),
    ("world", true),
    ("port", true),
    ("serverId", true),
    ("jfrProfile", false),
    ("pidFile", true),
];

/// What `flint --help` says.
pub const HELP: &str = "\
flint [flint.toml]                     runs the server (the file is made if there is none)
flint [flint.toml] --check-plugins     says whether this Flint runs the server's plugins and data packs, and ends
flint --check-plugins <file> ...       the same of these plugins, wherever they are
flint [flint.toml] --measure           measures this machine again, to choose settings that fit it, and ends
flint [flint.toml] --backups           lists the world's backups, and ends
flint [flint.toml] --backup [name]     takes a backup of a world no server has open, and ends
flint [flint.toml] --restore <number>  takes the world back to a backup, and ends; with --to <folder>
                                       it makes a new world of it there and leaves this one alone
flint [flint.toml] --import <world>    makes the server's world out of a Bedrock world (its folder, or a .mcworld file),
                                       which stays as it is, and ends; with --to <folder> it is made there, and
                                       --owner <name> says who played that world alone
flint [flint.toml] --export-bedrock <to>
                                       writes the server's world as a Bedrock world into a new folder, or a file if it
                                       ends in .mcworld, and ends; --owner <name> says whose place whoever opens it gets
flint --new-plugin <folder> [language] makes a folder to write a plugin in, in rust (if no language is named), java,
                                       kotlin, js, ts, python, go or csharp; once more: renews the SDK in it
flint --new-plugin <name>.js           makes a script (or .ts), a plugin that is one file and runs without being built
flint --test-plugin                    plays the tests of the plugin in this folder, on both editions
flint --test-plugin <what> ...         the same with these plugins and tests (files, folders), or tests with this name
flint [flint.toml] --journal <file>    runs the server and writes down everything that comes in, so that the same game
                                       can be played again (an experiment; not with plugins)
flint --replay-journal <file>          plays such a game again, looks whether the same world comes of it, and ends
flint [flint.toml] --door <address>    no server, but a door to the world of one on another machine, in whose [link] this
                                       address is (an experiment: docs/elastic-scaling.md)
flint [flint.toml] --join <address>    no server of its own, but a machine that runs a part of the world of the one in whose
                                       [link] this address is (an experiment: docs/elastic-scaling.md)
flint --version, flint --help

The options of Minecraft's own server work, too:
  --safeMode             with vanilla's data pack alone
  --port <number>        the port Java players join on, instead of the one in flint.toml
  --world <name>         the world's folder, instead of the one in flint.toml
  --universe <folder>    where the world's folder is (this one, if it is not said)
  --bonusChest           a new world has a chest with a few things to begin with at its spawn
  --demo                 the demo: its world, and five days to play
  --forceUpgrade         brings every chunk of an older world up to date before the start
  --eraseCache           with --forceUpgrade: works out all light and heights anew
  --recreateRegionFiles  the same as --forceUpgrade, and writes every region file anew
  --initSettings         makes flint.toml if there is none, and ends
  --pidFile <file>       writes the number of the server's process into a file
  --nogui                there is no window to leave out";

#[derive(Debug, Default, PartialEq)]
pub struct Start {
    /// The settings' file, if one is named.
    pub config: Option<PathBuf>,
    pub help: bool,
    pub check_plugins: bool,
    /// These, and not the server's.
    pub plugins: Vec<PathBuf>,
    pub measure: bool,
    pub safe_mode: bool,
    pub init_settings: bool,
    pub demo: bool,
    pub bonus_chest: bool,
    pub force_upgrade: bool,
    pub erase_cache: bool,
    pub recreate_region_files: bool,
    pub universe: Option<PathBuf>,
    pub world: Option<String>,
    pub port: Option<u16>,
    pub pid_file: Option<PathBuf>,
    /// The game is written down in this file (`crate::journal`),
    pub journal: Option<PathBuf>,
    /// or played again from it.
    pub replay_journal: Option<PathBuf>,
    /// It is only a door to the server at this address (`crate::link`).
    pub door: Option<String>,
    /// It helps the server at this address with its world (`crate::cluster`).
    pub join: Option<String>,
    /// What was asked for that means nothing here.
    pub remarks: Vec<String>,
}

/// Reads the arguments that come after the program's name. They are read as vanilla's are: with one dash or
/// two, a value after a blank or a `=`, and as few letters as tell an option from the others.
pub fn read(args: &[String]) -> Result<Start, String> {
    let mut out = Start::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let Some(name) = arg.strip_prefix("--").or_else(|| arg.strip_prefix('-')).filter(|n| !n.is_empty()) else {
            match arg.as_str() {
                "nogui" => {}
                _ if arg.ends_with(".wasm") || arg.ends_with(".js") || crate::plugin::is_pack(arg.as_ref()) => out.plugins.push(arg.into()),
                _ if out.config.is_some() => return Err(format!("One file with settings is enough: what is {arg:?}?")),
                // (Or a slip of the pen would make a file of that name, and a new world.)
                _ if !arg.ends_with(".toml") && !std::path::Path::new(arg).is_file() => {
                    return Err(format!("There is no file {arg:?} with settings (one that is to be made has to end in .toml)"));
                }
                _ => out.config = Some(arg.into()),
            }
            continue;
        };
        match name {
            "check-plugins" => out.check_plugins = true,
            "measure" => out.measure = true,
            "join" => out.join = Some(args.next().ok_or("--join: which server?")?.clone()),
            "door" => out.door = Some(args.next().ok_or("--door: to which server?")?.clone()),
            "journal" | "replay-journal" => {
                let file = args.next().ok_or_else(|| format!("{arg}: which file?"))?.into();
                *(if name == "journal" { &mut out.journal } else { &mut out.replay_journal }) = Some(file);
            }
            _ => {
                let (name, mut value) = name.split_once('=').map_or((name, None), |(n, v)| (n, Some(v.to_string())));
                let (name, takes) = option(name).map_err(|others| match &others[..] {
                    [] => format!("Flint has no option {arg}"),
                    _ => format!("{arg} may be --{}", others.join(" or --")),
                })?;
                if takes && value.is_none() {
                    value = Some(args.next().ok_or_else(|| format!("--{name}: what follows is missing"))?.clone());
                }
                if !takes && value.is_some() {
                    return Err(format!("--{name} takes no value"));
                }
                take(&mut out, name, value.unwrap_or_default())?;
            }
        }
    }
    match out.plugins.first() {
        Some(p) if !out.check_plugins => Err(format!("{} is a plugin: it goes into the server's plugins folder", p.display())),
        _ => Ok(out),
    }
}

/// The option of this name, or the only one that begins like it. If there is none: those it might be.
fn option(name: &str) -> Result<(&'static str, bool), Vec<&'static str>> {
    if let Some(o) = VANILLA.iter().find(|o| o.0 == name) {
        return Ok(*o);
    }
    let like: Vec<_> = VANILLA.iter().filter(|o| o.0.starts_with(name)).collect();
    match like[..] {
        [one] => Ok(*one),
        _ => Err(like.iter().map(|o| o.0).collect()),
    }
}

fn take(out: &mut Start, name: &str, value: String) -> Result<(), String> {
    match name {
        "help" => out.help = true,
        "safeMode" => out.safe_mode = true,
        "initSettings" => out.init_settings = true,
        "demo" => out.demo = true,
        "bonusChest" => out.bonus_chest = true,
        "forceUpgrade" => out.force_upgrade = true,
        "eraseCache" => out.erase_cache = true,
        "recreateRegionFiles" => out.recreate_region_files = true,
        "universe" => out.universe = Some(value.into()),
        "world" => out.world = Some(value),
        "pidFile" => out.pid_file = Some(value.into()),
        // (Below 0: the one in the settings.)
        "port" => match value.parse::<i64>() {
            Ok(n) if n < 0 => out.port = None,
            Ok(n) if n <= 65535 => out.port = Some(n as u16),
            _ => return Err(format!("--port: {value:?} is no port (0 to 65535)")),
        },
        "jfrProfile" => out.remarks.push("--jfrProfile records what Java does, and there is no Java here. `/debug`, `/perf` and `plugins times` measure Flint".into()),
        // A window nobody has here, and a name nobody asks for.
        _ => {}
    }
    Ok(())
}

impl Start {
    /// The settings with what the command line says instead.
    pub fn settle(&self, cfg: &mut crate::config::Config) {
        if let Some(world) = &self.world {
            cfg.world = world.clone();
        }
        if let Some(universe) = &self.universe {
            cfg.world = universe.join(&cfg.world).to_string_lossy().into_owned();
        }
        if let Some(port) = self.port {
            let host = cfg.java.bind.rsplit_once(':').map_or("0.0.0.0", |b| b.0).to_string();
            cfg.java.bind = format!("{host}:{port}");
        }
    }

    /// Vanilla's `--pidFile`.
    pub fn write_pid(&self) -> Result<(), String> {
        match &self.pid_file {
            Some(f) => std::fs::write(f, std::process::id().to_string()).map_err(|e| format!("--pidFile: cannot write {}: {e}", f.display())),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(line: &str) -> Result<Start, String> {
        read(&line.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn vanillas_options() {
        assert_eq!(of("nogui --nogui -nogui").unwrap(), Start::default());
        let all = of("my.toml --port 25570 --world=old --universe worlds -bonusChest --demo --pidFile server.pid --serverId x").unwrap();
        let want = Start {
            config: Some("my.toml".into()),
            port: Some(25570),
            world: Some("old".into()),
            universe: Some("worlds".into()),
            bonus_chest: true,
            demo: true,
            pid_file: Some("server.pid".into()),
            ..Start::default()
        };
        assert_eq!(all, want);
        let mut cfg = crate::config::Config::default();
        all.settle(&mut cfg);
        assert_eq!((cfg.world.replace('\\', "/").as_str(), cfg.java.bind.as_str()), ("worlds/old", "0.0.0.0:25570"));
        cfg.java.bind = "[::1]:1".into();
        all.settle(&mut cfg);
        assert_eq!(cfg.java.bind, "[::1]:25570");
        // As few letters as it takes.
        assert!(of("--force --erase").is_ok_and(|s| s.force_upgrade && s.erase_cache));
        assert_eq!(of("--port -1").unwrap().port, None);
        assert_eq!(of("--jfrProfile").unwrap().remarks.len(), 1);
    }

    /// None of them makes a file with a strange name.
    #[test]
    fn what_it_does_not_know() {
        for (line, why) in [
            ("--p 3", "--p may be --port or --pidFile"),
            ("--prot 3", "Flint has no option --prot"),
            ("--port", "--port: what follows is missing"),
            ("--port x", "--port: \"x\" is no port (0 to 65535)"),
            ("--port 70000", "--port: \"70000\" is no port (0 to 65535)"),
            ("--demo=yes", "--demo takes no value"),
            ("nogiu", "There is no file \"nogiu\" with settings (one that is to be made has to end in .toml)"),
            ("shop.wasm", "shop.wasm is a plugin: it goes into the server's plugins folder"),
            ("a.toml b.toml", "One file with settings is enough: what is \"b.toml\"?"),
        ] {
            assert_eq!(of(line).unwrap_err(), why, "{line}");
        }
    }

    /// Every option of the table does something, or is told.
    #[test]
    fn all_are_told() {
        for (name, _) in VANILLA.iter().filter(|o| o.0 != "serverId" && o.0 != "jfrProfile" && o.0 != "help") {
            assert!(HELP.contains(&format!("  --{name} ")), "{name}");
        }
    }
}
