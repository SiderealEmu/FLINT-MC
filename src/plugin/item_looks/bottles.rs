//! Bottles in a colour of their own: `potion[potion_contents={custom_color:7561558,custom_effects:[…]}]`. Bedrock's game draws a
//! potion by which of its own it is, and one that is none of them as a bottle of water. So where players on Bedrock get a pack
//! anyway, such a bottle is an item with a look of its own there, like those that resource packs make.

use super::Looks;
use crate::bedrock::potion_of;
use crate::data::items;
use crate::game::{ItemStack, effect};
use crate::nbt::{Compound, Tag};

const BOTTLES: [&str; 3] = ["potion", "splash_potion", "lingering_potion"];

/// A colour stands for another one when it is no further from it than this, and nearer than water is.
const NEAR: i32 = 120;
const WATER: Colour = [56, 93, 198];

type Colour = [u8; 3];

/// The colour of what is in a bottle, if Bedrock's game has no potion that looks so. (`PotionContents.getColor`)
pub fn colour(s: &ItemStack) -> Option<Colour> {
    let contents = s.component("potion_contents")?;
    if !BOTTLES.contains(&s.info().name) {
        return None;
    }
    let said = contents.as_compound().and_then(|c| c.get("custom_color")).and_then(Tag::as_i64).map(|c| c as u32);
    let mixed = || {
        let seen: Vec<(u8, u8)> = effect::potion_effects(Some(contents), 1.0).iter().filter(|e| e.particles).map(|e| (e.id, e.amplifier)).collect();
        potion_of(s).is_none().then(|| effect::mix_color(&seen)).flatten()
    };
    let [_, r, g, b] = said.or_else(mixed)?.to_be_bytes();
    Some([r, g, b])
}

/// Bottles as plugins may fill them while they run, which nobody knows beforehand: in the colours of the effects.
pub fn usual() -> Vec<ItemStack> {
    let mut colours: Vec<Colour> = Vec::new();
    for id in 0..effect::COUNT as u8 {
        let [_, r, g, b] = effect::color(id).to_be_bytes();
        if colours.iter().all(|c| apart(*c, [r, g, b]) > NEAR / 4) {
            colours.push([r, g, b]);
        }
    }
    let filled = |name: &str, [r, g, b]: Colour| {
        let mut s = ItemStack::new(items::item_id(name)?, 1);
        let colour = Tag::Int(i32::from_be_bytes([0, r, g, b]));
        s.set_component("potion_contents", Tag::Compound(Compound::of(vec![("custom_color".into(), colour)])));
        Some(s)
    };
    BOTTLES.iter().flat_map(|name| colours.iter().filter_map(|c| filled(name, *c))).collect()
}

/// How far two colours are from one another.
fn apart(a: Colour, b: Colour) -> i32 {
    let far: i32 = a.iter().zip(b).map(|(a, b)| (i32::from(*a) - i32::from(b)).pow(2)).sum();
    far.isqrt()
}

impl Looks {
    /// The look of a bottle whose colour the game has no potion of.
    pub(super) fn bottle(&self, s: &ItemStack) -> Option<u16> {
        let have = self.bottles.get(&s.id)?;
        let colour = colour(s)?;
        let nearest = have.iter().min_by_key(|(c, look)| (apart(*c, colour), *look))?;
        (apart(nearest.0, colour) <= NEAR.min(apart(WATER, colour))).then_some(nearest.1)
    }
}
