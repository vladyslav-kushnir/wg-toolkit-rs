//! The decorations (toys) of Holiday Ops and the slots they hang in, read from the client's
//! own `ho27` files: which toys exist and of what type, and which slots each customization
//! object opens at which of its levels.

use std::io;

use wgtk::res::fs::ResFilesystem;
use wgtk::pxml::Element;

use crate::game::item_defs;

use super::customization_object::CustomizationObject;


/// The directory of the client's Holiday Ops item files, in its resources.
const ITEMS_DIR: &str = "holiday_ops/scripts/item_defs/ho27";
/// The `dropSource` of the toys an object's upgrades grant: the client's
/// `ToyDropSources.CUSTOMIZATION_OBJECTS`. The toys of the other sources (boxes, guests, the
/// sack owner, the advent calendar) come from their own features.
const UPGRADE_DROP_SOURCE: &str = "customization_objects";


/// A decoration slot of a customization object, one of the client's `slots.xml`.
#[derive(Debug, Clone)]
pub struct ToySlotDef {
    /// The slot's id, which indexes the account's `slots`.
    id: i64,
    /// The type of toy the slot takes.
    kind: String,
    /// The level of its object at which the slot opens.
    unlock_level: i64,
    /// The object the slot is on.
    object: CustomizationObject,
}

impl ToySlotDef {

    /// The slot's id, which indexes the account's `slots`.
    pub fn id(&self) -> i64 {
        self.id
    }

}

/// A decoration, one of the client's `toys.xml`.
#[derive(Debug, Clone)]
pub struct ToyDef {
    /// The toy's id.
    id: i64,
    /// The toy's type, which the slots it hangs in share.
    kind: String,
    /// Where the toy comes from, the client's `ToyDropSources`.
    drop_source: String,
}

impl ToyDef {

    /// The toy's id.
    pub fn id(&self) -> i64 {
        self.id
    }

}

/// A slot, with the toys the account owns for it.
#[derive(Debug)]
pub struct ToyOffer<'a> {
    /// The slot.
    slot_def: &'a ToySlotDef,
    /// Whether the slot is open, its object being at its level.
    is_open: bool,
    /// The toys the account owns for the slot, which it may hang once the slot is open.
    toy_defs: Vec<&'a ToyDef>,
}

impl<'a> ToyOffer<'a> {

    /// The slot.
    pub fn slot_def(&self) -> &'a ToySlotDef {
        self.slot_def
    }

    /// Whether the slot is open: toys may be hung in it.
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// The toys the account may hang in the slot.
    pub fn toy_defs(&self) -> &[&'a ToyDef] {
        &self.toy_defs
    }

}

/// Every toy and slot of Holiday Ops.
#[derive(Debug, Clone, Default)]
pub struct ToyCatalog {
    /// The slots of every customization object, in the order of their files.
    slot_defs: Vec<ToySlotDef>,
    /// The toys, in the order of their file.
    toy_defs: Vec<ToyDef>,
}

impl ToyCatalog {

    /// Read the catalog from the client's resources.
    pub fn load(fs: &ResFilesystem) -> io::Result<Self> {

        let mut slot_defs = Vec::new();
        for object in CustomizationObject::ALL {
            let slots = item_defs::read_xml(fs, &format!("{ITEMS_DIR}/{}", object.slots_file()))?;
            for (_, slot) in slots.iter_child_elements() {
                slot_defs.push(read_slot_def(slot, object)?);
            }
        }

        let toys = item_defs::read_xml(fs, &format!("{ITEMS_DIR}/toys.xml"))?;
        let toy_defs = toys.iter_child_elements()
            .map(|(_, toy)| read_toy_def(toy))
            .collect::<io::Result<Vec<_>>>()?;

        Ok(Self { slot_defs, toy_defs })

    }

    /// Every slot, for objects at the levels given, with the toys the account owns for it:
    /// the toys of its type that upgrades grant, `customization_objects` ones, in the order of
    /// their ids, and as many of them as the object's level is of its highest one. The
    /// client's files hold them in multiples of five for an object's five upgrades. Every
    /// slot of a type gets them from the first upgrade, open or not, so that a slot opening
    /// grants nothing more.
    pub fn offers(&self, object_level: impl Fn(CustomizationObject) -> i64, max_level: i64) -> Vec<ToyOffer<'_>> {

        self.slot_defs.iter().map(|slot_def| {
            let level = object_level(slot_def.object);
            let upgrade_toy_defs = self.toy_defs.iter()
                .filter(|toy_def| toy_def.kind == slot_def.kind && toy_def.drop_source == UPGRADE_DROP_SOURCE)
                .collect::<Vec<_>>();
            let owned = upgrade_toy_defs.len() * level.clamp(0, max_level) as usize / max_level as usize;
            ToyOffer {
                slot_def,
                is_open: level >= slot_def.unlock_level,
                toy_defs: upgrade_toy_defs.into_iter().take(owned).collect(),
            }
        }).collect()

    }

}

/// Read a slot of an object's slots file. A slot with no level opens at once.
fn read_slot_def(slot: &Element, object: CustomizationObject) -> io::Result<ToySlotDef> {
    Ok(ToySlotDef {
        id: read_integer(slot, "id")?,
        kind: read_string(slot, "type")?,
        unlock_level: slot.get_child_integer("unlockLevelID").unwrap_or(0),
        object,
    })
}

/// Read a toy of the toys file.
fn read_toy_def(toy: &Element) -> io::Result<ToyDef> {
    Ok(ToyDef {
        id: read_integer(toy, "id")?,
        kind: read_string(toy, "type")?,
        drop_source: read_string(toy, "dropSource")?,
    })
}

/// Read an integer child.
fn read_integer(element: &Element, name: &str) -> io::Result<i64> {
    element.get_child_integer(name)
        .ok_or_else(|| item_defs::invalid(format!("no integer {name} in a Holiday Ops item")))
}

/// Read a text child, without its padding.
fn read_string(element: &Element, name: &str) -> io::Result<String> {
    element.get_child_string(name)
        .map(|value| value.trim().to_string())
        .ok_or_else(|| item_defs::invalid(format!("no {name} in a Holiday Ops item")))
}

#[cfg(test)]
impl ToyCatalog {

    /// A small catalog for tests: two ball slots of the tree, opening at levels 2 and 3, ten
    /// balls from upgrades and five from boxes, and a slot of a type with no toy from upgrades.
    pub fn sample() -> Self {

        let slot_def = |id, kind: &str, unlock_level| ToySlotDef {
            id,
            kind: kind.to_string(),
            unlock_level,
            object: CustomizationObject::Tree,
        };

        Self {
            slot_defs: vec![slot_def(1, "ball", 2), slot_def(2, "ball", 3), slot_def(3, "color_fir", 0)],
            toy_defs: (1..=15)
                .map(|id| ToyDef {
                    id,
                    kind: "ball".to_string(),
                    drop_source: (if id <= 10 { UPGRADE_DROP_SOURCE } else { "big_boxes" }).to_string(),
                })
                .collect(),
        }

    }

}
#[cfg(test)]
mod tests {

    use super::*;

    /// The highest level of the objects in these tests.
    const MAX_LEVEL: i64 = 5;

    fn catalog() -> ToyCatalog {
        ToyCatalog::sample()
    }

    fn owned(catalog: &ToyCatalog, level: i64, slot_id: i64) -> Vec<i64> {
        catalog.offers(|_| level, MAX_LEVEL).iter()
            .find(|offer| offer.slot_def().id() == slot_id)
            .map(|offer| offer.toy_defs().iter().map(|toy_def| toy_def.id()).collect())
            .unwrap()
    }

    #[test]
    fn upgrades_grant_a_slice_of_the_toys_of_their_source_to_every_slot() {

        let catalog = catalog();

        // Ten balls from upgrades over five levels: two a level, in the order of their ids,
        // and never one from a box. A slot that is not open owns them already.
        assert!(owned(&catalog, 0, 1).is_empty());
        assert_eq!(owned(&catalog, 1, 1), vec![1, 2]);
        assert_eq!(owned(&catalog, 1, 2), vec![1, 2]);
        assert_eq!(owned(&catalog, 5, 1), (1..=10).collect::<Vec<_>>());

        // A type with no toy from upgrades has none.
        assert!(owned(&catalog, 5, 3).is_empty());

    }

    #[test]
    fn slots_open_with_their_object_level_without_granting_toys() {

        let catalog = catalog();
        let open = |level| catalog.offers(|_| level, MAX_LEVEL).iter()
            .filter(|offer| offer.is_open())
            .map(|offer| offer.slot_def().id())
            .collect::<Vec<_>>();

        assert_eq!(open(1), vec![3]);
        assert_eq!(open(2), vec![1, 3]);
        assert_eq!(open(3), vec![1, 2, 3]);

        // The second slot, which opens at level 3, owns its toys before that.
        assert!(!owned(&catalog, 2, 2).is_empty());

    }

    #[test]
    fn every_level_of_an_object_grants_toys() {

        let catalog = catalog();

        for level in 0..MAX_LEVEL {
            assert!(owned(&catalog, level + 1, 1).len() > owned(&catalog, level, 1).len());
        }

    }

}