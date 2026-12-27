//! Data of entities in plain words (`plugin_mob_words`).

use super::environment_tests::join;
use super::plugins::parse_snbt;
use super::redstone_tests::sim;
use super::*;
use crate::nbt::Compound;
use crate::plugin::{self as pl, Host};

fn at(x: f64) -> pl::Location {
    pl::Location { dimension: pl::Dimension::Overworld, x, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 }
}

fn turned(kind: &str, data: &str) -> Compound {
    let mut nbt = parse_snbt(data).unwrap();
    super::plugin_mob_words::in_the_games_words(kind, &mut nbt).unwrap();
    nbt
}

#[test]
fn plain_words_are_the_games() {
    for (kind, plain, games) in [
        ("zombie", "{name:'Boss',noAi:1b,silent:1b,persistent:1b}", "{CustomName:'Boss',NoAI:1b,Silent:1b,PersistenceRequired:1b}"),
        ("zombie", "{custom_name:'Boss',nameVisible:1b,ai:0b,gravity:1b}", "{CustomName:'Boss',CustomNameVisible:1b,NoAI:1b,NoGravity:0b}"),
        ("cow", "{baby:1b,velocity:{x:1,y:0.5}}", "{IsBaby:1b,Age:-24000,Motion:[1.0d,0.5d,0.0d]}"),
        ("cow", "{baby:0b}", "{IsBaby:0b}"),
        ("sheep", "{color:'red'}", "{Color:14b}"),
        ("slime", "{size:3}", "{Size:3}"),
        ("experience_orb", "{value:50}", "{Value:50s}"),
        ("experience_orb", "{amount:100000d}", "{Value:32767s}"),
        ("text_display", "{text:'Hi',seeThrough:1b,lineWidth:300,glowColorOverride:5}", "{text:'Hi',see_through:1b,line_width:300,glow_color_override:5}"),
        ("block_display", "{block_state:'oak_log[axis=x]'}", "{block_state:{id:'minecraft:oak_log',properties:{axis:'x'}}}"),
        ("falling_block", "{BlockState:'sand',Time:1}", "{BlockState:'minecraft:sand',Time:1}"),
        ("item_display", "{item:'diamond'}", "{item:{id:'minecraft:diamond',count:1}}"),
        ("zombie", "{equipment:{hand:'iron_sword',helmet:{id:'stone'}}}", "{equipment:{mainhand:{id:'minecraft:iron_sword',count:1},head:{id:'stone'}}}"),
        ("zombie", "{ai:false,glowing:true,effects:[{id:'speed'}]}", "{NoAI:1b,Glowing:1b,active_effects:[{id:'speed'}]}"),
        (
            "firework_rocket",
            "{colors:['red','#ffcc00',5],fade:'white',shape:'star',trail:true,twinkle:false,power:2,silent:1b}",
            "{Silent:1b,FireworksItem:{id:'minecraft:firework_rocket',count:1,components:{'minecraft:fireworks':{flight_duration:2b,explosions:[{colors:[I;11743532,16763904,5],fade_colors:[I;15790320],shape:'star',has_trail:1b,has_twinkle:0b}]}}},LifeTime:35}",
        ),
        (
            "firework_rocket",
            "{explosions:[{color:'light_blue',shape:'BALL_LARGE'},{}],flight:0}",
            "{FireworksItem:{id:'minecraft:firework_rocket',count:1,components:{'minecraft:fireworks':{flight_duration:0b,explosions:[{colors:[I;6719955],shape:'large_ball'},{shape:'small_ball',colors:[I;15790320]}]}}},LifeTime:0}",
        ),
        ("firework_rocket", "{LifeTime:20}", "{LifeTime:20}"),
        // What is the game's own stays, and so does what nobody knows.
        ("creeper", "{Fuse:5s,powered:1b,Health:3f,data:{name:'x'}}", "{Fuse:5s,powered:1b,Health:3f,data:{name:'x'}}"),
        ("tnt", "{fuse:60s}", "{fuse:60s}"),
        ("painting", "{variant:'kebab',facing:2b}", "{variant:'kebab',facing:2b}"),
    ] {
        assert_eq!(turned(kind, plain), parse_snbt(games).unwrap(), "{plain}");
    }
    // (Before the start nobody can say what items plugins have.)
    let mut early = parse_snbt("{silent:1b,scale:2,equipment:{hand:'iron_sword',head:'crown',feet:'b:shoes'}}").unwrap();
    super::plugin_mob_words::before_the_start("gems", "cow", &mut early).unwrap();
    let worn = "{mainhand:{id:'minecraft:iron_sword',count:1},head:{id:'gems:crown',count:1},feet:{id:'b:shoes',count:1}}";
    assert_eq!(early, parse_snbt(&format!("{{Silent:1b,equipment:{worn},attributes:[{{id:'minecraft:scale',base:2.0d}}]}}")).unwrap());
    let mut wrong = parse_snbt("{equipment:{hand:'iron_swrod'}}").unwrap();
    assert!(super::plugin_mob_words::in_the_games_words("zombie", &mut wrong).is_err_and(|e| e.contains("iron_sword")));
    for (data, says) in [
        ("{colors:['rde']}", "is not a colour"),
        ("{explosions:[{colour:'red',size:3}]}", "size means nothing"),
        ("{shape:'heart'}", "small_ball, large_ball"),
        ("{explosions:3}", "is a list"),
    ] {
        let mut wrong = parse_snbt(data).unwrap();
        assert!(super::plugin_mob_words::in_the_games_words("firework_rocket", &mut wrong).is_err_and(|e| e.contains(says)), "{data}");
    }
}

#[test]
fn a_boss_has_the_health_it_was_given() {
    let mut s = sim("mob-words");
    let _player = join(&mut s, [0.5, -60.0, 0.5]);
    let boss = Host::spawn_entity(&mut *s, "zombie", at(4.5), Some("{name:'Boss',health:200,scale:2,noAi:1b}")).unwrap();
    let seen = s.api_entity(boss).unwrap();
    assert_eq!((seen.health, seen.max_health, seen.name.as_deref()), (200.0, 200.0, Some("Boss")));
    assert_eq!(s.attr_value(boss, "minecraft:scale"), Some(2.0));
    // As vanilla has it: no more than it can have.
    let plain = Host::spawn_entity(&mut *s, "zombie", at(6.5), Some("{Health:200f}")).unwrap();
    assert_eq!(s.api_entity(plain).map(|e| (e.health, e.max_health)), Some((20.0, 20.0)));
    let half = Host::spawn_entity(&mut *s, "zombie", at(8.5), Some("{health:10}")).unwrap();
    assert_eq!(s.api_entity(half).map(|e| (e.health, e.max_health)), Some((10.0, 20.0)));
    Host::merge_entity_data(&mut *s, half, "{maxHealth:50,name:'Bob'}").unwrap();
    assert_eq!(s.api_entity(half).map(|e| (e.health, e.max_health, e.name)), Some((50.0, 50.0, Some("Bob".into()))));
    Host::merge_entity_data(&mut *s, half, "{health:5}").unwrap();
    assert_eq!(s.api_entity(half).map(|e| (e.health, e.max_health)), Some((5.0, 50.0)));
}

#[test]
fn tags_are_the_ones_commands_find() {
    let mut s = sim("mob-tags");
    let (player, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let cow = Host::spawn_entity(&mut *s, "cow", at(4.5), None).unwrap();
    let arrow = Host::spawn_entity(&mut *s, "arrow", at(6.5), None).unwrap();
    for id in [player, cow, arrow] {
        assert_eq!([Host::add_entity_tag(&mut *s, id, "red"), Host::add_entity_tag(&mut *s, id, "red")], [Ok(true), Ok(false)]);
        assert!(Host::has_entity_tag(&mut *s, id, "red") && !Host::has_entity_tag(&mut *s, id, "re"));
        assert_eq!(Host::entity_tags(&mut *s, id), ["red"]);
    }
    let found = |s: &mut Sim| {
        let mut found: Vec<i32> = Host::select(&mut *s, "@e[tag=red]", at(0.5), None).unwrap().iter().map(|e| e.id).collect();
        found.sort();
        found
    };
    let mut all = vec![player, cow, arrow];
    all.sort();
    assert_eq!(found(&mut s), all);
    assert_eq!([Host::remove_entity_tag(&mut *s, cow, "red"), Host::remove_entity_tag(&mut *s, cow, "red")], [true, false]);
    all.retain(|id| *id != cow);
    assert_eq!(found(&mut s), all);
    for i in 1..=1024 {
        assert_eq!(Host::add_entity_tag(&mut *s, cow, &format!("t{i}")), Ok(true));
    }
    assert!(Host::add_entity_tag(&mut *s, cow, "one.more").is_err_and(|e| e.contains("1024")));
    // Nobody is there.
    assert_eq!((Host::add_entity_tag(&mut *s, 9999, "red"), Host::entity_tags(&mut *s, 9999)), (Ok(false), vec![]));
}
