//! A customization item of the game's definitions, as the server needs it: what it is
//! called by, what it costs, and whether the shop sells it. Read by
//! [`CustomizationCatalog`](super::customization_catalog::CustomizationCatalog) from the
//! item lists, as `c11n_readers.py` of the client reads them.

use wgtk::pxml::Element;

use super::item_prices::Price;
use super::items::IntCompactDescr;


/// The apply areas of the client's `ApplyArea` (`c11n_constants.py:154-172`) by the
/// names the item lists use, which are the attributes' names in capitals
/// (`readFlagEnum`, `c11n_readers.py:976-987`), with their flags.
const APPLY_AREAS: [(&str, u32); 18] = [
    ("NONE", 0),
    ("CHASSIS", 1),
    ("CHASSIS_1", 2),
    ("CHASSIS_2", 4),
    ("CHASSIS_3", 8),
    ("HULL", 16),
    ("HULL_1", 32),
    ("HULL_2", 64),
    ("HULL_3", 128),
    ("TURRET", 256),
    ("TURRET_1", 512),
    ("TURRET_2", 1024),
    ("TURRET_3", 2048),
    ("GUN", 4096),
    ("GUN_1", 8192),
    ("GUN_2", 16384),
    ("GUN_3", 32768),
    ("ALL", 65535),
];

/// How many of a paint the client counts one area for when the item list says nothing,
/// `PaintItem.usageCosts` (`common/items/components/c11n_components.py:174`).
const DEFAULT_USAGE_COST: i64 = 1;


/// A customization item of the game's definitions.
#[derive(Debug, Clone)]
pub struct CustomizationItemDef {
    /// Its integer descriptor, which gives its kind and id.
    descr: IntCompactDescr,
    /// What it costs, if its definition gives it a price, directly or by its price group.
    price: Option<Price>,
    /// Whether the shop doesn't sell it (`notInShop` of its definition or of its price
    /// group), which the client treats as hidden: it can be applied only if the account
    /// has it.
    not_in_shop: bool,
    /// Whether it is bought for one vehicle and stays with it, the `vehicleBound` tag
    /// (`ItemTags.VEHICLE_BOUND`).
    vehicle_bound: bool,
    /// Whether it exists only as a part of a style, the `styleOnly` tag
    /// (`ItemTags.STYLE_ONLY`): the client counts it as owned when a style is changed to it.
    style_only: bool,
    /// How many of a paint each of its areas counts for, by the area's flag, those that
    /// the definition changes from [`DEFAULT_USAGE_COST`] (`usages`).
    usage_costs: Vec<(u32, i64)>,
}

impl CustomizationItemDef {

    /// An item of this descriptor, price and shop state, bound to a vehicle or not, a style's
    /// part only or not, with the usage costs the paint's section gives.
    pub fn new(
        descr: IntCompactDescr,
        price: Option<Price>,
        not_in_shop: bool,
        vehicle_bound: bool,
        style_only: bool,
        usage_costs: Vec<(u32, i64)>,
    ) -> Self {
        Self {
            descr,
            price,
            not_in_shop,
            vehicle_bound,
            style_only,
            usage_costs,
        }
    }

    /// The costs of the areas a paint's `usages` section changes, by the area's flag: its
    /// items name areas, `ALL` say, and give the `cost` of each, 1 when they don't.
    pub fn read_usage_costs(section: &Element) -> Vec<(u32, i64)> {

        let mut costs = Vec::new();
        let usages = section.get_child_element("usages").into_iter().flat_map(Element::iter_child_elements);

        for (_, usage) in usages {

            let cost = usage.get_child_integer("cost").unwrap_or(DEFAULT_USAGE_COST);
            let Some(areas) = usage.get_child_string("componentType").and_then(Self::read_areas) else { continue };

            for bit in (0..16).map(|bit| 1u32 << bit).filter(|bit| areas & bit != 0) {
                costs.retain(|&(area, _)| area != bit);
                costs.push((bit, cost));
            }

        }

        costs

    }

    /// The flags of the areas these names give, separated by spaces, or none if one is not
    /// an area.
    fn read_areas(names: &str) -> Option<u32> {

        let mut areas = 0;
        for name in names.split_whitespace() {
            let area = APPLY_AREAS.iter().find(|area| area.0.eq_ignore_ascii_case(name))?;
            areas |= area.1;
        }

        Some(areas)

    }

    /// Its integer descriptor.
    pub fn descr(&self) -> IntCompactDescr {
        self.descr
    }

    /// What it costs, if it has a price.
    pub fn price(&self) -> Option<Price> {
        self.price
    }

    /// Whether the shop doesn't sell it.
    pub fn not_in_shop(&self) -> bool {
        self.not_in_shop
    }

    /// Whether it is bought for one vehicle and stays with it.
    pub fn vehicle_bound(&self) -> bool {
        self.vehicle_bound
    }

    /// Whether it exists only as a part of a style.
    pub fn style_only(&self) -> bool {
        self.style_only
    }

    /// How many of this item one of these areas counts for, a flag among those of the
    /// client's `ApplyArea`: 1 unless a paint's `usages` say otherwise, as
    /// `PaintItem.getAmount` counts it.
    pub fn area_cost(&self, area: u32) -> i64 {
        self.usage_costs.iter()
            .find(|&&(usage_area, _)| usage_area == area)
            .map_or(DEFAULT_USAGE_COST, |&(_, cost)| cost)
    }

}
