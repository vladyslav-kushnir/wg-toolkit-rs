//! A client's request to buy a vehicle, as `Shop.buyVehicle` sends it in a
//! `CMD_BUY_VEHICLE` command: `[shop revision, vehicle, flags, crew cost type, rent
//! package, layout size, layout...]`.


/// The index of the vehicle's integer descriptor among the command's arguments.
const VEHICLE_ARG: usize = 1;

/// The index of the rent package among the command's arguments.
const RENT_PACKAGE_ARG: usize = 4;

/// The rent package of a purchase: `processors/vehicle.py` passes `-1` to buy, and the id
/// of the package it picked to rent.
const NO_RENT_PACKAGE: i32 = -1;


/// What a client asks to buy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PurchaseRequest {
    /// The vehicle's integer descriptor.
    vehicle: i64,
    /// Whether it rents the vehicle rather than buys it.
    rent: bool,
}

impl PurchaseRequest {

    /// The request of these command arguments, if they name a vehicle.
    pub fn from_args(args: &[i32]) -> Option<Self> {
        Some(Self {
            vehicle: i64::from(*args.get(VEHICLE_ARG)?),
            rent: args.get(RENT_PACKAGE_ARG).is_some_and(|&package| package != NO_RENT_PACKAGE),
        })
    }

    /// The vehicle's integer descriptor.
    pub fn vehicle(&self) -> i64 {
        self.vehicle
    }

    /// Whether it rents the vehicle rather than buys it.
    pub fn rent(&self) -> bool {
        self.rent
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    /// The arguments the live client sent to buy the BT-2 (descriptor 1025).
    #[test]
    fn purchase_of_the_client() {
        let request = PurchaseRequest::from_args(&[1, 1025, 0, 0, -1, 0]).unwrap();
        assert_eq!(request.vehicle(), 1025);
        assert!(!request.rent());
    }

    #[test]
    fn rent_of_a_package() {
        assert!(PurchaseRequest::from_args(&[1, 1025, 0, 0, 0, 0]).unwrap().rent());
        assert!(PurchaseRequest::from_args(&[1, 1025, 0, 0, 7, 0]).unwrap().rent());
    }

    #[test]
    fn no_vehicle() {
        assert_eq!(PurchaseRequest::from_args(&[1]), None);
        assert_eq!(PurchaseRequest::from_args(&[]), None);
    }

}
