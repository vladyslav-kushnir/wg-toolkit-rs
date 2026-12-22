//! What the player pays to take off an optional device that can't be taken off for free,
//! in the currency the shop gives it. From decompiled source, `OptionalDevice.getRemovalPrice`,
//! `gui/shared/gui_items/artefacts.py:558-581`.

use crate::game::artefact_def::ArtefactDef;

use super::shop;


/// The price of a paid removal, see the module's documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovalCost {
    /// This much gold: regular, trophy and first level modernized devices.
    Gold(i64),
    /// This much crystal: deluxe devices.
    Crystal(i64),
    /// This much equipment coin: second and third level modernized devices.
    EquipCoin(i64),
}

impl RemovalCost {

    /// What taking this device off costs, in the order the client checks: modernized by
    /// level, then deluxe, then the rest.
    pub fn of(device: &ArtefactDef) -> Self {
        match device.modernized_level() {
            Some(2) => Self::EquipCoin(shop::PAID_MODERNIZED_2_REMOVAL_EQUIP_COIN),
            Some(3) => Self::EquipCoin(shop::PAID_MODERNIZED_3_REMOVAL_EQUIP_COIN),
            _ if device.deluxe() => Self::Crystal(shop::PAID_DELUXE_REMOVAL_CRYSTAL),
            _ => Self::Gold(shop::PAID_REMOVAL_GOLD),
        }
    }

}

#[cfg(test)]
mod tests {

    use wgtk::pxml::{Element, Value};

    use crate::game::items::ItemType;

    use super::*;

    /// A device of these tags.
    fn device(tags: &str) -> ArtefactDef {

        let mut section = Element::new();
        section.add_children("id", Value::Integer(1));
        section.add_children("tags", Value::String(tags.to_string()));

        ArtefactDef::read(ItemType::OptionalDevice, 15, &section).unwrap().unwrap()

    }

    /// Regular, trophy and first level modernized devices cost gold; deluxe ones crystal;
    /// higher modernized ones equipment coin, whichever other tags they have.
    #[test]
    fn by_kind() {

        assert_eq!(RemovalCost::of(&device("rammer firepower")), RemovalCost::Gold(10));
        assert_eq!(RemovalCost::of(&device("rammer trophyBasic")), RemovalCost::Gold(10));
        assert_eq!(RemovalCost::of(&device("rammer trophyUpgraded")), RemovalCost::Gold(10));
        assert_eq!(RemovalCost::of(&device("rammer modernized_1")), RemovalCost::Gold(10));
        assert_eq!(RemovalCost::of(&device("rammer modernized")), RemovalCost::Gold(10));
        assert_eq!(RemovalCost::of(&device("rammer deluxe")), RemovalCost::Crystal(200));
        assert_eq!(RemovalCost::of(&device("rammer modernized_2")), RemovalCost::EquipCoin(50));
        assert_eq!(RemovalCost::of(&device("rammer modernized_3")), RemovalCost::EquipCoin(100));
        assert_eq!(RemovalCost::of(&device("deluxe modernized_2")), RemovalCost::EquipCoin(50));

    }

}
