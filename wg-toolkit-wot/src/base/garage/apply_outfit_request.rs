//! A client's request to put outfits on a vehicle, `Shop.buyAndEquipOutfit` of
//! `CMD_VEH_APPLY_OUTFIT`: `doCmdIntArrStrArr(ints, strings)` with the ints `[shop revision,
//! vehicle, season, season...]` and, in the same order, one outfit's bytes for each season,
//! the empty string clearing it. From decompiled source,
//! `account_helpers/Shop.py:393-409`, `processors/common.py:182-202`. The client's own
//! checks (`plugins.py:1307-1333`) make the seasons unique and the outfits one style's.

use crate::game::season_type::SeasonType;
use crate::game::outfit::Outfit;

use super::refusal::Refusal;


/// The longest outfit the server takes, in bytes: the client's `MAX_OUTFIT_LENGTH`
/// (`common/items/components/c11n_constants.py:10`, which the client scripts do not use).
const MAX_OUTFIT_LENGTH: usize = 1024;


/// The outfit a request asks for in a season.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestedOutfit {
    /// The season it is for.
    season: SeasonType,
    /// The bytes the client sent, which are kept as they are.
    bytes: Vec<u8>,
    /// What they say, which they were read as.
    outfit: Outfit,
}

impl RequestedOutfit {

    /// The season it is for.
    pub fn season(&self) -> SeasonType {
        self.season
    }

    /// The bytes the client sent, empty to clear the season.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// What the bytes say.
    pub fn outfit(&self) -> &Outfit {
        &self.outfit
    }

}

/// What a client asks to put on a vehicle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyOutfitRequest {
    /// The vehicle's inventory id.
    vehicle: i64,
    /// An outfit for each season it asks, each season once.
    outfits: Vec<RequestedOutfit>,
}

impl ApplyOutfitRequest {

    /// The request of these command arguments. The shop revision the client sends is not
    /// checked. Refused if it names no season, one twice or one the client has no outfits
    /// for, or the strings are not as many as the seasons, or an outfit is too long or does
    /// not read.
    pub fn from_args(ints: &[i64], strings: Vec<Vec<u8>>) -> Result<Self, Refusal> {

        let [_shop_revision, vehicle, seasons @ ..] = ints else {
            return Err(Refusal::WrongArgs("missing the vehicle"));
        };

        if seasons.is_empty() || seasons.len() != strings.len() {
            return Err(Refusal::WrongArgs("the seasons and the outfits are not as many"));
        }

        let mut outfits: Vec<RequestedOutfit> = Vec::new();

        for (&flag, bytes) in seasons.iter().zip(strings) {

            let season = SeasonType::from_wire(flag).ok_or(Refusal::WrongArgs("no such season"))?;
            if outfits.iter().any(|requested| requested.season == season) {
                return Err(Refusal::WrongArgs("a season twice"));
            }
            if bytes.len() > MAX_OUTFIT_LENGTH {
                return Err(Refusal::WrongArgs("the outfit is too long"));
            }

            let outfit = Outfit::parse(&bytes).map_err(|e| Refusal::WrongArgs(e.reason()))?;
            outfits.push(RequestedOutfit { season, bytes, outfit });

        }

        Ok(Self {
            vehicle: *vehicle,
            outfits,
        })

    }

    /// The vehicle's inventory id.
    pub fn vehicle(&self) -> i64 {
        self.vehicle
    }

    /// The outfits it asks, one for each season.
    pub fn outfits(&self) -> &[RequestedOutfit] {
        &self.outfits
    }

}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn two_seasons_one_cleared() {

        let style = vec![0x04, 0x10, 0x05];
        let request = ApplyOutfitRequest::from_args(&[1, 3, 1, 15], vec![style.clone(), Vec::new()]).unwrap();

        assert_eq!(request.vehicle(), 3);
        assert_eq!(request.outfits().len(), 2);
        assert_eq!(request.outfits()[0].season(), SeasonType::Winter);
        assert_eq!(request.outfits()[0].bytes(), style);
        assert_eq!(request.outfits()[0].outfit().style_id(), 5);
        assert_eq!(request.outfits()[1].season(), SeasonType::All);
        assert!(request.outfits()[1].outfit().is_empty());

    }

    #[test]
    fn bad_arguments() {

        let style = vec![0x04, 0x10, 0x05];

        assert_eq!(ApplyOutfitRequest::from_args(&[1], Vec::new()), Err(Refusal::WrongArgs("missing the vehicle")));
        assert_eq!(ApplyOutfitRequest::from_args(&[1, 3], Vec::new()), Err(Refusal::WrongArgs("the seasons and the outfits are not as many")));
        assert_eq!(ApplyOutfitRequest::from_args(&[1, 3, 1, 2], vec![style.clone()]), Err(Refusal::WrongArgs("the seasons and the outfits are not as many")));
        assert_eq!(ApplyOutfitRequest::from_args(&[1, 3, 3], vec![style.clone()]), Err(Refusal::WrongArgs("no such season")));
        assert_eq!(ApplyOutfitRequest::from_args(&[1, 3, 1, 1], vec![style.clone(), style.clone()]), Err(Refusal::WrongArgs("a season twice")));
        assert_eq!(ApplyOutfitRequest::from_args(&[1, 3, 1], vec![vec![0; 1025]]), Err(Refusal::WrongArgs("the outfit is too long")));
        assert!(matches!(ApplyOutfitRequest::from_args(&[1, 3, 1], vec![vec![0x04, 0x10]]), Err(Refusal::WrongArgs(_))));
        assert!(matches!(ApplyOutfitRequest::from_args(&[1, 3, 1], vec![vec![0x04, 0x10, 0x05, 0x01]]), Err(Refusal::WrongArgs(_))));

    }

}
