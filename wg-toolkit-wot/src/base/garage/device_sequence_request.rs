//! A client's request to set all the optional devices of a vehicle, as
//! `Inventory.equipOptDevsSequence` sends it in a `CMD_EQUIP_OPT_DEVS_SEQUENCE` command:
//! `[shop revision, vehicle, size, device, ...]`, the whole layout, `0` for an empty
//! slot. From decompiled source, `account_helpers/Inventory.py:545-551` and `:789-802`, and
//! `OptDevicesInstaller`, `gui/shared/gui_items/processors/vehicle.py:805-835`.

use super::refusal::Refusal;


/// The index of the layout's size among the arguments.
const SIZE_ARG: usize = 2;


/// What a client asks to put in a vehicle's optional device slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSequenceRequest {
    /// The revision of the shop the client's prices are of.
    shop_revision: i64,
    /// The vehicle's inventory id.
    vehicle: i64,
    /// The layout asked for, by integer descriptor, `0` for an empty slot.
    devices: Vec<i64>,
}

impl DeviceSequenceRequest {

    /// The request of these command arguments, if they hold as many devices, none
    /// negative, as the size they give.
    pub fn from_args(args: &[i32]) -> Result<Self, Refusal> {

        let [shop_revision, vehicle, size, devices @ ..] = args else {
            return Err(Refusal::WrongArgs("the arguments are cut short"));
        };

        if usize::try_from(*size).ok() != Some(devices.len()) || args.len() != SIZE_ARG + 1 + devices.len() {
            return Err(Refusal::WrongArgs("the devices do not fit their size"));
        }
        if devices.iter().any(|&device| device < 0) {
            return Err(Refusal::WrongArgs("a device is negative"));
        }

        Ok(Self {
            shop_revision: i64::from(*shop_revision),
            vehicle: i64::from(*vehicle),
            devices: devices.iter().copied().map(i64::from).collect(),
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

    /// The layout asked for.
    pub fn devices(&self) -> &[i64] {
        &self.devices
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    /// Three slots, the second empty.
    #[test]
    fn whole_layout() {

        let request = DeviceSequenceRequest::from_args(&[1, 7, 3, 2379, 0, 4251]).unwrap();

        assert_eq!((request.shop_revision(), request.vehicle()), (1, 7));
        assert_eq!(request.devices(), [2379, 0, 4251]);

    }

    #[test]
    fn no_slot() {
        assert_eq!(DeviceSequenceRequest::from_args(&[1, 7, 0]).unwrap().devices().len(), 0);
    }

    #[test]
    fn malformed() {

        let cut = Refusal::WrongArgs("the arguments are cut short");
        let size = Refusal::WrongArgs("the devices do not fit their size");

        assert_eq!(DeviceSequenceRequest::from_args(&[1, 7]), Err(cut));
        assert_eq!(DeviceSequenceRequest::from_args(&[1, 7, 3, 2379, 0]), Err(size));
        assert_eq!(DeviceSequenceRequest::from_args(&[1, 7, 1, 2379, 0]), Err(size));
        assert_eq!(DeviceSequenceRequest::from_args(&[1, 7, -1]), Err(size));
        assert_eq!(DeviceSequenceRequest::from_args(&[1, 7, 1, -2379]), Err(Refusal::WrongArgs("a device is negative")));

    }

}
