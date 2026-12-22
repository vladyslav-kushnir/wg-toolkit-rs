//! A client's request to set the equipment of a vehicle, as `Inventory.equipEquipments`
//! sends it in a `CMD_EQUIP_EQS` command: `[vehicle, item, ...]`, the whole layout, the
//! consumables of the vehicle's slots then its battle boosters, `0` for an empty slot.
//! From decompiled source, `account_helpers/Inventory.py:227-236` and
//! `gui/shared/gui_items/processors/module.py:288-294`.

use super::refusal::Refusal;


/// What a client asks to put in a vehicle's equipment slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquipmentRequest {
    /// The vehicle's inventory id.
    vehicle: i64,
    /// The layout asked for: the consumables of its slots, then its battle boosters, by
    /// integer descriptor, `0` for none.
    layout: Vec<i64>,
}

impl EquipmentRequest {

    /// The request of these command arguments, if they name a vehicle and items that are
    /// not negative.
    pub fn from_args(args: &[i32]) -> Result<Self, Refusal> {

        let (vehicle, layout) = args.split_first().ok_or(Refusal::WrongArgs("no vehicle"))?;

        if layout.iter().any(|&item| item < 0) {
            return Err(Refusal::WrongArgs("an item is negative"));
        }

        Ok(Self {
            vehicle: i64::from(*vehicle),
            layout: layout.iter().copied().map(i64::from).collect(),
        })

    }

    /// The vehicle's inventory id.
    pub fn vehicle(&self) -> i64 {
        self.vehicle
    }

    /// The layout asked for, consumables then battle boosters.
    pub fn layout(&self) -> &[i64] {
        &self.layout
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    /// A vehicle with three consumables and a booster, the middle slot empty.
    #[test]
    fn whole_layout() {

        let request = EquipmentRequest::from_args(&[7, 1531, 0, 507, 4107]).unwrap();

        assert_eq!(request.vehicle(), 7);
        assert_eq!(request.layout(), [1531, 0, 507, 4107]);

    }

    #[test]
    fn empty_and_malformed() {

        assert_eq!(EquipmentRequest::from_args(&[7]).unwrap().layout().len(), 0);
        assert_eq!(EquipmentRequest::from_args(&[]), Err(Refusal::WrongArgs("no vehicle")));
        assert_eq!(EquipmentRequest::from_args(&[7, 1531, -507]), Err(Refusal::WrongArgs("an item is negative")));

    }

}
