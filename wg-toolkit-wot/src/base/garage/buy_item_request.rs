//! A client's request to buy items for the account's stock, as `Shop.buy` sends it in a
//! `CMD_BUY_ITEM` command: `doCmdInt4(shop revision, item, count, gold for credits)`.
//! From decompiled source, `account_helpers/Shop.py:266-281`. Equipment, optional
//! devices and shells are bought the same way.

use super::refusal::Refusal;


/// What a client asks to buy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuyItemRequest {
    /// The revision of the shop the client's prices are of.
    shop_revision: i64,
    /// The item's integer descriptor.
    item: i64,
    /// How many of it, at least one.
    count: i64,
    /// Whether it pays an item priced in gold with credits, at the shop's exchange rate.
    gold_for_credits: bool,
}

impl BuyItemRequest {

    /// The request of these command arguments, if they ask for at least one item.
    pub fn from_args(shop_revision: i64, item: i64, count: i64, gold_for_credits: i64) -> Result<Self, Refusal> {

        if count < 1 {
            return Err(Refusal::WrongArgs("the count is not positive"));
        }

        Ok(Self {
            shop_revision,
            item,
            count,
            gold_for_credits: gold_for_credits != 0,
        })

    }

    /// The revision of the shop the client's prices are of.
    pub fn shop_revision(&self) -> i64 {
        self.shop_revision
    }

    /// The item's integer descriptor.
    pub fn item(&self) -> i64 {
        self.item
    }

    /// How many of it.
    pub fn count(&self) -> i64 {
        self.count
    }

    /// Whether it pays an item priced in gold with credits.
    pub fn gold_for_credits(&self) -> bool {
        self.gold_for_credits
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn purchase_of_shells() {
        let request = BuyItemRequest::from_args(1, 513, 10, 1).unwrap();
        assert_eq!(request.shop_revision(), 1);
        assert_eq!(request.item(), 513);
        assert_eq!(request.count(), 10);
        assert!(request.gold_for_credits());
        assert!(!BuyItemRequest::from_args(1, 513, 10, 0).unwrap().gold_for_credits());
    }

    #[test]
    fn no_count() {
        assert_eq!(BuyItemRequest::from_args(1, 513, 0, 0), Err(Refusal::WrongArgs("the count is not positive")));
        assert!(BuyItemRequest::from_args(1, 513, -3, 0).is_err());
    }

}
