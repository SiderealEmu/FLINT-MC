//! Who has scores (vanilla `ScoreHolder`): players and made-up names by their name, every other
//! entity by its UUID. Vanilla keeps the UUID's text; here it stays a number, so that data packs
//! that count for thousands of entities write and compare no text.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::game::sim) enum Holder {
    Entity(Uuid),
    /// Never the text of a UUID as Java writes it: that is `Entity`, whether there is one or not.
    Name(Arc<str>),
}

/// Whom a command means: nearly always one.
pub(in crate::game::sim) type Holders = smallvec::SmallVec<[Holder; 1]>;

impl Holder {
    pub fn of(name: &str) -> Holder {
        match Self::entity(name) {
            Some(u) => Holder::Entity(u),
            None => Holder::Name(name.into()),
        }
    }

    /// The same without a copy of the name.
    pub fn of_shared(name: &Arc<str>) -> Holder {
        Self::entity(name).map_or_else(|| Holder::Name(name.clone()), Holder::Entity)
    }

    /// The UUID this is the text of, exactly as `UUID.toString` writes it.
    fn entity(name: &str) -> Option<Uuid> {
        if name.len() != 36 {
            return None;
        }
        let u = Uuid::parse_str(name).ok()?;
        (*u.hyphenated().encode_lower(&mut Uuid::encode_buffer()) == *name).then_some(u)
    }

    /// Calls `f` with the name.
    pub fn with<R>(&self, f: impl FnOnce(&str) -> R) -> R {
        match self {
            Holder::Entity(u) => f(u.hyphenated().encode_lower(&mut Uuid::encode_buffer())),
            Holder::Name(n) => f(n),
        }
    }
}

impl Hash for Holder {
    fn hash<H: Hasher>(&self, h: &mut H) {
        match self {
            Holder::Entity(u) => {
                let (a, b) = u.as_u64_pair();
                h.write_u64(a);
                h.write_u64(b);
            }
            Holder::Name(n) => n.hash(h),
        }
    }
}

impl fmt::Display for Holder {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.with(|n| f.write_str(n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_uuid_as_java_writes_it_is_an_entity() {
        let text = "0ab3f1c2-0000-4a5b-8c9d-0123456789ab";
        let u = Uuid::parse_str(text).unwrap();
        assert_eq!(Holder::of(text), Holder::Entity(u));
        for name in ["0AB3f1c2-0000-4a5b-8c9d-0123456789ab", "0ab3f1c200004a5b8c9d0123456789ab", "{0ab3f1c2-0000-4a5b-8c9d-0123456789a}", "#x", "", "Ab"] {
            assert_eq!(Holder::of(name), Holder::Name(name.into()));
            assert_eq!(Holder::of(name).to_string(), name);
        }
        assert_eq!(Holder::Entity(u).to_string(), text);
    }
}
