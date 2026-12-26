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

/// The list of names the command completes.
const SERVERS: &str = "servers";

struct Place {
    name: String,
    java: (String, u16),
    bedrock: (String, u16),
}

struct Hub {
    places: Vec<Place>,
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

/// Ask somebody where to, and send them there.
async fn choose(p: Player) -> Result<(), String> {
    let names = tasks::with(|me: &mut Hub| me.places.iter().map(|place| place.name.clone()).collect::<Vec<_>>());
    let mut menu = names.iter().fold(Form::menu("Where to?", ""), |menu, name| menu.button(name));
    if names.len() == 1 {
        // (Closing a menu with a single button counts as that button.)
        menu = menu.button("Stay here");
    }
    if let FormResponse::Button(n) = tasks::ask(&p, &menu).await?
        && let Some(name) = names.get(n as usize)
    {
        // (By its name: the settings may have changed while they thought about it.)
        tasks::with(|me: &mut Hub| me.places.iter().find(|place| place.name == *name).map(|place| place.send(&p)));
    }
    Ok(())
}

impl Hub {
    /// `/server`, `/server <name>` and `/server <name> <who>`.
    fn go(&mut self, call: &Call) -> Result<(), String> {
        if self.places.is_empty() {
            return Err("There are no other servers yet: /plugins settings hub adds them".into());
        }
        let Some(name) = call.text("name") else {
            match call.sender.player() {
                Some(p) => _ = tasks::start(choose(p.clone())),
                None => server::reply(&self.places.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")),
            }
            return Ok(());
        };
        let place = self.places.iter().find(|p| p.name == name.to_lowercase()).ok_or_else(|| format!("There is no server called {name}"))?;
        if !call.has("who") {
            place.send(call.sender.player().ok_or("Say who is to go there")?);
        } else if call.sender.player().is_some_and(|p| !p.has_permission("hub.send")) {
            return Err("You may only go there yourself".into());
        } else {
            let sent = call.players("who").iter().filter(|p| place.send(p)).count();
            server::reply(&format!("{sent} on the way to {}", place.name));
        }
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
        server.form([]).form([part::name("name", SERVERS)]).form([part::name("name", SERVERS), part::players("who")]).run(Hub::go)?;
        let hub = Hub { places: places() };
        hub.tell_menu();
        Ok(hub)
    }

    fn on_settings_change(&mut self, _settings: Vec<String>) -> Outcome {
        self.places = places();
        self.tell_menu();
        Outcome::Allow
    }

    fn on_menu_entry(&mut self, player: Player, _entry: String) -> Outcome {
        tasks::start(choose(player));
        Outcome::Allow
    }
}

flint_plugin::export!(Hub);
