//! Why an outfit's bytes are refused.

use std::fmt;


/// An outfit that does not read as the client's serializer writes it, or that names an item
/// the game does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutfitError(&'static str);

impl OutfitError {

    /// An error for this reason.
    pub fn new(reason: &'static str) -> Self {
        Self(reason)
    }

    /// Why the outfit is refused.
    pub fn reason(self) -> &'static str {
        self.0
    }

}

impl fmt::Display for OutfitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for OutfitError {}
