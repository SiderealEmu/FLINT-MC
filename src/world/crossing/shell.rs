//! `flint --import`, and a world of Bedrock's that lies where the server's world should be.

use super::{HALF, beside, is_bedrock, take, workshop};
use crate::game::links::Links;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
pub struct Wanted {
    from: PathBuf,
    /// The new world's folder, if not the one the settings name.
    to: Option<PathBuf>,
    owner: Option<String>,
}

/// What the command line asks for, if it has to do with this; its words are taken out.
pub fn take_args(args: &mut Vec<String>) -> Option<Result<Wanted, String>> {
    let at = args.iter().position(|a| a == "--import")?;
    args.remove(at);
    let next = |at: usize, args: &mut Vec<String>| (args.len() > at && !args[at].starts_with("--")).then(|| args.remove(at));
    let from = next(at, args);
    let mut option = |name: &str, what: &str| match args.iter().position(|a| a == name) {
        Some(at) => {
            args.remove(at);
            next(at, args).map(Some).ok_or_else(|| format!("{name} <{what}>: which one?"))
        }
        None => Ok(None),
    };
    let (to, owner) = (option("--to", "folder"), option("--owner", "name"));
    Some((|| {
        let from = from.ok_or("--import <world>: which one? A Bedrock world's folder, or a .mcworld file")?;
        Ok(Wanted { from: from.into(), to: to?.map(PathBuf::from), owner: owner? })
    })())
}

pub fn run(w: Wanted, world: &Path) -> Result<String, String> {
    let to = w.to.as_deref().unwrap_or(world);
    let mut said = take(&w.from, to, w.owner.as_deref()).map_err(|e| e.to_string())?.lines();
    said.push(format!("The world is in {}. {} is as it was.", to.display(), w.from.display()));
    if w.to.is_some() {
        said.push(format!("(The server's own world is {}: name the new one in flint.toml to play it.)", world.display()));
    }
    Ok(said.join("\n"))
}

/// `--export-bedrock <where> [--owner name]`: the server's world as a Bedrock world.
#[derive(Debug, PartialEq)]
pub struct Export {
    pub to: PathBuf,
    pub owner: Option<String>,
}

pub fn take_export_args(args: &mut Vec<String>) -> Option<Result<Export, String>> {
    let at = args.iter().position(|a| a == "--export-bedrock")?;
    args.remove(at);
    let next = |at: usize, args: &mut Vec<String>| (args.len() > at && !args[at].starts_with("--")).then(|| args.remove(at));
    let to = next(at, args);
    let owner = args.iter().position(|a| a == "--owner").map(|at| {
        args.remove(at);
        next(at, args).ok_or("--owner <name>: which one?")
    });
    Some((|| {
        let to = to.ok_or("--export-bedrock <where>: to which place? A folder, or a file that ends in .mcworld")?;
        Ok(Export { to: to.into(), owner: owner.transpose()? })
    })())
}

pub fn export(w: Export, world: &Path) -> Result<String, String> {
    let links = Links::default();
    links.load(&crate::game::sim::admin_dir(world), true);
    let mut said = super::export::give(world, &w.to, w.owner.as_deref(), &links).map_err(|e| e.to_string())?.lines();
    said.push(format!("The Bedrock world is in {}. {} is as it was.", w.to.display(), world.display()));
    Ok(said.join("\n"))
}

/// If the server's world is one of Bedrock's, it gets another name, and what is made out of it takes its place.
pub fn at_start(world: &Path) -> io::Result<()> {
    let (kept, half) = (beside(world, "_bedrock"), beside(world, "_half"));
    if !is_bedrock(world) {
        // (Stopped between the two names.)
        if world.exists() || !is_bedrock(&kept) || !half.join(HALF).is_file() {
            return Ok(());
        }
    } else {
        if kept.exists() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} is a Bedrock world. Flint makes a world of Java's form out of it and keeps it as {}, which is there already: move that elsewhere first", world.display(), kept.display())));
        }
        log::info!("{} is a Bedrock world. It is kept as it is under the name {}, and Flint makes a new one out of it", world.display(), kept.display());
        workshop(&half)?;
        std::fs::rename(world, &kept)?;
    }
    match take(&kept, world, None) {
        Ok(news) => {
            news.lines().iter().for_each(|l| log::info!("{l}"));
            Ok(())
        }
        Err(e) => {
            // It is where it was.
            if !world.exists() {
                std::fs::rename(&kept, world)?;
            }
            Err(e)
        }
    }
}
