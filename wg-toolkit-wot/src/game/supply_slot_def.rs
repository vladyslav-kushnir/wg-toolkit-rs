//! The supply slots vehicles are given, from the game's
//! `scripts/item_defs/vehicles/common/supply_slot_types.xml`: each slot id is for one kind
//! of item, an optional device, a shell, or equipment of one equipment type. A vehicle
//! lists the ids of its slots in its `supplySlots`. From decompiled source,
//! `items/components/supply_slots_components.py:93-110` and `:144-163`.

use std::collections::HashMap;
use std::io;

use wgtk::res::fs::ResFilesystem;

use super::equipment_type::EquipmentType;
use super::item_defs;


/// Where the supply slots are defined.
const SUPPLY_SLOT_TYPES_PATH: &str = "scripts/item_defs/vehicles/common/supply_slot_types.xml";


/// What a supply slot takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupplySlotKind {
    /// An optional device.
    OptionalDevice,
    /// Equipment of this type: consumables and battle boosters have slots of their own.
    Equipment(EquipmentType),
    /// A shell.
    Shell,
}

/// The supply slot definitions, by slot id.
#[derive(Debug, Clone)]
pub struct SupplySlotDefs {
    /// What each slot takes, by its id.
    kinds: HashMap<u16, SupplySlotKind>,
}

impl SupplySlotDefs {

    /// Read the supply slots of the game's definitions.
    pub fn load(fs: &ResFilesystem) -> io::Result<Self> {

        let root = item_defs::read_xml(fs, SUPPLY_SLOT_TYPES_PATH)?;
        let slots = root.get_child_element("slots")
            .ok_or_else(|| item_defs::invalid(format!("{SUPPLY_SLOT_TYPES_PATH}: no slots")))?;

        let mut kinds = HashMap::new();
        for (_, slot) in slots.iter_child_elements() {

            let id = slot.get_child_integer("id")
                .and_then(|id| u16::try_from(id).ok())
                .ok_or_else(|| item_defs::invalid(format!("{SUPPLY_SLOT_TYPES_PATH}: a slot has no id")))?;

            let kind = match slot.get_child_string("type").map(str::trim) {
                Some("optionalDevice") => SupplySlotKind::OptionalDevice,
                Some("shell") => SupplySlotKind::Shell,
                Some("equipment") => {
                    let equipment_type = slot.get_child_element("meta")
                        .and_then(|meta| meta.get_child_string("equipmentType"))
                        .and_then(|name| EquipmentType::from_name(name.trim()))
                        .ok_or_else(|| item_defs::invalid(format!("{SUPPLY_SLOT_TYPES_PATH}: slot {id} has no equipment type")))?;
                    SupplySlotKind::Equipment(equipment_type)
                }
                other => return Err(item_defs::invalid(format!("{SUPPLY_SLOT_TYPES_PATH}: slot {id} is of type {other:?}"))),
            };

            kinds.insert(id, kind);

        }

        Ok(Self { kinds })

    }

    /// What the slot of this id takes, if there is one.
    pub fn kind(&self, slot_id: u16) -> Option<SupplySlotKind> {
        self.kinds.get(&slot_id).copied()
    }

}
