//! Item menus players can put items into, and the stashes that keep items for plugins (plugin
//! API 0.48).
//!
//! Such a menu is a screen of buttons (`Menu::display`) with some of its slots open
//! (`Menu::with_open`). What a click does there is worked out by the same code as in a chest.
//! Before anything leaves a slot of the kind `take` the plugin is asked, so the click is tried
//! on a copy first; it hears what changed when the plugins have their turn in the tick.

use super::plugins::{api_stack, game_stack};
use super::*;
use crate::game::menu::{Filter, Menu, Rule, Store, View};
use crate::plugin::{self as pl, News, stash};
use std::collections::BTreeSet;

/// An item id or `#tag` a slot may be for, written in full.
fn slot_takes(what: &str) -> Result<String, String> {
    let (tag, id) = what.strip_prefix('#').map_or((false, what), |t| (true, t));
    let id = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
    if tag {
        let known = crate::game::predicate::tag_members("item", &id).is_some();
        return if known { Ok(format!("#{id}")) } else { Err(format!("there is no item tag #{id}")) };
    }
    let item = pl::ItemStack { id: id.clone(), count: 1, name: None, lore: Vec::new(), enchantments: Vec::new(), damage: 0, components: None };
    game_stack(&item).map(|_| id)
}

fn title_fits(title: &str) -> Result<(), String> {
    if title.chars().count() > 256 { Err("an item menu's title is at most 256 characters".into()) } else { Ok(()) }
}

impl Sim {
    /// Another title and other pictures for the item menu a plugin shows a player. It stays the
    /// same menu for the plugin; the game is told of a screen that opens.
    pub(super) fn plug_set_menu_title(&mut self, plugin: &str, id: i32, title: String, pictures: &[String]) -> Result<(), String> {
        title_fits(&title)?;
        let pictures = pl::menu_pictures::find(pictures)?;
        if self.plugin_menu(id).is_none_or(|(_, by)| by != plugin) || self.plugin_shop(id) {
            return Err("the plugin is not showing that player a menu".into());
        }
        let along = self.players.get(&id).and_then(|p| self.goes_along(id, p.menu.kind));
        let Some(p) = self.players.get_mut(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        let mut rest = ItemStack::EMPTY;
        if p.snap.edition == Edition::Bedrock {
            // It has to close its screen first, with nothing on the cursor.
            let held = std::mem::take(&mut p.inv.cursor);
            if !held.is_empty() {
                p.inv.cursor_dirty = true;
                rest = p.inv.add(held);
            }
            p.send(Event::ScreenClosed { window: p.menu.window });
            p.menu.window = p.next_window();
        }
        let (window, kind, title) = (p.menu.window, p.menu.kind, Text::plain(title).0);
        if !pictures.is_empty() {
            p.send(Event::MenuPictures(pictures));
        }
        p.send(Event::OpenScreen { window, kind, block: None, title: Some(title.clone()), entity: along });
        if let Some(open) = self.plugins.screens.menus.get_mut(&id) {
            (open.window, open.title) = (window, title);
        }
        if !rest.is_empty() {
            self.lets_go(id, rest, true);
        }
        self.resync(id);
        Ok(())
    }

    /// The screen of an item menu: its buttons, what lies in its open slots, and what those let in.
    pub(super) fn plan_menu(&mut self, plugin: &str, menu: &pl::ItemMenu) -> Result<Menu, String> {
        if !(1..=6).contains(&menu.rows) {
            return Err(format!("an item menu has 1 to 6 rows, not {}", menu.rows));
        }
        title_fits(&menu.title)?;
        let n = menu.rows as usize * 9;
        let outside = |slot: u32| format!("slot {slot} is outside a menu of {} rows (slots 0 to {})", menu.rows, n - 1);
        let mut open: Vec<(usize, Option<Filter>)> = Vec::new();
        for o in &menu.open {
            let slot = o.slot as usize;
            if slot >= n {
                return Err(outside(o.slot));
            }
            if open.iter().any(|(s, _)| *s == slot) {
                return Err(format!("slot {slot} is open twice"));
            }
            let filter = match o.what {
                pl::SlotUse::Take => None,
                pl::SlotUse::PutAndTake => {
                    let only = o.only.iter().map(|w| slot_takes(w)).collect::<Result<Vec<_>, _>>()?;
                    Some(Filter { only, most: if o.most == 0 { 99 } else { o.most.min(99) } })
                }
            };
            open.push((slot, filter));
        }
        let stash = match &menu.keeping {
            pl::MenuKeeping::Stash(name) => Some(self.stash(plugin, name)?),
            _ => None,
        };
        if stash.is_some() && open.is_empty() {
            // (All that hold no button: a stash nobody could reach into is of no use.)
            let free = |slot: &usize| !menu.items.iter().any(|it| it.slot as usize == *slot);
            open.extend((0..n).filter(free).map(|slot| (slot, Some(Filter { only: Vec::new(), most: 99 }))));
        }
        let mut items = vec![ItemStack::EMPTY; n];
        for it in &menu.items {
            let slot = it.slot as usize;
            if slot >= n {
                return Err(outside(it.slot));
            }
            if stash.is_some() && open.iter().any(|(s, _)| *s == slot) {
                return Err(format!("slot {slot} shows what is in the stash: put it in there"));
            }
            items[slot] = game_stack(&it.item)?;
        }
        Ok(Menu::display(menu.rows, 0, items).with_open(open, stash))
    }

    /// Whether the plugin's item menu on a player's screen has open slots.
    pub(super) fn plugin_menu_open(&self, id: i32) -> bool {
        self.plugin_menu(id).is_some() && self.players.get(&id).is_some_and(|p| p.menu.open_slots().next().is_some())
    }

    /// Whether this is an open slot of a player's screen.
    pub(super) fn open_slot(&self, id: i32, slot: usize) -> bool {
        self.players.get(&id).and_then(|p| p.menu.slots.get(slot)).is_some_and(|s| matches!(s.rule, Rule::Open(_) | Rule::Take))
    }

    /// What is in the open slots of a player's screen.
    pub(super) fn open_items(&self, id: i32) -> Vec<(usize, ItemStack)> {
        let Some(p) = self.players.get(&id) else { return Vec::new() };
        let kept = match p.menu.sources.first() {
            Some(Store::Stash(s)) => self.plugins.stashes.items(*s),
            _ => &p.menu.own,
        };
        p.menu.open_slots().map(|i| (i, kept.get(i).cloned().unwrap_or_default())).collect()
    }

    /// Do what a player does in an item menu with open slots, if its plugin lets them have what
    /// they would take. None: it does not, and nothing happens.
    pub(super) fn plugin_menu_use<R>(&mut self, id: i32, act: impl Fn(&mut View) -> R) -> Option<R> {
        let (number, plugin) = self.plugin_menu(id).map(|(n, p)| (n, p.to_string()))?;
        let taken = self.would_take(id, &act);
        for (slot, item) in &taken {
            let (p, stack) = (self.api_player(id)?, api_stack(item)?);
            if !self.with_plugins(|rt, h| rt.on_menu_take(h, &plugin, &p, number, *slot as u32, &stack))? {
                return None;
            }
        }
        // (The plugin may have shown them something else, or something else in that slot.)
        if self.plugin_menu(id).is_none_or(|(n, _)| n != number) || self.would_take(id, &act) != taken {
            return None;
        }
        let before = self.open_items(id);
        let r = self.with_view(id, act)?;
        let slots: Vec<u32> = before.iter().zip(self.open_items(id)).filter(|(a, b)| **a != *b).map(|(a, _)| a.0 as u32).collect();
        if !slots.is_empty() {
            self.menu_news(id, plugin, number, slots);
        }
        Some(r)
    }

    /// What would leave the `take` slots of a player's screen.
    fn would_take<R>(&self, id: i32, act: &impl Fn(&mut View) -> R) -> Vec<(usize, ItemStack)> {
        let Some(p) = self.players.get(&id) else { return Vec::new() };
        let rewards: Vec<(usize, ItemStack)> = self.open_items(id).into_iter().filter(|(i, s)| p.menu.slots[*i].rule == Rule::Take && !s.is_empty()).collect();
        if rewards.is_empty() {
            return rewards;
        }
        let (mut inv, mut menu, mut kept) = (p.inv.clone(), p.menu.clone(), self.guest_items(id));
        act(&mut View::new(&mut inv, &mut kept, &mut menu, p.gamemode == 1));
        rewards.into_iter().filter(|(i, s)| if kept.is_empty() { menu.own[*i] != *s } else { kept[*i] != *s }).collect()
    }

    /// A player changed these slots: their plugin hears of all of them at once.
    fn menu_news(&mut self, id: i32, plugin: String, number: u32, slots: Vec<u32>) {
        let Some(p) = self.api_player(id) else { return };
        for n in &mut self.plugins.news {
            if let News::Menu(who, _, m, more) = n
                && *m == number
            {
                *who = p;
                more.extend(slots);
                more.sort_unstable();
                more.dedup();
                return;
            }
        }
        self.plugins.news.push(News::Menu(p, plugin, number, slots));
    }

    /// The open slots' items of a menu that goes from the screen. With `hand_over` they are taken
    /// out, and do not go back to the player with the rest.
    pub(super) fn menu_leaves(&mut self, id: i32, number: u32, hand_over: bool) -> Vec<pl::MenuItem> {
        // (What it was yet to hear comes with these.)
        self.plugins.news.retain(|n| !matches!(n, News::Menu(_, _, m, _) if *m == number));
        let items = self.open_items(id);
        if hand_over && let Some(p) = self.players.get_mut(&id) {
            items.iter().for_each(|(i, _)| p.menu.own[*i] = ItemStack::EMPTY);
        }
        items.iter().filter_map(|(i, s)| Some(pl::MenuItem { slot: *i as u32, item: api_stack(s)? })).collect()
    }

    /// The plugin these items were for is not there any more: they go back to the player.
    pub(super) fn menu_items_back(&mut self, id: i32, items: &[pl::MenuItem]) {
        for s in items.iter().filter_map(|i| game_stack(&i.item).ok()) {
            let Some(p) = self.players.get_mut(&id) else { return };
            let rest = p.inv.add(s);
            if !rest.is_empty() {
                self.lets_go(id, rest, true);
            }
        }
    }

    // ---------- stashes ----------

    fn stash(&mut self, plugin: &str, name: &str) -> Result<u32, String> {
        self.plugins.stashes.open(&self.worlds.overworld.dir, plugin, name)
    }

    pub(super) fn plug_stash_items(&mut self, plugin: &str, name: &str) -> Result<Vec<pl::MenuItem>, String> {
        let s = self.stash(plugin, name)?;
        let items = self.plugins.stashes.items(s).iter().enumerate();
        Ok(items.filter_map(|(i, s)| Some(pl::MenuItem { slot: i as u32, item: api_stack(s)? })).collect())
    }

    pub(super) fn plug_set_stash_item(&mut self, plugin: &str, name: &str, slot: u32, item: Option<&pl::ItemStack>) -> Result<(), String> {
        if slot as usize >= stash::SLOTS {
            return Err(format!("a stash has the slots 0 to {}, not {slot}", stash::SLOTS - 1));
        }
        let item = item.map(game_stack).transpose()?.unwrap_or_default();
        let s = self.stash(plugin, name)?;
        self.plugins.stashes.set(s, slot as usize, item);
        Ok(())
    }

    pub(super) fn plug_add_to_stash(&mut self, plugin: &str, name: &str, slots: u32, item: &pl::ItemStack) -> Result<Option<pl::ItemStack>, String> {
        let item = game_stack(item)?;
        let s = self.stash(plugin, name)?;
        Ok(api_stack(&self.plugins.stashes.add(s, slots as usize, item)))
    }

    pub(super) fn plug_remove_stash(&mut self, plugin: &str, name: &str) -> Result<bool, String> {
        let s = self.stash(plugin, name)?;
        let here = self.dim();
        let viewers: Vec<i32> = self.players.all().filter(|p| p.menu.sources.contains(&Store::Stash(s))).map(|p| p.snap.id).collect();
        for v in viewers {
            self.enter_player(v);
            self.close_screen(v, true);
        }
        self.enter(here);
        Ok(self.plugins.stashes.remove(s))
    }

    /// A plugin changed what this player has: they are saved with the stashes that plugins change.
    pub(super) fn handled(&mut self, id: i32) {
        if let Some(p) = self.players.get(&id) {
            self.plugins.stashes.handled(p.snap.uuid);
        }
    }

    /// Write the stashes that cannot wait until all is saved, if there are any, and the players who have to be
    /// with them.
    pub(super) fn save_due_stashes(&mut self) {
        if !self.plugins.stashes.are_due() {
            return;
        }
        let (stashes, players) = self.plugins.stashes.due();
        if !stashes.is_empty() {
            self.players.all().filter(|p| players.contains(&p.snap.uuid)).for_each(|p| self.save_player_soon(p));
        }
        self.save_these_stashes(Some(&stashes), false);
    }

    /// Write the stashes that changed (`now`: before this returns); those nobody looks at leave
    /// the memory.
    pub(super) fn save_stashes(&mut self, now: bool) {
        self.save_these_stashes(None, now);
    }

    fn save_these_stashes(&mut self, only: Option<&BTreeSet<u32>>, now: bool) {
        let stash = |s: &Store| if let Store::Stash(s) = s { Some(*s) } else { None };
        let seen: BTreeSet<u32> = self.players.all().flat_map(|p| p.menu.sources.iter().filter_map(stash)).collect();
        self.plugins.stashes.save(&self.worlds.overworld.dir, &seen, only, now);
    }
}
