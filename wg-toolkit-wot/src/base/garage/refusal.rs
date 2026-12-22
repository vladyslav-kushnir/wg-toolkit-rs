//! Why the garage refuses a request of its client, and the result code the client is
//! answered with.

use crate::game::account_commands::{RES_FAILURE, RES_SHOP_DESYNC, RES_WRONG_ARGS};


/// A request of the client that the garage can't grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The request names something that doesn't exist, or can't be asked for: the
    /// client is answered `RES_WRONG_ARGS`.
    WrongArgs(&'static str),
    /// The request is well formed, but the account can't have what it asks for now: the
    /// client is answered `RES_FAILURE`.
    Failure(&'static str),
    /// The request was made against another revision of the shop than the current one:
    /// the client is answered `RES_SHOP_DESYNC`, with the current revision, and loads the
    /// shop again.
    ShopDesync,
}

impl Refusal {

    /// Why it was refused.
    pub fn reason(self) -> &'static str {
        match self {
            Self::WrongArgs(reason) |
            Self::Failure(reason) => reason,
            Self::ShopDesync => "the shop revision is stale",
        }
    }

    /// The result code the client is answered with.
    pub fn result(self) -> i16 {
        match self {
            Self::WrongArgs(_) => RES_WRONG_ARGS,
            Self::Failure(_) => RES_FAILURE,
            Self::ShopDesync => RES_SHOP_DESYNC,
        }
    }

}
