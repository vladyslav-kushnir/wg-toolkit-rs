//! A style of the game's definitions: the outfit it puts on a vehicle in each season, which
//! the parts a player changes over it are compared with (`StyleItem.outfits`,
//! `common/items/components/c11n_components.py:408`), read as `StyleXmlReader` reads it
//! (`common/items/readers/c11n_readers.py:380-459`).

use std::collections::BTreeMap;

use wgtk::pxml::Element;

use super::outfit_component_kind::OutfitComponentKind;
use super::outfit_component::OutfitComponent;
use super::season_type::SeasonType;
use super::outfit::Outfit;


/// The tag of a style whose parts are changed through the camouflages' own styles,
/// `ItemTags.QUESTS_PROGRESSION` (`c11n_constants.py:91`).
const QUESTS_PROGRESSION_TAG: &str = "questsProgression";

/// The sections of a style's outfit that hold components, with the fields each component of
/// them reads from its XML, as `(name, index of the field in the component)`
/// (`outfit_component_kind.rs`'s tables, the names those of the client's component classes).
const COMPONENT_SECTIONS: [(&str, OutfitComponentKind, &[(&str, usize)]); 4] = [
    ("paints", OutfitComponentKind::Paint, &[("appliedTo", 1)]),
    ("camouflages", OutfitComponentKind::Camouflage, &[("patternSize", 1), ("appliedTo", 2), ("palette", 3)]),
    ("decals", OutfitComponentKind::Decal, &[("appliedTo", 1)]),
    ("projection_decals", OutfitComponentKind::ProjectionDecal, &[("slotId", 2)]),
];


/// A style, see the module's documentation.
#[derive(Debug, Clone)]
pub struct StyleDef {
    /// Its outfit of each season of the maps it has one for: its paints, camouflages, decals,
    /// projection decals put in a slot, and modifications. Its insignias, sequences and
    /// attachments, which the client does not bill, are left out.
    outfits: BTreeMap<SeasonType, Outfit>,
    /// Whether the client bills the parts a player changes over it: neither a style of
    /// progression levels (`styleProgressions`) nor one whose parts come from its camouflages'
    /// styles (the `questsProgression` tag) is.
    charges_parts: bool,
}

impl StyleDef {

    /// The style of this definition, with the tags it has, its own or its group's.
    pub fn read(section: &Element, tags: &str) -> Self {

        let mut outfits = BTreeMap::new();
        let sections = section.get_child_element("outfits").into_iter().flat_map(Element::iter_child_elements);

        for (_, outfit_section) in sections {

            let flags = outfit_section.get_child_string("season").map_or(0, SeasonType::read_flags);
            let outfit = Self::read_outfit(outfit_section);

            for season in SeasonType::MAPS.into_iter().filter(|season| flags & *season as i64 != 0) {
                outfits.insert(season, outfit.clone());
            }

        }

        let progressive = section.get_child("styleProgressions").is_some();
        let quests_progression = tags.split_whitespace().any(|tag| tag == QUESTS_PROGRESSION_TAG);

        Self {
            outfits,
            charges_parts: !progressive && !quests_progression,
        }

    }

    /// The outfit of a style's `<outfit>` section.
    fn read_outfit(section: &Element) -> Outfit {

        let mut outfit = Outfit::empty();

        for (name, kind, fields) in COMPONENT_SECTIONS {

            let items = section.get_child_element(name).into_iter().flat_map(Element::iter_child_elements);

            for (_, item) in items {

                let Some(id) = item.get_child_integer("id").and_then(|id| u64::try_from(id).ok()) else { continue };

                // A projection decal without a slot is put where its tags match, which no
                // slot of the outfit says.
                if kind == OutfitComponentKind::ProjectionDecal && item.get_child("slotId").is_none() {
                    continue;
                }

                let mut component = OutfitComponent::new(kind).with_item_id(id);

                for &(field_name, index) in fields {
                    if let Some(value) = item.get_child_integer(field_name).and_then(|value| u64::try_from(value).ok()) {
                        component = component.with_int(index, value);
                    }
                }

                outfit = outfit.with_component(component);

            }

        }

        let modifications = section.get_child_element("modifications").into_iter()
            .flat_map(|modifications| modifications.iter_children("item"))
            .filter_map(|id| id.as_integer())
            .filter_map(|id| u64::try_from(id).ok());

        for id in modifications {
            outfit = outfit.with_modification(id);
        }

        outfit

    }

    /// The outfit it puts on a vehicle in this season, if it has one.
    pub fn outfit(&self, season: SeasonType) -> Option<&Outfit> {
        self.outfits.get(&season)
    }

    /// Whether the parts a player changes over it are billed.
    pub fn charges_parts(&self) -> bool {
        self.charges_parts
    }

}
