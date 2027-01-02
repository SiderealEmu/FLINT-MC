//! What players carry, counted and set as plugins ask for it (`count-items`, `room-for`,
//! `set-inventory`), what is in containers (`set-container`), and one thing read out of the game's data (`read-data`).

use super::commands::data::path_get;
use super::plugins::{game_stack, slot_stack};
use super::*;
use crate::command::args::{NbtPath, PathNode, stored_path};
use crate::command::reader::Reader;
use crate::command::snbt;
use crate::nbt::Tag;
use crate::plugin::{self as pl, content, near, odd, own_names};
use serde_json::Value;

/// Which stacks are what a plugin calls `item`. A plugin's item is told by what it is, and the id
/// of a vanilla one never means it, though it is made of one.
fn stacks_of(item: &str) -> Option<impl Fn(&ItemStack) -> bool + use<>> {
    let item = &*own_names::item(item);
    let content = content::get();
    let custom = content.and_then(|c| c.item(item));
    let id = items::item_id(item.strip_prefix("minecraft:").unwrap_or(item)).filter(|&i| i != 0);
    if custom.is_none() && id.is_none() {
        odd::say(near::item(item));
        return None;
    }
    Some(move |s: &ItemStack| {
        let is = content.and_then(|c| c.of(s));
        !s.is_empty()
            && match custom {
                Some(it) => is.is_some_and(|x| std::ptr::eq(x, it)),
                None => is.is_none() && Some(s.id) == id,
            }
    })
}

impl Sim {
    pub(super) fn plug_take_item(&mut self, id: i32, item: &str, count: u32) -> u32 {
        let (Some(p), Some(is)) = (self.players.get_mut(&id), stacks_of(item)) else { return 0 };
        let mut left = count;
        for i in 0..=inventory::OFFHAND {
            let slot = &p.inv.slots[i];
            if left > 0 && is(slot) {
                let n = left.min(slot.count as u32);
                p.inv.remove(i, n as u8);
                left -= n;
            }
        }
        if left < count {
            self.handled(id);
        }
        count - left
    }

    pub(super) fn plug_count_items(&self, id: i32, item: &str) -> u32 {
        let (Some(p), Some(is)) = (self.players.get(&id), stacks_of(item)) else { return 0 };
        p.inv.slots[..=inventory::OFFHAND].iter().filter(|s| is(s)).map(|s| s.count as u32).sum()
    }

    pub(super) fn plug_room_for(&self, id: i32, item: &pl::ItemStack) -> u32 {
        let Some(p) = self.players.get(&id) else { return 0 };
        match game_stack(&pl::ItemStack { count: 1, ..item.clone() }) {
            Ok(stack) => p.inv.room_for(&stack),
            Err(why) => {
                odd::say(why);
                0
            }
        }
    }

    pub(super) fn plug_set_inventory(&mut self, id: i32, items: &[Option<pl::ItemStack>]) -> Result<(), String> {
        const ALL: usize = inventory::OFFHAND + 1;
        if items.len() > ALL {
            return Err(format!("an inventory has {ALL} slots, not {}", items.len()));
        }
        let stacks = items.iter().map(|i| slot_stack(i.as_ref())).collect::<Result<Vec<_>, _>>()?;
        self.enter_player(id);
        let p = self.players.get_mut(&id).ok_or(pl::fails::NO_PLAYER)?;
        if p.view().gives_back() {
            // (With nothing else to carry they have room for all of it: nothing falls to the ground.)
            (0..ALL).for_each(|i| p.inv.set(i, ItemStack::EMPTY));
            self.close_screen(id, true);
        }
        let p = self.players.get_mut(&id).ok_or(pl::fails::NO_PLAYER)?;
        let nothing = std::iter::repeat(ItemStack::EMPTY);
        stacks.into_iter().chain(nothing).take(ALL).enumerate().for_each(|(i, s)| p.inv.set(i, s));
        self.handled(id);
        Ok(())
    }

    pub(super) fn plug_set_container(&mut self, pos: pl::BlockPos, items: &[Option<pl::ItemStack>]) -> Result<(), String> {
        let stacks = items.iter().map(|i| slot_stack(i.as_ref())).collect::<Result<Vec<_>, _>>()?;
        let at = self.plug_container(pos)?;
        let slots = self.containers.get(&at).map_or(0, |c| c.items.len());
        if stacks.len() > slots {
            return Err(format!("that block holds {slots} stacks, not {}", stacks.len()));
        }
        let nothing = std::iter::repeat(ItemStack::EMPTY);
        let filled = stacks.into_iter().chain(nothing).take(slots).enumerate().try_for_each(|(i, stack)| self.fill_slot(at, i, stack));
        self.send_block_changes();
        filled
    }

    pub(super) fn plug_set_ender_chest(&mut self, id: i32, items: &[Option<pl::ItemStack>]) -> Result<(), String> {
        let stacks = items.iter().map(|i| slot_stack(i.as_ref())).collect::<Result<Vec<_>, _>>()?;
        let p = self.players.get_mut(&id).ok_or(pl::fails::NO_PLAYER)?;
        if stacks.len() > p.ender.len() {
            return Err(format!("an ender chest has {} slots, not {}", p.ender.len(), stacks.len()));
        }
        let nothing = std::iter::repeat(ItemStack::EMPTY);
        p.ender.iter_mut().zip(stacks.into_iter().chain(nothing)).for_each(|(slot, stack)| *slot = stack);
        p.ender_version = p.ender_version.wrapping_add(1);
        Ok(())
    }
}

/// `read-data`: what is at a path in SNBT.
pub(crate) fn read_data(data: &str, path: &str) -> Option<String> {
    let short = |s: &str| s.chars().take(80).collect::<String>();
    let Ok(root) = snbt::parse_str(data) else {
        odd::say(format!("read-data: this is not the game's data (SNBT): {}", short(data)));
        return None;
    };
    let mut reader = Reader::new(path.trim());
    let Some(mut path) = stored_path(&mut reader).ok().filter(|_| !reader.can_read()) else {
        odd::say(format!("read-data: \"{}\" is no path as /data get takes them", short(path)));
        return None;
    };
    let mut found = path_get(&path, &root);
    if found.is_empty() && whole_name(&mut path) {
        found = path_get(&path, &root);
    }
    let several = path.nodes.iter().any(|n| matches!(n, PathNode::All | PathNode::MatchElements(_)));
    match &found[..] {
        [] => None,
        all if several => Some(Value::Array(all.iter().map(|t| to_json(t)).collect()).to_string()),
        [one, ..] => Some(match to_json(one) {
            Value::String(text) => text,
            other => other.to_string(),
        }),
    }
}

/// `custom_data.door` is `minecraft:custom_data.door`. False: it has a namespace.
fn whole_name(path: &mut NbtPath) -> bool {
    let Some(PathNode::Child(name) | PathNode::MatchChild(name, _)) = path.nodes.first_mut() else { return false };
    let short = !name.contains(':');
    if short {
        *name = format!("minecraft:{name}");
    }
    short
}

fn to_json(t: &Tag) -> Value {
    fn all<T: Copy + Into<Value>>(numbers: &[T]) -> Value {
        numbers.iter().map(|&n| n.into()).collect()
    }
    match t {
        Tag::String(s) => Value::from(s.as_str()),
        Tag::Byte(v) => Value::from(*v),
        Tag::Short(v) => Value::from(*v),
        Tag::Int(v) => Value::from(*v),
        Tag::Long(v) => Value::from(*v),
        // (0.1 as they write it, not as the nearest number with twice the digits.)
        Tag::Float(v) => v.to_string().parse::<f64>().map_or(Value::Null, Value::from),
        Tag::Double(v) => Value::from(*v),
        Tag::List(_, l) => l.iter().map(to_json).collect(),
        Tag::Compound(c) => Value::Object(c.0.iter().map(|(k, v)| (k.to_string(), to_json(v))).collect()),
        Tag::ByteArray(l) => l.iter().map(|&n| Value::from(n as i8)).collect(),
        Tag::IntArray(l) => all(l),
        Tag::LongArray(l) => all(l),
    }
}

#[cfg(test)]
mod tests {
    use super::super::environment_tests::join;
    use super::super::interact_tests::items_on_ground;
    use super::super::redstone_tests::sim;
    use super::*;
    use crate::plugin::Host;

    fn stack(id: &str, count: u8) -> pl::ItemStack {
        pl::ItemStack { id: id.into(), count, name: None, lore: Vec::new(), enchantments: Vec::new(), damage: 0, components: None }
    }

    #[test]
    fn a_thing_is_read_out_of_data() {
        let item = r#"{"minecraft:custom_data":{door:3,open:1b,at:[1.5d,-2.0d],who:"Al \"x\"",long:9223372036854775807L},"minecraft:damage":7}"#;
        let read = |path: &str| read_data(item, path);
        let some = |s: &str| Some(s.to_string());
        assert_eq!([read("custom_data.door"), read("minecraft:custom_data.open"), read("damage")], [some("3"), some("1"), some("7")]);
        assert_eq!([read("custom_data.who"), read("custom_data.at"), read("custom_data.at[0]")], [some("Al \"x\""), some("[1.5,-2.0]"), some("1.5")]);
        assert_eq!([read("custom_data.long"), read("custom_data.at[]"), read("custom_data{door:3}.door")], [some("9223372036854775807"), some("[1.5,-2.0]"), some("3")]);
        assert_eq!([read("custom_data.window"), read("damage.x"), read("custom_data["), read("a b")], [None, None, None, None]);
        assert_eq!(read_data("{Health:0.1f,a:[I;1,2]}", ""), some(r#"{"Health":0.1,"a":[1,2]}"#));
        assert_eq!([read_data("{", ""), read_data("", ""), read_data("{a:NaN}", "a")], [None, None, some("NaN")]);
    }

    #[test]
    fn an_inventory_is_kept_and_given_back() {
        let mut s = sim("belongings");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let worn = pl::ItemStack { components: Some("{custom_data:{door:3}}".into()), damage: 5, ..stack("iron_helmet", 1) };
        s.set_slot(id, 0, Some(&stack("diamond", 5))).unwrap();
        s.set_slot(id, 20, Some(&stack("diamond", 60))).unwrap();
        s.set_slot(id, 39, Some(&worn)).unwrap();
        assert_eq!([s.count_items(id, "diamond"), s.count_items(id, "minecraft:iron_helmet"), s.count_items(id, "stone"), s.count_items(id, "diamnod")], [65, 1, 0, 0]);
        // 34 slots are empty, and two are begun.
        assert_eq!([s.room_for(id, &stack("diamond", 1)), s.room_for(id, &stack("ender_pearl", 64)), s.room_for(id, &worn)], [34 * 64 + 59 + 4, 34 * 16, 34]);
        assert_eq!(s.room_for(id, &stack("diamnod", 1)), 0);
        let kept = s.inventory(id);

        let wrong = [Some(stack("stone", 1)), Some(stack("diamnod", 1))];
        assert!(s.set_inventory(id, &wrong).unwrap_err().contains("diamond"));
        assert!(s.set_inventory(id, &vec![None; 42]).is_err() && s.set_inventory(9999, &[]).is_err());
        assert_eq!(format!("{:?}", s.inventory(id)), format!("{kept:?}"));

        s.set_inventory(id, &[None, Some(stack("iron_sword", 1))]).unwrap();
        let has: Vec<_> = s.inventory(id).into_iter().enumerate().filter_map(|(i, x)| Some((i, x?.id))).collect();
        assert_eq!(has, [(1, "minecraft:iron_sword".to_string())]);
        s.set_inventory(id, &kept).unwrap();
        assert_eq!(format!("{:?}", s.inventory(id)), format!("{kept:?}"));
    }

    #[test]
    fn nothing_is_left_on_the_pointer_or_in_a_grid() {
        let mut s = sim("belongings_grid");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let full = vec![Some(stack("dirt", 64)); 36];
        for open in [false, true] {
            s.set_inventory(id, &full).unwrap();
            if open {
                s.open_workstation(id, pl::Workstation::CraftingTable).unwrap();
                s.players.get_mut(&id).unwrap().menu.own[4] = ItemStack::new(1, 64);
            } else {
                s.players.get_mut(&id).unwrap().inv.set(inventory::CRAFT + 1, ItemStack::new(1, 64));
            }
            s.set_cursor_item(id, Some(&stack("diamond", 3))).unwrap();
            s.set_inventory(id, &[]).unwrap();
            let p = &s.players[&id];
            assert!(p.inv.slots.iter().all(|s| s.is_empty()) && p.inv.cursor.is_empty() && p.menu.kind == MenuKind::Inventory, "{open}");
            assert_eq!(items_on_ground(&s), []);
        }
        // A screen with nothing of theirs stays open.
        s.open_workstation(id, pl::Workstation::CraftingTable).unwrap();
        s.set_inventory(id, &full).unwrap();
        assert!(s.players[&id].menu.kind == MenuKind::Crafting);
    }
    #[test]
    fn a_chest_is_filled_at_once() {
        let mut s = sim("belongings_chest");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let at = |x: i32| pl::BlockPos { dimension: pl::Dimension::Overworld, x, y: -60, z: 3 };
        let has = |all: Vec<Option<pl::ItemStack>>| all.into_iter().enumerate().filter_map(|(i, x)| Some((i, x?.id))).collect::<Vec<_>>();
        Host::set_block(&mut *s, at(1), "chest").unwrap();
        Host::set_block(&mut *s, at(2), "campfire").unwrap();
        s.set_container_slot(at(1), 20, Some(&stack("dirt", 1))).unwrap();
        s.set_container(at(1), &[Some(stack("stone", 3)), None, Some(stack("apple", 1))]).unwrap();
        let filled = [(0, "minecraft:stone".to_string()), (2, "minecraft:apple".to_string())];
        assert_eq!(has(s.container(at(1)).unwrap()), filled);

        let why = s.set_container(at(1), &vec![Some(stack("stone", 1)); 28]).unwrap_err();
        assert!(why.contains("27") && why.contains("28"), "{why}");
        assert!(s.set_container(at(1), &[None, Some(stack("aple", 1))]).is_err());
        assert!(s.set_container(at(3), &[]).is_err());
        assert_eq!(has(s.container(at(1)).unwrap()), filled);
        s.set_container(at(1), &[]).unwrap();
        assert_eq!(has(s.container(at(1)).unwrap()), []);

        s.set_container(at(2), &[Some(stack("beef", 1)), Some(stack("cod", 1))]).unwrap();
        assert_eq!(has(s.container(at(2)).unwrap()).len(), 2);
        assert!(s.set_container(at(2), &[Some(stack("stone", 1))]).unwrap_err().contains("cook"));

        s.set_ender_slot(id, 5, Some(&stack("dirt", 1))).unwrap();
        s.set_ender_chest(id, &[Some(stack("diamond", 2))]).unwrap();
        assert_eq!(has(s.ender_chest(id)), [(0, "minecraft:diamond".to_string())]);
        assert!(s.set_ender_chest(id, &vec![None; 28]).is_err() && s.set_ender_chest(9999, &[]).is_err());
    }
}
