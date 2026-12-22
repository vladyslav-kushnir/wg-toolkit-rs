//! What a vehicle type offers for fitting, and what the filters of optional devices and
//! equipment judge it by: its nation, level and tags in its nation's `list.xml`, and the
//! supply slots its `<supplySlots>` lists.

use std::collections::HashSet;

use super::supply_slot_def::{SupplySlotDefs, SupplySlotKind};
use super::equipment_type::EquipmentType;


/// The most optional devices a vehicle holds, `MAX_OPTIONAL_DEVICES_SLOTS` of
/// `common/items/vehicles.py:123`, from decompiled source.
const MAX_DEVICE_SLOTS: usize = 4;


/// A vehicle type's fitting slots and the properties filters check, see the module's
/// documentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VehicleSlots {
    /// Its nation's index.
    nation: u8,
    /// Its level, 1 to 11.
    level: u8,
    /// Its tags in its nation's `list.xml`: its class, its roles, and the tags that tell
    /// which optional devices fit it.
    tags: HashSet<String>,
    /// How many optional devices it holds.
    device_slots: usize,
    /// How many consumables it holds.
    equipment_slots: usize,
    /// How many battle boosters it holds.
    booster_slots: usize,
}

impl VehicleSlots {

    /// The slots of a vehicle of this nation, level and tags, whose `supplySlots` list
    /// these slot ids, defined by `slot_defs`. A slot the definitions don't know is not
    /// counted.
    pub fn new(nation: u8, level: u8, tags: HashSet<String>, slot_ids: &[u16], slot_defs: &SupplySlotDefs) -> Self {

        Self {
            nation,
            level,
            tags,
            device_slots: Self::count(slot_ids, slot_defs, SupplySlotKind::OptionalDevice).min(MAX_DEVICE_SLOTS),
            equipment_slots: Self::count(slot_ids, slot_defs, SupplySlotKind::Equipment(EquipmentType::Regular)),
            booster_slots: Self::count(slot_ids, slot_defs, SupplySlotKind::Equipment(EquipmentType::BattleBoosters)),
        }

    }

    /// How many of these slot ids take this kind of item.
    fn count(slot_ids: &[u16], slot_defs: &SupplySlotDefs, wanted: SupplySlotKind) -> usize {
        slot_ids.iter().filter(|&&id| slot_defs.kind(id) == Some(wanted)).count()
    }

    /// A vehicle of this nation, level and tags, with no slots.
    #[cfg(test)]
    pub fn with_type(nation: u8, level: u8, tags: &[&str]) -> Self {
        Self {
            nation,
            level,
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
            device_slots: 0,
            equipment_slots: 0,
            booster_slots: 0,
        }
    }

    /// Its nation's index.
    pub fn nation(&self) -> u8 {
        self.nation
    }

    /// Its level.
    pub fn level(&self) -> u8 {
        self.level
    }

    /// Its tags.
    pub fn tags(&self) -> &HashSet<String> {
        &self.tags
    }

    /// How many optional devices it holds.
    pub fn device_slots(&self) -> usize {
        self.device_slots
    }

    /// How many consumables it holds.
    pub fn equipment_slots(&self) -> usize {
        self.equipment_slots
    }

    /// How many battle boosters it holds.
    pub fn booster_slots(&self) -> usize {
        self.booster_slots
    }

}
