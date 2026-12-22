//! An optional device or an equipment, as `optional_devices.xml` and `equipments.xml`
//! define it, as far as fitting it to a vehicle needs: its tags, whether it can be taken
//! off, which vehicles it fits and which other items it can't be fitted beside. From
//! decompiled source, `common/items/artefacts.py:105-280` and `:577-625`.

use std::collections::HashSet;
use std::io;

use wgtk::pxml::Element;

use super::vehicle_filter_def::VehicleFilterDef;
use super::items::{IntCompactDescr, ItemType};
use super::equipment_type::EquipmentType;
use super::vehicle_slots::VehicleSlots;


/// An optional device or an equipment, see the module's documentation.
#[derive(Debug, Clone)]
pub struct ArtefactDef {
    /// Its integer descriptor.
    descr: IntCompactDescr,
    /// Its tags, which the filters of other items test, and its kind of device is read
    /// from.
    tags: HashSet<String>,
    /// Whether it can be taken off a vehicle and kept: else it is destroyed, unless paid
    /// for.
    removable: bool,
    /// What kind of equipment it is, if it is equipment.
    equipment_type: Option<EquipmentType>,
    /// The vehicles it fits, any if none.
    vehicle_filter: Option<VehicleFilterDef>,
    /// The tags of the items it can't be installed beside.
    installed_conflicts: HashSet<String>,
    /// The tags of the active equipment it can't be installed beside.
    active_conflicts: HashSet<String>,
}

impl ArtefactDef {

    /// The item of this section of its file, `optional_devices.xml` or `equipments.xml`,
    /// of this type, if the section has an id.
    pub fn read(item_type: ItemType, nation: u8, section: &Element) -> io::Result<Option<Self>> {

        let Some(id) = section.get_child_integer("id").and_then(|id| u16::try_from(id).ok()) else {
            return Ok(None);
        };

        let equipment_type = (item_type == ItemType::Equipment).then(|| {
            section.get_child_string("type")
                .map(str::trim)
                .and_then(EquipmentType::from_name)
                .unwrap_or(EquipmentType::Regular)
        });

        let incompatible = section.get_child_element("incompatibleTags");

        Ok(Some(Self {
            descr: IntCompactDescr { item_type, nation, id },
            tags: Self::split_tags(section.get_child_string("tags")),
            removable: section.get_child_boolean("removable").unwrap_or(false),
            equipment_type,
            vehicle_filter: section.get_child_element("vehicleFilter").map(VehicleFilterDef::read).transpose()?,
            installed_conflicts: Self::read_conflicts(incompatible, "installed"),
            active_conflicts: Self::read_conflicts(incompatible, "active"),
        }))

    }

    /// The tags of a space-separated list, if there is one.
    fn split_tags(tags: Option<&str>) -> HashSet<String> {
        tags.unwrap_or_default().split_whitespace().map(str::to_string).collect()
    }

    /// The tags of the `incompatibleTags` part of this name, joined.
    fn read_conflicts(incompatible: Option<&Element>, part: &str) -> HashSet<String> {
        incompatible.into_iter()
            .flat_map(|incompatible| incompatible.iter_children(part))
            .filter_map(|tags| tags.as_string())
            .flat_map(str::split_whitespace)
            .map(str::to_string)
            .collect()
    }

    // -- What it is --

    /// Its integer descriptor.
    pub fn descr(&self) -> IntCompactDescr {
        self.descr
    }

    /// Whether it can be taken off a vehicle and kept.
    pub fn removable(&self) -> bool {
        self.removable
    }

    /// What kind of equipment it is, if it is equipment.
    pub fn equipment_type(&self) -> Option<EquipmentType> {
        self.equipment_type
    }

    /// Make it one that can, or can't, be taken off for free.
    #[cfg(test)]
    pub fn set_removable(&mut self, removable: bool) {
        self.removable = removable;
    }

    /// Whether it is a deluxe device, `isDeluxe`.
    pub fn deluxe(&self) -> bool {
        self.tags.contains("deluxe")
    }

    /// Its modernization level, 1 to 3, if it is a modernized device: `isModernized`
    /// holds for any tag starting with `modernized`, and `canUseDemountKit` names
    /// `modernized_2` and `modernized_3`, a plain `modernized` tag being the first level.
    pub fn modernized_level(&self) -> Option<u8> {

        if !self.tags.iter().any(|tag| tag.starts_with("modernized")) {
            return None;
        }

        [2, 3].into_iter().find(|level| self.tags.contains(&format!("modernized_{level}"))).or(Some(1))

    }

    // -- What it fits --

    /// Whether it fits the vehicle's type, `checkCompatibilityWithVehicle`.
    pub fn fits_vehicle(&self, vehicle: &VehicleSlots) -> bool {
        self.vehicle_filter.as_ref().is_none_or(|filter| filter.allows(vehicle))
    }

    /// Whether it can be installed beside the other, `checkCompatibilityWithOther`: not
    /// the same item, and its `installed` conflicts don't name a tag of the other.
    pub fn fits_beside(&self, other: &Self) -> bool {
        self.descr != other.descr && self.installed_conflicts.is_disjoint(&other.tags)
    }

    /// Whether it can be installed beside the other as active equipment,
    /// `checkCompatibilityWithActiveOther`: not the same item, and its `active` conflicts
    /// don't name a tag of the other.
    pub fn fits_beside_active(&self, other: &Self) -> bool {
        self.descr != other.descr && self.active_conflicts.is_disjoint(&other.tags)
    }

}
