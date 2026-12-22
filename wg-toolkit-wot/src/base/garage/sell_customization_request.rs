//! A client's request to sell customization items, `Shop.sellCustomizations` of
//! `CMD_SELL_C11N_ITEMS`: `doCmdInt4(shop revision, item, count, vehicle)`. From
//! decompiled source, `account_helpers/Shop.py:427-437`, `processors/common.py:250-288`. The
//! fourth number is named the vehicle's inventory id there, but `CustomizationsSeller`
//! sends the vehicle's type descriptor, or 0 for no vehicle (`common.py:285-287`).

use crate::game::customization_type::CustomizationType;
use crate::game::items::{IntCompactDescr, ItemType};

use super::refusal::Refusal;


/// What a client asks to sell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SellCustomizationRequest {
    /// The item.
    item: IntCompactDescr,
    /// How many of it, at least one.
    count: i64,
    /// The type descriptor of the vehicle whose items are sold, 0 for none.
    vehicle: i64,
}

impl SellCustomizationRequest {

    /// The request of these command arguments, the shop revision not being checked. Refused
    /// if the item is not a customization item, the count not positive, or the vehicle
    /// neither 0 nor a vehicle's descriptor.
    pub fn from_args(item: i64, count: i64, vehicle: i64) -> Result<Self, Refusal> {

        let item = IntCompactDescr::from_int(item)
            .filter(|descr| CustomizationType::of(*descr).is_some())
            .ok_or(Refusal::WrongArgs("not a customization item"))?;

        if count < 1 {
            return Err(Refusal::WrongArgs("the count is not positive"));
        }

        let is_vehicle = IntCompactDescr::from_int(vehicle).is_some_and(|descr| descr.item_type == ItemType::Vehicle);
        if vehicle != 0 && !is_vehicle {
            return Err(Refusal::WrongArgs("not a vehicle"));
        }

        Ok(Self { item, count, vehicle })

    }

    /// The item.
    pub fn item(&self) -> IntCompactDescr {
        self.item
    }

    /// How many of it.
    pub fn count(&self) -> i64 {
        self.count
    }

    /// The type descriptor of the vehicle whose items are sold, 0 for none.
    pub fn vehicle(&self) -> i64 {
        self.vehicle
    }

}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn sale_with_and_without_a_vehicle() {

        let camouflage = CustomizationType::Camouflage.descr(512);
        let vehicle = IntCompactDescr { item_type: ItemType::Vehicle, nation: 1, id: 4 };

        let request = SellCustomizationRequest::from_args(camouflage.to_int(), 3, vehicle.to_int()).unwrap();
        assert_eq!(request.item(), camouflage);
        assert_eq!(request.count(), 3);
        assert_eq!(request.vehicle(), vehicle.to_int());

        assert_eq!(SellCustomizationRequest::from_args(camouflage.to_int(), 1, 0).unwrap().vehicle(), 0);

    }

    #[test]
    fn bad_arguments() {

        let camouflage = CustomizationType::Camouflage.descr(512).to_int();

        assert_eq!(SellCustomizationRequest::from_args(513, 1, 0), Err(Refusal::WrongArgs("not a customization item")));
        assert_eq!(SellCustomizationRequest::from_args(camouflage, 0, 0), Err(Refusal::WrongArgs("the count is not positive")));
        let shell = IntCompactDescr { item_type: ItemType::Shell, nation: 1, id: 1 };
        assert_eq!(SellCustomizationRequest::from_args(camouflage, 1, shell.to_int()), Err(Refusal::WrongArgs("not a vehicle")));
        assert_eq!(SellCustomizationRequest::from_args(camouflage, 1, 7), Err(Refusal::WrongArgs("not a vehicle")));

    }

}
