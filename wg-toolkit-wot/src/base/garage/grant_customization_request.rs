//! A request to be given customization items, `Inventory.addCustomizationItem` of
//! `CMD_ADD_CUSTOMIZATION_ITEM`: `doCmdInt3Str(item id, amount, vehicle type descriptor,
//! customization type as text)`. From decompiled source, `account_helpers/Inventory.py:506-516`.
//! No screen of the client sends it: it is a development command, which this server grants
//! to any client, being a local test server.

use crate::game::customization_type::CustomizationType;
use crate::game::items::{IntCompactDescr, ItemType};

use super::refusal::Refusal;


/// What a client asks to be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GrantCustomizationRequest {
    /// The item.
    item: IntCompactDescr,
    /// How many of it, at least one.
    amount: i64,
    /// The type descriptor of the vehicle they are for, 0 for none.
    vehicle: i64,
}

impl GrantCustomizationRequest {

    /// The request of these command arguments: the id of the item within its type, which
    /// the text, a number, says. Refused if the id does not fit, the type is not one of the
    /// item lists', the amount is not positive or the vehicle is neither 0 nor a vehicle's
    /// descriptor.
    pub fn from_args(item_id: i64, amount: i64, vehicle: i64, kind: &str) -> Result<Self, Refusal> {

        let kind = kind.trim().parse::<i64>().ok()
            .and_then(CustomizationType::from_wire)
            .ok_or(Refusal::WrongArgs("no such customization type"))?;
        let id = u16::try_from(item_id).map_err(|_| Refusal::WrongArgs("the item id is out of range"))?;

        if amount < 1 {
            return Err(Refusal::WrongArgs("the amount is not positive"));
        }

        let is_vehicle = IntCompactDescr::from_int(vehicle).is_some_and(|descr| descr.item_type == ItemType::Vehicle);
        if vehicle != 0 && !is_vehicle {
            return Err(Refusal::WrongArgs("not a vehicle"));
        }

        Ok(Self {
            item: kind.descr(id),
            amount,
            vehicle,
        })

    }

    /// The item.
    pub fn item(&self) -> IntCompactDescr {
        self.item
    }

    /// How many of it.
    pub fn amount(&self) -> i64 {
        self.amount
    }

    /// The type descriptor of the vehicle they are for, 0 for none.
    pub fn vehicle(&self) -> i64 {
        self.vehicle
    }

}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn grant_of_a_camouflage() {

        let request = GrantCustomizationRequest::from_args(512, 4, 0, "2").unwrap();
        assert_eq!(request.item(), CustomizationType::Camouflage.descr(512));
        assert_eq!(request.amount(), 4);
        assert_eq!(request.vehicle(), 0);

    }

    #[test]
    fn bad_arguments() {

        assert_eq!(GrantCustomizationRequest::from_args(512, 1, 0, "camouflage"), Err(Refusal::WrongArgs("no such customization type")));
        assert_eq!(GrantCustomizationRequest::from_args(512, 1, 0, "6"), Err(Refusal::WrongArgs("no such customization type")));
        assert_eq!(GrantCustomizationRequest::from_args(70_000, 1, 0, "2"), Err(Refusal::WrongArgs("the item id is out of range")));
        assert_eq!(GrantCustomizationRequest::from_args(-1, 1, 0, "2"), Err(Refusal::WrongArgs("the item id is out of range")));
        assert_eq!(GrantCustomizationRequest::from_args(512, 0, 0, "2"), Err(Refusal::WrongArgs("the amount is not positive")));
        assert_eq!(GrantCustomizationRequest::from_args(512, 1, 99, "2"), Err(Refusal::WrongArgs("not a vehicle")));

    }

}
