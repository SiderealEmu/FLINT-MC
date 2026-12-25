//! Several servers that players go between without leaving the game.
//!
//! - `/server` shows a menu of them, and `/server <name>` goes to one at once. "Other servers" in
//!   the server's menu (`/menu`) shows them too.
//! - `/server <name> <who>` sends others there, for operators or whom the owner gives `hub.send`.
//!
//! The setting `servers` says which there are (`/plugins settings hub`): of each its name, the address
//! where Java players find it and, if that is another, the one for Bedrock players. The servers
//! they come to have to let them in: `accepts_transfers = true` in Flint's `flint.toml`.

use flint_plugin::prelude::*;
use std::collections::HashMap;

/// The list of names the command completes.
const SERVERS: &str = "servers";

struct Place {
    name: String,
    java: (String, u16),
    bedrock: (String, u16),
}

struct Hub {
    places: Vec<Place>,
    /// The menus that are open, by the numbers `show_form` gave them.
    menus: HashMap<u32, i32>,
}

/// `play.example.org:25570` as its two halves.
fn address(text: &str, port: u16) -> Option<(String, u16)> {
    let (host, port) = match text.trim().rsplit_once(':') {
        // (An address with several colons is one of IPv6, in brackets if a port follows.)
        Some((host, p)) if !host.contains(':') || host.ends_with(']') => (host, p.parse().ok()?),
        _ => (text.trim(), port),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    (!host.is_empty()).then(|| (host.to_string(), port))
}

/// A server as the owner writes it.
fn place(name: &str, value: &str) -> Option<Place> {
    let (java, bedrock) = value.split_once(',').unwrap_or((value, value));
    // (The one address is for both, but a port in it is Java's.)
    let bedrock = if value.contains(',') { address(bedrock, 19132)? } else { (address(java, 0)?.0, 19132) };
    Some(Place { name: name.trim().to_lowercase(), java: address(java, 25565)?, bedrock })
}

impl Place {
    fn send(&self, p: &Player) -> bool {
        let (host, port) = if p.edition == Edition::Java { &self.java } else { &self.bedrock };
        p.transfer(host, *port)
    }
}

/// The servers of the settings. What is no address is left out, and the owner hears of it.
fn places() -> Vec<Place> {
    let servers = settings::words("servers");
    let read = servers.iter().filter_map(|(name, value)| {
        let place = place(name, value);
        if place.is_none() {
            flint_plugin::warn!("{name} is left out: {value:?} is no address");
        }
        place
    });
    let places: Vec<Place> = read.collect();
    if let Err(why) = server::set_command_names(SERVERS, &places.iter().map(|p| p.name.clone()).collect::<Vec<_>>()) {
        flint_plugin::warn!("the command does not complete their names: {why}");
    }
    places
}

impl Hub {
    fn choose(&mut self, p: &Player) -> Result<(), String> {
        let mut menu = self.places.iter().fold(Form::menu("Where to?", ""), |menu, place| menu.button(&place.name));
        if self.places.len() == 1 {
            // (Closing a menu with a single button counts as that button.)
            menu = menu.button("Stay here");
        }
        self.menus.insert(p.show_form(&menu)?, p.id);
        Ok(())
    }

    /// Have the way to the other servers in the server's menu, as long as there are any.
    fn tell_menu(&self) {
        if self.places.is_empty() {
            server::remove_menu_entry("servers");
            return;
        }
        let entry = MenuEntry::new("servers", "Other servers").about("Go to another server of the network").with_item("minecraft:ender_pearl");
        if let Err(why) = server::set_menu_entry(&entry) {
            flint_plugin::warn!("the server's menu does not have the other servers: {why}");
        }
    }
}

impl Plugin for Hub {
    fn info(info: PluginInfo) -> PluginInfo {
        info.settings([Setting::words(
            "servers",
            &[],
            "The servers of the network, each with its address: survival = \"survival.example.org\". Without a port that is 25565 for Java and 19132 for Bedrock. If the two have addresses of their own: creative = \"play.example.org:25570, play.example.org:19140\".",
        )])
    }

    fn enable() -> Result<Self, String> {
        permission::declare("hub.send", "Send others to another server", 2)?;
        let server = Command::new("server").description("Go to another server");
        server.form([]).form([part::name("name", SERVERS)]).form([part::name("name", SERVERS), part::players("who")]).register()?;
        let hub = Hub { places: places(), menus: HashMap::new() };
        hub.tell_menu();
        Ok(hub)
    }

    fn on_settings_change(&mut self, _settings: Vec<String>) -> Outcome {
        self.places = places();
        self.menus.clear();
        self.tell_menu();
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        let given = Command::given();
        if self.places.is_empty() {
            server::refuse("There are no other servers yet: /plugins settings hub adds them");
            return Outcome::Allow;
        }
        let Some(name) = given.text("name") else {
            match sender.player().map(|p| self.choose(p)) {
                Some(Ok(())) => {}
                Some(Err(why)) => server::refuse(&why),
                None => server::reply(&self.places.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")),
            }
            return Outcome::Allow;
        };
        let Some(place) = self.places.iter().find(|p| p.name == name.to_lowercase()) else {
            server::refuse(&format!("There is no server called {name}"));
            return Outcome::Allow;
        };
        if !given.has("who") {
            match sender.player() {
                Some(p) => _ = place.send(p),
                None => server::refuse("Say who is to go there"),
            }
        } else if sender.player().is_some_and(|p| !p.has_permission("hub.send")) {
            server::refuse("You may only go there yourself");
        } else {
            let sent = given.players("who").iter().filter(|p| place.send(p)).count();
            server::reply(&format!("{sent} on the way to {}", place.name));
        }
        Outcome::Allow
    }

    fn on_menu_entry(&mut self, player: Player, _entry: String) -> Outcome {
        if let Err(why) = self.choose(&player) {
            player.send_message(&why);
        }
        Outcome::Allow
    }

    fn on_form_response(&mut self, player: Player, form: u32, response: FormResponse) -> Outcome {
        if self.menus.remove(&form).is_some()
            && let FormResponse::Button(n) = response
            && let Some(place) = self.places.get(n as usize)
        {
            place.send(&player);
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Hub);
