//! What the tour itself can show somebody (`shows lines`), and take away again. Nobody else sees any of it.

use flint_plugin::prelude::*;

pub const NAMES: [&str; 21] = [
    "lines",
    "fog",
    "picture",
    "full-picture",
    "mark",
    "compass",
    "waves",
    "lights",
    "flight",
    "shake",
    "closer",
    "totem",
    "guardian",
    "list",
    "bar",
    "toast",
    "book",
    "title",
    "night",
    "rain",
    "border",
];

/// A fog for Bedrock players: red, and near.
const FOG: &str = r##"{"format_version": "1.16.100", "minecraft:fog_settings": {"description": {"identifier": "tour:red"},
"distance": {"air": {"fog_start": 4.0, "fog_end": 24.0, "fog_color": "#C03020", "render_distance_type": "fixed"}}}}"##;

const COLORS: [u32; 8] = [0xffffff, 0xffff00, 0x00ffff, 0x00ff00, 0xff00ff, 0xff0000, 0x0000ff, 0x202020];

pub fn content() -> Content {
    let made = Content::new().pictures().bedrock_file("fogs/tour_red.json", FOG);
    made.glowing_picture("blocks/lava_still", 3, 40).glowing_picture("blocks/lava_flow", 3, 40)
}

/// Bars of eight colours in a white frame, with a cross from corner to corner: whatever is cut off, stretched or of
/// another colour shows.
fn bars(width: usize, height: usize) -> Vec<u32> {
    let pixel = |x: usize, y: usize| {
        let edge = x == 0 || y == 0 || x == width - 1 || y == height - 1;
        let across = x * (height - 1) / (width - 1);
        if edge || across == y || across == height - 1 - y { 0xffffff } else { COLORS[x * 8 / width] }
    };
    (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| pixel(x, y)).collect()
}

/// `start` is where the player stood at first: +z is ahead of them, +x to their left.
pub fn show(p: &Player, start: &Location, what: &str) -> Result<(), Error> {
    let place = |left: f64, up: f64, ahead: f64| start.offset(left, up, ahead);
    let block = |left: f64, up: f64, ahead: f64| place(left, up, ahead).block();
    match what {
        "lines" => {
            // Something for them to be before, behind and in.
            server::fill_blocks(block(-1.0, 0.0, 9.0), block(1.0, 2.0, 9.0), "minecraft:stone")?;
            p.draw(&[
                Drawing::line("line", place(5.0, 0.5, 6.0), place(5.0, 3.5, 6.0)).color(0xff3030),
                Drawing::arrow("arrow", place(4.0, 2.0, 6.0), place(2.0, 2.0, 6.0)).color(0xffff30),
                Drawing::blocks("behind", block(-1.0, 0.0, 11.0), block(1.0, 2.0, 11.0)).color(0x30ff30).through_blocks(),
                Drawing::circle("circle", place(-4.0, 0.1, 6.0), 1.5).color(0x30a0ff),
                Drawing::ball("ball", place(-8.0, 2.0, 10.0), 1.5).color(0xff60ff),
                Drawing::text("words", place(0.0, 3.6, 9.0), "Words over the wall"),
            ])
        }
        "fog" => p.set_fogs(&["tour:red"]),
        "picture" => {
            // (Here a pixel says how solid it is, too.)
            let pixels = bars(64, 48).into_iter().map(|p| p | 0xff00_0000).collect();
            let picture = ScreenPicture { width: 64, height: 48, pixels, corner: ScreenCorner::TopRight, x: 4, y: 4 };
            server::show_picture(p.id, "bars", &picture)
        }
        "full-picture" => server::show_full_picture(p.id, &FullPicture { width: 160, height: 90, scale: 2, pixels: bars(160, 90) }),
        "mark" => p.set_mark("tour", &Mark::at(block(12.0, 2.0, 20.0)).color(0xff8000)),
        "compass" => {
            p.set_compass(Some(block(12.0, 0.0, 20.0)));
            Ok(())
        }
        "waves" => {
            let mut seas = Vec::new();
            for chunk in start.dimension.chunks((start.x as i32 - 16, 16), (start.x as i32 + 15, 31)) {
                let height = |i: i32| ((i % 16 + i / 16) as f64 * std::f64::consts::TAU / 16.0).sin() * 7.0;
                seas.push(ShownSea { chunk, y: start.y as i32 - 1, heights: (0..256).map(|i| height(i) as i8).collect() });
            }
            p.show_sea(&seas)
        }
        "lights" => p.show_lights([(block(-6.0, 0.0, 7.0), 15), (block(0.0, 0.0, 7.0), 11), (block(6.0, 0.0, 7.0), 8)]),
        "flight" => {
            let at = |left: f64, up: f64, ahead: f64| place(left, up, ahead).facing(place(0.0, 1.0, 8.0).point());
            p.fade_screen(0, 10, 10, 10);
            p.move_camera(&[
                CameraShot::cut(&at(-10.0, 6.0, 0.0)).stay(20),
                CameraShot::fly(&at(-10.0, 6.0, 18.0), 60),
                CameraShot::fly(&at(10.0, 4.0, 18.0), 60),
                CameraShot::fly(&at(0.0, 1.62, 0.0), 60),
            ])
        }
        "shake" => {
            p.shake_camera(0.5, 60);
            Ok(())
        }
        "closer" => {
            _ = server::set_zoom(p.id, 2.0, 20);
            Ok(())
        }
        "totem" => {
            p.show_screen_effect(ScreenEffect::Totem);
            Ok(())
        }
        "guardian" => {
            p.show_screen_effect(ScreenEffect::ElderGuardian);
            Ok(())
        }
        "list" => {
            p.set_sidebar("§6The tour", &["§aGreen", "§cRed", "A longer line of this list", "", "§lBold"]);
            Ok(())
        }
        "bar" => {
            p.set_boss_bar("tour", &BossBar::new("Half full, green, in ten parts", 0.5).color(BarColor::Green).style(BarStyle::Notched10));
            Ok(())
        }
        "toast" => p.show_toast(&Toast::new("The tour").message("A note that comes and goes").icon("minecraft:cake")),
        "book" => p.show_book(&Book::new("The tour", "Flint").page("The first page.\n\n§4Red words.").page("The second page.")),
        "title" => {
            p.send_title("§bA title", "and what is under it");
            Ok(())
        }
        "night" => {
            _ = server::set_player_time(p.id, Some(PlayerTime { ticks: 18_000, moving: false }));
            Ok(())
        }
        "rain" => {
            _ = server::set_player_weather(p.id, Some(Weather::Rain));
            Ok(())
        }
        "border" => p.set_border(Some(Border::around(start.x, start.z + 6.0, 16.0))),
        _ => Err(format!("nothing is called {what}").into()),
    }
}

/// All of it is gone.
pub fn undo(p: &Player) {
    p.erase_all();
    let _ = p.set_fogs(&[]);
    _ = server::hide_picture(p.id, "bars");
    _ = server::hide_full_picture(p.id);
    p.remove_mark("tour");
    p.set_compass(None);
    p.show_real_blocks();
    let _ = p.show_lights([]);
    p.release_camera();
    p.shake_camera(0.0, 0);
    _ = server::set_zoom(p.id, 1.0, 0);
    p.clear_sidebar();
    p.remove_boss_bar("tour");
    _ = server::set_player_time(p.id, None);
    _ = server::set_player_weather(p.id, None);
    let _ = p.set_border(None);
}
