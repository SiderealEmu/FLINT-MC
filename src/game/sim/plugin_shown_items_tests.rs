//! Items on a player's screen (`show-item`).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::game::command_out::CmdEvent;
use crate::plugin::item_pictures::{self, MOST, OnScreen};
use crate::plugin::{self as pl, Host, content};

fn item(name: &str, damage: u16, y: u8) -> OnScreen {
    let mut s = ItemStack::new(items::item_id(name).unwrap(), 1);
    s.set_damage(damage);
    OnScreen::new(&s, pl::ScreenCorner::TopRight, 3, y).unwrap()
}

#[test]
fn items_are_shown_as_soon_as_their_picture_is_there() {
    let mut s = sim("shown_items");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    assert!(s.show_item("a", id, "x", item("stick", 0, 0)).is_err(), "no pack");
    let _content = content::tests::with_pictures();
    s.players.get_mut(&id).unwrap().has_pack = true;
    let mut told = || -> Vec<Vec<(u8, u32)>> {
        let mut out = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if let Event::Cmd(c) = &*e
                && let CmdEvent::Pictures(all) = &**c
            {
                out.push(all.iter().map(|p| (p.y, p.pixels[0])).collect());
            }
        }
        out
    };
    told();
    let red = || Some([0xffff_0000; 256].into());
    item_pictures::put("item/iron_pickaxe", red());
    s.show_item("a", id, "x", item("iron_pickaxe", 0, 82)).unwrap();
    s.show_item("a", id, "x", item("iron_pickaxe", 0, 82)).unwrap();
    assert_eq!(told(), [[(82, 0xffff_0000)]], "the same again is not sent");
    s.show_item("a", id, "x", item("iron_pickaxe", 100, 82)).unwrap();
    assert_eq!(told().len(), 1, "it is worn");

    // One whose picture is on its way, and comes. (Failed or not, the test puts it there.)
    s.show_item("a", id, "y", item("iron_hoe", 0, 9)).unwrap();
    item_pictures::put("item/iron_hoe", red());
    s.tick_shown_items();
    assert_eq!(told().last().unwrap(), &[(82, 0xffff_0000), (9, 0xffff_0000)]);
    s.tick_shown_items();
    assert!(told().is_empty());

    // They take nobody's place: there are four pictures besides.
    let small = pl::ScreenPicture { corner: pl::ScreenCorner::Top, x: 0, y: 1, width: 1, pixels: vec![0xffff_0000], height: 1 };
    (0..4).for_each(|n| s.show_picture("b", id, &n.to_string(), &small).unwrap());
    assert!(s.show_picture("b", id, "5", &small).is_err());
    // Nor do two beside the hotbar, and an item there takes no place of those two.
    let sign = pl::ScreenPicture { corner: pl::ScreenCorner::BesideHotbar, ..small.clone() };
    let beside = OnScreen::new(&ItemStack::new(items::item_id("iron_hoe").unwrap(), 1), pl::ScreenCorner::BesideHotbar, 18, 0).unwrap();
    s.show_item("b", id, "sign", beside).unwrap();
    (0..2).for_each(|n| s.show_picture("b", id, &format!("sign{n}"), &sign).unwrap());
    assert!(s.show_picture("b", id, "sign2", &sign).is_err());
    (0..2).for_each(|n| s.hide_picture("b", id, &format!("sign{n}")));
    s.hide_picture("b", id, "sign");
    (2..MOST).for_each(|n| s.show_item("b", id, &format!("i{n}"), item("iron_hoe", 0, 30)).unwrap());
    assert!(s.show_item("b", id, "more", item("iron_hoe", 0, 30)).is_err());

    s.hide_picture("a", id, "x");
    s.hide_picture("a", id, "y");
    assert!(told().last().unwrap().iter().all(|p| [1, 30].contains(&p.0)));
    s.plugin_screens_clear();
    assert_eq!(told(), [vec![]]);
    assert!(s.plugins.screens.items.is_empty());
}
