//! A client's request to toggle whether a group of a vehicle's setups may be switched
//! before a battle, as `Inventory.switchPrebattleAmmoPanelAvailability` sends it in a
//! `CMD_TOGGLE_SWITCH_LAYOUT` command: `doCmdInt2(vehicle, group)`. From decompiled
//! source, `account_helpers/Inventory.py:255-262`.

use super::setup_group::SetupGroup;
use super::refusal::Refusal;


/// What a client asks to toggle of a vehicle's setups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToggleSwitchRequest {
    /// The vehicle's inventory id.
    vehicle: i64,
    /// The group of setups whose switching before a battle to toggle.
    group: SetupGroup,
}

impl ToggleSwitchRequest {

    /// The request of these command arguments, if the group is one the client knows.
    pub fn from_args(vehicle: i64, group: i64) -> Result<Self, Refusal> {

        let group = SetupGroup::from_wire(group).ok_or(Refusal::WrongArgs("not a group of setups"))?;

        Ok(Self { vehicle, group })

    }

    /// The vehicle's inventory id.
    pub fn vehicle(&self) -> i64 {
        self.vehicle
    }

    /// The group of setups whose switching before a battle to toggle.
    pub fn group(&self) -> SetupGroup {
        self.group
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn shells_group() {

        let request = ToggleSwitchRequest::from_args(5, 1).unwrap();

        assert_eq!(request.vehicle(), 5);
        assert_eq!(request.group(), SetupGroup::EquipmentAndShells);

    }

    #[test]
    fn unknown_group() {
        for group in [0, 3, -2] {
            assert!(matches!(ToggleSwitchRequest::from_args(1, group), Err(Refusal::WrongArgs(_))));
        }
    }

}
