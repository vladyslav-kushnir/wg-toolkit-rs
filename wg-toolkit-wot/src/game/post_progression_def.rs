//! The post-progression features the game defines, from its
//! `scripts/item_defs/vehicles/common/post_progression/features.xml`: each feature is
//! named, and the client knows which ones a vehicle has by their ids. The two that switch
//! setups are the ones the layout switching of a vehicle needs. From decompiled source,
//! `items/components/post_progression_components.py:142-155` and `:339-360`.

use std::collections::HashMap;
use std::io;

use wgtk::res::fs::ResFilesystem;

use super::item_defs;


/// Where the post-progression features are defined.
const FEATURES_PATH: &str = "scripts/item_defs/vehicles/common/post_progression/features.xml";

/// The feature that gives a vehicle two setups of shells and consumables. From decompiled
/// source, `common/post_progression_common.py:16` and `:77`.
pub const SHELLS_CONSUMABLES_SWITCH: &str = "shells_consumables_switch";

/// The feature that gives a vehicle two setups of optional devices and battle boosters.
/// From decompiled source, `common/post_progression_common.py:16` and `:77`.
pub const OPT_DEV_BOOSTERS_SWITCH: &str = "opt_dev_boosters_switch";

/// `ACTION_TYPES.FEATURE`, the low four bits of a feature action descriptor. From
/// decompiled `common/post_progression_common.py:39,111-113,125-129`.
const FEATURE_ACTION: i32 = 3;


/// The post-progression features of the game, by name.
#[derive(Debug, Clone, Default)]
pub struct PostProgressionDefs {
    /// Each feature's id, by its name.
    feature_ids: HashMap<String, i64>,
}

impl PostProgressionDefs {

    /// Read the features of the game's definitions.
    pub fn load(fs: &ResFilesystem) -> io::Result<Self> {

        let root = item_defs::read_xml(fs, FEATURES_PATH)?;

        let mut feature_ids = HashMap::new();
        for (name, feature) in root.iter_child_elements() {

            let id = feature.get_child_integer("id")
                .ok_or_else(|| item_defs::invalid(format!("{FEATURES_PATH}: feature {name} has no id")))?;

            feature_ids.insert(name.to_string(), id);

        }

        Ok(Self { feature_ids })

    }

    /// The id of the feature of this name, if the game has one.
    pub fn feature_id(&self, name: &str) -> Option<i64> {
        self.feature_ids.get(name).copied()
    }

    /// The compact descriptor for an enabled feature in the battle vehicle's progression.
    pub fn feature_action(id: i64) -> i32 {
        (id as i32) << 4 | FEATURE_ACTION
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    /// With the game's `res` directory in `WGT_RES_PATH`: the two features that switch
    /// setups exist, with ids that differ.
    #[test]
    fn real_features() {

        let Ok(res) = std::env::var("WGT_RES_PATH") else { return };
        let fs = ResFilesystem::new(res).unwrap();

        let defs = PostProgressionDefs::load(&fs).unwrap();

        let shells = defs.feature_id(SHELLS_CONSUMABLES_SWITCH).unwrap();
        let devices = defs.feature_id(OPT_DEV_BOOSTERS_SWITCH).unwrap();
        assert_eq!((shells, devices), (1, 2));
        assert_eq!(defs.feature_id("nothing"), None);

    }

}
