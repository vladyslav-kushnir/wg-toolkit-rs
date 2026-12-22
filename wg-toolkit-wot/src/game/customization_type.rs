//! The kinds of customization items, `CustomizationType` of the client's
//! `common/items/components/c11n_constants.py:38-51`, and how an item of each is
//! identified (`makeIntCompactDescrByID('customizationItem', type, id)`,
//! `common/items/__init__.py:249-252`): the integer descriptor of an item is its id, then
//! its customization type where other items have their nation, then the item type 12.

use super::items::{IntCompactDescr, ItemType};


/// A kind of customization item, as the client numbers it. The kinds the game's item
/// lists define only: item groups and fonts are not items an account owns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CustomizationType {
    /// A paint, a colour of the vehicle's parts.
    Paint = 1,
    /// A camouflage.
    Camouflage = 2,
    /// An emblem or an inscription.
    Decal = 3,
    /// A style, a whole outfit sold as one item.
    Style = 4,
    /// A modification, an effect such as ageing the paint.
    Modification = 5,
    /// A projection decal.
    ProjectionDecal = 7,
    /// An insignia.
    Insignia = 8,
    /// A personal number.
    PersonalNumber = 9,
    /// A sequence, an animation of a style.
    Sequence = 11,
    /// An attachment, a 3D object fixed to the vehicle.
    Attachment = 12,
    /// A stat tracker.
    StatTracker = 13,
}

impl CustomizationType {

    /// Every kind the game's item lists define, in the order the client reads them
    /// (`readCustomizationCacheFromXml`).
    pub const ALL: [Self; 11] = [
        Self::Paint,
        Self::Camouflage,
        Self::Modification,
        Self::Decal,
        Self::ProjectionDecal,
        Self::Style,
        Self::Insignia,
        Self::PersonalNumber,
        Self::Sequence,
        Self::Attachment,
        Self::StatTracker,
    ];

    /// The kind of this client number, if one of those the item lists define.
    pub fn from_wire(number: i64) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| *kind as i64 == number)
    }

    /// The kind of the item of this descriptor, if it is a customization item of a known
    /// kind.
    pub fn of(descr: IntCompactDescr) -> Option<Self> {
        if descr.item_type == ItemType::Customization {
            Self::from_wire(i64::from(descr.nation))
        } else {
            None
        }
    }

    /// The descriptor of the item of this kind and id.
    pub fn descr(self, id: u16) -> IntCompactDescr {
        IntCompactDescr {
            item_type: ItemType::Customization,
            nation: self as u8,
            id,
        }
    }

    /// The name of an item of this kind in the item lists' groups, `projection_decal`
    /// say.
    pub fn section(self) -> &'static str {
        match self {
            Self::Paint => "paint",
            Self::Camouflage => "camouflage",
            Self::Decal => "decal",
            Self::Style => "style",
            Self::Modification => "modification",
            Self::ProjectionDecal => "projection_decal",
            Self::Insignia => "insignia",
            Self::PersonalNumber => "personal_number",
            Self::Sequence => "sequence",
            Self::Attachment => "attachment",
            Self::StatTracker => "stat_tracker",
        }
    }

    /// The directory of this kind's item list under `scripts/item_defs/customization`,
    /// its section's name in the plural.
    pub fn folder(self) -> String {
        format!("{}s", self.section())
    }

}

#[cfg(test)]
mod tests {

    use super::*;

    /// A paint's integer descriptor, from the client's formula `(id << 8) + 12 + (type << 4)`.
    #[test]
    fn descriptors_follow_the_clients_formula() {

        let descr = CustomizationType::Paint.descr(200);
        assert_eq!(descr.to_int(), (200 << 8) + 12 + (1 << 4));

        let style = CustomizationType::Style.descr(128);
        assert_eq!(style.to_int(), (128 << 8) + 12 + (4 << 4));
        assert_eq!(IntCompactDescr::from_int(style.to_int()), Some(style));
        assert_eq!(CustomizationType::of(style), Some(CustomizationType::Style));

    }

    #[test]
    fn names_and_numbers() {

        assert_eq!(CustomizationType::from_wire(7), Some(CustomizationType::ProjectionDecal));
        assert_eq!(CustomizationType::from_wire(6), None);
        assert_eq!(CustomizationType::from_wire(10), None);
        assert_eq!(CustomizationType::ProjectionDecal.folder(), "projection_decals");
        assert_eq!(CustomizationType::of(IntCompactDescr { item_type: ItemType::Shell, nation: 1, id: 1 }), None);

    }

}
