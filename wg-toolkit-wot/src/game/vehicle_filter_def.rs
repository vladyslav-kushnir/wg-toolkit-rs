//! Which vehicles an optional device or equipment fits: its `<vehicleFilter>`, as the
//! client reads and applies it. From decompiled source, `common/items/artefacts_helpers.py`
//! (`ComponentFilter` `:20-72`, `SubFilter` `:75-154`, `VehicleFilter` `:157-272`).
//!
//! Not implemented: `<componentFilters>`, which test the vehicle's chassis, engine, gun,
//! radio and fuel tank. No device or equipment of this game's data has one, and a filter
//! that has one is read without it.

use std::collections::HashSet;
use std::io;

use wgtk::pxml::Element;

use super::item_defs::{self, NATIONS};
use super::vehicle_slots::VehicleSlots;


/// `MIN_VEHICLE_LEVEL`, from decompiled source, `common/constants.py:1644`.
const MIN_VEHICLE_LEVEL: u8 = 1;

/// `MAX_VEHICLE_LEVEL`, from decompiled source, `common/constants.py:1645`.
const MAX_VEHICLE_LEVEL: u8 = 11;


/// The vehicles an item fits, see the module's documentation.
#[derive(Debug, Clone)]
pub struct VehicleFilterDef {
    /// The vehicles it fits: one of these must match, if there are any.
    include: Vec<VehicleSubFilterDef>,
    /// The vehicles it does not fit: none of these may match.
    exclude: Vec<VehicleSubFilterDef>,
}

/// One `<include>` or `<exclude>` of a vehicle filter: the nations, level and tags of
/// the vehicles it matches.
#[derive(Debug, Clone)]
struct VehicleSubFilterDef {
    /// The nations it matches, by index, any if none.
    nations: Vec<u8>,
    /// The lowest level it matches.
    min_level: u8,
    /// The highest level it matches.
    max_level: u8,
    /// The tags of which a vehicle must have at least one, if there are any.
    tags: HashSet<String>,
    /// The tags a vehicle must all have.
    mandatory_tags: HashSet<String>,
}

impl VehicleFilterDef {

    /// Read the `<vehicleFilter>` section of an item: its `<include>` and `<exclude>`
    /// parts.
    pub fn read(section: &Element) -> io::Result<Self> {

        let mut filter = Self {
            include: Vec::new(),
            exclude: Vec::new(),
        };

        for (name, part) in section.iter_child_elements() {
            match name {
                "include" => filter.include.push(VehicleSubFilterDef::read(part)),
                "exclude" => filter.exclude.push(VehicleSubFilterDef::read(part)),
                other => return Err(item_defs::invalid(format!("a vehicle filter has a {other}, not an include or an exclude"))),
            }
        }

        Ok(filter)

    }

    /// Whether the vehicle is one the filter fits: no exclusion matches it, and one of
    /// the inclusions does if there are any, as `VehicleFilter._checkCompatibility`.
    pub fn allows(&self, vehicle: &VehicleSlots) -> bool {
        !self.exclude.iter().any(|part| part.matches(vehicle))
            && (self.include.is_empty() || self.include.iter().any(|part| part.matches(vehicle)))
    }

}

impl VehicleSubFilterDef {

    /// Read an `<include>` or `<exclude>` section: its `nations` and its `vehicle`'s
    /// `minLevel`, `maxLevel`, `tags` and `mandatoryTags`.
    fn read(section: &Element) -> Self {

        let nations = section.get_child_string("nations").unwrap_or_default()
            .split_whitespace()
            .filter_map(|name| NATIONS.iter().position(|nation| *nation == name))
            .map(|nation| nation as u8)
            .collect();

        let vehicle = section.get_child_element("vehicle");

        Self {
            nations,
            min_level: Self::read_level(vehicle, "minLevel", MIN_VEHICLE_LEVEL),
            max_level: Self::read_level(vehicle, "maxLevel", MAX_VEHICLE_LEVEL),
            tags: Self::read_tags(vehicle, "tags"),
            mandatory_tags: Self::read_tags(vehicle, "mandatoryTags"),
        }

    }

    /// A level of the `vehicle` section, this default if it has none.
    fn read_level(vehicle: Option<&Element>, name: &str, default: u8) -> u8 {
        vehicle
            .and_then(|vehicle| vehicle.get_child_integer(name))
            .and_then(|level| u8::try_from(level).ok())
            .unwrap_or(default)
    }

    /// The space-separated tags of a child of the `vehicle` section.
    fn read_tags(vehicle: Option<&Element>, name: &str) -> HashSet<String> {
        vehicle
            .and_then(|vehicle| vehicle.get_child_string(name))
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_string)
            .collect()
    }

    /// Whether the vehicle's nation, level and tags are those it matches, as
    /// `SubFilter.isVehTypeCompatible` and `ComponentFilter.isItemCompatible` check.
    fn matches(&self, vehicle: &VehicleSlots) -> bool {
        (self.nations.is_empty() || self.nations.contains(&vehicle.nation()))
            && (self.min_level..=self.max_level).contains(&vehicle.level())
            && (self.tags.is_empty() || !self.tags.is_disjoint(vehicle.tags()))
            && self.mandatory_tags.is_subset(vehicle.tags())
    }

}


#[cfg(test)]
mod tests {

    use wgtk::pxml::Value;

    use super::*;

    /// A section of these children, text or sections.
    fn section(children: Vec<(&str, Value)>) -> Element {

        let mut section = Element::new();
        for (name, value) in children {
            section.add_children(name, value);
        }

        section

    }

    /// An `<include>` or `<exclude>` of these nations and of the vehicles of this level
    /// range and tags.
    fn part(nations: &str, min_level: i64, tags: &str, mandatory_tags: &str) -> Value {

        let mut children = vec![("minLevel", Value::Integer(min_level))];
        if !tags.is_empty() {
            children.push(("tags", Value::String(tags.to_string())));
        }
        if !mandatory_tags.is_empty() {
            children.push(("mandatoryTags", Value::String(mandatory_tags.to_string())));
        }

        let mut part = vec![("vehicle", Value::Element(Box::new(section(children))))];
        if !nations.is_empty() {
            part.push(("nations", Value::String(nations.to_string())));
        }

        Value::Element(Box::new(section(part)))

    }

    /// The vehicles of level 5 and up, or of the tag, are included, a German or a
    /// scout excluded.
    #[test]
    fn include_and_exclude() {

        let filter = VehicleFilterDef::read(&section(vec![
            ("include", part("", 5, "heavyTank mediumTank", "")),
            ("exclude", part("germany", 1, "", "")),
            ("exclude", part("", 1, "scout", "")),
        ])).unwrap();

        // Included by tag and level.
        assert!(filter.allows(&VehicleSlots::with_type(0, 5, &["mediumTank", "HD"])));
        // Too low a level, or the wrong class.
        assert!(!filter.allows(&VehicleSlots::with_type(0, 4, &["mediumTank"])));
        assert!(!filter.allows(&VehicleSlots::with_type(0, 8, &["lightTank"])));
        // Excluded by its nation (germany is 1) or its tag.
        assert!(!filter.allows(&VehicleSlots::with_type(1, 8, &["heavyTank"])));
        assert!(!filter.allows(&VehicleSlots::with_type(0, 8, &["heavyTank", "scout"])));

    }

    /// A filter without parts fits every vehicle; mandatory tags must all be there.
    #[test]
    fn no_parts_and_mandatory_tags() {

        let any = VehicleFilterDef::read(&section(Vec::new())).unwrap();
        assert!(any.allows(&VehicleSlots::with_type(3, 1, &[])));

        let both = VehicleFilterDef::read(&section(vec![("include", part("", 1, "", "scout HD"))])).unwrap();
        assert!(both.allows(&VehicleSlots::with_type(0, 5, &["scout", "HD", "lightTank"])));
        assert!(!both.allows(&VehicleSlots::with_type(0, 5, &["scout"])));

    }

    #[test]
    fn unknown_part() {
        assert!(VehicleFilterDef::read(&section(vec![("maybe", part("", 1, "", ""))])).is_err());
    }

}
