//! A client's request to buy customization items, `Shop.buyCustomizations` of
//! `CMD_BUY_C11N_ITEMS`: `doCmdIntArr([shop revision, vehicle, item, count, item, count...])`,
//! the vehicle's inventory id or 0 for none. From decompiled source,
//! `account_helpers/Shop.py:411-425`, `processors/common.py:205-247`.

use crate::game::customization_type::CustomizationType;
use crate::game::items::IntCompactDescr;

use super::refusal::Refusal;


/// The most kinds of items one purchase buys, `MAX_ITEMS_FOR_BUY_OPERATION`
/// (`common/items/components/c11n_constants.py:12`).
const MAX_ITEMS_FOR_BUY_OPERATION: usize = 100;


/// What a client asks to buy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuyCustomizationRequest {
    /// The vehicle the items are bought for, by inventory id, 0 for none.
    vehicle: i64,
    /// The items, each once, with how many of it, at least one.
    items: Vec<(IntCompactDescr, i64)>,
}

impl BuyCustomizationRequest {

    /// The request of these command arguments. The shop revision is not checked. Refused if
    /// it asks for no item, too many, something that is not a customization item, or no
    /// positive count of one. An item asked twice is asked once, for the sum.
    pub fn from_args(args: &[i32]) -> Result<Self, Refusal> {

        let [_shop_revision, vehicle, pairs @ ..] = args else {
            return Err(Refusal::WrongArgs("missing the vehicle"));
        };

        if pairs.is_empty() || pairs.len() % 2 != 0 {
            return Err(Refusal::WrongArgs("the items are not item and count pairs"));
        }
        if pairs.len() / 2 > MAX_ITEMS_FOR_BUY_OPERATION {
            return Err(Refusal::WrongArgs("too many items"));
        }

        let mut items: Vec<(IntCompactDescr, i64)> = Vec::new();

        for pair in pairs.chunks_exact(2) {

            let descr = IntCompactDescr::from_int(i64::from(pair[0]))
                .filter(|descr| CustomizationType::of(*descr).is_some())
                .ok_or(Refusal::WrongArgs("not a customization item"))?;
            if pair[1] < 1 {
                return Err(Refusal::WrongArgs("the count is not positive"));
            }

            match items.iter_mut().find(|item| item.0 == descr) {
                Some(item) => item.1 += i64::from(pair[1]),
                None => items.push((descr, i64::from(pair[1]))),
            }

        }

        Ok(Self {
            vehicle: i64::from(*vehicle),
            items,
        })

    }

    /// The vehicle the items are bought for, by inventory id, 0 for none.
    pub fn vehicle(&self) -> i64 {
        self.vehicle
    }

    /// The items, with how many of each.
    pub fn items(&self) -> &[(IntCompactDescr, i64)] {
        &self.items
    }

}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn purchase_of_two_items() {

        let paint = CustomizationType::Paint.descr(200);
        let style = CustomizationType::Style.descr(128);

        let request = BuyCustomizationRequest::from_args(&[1, 0, paint.to_int() as i32, 5, style.to_int() as i32, 1, paint.to_int() as i32, 2]).unwrap();

        assert_eq!(request.vehicle(), 0);
        assert_eq!(request.items(), [(paint, 7), (style, 1)]);

    }

    #[test]
    fn bad_arguments() {

        let paint = CustomizationType::Paint.descr(200).to_int() as i32;

        assert_eq!(BuyCustomizationRequest::from_args(&[1]), Err(Refusal::WrongArgs("missing the vehicle")));
        assert_eq!(BuyCustomizationRequest::from_args(&[1, 0]), Err(Refusal::WrongArgs("the items are not item and count pairs")));
        assert_eq!(BuyCustomizationRequest::from_args(&[1, 0, paint]), Err(Refusal::WrongArgs("the items are not item and count pairs")));
        assert_eq!(BuyCustomizationRequest::from_args(&[1, 0, paint, 0]), Err(Refusal::WrongArgs("the count is not positive")));
        assert_eq!(BuyCustomizationRequest::from_args(&[1, 0, paint, -3]), Err(Refusal::WrongArgs("the count is not positive")));
        assert_eq!(BuyCustomizationRequest::from_args(&[1, 0, 513, 1]), Err(Refusal::WrongArgs("not a customization item")));

        let mut many = vec![1, 0];
        for id in 0..101 {
            many.extend([CustomizationType::Paint.descr(id + 1).to_int() as i32, 1]);
        }
        assert_eq!(BuyCustomizationRequest::from_args(&many), Err(Refusal::WrongArgs("too many items")));

    }

}
