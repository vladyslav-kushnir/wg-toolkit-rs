//! A client's request to buy one item and fit it to a vehicle, as `Shop.buyAndEquipItem`
//! sends it in a `CMD_BUY_AND_EQUIP_ITEM` command: `[shop revision, item, vehicle, slot,
//! paid removal, gun]`. From decompiled source, `account_helpers/Shop.py:283-295`, and
//! `BuyAndInstallItemProcessor`, `gui/shared/gui_items/processors/module.py:433-525`.

use super::refusal::Refusal;


/// What a client asks to buy and fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuyAndEquipRequest {
    /// The revision of the shop the client's prices are of.
    shop_revision: i64,
    /// The item's integer descriptor.
    item: i64,
    /// The vehicle's inventory id.
    vehicle: i64,
    /// The slot the item goes in, counted from `0`: for equipment, among the vehicle's
    /// consumable slots and then its battle booster slots.
    slot: i64,
    /// Whether the client pays to take off the device the item replaces, if it can't be
    /// taken off.
    paid_removal: bool,
}

impl BuyAndEquipRequest {

    /// The request of these command arguments, if they are the right number.
    pub fn from_args(args: &[i32]) -> Result<Self, Refusal> {

        // The sixth is the gun that goes with a turret, `0` for equipment and devices.
        let [shop_revision, item, vehicle, slot, paid_removal, _gun] = *args else {
            return Err(Refusal::WrongArgs("a buy and equip request has six arguments"));
        };

        Ok(Self {
            shop_revision: i64::from(shop_revision),
            item: i64::from(item),
            vehicle: i64::from(vehicle),
            slot: i64::from(slot),
            paid_removal: paid_removal != 0,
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

    /// The vehicle's inventory id.
    pub fn vehicle(&self) -> i64 {
        self.vehicle
    }

    /// The slot the item goes in, counted from `0`.
    pub fn slot(&self) -> i64 {
        self.slot
    }

    /// Whether the client pays to take off the device the item replaces.
    pub fn paid_removal(&self) -> bool {
        self.paid_removal
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn device_in_the_third_slot() {

        let request = BuyAndEquipRequest::from_args(&[1, 2379, 7, 2, 0, 0]).unwrap();

        assert_eq!((request.shop_revision(), request.item(), request.vehicle(), request.slot()), (1, 2379, 7, 2));
        assert!(!request.paid_removal());

    }

    #[test]
    fn paid_removal() {
        assert!(BuyAndEquipRequest::from_args(&[1, 2379, 7, 0, 1, 0]).unwrap().paid_removal());
    }

    #[test]
    fn wrong_number_of_arguments() {

        let wrong = Refusal::WrongArgs("a buy and equip request has six arguments");

        assert_eq!(BuyAndEquipRequest::from_args(&[]), Err(wrong));
        assert_eq!(BuyAndEquipRequest::from_args(&[1, 2379, 7, 0, 0]), Err(wrong));
        assert_eq!(BuyAndEquipRequest::from_args(&[1, 2379, 7, 0, 0, 0, 0]), Err(wrong));

    }

}
