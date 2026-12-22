//! A client's request to fill a vehicle with a layout of shells (and equipment), in one of
//! two commands, from decompiled source:
//!
//! - `CMD_SET_AND_FILL_LAYOUTS`, `Inventory.setAndFillLayouts`: `[shop revision, vehicle,
//!   shells size, shells..., equipment type, equipment size, equipment...]`, where each
//!   list is flat, the shells `[shell, count, ...]` with a shell bought with credits
//!   negative (`account_helpers/Inventory.py:738-761`, `common/account_shared.py:46-52`).
//!   The client buys what the vehicle lacks.
//! - `CMD_EQUIP_SHELLS`, `Inventory.equipShells`: `[vehicle, shell, count, ...]`
//!   (`account_helpers/Inventory.py:216-225`), which draws on the stock only. The client
//!   has no caller of it.

use super::refusal::Refusal;


/// The index of the vehicle among the arguments of both commands, the shop revision
/// of `CMD_SET_AND_FILL_LAYOUTS` coming before it.
const SET_AND_FILL_VEHICLE_ARG: usize = 1;

/// The index of the shells' size among the arguments of `CMD_SET_AND_FILL_LAYOUTS`.
const SHELLS_SIZE_ARG: usize = 2;


/// What a client asks to put in a vehicle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutRequest {
    /// The revision of the shop the client's prices are of, or none if the request does
    /// not buy: it draws on the stock only.
    shop_revision: Option<i64>,
    /// The vehicle's inventory id.
    vehicle: i64,
    /// The shells wanted, in the client's order, none if it leaves them as they are.
    shells: Vec<ShellCount>,
    /// The kind of equipment layout that follows, `0` for none.
    equipment_type: i64,
    /// The equipment layout, flat, as the client sent it, empty if none.
    equipment: Vec<i64>,
}

/// How many of a shell a request wants in a vehicle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellCount {
    /// The shell's integer descriptor.
    item: i64,
    /// How many of it, not negative.
    count: i64,
    /// Whether the client buys what is lacking of it with credits rather than its own
    /// currency, as a negative descriptor says.
    for_credits: bool,
}

impl LayoutRequest {

    /// The request of the arguments of `CMD_SET_AND_FILL_LAYOUTS`, if they are well formed.
    pub fn from_set_and_fill_args(args: &[i32]) -> Result<Self, Refusal> {

        let shop_revision = Self::arg(args, 0)?;
        let vehicle = Self::arg(args, SET_AND_FILL_VEHICLE_ARG)?;

        let shells_size = usize::try_from(Self::arg(args, SHELLS_SIZE_ARG)?)
            .map_err(|_| Refusal::WrongArgs("the shells' size is negative"))?;
        let shells_end = SHELLS_SIZE_ARG + 1 + shells_size;
        let shells = args.get(SHELLS_SIZE_ARG + 1..shells_end)
            .ok_or(Refusal::WrongArgs("the shells are cut short"))?;

        let equipment_type = Self::arg(args, shells_end)?;
        let equipment_size = usize::try_from(Self::arg(args, shells_end + 1)?)
            .map_err(|_| Refusal::WrongArgs("the equipment's size is negative"))?;
        let equipment = args.get(shells_end + 2..)
            .filter(|equipment| equipment.len() == equipment_size)
            .ok_or(Refusal::WrongArgs("the equipment does not fit its size"))?;

        Ok(Self {
            shop_revision: Some(shop_revision),
            vehicle,
            shells: ShellCount::from_flat(shells)?,
            equipment_type,
            equipment: equipment.iter().copied().map(i64::from).collect(),
        })

    }

    /// The request of the arguments of `CMD_EQUIP_SHELLS`, if they are well formed.
    pub fn from_equip_shells_args(args: &[i32]) -> Result<Self, Refusal> {

        let shells = args.get(1..).ok_or(Refusal::WrongArgs("no vehicle"))?;

        Ok(Self {
            shop_revision: None,
            vehicle: Self::arg(args, 0)?,
            shells: ShellCount::from_flat(shells)?,
            equipment_type: 0,
            equipment: Vec::new(),
        })

    }

    /// The argument at this index.
    fn arg(args: &[i32], index: usize) -> Result<i64, Refusal> {
        args.get(index).copied().map(i64::from).ok_or(Refusal::WrongArgs("the arguments are cut short"))
    }

    /// The revision of the shop the client's prices are of, or none if the request does
    /// not buy.
    pub fn shop_revision(&self) -> Option<i64> {
        self.shop_revision
    }

    /// The vehicle's inventory id.
    pub fn vehicle(&self) -> i64 {
        self.vehicle
    }

    /// The shells wanted, none if the request leaves them as they are.
    pub fn shells(&self) -> &[ShellCount] {
        &self.shells
    }

    /// The equipment layout, flat, empty if the request has none.
    #[cfg(test)]
    pub fn equipment(&self) -> &[i64] {
        &self.equipment
    }

    /// The equipment layout as the item of each slot, the vehicle's consumable slots then
    /// its battle booster slots, none if the request has no layout: each slot is a pair
    /// `[item, count]`, `[0, 0]` for an empty one, an item bought with credits negative.
    pub fn equipment_slots(&self) -> Result<Vec<EquipmentSlot>, Refusal> {

        if self.equipment.len() % 2 != 0 {
            return Err(Refusal::WrongArgs("an equipment has no count"));
        }

        self.equipment.chunks_exact(2)
            .map(|pair| {

                if pair[0] != 0 && pair[1] != 1 {
                    return Err(Refusal::WrongArgs("an equipment's count is not one"));
                }

                Ok(EquipmentSlot {
                    item: pair[0].abs(),
                    for_credits: pair[0] < 0,
                })

            })
            .collect()

    }

    /// The kind of equipment layout that comes with it: `0` for consumables, `1` for
    /// battle boosters, the one the client changed (`EQUIPMENT_TYPES`).
    pub fn equipment_type(&self) -> i64 {
        self.equipment_type
    }

}

/// What a request wants in one equipment slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EquipmentSlot {
    /// The equipment's integer descriptor, `0` for an empty slot.
    item: i64,
    /// Whether the client buys it with credits if it lacks it, rather than its own
    /// currency, as a negative descriptor says.
    for_credits: bool,
}

impl EquipmentSlot {

    /// The equipment's integer descriptor, `0` for an empty slot.
    pub fn item(&self) -> i64 {
        self.item
    }

    /// Whether the client buys it with credits if it lacks it.
    pub fn for_credits(&self) -> bool {
        self.for_credits
    }

}

impl ShellCount {

    /// The shells of a flat list, `[shell, count, ...]`, if it is of whole pairs of shells
    /// and counts that are not negative.
    fn from_flat(flat: &[i32]) -> Result<Vec<Self>, Refusal> {

        if flat.len() % 2 != 0 {
            return Err(Refusal::WrongArgs("a shell has no count"));
        }

        flat.chunks_exact(2)
            .map(|pair| {

                if pair[1] < 0 {
                    return Err(Refusal::WrongArgs("a shell's count is negative"));
                }

                Ok(Self {
                    item: i64::from(pair[0]).abs(),
                    count: i64::from(pair[1]),
                    for_credits: pair[0] < 0,
                })

            })
            .collect()

    }

    /// The shell's integer descriptor.
    pub fn item(&self) -> i64 {
        self.item
    }

    /// How many of it.
    pub fn count(&self) -> i64 {
        self.count
    }

    /// Whether the client buys what is lacking of it with credits.
    pub fn for_credits(&self) -> bool {
        self.for_credits
    }

}


#[cfg(test)]
mod tests {

    use super::*;

    /// What the client sends to fill a vehicle with shells only: two shells, no equipment.
    #[test]
    fn shells_only() {

        let request = LayoutRequest::from_set_and_fill_args(&[1, 7, 4, 513, 10, -769, 20, 0, 0]).unwrap();

        assert_eq!(request.shop_revision(), Some(1));
        assert_eq!(request.vehicle(), 7);
        assert_eq!(request.shells().len(), 2);
        assert_eq!((request.shells()[0].item(), request.shells()[0].count(), request.shells()[0].for_credits()), (513, 10, false));
        assert_eq!((request.shells()[1].item(), request.shells()[1].count(), request.shells()[1].for_credits()), (769, 20, true));
        assert!(request.equipment().is_empty());
        assert_eq!(request.equipment_type(), 0);

    }

    /// Equipment comes after the shells, flat as the client sends it.
    #[test]
    fn with_equipment() {

        let request = LayoutRequest::from_set_and_fill_args(&[1, 7, 2, 513, 10, 1, 3, 11, 22, 33]).unwrap();

        assert_eq!(request.shells().len(), 1);
        assert_eq!(request.equipment_type(), 1);
        assert_eq!(request.equipment(), [11, 22, 33]);
        // Three numbers are not whole slots.
        assert_eq!(request.equipment_slots(), Err(Refusal::WrongArgs("an equipment has no count")));

    }

    /// Three consumable slots and a booster slot as the client sends them: a repair kit
    /// bought with credits, an empty slot, a medkit, a booster; each a pair.
    #[test]
    fn equipment_slots() {

        let args = [1, 7, 0, 0, 8, -1531, 1, 0, 0, 1019, 1, 4107, 1];
        let slots = LayoutRequest::from_set_and_fill_args(&args).unwrap().equipment_slots().unwrap();

        let items = slots.iter().map(|slot| (slot.item(), slot.for_credits())).collect::<Vec<_>>();
        assert_eq!(items, [(1531, true), (0, false), (1019, false), (4107, false)]);

        // An item that is not one of each, or a request with none.
        let two = [1, 7, 0, 0, 2, 1531, 2];
        assert_eq!(
            LayoutRequest::from_set_and_fill_args(&two).unwrap().equipment_slots(),
            Err(Refusal::WrongArgs("an equipment's count is not one")),
        );
        assert_eq!(LayoutRequest::from_set_and_fill_args(&[1, 7, 0, 0, 0]).unwrap().equipment_slots(), Ok(Vec::new()));

    }

    /// Equipment alone leaves the shells as they are.
    #[test]
    fn equipment_only() {

        let request = LayoutRequest::from_set_and_fill_args(&[1, 7, 0, 1, 2, 11, 22]).unwrap();

        assert!(request.shells().is_empty());
        assert_eq!(request.equipment(), [11, 22]);

    }

    #[test]
    fn malformed_set_and_fill() {

        let cut = Refusal::WrongArgs("the arguments are cut short");

        assert_eq!(LayoutRequest::from_set_and_fill_args(&[]), Err(cut));
        assert_eq!(LayoutRequest::from_set_and_fill_args(&[1, 7]), Err(cut));
        // No equipment tail.
        assert_eq!(LayoutRequest::from_set_and_fill_args(&[1, 7, 2, 513, 10]), Err(cut));
        assert_eq!(LayoutRequest::from_set_and_fill_args(&[1, 7, 2, 513, 10, 0]), Err(cut));
        // Shells cut short, odd, with a negative size or count.
        assert!(LayoutRequest::from_set_and_fill_args(&[1, 7, 6, 513, 10, 0, 0]).is_err());
        assert!(LayoutRequest::from_set_and_fill_args(&[1, 7, 3, 513, 10, 769, 0, 0]).is_err());
        assert!(LayoutRequest::from_set_and_fill_args(&[1, 7, -2, 513, 10, 0, 0]).is_err());
        assert!(LayoutRequest::from_set_and_fill_args(&[1, 7, 2, 513, -10, 0, 0]).is_err());
        // Equipment not of its size, or with more arguments after it.
        assert!(LayoutRequest::from_set_and_fill_args(&[1, 7, 0, 1, 2, 11]).is_err());
        assert!(LayoutRequest::from_set_and_fill_args(&[1, 7, 0, 1, 1, 11, 22]).is_err());
        assert!(LayoutRequest::from_set_and_fill_args(&[1, 7, 0, 0, -1]).is_err());

    }

    #[test]
    fn equip_shells() {

        let request = LayoutRequest::from_equip_shells_args(&[7, 513, 10, 769, 20]).unwrap();

        assert_eq!(request.shop_revision(), None);
        assert_eq!(request.vehicle(), 7);
        assert_eq!(request.shells().len(), 2);

        assert_eq!(LayoutRequest::from_equip_shells_args(&[7]).unwrap().shells().len(), 0);
        assert!(LayoutRequest::from_equip_shells_args(&[]).is_err());
        assert!(LayoutRequest::from_equip_shells_args(&[7, 513]).is_err());

    }

}
