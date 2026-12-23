//! A plugin that misbehaves on purpose. Flint's tests load it next to well-behaved
//! plugins and check that the sandbox holds: each command below breaks a rule, the server
//! stops or refuses it, and everything else keeps running.
//!
//! - `/order`: has the server run a command that may take long (this one is allowed).
//! - `/orders`: has it run such commands forever (the call is stopped and the plugin disabled).
//! - `/spin`: loops forever (the call is stopped and the plugin disabled).
//! - `/hog`: asks for 1 GiB of memory (more than the plugin's memory cap).
//! - `/crash`: panics.
//! - `/nap`: sleeps for 10 seconds (plugins never stall the game: sleeping returns at once).
//! - `/escape`: tries to read files outside its data folder and to open a network
//!   connection, and replies with what it got.
//! - `/files`: writes a file in its data folder and reads it back.
//! - `/badcmd`: tries to register commands with invalid names.
//!
//! Asked `back` by another plugin, it asks that one something in turn; asked `slow <ms>`, it takes
//! that long for its answer, `spin` never ends, and `crash` panics.

use flint_plugin::prelude::*;
use std::io::Read;

struct Misbehave;

impl Plugin for Misbehave {
    fn enable() -> Result<Self, String> {
        for name in ["spin", "hog", "crash", "nap", "escape", "files", "badcmd", "order", "orders"] {
            Command::new(name).register()?;
        }
        Ok(Misbehave)
    }

    fn on_command(&mut self, _sender: CommandSender, command: String, _args: Vec<String>) -> Outcome {
        match command.as_str() {
            "spin" => {
                let mut n = 0u64;
                loop {
                    n = std::hint::black_box(n.wrapping_add(1));
                }
            }
            "hog" => {
                let v = vec![1u8; 1 << 30];
                server::reply(&format!("got {} bytes", std::hint::black_box(&v).len()));
            }
            "crash" => panic!("on purpose"),
            "order" => {
                server::run_command("locate structure rare");
                server::reply("found");
            }
            "orders" => loop {
                server::run_command("locate structure rare");
            },
            "nap" => {
                let t = std::time::Instant::now();
                std::thread::sleep(std::time::Duration::from_secs(10));
                server::reply(&format!("napped {} ms", t.elapsed().as_millis()));
            }
            "escape" => {
                let mut got = Vec::new();
                for path in ["/etc/passwd", "../../etc/passwd", "/../misbehave.wasm", "../misbehave.wasm"] {
                    let mut s = String::new();
                    match std::fs::File::open(path).and_then(|mut f| f.read_to_string(&mut s)) {
                        Ok(_) => got.push(format!("read {path}")),
                        Err(_) => got.push(format!("no {path}")),
                    }
                }
                match std::net::TcpStream::connect("127.0.0.1:25565") {
                    Ok(_) => got.push("connected".into()),
                    Err(_) => got.push("no network".into()),
                }
                server::reply(&got.join(", "));
            }
            "files" => {
                let ok = std::fs::write("/note.txt", "kept").is_ok() && std::fs::read_to_string("note.txt").is_ok_and(|s| s == "kept");
                server::reply(if ok { "files ok" } else { "files failed" });
            }
            "badcmd" => {
                let mut bad: Vec<String> =
                    ["", "has space", "plugins", "perm", "x/y"].iter().filter(|n| Command::new(n).register().is_ok()).map(|n| format!("{n:?}")).collect();
                // Permission nodes are a plugin's own: other names, wildcards and odd characters are refused.
                let nodes = ["minecraft.command.op", "showcase.setblock", "misbehave.*", "misbehave", "misbehave.Big", "misbehave..x", ""];
                bad.extend(nodes.iter().filter(|n| permission::declare(n, "", 0).is_ok()).map(|n| format!("node {n:?}")));
                bad.extend(nodes.iter().filter(|n| Command::new("perm-test").permission(n).register().is_ok()).map(|n| format!("command node {n:?}")));
                server::reply(&if bad.is_empty() { "all refused".to_string() } else { format!("accepted {}", bad.join(" ")) });
            }
            _ => return Outcome::Cancel,
        }
        Outcome::Allow
    }

    fn on_ask(&mut self, from: String, question: String, details: String) -> Reply {
        match question.as_str() {
            "back" => Reply::Answer(format!("{:?}", server::ask(&from, "joins", ""))),
            "slow" => {
                let (began, ms) = (std::time::Instant::now(), details.parse().unwrap_or(0));
                while began.elapsed().as_millis() < ms {}
                Reply::Answer("at last".into())
            }
            "spin" => loop {
                std::hint::black_box(&from);
            },
            "crash" => panic!("on purpose"),
            _ => Reply::Pass,
        }
    }
}

flint_plugin::export!(Misbehave);
