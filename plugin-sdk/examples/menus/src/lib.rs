//! Things on a player's screen: forms to answer, a boss bar, a sidebar, toasts, a book.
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
//!   player list; `/hud off` takes them away again;
//! - `/shop` opens an item menu, a chest-like screen whose items are buttons: a click
//!   takes one, a shift-click takes sixteen, and a clock counts the clicks. `/shop 6`
//!   opens it six rows high.
//! - `/backpack` opens 27 slots of a player's own to put things into: they are there again the
//!   next time, whatever happens to the player;
//! - `/gild` opens a workbench: a sword on the left, gold ingots in the middle, and the gilded
//!   sword to take on the right (it costs four ingots). Its screen is a picture of the plugin's
//!   own, `assets/bench.png`;
//! - `/market` opens a stall with an awning that reaches out of the screen (`assets/stall.png`) and
//!   two shelves to look through: another picture frames the one that is shown;
//! - `/donate` opens a box: what is in it when it closes goes to the donations, and
//!   `/donations` shows them to anyone who wants to take something;
//! - `/toast` slides a notice in at the top of the screen (`/toast minecraft:cake`
//!   pictures another item beside it);
//! - `/rules` opens a book of three pages to read. Nobody is given a book.

use flint_plugin::prelude::*;
use flint_plugin::{color, storage};
use std::collections::{HashMap, HashSet};

const KITS: [(&str, &str, u8); 3] = [("Miner", "minecraft:iron_pickaxe", 1), ("Farmer", "minecraft:wheat_seeds", 16), ("Builder", "minecraft:oak_planks", 32)];
const COLOURS: [&str; 3] = ["Red", "Green", "Blue"];
/// The shop's goods: the menu slot, the item and what the shop calls it.
const GOODS: [(u32, &str, &str); 2] = [(11, "minecraft:bread", "bread"), (13, "minecraft:torch", "torches")];
const CLICKS_SLOT: u32 = 15;
/// The stall's shelves: the slot of its button, what it is called and what lies on it.
const SHELVES: [(u32, &str, &[&str]); 2] = [
    (3, "Food", &["minecraft:bread", "minecraft:apple", "minecraft:cooked_beef", "minecraft:pumpkin_pie", "minecraft:cookie"]),
    (5, "Light", &["minecraft:torch", "minecraft:lantern", "minecraft:candle", "minecraft:campfire"]),
];
/// The row its goods lie in.
const GOODS_ROW: std::ops::Range<u32> = 9..18;
/// The slots of the gilding bench: a sword, gold ingots, what comes out.
const SWORD: u32 = 11;
const GOLD: u32 = 13;
const GILDED: u32 = 15;
const GILDING_COSTS: u8 = 4;
/// The stash that keeps the donations.
const DONATIONS: &str = "donations";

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
    /// The shops that are open, by the number `show_menu` gave them: the clicks each
    /// has seen and the slot of its close button.
    shops: HashMap<u32, (u32, u32)>,
    /// The gilding benches that are open, by the same number.
    benches: HashSet<u32>,
    /// The market stalls that are open, and the shelf each shows.
    stalls: HashMap<u32, usize>,
    /// The donation boxes that are open.
    donating: HashSet<u32>,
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

    fn clicks_item(clicks: u32) -> ItemStack {
        ItemStack::new("minecraft:clock", 1).named(&format!("{}Clicks: {clicks}", color::AQUA))
    }

    /// What the bench makes of what lies on it.
    fn gild(p: &Player) -> Option<ItemStack> {
        let sword = p.menu_item(SWORD)?;
        let paid = p.menu_item(GOLD).is_some_and(|g| g.count >= GILDING_COSTS);
        let name = sword.id.split(':').next_back().unwrap_or_default().replace('_', " ");
        paid.then(|| sword.named(&format!("{}Gilded {name}", color::GOLD)))
    }

    /// The stall's title and the pictures behind its slots, while it shows a shelf.
    fn stall(shelf: usize) -> (String, [&'static str; 2]) {
        (format!("Market: {}", SHELVES[shelf].1), ["menus:stall", ["menus:first_shelf", "menus:second_shelf"][shelf]])
    }

    fn on_shelf(shelf: usize, slot: u32) -> Option<&'static str> {
        SHELVES[shelf].2.get(slot.checked_sub(GOODS_ROW.start)? as usize).copied()
    }

    /// Show a menu; its number if that went well.
    fn show(p: &Player, menu: ItemMenu) -> Option<u32> {
        p.show_menu(&menu).inspect_err(|e| p.send_message(&format!("{}{e}", color::RED))).ok()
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
    fn content() -> Content {
        // The bench is as large as a menu of three rows. The stall is wider on both sides and
        // taller, for its awning.
        let chosen = |name: &str, shelf: usize| {
            let (column, row) = (SHELVES[shelf].0 as i32 % 9, SHELVES[shelf].0 as i32 / 9);
            MenuPicture::new(name, include_bytes!("../assets/chosen.png")).at(5 + column * 18, 15 + row * 18).layer(1)
        };
        Content::new()
            .menu_picture(MenuPicture::new("bench", include_bytes!("../assets/bench.png")))
            .menu_picture(MenuPicture::new("stall", include_bytes!("../assets/stall.png")).at(-4, -28))
            .menu_picture(chosen("first_shelf", 0))
            .menu_picture(chosen("second_shelf", 1))
    }

    fn enable() -> Result<Self, String> {
        Command::new("kits").description("Pick a starter kit from a menu").usage("/kits").register()?;
        Command::new("leave-kit").description("Give your kit back").usage("/leave-kit").register()?;
        Command::new("profile").description("Fill in your profile").usage("/profile").register()?;
        Command::new("hud").description("Show or hide the example HUD").usage("/hud [off]").register()?;
        Command::new("shop").description("Open the example shop").usage("/shop [rows]").register()?;
        Command::new("backpack").description("Open your backpack").usage("/backpack").register()?;
        Command::new("gild").description("Open the gilding bench").usage("/gild").register()?;
        Command::new("market").description("Look through the market's shelves").usage("/market").register()?;
        Command::new("donate").description("Give something to everybody").usage("/donate").register()?;
        Command::new("donations").description("See what was donated").usage("/donations").register()?;
        Command::new("toast").description("Show yourself a toast").usage("/toast [item]").register()?;
        Command::new("rules").description("Read the server rules").usage("/rules").register()?;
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
                for (name, item, _) in KITS {
                    form = form.button(name).with_item(item);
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
            "shop" => {
                let rows: u8 = args.first().and_then(|a| a.parse().ok()).unwrap_or(3);
                let close = (rows as u32 * 9).saturating_sub(1);
                let mut menu = ItemMenu::new(&format!("{}Shop", color::DARK_GRAY), rows);
                for (slot, item, name) in GOODS {
                    let good =
                        ItemStack::new(item, 1).named(&format!("{}Free {name}", color::YELLOW)).lore("§7Click: take one").lore("§7Shift-click: take sixteen");
                    menu = menu.item(slot, good);
                }
                let menu = menu
                    .item(CLICKS_SLOT, Self::clicks_item(0))
                    .item(close, ItemStack::new("minecraft:barrier", 1).named(&format!("{}Close", color::RED)))
                    .fill(ItemStack::new("minecraft:gray_stained_glass_pane", 1).named(" "));
                match p.show_menu(&menu) {
                    Ok(number) => {
                        self.shops.insert(number, (0, close));
                    }
                    Err(e) => p.send_message(&format!("{}{e}", color::RED)),
                }
            }
            "backpack" => {
                Self::show(&p, ItemMenu::new("Backpack", 3).open(0..27).stash(&p.uuid));
            }
            "gild" => {
                // (Without the picture the empty slots would want glass panes, as the shop's have.)
                let menu = ItemMenu::new("Gilding bench", 3)
                    .picture("menus:bench")
                    .open_for([SWORD], &["#minecraft:swords"], 1)
                    .open_for([GOLD], &["minecraft:gold_ingot"], 0)
                    .take_only([GILDED]);
                self.benches.extend(Self::show(&p, menu));
            }
            "market" => {
                let (title, pictures) = Self::stall(0);
                let mut menu = pictures.iter().fold(ItemMenu::new(&title, 3), |m, id| m.picture(id));
                for (slot, name, goods) in SHELVES {
                    menu = menu.item(slot, ItemStack::new(goods[0], 1).named(&format!("{}{name}", color::GOLD)).lore("§7Click: look at this shelf"));
                }
                for slot in GOODS_ROW {
                    if let Some(item) = Self::on_shelf(0, slot) {
                        menu = menu.item(slot, ItemStack::new(item, 1));
                    }
                }
                self.stalls.extend(Self::show(&p, menu).map(|number| (number, 0)));
            }
            "donate" => self.donating.extend(Self::show(&p, ItemMenu::new("Donate", 1).open(0..9).hand_over())),
            "donations" => {
                Self::show(&p, ItemMenu::new("Donations", 6).take_only(0..54).stash(DONATIONS));
            }
            "toast" => {
                let item = args.first().map_or("minecraft:chest", String::as_str);
                let toast = Toast::new(&format!("{}Kit ready", color::GOLD)).message("Type /kits to pick it").icon(item);
                if let Err(e) = p.show_toast(&toast) {
                    server::reply(&format!("{}{e}", color::RED));
                }
            }
            "rules" => {
                let book = Book::new("Server rules", "Flint")
                    .page(&format!("{}Rules{}\n\n1. Be kind.\n2. No griefing.\n3. Have fun.", color::BOLD, color::RESET))
                    .page("Kits\n\n/kits hands out a starter kit.\n/leave-kit gives it back.")
                    .page(&format!("That is all.\n\n{}Close the book to play.", color::DARK_GREEN));
                if let Err(e) = p.show_book(&book) {
                    server::reply(&format!("{}{e}", color::RED));
                }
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
            _ => return Outcome::Allow,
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

    fn on_menu_click(&mut self, player: Player, menu: u32, slot: u32, click: MenuClick) -> Outcome {
        if let Some(shown) = self.stalls.get_mut(&menu) {
            if let Some(shelf) = SHELVES.iter().position(|s| s.0 == slot).filter(|s| s != shown) {
                *shown = shelf;
                for slot in GOODS_ROW {
                    player.set_menu_item(slot, Self::on_shelf(shelf, slot).map(|item| ItemStack::new(item, 1)).as_ref());
                }
                let (title, pictures) = Self::stall(shelf);
                if let Err(e) = player.set_menu_title(&title, &pictures) {
                    flint_plugin::warn!("the stall keeps its title: {e}");
                }
            } else if let Some(item) = Self::on_shelf(*shown, slot) {
                let _ = player.give(item, 1);
            }
            return Outcome::Allow;
        }
        let Some((clicks, close)) = self.shops.get_mut(&menu) else { return Outcome::Allow };
        *clicks += 1;
        if let Some((_, item, name)) = GOODS.iter().find(|g| g.0 == slot) {
            let count = if click == MenuClick::Shift { 16 } else { 1 };
            match player.give(item, count) {
                Ok(()) => player.send_message(&format!("{}You took {count} {name}", color::GREEN)),
                Err(e) => player.send_message(&format!("{}{e}", color::RED)),
            }
        }
        // The menu is the plugin's to change while it is open.
        player.set_menu_item(CLICKS_SLOT, Some(&Self::clicks_item(*clicks)));
        if slot == *close {
            player.close_menu();
        }
        Outcome::Allow
    }

    fn on_menu_change(&mut self, player: Player, menu: u32, _slots: Vec<u32>) -> Outcome {
        if self.benches.contains(&menu) {
            player.set_menu_item(GILDED, Self::gild(&player).as_ref());
        }
        Outcome::Allow
    }

    fn on_menu_take(&mut self, player: Player, menu: u32, _slot: u32, item: ItemStack) -> Outcome {
        if self.benches.contains(&menu) {
            // What lies on the bench may have changed since the sword was put out.
            if Self::gild(&player) != Some(item) {
                return Outcome::Cancel;
            }
            let gold = player.menu_item(GOLD).map(|g| ItemStack { count: g.count - GILDING_COSTS, ..g }).filter(|g| g.count > 0);
            player.set_menu_item(GOLD, gold.as_ref());
            player.set_menu_item(SWORD, None);
        }
        Outcome::Allow
    }

    fn on_menu_close(&mut self, player: Player, menu: u32, items: Vec<MenuItem>) -> Outcome {
        // (What lies on the gilding bench goes back to the player by itself.)
        self.benches.remove(&menu);
        self.stalls.remove(&menu);
        if self.donating.remove(&menu) && !items.is_empty() {
            let count: u32 = items.iter().map(|i| i.item.count as u32).sum();
            for i in items {
                // What finds no place goes back.
                if let Ok(Some(rest)) = stash::add(DONATIONS, 54, &i.item) {
                    let _ = player.give_stack(&rest);
                }
            }
            player.send_message(&format!("{}Thank you for {count} items", color::GREEN));
        }
        if let Some((clicks, _)) = self.shops.remove(&menu) {
            player.send_message(&format!("{}Come again ({clicks} clicks)", color::GRAY));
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
