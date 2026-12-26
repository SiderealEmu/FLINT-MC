use super::*;
use crate::nbt::Compound;
use crate::plugin::content::tests::with_content;
use crate::plugin::content::{Declared, Registry, check};
use crate::plugin::{PackEdition, PackFile};
use crate::text::Text;
use serde_json::json;

const RED: [u8; 4] = [255, 0, 0, 255];

/// A picture with something in its first columns and rows only.
fn filled(w: u32, h: u32, wide: u32, high: u32) -> Vec<u8> {
    let mut image = Image::new(w, h);
    (0..wide * high).for_each(|i| image.set(i % wide, i / wide, RED));
    image.encode_png()
}

fn packs(files: &[(&str, Vec<u8>)]) -> Extra {
    let mut packs = Extra::default();
    packs.java.extend(files.iter().map(|(path, bytes)| (format!("assets/{path}"), bytes.clone())));
    packs
}

fn font(providers: Json) -> Vec<u8> {
    json!({ "providers": providers }).to_string().into_bytes()
}

fn bitmap(file: &str, height: i32, ascent: i32, chars: &[&str]) -> Json {
    json!({ "type": "bitmap", "file": file, "height": height, "ascent": ascent, "chars": chars })
}

fn made(packs: &mut Extra, icons: u32) -> Fonts {
    make(packs, 0xe300..0xe300 + icons, &BTreeSet::new(), &|_| None).expect("there are fonts")
}

fn written(fonts: &Fonts, text: &str, font: &str) -> String {
    let mut out = String::new();
    fonts.write(text, Some(font), &mut out);
    settle(&mut out);
    out
}

/// What is seen of a character: how wide and high, and how far above the bottom of its place it begins.
fn seen(packs: &Extra, c: char) -> (u32, u32, u32) {
    let page = Image::decode_png(&packs.bedrock[&format!("font/glyph_{:02X}.png", c as u32 >> 8)]).unwrap();
    let side = page.w / 16;
    let (x, y) = (c as u32 % 16 * side, c as u32 / 16 % 16 * side);
    let has = |i: u32, j: u32| page.get(x + i, y + j)[3] > 0;
    let wide = (0..side).filter(|&i| (0..side).any(|j| has(i, j))).max().unwrap() + 1;
    let rows: Vec<u32> = (0..side).filter(|&j| (0..side).any(|i| has(i, j))).collect();
    (wide, rows.len() as u32, side - 1 - rows[rows.len() - 1])
}

#[test]
fn pictures_in_fonts_are_as_large_as_on_java() {
    let letters = ["ABCDEFGHIJKLMNOPQRSTUVWXYZ"];
    let mut packs = packs(&[
        (
            "cool/font/icons.json",
            font(json!([
                bitmap("cool:font/coin.png", 8, 7, &["a"]),
                bitmap("cool:font/tall.png", 24, 20, &["b"]),
                bitmap("cool:font/shop.png", 176, 13, &["c"]),
                bitmap("cool:font/small.png", 5, 5, &letters),
                bitmap("cool:font/coin.png", 16, 15, &["aA"]),
                { "type": "space", "advances": { "-": -9, "+": 9, " ": 3 } },
                { "type": "reference", "id": "cool:more" },
                { "type": "reference", "id": "cool:icons" },
            ])),
        ),
        ("cool/font/more.json", font(json!([bitmap("cool:font/high.png", 16, 16, &["d"])]))),
        ("cool/textures/font/coin.png", filled(16, 16, 12, 16)),
        ("cool/textures/font/tall.png", filled(32, 48, 32, 48)),
        ("cool/textures/font/shop.png", filled(176, 176, 176, 176)),
        ("cool/textures/font/small.png", filled(130, 5, 130, 5)),
        ("cool/textures/font/high.png", filled(16, 16, 4, 4)),
    ]);
    let fonts = made(&mut packs, 0);
    let signs: Vec<char> = written(&fonts, "abd", "cool:icons").chars().collect();
    assert!(signs.len() == 3 && signs.iter().all(|c| is_private(*c)), "{signs:?}");
    // Half as many pixels as it has, and as many as it is high on Java.
    assert_eq!(seen(&packs, signs[0]), (6, 8, 0));
    assert_eq!(seen(&packs, signs[1]), (16, 24, 0));
    // Only its uppermost rows have something in them, twelve above the line, and so high it does not go.
    assert_eq!(seen(&packs, signs[2]), (4, 4, MOST_ABOVE));
    // An alphabet has the game's own letters, whatever comes after it. What fills a menu leaves room.
    assert_eq!(written(&fonts, "A B", "cool:icons"), "A B");
    assert_eq!(written(&fonts, "A-c+B§ay", "cool:icons"), format!("A{}B§ay", " ".repeat(40)));
    assert_eq!(written(&fonts, "A--c---------------------B", "cool:icons"), "AB");
    // Other fonts say nothing of these.
    assert_eq!(written(&fonts, "a", "cool:nothing"), "a");
    let same = signs[0].to_string();
    assert_eq!((written(&fonts, "a", "cool:icons"), written(&fonts, "d", "cool:more")), (same, signs[2].to_string()));
}

#[test]
fn signs_in_all_texts_keep_their_numbers_where_they_can() {
    let coin = |chars: &str| bitmap("cool:font/coin.png", 9, 8, &[chars]);
    let mut packs = packs(&[
        (
            "minecraft/font/default.json",
            font(json!([
                coin("\u{e205}"),
                bitmap("cool:font/gem.png", 9, 8, &["\u{e301}\u{e001}"]),
                bitmap("cool:font/gem.png", 8, 7, &["\u{e4ff}"]),
                { "type": "space", "advances": { "\u{f801}": -1, "\u{f808}": 8 } },
            ])),
        ),
        ("cool/textures/font/coin.png", filled(9, 9, 9, 9)),
        ("cool/textures/font/gem.png", filled(18, 9, 18, 7)),
    ]);
    // A page that a pack for Bedrock has, and one with a plugin's icons.
    packs.bedrock.insert("font/glyph_E4.png".into(), b"theirs".to_vec());
    let fonts = made(&mut packs, 3);
    let of = |text: &str| written(&fonts, text, DEFAULT).chars().map(|c| c as u32).collect::<Vec<_>>();
    assert_eq!((of("\u{e205}"), of("\u{e4ff}")), (vec![0xe205], vec![0xe4ff]));
    let (gem, button) = (of("\u{e301}")[0], of("\u{e001}")[0]);
    assert!(gem >> 8 == 0xe2 && gem != 0xe205, "{gem:x}");
    // (The same picture is there once.)
    assert_eq!(button, gem);
    assert_eq!(of("a\u{f801}\u{f808}b"), ['a', ' ', ' ', 'b'].map(|c| c as u32));
    assert_eq!(packs.bedrock.keys().map(String::as_str).collect::<Vec<_>>(), ["font/glyph_E2.png", "font/glyph_E4.png"]);
    assert_eq!(packs.bedrock["font/glyph_E4.png"], b"theirs");
}

#[test]
fn texts_for_bedrock_players_have_the_signs() {
    let file = |path: &str, contents: Vec<u8>| ("cool".to_string(), PackFile { edition: PackEdition::Java, path: path.into(), contents });
    let pack_files = vec![
        file("cool/font/icons.json", font(json!([bitmap("cool:font/coin.png", 8, 7, &["a"]), { "type": "space", "advances": { "<": -8, ">": 8 } }]))),
        file("cool/textures/font/coin.png", filled(8, 8, 8, 8)),
    ];
    let content = Registry::build(check(Declared { pack_files, ..Default::default() }), 900).expect("a font is content");
    assert!(content.bedrock_pack().is_some());
    let _content = with_content(content);
    let coin = || Text::from("a").font("cool:icons");
    let sign = coin().to_bedrock_plain();
    assert!(sign.chars().count() == 1 && is_private(sign.chars().next().unwrap()), "{sign:?}");
    // Whatever is within has the font too, unless it says another one.
    let whole = coin().append(Text::from("a")).append(Text::from("a").font("minecraft:default")).append(Text::plain("> a<").font("cool:icons"));
    assert_eq!(whole.to_bedrock_plain(), format!("{sign}{sign}a   {sign}"));
    assert_eq!(whole.color("red").to_bedrock(), format!("§r§c{sign}{sign}a   {sign}§r"));
    // The console and Java's players have the text as it is.
    assert_eq!((coin().to_plain(), coin().to_legacy()), ("a".to_string(), "a".to_string()));
}

/// What a pack paints with, a character for each dot of each colour, would take all the room from others.
#[test]
fn a_font_with_too_many_pictures_is_left_out() {
    let dots: String = (0x4e00..0x4e00 + MOST_IN_A_FONT as u32 + 1).filter_map(char::from_u32).collect();
    let mut packs = packs(&[
        ("cool/font/a.json", font(json!([bitmap("cool:dot.png", 8, 7, &["x"]), bitmap("cool:dots.png", 8, 7, &[&dots])]))),
        ("cool/font/b.json", font(json!([bitmap("cool:dot.png", 8, 7, &["x"])]))),
        ("cool/textures/dot.png", filled(8, 8, 8, 8)),
        ("cool/textures/dots.png", filled(1025, 1, 1025, 1)),
    ]);
    let fonts = made(&mut packs, 0);
    assert_eq!((written(&fonts, "<x一丁>", "cool:a"), written(&fonts, "x", "cool:b")), ("<>".to_string(), "\u{e200}".to_string()));
}

#[test]
fn pictures_that_texts_name_are_signs() {
    let mut packs = packs(&[("cool/textures/item/wand.png", filled(16, 16, 16, 16))]);
    let wanted = [(Some("minecraft:items".to_string()), "cool:item/wand".to_string()), (None, "block/none".to_string())];
    let gui = (Some("gui".to_string()), "hud/heart/full".to_string());
    // (The atlas of the menus has the signs of effects as well, which lie in a folder of their own.)
    let speed = (Some("minecraft:gui".to_string()), "mob_effect/speed".to_string());
    let games = |id: &str| ["gui/sprites/hud/heart/full", "mob_effect/speed"].contains(&id).then(|| filled(9, 9, 9, 5));
    let fonts = make(&mut packs, 0..0, &wanted.into_iter().chain([gui, speed]).collect(), &games).unwrap();
    assert!(fonts.picture(Some("gui"), "mob_effect/speed").is_some());
    let wand = fonts.picture(Some("items"), "cool:item/wand").unwrap();
    assert_eq!(seen(&packs, wand), (8, 8, 0));
    assert!(fonts.picture(Some("minecraft:gui"), "minecraft:hud/heart/full").is_some_and(|c| c != wand));
    assert_eq!((fonts.picture(None, "cool:item/wand"), fonts.picture(None, "block/none")), (None, None));
    // Without fonts and pictures there is nothing to do.
    assert!(make(&mut Extra::default(), 0..0, &BTreeSet::new(), &|_| None).is_none());
}

#[test]
fn a_smaller_picture_is_the_mean_of_it() {
    let mut image = Image::new(3, 2);
    for (i, p) in [[255, 0, 0, 255], [0, 0, 255, 255], [9, 9, 9, 0]].into_iter().enumerate() {
        (0..2).for_each(|y| image.set(i as u32, y, p));
    }
    // One and a half columns each: what nobody sees has no colour.
    let small = sized(&image, 2, 1);
    assert_eq!((small.get(0, 0), small.get(1, 0)), ([170, 0, 85, 255], [0, 0, 255, 85]));
    assert_eq!(sized(&image, 6, 4).get(1, 3), [255, 0, 0, 255]);
}

/// A text as `/tellraw` has it, with a picture in it.
#[test]
fn a_picture_nobody_knows_is_told_by_its_name() {
    let text = Text(crate::nbt::Tag::Compound(Compound::of(vec![
        ("sprite".into(), crate::nbt::Tag::String("item/apple".into())),
        ("atlas".into(), crate::nbt::Tag::String("minecraft:items".into())),
    ])));
    assert_eq!(text.to_bedrock_plain(), "[item/apple@items]");
}
