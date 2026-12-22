//! Every optional device and equipment of the game's definitions,
//! `scripts/item_defs/vehicles/common/optional_devices.xml` and `equipments.xml`, by
//! integer descriptor. They belong to no nation.

use std::collections::HashMap;
use std::io;

use wgtk::res::fs::ResFilesystem;

use super::items::{IntCompactDescr, ItemType};
use super::artefact_def::ArtefactDef;
use super::item_defs;


/// The nation of optional devices and equipment, `nations.NONE_INDEX`.
const NO_NATION: u8 = 15;

/// The files that define items, with the type of the items they define.
const FILES: [(&str, ItemType); 2] = [
    ("optional_devices", ItemType::OptionalDevice),
    ("equipments", ItemType::Equipment),
];


/// The optional devices and equipment, see the module's documentation.
#[derive(Debug, Clone)]
pub struct ArtefactCatalog {
    /// Each item, by its integer descriptor.
    artefacts: HashMap<IntCompactDescr, ArtefactDef>,
}

impl ArtefactCatalog {

    /// Read the items of the game's definitions.
    pub fn load(fs: &ResFilesystem) -> io::Result<Self> {

        let mut artefacts = HashMap::new();

        for (file, item_type) in FILES {

            let root = item_defs::read_xml(fs, &format!("scripts/item_defs/vehicles/common/{file}.xml"))?;

            for (_, section) in root.iter_child_elements() {
                if let Some(artefact) = ArtefactDef::read(item_type, NO_NATION, section)? {
                    artefacts.insert(artefact.descr(), artefact);
                }
            }

        }

        Ok(Self { artefacts })

    }

    /// The item of this integer descriptor, if the definitions have it.
    pub fn artefact(&self, descr: IntCompactDescr) -> Option<&ArtefactDef> {
        self.artefacts.get(&descr)
    }

    /// The item of this integer descriptor, to change.
    #[cfg(test)]
    pub fn artefact_mut(&mut self, descr: IntCompactDescr) -> Option<&mut ArtefactDef> {
        self.artefacts.get_mut(&descr)
    }

    /// Every item.
    #[cfg(test)]
    pub fn artefacts(&self) -> impl Iterator<Item = &ArtefactDef> {
        self.artefacts.values()
    }

}
