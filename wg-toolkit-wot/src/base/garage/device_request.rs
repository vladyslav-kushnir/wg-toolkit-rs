//! A client's request to install or remove one optional device, as
//! `Inventory.equipOptionalDevice` sends it in a `CMD_EQUIP_OPTDEV` command: `[shop
//! revision, vehicle, device, slot, all setups, paid removal, demount kit]`, the device
//! `0` to remove the slot's. From decompiled source,
//! `account_helpers/Inventory.py:208-214` and `:763-774`.

use super::refusal::Refusal;


/// What a client asks of one slot of a vehicle's optional devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceRequest {
    /// The revision of the shop the client's prices are of.
    shop_revision: i64,
    /// The vehicle's inventory id.
    vehicle: i64,
    /// The device to install, by integer descriptor, `0` to remove the one in the slot.
    device: i64,
    /// The slot, counted from `0`.
    slot: i64,
    /// Whether the removal is of every setup of the vehicle.
    all_setups: bool,
    /// Whether the client pays to take off a device that can't be, rather than destroy
    /// it, `financeOperation`.
    paid_removal: bool,
    /// Whether it pays with a demount kit.
    demount_kit: bool,
}

impl DeviceRequest {

    /// The request of these command arguments, if they are the right number.
    pub fn from_args(args: &[i32]) -> Result<Self, Refusal> {

        let [shop_revision, vehicle, device, slot, all_setups, paid_removal, demount_kit] = *args else {
            return Err(Refusal::WrongArgs("an optional device request has seven arguments"));
        };

        Ok(Self {
            shop_revision: i64::from(shop_revision),
            vehicle: i64::from(vehicle),
            device: i64::from(device),
            slot: i64::from(slot),
            all_setups: all_setups != 0,
            paid_removal: paid_removal != 0,
            demount_kit: demount_kit != 0,
        })

    }

    /// The revision of the shop the client's prices are of.
    pub fn shop_revision(&self) -> i64 {
        self.shop_revision
    }

    /// The vehicle's inventory id.
    pub fn vehicle(&self) -> i64 {
        self.vehicle
    }

    /// The device to install, `0` to remove the slot's.
    pub fn device(&self) -> i64 {
        self.device
    }

    /// The slot, counted from `0`.
    pub fn slot(&self) -> i64 {
        self.slot
    }

    /// Whether the removal is of every setup. Read once a vehicle has more than one
    /// (TASK-00007.05).
    #[allow(dead_code)]
    pub fn all_setups(&self) -> bool {
        self.all_setups
    }

    /// Whether the client pays to take off a device that can't be.
    pub fn paid_removal(&self) -> bool {
        self.paid_removal
    }

    /// Whether it pays with a demount kit.
    pub fn demount_kit(&self) -> bool {
        self.demount_kit
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn install() {

        let request = DeviceRequest::from_args(&[1, 7, 3597, 2, 0, 0, 0]).unwrap();

        assert_eq!((request.shop_revision(), request.vehicle(), request.device(), request.slot()), (1, 7, 3597, 2));
        assert!(!request.all_setups() && !request.paid_removal() && !request.demount_kit());

    }

    #[test]
    fn paid_removal_from_every_setup() {

        let request = DeviceRequest::from_args(&[1, 7, 0, 0, 1, 1, 1]).unwrap();

        assert_eq!(request.device(), 0);
        assert!(request.all_setups() && request.paid_removal() && request.demount_kit());

    }

    #[test]
    fn wrong_number_of_arguments() {

        let wrong = Refusal::WrongArgs("an optional device request has seven arguments");

        assert_eq!(DeviceRequest::from_args(&[]), Err(wrong));
        assert_eq!(DeviceRequest::from_args(&[1, 7, 3597, 2, 0, 0]), Err(wrong));
        assert_eq!(DeviceRequest::from_args(&[1, 7, 3597, 2, 0, 0, 0, 0]), Err(wrong));

    }

}
