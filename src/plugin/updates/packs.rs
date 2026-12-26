//! Whether the server would start with the packs that were got. Land, enchantments and the like that it cannot read
//! keep it from starting, as they do in the game itself, and packs are made for one version of the game or a few.

use super::{Got, ZIP, addons, kind, kind_of};
use crate::plugin::Settings;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long that may take.
const PATIENCE: Duration = Duration::from_secs(120);

/// Why this Flint cannot do with these packs beside those that are there.
pub(super) fn would_start(s: &Settings, got: &[Got]) -> Result<(), String> {
    let new: Vec<PathBuf> = got.iter().filter(|g| kind_of(&g.at) == Some(ZIP)).map(|g| g.at.clone()).collect();
    if new.is_empty() {
        return Ok(());
    }
    let files = std::fs::read_dir(&s.folder).into_iter().flatten().flatten().filter(|f| f.path().is_file());
    let others = files.filter(|f| f.file_name().to_str().is_some_and(|n| kind(n) == Some(ZIP) && got.iter().all(|g| !is_of(&f.path(), &g.id))));
    let others: Vec<PathBuf> = others.map(|f| f.path()).collect();
    let Err(why) = look_over(new.iter().chain(&others)) else { return Ok(()) };
    // (What is wrong already is not to be laid at the door of the new ones.)
    if !others.is_empty() && look_over(others.iter()).is_err() && look_over(new.iter()).is_ok() {
        return Ok(());
    }
    Err(format!("{} was not installed, since this Flint cannot read what is in it. {why}", got[0].id))
}

fn is_of(file: &std::path::Path, id: &str) -> bool {
    addons::Pack::open(file).and_then(|pack| pack.id(file)).is_ok_and(|its| its == id)
}

/// Asks a Flint of its own for that (`--check-plugins`): what is in packs is put in place as they are read, and here
/// a game is going on.
fn look_over<'a>(files: impl Iterator<Item = &'a PathBuf>) -> Result<(), String> {
    // (Where that cannot be asked, nothing is wrong as far as we know: a live update may have taken this program's file
    // away, and a test is no Flint.)
    let Some(flint) = std::env::current_exe().ok().filter(|_| !cfg!(test)) else { return Ok(()) };
    let asked = Command::new(flint).arg("--check-plugins").args(files).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let Ok(mut asked) = asked.inspect_err(|e| log::debug!("cannot look at packs: {e}")) else { return Ok(()) };
    let begun = Instant::now();
    // (It says little, which waits until it is done.)
    let good = loop {
        match asked.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if begun.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = asked.kill();
                break true;
            }
        }
    };
    let said = asked.wait_with_output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    if good { Ok(()) } else { Err(why(&said)) }
}

/// What it said about the packs, in short.
fn why(said: &str) -> String {
    let lines = said.lines().filter(|l| l.starts_with("Data pack") || l.starts_with("  "));
    let short = |l: &str| l.trim().chars().filter(|c| !c.is_control() && *c != '§').take(200).collect::<String>();
    lines.take(3).map(short).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::why;

    #[test]
    fn it_says_why_in_short() {
        let said = "a.zip: a 1.0.0 (plugin API 0.143.0) runs\nData packs: the server would not start with these files:\n  a:one: §cbad\n  a:two: bad\n  a:three: bad\n";
        assert_eq!(why(said), "Data packs: the server would not start with these files: a:one: cbad a:two: bad");
    }
}
