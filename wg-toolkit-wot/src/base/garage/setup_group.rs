//! The groups of setups a vehicle has: each group switches between two setups of its own
//! kinds of loadout at once. From decompiled source, `common/post_progression_common.py:63-81`.

use crate::game::post_progression_def::{OPT_DEV_BOOSTERS_SWITCH, SHELLS_CONSUMABLES_SWITCH};


/// How many setups a group has once the vehicle has the feature that switches it:
/// `SWITCH_LAYOUT_CAPACITY`. From decompiled source,
/// `common/post_progression_common.py:81`.
pub const SETUP_CAPACITY: usize = 2;


/// A group of setups: the loadouts that switch together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SetupGroup {
    /// Shells and consumables, `TankSetupGroupsId.EQUIPMENT_AND_SHELLS`.
    EquipmentAndShells = 1,
    /// Optional devices and battle boosters, `TankSetupGroupsId.OPTIONAL_DEVICES_AND_BOOSTERS`.
    DevicesAndBoosters = 2,
}

impl SetupGroup {

    /// Every group, in the order of their ids.
    pub const ALL: [Self; 2] = [Self::EquipmentAndShells, Self::DevicesAndBoosters];

    /// The group of this id in the client's `TankSetupGroupsId`, if there is one.
    pub fn from_wire(id: i64) -> Option<Self> {
        match id {
            1 => Some(Self::EquipmentAndShells),
            2 => Some(Self::DevicesAndBoosters),
            _ => None,
        }
    }

    /// Its id in the client's `TankSetupGroupsId`.
    pub fn wire(self) -> i64 {
        self as i64
    }

    /// The name of the post-progression feature that gives a vehicle the setups of this
    /// group, `FEATURE_BY_GROUP_ID`.
    pub fn feature(self) -> &'static str {
        match self {
            Self::EquipmentAndShells => SHELLS_CONSUMABLES_SWITCH,
            Self::DevicesAndBoosters => OPT_DEV_BOOSTERS_SWITCH,
        }
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn ids_and_features() {

        for group in SetupGroup::ALL {
            assert_eq!(SetupGroup::from_wire(group.wire()), Some(group));
        }

        assert_eq!(SetupGroup::EquipmentAndShells.feature(), "shells_consumables_switch");
        assert_eq!(SetupGroup::DevicesAndBoosters.feature(), "opt_dev_boosters_switch");

        for id in [-1, 0, 3, 256] {
            assert_eq!(SetupGroup::from_wire(id), None);
        }

    }

}
