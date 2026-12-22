//! The boss bars a Java client shows, in the order it draws them: first added, highest up,
//! each 19 pixels below the one before. The bar that carries plugins' pictures
//! (`plugin::pictures`) has to be the first, or its pictures would move down with every
//! bar above it. When it is added after others, those are taken away and come back below.

use crate::game::command_out::BossOp;
use crate::plugin::pictures;
use crate::text::Text;
use uuid::Uuid;

#[derive(Default)]
pub(super) struct BossBars(Vec<(Uuid, Bar)>);

/// How a bar looks now, to add it again.
struct Bar {
    name: Text,
    progress: f32,
    color: u8,
    style: u8,
    flags: u8,
}

impl BossBars {
    /// Note a change before it is sent. Returns the bars to remove before it and add again
    /// after it: none, but when pictures are added below other bars.
    pub fn apply(&mut self, uuid: &Uuid, op: &BossOp) -> Vec<(Uuid, BossOp)> {
        let at = self.0.iter().position(|(u, _)| u == uuid);
        match (op, at) {
            (BossOp::Add { name, progress, color, style, flags }, at) => {
                // (A picture's bar is never added again: no need to keep its long title.)
                let picture = pictures::is_picture(uuid);
                let name = if picture { Text::plain("") } else { name.clone() };
                let bar = (*uuid, Bar { name, progress: *progress, color: *color, style: *style, flags: *flags });
                match at {
                    // The client keeps the place of a bar it is told of again.
                    Some(at) => self.0[at] = bar,
                    None if picture => {
                        self.0.insert(0, bar);
                        return self.0[1..].iter().map(|(u, b)| (*u, b.add())).collect();
                    }
                    None => self.0.push(bar),
                }
            }
            (BossOp::Remove, Some(at)) => drop(self.0.remove(at)),
            (_, Some(at)) => {
                let bar = &mut self.0[at].1;
                match op {
                    BossOp::Progress(p) => bar.progress = *p,
                    BossOp::Name(n) if !pictures::is_picture(uuid) => bar.name = n.clone(),
                    BossOp::Style { color, style } => (bar.color, bar.style) = (*color, *style),
                    BossOp::Flags(f) => bar.flags = *f,
                    _ => {}
                }
            }
            (_, None) => {}
        }
        Vec::new()
    }

    pub fn ids(&self) -> impl Iterator<Item = &Uuid> {
        self.0.iter().map(|(u, _)| u)
    }
}

impl Bar {
    fn add(&self) -> BossOp {
        BossOp::Add { name: self.name.clone(), progress: self.progress, color: self.color, style: self.style, flags: self.flags }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the client shows: `BossHealthOverlay` keeps its bars in the order they were
    /// added and draws the title of the n-th 3 + 19n pixels from the top.
    #[derive(Default)]
    struct Client(Vec<(Uuid, String, f32)>);

    impl Client {
        fn take(&mut self, uuid: Uuid, op: &BossOp) {
            let at = self.0.iter().position(|b| b.0 == uuid);
            match op {
                BossOp::Add { name, progress, .. } => {
                    assert_eq!(at, None, "added twice");
                    self.0.push((uuid, format!("{name:?}"), *progress));
                }
                BossOp::Remove => drop(self.0.remove(at.unwrap())),
                BossOp::Progress(p) => self.0[at.unwrap()].2 = *p,
                BossOp::Name(n) => self.0[at.unwrap()].1 = format!("{n:?}"),
                _ => {}
            }
        }

        fn top(&self, uuid: Uuid) -> usize {
            3 + 19 * self.0.iter().position(|b| b.0 == uuid).unwrap()
        }
    }

    #[test]
    fn pictures_stay_at_the_top_whatever_bars_there_are() {
        let (mut bars, mut client) = (BossBars::default(), Client::default());
        // As the connection does with what `apply` returns.
        let mut send = |client: &mut Client, uuid: Uuid, op: BossOp| {
            let again = bars.apply(&uuid, &op);
            again.iter().for_each(|(u, _)| client.take(*u, &BossOp::Remove));
            client.take(uuid, &op);
            again.iter().for_each(|(u, op)| client.take(*u, op));
            assert_eq!(bars.ids().copied().collect::<Vec<_>>(), client.0.iter().map(|b| b.0).collect::<Vec<_>>());
        };
        let add = |name: &str| BossOp::Add { name: Text::plain(name), progress: 1.0, color: 2, style: 0, flags: 0 };
        let (dragon, raid, wither) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let map = pictures::BAR;
        send(&mut client, dragon, add("Dragon"));
        send(&mut client, raid, add("Raid"));
        send(&mut client, raid, BossOp::Progress(0.25));
        send(&mut client, raid, BossOp::Name(Text::plain("Raid - 2 left")));
        assert_eq!((client.top(dragon), client.top(raid)), (3, 22));
        send(&mut client, map, add("map"));
        assert_eq!((client.top(map), client.top(dragon), client.top(raid)), (3, 22, 41));
        assert_eq!(client.0[2], (raid, format!("{:?}", Text::plain("Raid - 2 left")), 0.25), "back as it was");
        send(&mut client, wither, add("Wither"));
        send(&mut client, dragon, BossOp::Remove);
        send(&mut client, map, BossOp::Name(Text::plain("map 2")));
        assert_eq!((client.top(map), client.top(raid), client.top(wither)), (3, 22, 41));
        send(&mut client, map, BossOp::Remove);
        assert_eq!((client.top(raid), client.top(wither)), (3, 22));
        send(&mut client, map, add("map"));
        assert_eq!((client.top(map), client.top(raid), client.top(wither)), (3, 22, 41));
    }
}
