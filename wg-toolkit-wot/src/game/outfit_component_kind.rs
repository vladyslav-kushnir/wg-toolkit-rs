//! The kinds of components an outfit holds and the fields each is serialized with, from the
//! client's `common/serializable_types/customizations/*.py`: a component is written as a
//! varint bitmask of its fields that differ from their default, then those fields, in
//! order. Fields the client keeps only in XML (`NON_BIN`) are not part of it.

use super::customization_type::CustomizationType;


/// The apply areas a paint is applied to by default, `ApplyArea.PAINT_REGIONS_VALUE`
/// (`common/items/components/c11n_constants.py:219`): the chassis, the hull, the turret, the
/// gun and its third region.
const PAINT_REGIONS_VALUE: u64 = 1 + 16 + 256 + 4096 + 16384;

/// The apply areas a camouflage is applied to by default, `ApplyArea.CAMOUFLAGE_REGIONS_VALUE`
/// (`c11n_constants.py:221`): the hull, the turret and the gun.
const CAMOUFLAGE_REGIONS_VALUE: u64 = 16 + 256 + 4096;

/// The default scale of a projection decal or attachment, `DEFAULT_SCALE_FACTOR_ID`
/// (`c11n_constants.py:23`).
const DEFAULT_SCALE_FACTOR_ID: u64 = 3;

/// A paint's fields: its id, then where it is applied (`paint.py:18-23`).
const PAINT_FIELDS: [OutfitField; 2] = [OutfitField::Int(0), OutfitField::Int(PAINT_REGIONS_VALUE)];

/// A camouflage's fields: its id, the size of its pattern, where it is applied, its
/// palette (`camouflage.py:18-26`).
const CAMOUFLAGE_FIELDS: [OutfitField; 4] = [
    OutfitField::Int(0),
    OutfitField::Int(1),
    OutfitField::Int(CAMOUFLAGE_REGIONS_VALUE),
    OutfitField::Int(0),
];

/// A decal's fields: its id, where it is applied, its progression level (`decal.py`).
const DECAL_FIELDS: [OutfitField; 3] = [OutfitField::Int(0), OutfitField::Int(0), OutfitField::Int(0)];

/// A projection decal's fields: its id, its options, its slot, its scale, its progression
/// level (`projection_decal.py:19-43`). Its tint colour is declared `NON_BIN` in the client
/// build (the expression of its flags is mis-decompiled; read as that), so it is not here.
const PROJECTION_DECAL_FIELDS: [OutfitField; 5] = [
    OutfitField::Int(0),
    OutfitField::Int(0),
    OutfitField::Int(0),
    OutfitField::Int(DEFAULT_SCALE_FACTOR_ID),
    OutfitField::Int(0),
];

/// A personal number's fields: its id, its number, where it is applied
/// (`personal_number.py`).
const PERSONAL_NUMBER_FIELDS: [OutfitField; 3] = [OutfitField::Int(0), OutfitField::Text, OutfitField::Int(0)];

/// A sequence's fields: its id, its slot (`sequence.py`).
const SEQUENCE_FIELDS: [OutfitField; 2] = [OutfitField::Int(0), OutfitField::Int(0)];

/// An attachment's fields: its id, its slot, its scale, whether it is rotated
/// (`attachment.py`).
const ATTACHMENT_FIELDS: [OutfitField; 4] = [
    OutfitField::Int(0),
    OutfitField::Int(0),
    OutfitField::Int(DEFAULT_SCALE_FACTOR_ID),
    OutfitField::Int(0),
];

/// A stat tracker's fields: its id, its slot (`stat_tracker.py`).
const STAT_TRACKER_FIELDS: [OutfitField; 2] = [OutfitField::Int(0), OutfitField::Int(0)];


/// A field of a component, with its default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutfitField {
    /// A varint, with the default it is left out at.
    Int(u64),
    /// A string, whose default is the empty one.
    Text,
}

/// Where a component is put on the vehicle, which the outfit's diff keys it by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutfitPlace {
    /// By apply areas: the flags in this field.
    Areas(usize),
    /// By slot: the slot id in this field.
    Slot(usize),
    /// Nowhere: the component has no field that says it.
    Nowhere,
}

/// A kind of component in an outfit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OutfitComponentKind {
    /// A paint.
    Paint,
    /// A camouflage.
    Camouflage,
    /// An emblem or an inscription.
    Decal,
    /// A projection decal.
    ProjectionDecal,
    /// An insignia, which the binary form holds no field of.
    Insignia,
    /// A personal number.
    PersonalNumber,
    /// A sequence.
    Sequence,
    /// An attachment.
    Attachment,
    /// A stat tracker.
    StatTracker,
}

impl OutfitComponentKind {

    /// Every kind, in the order of the outfit's fields.
    pub const ALL: [Self; 9] = [
        Self::Paint,
        Self::Camouflage,
        Self::Decal,
        Self::ProjectionDecal,
        Self::Insignia,
        Self::PersonalNumber,
        Self::Sequence,
        Self::Attachment,
        Self::StatTracker,
    ];

    /// The kind of components in this field of the outfit, if it is one of arrays of
    /// components, by the field's index in `CustomizationOutfit.fields` that is the bit of its
    /// mask (`customization_outfit.py:60-86`).
    pub fn of_outfit_field(index: usize) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.outfit_field() == index)
    }

    /// The index of the outfit's field holding the components of this kind.
    pub fn outfit_field(self) -> usize {
        match self {
            Self::Paint => 1,
            Self::Camouflage => 2,
            Self::Decal => 3,
            Self::ProjectionDecal => 5,
            Self::Insignia => 6,
            Self::PersonalNumber => 7,
            Self::Sequence => 8,
            Self::Attachment => 9,
            Self::StatTracker => 12,
        }
    }

    /// The position of this kind among the outfit's components.
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|kind| *kind == self).unwrap_or_default()
    }

    /// The customization type of the items of this kind.
    pub fn customization_type(self) -> CustomizationType {
        match self {
            Self::Paint => CustomizationType::Paint,
            Self::Camouflage => CustomizationType::Camouflage,
            Self::Decal => CustomizationType::Decal,
            Self::ProjectionDecal => CustomizationType::ProjectionDecal,
            Self::Insignia => CustomizationType::Insignia,
            Self::PersonalNumber => CustomizationType::PersonalNumber,
            Self::Sequence => CustomizationType::Sequence,
            Self::Attachment => CustomizationType::Attachment,
            Self::StatTracker => CustomizationType::StatTracker,
        }
    }

    /// The fields a component of this kind is serialized with, in order.
    pub fn fields(self) -> &'static [OutfitField] {
        match self {
            Self::Paint => &PAINT_FIELDS,
            Self::Camouflage => &CAMOUFLAGE_FIELDS,
            Self::Decal => &DECAL_FIELDS,
            Self::ProjectionDecal => &PROJECTION_DECAL_FIELDS,
            Self::Insignia => &[],
            Self::PersonalNumber => &PERSONAL_NUMBER_FIELDS,
            Self::Sequence => &SEQUENCE_FIELDS,
            Self::Attachment => &ATTACHMENT_FIELDS,
            Self::StatTracker => &STAT_TRACKER_FIELDS,
        }
    }

    /// Whether a component of this kind has the id of an item, its first field: not an
    /// insignia, whose id is kept in XML only.
    pub fn has_item_id(self) -> bool {
        self != Self::Insignia
    }

    /// Where a component of this kind is put: by apply areas, or by slot.
    pub fn place(self) -> OutfitPlace {
        match self {
            Self::Paint |
            Self::Decal => OutfitPlace::Areas(1),
            Self::Camouflage |
            Self::PersonalNumber => OutfitPlace::Areas(2),
            Self::ProjectionDecal => OutfitPlace::Slot(2),
            Self::Sequence |
            Self::Attachment |
            Self::StatTracker => OutfitPlace::Slot(1),
            Self::Insignia => OutfitPlace::Nowhere,
        }
    }

    /// Whether the components of this kind are compared with a style's own outfit, to bill
    /// those a player changes over it: the paints, camouflages, projection decals, emblems and
    /// inscriptions (decals and personal numbers) the editable style mode edits
    /// (`CustomizationTabs.MODES`, `lobby/customization/shared.py:80-81`). Insignias,
    /// sequences, attachments and stat trackers are not: those are the common outfit's
    /// (`getCommonPurchaseItems`, `shared.py:186-200`) or not edited over a style.
    pub fn is_changed_over_style(self) -> bool {

        matches!(self,
            Self::Paint |
            Self::Camouflage |
            Self::Decal |
            Self::ProjectionDecal |
            Self::PersonalNumber)

    }

    /// Whether the outfit's `applyDiff` puts the components of this kind of one outfit
    /// over another's: the types of `CustomizationType.RANGE` the outfit holds, which leaves
    /// out insignias and sequences (`customization_outfit.py:184-224`).
    pub fn is_diffed(self) -> bool {
        self != Self::Insignia && self != Self::Sequence
    }

}
