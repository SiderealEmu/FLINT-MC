//! `/recipe give|take` (vanilla `RecipeCommand`).

use super::entity::Tracker;
use super::*;
use crate::game::recipe::recipes;

impl Sim {
    pub(super) fn cmd_recipe(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let give = a.path().get(1) == Some(&"give");
        let targets = self.arg_players(a, "targets", src)?;
        let r = recipes();
        let list: Vec<u16> = match a.get("recipe") {
            Some(Arg::Id(id)) => {
                let short = id.strip_prefix("minecraft:").unwrap_or(id);
                let found = r.by_key.get(id.as_str()).or_else(|| r.by_key.get(short)).or_else(|| r.by_key.get(&format!("minecraft:{short}"))).copied();
                match found {
                    Some(i) if !r.get(i).kind.is_special() => vec![i],
                    _ => return Err(CmdError::tr("argument.resource.not_found", vec![t(id), t("minecraft:recipe")])),
                }
            }
            // `*`: every learnable recipe.
            _ => r.order.iter().copied().filter(|&i| !r.get(i).kind.is_special()).collect(),
        };
        let mut tr = Tracker::new();
        for &id in &targets {
            let Some(p) = self.players.get_mut(&id) else { continue };
            let changed = if give { p.book.add(&list) } else { p.book.remove(&list) };
            // Vanilla counts recipe book entries (a recipe may have several, or none).
            let n = changed.iter().map(|i| r.displays_of.get(i).map_or(0, Vec::len)).sum::<usize>() as i32;
            if !changed.is_empty() {
                p.send(if give { Event::RecipesUnlocked(changed) } else { Event::RecipesRemoved(changed) });
            }
            tr.track(id, n);
        }
        let key = if give { "give" } else { "take" };
        let zero = CmdError::key(&format!("commands.recipe.{key}.failed"));
        self.respond(src, &tr, true, true, Some(zero), |n, v| Text::tr(&format!("commands.recipe.{key}.success.single"), vec![t(v), n]), |c, v| Text::tr(&format!("commands.recipe.{key}.success.multiple"), vec![t(v), t(c)]))
    }
}
