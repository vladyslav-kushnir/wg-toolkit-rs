//! The rules for fitting optional devices and equipment to a vehicle, as the client
//! applies them to what it asks, over the game's definitions of both.
//!
//! The rules of optional devices are `VehicleDescr.mayInstallOptionalDevice` and
//! `mayInstallOptDevsSequence`, `common/items/vehicles.py:883-923`: the slot exists, the
//! device is not there already, it fits the vehicle's type, and none of the others'
//! tags is one its definition forbids beside it. Those of equipment are
//! `Equipment.mayInstall`, `gui/shared/gui_items/artefacts.py:148-159`, and the slot's
//! equipment type, `EquipmentSlot._checkSlotCompatibility`,
//! `common/items/components/supply_slots_components.py:101-110`. All from decompiled
//! source. Battle boosters fit any vehicle, `gui/shared/gui_items/artefacts.py:308-310`.

use std::io;

use wgtk::res::fs::ResFilesystem;

use crate::game::items::{IntCompactDescr, ItemType};
use crate::game::artefact_catalog::ArtefactCatalog;
use crate::game::artefact_def::ArtefactDef;
use crate::game::equipment_type::EquipmentType;
use crate::game::vehicle_slots::VehicleSlots;

use super::refusal::Refusal;


/// The fitting rules, see the module's documentation.
#[derive(Debug, Clone)]
pub struct FittingRules {
    /// The optional devices and equipment they are over.
    catalog: ArtefactCatalog,
}

impl FittingRules {

    /// The rules over the game's definitions.
    pub fn load(fs: &ResFilesystem) -> io::Result<Self> {
        Ok(Self { catalog: ArtefactCatalog::load(fs)? })
    }

    // -- Optional devices --

    /// The optional device of this integer descriptor, if the game has one.
    pub fn device(&self, item: i64) -> Result<&ArtefactDef, Refusal> {
        self.artefact(item, ItemType::OptionalDevice, "not an optional device")
    }

    /// Whether this device can be installed in this slot of a vehicle, whose slots hold
    /// these devices, the slot's own being replaced: `mayInstallOptionalDevice`.
    pub fn check_device_install(&self, vehicle: &VehicleSlots, devices: &[i64], item: i64, slot: usize) -> Result<(), Refusal> {

        let device = self.device(item)?;

        if devices.contains(&item) {
            return Err(Refusal::Failure("the device is already installed"));
        }
        if slot >= vehicle.device_slots() {
            return Err(Refusal::WrongArgs("no such slot"));
        }

        for (index, &other) in devices.iter().enumerate() {
            if index != slot && other != 0 && !device.fits_beside(self.device(other)?) {
                return Err(Refusal::Failure("a similar device is already installed"));
            }
        }

        if !device.fits_vehicle(vehicle) {
            return Err(Refusal::Failure("the device is not for this vehicle"));
        }

        Ok(())

    }

    /// Whether these devices can be the whole layout of a vehicle's slots:
    /// `mayInstallOptDevsSequence`. Each, empty slots (`0`) aside, is an optional device
    /// that fits the vehicle, and no two are similar.
    pub fn check_devices_sequence(&self, vehicle: &VehicleSlots, devices: &[i64]) -> Result<(), Refusal> {

        if devices.len() > vehicle.device_slots() {
            return Err(Refusal::WrongArgs("more devices than slots"));
        }

        for (index, &item) in devices.iter().enumerate() {

            if item == 0 {
                continue;
            }

            let device = self.device(item)?;
            if !device.fits_vehicle(vehicle) {
                return Err(Refusal::Failure("the device is not for this vehicle"));
            }

            for &other in &devices[index + 1..] {
                if other != 0 && !device.fits_beside(self.device(other)?) {
                    return Err(Refusal::Failure("similar devices in the layout"));
                }
            }

        }

        Ok(())

    }

    // -- Equipment --

    /// The equipment of this integer descriptor, if the game has some.
    pub fn equipment(&self, item: i64) -> Result<&ArtefactDef, Refusal> {
        self.artefact(item, ItemType::Equipment, "not an equipment")
    }

    /// Whether this is the whole equipment layout of a vehicle: its consumables, then its
    /// battle boosters, each of the equipment type of its slot, the consumables fitting
    /// the vehicle and each other.
    pub fn check_equipment(&self, vehicle: &VehicleSlots, consumables: &[i64], boosters: &[i64]) -> Result<(), Refusal> {

        for &item in consumables {
            if item != 0 && self.equipment(item)?.equipment_type() != Some(EquipmentType::Regular) {
                return Err(Refusal::WrongArgs("not a consumable"));
            }
        }
        for &item in boosters {
            if item != 0 && self.equipment(item)?.equipment_type() != Some(EquipmentType::BattleBoosters) {
                return Err(Refusal::WrongArgs("not a battle booster"));
            }
        }

        for (index, &item) in consumables.iter().enumerate() {

            if item == 0 {
                continue;
            }

            let equipment = self.equipment(item)?;
            if !equipment.fits_vehicle(vehicle) {
                return Err(Refusal::Failure("the equipment is not for this vehicle"));
            }

            for &other in &consumables[index + 1..] {
                if other != 0 && other != item && !self.fit_together(equipment, self.equipment(other)?) {
                    return Err(Refusal::Failure("the equipment does not go with the equipment installed"));
                }
            }

        }

        Ok(())

    }

    /// The slots, among these consumables, of those that can't be installed beside this
    /// one: they leave when it comes.
    pub fn conflicting_consumables(&self, consumables: &[i64], item: i64) -> Result<Vec<usize>, Refusal> {

        let equipment = self.equipment(item)?;
        let mut conflicts = Vec::new();

        for (index, &other) in consumables.iter().enumerate() {
            if other != 0 && other != item && !self.fit_together(equipment, self.equipment(other)?) {
                conflicts.push(index);
            }
        }

        Ok(conflicts)

    }

    /// Whether two different equipment can be installed together, as `Equipment.mayInstall`
    /// checks each against the other: the installed one's active conflicts against the
    /// new, the new one's installed conflicts against the installed.
    fn fit_together(&self, new: &ArtefactDef, installed: &ArtefactDef) -> bool {
        installed.fits_beside_active(new) && new.fits_beside(installed)
            && new.fits_beside_active(installed) && installed.fits_beside(new)
    }

    // -- Both --

    /// The item of this integer descriptor, if it is of this type and the game has one.
    fn artefact(&self, item: i64, item_type: ItemType, not_one: &'static str) -> Result<&ArtefactDef, Refusal> {
        IntCompactDescr::from_int(item)
            .filter(|descr| descr.item_type == item_type)
            .and_then(|descr| self.catalog.artefact(descr))
            .ok_or(Refusal::WrongArgs(not_one))
    }

    /// Every optional device and equipment.
    #[cfg(test)]
    pub fn catalog(&self) -> &ArtefactCatalog {
        &self.catalog
    }

    /// Every optional device and equipment, to change.
    #[cfg(test)]
    pub fn catalog_mut(&mut self) -> &mut ArtefactCatalog {
        &mut self.catalog
    }

}

#[cfg(test)]
mod tests {

    use crate::game::item_defs::VehicleDef;

    use super::super::removal_cost::RemovalCost;
    use super::super::shop;
    use super::*;

    /// With the game's `res` directory in `WGT_RES_PATH`: a level 5 vehicle has three
    /// optional device slots, three consumable slots and a booster slot; the deluxe
    /// configuration, for level 5 and up, fits it and not a level 1 vehicle; a deluxe
    /// device's removal costs crystal, and every kind of equipment is in the game's data.
    #[test]
    fn real_slots_and_filters() {

        let Ok(res) = std::env::var("WGT_RES_PATH") else { return };
        let fs = ResFilesystem::new(res).unwrap();
        let rules = FittingRules::load(&fs).unwrap();

        let a20 = VehicleDef::load(&fs, "ussr", "R12_A-20").unwrap().slots;
        let cunningham = VehicleDef::load(&fs, "usa", "A01_T1_Cunningham").unwrap().slots;
        assert_eq!((a20.level(), a20.device_slots(), a20.equipment_slots(), a20.booster_slots()), (5, 3, 3, 1));
        assert_eq!(cunningham.level(), 1);
        assert!(a20.tags().contains("lightTank"));

        let deluxe = IntCompactDescr { item_type: ItemType::OptionalDevice, nation: 15, id: 43 };
        let definition = rules.device(deluxe.to_int()).unwrap();
        assert!(definition.deluxe() && !definition.removable());
        assert_eq!(RemovalCost::of(definition), RemovalCost::Crystal(shop::PAID_DELUXE_REMOVAL_CRYSTAL));

        assert_eq!(rules.check_device_install(&a20, &[0, 0, 0], deluxe.to_int(), 0), Ok(()));
        // A level 1 vehicle has no slot of the kind, and the filter is the level's.
        assert_eq!(cunningham.device_slots(), 0);
        assert!(definition.fits_vehicle(&a20) && !definition.fits_vehicle(&cunningham));
        assert_eq!(rules.check_device_install(&cunningham, &[], deluxe.to_int(), 0), Err(Refusal::WrongArgs("no such slot")));
        assert_eq!(rules.check_devices_sequence(&a20, &[0, deluxe.to_int(), 0]), Ok(()));
        assert_eq!(rules.check_devices_sequence(&cunningham, &[deluxe.to_int()]), Err(Refusal::WrongArgs("more devices than slots")));
        // The first device of a kind, and the same again, which a slot refuses.
        assert_eq!(rules.check_device_install(&a20, &[deluxe.to_int(), 0, 0], deluxe.to_int(), 1), Err(Refusal::Failure("the device is already installed")));
        assert_eq!(rules.check_device_install(&a20, &[0, 0, 0], deluxe.to_int(), 3), Err(Refusal::WrongArgs("no such slot")));
        assert_eq!(rules.check_device_install(&a20, &[0, 0, 0], 0, 0), Err(Refusal::WrongArgs("not an optional device")));

        // Equipment of every type is defined, and a booster can't be a device.
        let types = rules.catalog().artefacts()
            .filter_map(ArtefactDef::equipment_type)
            .collect::<Vec<_>>();
        for equipment_type in [EquipmentType::Regular, EquipmentType::BattleBoosters, EquipmentType::BattleAbilities] {
            assert!(types.contains(&equipment_type), "{equipment_type:?}");
        }
        let devices = rules.catalog().artefacts().filter(|artefact| artefact.descr().item_type == ItemType::OptionalDevice).count();
        assert!(devices > 80, "{devices} devices");
        let booster = rules.catalog().artefacts()
            .find(|artefact| artefact.equipment_type() == Some(EquipmentType::BattleBoosters))
            .map(ArtefactDef::descr)
            .unwrap();
        assert_eq!(rules.device(booster.to_int()).unwrap_err(), Refusal::WrongArgs("not an optional device"));
        assert_eq!(rules.check_equipment(&a20, &[booster.to_int(), 0, 0], &[0]), Err(Refusal::WrongArgs("not a consumable")));
        assert_eq!(rules.check_equipment(&a20, &[0, 0, 0], &[booster.to_int()]), Ok(()));

    }

}
