//! Items as they were before 1.20.5: a number, a count and one tag.

use super::Tables;
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, DecodeError, Put, Reader};

pub fn stack(_t: &'static Tables, _s: &ItemStack, b: &mut Vec<u8>) {
    b.bool(false);
}

pub fn read(_t: &'static Tables, _r: &mut Reader) -> DResult<ItemStack> {
    Err(DecodeError("not yet"))
}

pub fn tag(_t: &'static Tables, _s: &ItemStack, _like: Option<u16>) -> Option<Compound> {
    None
}

pub fn snbt(c: &Compound) -> String {
    crate::command::snbt::to_snbt(&Tag::Compound(c.clone()))
}
