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
use flint_plugin::tasks::{SlotClick, Task};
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

#[derive(Default)]
struct Menus {
    /// The gilding benches that are open, by the number `show_menu` gave them.
    benches: HashSet<u32>,
    /// Who has the HUD on, and how full their bar is (in tenths).
    hud: HashMap<i32, u32>,
    ticker: Option<Task>,
}

/// `/kits`: a menu of buttons.
async fn kits(call: Call) -> Result<(), String> {
    let p = call.me()?;
    let form = KITS.iter().fold(Form::menu("Starter kits", "Pick the kit you want."), |form, (name, item, _)| form.button(name).with_item(item));
    match tasks::ask(p, &form).await? {
        FormResponse::Button(n) => {
            let (name, item, count) = KITS[n as usize % KITS.len()];
            p.give(item, count)?;
            call.reply(&format!("{}You picked the {name} kit", color::GREEN));
        }
        _ => call.reply(&format!("{}Never mind then", color::GRAY)),
    }
    Ok(())
}

/// `/leave-kit`: a question.
async fn leave_kit(call: Call) -> Result<(), String> {
    let p = call.me()?;
    let form = Form::confirm("Leave your kit?", "Your kit's items are taken away.", "Yes, take them", "No, keep them");
    if tasks::ask(p, &form).await? == FormResponse::Confirmed(true) {
        let taken: u32 = KITS.iter().map(|(_, item, _)| server::take_item(p.id, item, u32::MAX)).sum();
        call.reply(&format!("Took {taken} kit items back"));
    } else {
        call.reply("You keep your kit");
    }
    Ok(())
}

/// `/profile`: fields to fill in.
async fn profile(call: Call) -> Result<(), String> {
    let p = call.me()?;
    let kept = format!("nick/{}", p.uuid);
    let form = Form::input("Your profile")
        .label("Tell the others who you are.")
        .text("Nickname", "Steve", &storage::get(&kept).unwrap_or_default())
        .toggle("Show my nickname", true)
        .dropdown("Favourite colour", &COLOURS, 1)
        .slider("Level", 1.0, 10.0, 1.0, 3.0)
        .submit("Save");
    let FormResponse::Values(values) = tasks::ask(p, &form).await? else {
        call.reply(&format!("{}Never mind then", color::GRAY));
        return Ok(());
    };
    if let [_, FormValue::Text(nick), FormValue::Toggle(shown), FormValue::Choice(colour), FormValue::Number(level)] = values.as_slice() {
        storage::set(&kept, nick)?;
        let colour = COLOURS[*colour as usize % COLOURS.len()];
        call.reply(&format!("Saved: {nick}, {}, {colour}, level {level}", if *shown { "shown" } else { "hidden" }));
    }
    Ok(())
}

/// `/shop`: an item menu whose items are buttons.
async fn shop(call: Call) -> Result<(), String> {
    let p = call.me()?;
    let rows: u8 = call.args.first().and_then(|a| a.parse().ok()).unwrap_or(3);
    let close = (rows as u32 * 9).saturating_sub(1);
    let clock = |clicks: u32| ItemStack::new("minecraft:clock", 1).named(&format!("{}Clicks: {clicks}", color::AQUA));
    let mut menu = ItemMenu::new(&format!("{}Shop", color::DARK_GRAY), rows);
    for (slot, item, name) in GOODS {
        let good = ItemStack::new(item, 1).named(&format!("{}Free {name}", color::YELLOW));
        menu = menu.item(slot, good.lore("§7Click: take one").lore("§7Shift-click: take sixteen"));
    }
    let menu = menu
        .item(CLICKS_SLOT, clock(0))
        .item(close, ItemStack::new("minecraft:barrier", 1).named(&format!("{}Close", color::RED)))
        .fill(ItemStack::new("minecraft:gray_stained_glass_pane", 1).named(" "));
    let mut open = tasks::open(p, &menu)?;
    let mut clicks = 0;
    while let Some(SlotClick { slot, click }) = open.click().await {
        clicks += 1;
        if let Some((_, item, name)) = GOODS.iter().find(|g| g.0 == slot) {
            let count = if click == MenuClick::Shift { 16 } else { 1 };
            match p.give(item, count) {
                Ok(()) => call.reply(&format!("{}You took {count} {name}", color::GREEN)),
                Err(why) => call.refuse(&why),
            }
        }
        // The menu is the plugin's to change while it is open.
        p.set_menu_item(CLICKS_SLOT, Some(&clock(clicks)));
        if slot == close {
            open.close();
        }
    }
    call.reply(&format!("{}Come again ({clicks} clicks)", color::GRAY));
    Ok(())
}

/// The stall's title and the pictures behind its slots, while it shows a shelf.
fn stall(shelf: usize) -> (String, [&'static str; 2]) {
    (format!("Market: {}", SHELVES[shelf].1), ["menus:stall", ["menus:first_shelf", "menus:second_shelf"][shelf]])
}

fn on_shelf(shelf: usize, slot: u32) -> Option<&'static str> {
    SHELVES[shelf].2.get(slot.checked_sub(GOODS_ROW.start)? as usize).copied()
}

/// `/market`: a menu with pictures behind it, and shelves to look through.
async fn market(call: Call) -> Result<(), String> {
    let p = call.me()?;
    let (title, pictures) = stall(0);
    let mut menu = pictures.iter().fold(ItemMenu::new(&title, 3), |m, id| m.picture(id));
    for (slot, name, goods) in SHELVES {
        menu = menu.item(slot, ItemStack::new(goods[0], 1).named(&format!("{}{name}", color::GOLD)).lore("§7Click: look at this shelf"));
    }
    for slot in GOODS_ROW {
        if let Some(item) = on_shelf(0, slot) {
            menu = menu.item(slot, ItemStack::new(item, 1));
        }
    }
    let mut open = tasks::open(p, &menu)?;
    let mut shown = 0;
    while let Some(SlotClick { slot, .. }) = open.click().await {
        if let Some(shelf) = SHELVES.iter().position(|s| s.0 == slot).filter(|s| *s != shown) {
            shown = shelf;
            for slot in GOODS_ROW {
                p.set_menu_item(slot, on_shelf(shelf, slot).map(|item| ItemStack::new(item, 1)).as_ref());
            }
            let (title, pictures) = stall(shelf);
            p.set_menu_title(&title, &pictures)?;
        } else if let Some(item) = on_shelf(shown, slot) {
            p.give(item, 1)?;
        }
    }
    Ok(())
}

/// `/donate`: what is in the box when it closes goes to everybody.
async fn donate(call: Call) -> Result<(), String> {
    let p = call.me()?;
    let mut open = tasks::open(p, &ItemMenu::new("Donate", 1).open(0..9).hand_over())?;
    while open.click().await.is_some() {}
    let items = open.items();
    for i in &items {
        // What finds no place goes back.
        if let Ok(Some(rest)) = stash::add(DONATIONS, 54, &i.item) {
            p.give_stack(&rest)?;
        }
    }
    if !items.is_empty() {
        call.reply(&format!("{}Thank you for {} items", color::GREEN, items.iter().map(|i| i.item.count as u32).sum::<u32>()));
    }
    Ok(())
}

impl Menus {
    /// What the bench makes of what lies on it.
    fn gild(p: &Player) -> Option<ItemStack> {
        let sword = p.menu_item(SWORD)?;
        let paid = p.menu_item(GOLD).is_some_and(|g| g.count >= GILDING_COSTS);
        let name = sword.id.split(':').next_back().unwrap_or_default().replace('_', " ");
        paid.then(|| sword.named(&format!("{}Gilded {name}", color::GOLD)))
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

impl Menus {
    /// `/gild`: a workbench. What it makes is worked out in `on_menu_change`, and paid for in `on_menu_take`.
    fn bench(&mut self, call: &Call) -> Result<(), String> {
        // (Without the picture the empty slots would want glass panes, as the shop's have.)
        let menu = ItemMenu::new("Gilding bench", 3)
            .picture("menus:bench")
            .open_for([SWORD], &["#minecraft:swords"], 1)
            .open_for([GOLD], &["minecraft:gold_ingot"], 0)
            .take_only([GILDED]);
        self.benches.insert(call.me()?.show_menu(&menu)?);
        Ok(())
    }

    /// `/hud`, `/hud off`.
    fn hud(&mut self, call: &Call) -> Result<(), String> {
        let p = call.me()?;
        if call.args.first().is_some_and(|a| a == "off") {
            self.hud.remove(&p.id);
            p.remove_boss_bar("charge");
            p.clear_sidebar();
            p.set_tab_list("", "");
            server::reply("HUD off");
            return Ok(());
        }
        self.hud.insert(p.id, 0);
        Self::draw_hud(p, 0);
        p.set_tab_list(&format!("{}Flint example server", color::GOLD), &format!("{}/hud off hides this", color::GRAY));
        if self.ticker.is_none() {
            self.ticker = Some(tasks::every(20, Menus::fill_bars));
        }
        server::reply("HUD on");
        Ok(())
    }

    /// The bars fill by a tenth every second and start over; players who left are forgotten.
    fn fill_bars(&mut self) {
        self.hud.retain(|id, tenths| match server::get_player(*id) {
            Some(p) => {
                *tenths = (*tenths + 1) % 11;
                Self::draw_hud(&p, *tenths);
                true
            }
            None => false,
        });
        if self.hud.is_empty() {
            self.ticker.take().into_iter().for_each(Task::cancel);
        }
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
        Command::new("kits").description("Pick a starter kit from a menu").usage("/kits").task(kits)?;
        Command::new("leave-kit").description("Give your kit back").usage("/leave-kit").task(leave_kit)?;
        Command::new("profile").description("Fill in your profile").usage("/profile").task(profile)?;
        Command::new("shop").description("Open the example shop").usage("/shop [rows]").task(shop)?;
        Command::new("market").description("Look through the market's shelves").usage("/market").task(market)?;
        Command::new("donate").description("Give something to everybody").usage("/donate").task(donate)?;
        Command::new("donations")
            .description("See what was donated")
            .usage("/donations")
            .run(|_: &mut Menus, call| call.me()?.show_menu(&ItemMenu::new("Donations", 6).take_only(0..54).stash(DONATIONS)).map(|_| ()))?;
        Command::new("backpack").description("Open your backpack").usage("/backpack").run(|_: &mut Menus, call| {
            let p = call.me()?;
            p.show_menu(&ItemMenu::new("Backpack", 3).open(0..27).stash(&p.uuid)).map(|_| ())
        })?;
        Command::new("gild").description("Open the gilding bench").usage("/gild").run(Menus::bench)?;
        Command::new("hud").description("Show or hide the example HUD").usage("/hud [off]").run(Menus::hud)?;
        Command::new("toast").description("Show yourself a toast").usage("/toast [item]").run(|_: &mut Menus, call| {
            let item = call.args.first().map_or("minecraft:chest", String::as_str);
            call.me()?.show_toast(&Toast::new(&format!("{}Kit ready", color::GOLD)).message("Type /kits to pick it").icon(item))
        })?;
        Command::new("rules").description("Read the server rules").usage("/rules").run(|_: &mut Menus, call| {
            let book = Book::new("Server rules", "Flint")
                .page(&format!("{}Rules{}\n\n1. Be kind.\n2. No griefing.\n3. Have fun.", color::BOLD, color::RESET))
                .page("Kits\n\n/kits hands out a starter kit.\n/leave-kit gives it back.")
                .page(&format!("That is all.\n\n{}Close the book to play.", color::DARK_GREEN));
            call.me()?.show_book(&book)
        })?;
        Ok(Menus::default())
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

    fn on_menu_close(&mut self, _player: Player, menu: u32, _items: Vec<MenuItem>) -> Outcome {
        // (What lies on the gilding bench goes back to the player by itself.)
        self.benches.remove(&menu);
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.hud.remove(&player.id);
        Outcome::Allow
    }
}

flint_plugin::export!(Menus);
