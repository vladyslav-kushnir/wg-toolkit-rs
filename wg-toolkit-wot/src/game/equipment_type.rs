//! The kinds of equipment, which decide the supply slots it fits: from decompiled source,
//! `EQUIPMENT_TYPE_NAMES` and `EQUIPMENT_TYPES` of `common/items/__init__.py`, numbered by
//! their position there.

/// What kind of equipment an item is, its `type` in `equipments.xml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EquipmentType {
    /// A consumable of the hangar's equipment slots: repair kit, extinguisher...
    Regular = 0,
    /// A battle booster, the equipment slot of its own.
    BattleBoosters = 1,
    /// A battle ability of a game mode, which no hangar slot holds.
    BattleAbilities = 2,
}

impl EquipmentType {

    /// The type of this name in `equipments.xml`, if one.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "regular" => Some(Self::Regular),
            "battleBoosters" => Some(Self::BattleBoosters),
            "battleAbilities" => Some(Self::BattleAbilities),
            _ => None,
        }
    }

}
