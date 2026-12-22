//! A customization object of the Holiday Ops hangar: the thing whose level the account
//! raises, and whose decoration slots that opens.

/// A customization object of the hangar, as the client's `CustomizationObjects.ALL` lists
/// them. Its discriminant is its id in `objectsLevels`, the client's
/// `TOY_OBJECTS_IDS_BY_NAME`, while the objects config is keyed by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomizationObject {
    /// The tree, `Fir`.
    Tree = 0,
    /// The fair, `Fair`.
    Fair = 1,
    /// The installation, `Installation`.
    Installation = 2,
}

impl CustomizationObject {

    /// Every customization object, in the order of their ids.
    pub const ALL: [Self; 3] = [Self::Tree, Self::Fair, Self::Installation];

    /// The id of this object in `objectsLevels`.
    pub fn id(self) -> i64 {
        self as i64
    }

    /// The name the client knows this object by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Tree => "Fir",
            Self::Fair => "Fair",
            Self::Installation => "Installation",
        }
    }

    /// The object the client knows by this name, if there is one.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|object| object.name() == name)
    }

    /// The token an account is given when it raises this object to its highest level: the
    /// client's `HANGAR_DECORATION_FIR`, `_FAIR` and `_INSTALLATION`. It makes the hangar show
    /// the object's mega decoration, and the client's max level reward appear.
    pub fn decoration_token(self) -> &'static str {
        match self {
            Self::Tree => "ho:deco:fir",
            Self::Fair => "ho:deco:fair",
            Self::Installation => "ho:deco:installation",
        }
    }

    /// The name of the client's file, in `ho27`, listing the decoration slots of this object.
    pub fn slots_file(self) -> &'static str {
        match self {
            Self::Tree => "fir_slots.xml",
            Self::Fair => "fair_slots.xml",
            Self::Installation => "installation_slots.xml",
        }
    }

}
