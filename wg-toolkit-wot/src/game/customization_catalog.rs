//! Every customization item of the game's definitions, by integer descriptor: the lists
//! of `scripts/item_defs/customization/<kind>s/list.xml` that the client reads at start
//! (`readCustomizationCacheFromXml`, `common/items/readers/c11n_readers.py:532-586`),
//! with the price groups of `priceGroups/list.xml` that most items are priced by.

use std::collections::{HashMap, HashSet};
use std::io;

use wgtk::res::fs::ResFilesystem;
use wgtk::pxml::Element;

use super::customization_item_def::CustomizationItemDef;
use super::customization_type::CustomizationType;
use super::items::IntCompactDescr;
use super::item_prices::Price;
use super::style_def::StyleDef;
use super::item_defs;


/// Where the customization definitions are.
const ROOT: &str = "scripts/item_defs/customization";

/// The tag of an item that is bought for one vehicle and stays with it, `ItemTags.VEHICLE_BOUND`
/// (`c11n_constants.py:78`).
const VEHICLE_BOUND_TAG: &str = "vehicleBound";

/// The tag of an item that exists only as a part of a style, `ItemTags.STYLE_ONLY`
/// (`c11n_constants.py:86`).
const STYLE_ONLY_TAG: &str = "styleOnly";


/// A price group, which items are priced by.
struct PriceGroup {
    /// What each item of the group costs.
    price: Price,
    /// Whether the shop doesn't sell the items of the group.
    not_in_shop: bool,
}

/// The customization items, see the module's documentation.
#[derive(Debug, Clone, Default)]
pub struct CustomizationCatalog {
    /// Each item, by its integer descriptor.
    items: HashMap<IntCompactDescr, CustomizationItemDef>,
    /// Each style's outfits, by its id.
    styles: HashMap<u16, StyleDef>,
    /// The ids of the emblems the nations give every vehicle, `emblem_id` of `default.xml`,
    /// which cost nothing to wear.
    default_emblems: HashSet<u16>,
}

impl CustomizationCatalog {

    /// Read the items of the game's definitions.
    pub fn load(fs: &ResFilesystem) -> io::Result<Self> {

        let price_groups = Self::read_price_groups(fs)?;

        let mut catalog = Self::default();
        catalog.read_default_emblems(fs)?;

        for kind in CustomizationType::ALL {
            let list = item_defs::read_xml(fs, &format!("{ROOT}/{}/list.xml", kind.folder()))?;
            catalog.read_items(kind, &list, &price_groups);
        }

        Ok(catalog)

    }

    /// The price groups of the game by name.
    fn read_price_groups(fs: &ResFilesystem) -> io::Result<HashMap<String, PriceGroup>> {

        let list = item_defs::read_xml(fs, &format!("{ROOT}/priceGroups/list.xml"))?;
        let mut price_groups = HashMap::new();

        for (_, section) in list.iter_child_elements().filter(|(name, _)| *name == "priceGroup") {

            let Some(name) = section.get_child_string("name") else { continue };
            let Some(price) = Price::read(section) else { continue };

            price_groups.insert(name.to_string(), PriceGroup {
                price,
                not_in_shop: section.get_child_boolean("notInShop") == Some(true),
            });

        }

        Ok(price_groups)

    }

    /// Read the default emblem of each nation.
    fn read_default_emblems(&mut self, fs: &ResFilesystem) -> io::Result<()> {

        let defaults = item_defs::read_xml(fs, &format!("{ROOT}/default.xml"))?;

        let emblems = defaults.iter_child_elements()
            .filter_map(|(_, default)| default.get_child_integer("emblem_id"))
            .filter_map(|id| u16::try_from(id).ok());
        self.default_emblems.extend(emblems);

        Ok(())

    }

    /// Read the items of a kind from its list's groups. A group shares its price group and
    /// tags with the items that don't have their own (`_readItems`,
    /// `c11n_readers.py:746-825`); an item with neither a price nor a known price group
    /// has no price, which the client refuses to load.
    fn read_items(&mut self, kind: CustomizationType, list: &Element, price_groups: &HashMap<String, PriceGroup>) {

        for (_, group) in list.iter_child_elements().filter(|(name, _)| *name == "itemGroup") {

            let group_price_group = group.get_child_string("priceGroup");
            let group_tags = group.get_child_string("tags");

            for (_, section) in group.iter_child_elements().filter(|(name, _)| *name == kind.section()) {

                let Some(id) = section.get_child_integer("id").and_then(|id| u16::try_from(id).ok()) else { continue };

                let tags = section.get_child_string("tags").or(group_tags).unwrap_or_default();
                let vehicle_bound = tags.split_whitespace().any(|tag| tag == VEHICLE_BOUND_TAG);
                let style_only = tags.split_whitespace().any(|tag| tag == STYLE_ONLY_TAG);

                let price_group = section.get_child_string("priceGroup").or(group_price_group)
                    .and_then(|name| price_groups.get(name));
                let own_not_in_shop = section.get_child_boolean("notInShop") == Some(true);

                let (price, not_in_shop) =
                    if let Some(price) = Price::read(section) {
                        (Some(price), own_not_in_shop)
                    } else if let Some(price_group) = price_group {
                        (Some(price_group.price), own_not_in_shop || price_group.not_in_shop)
                    } else {
                        (None, own_not_in_shop)
                    };

                // A paint's usages are its own, or its group's.
                let usages = if section.get_child("usages").is_some() { section } else { group };
                let usage_costs = if kind == CustomizationType::Paint { CustomizationItemDef::read_usage_costs(usages) } else { Vec::new() };
                let descr = kind.descr(id);

                self.items.insert(descr, CustomizationItemDef::new(descr, price, not_in_shop, vehicle_bound, style_only, usage_costs));

                if kind == CustomizationType::Style {
                    self.styles.insert(id, StyleDef::read(section, tags));
                }

            }

        }

    }

    /// The item of this integer descriptor, if the definitions have it.
    pub fn item(&self, descr: IntCompactDescr) -> Option<&CustomizationItemDef> {
        self.items.get(&descr)
    }

    /// The style of this id, if the definitions have it.
    pub fn style(&self, id: u16) -> Option<&StyleDef> {
        self.styles.get(&id)
    }

    /// Every item.
    pub fn items(&self) -> impl Iterator<Item = &CustomizationItemDef> {
        self.items.values()
    }

    /// Whether this decal is the emblem a nation gives every vehicle, which is worn for
    /// nothing.
    pub fn is_default_emblem(&self, id: u16) -> bool {
        self.default_emblems.contains(&id)
    }

}

#[cfg(test)]
mod tests {

    use wgtk::res::fs::ResFilesystem;

    use super::*;

    /// The game's lists, read: every kind has items, an item is priced by its own price or
    /// its group's, and the shop flags and tags come with them.
    #[test]
    fn real_catalog() {

        let Ok(res) = std::env::var("WGT_RES_PATH") else { return };
        let fs = ResFilesystem::new(res).unwrap();
        let catalog = CustomizationCatalog::load(&fs).unwrap();

        for kind in CustomizationType::ALL {
            let count = catalog.items().filter(|item| CustomizationType::of(item.descr()) == Some(kind)).count();
            println!("{kind:?}: {count}");
            assert!(count > 0, "no {kind:?} in the lists");
        }

        let paint = catalog.item(CustomizationType::Paint.descr(200)).unwrap();
        println!("paint 200: {paint:?}");
        let style = catalog.item(CustomizationType::Style.descr(128)).unwrap();
        println!("style 128: {style:?}");
        let tracker = catalog.item(CustomizationType::StatTracker.descr(1)).unwrap();
        println!("tracker 1: {tracker:?}");
        println!("emblem 15501: {}", catalog.is_default_emblem(15501));
        println!("unpriced: {}", catalog.items().filter(|item| item.price().is_none()).count());

    }

}
