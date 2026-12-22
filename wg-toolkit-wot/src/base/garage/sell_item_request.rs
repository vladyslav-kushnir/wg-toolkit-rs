//! A client's request to sell items of the account's stock, as `Inventory.sell` sends it
//! in a `CMD_SELL_ITEM` command: `doCmdInt4(shop revision, item type, item, count)`. From
//! decompiled source, `account_helpers/Inventory.py:89-103` and `:606-613`. Vehicles
//! are sold with their own command, and never get here.

use crate::game::items::ItemType;

use super::refusal::Refusal;


/// What a client asks to sell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SellItemRequest {
    /// The revision of the shop the client's prices are of.
    shop_revision: i64,
    /// The item's type, which its descriptor must be of.
    item_type: ItemType,
    /// The item's integer descriptor.
    item: i64,
    /// How many of it, at least one.
    count: i64,
}

impl SellItemRequest {

    /// The request of these command arguments, if they name an item type and ask for at
    /// least one item.
    pub fn from_args(shop_revision: i64, item_type: i64, item: i64, count: i64) -> Result<Self, Refusal> {

        let item_type = u8::try_from(item_type).ok()
            .and_then(ItemType::from_wire)
            .ok_or(Refusal::WrongArgs("no such item type"))?;

        if count < 1 {
            return Err(Refusal::WrongArgs("the count is not positive"));
        }

        Ok(Self {
            shop_revision,
            item_type,
            item,
            count,
        })

    }

    /// The revision of the shop the client's prices are of.
    pub fn shop_revision(&self) -> i64 {
        self.shop_revision
    }

    /// The item's type.
    pub fn item_type(&self) -> ItemType {
        self.item_type
    }

    /// The item's integer descriptor.
    pub fn item(&self) -> i64 {
        self.item
    }

    /// How many of it.
    pub fn count(&self) -> i64 {
        self.count
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn sale_of_shells() {
        let request = SellItemRequest::from_args(1, 10, 513, 4).unwrap();
        assert_eq!(request.item_type(), ItemType::Shell);
        assert_eq!(request.item(), 513);
        assert_eq!(request.count(), 4);
        assert_eq!(request.shop_revision(), 1);
    }

    #[test]
    fn bad_arguments() {
        assert_eq!(SellItemRequest::from_args(1, 10, 513, 0), Err(Refusal::WrongArgs("the count is not positive")));
        assert_eq!(SellItemRequest::from_args(1, 99, 513, 1), Err(Refusal::WrongArgs("no such item type")));
        assert_eq!(SellItemRequest::from_args(1, -1, 513, 1), Err(Refusal::WrongArgs("no such item type")));
    }

}
