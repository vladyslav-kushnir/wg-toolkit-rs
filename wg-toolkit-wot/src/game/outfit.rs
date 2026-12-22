//! A vehicle's outfit for one season: the customization items it wears, as the client packs
//! them into the bytes it sends (`Shop.buyAndEquipOutfit`) and keeps in its inventory
//! (`CustomizationOutfit`, `common/serializable_types/customizations/customization_outfit.py`).
//!
//! The account keeps the bytes the client sent as they are. This model reads them to check
//! them, to count the items they wear (what is bought and worn), and to put the common
//! outfit over a season's for the battle (`applyDiff`). The bytes are `varint(4)`, then the
//! `varint` bitmask of the fields that differ from their default, then those fields, in the
//! order of [`FIELD_COUNT`] below: the modifications, the paints, the camouflages, the decals,
//! the style id, the projection decals, the insignias, the personal numbers, the sequences, the
//! attachments, the style's progression level, its serial number and the stat trackers. An
//! array is its length as a varint, then its elements, each as [`OutfitComponent`] writes it.

use std::collections::{BTreeMap, BTreeSet};

use super::outfit_component_kind::{OutfitComponentKind, OutfitPlace};
use super::outfit_reader::{write_text, write_varint, OutfitReader};
use super::customization_item_def::CustomizationItemDef;
use super::customization_catalog::CustomizationCatalog;
use super::customization_type::CustomizationType;
use super::outfit_component::OutfitComponent;
use super::outfit_error::OutfitError;
use super::season_type::SeasonType;
use super::items::IntCompactDescr;


/// What the first number of an outfit says it is, `C11nSerializationTypes.OUTFIT`
/// (`common/serializable_types/types.py:12`).
const OUTFIT_TYPE: u64 = 4;

/// How many fields an outfit has, those the client keeps in binary: the bits of its mask.
const FIELD_COUNT: usize = 13;

/// The index of the modifications, an array of numbers.
const FIELD_MODIFICATIONS: usize = 0;

/// The index of the style's id.
const FIELD_STYLE_ID: usize = 4;

/// The index of the style's progression level.
const FIELD_STYLE_PROGRESSION_LEVEL: usize = 10;

/// The index of the style's serial number, a string.
const FIELD_SERIAL_NUMBER: usize = 11;

/// The id the client gives an item that is not there, `EMPTY_ITEM_ID`
/// (`common/items/components/c11n_constants.py:29`): in an outfit put over another, it takes
/// what is in the same place away.
const EMPTY_ITEM_ID: u64 = 22222;

/// The id of the camouflage that hides the hull's, `HIDDEN_CAMOUFLAGE_ID`
/// (`c11n_constants.py:13`), which is no item to buy.
const HIDDEN_CAMOUFLAGE_ID: u64 = 1;

/// The flags of every apply area the client counts, `ApplyArea.RANGE_REGIONS_VALUE`.
const ALL_AREAS: u64 = 0xFFFF;

/// The flag of the hull's first region, `ApplyArea.HULL` (`c11n_constants.py:154-172`), the slot
/// an editable style's paints and camouflages are put on (`EDITABLE_STYLE_APPLY_TO_ALL_AREAS_TYPES`,
/// `client/gui/customization/shared.py:66`).
const HULL_AREA: u64 = 16;


/// An outfit, see the module's documentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outfit {
    /// The modifications' item ids.
    modifications: Vec<u64>,
    /// The components of each kind, by the kind's position in [`OutfitComponentKind::ALL`].
    components: Vec<Vec<OutfitComponent>>,
    /// The id of the style it wears, 0 for none.
    style_id: u64,
    /// The progression level of the style.
    style_progression_level: u64,
    /// The serial number of the style, empty for none.
    serial_number: Vec<u8>,
}

impl Default for Outfit {

    /// An outfit wearing nothing.
    fn default() -> Self {
        Self::empty()
    }

}

impl Outfit {

    /// An outfit wearing nothing.
    pub fn empty() -> Self {
        Self {
            modifications: Vec::new(),
            components: vec![Vec::new(); OutfitComponentKind::ALL.len()],
            style_id: 0,
            style_progression_level: 0,
            serial_number: Vec::new(),
        }
    }

    /// The outfit these bytes are, none at all being the empty outfit
    /// (`parseOutfitDescr`, `common/items/customizations.py:40-52`). Refused if they do not
    /// read as the client's serializer writes them, to their last byte.
    pub fn parse(bytes: &[u8]) -> Result<Self, OutfitError> {

        let mut outfit = Self::empty();
        if bytes.is_empty() {
            return Ok(outfit);
        }

        let mut reader = OutfitReader::new(bytes);
        if reader.varint()? != OUTFIT_TYPE {
            return Err(OutfitError::new("the bytes are not an outfit"));
        }

        let mask = reader.varint()?;
        if mask >> FIELD_COUNT != 0 {
            return Err(OutfitError::new("the outfit has a field the client does not know"));
        }

        for field in (0..FIELD_COUNT).filter(|field| mask & (1 << field) != 0) {
            outfit.read_field(field, &mut reader)?;
        }

        if !reader.is_empty() {
            return Err(OutfitError::new("the outfit has bytes after its last field"));
        }

        Ok(outfit)

    }

    /// Read the field of this index, which the outfit's mask says is there.
    fn read_field(&mut self, field: usize, reader: &mut OutfitReader<'_>) -> Result<(), OutfitError> {

        if field == FIELD_MODIFICATIONS {
            self.modifications = Self::read_length(reader)?.map(|_| reader.varint()).collect::<Result<_, _>>()?;
        } else if field == FIELD_STYLE_ID {
            self.style_id = reader.varint()?;
        } else if field == FIELD_STYLE_PROGRESSION_LEVEL {
            self.style_progression_level = reader.varint()?;
        } else if field == FIELD_SERIAL_NUMBER {
            self.serial_number = reader.text()?;
        } else if let Some(kind) = OutfitComponentKind::of_outfit_field(field) {
            let components = Self::read_length(reader)?.map(|_| OutfitComponent::read(kind, reader)).collect::<Result<_, _>>()?;
            self.components[kind.index()] = components;
        }

        Ok(())

    }

    /// The length of the array the reader is at, as the indices of its elements. It can't
    /// be longer than what is left to read, which each element takes a byte of at least.
    fn read_length(reader: &mut OutfitReader<'_>) -> Result<std::ops::Range<usize>, OutfitError> {

        let length = usize::try_from(reader.varint()?).ok()
            .filter(|&length| length <= reader.remaining())
            .ok_or(OutfitError::new("an array of the outfit is longer than the outfit"))?;

        Ok(0..length)

    }

    /// Its bytes, as the client's serializer writes them: none at all for the empty outfit
    /// (`makeCompDescr`, `customization_outfit.py:124-132`), else only the fields that are
    /// not at their default.
    pub fn encode(&self) -> Vec<u8> {

        if self.is_empty() {
            return Vec::new();
        }

        let mut mask = 0u64;
        for field in 0..FIELD_COUNT {
            if self.has_field(field) {
                mask |= 1 << field;
            }
        }

        let mut out = Vec::new();
        write_varint(&mut out, OUTFIT_TYPE);
        write_varint(&mut out, mask);

        for field in (0..FIELD_COUNT).filter(|field| mask & (1 << field) != 0) {
            self.write_field(field, &mut out);
        }

        out

    }

    /// Whether the field of this index differs from its default.
    fn has_field(&self, field: usize) -> bool {

        if field == FIELD_MODIFICATIONS {
            !self.modifications.is_empty()
        } else if field == FIELD_STYLE_ID {
            self.style_id != 0
        } else if field == FIELD_STYLE_PROGRESSION_LEVEL {
            self.style_progression_level != 0
        } else if field == FIELD_SERIAL_NUMBER {
            !self.serial_number.is_empty()
        } else {
            OutfitComponentKind::of_outfit_field(field).is_some_and(|kind| !self.components[kind.index()].is_empty())
        }

    }

    /// Write the field of this index.
    fn write_field(&self, field: usize, out: &mut Vec<u8>) {

        if field == FIELD_MODIFICATIONS {
            write_varint(out, self.modifications.len() as u64);
            for modification in &self.modifications {
                write_varint(out, *modification);
            }
        } else if field == FIELD_STYLE_ID {
            write_varint(out, self.style_id);
        } else if field == FIELD_STYLE_PROGRESSION_LEVEL {
            write_varint(out, self.style_progression_level);
        } else if field == FIELD_SERIAL_NUMBER {
            write_text(out, &self.serial_number);
        } else if let Some(kind) = OutfitComponentKind::of_outfit_field(field) {
            write_varint(out, self.components[kind.index()].len() as u64);
            for component in &self.components[kind.index()] {
                component.write(out);
            }
        }

    }

    /// Whether it wears nothing (`CustomizationOutfit.__bool__`).
    pub fn is_empty(&self) -> bool {
        (0..FIELD_COUNT).all(|field| !self.has_field(field))
    }

    /// The id of the style it wears, 0 if none.
    pub fn style_id(&self) -> u64 {
        self.style_id
    }

    /// Its components of this kind.
    pub fn components(&self, kind: OutfitComponentKind) -> &[OutfitComponent] {
        &self.components[kind.index()]
    }

    /// The items it wears, how many of each: what is bought for it, and what dressing it
    /// takes from the account, as `getAllItemsFromOutfit` counts them
    /// (`customization_outfit.py:55-157`, from its disassembly) without the hidden camouflage
    /// and the empty ones. A modification, a projection decal, an attachment, a stat tracker
    /// and the style count one each; a camouflage, a decal and a personal number one for each
    /// apply area they are on, a paint the cost of each area it is on (`PaintItem.getAmount`).
    /// The emblem a nation gives its vehicles is worn for nothing. Insignias and sequences are
    /// not counted. Refused if it names an item the catalogue does not have.
    pub fn item_counts(&self, catalog: &CustomizationCatalog) -> Result<BTreeMap<i64, i64>, OutfitError> {

        let mut counts = BTreeMap::new();

        for &id in &self.modifications {
            Self::count(&mut counts, catalog, CustomizationType::Modification, id, 1)?;
        }

        for kind in OutfitComponentKind::ALL {
            for component in self.components(kind) {
                self.count_component(&mut counts, catalog, component)?;
            }
        }

        if self.style_id != 0 {
            Self::count(&mut counts, catalog, CustomizationType::Style, self.style_id, 1)?;
        }

        Ok(counts)

    }

    /// The style it wears as an item the account is charged for, once whatever the seasons it
    /// is worn in: none if it wears none. Refused if the catalogue does not have the style.
    pub fn worn_style(&self, catalog: &CustomizationCatalog) -> Result<BTreeMap<i64, i64>, OutfitError> {

        let mut counts = BTreeMap::new();

        if self.style_id != 0 {
            Self::count(&mut counts, catalog, CustomizationType::Style, self.style_id, 1)?;
        }

        Ok(counts)

    }

    /// The items other than its style that the account is charged for as the outfit is worn in
    /// this season, how many of each: every item of an outfit that wears no style, as
    /// [`Self::item_counts`] counts them. Over a style, as the client's bill counts them
    /// (`getStylePurchaseItems`, `lobby/customization/shared.py:247-274`, from decompiled
    /// source), only the parts that differ from the style's own outfit of that season, see
    /// [`Self::changed_parts`], except those that exist only as a part of a style. A style whose
    /// parts the client does not bill, or a season it does not bill them in, is charged as the
    /// style alone.
    pub fn worn_parts(&self, catalog: &CustomizationCatalog, season: SeasonType) -> Result<BTreeMap<i64, i64>, OutfitError> {

        if self.style_id == 0 {
            return self.item_counts(catalog);
        }

        let style = u16::try_from(self.style_id).ok().and_then(|id| catalog.style(id));
        let billed = style.filter(|style| style.charges_parts() && SeasonType::COMMON.contains(&season));

        let Some(style) = billed else { return Ok(BTreeMap::new()) };

        let empty = Self::empty();
        let base = style.outfit(season).unwrap_or(&empty);

        let mut counts = self.changed_parts(base).item_counts(catalog)?;
        counts.retain(|item, _| {
            !IntCompactDescr::from_int(*item)
                .and_then(|descr| catalog.item(descr))
                .is_some_and(CustomizationItemDef::style_only)
        });

        Ok(counts)

    }

    /// The parts of this outfit that differ from the style outfit it is worn over, in an
    /// outfit of their own, as the client's bill finds them (`getStylePurchaseItems`,
    /// `lobby/customization/shared.py:247-274`, from decompiled source): each slot is compared
    /// with the same slot of the base by the item it holds, an empty id (a part taken off)
    /// holds none, and a part the base has in the same slot is free. A paint or a camouflage
    /// is only that of the hull, the slot an editable style applies them through
    /// (`correctSlot`, `shared.py:279-282`). Insignias, sequences, attachments and stat
    /// trackers are not compared. A part that is none of the base's is kept for the areas or
    /// the slot it differs in.
    pub fn changed_parts(&self, base: &Self) -> Self {

        let mut changed = Self::empty();

        for kind in OutfitComponentKind::ALL.into_iter().filter(|kind| kind.is_changed_over_style()) {

            let base_items = base.items_by_place(kind);

            for component in self.components(kind).iter().filter(|component| component.item_id() != EMPTY_ITEM_ID) {
                if let Some(place) = Self::changed_place(component, &base_items) {
                    changed.components[kind.index()].push(component.clone().with_place(place));
                }
            }

        }

        for &id in self.modifications.iter().filter(|id| **id != EMPTY_ITEM_ID) {
            if !base.modifications.contains(&id) {
                changed.modifications.push(id);
            }
        }

        changed

    }

    /// The places the components of this kind are put at, each with the id of an item put
    /// there: by apply area, or slot.
    fn items_by_place(&self, kind: OutfitComponentKind) -> BTreeSet<(u64, u64)> {

        let mut items = BTreeSet::new();

        for component in self.components(kind) {
            for place in Self::places_of(component) {
                items.insert((place, component.item_id()));
            }
        }

        items

    }

    /// The places a component is put at: each apply area it is on, or its slot.
    fn places_of(component: &OutfitComponent) -> Vec<u64> {

        match component.kind().place() {
            OutfitPlace::Areas(_) => (0..16).map(|bit| 1u64 << bit).filter(|area| component.place() & area != 0).collect(),
            OutfitPlace::Slot(_) => vec![component.place()],
            OutfitPlace::Nowhere => Vec::new(),
        }

    }

    /// The places of this component that it differs from the base's items in, as the
    /// component is put at them, if there are any.
    fn changed_place(component: &OutfitComponent, base_items: &BTreeSet<(u64, u64)>) -> Option<u64> {

        let differing = Self::places_of(component).into_iter()
            .filter(|place| Self::is_billed_place(component.kind(), *place))
            .filter(|place| !base_items.contains(&(*place, component.item_id())))
            .collect::<Vec<_>>();

        match component.kind().place() {
            OutfitPlace::Areas(_) => Some(differing.iter().fold(0, |areas, area| areas | area)).filter(|areas| *areas != 0),
            OutfitPlace::Slot(_) => differing.first().copied(),
            OutfitPlace::Nowhere => None,
        }

    }

    /// Whether the client bills the place for a component of this kind: every one, but for
    /// a paint and a camouflage, which an editable style puts on all areas through the hull's.
    fn is_billed_place(kind: OutfitComponentKind, place: u64) -> bool {

        match kind {
            OutfitComponentKind::Paint |
            OutfitComponentKind::Camouflage => place == HULL_AREA,
            _ => true,
        }

    }

    /// Count the item of a component.
    fn count_component(&self, counts: &mut BTreeMap<i64, i64>, catalog: &CustomizationCatalog, component: &OutfitComponent) -> Result<(), OutfitError> {

        let kind = component.kind();
        let id = component.item_id();
        let areas = i64::from((component.place() & ALL_AREAS).count_ones());

        let amount = match kind {
            OutfitComponentKind::Paint => Self::paint_amount(catalog, id, component.place())?,
            OutfitComponentKind::Camouflage if id == HIDDEN_CAMOUFLAGE_ID => 0,
            OutfitComponentKind::Camouflage |
            OutfitComponentKind::PersonalNumber => areas,
            OutfitComponentKind::Decal if u16::try_from(id).is_ok_and(|id| catalog.is_default_emblem(id)) => 0,
            OutfitComponentKind::Decal => areas,
            OutfitComponentKind::ProjectionDecal |
            OutfitComponentKind::Attachment |
            OutfitComponentKind::StatTracker => 1,
            OutfitComponentKind::Insignia |
            OutfitComponentKind::Sequence => 0,
        };

        if amount > 0 {
            Self::count(counts, catalog, kind.customization_type(), id, amount)?;
        }

        Ok(())

    }

    /// How many of a paint it takes to cover these areas: what each area costs, by the
    /// paint's `usages`.
    fn paint_amount(catalog: &CustomizationCatalog, id: u64, areas: u64) -> Result<i64, OutfitError> {

        if id == EMPTY_ITEM_ID {
            return Ok(0);
        }

        let item = Self::item_of(catalog, CustomizationType::Paint, id)?;
        let mut amount = 0;

        for bit in (0..16).map(|bit| 1u32 << bit).filter(|bit| areas & u64::from(*bit) != 0) {
            amount += item.area_cost(bit);
        }

        Ok(amount)

    }

    /// Add this many of an item to the counts, if it is an item at all: not the empty one.
    fn count(counts: &mut BTreeMap<i64, i64>, catalog: &CustomizationCatalog, kind: CustomizationType, id: u64, amount: i64) -> Result<(), OutfitError> {

        if id == EMPTY_ITEM_ID {
            return Ok(());
        }

        let descr = Self::item_of(catalog, kind, id)?.descr().to_int();
        *counts.entry(descr).or_insert(0) += amount;

        Ok(())

    }

    /// The definition of the item of this kind and id, if the catalogue has it.
    fn item_of(catalog: &CustomizationCatalog, kind: CustomizationType, id: u64) -> Result<&CustomizationItemDef, OutfitError> {
        u16::try_from(id).ok()
            .and_then(|id| catalog.item(kind.descr(id)))
            .ok_or(OutfitError::new("the outfit names an item the game does not have"))
    }

    // -- Put over another --

    /// The bytes of the outfit a vehicle wears in a battle, from the bytes of its outfit of the
    /// battle's season and of its common one, either if it has one: the season's with the common
    /// one put over it, as the real server's `getBattleOutfit` composes it
    /// (`common/items/customizations.py:97-101`), none at all if it wears none. Bytes that do
    /// not read count as no outfit.
    pub fn for_battle(season: Option<&[u8]>, common: Option<&[u8]>) -> Vec<u8> {

        let season = season.and_then(|bytes| Self::parse(bytes).ok()).unwrap_or_default();
        let common = common.and_then(|bytes| Self::parse(bytes).ok()).unwrap_or_default();

        season.apply_diff(&common).encode()

    }

    /// This outfit with the `modified` one put over it, as the client's `applyDiff` does
    /// (`customization_outfit.py:178-226`): what the battle's vehicle wears is the season's
    /// outfit with the common one over it. The style, its progression level and its serial
    /// number are the modified outfit's. Its modifications replace these, or take them all
    /// away if they hold the empty id. For each other kind, what the modified outfit has
    /// where the other does not is added, what it has where both do replaces it, an empty id
    /// removing it, and the rest of this outfit's stays. Apply areas and slots are the places;
    /// the components of one area come out grouped by what they are, in the order of their
    /// places, which the client does not depend on. Insignias and sequences are this
    /// outfit's.
    pub fn apply_diff(&self, modified: &Self) -> Self {

        let mut result = self.clone();

        result.style_progression_level = modified.style_progression_level;
        result.serial_number = modified.serial_number.clone();
        result.style_id = modified.style_id;

        if modified.modifications.contains(&EMPTY_ITEM_ID) {
            result.modifications = Vec::new();
        } else if !modified.modifications.is_empty() {
            result.modifications = modified.modifications.clone();
        }

        for kind in OutfitComponentKind::ALL.into_iter().filter(|kind| kind.is_diffed()) {
            result.components[kind.index()] = Self::put_over(kind, self.components(kind), modified.components(kind));
        }

        result

    }

    /// The components of one kind with the modified ones put over the base ones.
    fn put_over(kind: OutfitComponentKind, base: &[OutfitComponent], modified: &[OutfitComponent]) -> Vec<OutfitComponent> {

        let by_areas = matches!(kind.place(), OutfitPlace::Areas(_));
        let base = Self::by_place(base, by_areas);
        let modified = Self::by_place(modified, by_areas);

        let mut components = Vec::new();

        for (&place, kept) in &base {
            if !modified.contains_key(&place) {
                components.extend(kept.iter().map(|component| component.clone().with_place(place)));
            }
        }

        for (&place, added) in &modified {
            if !base.contains_key(&place) {
                components.extend(added.iter().map(|component| component.clone().with_place(place)));
            }
        }

        for (&place, replacing) in &modified {
            if base.contains_key(&place) {
                components.extend(replacing.iter()
                    .filter(|component| component.item_id() != EMPTY_ITEM_ID)
                    .map(|component| component.clone().with_place(place)));
            }
        }

        if by_areas {
            Self::merge_areas(&components)
        } else {
            components
        }

    }

    /// These components by the place they are put at, each with its place cleared: one entry
    /// per apply area for a kind put by areas, by slot otherwise
    /// (`applyAreaBitmaskToDict` and `slotIdToDict`).
    fn by_place(components: &[OutfitComponent], by_areas: bool) -> BTreeMap<u64, Vec<OutfitComponent>> {

        let mut places = BTreeMap::<u64, Vec<OutfitComponent>>::new();

        for component in components {

            let cleared = component.clone().with_place(0);

            if by_areas {
                let flags = (0..64).map(|bit| 1u64 << bit).take_while(|flag| *flag <= component.place());
                for flag in flags.filter(|flag| component.place() & flag != 0) {
                    places.entry(flag).or_default().push(cleared.clone());
                }
            } else {
                places.entry(component.place()).or_default().push(cleared);
            }

        }

        places

    }

    /// These components, each on one apply area, with those that are the same but for their
    /// area made one, on all of their areas (`shrinkAreaBitmask`).
    fn merge_areas(components: &[OutfitComponent]) -> Vec<OutfitComponent> {

        let mut merged: Vec<OutfitComponent> = Vec::new();

        for (&area, grouped) in &Self::by_place(components, true) {
            for component in grouped {

                let same = merged.iter().position(|other| other.is_same_but_place(component));

                match same {
                    Some(index) => merged[index] = merged[index].clone().with_place(merged[index].place() | area),
                    None => merged.push(component.clone().with_place(area)),
                }

            }
        }

        merged

    }

    // -- Built by hand --

    /// The same outfit wearing this style.
    #[cfg(test)]
    pub fn with_style(mut self, style_id: u64) -> Self {
        self.style_id = style_id;
        self
    }

    /// The same outfit with this modification.
    pub fn with_modification(mut self, id: u64) -> Self {
        self.modifications.push(id);
        self
    }

    /// The same outfit with this component.
    pub fn with_component(mut self, component: OutfitComponent) -> Self {
        self.components[component.kind().index()].push(component);
        self
    }

}

#[cfg(test)]
mod tests {

    use wgtk::res::fs::ResFilesystem;
    use wgtk::pxml::Element;

    use crate::game::item_defs;

    use super::*;

    /// The apply areas of a vehicle's hull, turret and gun, a camouflage's default.
    const HULL_TURRET_GUN: u64 = 16 + 256 + 4096;

    /// The game's catalogue, if the test has the game's files.
    fn real_catalog() -> Option<(ResFilesystem, CustomizationCatalog)> {
        let res = std::env::var("WGT_RES_PATH").ok()?;
        let fs = ResFilesystem::new(res).unwrap();
        let catalog = CustomizationCatalog::load(&fs).unwrap();
        Some((fs, catalog))
    }

    fn paint(id: u64, areas: u64) -> OutfitComponent {
        OutfitComponent::new(OutfitComponentKind::Paint).with_item_id(id).with_place(areas)
    }

    fn camouflage(id: u64, areas: u64) -> OutfitComponent {
        OutfitComponent::new(OutfitComponentKind::Camouflage).with_item_id(id).with_place(areas)
    }

    fn decal(id: u64, areas: u64) -> OutfitComponent {
        OutfitComponent::new(OutfitComponentKind::Decal).with_item_id(id).with_place(areas)
    }

    /// The hand-derived style-only outfit of the task's spec, `04 10 <varint id>`, is what
    /// the client's serializer logic writes: type 4, the bit of the fifth field, the id.
    #[test]
    fn style_only_outfit_bytes() {

        assert_eq!(Outfit::empty().with_style(5).encode(), [0x04, 0x10, 0x05]);
        assert_eq!(Outfit::empty().with_style(128).encode(), [0x04, 0x10, 0x80, 0x01]);
        assert_eq!(Outfit::empty().with_style(300).encode(), [0x04, 0x10, 0xAC, 0x02]);

        let parsed = Outfit::parse(&[0x04, 0x10, 0xAC, 0x02]).unwrap();
        assert_eq!(parsed.style_id(), 300);
        assert_eq!(parsed, Outfit::empty().with_style(300));

    }

    /// Hand-written bytes of the client's format, field by field: defaults are left out.
    #[test]
    fn hand_derived_components() {

        // One paint, id 200, on the default areas: mask 0b10, one paint with the id only.
        let paints = Outfit::empty().with_component(paint(200, 20753));
        assert_eq!(paints.encode(), [0x04, 0x02, 0x01, 0x01, 0xC8, 0x01]);

        // A camouflage of pattern size 2, id 518, on the default areas: id and size are set.
        let camouflages = Outfit::empty().with_component(camouflage(518, HULL_TURRET_GUN).with_int(1, 2));
        assert_eq!(camouflages.encode(), [0x04, 0x04, 0x01, 0x03, 0x86, 0x04, 0x02]);

        // A decal on the hull only: its id and areas.
        let decals = Outfit::empty().with_component(decal(15561, 16));
        assert_eq!(decals.encode(), [0x04, 0x08, 0x01, 0x03, 0xC9, 0x79, 0x10]);

        // A modification and a style: the first and fifth fields.
        let both = Outfit::empty().with_modification(2).with_style(7);
        assert_eq!(both.encode(), [0x04, 0x11, 0x01, 0x02, 0x07]);

        for outfit in [paints, camouflages, decals, both] {
            assert_eq!(Outfit::parse(&outfit.encode()).unwrap(), outfit);
        }

    }

    /// The empty outfit is no bytes at all, as the client's `makeCompDescr` writes it.
    #[test]
    fn empty_outfit() {

        assert!(Outfit::empty().encode().is_empty());
        assert!(Outfit::parse(&[]).unwrap().is_empty());
        assert!(!Outfit::empty().with_style(1).is_empty());

        // Written by a client, a mask of nothing is the empty outfit too.
        assert!(Outfit::parse(&[0x04, 0x00]).unwrap().is_empty());

    }

    /// Bytes the client's reader would not read the same way are refused.
    #[test]
    fn bad_bytes() {

        assert!(Outfit::parse(&[0x03, 0x10, 0x05]).is_err(), "another type");
        assert!(Outfit::parse(&[0x04, 0x10]).is_err(), "no style");
        assert!(Outfit::parse(&[0x04, 0x10, 0x05, 0x00]).is_err(), "trailing bytes");
        assert!(Outfit::parse(&[0x04, 0x80, 0x40]).is_err(), "an unknown field");
        assert!(Outfit::parse(&[0x04, 0x02, 0x05, 0x01]).is_err(), "an array longer than the data");
        assert!(Outfit::parse(&[0x04, 0x02, 0x01, 0x04, 0x01]).is_err(), "an unknown component field");
        assert!(Outfit::parse(&[0x04, 0x02, 0x01]).is_err(), "no component");
        assert!(Outfit::parse(&[0x04, 0x80]).is_err(), "a number cut short");

    }

    /// Strings, projection decals, attachments and every other kind come back as they went.
    #[test]
    fn every_kind_round_trips() {

        let outfit = Outfit::empty()
            .with_modification(1)
            .with_component(paint(262, 30583))
            .with_component(camouflage(518, 16).with_int(1, 3).with_int(3, 2))
            .with_component(decal(15501, 48).with_int(2, 4))
            .with_component(OutfitComponent::new(OutfitComponentKind::ProjectionDecal).with_item_id(9).with_int(1, 1).with_int(2, 5).with_int(3, 1).with_int(4, 2))
            .with_component(OutfitComponent::new(OutfitComponentKind::Insignia))
            .with_component(OutfitComponent::new(OutfitComponentKind::PersonalNumber).with_item_id(3).with_text(1, b"42").with_place(64))
            .with_component(OutfitComponent::new(OutfitComponentKind::Sequence).with_item_id(4).with_int(1, 2))
            .with_component(OutfitComponent::new(OutfitComponentKind::Attachment).with_item_id(5).with_int(1, 1).with_int(2, 1).with_int(3, 1))
            .with_component(OutfitComponent::new(OutfitComponentKind::StatTracker).with_item_id(1).with_int(1, 7))
            .with_style(300);

        let bytes = outfit.encode();
        assert_eq!(Outfit::parse(&bytes).unwrap(), outfit);
        assert_eq!(Outfit::parse(&bytes).unwrap().encode(), bytes);

    }

    /// Counts follow `getAllItemsFromOutfit`: one for each apply area of a camouflage, a
    /// decal and a number, the cost of each of a paint, one for the rest; the hidden
    /// camouflage, the empty ids and a nation's own emblem cost nothing.
    #[test]
    fn real_item_counts() {

        let Some((_, catalog)) = real_catalog() else { return };

        let paint_descr = CustomizationType::Paint.descr(262).to_int();
        let camouflage_descr = CustomizationType::Camouflage.descr(518).to_int();
        let decal_descr = CustomizationType::Decal.descr(15561).to_int();
        let style_descr = CustomizationType::Style.descr(128).to_int();

        let outfit = Outfit::empty()
            .with_component(paint(262, 30583))
            .with_component(paint(262, 1))
            .with_component(camouflage(518, HULL_TURRET_GUN))
            .with_component(camouflage(HIDDEN_CAMOUFLAGE_ID, 16))
            .with_component(camouflage(EMPTY_ITEM_ID, 16))
            .with_component(decal(15561, 16 + 32))
            .with_component(decal(15501, 16))
            .with_style(128);

        let counts = outfit.item_counts(&catalog).unwrap();

        assert_eq!(counts.get(&paint_descr), Some(&(i64::from(30583u32.count_ones()) + 1)));
        assert_eq!(counts.get(&camouflage_descr), Some(&3));
        assert_eq!(counts.get(&decal_descr), Some(&2));
        assert_eq!(counts.get(&style_descr), Some(&1));
        assert_eq!(counts.len(), 4, "{counts:?}");

        let unknown = Outfit::empty().with_component(paint(65_000, 1));
        assert!(unknown.item_counts(&catalog).is_err());
        let unknown_style = Outfit::empty().with_style(60_000);
        assert!(unknown_style.item_counts(&catalog).is_err());

    }

    /// An outfit made out of each of the game's styles, from the style's own XML, writes
    /// and reads back, and every item it names is in the catalogue.
    #[test]
    fn real_styles_round_trip() {

        let Some((fs, catalog)) = real_catalog() else { return };

        let list = item_defs::read_xml(&fs, "scripts/item_defs/customization/styles/list.xml").unwrap();
        let mut outfits = 0;
        let mut longest = 0;
        let mut unknown = std::collections::BTreeSet::new();

        for (_, group) in list.iter_child_elements().filter(|(name, _)| *name == "itemGroup") {
            for (_, style) in group.iter_child_elements().filter(|(name, _)| *name == "style") {

                let id = style.get_child_integer("id").unwrap() as u64;
                let Some(style_outfits) = style.get_child_element("outfits") else { continue };

                for (_, section) in style_outfits.iter_child_elements() {

                    let outfit = style_outfit(section, id);
                    let bytes = outfit.encode();

                    assert_eq!(Outfit::parse(&bytes).unwrap(), outfit, "style {id}");
                    // A few styles wear an item the game's lists do not define: those are refused.
                    if outfit.item_counts(&catalog).is_err() {
                        unknown.insert(id);
                    }

                    outfits += 1;
                    longest = longest.max(bytes.len());

                }

            }
        }

        println!("{outfits} style outfits, the longest {longest} bytes, {} styles with unknown items: {unknown:?}", unknown.len());
        assert!(outfits > 1000);
        assert!(unknown.len() * 50 < outfits, "{unknown:?}");

    }

    /// The outfit an `<outfit>` section of a style's definition says, with the style's id,
    /// of its paints, camouflages, decals and modifications.
    fn style_outfit(section: &Element, style_id: u64) -> Outfit {

        let mut outfit = Outfit::empty().with_style(style_id);

        let kinds = [
            ("paints", OutfitComponentKind::Paint),
            ("camouflages", OutfitComponentKind::Camouflage),
            ("decals", OutfitComponentKind::Decal),
        ];

        for (name, kind) in kinds {

            let items = section.get_child_element(name).into_iter().flat_map(Element::iter_child_elements);

            for (_, item) in items {

                let mut component = OutfitComponent::new(kind).with_item_id(item.get_child_integer("id").unwrap() as u64);

                if let Some(areas) = item.get_child_integer("appliedTo") {
                    component = component.with_place(areas as u64);
                }
                if let (OutfitComponentKind::Camouflage, Some(size)) = (kind, item.get_child_integer("patternSize")) {
                    component = component.with_int(1, size as u64);
                }
                if let (OutfitComponentKind::Camouflage, Some(palette)) = (kind, item.get_child_integer("palette")) {
                    component = component.with_int(3, palette as u64);
                }

                outfit = outfit.with_component(component);

            }

        }

        outfit

    }

    /// The common outfit goes over the season's: places only one has stay, those both have
    /// are the common one's (an empty id taking its place away), the style is the common
    /// one's, and components that only differ by area become one.
    #[test]
    fn common_outfit_goes_over_the_season() {

        let season = Outfit::empty()
            .with_modification(1)
            .with_component(paint(262, 1 + 16))
            .with_component(camouflage(518, HULL_TURRET_GUN))
            .with_component(decal(15561, 16))
            .with_style(0);

        let common = Outfit::empty()
            .with_component(paint(263, 16))
            .with_component(camouflage(EMPTY_ITEM_ID, 256))
            .with_component(decal(15562, 32))
            .with_style(9);

        let result = season.apply_diff(&common);

        // The paint of the chassis stays, that of the hull is the common one's.
        assert_eq!(result.components(OutfitComponentKind::Paint), [paint(262, 1), paint(263, 16)]);
        // The camouflage of the turret is gone, the hull's and gun's stay as one component.
        assert_eq!(result.components(OutfitComponentKind::Camouflage), [camouflage(518, 16 + 4096)]);
        // The decals are on different areas.
        assert_eq!(result.components(OutfitComponentKind::Decal), [decal(15561, 16), decal(15562, 32)]);
        assert_eq!(result.style_id(), 9);
        assert_eq!(result.modifications, [1]);

        // Nothing over it, nothing changes but the style.
        let alone = season.apply_diff(&Outfit::empty());
        assert_eq!(alone, season);

        // The empty modification takes them all away, others replace them.
        let without = season.apply_diff(&Outfit::empty().with_modification(EMPTY_ITEM_ID));
        assert!(without.modifications.is_empty());
        let replaced = season.apply_diff(&Outfit::empty().with_modification(2));
        assert_eq!(replaced.modifications, [2]);

        // The result writes and reads back.
        assert_eq!(Outfit::parse(&result.encode()).unwrap(), result);

    }

    /// What the battle puts on a vehicle: the season's outfit with the common one over it, the
    /// style being the common one's, none if it wears none, and bytes that do not read as none.
    #[test]
    fn battle_outfit_of_a_season() {

        let paints = Outfit::empty().with_component(paint(200, 16)).encode();
        let decals = Outfit::empty().with_component(decal(15561, 32)).encode();
        let styled = Outfit::empty().with_style(128).encode();
        let styled_and_painted = Outfit::empty().with_style(128).with_component(paint(200, 16)).encode();

        assert!(Outfit::for_battle(None, None).is_empty());
        assert!(Outfit::for_battle(Some(&[]), Some(&[])).is_empty());
        assert_eq!(Outfit::for_battle(Some(&paints), None), paints);
        assert_eq!(Outfit::for_battle(None, Some(&decals)), decals);

        let both = Outfit::parse(&Outfit::for_battle(Some(&paints), Some(&decals))).unwrap();
        assert_eq!(both.components(OutfitComponentKind::Paint), [paint(200, 16)]);
        assert_eq!(both.components(OutfitComponentKind::Decal), [decal(15561, 32)]);

        // The style comes from the common outfit: styled mode sends it with every season's.
        assert_eq!(Outfit::for_battle(Some(&styled), Some(&styled)), styled);
        assert_eq!(Outfit::parse(&Outfit::for_battle(Some(&styled_and_painted), Some(&styled))).unwrap().style_id(), 128);
        assert_eq!(Outfit::parse(&Outfit::for_battle(Some(&styled), Some(&paints))).unwrap().style_id(), 0);

        // Bytes that do not read are no outfit.
        assert_eq!(Outfit::for_battle(Some(&[0x04, 0x10]), Some(&decals)), decals);

    }

    /// Slots are the places of projection decals: a slot of the common outfit replaces the
    /// season's, an empty id empties it.
    #[test]
    fn slots_are_replaced_by_slot() {

        let projection = |id: u64, slot: u64| OutfitComponent::new(OutfitComponentKind::ProjectionDecal).with_item_id(id).with_place(slot);

        let season = Outfit::empty().with_component(projection(1, 1)).with_component(projection(2, 2)).with_component(projection(3, 3));
        let common = Outfit::empty().with_component(projection(9, 2)).with_component(projection(EMPTY_ITEM_ID, 3)).with_component(projection(4, 4));

        let result = season.apply_diff(&common);

        assert_eq!(result.components(OutfitComponentKind::ProjectionDecal), [projection(1, 1), projection(4, 4), projection(9, 2)]);

    }

    /// What differs from the style's own outfit slot by slot is kept, by the places it differs
    /// in: a paint or a camouflage only on the hull, the empty id never, a slot by its id.
    #[test]
    fn parts_changed_over_a_style() {

        let slot = |id: u64, slot: u64| OutfitComponent::new(OutfitComponentKind::ProjectionDecal).with_item_id(id).with_place(slot);

        let base = Outfit::empty()
            .with_modification(1)
            .with_component(paint(262, 30583))
            .with_component(camouflage(518, HULL_TURRET_GUN))
            .with_component(decal(15561, 16 + 32))
            .with_component(slot(5, 2))
            .with_style(9);

        // The style itself, or nothing of it: nothing differs.
        assert!(base.changed_parts(&base).is_empty());
        assert!(Outfit::empty().with_style(9).changed_parts(&base).is_empty());

        // A paint other than the base's on every area differs on the hull alone: the client
        // bills the one slot an editable style applies it through.
        let changed = Outfit::empty().with_component(paint(200, 30583)).changed_parts(&base);
        assert_eq!(changed.components(OutfitComponentKind::Paint), [paint(200, 16)]);
        assert_eq!(changed.style_id(), 0);

        // On the turret alone it is not billed, nor is the base's paint again, nor the empty one.
        assert!(Outfit::empty().with_component(paint(200, 256)).changed_parts(&base).is_empty());
        assert!(Outfit::empty().with_component(paint(262, 30583)).changed_parts(&base).is_empty());
        assert!(Outfit::empty().with_component(paint(EMPTY_ITEM_ID, 30583)).changed_parts(&base).is_empty());

        // A camouflage likewise, with what it was set to.
        let changed = Outfit::empty().with_component(camouflage(519, HULL_TURRET_GUN).with_int(1, 3)).changed_parts(&base);
        assert_eq!(changed.components(OutfitComponentKind::Camouflage), [camouflage(519, 16).with_int(1, 3)]);

        // A decal is billed for each area it differs in: where the base has the same, it is free.
        let changed = Outfit::empty().with_component(decal(15561, 16 + 64)).changed_parts(&base);
        assert_eq!(changed.components(OutfitComponentKind::Decal), [decal(15561, 64)]);
        let changed = Outfit::empty().with_component(decal(15562, 16 + 32)).changed_parts(&base);
        assert_eq!(changed.components(OutfitComponentKind::Decal), [decal(15562, 16 + 32)]);

        // A projection decal is compared by its slot.
        assert!(Outfit::empty().with_component(slot(5, 2)).changed_parts(&base).is_empty());
        let changed = Outfit::empty().with_component(slot(6, 2)).with_component(slot(5, 3)).changed_parts(&base);
        assert_eq!(changed.components(OutfitComponentKind::ProjectionDecal), [slot(6, 2), slot(5, 3)]);

        // A modification the base does not have.
        assert!(Outfit::empty().with_modification(1).changed_parts(&base).is_empty());
        assert!(Outfit::empty().with_modification(EMPTY_ITEM_ID).changed_parts(&base).is_empty());
        assert_eq!(Outfit::empty().with_modification(2).changed_parts(&base).modifications, [2]);

        // Against no style outfit at all, everything differs.
        let all = Outfit::empty().with_component(paint(262, 30583)).changed_parts(&Outfit::empty());
        assert_eq!(all.components(OutfitComponentKind::Paint), [paint(262, 16)]);

    }

    /// With the game's files: no style of the game charges anything for its own outfit, in
    /// any season, and the outfit that is the style alone charges no part.
    #[test]
    fn real_styles_unchanged_are_free() {

        let Some((fs, catalog)) = real_catalog() else { return };

        let list = item_defs::read_xml(&fs, "scripts/item_defs/customization/styles/list.xml").unwrap();
        let mut styles = 0;
        let mut compared = 0;

        for (_, group) in list.iter_child_elements().filter(|(name, _)| *name == "itemGroup") {
            for (_, section) in group.iter_child_elements().filter(|(name, _)| *name == "style") {

                let id = section.get_child_integer("id").unwrap() as u16;
                let style = catalog.style(id).expect("every style of the list");

                for season in SeasonType::MAPS {

                    let Some(base) = style.outfit(season) else { continue };

                    assert!(base.changed_parts(base).is_empty(), "style {id}, {season:?}");
                    compared += 1;

                }

                for season in SeasonType::COMMON {
                    let alone = Outfit::empty().with_style(u64::from(id));
                    assert!(alone.worn_parts(&catalog, season).unwrap().is_empty(), "style {id}, {season:?}");
                }

                styles += 1;

            }
        }

        println!("{styles} styles, {compared} of their outfits compared with themselves");
        assert!(styles > 1000 && compared > 4000);

    }

    /// With the game's files: style 128, which is editable and not progressive, wears a paint
    /// and a camouflage in every season of the maps, and what is changed over it is charged
    /// as the client bills it: a paint that is not its own, on the hull, is one part.
    #[test]
    fn real_style_parts() {

        let Some((_, catalog)) = real_catalog() else { return };

        let style = catalog.style(128).expect("style 128");
        assert!(style.charges_parts());

        for season in SeasonType::MAPS {
            let base = style.outfit(season).expect("an outfit of every season");
            assert_eq!(base.components(OutfitComponentKind::Paint), [paint(262, 30583)]);
            assert_eq!(base.components(OutfitComponentKind::Camouflage), [camouflage(518, 4368).with_int(1, 2)]);
        }

        let paint_200 = CustomizationType::Paint.descr(200).to_int();

        let swapped = Outfit::empty().with_style(128).with_component(paint(200, 30583));
        assert_eq!(swapped.worn_parts(&catalog, SeasonType::Winter).unwrap(), BTreeMap::from([(paint_200, 1)]));
        assert_eq!(swapped.worn_style(&catalog).unwrap().len(), 1);

        // The seasons the client does not bill parts in charge the style alone.
        assert!(swapped.worn_parts(&catalog, SeasonType::All).unwrap().is_empty());
        assert!(swapped.worn_parts(&catalog, SeasonType::Event).unwrap().is_empty());

        // Without a style, the outfit is charged as it was: for each of its parts.
        let custom = Outfit::empty().with_component(paint(200, 20753));
        assert_eq!(custom.worn_parts(&catalog, SeasonType::Winter).unwrap(), BTreeMap::from([(paint_200, 5)]));
        assert!(custom.worn_style(&catalog).unwrap().is_empty());

        // An item the game does not have, changed over a style, is refused.
        let unknown = Outfit::empty().with_style(128).with_component(paint(60_000, 30583));
        assert!(unknown.worn_parts(&catalog, SeasonType::Winter).is_err());

    }

}
