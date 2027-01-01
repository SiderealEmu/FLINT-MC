use super::*;
use crate::java::packets::{JavaPut, cb, sb};
use crate::nbt::Compound;
use crate::net::buf::Put;
use std::collections::BTreeMap;

/// Turn what the test bots recorded (a folder of tools/javabot.py's: one file for each packet)
/// into the packets of older versions, for tools/older/Decode.java to read with the games' own
/// code: FLINT_RECORDING=<folder> FLINT_TURNED=<folder> [FLINT_PROTOCOLS=778,777], --ignored.
#[test]
#[ignore = "needs recordings"]
fn turn_recordings() {
    let (from, to) = (std::env::var("FLINT_RECORDING").unwrap(), std::env::var("FLINT_TURNED").unwrap());
    let only = std::env::var("FLINT_PROTOCOLS").unwrap_or_default();
    let mut files: Vec<_> = std::fs::read_dir(from).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "bin")).collect();
    files.sort();
    // The newest version's as they are, to hold the others against (tools/older/values.py).
    let mut out = Vec::new();
    for f in &files {
        let name = f.file_stem().unwrap().to_str().unwrap();
        let mut parts = name.split('_').skip(1);
        let phase = match parts.next().unwrap() {
            "login" => Phase::Login,
            "config" => Phase::Configuration,
            _ => Phase::Play,
        };
        let mut b = {
            let id = i32::from_str_radix(parts.next().unwrap(), 16).unwrap();
            bytes(|b| b.var(id))
        };
        b.extend(std::fs::read(f).unwrap());
        out.push(phase as u8);
        out.extend_from_slice(&(b.len() as u32).to_be_bytes());
        out.extend_from_slice(&b);
    }
    let now = crate::java::PROTOCOL;
    std::fs::write(format!("{to}/{now}.bin"), out).unwrap();
    std::fs::write(format!("{to}/{now}.from"), (0..files.len()).map(|n| format!("{n}\n")).collect::<String>()).unwrap();
    for protocol in protocols().filter(|p| if only.is_empty() { *p >= OLDEST } else { only.split(',').any(|o| o == p.to_string()) }) {
        let mut o = Older::new(protocol).unwrap();
        let mut out = Vec::new();
        let mut wrong: BTreeMap<(String, &str), (usize, String)> = BTreeMap::new();
        let mut time = std::time::Duration::ZERO;
        // Which recorded packet each came from (tools/older/values.py).
        let mut from = String::new();
        for (n, f) in files.iter().enumerate() {
            let name = f.file_stem().unwrap().to_str().unwrap().to_string();
            let mut parts = name.split('_').skip(1);
            let (phase, id) = (parts.next().unwrap(), i32::from_str_radix(parts.next().unwrap(), 16).unwrap());
            let phase = match phase {
                "login" => Phase::Login,
                "config" => Phase::Configuration,
                _ => Phase::Play,
            };
            assert_eq!(o.out, phase, "{name}");
            let data = std::fs::read(f).unwrap();
            let at = std::time::Instant::now();
            let l = o.turned_out(id, &data);
            time += at.elapsed();
            let l = l.unwrap_or_else(|e| {
                let n = wrong.entry((format!("{phase:?} {id}"), e.0)).or_insert((0, name));
                n.0 += 1;
                std::mem::take(&mut o.more)
            });
            for b in l {
                from.push_str(&format!("{n}\n"));
                // (1.20.1 has no configuration state.)
                out.push(if protocol < V1_20_2 && phase == Phase::Configuration { Phase::Play } else { phase } as u8);
                out.extend_from_slice(&(b.len() as u32).to_be_bytes());
                out.extend_from_slice(&b);
            }
        }
        println!("{protocol}: {} packets, {} bytes, {time:?}", files.len(), out.len());
        for ((id, e), (n, first)) in wrong {
            println!("  {id}: {e} ({n} times, first {first})");
        }
        std::fs::write(format!("{to}/{protocol}.bin"), out).unwrap();
        std::fs::write(format!("{to}/{protocol}.from"), from).unwrap();
    }
}

/// What becomes of a packet of theirs, by its name and the content that `write` gives it.
fn asks(o: &mut Older, name: &str, write: impl Fn(&mut Vec<u8>)) -> Vec<(i32, Vec<u8>)> {
    let id = (0..100).find(|&i| o.t.asked(Phase::Play, i) == Some(name)).unwrap_or_else(|| panic!("{}: no {name}", o.v));
    let mut b = Vec::new();
    write(&mut b);
    o.inn = Phase::Play;
    o.incoming(id, &b).unwrap_or_else(|e| panic!("{}: {name}: {}", o.v, e.0));
    o.waiting.drain(..).collect()
}

fn bytes(write: impl Fn(&mut Vec<u8>)) -> Vec<u8> {
    let mut b = Vec::new();
    write(&mut b);
    b
}

/// Today's clients have a packet of its own for a hit, and click once.
#[test]
fn clicks_on_mobs() {
    let stand = crate::data::items::ENTITY_TYPES.iter().position(|&n| n == "armor_stand").unwrap() as u16;
    let cow = crate::data::items::ENTITY_TYPES.iter().position(|&n| n == "cow").unwrap() as u16;
    for v in protocols().filter(|&p| p < V26_1) {
        let mut o = Older::new(v).unwrap();
        o.kinds.extend([(5, stand), (300, cow)]);
        let hit = |b: &mut Vec<u8>| {
            b.var(300);
            b.var(1);
            b.bool(false);
        };
        assert_eq!(asks(&mut o, "interact", hit), [(sb::ATTACK, bytes(|b| b.var(300)))]);
        for (target, takes) in [(5, 0), (300, 1)] {
            let at = asks(&mut o, "interact", |b| {
                b.var(target);
                b.var(2);
                [0.25, 1.0, 0.5].iter().for_each(|c| b.f32_be(*c));
                b.var(1);
                b.bool(true);
            });
            let plain = asks(&mut o, "interact", |b| {
                b.var(target);
                b.var(0);
                b.var(1);
                b.bool(true);
            });
            let want = bytes(|b| {
                b.var(target);
                b.var(1);
                b.lp_vec3([0.25, 1.0, 0.5]);
                b.bool(true);
            });
            assert_eq!([at, plain].map(|l| l.into_iter().map(|(id, b)| (id, b == want)).collect::<Vec<_>>()), if takes == 0 { [vec![(sb::INTERACT, true)], vec![]] } else { [vec![], vec![(sb::INTERACT, true)]] }, "{v}");
        }
        o.spectates = true;
        assert_eq!(asks(&mut o, "interact", hit), [(sb::SPECTATOR_ACTION, bytes(|b| b.var(301)))]);
    }
}

/// The actions of a player's hands and body have today's numbers.
#[test]
fn actions() {
    for v in protocols() {
        let mut o = Older::new(v).unwrap();
        // START_DESTROY_BLOCK, ABORT_DESTROY_BLOCK, SWAP_ITEM_WITH_OFFHAND.
        let swap = if v < V26_3 { 6 } else if v < V26_4 { 7 } else { 8 };
        for (theirs, ours) in [(0, 0), (if v < V26_3 { 1 } else { 2 }, 2), (swap, 8)] {
            let l = asks(&mut o, "player_action", |b| {
                b.var(theirs);
                b.bytes(&[1; 9]);
                b.var(77);
            });
            let want = bytes(|b| {
                b.var(ours);
                b.bytes(&[1; 9]);
                b.var(77);
            });
            assert_eq!(l, [(sb::PLAYER_ACTION, want)], "{v}: {theirs}");
        }
        let start_sprinting = if v < V1_21_6 { 3 } else { 1 };
        let l = asks(&mut o, "player_command", |b| {
            b.var(1);
            b.var(start_sprinting);
            b.var(0);
        });
        assert_eq!(l, [(sb::PLAYER_COMMAND, vec![1, 1, 0])], "{v}");
    }
}

/// Which keys are down was told in three ways before 1.21.2.
#[test]
fn keys_that_are_down() {
    for v in protocols().filter(|&p| p < V1_21_2) {
        let mut o = Older::new(v).unwrap();
        let shift = |o: &mut Older, down: bool| {
            asks(o, "player_command", |b| {
                b.var(1);
                b.var(!down as i32);
                b.var(0);
            })
        };
        let steer = |o: &mut Older, left: f32, ahead: f32, more: u8| {
            asks(o, "player_input", |b| {
                b.f32_be(left);
                b.f32_be(ahead);
                b.u8(more);
            })
        };
        assert_eq!(shift(&mut o, true), [(sb::PLAYER_INPUT, vec![0x20])]);
        assert_eq!(shift(&mut o, false), [(sb::PLAYER_INPUT, vec![0])]);
        assert_eq!(steer(&mut o, 0.98, -0.98, 1), [(sb::PLAYER_INPUT, vec![2 | 4 | 0x10])]);
        assert_eq!(steer(&mut o, 0.98, -0.98, 1), []);
        // Walking again: no key of the mount's is down any more, and the tick ends.
        let l = asks(&mut o, "move_player_pos", |b| b.bytes(&[0; 25]));
        assert_eq!(l.iter().map(|p| p.0).collect::<Vec<_>>(), [sb::PLAYER_INPUT, sb::MOVE_PLAYER_POS, sb::CLIENT_TICK_END]);
    }
}

/// Where the client is after a teleport came in a move of its own until 26.3.
#[test]
fn answers_to_teleports() {
    for v in protocols().filter(|&p| p < V26_3) {
        let mut o = Older::new(v).unwrap();
        o.loaded = true;
        let accept = |b: &mut Vec<u8>| b.var(300);
        let moved = |b: &mut Vec<u8>| {
            [1.0, 2.0, 3.0].iter().for_each(|c| b.f64_be(*c));
            [90.0, 45.0].iter().for_each(|a| b.f32_be(*a));
            b.u8(1);
        };
        let whole = bytes(|b| {
            accept(b);
            moved(b);
            b.pop();
        });
        if v == V1_21_2 {
            assert_eq!(asks(&mut o, "move_player_pos_rot", moved), []);
            assert_eq!(asks(&mut o, "accept_teleportation", accept), [(sb::ACCEPT_TELEPORTATION, whole)]);
            assert_eq!(asks(&mut o, "move_player_pos_rot", moved), []);
            assert_eq!(asks(&mut o, "client_tick_end", |_| ()), [(sb::MOVE_PLAYER_POS_ROT, bytes(moved)), (sb::CLIENT_TICK_END, vec![])]);
            continue;
        }
        assert_eq!(asks(&mut o, "accept_teleportation", accept), []);
        assert_eq!(asks(&mut o, "move_player_pos_rot", moved), [(sb::ACCEPT_TELEPORTATION, whole)]);
        assert_eq!(asks(&mut o, "accept_teleportation", accept), []);
        assert_eq!(asks(&mut o, "keep_alive", |b| b.i64_be(5)), [(sb::ACCEPT_TELEPORTATION, bytes(accept)), (sb::KEEP_ALIVE, bytes(|b| b.i64_be(5)))]);
    }
}

/// Before 1.21.2 recipes had names, and clients put the cuts of a stonecutter in order themselves.
/// Numbers that changed places or meaning, not length: a packet with them reads well and is wrong.
#[test]
fn same_length_other_meaning() {
    for protocol in protocols().filter(|p| *p >= OLDEST) {
        let mut o = Older::new(protocol).unwrap();
        o.out = Phase::Play;
        let mut told = |id: i32, data: Vec<u8>| {
            let l = o.turned_out(id, &data).unwrap();
            assert_eq!(l.len(), 1);
            let mut r = Reader::new(&l[0]);
            r.var().unwrap();
            r.rest().to_vec()
        };
        // A chunk that is out of sight: x and z of their own, or both in one number.
        let gone = told(cb::FORGET_LEVEL_CHUNK, bytes(|b| b.i64_be(3 | (-7i64 << 32))));
        let two = |a: i32, b: i32| [a.to_be_bytes(), b.to_be_bytes()].concat();
        assert_eq!(gone, if protocol < V1_20_2 { two(3, -7) } else { two(-7, 3) }, "{protocol}");
        // A horse's screen: how many slots it has, or how many columns.
        for (columns, slots) in [(0, 1), (5, 16)] {
            let screen = told(cb::MOUNT_SCREEN_OPEN, bytes(|b| {
                b.var(9);
                b.var(columns);
                b.i32_be(77);
            }));
            let size = if protocol >= V1_21 { columns } else if protocol >= V1_20_5 { slots } else { slots + 1 };
            assert_eq!(screen, [9, size as u8, 0, 0, 0, 77], "{protocol}");
        }
    }
}

/// A client throws an error over a value its screen has no place for.
#[test]
fn values_only_for_screens_that_have_them() {
    use crate::game::menu::MenuKind;
    let kinds = [MenuKind::Furnace, MenuKind::Stonecutter, MenuKind::Anvil, MenuKind::Loom, MenuKind::Enchanting, MenuKind::Beacon];
    for v in protocols().filter(|&p| p >= OLDEST) {
        let mut o = Older::new(v).unwrap();
        o.out = Phase::Play;
        let mut hears = |kind: MenuKind, window: i32| {
            let screen = bytes(|b| {
                b.var(window);
                b.var(kind.java_type().unwrap());
                b.extend([8, 0, 0]);
            });
            let opened = o.turned_out(cb::OPEN_SCREEN, &screen).unwrap();
            assert_eq!(opened.len(), 1, "{v} {kind:?}");
            let mut r = Reader::new(&opened[0]);
            let shown = [r.var().unwrap(), r.var().unwrap(), r.var().unwrap()][2];
            let value = bytes(|b| {
                b.var(window);
                b.i16_be(0);
                b.i16_be(1);
            });
            (o.turned_out(cb::CONTAINER_SET_DATA, &value).unwrap().len() == 1, shown)
        };
        for (i, kind) in kinds.into_iter().enumerate() {
            assert!(hears(kind, i as i32 + 1).0, "{v} {kind:?}");
        }
        let newer = [MenuKind::Smithing, MenuKind::Crafter, MenuKind::Playlist].map(|k| hears(k, 9));
        assert_eq!(newer.map(|n| n.0), [v >= V1_21_2, v >= V1_20_3, v >= V26_4], "{v}");
        // The chest on a jukebox is a chest where it has no screen of its own.
        assert_eq!(newer[2].1 == hears(MenuKind::Chest(3), 9).1, v < V26_4, "{v}");
        assert!(hears(MenuKind::Furnace, 9).0, "{v}");
    }
}

#[test]
fn recipes_by_name() {
    use crate::game::recipe::{Kind, recipes};
    for v in protocols().filter(|&p| p < V1_21_2) {
        let mut o = Older::new(v).unwrap();
        let all = recipes();
        for (i, d) in all.displays.iter().enumerate() {
            let key = all.get(d.recipe).key.clone();
            let named = |b: &mut Vec<u8>| {
                b.u8(7);
                b.str(&key);
                b.bool(true);
            };
            if all.displays_of(d.recipe)[0] == i as u32 {
                let want = bytes(|b| {
                    b.var(7);
                    b.var(i as i32);
                    b.bool(true);
                });
                assert_eq!(asks(&mut o, "place_recipe", named), [(sb::PLACE_RECIPE, want)], "{v}: {key}");
            }
        }
        // Stone, by the names of what it makes (all of it is in every version).
        let stone = crate::game::ItemStack::new(crate::data::items::item_id("stone").unwrap(), 1);
        o.cutter = Some((3, crate::game::ItemStack::EMPTY));
        o.in_slot(3, 0, &stone);
        assert_eq!(o.cuts(4), None);
        let cuts = o.cuts(3).unwrap();
        let ours = all.stonecutting(&stone);
        let names: Vec<_> = cuts
            .iter()
            .map(|&c| match &all.get(ours[c as usize]).kind {
                Kind::Stonecutting { result, .. } => crate::data::items::ITEMS[result.id as usize].name,
                _ => unreachable!(),
            })
            .collect();
        assert!(names.is_sorted() && names.len() == ours.len(), "{v}: {names:?}");
        for (theirs, &ours) in cuts.iter().enumerate() {
            let button = |b: &mut Vec<u8>| {
                b.u8(3);
                b.var(theirs as i32);
            };
            assert_eq!(asks(&mut o, "container_button_click", button), [(sb::CONTAINER_BUTTON_CLICK, vec![3, ours as u8])]);
        }
    }
}

/// `FLINT_OLD_DATA=dir`: the registries of 1.20.1 and 1.20.4 as made here beside those of the
/// games' own packs (`dir/1.20.1/data/minecraft/...`).
#[test]
#[ignore]
fn registries_like_the_old_packs() {
    use crate::nbt::Compound;
    fn differ(at: &str, a: &Tag, b: &Tag) {
        match (a, b) {
            (Tag::Compound(a), Tag::Compound(b)) => {
                let only = |a: &Compound, b: &Compound| a.0.iter().filter(|(k, _)| b.get(k).is_none()).map(|(k, v)| format!("{k}={v:?}")).collect::<Vec<_>>();
                let (l, r) = (only(a, b), only(b, a));
                if !l.is_empty() || !r.is_empty() {
                    println!("{at}: only here {l:?}, only there {r:?}");
                }
                a.0.iter().for_each(|(k, v)| if let Some(o) = b.get(k) { differ(&format!("{at}.{k}"), v, o) });
            }
            _ if a == b || a.as_f64().is_some_and(|x| b.as_f64().is_some_and(|y| (x - y).abs() < 1e-6)) => {}
            _ => println!("{at}: {a:?}, there {b:?}"),
        }
    }
    let dir = std::env::var("FLINT_OLD_DATA").expect("FLINT_OLD_DATA");
    for (p, version) in [(763, "1.20.1"), (765, "1.20.4")] {
        for (registry, all) in &super::registries::all(of(p).unwrap()).0 {
            for e in all.as_compound().unwrap().list("value").unwrap() {
                let e = e.as_compound().unwrap();
                let name = e.str("name").unwrap().trim_start_matches("minecraft:");
                let path = format!("{dir}/{version}/data/minecraft/{}/{name}.json", registry.trim_start_matches("minecraft:"));
                let mut there = crate::world::worldgen::structure::template::json_to_nbt(&serde_json::from_slice(&std::fs::read(&path).expect(&path)).unwrap());
                if let Tag::Compound(c) = &mut there {
                    ["features", "carvers", "spawners", "spawn_costs", "creature_spawn_probability", "monster_spawn_light_level"].iter().for_each(|k| drop(c.remove(k)));
                }
                differ(&format!("{version} {registry} {name}"), e.get("element").unwrap(), &there);
            }
        }
    }
}

/// A creative client before 1.20.5 sends back the tag it was sent: the stack is what it was,
/// whatever of it had no place in a tag.
#[test]
fn tags_come_back_as_what_they_were() {
    let stacks = [
        "grass_block",
        "diamond_pickaxe[damage=5,enchantments={efficiency:3},repair_cost=2,unbreakable={}]",
        "stone[custom_name={text:a,color:red},lore=[b,{translate:block.minecraft.stone}]]",
        "leather_boots[dyed_color=1193046,trim={material:gold,pattern:coast}]",
        "copper_axe[damage=3]",
        "mace[enchantments={density:2,unbreaking:1}]",
        "poplar_log",
        "potion[potion_contents={potion:strong_swiftness,custom_color:7,custom_effects:[{id:speed,amplifier:2,duration:40}]}]",
        "potion[potion_contents=wind_charged]",
        "suspicious_stew[suspicious_stew_effects=[{id:night_vision,duration:9}]]",
        "white_shulker_box[container=[{slot:3,item:{id:poplar_log,count:7}},{slot:9,item:{id:bow,count:1,components:{damage:4}}}]]",
        "red_banner[banner_patterns=[{pattern:cross,color:lime},{pattern:flow,color:blue}]]",
        "shield[base_color=red,banner_patterns=[{pattern:bricks,color:white}]]",
        "player_head[profile={name:Friend,properties:[{name:textures,value:\"eA==\"}]}]",
        "written_book[written_book_content={title:T,author:A,generation:1,pages:[{text:x,color:red}]}]",
        "writable_book[writable_book_content={pages:[one,two]}]",
        "firework_rocket[fireworks={flight_duration:2,explosions:[{shape:star,colors:[1,2],has_trail:true}]}]",
        "tropical_fish_bucket[tropical_fish/pattern=betty,tropical_fish/base_color=red,tropical_fish/pattern_color=lime]",
        "stone[custom_data={a:1b,b:{c:[1,2]}},max_stack_size=5,item_model=\"a:b\"]",
        "compass[lodestone_tracker={target:{pos:[I;1,2,3],dimension:overworld},tracked:false}]",
        "bundle[bundle_contents=[{id:stone,count:3}]]",
    ];
    for v in protocols().filter(|&p| p < V1_20_5) {
        let t = of(v).unwrap();
        for text in stacks {
            let mut s = crate::command::args::item_stack(text).unwrap_or_else(|_| panic!("{text}"));
            s.count = 2;
            let mut b = Vec::new();
            items::stack(t, &s, &mut b);
            let mut r = Reader::new(&b);
            assert_eq!(items::read(t, &mut r, false).unwrap(), s, "{v} {text}");
            assert_eq!(r.remaining(), 0, "{v} {text}");
            // Something the client itself changed counts, on what the item really is.
            let mut r = Reader::new(&b);
            r.skip(1).unwrap();
            let id = r.var().unwrap();
            r.skip(1).unwrap();
            let mut tag = tags::read_tag(t, &mut r).unwrap().unwrap_or_default();
            tag.insert("RepairCost", Tag::Int(9));
            let mut b = Vec::new();
            b.bool(true);
            b.var(id);
            b.u8(1);
            nbt(t, &Tag::Compound(tag), &mut b);
            let now = items::read(t, &mut Reader::new(&b), false).unwrap();
            assert_eq!((now.id, now.component("repair_cost")), (s.id, Some(&Tag::Int(9))), "{v} {text}");
        }
    }
}

/// What says which armour a mob of a plugin's wears (`plugin::worn`) names none whose picture a version has not.
#[test]
fn copper_armour_is_drawn_where_it_is_there() {
    let mut look = crate::nbt::Compound::new();
    look.insert("strings", Tag::List(8, ["minecraft:copper", "minecraft:iron"].map(|s| Tag::String(s.into())).into()));
    let mut s = crate::command::args::item_stack("stone").unwrap_or_else(|_| panic!("no stone"));
    s.set_component("custom_model_data", Tag::Compound(look));
    let words = |protocol: i32| {
        let c = items::components(tables::of(protocol).unwrap(), &s, Some(s.id));
        let words = c.get("minecraft:custom_model_data").and_then(Tag::as_compound).and_then(|c| c.get("strings")).and_then(Tag::as_list).unwrap();
        words.iter().map(|w| w.as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    assert_eq!((words(V1_21_6), words(V1_21_9)), (vec![String::new(), "minecraft:iron".into()], vec!["minecraft:copper".into(), "minecraft:iron".into()]));
}

/// Pictures of items on the buttons of plugins' forms: every version finds them where it has them,
/// and is not sent to look for one that came later.
#[test]
fn pictures_of_items_in_texts() {
    use crate::plugin::pictured::Picture;
    let shown = |protocol: i32, item: &str| {
        let mut v = Picture::Item(format!("minecraft:{item}")).java().unwrap();
        text::turn(tables::of(protocol).unwrap(), &mut v);
        let Tag::Compound(c) = v else { unreachable!() };
        ["atlas", "sprite"].map(|k| c.str(k).map(|s| s.trim_start_matches("minecraft:").to_string()))
    };
    let at = |atlas: &str, sprite: &str| [Some(atlas.to_string()), Some(sprite.to_string())];
    let nothing = [None, None];
    assert_eq!(shown(V26_3, "diamond"), at("items", "item/diamond"));
    assert_eq!(shown(V1_21_11, "diamond"), at("items", "item/diamond"));
    assert_eq!(shown(V1_21_9, "diamond"), at("blocks", "item/diamond"));
    assert_eq!(shown(V1_21_9, "oak_planks"), at("blocks", "block/oak_planks"));
    assert_eq!(shown(V1_21_6, "diamond"), nothing);
    // Beds got pictures with 26.2, and two pillars other names.
    assert_eq!(shown(V26_2, "red_bed"), at("blocks", "block/red_bed_head_up"));
    assert_eq!(shown(V26_1, "red_bed"), nothing);
    assert_eq!(shown(V26_2, "quartz_pillar"), at("blocks", "block/quartz_pillar_side"));
    assert_eq!(shown(V26_1, "quartz_pillar"), at("blocks", "block/quartz_pillar"));
    // An item that a version does not have.
    let (new, id) = (0..crate::data::items::ITEMS.len() as i32)
        .map(|i| (crate::data::items::item(i as u16).name, i))
        .find(|&(_, i)| tables::of(V1_21_9).unwrap().exact("item", i).is_none())
        .unwrap();
    assert_eq!(shown(V1_21_9, new), nothing, "{new} ({id})");
}

/// What Velocity is asked while a player logs in, and its answer, which both have the same form in all versions.
#[test]
fn a_proxy_is_asked_in_every_version() {
    use crate::java::packets::{cb, sb};
    for protocol in protocols() {
        let mut o = Older::new(protocol).unwrap();
        let mut asked = bytes(|b| b.var(cb::LOGIN_QUERY));
        crate::net::proxy::question(&mut asked, 1);
        assert_eq!(o.outgoing(&asked), [asked.clone()], "{protocol}");
        o.incoming(2, &[1, 0]).unwrap();
        assert_eq!(o.waiting.pop_front(), Some((sb::LOGIN_QUERY_ANSWER, vec![1, 0])), "{protocol}");
    }
}

/// A client that goes back to the configuration: it is told in that state's words at once, and says
/// things of play until it answers.
#[test]
fn a_client_starts_over() {
    use crate::java::packets::{cb, sb};
    for protocol in protocols().filter(|&p| p >= V1_20_2) {
        let mut o = Older::new(protocol).unwrap();
        (o.out, o.inn, o.filled) = (Phase::Play, Phase::Play, true);
        o.kinds.insert(5, 1);
        o.grows_from(77);
        let seed = o.seed;
        let mut b = Vec::new();
        b.var(cb::START_CONFIGURATION);
        let out = o.outgoing(&b);
        assert_eq!(out.len(), 1, "{protocol}");
        assert_eq!(Reader::new(&out[0]).var().unwrap(), o.t.outgoing(Phase::Play, cb::START_CONFIGURATION).unwrap());
        assert!(o.out == Phase::Configuration && o.inn == Phase::Play && !o.filled && o.kinds.is_empty() && o.seed == seed, "{protocol}");
        let theirs = |phase, ours| (0..200).find(|&n| o.t.incoming(phase, n) == Some(ours)).unwrap();
        let (alive, ack, finish) = (theirs(Phase::Play, sb::KEEP_ALIVE), theirs(Phase::Play, sb::CONFIGURATION_ACKNOWLEDGED), theirs(Phase::Configuration, sb::CFG_FINISH));
        o.incoming(alive, &[0; 8]).unwrap();
        o.incoming(ack, &[]).unwrap();
        o.incoming(finish, &[]).unwrap();
        let said: Vec<i32> = o.waiting.iter().map(|w| w.0).collect();
        assert_eq!(said, [sb::KEEP_ALIVE, sb::CONFIGURATION_ACKNOWLEDGED, sb::CFG_FINISH], "{protocol}");
        assert_eq!(o.inn, Phase::Play);
    }
}

/// Whatever a client says, it is understood or refused, and soon: stacks with anything in
/// their tags and components, and packets that end too early or go on for too long.
#[test]
fn anything_clients_say_is_taken_or_refused() {
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self, n: usize) -> usize {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as usize % n
        }
        fn number(&mut self) -> f64 {
            [0.0, 1.0, -1.0, 7.0, 255.0, 1e9, -1e9, 1e300, f64::NAN, f64::INFINITY, i64::MIN as f64][self.roll(11)]
        }
        fn text(&mut self) -> String {
            let some = [
                "", "stone", "minecraft:banner", "chest", "minecraft:zombie", "é", ":", "{", "[]", "stone[a=b]{c:1}", "é]a[b}ü{", "stone}{", "x]y[", "{\"text\":\"a\"}",
                "{\"translate\":\"a\",\"with\":[1,{}]}", "\"", "§k", "minecraft:sharpness", "generic.armor", "dust 1 2 3 4 5 6 7", "item é{", "00000000-0000-0000-0000-000000000000",
                "eyJ0ZXh0dXJlcyI6e319", "strong_healing", "mainhand", "\0", "💥💥",
            ];
            some[self.roll(some.len())].to_string()
        }
        fn tag(&mut self, deep: usize) -> Tag {
            match self.roll(if deep == 0 { 10 } else { 16 }) {
                0 => Tag::Byte(self.number() as i8),
                1 => Tag::Short(self.number() as i16),
                2 | 3 => Tag::Int(self.number() as i32),
                4 => Tag::Long(self.number() as i64),
                5 => Tag::Float(self.number() as f32),
                6 => Tag::Double(self.number()),
                7 => Tag::IntArray((0..self.roll(6)).map(|_| self.number() as i32).collect()),
                8 | 9 => Tag::String(self.text()),
                10 | 11 => crate::world::datafix::walk::list((0..self.roll(4)).map(|_| Tag::Compound(self.fields(deep - 1))).collect()),
                12 => crate::world::datafix::walk::list((0..self.roll(4)).map(|_| Tag::String(self.text())).collect()),
                _ => Tag::Compound(self.fields(deep - 1)),
            }
        }
        /// Names that mean something in a stack's tag, with anything in them.
        fn fields(&mut self, deep: usize) -> Compound {
            const NAMES: &str = "id Count tag Slot display Name Lore color LocName MapColor Damage RepairCost Unbreakable HideFlags CustomModelData BlockStateTag \
                EntityTag BlockEntityTag Items Enchantments StoredEnchantments lvl CanDestroy CanPlaceOn AttributeModifiers AttributeName UUID Amount Operation Trim \
                Charged ChargedProjectiles map Decorations type x z rot pages filtered_pages title author generation resolved filtered_title effects DebugProperty \
                instrument Recipes BucketVariantTag Variant LodestonePos LodestoneTracked LodestoneDimension Fireworks Explosions Flight Explosion Type Colors FadeColors \
                Trail Flicker SkullOwner Id Name Properties textures Value Signature Potion CustomPotionColor custom_potion_effects amplifier duration Lock LootTable \
                LootTableSeed note_block_sound bees sherds item patterns Pattern Color Base front_text messages SpawnData SpawnPotentials entity Command profile \
                flint:is components count minecraft:custom_data minecraft:lore minecraft:profile";
            let names: Vec<&str> = NAMES.split_whitespace().collect();
            Compound::of((0..self.roll(9)).map(|_| (names[self.roll(names.len())].to_string(), self.tag(deep))).collect())
        }
    }
    let of = |t: &'static Tables, d: &mut Dice, b: &mut Vec<u8>| {
        if t.protocol < V1_20_5 {
            b.bool(true);
            b.var(d.roll(1400) as i32);
            b.u8([1, 64, 127, 200][d.roll(4)]);
            let from = b.len();
            crate::nbt::write_network(&Tag::Compound(d.fields(5)), b);
            if t.protocol < V1_20_2 {
                b.splice(from + 1..from + 1, [0, 0]);
            }
            return;
        }
        b.var([1, 64, 99, 1000][d.roll(4)]);
        b.var(d.roll(1500) as i32);
        let n = d.roll(4) as i32;
        b.var(n);
        b.var(d.roll(2) as i32);
        for _ in 0..n {
            b.var(d.roll(100) as i32);
            let mut one = Vec::new();
            match d.roll(3) {
                0 => (0..d.roll(20)).for_each(|_| one.push(d.roll(256) as u8)),
                1 => (0..d.roll(20)).for_each(|_| one.push(d.roll(4) as u8)),
                _ => crate::nbt::write_network(&d.tag(4), &mut one),
            }
            if t.protocol >= V1_21_5 && d.roll(2) == 0 {
                b.var(one.len() as i32);
            }
            b.extend(one);
        }
    };
    let rounds = std::env::var("FLINT_ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(3000);
    for t in protocols().filter_map(tables::of) {
        let mut d = Dice(t.protocol as u64);
        let mut o = Older::new(t.protocol).unwrap();
        let (mut good, mut slowest) = (0, std::time::Duration::ZERO);
        for _ in 0..rounds {
            o.inn = [Phase::Play, Phase::Play, Phase::Play, Phase::Configuration][d.roll(4)];
            let (mut b, mut id) = (Vec::new(), d.roll(90) as i32);
            let named = |n| (0..90).find(|&i| t.incoming(Phase::Play, i) == Some(n)).unwrap();
            match d.roll(4) {
                0 => {
                    (o.inn, id) = (Phase::Play, named(sb::SET_CREATIVE_MODE_SLOT));
                    b.extend([0, 36]);
                    of(t, &mut d, &mut b);
                }
                1 if t.protocol < V1_21_5 => {
                    (o.inn, id) = (Phase::Play, named(sb::CONTAINER_CLICK));
                    b.extend([0, 0, 0, 36, 0, 0, 1, 0, 36]);
                    of(t, &mut d, &mut b);
                    of(t, &mut d, &mut b);
                }
                2 => (0..d.roll(60)).for_each(|_| b.push(d.roll(256) as u8)),
                _ => (0..d.roll(60)).for_each(|_| b.push(d.roll(5) as u8)),
            }
            if d.roll(10) == 0 {
                b.truncate(d.roll(b.len() + 1));
            }
            let at = std::time::Instant::now();
            good += o.incoming(id, &b).is_ok() as usize;
            slowest = slowest.max(at.elapsed());
            o.waiting.clear();
        }
        println!("{}: {good} of {rounds} taken, the slowest in {slowest:?}", t.protocol);
        assert!(good > rounds / 10, "{}: {good}", t.protocol);
    }
}
