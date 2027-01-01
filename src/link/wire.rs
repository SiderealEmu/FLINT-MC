//! How what connections are told and say is written for another machine (`docs/elastic-scaling.md`): in
//! the form recordings have (`replay::pack`), but whole and exact.
//!
//! Some things need an end of a link to be written or read: a world is named by its dimension and
//! is then the reader's own; what is large and told again and again (the command tree) goes over
//! once. An end is there for as long as `End::with` runs; without one, recordings and journals
//! are written as ever.

use crate::replay::pack::{Error, Reader, Writer};
use crate::world::Worlds;
use crate::world::dim::Dim;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::any::Any;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;

/// So many large things are kept to be named by number, at both ends the same ones.
const KEPT: usize = 16;

type Large = Arc<dyn Any + Send + Sync>;

/// What one end of a link remembers of one direction.
#[derive(Default)]
pub struct End {
    /// The reader's worlds.
    worlds: Option<Arc<Worlds>>,
    /// Large things that went over, the newest last.
    kept: VecDeque<(u32, Large)>,
    next: u32,
}

thread_local! {
    static HERE: RefCell<Option<End>> = const { RefCell::new(None) };
}

impl End {
    pub fn new(worlds: Option<Arc<Worlds>>) -> End {
        End { worlds, ..End::default() }
    }

    /// The reader has worlds from now on.
    pub fn know(&mut self, worlds: Arc<Worlds>) {
        self.worlds = Some(worlds);
    }

    fn with<R>(&mut self, f: impl FnOnce() -> R) -> R {
        HERE.with(|h| *h.borrow_mut() = Some(std::mem::take(self)));
        let r = f();
        *self = HERE.with(|h| h.borrow_mut().take()).unwrap_or_default();
        r
    }

    /// Each message stands for itself but for what this end has kept.
    pub fn write<T: Serialize>(&mut self, t: &T) -> Result<Vec<u8>, Error> {
        let mut w = Writer::exact();
        self.with(|| w.put(t))?;
        Ok(w.out)
    }

    pub fn read<T: serde::de::DeserializeOwned>(&mut self, b: &[u8]) -> Result<T, Error> {
        self.with(|| Reader::new(b).take())
    }

    fn keep(&mut self, t: Large) -> u32 {
        let n = self.next;
        self.next = self.next.wrapping_add(1);
        if self.kept.len() == KEPT {
            self.kept.pop_front();
        }
        self.kept.push_back((n, t));
        n
    }
}

fn here<R>(f: impl FnOnce(&mut End) -> R) -> Option<R> {
    HERE.with(|h| h.borrow_mut().as_mut().map(f))
}

/// Whether this is written for another machine, and not for a file.
pub fn linked() -> bool {
    here(|_| ()).is_some()
}

/// A field that recordings do without.
pub mod only {
    use super::*;

    pub fn serialize<T: Serialize, S: Serializer>(v: &T, s: S) -> Result<S::Ok, S::Error> {
        linked().then_some(v).serialize(s)
    }

    pub fn deserialize<'de, T: Deserialize<'de> + Default, D: Deserializer<'de>>(d: D) -> Result<T, D::Error> {
        Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
    }
}

/// A world, by its dimension.
pub mod place {
    use super::*;
    use crate::world::World;

    // (For `check`, whose ends are both in one game.)
    #[cfg(test)]
    thread_local! {
        static LAST: RefCell<Option<Arc<World>>> = const { RefCell::new(None) };
    }

    pub fn serialize<S: Serializer>(w: &Arc<World>, s: S) -> Result<S::Ok, S::Error> {
        #[cfg(test)]
        LAST.set(Some(w.clone()));
        w.dim.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<World>, D::Error> {
        let dim = Dim::deserialize(d)?;
        #[cfg(test)]
        if let Some(w) = LAST.with(|l| l.borrow().as_ref().filter(|w| w.dim == dim).cloned()) {
            return Ok(w);
        }
        here(|e| e.worlds.as_ref().map(|w| w.get(dim))).flatten().ok_or_else(|| D::Error::custom("there are no worlds here"))
    }
}

/// Something large that is the same each time it is told: it goes over once.
pub mod once {
    use super::*;

    pub fn serialize<T: Serialize + Any + Send + Sync, S: Serializer>(v: &Arc<T>, s: S) -> Result<S::Ok, S::Error> {
        let known = here(|e| e.kept.iter().find(|(_, k)| std::ptr::addr_eq(Arc::as_ptr(k), Arc::as_ptr(v))).map(|k| k.0)).flatten();
        match known {
            Some(n) => (n, None::<&T>).serialize(s),
            None => {
                let r = (here(|e| e.next).unwrap_or(0), Some(&**v)).serialize(s)?;
                here(|e| e.keep(v.clone()));
                Ok(r)
            }
        }
    }

    pub fn deserialize<'de, T: Deserialize<'de> + Any + Send + Sync, D: Deserializer<'de>>(d: D) -> Result<Arc<T>, D::Error> {
        match <(u32, Option<T>)>::deserialize(d)? {
            (_, Some(v)) => {
                let v = Arc::new(v);
                here(|e| e.keep(v.clone()));
                Ok(v)
            }
            (n, None) => here(|e| e.kept.iter().find(|k| k.0 == n).map(|k| k.1.clone())).flatten().and_then(|k| k.downcast().ok()).ok_or_else(|| D::Error::custom("something is meant that never came")),
        }
    }
}

/// The same where there may be nothing.
pub mod once_if {
    use super::*;

    struct Once<'a, T>(&'a Arc<T>);

    impl<T: Serialize + Any + Send + Sync> Serialize for Once<'_, T> {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            once::serialize(self.0, s)
        }
    }

    struct Came<T>(Arc<T>);

    impl<'de, T: Deserialize<'de> + Any + Send + Sync> Deserialize<'de> for Came<T> {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            once::deserialize(d).map(Came)
        }
    }

    pub fn serialize<T: Serialize + Any + Send + Sync, S: Serializer>(v: &Option<Arc<T>>, s: S) -> Result<S::Ok, S::Error> {
        v.as_ref().map(Once).serialize(s)
    }

    pub fn deserialize<'de, T: Deserialize<'de> + Any + Send + Sync, D: Deserializer<'de>>(d: D) -> Result<Option<Arc<T>>, D::Error> {
        Ok(Option::<Came<T>>::deserialize(d)?.map(|c| c.0))
    }
}

/// JSON as its own text. (The form recordings have says what it is by where it stands.)
pub mod json {
    use super::*;
    use serde_json::Value;

    pub fn serialize<S: Serializer>(v: &Value, s: S) -> Result<S::Ok, S::Error> {
        v.to_string().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Value, D::Error> {
        serde_json::from_str(&String::deserialize(d)?).map_err(D::Error::custom)
    }
}
