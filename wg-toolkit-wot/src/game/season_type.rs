//! The seasons customization outfits are kept by, `SeasonType` of the client's
//! `common/items/components/c11n_constants.py:237-259`: a vehicle has an outfit for each
//! season of the maps, and a common one for all of them.

/// A season of the customization: a flag in the client, which is its discriminant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SeasonType {
    /// The winter maps' outfit.
    Winter = 1,
    /// The summer maps' outfit.
    Summer = 2,
    /// The desert maps' outfit.
    Desert = 4,
    /// The event maps' outfit.
    Event = 8,
    /// The outfit common to every season, which the battle puts over the season's.
    All = 15,
}

impl SeasonType {

    /// The seasons of the maps, which a style has an outfit for (`SeasonType.SEASONS`,
    /// `c11n_constants.py:246`).
    pub const MAPS: [Self; 4] = [Self::Winter, Self::Summer, Self::Desert, Self::Event];

    /// The seasons the client bills the parts changed over a style in, in its order
    /// (`SeasonType.COMMON_SEASONS`, `c11n_constants.py:248`).
    pub const COMMON: [Self; 3] = [Self::Winter, Self::Summer, Self::Desert];

    /// The flags of the seasons these names, separated by spaces, say, whatever their case, as
    /// the client reads a style's `season` (`readFlagEnum`, `c11n_readers.py:976-987`): `all`
    /// is every season of the maps. A name that is none of them is left out.
    pub fn read_flags(names: &str) -> i64 {

        let mut flags = 0;

        for name in names.split_whitespace() {
            flags |= match name.to_ascii_lowercase().as_str() {
                "winter" => Self::Winter as i64,
                "summer" => Self::Summer as i64,
                "desert" => Self::Desert as i64,
                "event" => Self::Event as i64,
                "all" => Self::All as i64,
                _ => 0,
            };
        }

        flags

    }

    /// The season of this client flag, if one of those the client keeps outfits by
    /// (`SeasonType.RANGE`).
    pub fn from_wire(flag: i64) -> Option<Self> {
        match flag {
            1 => Some(Self::Winter),
            2 => Some(Self::Summer),
            4 => Some(Self::Desert),
            8 => Some(Self::Event),
            15 => Some(Self::All),
            _ => None,
        }
    }

    /// The season of the maps whose `vehicleCamouflageKind` has this name, `winter`,
    /// `summer` or `desert` (`CAMOUFLAGE_KINDS`, `common/items/vehicles.py:127`).
    pub fn from_camouflage_kind(name: &str) -> Option<Self> {
        match name.trim() {
            "winter" => Some(Self::Winter),
            "summer" => Some(Self::Summer),
            "desert" => Some(Self::Desert),
            _ => None,
        }
    }

}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn flags_and_kinds() {

        for season in [SeasonType::Winter, SeasonType::Summer, SeasonType::Desert, SeasonType::Event, SeasonType::All] {
            assert_eq!(SeasonType::from_wire(season as i64), Some(season));
        }
        assert_eq!(SeasonType::from_wire(3), None);
        assert_eq!(SeasonType::from_wire(0), None);

        assert_eq!(SeasonType::from_camouflage_kind("summer"), Some(SeasonType::Summer));
        assert_eq!(SeasonType::from_camouflage_kind(" desert "), Some(SeasonType::Desert));
        assert_eq!(SeasonType::from_camouflage_kind("spring"), None);

        assert_eq!(SeasonType::read_flags("ALL"), 15);
        assert_eq!(SeasonType::read_flags("all"), 15);
        assert_eq!(SeasonType::read_flags("Summer winter"), 3);
        assert_eq!(SeasonType::read_flags("event"), 8);
        assert_eq!(SeasonType::read_flags("spring"), 0);

    }

}
