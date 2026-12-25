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
            let list = if give { self.may_learn(id, &list) } else { list.clone() };
            let Some(p) = self.players.get_mut(&id) else { continue };
            let changed = if give { p.book.add(&list) } else { p.book.remove(&list) };
            // Vanilla counts recipe book entries (a recipe may have several, or none).
            let n = changed.iter().map(|i| r.displays_of(*i).len()).sum::<usize>() as i32;
            self.recipe_book_changed(id, changed, give);
            tr.track(id, n);
        }
        let key = if give { "give" } else { "take" };
        self.respond(src, &tr, true, true, Some(if key == "give" { "commands.recipe.give.failed" } else { "commands.recipe.take.failed" }), |n, v| Text::tr(&format!("commands.recipe.{key}.success.single"), vec![t(v), n]), |c, v| Text::tr(&format!("commands.recipe.{key}.success.multiple"), vec![t(v), t(c)]))
    }

    /// The player learned or forgot these. Learning counts for advancements at once: a recipe
    /// may be gone again before the player's next turn.
    pub(in crate::game::sim) fn recipe_book_changed(&mut self, id: i32, changed: Vec<u16>, learned: bool) {
        let Some(p) = self.players.get(&id) else { return };
        if changed.is_empty() {
            return;
        }
        p.send(if learned { Event::RecipesUnlocked(changed) } else { Event::RecipesRemoved(changed) });
        self.adv_new_recipes(id);
    }
}
