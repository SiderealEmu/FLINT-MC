//! In tests everything that is sent to a player goes over a link on the way, for the look of it: it
//! has to come out at the other end as it was. So every test that has a player checks this too.

use super::wire::End;
use crate::game::Event;
use std::any::Any;
use std::cell::RefCell;
use std::sync::Arc;

thread_local! {
    /// The last one that was looked at: the same often goes to many.
    static LAST: RefCell<Option<Arc<Event>>> = const { RefCell::new(None) };
}

pub fn goes_over(t: &dyn Any) {
    let Some(ev) = t.downcast_ref::<Arc<Event>>() else { return };
    if LAST.replace(Some(ev.clone())).is_some_and(|l| Arc::ptr_eq(&l, ev)) {
        return;
    }
    if let Err(e) = over(ev) {
        // (`LINK_LOG=file` lists them all instead of stopping at the first.)
        match std::env::var_os("LINK_LOG") {
            Some(f) => {
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new().create(true).append(true).open(f).unwrap();
                let _ = f.write_all(format!("{}\n", e.replace('\n', " ")).as_bytes());
            }
            None => panic!("{e}"),
        }
    }
}

fn over(ev: &Arc<Event>) -> Result<(), String> {
    let what = || format!("{ev:?}").chars().take(300).collect::<String>();
    let written = End::new(None).write(&**ev).map_err(|e| format!("cannot be written: {e}: {}", what()))?;
    let read: Event = End::new(None).read(&written).map_err(|e| format!("cannot be read: {e}: {}", what()))?;
    let again = End::new(None).write(&read).map_err(|e| format!("cannot be written again: {e}: {}", what()))?;
    if again != written {
        return Err(format!("is written in another way again: {}", what()));
    }
    let (a, b) = (plain(format!("{ev:?}")), plain(format!("{read:?}")));
    if a != b {
        let at = a.bytes().zip(b.bytes()).position(|(a, b)| a != b).unwrap_or(a.len().min(b.len()));
        let part = |s: &str| String::from_utf8_lossy(&s.as_bytes()[at.saturating_sub(120).min(s.len())..(at + 120).min(s.len())]).into_owned();
        return Err(format!("came out as something else: {} ... `{}` against `{}`", a.chars().take(60).collect::<String>(), part(&a), part(&b)));
    }
    Ok(())
}

/// Without the types that lists were declared with: these count for nothing (`Tag::eq`).
fn plain(s: String) -> String {
    let mut parts = s.split("List(");
    let mut out = parts.next().unwrap_or_default().to_string();
    for p in parts {
        out.push_str("List(");
        out.push_str(p.trim_start_matches(|c: char| c.is_ascii_digit()));
    }
    out
}

/// What is told again and again goes over once, as long as both ends still have it.
#[test]
fn large_things_go_over_once() {
    let (mut out, mut into) = (End::new(None), End::new(None));
    let tell = |tree: &Arc<crate::command::tree::Tree>| Event::Commands { level: 2, tree: Some(tree.clone()), lists: None };
    let of = |ev: Event| match ev {
        Event::Commands { tree: Some(t), .. } => t,
        ev => panic!("{ev:?}"),
    };
    let trees: Vec<_> = (0..20).map(|_| Arc::new(crate::command::tree::vanilla_tree().with_levels(&[]))).collect();
    let first = out.write(&tell(&trees[0])).unwrap();
    let again = out.write(&tell(&trees[0])).unwrap();
    assert!(first.len() > 10_000 && again.len() < 100, "{} and {}", first.len(), again.len());
    let (a, b) = (of(into.read(&first).unwrap()), of(into.read(&again).unwrap()));
    assert!(Arc::ptr_eq(&a, &b));
    assert_eq!(a.nodes.len(), trees[0].nodes.len());
    assert_eq!(a.command("tp"), trees[0].command("tp"));
    // More of them than are kept: the first has to go over whole again.
    for t in &trees[1..] {
        into.read::<Event>(&out.write(&tell(t)).unwrap()).unwrap();
    }
    let whole = out.write(&tell(&trees[0])).unwrap();
    assert!(whole.len() > 10_000);
    of(into.read(&whole).unwrap());
}
