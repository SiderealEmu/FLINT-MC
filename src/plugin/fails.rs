//! Why calls of plugins come to nothing: the API's `error`, whose kind plugins can go by and whose
//! message is for people.
//!
//! The server works with messages throughout. The few that mean more than themselves are here, and
//! become an error of their kind where they are handed to a plugin.

use super::{Error, ErrorKind};

pub const NO_PLAYER: &str = "that player is not online";
pub const NO_ENTITY: &str = "there is no such entity (any more)";
pub const NO_WORLD: &str = "there is no such world (any more)";
pub const NOT_LOADED: &str = "that position is not loaded, as nobody is near: `hold-chunks` brings the land there, and `whenLoaded(from, to)` in a script waits for it";
/// How others end that say which place it is.
pub const IS_NOT_LOADED: &str = "is not loaded";
pub const NOWHERE: &str = "that is nowhere: a place is made of numbers, and lies inside the world";
pub const NO_NUMBER: &str = "that is not a number";

impl Error {
    pub fn gone(message: &str) -> Error {
        Error { kind: ErrorKind::Gone, message: message.into() }
    }

    pub fn not_allowed(message: String) -> Error {
        Error { kind: ErrorKind::NotAllowed, message }
    }
}

impl From<String> for Error {
    fn from(message: String) -> Error {
        let kind = match &*message {
            NO_PLAYER | NO_ENTITY | NO_WORLD => ErrorKind::Gone,
            NOT_LOADED => ErrorKind::NotLoaded,
            m if m.ends_with(IS_NOT_LOADED) => ErrorKind::NotLoaded,
            _ => ErrorKind::Other,
        };
        Error { kind, message }
    }
}

impl From<&str> for Error {
    fn from(message: &str) -> Error {
        message.to_string().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_have_their_kind() {
        let kind = |m: &str| Error::from(m).kind;
        assert_eq!([NO_PLAYER, NO_ENTITY, NO_WORLD].map(kind), [ErrorKind::Gone; 3]);
        assert_eq!([NOT_LOADED, "1 2 3 is not loaded", NOWHERE].map(kind), [ErrorKind::NotLoaded, ErrorKind::NotLoaded, ErrorKind::Other]);
    }
}
