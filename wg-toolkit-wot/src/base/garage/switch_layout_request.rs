//! A client's request to switch a group of a vehicle's setups to another setup, as
//! `Inventory.changeVehicleSetupGroup` sends it in a `CMD_SWITCH_LAYOUT` command:
//! `doCmdInt3(vehicle, group, layout)`. From decompiled source,
//! `account_helpers/Inventory.py:246-253`.

use super::setup_group::{SetupGroup, SETUP_CAPACITY};
use super::refusal::Refusal;


/// What a client asks to switch of a vehicle's setups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwitchLayoutRequest {
    /// The vehicle's inventory id.
    vehicle: i64,
    /// The group of setups to switch.
    group: SetupGroup,
    /// The index of the setup to switch it to.
    layout: usize,
}

impl SwitchLayoutRequest {

    /// The request of these command arguments, if the group is one the client knows and
    /// the layout is within the setups of a group.
    pub fn from_args(vehicle: i64, group: i64, layout: i64) -> Result<Self, Refusal> {

        let group = SetupGroup::from_wire(group).ok_or(Refusal::WrongArgs("not a group of setups"))?;
        let layout = usize::try_from(layout)
            .ok()
            .filter(|&layout| layout < SETUP_CAPACITY)
            .ok_or(Refusal::WrongArgs("not a setup of the group"))?;

        Ok(Self { vehicle, group, layout })

    }

    /// The vehicle's inventory id.
    pub fn vehicle(&self) -> i64 {
        self.vehicle
    }

    /// The group of setups to switch.
    pub fn group(&self) -> SetupGroup {
        self.group
    }

    /// The index of the setup to switch it to.
    pub fn layout(&self) -> usize {
        self.layout
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn second_devices_setup() {

        let request = SwitchLayoutRequest::from_args(3, 2, 1).unwrap();

        assert_eq!(request.vehicle(), 3);
        assert_eq!(request.group(), SetupGroup::DevicesAndBoosters);
        assert_eq!(request.layout(), 1);

    }

    #[test]
    fn bad_groups_and_layouts() {

        for (group, layout) in [(0, 0), (3, 0), (-1, 1), (1, 2), (2, -1), (1, 1 << 40)] {
            let refusal = SwitchLayoutRequest::from_args(1, group, layout).unwrap_err();
            assert!(matches!(refusal, Refusal::WrongArgs(_)), "group {group}, layout {layout}");
        }

    }

}
