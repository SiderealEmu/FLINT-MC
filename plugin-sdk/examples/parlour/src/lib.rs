//! A parlour: furniture larger than a block, and seats.
//!
//! - A table, a sofa for two, an armchair, a wardrobe that holds items, a clock that tells the
//!   time when it is clicked, a statue three blocks high, and a bed under a quilt.
//! - `/invite`: whoever sits on a sofa asks the nearest creature to sit down beside them.
//!
//! A block takes more places than its own with `CustomBlock::takes`: how far each is from it, as
//! its model stands with its front to the north. It is one block all the same, with one item. The
//! server finds room for it, breaks it as a whole, and tells of its first place in every event, so
//! there is nothing to do for any of that here.

use flint_plugin::color;
use flint_plugin::prelude::*;

const CLOCK: &str = "parlour:clock";
/// How far away a guest may be.
const NEAR: f64 = 8.0;

struct Parlour;

/// A piece of furniture with a model of its own. The picture says what its particles look like.
fn furniture(name: &str, shown: &str, picture: &[u8], hardness: f32) -> CustomBlock {
    CustomBlock::new(name, shown, picture).model(name).turns(BlockTurn::Horizontal).material(BlockMaterial::Wood).hardness(hardness)
}

/// A day has 24,000 ticks and begins at six in the morning.
fn clock_time(ticks: u64) -> String {
    let minutes = (ticks % 24_000) * 60 / 1000 + 6 * 60;
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

impl Parlour {
    /// Whoever sits next to a free seat has the nearest creature that can walk there sit on it.
    fn invite(host: &Player) -> Result<String, String> {
        let at = host.location;
        // (Who sits is a little lower than the seat: the block is the one they are in, or over.)
        let feet = BlockPos::in_dimension(at.dimension, at.x.floor() as i32, at.y.floor() as i32, at.z.floor() as i32);
        let sofa = [feet, feet.offset(0, 1, 0)].into_iter().find(|p| server::sitters(*p).contains(&Some(host.id)));
        let sofa = sofa.ok_or("Sit down first.")?;
        let seat = server::sitters(sofa).iter().position(|who| who.is_none()).ok_or("There is no room beside you.")?;
        let mut guests = server::entities_near(at, NEAR);
        guests.retain(|e| server::mob(e.id).is_some() && server::vehicle(e.id).is_none());
        let far = |e: &Entity| (e.location.x - at.x).hypot(e.location.z - at.z);
        let guest = guests.into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).ok_or("There is nobody here to ask.")?;
        server::sit_down(guest.id, sofa, seat as u32)?;
        Ok(guest.name.unwrap_or_else(|| guest.kind.rsplit(':').next().unwrap_or("guest").replace('_', " ")))
    }
}

impl Plugin for Parlour {
    fn content() -> Content {
        let oak = include_bytes!("../assets/oak.png");
        let walnut = include_bytes!("../assets/walnut.png");
        let cloth = include_bytes!("../assets/cloth.png");
        let brass = include_bytes!("../assets/brass.png");
        let marble = include_bytes!("../assets/marble.png");
        let model = |name: &str, json: &str| CustomModel::new(name, json);
        Content::new()
            .model(model("table", include_str!("../assets/table.json")).texture("wood", oak).texture("cloth", cloth))
            .model(model("sofa", include_str!("../assets/sofa.json")).texture("wood", walnut).texture("cloth", cloth))
            .model(model("armchair", include_str!("../assets/armchair.json")).texture("wood", walnut).texture("cloth", cloth))
            .model(model("wardrobe", include_str!("../assets/wardrobe.json")).texture("wood", walnut).texture("inner", oak).texture("brass", brass))
            .model(
                model("clock", include_str!("../assets/clock.json"))
                    .texture("wood", walnut)
                    .texture("brass", brass)
                    .texture("dial", include_bytes!("../assets/dial.png")),
            )
            .model(model("statue", include_str!("../assets/statue.json")).texture("stone", marble))
            // Two blocks long.
            .block(furniture("table", "Table", oak, 2.0).takes(&[(1, 0, 0)]))
            // Two seats, each over one of its places.
            .block(furniture("sofa", "Sofa", cloth, 1.0).takes(&[(1, 0, 0)]).seat(0.5, 0.45, 0.4).seat(1.5, 0.45, 0.4))
            // One needs no more than a place for a seat.
            .block(furniture("armchair", "Armchair", cloth, 1.0).seat(0.5, 0.45, 0.4))
            // Two blocks high. Its items are in the lower one, and it opens whichever is clicked.
            .block(furniture("wardrobe", "Wardrobe", walnut, 2.5).takes(&[(0, 1, 0)]).holds(BlockHolds::chest(3)))
            .block(furniture("clock", "Clock", walnut, 2.0).takes(&[(0, 1, 0)]))
            // Its own place is the middle one: it reaches one down from there, and one up.
            .block(furniture("statue", "Statue", marble, 3.0).material(BlockMaterial::Stone).takes(&[(0, -1, 0), (0, 1, 0)]))
            // Its foot half and its head half from above: the server makes the rest of them. One sleeps in it
            // as in the game's beds.
            .block(CustomBlock::bed("bed", "Quilted Bed", include_bytes!("../assets/quilt.png"), include_bytes!("../assets/pillow.png")))
    }

    fn enable() -> Result<Self, String> {
        Command::new("invite").description("Ask the nearest creature to sit down beside you").register()?;
        Ok(Parlour)
    }

    fn on_interact(&mut self, player: Player, hand: Hand, _item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
        // (Of the clock's two places, `block` is always the lower one.)
        let clock = block.filter(|at| hand == Hand::MainHand && !player.sneaking && server::block(*at).starts_with(CLOCK));
        let Some(at) = clock else { return Outcome::Allow };
        player.send_action_bar(&format!("It is {}.", clock_time(server::time_of_day(Some(at.dimension)) as u64)));
        _ = server::play_sound("minecraft:block.note_block.hat", at.center(), 0.6, 0.8, None);
        Outcome::Cancel
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        let CommandSender::Player(host) = sender else {
            server::reply("Only somebody who sits can invite a guest.");
            return Outcome::Allow;
        };
        match Parlour::invite(&host) {
            Ok(guest) => server::reply(&format!("{}The {guest} sits down beside you.", color::GREEN)),
            Err(why) => server::reply(&format!("{}{why}", color::RED)),
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Parlour);
