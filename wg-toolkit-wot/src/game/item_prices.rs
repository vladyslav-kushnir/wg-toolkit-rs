//! Item prices, read from the game's definitions as the server reads them: the release
//! client doesn't, and takes them from the shop. Every vehicle, module, shell, optional
//! device and equipment has a price, in a single currency, and may not be in the shop.
//!
//! Vehicles are priced in their nation's `list.xml`, shared modules in the
//! `components/<kind>.xml` defining them, the others in the vehicle defining them, and
//! shells in `components/shells.xml`. See `_readPriceForItem` in `items/vehicles.py`.

use std::collections::HashMap;
use std::io;

use wgtk::res::fs::ResFilesystem;
use wgtk::pxml::{self, Element};

use super::customization_catalog::CustomizationCatalog;
use super::items::{IntCompactDescr, ItemType};
use super::item_defs::{self, NATIONS};


/// The currencies a price can be in other than credits, as `_xml.readPrice` reads them.
const CURRENCIES: &[&str] = &["gold", "crystal", "xp", "freeXP", "equipCoin"];

/// The module sections of a vehicle, with the components defining them and their type.
/// Guns are in their turret.
const MODULES: &[(&str, &str, ItemType)] = &[
    ("chassis", "chassis", ItemType::Chassis),
    ("engines", "engines", ItemType::Engine),
    ("fuelTanks", "fuelTanks", ItemType::FuelTank),
    ("radios", "radios", ItemType::Radio),
    ("turrets0", "turrets", ItemType::Turret),
];

/// The nation of optional devices and equipment, `nations.NONE_INDEX`.
const NO_NATION: u8 = 15;


/// An item's price.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Price {
    /// `credits`, `gold`, `crystal`, `xp`, `freeXP` or `equipCoin`.
    pub currency: &'static str,
    /// How much of the currency.
    pub amount: i64,
}

impl Price {

    /// The price a definition gives, its `price` element, in credits unless the element
    /// names another currency, `_xml.readPrice`'s. The element is a number holding the
    /// marker of its currency, if any. None if the definition has no price.
    pub fn read(def: &Element) -> Option<Self> {

        let (amount, currency) = match def.get_child("price")? {
            pxml::Value::Element(price) => (price.value.as_integer(), CURRENCIES.iter().copied().find(|&currency| price.get_child(currency).is_some())),
            price => (price.as_integer(), None),
        };

        Some(Self {
            currency: currency.unwrap_or("credits"),
            amount: amount.unwrap_or(0),
        })

    }

}

/// The prices of every item, and the items not in the shop.
#[derive(Debug, Default)]
pub struct ItemPrices {
    pub prices: Vec<(IntCompactDescr, Price)>,
    pub not_in_shop_descrs: Vec<IntCompactDescr>,
    /// The customization items of the game, whose prices and shop state are in the lists
    /// above.
    pub customization: CustomizationCatalog,
}

impl ItemPrices {

    pub fn load(fs: &ResFilesystem) -> io::Result<Self> {

        let mut prices = Self::default();

        for (nation, nation_name) in NATIONS.iter().enumerate() {

            let nation = nation as u8;
            let dir = format!("scripts/item_defs/vehicles/{nation_name}");

            // Each kind's ids by module name, guns included, and its shared modules.
            let mut ids = HashMap::new();
            for kind in MODULES.iter().map(|&(_, kind, item_type)| (kind, item_type)).chain([("guns", ItemType::Gun)]) {
                let components = item_defs::read_xml(fs, &format!("{dir}/components/{}.xml", kind.0))?;
                let kind_ids = components.get_child_element("ids").into_iter()
                    .flat_map(|ids| ids.iter_children_all())
                    .filter_map(|(name, id)| Some((name.clone(), id.as_integer()? as u16)))
                    .collect::<HashMap<_, _>>();
                for (name, module) in elements(components.get_child_element("shared")) {
                    if let Some(&id) = kind_ids.get(name) {
                        prices.add(IntCompactDescr { item_type: kind.1, nation, id }, module);
                    }
                }
                ids.insert(kind.0, kind_ids);
            }

            let module = |kind: &str, name: &str, item_type| -> io::Result<IntCompactDescr> {
                let id = ids[kind].get(name).copied()
                    .ok_or_else(|| item_defs::invalid(format!("no id for {kind} {name} in {nation_name}")))?;
                Ok(IntCompactDescr { item_type, nation, id })
            };

            // Vehicles, and the modules they define themselves rather than share.
            let list = item_defs::read_xml(fs, &format!("{dir}/list.xml"))?;
            for (name, vehicle) in elements(Some(&list)) {
                let id = vehicle.get_child_integer("id")
                    .ok_or_else(|| item_defs::invalid(format!("no id for vehicle {name} in {nation_name}")))?;
                prices.add(IntCompactDescr {
                    item_type: ItemType::Vehicle,
                    nation,
                    id: id as u16,
                }, vehicle);
                let vehicle = item_defs::read_xml(fs, &format!("{dir}/{name}.xml"))?;
                for &(section, kind, item_type) in MODULES {
                    for (module_name, def) in local(vehicle.get_child_element(section)) {
                        prices.add(module(kind, module_name, item_type)?, def);
                    }
                }
                for (_, turret) in elements(vehicle.get_child_element("turrets0")) {
                    for (gun_name, gun) in local(turret.get_child_element("guns")) {
                        prices.add(module("guns", gun_name, ItemType::Gun)?, gun);
                    }
                }
            }

            let shells = item_defs::read_xml(fs, &format!("{dir}/components/shells.xml"))?;
            for (_, shell) in elements(Some(&shells)) {
                if let Some(id) = shell.get_child_integer("id") {
                    prices.add(IntCompactDescr {
                        item_type: ItemType::Shell,
                        nation,
                        id: id as u16,
                    }, shell);
                }
            }

        }

        for (file, item_type) in [("optional_devices", ItemType::OptionalDevice), ("equipments", ItemType::Equipment)] {
            let artefacts = item_defs::read_xml(fs, &format!("scripts/item_defs/vehicles/common/{file}.xml"))?;
            for (_, artefact) in elements(Some(&artefacts)) {
                if let Some(id) = artefact.get_child_integer("id") {
                    prices.add(IntCompactDescr {
                        item_type,
                        nation: NO_NATION,
                        id: id as u16,
                    }, artefact);
                }
            }
        }

        prices.add_customization(CustomizationCatalog::load(fs)?);

        Ok(prices)

    }

    /// Add the prices of the customization items that have one, and those not in the shop,
    /// and keep the catalogue.
    fn add_customization(&mut self, catalog: CustomizationCatalog) {

        for item in catalog.items() {

            if let Some(price) = item.price() {
                self.prices.push((item.descr(), price));
            }
            if item.not_in_shop() {
                self.not_in_shop_descrs.push(item.descr());
            }

        }

        self.customization = catalog;

    }

    /// Add an item from its definition, which prices it in credits unless it says
    /// otherwise, free if it says nothing.
    fn add(&mut self, compact_descr: IntCompactDescr, def: &Element) {
        let free = Price { currency: "credits", amount: 0 };
        self.prices.push((compact_descr, Price::read(def).unwrap_or(free)));
        if def.get_child_boolean("notInShop") == Some(true) {
            self.not_in_shop_descrs.push(compact_descr);
        }
    }

}

/// The child elements of a section, if any.
fn elements(section: Option<&Element>) -> impl Iterator<Item = (&str, &Element)> {
    section.into_iter().flat_map(Element::iter_child_elements)
}

/// The modules a vehicle's section defines, without those it shares: these are only
/// named `shared`, with what the vehicle changes of them if anything.
fn local(section: Option<&Element>) -> impl Iterator<Item = (&str, &Element)> {
    elements(section).filter(|(_, module)| module.value.as_string().map(str::trim) != Some("shared"))
}


#[cfg(test)]
mod tests {

    use super::*;

    /// With the game's `res` directory in `WGT_RES_PATH`: the customization items are priced
    /// like the others, by their own price or their price group's, and the ones the shop does
    /// not sell are listed, whatever the other items' prices are.
    #[test]
    fn real_customization_prices() {

        let Ok(res) = std::env::var("WGT_RES_PATH") else { return };
        let fs = ResFilesystem::new(res).unwrap();
        let prices = ItemPrices::load(&fs).unwrap();

        let price_of = |descr: IntCompactDescr| prices.prices.iter().find(|(item, _)| *item == descr).map(|(_, price)| *price);

        // Paint 200 is in the "paints 20g" group, style 128 in "styles 750g notInShop".
        let paint = IntCompactDescr { item_type: ItemType::Customization, nation: 1, id: 200 };
        let style = IntCompactDescr { item_type: ItemType::Customization, nation: 4, id: 128 };
        assert_eq!(price_of(paint), Some(Price { currency: "gold", amount: 20 }));
        assert_eq!(price_of(style), Some(Price { currency: "gold", amount: 750 }));
        assert!(!prices.not_in_shop_descrs.contains(&paint));
        assert!(prices.not_in_shop_descrs.contains(&style));

        // Every customization item of the game has a price, and the catalogue is kept.
        let customization = prices.prices.iter().filter(|(descr, _)| descr.item_type == ItemType::Customization).count();
        assert_eq!(customization, prices.customization.items().count());
        assert!(customization > 5000);

        // The vehicles, modules, shells, devices and equipment are still priced.
        for item_type in [ItemType::Vehicle, ItemType::Gun, ItemType::Shell, ItemType::OptionalDevice, ItemType::Equipment] {
            assert!(prices.prices.iter().any(|(descr, _)| descr.item_type == item_type), "no price of {item_type:?}");
        }

    }

    /// A definition's `price` is read as the game reads it: credits unless it names another
    /// currency, none if it has none.
    #[test]
    fn price_of_a_definition() {

        let mut free = Element::new();
        free.add_children("id", pxml::Value::Integer(1));
        assert_eq!(Price::read(&free), None);

        let mut credits = Element::new();
        credits.add_children("price", pxml::Value::Integer(500));
        assert_eq!(Price::read(&credits), Some(Price { currency: "credits", amount: 500 }));

        let mut gold_price = Element::new();
        gold_price.value = pxml::Value::Integer(20);
        gold_price.add_children("gold", pxml::Value::String(String::new()));
        let mut gold = Element::new();
        gold.add_children("price", pxml::Value::Element(Box::new(gold_price)));
        assert_eq!(Price::read(&gold), Some(Price { currency: "gold", amount: 20 }));

    }

}
