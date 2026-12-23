//! The chat, linked with another service through a web socket: a chat bot, a panel, a second
//! server.
//!
//! `address` in `plugins/bridge/config.toml` says where it connects to, and the server's owner
//! has to allow that host for this plugin in flint.toml: `[plugins.network]`
//! `bridge = ["chat.example.org"]`. Then
//!
//! - what players say, who comes and goes and who dies (and by whose hand: `Player::killer`)
//!   goes out, a line of text each;
//! - every line that comes in is said in the chat;
//! - a line that breaks off is opened again after 5 seconds, then 10, 20 and so on up to five
//!   minutes (`on_socket`, `server::schedule`);
//! - `/bridge` tells operators how it is going, `/bridge off` and `/bridge on` close and open it.

use flint_plugin::prelude::*;
use flint_plugin::{color, config_text, http};

const CONFIG: &str = r#"# Where to connect to: wss://... (or ws://... without encryption). The server's owner must
# also allow the host for this plugin in flint.toml:
#   [plugins.network]
#   bridge = ["chat.example.org"]
address = ""
# Sent along as `Authorization: Bearer ...` if the service wants to know who calls.
token = ""
"#;

/// How long to wait before the first new try, and the longest wait, in ticks.
const FIRST: u32 = 5 * 20;
const LONGEST: u32 = 5 * 60 * 20;

struct Bridge {
    address: String,
    token: String,
    line: Option<WebSocket>,
    open: bool,
    /// How it ended the last time, for `/bridge`.
    ended: Option<String>,
    /// The wait before the next try, and the timer that ends it.
    wait: u32,
    again: Option<u32>,
}

fn setting(text: &str, key: &str) -> String {
    let line = text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == key);
    line.map_or(String::new(), |(_, v)| v.trim().trim_matches('"').to_string())
}

impl Bridge {
    fn connect(&mut self) {
        let headers = if self.token.is_empty() { vec![] } else { vec![("Authorization".to_string(), format!("Bearer {}", self.token))] };
        match WebSocket::open_with(&self.address, &headers) {
            Ok(line) => self.line = Some(line),
            Err(why) => {
                flint_plugin::warn!("cannot open the bridge: {why}");
                self.ended = Some(why);
            }
        }
    }

    fn say(&self, words: &str) {
        if let Some(line) = self.line.filter(|_| self.open)
            && let Err(why) = line.send(words)
        {
            flint_plugin::warn!("not sent over the bridge: {why}");
        }
    }

    fn standing(&self) -> String {
        match (&self.line, &self.ended) {
            _ if self.address.is_empty() => "The bridge leads nowhere: set `address` in its config.toml".into(),
            (Some(_), _) if self.open => format!("The bridge to {} is open", self.address),
            (Some(_), _) => format!("The bridge to {} is being built", self.address),
            (None, Some(why)) if self.again.is_some() => format!("The bridge broke off ({why}). Next try in {} seconds", self.wait / 20),
            (None, Some(why)) => format!("The bridge is closed ({why})"),
            (None, None) => "The bridge is closed".into(),
        }
    }
}

impl Plugin for Bridge {
    fn enable() -> Result<Self, String> {
        let config = config_text(CONFIG);
        let (address, token) = (setting(&config, "address"), setting(&config, "token"));
        Command::new("bridge").description("The line between the chat and the other side").usage("/bridge [on | off]").op_level(2).register()?;
        let mut bridge = Bridge { address, token, line: None, open: false, ended: None, wait: FIRST, again: None };
        if !bridge.address.is_empty() {
            if !http::allowed(&bridge.address) {
                flint_plugin::warn!(
                    "the server's owner has not allowed this plugin to reach {}: list its host in flint.toml, [plugins.network]",
                    bridge.address
                );
            }
            bridge.connect();
        }
        Ok(bridge)
    }

    fn on_socket(&mut self, socket: WebSocket, event: SocketEvent) -> Outcome {
        if self.line != Some(socket) {
            return Outcome::Allow; // one that was given up
        }
        match event {
            SocketEvent::Open => {
                self.open = true;
                self.wait = FIRST;
                let _ = socket.send(&format!("+ {} players are here", server::online_players().len()));
            }
            SocketEvent::Message(SocketMessage::Text(words)) => server::broadcast(&format!("{}[bridge]{} {words}", color::AQUA, color::RESET)),
            SocketEvent::Message(SocketMessage::Data(data)) => flint_plugin::info!("the other side sent {} bytes of data", data.len()),
            SocketEvent::Closed(end) => {
                let why = if end.reason.is_empty() { format!("code {}", end.code) } else { format!("{}, code {}", end.reason, end.code) };
                flint_plugin::info!("the bridge is closed: {why}");
                (self.line, self.open, self.ended) = (None, false, Some(why));
                self.again = Some(server::schedule(self.wait, 0));
            }
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, task: u32) -> Outcome {
        if self.again == Some(task) {
            self.again = None;
            self.wait = (self.wait * 2).min(LONGEST);
            self.connect();
        }
        Outcome::Allow
    }

    fn on_command(&mut self, _sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            [] => {}
            ["on"] if self.line.is_none() && !self.address.is_empty() => {
                (self.again, self.wait) = (None, FIRST);
                self.connect();
            }
            ["off"] => {
                if let Some(line) = self.line.take() {
                    line.close();
                }
                (self.again, self.open, self.ended) = (None, false, None);
            }
            ["on"] => {}
            _ => return Outcome::Cancel,
        }
        server::reply(&self.standing());
        Outcome::Allow
    }

    fn on_chat(&mut self, player: Player, message: String) -> ChatOutcome {
        self.say(&format!("<{}> {message}", player.name));
        ChatOutcome::Allow
    }

    fn on_join(&mut self, player: Player) -> Outcome {
        self.say(&format!("+ {} is here", player.name));
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.say(&format!("- {} left", player.name));
        Outcome::Allow
    }

    fn on_death(&mut self, player: Player, message: String) -> Outcome {
        let hand = player.killer().and_then(server::get_entity).map(|k| k.name.unwrap_or_else(|| k.kind.trim_start_matches("minecraft:").replace('_', " ")));
        self.say(&format!("x {message}{}", hand.map_or(String::new(), |k| format!(" (the work of {k})"))));
        Outcome::Allow
    }
}

flint_plugin::export!(Bridge);
