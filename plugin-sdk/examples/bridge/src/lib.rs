//! The chat, linked with another service through a web socket: a chat bot, a panel, a second
//! server.
//!
//! The setting `address` says where it connects to (`/plugins settings bridge`), and the server's
//! owner has to allow that host for this plugin in flint.toml: `[plugins.network]`
//! `bridge = ["chat.example.org"]`. Then
//!
//! - what players say, who comes and goes and who dies (and by whose hand: `Player::killer`)
//!   goes out, a line of text each;
//! - every line that comes in is said in the chat;
//! - a line that breaks off is opened again after 5 seconds, then 10, 20 and so on up to five
//!   minutes (`on_socket`, `server::schedule`);
//! - a new address counts at once (`on_settings_change`);
//! - `/bridge` tells operators how it is going, `/bridge off` and `/bridge on` close and open it.

use flint_plugin::prelude::*;
use flint_plugin::{color, http};

/// How long to wait before the first new try, and the longest wait, in ticks.
const FIRST: u32 = 5 * 20;
const LONGEST: u32 = 5 * 60 * 20;

struct Bridge {
    line: Option<WebSocket>,
    open: bool,
    /// How it ended the last time, for `/bridge`.
    ended: Option<String>,
    /// The wait before the next try, and the timer that ends it.
    wait: u32,
    again: Option<u32>,
}

impl Bridge {
    fn connect(&mut self) {
        let (address, token) = (settings::text("address"), settings::text("token"));
        if address.is_empty() {
            return;
        }
        if !http::allowed(&address) {
            flint_plugin::warn!("the server's owner has not allowed this plugin to reach {address}: list its host in flint.toml, [plugins.network]");
        }
        let headers = if token.is_empty() { vec![] } else { vec![("Authorization".to_string(), format!("Bearer {token}"))] };
        match WebSocket::open_with(&address, &headers) {
            Ok(line) => self.line = Some(line),
            Err(why) => {
                flint_plugin::warn!("cannot open the bridge: {why}");
                self.ended = Some(why);
            }
        }
    }

    fn close(&mut self) {
        if let Some(line) = self.line.take() {
            line.close();
        }
        (self.again, self.open, self.ended, self.wait) = (None, false, None, FIRST);
    }

    fn say(&self, words: &str) {
        if let Some(line) = self.line.filter(|_| self.open)
            && let Err(why) = line.send(words)
        {
            flint_plugin::warn!("not sent over the bridge: {why}");
        }
    }

    fn standing(&self) -> String {
        let address = settings::text("address");
        match (&self.line, &self.ended) {
            _ if address.is_empty() => "The bridge leads nowhere: say where to with /plugins settings bridge".into(),
            (Some(_), _) if self.open => format!("The bridge to {address} is open"),
            (Some(_), _) => format!("The bridge to {address} is being built"),
            (None, Some(why)) if self.again.is_some() => format!("The bridge broke off ({why}). Next try in {} seconds", self.wait / 20),
            (None, Some(why)) => format!("The bridge is closed ({why})"),
            (None, None) => "The bridge is closed".into(),
        }
    }
}

impl Plugin for Bridge {
    fn info(info: PluginInfo) -> PluginInfo {
        info.settings([
            Setting::text(
                "address",
                "",
                "Where to connect to: wss://... (or ws://... without encryption). The host has to be allowed for this plugin in flint.toml, too: [plugins.network], bridge = [\"chat.example.org\"].",
            ),
            Setting::secret("token", "Sent along as \"Authorization: Bearer ...\" if the service wants to know who calls."),
        ])
    }

    fn enable() -> Result<Self, String> {
        Command::new("bridge").description("The line between the chat and the other side").usage("/bridge [on | off]").op_level(2).register()?;
        let mut bridge = Bridge { line: None, open: false, ended: None, wait: FIRST, again: None };
        bridge.connect();
        Ok(bridge)
    }

    fn on_settings_change(&mut self, _settings: Vec<String>) -> Outcome {
        self.close();
        self.connect();
        Outcome::Allow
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
            ["on"] if self.line.is_none() => {
                (self.again, self.wait) = (None, FIRST);
                self.connect();
            }
            ["off"] => self.close(),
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
        // (Who stays while Flint moves on to a newer version of itself neither comes nor goes.)
        if !player.carried_over() {
            self.say(&format!("+ {} is here", player.name));
        }
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        if !player.carried_over() {
            self.say(&format!("- {} left", player.name));
        }
        Outcome::Allow
    }

    fn on_death(&mut self, player: Player, message: String) -> Outcome {
        let hand = player.killer().and_then(server::get_entity).map(|k| k.name.unwrap_or_else(|| k.kind.trim_start_matches("minecraft:").replace('_', " ")));
        self.say(&format!("x {message}{}", hand.map_or(String::new(), |k| format!(" (the work of {k})"))));
        Outcome::Allow
    }
}

flint_plugin::export!(Bridge);
