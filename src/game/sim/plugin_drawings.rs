//! Lines, boxes, circles and words that plugins draw into the world for one player (plugin API
//! 0.122, `draw`): who sees which, and for how long. What they are made of is in `game/drawing.rs`.

use super::*;
use crate::game::drawing::{self, News, Own};
use crate::plugin as pl;
use std::collections::BTreeMap;

/// What one player is shown at most of all plugins': drawings, and lines in them.
const MOST: usize = 256;
const MOST_LINES: usize = 4096;

impl Sim {
    /// All of these are drawn, or none if something is wrong with one of them.
    pub(super) fn plug_draw(&mut self, plugin: &str, id: i32, drawings: &[pl::Drawing]) -> Result<(), String> {
        let tick = self.tick;
        let Some(p) = self.players.get_mut(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        let own = &mut p.drawings;
        let mut told = own.told;
        let mut new: BTreeMap<(String, String), Own> = BTreeMap::new();
        for d in drawings {
            let key = (plugin.to_string(), d.name.clone());
            let number = new.get(&key).or_else(|| own.all.get(&key)).map(|o| o.drawn.number).unwrap_or_else(|| {
                told = told.wrapping_add(1);
                told
            });
            let drawn = Arc::new(drawing::drawn(d, number, super::plugins::game_dim(d.dimension))?);
            new.insert(key, Own { drawn, until: d.lasts.map(|ticks| tick + ticks.max(1) as u64) });
        }
        let stay = own.all.iter().filter(|(key, _)| !new.contains_key(*key));
        let (count, lines) = stay.chain(&new).fold((0, 0), |(count, lines), (_, o)| (count + 1, lines + o.drawn.lines.len()));
        if count > MOST {
            return Err(format!("{count} drawings are more than the {MOST} one player can be shown"));
        }
        if lines > MOST_LINES {
            return Err(format!("drawings of {lines} lines are more than the {MOST_LINES} one player can be shown"));
        }
        own.told = told;
        let here = p.snap.dim;
        let mut news = News::default();
        for (key, o) in new {
            let was = own.all.get(&key).filter(|w| w.drawn.dim == here);
            if o.drawn.dim == here {
                if was.is_none_or(|w| w.drawn != o.drawn) {
                    news.drawn.push(o.drawn.clone());
                }
            } else if let Some(was) = was {
                news.gone.push(was.drawn.number);
            }
            own.all.insert(key, o);
        }
        own.look();
        tell(p, news);
        Ok(())
    }

    /// Take away those of a plugin with these names (None: all of them).
    pub(super) fn plug_erase(&mut self, plugin: &str, id: i32, names: Option<&[String]>) {
        self.drawings_go(id, |(of, name), _| of == plugin && names.is_none_or(|n| n.contains(name)));
    }

    /// The plugins stop.
    pub(super) fn plug_drawings_gone(&mut self, id: i32) {
        self.drawings_go(id, |_, _| true);
    }

    /// The time of one of a player's drawings is over.
    pub(super) fn drawings_end(&mut self, id: i32) {
        let tick = self.tick;
        self.drawings_go(id, |_, o| o.until.is_some_and(|t| t <= tick));
    }

    fn drawings_go(&mut self, id: i32, which: impl Fn(&(String, String), &Own) -> bool) {
        let Some(p) = self.players.get_mut(&id).filter(|p| !p.drawings.all.is_empty()) else { return };
        let here = p.snap.dim;
        let mut gone = Vec::new();
        p.drawings.all.retain(|key, o| {
            let goes = which(key, o);
            if goes && o.drawn.dim == here {
                gone.push(o.drawn.number);
            }
            !goes
        });
        p.drawings.look();
        tell(p, News { drawn: Vec::new(), gone });
    }

    /// A player is in another dimension now, and their client has forgotten what was drawn.
    pub(super) fn drawings_there(p: &Player, dim: Dim) {
        let drawn = p.drawings.all.values().map(|o| &o.drawn).filter(|d| d.dim == dim).cloned().collect();
        tell(p, News { drawn, gone: Vec::new() });
    }
}

fn tell(p: &Player, news: News) {
    if !(news.drawn.is_empty() && news.gone.is_empty()) {
        p.send(Event::Drawings(Arc::new(news)));
    }
}
