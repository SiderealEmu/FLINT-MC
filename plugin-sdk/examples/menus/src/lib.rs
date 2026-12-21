//! Things on a player's screen: forms to answer, a boss bar, a sidebar.
//!
//! The plugin says what it wants shown, never how. A form is a Bedrock form for one
//! player and a Java dialog for the next, and the answer comes back the same way from
//! both. Players install nothing.
//!
//! - `/kits` opens a menu of buttons and hands out the kit that was picked;
//! - `/leave-kit` asks a yes-or-no question;
//! - `/profile` opens a form with a text line, a switch, a choice and a slider, and
//!   remembers what was filled in;
//! - `/hud` shows a boss bar that fills up, a sidebar and (on Java) text around the
//!   player list; `/hud off` takes them away again.

use flint_plugin::prelude::*;
use flint_plugin::{color, storage};
use std::collections::HashMap;

const KITS: [(&str, &str, u8); 3] = [("Miner", "minecraft:iron_pickaxe", 1), ("Farmer", "minecraft:wheat_seeds", 16), ("Builder", "minecraft:oak_planks", 32)];
const COLOURS: [&str; 3] = ["Red", "Green", "Blue"];

/// What a form a player has open was about.
enum Asked {
    Kit,
    LeaveKit,
    Profile,
}

#[derive(Default)]
struct Menus {
    /// The forms that are open, by the number `show_form` gave them.
    asked: HashMap<u32, Asked>,
    /// Who has the HUD on, and how full their bar is (in tenths).
    hud: HashMap<i32, u32>,
    ticker: Option<u32>,
}

impl Menus {
    fn ask(&mut self, p: &Player, form: Form, about: Asked) {
        match p.show_form(&form) {
            Ok(number) => {
                self.asked.insert(number, about);
            }
            Err(e) => p.send_message(&format!("{}{e}", color::RED)),
        }
    }

    fn draw_hud(p: &Player, tenths: u32) {
        let bar = BossBar::new(&format!("{}Charging: {}0%", color::AQUA, tenths), tenths as f32 / 10.0).color(BarColor::Blue).style(BarStyle::Notched10);
        p.set_boss_bar("charge", &bar);
        p.set_sidebar(
            &format!("{}{}Flint", color::GOLD, color::BOLD),
            &[&format!("Player: {}{}", color::GREEN, p.name), &format!("Charge: {tenths}0%"), "", "play.example.org"],
        );
    }
}

impl Plugin for Menus {
    fn enable() -> Result<Self, String> {
        Command::new("kits").description("Pick a starter kit from a menu").usage("/kits").register()?;
        Command::new("leave-kit").description("Give your kit back").usage("/leave-kit").register()?;
        Command::new("profile").description("Fill in your profile").usage("/profile").register()?;
        Command::new("hud").description("Show or hide the example HUD").usage("/hud [off]").register()?;
        Ok(Menus::default())
    }

    fn on_command(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players can do that");
            return Outcome::Allow;
        };
        match command.as_str() {
            "kits" => {
                let mut form = Form::menu("Starter kits", "Pick the kit you want.");
                for (name, ..) in KITS {
                    form = form.button(name);
                }
                self.ask(&p, form, Asked::Kit);
            }
            "leave-kit" => {
                self.ask(&p, Form::confirm("Leave your kit?", "Your kit's items are taken away.", "Yes, take them", "No, keep them"), Asked::LeaveKit)
            }
            "profile" => {
                let name = storage::get(&format!("nick/{}", p.uuid)).unwrap_or_default();
                let form = Form::input("Your profile")
                    .label("Tell the others who you are.")
                    .text("Nickname", "Steve", &name)
                    .toggle("Show my nickname", true)
                    .dropdown("Favourite colour", &COLOURS, 1)
                    .slider("Level", 1.0, 10.0, 1.0, 3.0)
                    .submit("Save");
                self.ask(&p, form, Asked::Profile);
            }
            "hud" if args.first().is_some_and(|a| a == "off") => {
                self.hud.remove(&p.id);
                p.remove_boss_bar("charge");
                p.clear_sidebar();
                p.set_tab_list("", "");
                server::reply("HUD off");
            }
            "hud" => {
                self.hud.insert(p.id, 0);
                Self::draw_hud(&p, 0);
                p.set_tab_list(&format!("{}Flint example server", color::GOLD), &format!("{}/hud off hides this", color::GRAY));
                if self.ticker.is_none() {
                    self.ticker = Some(server::schedule(20, 20));
                }
                server::reply("HUD on");
            }
            _ => return Outcome::Unhandled,
        }
        Outcome::Allow
    }

    fn on_form_response(&mut self, player: Player, form: u32, response: FormResponse) -> Outcome {
        let Some(about) = self.asked.remove(&form) else { return Outcome::Allow };
        match (about, response) {
            (Asked::Kit, FormResponse::Button(n)) => {
                let (name, item, count) = KITS[n as usize % KITS.len()];
                match player.give(item, count) {
                    Ok(()) => player.send_message(&format!("{}You picked the {name} kit", color::GREEN)),
                    Err(e) => player.send_message(&format!("{}{e}", color::RED)),
                }
            }
            (Asked::LeaveKit, FormResponse::Confirmed(yes)) => {
                if yes {
                    let taken: u32 = KITS.iter().map(|(_, item, _)| server::take_item(player.id, item, u32::MAX)).sum();
                    player.send_message(&format!("Took {taken} kit items back"));
                } else {
                    player.send_message("You keep your kit");
                }
            }
            (Asked::Profile, FormResponse::Values(values)) => {
                if let [_, FormValue::Text(nick), FormValue::Toggle(shown), FormValue::Choice(colour), FormValue::Number(level)] = values.as_slice() {
                    let _ = storage::set(&format!("nick/{}", player.uuid), nick);
                    let colour = COLOURS[*colour as usize % COLOURS.len()];
                    player.send_message(&format!("Saved: {nick}, {}, {colour}, level {level}", if *shown { "shown" } else { "hidden" }));
                }
            }
            (_, FormResponse::Closed) => player.send_message(&format!("{}Never mind then", color::GRAY)),
            _ => {}
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, task: u32) -> Outcome {
        if self.ticker != Some(task) {
            return Outcome::Allow;
        }
        // The bar fills by a tenth every second and starts over; players who left are forgotten.
        self.hud.retain(|id, tenths| match server::get_player(*id) {
            Some(p) => {
                *tenths = (*tenths + 1) % 11;
                Self::draw_hud(&p, *tenths);
                true
            }
            None => false,
        });
        if self.hud.is_empty() {
            server::cancel_task(task);
            self.ticker = None;
        }
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.hud.remove(&player.id);
        Outcome::Allow
    }
}

flint_plugin::export!(Menus);
