//! `/source`: where the source code of this server is. Whoever lets people play on a changed Flint
//! has to offer them its source (section 13 of the license), and this is that offer, for players of
//! both editions. A changed version names its own address as `repository` in `Cargo.toml`.

use super::commands::Origin;
use super::*;
use crate::command::tree::Extra;

const ADDRESS: &str = env!("CARGO_PKG_REPOSITORY");

/// The command, for everybody.
pub(super) fn extra() -> Extra {
    Extra { name: "source".into(), level: 0, description: "Where the source code of this server is".into(), shown: true, forms: Default::default() }
}

impl Sim {
    /// Run `/source`. False when `line` is something else.
    pub(super) fn try_source(&mut self, origin: Origin, line: &str) -> bool {
        if line.strip_prefix('/').unwrap_or(line).trim() != "source" {
            return false;
        }
        let text = concat!("This server runs Flint ", env!("CARGO_PKG_VERSION"), ", free software under the GNU AGPL, version 3. Its source code: ");
        self.send_to(origin, Text::plain(text).append(Text::plain(ADDRESS).color("aqua").open_url(ADDRESS)));
        true
    }
}
