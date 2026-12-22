//! Raises the sea of new land to y 100: a world of islands. It changes one number in the
//! overworld's noise settings and leaves the rest to vanilla (or to other plugins).

use flint_plugin::prelude::*;

struct Flood;

impl Plugin for Flood {
    fn enable() -> Result<Self, String> {
        Ok(Flood)
    }

    fn content() -> Content {
        Content::new().merge_world_file("minecraft/worldgen/noise_settings/overworld.json", r#"{"sea_level": 100}"#)
    }
}

flint_plugin::export!(Flood);
